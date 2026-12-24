//! 文件操作任务队列：逐项执行以便报告进度，支持暂停、继续、取消、重试与整批撤销。
//!
//! 复制/移动在文件级检查点调用 `OperationControl::checkpoint`，暂停或取消在下一个文件生效，
//! 已完成的条目与源/目标配对保留在任务状态里，继续或撤销时不会重复处理。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{
    AppError, ConflictAction, ErrorCode, FileOps, OpFailure, OpPair, OpReport, OperationControl,
    TagStore, TaskConflictOverride, TaskKind, TaskQueue, TaskSnapshot, TaskStatus,
};

pub struct TaskRunner {
    ops: Arc<dyn FileOps>,
    tags: Option<Arc<dyn TagStore>>,
    next_id: AtomicU64,
    tasks: Mutex<HashMap<String, Arc<TaskRuntime>>>,
    order: Mutex<Vec<String>>,
}

struct TaskRuntime {
    id: String,
    kind: TaskKind,
    dest_dir: Option<String>,
    conflict: ConflictAction,
    created_at_ms: i64,
    state: Mutex<TaskState>,
    wake: Condvar,
}

#[derive(Clone)]
struct TaskItem {
    source: String,
    conflict: Option<ConflictAction>,
}

#[derive(Default)]
struct TaskState {
    status: Option<TaskStatus>,
    paused: bool,
    cancelled: bool,
    total: u32,
    completed: u32,
    skipped: u32,
    failed: u32,
    pending: Vec<TaskItem>,
    failed_sources: Vec<TaskItem>,
    failures: Vec<OpFailure>,
    completed_paths: Vec<String>,
    pairs: Vec<OpPair>,
    /// 被撤销的配对，按原顺序保存，供重做时正向重放。
    undone_pairs: Vec<OpPair>,
    files_done: u32,
    files_total: u32,
}

impl TaskRuntime {
    fn snapshot(&self) -> TaskSnapshot {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let status = state.status.unwrap_or(TaskStatus::Queued);
        TaskSnapshot {
            id: self.id.clone(),
            kind: self.kind,
            status,
            total: state.total,
            completed: state.completed,
            skipped: state.skipped,
            failed: state.failed,
            can_undo: !state.pairs.is_empty()
                && status != TaskStatus::Running
                && status != TaskStatus::Paused,
            dest_dir: self.dest_dir.clone(),
            failures: state.failures.clone(),
            completed_paths: state.completed_paths.clone(),
            created_at_ms: self.created_at_ms,
            files_done: state.files_done,
            files_total: state.files_total,
        }
    }
}

struct TaskControl<'a> {
    task: &'a TaskRuntime,
}

impl OperationControl for TaskControl<'_> {
    fn checkpoint(&self) -> Result<(), AppError> {
        let mut state = self.task.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.cancelled {
                return Err(AppError::new(ErrorCode::Cancelled, "task cancelled"));
            }
            if !state.paused {
                return Ok(());
            }
            state.status = Some(TaskStatus::Paused);
            state = self
                .task
                .wake
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    fn report_files(&self, done: u32, total: u32) {
        let mut state = self.task.state.lock().unwrap_or_else(|e| e.into_inner());
        state.files_done = done;
        state.files_total = total;
    }
}

impl TaskRunner {
    pub fn new(ops: Arc<dyn FileOps>) -> Self {
        Self {
            ops,
            tags: None,
            next_id: AtomicU64::new(1),
            tasks: Mutex::new(HashMap::new()),
            order: Mutex::new(Vec::new()),
        }
    }

    /// 任务完成后同步标签与评级：复制保留源，移动/删除把元数据转到新路径。
    pub fn with_tags(ops: Arc<dyn FileOps>, tags: Arc<dyn TagStore>) -> Self {
        Self {
            ops,
            tags: Some(tags),
            next_id: AtomicU64::new(1),
            tasks: Mutex::new(HashMap::new()),
            order: Mutex::new(Vec::new()),
        }
    }

    fn get(&self, id: &str) -> Result<Arc<TaskRuntime>, AppError> {
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("no such task: {id}")))
    }

    fn sync_tags(&self, kind: TaskKind, pairs: &[OpPair], undo: bool) {
        let Some(tags) = &self.tags else {
            return;
        };
        for pair in pairs {
            let result = match (kind, undo) {
                (TaskKind::Copy, false) => tags.transfer_path(&pair.source, &pair.target, true),
                (TaskKind::Copy, true) => tags.delete_path(&pair.target),
                (TaskKind::Move | TaskKind::Trash, false) => {
                    tags.transfer_path(&pair.source, &pair.target, false)
                }
                (TaskKind::Move | TaskKind::Trash, true) => {
                    tags.transfer_path(&pair.target, &pair.source, false)
                }
            };
            let _ = result;
        }
    }

    fn run_items(&self, task: &TaskRuntime) -> Result<(), AppError> {
        loop {
            let item = {
                let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if state.cancelled {
                        state.status = Some(TaskStatus::Cancelled);
                        return Ok(());
                    }
                    if !state.paused {
                        break;
                    }
                    state.status = Some(TaskStatus::Paused);
                    state = task.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                state.status = Some(TaskStatus::Running);
                state.files_done = 0;
                state.files_total = 0;
                match state.pending.pop() {
                    Some(item) => item,
                    None => {
                        state.status = Some(if state.failed > 0 {
                            TaskStatus::Failed
                        } else {
                            TaskStatus::Completed
                        });
                        return Ok(());
                    }
                }
            };

            let conflict = item.conflict.unwrap_or(task.conflict);
            let control = TaskControl { task };
            let source = item.source.as_str();
            let result = match task.kind {
                TaskKind::Copy => self.ops.copy_with_control(
                    std::slice::from_ref(&item.source),
                    task.dest_dir.as_deref().unwrap_or(""),
                    conflict,
                    &control,
                ),
                TaskKind::Move => self.ops.move_entries_with_control(
                    std::slice::from_ref(&item.source),
                    task.dest_dir.as_deref().unwrap_or(""),
                    conflict,
                    &control,
                ),
                TaskKind::Trash => self
                    .ops
                    .delete_to_trash_with_control(std::slice::from_ref(&item.source), &control),
            };
            let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
            state.files_done = 0;
            state.files_total = 0;
            match result {
                Ok(report) => {
                    let pairs = report.pairs.clone();
                    apply_report(&mut state, report, &item);
                    drop(state);
                    self.sync_tags(task.kind, &pairs, false);
                }
                Err(err) if err.code == ErrorCode::Cancelled => {
                    state.cancelled = true;
                    state.status = Some(TaskStatus::Cancelled);
                    return Ok(());
                }
                Err(err) => {
                    state.failed += 1;
                    state.failures.push(OpFailure {
                        path: source.to_owned(),
                        message: err.message,
                    });
                    state.failed_sources.push(item);
                }
            }
        }
    }
}

fn apply_report(state: &mut TaskState, report: OpReport, item: &TaskItem) {
    state.completed += report.completed.len() as u32;
    state
        .completed_paths
        .extend(report.completed.iter().cloned());
    state.skipped += report.skipped.len() as u32;
    state.pairs.extend(report.pairs);
    if report.failures.is_empty() {
        return;
    }
    state.failed += report.failures.len() as u32;
    state.failures.extend(report.failures);
    // 本次运行不再重试失败项；记下来等用户手动重试。
    state.failed_sources.push(item.clone());
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

impl TaskQueue for TaskRunner {
    fn enqueue(
        &self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
    ) -> Result<String, AppError> {
        self.enqueue_with_conflicts(kind, sources, dest_dir, conflict, Vec::new())
    }

    fn enqueue_with_conflicts(
        &self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
        overrides: Vec<TaskConflictOverride>,
    ) -> Result<String, AppError> {
        if kind != TaskKind::Trash && dest_dir.as_deref().is_none_or(str::is_empty) {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "destination directory is required",
            ));
        }
        let id = format!("task-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let total = sources.len() as u32;
        let map: HashMap<String, ConflictAction> = overrides
            .into_iter()
            .map(|item| (item.source, item.action))
            .collect();
        // 倒序放入，pop 时按原顺序执行。
        let pending: Vec<TaskItem> = sources
            .into_iter()
            .rev()
            .map(|source| {
                let conflict = map.get(&source).copied();
                TaskItem { source, conflict }
            })
            .collect();
        let runtime = Arc::new(TaskRuntime {
            id: id.clone(),
            kind,
            dest_dir,
            conflict,
            created_at_ms: now_ms(),
            state: Mutex::new(TaskState {
                total,
                pending,
                ..TaskState::default()
            }),
            wake: Condvar::new(),
        });
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), runtime);
        self.order
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(id.clone());
        Ok(id)
    }

    fn start(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        self.run_items(&task)
    }

    fn pause(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
        state.paused = true;
        if state.status == Some(TaskStatus::Running) {
            state.status = Some(TaskStatus::Paused);
        }
        Ok(())
    }

    fn resume(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
        state.paused = false;
        if state.status == Some(TaskStatus::Paused) {
            state.status = Some(TaskStatus::Running);
        }
        task.wake.notify_all();
        Ok(())
    }

    fn cancel(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
        state.cancelled = true;
        state.paused = false;
        task.wake.notify_all();
        Ok(())
    }

    fn retry(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.failed == 0 {
            return Ok(());
        }
        state.failed = 0;
        state.failures.clear();
        state.cancelled = false;
        state.paused = false;
        let failed = std::mem::take(&mut state.failed_sources);
        state.pending.extend(failed.into_iter().rev());
        state.status = Some(TaskStatus::Queued);
        Ok(())
    }

    fn undo(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        let pairs = {
            let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
            state.paused = false;
            state.cancelled = false;
            state.status = Some(TaskStatus::Running);
            std::mem::take(&mut state.pairs)
        };
        let mut remaining = Vec::new();
        let mut undone = Vec::new();
        let mut last_error = None;
        // 倒序撤销，嵌套目录先还原子项。
        for pair in pairs.into_iter().rev() {
            match self.ops.undo_pair(task.kind, &pair) {
                Ok(()) => undone.push(pair),
                Err(err) => {
                    last_error = Some(err);
                    remaining.push(pair);
                }
            }
        }
        self.sync_tags(task.kind, &undone, true);
        let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
        remaining.reverse();
        state.pairs = remaining;
        undone.reverse();
        state.undone_pairs = undone;
        state.completed_paths.clear();
        state.status = Some(if state.pairs.is_empty() {
            TaskStatus::Undone
        } else {
            TaskStatus::Failed
        });
        match last_error {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    fn redo(&self, id: &str) -> Result<(), AppError> {
        let task = self.get(id)?;
        let pairs = {
            let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.undone_pairs.is_empty() {
                return Err(AppError::new(ErrorCode::NotFound, "没有可重做的操作"));
            }
            state.paused = false;
            state.cancelled = false;
            state.status = Some(TaskStatus::Running);
            std::mem::take(&mut state.undone_pairs)
        };
        let mut redone = Vec::new();
        let mut failed = Vec::new();
        let mut last_error = None;
        // 按原顺序重放，嵌套目录先重建父项。
        for pair in pairs {
            let dest = pair
                .target
                .rsplit_once('/')
                .map(|(dir, _)| if dir.is_empty() { "/" } else { dir })
                .unwrap_or("/");
            let result = match task.kind {
                TaskKind::Copy => self.ops.copy(
                    std::slice::from_ref(&pair.source),
                    dest,
                    ConflictAction::KeepBoth,
                ),
                TaskKind::Move => self.ops.move_entries(
                    std::slice::from_ref(&pair.source),
                    dest,
                    ConflictAction::KeepBoth,
                ),
                TaskKind::Trash => self.ops.delete_to_trash(std::slice::from_ref(&pair.source)),
            };
            match result {
                Ok(report) if !report.pairs.is_empty() => redone.extend(report.pairs),
                Ok(report) => {
                    last_error = Some(AppError::new(
                        ErrorCode::Io,
                        report
                            .failures
                            .first()
                            .map(|failure| failure.message.clone())
                            .unwrap_or_else(|| "重做失败".to_string()),
                    ));
                    failed.push(pair);
                }
                Err(err) => {
                    last_error = Some(err);
                    failed.push(pair);
                }
            }
        }
        self.sync_tags(task.kind, &redone, false);
        let mut state = task.state.lock().unwrap_or_else(|e| e.into_inner());
        state.completed_paths = redone.iter().map(|pair| pair.target.clone()).collect();
        state.pairs = redone;
        state.undone_pairs = failed;
        state.status = Some(if state.undone_pairs.is_empty() {
            TaskStatus::Completed
        } else {
            TaskStatus::Failed
        });
        match last_error {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    fn snapshot(&self) -> Vec<TaskSnapshot> {
        let order = self.order.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let tasks = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        order
            .iter()
            .filter_map(|id| tasks.get(id).map(|t| t.snapshot()))
            .collect()
    }
}

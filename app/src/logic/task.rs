//! 任务队列纯逻辑：状态划分、进度、文案 key 与排序。
//! 对应 `apps/src/features/tasks/task-model.ts`。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Copy,
    Move,
    Trash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Queued,
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed,
    Undone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSnapshot {
    pub id: String,
    pub kind: TaskKind,
    pub status: TaskStatus,
    pub total: i64,
    pub completed: i64,
    pub skipped: i64,
    pub failed: i64,
    pub can_undo: bool,
    pub completed_paths: Vec<String>,
    pub created_at_ms: i64,
}

/// 任务是否还没结束（排队、运行或暂停中）。
pub fn is_active_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::Queued | TaskStatus::Running | TaskStatus::Paused
    )
}

pub fn is_active_task(task: &TaskSnapshot) -> bool {
    is_active_status(task.status)
}

/// 任务是否已经进入终态（完成、取消、失败或已撤销）。
pub fn is_terminal_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::Completed | TaskStatus::Cancelled | TaskStatus::Failed | TaskStatus::Undone
    )
}

pub fn is_terminal_task(task: &TaskSnapshot) -> bool {
    is_terminal_status(task.status)
}

/// 进度比例，0 到 1；总数未知时返回 0。
pub fn task_progress(task: &TaskSnapshot) -> f64 {
    if task.total <= 0 {
        return 0.0;
    }
    (task.completed as f64 / task.total as f64).clamp(0.0, 1.0)
}

pub fn task_kind_label_key(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::Copy => "tasks.literal.025",
        TaskKind::Move => "tasks.literal.026",
        TaskKind::Trash => "tasks.literal.027",
    }
}

pub fn task_status_label_key(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Queued => "tasks.literal.004",
        TaskStatus::Running => "tasks.literal.005",
        TaskStatus::Paused => "tasks.literal.007",
        TaskStatus::Completed => "tasks.status.completed",
        TaskStatus::Cancelled => "tasks.status.cancelled",
        TaskStatus::Failed => "tasks.literal.067",
        TaskStatus::Undone => "tasks.literal.017",
    }
}

pub fn count_active_tasks(tasks: &[TaskSnapshot]) -> usize {
    tasks.iter().filter(|task| is_active_task(task)).count()
}

/// 最新任务排在最前面；同一毫秒入队时按 id 倒序保持稳定。
pub fn sort_tasks_newest_first(tasks: &[TaskSnapshot]) -> Vec<TaskSnapshot> {
    let mut next = tasks.to_vec();
    next.sort_by(|a, b| {
        b.created_at_ms
            .cmp(&a.created_at_ms)
            .then_with(|| b.id.cmp(&a.id))
    });
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, status: TaskStatus, created_at_ms: i64) -> TaskSnapshot {
        TaskSnapshot {
            id: id.to_owned(),
            kind: TaskKind::Copy,
            status,
            total: 4,
            completed: 1,
            skipped: 0,
            failed: 0,
            can_undo: false,
            completed_paths: Vec::new(),
            created_at_ms,
        }
    }

    #[test]
    fn task_progress_clamps_0_to_1() {
        let mut item = task("t", TaskStatus::Running, 1);
        item.completed = 1;
        item.total = 4;
        assert_eq!(task_progress(&item), 0.25);
        item.completed = 9;
        assert_eq!(task_progress(&item), 1.0);
        item.completed = 0;
        item.total = 0;
        assert_eq!(task_progress(&item), 0.0);
    }

    #[test]
    fn task_status_active_and_terminal() {
        for status in [TaskStatus::Queued, TaskStatus::Running, TaskStatus::Paused] {
            let item = task("t", status, 1);
            assert!(is_active_task(&item));
            assert!(!is_terminal_task(&item));
        }
        for status in [
            TaskStatus::Completed,
            TaskStatus::Cancelled,
            TaskStatus::Failed,
            TaskStatus::Undone,
        ] {
            let item = task("t", status, 1);
            assert!(!is_active_task(&item));
            assert!(is_terminal_task(&item));
        }
    }

    #[test]
    fn task_label_keys_count_and_sort_newest_first() {
        assert_eq!(task_kind_label_key(TaskKind::Copy), "tasks.literal.025");
        assert_eq!(task_kind_label_key(TaskKind::Move), "tasks.literal.026");
        assert_eq!(task_kind_label_key(TaskKind::Trash), "tasks.literal.027");
        assert_eq!(
            task_status_label_key(TaskStatus::Completed),
            "tasks.status.completed"
        );
        assert_eq!(
            task_status_label_key(TaskStatus::Cancelled),
            "tasks.status.cancelled"
        );
        assert_eq!(
            task_status_label_key(TaskStatus::Failed),
            "tasks.literal.067"
        );
        let tasks = vec![
            task("a", TaskStatus::Running, 10),
            task("b", TaskStatus::Completed, 20),
            task("c", TaskStatus::Paused, 30),
        ];
        assert_eq!(count_active_tasks(&tasks), 2);
        let sorted = sort_tasks_newest_first(&tasks);
        let ids: Vec<&str> = sorted.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b", "a"]);
    }
}

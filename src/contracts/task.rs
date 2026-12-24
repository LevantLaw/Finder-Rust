use serde::{Deserialize, Serialize};

use crate::{AppError, ConflictAction, OpFailure};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskKind {
    Copy,
    Move,
    Trash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Queued,
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed,
    Undone,
}

/// 单项冲突处理：冲突弹窗按项目询问时，覆盖任务默认的冲突策略。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskConflictOverride {
    pub source: String,
    pub action: ConflictAction,
}

/// 任务队列对外展示的快照；`failed` 非零的任务可以重试。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSnapshot {
    pub id: String,
    pub kind: TaskKind,
    pub status: TaskStatus,
    pub total: u32,
    pub completed: u32,
    pub skipped: u32,
    pub failed: u32,
    pub can_undo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest_dir: Option<String>,
    /// 失败项的路径与原因，供任务面板和历史展示。
    #[serde(default)]
    pub failures: Vec<OpFailure>,
    /// 已完成项最终落到的路径（保留两者时名字可能不同），供粘贴后选中。
    #[serde(default)]
    pub completed_paths: Vec<String>,
    /// 入队时间（毫秒），用于历史排序与展示。
    #[serde(default)]
    pub created_at_ms: i64,
    /// 当前顶层条目内部已处理的文件数（复制目录时随文件推进）。
    #[serde(default)]
    pub files_done: u32,
    /// 当前顶层条目内部的文件总数；未知时为 0。
    #[serde(default)]
    pub files_total: u32,
}

/// 文件操作任务队列：进度、暂停/继续、取消、重试与整批撤销。
/// `start` 会阻塞到任务结束或取消，调用方负责放到后台线程。
pub trait TaskQueue: Send + Sync {
    fn enqueue(
        &self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
    ) -> Result<String, AppError>;

    /// 与 `enqueue` 相同，但允许为部分源路径指定单独的冲突策略。
    fn enqueue_with_conflicts(
        &self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
        overrides: Vec<TaskConflictOverride>,
    ) -> Result<String, AppError> {
        let _ = overrides;
        self.enqueue(kind, sources, dest_dir, conflict)
    }

    fn start(&self, id: &str) -> Result<(), AppError>;
    fn pause(&self, id: &str) -> Result<(), AppError>;
    fn resume(&self, id: &str) -> Result<(), AppError>;
    fn cancel(&self, id: &str) -> Result<(), AppError>;
    fn retry(&self, id: &str) -> Result<(), AppError>;
    fn undo(&self, id: &str) -> Result<(), AppError>;
    /// 重做一次已撤销的任务；没有可重做的内容时返回 `NotFound`。
    fn redo(&self, id: &str) -> Result<(), AppError> {
        let _ = id;
        Err(AppError::new(
            crate::ErrorCode::NotFound,
            "没有可重做的操作",
        ))
    }
    fn snapshot(&self) -> Vec<TaskSnapshot>;

    /// 撤销最近一个可撤销的任务，返回任务 id；没有可撤销任务时返回 `None`。
    fn undo_last(&self) -> Result<Option<String>, AppError> {
        let Some(id) = self
            .snapshot()
            .into_iter()
            .rev()
            .find(|task| task.can_undo)
            .map(|task| task.id)
        else {
            return Ok(None);
        };
        self.undo(&id)?;
        Ok(Some(id))
    }
}

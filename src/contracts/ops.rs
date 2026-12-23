use serde::{Deserialize, Serialize};

use crate::{AppError, TaskKind};

/// 目标已存在时的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictAction {
    Skip,
    KeepBoth,
    Replace,
    ReplaceOlder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpFailure {
    pub path: String,
    pub message: String,
}

/// 一项完成的源路径与最终路径（KeepBoth 时两者名字不同），撤销时用来还原。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpPair {
    pub source: String,
    pub target: String,
}

/// 批量操作的结果：每项要么完成（含最终路径，KeepBoth 时会改名），要么跳过或失败。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpReport {
    pub completed: Vec<String>,
    pub skipped: Vec<String>,
    pub failures: Vec<OpFailure>,
    pub pairs: Vec<OpPair>,
}

/// 长文件操作的检查点：在复制/移动的每个文件、目录之间调用，用于暂停、继续与取消。
pub trait OperationControl: Send + Sync {
    fn checkpoint(&self) -> Result<(), AppError>;

    /// 复制或移动目录时报告内部文件进度：`done` 为已处理文件数，`total` 为文件总数（未知为 0）。
    fn report_files(&self, _done: u32, _total: u32) {}
}

/// 不做任何暂停或取消检查的控制点。
pub struct NoopControl;

impl OperationControl for NoopControl {
    fn checkpoint(&self) -> Result<(), AppError> {
        Ok(())
    }
}

/// 本地文件操作。复制/移动按整批使用同一个冲突策略；冲突弹窗的逐项询问留给上层。
pub trait FileOps: Send + Sync {
    fn copy(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
    ) -> Result<OpReport, AppError>;

    fn move_entries(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
    ) -> Result<OpReport, AppError>;

    fn delete_to_trash(&self, paths: &[String]) -> Result<OpReport, AppError>;

    /// 永久删除（不进废纸篓），用于废纸篓内的条目。
    fn delete_permanent(&self, paths: &[String]) -> Result<OpReport, AppError>;

    /// 把废纸篓里的条目放回原路径；找不到原路径时记入 failures。
    fn put_back_from_trash(&self, paths: &[String]) -> Result<OpReport, AppError>;

    /// 清空系统废纸篓（经访达执行）。
    fn empty_trash(&self) -> Result<(), AppError>;

    fn create_folder(&self, parent: &str, name: &str) -> Result<String, AppError>;

    fn rename(&self, path: &str, new_name: &str) -> Result<String, AppError>;

    /// 返回在目标目录中已经存在同名项的源路径，用于粘贴前弹出冲突选择。
    fn find_conflicts(&self, sources: &[String], dest_dir: &str) -> Vec<String> {
        let dir = std::path::Path::new(dest_dir);
        sources
            .iter()
            .filter(|source| {
                std::path::Path::new(source)
                    .file_name()
                    .is_some_and(|name| dir.join(name).symlink_metadata().is_ok())
            })
            .cloned()
            .collect()
    }

    fn copy_with_control(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        control.checkpoint()?;
        self.copy(sources, dest_dir, conflict)
    }

    fn move_entries_with_control(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        control.checkpoint()?;
        self.move_entries(sources, dest_dir, conflict)
    }

    fn delete_to_trash_with_control(
        &self,
        paths: &[String],
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        control.checkpoint()?;
        self.delete_to_trash(paths)
    }

    /// 撤销一项已完成的源/目标配对；默认实现按任务类型删除副本或移回原位。
    fn undo_pair(&self, kind: TaskKind, pair: &OpPair) -> Result<(), AppError> {
        match kind {
            TaskKind::Copy => {
                let path = std::path::Path::new(&pair.target);
                let meta = std::fs::symlink_metadata(path)?;
                if meta.is_dir() {
                    std::fs::remove_dir_all(path)?;
                } else {
                    std::fs::remove_file(path)?;
                }
                Ok(())
            }
            TaskKind::Move | TaskKind::Trash => {
                let target = std::path::Path::new(&pair.target);
                if target.symlink_metadata().is_err() {
                    return Ok(());
                }
                let source = std::path::Path::new(&pair.source);
                if source.symlink_metadata().is_ok() {
                    return Err(AppError::new(
                        crate::ErrorCode::Io,
                        format!("source already exists: {}", pair.source),
                    ));
                }
                let parent = source.parent().ok_or_else(|| {
                    AppError::new(
                        crate::ErrorCode::InvalidPath,
                        format!("no parent: {}", pair.source),
                    )
                })?;
                std::fs::create_dir_all(parent)?;
                std::fs::rename(target, source)?;
                Ok(())
            }
        }
    }
}

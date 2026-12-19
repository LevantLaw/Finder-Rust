use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::AppError;

/// 数据迁移状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MigrationStatus {
    pub needs_migration: bool,
    pub migrated: bool,
    pub rolled_back: bool,
    #[serde(default)]
    pub backup_path: Option<String>,
    #[serde(default)]
    pub migrated_at: Option<i64>,
    pub migrated_keys: Vec<String>,
    #[serde(default)]
    pub session_path: Option<String>,
}

pub trait MigrationService: Send + Sync {
    fn status(&self) -> Result<MigrationStatus, AppError>;
    /// 备份数据库并迁移设置键与会话快照；重复调用无副作用。
    fn migrate(&self) -> Result<MigrationStatus, AppError>;
    /// 恢复迁移前的设置值并移除新增键。
    fn rollback(&self) -> Result<MigrationStatus, AppError>;
}

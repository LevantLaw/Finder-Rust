use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    pub id: String,
    pub label: String,
    pub group: String,
    pub default_binding: String,
    pub binding: String,
    /// 附带的别名组合（Ctrl 变体、Cmd+Right 等）；覆盖主绑定后不再生效。
    pub aliases: Vec<String>,
    pub editable: bool,
}

/// 快捷键改键：保存覆盖值到设置库，并做冲突与系统保留组合检查。
pub trait ShortcutStore: Send + Sync {
    fn list_shortcuts(&self) -> Result<Vec<Shortcut>, AppError>;
    fn set_shortcut(&self, id: &str, binding: &str) -> Result<Vec<Shortcut>, AppError>;
    fn reset_shortcut(&self, id: &str) -> Result<Vec<Shortcut>, AppError>;
    fn reset_all_shortcuts(&self) -> Result<Vec<Shortcut>, AppError>;
}

/// 诊断反馈信息：应用版本、系统环境与数据库位置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsInfo {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub db_path: String,
    pub search_db_path: String,
    pub tags_db_path: String,
}

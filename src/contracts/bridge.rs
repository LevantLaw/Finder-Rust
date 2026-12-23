use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// macOS 桥接能力可用情况，前端据此决定按钮是否可点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub quicklook: bool,
    pub file_copy: bool,
}

pub trait PlatformBridge: Send + Sync {
    /// 用 QuickLook 面板预览文件。
    fn quicklook(&self, path: &str) -> Result<(), AppError>;

    /// 把文件写入系统剪贴板（file URL），可粘贴进 Finder 与其他应用。
    fn copy_files(&self, paths: Vec<String>) -> Result<(), AppError>;

    /// 当前可用的桥接能力。
    fn bridge_status(&self) -> BridgeStatus;
}

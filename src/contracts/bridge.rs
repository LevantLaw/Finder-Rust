use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::AppError;

/// macOS 桥接能力可用情况，前端据此决定按钮是否可点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub quicklook: bool,
    pub file_promise: bool,
}

pub trait PlatformBridge: Send + Sync {
    /// 用 QuickLook 面板预览文件。
    fn quicklook(&self, path: &str) -> Result<(), AppError>;

    /// 把文件作为文件承诺（NSFilePromiseProvider）写入剪贴板，可粘贴进 Finder。
    fn copy_file_promises(&self, paths: Vec<String>) -> Result<(), AppError>;

    /// 当前可用的桥接能力。
    fn bridge_status(&self) -> BridgeStatus;
}

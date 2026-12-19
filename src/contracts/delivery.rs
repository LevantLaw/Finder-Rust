use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FileDeliveryEntry {
    pub id: String,
    pub name: String,
    pub location: String,
    #[serde(default)]
    pub current_location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalSendDevice {
    pub alias: String,
    pub fingerprint: String,
    pub address: String,
    pub port: u16,
    pub protocol: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalSendStatus {
    pub enabled: bool,
    pub running: bool,
    pub listening_port: u16,
    pub alias: String,
    pub receive_directory: String,
    pub fingerprint: String,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalSendSendResult {
    pub sent: u32,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalSendIncomingFile {
    pub id: String,
    pub file_name: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalSendIncomingRequest {
    pub id: String,
    pub alias: String,
    pub files: Vec<LocalSendIncomingFile>,
    pub default_directory: String,
}

pub trait DeliveryService: Send + Sync {
    fn list_staging(&self) -> Result<Vec<FileDeliveryEntry>, AppError>;
    fn add_staging(&self, paths: Vec<String>) -> Result<Vec<FileDeliveryEntry>, AppError>;
    fn remove_staging(&self, id: &str) -> Result<Vec<FileDeliveryEntry>, AppError>;
    fn clear_staging(&self) -> Result<(), AppError>;
    fn update_staging(
        &self,
        id: &str,
        current_location: Option<String>,
    ) -> Result<Vec<FileDeliveryEntry>, AppError>;

    fn localsend_status(&self) -> LocalSendStatus;
    fn localsend_set_enabled(&self, enabled: bool) -> Result<LocalSendStatus, AppError>;
    fn localsend_set_alias(&self, alias: &str) -> Result<LocalSendStatus, AppError>;
    fn localsend_set_receive_directory(&self, path: &str) -> Result<LocalSendStatus, AppError>;
    fn localsend_start(&self) -> Result<LocalSendStatus, AppError>;
    fn localsend_stop(&self) -> Result<LocalSendStatus, AppError>;
    fn localsend_connect(&self, address: &str, port: u16) -> Result<LocalSendDevice, AppError>;
    fn localsend_send(
        &self,
        device: &LocalSendDevice,
        paths: Vec<String>,
        pin: Option<String>,
    ) -> Result<LocalSendSendResult, AppError>;
    /// 等待用户确认的接收请求；没有则返回 None。
    fn localsend_pending_incoming(&self) -> Option<LocalSendIncomingRequest>;
    /// 确认或拒绝接收请求；`directory` 为空时使用默认接收目录。
    fn localsend_respond_incoming(
        &self,
        id: &str,
        accepted: bool,
        directory: Option<String>,
    ) -> Result<(), AppError>;

    fn airdrop_supported(&self) -> bool;
    fn airdrop_send(&self, paths: Vec<String>) -> Result<(), AppError>;
    /// 菜单栏速递入口是否在运行。
    fn menu_bar_running(&self) -> bool;
    /// 启动菜单栏速递入口；`open_command` 是点击菜单项时执行的命令。
    fn menu_bar_start(&self, open_command: String) -> Result<(), AppError>;
    /// 关闭菜单栏速递入口。
    fn menu_bar_stop(&self) -> Result<(), AppError>;
}

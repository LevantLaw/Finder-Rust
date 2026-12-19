use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub identity: String,
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub device_identifier: Option<String>,
    #[serde(default)]
    pub volume_uuid: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_read_only: bool,
    pub is_external: bool,
    pub is_disk_image: bool,
    pub can_eject: bool,
    pub used_percent: f64,
}

pub trait DiskService: Send + Sync {
    fn list_disks(&self) -> Result<Vec<DiskInfo>, AppError>;
    fn eject(&self, path: &str) -> Result<(), AppError>;
}

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RemoteServiceType {
    Sftp,
    Smb,
    WebDav,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetworkServer {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub service: RemoteServiceType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetworkMountAddress {
    pub service: RemoteServiceType,
    pub host: String,
    pub port: Option<u16>,
    pub share: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MountInfo {
    pub remote: String,
    pub mount_point: String,
    pub service: RemoteServiceType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SftpConnectionRequest {
    pub host: String,
    #[serde(default = "default_sftp_port")]
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub private_key_path: Option<String>,
    #[serde(default)]
    pub key_passphrase: Option<String>,
    /// 已信任的主机密钥 SHA-256 指纹（`SHA256:...` 或十六进制）；首次连接可留空以获取指纹。
    #[serde(default)]
    pub host_key_fingerprint: Option<String>,
}

fn default_sftp_port() -> u16 {
    22
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetworkLocation {
    pub id: String,
    pub name: String,
    pub input: String,
}

pub trait NetworkService: Send + Sync {
    fn parse_mount_address(&self, input: &str) -> Result<NetworkMountAddress, AppError>;
    fn mount(&self, input: &str) -> Result<MountInfo, AppError>;
    fn unmount(&self, mount_point: &str) -> Result<(), AppError>;
    fn list_mounts(&self) -> Vec<MountInfo>;
    fn discover(&self, timeout_ms: u64) -> Vec<NetworkServer>;
    fn sftp_host_fingerprint(&self, request: &SftpConnectionRequest) -> Result<String, AppError>;
    fn sftp_list(
        &self,
        request: &SftpConnectionRequest,
        path: &str,
    ) -> Result<Vec<SftpEntry>, AppError>;
    fn sftp_read(&self, request: &SftpConnectionRequest, path: &str) -> Result<Vec<u8>, AppError>;
    fn sftp_write(
        &self,
        request: &SftpConnectionRequest,
        path: &str,
        data: &[u8],
    ) -> Result<(), AppError>;
    fn list_locations(&self) -> Result<Vec<NetworkLocation>, AppError>;
    fn save_location(&self, location: NetworkLocation) -> Result<Vec<NetworkLocation>, AppError>;
    fn delete_location(&self, id: &str) -> Result<Vec<NetworkLocation>, AppError>;
}

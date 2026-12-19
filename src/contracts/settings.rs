use crate::AppError;

/// 设置与目录偏好的持久化契约。值保持 JSON 字符串。
pub trait SettingsStore: Send + Sync {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError>;
    fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError>;
    fn get_directory_preferences(&self, path: &str) -> Result<Option<String>, AppError>;
    fn save_directory_preferences(&self, path: &str, json: &str) -> Result<(), AppError>;
    fn remove_directory_preferences(&self, path: &str) -> Result<(), AppError>;
}

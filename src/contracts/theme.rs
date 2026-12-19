use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ColorScheme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSettings {
    pub color_scheme: ColorScheme,
}

pub trait ThemeStore: Send + Sync {
    fn get_theme(&self) -> Result<ThemeSettings, AppError>;
    fn save_theme(&self, settings: ThemeSettings) -> Result<ThemeSettings, AppError>;
}

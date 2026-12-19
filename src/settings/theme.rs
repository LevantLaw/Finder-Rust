//! 主题设置：浅色/深色/跟随系统，存到设置库 `theme_settings_v1`。

use std::sync::Arc;

use contracts::{AppError, ColorScheme, ErrorCode, SettingsStore, ThemeSettings, ThemeStore};

const THEME_KEY: &str = "theme_settings_v1";

fn default_theme() -> ThemeSettings {
    ThemeSettings {
        color_scheme: ColorScheme::System,
    }
}

pub struct ThemeManager {
    settings: Arc<dyn SettingsStore>,
}

impl ThemeManager {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self { settings }
    }
}

impl ThemeStore for ThemeManager {
    fn get_theme(&self) -> Result<ThemeSettings, AppError> {
        let raw = self.settings.get_setting(THEME_KEY)?;
        let Some(raw) = raw else {
            return Ok(default_theme());
        };
        Ok(serde_json::from_str::<ThemeSettings>(&raw).unwrap_or_else(|_| default_theme()))
    }

    fn save_theme(&self, settings: ThemeSettings) -> Result<ThemeSettings, AppError> {
        let json = serde_json::to_string(&settings)
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        self.settings.set_setting(THEME_KEY, &json)?;
        Ok(settings)
    }
}

//! 通知（toast）的显示设置：时长与类目开关。
//!
//! 设置键为 `toast_duration`（秒数）与 `toast_file_ops` /
//! `toast_copy_path` / `toast_other`。解析是纯函数，读库在调用方完成。

use std::time::Duration;

use contracts::SettingsStore;

use crate::logic::thumbnail::parse_bool_setting;

/// 一条 toast 的来源类目，决定它是否弹出以及默认时长。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastCategory {
    /// 文件操作（重命名、粘贴、复制/移动/删除任务）。
    FileOp,
    /// 复制路径。
    CopyPath,
    /// 其他提示与错误。
    Other,
}

/// 解析后的通知设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToastSettings {
    /// 所有可撤销提示的显示时长；永久删除的常驻提示不受它影响。
    pub duration: Duration,
    pub file_ops: bool,
    pub copy_path: bool,
    pub other: bool,
}

impl Default for ToastSettings {
    fn default() -> Self {
        Self {
            duration: Duration::from_secs(4),
            file_ops: true,
            copy_path: true,
            other: true,
        }
    }
}

impl ToastSettings {
    /// 该类目的 toast 是否要弹出。
    pub fn enabled(&self, category: ToastCategory) -> bool {
        match category {
            ToastCategory::FileOp => self.file_ops,
            ToastCategory::CopyPath => self.copy_path,
            ToastCategory::Other => self.other,
        }
    }
}

/// 从设置库里读一次通知设置。
pub fn read_settings(store: &dyn SettingsStore) -> ToastSettings {
    let read = |key: &str| store.get_setting(key).ok().flatten();
    let (duration, file_ops, copy_path, other) = (
        read("toast_duration"),
        read("toast_file_ops"),
        read("toast_copy_path"),
        read("toast_other"),
    );
    apply_settings(
        &ToastSettings::default(),
        duration.as_deref(),
        file_ops.as_deref(),
        copy_path.as_deref(),
        other.as_deref(),
    )
}

/// 把四个设置键的原始值应用到 `settings`；缺省或非法值保持原样。
pub fn apply_settings(
    settings: &ToastSettings,
    duration: Option<&str>,
    file_ops: Option<&str>,
    copy_path: Option<&str>,
    other: Option<&str>,
) -> ToastSettings {
    ToastSettings {
        duration: match duration.map(str::trim) {
            Some(text) => text
                .parse::<u64>()
                .ok()
                .filter(|secs| (1..=15).contains(secs))
                .map(Duration::from_secs)
                .unwrap_or(settings.duration),
            None => settings.duration,
        },
        file_ops: parse_bool_setting(file_ops, settings.file_ops),
        copy_path: parse_bool_setting(copy_path, settings.copy_path),
        other: parse_bool_setting(other, settings.other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_duration_and_categories() {
        let defaults = ToastSettings::default();
        assert_eq!(defaults.duration, Duration::from_secs(4));
        let legacy = apply_settings(&defaults, Some("follow"), None, None, None);
        assert_eq!(
            legacy.duration,
            Duration::from_secs(4),
            "old value falls back to the default"
        );
        let six = apply_settings(&defaults, Some("6"), None, None, None);
        assert_eq!(six.duration, Duration::from_secs(6));
        let invalid = apply_settings(&defaults, Some("99"), None, None, None);
        assert_eq!(
            invalid.duration,
            Duration::from_secs(4),
            "out of range stays at the default"
        );

        let off = apply_settings(&defaults, None, Some("false"), Some("0"), Some("TRUE"));
        assert!(!off.enabled(ToastCategory::FileOp));
        assert!(!off.enabled(ToastCategory::CopyPath));
        assert!(off.enabled(ToastCategory::Other));
    }
}

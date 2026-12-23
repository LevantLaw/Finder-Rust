//! macOS 系统权限：无提示探测当前授权状态，并打开对应的系统设置面板。
//!
//! 设置页「文件夹与系统权限」区逐项展示这些结果；点开关只负责跳到系统设置，
//! 不回写任何设置。系统设置深链接是固定常量，不经过 `services.open_url`
//! （那里只放行 http/https）。

use std::path::PathBuf;
use std::process::Command;

/// 逐项列出的系统权限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionKind {
    FullDiskAccess,
    Accessibility,
    Desktop,
    Documents,
    Downloads,
}

impl PermissionKind {
    pub const ALL: [PermissionKind; 5] = [
        PermissionKind::FullDiskAccess,
        PermissionKind::Accessibility,
        PermissionKind::Desktop,
        PermissionKind::Documents,
        PermissionKind::Downloads,
    ];

    /// 界面文案 key（`app/locales/*/app.ftl`）。
    pub fn label_key(self) -> &'static str {
        match self {
            PermissionKind::FullDiskAccess => "permissions.full_disk_access",
            PermissionKind::Accessibility => "permissions.accessibility",
            PermissionKind::Desktop => "permissions.desktop",
            PermissionKind::Documents => "permissions.documents",
            PermissionKind::Downloads => "permissions.downloads",
        }
    }

    /// 系统设置面板的深链接。只用枚举里写死的常量，避免把外部输入拼进命令。
    pub fn settings_url(self) -> &'static str {
        match self {
            PermissionKind::FullDiskAccess => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"
            }
            PermissionKind::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            PermissionKind::Desktop | PermissionKind::Documents | PermissionKind::Downloads => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"
            }
        }
    }

    /// 三个受保护文件夹在用户主目录下的名字。
    fn folder_name(self) -> Option<&'static str> {
        match self {
            PermissionKind::Desktop => Some("Desktop"),
            PermissionKind::Documents => Some("Documents"),
            PermissionKind::Downloads => Some("Downloads"),
            PermissionKind::FullDiskAccess | PermissionKind::Accessibility => None,
        }
    }
}

/// 一项权限的探测结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionState {
    pub kind: PermissionKind,
    pub granted: bool,
}

/// 逐项探测，顺序与 [`PermissionKind::ALL`] 一致。
pub fn probe_all() -> Vec<PermissionState> {
    PermissionKind::ALL
        .iter()
        .map(|&kind| PermissionState {
            kind,
            granted: probe(kind),
        })
        .collect()
}

/// 无提示探测一项权限：完全磁盘访问看能否打开 TCC 数据库，
/// 三个文件夹看能否列目录，辅助功能调系统查询函数。
pub fn probe(kind: PermissionKind) -> bool {
    match kind {
        PermissionKind::FullDiskAccess => {
            std::fs::File::open("/Library/Application Support/com.apple.TCC/TCC.db").is_ok()
        }
        PermissionKind::Accessibility => accessibility_trusted(),
        PermissionKind::Desktop | PermissionKind::Documents | PermissionKind::Downloads => {
            let Some(name) = kind.folder_name() else {
                return false;
            };
            let Some(home) = home_dir() else {
                return false;
            };
            std::fs::read_dir(home.join(name)).is_ok()
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn accessibility_trusted() -> bool {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        /// `Boolean` 在 C 里是 `unsigned char`，非零表示已授权。
        fn AXIsProcessTrusted() -> u8;
    }
    unsafe { AXIsProcessTrusted() != 0 }
}

#[cfg(not(target_os = "macos"))]
fn accessibility_trusted() -> bool {
    false
}

/// 打开这项权限对应的系统设置面板。
pub fn open_settings(kind: PermissionKind) -> Result<(), String> {
    // 测试里置位后只记录请求，不真的拉起系统设置。
    if std::env::var_os("FINDER_RUST_NO_OPEN").is_some() {
        return Ok(());
    }
    Command::new("/usr/bin/open")
        .arg(kind.settings_url())
        .status()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_urls_are_fixed_system_settings_deep_links() {
        for kind in PermissionKind::ALL {
            assert!(
                kind.settings_url().starts_with(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_"
                ),
                "{kind:?}"
            );
            assert!(kind.label_key().starts_with("permissions."), "{kind:?}");
        }
        assert_eq!(
            PermissionKind::Accessibility.settings_url(),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        );
        let labels: std::collections::BTreeSet<_> = PermissionKind::ALL
            .iter()
            .map(|kind| kind.label_key())
            .collect();
        assert_eq!(labels.len(), PermissionKind::ALL.len());
        assert_eq!(probe_all().len(), PermissionKind::ALL.len());
    }
}

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use contracts::{AppError, DeliveryService, ErrorCode, SettingsStore};
use delivery::DeliveryManager;

struct MemSettings(Mutex<Vec<(String, String)>>);

impl SettingsStore for MemSettings {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone()))
    }
    fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        let mut guard = self.0.lock().unwrap();
        guard.retain(|(k, _)| k != key);
        guard.push((key.to_string(), value.to_string()));
        Ok(())
    }
    fn get_directory_preferences(&self, _path: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
    fn save_directory_preferences(&self, _path: &str, _json: &str) -> Result<(), AppError> {
        Ok(())
    }
    fn remove_directory_preferences(&self, _path: &str) -> Result<(), AppError> {
        Ok(())
    }
}

fn script(tag: &str, body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "finder_rust_delivery_bridge_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{tag}.sh"));
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn manager(bridge: Option<PathBuf>, menu_bar: Option<PathBuf>) -> DeliveryManager {
    DeliveryManager::with_helpers(
        Arc::new(MemSettings(Mutex::new(Vec::new()))),
        bridge,
        menu_bar,
    )
}

#[test]
fn airdrop_uses_bridge_and_reports_cancel() {
    let ok = script("airdrop_ok", "echo '{\"result\":\"sent\"}'; exit 0");
    let m = manager(Some(ok), None);
    assert!(m.airdrop_supported());
    assert!(m.airdrop_send(vec!["/tmp/a.txt".into()]).is_ok());

    let cancel = script(
        "airdrop_cancel",
        "echo '{\"result\":\"cancelled\"}'; exit 2",
    );
    let m = manager(Some(cancel), None);
    let err = m.airdrop_send(vec!["/tmp/a.txt".into()]).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);

    let missing = manager(None, None);
    assert!(!missing.airdrop_supported());
    let err = missing.airdrop_send(vec!["/tmp/a.txt".into()]).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
}

#[test]
fn menu_bar_helper_starts_and_stops() {
    let helper = script("menubar", "exec sleep 30");
    let m = manager(None, Some(helper));
    assert!(!m.menu_bar_running());
    m.menu_bar_start("/usr/bin/true".into()).unwrap();
    assert!(m.menu_bar_running());
    m.menu_bar_stop().unwrap();
    assert!(!m.menu_bar_running());

    let missing = manager(None, None);
    let err = missing.menu_bar_start("/usr/bin/true".into()).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
}

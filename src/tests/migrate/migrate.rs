use std::sync::{Arc, Mutex};

use contracts::{AppError, MigrationService, SettingsStore};
use migrate::MigrationManager;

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

fn temp_db(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "finder_rust_migrate_{}_{}",
        std::process::id(),
        tag
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("index.db");
    std::fs::write(&db, b"source-db").unwrap();
    db
}

const SOURCE_SESSION: &str = r#"{"Paths":["/Users/a","/Users/b"],"SelectedIndex":1,"Groups":[],"Preferences":{"1":{"ViewMode":0}}}"#;

#[test]
fn migrate_converts_source_session_with_backup_and_rollback() {
    let db = temp_db("full");
    let settings = Arc::new(MemSettings(Mutex::new(vec![
        (
            "navigation_folder_tabs".to_string(),
            SOURCE_SESSION.to_string(),
        ),
        (
            "git_workspace_repositories".to_string(),
            "[\"/tmp/repo\"]".to_string(),
        ),
    ])));
    let manager =
        MigrationManager::with_db_path(settings.clone() as Arc<dyn SettingsStore>, db.clone());

    let before = manager.status().unwrap();
    assert!(before.needs_migration);
    assert!(!before.migrated);

    let after = manager.migrate().unwrap();
    assert!(after.migrated);
    assert!(!after.needs_migration);
    assert_eq!(after.session_path.as_deref(), Some("/Users/b"));
    assert!(after.migrated_keys.contains(&"session_state".to_string()));
    let backup = std::path::PathBuf::from(after.backup_path.expect("backup path"));
    assert_eq!(std::fs::read(&backup).unwrap(), b"source-db");

    let session = settings.get_setting("session_state").unwrap().unwrap();
    let session: serde_json::Value = serde_json::from_str(&session).unwrap();
    assert_eq!(session["path"], "/Users/b");
    assert_eq!(session["history"]["index"], 1);
    assert_eq!(session["history"]["entries"][0], "/Users/a");
    assert_eq!(session["viewMode"], "grid");

    assert_eq!(
        settings
            .get_setting("git_workspace_repositories")
            .unwrap()
            .unwrap(),
        "[\"/tmp/repo\"]"
    );

    // 重复迁移无副作用。
    let again = manager.migrate().unwrap();
    assert_eq!(again.migrated_at, after.migrated_at);

    let rolled = manager.rollback().unwrap();
    assert!(rolled.rolled_back);
    assert!(!rolled.migrated);
    assert_eq!(settings.get_setting("session_state").unwrap().unwrap(), "");
    assert!(manager.status().unwrap().needs_migration);
}

#[test]
fn migrate_without_source_data_is_noop() {
    let db = temp_db("empty");
    let settings = Arc::new(MemSettings(Mutex::new(Vec::new())));
    let manager = MigrationManager::with_db_path(settings as Arc<dyn SettingsStore>, db.clone());
    let status = manager.migrate().unwrap();
    assert!(!status.migrated);
    assert!(!status.needs_migration);
    assert!(status.backup_path.is_none());
    assert!(!std::path::PathBuf::from(format!("{}.backup", db.display())).exists());
}

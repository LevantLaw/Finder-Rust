use std::fs;
use std::path::PathBuf;

use contracts::SettingsStore;
use settings::{normalize_path, SqliteSettings};

struct TempDb(PathBuf);

impl TempDb {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "finder-rust-settings-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir.join("index.db"))
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

#[test]
fn settings_roundtrip_and_overwrite() {
    let store = SqliteSettings::open_in_memory().unwrap();
    assert_eq!(store.get_setting("session_state").unwrap(), None);
    store
        .set_setting("session_state", "{\"path\":\"/a\"}")
        .unwrap();
    store
        .set_setting("session_state", "{\"path\":\"/b\"}")
        .unwrap();
    assert_eq!(
        store.get_setting("session_state").unwrap().as_deref(),
        Some("{\"path\":\"/b\"}")
    );
}

#[test]
fn directory_preferences_are_normalized() {
    let store = SqliteSettings::open_in_memory().unwrap();
    store
        .save_directory_preferences("/Users/me/", "{\"ViewMode\":1}")
        .unwrap();
    assert_eq!(
        store
            .get_directory_preferences("/Users/me")
            .unwrap()
            .as_deref(),
        Some("{\"ViewMode\":1}")
    );
    assert_eq!(
        store
            .get_directory_preferences("/Users/me/")
            .unwrap()
            .as_deref(),
        Some("{\"ViewMode\":1}")
    );

    store.remove_directory_preferences("/Users/me").unwrap();
    assert_eq!(store.get_directory_preferences("/Users/me").unwrap(), None);
}

#[test]
fn reads_old_database_file_without_migration() {
    let db = TempDb::new("old");
    {
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        conn.execute_batch(
            "CREATE TABLE directory_preferences(path TEXT PRIMARY KEY, preferences TEXT NOT NULL);
             INSERT INTO directory_preferences(path, preferences) VALUES ('/Users/me/Work', '{\"Sort\":1}');",
        )
        .unwrap();
    }

    let store = SqliteSettings::open(&db.0).unwrap();
    assert_eq!(
        store
            .get_directory_preferences("/Users/me/Work")
            .unwrap()
            .as_deref(),
        Some("{\"Sort\":1}")
    );
    store.set_setting("new_key", "v").unwrap();
    assert_eq!(store.get_setting("new_key").unwrap().as_deref(), Some("v"));
}

#[test]
fn normalize_path_keeps_root() {
    assert_eq!(normalize_path("/"), "/");
    assert_eq!(normalize_path("///"), "/");
    assert_eq!(normalize_path("/Users/me///"), "/Users/me");
    assert_eq!(normalize_path(""), "");
}

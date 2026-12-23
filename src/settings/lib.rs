//! 设置与目录偏好的 SQLite 持久化。

pub mod apps;
mod icons_native;
pub mod launch_services;
pub mod shortcuts;
pub mod theme;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use contracts::{AppError, ErrorCode, SettingsStore};
use rusqlite::{params, Connection, OptionalExtension};

/// 默认数据库路径：`~/Library/Application Support/Finder-Rust/index.db`，
/// 可用 `FINDER_RUST_DB_PATH` 覆盖。
pub fn default_db_path() -> PathBuf {
    if let Some(custom) = std::env::var_os("FINDER_RUST_DB_PATH") {
        return PathBuf::from(custom);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library")
        .join("Application Support")
        .join("Finder-Rust")
        .join("index.db")
}

pub struct SqliteSettings {
    conn: Mutex<Connection>,
}

impl SqliteSettings {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(map_err)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, AppError> {
        let conn = Connection::open_in_memory().map_err(map_err)?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS app_settings (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS directory_preferences (
                 path TEXT PRIMARY KEY,
                 preferences TEXT NOT NULL
             );",
        )
        .map_err(map_err)?;
        apps::ensure_open_with_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn with_conn<T>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| AppError::new(ErrorCode::Internal, "settings lock poisoned"))?;
        work(&conn)
    }

    /// 设置数据库的空间占用与回收模式。
    pub fn storage_status_json(&self) -> Result<String, AppError> {
        self.with_conn(|conn| {
            let page_size: i64 = conn
                .query_row("PRAGMA page_size", [], |row| row.get(0))
                .map_err(map_err)?;
            let page_count: i64 = conn
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .map_err(map_err)?;
            let free_pages: i64 = conn
                .query_row("PRAGMA freelist_count", [], |row| row.get(0))
                .map_err(map_err)?;
            let auto_vacuum: i64 = conn
                .query_row("PRAGMA auto_vacuum", [], |row| row.get(0))
                .map_err(map_err)?;
            let total = page_size.saturating_mul(page_count).max(0);
            let free = page_size.saturating_mul(free_pages).max(0);
            Ok(serde_json::json!({
                "totalBytes": total,
                "freeBytes": free,
                "incremental": auto_vacuum == 2,
            })
            .to_string())
        })
    }

    /// 把数据库切换为增量回收模式并压缩一次。
    pub fn optimize_database_json(&self) -> Result<String, AppError> {
        self.with_conn(|conn| {
            let page_size: i64 = conn
                .query_row("PRAGMA page_size", [], |row| row.get(0))
                .map_err(map_err)?;
            let before_pages: i64 = conn
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .map_err(map_err)?;
            let before = page_size.saturating_mul(before_pages).max(0);
            conn.execute_batch(
                "PRAGMA auto_vacuum = INCREMENTAL;
                 VACUUM;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .map_err(map_err)?;
            let after_pages: i64 = conn
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .map_err(map_err)?;
            let auto_vacuum: i64 = conn
                .query_row("PRAGMA auto_vacuum", [], |row| row.get(0))
                .map_err(map_err)?;
            let after = page_size.saturating_mul(after_pages).max(0);
            Ok(serde_json::json!({
                "beforeBytes": before,
                "afterBytes": after,
                "freedBytes": (before - after).max(0),
                "incremental": auto_vacuum == 2,
            })
            .to_string())
        })
    }

    pub fn list_open_with_apps_json(&self) -> Result<String, AppError> {
        self.with_conn(apps::list_open_with)
    }

    pub fn add_open_with_app_json(
        &self,
        bundle_id: &str,
        label: &str,
        is_top_level: bool,
    ) -> Result<String, AppError> {
        self.with_conn(|conn| apps::add_open_with(conn, bundle_id, label, is_top_level))
    }

    pub fn update_open_with_app_json(
        &self,
        id: i64,
        label: Option<&str>,
        is_top_level: Option<bool>,
    ) -> Result<String, AppError> {
        self.with_conn(|conn| apps::update_open_with(conn, id, label, is_top_level))
    }

    pub fn remove_open_with_app_json(&self, id: i64) -> Result<String, AppError> {
        self.with_conn(|conn| apps::remove_open_with(conn, id))
    }
}

/// 规范化路径：去掉末尾斜杠，根路径保留 `/`。
pub fn normalize_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

impl SettingsStore for SqliteSettings {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_err)
        })
    }

    fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(map_err)
        })
    }

    fn get_directory_preferences(&self, path: &str) -> Result<Option<String>, AppError> {
        let normalized = normalize_path(path);
        self.with_conn(|conn| {
            let read = |key: &str| -> Result<Option<String>, AppError> {
                conn.query_row(
                    "SELECT preferences FROM directory_preferences WHERE path = ?1",
                    params![key],
                    |row| row.get(0),
                )
                .optional()
                .map_err(map_err)
            };
            match read(&normalized)? {
                Some(value) => Ok(Some(value)),
                None if normalized != path => read(path),
                None => Ok(None),
            }
        })
    }

    fn save_directory_preferences(&self, path: &str, json: &str) -> Result<(), AppError> {
        let normalized = normalize_path(path);
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO directory_preferences (path, preferences) VALUES (?1, ?2)
                 ON CONFLICT(path) DO UPDATE SET preferences = excluded.preferences",
                params![normalized, json],
            )
            .map_err(map_err)?;
            if normalized != path {
                conn.execute(
                    "DELETE FROM directory_preferences WHERE path = ?1",
                    params![path],
                )
                .map_err(map_err)?;
            }
            Ok(())
        })
    }

    fn remove_directory_preferences(&self, path: &str) -> Result<(), AppError> {
        let normalized = normalize_path(path);
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM directory_preferences WHERE path = ?1",
                params![normalized],
            )
            .map_err(map_err)?;
            if normalized != path {
                conn.execute(
                    "DELETE FROM directory_preferences WHERE path = ?1",
                    params![path],
                )
                .map_err(map_err)?;
            }
            Ok(())
        })
    }
}

fn map_err(err: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Io, err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_status_and_optimize_roundtrip() {
        let store = SqliteSettings::open_in_memory().unwrap();
        let before: serde_json::Value =
            serde_json::from_str(&store.storage_status_json().unwrap()).unwrap();
        assert!(before["totalBytes"].as_i64().unwrap() >= 0);
        assert_eq!(before["incremental"], false);
        let optimized: serde_json::Value =
            serde_json::from_str(&store.optimize_database_json().unwrap()).unwrap();
        assert_eq!(optimized["incremental"], true);
        assert!(optimized["freedBytes"].as_i64().unwrap() >= 0);
    }

    #[test]
    fn open_with_apps_crud_and_seed_defaults() {
        let store = SqliteSettings::open_in_memory().unwrap();
        let initial: serde_json::Value =
            serde_json::from_str(&store.list_open_with_apps_json().unwrap()).unwrap();
        assert!(initial.as_array().unwrap().len() >= 2);
        let updated: serde_json::Value = serde_json::from_str(
            &store
                .add_open_with_app_json("com.example.demo", "Demo", true)
                .unwrap(),
        )
        .unwrap();
        let added = updated
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["bundleId"] == "com.example.demo")
            .unwrap();
        let id = added["id"].as_i64().unwrap();
        assert_eq!(added["isTopLevel"], true);
        let moved: serde_json::Value = serde_json::from_str(
            &store
                .update_open_with_app_json(id, Some("Demo 2"), Some(false))
                .unwrap(),
        )
        .unwrap();
        let item = moved
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["bundleId"] == "com.example.demo")
            .unwrap();
        assert_eq!(item["label"], "Demo 2");
        assert_eq!(item["isTopLevel"], false);
        let removed: serde_json::Value =
            serde_json::from_str(&store.remove_open_with_app_json(id).unwrap()).unwrap();
        assert!(removed
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["bundleId"] != "com.example.demo"));
    }
}

//! 数据迁移：备份数据库、把已有设置键与会话快照转成当前格式，可回退。
//!
//! 已有数据与当前版本共用 `index.db` 与 `app_settings` 表，所以大多数字段直接可用；
//! 这里只转换格式不同的键：`navigation_folder_tabs` → `session_state`。
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{AppError, ErrorCode, MigrationService, MigrationStatus, SettingsStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const RECORD_KEY: &str = "migration_record_v1";
const ROLLED_BACK_KEY: &str = "migration_rolled_back_v1";
const SOURCE_SESSION_KEY: &str = "navigation_folder_tabs";
const SESSION_KEY: &str = "session_state";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyChange {
    key: String,
    before: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MigrationRecord {
    backup_path: Option<String>,
    migrated_at: i64,
    changes: Vec<KeyChange>,
    migrated_keys: Vec<String>,
    session_path: Option<String>,
}

pub struct MigrationManager {
    settings: Arc<dyn SettingsStore>,
    db_path: PathBuf,
}

impl MigrationManager {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self {
            settings,
            db_path: default_db_path(),
        }
    }

    pub fn with_db_path(settings: Arc<dyn SettingsStore>, db_path: PathBuf) -> Self {
        Self { settings, db_path }
    }

    fn record(&self) -> Option<MigrationRecord> {
        self.settings
            .get_setting(RECORD_KEY)
            .ok()
            .flatten()
            .filter(|raw| !raw.is_empty())
            .and_then(|raw| serde_json::from_str(&raw).ok())
    }

    fn build_status(&self) -> Result<MigrationStatus, AppError> {
        let record = self.record();
        let source_session = self.settings.get_setting(SOURCE_SESSION_KEY)?;
        let needs_migration = record.is_none()
            && source_session
                .as_deref()
                .is_some_and(|raw| parse_source_session(raw).is_some());
        let rolled_back = record.is_none()
            && self
                .settings
                .get_setting(ROLLED_BACK_KEY)?
                .is_some_and(|value| !value.is_empty());
        Ok(MigrationStatus {
            needs_migration,
            migrated: record.is_some(),
            rolled_back,
            backup_path: record.as_ref().and_then(|r| r.backup_path.clone()),
            migrated_at: record.as_ref().map(|r| r.migrated_at),
            migrated_keys: record.map(|r| r.migrated_keys).unwrap_or_default(),
            session_path: self
                .settings
                .get_setting(SESSION_KEY)?
                .filter(|raw| !raw.is_empty())
                .and_then(|raw| parse_session_path(&raw)),
        })
    }
}

impl MigrationService for MigrationManager {
    fn status(&self) -> Result<MigrationStatus, AppError> {
        self.build_status()
    }

    fn migrate(&self) -> Result<MigrationStatus, AppError> {
        if self.record().is_some() {
            return self.build_status();
        }
        let has_source_session = self
            .settings
            .get_setting(SOURCE_SESSION_KEY)?
            .is_some_and(|raw| parse_source_session(&raw).is_some());
        if !has_source_session {
            return self.build_status();
        }
        let now = now_secs();
        let backup_path = backup_database(&self.db_path, now)?;
        let mut changes = Vec::new();
        let mut migrated_keys = Vec::new();
        let mut session_path = None;

        if let Some(raw) = self.settings.get_setting(SOURCE_SESSION_KEY)? {
            if let Some(session) = parse_source_session(&raw) {
                if self.settings.get_setting(SESSION_KEY)?.is_none() {
                    let before = None;
                    self.settings.set_setting(SESSION_KEY, &session.json)?;
                    changes.push(KeyChange {
                        key: SESSION_KEY.to_string(),
                        before,
                    });
                    migrated_keys.push(SESSION_KEY.to_string());
                    session_path = Some(session.path);
                }
            }
        }

        let record = MigrationRecord {
            backup_path: backup_path.map(|p| p.to_string_lossy().into_owned()),
            migrated_at: now,
            changes,
            migrated_keys: migrated_keys.clone(),
            session_path: session_path.clone(),
        };
        let encoded = serde_json::to_string(&record)
            .map_err(|e| AppError::new(ErrorCode::Internal, format!("迁移记录无法保存: {e}")))?;
        self.settings.set_setting(RECORD_KEY, &encoded)?;
        self.settings.set_setting(ROLLED_BACK_KEY, "")?;
        self.build_status()
    }

    fn rollback(&self) -> Result<MigrationStatus, AppError> {
        let Some(record) = self.record() else {
            return self.build_status();
        };
        for change in record.changes.iter().rev() {
            match &change.before {
                Some(value) => self.settings.set_setting(&change.key, value)?,
                None => self.settings.set_setting(&change.key, "")?,
            }
        }
        // 新增键没有迁移前的值：写空串让前端视为缺失；同时清掉迁移记录。
        for change in &record.changes {
            if change.before.is_none() {
                self.settings.set_setting(&change.key, "")?;
            }
        }
        self.settings.set_setting(RECORD_KEY, "")?;
        self.settings
            .set_setting(ROLLED_BACK_KEY, &now_secs().to_string())?;
        self.build_status()
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn default_db_path() -> PathBuf {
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

fn backup_database(db_path: &Path, stamp: i64) -> Result<Option<PathBuf>, AppError> {
    if !db_path.is_file() {
        return Ok(None);
    }
    let backup = PathBuf::from(format!("{}.backup-{stamp}", db_path.display()));
    fs::copy(db_path, &backup)?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", db_path.display()));
        if sidecar.is_file() {
            let target = PathBuf::from(format!("{}{suffix}", backup.display()));
            fs::copy(&sidecar, target)?;
        }
    }
    Ok(Some(backup))
}

fn get_ci<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let object = value.as_object()?;
    object
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
}

struct SourceSession {
    path: String,
    json: String,
}

fn view_mode_name(value: Option<&Value>) -> &'static str {
    match value {
        Some(Value::Number(n)) if n.as_i64() == Some(0) => "grid",
        Some(Value::Number(n)) if n.as_i64() == Some(1) => "list",
        Some(Value::String(s)) => match s.to_ascii_lowercase().as_str() {
            "grid" => "grid",
            "tree" => "tree",
            "columns" => "columns",
            "gallery" => "gallery",
            _ => "list",
        },
        _ => "list",
    }
}

fn parse_source_session(raw: &str) -> Option<SourceSession> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let paths: Vec<String> = get_ci(&value, "Paths")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .filter(|path| path.starts_with('/') && !path.contains('\0'))
        .collect();
    if paths.is_empty() {
        return None;
    }
    let raw_index = get_ci(&value, "SelectedIndex")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let index = if raw_index >= 0 && (raw_index as usize) < paths.len() {
        raw_index as usize
    } else {
        0
    };
    let view_mode = get_ci(&value, "Preferences")
        .and_then(|prefs| {
            prefs
                .as_object()?
                .iter()
                .find(|(key, _)| key.parse::<usize>().ok() == Some(index))
                .map(|(_, pref)| pref)
        })
        .and_then(|pref| get_ci(pref, "ViewMode"))
        .map_or("list", |v| view_mode_name(Some(v)));
    let session = serde_json::json!({
        "path": paths[index],
        "history": { "entries": paths, "index": index },
        "recent": paths,
        "viewMode": view_mode,
    });
    Some(SourceSession {
        path: paths[index].clone(),
        json: session.to_string(),
    })
}

fn parse_session_path(raw: &str) -> Option<String> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let path = value.get("path")?.as_str()?;
    (!path.is_empty()).then(|| path.to_string())
}

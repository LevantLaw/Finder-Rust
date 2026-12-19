//! 设置页辅助能力：数据库空间状态与优化、已安装应用枚举、打开方式配置表。
//!
//! 所有返回值都以 JSON 字符串交给前端，避免为一次性页面数据改动 `contracts`。

use std::path::{Path, PathBuf};

use contracts::{AppError, ErrorCode};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use crate::launch_services;

const OPEN_WITH_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS open_with_apps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    bundle_id TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    is_top_level INTEGER NOT NULL DEFAULT 1,
    sort_order INTEGER NOT NULL DEFAULT 0,
    icon_base64 TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
)";

/// 首次建表时写入默认项：内置动作置顶，常见编辑器收进子菜单。
const OPEN_WITH_SEEDS: &[(&str, &str, bool, i64)] = &[
    (
        "fkfinder.builtin.reveal-in-finder",
        "在 Finder 中显示",
        true,
        0,
    ),
    ("fkfinder.builtin.open-in-terminal", "在终端中打开", true, 1),
    ("com.microsoft.VSCode", "VS Code", false, 2),
    ("com.todesktop.230313mzl4w4u92", "Cursor", false, 3),
    ("dev.kiro.desktop", "Kiro", false, 4),
    ("com.qoder.ide", "Qoder", false, 5),
];

pub(crate) fn ensure_open_with_schema(conn: &rusqlite::Connection) -> Result<(), AppError> {
    let existed: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'open_with_apps'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(map_err)?;
    conn.execute_batch(OPEN_WITH_SCHEMA).map_err(map_err)?;
    if existed.is_some() {
        return Ok(());
    }
    for (bundle_id, label, is_top_level, sort_order) in OPEN_WITH_SEEDS {
        conn.execute(
            "INSERT OR IGNORE INTO open_with_apps (bundle_id, label, is_top_level, sort_order)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                bundle_id,
                label,
                if *is_top_level { 1 } else { 0 },
                sort_order
            ],
        )
        .map_err(map_err)?;
    }
    Ok(())
}

pub(crate) fn list_open_with(conn: &rusqlite::Connection) -> Result<String, AppError> {
    struct Row {
        id: i64,
        bundle_id: String,
        label: String,
        is_top_level: bool,
        sort_order: i64,
        icon_base64: Option<String>,
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, bundle_id, label, is_top_level, sort_order, icon_base64
             FROM open_with_apps ORDER BY sort_order, id",
        )
        .map_err(map_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Row {
                id: row.get(0)?,
                bundle_id: row.get(1)?,
                label: row.get(2)?,
                is_top_level: row.get::<_, i64>(3)? != 0,
                sort_order: row.get(4)?,
                icon_base64: row.get(5)?,
            })
        })
        .map_err(map_err)?;
    let mut list = Vec::new();
    for row in rows {
        list.push(row.map_err(map_err)?);
    }
    let missing: Vec<String> = list
        .iter()
        .filter(|row| row.icon_base64.is_none())
        .map(|row| icon_lookup_bundle(&row.bundle_id).to_owned())
        .collect();
    let resolved = launch_services::bundle_infos(&missing);
    for row in &mut list {
        if row.icon_base64.is_some() {
            continue;
        }
        let lookup = icon_lookup_bundle(&row.bundle_id);
        let Some(icon) = resolved
            .get(lookup)
            .and_then(|info| info.get("iconBase64"))
            .and_then(Value::as_str)
            .filter(|icon| !icon.is_empty())
        else {
            continue;
        };
        conn.execute(
            "UPDATE open_with_apps SET icon_base64 = ?1 WHERE id = ?2 AND icon_base64 IS NULL",
            params![icon, row.id],
        )
        .map_err(map_err)?;
        row.icon_base64 = Some(icon.to_owned());
    }
    let payload: Vec<Value> = list
        .into_iter()
        .map(|row| {
            json!({
                "id": row.id,
                "bundleId": row.bundle_id,
                "label": row.label,
                "isTopLevel": row.is_top_level,
                "sortOrder": row.sort_order,
                "iconBase64": row.icon_base64,
            })
        })
        .collect();
    Ok(Value::Array(payload).to_string())
}

/// 内置动作没有真实 bundle，补图标时借用 Finder / 终端的应用图标。
fn icon_lookup_bundle(bundle_id: &str) -> &str {
    match bundle_id {
        "fkfinder.builtin.reveal-in-finder" => "com.apple.finder",
        "fkfinder.builtin.open-in-terminal" => "com.apple.Terminal",
        other => other,
    }
}

pub(crate) fn add_open_with(
    conn: &rusqlite::Connection,
    bundle_id: &str,
    label: &str,
    is_top_level: bool,
) -> Result<String, AppError> {
    let bundle_id = bundle_id.trim();
    let label = label.trim();
    if bundle_id.is_empty() || label.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "应用标识和名称不能为空",
        ));
    }
    let next_order: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM open_with_apps",
            [],
            |row| row.get(0),
        )
        .map_err(map_err)?;
    conn.execute(
        "INSERT INTO open_with_apps (bundle_id, label, is_top_level, sort_order)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(bundle_id) DO UPDATE SET label = excluded.label,
             is_top_level = excluded.is_top_level",
        params![
            bundle_id,
            label,
            if is_top_level { 1 } else { 0 },
            next_order
        ],
    )
    .map_err(map_err)?;
    list_open_with(conn)
}

pub(crate) fn update_open_with(
    conn: &rusqlite::Connection,
    id: i64,
    label: Option<&str>,
    is_top_level: Option<bool>,
) -> Result<String, AppError> {
    conn.execute(
        "UPDATE open_with_apps
         SET label = COALESCE(?1, label), is_top_level = COALESCE(?2, is_top_level)
         WHERE id = ?3",
        params![label, is_top_level.map(|v| if v { 1 } else { 0 }), id],
    )
    .map_err(map_err)?;
    list_open_with(conn)
}

pub(crate) fn remove_open_with(conn: &rusqlite::Connection, id: i64) -> Result<String, AppError> {
    conn.execute("DELETE FROM open_with_apps WHERE id = ?1", params![id])
        .map_err(map_err)?;
    list_open_with(conn)
}

/// 读取 `.app` 包内的应用标识与显示名称。
pub fn app_identity(path: &Path) -> Option<(String, String)> {
    read_app_bundle(path).map(|(bundle_id, name, _)| (bundle_id, name))
}

/// 扫描常见应用目录，返回 `[{ bundleId, name, path, iconBase64? }]` 的 JSON。
pub fn installed_apps_json(include_icons: bool) -> String {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let roots = [
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        home.join("Applications"),
    ];
    let apps = discover_apps(&roots);
    let icons = if include_icons {
        let paths: Vec<String> = apps.iter().map(|app| app.2.clone()).collect();
        launch_services::icons_for_paths(&paths)
    } else {
        Vec::new()
    };
    let list: Vec<Value> = apps
        .into_iter()
        .enumerate()
        .map(|(index, (bundle_id, name, path))| {
            let icon = icons
                .get(index)
                .cloned()
                .flatten()
                .filter(|icon| !icon.is_empty());
            json!({ "bundleId": bundle_id, "name": name, "path": path, "iconBase64": icon })
        })
        .collect();
    Value::Array(list).to_string()
}

pub fn discover_apps_json(roots: &[PathBuf]) -> String {
    let apps = discover_apps(roots);
    let list: Vec<Value> = apps
        .into_iter()
        .map(|(bundle_id, name, path)| json!({ "bundleId": bundle_id, "name": name, "path": path }))
        .collect();
    Value::Array(list).to_string()
}

fn discover_apps(roots: &[PathBuf]) -> Vec<(String, String, String)> {
    let mut apps: Vec<(String, String, String)> = Vec::new();
    for root in roots {
        scan_dir(root, 0, &mut apps);
    }
    apps.sort_by_key(|a| a.1.to_lowercase());
    apps.dedup_by(|a, b| a.0 == b.0);
    apps
}

fn scan_dir(dir: &Path, depth: u8, out: &mut Vec<(String, String, String)>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".app") {
            if let Some(app) = read_app_bundle(&path) {
                out.push(app);
            }
        } else if !name.starts_with('.') {
            scan_dir(&path, depth + 1, out);
        }
    }
}

fn read_app_bundle(path: &Path) -> Option<(String, String, String)> {
    let plist = path.join("Contents/Info.plist");
    let raw = std::fs::read(&plist).ok()?;
    let fallback_name = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    let (bundle_id, display, bundle_name) = if raw.starts_with(b"bplist") {
        let parsed = parse_binary_plist(&plist)?;
        let text = |key: &str| parsed.get(key).and_then(Value::as_str).map(str::to_owned);
        (
            text("CFBundleIdentifier")?,
            text("CFBundleDisplayName"),
            text("CFBundleName"),
        )
    } else {
        let text = String::from_utf8_lossy(&raw);
        (
            plist_string(&text, "CFBundleIdentifier")?,
            plist_string(&text, "CFBundleDisplayName"),
            plist_string(&text, "CFBundleName"),
        )
    };
    let name = display
        .filter(|s| !s.trim().is_empty())
        .or_else(|| bundle_name.filter(|s| !s.trim().is_empty()))
        .unwrap_or(fallback_name);
    Some((bundle_id, name, path.to_string_lossy().into_owned()))
}

fn parse_binary_plist(path: &Path) -> Option<Value> {
    let output = std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

/// 从 XML plist 里取 `<key>key</key>` 后面的 `<string>值</string>`。
fn plist_string(xml: &str, key: &str) -> Option<String> {
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)? + needle.len();
    let rest = &xml[start..];
    let open = rest.find("<string>")? + "<string>".len();
    let close = rest[open..].find("</string>")?;
    let value = rest[open..open + close].trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn map_err(err: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Io, err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "finder-rust-settings-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discovers_apps_from_xml_info_plist() {
        let root = temp_dir("apps");
        let app = root.join("Demo.app/Contents");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            app.join("Info.plist"),
            r#"<?xml version="1.0"?><plist version="1.0"><dict>
            <key>CFBundleIdentifier</key><string>com.example.demo</string>
            <key>CFBundleDisplayName</key><string>Demo App</string>
            </dict></plist>"#,
        )
        .unwrap();
        let json = discover_apps_json(std::slice::from_ref(&root));
        let parsed: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed[0]["bundleId"], "com.example.demo");
        assert_eq!(parsed[0]["name"], "Demo App");
        std::fs::remove_dir_all(root).ok();
    }
}

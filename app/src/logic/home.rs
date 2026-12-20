//! 主页纯逻辑：模块开关读写、收件箱过滤、路径与相对时间格式化。
//! 对应 `apps/src/features/home/home-model.ts`。

use std::collections::{BTreeSet, HashSet};

use super::json::{self, JsonValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeModuleId {
    Storage,
    Workspaces,
    Inbox,
    Collections,
}

pub const HOME_MODULE_IDS: [HomeModuleId; 4] = [
    HomeModuleId::Storage,
    HomeModuleId::Workspaces,
    HomeModuleId::Inbox,
    HomeModuleId::Collections,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionViewMode {
    List,
    Grid,
}

impl CollectionViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            CollectionViewMode::List => "list",
            CollectionViewMode::Grid => "grid",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxFilter {
    All,
    Downloads,
    Edited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomePrefs {
    pub show_storage: bool,
    pub show_workspaces: bool,
    pub show_inbox: bool,
    pub show_collections: bool,
    pub collection_view_mode: CollectionViewMode,
}

pub const HOME_SECTIONS_KEY: &str = "home_modules_v1";

pub fn default_home_prefs() -> HomePrefs {
    HomePrefs {
        show_storage: true,
        show_workspaces: true,
        show_inbox: true,
        show_collections: true,
        collection_view_mode: CollectionViewMode::List,
    }
}

impl Default for HomePrefs {
    fn default() -> Self {
        default_home_prefs()
    }
}

fn read_bool(value: Option<&JsonValue>, fallback: bool) -> bool {
    value.and_then(JsonValue::as_bool).unwrap_or(fallback)
}

fn pick<'a>(
    obj: &'a std::collections::BTreeMap<String, JsonValue>,
    keys: &[&str],
) -> Option<&'a JsonValue> {
    for key in keys {
        if let Some(value) = obj.get(*key) {
            return Some(value);
        }
    }
    None
}

/// 兼容对象格式（ShowStorage 等 PascalCase）与早期数组格式；损坏时回退默认值。
pub fn parse_home_prefs(raw: Option<&str>) -> HomePrefs {
    let Some(raw) = raw else {
        return default_home_prefs();
    };
    if raw.is_empty() {
        return default_home_prefs();
    }
    let Some(value) = json::parse(raw) else {
        return default_home_prefs();
    };
    if let Some(items) = value.as_array() {
        let ids: BTreeSet<&str> = items.iter().filter_map(JsonValue::as_str).collect();
        return HomePrefs {
            show_storage: ids.contains("storage"),
            show_workspaces: ids.contains("workspaces"),
            show_inbox: ids.contains("inbox"),
            show_collections: ids.contains("collections"),
            collection_view_mode: CollectionViewMode::List,
        };
    }
    let Some(obj) = value.as_object() else {
        return default_home_prefs();
    };
    let defaults = default_home_prefs();
    let mode = pick(obj, &["CollectionViewMode", "collectionViewMode"])
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_lowercase();
    HomePrefs {
        show_storage: read_bool(
            pick(obj, &["ShowStorage", "showStorage"]),
            defaults.show_storage,
        ),
        show_workspaces: read_bool(
            pick(obj, &["ShowWorkspaces", "showWorkspaces"]),
            defaults.show_workspaces,
        ),
        show_inbox: read_bool(pick(obj, &["ShowInbox", "showInbox"]), defaults.show_inbox),
        show_collections: read_bool(
            pick(obj, &["ShowCollections", "showCollections"]),
            defaults.show_collections,
        ),
        collection_view_mode: if mode == "grid" {
            CollectionViewMode::Grid
        } else {
            CollectionViewMode::List
        },
    }
}

/// 写回同结构的对象，保持字段格式稳定。
pub fn serialize_home_prefs(prefs: &HomePrefs) -> String {
    format!(
        "{{\"ShowStorage\":{},\"ShowWorkspaces\":{},\"ShowInbox\":{},\"ShowCollections\":{},\"CollectionViewMode\":{}}}",
        prefs.show_storage,
        prefs.show_workspaces,
        prefs.show_inbox,
        prefs.show_collections,
        json::quote(prefs.collection_view_mode.as_str()),
    )
}

pub fn toggle_home_module(prefs: &HomePrefs, id: HomeModuleId) -> HomePrefs {
    let mut next = prefs.clone();
    match id {
        HomeModuleId::Storage => next.show_storage = !next.show_storage,
        HomeModuleId::Workspaces => next.show_workspaces = !next.show_workspaces,
        HomeModuleId::Inbox => next.show_inbox = !next.show_inbox,
        HomeModuleId::Collections => next.show_collections = !next.show_collections,
    }
    next
}

pub fn is_module_visible(prefs: &HomePrefs, id: HomeModuleId) -> bool {
    match id {
        HomeModuleId::Storage => prefs.show_storage,
        HomeModuleId::Workspaces => prefs.show_workspaces,
        HomeModuleId::Inbox => prefs.show_inbox,
        HomeModuleId::Collections => prefs.show_collections,
    }
}

pub fn all_modules_hidden(prefs: &HomePrefs) -> bool {
    HOME_MODULE_IDS
        .iter()
        .all(|id| !is_module_visible(prefs, *id))
}

pub fn with_collection_view_mode(prefs: &HomePrefs, mode: CollectionViewMode) -> HomePrefs {
    if prefs.collection_view_mode == mode {
        return prefs.clone();
    }
    let mut next = prefs.clone();
    next.collection_view_mode = mode;
    next
}

/// 路径位于下载目录之下（不含下载目录本身）。
///
/// 取舍说明：`isDownloadsPath` 按父路径段是否等于 `downloads`（忽略大小写）判断，
/// 测试夹具里的下载目录是 `Downloads`，两者本来就一致；移植时保留大小写不敏感
/// 比较，并把用例路径段统一写成 `Downloads`。
pub fn is_downloads_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() <= 1 {
        return false;
    }
    parts[..parts.len() - 1]
        .iter()
        .any(|part| part.to_lowercase() == "downloads")
}

pub fn filter_inbox_paths<P: AsRef<str>>(paths: &[P], filter: InboxFilter) -> Vec<String> {
    match filter {
        InboxFilter::Downloads => paths
            .iter()
            .map(AsRef::as_ref)
            .filter(|path| is_downloads_path(path))
            .map(str::to_owned)
            .collect(),
        InboxFilter::Edited => paths
            .iter()
            .map(AsRef::as_ref)
            .filter(|path| !is_downloads_path(path))
            .map(str::to_owned)
            .collect(),
        InboxFilter::All => paths.iter().map(|path| path.as_ref().to_owned()).collect(),
    }
}

pub fn basename(path: &str) -> String {
    path.split('/')
        .rfind(|part| !part.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "/".to_owned())
}

pub fn parent_directory(path: &str) -> String {
    let trimmed = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };
    if trimmed == "/" {
        return "/".to_owned();
    }
    match trimmed.rfind('/') {
        Some(index) if index > 0 => trimmed[..index].to_owned(),
        _ => "/".to_owned(),
    }
}

/// 格式化父目录路径：家目录下显示为 ~ 开头。
pub fn format_parent_path(full_path: &str, home_dir: Option<&str>) -> String {
    if full_path.trim().is_empty() {
        return String::new();
    }
    let parent = parent_directory(full_path);
    let Some(home_dir) = home_dir.filter(|value| !value.is_empty()) else {
        return parent;
    };
    let home = if home_dir.len() > 1 {
        home_dir.trim_end_matches('/')
    } else {
        home_dir
    };
    if parent == home {
        return "~".to_owned();
    }
    let prefix = format!("{home}/");
    if parent.starts_with(&prefix) {
        return format!("~{}", &parent[home.len()..]);
    }
    parent
}

/// 合并常用目录来源并去重，保持来源优先级。
pub fn build_frequent_folders<S: AsRef<str>>(
    sources: &[Vec<S>],
    excluded: &HashSet<String>,
    limit: usize,
) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for list in sources {
        for path in list {
            let path = path.as_ref();
            if path.is_empty() || seen.contains(path) || excluded.contains(path) {
                continue;
            }
            seen.insert(path.to_owned());
            result.push(path.to_owned());
            if result.len() >= limit {
                return result;
            }
        }
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelativeTime {
    None,
    Key { key: &'static str, args: Vec<i64> },
    Text(String),
}

/// 格式化添加时间：最近添加 / N 分钟前 / N 小时前 / N 天前 / 日期。
///
/// 日期部分默认按 UTC 输出；需要本地日期时调用 `format_added_time_with_offset`
/// 传入时区偏移（分钟），不依赖系统时区库。
pub fn format_added_time(ms: Option<i64>, now: i64) -> RelativeTime {
    format_added_time_with_offset(ms, now, 0)
}

pub fn format_added_time_with_offset(
    ms: Option<i64>,
    now: i64,
    offset_minutes: i64,
) -> RelativeTime {
    let Some(ms) = ms else {
        return RelativeTime::None;
    };
    if ms <= 0 {
        return RelativeTime::None;
    }
    let elapsed = now - ms;
    if elapsed < 60_000 {
        return RelativeTime::Key {
            key: "ui.615",
            args: Vec::new(),
        };
    }
    if elapsed < 3_600_000 {
        return RelativeTime::Key {
            key: "ui.616",
            args: vec![elapsed.div_euclid(60_000)],
        };
    }
    if elapsed < 86_400_000 {
        return RelativeTime::Key {
            key: "ui.617",
            args: vec![elapsed.div_euclid(3_600_000)],
        };
    }
    if elapsed < 7 * 86_400_000 {
        return RelativeTime::Key {
            key: "ui.618",
            args: vec![elapsed.div_euclid(86_400_000)],
        };
    }
    let local_ms = ms + offset_minutes * 60_000;
    let days = local_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    RelativeTime::Text(format!("{year}-{month:02}-{day:02}"))
}

/// 把自 1970-01-01 起的天数转成公历年月日（Howard Hinnant 算法）。
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_home_prefs_pascal_and_view_mode() {
        let raw = r#"{"ShowStorage":false,"ShowWorkspaces":true,"ShowInbox":false,"ShowCollections":true,"CollectionViewMode":"GRID"}"#;
        assert_eq!(
            parse_home_prefs(Some(raw)),
            HomePrefs {
                show_storage: false,
                show_workspaces: true,
                show_inbox: false,
                show_collections: true,
                collection_view_mode: CollectionViewMode::Grid,
            }
        );
    }

    #[test]
    fn parse_home_prefs_legacy_array_and_corrupt() {
        assert_eq!(
            parse_home_prefs(Some(r#"["storage","collections"]"#)),
            HomePrefs {
                show_storage: true,
                show_workspaces: false,
                show_inbox: false,
                show_collections: true,
                collection_view_mode: CollectionViewMode::List,
            }
        );
        assert_eq!(parse_home_prefs(None), default_home_prefs());
        assert_eq!(parse_home_prefs(Some("{oops")), default_home_prefs());
        assert_eq!(parse_home_prefs(Some("42")), default_home_prefs());
    }

    #[test]
    fn serialize_home_prefs_roundtrip() {
        let prefs = HomePrefs {
            show_storage: false,
            show_workspaces: true,
            show_inbox: false,
            show_collections: true,
            collection_view_mode: CollectionViewMode::Grid,
        };
        let raw = serialize_home_prefs(&prefs);
        let parsed = json::parse(&raw).unwrap();
        let obj = parsed.as_object().unwrap();
        assert_eq!(obj.get("ShowStorage"), Some(&JsonValue::Bool(false)));
        assert_eq!(obj.get("ShowWorkspaces"), Some(&JsonValue::Bool(true)));
        assert_eq!(obj.get("ShowInbox"), Some(&JsonValue::Bool(false)));
        assert_eq!(obj.get("ShowCollections"), Some(&JsonValue::Bool(true)));
        assert_eq!(
            obj.get("CollectionViewMode"),
            Some(&JsonValue::String("grid".to_owned()))
        );
        assert_eq!(parse_home_prefs(Some(&raw)), prefs);
    }

    #[test]
    fn toggle_home_module_and_all_hidden() {
        let mut prefs = default_home_prefs();
        prefs = toggle_home_module(&prefs, HomeModuleId::Storage);
        prefs = toggle_home_module(&prefs, HomeModuleId::Workspaces);
        prefs = toggle_home_module(&prefs, HomeModuleId::Inbox);
        prefs = toggle_home_module(&prefs, HomeModuleId::Collections);
        assert!(all_modules_hidden(&prefs));
        assert!(!all_modules_hidden(&default_home_prefs()));
        assert_eq!(
            with_collection_view_mode(&prefs, CollectionViewMode::Grid).collection_view_mode,
            CollectionViewMode::Grid
        );
    }

    #[test]
    fn filter_inbox_paths_downloads_and_edited() {
        let paths = [
            "/Users/me/Downloads/a.pdf",
            "/Users/me/Downloads/Sub/b.zip",
            "/Users/me/Documents/c.txt",
        ];
        assert_eq!(filter_inbox_paths(&paths, InboxFilter::All), paths);
        assert_eq!(
            filter_inbox_paths(&paths, InboxFilter::Downloads),
            vec!["/Users/me/Downloads/a.pdf", "/Users/me/Downloads/Sub/b.zip"]
        );
        assert_eq!(
            filter_inbox_paths(&paths, InboxFilter::Edited),
            vec!["/Users/me/Documents/c.txt"]
        );
    }

    #[test]
    fn format_parent_path_under_home() {
        assert_eq!(
            format_parent_path("/Users/me/Documents/a.txt", Some("/Users/me")),
            "~/Documents"
        );
        assert_eq!(
            format_parent_path("/Users/me/a.txt", Some("/Users/me")),
            "~"
        );
        assert_eq!(
            format_parent_path("/Volumes/Data/a.txt", Some("/Users/me")),
            "/Volumes/Data"
        );
        assert_eq!(format_parent_path("/a.txt", Some("")), "/");
    }

    #[test]
    fn build_frequent_folders_dedupes_excludes_limits() {
        let sources = vec![vec!["/a", "/b", "/a"], vec!["/c", "/b", "/d"]];
        let excluded: HashSet<String> = ["/b".to_owned()].into_iter().collect();
        assert_eq!(
            build_frequent_folders(&sources, &excluded, 3),
            vec!["/a", "/c", "/d"]
        );
    }

    #[test]
    fn format_added_time_relative_and_date() {
        let now = 1_800_000_000_000_i64;
        assert_eq!(
            format_added_time(Some(now - 10_000), now),
            RelativeTime::Key {
                key: "ui.615",
                args: Vec::new(),
            }
        );
        assert_eq!(
            format_added_time(Some(now - 5 * 60_000), now),
            RelativeTime::Key {
                key: "ui.616",
                args: vec![5],
            }
        );
        assert_eq!(
            format_added_time(Some(now - 3 * 3_600_000), now),
            RelativeTime::Key {
                key: "ui.617",
                args: vec![3],
            }
        );
        assert_eq!(
            format_added_time(Some(now - 2 * 86_400_000), now),
            RelativeTime::Key {
                key: "ui.618",
                args: vec![2],
            }
        );
        assert!(matches!(
            format_added_time(Some(now - 30 * 86_400_000), now),
            RelativeTime::Text(_)
        ));
        // 固定时间戳的 UTC 日期：1700000000000 ms = 2023-11-14。
        assert_eq!(
            format_added_time(Some(1_700_000_000_000), 1_700_000_000_000 + 30 * 86_400_000),
            RelativeTime::Text("2023-11-14".to_owned())
        );
    }
}

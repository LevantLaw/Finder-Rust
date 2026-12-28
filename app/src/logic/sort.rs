//! 文件列表的排序、过滤与分组规则（对应 TS 的 file-list/sort.ts）。
//!
//! 字符串比较说明：
//! - TS 的 `String.prototype.toLowerCase()` + `<` 按 UTF-16 码元比较；这里先转小写，
//!   再按 UTF-16 码元比较，保持与 JS 序数比较一致（普通 ASCII 与 UTF-8 字节序相同，
//!   但对增补平面字符会与 Rust 默认的 UTF-8 字节序不同）。
//! - 扩展名与路径切片都按 ASCII 字符 `.`、`/` 定位，Rust 的字节下标与 TS 的 UTF-16
//!   下标在切点处都落在字符边界，结果一致；但 `name.len()` 之类长度语义不同，代码中未使用。

use std::cmp::Ordering;
use std::collections::HashMap;

use super::format::{local_date_parts, local_midnight_ms};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// 文件列表条目中排序/分组需要的字段。
#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size: f64,
    pub modified_ms: Option<f64>,
    /// 创建时间（毫秒），批量重命名的日期规则会用到。
    pub created_ms: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Name,
    Modified,
    Size,
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortPriority {
    Files,
    Folders,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupField {
    None,
    Type,
    Modified,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortSettings {
    pub sort_field: SortField,
    pub sort_ascending: bool,
    pub sort_priority: SortPriority,
    pub group_field: GroupField,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HideSettings {
    pub hide_system_files: bool,
    pub hide_dot_files: bool,
    pub hide_dot_folders: bool,
}

/// 默认排序：名称升序、文件夹优先、按种类分组。
pub const DEFAULT_SORT: SortSettings = SortSettings {
    sort_field: SortField::Name,
    sort_ascending: true,
    sort_priority: SortPriority::Folders,
    group_field: GroupField::Type,
};

pub const DEFAULT_HIDE: HideSettings = HideSettings {
    hide_system_files: true,
    hide_dot_files: true,
    hide_dot_folders: true,
};

impl Default for SortSettings {
    fn default() -> Self {
        DEFAULT_SORT
    }
}

impl Default for HideSettings {
    fn default() -> Self {
        DEFAULT_HIDE
    }
}

/// 对应 TS 解析设置时的 `unknown` 输入（来自 JSON 或 app_settings 字符串）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingValue<'a> {
    String(&'a str),
    Number(f64),
    Bool(bool),
    Null,
}

fn enum_index<T: Copy>(n: f64, values: &[T]) -> Option<T> {
    if n.is_finite() && n >= 0.0 && n.fract() == 0.0 {
        values.get(n as usize).copied()
    } else {
        None
    }
}

pub fn parse_sort_field(value: &SettingValue) -> Option<SortField> {
    match value {
        SettingValue::Number(n) => enum_index(
            *n,
            &[
                SortField::Name,
                SortField::Modified,
                SortField::Size,
                SortField::Type,
            ],
        ),
        SettingValue::String(s) => match s.to_lowercase().as_str() {
            "name" => Some(SortField::Name),
            "modified" => Some(SortField::Modified),
            "size" => Some(SortField::Size),
            "type" => Some(SortField::Type),
            _ => None,
        },
        _ => None,
    }
}

pub fn parse_sort_priority(value: &SettingValue) -> Option<SortPriority> {
    match value {
        SettingValue::Number(n) => enum_index(
            *n,
            &[
                SortPriority::Files,
                SortPriority::Folders,
                SortPriority::None,
            ],
        ),
        SettingValue::String(s) => match s.to_lowercase().as_str() {
            "files" => Some(SortPriority::Files),
            "folders" => Some(SortPriority::Folders),
            "none" => Some(SortPriority::None),
            _ => None,
        },
        _ => None,
    }
}

pub fn parse_group_field(value: &SettingValue) -> Option<GroupField> {
    match value {
        SettingValue::Number(n) => enum_index(
            *n,
            &[
                GroupField::None,
                GroupField::Type,
                GroupField::Modified,
                GroupField::Size,
            ],
        ),
        SettingValue::String(s) => match s.to_lowercase().as_str() {
            "none" => Some(GroupField::None),
            "type" => Some(GroupField::Type),
            "modified" => Some(GroupField::Modified),
            "size" => Some(GroupField::Size),
            _ => None,
        },
        _ => None,
    }
}

pub fn parse_bool(value: &SettingValue, fallback: bool) -> bool {
    match value {
        SettingValue::Bool(b) => *b,
        SettingValue::String(s) => match s.to_lowercase().as_str() {
            "true" | "1" => true,
            "false" | "0" => false,
            _ => fallback,
        },
        SettingValue::Number(n) => *n != 0.0, // JS: NaN !== 0 为 true
        SettingValue::Null => fallback,
    }
}

fn with_setting<T>(raw: Option<String>, f: impl FnOnce(&SettingValue) -> T) -> T {
    match raw {
        Some(s) => f(&SettingValue::String(&s)),
        None => f(&SettingValue::Null),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedGlobalSettings {
    pub sort: SortSettings,
    pub hide: HideSettings,
}

/// 从 app_settings 的原始字符串读取全局排序与过滤默认值。
pub fn parse_global_settings(read: impl Fn(&str) -> Option<String>) -> ParsedGlobalSettings {
    let sort_field =
        with_setting(read("SortField"), parse_sort_field).unwrap_or(DEFAULT_SORT.sort_field);
    let sort_ascending = with_setting(read("SortAscending"), |v| {
        parse_bool(v, DEFAULT_SORT.sort_ascending)
    });
    let sort_priority = with_setting(read("SortPriority"), parse_sort_priority)
        .unwrap_or(DEFAULT_SORT.sort_priority);
    let group_field =
        with_setting(read("GroupField"), parse_group_field).unwrap_or(DEFAULT_SORT.group_field);
    ParsedGlobalSettings {
        sort: SortSettings {
            sort_field,
            sort_ascending,
            sort_priority,
            group_field,
        },
        hide: HideSettings {
            hide_system_files: with_setting(read("HideSystemFiles"), |v| parse_bool(v, true)),
            hide_dot_files: with_setting(read("HideDotFiles"), |v| parse_bool(v, true)),
            hide_dot_folders: with_setting(read("HideDotFolders"), |v| parse_bool(v, true)),
        },
    }
}

const SYSTEM_FILE_NAMES: &[&str] = &[
    ".ds_store",
    "thumbs.db",
    "desktop.ini",
    ".spotlight-v100",
    ".trashes",
    ".fseventsd",
    ".localized",
];

fn is_folder(entry: &FileEntry) -> bool {
    entry.kind == EntryKind::Directory
}

/// ⌘⇧. 切换点文件与点文件夹：两者始终一起显示或一起隐藏。
pub fn toggle_dot_visibility(hide: HideSettings) -> HideSettings {
    let hidden = hide.hide_dot_files || hide.hide_dot_folders;
    HideSettings {
        hide_dot_files: !hidden,
        hide_dot_folders: !hidden,
        ..hide
    }
}

/// 按隐藏设置过滤条目。
pub fn filter_entries(entries: &[FileEntry], hide: HideSettings) -> Vec<FileEntry> {
    entries
        .iter()
        .filter(|entry| {
            let name = entry.name.as_str();
            let lower = name.to_lowercase();
            if lower.ends_with(".fkfinder-tmp") {
                return false;
            }
            if hide.hide_system_files && SYSTEM_FILE_NAMES.contains(&lower.as_str()) {
                return false;
            }
            if hide.hide_dot_files && !is_folder(entry) && name.starts_with('.') {
                return false;
            }
            if hide.hide_dot_folders && is_folder(entry) && name.starts_with('.') {
                return false;
            }
            true
        })
        .cloned()
        .collect()
}

fn extension_of(entry: &FileEntry) -> String {
    if is_folder(entry) {
        return String::new();
    }
    match entry.name.rfind('.') {
        Some(index) if index > 0 => entry.name[index..].to_lowercase(),
        _ => String::new(),
    }
}

/// 不区分大小写的序数比较，对应 .NET 的 OrdinalIgnoreCase。
fn compare_ci(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().flat_map(char::to_lowercase);
    let mut right = b.chars().flat_map(char::to_lowercase);
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) => {
                if l != r {
                    return l.cmp(&r);
                }
            }
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (None, None) => return Ordering::Equal,
        }
    }
}

fn ordered(result: Ordering, ascending: bool) -> Ordering {
    if ascending {
        result
    } else {
        result.reverse()
    }
}

/// 比较规则：文件夹/文件优先不受升降序影响；
/// 种类相同时名称始终升序；其余排序按升降序反转。
pub fn entries_comparer(settings: SortSettings) -> impl Fn(&FileEntry, &FileEntry) -> Ordering {
    move |left, right| {
        let left_dir = is_folder(left);
        let right_dir = is_folder(right);
        if settings.sort_priority == SortPriority::Files && left_dir != right_dir {
            return if left_dir {
                Ordering::Greater
            } else {
                Ordering::Less
            };
        }
        if settings.sort_priority == SortPriority::Folders && left_dir != right_dir {
            return if left_dir {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }

        match settings.sort_field {
            SortField::Modified => ordered(
                left.modified_ms
                    .unwrap_or(0.0)
                    .partial_cmp(&right.modified_ms.unwrap_or(0.0))
                    .unwrap_or(Ordering::Equal),
                settings.sort_ascending,
            ),
            SortField::Size => ordered(
                left.size
                    .partial_cmp(&right.size)
                    .unwrap_or(Ordering::Equal),
                settings.sort_ascending,
            ),
            SortField::Type => {
                let by_ext = ordered(
                    compare_ci(&extension_of(left), &extension_of(right)),
                    settings.sort_ascending,
                );
                if by_ext != Ordering::Equal {
                    return by_ext;
                }
                compare_ci(&left.name, &right.name)
            }
            SortField::Name => {
                ordered(compare_ci(&left.name, &right.name), settings.sort_ascending)
            }
        }
    }
}

/// 稳定排序（对应 JS `Array.prototype.sort` 的稳定语义）。
pub fn sort_entries(entries: &[FileEntry], settings: SortSettings) -> Vec<FileEntry> {
    let mut out = entries.to_vec();
    let compare = entries_comparer(settings);
    out.sort_by(|left, right| compare(left, right));
    out
}

/// 两个已按同一比较器排序的列表做 O(n) 稳定合并，左侧先到者胜出。
///
/// TS 在某一侧为空时直接返回该侧原数组引用；Rust 返回克隆后的 `Vec`，内容等价。
pub fn merge_sorted_entries(
    left: &[FileEntry],
    right: &[FileEntry],
    compare: impl Fn(&FileEntry, &FileEntry) -> Ordering,
) -> Vec<FileEntry> {
    if left.is_empty() {
        return right.to_vec();
    }
    if right.is_empty() {
        return left.to_vec();
    }
    let mut merged = Vec::with_capacity(left.len() + right.len());
    let mut i = 0;
    let mut j = 0;
    while i < left.len() && j < right.len() {
        if compare(&left[i], &right[j]) != Ordering::Greater {
            merged.push(left[i].clone());
            i += 1;
        } else {
            merged.push(right[j].clone());
            j += 1;
        }
    }
    merged.extend_from_slice(&left[i..]);
    merged.extend_from_slice(&right[j..]);
    merged
}

// ---- 分组 ----

#[derive(Debug, Clone, PartialEq)]
pub struct EntryGroup {
    pub key: String,
    pub entries: Vec<FileEntry>,
}

const IMAGE_EXT: &[&str] = &[
    ".jpg", ".jpeg", ".png", ".gif", ".bmp", ".tiff", ".svg", ".webp", ".heic",
];
const MOVIE_EXT: &[&str] = &[".mp4", ".mov", ".avi", ".mkv", ".wmv", ".flv"];
const AUDIO_EXT: &[&str] = &[".mp3", ".wav", ".flac", ".aac", ".m4a", ".wma"];
const WORD_EXT: &[&str] = &[".doc", ".docx", ".rtf", ".odt", ".pages"];
const TEXT_EXT: &[&str] = &[".txt"];
const MARKDOWN_EXT: &[&str] = &[".md", ".markdown", ".mdx"];
const SHEET_EXT: &[&str] = &[".xls", ".xlsx", ".csv", ".numbers"];
const SLIDES_EXT: &[&str] = &[".ppt", ".pptx", ".key", ".odp"];
const ARCHIVE_EXT: &[&str] = &[
    ".zip", ".rar", ".7z", ".tar", ".gz", ".bz2", ".xz", ".zst", ".tgz", ".tbz", ".tbz2", ".txz",
    ".tzst",
];
const DISK_IMAGE_EXT: &[&str] = &[
    ".iso",
    ".img",
    ".sparseimage",
    ".toast",
    ".vhd",
    ".vhdx",
    ".vmdk",
    ".qcow2",
];
const INSTALLER_EXT: &[&str] = &[
    ".dmg",
    ".pkg",
    ".mpkg",
    ".msi",
    ".exe",
    ".deb",
    ".rpm",
    ".apk",
    ".ipa",
    ".appimage",
    ".run",
    ".snap",
    ".msix",
    ".appx",
];
const SOURCE_EXT: &[&str] = &[
    ".cs", ".js", ".ts", ".py", ".java", ".cpp", ".h", ".go", ".rs", ".swift", ".kt", ".css",
    ".scss", ".less", ".sh", ".bash", ".zsh", ".fish", ".bat", ".cmd", ".ps1", ".psm1",
];
const WEB_EXT: &[&str] = &[".html", ".htm", ".xhtml", ".mhtml", ".mht", ".webarchive"];
const DATA_EXT: &[&str] = &[".json", ".jsonl", ".ndjson", ".geojson", ".xml"];
const CONFIG_EXT: &[&str] = &[
    ".toml",
    ".yaml",
    ".yml",
    ".ini",
    ".cfg",
    ".conf",
    ".properties",
    ".plist",
];

/// 类型分组的五大类顺序：位置与应用、文档、多媒体、压缩与安装、开发与其他。
/// 大类顺序固定，类内按当前界面语言的分组显示名排序；「开发与其他」细分
/// 网页文件、源代码、数据文件、配置文件和「其他」。
const TYPE_CATEGORIES: &[&[&str]] = &[
    &["folder", "system_apps", "user_apps"],
    &["pdf", "word", "spreadsheet", "slides", "markdown", "text"],
    &["image", "movie", "audio"],
    &["archive", "installer", "disk_image"],
    &["web", "source", "data", "config", "other"],
];

fn type_category_rank(key: &str) -> i32 {
    TYPE_CATEGORIES
        .iter()
        .position(|category| category.contains(&key))
        .unwrap_or(TYPE_CATEGORIES.len() - 1) as i32
}

fn type_group_subrank(key: &str) -> i32 {
    match key {
        "folder" => 0,
        "system_apps" => 1,
        "user_apps" => 2,
        _ => 0,
    }
}

fn is_app(entry: &FileEntry) -> bool {
    is_folder(entry) && entry.name.to_lowercase().ends_with(".app")
}

fn is_system_app(entry: &FileEntry) -> bool {
    is_app(entry) && entry.path.starts_with("/System/")
}

fn type_group_key(entry: &FileEntry) -> &'static str {
    if is_app(entry) {
        return if is_system_app(entry) {
            "system_apps"
        } else {
            "user_apps"
        };
    }
    if is_folder(entry) {
        return "folder";
    }
    let ext = extension_of(entry);
    let ext = ext.as_str();
    if IMAGE_EXT.contains(&ext) {
        "image"
    } else if MOVIE_EXT.contains(&ext) {
        "movie"
    } else if AUDIO_EXT.contains(&ext) {
        "audio"
    } else if ext == ".pdf" {
        "pdf"
    } else if MARKDOWN_EXT.contains(&ext) {
        "markdown"
    } else if TEXT_EXT.contains(&ext) {
        "text"
    } else if WORD_EXT.contains(&ext) {
        "word"
    } else if SHEET_EXT.contains(&ext) {
        "spreadsheet"
    } else if SLIDES_EXT.contains(&ext) {
        "slides"
    } else if ARCHIVE_EXT.contains(&ext) {
        "archive"
    } else if INSTALLER_EXT.contains(&ext) {
        "installer"
    } else if DISK_IMAGE_EXT.contains(&ext) {
        "disk_image"
    } else if WEB_EXT.contains(&ext) {
        "web"
    } else if SOURCE_EXT.contains(&ext) {
        "source"
    } else if DATA_EXT.contains(&ext) {
        "data"
    } else if CONFIG_EXT.contains(&ext) {
        "config"
    } else {
        "other"
    }
}

const DATE_GROUPS: &[&str] = &[
    "future",
    "today",
    "yesterday",
    "week",
    "month",
    "three_months",
    "this_year",
    "earlier",
];
const SIZE_GROUPS: &[&str] = &[
    ">1gb",
    "100mb-1gb",
    "1-100mb",
    "<1mb",
    "<1kb",
    "empty",
    "app",
];

/// 日期分组：按本地日历日计算与「今天」的差距。
fn date_group_key(entry: &FileEntry, today: (i32, u32, u32), today_midnight_ms: i64) -> String {
    let Some(ms) = entry.modified_ms else {
        return "earlier".to_string();
    };
    if !ms.is_finite() {
        return "earlier".to_string();
    }
    let Some((entry_y, entry_m, entry_d, _, _)) = local_date_parts(ms.trunc() as i64) else {
        return "earlier".to_string();
    };
    let Some(entry_midnight_ms) = local_midnight_ms(entry_y, entry_m as i32, entry_d as i32) else {
        return "earlier".to_string();
    };
    // TS: Math.round((today.getTime() - localDate.getTime()) / 86400000)
    let days = js_round((today_midnight_ms - entry_midnight_ms) as f64 / 86_400_000.0) as i64;
    if days < 0 {
        return "future".to_string();
    }
    if days == 0 {
        return "today".to_string();
    }
    if days == 1 {
        return "yesterday".to_string();
    }
    if days < 7 {
        return "week".to_string();
    }
    if days < 30 {
        return "month".to_string();
    }
    let (today_y, today_m, today_d) = today;
    if let Some(three_months_ago) = local_midnight_ms(today_y, today_m as i32 - 3, today_d as i32) {
        if entry_midnight_ms >= three_months_ago {
            return "three_months".to_string();
        }
    }
    if entry_y == today_y {
        return "this_year".to_string();
    }
    "earlier".to_string()
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn size_group_key(entry: &FileEntry) -> String {
    if is_app(entry) {
        return "app".to_string();
    }
    if is_folder(entry) {
        return "folder".to_string();
    }
    let size = entry.size;
    if size == 0.0 {
        return "empty".to_string();
    }
    if size < 1024.0 {
        return "<1kb".to_string();
    }
    if size < 1024.0 * 1024.0 {
        return "<1mb".to_string();
    }
    if size < 100.0 * 1024.0 * 1024.0 {
        return "1-100mb".to_string();
    }
    if size < 1024.0 * 1024.0 * 1024.0 {
        return "100mb-1gb".to_string();
    }
    ">1gb".to_string()
}

fn group_key(
    entry: &FileEntry,
    field: GroupField,
    today: (i32, u32, u32),
    today_midnight_ms: i64,
) -> String {
    match field {
        GroupField::Type => type_group_key(entry).to_string(),
        GroupField::Modified => date_group_key(entry, today, today_midnight_ms),
        GroupField::Size => size_group_key(entry),
        GroupField::None => String::new(),
    }
}

/// 分组顺序：类型分组先按五大类，再在类内按显示名排序；
/// 「文件夹/文件优先」只调整文件夹组的位置。
fn group_rank(key: &str, field: GroupField, priority: SortPriority) -> i32 {
    match field {
        GroupField::Type => match (priority, key) {
            (SortPriority::Folders, "folder") => -1,
            (SortPriority::Files, "folder") => TYPE_CATEGORIES.len() as i32,
            _ => type_category_rank(key),
        },
        GroupField::Modified => DATE_GROUPS
            .iter()
            .position(|k| *k == key)
            .map(|i| i as i32)
            .unwrap_or(-1),
        GroupField::Size => {
            if key == "folder" {
                return if priority == SortPriority::Folders {
                    -1
                } else {
                    SIZE_GROUPS.len() as i32
                };
            }
            SIZE_GROUPS
                .iter()
                .position(|k| *k == key)
                .map(|i| i as i32)
                .unwrap_or(-1)
        }
        GroupField::None => 0,
    }
}

/// 分组只依赖已经排好序的条目，组内顺序与组间顺序保持一致。
/// 类型分组先按五大类排列，类内按 `group_label` 返回的显示名排序。
///
/// `now_ms` 对应 TS 的 `now = new Date()` 参数（本地时间毫秒）。
pub fn group_entries(
    sorted: &[FileEntry],
    settings: SortSettings,
    now_ms: i64,
    group_label: impl Fn(&str) -> String,
) -> Vec<EntryGroup> {
    if settings.group_field == GroupField::None {
        return vec![EntryGroup {
            key: String::new(),
            entries: sorted.to_vec(),
        }];
    }
    let today = local_date_parts(now_ms)
        .map(|(y, m, d, _, _)| (y, m, d))
        .unwrap_or((1970, 1, 1));
    let today_midnight_ms = local_midnight_ms(today.0, today.1 as i32, today.2 as i32).unwrap_or(0);

    let mut groups: Vec<EntryGroup> = Vec::new();
    let mut index_of: HashMap<String, usize> = HashMap::new();
    for entry in sorted {
        let key = group_key(entry, settings.group_field, today, today_midnight_ms);
        if let Some(&index) = index_of.get(&key) {
            groups[index].entries.push(entry.clone());
        } else {
            let index = groups.len();
            index_of.insert(key.clone(), index);
            groups.push(EntryGroup {
                key,
                entries: vec![entry.clone()],
            });
        }
    }
    let labels: Vec<String> = if settings.group_field == GroupField::Type {
        groups.iter().map(|group| group_label(&group.key)).collect()
    } else {
        Vec::new()
    };
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|&left, &right| {
        group_rank(
            &groups[left].key,
            settings.group_field,
            settings.sort_priority,
        )
        .cmp(&group_rank(
            &groups[right].key,
            settings.group_field,
            settings.sort_priority,
        ))
        .then_with(|| {
            if settings.group_field == GroupField::Type {
                type_group_subrank(&groups[left].key).cmp(&type_group_subrank(&groups[right].key))
            } else {
                Ordering::Equal
            }
        })
        .then_with(|| {
            if settings.group_field == GroupField::Type {
                compare_ci(&labels[left], &labels[right])
            } else {
                Ordering::Equal
            }
        })
        .then_with(|| left.cmp(&right))
    });
    let mut out = Vec::with_capacity(groups.len());
    for index in order {
        out.push(groups[index].clone());
    }
    out
}

const GROUP_LABEL_KEYS: &[(&str, &str)] = &[
    ("folder", "ui.020"),
    ("system_apps", "group.system_apps"),
    ("user_apps", "group.user_apps"),
    ("image", "ui.392"),
    ("movie", "ui.393"),
    ("audio", "ui.394"),
    ("pdf", "ui.395"),
    ("word", "group.word"),
    ("text", "group.text"),
    ("markdown", "group.markdown"),
    ("slides", "group.slides"),
    ("spreadsheet", "ui.397"),
    ("archive", "group.archive"),
    ("disk_image", "group.disk_image"),
    ("installer", "group.installer"),
    ("web", "group.web"),
    ("source", "ui.399"),
    ("data", "group.data"),
    ("config", "group.config"),
    ("other", "ui.401"),
    ("future", "ui.378"),
    ("today", "ui.379"),
    ("yesterday", "ui.380"),
    ("week", "ui.381"),
    ("month", "ui.382"),
    ("three_months", "ui.383"),
    ("this_year", "ui.384"),
    ("earlier", "ui.385"),
    (">1gb", "ui.386"),
    ("100mb-1gb", "ui.387"),
    ("1-100mb", "ui.388"),
    ("<1mb", "ui.389"),
    ("<1kb", "ui.390"),
    ("empty", "ui.391"),
    ("app", "ui.172"),
];

pub fn group_label_key(key: &str) -> String {
    GROUP_LABEL_KEYS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| (*label).to_string())
        .unwrap_or_else(|| key.to_string())
}

// ---- 分组头折叠 ----
//
// TS 里 `collapsedByScope` / `subscribeGroupCollapsed` 是模块级全局状态与监听器集合；
// 不属于纯函数，Rust 侧只移植纯函数 `toggleGroupCollapsed` 与 `groupScope`，
// 跨视图共享状态由后续界面层自行持有。

pub type CollapsedGroups = HashMap<String, bool>;

pub fn toggle_group_collapsed(collapsed: &CollapsedGroups, group_key: &str) -> CollapsedGroups {
    let mut out = collapsed.clone();
    let current = out.get(group_key).copied().unwrap_or(false);
    out.insert(group_key.to_string(), !current);
    out
}

/// 当前列表所属目录：取首个条目的父目录，折叠状态按目录隔离。
pub fn group_scope(groups: &[EntryGroup]) -> String {
    for group in groups {
        let Some(first) = group.entries.first() else {
            continue;
        };
        let index = first.path.rfind('/');
        return match index {
            Some(i) if i > 0 => first.path[..i].to_string(),
            _ => "/".to_string(),
        };
    }
    String::new()
}

/// 写回 app_settings 时使用枚举名称（如 "Modified"、"Folders"）。
pub fn sort_field_setting_name(field: SortField) -> &'static str {
    match field {
        SortField::Name => "Name",
        SortField::Modified => "Modified",
        SortField::Size => "Size",
        SortField::Type => "Type",
    }
}

pub fn sort_priority_setting_name(priority: SortPriority) -> &'static str {
    match priority {
        SortPriority::Files => "Files",
        SortPriority::Folders => "Folders",
        SortPriority::None => "None",
    }
}

pub fn group_field_setting_name(field: GroupField) -> &'static str {
    match field {
        GroupField::None => "None",
        GroupField::Type => "Type",
        GroupField::Modified => "Modified",
        GroupField::Size => "Size",
    }
}

/// 会话快照里使用的 camelCase 枚举值名。
pub fn sort_field_key(field: SortField) -> &'static str {
    match field {
        SortField::Name => "name",
        SortField::Modified => "modified",
        SortField::Size => "size",
        SortField::Type => "type",
    }
}

pub fn sort_priority_key(priority: SortPriority) -> &'static str {
    match priority {
        SortPriority::Files => "files",
        SortPriority::Folders => "folders",
        SortPriority::None => "none",
    }
}

pub fn group_field_key(field: GroupField) -> &'static str {
    match field {
        GroupField::None => "none",
        GroupField::Type => "type",
        GroupField::Modified => "modified",
        GroupField::Size => "size",
    }
}

#[cfg(test)]
mod tests {
    use super::super::format::local_datetime_ms;
    use super::*;

    fn entry(name: &str, kind: EntryKind, size: f64, modified_ms: f64) -> FileEntry {
        FileEntry {
            name: name.to_string(),
            path: format!("/tmp/{}", name),
            kind,
            size,
            modified_ms: Some(modified_ms),
            created_ms: None,
        }
    }

    fn settings(patch: SortSettings) -> SortSettings {
        patch
    }

    fn names(entries: &[FileEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    fn zh_group_label(key: &str) -> String {
        match key {
            "folder" => "文件夹",
            "system_apps" => "系统应用",
            "user_apps" => "用户应用",
            "image" => "图像",
            "movie" => "影片",
            "audio" => "音频",
            "pdf" => "PDF 文档",
            "word" => "Word 文档",
            "text" => "文本文件",
            "markdown" => "Markdown 文档",
            "slides" => "幻灯片",
            "spreadsheet" => "电子表格",
            "archive" => "压缩文件",
            "disk_image" => "镜像文件",
            "installer" => "安装包",
            "source" => "源代码",
            "web" => "网页文件",
            "data" => "数据文件",
            "config" => "配置文件",
            "other" => "其他",
            _ => key,
        }
        .to_owned()
    }

    #[test]
    fn sort_entries_default_name_asc_folders_first() {
        let items = vec![
            entry("b.txt", EntryKind::File, 20.0, 100.0),
            entry("A.txt", EntryKind::File, 30.0, 300.0),
            entry("zdir", EntryKind::Directory, 0.0, 50.0),
            entry("adir", EntryKind::Directory, 0.0, 400.0),
        ];
        assert_eq!(
            names(&sort_entries(&items, DEFAULT_SORT)),
            vec!["adir", "zdir", "A.txt", "b.txt"]
        );
        let desc = SortSettings {
            sort_ascending: false,
            ..DEFAULT_SORT
        };
        assert_eq!(
            names(&sort_entries(&items, desc)),
            vec!["zdir", "adir", "b.txt", "A.txt"]
        );
    }

    #[test]
    fn sort_entries_priority_independent_of_direction_case_insensitive_no_natural() {
        let items = vec![
            entry("a10", EntryKind::File, 0.0, 0.0),
            entry("A2", EntryKind::File, 0.0, 0.0),
            entry("dir", EntryKind::Directory, 0.0, 0.0),
        ];
        let desc = SortSettings {
            sort_field: SortField::Name,
            sort_ascending: false,
            ..DEFAULT_SORT
        };
        assert_eq!(names(&sort_entries(&items, desc)), vec!["dir", "A2", "a10"]);
        let files_first = SortSettings {
            sort_priority: SortPriority::Files,
            ..DEFAULT_SORT
        };
        assert_eq!(
            names(&sort_entries(&items, files_first)),
            vec!["a10", "A2", "dir"]
        );
        let none_priority = SortSettings {
            sort_priority: SortPriority::None,
            ..DEFAULT_SORT
        };
        assert_eq!(
            names(&sort_entries(&items, none_priority)),
            vec!["a10", "A2", "dir"]
        );
    }

    #[test]
    fn sort_entries_type_uses_extension_and_name_tiebreak() {
        let items = vec![
            entry("z.pdf", EntryKind::File, 0.0, 0.0),
            entry("a.txt", EntryKind::File, 0.0, 0.0),
            entry("b.png", EntryKind::File, 0.0, 0.0),
            entry("A.pdf", EntryKind::File, 0.0, 0.0),
        ];
        let asc = SortSettings {
            sort_field: SortField::Type,
            sort_priority: SortPriority::None,
            ..DEFAULT_SORT
        };
        assert_eq!(
            names(&sort_entries(&items, asc)),
            vec!["A.pdf", "z.pdf", "b.png", "a.txt"]
        );
        let desc = SortSettings {
            sort_ascending: false,
            ..asc
        };
        assert_eq!(
            names(&sort_entries(&items, desc)),
            vec!["a.txt", "b.png", "A.pdf", "z.pdf"]
        );
    }

    #[test]
    fn filter_entries_hides_system_and_dot_entries() {
        let items = vec![
            entry(".DS_Store", EntryKind::File, 0.0, 0.0),
            entry("Thumbs.db", EntryKind::File, 0.0, 0.0),
            entry(".hidden", EntryKind::File, 0.0, 0.0),
            entry(".git", EntryKind::Directory, 0.0, 0.0),
            entry("keep.txt", EntryKind::File, 0.0, 0.0),
        ];
        let all_hidden = HideSettings {
            hide_system_files: true,
            hide_dot_files: true,
            hide_dot_folders: true,
        };
        assert_eq!(names(&filter_entries(&items, all_hidden)), vec!["keep.txt"]);
        let all_shown = HideSettings {
            hide_system_files: false,
            hide_dot_files: false,
            hide_dot_folders: false,
        };
        assert_eq!(
            names(&filter_entries(&items, all_shown)),
            vec![".DS_Store", "Thumbs.db", ".hidden", ".git", "keep.txt"]
        );

        let temp = vec![entry("draft.fkfinder-tmp", EntryKind::File, 0.0, 0.0)];
        assert!(filter_entries(&temp, all_shown).is_empty());
    }

    #[test]
    fn group_entries_by_type_respects_priority_and_labels() {
        let sorted = vec![
            entry("Docs", EntryKind::Directory, 0.0, 0.0),
            entry("a.pdf", EntryKind::File, 0.0, 0.0),
            entry("b.png", EntryKind::File, 0.0, 0.0),
            entry("c.unknown", EntryKind::File, 0.0, 0.0),
        ];
        let folders = SortSettings {
            group_field: GroupField::Type,
            sort_priority: SortPriority::Folders,
            ..DEFAULT_SORT
        };
        let now = 0;
        let groups = group_entries(&sorted, folders, now, zh_group_label);
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, vec!["folder", "pdf", "image", "other"]);
        assert_eq!(group_label_key("folder"), "ui.020");
        assert_eq!(group_label_key("other"), "ui.401");

        let files = SortSettings {
            sort_priority: SortPriority::Files,
            ..folders
        };
        let groups = group_entries(&sorted, files, now, zh_group_label);
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, vec!["pdf", "image", "other", "folder"]);
    }

    #[test]
    fn group_entries_by_type_separates_system_and_user_apps() {
        let mut safari = entry("Safari.app", EntryKind::Directory, 0.0, 0.0);
        safari.path = "/Applications/Safari.app".to_string();
        let mut mail = entry("Mail.app", EntryKind::Directory, 0.0, 0.0);
        mail.path = "/System/Applications/Mail.app".to_string();
        let mut terminal = entry("Terminal.app", EntryKind::Directory, 0.0, 0.0);
        terminal.path = "/System/Applications/Utilities/Terminal.app".to_string();
        let mut utilities = entry("Utilities", EntryKind::Directory, 0.0, 0.0);
        utilities.path = "/System/Applications/Utilities".to_string();
        let sorted = vec![safari, mail, terminal, utilities];
        let settings = SortSettings {
            group_field: GroupField::Type,
            sort_priority: SortPriority::Folders,
            ..DEFAULT_SORT
        };
        let groups = group_entries(&sorted, settings, 0, zh_group_label);
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, vec!["folder", "system_apps", "user_apps"]);
        let system = groups
            .iter()
            .find(|group| group.key == "system_apps")
            .expect("system_apps group");
        assert_eq!(names(&system.entries), vec!["Mail.app", "Terminal.app"]);
        assert_eq!(group_label_key("system_apps"), "group.system_apps");
    }

    #[test]
    fn group_entries_by_type_splits_documents_slides_and_installers() {
        let sorted = vec![
            entry("a.md", EntryKind::File, 0.0, 0.0),
            entry("b.txt", EntryKind::File, 0.0, 0.0),
            entry("c.docx", EntryKind::File, 0.0, 0.0),
            entry("d.pptx", EntryKind::File, 0.0, 0.0),
            entry("e.xlsx", EntryKind::File, 0.0, 0.0),
            entry("f.zip", EntryKind::File, 0.0, 0.0),
            entry("g.dmg", EntryKind::File, 0.0, 0.0),
            entry("h.iso", EntryKind::File, 0.0, 0.0),
            entry("i.exe", EntryKind::File, 0.0, 0.0),
            entry("j.apk", EntryKind::File, 0.0, 0.0),
            entry("k.sh", EntryKind::File, 0.0, 0.0),
        ];
        let settings = SortSettings {
            group_field: GroupField::Type,
            sort_priority: SortPriority::Folders,
            ..DEFAULT_SORT
        };
        let groups = group_entries(&sorted, settings, 0, zh_group_label);
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "markdown",
                "word",
                "slides",
                "text",
                "spreadsheet",
                "archive",
                "installer",
                "disk_image",
                "source"
            ]
        );
        assert_eq!(group_label_key("markdown"), "group.markdown");
        assert_eq!(group_label_key("text"), "group.text");
        assert_eq!(group_label_key("word"), "group.word");
        assert_eq!(group_label_key("slides"), "group.slides");
        assert_eq!(group_label_key("archive"), "group.archive");
        assert_eq!(group_label_key("disk_image"), "group.disk_image");
        let installer = groups
            .iter()
            .find(|group| group.key == "installer")
            .expect("installer group");
        assert_eq!(names(&installer.entries), vec!["g.dmg", "i.exe", "j.apk"]);
    }

    #[test]
    fn group_entries_by_type_puts_scripts_with_source() {
        let sorted = vec![
            entry("a.rs", EntryKind::File, 0.0, 0.0),
            entry("b.sh", EntryKind::File, 0.0, 0.0),
            entry("c.bat", EntryKind::File, 0.0, 0.0),
            entry("d.ps1", EntryKind::File, 0.0, 0.0),
            entry("e.msi", EntryKind::File, 0.0, 0.0),
            entry("f.deb", EntryKind::File, 0.0, 0.0),
        ];
        let settings = SortSettings {
            group_field: GroupField::Type,
            sort_priority: SortPriority::Folders,
            ..DEFAULT_SORT
        };
        let groups = group_entries(&sorted, settings, 0, zh_group_label);
        let source = groups
            .iter()
            .find(|group| group.key == "source")
            .expect("source group");
        assert_eq!(
            names(&source.entries),
            vec!["a.rs", "b.sh", "c.bat", "d.ps1"]
        );
        let installer = groups
            .iter()
            .find(|group| group.key == "installer")
            .expect("installer group");
        assert_eq!(names(&installer.entries), vec!["e.msi", "f.deb"]);
        assert!(!groups.iter().any(|group| group.key == "other"));
    }

    #[test]
    fn group_entries_by_type_uses_five_categories_then_group_names() {
        let mut system_app = entry("Mail.app", EntryKind::Directory, 0.0, 0.0);
        system_app.path = "/System/Applications/Mail.app".to_string();
        let mut user_app = entry("Safari.app", EntryKind::Directory, 0.0, 0.0);
        user_app.path = "/Applications/Safari.app".to_string();
        let sorted = vec![
            entry("a.zip", EntryKind::File, 0.0, 0.0),
            entry("b.iso", EntryKind::File, 0.0, 0.0),
            entry("c.rs", EntryKind::File, 0.0, 0.0),
            entry("d.png", EntryKind::File, 0.0, 0.0),
            entry("e.pdf", EntryKind::File, 0.0, 0.0),
            entry("f.md", EntryKind::File, 0.0, 0.0),
            entry("g.mp3", EntryKind::File, 0.0, 0.0),
            entry("h.dmg", EntryKind::File, 0.0, 0.0),
            entry("i.docx", EntryKind::File, 0.0, 0.0),
            entry("j.txt", EntryKind::File, 0.0, 0.0),
            entry("k.pptx", EntryKind::File, 0.0, 0.0),
            entry("l.xlsx", EntryKind::File, 0.0, 0.0),
            entry("m.mp4", EntryKind::File, 0.0, 0.0),
            entry("n.html", EntryKind::File, 0.0, 0.0),
            entry("o.unknown", EntryKind::File, 0.0, 0.0),
            entry("p.json", EntryKind::File, 0.0, 0.0),
            entry("q", EntryKind::Directory, 0.0, 0.0),
            entry("r.toml", EntryKind::File, 0.0, 0.0),
            system_app,
            user_app,
        ];
        let settings = SortSettings {
            group_field: GroupField::Type,
            sort_priority: SortPriority::Folders,
            ..DEFAULT_SORT
        };
        let groups = group_entries(&sorted, settings, 0, zh_group_label);
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "folder",
                "system_apps",
                "user_apps",
                "markdown",
                "pdf",
                "word",
                "slides",
                "text",
                "spreadsheet",
                "image",
                "movie",
                "audio",
                "archive",
                "installer",
                "disk_image",
                "other",
                "data",
                "source",
                "web",
                "config",
            ]
        );
    }

    #[test]
    fn group_entries_by_type_splits_web_data_and_config() {
        let sorted = vec![
            entry("index.html", EntryKind::File, 0.0, 0.0),
            entry("saved.mhtml", EntryKind::File, 0.0, 0.0),
            entry("data.json", EntryKind::File, 0.0, 0.0),
            entry("settings.toml", EntryKind::File, 0.0, 0.0),
            entry("style.css", EntryKind::File, 0.0, 0.0),
            entry("table.csv", EntryKind::File, 0.0, 0.0),
        ];
        let settings = SortSettings {
            group_field: GroupField::Type,
            sort_priority: SortPriority::Folders,
            ..DEFAULT_SORT
        };
        let groups = group_entries(&sorted, settings, 0, zh_group_label);
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, vec!["spreadsheet", "data", "source", "web", "config"]);
        let web = groups
            .iter()
            .find(|group| group.key == "web")
            .expect("web group");
        assert_eq!(names(&web.entries), vec!["index.html", "saved.mhtml"]);
        let data = groups
            .iter()
            .find(|group| group.key == "data")
            .expect("data group");
        assert_eq!(names(&data.entries), vec!["data.json"]);
        let config = groups
            .iter()
            .find(|group| group.key == "config")
            .expect("config group");
        assert_eq!(names(&config.entries), vec!["settings.toml"]);
        let source = groups
            .iter()
            .find(|group| group.key == "source")
            .expect("source group");
        assert_eq!(names(&source.entries), vec!["style.css"]);
        let sheet = groups
            .iter()
            .find(|group| group.key == "spreadsheet")
            .expect("spreadsheet group");
        assert_eq!(names(&sheet.entries), vec!["table.csv"]);
    }

    #[test]
    fn group_entries_by_modified_size_and_none() {
        let now_ms = local_datetime_ms(2026, 6, 15, 12, 0).unwrap();
        let today = local_datetime_ms(2026, 6, 15, 9, 0).unwrap() as f64;
        let older = local_datetime_ms(2020, 1, 1, 0, 0).unwrap() as f64;
        let items = vec![
            entry("new.txt", EntryKind::File, 0.0, today),
            entry("old.txt", EntryKind::File, 2048.0, older),
        ];
        let by_modified = SortSettings {
            group_field: GroupField::Modified,
            ..DEFAULT_SORT
        };
        let keys: Vec<String> = group_entries(&items, by_modified, now_ms, zh_group_label)
            .into_iter()
            .map(|g| g.key)
            .collect();
        assert_eq!(keys, vec!["today", "earlier"]);

        let by_size = SortSettings {
            group_field: GroupField::Size,
            ..DEFAULT_SORT
        };
        let keys: Vec<String> = group_entries(&items, by_size, now_ms, zh_group_label)
            .into_iter()
            .map(|g| g.key)
            .collect();
        assert_eq!(keys, vec!["<1mb", "empty"]);

        let none = SortSettings {
            group_field: GroupField::None,
            ..DEFAULT_SORT
        };
        let keys: Vec<String> = group_entries(&items, none, now_ms, zh_group_label)
            .into_iter()
            .map(|g| g.key)
            .collect();
        assert_eq!(keys, vec![""]);
    }

    #[test]
    fn parse_global_settings_reads_keys_and_falls_back() {
        let values = |key: &str| -> Option<String> {
            match key {
                "SortField" => Some("Modified".to_string()),
                "SortAscending" => Some("False".to_string()),
                "SortPriority" => Some("Files".to_string()),
                "GroupField" => Some("Size".to_string()),
                "HideSystemFiles" => Some("false".to_string()),
                _ => None,
            }
        };
        let parsed = parse_global_settings(values);
        assert_eq!(
            parsed.sort,
            SortSettings {
                sort_field: SortField::Modified,
                sort_ascending: false,
                sort_priority: SortPriority::Files,
                group_field: GroupField::Size,
            }
        );
        assert!(!parsed.hide.hide_system_files);
        assert!(parsed.hide.hide_dot_files);
        assert_eq!(
            parse_global_settings(|_| Some("garbage".to_string())).sort,
            DEFAULT_SORT
        );
    }

    #[test]
    fn merge_sorted_entries_is_linear_and_stable() {
        let current = settings(DEFAULT_SORT);
        let left = sort_entries(
            &[
                entry("b.txt", EntryKind::File, 0.0, 0.0),
                entry("dir", EntryKind::Directory, 0.0, 0.0),
            ],
            current,
        );
        let right = sort_entries(
            &[
                entry("a.txt", EntryKind::File, 0.0, 0.0),
                entry("c.txt", EntryKind::File, 0.0, 0.0),
            ],
            current,
        );
        let compare = entries_comparer(current);
        let merged = merge_sorted_entries(&left, &right, &compare);
        assert_eq!(names(&merged), vec!["dir", "a.txt", "b.txt", "c.txt"]);
        assert_eq!(merged.len(), 4);
        assert_eq!(merge_sorted_entries(&left, &[], &compare), left);
    }

    #[test]
    fn toggle_dot_visibility_toggles_both() {
        let hidden = toggle_dot_visibility(HideSettings {
            hide_system_files: true,
            hide_dot_files: true,
            hide_dot_folders: true,
        });
        assert_eq!(
            hidden,
            HideSettings {
                hide_system_files: true,
                hide_dot_files: false,
                hide_dot_folders: false,
            }
        );
        let mixed = toggle_dot_visibility(HideSettings {
            hide_system_files: false,
            hide_dot_files: true,
            hide_dot_folders: false,
        });
        assert_eq!(
            mixed,
            HideSettings {
                hide_system_files: false,
                hide_dot_files: false,
                hide_dot_folders: false,
            }
        );
        assert_eq!(
            toggle_dot_visibility(mixed),
            HideSettings {
                hide_system_files: false,
                hide_dot_files: true,
                hide_dot_folders: true,
            }
        );
    }

    #[test]
    fn toggle_dot_visibility_toggles_both_and_filters() {
        let items = vec![
            entry(".hidden", EntryKind::File, 0.0, 0.0),
            entry(".git", EntryKind::Directory, 0.0, 0.0),
            entry("keep.txt", EntryKind::File, 0.0, 0.0),
        ];
        let shown = toggle_dot_visibility(HideSettings {
            hide_system_files: true,
            hide_dot_files: true,
            hide_dot_folders: true,
        });
        assert_eq!(
            names(&filter_entries(&items, shown)),
            vec![".hidden", ".git", "keep.txt"]
        );
        let hidden = toggle_dot_visibility(shown);
        assert_eq!(names(&filter_entries(&items, hidden)), vec!["keep.txt"]);
    }
}

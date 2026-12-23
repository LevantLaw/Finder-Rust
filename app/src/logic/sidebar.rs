//! 侧栏纯逻辑：偏好读写、固定目录顺序、可见性过滤、云盘识别与自定义分组。
//! 对应 `apps/src/features/sidebar/sidebar-model.ts`，不依赖 DOM 或存储实现。

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::json::{self, JsonValue};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarPrefs {
    pub width: i32,
    pub collapsed: BTreeMap<String, bool>,
    pub pins: Vec<String>,
}

pub const SIDEBAR_PREFS_KEY: &str = "sidebar_prefs";
pub const MIN_WIDTH: i32 = 150;
pub const MAX_WIDTH: i32 = 300;
pub const DEFAULT_WIDTH: i32 = 220;

pub fn default_prefs() -> SidebarPrefs {
    SidebarPrefs {
        width: DEFAULT_WIDTH,
        collapsed: BTreeMap::new(),
        pins: Vec::new(),
    }
}

impl Default for SidebarPrefs {
    fn default() -> Self {
        default_prefs()
    }
}

pub fn clamp_width(width: f64) -> i32 {
    if !width.is_finite() {
        return DEFAULT_WIDTH;
    }
    let rounded = width.round();
    rounded.clamp(MIN_WIDTH as f64, MAX_WIDTH as f64) as i32
}

/// 从设置库原始字符串恢复偏好；损坏或缺失时回退默认值。
pub fn load_prefs(raw: Option<&str>) -> SidebarPrefs {
    let Some(raw) = raw else {
        return default_prefs();
    };
    if raw.is_empty() {
        return default_prefs();
    }
    let Some(value) = json::parse(raw) else {
        return default_prefs();
    };
    let Some(obj) = value.as_object() else {
        return default_prefs();
    };
    let width = obj
        .get("width")
        .and_then(JsonValue::as_f64)
        .map(clamp_width)
        .unwrap_or(DEFAULT_WIDTH);
    let collapsed = match obj.get("collapsed") {
        Some(JsonValue::Object(map)) => map
            .iter()
            .map(|(key, value)| (key.clone(), json::js_truthy(value)))
            .collect(),
        _ => BTreeMap::new(),
    };
    let pins = match obj.get("pins") {
        Some(JsonValue::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .filter(|path| path.starts_with('/'))
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    SidebarPrefs {
        width,
        collapsed,
        pins,
    }
}

pub fn serialize_prefs(prefs: &SidebarPrefs) -> String {
    let mut out = format!("{{\"width\":{},\"collapsed\":{{", prefs.width);
    for (index, (key, value)) in prefs.collapsed.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json::quote(key));
        out.push(':');
        out.push_str(if *value { "true" } else { "false" });
    }
    out.push_str("},\"pins\":[");
    for (index, pin) in prefs.pins.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json::quote(pin));
    }
    out.push_str("]}");
    out
}

pub fn toggle_section_collapsed(
    collapsed: &BTreeMap<String, bool>,
    section_id: &str,
) -> BTreeMap<String, bool> {
    let mut next = collapsed.clone();
    let current = next.get(section_id).copied().unwrap_or(false);
    next.insert(section_id.to_owned(), !current);
    next
}

/// 把固定文件夹从 from 移到 to；越界返回原数组。
pub fn move_pin(pins: &[String], from: isize, to: isize) -> Vec<String> {
    if from == to || from < 0 || to < 0 || from as usize >= pins.len() || to as usize >= pins.len()
    {
        return pins.to_vec();
    }
    let mut next = pins.to_vec();
    let moved = next.remove(from as usize);
    next.insert(to as usize, moved);
    next
}

pub fn add_pin(pins: &[String], path: &str) -> Vec<String> {
    if pins.iter().any(|pin| pin == path) {
        pins.to_vec()
    } else {
        let mut next = pins.to_vec();
        next.push(path.to_owned());
        next
    }
}

pub fn remove_pin(pins: &[String], path: &str) -> Vec<String> {
    pins.iter()
        .filter(|pin| pin.as_str() != path)
        .cloned()
        .collect()
}

pub fn folder_name(path: &str) -> String {
    path.split('/')
        .rfind(|part| !part.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudService {
    Icloud,
    Onedrive,
    GoogleDrive,
    Dropbox,
    Cloud,
}

impl CloudService {
    pub fn as_str(self) -> &'static str {
        match self {
            CloudService::Icloud => "icloud",
            CloudService::Onedrive => "onedrive",
            CloudService::GoogleDrive => "google-drive",
            CloudService::Dropbox => "dropbox",
            CloudService::Cloud => "cloud",
        }
    }
}

/// 根据云盘条目原始 label/path 判断服务类型，用于查找对应的原生应用图标。
pub fn cloud_service_for(label: Option<&str>, path: Option<&str>) -> CloudService {
    let label = label.unwrap_or("").to_lowercase();
    let path = path.unwrap_or("").to_lowercase();
    if label == "ui.760"
        || label.contains("icloud")
        || path.contains("com~apple~clouddocs")
        || path.contains("icloud")
    {
        return CloudService::Icloud;
    }
    if label.contains("onedrive") || path.contains("onedrive") {
        return CloudService::Onedrive;
    }
    if label.contains("google drive")
        || label.contains("googledrive")
        || label.contains("google-drive")
        || path.contains("google drive")
        || path.contains("googledrive")
        || path.contains("google-drive")
    {
        return CloudService::GoogleDrive;
    }
    if label.contains("dropbox") || path.contains("dropbox") {
        return CloudService::Dropbox;
    }
    CloudService::Cloud
}

// ---- 常用位置与固定目录的统一顺序（sidebar_favorites_order） ----

pub const FAVORITES_ORDER_KEY: &str = "sidebar_favorites_order";
pub const PIN_TOKEN_PREFIX: &str = "pin:";
/// 从文件列表拖到侧栏时携带路径的自定义 MIME。
pub const FAVORITE_PATH_MIME: &str = "application/x-finder-rust-path";

pub const DEFAULT_FAVORITE_ORDER: [&str; 9] = [
    "trash",
    "home",
    "applications",
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "music",
    "movies",
];

pub fn pin_token(path: &str) -> String {
    format!("{PIN_TOKEN_PREFIX}{path}")
}

pub fn is_pin_token(token: &str) -> bool {
    token.starts_with(PIN_TOKEN_PREFIX)
}

pub fn pin_path_from_token(token: &str) -> &str {
    token.strip_prefix(PIN_TOKEN_PREFIX).unwrap_or(token)
}

fn is_default_favorite(id: &str) -> bool {
    DEFAULT_FAVORITE_ORDER.contains(&id)
}

/// 解析 `sidebar_favorites_order`：逗号分隔，内置 id 或 `pin:<path>`，去重并补齐缺失的内置项。
pub fn parse_favorite_order(raw: Option<&str>) -> Vec<String> {
    let mut parsed: Vec<String> = Vec::new();
    for item in raw.unwrap_or("").split(',') {
        let id = item.trim();
        if !(is_default_favorite(id) || id.starts_with(PIN_TOKEN_PREFIX)) {
            continue;
        }
        if !parsed.iter().any(|existing| existing == id) {
            parsed.push(id.to_owned());
        }
    }
    for id in DEFAULT_FAVORITE_ORDER {
        if !parsed.iter().any(|existing| existing == id) {
            parsed.push(id.to_owned());
        }
    }
    parsed
}

pub fn serialize_favorite_order(order: &[String]) -> String {
    order.join(",")
}

/// 把保存的顺序与当前固定目录对齐：保留已有顺序，移除失效 pin，末尾补齐缺失项。
pub fn merge_favorite_order(order: &[String], pins: &[String]) -> Vec<String> {
    let pin_set: HashSet<&str> = pins.iter().map(String::as_str).collect();
    let mut out: Vec<String> = Vec::new();
    for id in order {
        if is_pin_token(id) {
            if pin_set.contains(pin_path_from_token(id)) && !out.contains(id) {
                out.push(id.clone());
            }
        } else if is_default_favorite(id) && !out.contains(id) {
            out.push(id.clone());
        }
    }
    for id in DEFAULT_FAVORITE_ORDER {
        if !out.iter().any(|existing| existing == id) {
            out.push(id.to_owned());
        }
    }
    for path in pins {
        let token = pin_token(path);
        if !out.contains(&token) {
            out.push(token);
        }
    }
    out
}

/// 在合并列表中把 source 移到 target 之前或之后；无效位置返回原数组。
pub fn move_favorite_token(
    order: &[String],
    source: &str,
    target: &str,
    after: bool,
) -> Vec<String> {
    if source == target
        || !order.iter().any(|id| id == source)
        || !order.iter().any(|id| id == target)
    {
        return order.to_vec();
    }
    let mut next: Vec<String> = order
        .iter()
        .filter(|id| id.as_str() != source)
        .cloned()
        .collect();
    let Some(index) = next.iter().position(|id| id == target) else {
        return order.to_vec();
    };
    next.insert(if after { index + 1 } else { index }, source.to_owned());
    next
}

/// 把 token 插入到 target 之前/之后（target 为空时追加到末尾），并去掉原位置。
pub fn insert_favorite_token(
    order: &[String],
    token: &str,
    target: Option<&str>,
    after: bool,
) -> Vec<String> {
    let mut next: Vec<String> = order
        .iter()
        .filter(|id| id.as_str() != token)
        .cloned()
        .collect();
    let index = target
        .filter(|value| !value.is_empty())
        .and_then(|value| next.iter().position(|id| id == value));
    match index {
        Some(index) => next.insert(if after { index + 1 } else { index }, token.to_owned()),
        None => next.push(token.to_owned()),
    }
    next
}

/// 把一组 token 按给定顺序插入到 target 之前/之后（target 为空时追加到末尾）。
pub fn insert_favorite_tokens(
    order: &[String],
    tokens: &[String],
    target: Option<&str>,
    after: bool,
) -> Vec<String> {
    let Some(target) = target.filter(|value| !value.is_empty()) else {
        let mut next = order.to_vec();
        for token in tokens {
            next = insert_favorite_token(&next, token, None, true);
        }
        return next;
    };
    let pending: Vec<&String> = tokens
        .iter()
        .filter(|token| token.as_str() != target)
        .collect();
    let mut next = order.to_vec();
    if after {
        for token in pending.into_iter().rev() {
            next = insert_favorite_token(&next, token, Some(target), true);
        }
    } else {
        for token in pending {
            next = insert_favorite_token(&next, token, Some(target), false);
        }
    }
    next
}

// ---- 侧栏条目可见性（sidebar_show_* 键，默认全部显示） ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarVisibilityItem {
    pub id: &'static str,
    pub setting_key: &'static str,
    pub label_key: &'static str,
}

pub const SIDEBAR_VISIBILITY_ITEMS: &[SidebarVisibilityItem] = &[
    SidebarVisibilityItem {
        id: "trash",
        setting_key: "sidebar_show_trash",
        label_key: "sidebar.trash",
    },
    SidebarVisibilityItem {
        id: "home",
        setting_key: "sidebar_show_username",
        label_key: "sidebar.home",
    },
    SidebarVisibilityItem {
        id: "applications",
        setting_key: "sidebar_show_applications",
        label_key: "sidebar.applications",
    },
    SidebarVisibilityItem {
        id: "desktop",
        setting_key: "sidebar_show_desktop",
        label_key: "sidebar.desktop",
    },
    SidebarVisibilityItem {
        id: "documents",
        setting_key: "sidebar_show_documents",
        label_key: "sidebar.documents",
    },
    SidebarVisibilityItem {
        id: "downloads",
        setting_key: "sidebar_show_downloads",
        label_key: "sidebar.downloads",
    },
    SidebarVisibilityItem {
        id: "pictures",
        setting_key: "sidebar_show_pictures",
        label_key: "sidebar.pictures",
    },
    SidebarVisibilityItem {
        id: "music",
        setting_key: "sidebar_show_music",
        label_key: "sidebar.music",
    },
    SidebarVisibilityItem {
        id: "movies",
        setting_key: "sidebar_show_movies",
        label_key: "sidebar.movies",
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarItem {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarSection {
    pub id: String,
    pub items: Vec<SidebarItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarSnapshot {
    pub sections: Vec<SidebarSection>,
}

/// 按 sidebar_show_* 设置过滤侧栏快照：键值为 true 的条目隐藏，空隐藏表原样返回。
pub fn filter_sidebar_snapshot(
    snapshot: &SidebarSnapshot,
    hidden: &BTreeMap<String, bool>,
) -> SidebarSnapshot {
    if hidden.is_empty() {
        return snapshot.clone();
    }
    SidebarSnapshot {
        sections: snapshot
            .sections
            .iter()
            .map(|section| SidebarSection {
                id: section.id.clone(),
                items: section
                    .items
                    .iter()
                    .filter(|item| !hidden.get(&item.id).copied().unwrap_or(false))
                    .cloned()
                    .collect(),
            })
            .collect(),
    }
}

// ---- 自定义侧栏分组（设置键 sidebar_groups_v1） ----

pub const SIDEBAR_GROUPS_KEY: &str = "sidebar_groups_v1";
pub const MAX_GROUP_NAME: usize = 80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarGroup {
    pub id: String,
    pub name: String,
    pub paths: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupError {
    Invalid,
    Duplicate,
    NotFound,
}

impl GroupError {
    pub fn as_str(self) -> &'static str {
        match self {
            GroupError::Invalid => "invalid",
            GroupError::Duplicate => "duplicate",
            GroupError::NotFound => "not_found",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupMutation {
    pub groups: Vec<SidebarGroup>,
    pub error: Option<GroupError>,
    pub group: Option<SidebarGroup>,
}

impl GroupMutation {
    fn error(groups: &[SidebarGroup], error: GroupError) -> Self {
        Self {
            groups: groups.to_vec(),
            error: Some(error),
            group: None,
        }
    }

    fn ok(groups: Vec<SidebarGroup>) -> Self {
        Self {
            groups,
            error: None,
            group: None,
        }
    }
}

pub fn parse_sidebar_groups(raw: Option<&str>) -> Vec<SidebarGroup> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let Some(value) = json::parse(raw) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    let mut ids: HashSet<String> = HashSet::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        let name = obj
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .map(|name| name.chars().take(MAX_GROUP_NAME).collect::<String>())
            .unwrap_or_default();
        if id.is_empty() || name.is_empty() || ids.contains(&id) {
            continue;
        }
        ids.insert(id.clone());
        let mut paths: Vec<String> = Vec::new();
        if let Some(JsonValue::Array(raw_paths)) = obj.get("paths") {
            for path in raw_paths {
                if let Some(path) = path.as_str() {
                    if path.starts_with('/') && !paths.iter().any(|existing| existing == path) {
                        paths.push(path.to_owned());
                    }
                }
            }
        }
        groups.push(SidebarGroup { id, name, paths });
    }
    groups
}

pub fn serialize_sidebar_groups(groups: &[SidebarGroup]) -> String {
    let mut out = String::from("[");
    for (index, group) in groups.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        out.push_str(&json::quote(&group.id));
        out.push_str(",\"name\":");
        out.push_str(&json::quote(&group.name));
        out.push_str(",\"paths\":[");
        for (path_index, path) in group.paths.iter().enumerate() {
            if path_index > 0 {
                out.push(',');
            }
            out.push_str(&json::quote(path));
        }
        out.push_str("]}");
    }
    out.push(']');
    out
}

fn validate_group_name(
    groups: &[SidebarGroup],
    name: &str,
    exclude_id: Option<&str>,
) -> Option<GroupError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_GROUP_NAME {
        return Some(GroupError::Invalid);
    }
    let lower = trimmed.to_lowercase();
    if groups
        .iter()
        .any(|group| Some(group.id.as_str()) != exclude_id && group.name.to_lowercase() == lower)
    {
        return Some(GroupError::Duplicate);
    }
    None
}

fn generate_group_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("g-{millis}-{sequence}")
}

pub fn add_sidebar_group(groups: &[SidebarGroup], name: &str, id: Option<&str>) -> GroupMutation {
    if let Some(error) = validate_group_name(groups, name, None) {
        return GroupMutation::error(groups, error);
    }
    let trimmed = name.trim();
    let mut next_id = id.map(str::trim).unwrap_or("").to_owned();
    if next_id.is_empty() {
        next_id = generate_group_id();
    }
    while groups.iter().any(|group| group.id == next_id) {
        next_id.push('x');
    }
    let group = SidebarGroup {
        id: next_id,
        name: trimmed.to_owned(),
        paths: Vec::new(),
    };
    let mut next = groups.to_vec();
    next.push(group.clone());
    GroupMutation {
        groups: next,
        error: None,
        group: Some(group),
    }
}

pub fn rename_sidebar_group(groups: &[SidebarGroup], id: &str, name: &str) -> GroupMutation {
    if !groups.iter().any(|group| group.id == id) {
        return GroupMutation::error(groups, GroupError::NotFound);
    }
    if let Some(error) = validate_group_name(groups, name, Some(id)) {
        return GroupMutation::error(groups, error);
    }
    let trimmed = name.trim();
    GroupMutation::ok(
        groups
            .iter()
            .map(|group| {
                if group.id == id {
                    SidebarGroup {
                        name: trimmed.to_owned(),
                        ..group.clone()
                    }
                } else {
                    group.clone()
                }
            })
            .collect(),
    )
}

pub fn delete_sidebar_group(groups: &[SidebarGroup], id: &str) -> GroupMutation {
    if !groups.iter().any(|group| group.id == id) {
        return GroupMutation::error(groups, GroupError::NotFound);
    }
    GroupMutation::ok(
        groups
            .iter()
            .filter(|group| group.id != id)
            .cloned()
            .collect(),
    )
}

pub fn add_group_paths(groups: &[SidebarGroup], id: &str, paths: &[String]) -> GroupMutation {
    if !groups.iter().any(|group| group.id == id) {
        return GroupMutation::error(groups, GroupError::NotFound);
    }
    let valid: Vec<&String> = paths.iter().filter(|path| path.starts_with('/')).collect();
    if valid.is_empty() {
        return GroupMutation::ok(groups.to_vec());
    }
    GroupMutation::ok(
        groups
            .iter()
            .map(|group| {
                if group.id != id {
                    return group.clone();
                }
                let mut next_paths = group.paths.clone();
                for path in &valid {
                    if !next_paths.iter().any(|existing| existing == *path) {
                        next_paths.push((*path).clone());
                    }
                }
                SidebarGroup {
                    paths: next_paths,
                    ..group.clone()
                }
            })
            .collect(),
    )
}

pub fn remove_group_path(groups: &[SidebarGroup], id: &str, path: &str) -> GroupMutation {
    if !groups.iter().any(|group| group.id == id) {
        return GroupMutation::error(groups, GroupError::NotFound);
    }
    GroupMutation::ok(
        groups
            .iter()
            .map(|group| {
                if group.id == id {
                    SidebarGroup {
                        paths: group
                            .paths
                            .iter()
                            .filter(|item| item.as_str() != path)
                            .cloned()
                            .collect(),
                        ..group.clone()
                    }
                } else {
                    group.clone()
                }
            })
            .collect(),
    )
}

/// 去掉与容器挂载同路径的磁盘条目，避免同一挂载点在「磁盘」和「挂载」两组重复出现。
pub fn drop_container_mount_disks<T>(
    disks: Vec<T>,
    container_mounts: &[ContainerMount],
    path: impl Fn(&T) -> &str,
) -> Vec<T> {
    disks
        .into_iter()
        .filter(|disk| {
            let disk_path = path(disk);
            !container_mounts
                .iter()
                .filter_map(|mount| mount.path.as_deref())
                .any(|mount_path| mount_path == disk_path)
        })
        .collect()
}

/// 正在运行的容器运行时，在侧栏「挂载」分组里各占一行；退出运行时后自动消失。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerMount {
    pub name: String,
    pub app: String,
    pub path: Option<String>,
}

/// 检测正在运行的 Docker Desktop、OrbStack、Rancher Desktop。
/// 进程内判断是否有同名的运行中进程（macOS 用 `proc_listpids` + `proc_name`），
/// 避免侧栏每次轮询都 fork `pgrep`。
#[cfg(target_os = "macos")]
fn process_running(name: &str) -> bool {
    use std::os::raw::{c_int, c_void};

    extern "C" {
        fn proc_listpids(kind: u32, typeinfo: u32, buffer: *mut c_void, buffersize: c_int)
            -> c_int;
        fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    }
    const PROC_ALL_PIDS: u32 = 1;
    const PID_SIZE: usize = std::mem::size_of::<c_int>();
    unsafe {
        let needed = proc_listpids(PROC_ALL_PIDS, 0, std::ptr::null_mut(), 0);
        if needed <= 0 {
            return false;
        }
        let mut pids: Vec<c_int> = vec![0; needed as usize / PID_SIZE + 128];
        let bytes = proc_listpids(
            PROC_ALL_PIDS,
            0,
            pids.as_mut_ptr() as *mut c_void,
            (pids.len() * PID_SIZE) as c_int,
        );
        if bytes <= 0 {
            return false;
        }
        let count = (bytes as usize / PID_SIZE).min(pids.len());
        let mut buf = [0u8; 64];
        for &pid in &pids[..count] {
            if pid <= 0 {
                continue;
            }
            let len = proc_name(pid, buf.as_mut_ptr() as *mut c_void, buf.len() as u32);
            if len <= 0 {
                continue;
            }
            let bytes = &buf[..(len as usize).min(buf.len())];
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            if &bytes[..end] == name.as_bytes() {
                return true;
            }
        }
    }
    false
}

#[cfg(not(target_os = "macos"))]
fn process_running(_name: &str) -> bool {
    false
}

pub fn detect_container_mounts() -> Vec<ContainerMount> {
    // (进程名, 应用名, 显示名)
    const CANDIDATES: &[(&str, &str, &str)] = &[
        ("Docker Desktop", "Docker", "Docker"),
        ("OrbStack", "OrbStack", "OrbStack"),
        ("Rancher Desktop", "Rancher Desktop", "Rancher Desktop"),
    ];
    let mut out = Vec::new();
    for (process, app, name) in CANDIDATES {
        let running = process_running(process);
        if !running {
            continue;
        }
        // OrbStack 运行时把容器、镜像、卷的文件视图挂在 ~/OrbStack。
        let path = if *app == "OrbStack" {
            std::env::var_os("HOME")
                .map(|home| std::path::PathBuf::from(home).join("OrbStack"))
                .filter(|dir| dir.is_dir())
                .map(|dir| dir.to_string_lossy().into_owned())
        } else {
            None
        };
        out.push(ContainerMount {
            name: (*name).to_owned(),
            app: (*app).to_owned(),
            path,
        });
    }
    out
}

/// 让容器运行时退出应用，相当于把它的挂载「推出」。
pub fn quit_container_runtime(app: &str) {
    let _ = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", &format!("tell application \"{app}\" to quit")])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn load_prefs_falls_back_and_filters() {
        assert_eq!(load_prefs(None), default_prefs());
        assert_eq!(load_prefs(Some("{oops")), default_prefs());
        let prefs = load_prefs(Some(r#"{"width":9999,"pins":["/a",42,"relative"]}"#));
        assert_eq!(prefs.width, MAX_WIDTH);
        assert!(prefs.collapsed.is_empty());
        assert_eq!(prefs.pins, strings(&["/a"]));
    }

    #[test]
    fn prefs_roundtrip() {
        let prefs = SidebarPrefs {
            width: 200,
            collapsed: BTreeMap::from([("locations".to_owned(), true)]),
            pins: strings(&["/Users"]),
        };
        assert_eq!(load_prefs(Some(&serialize_prefs(&prefs))), prefs);
    }

    #[test]
    fn clamp_width_bounds_and_nan() {
        assert_eq!(clamp_width(10.0), 150);
        assert_eq!(clamp_width(240.0), 240);
        assert_eq!(clamp_width(999.0), MAX_WIDTH);
        assert_eq!(clamp_width(f64::NAN), DEFAULT_WIDTH);
    }

    #[test]
    fn toggle_section_collapsed_flips_one_section() {
        let first = toggle_section_collapsed(&BTreeMap::new(), "favorites");
        assert_eq!(first.get("favorites"), Some(&true));
        let second = toggle_section_collapsed(&first, "favorites");
        assert_eq!(second.get("favorites"), Some(&false));
    }

    #[test]
    fn move_pin_add_remove() {
        let abc = strings(&["/a", "/b", "/c"]);
        assert_eq!(move_pin(&abc, 0, 2), strings(&["/b", "/c", "/a"]));
        let ab = strings(&["/a", "/b"]);
        assert_eq!(move_pin(&ab, 5, 0), ab);
        assert_eq!(add_pin(&strings(&["/a"]), "/b"), strings(&["/a", "/b"]));
        assert_eq!(add_pin(&strings(&["/a"]), "/a"), strings(&["/a"]));
        assert_eq!(remove_pin(&strings(&["/a", "/b"]), "/a"), strings(&["/b"]));
    }

    #[test]
    fn folder_name_last_segment() {
        assert_eq!(folder_name("/Users/me/Documents"), "Documents");
        assert_eq!(folder_name("/"), "/");
    }

    #[test]
    fn container_mount_disks_are_dropped_from_disk_list() {
        let mounts = vec![
            ContainerMount {
                name: "OrbStack".into(),
                app: "OrbStack".into(),
                path: Some("/Users/me/OrbStack".into()),
            },
            ContainerMount {
                name: "Docker".into(),
                app: "Docker".into(),
                path: None,
            },
        ];
        let disks = vec![
            ("/Volumes/Data", "Data"),
            ("/Users/me/OrbStack", "OrbStack"),
            ("/", "Macintosh HD"),
        ];
        let kept = drop_container_mount_disks(disks, &mounts, |disk| disk.0);
        assert_eq!(kept, vec![("/Volumes/Data", "Data"), ("/", "Macintosh HD")]);
    }

    #[test]
    fn cloud_service_for_detects_providers() {
        assert_eq!(
            cloud_service_for(
                Some("ui.760"),
                Some("/Users/me/Library/Mobile Documents/com~apple~CloudDocs")
            ),
            CloudService::Icloud
        );
        assert_eq!(
            cloud_service_for(
                Some("OneDrive"),
                Some("/Users/me/Library/CloudStorage/OneDrive-Personal")
            ),
            CloudService::Onedrive
        );
        assert_eq!(
            cloud_service_for(
                Some("Google Drive"),
                Some("/Users/me/Library/CloudStorage/GoogleDrive-me@example.com")
            ),
            CloudService::GoogleDrive
        );
        assert_eq!(
            cloud_service_for(
                Some("Dropbox"),
                Some("/Users/me/Library/CloudStorage/Dropbox")
            ),
            CloudService::Dropbox
        );
        assert_eq!(
            cloud_service_for(Some("Box"), Some("/Users/me/Library/CloudStorage/Box-Box")),
            CloudService::Cloud
        );
    }

    #[test]
    fn filter_sidebar_snapshot_hides_disabled() {
        let snapshot = SidebarSnapshot {
            sections: vec![
                SidebarSection {
                    id: "favorites".to_owned(),
                    items: strings(&["workbench", "trash", "home"])
                        .into_iter()
                        .map(|id| SidebarItem { id })
                        .collect(),
                },
                SidebarSection {
                    id: "locations".to_owned(),
                    items: strings(&["volume:/", "network"])
                        .into_iter()
                        .map(|id| SidebarItem { id })
                        .collect(),
                },
            ],
        };
        let hidden = BTreeMap::from([("trash".to_owned(), true), ("volume:/".to_owned(), true)]);
        let filtered = filter_sidebar_snapshot(&snapshot, &hidden);
        let ids: Vec<Vec<&str>> = filtered
            .sections
            .iter()
            .map(|section| section.items.iter().map(|item| item.id.as_str()).collect())
            .collect();
        assert_eq!(ids, vec![vec!["workbench", "home"], vec!["network"]]);
        assert_eq!(
            filter_sidebar_snapshot(&snapshot, &BTreeMap::new()),
            snapshot
        );
    }

    #[test]
    fn parse_favorite_order_dedupes_and_completes() {
        let defaults: Vec<String> = DEFAULT_FAVORITE_ORDER
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        assert_eq!(parse_favorite_order(None), defaults);
        let parsed = parse_favorite_order(Some(
            "pin:/Users/me/Work, downloads, trash, pin:/Users/me/Work, bogus",
        ));
        assert_eq!(parsed[0], "pin:/Users/me/Work");
        assert_eq!(parsed[1], "downloads");
        assert_eq!(parsed[2], "trash");
        for id in DEFAULT_FAVORITE_ORDER {
            assert!(parsed.iter().any(|item| item == id));
        }
        assert_eq!(serialize_favorite_order(&parsed), parsed.join(","));
    }

    #[test]
    fn merge_favorite_order_cleans_and_appends() {
        let merged = merge_favorite_order(
            &strings(&["pin:/old", "downloads", "pin:/a", "trash"]),
            &strings(&["/a", "/b"]),
        );
        assert_eq!(
            &merged[..3],
            &strings(&["downloads", "pin:/a", "trash"])[..]
        );
        assert!(!merged.iter().any(|id| id == "pin:/old"));
        assert_eq!(merged.last().map(String::as_str), Some("pin:/b"));
    }

    #[test]
    fn move_and_insert_favorite_token() {
        let order = strings(&["trash", "home", "pin:/a"]);
        assert_eq!(
            move_favorite_token(&order, "trash", "home", true),
            strings(&["home", "trash", "pin:/a"])
        );
        assert_eq!(
            move_favorite_token(&order, "pin:/a", "home", false),
            strings(&["trash", "pin:/a", "home"])
        );
        assert_eq!(move_favorite_token(&order, "trash", "trash", true), order);
        assert_eq!(
            insert_favorite_token(&order, &pin_token("/b"), Some("home"), false),
            strings(&["trash", "pin:/b", "home", "pin:/a"])
        );
        assert_eq!(
            insert_favorite_token(&order, &pin_token("/b"), None, true),
            strings(&["trash", "home", "pin:/a", "pin:/b"])
        );
    }

    #[test]
    fn insert_favorite_tokens_preserves_order() {
        let order = strings(&["trash", "home", "pin:/a"]);
        let tokens = strings(&["pin:/b", "pin:/c"]);
        assert_eq!(
            insert_favorite_tokens(&order, &tokens, Some("home"), false),
            strings(&["trash", "pin:/b", "pin:/c", "home", "pin:/a"])
        );
        assert_eq!(
            insert_favorite_tokens(&order, &tokens, Some("home"), true),
            strings(&["trash", "home", "pin:/b", "pin:/c", "pin:/a"])
        );
        assert_eq!(
            insert_favorite_tokens(&order, &tokens, None, true),
            strings(&["trash", "home", "pin:/a", "pin:/b", "pin:/c"])
        );
    }

    #[test]
    fn sidebar_groups_add_validates_and_roundtrips() {
        let created = add_sidebar_group(&[], " 工作 ", Some("g1"));
        assert_eq!(created.error, None);
        assert_eq!(created.groups[0].name, "工作");
        assert_eq!(
            add_sidebar_group(&created.groups, "工作", Some("g2")).error,
            Some(GroupError::Duplicate)
        );
        assert_eq!(
            add_sidebar_group(&created.groups, "   ", Some("g3")).error,
            Some(GroupError::Invalid)
        );
        assert_eq!(
            add_sidebar_group(&created.groups, &"x".repeat(81), Some("g3")).error,
            Some(GroupError::Invalid)
        );
        let restored = parse_sidebar_groups(Some(&serialize_sidebar_groups(&created.groups)));
        assert_eq!(restored, created.groups);
    }

    #[test]
    fn sidebar_groups_rename_paths_delete() {
        let mut groups = add_sidebar_group(&[], "A", Some("g1")).groups;
        groups = rename_sidebar_group(&groups, "g1", "B").groups;
        assert_eq!(groups[0].name, "B");
        assert_eq!(
            rename_sidebar_group(&groups, "missing", "C").error,
            Some(GroupError::NotFound)
        );
        groups = add_group_paths(
            &groups,
            "g1",
            &strings(&["/Users/me/Docs", "/Users/me/Docs", "relative"]),
        )
        .groups;
        assert_eq!(groups[0].paths, strings(&["/Users/me/Docs"]));
        groups = remove_group_path(&groups, "g1", "/Users/me/Docs").groups;
        assert!(groups[0].paths.is_empty());
        groups = delete_sidebar_group(&groups, "g1").groups;
        assert!(groups.is_empty());
    }

    #[test]
    fn parse_sidebar_groups_ignores_corrupt_duplicates() {
        assert!(parse_sidebar_groups(None).is_empty());
        assert!(parse_sidebar_groups(Some("{bad")).is_empty());
        assert!(parse_sidebar_groups(Some("{}")).is_empty());
        let parsed = parse_sidebar_groups(Some(
            r#"[{"id":"a","name":"A","paths":["/x","y"]},{"id":"a","name":"dup"}]"#,
        ));
        assert_eq!(
            parsed,
            vec![SidebarGroup {
                id: "a".to_owned(),
                name: "A".to_owned(),
                paths: strings(&["/x"]),
            }]
        );
    }
}

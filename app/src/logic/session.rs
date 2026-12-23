//! 会话快照与目录偏好的解析/合并（对应 TS 的 lib/session.ts）。
//!
//! 仅用标准库，因此内置一个最小的 JSON 解析/序列化实现（支持对象、数组、字符串、
//! 数字、布尔、null 与转义，保留未知字段原值）。序列化输出紧凑 JSON，字段名与
//! TS `JSON.stringify` 对齐：会话快照使用 camelCase 白名单字段，目录偏好写回
//! PascalCase 字段名与数字枚举。
//!
//! 长度/切片语义：TS 的 `startsWith("/")`、字段名比较都按字符进行，Rust 的
//! `starts_with('/')` 等价；未使用 UTF-16 长度做索引。

use super::panes::PaneSizes;
use super::path::History;
use super::sort::{
    group_field_key, parse_group_field, parse_sort_field, parse_sort_priority, sort_field_key,
    sort_priority_key, GroupField, SettingValue, SortField, SortPriority, SortSettings,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Grid,
    List,
    Columns,
    Gallery,
    Tree,
}

const VIEW_MODES: [ViewMode; 5] = [
    ViewMode::Grid,
    ViewMode::List,
    ViewMode::Columns,
    ViewMode::Gallery,
    ViewMode::Tree,
];

pub fn parse_view_mode(value: &SettingValue) -> Option<ViewMode> {
    match value {
        SettingValue::Number(n) => {
            if n.is_finite() && *n >= 0.0 && n.fract() == 0.0 {
                VIEW_MODES.get(*n as usize).copied()
            } else {
                None
            }
        }
        SettingValue::String(s) => match s.to_lowercase().as_str() {
            "grid" => Some(ViewMode::Grid),
            "list" => Some(ViewMode::List),
            "column" | "columns" => Some(ViewMode::Columns),
            "gallery" => Some(ViewMode::Gallery),
            "tree" => Some(ViewMode::Tree),
            _ => None,
        },
        _ => None,
    }
}

fn view_mode_to_number(mode: ViewMode) -> usize {
    VIEW_MODES.iter().position(|m| *m == mode).unwrap_or(0)
}

fn view_mode_key(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Grid => "grid",
        ViewMode::List => "list",
        ViewMode::Columns => "columns",
        ViewMode::Gallery => "gallery",
        ViewMode::Tree => "tree",
    }
}

/// 写回 app_settings 的全局 ViewMode 时使用枚举名称。
pub fn view_mode_setting_name(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Grid => "Grid",
        ViewMode::List => "List",
        ViewMode::Columns => "Column",
        ViewMode::Gallery => "Gallery",
        ViewMode::Tree => "Tree",
    }
}

pub const SESSION_KEY: &str = "session_state";

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSnapshot {
    pub path: String,
    pub history: History,
    pub recent: Vec<String>,
    pub view_mode: ViewMode,
    pub layout: Option<String>,
    pub panes: Option<Vec<String>>,
    pub active_pane: Option<usize>,
    pub sort: Option<SortSettings>,
    /// 窗格网格里用户拖出来的列宽与列内行高；为空时用布局模板的默认权重。
    pub pane_sizes: Option<PaneSizes>,
}

const PANE_LAYOUTS: &[&str] = &[
    "Single",
    "TwoColumns",
    "TwoRows",
    "ThreeColumns",
    "ThreeRows",
    "MainLeftTwoRowsRight",
    "MainRightTwoRowsLeft",
    "FourGrid",
    "FourColumns",
    "FourRows",
    "MainLeftThreeRowsRight",
    "MainRightThreeRowsLeft",
];

fn is_pane_layout(value: &str) -> bool {
    PANE_LAYOUTS.contains(&value)
}

fn fallback_session(fallback_path: &str) -> SessionSnapshot {
    SessionSnapshot {
        path: fallback_path.to_string(),
        history: History {
            entries: Vec::new(),
            index: -1,
        },
        recent: Vec::new(),
        view_mode: ViewMode::Grid,
        layout: None,
        panes: None,
        active_pane: None,
        sort: None,
        pane_sizes: None,
    }
}

/// 解析会话快照；损坏或缺失输入回退默认路径、空历史、网格视图。
pub fn parse_session(raw: Option<&str>, fallback_path: &str) -> SessionSnapshot {
    let Some(raw) = raw else {
        return fallback_session(fallback_path);
    };
    if raw.is_empty() {
        return fallback_session(fallback_path);
    }
    let Ok(JsonValue::Object(data)) = parse_json(raw) else {
        return fallback_session(fallback_path);
    };

    let path = match get(&data, "path") {
        Some(JsonValue::String(s)) if s.starts_with('/') => s.clone(),
        _ => fallback_path.to_string(),
    };

    let (entries, raw_index): (Vec<String>, Option<JsonValue>) = match get(&data, "history") {
        Some(JsonValue::Object(history)) => {
            let entries = match get(history, "entries") {
                Some(JsonValue::Array(items)) => items
                    .iter()
                    .filter_map(|item| match item {
                        JsonValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            (entries, get(history, "index").cloned())
        }
        _ => (Vec::new(), None),
    };
    let index = match raw_index {
        Some(JsonValue::Number(n))
            if n.is_finite() && n.fract() == 0.0 && n >= 0.0 && n < entries.len() as f64 =>
        {
            n as i32
        }
        _ => entries.len() as i32 - 1,
    };

    let recent = match get(&data, "recent") {
        Some(JsonValue::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                JsonValue::String(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };

    let view_mode = get(&data, "viewMode")
        .and_then(|v| parse_view_mode(&to_setting(v)))
        .unwrap_or(ViewMode::Grid);

    let mut session = SessionSnapshot {
        path,
        history: History { entries, index },
        recent,
        view_mode,
        layout: None,
        panes: None,
        active_pane: None,
        sort: None,
        pane_sizes: None,
    };

    if let Some(JsonValue::String(layout)) = get(&data, "layout") {
        if is_pane_layout(layout) {
            session.layout = Some(layout.clone());
        }
    }

    // TS: rawData.sort && typeof rawData.sort === "object" ? rawData.sort : rawData
    // null 为 falsy 走根对象；数组是 object 但取不到属性，等价于空对象。
    let raw_sort: &[(String, JsonValue)] = match get(&data, "sort") {
        Some(JsonValue::Object(obj)) => obj.as_slice(),
        Some(JsonValue::Array(_)) => &[],
        _ => data.as_slice(),
    };
    let sort_field = get(raw_sort, "sortField").and_then(|v| parse_sort_field(&to_setting(v)));
    let sort_ascending = match get(raw_sort, "sortAscending") {
        Some(JsonValue::Bool(b)) => Some(*b),
        _ => None,
    };
    let sort_priority =
        get(raw_sort, "sortPriority").and_then(|v| parse_sort_priority(&to_setting(v)));
    let group_field = get(raw_sort, "groupField").and_then(|v| parse_group_field(&to_setting(v)));
    if let (Some(sort_field), Some(sort_ascending), Some(sort_priority), Some(group_field)) =
        (sort_field, sort_ascending, sort_priority, group_field)
    {
        session.sort = Some(SortSettings {
            sort_field,
            sort_ascending,
            sort_priority,
            group_field,
        });
    }

    if let Some(JsonValue::Array(items)) = get(&data, "panes") {
        let valid = !items.is_empty()
            && items
                .iter()
                .all(|item| matches!(item, JsonValue::String(s) if s.starts_with('/')));
        if valid {
            let panes: Vec<String> = items
                .iter()
                .map(|item| match item {
                    JsonValue::String(s) => s.clone(),
                    _ => unreachable!(),
                })
                .collect();
            let active = match get(&data, "activePane") {
                Some(JsonValue::Number(n))
                    if n.is_finite()
                        && n.fract() == 0.0
                        && *n >= 0.0
                        && *n < panes.len() as f64 =>
                {
                    Some(*n as usize)
                }
                _ => None,
            };
            session.panes = Some(panes);
            session.active_pane = active;
        }
    }

    if let Some(JsonValue::Object(sizes)) = get(&data, "paneSizes") {
        let columns = match get(sizes, "columns") {
            Some(JsonValue::Array(items)) => items
                .iter()
                .map(|item| match item {
                    JsonValue::Number(n) if n.is_finite() && *n > 0.0 => Some(*n as f32),
                    _ => None,
                })
                .collect::<Option<Vec<f32>>>(),
            _ => None,
        };
        let rows = match get(sizes, "rows") {
            Some(JsonValue::Array(items)) => items
                .iter()
                .map(|item| match item {
                    JsonValue::Array(row) => row
                        .iter()
                        .map(|value| match value {
                            JsonValue::Number(n) if n.is_finite() && *n > 0.0 => Some(*n as f32),
                            _ => None,
                        })
                        .collect::<Option<Vec<f32>>>(),
                    _ => None,
                })
                .collect::<Option<Vec<Vec<f32>>>>(),
            _ => None,
        };
        let layout = match get(sizes, "layout") {
            Some(JsonValue::String(name)) => super::panes::PaneLayout::from_str(name),
            _ => session
                .layout
                .as_deref()
                .and_then(super::panes::PaneLayout::from_str),
        };
        if let (Some(columns), Some(rows)) = (columns, rows) {
            if !columns.is_empty() {
                session.pane_sizes = Some(PaneSizes {
                    layout,
                    columns,
                    rows,
                });
            }
        }
    }

    session
}

/// 序列化会话快照：只输出白名单字段，可选字段为 `None` 时省略。
pub fn serialize_session(session: &SessionSnapshot) -> String {
    let mut fields: Vec<(String, JsonValue)> = vec![
        ("path".to_string(), JsonValue::String(session.path.clone())),
        (
            "history".to_string(),
            JsonValue::Object(vec![
                (
                    "entries".to_string(),
                    JsonValue::Array(
                        session
                            .history
                            .entries
                            .iter()
                            .map(|e| JsonValue::String(e.clone()))
                            .collect(),
                    ),
                ),
                (
                    "index".to_string(),
                    JsonValue::Number(session.history.index as f64),
                ),
            ]),
        ),
        (
            "recent".to_string(),
            JsonValue::Array(
                session
                    .recent
                    .iter()
                    .map(|e| JsonValue::String(e.clone()))
                    .collect(),
            ),
        ),
        (
            "viewMode".to_string(),
            JsonValue::String(view_mode_key(session.view_mode).to_string()),
        ),
    ];
    if let Some(layout) = &session.layout {
        fields.push(("layout".to_string(), JsonValue::String(layout.clone())));
    }
    if let Some(panes) = &session.panes {
        fields.push((
            "panes".to_string(),
            JsonValue::Array(panes.iter().map(|p| JsonValue::String(p.clone())).collect()),
        ));
    }
    if let Some(active_pane) = session.active_pane {
        fields.push((
            "activePane".to_string(),
            JsonValue::Number(active_pane as f64),
        ));
    }
    if let Some(sizes) = &session.pane_sizes {
        let mut size_fields = vec![
            (
                "columns".to_string(),
                JsonValue::Array(
                    sizes
                        .columns
                        .iter()
                        .map(|size| JsonValue::Number(*size as f64))
                        .collect(),
                ),
            ),
            (
                "rows".to_string(),
                JsonValue::Array(
                    sizes
                        .rows
                        .iter()
                        .map(|row| {
                            JsonValue::Array(
                                row.iter()
                                    .map(|size| JsonValue::Number(*size as f64))
                                    .collect(),
                            )
                        })
                        .collect(),
                ),
            ),
        ];
        if let Some(layout) = sizes.layout {
            size_fields.push((
                "layout".to_string(),
                JsonValue::String(layout.as_str().to_string()),
            ));
        }
        fields.push(("paneSizes".to_string(), JsonValue::Object(size_fields)));
    }
    if let Some(sort) = &session.sort {
        fields.push((
            "sort".to_string(),
            JsonValue::Object(vec![
                (
                    "sortField".to_string(),
                    JsonValue::String(sort_field_key(sort.sort_field).to_string()),
                ),
                (
                    "sortAscending".to_string(),
                    JsonValue::Bool(sort.sort_ascending),
                ),
                (
                    "sortPriority".to_string(),
                    JsonValue::String(sort_priority_key(sort.sort_priority).to_string()),
                ),
                (
                    "groupField".to_string(),
                    JsonValue::String(group_field_key(sort.group_field).to_string()),
                ),
            ]),
        ));
    }
    serialize_json(&JsonValue::Object(fields))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectoryPrefs {
    pub view_mode: Option<ViewMode>,
    pub sort_field: Option<SortField>,
    pub sort_ascending: Option<bool>,
    pub sort_priority: Option<SortPriority>,
    pub group_field: Option<GroupField>,
    pub info_panel: Option<bool>,
    pub preview_pane: Option<bool>,
}

/// 解析目录偏好；兼容 PascalCase 字段与数字枚举，其余字段忽略但合并时原样保留。
pub fn parse_directory_prefs(raw: Option<&str>) -> DirectoryPrefs {
    let Some(raw) = raw else {
        return DirectoryPrefs::default();
    };
    if raw.is_empty() {
        return DirectoryPrefs::default();
    }
    let Ok(JsonValue::Object(data)) = parse_json(raw) else {
        return DirectoryPrefs::default();
    };
    let mut prefs = DirectoryPrefs::default();

    if let Some(v) = first_non_null(&data, &["ViewMode", "viewMode"]) {
        prefs.view_mode = parse_view_mode(&to_setting(v));
    }
    if let Some(v) = first_non_null(&data, &["Sort", "sortField", "sort"]) {
        prefs.sort_field = parse_sort_field(&to_setting(v));
    }
    if let Some(JsonValue::Bool(b)) =
        first_non_null(&data, &["Ascending", "sortAscending", "ascending"])
    {
        prefs.sort_ascending = Some(*b);
    }
    if let Some(v) = first_non_null(&data, &["Priority", "sortPriority", "priority"]) {
        prefs.sort_priority = parse_sort_priority(&to_setting(v));
    }
    if let Some(v) = first_non_null(&data, &["GroupField", "groupField"]) {
        prefs.group_field = parse_group_field(&to_setting(v));
    }
    if let Some(JsonValue::Bool(b)) = first_non_null(&data, &["InfoPanel", "infoPanel"]) {
        prefs.info_panel = Some(*b);
    }
    if let Some(JsonValue::Bool(b)) = first_non_null(&data, &["PreviewPane", "previewPane"]) {
        prefs.preview_pane = Some(*b);
    }
    prefs
}

/// 合并目录偏好并保留未知字段，统一用 PascalCase 字段名与数字枚举写回。
pub fn merge_directory_prefs(raw: Option<&str>, patch: &DirectoryPrefs) -> String {
    let mut base: Vec<(String, JsonValue)> = Vec::new();
    if let Some(raw) = raw {
        if !raw.is_empty() {
            if let Ok(JsonValue::Object(obj)) = parse_json(raw) {
                base = obj;
            }
        }
    }
    if let Some(mode) = patch.view_mode {
        obj_set(
            &mut base,
            "ViewMode",
            JsonValue::Number(view_mode_to_number(mode) as f64),
        );
        obj_remove(&mut base, "viewMode");
    }
    if let Some(field) = patch.sort_field {
        let index = match field {
            SortField::Name => 0,
            SortField::Modified => 1,
            SortField::Size => 2,
            SortField::Type => 3,
        };
        obj_set(&mut base, "Sort", JsonValue::Number(index as f64));
        obj_remove(&mut base, "sortField");
        obj_remove(&mut base, "sort");
    }
    if let Some(ascending) = patch.sort_ascending {
        obj_set(&mut base, "Ascending", JsonValue::Bool(ascending));
        obj_remove(&mut base, "sortAscending");
        obj_remove(&mut base, "ascending");
    }
    if let Some(priority) = patch.sort_priority {
        let index = match priority {
            SortPriority::Files => 0,
            SortPriority::Folders => 1,
            SortPriority::None => 2,
        };
        obj_set(&mut base, "Priority", JsonValue::Number(index as f64));
        obj_remove(&mut base, "sortPriority");
        obj_remove(&mut base, "priority");
    }
    if let Some(group) = patch.group_field {
        let index = match group {
            GroupField::None => 0,
            GroupField::Type => 1,
            GroupField::Modified => 2,
            GroupField::Size => 3,
        };
        obj_set(&mut base, "GroupField", JsonValue::Number(index as f64));
        obj_remove(&mut base, "groupField");
    }
    if let Some(info_panel) = patch.info_panel {
        obj_set(&mut base, "InfoPanel", JsonValue::Bool(info_panel));
        obj_remove(&mut base, "infoPanel");
    }
    if let Some(preview_pane) = patch.preview_pane {
        obj_set(&mut base, "PreviewPane", JsonValue::Bool(preview_pane));
        obj_remove(&mut base, "previewPane");
    }
    serialize_json(&JsonValue::Object(base))
}

// ---- 最小 JSON 实现（仅标准库） ----

#[derive(Debug, Clone, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

fn get<'a>(obj: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    obj.iter().find(|(k, _)| k == key).map(|(_, value)| value)
}

fn first_non_null<'a>(obj: &'a [(String, JsonValue)], keys: &[&str]) -> Option<&'a JsonValue> {
    for key in keys {
        if let Some(value) = get(obj, key) {
            if !matches!(value, JsonValue::Null) {
                return Some(value);
            }
        }
    }
    None
}

fn obj_set(obj: &mut Vec<(String, JsonValue)>, key: &str, value: JsonValue) {
    if let Some((_, existing)) = obj.iter_mut().find(|(k, _)| k == key) {
        *existing = value;
    } else {
        obj.push((key.to_string(), value));
    }
}

fn obj_remove(obj: &mut Vec<(String, JsonValue)>, key: &str) {
    obj.retain(|(k, _)| k != key);
}

fn to_setting(value: &JsonValue) -> SettingValue<'_> {
    match value {
        JsonValue::String(s) => SettingValue::String(s),
        JsonValue::Number(n) => SettingValue::Number(*n),
        JsonValue::Bool(b) => SettingValue::Bool(*b),
        _ => SettingValue::Null,
    }
}

fn parse_json(input: &str) -> Result<JsonValue, ()> {
    let mut parser = JsonParser {
        input: input.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.input.len() {
        return Err(());
    }
    Ok(value)
}

struct JsonParser<'a> {
    input: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.input.len()
            && matches!(self.input[self.pos], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, ()> {
        self.skip_ws();
        match self.peek().ok_or(())? {
            b'n' => {
                self.expect_literal(b"null")?;
                Ok(JsonValue::Null)
            }
            b't' => {
                self.expect_literal(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            b'f' => {
                self.expect_literal(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            b'"' => Ok(JsonValue::String(self.parse_string()?)),
            b'[' => self.parse_array(),
            b'{' => self.parse_object(),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(()),
        }
    }

    fn expect_literal(&mut self, literal: &[u8]) -> Result<(), ()> {
        if self.input.get(self.pos..self.pos + literal.len()) == Some(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        if self.peek() != Some(b'"') {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let start = self.pos;
            while self.pos < self.input.len() {
                let byte = self.input[self.pos];
                if byte == b'"' || byte == b'\\' || byte < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            if self.pos > start {
                let chunk = std::str::from_utf8(&self.input[start..self.pos]).map_err(|_| ())?;
                out.push_str(chunk);
            }
            let byte = self.peek().ok_or(())?;
            if byte == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if byte < 0x20 {
                return Err(());
            }
            // 反斜杠转义
            self.pos += 1;
            let escape = self.peek().ok_or(())?;
            self.pos += 1;
            match escape {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000C}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let code = self.parse_hex4()?;
                    if (0xD800..=0xDBFF).contains(&code) {
                        if self.input.get(self.pos) == Some(&b'\\')
                            && self.input.get(self.pos + 1) == Some(&b'u')
                        {
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(());
                            }
                            let combined = 0x10000
                                + (((code - 0xD800) as u32) << 10)
                                + ((low - 0xDC00) as u32);
                            out.push(char::from_u32(combined).ok_or(())?);
                        } else {
                            return Err(());
                        }
                    } else if (0xDC00..=0xDFFF).contains(&code) {
                        return Err(());
                    } else {
                        out.push(char::from_u32(code as u32).ok_or(())?);
                    }
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, ()> {
        if self.pos + 4 > self.input.len() {
            return Err(());
        }
        let text = std::str::from_utf8(&self.input[self.pos..self.pos + 4]).map_err(|_| ())?;
        let value = u16::from_str_radix(text, 16).map_err(|_| ())?;
        self.pos += 4;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<JsonValue, ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(());
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(());
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(());
            }
        }
        let text = std::str::from_utf8(&self.input[start..self.pos]).map_err(|_| ())?;
        let number: f64 = text.parse().map_err(|_| ())?;
        if !number.is_finite() {
            return Err(());
        }
        Ok(JsonValue::Number(number))
    }

    fn parse_array(&mut self) -> Result<JsonValue, ()> {
        self.pos += 1; // [
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, ()> {
        self.pos += 1; // {
        let mut entries: Vec<(String, JsonValue)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(());
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(());
            }
            self.pos += 1;
            let value = self.parse_value()?;
            if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == &key) {
                *existing = value;
            } else {
                entries.push((key, value));
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => return Err(()),
            }
        }
    }
}

fn serialize_json(value: &JsonValue) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn write_json(value: &JsonValue, out: &mut String) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => {
            if !n.is_finite() {
                out.push_str("null");
            } else if *n == 0.0 {
                out.push('0');
            } else if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
                out.push_str(&format!("{}", (*n) as i64));
            } else {
                out.push_str(&format!("{}", n));
            }
        }
        JsonValue::String(s) => write_json_string(s, out),
        JsonValue::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        JsonValue::Object(entries) => {
            out.push('{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_string(key, out);
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_session(path: &str) -> SessionSnapshot {
        SessionSnapshot {
            path: path.to_string(),
            history: History {
                entries: Vec::new(),
                index: -1,
            },
            recent: Vec::new(),
            view_mode: ViewMode::Grid,
            layout: None,
            panes: None,
            active_pane: None,
            sort: None,
            pane_sizes: None,
        }
    }

    fn json_eq(a: &JsonValue, b: &JsonValue) -> bool {
        match (a, b) {
            (JsonValue::Null, JsonValue::Null) => true,
            (JsonValue::Bool(x), JsonValue::Bool(y)) => x == y,
            (JsonValue::Number(x), JsonValue::Number(y)) => x == y,
            (JsonValue::String(x), JsonValue::String(y)) => x == y,
            (JsonValue::Array(x), JsonValue::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y.iter()).all(|(l, r)| json_eq(l, r))
            }
            (JsonValue::Object(x), JsonValue::Object(y)) => {
                x.len() == y.len()
                    && x.iter().all(|(key, value)| {
                        y.iter()
                            .find(|(other, _)| other == key)
                            .map(|(_, other)| json_eq(value, other))
                            .unwrap_or(false)
                    })
            }
            _ => false,
        }
    }

    #[test]
    fn parse_session_falls_back_on_corrupt() {
        let fallback = base_session("/Users");
        assert_eq!(parse_session(None, "/Users"), fallback);
        assert_eq!(parse_session(Some("not json"), "/Users"), fallback);
        assert_eq!(
            parse_session(Some(r#"{"path":"relative","viewMode":"grid"}"#), "/Users"),
            fallback
        );
    }

    #[test]
    fn parse_session_fixes_out_of_range_history_index() {
        let session = parse_session(
            Some(r#"{"path":"/a","history":{"entries":["/a","/b"],"index":9},"recent":["/b",1]}"#),
            "/Users",
        );
        assert_eq!(session.history.index, 1);
        assert_eq!(session.recent, vec!["/b".to_string()]);
    }

    #[test]
    fn session_roundtrip() {
        let session = SessionSnapshot {
            path: "/a".to_string(),
            history: History {
                entries: vec!["/a".to_string(), "/b".to_string()],
                index: 1,
            },
            recent: vec!["/b".to_string()],
            view_mode: ViewMode::Grid,
            layout: None,
            panes: None,
            active_pane: None,
            sort: None,
            pane_sizes: None,
        };
        assert_eq!(
            parse_session(Some(&serialize_session(&session)), "/Users"),
            session
        );
    }

    #[test]
    fn session_layout_panes_active_pane_roundtrip() {
        let session = SessionSnapshot {
            path: "/a".to_string(),
            history: History {
                entries: vec!["/a".to_string(), "/b".to_string()],
                index: 1,
            },
            recent: vec!["/b".to_string()],
            view_mode: ViewMode::Grid,
            layout: Some("TwoColumns".to_string()),
            panes: Some(vec!["/a".to_string(), "/b".to_string()]),
            active_pane: Some(1),
            sort: None,
            pane_sizes: None,
        };
        assert_eq!(
            parse_session(Some(&serialize_session(&session)), "/Users"),
            session
        );
    }

    #[test]
    fn session_invalid_new_fields_ignored() {
        let session = parse_session(
            Some(r#"{"path":"/a","layout":"Grid","panes":["/a","relative"],"activePane":0}"#),
            "/Users",
        );
        assert_eq!(session.layout, None);
        assert_eq!(session.panes, None);
        assert_eq!(session.active_pane, None);

        let out_of_range = parse_session(
            Some(r#"{"path":"/a","layout":"TwoRows","panes":["/a"],"activePane":1}"#),
            "/Users",
        );
        assert_eq!(out_of_range.layout.as_deref(), Some("TwoRows"));
        assert_eq!(out_of_range.panes, Some(vec!["/a".to_string()]));
        assert_eq!(out_of_range.active_pane, None);

        let empty = parse_session(Some(r#"{"path":"/a","panes":[]}"#), "/Users");
        assert_eq!(empty.panes, None);
    }

    #[test]
    fn session_sort_roundtrip_and_invalid_ignored() {
        let session = SessionSnapshot {
            path: "/a".to_string(),
            history: History {
                entries: vec!["/a".to_string()],
                index: 0,
            },
            recent: Vec::new(),
            view_mode: ViewMode::List,
            layout: None,
            panes: None,
            active_pane: None,
            sort: Some(SortSettings {
                sort_field: SortField::Modified,
                sort_ascending: false,
                sort_priority: SortPriority::Files,
                group_field: GroupField::Size,
            }),
            pane_sizes: None,
        };
        assert_eq!(
            parse_session(Some(&serialize_session(&session)), "/Users"),
            session
        );

        let invalid = parse_session(
            Some(
                r#"{"path":"/a","sort":{"sortField":"unknown","sortAscending":false,"sortPriority":"files","groupField":"size"}}"#,
            ),
            "/Users",
        );
        assert_eq!(invalid.sort, None);
    }

    #[test]
    fn session_snapshot_excludes_extra_fields() {
        let session = parse_session(
            Some(
                r#"{"path":"/a","history":{"entries":["/a"],"index":0},"recent":[],"viewMode":"list","extra":true}"#,
            ),
            "/Users",
        );
        let expected = SessionSnapshot {
            path: "/a".to_string(),
            history: History {
                entries: vec!["/a".to_string()],
                index: 0,
            },
            recent: Vec::new(),
            view_mode: ViewMode::List,
            layout: None,
            panes: None,
            active_pane: None,
            sort: None,
            pane_sizes: None,
        };
        assert_eq!(session, expected);
    }

    #[test]
    fn parse_directory_prefs_numeric_enums_and_aliases() {
        let parse = |raw: &str| parse_directory_prefs(Some(raw));
        assert_eq!(
            parse(r#"{"ViewMode":0}"#),
            DirectoryPrefs {
                view_mode: Some(ViewMode::Grid),
                ..Default::default()
            }
        );
        assert_eq!(parse(r#"{"ViewMode":1}"#).view_mode, Some(ViewMode::List));
        assert_eq!(
            parse(r#"{"ViewMode":2}"#).view_mode,
            Some(ViewMode::Columns)
        );
        assert_eq!(
            parse(r#"{"ViewMode":3}"#).view_mode,
            Some(ViewMode::Gallery)
        );
        assert_eq!(parse(r#"{"ViewMode":4}"#).view_mode, Some(ViewMode::Tree));
        assert_eq!(
            parse(r#"{"viewMode":"grid"}"#).view_mode,
            Some(ViewMode::Grid)
        );
        assert_eq!(
            parse(r#"{"InfoPanel":false}"#),
            DirectoryPrefs {
                info_panel: Some(false),
                ..Default::default()
            }
        );
        assert_eq!(
            parse(r#"{"PreviewPane":true}"#),
            DirectoryPrefs {
                preview_pane: Some(true),
                ..Default::default()
            }
        );
        assert_eq!(
            parse_directory_prefs(Some("broken")),
            DirectoryPrefs::default()
        );
    }

    #[test]
    fn parse_directory_prefs_sort_group_fields() {
        let prefs = parse_directory_prefs(Some(
            r#"{"Sort":3,"Ascending":false,"Priority":0,"GroupField":2,"ViewMode":1}"#,
        ));
        assert_eq!(
            prefs,
            DirectoryPrefs {
                view_mode: Some(ViewMode::List),
                sort_field: Some(SortField::Type),
                sort_ascending: Some(false),
                sort_priority: Some(SortPriority::Files),
                group_field: Some(GroupField::Modified),
                info_panel: None,
                preview_pane: None,
            }
        );
    }

    #[test]
    fn merge_directory_prefs_preserves_unknown_and_writes_pascal() {
        let merged = merge_directory_prefs(
            Some(r#"{"Filters":{"FileName":""},"Columns":[100,200]}"#),
            &DirectoryPrefs {
                view_mode: Some(ViewMode::Grid),
                sort_field: Some(SortField::Size),
                sort_ascending: Some(false),
                sort_priority: Some(SortPriority::None),
                group_field: Some(GroupField::Type),
                ..Default::default()
            },
        );
        let actual = parse_json(&merged).unwrap();
        let expected = parse_json(
            r#"{"Filters":{"FileName":""},"Columns":[100,200],"ViewMode":0,"Sort":2,"Ascending":false,"Priority":2,"GroupField":1}"#,
        )
        .unwrap();
        assert!(json_eq(&actual, &expected), "实际输出: {}", merged);
    }

    #[test]
    fn merge_directory_prefs_preview_pane() {
        let merged = merge_directory_prefs(
            Some(r#"{"InfoPanel":true}"#),
            &DirectoryPrefs {
                preview_pane: Some(true),
                ..Default::default()
            },
        );
        let actual = parse_json(&merged).unwrap();
        let expected = parse_json(r#"{"InfoPanel":true,"PreviewPane":true}"#).unwrap();
        assert!(json_eq(&actual, &expected), "实际输出: {}", merged);
    }
}

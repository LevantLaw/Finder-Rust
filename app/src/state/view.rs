//! 窗格、视图行、窗口与上下文状态。

use super::*;
use crate::logic::drop::DropAction;
use crate::logic::home_scripts::HomeScriptCommand;
use crate::logic::panes::{PaneLayout, PaneSizes};
use crate::logic::path::{History, EMPTY_HISTORY};
use crate::logic::selection::selection_range;
use crate::logic::session::ViewMode;
use crate::logic::sort::{
    entries_comparer, filter_entries, group_entries, group_label_key, sort_entries,
    toggle_dot_visibility, EntryKind as LogicKind, FileEntry as LogicFileEntry, GroupField,
    HideSettings, SortSettings, DEFAULT_HIDE, DEFAULT_SORT,
};
use crate::logic::view_scale::DEFAULT_VIEW_SCALE_INDEX;
use contracts::{FileEntry, IconDescriptor};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// 视图层条目：排序/分组用的纯逻辑字段，加原始图标描述符。
#[derive(Debug, Clone)]
pub struct ViewEntry {
    pub logic: LogicFileEntry,
    pub icon: IconDescriptor,
}

impl ViewEntry {
    pub fn from_contract(entry: FileEntry) -> Self {
        let logic = LogicFileEntry {
            name: entry.name,
            path: entry.path,
            kind: match entry.kind {
                contracts::EntryKind::File => LogicKind::File,
                contracts::EntryKind::Directory => LogicKind::Directory,
                contracts::EntryKind::Symlink => LogicKind::Symlink,
                contracts::EntryKind::Other => LogicKind::Other,
            },
            size: entry.size as f64,
            modified_ms: entry.modified_ms.map(|value| value as f64),
            created_ms: entry.created_ms.map(|value| value as f64),
        };
        Self {
            logic,
            icon: entry.icon,
        }
    }

    pub fn is_dir(&self) -> bool {
        self.logic.kind == LogicKind::Directory
    }

    pub fn kind_str(&self) -> &'static str {
        if self.is_dir() {
            "directory"
        } else {
            "file"
        }
    }
}

/// 分栏视图里的一列。
#[derive(Debug, Clone)]
pub struct ColumnState {
    pub path: String,
    pub entries: Vec<ViewEntry>,
    pub loading: bool,
    pub error: Option<String>,
}

/// 一个分组：`key` 为空表示未分组，`entries` 是 `PaneState::entries` 的下标。
#[derive(Debug, Clone)]
pub struct ViewGroup {
    pub key: String,
    pub entries: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct OmniboxState {
    pub text: String,
    pub focus_pending: bool,
}

/// 列表滚动位置的锚点：顶部行、行内偏移，以及该行首个条目的扁平下标。
/// 面板开关等布局变化会换掉 cpui 列表控件的 id，滚动状态随之丢失（跳回顶部），
/// 靠它把上次的顶部行恢复到新列表上；换视图模式时也按扁平下标对齐到对应行。
#[derive(Debug, Clone, Copy)]
pub struct ScrollAnchor {
    pub id: cpui::Id,
    pub row: usize,
    pub offset: f32,
    pub key: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ListRow {
    Header(usize),
    Entry { entry_idx: usize, flat: usize },
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum GridRow {
    Header(usize),
    Cells {
        group: usize,
        start: usize,
        count: usize,
        flat_start: usize,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum TreeRow {
    Header(usize),
    Root {
        entry_idx: usize,
        flat: usize,
    },
    Child {
        dir: String,
        index: usize,
        depth: usize,
        path: String,
    },
}

fn push_tree_children(rows: &mut Vec<TreeRow>, pane: &PaneState, path: &str, depth: usize) {
    if depth > 32 {
        return;
    }
    let Some(children) = pane.tree_children.get(path) else {
        return;
    };
    for (index, child) in children.iter().enumerate() {
        rows.push(TreeRow::Child {
            dir: path.to_owned(),
            index,
            depth,
            path: child.logic.path.clone(),
        });
        if child.is_dir() && pane.tree_expanded.contains(&child.logic.path) {
            push_tree_children(rows, pane, &child.logic.path, depth + 1);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    Replace,
    Toggle,
    Range,
}

/// 窗格内控件产生的动作，在渲染闭包结束后统一应用。
#[derive(Debug, Clone)]
pub enum PaneAction {
    Activate,
    Navigate(String),
    Back,
    Forward,
    Up,
    Refresh,
    Select {
        path: String,
        index: Option<usize>,
        mode: SelectMode,
    },
    /// 框选或点空白后选择已由视图直接改好，只需记录一次会话写回。
    SelectionChanged,
    Open {
        path: String,
        is_dir: bool,
    },
    SetSortField(crate::logic::sort::SortField),
    SetSortPriority(crate::logic::sort::SortPriority),
    SetGroupField(GroupField),
    ToggleSortDirection,
    ToggleGroup(String),
    SetViewMode(ViewMode),
    Zoom(i32),
    ToggleHidden,
    TogglePreviewPanel,
    ToggleInfoPanel,
    ToggleTreeDir(String),
    ColumnPick {
        col: usize,
        path: String,
        is_dir: bool,
    },
    GallerySelect(usize),
    GalleryStep(i32),
    OpenOmnibox,
    CloseOmnibox,
    SubmitOmnibox(String),
    /// 打开当前目录搜索浮层（地址栏放大镜、Command+F）。
    OpenSearch,
    ContextMenu {
        path: Option<String>,
        is_dir: bool,
        index: Option<usize>,
    },
    FileAction(FileAction),
    Drop {
        dest_dir: String,
        payload: DragPaths,
        /// 拖放时按住的修饰键覆盖的默认动作，`None` 表示按默认移动或复制。
        force: Option<DropAction>,
    },
    /// 无副作用或需要直接调服务的菜单动作：放在这里经 `apply_pane_action` 统一处理。
    QuickLook {
        path: String,
    },
    RevealInFinder {
        paths: Vec<String>,
    },
    OpenInTerminal {
        path: String,
    },
    CreateShortcut {
        paths: Vec<String>,
    },
    OpenWith {
        paths: Vec<String>,
        bundle_id: String,
    },
    /// 按住 Option 选的打开方式：打开这次选中项，同时把该应用设为 `extension` 的默认应用。
    OpenWithAlways {
        paths: Vec<String>,
        bundle_id: String,
        extension: String,
    },
    OpenWithOther {
        paths: Vec<String>,
    },
    MoveTo {
        paths: Vec<String>,
        dest_dir: String,
    },
    /// 背景「新建」子菜单：在 `parent` 下建一个默认名的空文件。
    NewFile {
        parent: String,
        name: String,
    },
    /// 固定/取消固定到侧栏常用位置。
    TogglePin {
        path: String,
    },
    /// 打开条目所在目录并选中它。
    OpenContaining {
        path: String,
    },
    /// 打开右侧信息面板并定位到该条目。
    GetInfo {
        path: String,
    },
    /// 通过系统 AirDrop 发送。
    AirdropSend {
        paths: Vec<String>,
    },
    /// LocalSend：弹地址输入框，回车后按默认端口连接并发送。
    LocalSendSend {
        paths: Vec<String>,
    },
    /// 「移动到…→ 选取…」：先选目标目录，结果回到界面线程再入队移动。
    MoveToChoose {
        paths: Vec<String>,
    },
    /// 脚本文件右键「运行脚本命令」子菜单项。
    RunScript {
        path: String,
        command: HomeScriptCommand,
    },
    /// 脚本文件右键「编辑脚本命令…」。
    EditScriptCommands {
        path: String,
    },
    /// 工具条「重置目录偏好」：写回空对象并恢复全局默认视图/排序。
    ResetDirectoryPrefs,
    /// 条目右键「投送」：把选中路径交给 `delivery_add_staging`，成功后打开投送页并切到暂存页签。
    SendToDelivery {
        paths: Vec<String>,
    },
}

/// 单个窗格的状态。
#[derive(Debug, Clone)]
pub struct PaneState {
    pub path: String,
    pub history: History,
    /// 已过滤并按当前排序排好的条目。
    pub entries: Vec<ViewEntry>,
    pub total: u32,
    pub loading: bool,
    pub error: Option<String>,
    pub request_seq: u64,
    pub request_id: Option<String>,
    pub cancel_flag: Arc<AtomicBool>,
    pub sort: SortSettings,
    pub show_hidden: bool,
    pub groups: Vec<ViewGroup>,
    /// 展开分组后可见条目的下标（指向 `entries`），供键盘导航与选择。
    pub flat_indices: Vec<usize>,
    pub collapsed_groups: HashSet<String>,
    pub selected_paths: BTreeSet<String>,
    /// 当前选区总占用字节数（含文件夹，后台统计完成后填入）；`selection_size_key` 标识对应的选区。
    pub selection_size_key: Option<String>,
    pub selection_bytes: Option<u64>,
    pub anchor_index: Option<usize>,
    pub focus_index: Option<usize>,
    pub anchor_path: Option<String>,
    pub focus_path: Option<String>,
    pub view_mode: ViewMode,
    pub view_scale_index: i32,
    pub grid_columns: usize,
    pub content_width: f32,
    pub viewport_height: f32,
    pub column_widths: [f32; 4],
    pub columns: Vec<ColumnState>,
    pub tree_expanded: HashSet<String>,
    pub tree_loading: HashSet<String>,
    pub tree_children: HashMap<String, Vec<ViewEntry>>,
    pub child_requests: Vec<String>,
    pub omnibox: Option<OmniboxState>,
    pub watched_path: Option<String>,
    pub dirty: bool,
    pub pending_replace: bool,
    pub pending_scroll: Option<usize>,
    pub scroll_anchor: Option<ScrollAnchor>,
    pub gallery_index: usize,
    pub col_drag: Option<(usize, f32, f32)>,
    /// 与 `entries` 同步的路径下标表，供 `find_entry` 做 O(1) 查找。
    pub path_index: HashMap<String, usize>,
    /// 与 `entries` 同步的逻辑条目缓存，避免 rebuild_groups 每次整表克隆。
    pub(crate) logic_entries: Vec<LogicFileEntry>,
    /// 视图行缓存；由 `rebuild_groups` 按脏标记重建，渲染时直接读取。
    pub(crate) rows_dirty: bool,
    pub(crate) list_rows: Vec<ListRow>,
    pub(crate) list_flat_to_row: Vec<Option<usize>>,
    pub(crate) grid_rows: Vec<GridRow>,
    pub(crate) grid_flat_to_row: Vec<Option<usize>>,
    pub(crate) grid_cols: usize,
    pub(crate) tree_rows: Vec<TreeRow>,
    pub(crate) tree_flat_to_row: Vec<Option<usize>>,
    /// 英文快速检索（type-to-search）的累积状态。
    pub type_search: crate::logic::type_search::TypeSearch,
    /// 从空白处拖出的框选：起点（窗口坐标）；None 表示没有在框选。当前指针位置在绘制时读取。
    pub marquee: Option<(f32, f32)>,
    /// 框选是否已超过拖动阈值（区分「点空白」与「拖框选」）。
    pub marquee_moved: bool,
    /// 这次按下是否按着 Shift/Command（框选/点空白都保留原有选择）。
    pub marquee_additive: bool,
    /// 框选开始时的既有选择，按住 Shift/Command 拖动时与命中项取并集。
    pub marquee_base: BTreeSet<String>,
}

impl PaneState {
    pub fn new(path: String) -> Self {
        let mut history = EMPTY_HISTORY;
        history.entries = vec![path.clone()];
        history.index = 0;
        Self {
            path,
            history,
            entries: Vec::new(),
            total: 0,
            loading: false,
            error: None,
            request_seq: 0,
            request_id: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            sort: DEFAULT_SORT,
            show_hidden: false,
            groups: Vec::new(),
            flat_indices: Vec::new(),
            collapsed_groups: HashSet::new(),
            selected_paths: BTreeSet::new(),
            selection_size_key: None,
            selection_bytes: None,
            anchor_index: None,
            focus_index: None,
            anchor_path: None,
            focus_path: None,
            view_mode: ViewMode::List,
            view_scale_index: DEFAULT_VIEW_SCALE_INDEX,
            grid_columns: 4,
            content_width: 0.0,
            viewport_height: 0.0,
            column_widths: [280.0, 170.0, 100.0, 120.0],
            columns: Vec::new(),
            tree_expanded: HashSet::new(),
            tree_loading: HashSet::new(),
            tree_children: HashMap::new(),
            child_requests: Vec::new(),
            omnibox: None,
            watched_path: None,
            dirty: false,
            pending_replace: false,
            pending_scroll: None,
            scroll_anchor: None,
            gallery_index: 0,
            col_drag: None,
            path_index: HashMap::new(),
            logic_entries: Vec::new(),
            rows_dirty: true,
            list_rows: Vec::new(),
            list_flat_to_row: Vec::new(),
            grid_rows: Vec::new(),
            grid_flat_to_row: Vec::new(),
            grid_cols: 0,
            tree_rows: Vec::new(),
            tree_flat_to_row: Vec::new(),
            type_search: crate::logic::type_search::TypeSearch::default(),
            marquee: None,
            marquee_moved: false,
            marquee_additive: false,
            marquee_base: BTreeSet::new(),
        }
    }

    pub fn hide_settings(&self) -> HideSettings {
        if self.show_hidden {
            toggle_dot_visibility(DEFAULT_HIDE)
        } else {
            DEFAULT_HIDE
        }
    }

    fn sorted_incoming(&self, batch: Vec<FileEntry>) -> Vec<ViewEntry> {
        if batch.is_empty() {
            return Vec::new();
        }
        let mut by_path: HashMap<String, ViewEntry> = batch
            .into_iter()
            .map(|entry| {
                let view = ViewEntry::from_contract(entry);
                (view.logic.path.clone(), view)
            })
            .collect();
        let logic: Vec<LogicFileEntry> = by_path.values().map(|view| view.logic.clone()).collect();
        let filtered = filter_entries(&logic, self.hide_settings());
        let sorted = sort_entries(&filtered, self.sort);
        sorted
            .into_iter()
            .filter_map(|entry| by_path.remove(&entry.path))
            .collect()
    }

    /// 条目列表变化后同步 path_index 与 logic_entries 两个缓存。
    fn sync_entry_caches(&mut self) {
        self.path_index.clear();
        self.path_index.reserve(self.entries.len());
        self.logic_entries.clear();
        self.logic_entries.reserve(self.entries.len());
        for (index, entry) in self.entries.iter().enumerate() {
            self.path_index.insert(entry.logic.path.clone(), index);
            self.logic_entries.push(entry.logic.clone());
        }
        self.rows_dirty = true;
    }

    /// 清空缓存，用于进入新目录时丢弃旧数据。
    pub fn clear_entries(&mut self) {
        self.entries.clear();
        self.path_index.clear();
        self.logic_entries.clear();
        self.groups.clear();
        self.flat_indices.clear();
        self.list_rows.clear();
        self.list_flat_to_row.clear();
        self.tree_rows.clear();
        self.tree_flat_to_row.clear();
        self.grid_rows.clear();
        self.grid_flat_to_row.clear();
        self.grid_cols = 0;
        self.rows_dirty = true;
        // 换目录时重新开始，不把旧目录的顶部行带到新列表。
        self.scroll_anchor = None;
    }

    /// 新一批条目到达：过滤、排序后与现有列表做 O(n) 稳定合并。
    pub fn merge_batch(&mut self, batch: Vec<FileEntry>) {
        if batch.is_empty() {
            self.dirty = true;
            return;
        }
        let incoming = self.sorted_incoming(batch);
        if incoming.is_empty() {
            self.dirty = true;
            return;
        }
        let compare = entries_comparer(self.sort);
        let old = std::mem::take(&mut self.entries);
        let mut merged = Vec::with_capacity(old.len() + incoming.len());
        let mut old_iter = old.into_iter().peekable();
        let mut new_iter = incoming.into_iter().peekable();
        while let (Some(left), Some(right)) = (old_iter.peek(), new_iter.peek()) {
            if compare(&left.logic, &right.logic) != Ordering::Greater {
                if let Some(entry) = old_iter.next() {
                    merged.push(entry);
                }
            } else if let Some(entry) = new_iter.next() {
                merged.push(entry);
            }
        }
        merged.extend(old_iter);
        merged.extend(new_iter);
        self.entries = merged;
        self.sync_entry_caches();
        self.dirty = true;
    }

    /// 重载后的首批条目：整体替换旧快照，并清理已不存在的选择。
    pub fn replace_batch(&mut self, batch: Vec<FileEntry>) {
        self.entries = self.sorted_incoming(batch);
        self.sync_entry_caches();
        if self.entries.is_empty() {
            self.selected_paths.clear();
            self.anchor_index = None;
            self.focus_index = None;
            self.anchor_path = None;
            self.focus_path = None;
            self.gallery_index = 0;
        }
        self.dirty = true;
    }

    pub fn sort_entries(&mut self) {
        let compare = entries_comparer(self.sort);
        self.entries
            .sort_by(|left, right| compare(&left.logic, &right.logic));
        for column in self.columns.iter_mut().skip(1) {
            column
                .entries
                .sort_by(|left, right| compare(&left.logic, &right.logic));
        }
        for children in self.tree_children.values_mut() {
            children.sort_by(|left, right| compare(&left.logic, &right.logic));
        }
        self.sync_entry_caches();
        self.dirty = true;
    }

    /// 按当前分组/折叠状态重建分组视图与扁平下标，并清理已不存在的选择。
    pub fn rebuild_groups(&mut self, now_ms: i64) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let groups = group_entries(&self.logic_entries, self.sort, now_ms, |key| {
            crate::i18n::tr0(&group_label_key(key))
        });
        let index_by_path: HashMap<&str, usize> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.logic.path.as_str(), index))
            .collect();
        self.groups = groups
            .into_iter()
            .map(|group| ViewGroup {
                key: group.key,
                entries: group
                    .entries
                    .iter()
                    .filter_map(|entry| index_by_path.get(entry.path.as_str()).copied())
                    .collect(),
            })
            .collect();
        let mut flat = Vec::new();
        for group in &self.groups {
            if !group.key.is_empty() && self.collapsed_groups.contains(&group.key) {
                continue;
            }
            flat.extend(group.entries.iter().copied());
        }
        self.flat_indices = flat;

        let existing: HashSet<&str> = index_by_path.keys().copied().collect();
        let stale: Vec<String> = self
            .selected_paths
            .iter()
            .filter(|path| !existing.contains(path.as_str()))
            .cloned()
            .collect();
        for path in stale {
            self.selected_paths.remove(&path);
        }
        let flat_lookup: HashMap<usize, usize> = self
            .flat_indices
            .iter()
            .enumerate()
            .map(|(flat, &entry_index)| (entry_index, flat))
            .collect();
        let flat_index_of = |path: Option<&str>| -> Option<usize> {
            let path = path?;
            let entry_index = *index_by_path.get(path)?;
            flat_lookup.get(&entry_index).copied()
        };
        let count = self.flat_indices.len();
        let focus_path = self.focus_path.clone();
        let anchor_path = self.anchor_path.clone();
        if count == 0 {
            self.focus_index = None;
            self.anchor_index = None;
            self.focus_path = None;
            self.anchor_path = None;
            self.gallery_index = 0;
        } else {
            if let Some(path) = focus_path.as_deref() {
                self.focus_index = flat_index_of(Some(path));
                if self.focus_index.is_none() {
                    self.focus_path = None;
                }
            } else if self.focus_index.is_some_and(|index| index >= count) {
                self.focus_index = None;
            }
            if let Some(path) = anchor_path.as_deref() {
                self.anchor_index = flat_index_of(Some(path));
                if self.anchor_index.is_none() {
                    self.anchor_path = None;
                }
            } else if self.anchor_index.is_some_and(|index| index >= count) {
                self.anchor_index = None;
            }
            if self.gallery_index >= count {
                self.gallery_index = count - 1;
            }
        }
        self.rebuild_row_caches();
    }

    fn rebuild_list_rows(&mut self) {
        let mut rows: Vec<ListRow> =
            Vec::with_capacity(self.groups.len() + self.flat_indices.len());
        let mut flat_to_row: Vec<Option<usize>> = vec![None; self.flat_indices.len()];
        let mut flat_pos = 0usize;
        for (group_index, group) in self.groups.iter().enumerate() {
            if !group.key.is_empty() {
                rows.push(ListRow::Header(group_index));
                if self.collapsed_groups.contains(&group.key) {
                    continue;
                }
            }
            for &entry_idx in &group.entries {
                if let Some(slot) = flat_to_row.get_mut(flat_pos) {
                    *slot = Some(rows.len());
                }
                rows.push(ListRow::Entry {
                    entry_idx,
                    flat: flat_pos,
                });
                flat_pos += 1;
            }
        }
        self.list_rows = rows;
        self.list_flat_to_row = flat_to_row;
    }

    fn rebuild_tree_rows(&mut self) {
        let mut rows: Vec<TreeRow> = Vec::new();
        let mut flat_to_row: Vec<Option<usize>> = vec![None; self.flat_indices.len()];
        let mut flat_pos = 0usize;
        for (group_index, group) in self.groups.iter().enumerate() {
            if !group.key.is_empty() {
                rows.push(TreeRow::Header(group_index));
                if self.collapsed_groups.contains(&group.key) {
                    continue;
                }
            }
            for &entry_idx in &group.entries {
                if let Some(slot) = flat_to_row.get_mut(flat_pos) {
                    *slot = Some(rows.len());
                }
                rows.push(TreeRow::Root {
                    entry_idx,
                    flat: flat_pos,
                });
                flat_pos += 1;
                if let Some(entry) = self.entries.get(entry_idx) {
                    if entry.is_dir() && self.tree_expanded.contains(&entry.logic.path) {
                        push_tree_children(&mut rows, self, &entry.logic.path, 1);
                    }
                }
            }
        }
        self.tree_rows = rows;
        self.tree_flat_to_row = flat_to_row;
    }

    pub(crate) fn rebuild_grid_rows(&mut self, cols: usize) {
        let cols = cols.max(1);
        if !self.rows_dirty && self.grid_cols == cols && !self.grid_rows.is_empty() {
            return;
        }
        let mut rows: Vec<GridRow> = Vec::new();
        let mut flat_to_row: Vec<Option<usize>> = vec![None; self.flat_indices.len()];
        let mut flat_pos = 0usize;
        for (group_index, group) in self.groups.iter().enumerate() {
            if !group.key.is_empty() {
                rows.push(GridRow::Header(group_index));
                if self.collapsed_groups.contains(&group.key) {
                    continue;
                }
            }
            let group_flat_start = flat_pos;
            flat_pos += group.entries.len();
            let mut start = 0usize;
            while start < group.entries.len() {
                let count = (group.entries.len() - start).min(cols);
                let row_index = rows.len();
                for offset in 0..count {
                    if let Some(slot) = flat_to_row.get_mut(group_flat_start + start + offset) {
                        *slot = Some(row_index);
                    }
                }
                rows.push(GridRow::Cells {
                    group: group_index,
                    start,
                    count,
                    flat_start: group_flat_start + start,
                });
                start += cols;
            }
        }
        self.grid_rows = rows;
        self.grid_flat_to_row = flat_to_row;
        self.grid_cols = cols;
    }

    fn rebuild_row_caches(&mut self) {
        self.rebuild_list_rows();
        self.rebuild_tree_rows();
        self.grid_rows.clear();
        self.grid_flat_to_row.clear();
        self.grid_cols = 0;
        self.rows_dirty = false;
    }

    pub fn flat_entry(&self, flat_index: usize) -> Option<&ViewEntry> {
        let entry_index = *self.flat_indices.get(flat_index)?;
        self.entries.get(entry_index)
    }

    pub fn flat_path(&self, flat_index: usize) -> Option<&str> {
        self.flat_entry(flat_index)
            .map(|entry| entry.logic.path.as_str())
    }

    /// 按视图显示顺序列出选中的路径，用于拖出等需要稳定顺序的场景。
    pub fn selected_in_display_order(&self) -> Vec<String> {
        let mut ordered: Vec<String> = Vec::new();
        // 用 HashSet 记录已收进结果的路径，第二段补齐隐藏/折叠选中项时做 O(1) 去重，
        // 避免每帧对大选区做 O(n²) 的 `iter().any` 扫描。
        let mut seen: HashSet<&str> = HashSet::new();
        for &entry_index in &self.flat_indices {
            if let Some(entry) = self.entries.get(entry_index) {
                if self.selected_paths.contains(&entry.logic.path)
                    && seen.insert(entry.logic.path.as_str())
                {
                    ordered.push(entry.logic.path.clone());
                }
            }
        }
        if ordered.is_empty() {
            return self.selected_paths.iter().cloned().collect();
        }
        // 被分组隐藏或折叠的选中项也要带上，保持选择完整。
        for path in &self.selected_paths {
            if seen.insert(path.as_str()) {
                ordered.push(path.clone());
            }
        }
        ordered
    }

    pub fn find_entry(&self, path: &str) -> Option<&ViewEntry> {
        if let Some(&index) = self.path_index.get(path) {
            if let Some(entry) = self.entries.get(index) {
                if entry.logic.path == path {
                    return Some(entry);
                }
            }
        }
        for column in &self.columns {
            if let Some(entry) = column.entries.iter().find(|entry| entry.logic.path == path) {
                return Some(entry);
            }
        }
        for children in self.tree_children.values() {
            if let Some(entry) = children.iter().find(|entry| entry.logic.path == path) {
                return Some(entry);
            }
        }
        None
    }

    pub fn apply_select(&mut self, path: &str, index: Option<usize>, mode: SelectMode) {
        match mode {
            SelectMode::Replace => {
                self.selected_paths.clear();
                self.selected_paths.insert(path.to_owned());
                self.anchor_index = index;
                self.focus_index = index;
                self.anchor_path = Some(path.to_owned());
                self.focus_path = Some(path.to_owned());
            }
            SelectMode::Toggle => {
                if !self.selected_paths.remove(path) {
                    self.selected_paths.insert(path.to_owned());
                }
                self.anchor_index = index;
                self.focus_index = index;
                self.anchor_path = Some(path.to_owned());
                self.focus_path = Some(path.to_owned());
            }
            SelectMode::Range => {
                let target = index
                    .map(|index| index as i32)
                    .unwrap_or_else(|| self.focus_flat().map(|index| index as i32).unwrap_or(0));
                let anchor = self
                    .anchor_flat()
                    .map(|index| index as i32)
                    .unwrap_or(target);
                let (low, high) = selection_range(anchor, target);
                let mut paths = Vec::new();
                for flat in low..=high {
                    if let Some(entry) = self.flat_entry(flat.max(0) as usize) {
                        paths.push(entry.logic.path.clone());
                    }
                }
                self.selected_paths.clear();
                self.selected_paths.extend(paths);
                let target_index = target.max(0) as usize;
                self.focus_index = Some(target_index);
                self.focus_path = self
                    .flat_path(target_index)
                    .map(str::to_owned)
                    .or_else(|| Some(path.to_owned()));
                if self.anchor_index.is_none() || self.anchor_path.is_none() {
                    let anchor_index = self.anchor_index.unwrap_or(target_index);
                    self.anchor_index = Some(anchor_index);
                    self.anchor_path = self
                        .flat_path(anchor_index)
                        .map(str::to_owned)
                        .or_else(|| self.anchor_path.clone());
                }
            }
        }
        if let Some(index) = index {
            self.pending_scroll = Some(index);
        }
        if self.view_mode == ViewMode::Gallery {
            if let Some(position) = self.flat_indices.iter().position(|&entry_index| {
                self.entries
                    .get(entry_index)
                    .is_some_and(|entry| entry.logic.path == path)
            }) {
                self.gallery_index = position;
            }
        }
    }

    /// 全选：按显示顺序选中所有可见条目（含折叠分组之外的可见项）。
    pub fn select_all(&mut self) {
        self.selected_paths.clear();
        let mut first_flat = None;
        let mut last_flat = None;
        for (flat, &entry_index) in self.flat_indices.iter().enumerate() {
            if let Some(entry) = self.entries.get(entry_index) {
                self.selected_paths.insert(entry.logic.path.clone());
                first_flat.get_or_insert(flat);
                last_flat = Some(flat);
            }
        }
        self.anchor_index = first_flat;
        self.focus_index = last_flat;
        self.anchor_path = first_flat
            .and_then(|flat| self.flat_path(flat))
            .map(str::to_owned);
        self.focus_path = last_flat
            .and_then(|flat| self.flat_path(flat))
            .map(str::to_owned);
        if self.view_mode == ViewMode::Gallery {
            if let Some(flat) = last_flat {
                self.gallery_index = flat;
            }
        }
    }

    /// 当前焦点条目在扁平视图中的位置（优先按路径换算）。
    pub fn focus_flat(&self) -> Option<usize> {
        if let Some(path) = self.focus_path.as_deref() {
            return (0..self.flat_indices.len()).find(|&flat| self.flat_path(flat) == Some(path));
        }
        self.focus_index
            .filter(|&index| index < self.flat_indices.len())
    }

    /// 当前锚点条目在扁平视图中的位置（优先按路径换算）。
    pub fn anchor_flat(&self) -> Option<usize> {
        if let Some(path) = self.anchor_path.as_deref() {
            return (0..self.flat_indices.len()).find(|&flat| self.flat_path(flat) == Some(path));
        }
        self.anchor_index
            .filter(|&index| index < self.flat_indices.len())
    }

    pub fn reset_columns(&mut self) {
        self.columns = vec![ColumnState {
            path: self.path.clone(),
            entries: Vec::new(),
            loading: false,
            error: None,
        }];
    }
}

/// 整个窗口的多窗格状态。
#[derive(Debug, Clone)]
pub struct WindowState {
    pub panes: Vec<PaneState>,
    pub layout: PaneLayout,
    /// 槽位到窗格池下标的映射。
    pub order: Vec<usize>,
    pub active_pool: usize,
    pub recent: Vec<String>,
    /// 最近打开过的文件路径（仅内存，不写入会话快照）。
    pub recent_files: Vec<String>,
    pub popup_open: bool,
    pub context_target: Option<ContextTarget>,
    /// 工作区页面开关：`None` 为正常浏览，`Some` 时窗格区域整页显示投送/网络/工具页。
    pub workspace: Option<crate::workspace::WorkspacePage>,
    /// 窗格网格里用户拖出来的列宽与列内行高（像素）。
    pub pane_sizes: PaneSizes,
    /// 上次绘制时窗格网格的可用宽高（像素）；窗口缩放时据此把增量按比例分给所有窗格。
    pub pane_viewport: Option<(f32, f32)>,
}

/// 单个窗口的上下文：窗格状态与窗口级界面字段。
///
/// 活动窗口的上下文在绘制期间放在 `FinderApp` 的同名字段里（避免全文件改写），
/// 切换窗口或关闭窗口时再存回 `FinderApp.windows`。
pub struct WindowContext {
    pub state: WindowState,
    pub dialog: Option<ActiveDialog>,
    pub dialog_open: bool,
    pub dialog_op: Option<u64>,
    pub modal_open: bool,
    pub input_buffers: DialogBuffers,
    pub pending_select: Option<String>,
    pub side_panel: SidePanelState,
    pub preview: PreviewState,
    pub info: InfoState,
    pub search: SearchState,
    pub fullscreen: bool,
    pub search_dialog_open: bool,
    pub search_debounce_deadline: Option<std::time::Duration>,
    pub search_request_seq: u64,
    pub search_focus_pending: bool,
    pub cancelled_search_ids: Vec<String>,
}

impl WindowContext {
    pub fn new(home: &str) -> Self {
        Self {
            state: WindowState::new(home),
            dialog: None,
            dialog_open: false,
            dialog_op: None,
            modal_open: false,
            input_buffers: DialogBuffers::default(),
            pending_select: None,
            side_panel: SidePanelState::default(),
            preview: PreviewState::default(),
            info: InfoState::default(),
            search: SearchState::default(),
            fullscreen: false,
            search_dialog_open: false,
            search_debounce_deadline: None,
            search_request_seq: 0,
            search_focus_pending: false,
            cancelled_search_ids: Vec::new(),
        }
    }
}

impl WindowState {
    pub fn new(home: &str) -> Self {
        let panes = (0..4)
            .map(|_| PaneState::new(home.to_owned()))
            .collect::<Vec<_>>();
        Self {
            panes,
            layout: PaneLayout::Single,
            order: vec![0],
            active_pool: 0,
            recent: vec![home.to_owned()],
            recent_files: Vec::new(),
            popup_open: false,
            context_target: None,
            workspace: None,
            pane_sizes: PaneSizes::default(),
            pane_viewport: None,
        }
    }

    pub fn active(&self) -> &PaneState {
        &self.panes[self.active_pool.min(3)]
    }

    pub fn active_mut(&mut self) -> &mut PaneState {
        let pool = self.active_pool.min(3);
        &mut self.panes[pool]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view_entry(index: usize) -> ViewEntry {
        let path = format!("/root/item-{index:05}");
        ViewEntry {
            logic: LogicFileEntry {
                name: format!("item-{index:05}"),
                path,
                kind: LogicKind::File,
                size: 0.0,
                modified_ms: None,
                created_ms: None,
            },
            icon: IconDescriptor::Glyph {
                name: "file".into(),
                tint: None,
            },
        }
    }

    #[test]
    fn selected_in_display_order_keeps_display_order_and_dedupes_large_selection() {
        let mut pane = PaneState::new("/root".into());
        // 大规模选区：1 万个条目，每个条目指向自己；flat_indices 故意乱序，验证结果按显示顺序。
        const TOTAL: usize = 10_000;
        pane.entries = (0..TOTAL).map(view_entry).collect();
        pane.flat_indices = (0..TOTAL).rev().collect();
        for index in 0..TOTAL {
            pane.selected_paths.insert(format!("/root/item-{index:05}"));
        }
        // 再补一个不在视图条目里（被隐藏/折叠）的选中路径，验证末尾补齐且不重复。
        let hidden = "/root/hidden/item".to_owned();
        pane.selected_paths.insert(hidden.clone());

        let ordered = pane.selected_in_display_order();
        assert_eq!(ordered.len(), TOTAL + 1);
        for (position, path) in ordered.iter().take(TOTAL).enumerate() {
            let expected = format!("/root/item-{:05}", TOTAL - 1 - position);
            assert_eq!(path, &expected);
        }
        assert_eq!(ordered.last().map(String::as_str), Some(hidden.as_str()));
        let unique: HashSet<&str> = ordered.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), ordered.len());
    }
}

//! 预览/简介侧面板与窗格槽位状态。

use contracts::{FileEntry, Tag};
use std::collections::{BTreeSet, HashMap};

/// 右侧面板模式：预览与信息面板互斥。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    Preview,
    Info,
}

/// 右侧面板状态：同一时刻只显示预览或信息之一，`visible` 为假时不占宽度。
#[derive(Debug, Clone, PartialEq)]
pub struct SidePanelState {
    pub visible: bool,
    pub width: f32,
    pub mode: PanelMode,
    /// 固定后不跟随窗格选区变化；关闭或切换面板时清除。
    pub pinned: bool,
}

impl Default for SidePanelState {
    fn default() -> Self {
        Self {
            visible: false,
            width: clamp_side_panel_width(320.0),
            mode: PanelMode::Preview,
            pinned: false,
        }
    }
}

/// 面板宽度限制在 240 到 560 逻辑像素之间；NaN 回退到默认 320，避免传进布局后放大。
pub fn clamp_side_panel_width(width: f32) -> f32 {
    if width.is_nan() {
        return 320.0;
    }
    width.clamp(240.0, 560.0)
}

/// 预览目标：活动窗格里单选的一个文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewTarget {
    pub path: String,
    pub name: String,
}

/// 预览面板状态：按目标路径缓存瓦片与解码结果。
#[derive(Debug, Clone, Default)]
pub struct PreviewState {
    pub target: Option<PreviewTarget>,
    pub tile: Option<crate::preview::PreviewTile>,
    pub truncated: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub op_id: u64,
    /// 思维导图折叠集合（`logic::mindmap_layout` 的节点路径键）。
    pub collapsed: BTreeSet<String>,
    pub zoom: f32,
    /// 预览图片的解码位图与缓存键（复用 `ImageCache`）。
    pub bitmap_key: Option<String>,
    pub image_path: Option<String>,
}

/// 信息面板的默认应用解析结果与候选（来自 `info.rs` 的 JSON 解析）。
#[derive(Debug, Clone, Default)]
pub struct InfoState {
    pub target: Option<String>,
    /// 当前目标条目（单选文件或目录，来自活动窗格）。
    pub entry: Option<FileEntry>,
    /// 多选时的条目数与总字节数（含目录时字节数为 None）。
    pub selection_count: usize,
    pub selection_bytes: Option<u64>,
    pub hash_cache: HashMap<String, String>,
    pub hashing: bool,
    pub hash_error: Option<String>,
    pub meta: Option<contracts::PhotoMetadata>,
    pub meta_loaded: bool,
    /// EXIF 读取失败的原因；与「没有 EXIF」区分显示。
    pub meta_error: Option<String>,
    pub default_app: Option<crate::info::DefaultApplication>,
    pub candidates: Vec<crate::info::AppCandidate>,
    /// 默认应用下拉的当前值（bundleId 或 `__other__` 哨兵）。
    pub selected_app: String,
    pub tags: Vec<Tag>,
    pub all_tags: Vec<Tag>,
    pub rating: u8,
    /// 目标路径所在的可弹出卷信息。
    pub volume: Option<contracts::DiskInfo>,
    /// 当前目标是否为无选区回退的当前目录。
    pub is_directory: bool,
    /// 当前目录的条目数（无选区时显示）。
    pub directory_count: usize,
    pub open_error: Option<String>,
    /// 当前目录的大小与类型统计；未算完或不是目录时为 None。
    pub folder_stats: Option<app_services::FolderStats>,
}

/// 只认最新一次结果的界面层异步通道槽位（S6 面板与浮层）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiSlot {
    Preview,
    InfoMeta,
    /// 信息目标的标签与评分；与 `InfoMeta`（EXIF）分开，避免两类结果互相作废。
    InfoTags,
    Hash,
    Volume,
    FolderStats,
    DefaultApp,
    Search,
    /// 设置页数据读取（含打开方式、关于页附加数据）。
    Settings,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_panel_width_clamps_to_range() {
        assert_eq!(clamp_side_panel_width(0.0), 240.0);
        assert_eq!(clamp_side_panel_width(-100.0), 240.0);
        assert_eq!(clamp_side_panel_width(320.0), 320.0);
        assert_eq!(clamp_side_panel_width(560.0), 560.0);
        assert_eq!(clamp_side_panel_width(1200.0), 560.0);
        assert_eq!(clamp_side_panel_width(f32::NAN), 320.0);
        assert_eq!(clamp_side_panel_width(f32::INFINITY), 560.0);
        assert_eq!(SidePanelState::default().width, 320.0);
        assert!(!SidePanelState::default().visible);
    }
}

//! 五种文件视图：列表、图标网格、分栏、树、画廊。

use std::collections::{BTreeSet, HashSet};

use cpui::{Align, Bitmap, DragOut, Rect, Response, Ui};

use crate::i18n::tr0;
use crate::icons::{descriptor_for, glyph_for, glyph_for_color, show_icon, show_icon_decorative};
use crate::images::{self, ImageCache, ImageKind};
use crate::logic::drop::{drag_out_paths, entry_drag_paths, forced_drop_action};
use crate::logic::format::{format_size, format_timestamp};
use crate::logic::session::ViewMode;
use crate::logic::sort::group_label_key;
use crate::logic::thumbnail::ThumbnailSettings;
use crate::logic::view_scale::view_scale_at;
use crate::state::{
    DragPaths, GridRow, ListRow, PaneAction, PaneState, ScrollAnchor, SelectMode, TreeRow,
    ViewEntry,
};

/// 剪切中的条目适度变淡，仍保持图标与名称清晰可读。
const CUT_OPACITY: f32 = 0.6;

fn cut_opacity(cut: bool) -> f32 {
    if cut {
        CUT_OPACITY
    } else {
        1.0
    }
}

pub struct ViewCtx<'a> {
    pub images: &'a mut ImageCache,
    pub pending: &'a mut Vec<(String, ImageKind)>,
    pub actions: &'a mut Vec<PaneAction>,
    pub now_ms: i64,
    pub thumbnail_settings: &'a ThumbnailSettings,
    pub device_pixel_ratio: f64,
    /// 图标名称字号（像素），来自设置；图标下方的文件大小也用这个字号。
    pub icon_label_size: f32,
    /// 是否在图标下方展示文件大小。
    pub show_icon_file_size: bool,
}

/// 把缩略图等比缩放进 `max_w × max_h` 的格子（不拉伸、不裁剪），返回实际显示尺寸。
fn fit_thumbnail(bitmap: &Bitmap, max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = bitmap.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let scale = (max_w / w).min(max_h / h);
    ((w * scale).max(1.0), (h * scale).max(1.0))
}

/// 判断文本在给定宽度内能否排进 `max_lines` 行（按空格与字符边界折行）。
fn fits_lines(text: &str, width: f32, max_lines: usize, measure: &impl Fn(&str) -> f32) -> bool {
    let mut lines = 1usize;
    let mut line = String::new();
    for word in text.split_inclusive(' ') {
        let candidate = format!("{line}{word}");
        if measure(candidate.trim_end()) <= width {
            line = candidate;
            continue;
        }
        if !line.trim().is_empty() {
            lines += 1;
            if lines > max_lines {
                return false;
            }
            line.clear();
        }
        for ch in word.chars() {
            line.push(ch);
            if measure(line.trim_end()) > width && line.chars().count() > 1 {
                let last = line.pop().unwrap_or(ch);
                lines += 1;
                if lines > max_lines {
                    return false;
                }
                line.clear();
                line.push(last);
            }
        }
    }
    true
}

/// 图标名称最多两行；放不下时第一行保留尽可能多的开头，第二行保留尾部（含扩展名），
/// 中间用省略号截断。宽度按当前字号留出至少 8 个汉字的容量。
fn icon_cell_width(base_width: f32, label_size: f32) -> f32 {
    base_width.max(label_size * 8.0 + 12.0)
}

fn icon_label_text(name: &str, width: f32, measure: &impl Fn(&str) -> f32) -> String {
    const ELLIPSIS: &str = "…";
    const MAX_LINES: usize = 2;
    if fits_lines(name, width, MAX_LINES, measure) {
        return name.to_owned();
    }
    let chars: Vec<char> = name.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    // 第一行只放开头：至少给下一行留出省略号和尾部。
    let mut head_end = 0;
    while head_end < chars.len() {
        let candidate: String = chars[..=head_end].iter().collect();
        if measure(&candidate) > width {
            break;
        }
        head_end += 1;
    }
    let tail_limit = (width - measure(ELLIPSIS)).max(0.0);
    let mut tail_start = chars.len();
    while tail_start > head_end {
        let candidate: String = chars[tail_start - 1..].iter().collect();
        if measure(&candidate) > tail_limit {
            break;
        }
        tail_start -= 1;
    }
    let head: String = chars[..head_end].iter().collect();
    let tail: String = chars[tail_start..].iter().collect();
    if head.is_empty() {
        return format!("…{tail}");
    }
    if tail.is_empty() {
        return format!("{head}…");
    }
    format!("{head}…{tail}")
}

fn entry_bitmap(
    entry: &ViewEntry,
    images: &mut ImageCache,
    pending: &mut Vec<(String, ImageKind)>,
    settings: &ThumbnailSettings,
    device_pixel_ratio: f64,
    css_size: f64,
) -> Option<Bitmap> {
    let pixel_size = images::thumbnail_pixel_size(css_size, device_pixel_ratio, None);
    let (key, kind) = images::request_for_entry(entry, settings, pixel_size)?;
    if let Some(bitmap) = images.get(&key) {
        return Some(bitmap);
    }
    if images.mark_pending(&key) {
        pending.push((key, kind));
    }
    None
}

fn select_mode(ui: &Ui<'_>) -> SelectMode {
    let input = ui.input();
    if input.shift {
        SelectMode::Range
    } else if input.command {
        SelectMode::Toggle
    } else {
        SelectMode::Replace
    }
}

fn size_text(entry: &ViewEntry) -> String {
    if entry.is_dir() {
        "—".to_owned()
    } else {
        format_size(entry.logic.size)
    }
}

fn group_title(key: &str) -> String {
    tr0(&group_label_key(key))
}

/// 右键菜单目标行的响应捕获与剪切态弱化显示；不放进 `ViewCtx`，避免改动既有构造。
#[derive(Default)]
pub struct ViewExtras {
    pub target_path: Option<String>,
    pub response: Option<Response>,
    pub background_response: Option<Response>,
    pub cut_paths: HashSet<String>,
    /// 本帧被右键的目标（路径、是否目录、响应），用于同帧声明菜单。
    pub clicked_target: Option<(Option<String>, bool, Response)>,
    /// 条目行在窗口坐标下的矩形，供空白处拖出的框选判定命中。
    pub(crate) row_rects: Vec<(String, Rect)>,
    /// 本帧是否有条目行被按下（区分「点空白」与「点条目」）。
    pub(crate) row_pressed: bool,
}

pub fn render(ui: &mut Ui<'_>, pane: &mut PaneState, ctx: &mut ViewCtx<'_>) {
    let mut extras = ViewExtras::default();
    render_with(ui, pane, ctx, &mut extras);
}

pub fn render_with(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    ctx: &mut ViewCtx<'_>,
    extras: &mut ViewExtras,
) {
    match pane.view_mode {
        ViewMode::List => render_list(ui, pane, ctx, extras),
        ViewMode::Grid => render_grid(ui, pane, ctx, extras),
        ViewMode::Columns => render_columns(ui, pane, ctx, extras),
        ViewMode::Tree => render_tree(ui, pane, ctx, extras),
        ViewMode::Gallery => render_gallery(ui, pane, ctx, extras),
    }
}

/// 条目拖拽的交互结果。拖放命中行时 `dropped` 为真，调用方应跳过点击处理。
#[derive(Clone, Copy, Default)]
struct EntryDrag {
    dropped: bool,
    clicks: u32,
}

impl EntryDrag {
    fn clicked(self) -> bool {
        !self.dropped && self.clicks > 0
    }

    fn double_clicked(self) -> bool {
        !self.dropped && self.clicks == 2
    }
}

/// 条目公共拖拽入口：行响应挂应用内拖拽源（`drag_source`）与目录落点，图标区响应单独挂
/// 系统拖出（`drag_out`）。cpui 规定同一 `Response` 上两者只能生效一个，所以必须分开；
/// 落点与点击都合并两个响应的结果。返回拖放是否命中以及行或图标的点击状态。
fn register_entry_drag_drop(
    ui: &mut Ui<'_>,
    response: &Response,
    handle: &Response,
    entry: &ViewEntry,
    pane_path: &str,
    selected_ordered: &[String],
    actions: &mut Vec<PaneAction>,
) -> EntryDrag {
    // 图标与行都是应用内拖拽源；从图标拖出窗口后才转成系统拖出，这样拖到侧栏也有落点提示。
    ui.drag_source(handle, || DragPaths {
        paths: entry_drag_paths(&entry.logic.path, selected_ordered),
        source_dir: Some(pane_path.to_owned()),
    });
    let _ = ui.drag_out(handle, || {
        DragOut::files(drag_out_paths(&entry.logic.path, selected_ordered))
    });
    ui.drag_source(response, || DragPaths {
        paths: entry_drag_paths(&entry.logic.path, selected_ordered),
        source_dir: Some(pane_path.to_owned()),
    });
    let mut drag = EntryDrag {
        dropped: false,
        clicks: response.clicks().max(handle.clicks()),
    };
    if entry.is_dir() {
        let force = forced_drop_action(ui.input().command, ui.input().shift);
        let mut target = ui.drop_target::<DragPaths>(response);
        if let Some(payload) = target.drop() {
            actions.push(PaneAction::Drop {
                dest_dir: entry.logic.path.clone(),
                payload,
                force,
            });
            drag = EntryDrag {
                dropped: true,
                clicks: 0,
            };
        }
    }
    drag
}

fn register_background_drop(
    ui: &mut Ui<'_>,
    response: &Response,
    pane_path: &str,
    actions: &mut Vec<PaneAction>,
) {
    let force = forced_drop_action(ui.input().command, ui.input().shift);
    let mut target = ui.drop_target::<DragPaths>(response);
    if let Some(payload) = target.drop() {
        actions.push(PaneAction::Drop {
            dest_dir: pane_path.to_owned(),
            payload,
            force,
        });
    }
}

fn drop_hover_bg(theme: cpui::Theme, selected: bool) -> cpui::Color {
    if selected {
        theme.accent.alpha(0.16)
    } else {
        theme.background
    }
}

fn capture_row(
    extras: &mut ViewExtras,
    path: &str,
    response: &Response,
    handle: &Response,
    is_dir: bool,
    index: Option<usize>,
    actions: &mut Vec<PaneAction>,
) {
    if extras.target_path.as_deref() == Some(path) {
        extras.response = Some(*response);
    }
    extras.row_rects.push((path.to_owned(), response.rect()));
    if response.pressed() || handle.pressed() {
        extras.row_pressed = true;
    }
    // 菜单以锚点控件的 id 记录，后续帧靠 extras.response 找回同一个 id；
    // 行内的图标/文件名子控件也是热区，统一用整行响应作锚点，避免落在子控件上时菜单一帧即关。
    let anchor = (handle.secondary_clicked() || response.secondary_clicked()).then_some(*response);
    if let Some(anchor) = anchor {
        extras.clicked_target = Some((Some(path.to_owned()), is_dir, anchor));
        actions.push(PaneAction::ContextMenu {
            path: Some(path.to_owned()),
            is_dir,
            index,
        });
    }
}

fn capture_background(
    ui: &Ui<'_>,
    pane: &mut PaneState,
    extras: &mut ViewExtras,
    response: &Response,
    actions: &mut Vec<PaneAction>,
) {
    if extras.clicked_target.is_some() {
        return;
    }
    if extras.target_path.is_none() {
        extras.background_response = Some(*response);
    }
    // 点击空白区激活所在窗格，多窗格下不必先选中条目才能切换活动窗格。
    if response.clicked() {
        actions.push(PaneAction::Activate);
    }
    if response.secondary_clicked() {
        extras.clicked_target = Some((None, false, *response));
        actions.push(PaneAction::ContextMenu {
            path: None,
            is_dir: false,
            index: None,
        });
    }
    update_marquee(ui, pane, extras, response, actions);
}

/// 框选拖动的判定阈值（像素）：位移小于它视为点击空白。
const MARQUEE_THRESHOLD: f32 = 3.0;

/// 空白处按下拖动时拉出选框，命中条目加入选择；松开后清掉框选。点空白（未拖动）清空选择。
fn update_marquee(
    ui: &Ui<'_>,
    pane: &mut PaneState,
    extras: &ViewExtras,
    _response: &Response,
    actions: &mut Vec<PaneAction>,
) {
    let input = ui.input();
    // 只有按下落在列表空白处（本控件是按下目标、又没落在条目行上）才开始框选。
    if input.pressed && !extras.row_pressed && _response.pressed() {
        if let Some(point) = input.pointer {
            pane.marquee = Some(point);
            pane.marquee_moved = false;
            pane.marquee_additive = input.shift || input.command;
            pane.marquee_base = if pane.marquee_additive {
                pane.selected_paths.clone()
            } else {
                BTreeSet::new()
            };
        }
    }
    let Some(start) = pane.marquee else {
        return;
    };
    if !input.down {
        let clear =
            !pane.marquee_moved && !pane.marquee_additive && !pane.selected_paths.is_empty();
        pane.marquee = None;
        pane.marquee_moved = false;
        pane.marquee_additive = false;
        pane.marquee_base.clear();
        if clear {
            pane.selected_paths.clear();
            actions.push(PaneAction::SelectionChanged);
        }
        return;
    }
    let Some(now) = input.pointer else {
        return;
    };
    if !pane.marquee_moved {
        let moved = (start.0 - now.0).abs() > MARQUEE_THRESHOLD
            || (start.1 - now.1).abs() > MARQUEE_THRESHOLD;
        if !moved {
            return;
        }
        pane.marquee_moved = true;
    }
    let band = Rect::new(
        start.0.min(now.0),
        start.1.min(now.1),
        (start.0 - now.0).abs(),
        (start.1 - now.1).abs(),
    );
    let mut selected = pane.marquee_base.clone();
    for (path, rect) in &extras.row_rects {
        if rects_intersect(&band, rect) {
            selected.insert(path.clone());
        }
    }
    if selected != pane.selected_paths {
        pane.selected_paths = selected;
        actions.push(PaneAction::SelectionChanged);
    }
}

fn rects_intersect(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

// ---------- 列表视图 ----------

/// 面板开关等布局层级变化会换掉列表控件的 id，cpui 的滚动状态随之丢失（跳回顶部）。
/// 换 id 时把上次记住的顶部行恢复到新列表上，并继续记录本帧的滚动位置。
fn keep_scroll(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    response: &Response,
    key_of_row: impl Fn(&PaneState, usize) -> Option<usize>,
    row_of_key: impl Fn(&PaneState, usize) -> Option<usize>,
) {
    let id = response.id();
    if let Some(anchor) = pane.scroll_anchor {
        if anchor.id != id {
            let row = anchor
                .key
                .and_then(|key| row_of_key(pane, key))
                .unwrap_or(anchor.row);
            ui.set_top_row(response, row, anchor.offset);
            pane.scroll_anchor = Some(ScrollAnchor {
                id,
                row,
                offset: anchor.offset,
                key: anchor.key,
            });
            return;
        }
    }
    let (row, offset) = ui.top_row(response);
    let key = key_of_row(pane, row);
    pane.scroll_anchor = Some(ScrollAnchor {
        id,
        row,
        offset,
        key,
    });
}

fn render_list(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    ctx: &mut ViewCtx<'_>,
    extras: &mut ViewExtras,
) {
    const PAD_X: f32 = 12.0;
    const COL_GAP: f32 = 12.0;
    let theme = ui.theme();
    // 缩放只改变行高、列宽与图标尺寸，不改列名和文件名大小。
    let scale = view_scale_at(pane.view_scale_index) as f32;
    let row_h = (theme.font_size + 17.0).max(30.0) * scale;
    let header_h = (theme.font_size_sm + 11.0).max(24.0);
    let pointer = ui.input().pointer;
    let down = ui.input().down;
    if !down {
        pane.col_drag = None;
    }
    if let Some((col, start_x, start_w)) = pane.col_drag {
        if let Some((px, _)) = pointer {
            pane.column_widths[col] = (start_w + (px - start_x) / scale).clamp(60.0, 600.0);
        }
    }
    let col_widths = pane.column_widths;
    let widths = [
        col_widths[0] * scale,
        col_widths[1] * scale,
        col_widths[2] * scale,
        col_widths[3] * scale,
    ];
    let content_w = PAD_X * 2.0 + widths.iter().sum::<f32>() + COL_GAP * 4.0;

    let mut sort_click: Option<crate::logic::sort::SortField> = None;
    let mut col_drag = pane.col_drag;
    let sort = pane.sort;

    let scroll_row = pane
        .pending_scroll
        .take()
        .and_then(|flat| pane.list_flat_to_row.get(flat).copied().flatten());
    let entries = &pane.entries;
    let groups = &pane.groups;
    let collapsed = &pane.collapsed_groups;
    let selected_paths = &pane.selected_paths;
    let selected_ordered = pane.selected_in_display_order();
    let current_dir = pane.path.clone();
    let rows = &pane.list_rows;
    let dragging = ui.drag_payload::<DragPaths>().is_some();
    let images = &mut *ctx.images;
    let pending = &mut *ctx.pending;
    let actions = &mut *ctx.actions;
    let thumbnail_settings = ctx.thumbnail_settings;
    let device_pixel_ratio = ctx.device_pixel_ratio;
    let extras = &mut *extras;
    let response = ui
        .list(rows.len())
        .row_height(row_h)
        .content_width(content_w)
        .fill()
        .show_with_header(
            header_h,
            |ui| {
                // 表头：低矮单行，左对齐列名，与数据行同步横向滚动，拖动列间隔线调整列宽。
                ui.row()
                    .w_fill()
                    .min_w(content_w)
                    .h(header_h)
                    .px(PAD_X)
                    .gap(0)
                    .items_center()
                    .bg(theme.muted)
                    .children(|ui| {
                        let labels = [
                            ("fileList.name", crate::logic::sort::SortField::Name),
                            ("fileList.modified", crate::logic::sort::SortField::Modified),
                            ("fileList.size", crate::logic::sort::SortField::Size),
                            ("fileList.kind", crate::logic::sort::SortField::Type),
                        ];
                        for (index, (label_key, field)) in labels.iter().enumerate() {
                            let active = sort.sort_field == *field;
                            // 排序列只显示方向箭头，列名不做高亮，保持和普通列同样的外观。
                            let label = if active {
                                format!(
                                    "{} {}",
                                    tr0(label_key),
                                    if sort.sort_ascending { "▲" } else { "▼" }
                                )
                            } else {
                                tr0(label_key)
                            };
                            let button = ui
                                .button(label)
                                .tiny()
                                .ghost()
                                .align_start()
                                .w(widths[index])
                                .response();
                            if button.clicked() {
                                sort_click = Some(*field);
                            }
                            let handle = ui
                                .canvas(COL_GAP, header_h)
                                .aria_label(format_args!("Resize {}", tr0(label_key)))
                                .paint(|p| {
                                    let (w, h) = p.size();
                                    let bar_h = (h * 0.55).max(10.0);
                                    let x = ((w - 1.0) * 0.5).floor();
                                    let y = (h - bar_h) * 0.5;
                                    let color = p.theme().border;
                                    p.rounded(Rect::new(x, y, 1.0, bar_h), 0.5, color);
                                });
                            if handle.hovered() {
                                ui.set_cursor(cpui::CursorIcon::ResizeHorizontal);
                            }
                            if handle.pressed() && col_drag.is_none() {
                                if let Some((px, _)) = pointer {
                                    col_drag = Some((index, px, col_widths[index]));
                                }
                            }
                        }
                    });
            },
            |ui, row_index| {
                let Some(row) = rows.get(row_index) else {
                    return;
                };
                match row {
                    ListRow::Header(group_index) => {
                        let Some(group) = groups.get(*group_index) else {
                            return;
                        };
                        let title = group_title(&group.key);
                        let expanded = !collapsed.contains(&group.key);
                        let (_, response) = ui
                            .row()
                            .w_fill()
                            .min_w(content_w)
                            .h(row_h)
                            .px(PAD_X)
                            .gap(6)
                            .items_center()
                            .children_with_response(|ui| {
                                let chevron = glyph_for_color(
                                    ui,
                                    if expanded {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    theme.muted_foreground,
                                    14.0,
                                );
                                show_icon_decorative(ui, &chevron, 10.0 * scale);
                                ui.text(title).text_sm().font_medium().muted();
                            });
                        if response.clicked() {
                            actions.push(PaneAction::ToggleGroup(group.key.clone()));
                        }
                    }
                    ListRow::Entry { entry_idx, flat } => {
                        let Some(entry) = entries.get(*entry_idx) else {
                            return;
                        };
                        let bitmap = entry_bitmap(
                            entry,
                            images,
                            pending,
                            thumbnail_settings,
                            device_pixel_ratio,
                            18.0 * scale as f64,
                        );
                        let fallback = descriptor_for(ui, &entry.icon, 16.0 * scale);
                        let selected = selected_paths.contains(&entry.logic.path);
                        let bg = drop_hover_bg(theme, selected);
                        // 拖动时只高亮可作为投放目标的文件夹，其余行保持普通悬停。
                        let hover_bg = if dragging && entry.is_dir() {
                            theme.accent.alpha(0.16)
                        } else {
                            theme.muted
                        };
                        let modified = format_timestamp(entry.logic.modified_ms);
                        let size = size_text(entry);
                        let mode = select_mode(ui);
                        let cut = extras.cut_paths.contains(&entry.logic.path);
                        let (icon_resp, response) = ui
                            .row()
                            .w_fill()
                            .min_w(content_w)
                            .h(row_h)
                            .px(PAD_X)
                            .gap(COL_GAP)
                            .items_center()
                            .bg(bg)
                            .hover(move |style| style.bg(hover_bg))
                            .children_with_response(|ui| {
                                let icon_resp = ui
                                    .row()
                                    .w(widths[0])
                                    .h(row_h)
                                    .gap(6)
                                    .items_center()
                                    .overflow_hidden()
                                    .opacity(cut_opacity(cut))
                                    .children(|ui| {
                                        let (_, icon_resp) = ui
                                            .row()
                                            .size(18.0 * scale, row_h)
                                            .items_center()
                                            .justify_center()
                                            .children_with_response(|ui| {
                                                if let Some(bitmap) = &bitmap {
                                                    {
                                                        let (tw, th) = fit_thumbnail(
                                                            bitmap,
                                                            18.0 * scale,
                                                            18.0 * scale,
                                                        );
                                                        ui.image(bitmap).size(tw, th)
                                                    }
                                                    .alt(format_args!("drag {}", entry.logic.name));
                                                } else {
                                                    show_icon(
                                                        ui,
                                                        &fallback,
                                                        16.0 * scale,
                                                        format_args!("drag {}", entry.logic.name),
                                                    );
                                                }
                                            });
                                        let name_text =
                                            ui.text(&entry.logic.name).text_size(theme.font_size);
                                        name_text.truncate().w_fill();
                                        icon_resp
                                    });
                                ui.text(modified).text_sm().muted().truncate().w(widths[1]);
                                ui.text(size).text_sm().muted().truncate().w(widths[2]);
                                ui.text(entry.kind_str())
                                    .text_sm()
                                    .muted()
                                    .truncate()
                                    .w(widths[3]);
                                icon_resp
                            });
                        if response.hovered() {
                            ui.tooltip(&response, &entry.logic.name);
                        }
                        let drag = register_entry_drag_drop(
                            ui,
                            &response,
                            &icon_resp,
                            entry,
                            &current_dir,
                            &selected_ordered,
                            actions,
                        );
                        if drag.clicked() {
                            actions.push(PaneAction::Select {
                                path: entry.logic.path.clone(),
                                index: Some(*flat),
                                mode,
                            });
                        }
                        if drag.double_clicked() {
                            actions.push(PaneAction::Open {
                                path: entry.logic.path.clone(),
                                is_dir: entry.is_dir(),
                            });
                        }
                        capture_row(
                            extras,
                            &entry.logic.path,
                            &response,
                            &icon_resp,
                            entry.is_dir(),
                            Some(*flat),
                            actions,
                        );
                    }
                }
            },
        );
    pane.col_drag = col_drag;
    if let Some(field) = sort_click {
        actions.push(PaneAction::SetSortField(field));
    }
    capture_background(ui, pane, extras, &response, actions);
    register_background_drop(ui, &response, &current_dir, actions);
    pane.viewport_height = response.rect().h;
    pane.content_width = response.rect().w;
    keep_scroll(
        ui,
        pane,
        &response,
        |pane, row| match pane.list_rows.get(row) {
            Some(ListRow::Entry { flat, .. }) => Some(*flat),
            _ => None,
        },
        |pane, key| pane.list_flat_to_row.get(key).copied().flatten(),
    );
    if let Some(row) = scroll_row {
        ui.scroll_to_row(&response, row);
    }
}

// ---------- 图标网格视图 ----------

fn render_grid(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    ctx: &mut ViewCtx<'_>,
    extras: &mut ViewExtras,
) {
    let theme = ui.theme();
    let scale = view_scale_at(pane.view_scale_index) as f32;
    let icon_size = 44.0 * scale;
    let label_size = theme.text_size(ctx.icon_label_size * scale);
    // 格子至少容纳首行 8 个汉字，字号或缩放变大时同步加宽。
    let cell_w = icon_cell_width(96.0 * scale, label_size);
    // 名称行距比默认的 1.5 倍收窄一点，两行名称贴得更紧。
    let label_line_h = label_size * 1.3;
    let annotation_h = if ctx.show_icon_file_size {
        label_size + 2.0
    } else {
        0.0
    };
    let cell_h = (icon_size + 2.0 + label_line_h * 2.0 + annotation_h + 10.0).max(96.0 * scale);
    let header_h = 30.0 * scale;
    // 每行列数按当前可用宽度减去左右留白、再按格子宽度和格间距算出来；
    // 窗口缩放、多窗格与 cmd+/- 改格子尺寸时都会跟着变化，不固定列数。
    const GRID_GAP: f32 = 4.0;
    const GRID_PAD: f32 = 8.0;
    let available = ui.available_width();
    let width = if available > 12.0 {
        available
    } else {
        pane.content_width
    };
    let cols = if width > 12.0 {
        (((width - 2.0 * GRID_PAD + GRID_GAP) / (cell_w + GRID_GAP)).floor() as usize).max(1)
    } else {
        pane.grid_columns.max(1)
    };

    pane.rebuild_grid_rows(cols);
    let scroll_row = pane
        .pending_scroll
        .take()
        .and_then(|flat| pane.grid_flat_to_row.get(flat).copied().flatten());
    let entries = &pane.entries;
    let groups = &pane.groups;
    let collapsed = &pane.collapsed_groups;
    let selected_paths = &pane.selected_paths;
    let selected_ordered = pane.selected_in_display_order();
    let current_dir = pane.path.clone();
    let dragging = ui.drag_payload::<DragPaths>().is_some();
    let rows = &pane.grid_rows;
    let images = &mut *ctx.images;
    let pending = &mut *ctx.pending;
    let actions = &mut *ctx.actions;
    let thumbnail_settings = ctx.thumbnail_settings;
    let device_pixel_ratio = ctx.device_pixel_ratio;
    let extras = &mut *extras;
    let response = ui
        .list(rows.len())
        .estimated_row_height(cell_h)
        .fill()
        .show(|ui, row_index| {
            let Some(row) = rows.get(row_index) else {
                return;
            };
            match row {
                GridRow::Header(group_index) => {
                    let Some(group) = groups.get(*group_index) else {
                        return;
                    };
                    let title = group_title(&group.key);
                    let expanded = !collapsed.contains(&group.key);
                    let (_, response) = ui
                        .row()
                        .w_fill()
                        .h(header_h)
                        .px(12)
                        .gap(6)
                        .items_center()
                        .children_with_response(|ui| {
                            let chevron = glyph_for_color(
                                ui,
                                if expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                theme.muted_foreground,
                                14.0,
                            );
                            show_icon_decorative(ui, &chevron, 10.0 * scale);
                            ui.text(title).text_sm().font_medium().muted();
                        });
                    if response.clicked() {
                        actions.push(PaneAction::ToggleGroup(group.key.clone()));
                    }
                }
                GridRow::Cells {
                    group,
                    start,
                    count,
                    flat_start,
                } => {
                    let Some(group) = groups.get(*group) else {
                        return;
                    };
                    // overflow_hidden 让行内容的最小宽度归零，列表才能被压窄到窗格宽度，列数才会跟着窗格变。
                    ui.row()
                        .w_fill()
                        .h(cell_h)
                        .gap(GRID_GAP)
                        .px(GRID_PAD)
                        .overflow_hidden()
                        .children(|ui| {
                            for offset in 0..*count {
                                let Some(&entry_idx) = group.entries.get(*start + offset) else {
                                    continue;
                                };
                                let Some(entry) = entries.get(entry_idx) else {
                                    continue;
                                };
                                let flat = *flat_start + offset;
                                let bitmap = entry_bitmap(
                                    entry,
                                    images,
                                    pending,
                                    thumbnail_settings,
                                    device_pixel_ratio,
                                    icon_size as f64,
                                );
                                let fallback = descriptor_for(ui, &entry.icon, icon_size);
                                let selected = selected_paths.contains(&entry.logic.path);
                                let bg = drop_hover_bg(theme, selected);
                                // 拖动时只高亮可作为投放目标的文件夹，其余行保持普通悬停。
                                let hover_bg = if dragging && entry.is_dir() {
                                    theme.accent.alpha(0.16)
                                } else {
                                    theme.muted
                                };
                                let mode = select_mode(ui);
                                let cut = extras.cut_paths.contains(&entry.logic.path);
                                let (icon_resp, response) = ui
                                    .column()
                                    .w(cell_w)
                                    .h(cell_h)
                                    .items_center()
                                    .justify_start()
                                    .gap(2)
                                    .rounded_md()
                                    .bg(bg)
                                    .hover(move |style| style.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        let (_, icon_resp) = ui
                                            .row()
                                            .size(icon_size, icon_size)
                                            .items_center()
                                            .justify_center()
                                            .opacity(cut_opacity(cut))
                                            .children_with_response(|ui| {
                                                if let Some(bitmap) = &bitmap {
                                                    {
                                                        let (tw, th) = fit_thumbnail(
                                                            bitmap, icon_size, icon_size,
                                                        );
                                                        ui.image(bitmap).size(tw, th)
                                                    }
                                                    .alt(format_args!("drag {}", entry.logic.name));
                                                } else {
                                                    show_icon(
                                                        ui,
                                                        &fallback,
                                                        icon_size,
                                                        format_args!("drag {}", entry.logic.name),
                                                    );
                                                }
                                            });
                                        let label_w = (cell_w - 12.0).max(40.0);
                                        let label = {
                                            let font = cpui::Font::ui(label_size);
                                            let fonts = ui.font_system();
                                            icon_label_text(&entry.logic.name, label_w, &|s| {
                                                fonts.measure(font, s)
                                            })
                                        };
                                        // 名称区固定占两行高度，只占一行的名称也不会让下方的文件大小上下错位。
                                        ui.column()
                                            .w(label_w)
                                            .h(label_line_h * 2.0)
                                            .items_center()
                                            .justify_start()
                                            .children(|ui| {
                                                let name_text = ui
                                                    .text(label)
                                                    .text_size(ctx.icon_label_size * scale)
                                                    .line_height(ctx.icon_label_size * scale * 1.3)
                                                    .aria_label(&entry.logic.name);
                                                let name_text = if cut {
                                                    name_text.text_color(
                                                        theme.foreground.alpha(CUT_OPACITY),
                                                    )
                                                } else {
                                                    name_text
                                                };
                                                name_text
                                                    .line_clamp(2)
                                                    .w(label_w)
                                                    .text_align(Align::Center);
                                            });
                                        if ctx.show_icon_file_size && !entry.is_dir() {
                                            // 注释文字用强调色（蓝色），并往上收一点，和名称挨紧。
                                            ui.text(size_text(entry))
                                                .text_size(ctx.icon_label_size * scale)
                                                .text_color(theme.accent)
                                                .mt(-1.0)
                                                .line_clamp(1)
                                                .w(label_w)
                                                .text_align(Align::Center);
                                        }
                                        icon_resp
                                    });
                                let drag = register_entry_drag_drop(
                                    ui,
                                    &response,
                                    &icon_resp,
                                    entry,
                                    &current_dir,
                                    &selected_ordered,
                                    actions,
                                );
                                if drag.clicked() {
                                    actions.push(PaneAction::Select {
                                        path: entry.logic.path.clone(),
                                        index: Some(flat),
                                        mode,
                                    });
                                }
                                if drag.double_clicked() {
                                    actions.push(PaneAction::Open {
                                        path: entry.logic.path.clone(),
                                        is_dir: entry.is_dir(),
                                    });
                                }
                                capture_row(
                                    extras,
                                    &entry.logic.path,
                                    &response,
                                    &icon_resp,
                                    entry.is_dir(),
                                    Some(flat),
                                    actions,
                                );
                            }
                        });
                }
            }
        });
    capture_background(ui, pane, extras, &response, actions);
    register_background_drop(ui, &response, &current_dir, actions);
    pane.grid_columns = cols;
    pane.content_width = response.rect().w;
    pane.viewport_height = response.rect().h;
    keep_scroll(
        ui,
        pane,
        &response,
        |pane, row| match pane.grid_rows.get(row) {
            Some(GridRow::Cells { flat_start, .. }) => Some(*flat_start),
            _ => None,
        },
        |pane, key| pane.grid_flat_to_row.get(key).copied().flatten(),
    );
    if let Some(row) = scroll_row {
        ui.scroll_to_row(&response, row);
    }
}

// ---------- 分栏视图 ----------

fn render_columns(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    ctx: &mut ViewCtx<'_>,
    extras: &mut ViewExtras,
) {
    if pane.columns.is_empty() {
        pane.reset_columns();
    }
    let theme = ui.theme();
    let scale = view_scale_at(pane.view_scale_index) as f32;
    let row_h = (theme.font_size + 17.0).max(30.0) * scale;
    let col_w = 220.0 * scale;
    let column_count = pane.columns.len();
    let current_dir = pane.path.clone();
    let selected_ordered = pane.selected_in_display_order();
    let images = &mut *ctx.images;
    let pending = &mut *ctx.pending;
    let actions = &mut *ctx.actions;
    let thumbnail_settings = ctx.thumbnail_settings;
    let device_pixel_ratio = ctx.device_pixel_ratio;
    let extras = &mut *extras;

    let (_, response) = ui
        .scroll()
        .flex_row()
        .w_fill()
        .h_fill()
        .gap(1)
        .bg(theme.border)
        .children_with_response(|ui| {
            for col_index in 0..column_count {
                let (entries, loading, error): (&[ViewEntry], bool, Option<&str>) =
                    if col_index == 0 {
                        (&pane.entries, pane.loading, pane.error.as_deref())
                    } else {
                        let column = &pane.columns[col_index];
                        (&column.entries, column.loading, column.error.as_deref())
                    };
                let next_path = pane
                    .columns
                    .get(col_index + 1)
                    .map(|column| column.path.clone());
                ui.column()
                    .w(col_w)
                    .h_fill()
                    .bg(theme.background)
                    .children(|ui| {
                        if let Some(message) = error {
                            ui.row().p(12).children(|ui| {
                                ui.text(message).text_sm().muted();
                            });
                            return;
                        }
                        if loading && entries.is_empty() {
                            ui.row().p(12).gap(6).items_center().children(|ui| {
                                ui.spinner();
                            });
                            return;
                        }
                        let list_response = ui
                            .list(entries.len())
                            .row_height(row_h)
                            .w(col_w)
                            .h_fill()
                            .show(|ui, index| {
                                let Some(entry) = entries.get(index) else {
                                    return;
                                };
                                let bitmap = entry_bitmap(
                                    entry,
                                    images,
                                    pending,
                                    thumbnail_settings,
                                    device_pixel_ratio,
                                    16.0 * scale as f64,
                                );
                                let fallback = descriptor_for(ui, &entry.icon, 16.0 * scale);
                                let is_current =
                                    next_path.as_deref() == Some(entry.logic.path.as_str());
                                let selected =
                                    pane.selected_paths.contains(&entry.logic.path) || is_current;
                                let bg = if selected {
                                    theme.accent.alpha(0.16)
                                } else {
                                    theme.background
                                };
                                let cut = extras.cut_paths.contains(&entry.logic.path);
                                let (icon_resp, response) = ui
                                    .row()
                                    .w_fill()
                                    .h(row_h)
                                    .px(10)
                                    .gap(8)
                                    .items_center()
                                    .bg(bg)
                                    .hover(|style| style.bg(theme.muted))
                                    .children_with_response(|ui| {
                                        let (_, icon_resp) = ui
                                            .row()
                                            .size(16.0 * scale, row_h)
                                            .items_center()
                                            .justify_center()
                                            .opacity(cut_opacity(cut))
                                            .children_with_response(|ui| {
                                                if let Some(bitmap) = &bitmap {
                                                    {
                                                        let (tw, th) = fit_thumbnail(
                                                            bitmap,
                                                            16.0 * scale,
                                                            16.0 * scale,
                                                        );
                                                        ui.image(bitmap).size(tw, th)
                                                    }
                                                    .alt(format_args!("drag {}", entry.logic.name));
                                                } else {
                                                    show_icon(
                                                        ui,
                                                        &fallback,
                                                        16.0 * scale,
                                                        format_args!("drag {}", entry.logic.name),
                                                    );
                                                }
                                            });
                                        let name_text =
                                            ui.text(&entry.logic.name).text_size(theme.font_size);
                                        let name_text = if cut {
                                            name_text
                                                .text_color(theme.foreground.alpha(CUT_OPACITY))
                                        } else {
                                            name_text
                                        };
                                        name_text.truncate().w_fill();
                                        if entry.is_dir() {
                                            let chevron = glyph_for_color(
                                                ui,
                                                "chevron-right",
                                                theme.muted_foreground,
                                                12.0,
                                            );
                                            show_icon_decorative(ui, &chevron, 12.0);
                                        }
                                        icon_resp
                                    });
                                let drag = register_entry_drag_drop(
                                    ui,
                                    &response,
                                    &icon_resp,
                                    entry,
                                    &current_dir,
                                    &selected_ordered,
                                    actions,
                                );
                                if drag.clicked() {
                                    actions.push(PaneAction::ColumnPick {
                                        col: col_index,
                                        path: entry.logic.path.clone(),
                                        is_dir: entry.is_dir(),
                                    });
                                }
                                if drag.double_clicked() {
                                    actions.push(PaneAction::Open {
                                        path: entry.logic.path.clone(),
                                        is_dir: entry.is_dir(),
                                    });
                                }
                                capture_row(
                                    extras,
                                    &entry.logic.path,
                                    &response,
                                    &icon_resp,
                                    entry.is_dir(),
                                    None,
                                    actions,
                                );
                            });
                        if list_response.clicked() {
                            actions.push(PaneAction::Activate);
                        }
                    });
            }
        });
    capture_background(ui, pane, extras, &response, actions);
    register_background_drop(ui, &response, &current_dir, actions);
    pane.viewport_height = response.rect().h;
}

// ---------- 树视图 ----------

fn render_tree(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    ctx: &mut ViewCtx<'_>,
    extras: &mut ViewExtras,
) {
    let theme = ui.theme();
    let scale = view_scale_at(pane.view_scale_index) as f32;
    let row_h = (theme.font_size + 17.0).max(30.0) * scale;
    let scroll_row = pane
        .pending_scroll
        .take()
        .and_then(|flat| pane.tree_flat_to_row.get(flat).copied().flatten());
    let entries = &pane.entries;
    let groups = &pane.groups;
    let collapsed = &pane.collapsed_groups;
    let current_dir = pane.path.clone();
    let selected_ordered = pane.selected_in_display_order();
    let tree_children = &pane.tree_children;
    let rows = &pane.tree_rows;
    let images = &mut *ctx.images;
    let pending = &mut *ctx.pending;
    let actions = &mut *ctx.actions;
    let thumbnail_settings = ctx.thumbnail_settings;
    let device_pixel_ratio = ctx.device_pixel_ratio;
    let extras = &mut *extras;
    let response = ui
        .list(rows.len())
        .row_height(row_h)
        .fill()
        .show(|ui, row_index| {
            let Some(row) = rows.get(row_index) else {
                return;
            };
            match row {
                TreeRow::Header(group_index) => {
                    let Some(group) = groups.get(*group_index) else {
                        return;
                    };
                    let title = group_title(&group.key);
                    let open = !collapsed.contains(&group.key);
                    let (_, response) = ui
                        .row()
                        .w_fill()
                        .h(row_h)
                        .px(12)
                        .gap(6)
                        .items_center()
                        .children_with_response(|ui| {
                            let chevron = glyph_for_color(
                                ui,
                                if open {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                theme.muted_foreground,
                                14.0,
                            );
                            show_icon_decorative(ui, &chevron, 10.0 * scale);
                            ui.text(title).text_sm().font_medium().muted();
                        });
                    if response.clicked() {
                        actions.push(PaneAction::ToggleGroup(group.key.clone()));
                    }
                }
                TreeRow::Root { entry_idx, flat } => {
                    let Some(entry) = entries.get(*entry_idx) else {
                        return;
                    };
                    tree_entry_row(
                        ui,
                        entry,
                        0,
                        *flat,
                        None,
                        pane,
                        theme,
                        row_h,
                        scale,
                        images,
                        pending,
                        thumbnail_settings,
                        device_pixel_ratio,
                        actions,
                        extras,
                        &selected_ordered,
                    );
                }
                TreeRow::Child {
                    dir,
                    index,
                    depth,
                    path,
                } => {
                    let Some(entry) = tree_children
                        .get(dir)
                        .and_then(|children| children.get(*index))
                    else {
                        return;
                    };
                    tree_entry_row(
                        ui,
                        entry,
                        *depth,
                        usize::MAX,
                        Some(path.as_str()),
                        pane,
                        theme,
                        row_h,
                        scale,
                        images,
                        pending,
                        thumbnail_settings,
                        device_pixel_ratio,
                        actions,
                        extras,
                        &selected_ordered,
                    );
                }
            }
        });
    capture_background(ui, pane, extras, &response, actions);
    register_background_drop(ui, &response, &current_dir, actions);
    pane.viewport_height = response.rect().h;
    keep_scroll(
        ui,
        pane,
        &response,
        |pane, row| match pane.tree_rows.get(row) {
            Some(TreeRow::Root { flat, .. }) => Some(*flat),
            _ => None,
        },
        |pane, key| pane.tree_flat_to_row.get(key).copied().flatten(),
    );
    if let Some(row) = scroll_row {
        ui.scroll_to_row(&response, row);
    }
}

#[allow(clippy::too_many_arguments)]
fn tree_entry_row(
    ui: &mut Ui<'_>,
    entry: &ViewEntry,
    depth: usize,
    flat: usize,
    focus_path: Option<&str>,
    pane: &PaneState,
    theme: cpui::Theme,
    row_h: f32,
    scale: f32,
    images: &mut ImageCache,
    pending: &mut Vec<(String, ImageKind)>,
    thumbnail_settings: &ThumbnailSettings,
    device_pixel_ratio: f64,
    actions: &mut Vec<PaneAction>,
    extras: &mut ViewExtras,
    selected_ordered: &[String],
) {
    let bitmap = entry_bitmap(
        entry,
        images,
        pending,
        thumbnail_settings,
        device_pixel_ratio,
        16.0 * scale as f64,
    );
    let fallback = descriptor_for(ui, &entry.icon, 16.0 * scale);
    let selected = pane.selected_paths.contains(&entry.logic.path);
    let bg = if selected {
        theme.accent.alpha(0.16)
    } else {
        theme.background
    };
    let is_expanded = pane.tree_expanded.contains(&entry.logic.path);
    let indent = 12.0 + depth as f32 * 16.0;
    let mode = select_mode(ui);
    let (icon_resp, response) = ui
        .row()
        .w_fill()
        .h(row_h)
        .pl(indent)
        .pr(12)
        .gap(6)
        .items_center()
        .bg(bg)
        .hover(|style| style.bg(theme.muted))
        .children_with_response(|ui| {
            if entry.is_dir() {
                let chevron = glyph_for_color(
                    ui,
                    if is_expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    theme.muted_foreground,
                    14.0,
                );
                let (_, hit) = ui
                    .row()
                    .size(16.0, row_h)
                    .items_center()
                    .justify_center()
                    .children_with_response(|ui| {
                        show_icon_decorative(ui, &chevron, 14.0);
                    });
                if hit.clicked() {
                    actions.push(PaneAction::ToggleTreeDir(entry.logic.path.clone()));
                }
            } else {
                ui.column().w(14).h(14).children(|_| {});
            }
            let (_, icon_resp) = ui
                .row()
                .size(16.0 * scale, row_h)
                .items_center()
                .justify_center()
                .children_with_response(|ui| {
                    if let Some(bitmap) = &bitmap {
                        {
                            let (tw, th) = fit_thumbnail(bitmap, 16.0 * scale, 16.0 * scale);
                            ui.image(bitmap).size(tw, th)
                        }
                        .alt(format_args!("drag {}", entry.logic.name));
                    } else {
                        show_icon(
                            ui,
                            &fallback,
                            16.0 * scale,
                            format_args!("drag {}", entry.logic.name),
                        );
                    }
                });
            let name_text = ui.text(&entry.logic.name);
            let name_text = if extras.cut_paths.contains(&entry.logic.path) {
                name_text.text_color(theme.muted)
            } else {
                name_text
            };
            name_text.truncate().w_fill();
            icon_resp
        });
    let drag = register_entry_drag_drop(
        ui,
        &response,
        &icon_resp,
        entry,
        &pane.path,
        selected_ordered,
        actions,
    );
    if drag.clicked() {
        let index = if flat == usize::MAX { None } else { Some(flat) };
        let selected_path = focus_path.unwrap_or(entry.logic.path.as_str());
        actions.push(PaneAction::Select {
            path: selected_path.to_owned(),
            index,
            mode,
        });
    }
    if drag.double_clicked() {
        actions.push(PaneAction::Open {
            path: entry.logic.path.clone(),
            is_dir: entry.is_dir(),
        });
    }
    let index = if flat == usize::MAX { None } else { Some(flat) };
    capture_row(
        extras,
        &entry.logic.path,
        &response,
        &icon_resp,
        entry.is_dir(),
        index,
        actions,
    );
}

// ---------- 画廊视图 ----------

fn render_gallery(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    ctx: &mut ViewCtx<'_>,
    extras: &mut ViewExtras,
) {
    let theme = ui.theme();
    let scale = view_scale_at(pane.view_scale_index) as f32;
    let count = pane.flat_indices.len();
    if count == 0 {
        return;
    }
    let index = pane.gallery_index.min(count - 1);
    let entry_index = pane.flat_indices[index];
    let Some(entry) = pane.entries.get(entry_index) else {
        return;
    };
    let bitmap = entry_bitmap(
        entry,
        ctx.images,
        ctx.pending,
        ctx.thumbnail_settings,
        ctx.device_pixel_ratio,
        320.0 * scale as f64,
    );
    let fallback = descriptor_for(ui, &entry.icon, 96.0 * scale);
    let name = entry.logic.name.clone();
    let meta = format!(
        "{} · {}",
        size_text(entry),
        format_timestamp(entry.logic.modified_ms)
    );
    let path = entry.logic.path.clone();
    let is_dir = entry.is_dir();
    let current_dir = pane.path.clone();
    let selected_ordered = pane.selected_in_display_order();
    let actions = &mut *ctx.actions;
    let extras = &mut *extras;
    let cut = extras.cut_paths.contains(&path);

    let (_, response) = ui.column().fill().children_with_response(|ui| {
        let (icon_resp, stage) = ui
            .row()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .gap(16)
            .p(16)
            .rounded_lg()
            .bg(theme.muted.alpha(0.4))
            .children_with_response(|ui| {
                let previous_icon = glyph_for(ui, "back", theme.font_size_sm + 2.0);
                if ui
                    .button(tr0("preview.previous-file"))
                    .icon(previous_icon)
                    .small()
                    .ghost()
                    .disabled(index == 0)
                    .clicked()
                {
                    actions.push(PaneAction::GalleryStep(-1));
                }
                let (_, icon_resp) = ui
                    .column()
                    .items_center()
                    .gap(8)
                    .opacity(cut_opacity(cut))
                    .children_with_response(|ui| {
                        if let Some(bitmap) = &bitmap {
                            {
                                let (tw, th) = fit_thumbnail(bitmap, 320.0 * scale, 240.0 * scale);
                                ui.image(bitmap).size(tw, th)
                            }
                            .alt(format_args!("drag {name}"));
                        } else {
                            show_icon(ui, &fallback, 96.0 * scale, format_args!("drag {name}"));
                        }
                        let name_text = ui.text(&name).font_bold();
                        drop(name_text);
                        ui.text(&meta).text_sm().muted();
                    });
                let next_icon = glyph_for(ui, "forward", theme.font_size_sm + 2.0);
                if ui
                    .button(tr0("preview.next-file"))
                    .icon(next_icon)
                    .small()
                    .ghost()
                    .disabled(index + 1 >= count)
                    .clicked()
                {
                    actions.push(PaneAction::GalleryStep(1));
                }
                icon_resp
            });
        let drag = register_entry_drag_drop(
            ui,
            &stage,
            &icon_resp,
            entry,
            &current_dir,
            &selected_ordered,
            &mut *actions,
        );
        if drag.clicked() {
            actions.push(PaneAction::Activate);
        }
        if drag.double_clicked() {
            actions.push(PaneAction::Open {
                path: path.clone(),
                is_dir,
            });
        }
        capture_row(
            extras,
            &path,
            &stage,
            &icon_resp,
            is_dir,
            Some(index),
            actions,
        );

        let images = &mut *ctx.images;
        let pending = &mut *ctx.pending;
        let thumbnail_settings = ctx.thumbnail_settings;
        let device_pixel_ratio = ctx.device_pixel_ratio;
        let selected_paths = &pane.selected_paths;
        let entries = &pane.entries;
        let flat_indices = &pane.flat_indices;
        // ponytail: 只渲染当前项前后各 5 个格子；需要手动滚缩略图条时再换成滚动偏移窗口。
        let window_start = index.saturating_sub(5);
        let window_end = (index + 6).min(flat_indices.len());
        let label_size = theme.text_size(ctx.icon_label_size);
        let cell_w = icon_cell_width(84.0 * scale, label_size);
        let strip_h = (48.0 * scale + 4.0 + label_size * 3.0 + 16.0).max(104.0 * scale);
        ui.scroll()
            .flex_row()
            .w_fill()
            .h(strip_h)
            .gap(8)
            .px(12)
            .py(8)
            .bg(theme.muted)
            .children(|ui| {
                for (flat, &entry_index) in flat_indices
                    .iter()
                    .enumerate()
                    .take(window_end)
                    .skip(window_start)
                {
                    let Some(item) = entries.get(entry_index) else {
                        continue;
                    };
                    let thumb = entry_bitmap(
                        item,
                        images,
                        pending,
                        thumbnail_settings,
                        device_pixel_ratio,
                        48.0 * scale as f64,
                    );
                    let fallback = descriptor_for(ui, &item.icon, 48.0 * scale);
                    let selected = flat == index || selected_paths.contains(&item.logic.path);
                    let bg = if selected {
                        theme.accent.alpha(0.16)
                    } else {
                        theme.muted
                    };
                    let (icon_resp, cell) = ui
                        .column()
                        .w(cell_w)
                        .h_fill()
                        .items_center()
                        .justify_start()
                        .gap(4)
                        .rounded_md()
                        .bg(bg)
                        .hover(|style| style.bg(theme.border))
                        .children_with_response(|ui| {
                            let (_, icon_resp) = ui
                                .row()
                                .size(48.0 * scale, 48.0 * scale)
                                .items_center()
                                .justify_center()
                                .children_with_response(|ui| {
                                    if let Some(thumb) = &thumb {
                                        {
                                            let (tw, th) =
                                                fit_thumbnail(thumb, 48.0 * scale, 48.0 * scale);
                                            ui.image(thumb).size(tw, th)
                                        }
                                        .alt(format_args!("drag {}", item.logic.name));
                                    } else {
                                        show_icon(
                                            ui,
                                            &fallback,
                                            48.0 * scale,
                                            format_args!("drag {}", item.logic.name),
                                        );
                                    }
                                });
                            let label_w = (cell_w - 8.0).max(40.0);
                            let label = {
                                let font = cpui::Font::ui(label_size);
                                let fonts = ui.font_system();
                                icon_label_text(&item.logic.name, label_w, &|s| {
                                    fonts.measure(font, s)
                                })
                            };
                            ui.text(label)
                                .text_size(ctx.icon_label_size)
                                .aria_label(&item.logic.name)
                                .line_clamp(2)
                                .w(label_w)
                                .text_align(Align::Center);
                            icon_resp
                        });
                    let drag = register_entry_drag_drop(
                        ui,
                        &cell,
                        &icon_resp,
                        item,
                        &current_dir,
                        &selected_ordered,
                        actions,
                    );
                    if drag.clicked() {
                        actions.push(PaneAction::GallerySelect(flat));
                    }
                    if drag.double_clicked() {
                        actions.push(PaneAction::Open {
                            path: item.logic.path.clone(),
                            is_dir: item.is_dir(),
                        });
                    }
                    capture_row(
                        extras,
                        &item.logic.path,
                        &cell,
                        &icon_resp,
                        item.is_dir(),
                        Some(flat),
                        actions,
                    );
                }
            });
    });
    capture_background(ui, pane, extras, &response, actions);
    register_background_drop(ui, &response, &current_dir, actions);
    pane.viewport_height = response.rect().h;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_fits_box_without_changing_aspect_ratio() {
        let wide = Bitmap::from_rgba(400, 100, vec![0u8; 400 * 100 * 4]).unwrap();
        assert_eq!(fit_thumbnail(&wide, 64.0, 64.0), (64.0, 16.0));
        let tall = Bitmap::from_rgba(100, 400, vec![0u8; 100 * 400 * 4]).unwrap();
        assert_eq!(fit_thumbnail(&tall, 64.0, 64.0), (16.0, 64.0));
        let square = Bitmap::from_rgba(50, 50, vec![0u8; 50 * 50 * 4]).unwrap();
        assert_eq!(fit_thumbnail(&square, 64.0, 64.0), (64.0, 64.0));
        let photo = Bitmap::from_rgba(800, 200, vec![0u8; 800 * 200 * 4]).unwrap();
        assert_eq!(fit_thumbnail(&photo, 320.0, 240.0), (320.0, 80.0));
    }

    #[test]
    fn icon_label_uses_two_lines_and_keeps_suffix_when_truncated() {
        let measure = |text: &str| text.chars().count() as f32 * 10.0;
        assert_eq!(icon_label_text("short.txt", 100.0, &measure), "short.txt");
        assert_eq!(
            icon_label_text("abcdefghijklmno", 100.0, &measure),
            "abcdefghijklmno"
        );
        let name = "a_very_long_file_name_with_a_suffix.pdf";
        let label = icon_label_text(name, 100.0, &measure);
        assert!(label.contains('…'), "{label}");
        assert!(label.ends_with(".pdf"), "{label}");
        assert!(label.starts_with("a_very"), "{label}");
        assert!(fits_lines(&label, 100.0, 2, &measure), "{label}");
    }

    #[test]
    fn icon_label_first_line_keeps_eight_cjk_characters() {
        let measure = |text: &str| text.chars().count() as f32 * 10.0;
        let name = "这是一个非常非常长的中文文件名.pdf";
        let width = 100.0;
        let label = icon_label_text(name, width, &measure);
        let head = label.split('…').next().unwrap_or_default();
        assert!(head.chars().count() >= 8, "{label}");
        assert!(label.ends_with(".pdf"), "{label}");
        assert!(fits_lines(&label, width, 2, &measure), "{label}");
        assert!(icon_cell_width(84.0, 12.0) - 8.0 >= 8.0 * 12.0);
    }
}

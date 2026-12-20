//! 思维导图节点树到画布坐标的布局计算，只依赖标准库。
//!
//! 对齐 `MindMapView.tsx` 的层级缩进、折叠展开（路径 `0.1.2`）、
//! 缩放范围（0.4–2.5，步进 0.15）与节点/连线绘制语义。

use std::collections::BTreeSet;

/// 画布内边距（对应 `.mindmap-canvas` 的 12px）。
pub const CANVAS_PADDING: f32 = 12.0;
/// 每层缩进：子节点相对父节点右移（节点 margin 4 + 子容器 14 + 8）。
pub const INDENT_X: f32 = 26.0;
/// 标题行最小高度。
pub const NODE_MIN_HEIGHT: f32 = 24.0;
/// 折叠按钮宽度与标题行间距。
pub const TOGGLE_WIDTH: f32 = 18.0;
pub const TOGGLE_GAP: f32 = 4.0;
/// 标题文本左右内边距。
pub const TITLE_PADDING_X: f32 = 7.0;
/// 标题行高度与备注行高、备注上下间距。
pub const ROW_GAP: f32 = 4.0;
pub const NOTE_LINE_HEIGHT: f32 = 16.0;
pub const NOTE_MARGIN_Y: f32 = 6.0;
/// 兄弟子树之间的垂直间距。
pub const SIBLING_GAP: f32 = 6.0;
/// 文本宽度估算：ASCII 与宽字符（CJK 等）分别按 7px / 14px。
pub const CHAR_WIDTH: f32 = 7.0;
pub const WIDE_CHAR_WIDTH: f32 = 14.0;

pub const MIN_ZOOM: f32 = 0.4;
pub const MAX_ZOOM: f32 = 2.5;
pub const ZOOM_STEP: f32 = 0.15;

/// 思维导图节点（与 `contracts::MindNode` 字段一致，避免依赖业务 crate）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MindNode {
    pub title: String,
    pub note: Option<String>,
    pub children: Vec<MindNode>,
}

impl MindNode {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            note: None,
            children: Vec::new(),
        }
    }
}

/// 思维导图文档。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mindmap {
    pub title: String,
    pub root: MindNode,
}

/// 布局尺寸参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutMetrics {
    pub canvas_padding: f32,
    pub indent_x: f32,
    pub node_min_height: f32,
    pub toggle_width: f32,
    pub toggle_gap: f32,
    pub title_padding_x: f32,
    pub note_line_height: f32,
    pub note_margin_y: f32,
    pub sibling_gap: f32,
    pub char_width: f32,
    pub wide_char_width: f32,
}

impl Default for LayoutMetrics {
    fn default() -> Self {
        Self {
            canvas_padding: CANVAS_PADDING,
            indent_x: INDENT_X,
            node_min_height: NODE_MIN_HEIGHT,
            toggle_width: TOGGLE_WIDTH,
            toggle_gap: TOGGLE_GAP,
            title_padding_x: TITLE_PADDING_X,
            note_line_height: NOTE_LINE_HEIGHT,
            note_margin_y: NOTE_MARGIN_Y,
            sibling_gap: SIBLING_GAP,
            char_width: CHAR_WIDTH,
            wide_char_width: WIDE_CHAR_WIDTH,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

/// 布局后的节点。
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNode {
    /// 树路径，根为 `0`，第 i 个子节点为 `{parent}.{i}`，与折叠集合键一致。
    pub path: String,
    pub depth: usize,
    pub title: String,
    pub note: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub has_children: bool,
    pub collapsed: bool,
}

/// 父子连线：三次贝塞尔控制点。
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub start: Point,
    pub end: Point,
    pub control1: Point,
    pub control2: Point,
}

impl Edge {
    /// 生成 SVG `d` 路径字符串。
    pub fn svg_path(&self) -> String {
        format!(
            "M {:.2} {:.2} C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2}",
            self.start.x,
            self.start.y,
            self.control1.x,
            self.control1.y,
            self.control2.x,
            self.control2.y,
            self.end.x,
            self.end.y
        )
    }
}

/// 完整布局结果。
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<Edge>,
    pub width: f32,
    pub height: f32,
}

/// 使用默认尺寸参数布局。
pub fn layout_mindmap(root: &MindNode, collapsed: &BTreeSet<String>) -> Layout {
    layout_mindmap_with_metrics(root, collapsed, &LayoutMetrics::default())
}

/// 布局导图文档。
pub fn layout_map(map: &Mindmap, collapsed: &BTreeSet<String>) -> Layout {
    layout_mindmap(&map.root, collapsed)
}

/// 按给定参数布局节点树；折叠节点的子孙不参与布局也不生成连线。
pub fn layout_mindmap_with_metrics(
    root: &MindNode,
    collapsed: &BTreeSet<String>,
    metrics: &LayoutMetrics,
) -> Layout {
    let mut layout = Layout {
        nodes: Vec::new(),
        edges: Vec::new(),
        width: metrics.canvas_padding * 2.0,
        height: metrics.canvas_padding * 2.0,
    };
    place(
        root,
        "0",
        0,
        metrics.canvas_padding,
        metrics.canvas_padding,
        collapsed,
        metrics,
        None,
        &mut layout,
    );
    layout
}

/// 估算单个节点尺寸：标题行宽度由字符宽度决定，备注按行数增加高度。
pub fn node_size(node: &MindNode, metrics: &LayoutMetrics) -> Size {
    let text_width = estimate_text_width(&node.title, metrics);
    let width =
        metrics.toggle_width + metrics.toggle_gap + text_width + metrics.title_padding_x * 2.0;
    let note_lines = node
        .note
        .as_deref()
        .map(|note| note.lines().count())
        .unwrap_or(0);
    let extra = if note_lines > 0 {
        note_lines as f32 * metrics.note_line_height + metrics.note_margin_y
    } else {
        0.0
    };
    Size {
        width,
        height: metrics.node_min_height + extra,
    }
}

fn estimate_text_width(text: &str, metrics: &LayoutMetrics) -> f32 {
    text.chars()
        .map(|ch| {
            if ch.is_ascii() {
                metrics.char_width
            } else {
                metrics.wide_char_width
            }
        })
        .sum()
}

fn is_collapsed(node: &MindNode, path: &str, collapsed: &BTreeSet<String>) -> bool {
    !node.children.is_empty() && collapsed.contains(path)
}

fn measure(
    node: &MindNode,
    path: &str,
    collapsed: &BTreeSet<String>,
    metrics: &LayoutMetrics,
) -> f32 {
    let own = node_size(node, metrics).height;
    if node.children.is_empty() || collapsed.contains(path) {
        return own;
    }
    let mut total = 0.0;
    for (index, child) in node.children.iter().enumerate() {
        if index > 0 {
            total += metrics.sibling_gap;
        }
        let child_path = format!("{path}.{index}");
        total += measure(child, &child_path, collapsed, metrics);
    }
    own.max(total)
}

#[allow(clippy::too_many_arguments)]
fn place(
    node: &MindNode,
    path: &str,
    depth: usize,
    x: f32,
    top: f32,
    collapsed: &BTreeSet<String>,
    metrics: &LayoutMetrics,
    parent: Option<(&str, f32, f32)>,
    layout: &mut Layout,
) {
    let size = node_size(node, metrics);
    let subtree = measure(node, path, collapsed, metrics);
    let y = top + (subtree - size.height) / 2.0;
    let has_children = !node.children.is_empty();
    let is_collapsed = is_collapsed(node, path, collapsed);

    if let Some((parent_path, parent_right, parent_center_y)) = parent {
        let start = Point {
            x: parent_right,
            y: parent_center_y,
        };
        let end = Point {
            x,
            y: y + metrics.node_min_height / 2.0,
        };
        let dx = (end.x - start.x) * 0.5;
        layout.edges.push(Edge {
            from: parent_path.to_string(),
            to: path.to_string(),
            start,
            end,
            control1: Point {
                x: start.x + dx,
                y: start.y,
            },
            control2: Point {
                x: end.x - dx,
                y: end.y,
            },
        });
    }

    layout.nodes.push(LayoutNode {
        path: path.to_string(),
        depth,
        title: node.title.clone(),
        note: node.note.clone(),
        x,
        y,
        width: size.width,
        height: size.height,
        has_children,
        collapsed: is_collapsed,
    });
    layout.width = layout.width.max(x + size.width + metrics.canvas_padding);
    layout.height = layout.height.max(y + size.height + metrics.canvas_padding);

    if is_collapsed || !has_children {
        return;
    }

    let mut children_total = 0.0;
    for (index, child) in node.children.iter().enumerate() {
        if index > 0 {
            children_total += metrics.sibling_gap;
        }
        let child_path = format!("{path}.{index}");
        children_total += measure(child, &child_path, collapsed, metrics);
    }
    let mut child_top = top + (subtree - children_total) / 2.0;
    let parent_anchor = (path, x + size.width, y + metrics.node_min_height / 2.0);
    for (index, child) in node.children.iter().enumerate() {
        let child_path = format!("{path}.{index}");
        place(
            child,
            &child_path,
            depth + 1,
            x + metrics.indent_x,
            child_top,
            collapsed,
            metrics,
            Some(parent_anchor),
            layout,
        );
        child_top += measure(child, &child_path, collapsed, metrics) + metrics.sibling_gap;
    }
}

/// 切换某个路径的折叠状态。
pub fn toggle_collapsed(collapsed: &mut BTreeSet<String>, path: &str) {
    if !collapsed.remove(path) {
        collapsed.insert(path.to_string());
    }
}

/// 把缩放值限制在 0.4–2.5 并保留两位小数。
pub fn clamp_zoom(value: f32) -> f32 {
    ((value.clamp(MIN_ZOOM, MAX_ZOOM)) * 100.0).round() / 100.0
}

/// 按步进调整缩放，对齐 `zoomBy` 的取整与范围限制。
pub fn zoom_by(current: f32, delta: f32) -> f32 {
    let rounded = ((current + delta) * 100.0).round() / 100.0;
    rounded.clamp(MIN_ZOOM, MAX_ZOOM)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(title: &str) -> MindNode {
        MindNode::new(title)
    }

    fn node(title: &str, children: Vec<MindNode>) -> MindNode {
        let mut node = MindNode::new(title);
        node.children = children;
        node
    }

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "expected {b}, got {a}");
    }

    #[test]
    fn single_root_has_padding_and_bounds() {
        let root = leaf("根");
        let layout = layout_mindmap(&root, &BTreeSet::new());
        assert_eq!(layout.nodes.len(), 1);
        assert!(layout.edges.is_empty());
        let node = &layout.nodes[0];
        assert_eq!(node.path, "0");
        assert_eq!(node.depth, 0);
        approx(node.x, CANVAS_PADDING);
        approx(node.y, CANVAS_PADDING);
        // 18 toggle + 4 gap + 14 宽字符 + 14 padding
        approx(node.width, 50.0);
        approx(node.height, 24.0);
        approx(layout.width, CANVAS_PADDING + 50.0 + CANVAS_PADDING);
        approx(layout.height, CANVAS_PADDING + 24.0 + CANVAS_PADDING);
    }

    #[test]
    fn children_stack_vertically_and_parent_is_centered() {
        let root = node("root", vec![leaf("a"), leaf("b")]);
        let layout = layout_mindmap(&root, &BTreeSet::new());
        assert_eq!(layout.nodes.len(), 3);
        assert_eq!(layout.edges.len(), 2);
        let by_path = |p: &str| layout.nodes.iter().find(|n| n.path == p).unwrap();
        let r = by_path("0");
        let a = by_path("0.0");
        let b = by_path("0.1");
        assert_eq!(a.depth, 1);
        assert_eq!(b.depth, 1);
        approx(a.x, CANVAS_PADDING + INDENT_X);
        approx(b.x, CANVAS_PADDING + INDENT_X);
        // 两个叶子总高 24+6+24=54，父节点居中 => 相对子块顶部偏移 15
        approx(a.y, CANVAS_PADDING);
        approx(b.y, CANVAS_PADDING + 24.0 + SIBLING_GAP);
        approx(r.y, CANVAS_PADDING + 15.0);
        assert_eq!(layout.edges[0].from, "0");
        assert_eq!(layout.edges[0].to, "0.0");
        approx(layout.edges[0].start.x, r.x + r.width);
        approx(layout.edges[0].start.y, r.y + 12.0);
        approx(layout.edges[0].end.x, a.x);
        approx(layout.edges[0].end.y, a.y + 12.0);
    }

    #[test]
    fn nested_nodes_indent_by_depth_and_paths_are_stable() {
        let root = node("r", vec![node("c", vec![leaf("g")])]);
        let layout = layout_mindmap(&root, &BTreeSet::new());
        let paths: Vec<_> = layout.nodes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths, ["0", "0.0", "0.0.0"]);
        let g = layout.nodes.iter().find(|n| n.path == "0.0.0").unwrap();
        assert_eq!(g.depth, 2);
        approx(g.x, CANVAS_PADDING + INDENT_X * 2.0);
        assert_eq!(layout.edges.len(), 2);
    }

    #[test]
    fn collapsed_node_hides_descendants_and_edges() {
        let root = node("r", vec![node("c", vec![leaf("g")])]);
        let mut collapsed = BTreeSet::new();
        toggle_collapsed(&mut collapsed, "0.0");
        let layout = layout_mindmap(&root, &collapsed);
        assert_eq!(layout.nodes.len(), 2);
        assert_eq!(layout.edges.len(), 1);
        let c = layout.nodes.iter().find(|n| n.path == "0.0").unwrap();
        assert!(c.has_children);
        assert!(c.collapsed);
        assert!(layout.nodes.iter().all(|n| n.path != "0.0.0"));
        toggle_collapsed(&mut collapsed, "0.0");
        assert!(collapsed.is_empty());
    }

    #[test]
    fn note_and_unicode_affect_node_size() {
        let mut root = MindNode::new("标题");
        root.note = Some("第一行\n第二行".into());
        let size = node_size(&root, &LayoutMetrics::default());
        approx(
            size.height,
            NODE_MIN_HEIGHT + 2.0 * NOTE_LINE_HEIGHT + NOTE_MARGIN_Y,
        );
        let ascii = node_size(&leaf("ab"), &LayoutMetrics::default());
        let cjk = node_size(&leaf("中文"), &LayoutMetrics::default());
        assert!(cjk.width > ascii.width);
        approx(
            cjk.width - ascii.width,
            2.0 * (WIDE_CHAR_WIDTH - CHAR_WIDTH),
        );
    }

    #[test]
    fn edge_svg_path_is_well_formed() {
        let root = node("r", vec![leaf("c")]);
        let layout = layout_mindmap(&root, &BTreeSet::new());
        let path = layout.edges[0].svg_path();
        assert!(path.starts_with("M "));
        assert_eq!(path.matches(" C ").count(), 1);
        assert_eq!(
            path.split_whitespace()
                .filter(|p| p.parse::<f32>().is_ok())
                .count(),
            6
        );
    }

    #[test]
    fn zoom_is_clamped_and_rounded() {
        assert_eq!(zoom_by(1.0, ZOOM_STEP), 1.15);
        assert_eq!(zoom_by(2.4, ZOOM_STEP), 2.5);
        assert_eq!(zoom_by(0.5, -ZOOM_STEP), 0.4);
        assert_eq!(zoom_by(1.004, 0.0), 1.0);
        assert_eq!(clamp_zoom(0.1), 0.4);
        assert_eq!(clamp_zoom(9.0), 2.5);
    }

    #[test]
    fn empty_children_and_empty_title_are_safe() {
        let root = MindNode::new("");
        let layout = layout_map(
            &Mindmap {
                title: "t".into(),
                root,
            },
            &BTreeSet::new(),
        );
        assert_eq!(layout.nodes.len(), 1);
        assert!(!layout.nodes[0].has_children);
        assert!(layout.nodes[0].width > 0.0);
    }
}

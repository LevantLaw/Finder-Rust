//! 拖放落点纯逻辑：路径规范化、自身/子目录判断、应用内移动与外部拖入、插入位置与坐标换算。
//! 对应 `apps/src/features/drag-drop/drop-policy.ts` 与 `drop-actions.ts` 中的纯函数部分。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAction {
    Copy,
    Move,
    None,
}

impl DropAction {
    pub fn as_str(self) -> &'static str {
        match self {
            DropAction::Copy => "copy",
            DropAction::Move => "move",
            DropAction::None => "none",
        }
    }
}

/// 去掉末尾斜杠，根目录保持 "/"。
pub fn normalize_drop_path(path: &str) -> String {
    if path == "/" {
        return "/".to_owned();
    }
    path.trim_end_matches('/').to_owned()
}

/// path 是否等于 parent 或位于 parent 之下。
pub fn is_self_or_descendant(path: &str, parent: &str) -> bool {
    let target = normalize_drop_path(path);
    let base = normalize_drop_path(parent);
    if target == base {
        return true;
    }
    if base == "/" {
        return target.starts_with('/');
    }
    target.starts_with(&format!("{base}/"))
}

pub fn parent_dir(path: &str) -> String {
    let normalized = normalize_drop_path(path);
    match normalized.rfind('/') {
        Some(index) if index > 0 => normalized[..index].to_owned(),
        _ => "/".to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DropRowRect {
    pub token: String,
    pub top: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropInsertion {
    pub token: String,
    pub after: bool,
}

/// 根据各行的 rect 和鼠标 y 计算插入位置。
/// 落在首行中点之上返回首行之前，落在末行中点之下返回末行之后，行间取下一行之前。
pub fn insertion_for_y(rows: &[DropRowRect], y: f64) -> Option<DropInsertion> {
    if rows.is_empty() {
        return None;
    }
    for row in rows {
        if y < row.top + row.height / 2.0 {
            return Some(DropInsertion {
                token: row.token.clone(),
                after: false,
            });
        }
    }
    let last = rows.last()?;
    Some(DropInsertion {
        token: last.token.clone(),
        after: true,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragPoint {
    pub x: f64,
    pub y: f64,
}

/// 窗口系统在 macOS/Linux 上给出的拖放位置已经是相对窗口内容的逻辑像素；
/// 只有 Windows WebView2 需要按 DPR 换算。
pub fn drag_position_to_client(
    position: DragPoint,
    platform: &str,
    device_pixel_ratio: f64,
) -> DragPoint {
    if !platform.to_lowercase().contains("win") {
        return position;
    }
    let scale = if device_pixel_ratio > 0.0 {
        device_pixel_ratio
    } else {
        1.0
    };
    DragPoint {
        x: position.x / scale,
        y: position.y / scale,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropResult {
    pub action: DropAction,
    pub paths: Vec<String>,
}

/// 计算一次拖放要执行的动作。
/// source_dir 为空表示外部拖入（复制）；非空表示应用内拖拽（移动到别的目录，同目录则忽略）。
pub fn resolve_drop<P: AsRef<str>>(
    paths: &[P],
    dest_dir: &str,
    source_dir: Option<&str>,
) -> DropResult {
    let dest = normalize_drop_path(dest_dir);
    if !dest.starts_with('/') || paths.is_empty() {
        return DropResult {
            action: DropAction::None,
            paths: Vec::new(),
        };
    }
    let valid: Vec<String> = paths
        .iter()
        .map(|path| path.as_ref())
        .filter(|path| path.starts_with('/') && !is_self_or_descendant(&dest, path))
        .map(str::to_owned)
        .collect();
    if valid.is_empty() {
        return DropResult {
            action: DropAction::None,
            paths: Vec::new(),
        };
    }
    if source_dir.is_some_and(|value| !value.is_empty()) {
        let moving: Vec<String> = valid
            .into_iter()
            .filter(|path| parent_dir(path) != dest)
            .collect();
        if moving.is_empty() {
            return DropResult {
                action: DropAction::None,
                paths: Vec::new(),
            };
        }
        return DropResult {
            action: DropAction::Move,
            paths: moving,
        };
    }
    DropResult {
        action: DropAction::Copy,
        paths: valid,
    }
}

/// 把 `resolve_drop` 的结果映射成可执行动作；同目录移动、拖入自身或后代返回 `None`。
pub fn drop_result_to_action(
    result: &DropResult,
    dest_dir: &str,
    source_dir: Option<&str>,
) -> Option<DropAction> {
    match result.action {
        DropAction::None => None,
        DropAction::Copy => Some(DropAction::Copy),
        DropAction::Move => {
            if source_dir.is_none_or(|value| value.is_empty()) {
                return Some(DropAction::Copy);
            }
            let dest = normalize_drop_path(dest_dir);
            let any_moving = result
                .paths
                .iter()
                .any(|path| !is_self_or_descendant(&dest, path) && parent_dir(path) != dest);
            any_moving.then_some(DropAction::Move)
        }
    }
}

/// 拖放时按住的修饰键对默认动作的覆盖：按住 Command（非 Apple 平台为 Ctrl）强制复制，
/// 按住 Shift 强制移动；同时按住或都没按返回 `None`，沿用默认动作。
pub fn forced_drop_action(command: bool, shift: bool) -> Option<DropAction> {
    match (command, shift) {
        (true, false) => Some(DropAction::Copy),
        (false, true) => Some(DropAction::Move),
        _ => None,
    }
}

/// 拖出到其它程序时携带的路径：选中的条目一起拖，否则只拖当前条目。
pub fn drag_out_paths(entry_path: &str, selected_paths: &[String]) -> Vec<String> {
    entry_drag_paths(entry_path, selected_paths)
}

// ---- drop-actions.ts 的纯逻辑部分 ----

/// 拖到侧栏「常用位置」空白处或某一行上时，通知 Sidebar 把这些目录固定上去。
pub const PIN_PATHS_EVENT: &str = "sidebar-pin-paths";
/// 拖到侧栏常用位置行上时，通知 Sidebar 调整固定项顺序；detail.handled 表示已处理。
pub const REORDER_FAVORITE_EVENT: &str = "sidebar-reorder-favorite";
/// 拖到侧栏自定义分组上时，通知 Sidebar 把目录加入分组。
pub const GROUP_PATHS_EVENT: &str = "sidebar-group-paths";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinPathsDetail {
    pub paths: Vec<String>,
    pub target_token: Option<String>,
    pub after: bool,
}

/// 视图里的条目开始拖拽：选中的条目一起拖，否则只拖当前条目。
pub fn entry_drag_paths(entry_path: &str, selected_paths: &[String]) -> Vec<String> {
    if selected_paths.iter().any(|path| path == entry_path) {
        selected_paths.to_vec()
    } else {
        vec![entry_path.to_owned()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn rows() -> Vec<DropRowRect> {
        vec![
            DropRowRect {
                token: "a".to_owned(),
                top: 0.0,
                height: 20.0,
            },
            DropRowRect {
                token: "b".to_owned(),
                top: 20.0,
                height: 20.0,
            },
            DropRowRect {
                token: "c".to_owned(),
                top: 40.0,
                height: 20.0,
            },
        ]
    }

    #[test]
    fn normalize_drop_path_keeps_root() {
        assert_eq!(normalize_drop_path("/Users/a/"), "/Users/a");
        assert_eq!(normalize_drop_path("/"), "/");
    }

    #[test]
    fn is_self_or_descendant_prefix_boundary() {
        assert!(is_self_or_descendant("/Users/a", "/Users/a"));
        assert!(is_self_or_descendant("/Users/a/b", "/Users/a"));
        assert!(!is_self_or_descendant("/Users/ab", "/Users/a"));
        assert!(is_self_or_descendant("/Users/a", "/"));
    }

    #[test]
    fn parent_dir_computes_parent() {
        assert_eq!(parent_dir("/Users/a/file.txt"), "/Users/a");
        assert_eq!(parent_dir("/file.txt"), "/");
    }

    #[test]
    fn resolve_drop_external_copies_and_rejects_self() {
        let result = resolve_drop(&["/Users/a/file.txt"], "/Users/a/dest", None);
        assert_eq!(
            result,
            DropResult {
                action: DropAction::Copy,
                paths: strings(&["/Users/a/file.txt"]),
            }
        );
        let into_self = resolve_drop(&["/Users/a/folder"], "/Users/a/folder/sub", None);
        assert_eq!(into_self.action, DropAction::None);
        assert!(into_self.paths.is_empty());
        let onto_self = resolve_drop(&["/Users/a/folder"], "/Users/a/folder", None);
        assert_eq!(onto_self.action, DropAction::None);
        assert!(onto_self.paths.is_empty());
    }

    #[test]
    fn resolve_drop_internal_moves_and_skips_same_dir() {
        let moved = resolve_drop(&["/Users/a/file.txt"], "/Users/a/b", Some("/Users/a"));
        assert_eq!(
            moved,
            DropResult {
                action: DropAction::Move,
                paths: strings(&["/Users/a/file.txt"]),
            }
        );
        let same_dir = resolve_drop(&["/Users/a/file.txt"], "/Users/a", Some("/Users/a"));
        assert_eq!(same_dir.action, DropAction::None);
        assert!(same_dir.paths.is_empty());
        let mixed = resolve_drop(
            &["/Users/a/file.txt", "/Users/a/b/other.txt"],
            "/Users/a/b",
            Some("/Users/a"),
        );
        assert_eq!(
            mixed,
            DropResult {
                action: DropAction::Move,
                paths: strings(&["/Users/a/file.txt"]),
            }
        );
    }

    #[test]
    fn insertion_for_y_boundaries() {
        let rows = rows();
        let at = |y: f64| insertion_for_y(&rows, y);
        assert_eq!(
            at(-5.0),
            Some(DropInsertion {
                token: "a".to_owned(),
                after: false,
            })
        );
        assert_eq!(
            at(5.0),
            Some(DropInsertion {
                token: "a".to_owned(),
                after: false,
            })
        );
        assert_eq!(
            at(15.0),
            Some(DropInsertion {
                token: "b".to_owned(),
                after: false,
            })
        );
        assert_eq!(
            at(30.0),
            Some(DropInsertion {
                token: "c".to_owned(),
                after: false,
            })
        );
        assert_eq!(
            at(45.0),
            Some(DropInsertion {
                token: "c".to_owned(),
                after: false,
            })
        );
        assert_eq!(
            at(55.0),
            Some(DropInsertion {
                token: "c".to_owned(),
                after: true,
            })
        );
        assert_eq!(insertion_for_y(&[], 10.0), None);
    }

    #[test]
    fn drag_position_to_client_scales_windows_only() {
        let position = DragPoint { x: 120.0, y: 80.0 };
        assert_eq!(
            drag_position_to_client(position, "MacIntel", 2.0),
            DragPoint { x: 120.0, y: 80.0 }
        );
        assert_eq!(
            drag_position_to_client(position, "Linux x86_64", 2.0),
            DragPoint { x: 120.0, y: 80.0 }
        );
        assert_eq!(
            drag_position_to_client(position, "Win32", 2.0),
            DragPoint { x: 60.0, y: 40.0 }
        );
    }

    #[test]
    fn drop_result_to_action_maps_move_copy_and_none() {
        let moved = resolve_drop(&["/Users/a/file.txt"], "/Users/a/b", Some("/Users/a"));
        assert_eq!(
            drop_result_to_action(&moved, "/Users/a/b", Some("/Users/a")),
            Some(DropAction::Move)
        );
        let same_dir = DropResult {
            action: DropAction::Move,
            paths: strings(&["/Users/a/b/file.txt"]),
        };
        assert_eq!(
            drop_result_to_action(&same_dir, "/Users/a/b", Some("/Users/a")),
            None
        );
        let into_self = DropResult {
            action: DropAction::Move,
            paths: strings(&["/Users/a/folder"]),
        };
        assert_eq!(
            drop_result_to_action(&into_self, "/Users/a/folder/sub", Some("/Users/a")),
            None
        );
        let external = resolve_drop(&["/Users/a/file.txt"], "/Users/a/dest", None);
        assert_eq!(
            drop_result_to_action(&external, "/Users/a/dest", None),
            Some(DropAction::Copy)
        );
        let none = DropResult {
            action: DropAction::None,
            paths: Vec::new(),
        };
        assert_eq!(drop_result_to_action(&none, "/dest", Some("/src")), None);
    }

    #[test]
    fn drag_out_paths_uses_selection_when_entry_selected() {
        let selected = strings(&["/a", "/b"]);
        assert_eq!(drag_out_paths("/a", &selected), selected);
        assert_eq!(drag_out_paths("/c", &selected), strings(&["/c"]));
    }

    #[test]
    fn entry_drag_paths_uses_selection_when_entry_selected() {
        let selected = strings(&["/a", "/b"]);
        assert_eq!(entry_drag_paths("/a", &selected), selected);
        assert_eq!(entry_drag_paths("/c", &selected), strings(&["/c"]));
    }

    #[test]
    fn forced_drop_action_maps_modifiers() {
        assert_eq!(forced_drop_action(false, false), None);
        assert_eq!(forced_drop_action(true, true), None);
        assert_eq!(forced_drop_action(true, false), Some(DropAction::Copy));
        assert_eq!(forced_drop_action(false, true), Some(DropAction::Move));
    }
}

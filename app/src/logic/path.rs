//! 路径解析、面包屑与前进/后退历史（对应 TS 的 toolbar/path.ts 与 toolbar/navigation.ts）。
//!
//! 字符串切片说明：路径按 ASCII 的 `/` 定位切分，Rust 的字节下标与 TS 的 UTF-16 下标
//! 在切点处都落在字符边界，结果一致；代码未依赖字符串总长度。

pub const HOME_PATH: &str = "/@home";
pub const TRASH_PATH: &str = "__system_trash__";
/// 标签虚拟位置的路径前缀：\`/@tag/<标签 id>\`。
pub const TAG_PATH_PREFIX: &str = "/@tag/";

/// 标签虚拟位置的哨兵路径。
pub fn tag_path(tag_id: &str) -> String {
    format!("{TAG_PATH_PREFIX}{tag_id}")
}

/// 从哨兵路径取出标签 id；不是标签虚拟位置时返回 \`None\`。
pub fn tag_id_from_path(path: &str) -> Option<&str> {
    path.strip_prefix(TAG_PATH_PREFIX)
        .filter(|id| !id.is_empty() && !id.contains('/'))
}

pub fn is_tag_path(path: &str) -> bool {
    tag_id_from_path(path).is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    pub name: String,
    pub path: String,
}

fn crumb(name: &str, path: &str) -> Crumb {
    Crumb {
        name: name.to_string(),
        path: path.to_string(),
    }
}

/// 规范化路径：以 `/` 开头，去掉重复斜杠，非根时去掉末尾斜杠。
pub fn normalize_path(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "/".to_string();
    }
    let parts: Vec<&str> = trimmed.split('/').filter(|part| !part.is_empty()).collect();
    format!("/{}", parts.join("/"))
}

fn normalize_home(home_dir: Option<&str>) -> String {
    let Some(home_dir) = home_dir else {
        return String::new();
    };
    let trimmed = home_dir.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = normalize_path(trimmed);
    if normalized == "/" {
        String::new()
    } else {
        normalized
    }
}

/// 面向用户的路径：工作台与家目录下显示 `~` / `~/...`，其他路径原样。
pub fn display_path(path: &str, home_dir: Option<&str>) -> String {
    if path == HOME_PATH {
        return "~/".to_string();
    }
    if path == TRASH_PATH {
        return "~/.Trash".to_string();
    }
    let home = normalize_home(home_dir);
    if home.is_empty() {
        return path.to_string();
    }
    let normalized = normalize_path(path);
    if normalized == home {
        return "~".to_string();
    }
    if normalized.starts_with(&format!("{}/", home)) {
        return format!("~{}", &normalized[home.len()..]);
    }
    path.to_string()
}

/// 把输入里的 `~` / `~/...` 展开为绝对路径；空串返回空，其他原样。
pub fn expand_tilde(input: &str, home_dir: Option<&str>) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let home = normalize_home(home_dir);
    if trimmed == "~" || trimmed == "~/" {
        return if home.is_empty() {
            "~".to_string()
        } else {
            home
        };
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if home.is_empty() {
            return trimmed.to_string();
        }
        return normalize_path(&format!("{}/{}", home, rest));
    }
    trimmed.to_string()
}

/// 复制或交给系统用的真实路径：哨兵映射为真实目录，绝不返回 `/@home` 或废纸篓哨兵。
pub fn real_path(path: &str, home_dir: Option<&str>) -> String {
    let home = normalize_home(home_dir);
    if path == HOME_PATH {
        return if home.is_empty() {
            "~".to_string()
        } else {
            home
        };
    }
    if path == TRASH_PATH {
        return if home.is_empty() {
            "~/.Trash".to_string()
        } else {
            format!("{}/.Trash", home)
        };
    }
    if is_tag_path(path) {
        return if home.is_empty() {
            "~".to_string()
        } else {
            home
        };
    }
    path.to_string()
}

/// 把路径拆成可点击的面包屑；家目录下第一段为 `~`（回到工作台），其他情况第一段是根目录。
pub fn breadcrumb_segments(path: &str, home_dir: Option<&str>) -> Vec<Crumb> {
    if path == HOME_PATH {
        return vec![crumb("~", HOME_PATH)];
    }
    let home = normalize_home(home_dir);
    let normalized = normalize_path(path);
    if !home.is_empty() && (normalized == home || normalized.starts_with(&format!("{}/", home))) {
        let mut crumbs = vec![crumb("~", HOME_PATH)];
        if normalized == home {
            return crumbs;
        }
        let mut acc = home.clone();
        let rest = &normalized[home.len() + 1..];
        for part in rest.split('/') {
            acc.push('/');
            acc.push_str(part);
            crumbs.push(Crumb {
                name: part.to_string(),
                path: acc.clone(),
            });
        }
        return crumbs;
    }
    let mut crumbs = vec![crumb("/", "/")];
    if normalized == "/" {
        return crumbs;
    }
    let mut acc = String::new();
    for part in normalized[1..].split('/') {
        acc.push('/');
        acc.push_str(part);
        crumbs.push(Crumb {
            name: part.to_string(),
            path: acc.clone(),
        });
    }
    crumbs
}

/// 上一级目录；根目录返回根目录。
pub fn parent_path(path: &str) -> String {
    let normalized = normalize_path(path);
    if normalized == "/" {
        return "/".to_string();
    }
    match normalized.rfind('/') {
        Some(index) if index > 0 => normalized[..index].to_string(),
        _ => "/".to_string(),
    }
}

// ---- 导航历史 ----

/// 前进/后退历史：只存已成功打开的目录，后退后再导航会丢弃前进记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    pub entries: Vec<String>,
    pub index: i32,
}

pub const EMPTY_HISTORY: History = History {
    entries: Vec::new(),
    index: -1,
};

pub fn current_entry(history: &History) -> Option<&str> {
    if history.index < 0 {
        return None;
    }
    history
        .entries
        .get(history.index as usize)
        .map(|entry| entry.as_str())
}

/// 连续相同路径去重。TS 在重复时返回原对象；Rust 返回克隆，内容等价。
pub fn push_history(history: &History, path: &str) -> History {
    if current_entry(history) == Some(path) {
        return history.clone();
    }
    let end = if history.index < 0 {
        0
    } else {
        ((history.index + 1) as usize).min(history.entries.len())
    };
    let mut entries: Vec<String> = history.entries[..end].to_vec();
    entries.push(path.to_string());
    let index = entries.len() as i32 - 1;
    History { entries, index }
}

pub fn can_go_back(history: &History) -> bool {
    history.index > 0
}

pub fn can_go_forward(history: &History) -> bool {
    history.index >= 0 && (history.index as usize) < history.entries.len().saturating_sub(1)
}

/// TS 越界时返回原对象；Rust 返回克隆，内容等价。
pub fn go_back(history: &History) -> History {
    if can_go_back(history) {
        History {
            entries: history.entries.clone(),
            index: history.index - 1,
        }
    } else {
        history.clone()
    }
}

pub fn go_forward(history: &History) -> History {
    if can_go_forward(history) {
        History {
            entries: history.entries.clone(),
            index: history.index + 1,
        }
    } else {
        history.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_path_duplicate_and_trailing_slashes() {
        assert_eq!(normalize_path(""), "/");
        assert_eq!(normalize_path("/Users//me/"), "/Users/me");
        assert_eq!(normalize_path("  /tmp/  "), "/tmp");
        assert_eq!(normalize_path("/"), "/");
    }

    #[test]
    fn breadcrumb_segments_root_and_nested() {
        assert_eq!(breadcrumb_segments("/", None), vec![crumb("/", "/")]);
        assert_eq!(
            breadcrumb_segments("/Users/me/Documents/", None),
            vec![
                crumb("/", "/"),
                crumb("Users", "/Users"),
                crumb("me", "/Users/me"),
                crumb("Documents", "/Users/me/Documents"),
            ]
        );
    }

    #[test]
    fn parent_path_clamps_at_root() {
        assert_eq!(parent_path("/Users/me"), "/Users");
        assert_eq!(parent_path("/Users"), "/");
        assert_eq!(parent_path("/"), "/");
    }

    #[test]
    fn display_path_home_and_sentinels() {
        assert_eq!(display_path(HOME_PATH, Some("/Users/me")), "~/");
        assert_eq!(display_path(HOME_PATH, Some("")), "~/");
        assert_eq!(display_path("/Users/me", Some("/Users/me")), "~");
        assert_eq!(
            display_path("/Users/me/Desktop", Some("/Users/me")),
            "~/Desktop"
        );
        assert_eq!(display_path("/tmp", Some("/Users/me")), "/tmp");
        assert_eq!(
            display_path("/Users/me/Desktop", Some("")),
            "/Users/me/Desktop"
        );
    }

    #[test]
    fn expand_tilde_cases() {
        assert_eq!(expand_tilde("  ", Some("/Users/me")), "");
        assert_eq!(expand_tilde("~", Some("/Users/me")), "/Users/me");
        assert_eq!(
            expand_tilde("~/Desktop", Some("/Users/me")),
            "/Users/me/Desktop"
        );
        assert_eq!(expand_tilde("/tmp", Some("/Users/me")), "/tmp");
        assert_eq!(expand_tilde("~/Desktop", Some("")), "~/Desktop");
    }

    #[test]
    fn breadcrumb_segments_home_sentinel() {
        assert_eq!(
            breadcrumb_segments(HOME_PATH, Some("/Users/me")),
            vec![crumb("~", HOME_PATH)]
        );
        assert_eq!(
            breadcrumb_segments(HOME_PATH, None),
            vec![crumb("~", HOME_PATH)]
        );
        assert_eq!(
            breadcrumb_segments("/Users/me", Some("/Users/me")),
            vec![crumb("~", HOME_PATH)]
        );
        assert_eq!(
            breadcrumb_segments("/Users/me/Desktop", Some("/Users/me")),
            vec![crumb("~", HOME_PATH), crumb("Desktop", "/Users/me/Desktop")]
        );
        assert_eq!(
            breadcrumb_segments("/tmp", Some("/Users/me")),
            vec![crumb("/", "/"), crumb("tmp", "/tmp")]
        );
    }

    #[test]
    fn real_path_maps_sentinels_without_leaking() {
        assert_eq!(real_path(HOME_PATH, Some("/Users/me")), "/Users/me");
        assert_eq!(real_path(TRASH_PATH, Some("/Users/me")), "/Users/me/.Trash");
        assert_eq!(real_path("/tmp/x", Some("/Users/me")), "/tmp/x");
        assert_ne!(real_path(HOME_PATH, Some("")), HOME_PATH);
        assert_ne!(real_path(TRASH_PATH, Some("")), TRASH_PATH);
    }

    #[test]
    fn path_normalize_breadcrumb_parent() {
        assert_eq!(normalize_path("  /Users//me/ "), "/Users/me");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path(""), "/");
        assert_eq!(
            breadcrumb_segments("/Users/me/", None),
            vec![
                crumb("/", "/"),
                crumb("Users", "/Users"),
                crumb("me", "/Users/me"),
            ]
        );
        assert_eq!(parent_path("/Users/me"), "/Users");
        assert_eq!(parent_path("/Users"), "/");
        assert_eq!(parent_path("/"), "/");
    }

    // ---- 导航历史测试 ----

    #[test]
    fn push_history_dedupes_consecutive() {
        let h1 = push_history(&EMPTY_HISTORY, "/a");
        assert_eq!(push_history(&h1, "/a"), h1);
        assert_eq!(
            push_history(&h1, "/b"),
            History {
                entries: vec!["/a".to_string(), "/b".to_string()],
                index: 1,
            }
        );
    }

    #[test]
    fn go_back_forward_moves_index_without_deleting() {
        let mut h = push_history(&EMPTY_HISTORY, "/a");
        h = push_history(&h, "/b");
        h = push_history(&h, "/c");
        h = go_back(&h);
        assert_eq!(current_entry(&h), Some("/b"));
        assert!(can_go_back(&h));
        assert!(can_go_forward(&h));
        h = go_forward(&h);
        assert_eq!(current_entry(&h), Some("/c"));
        assert_eq!(go_forward(&h), h);
    }

    #[test]
    fn push_after_back_drops_forward_entries() {
        let mut h = push_history(&EMPTY_HISTORY, "/a");
        h = push_history(&h, "/b");
        h = go_back(&h);
        h = push_history(&h, "/c");
        assert_eq!(
            h,
            History {
                entries: vec!["/a".to_string(), "/c".to_string()],
                index: 1,
            }
        );
        assert!(!can_go_forward(&h));
    }

    #[test]
    fn empty_history_cannot_navigate() {
        assert!(!can_go_back(&EMPTY_HISTORY));
        assert!(!can_go_forward(&EMPTY_HISTORY));
        assert_eq!(go_back(&EMPTY_HISTORY), EMPTY_HISTORY);
        assert_eq!(current_entry(&EMPTY_HISTORY), None);
    }
}

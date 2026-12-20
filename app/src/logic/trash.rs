//! 废纸篓哨兵路径与展示逻辑（对应 `apps/src/features/trash/trash.ts`）。

/// 废纸篓哨兵路径，与 Rust 侧 SYSTEM_TRASH_PATH 保持一致。
pub const TRASH_PATH: &str = "__system_trash__";

pub fn is_trash_path(path: &str) -> bool {
    path == TRASH_PATH
}

/// 路径最后一段作为显示名；没有非空段时回退原路径。
pub fn entry_display_name(path: &str) -> String {
    path.split('/')
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
        .to_owned()
}

/// 确认文案里的对象：单个用引号包住名字，多个显示选中数量。
pub fn selection_subject<S, Q, Sel>(names: &[S], quote: Q, selected: Sel) -> String
where
    S: AsRef<str>,
    Q: Fn(&str) -> String,
    Sel: Fn(usize) -> String,
{
    if names.len() == 1 {
        quote(names[0].as_ref())
    } else {
        selected(names.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_trash_path_matches_sentinel_only() {
        assert!(is_trash_path(TRASH_PATH));
        assert!(!is_trash_path("/Users/me/.Trash"));
    }

    #[test]
    fn entry_display_name_takes_last_segment() {
        assert_eq!(entry_display_name("/Users/me/.Trash/a.txt"), "a.txt");
        assert_eq!(entry_display_name("plain"), "plain");
        assert_eq!(entry_display_name("/"), "/");
    }

    #[test]
    fn selection_subject_single_vs_multiple() {
        let quote = |name: &str| format!("“{name}”");
        let selected = |count: usize| format!("选中的 {count} 个项目");
        assert_eq!(selection_subject(&["a.txt"], quote, selected), "“a.txt”");
        assert_eq!(
            selection_subject(&["a.txt", "b.txt"], quote, selected),
            "选中的 2 个项目"
        );
    }
}

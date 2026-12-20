//! 默认打开路径解析（对应 TS 的 panes/tabs.ts）。

use super::path::normalize_path;

pub const DEFAULT_START_PATH: &str = "~/Downloads/";

/// 把设置里的 DefaultStartPath 展开成绝对路径：空值用 ~/Downloads/，~ 开头展开为 home。
pub fn expand_start_path(raw: Option<&str>, home: &str) -> String {
    let trimmed = raw.map(str::trim).unwrap_or("");
    let value = if trimmed.is_empty() {
        DEFAULT_START_PATH
    } else {
        trimmed
    };
    if let Some(rest) = value.strip_prefix('~') {
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            return normalize_path(home);
        }
        return normalize_path(&format!("{}/{}", home, rest));
    }
    normalize_path(value)
}

/// 展开后的目录存在就用它，否则（含检查失败）回退 home。
pub fn resolve_default_start_path<E>(
    raw: Option<&str>,
    home: &str,
    mut dir_exists: impl FnMut(&str) -> Result<bool, E>,
) -> String {
    let expanded = expand_start_path(raw, home);
    if let Ok(true) = dir_exists(&expanded) {
        return expanded;
    }
    normalize_path(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_start_path_defaults_and_tilde() {
        assert_eq!(DEFAULT_START_PATH, "~/Downloads/");
        assert_eq!(expand_start_path(None, "/Users/me"), "/Users/me/Downloads");
        assert_eq!(
            expand_start_path(Some("   "), "/Users/me"),
            "/Users/me/Downloads"
        );
        assert_eq!(
            expand_start_path(Some("~/Downloads/"), "/Users/me"),
            "/Users/me/Downloads"
        );
        assert_eq!(
            expand_start_path(Some("~/Documents"), "/Users/me"),
            "/Users/me/Documents"
        );
        assert_eq!(
            expand_start_path(Some("~Documents"), "/Users/me"),
            "/Users/me/Documents"
        );
        assert_eq!(expand_start_path(Some("~"), "/Users/me"), "/Users/me");
        assert_eq!(
            expand_start_path(Some("/Volumes/Data/"), "/Users/me"),
            "/Volumes/Data"
        );
    }

    #[test]
    fn resolve_default_start_path_falls_back_to_home() {
        let exists = |target: &str| Ok::<bool, ()>(target == "/Users/me/Documents");
        assert_eq!(
            resolve_default_start_path(Some("/Users/me/Documents"), "/Users/me", exists),
            "/Users/me/Documents"
        );
        assert_eq!(
            resolve_default_start_path(Some("/Users/me/Missing"), "/Users/me", exists),
            "/Users/me"
        );
        assert_eq!(
            resolve_default_start_path(Some(""), "/Users/me", |_| Err(())),
            "/Users/me"
        );
        assert_eq!(
            resolve_default_start_path(None, "/Users/me", |target| Ok::<bool, ()>(
                target == "/Users/me/Downloads"
            )),
            "/Users/me/Downloads"
        );
    }
}

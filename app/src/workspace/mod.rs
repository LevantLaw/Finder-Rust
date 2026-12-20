//! S7 工作区页面：主页（工作台）与后续的投送、网络、工具页。
//!
//! 主页沿用旧前端的做法，是窗格里的特殊路径 `HOME_PATH`（`/@home`）：
//! `views.rs` 在该路径下不画文件列表而画主页（`home_ui::render`）。
//! 投送、网络、工具页在 S7b/S7c 挂到这里，用 `WorkspacePage` 枚举区分。

pub mod delivery_ui;
pub mod home_ui;
pub mod network_ui;
pub mod tools_ui;

/// 工作区页面枚举（S7b/S7c 的挂载点；S7a 只有主页）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspacePage {
    Delivery,
    Network,
    Tools,
}

/// 打开外部链接的协议白名单：只允许 http/https。
pub fn is_allowed_url(url: &str) -> bool {
    let value = url.trim();
    value.starts_with("http://") || value.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_url_allowlist_only_allows_http_and_https() {
        assert!(is_allowed_url("http://example.com"));
        assert!(is_allowed_url("https://github.com/example/repo"));
        assert!(is_allowed_url("  https://example.com/x  "));
        assert!(!is_allowed_url("file:///etc/passwd"));
        assert!(!is_allowed_url("file:"));
        assert!(!is_allowed_url(""));
        assert!(!is_allowed_url("javascript:alert(1)"));
    }
}

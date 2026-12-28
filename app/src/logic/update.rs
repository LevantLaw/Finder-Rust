//! 版本更新检查的纯逻辑：解析 GitHub releases 响应、比较版本号、挑下载地址。
//!
//! 只依赖标准库与 `serde_json`（`app` 已有依赖），不发起网络请求；
//! 拉取与下载在 `app/src/ui/settings.rs` 的后台线程里用 `/usr/bin/curl` 完成。

use serde_json::Value;

/// GitHub `releases/latest` 里我们用到的字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// 展示用版本号，去掉前导 `v`（例如 `2.3.0`）。
    pub version: String,
    /// 页面地址，供「查看发布页」用。
    pub url: String,
    /// 发布说明（可能为空）。
    pub notes: String,
    /// 首个安装包（.dmg）的下载地址；没有则为 `None`。
    pub asset_url: Option<String>,
}

impl ReleaseInfo {
    /// 解析 GitHub releases API 的 `latest` 响应体。
    pub fn parse(json: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(json).ok()?;
        let tag = value.get("tag_name")?.as_str()?.trim();
        let version = tag.trim_start_matches(['v', 'V']).to_string();
        if version.is_empty() {
            return None;
        }
        let url = value
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let notes = value
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let asset_url = value
            .get("assets")
            .and_then(Value::as_array)
            .and_then(|assets| {
                assets.iter().find_map(|asset| {
                    let name = asset.get("name").and_then(Value::as_str).unwrap_or("");
                    let href = asset.get("browser_download_url").and_then(Value::as_str)?;
                    name.ends_with(".dmg").then(|| href.to_string())
                })
            });
        Some(Self {
            version,
            url,
            notes,
            asset_url,
        })
    }
}

/// 把 `2.3.0` 这类版本号解析成可比较的三段数字；带后缀（`-beta`）时忽略后缀。
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// `latest` 是否比 `current` 更新。任一无法解析时按「不更新」处理，避免误报。
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(current), Some(latest)) => latest > current,
        _ => false,
    }
}

/// 下载进度：已下载字节数、总大小（未知为 `None`）与预计剩余秒数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub eta_secs: Option<u64>,
}

/// 已下载比例（0–100 的整数）；总大小未知时返回 `None`。
pub fn download_percent(downloaded: u64, total: Option<u64>) -> Option<u32> {
    let total = total.filter(|total| *total > 0)?;
    let percent = (downloaded.min(total) as f64 * 100.0 / total as f64).floor() as u32;
    Some(percent.min(100))
}

/// 按平均速度估算剩余秒数；总大小或速度未知（过小）时返回 `None`。
pub fn estimate_eta(downloaded: u64, total: Option<u64>, bytes_per_sec: f64) -> Option<u64> {
    let total = total?;
    if bytes_per_sec <= 0.0 || !bytes_per_sec.is_finite() {
        return None;
    }
    let remaining = total.saturating_sub(downloaded) as f64;
    Some((remaining / bytes_per_sec).ceil() as u64)
}

/// 自动检查更新的最短间隔：距上次检查超过 24 小时才再查一次。
pub const AUTO_CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

/// 编进应用的更新日志（仓库根目录的 `CHANGELOG.md`），供离线查看当前版本的更新内容。
pub const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// 按「启动时检测 + 距上次检测超过 24 小时再检测一次」判断现在是否需要自动检查。
///
/// `last_checked` 是上次检查的 Unix 时间戳（秒），从未检查过传 `None`。
pub fn auto_check_due(last_checked: Option<i64>, now: i64) -> bool {
    match last_checked {
        None => true,
        Some(last) => now.saturating_sub(last) >= AUTO_CHECK_INTERVAL_SECS,
    }
}

/// 从 Keep a Changelog 格式的文本里取出指定版本的条目（`## [2.2.0] - 2026-12-22` 到下一个 `## ` 之前）。
///
/// 找不到或条目为空时返回 `None`；`Unreleased` 不算已发布版本，不会被匹配到。
pub fn changelog_for_version(changelog: &str, version: &str) -> Option<String> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    if version.is_empty() {
        return None;
    }
    let heading_prefix = format!("## [{version}]");
    let mut lines = changelog.lines();
    let mut found = false;
    let mut body: Vec<&str> = Vec::new();
    for line in lines.by_ref() {
        if line.starts_with("## ") {
            if found {
                break;
            }
            if line.starts_with(&heading_prefix) {
                found = true;
            }
            continue;
        }
        if found {
            body.push(line);
        }
    }
    if !found {
        return None;
    }
    let text = body.join("\n");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// 把简单的 Markdown 列表文本转成适合纯文本控件展示的样子：
/// 去掉 `###` 标题前缀与加粗标记，`- ` 列表项换成 `• `。
pub fn plain_notes(markdown: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in markdown.lines() {
        let trimmed = line.trim();
        let cleaned = if let Some(rest) = trimmed.strip_prefix("### ") {
            rest.trim().to_string()
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            rest.trim().to_string()
        } else if let Some(rest) = trimmed.strip_prefix("- ") {
            format!("• {}", rest.trim())
        } else if let Some(rest) = trimmed.strip_prefix("* ") {
            format!("• {}", rest.trim())
        } else {
            trimmed.to_string()
        };
        out.push(cleaned.replace("**", ""));
    }
    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    while out.first().is_some_and(|line| line.is_empty()) {
        out.remove(0);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "tag_name": "v2.3.1",
        "html_url": "https://github.com/example/repo/releases/tag/v2.3.1",
        "body": "修复若干问题",
        "assets": [
            {"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"},
            {"name": "Finder-Rust_2.3.1_aarch64.dmg", "browser_download_url": "https://example.com/app.dmg"}
        ]
    }"#;

    #[test]
    fn download_progress_percent_and_eta() {
        assert_eq!(download_percent(0, Some(100)), Some(0));
        assert_eq!(download_percent(50, Some(100)), Some(50));
        assert_eq!(download_percent(120, Some(100)), Some(100));
        assert_eq!(download_percent(50, None), None);
        assert_eq!(download_percent(50, Some(0)), None);
        assert_eq!(estimate_eta(0, Some(1000), 100.0), Some(10));
        assert_eq!(estimate_eta(500, Some(1000), 300.0), Some(2));
        assert_eq!(estimate_eta(1000, Some(1000), 100.0), Some(0));
        assert_eq!(estimate_eta(0, None, 100.0), None);
        assert_eq!(estimate_eta(0, Some(1000), 0.0), None);
    }

    #[test]
    fn parses_release_with_dmg_asset() {
        let release = ReleaseInfo::parse(SAMPLE).expect("parses");
        assert_eq!(release.version, "2.3.1");
        assert_eq!(
            release.asset_url.as_deref(),
            Some("https://example.com/app.dmg")
        );
        assert_eq!(release.notes, "修复若干问题");
    }

    #[test]
    fn missing_tag_is_rejected() {
        assert!(ReleaseInfo::parse("{}").is_none());
        assert!(ReleaseInfo::parse("not json").is_none());
        assert!(ReleaseInfo::parse(r#"{"tag_name":"v"}"#).is_none());
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("2.2.0", "2.3.0"));
        assert!(is_newer("2.2.0", "2.2.1"));
        assert!(!is_newer("2.2.0", "2.2.0"));
        assert!(!is_newer("2.2.0", "2.1.9"));
        assert!(is_newer("2.2.0", "v2.10.0"));
        assert!(!is_newer("2.2.0", "garbage"));
    }

    #[test]
    fn parses_versions_with_suffix() {
        assert_eq!(parse_version("v2.3.0-beta.1"), Some((2, 3, 0)));
        assert_eq!(parse_version("3"), Some((3, 0, 0)));
    }

    #[test]
    fn auto_check_due_after_interval_or_when_never_checked() {
        assert!(auto_check_due(None, 0));
        assert!(auto_check_due(Some(1000), 1000 + AUTO_CHECK_INTERVAL_SECS));
        assert!(!auto_check_due(
            Some(1000),
            1000 + AUTO_CHECK_INTERVAL_SECS - 1
        ));
        // 时钟回拨时也不会一直判定为到期。
        assert!(!auto_check_due(Some(2000), 1000));
    }

    #[test]
    fn changelog_for_version_extracts_section() {
        let sample = "# Changelog\n\n## [Unreleased]\n\n### Added\n\n- 未发布\n\n## [2.2.0] - 2026-12-22\n\n### Fixed\n\n- 修了一处\n\n## [2.1.0] - 2026-12-01\n\n- 旧版本\n";
        let notes = changelog_for_version(sample, "2.2.0").expect("finds 2.2.0");
        assert!(notes.contains("修了一处"));
        assert!(!notes.contains("未发布"));
        assert!(!notes.contains("旧版本"));
        assert!(changelog_for_version(sample, "v2.2.0").is_some());
        assert!(changelog_for_version(sample, "unreleased").is_none());
        assert!(changelog_for_version(sample, "9.9.9").is_none());
        assert!(changelog_for_version(sample, "").is_none());
        // 仓库里真实的更新日志必须能取到当前版本。
        assert!(changelog_for_version(CHANGELOG, env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn plain_notes_strips_markdown_markers() {
        let text = plain_notes("### Fixed\n\n- 修了 **一** 处\n* 另一条\n");
        assert_eq!(text, "Fixed\n\n• 修了 一 处\n• 另一条");
    }
}

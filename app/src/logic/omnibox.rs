//! omnibox 建议：最近目录、固定目录、命令与搜索入口（对应 TS 的 toolbar/omnibox.ts）。
//!
//! 子串匹配沿用 TS 的 `toLowerCase().includes()`；Rust `to_lowercase` 与 JS 的
//! 大小写映射在极少数特殊字符（如土耳其语 İ）上可能有差异，但常见路径与命令一致。

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    Pin,
    Recent,
    Command,
    Search,
}

impl SuggestionKind {
    fn key(self) -> &'static str {
        match self {
            SuggestionKind::Pin => "pin",
            SuggestionKind::Recent => "recent",
            SuggestionKind::Command => "command",
            SuggestionKind::Search => "search",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    pub label: String,
    pub detail: Option<String>,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmniboxCommand {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OmniboxSources {
    pub recent: Vec<String>,
    pub pins: Vec<String>,
    pub commands: Vec<OmniboxCommand>,
}

/// 把访问过的目录放到最近列表最前面，去重并截断。
///
/// TS 的 `max` 有默认值 20；Rust 无默认参数，调用方显式传入上限。
pub fn add_recent(recent: &[String], path: &str, max: usize) -> Vec<String> {
    let mut out = Vec::with_capacity(recent.len() + 1);
    out.push(path.to_string());
    for item in recent {
        if item != path {
            out.push(item.clone());
        }
    }
    out.truncate(max);
    out
}

pub fn build_suggestions(input: &str, sources: &OmniboxSources) -> Vec<Suggestion> {
    let query = input.trim();
    let lower = query.to_lowercase();
    let matches = |text: &str| lower.is_empty() || text.to_lowercase().contains(&lower);

    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Suggestion> = Vec::new();
    let mut push = |suggestion: Suggestion| {
        let key = format!("{}:{}", suggestion.kind.key(), suggestion.value);
        if seen.insert(key) {
            out.push(suggestion);
        }
    };

    for path in &sources.pins {
        if matches(path) {
            push(Suggestion {
                kind: SuggestionKind::Pin,
                label: path.clone(),
                detail: None,
                value: path.clone(),
            });
        }
    }
    for path in &sources.recent {
        if matches(path) {
            push(Suggestion {
                kind: SuggestionKind::Recent,
                label: path.clone(),
                detail: None,
                value: path.clone(),
            });
        }
    }
    for command in &sources.commands {
        if matches(&command.label) {
            push(Suggestion {
                kind: SuggestionKind::Command,
                label: command.label.clone(),
                detail: None,
                value: command.value.clone(),
            });
        }
    }
    if !query.is_empty() {
        push(Suggestion {
            kind: SuggestionKind::Search,
            label: query.to_string(),
            detail: Some(String::new()),
            value: query.to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources() -> OmniboxSources {
        OmniboxSources {
            recent: vec![
                "/Users/me/Downloads".to_string(),
                "/Users/me/Documents".to_string(),
            ],
            pins: vec!["/Users/me/Work".to_string()],
            commands: vec![OmniboxCommand {
                label: "打开设置".to_string(),
                value: "command:settings".to_string(),
            }],
        }
    }

    #[test]
    fn add_recent_dedupes_and_truncates() {
        assert_eq!(
            add_recent(&["/a".to_string(), "/b".to_string()], "/b", 20),
            vec!["/b".to_string(), "/a".to_string()]
        );
        assert_eq!(
            add_recent(
                &["/a".to_string(), "/b".to_string(), "/c".to_string()],
                "/d",
                2
            ),
            vec!["/d".to_string(), "/a".to_string()]
        );
    }

    #[test]
    fn build_suggestions_orders_pins_recent_commands() {
        let all = build_suggestions("", &sources());
        let kinds: Vec<SuggestionKind> = all.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                SuggestionKind::Pin,
                SuggestionKind::Recent,
                SuggestionKind::Recent,
                SuggestionKind::Command,
            ]
        );
    }

    #[test]
    fn build_suggestions_filters_substring_and_appends_search() {
        let result = build_suggestions("doc", &sources());
        let keys: Vec<String> = result
            .iter()
            .map(|s| format!("{}:{}", s.kind.key(), s.value))
            .collect();
        assert_eq!(keys, vec!["recent:/Users/me/Documents", "search:doc"]);
    }
}

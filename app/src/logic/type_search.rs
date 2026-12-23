//! 窗格内的英文快速检索（type-to-search）：短时间窗口内累积字母，按前缀匹配条目名。

use std::time::Duration;

/// 两次按键间隔超过这个时长就重新开始累积。
pub const TYPE_SEARCH_WINDOW: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Default)]
pub struct TypeSearch {
    query: String,
    last_at: Option<Duration>,
}

impl TypeSearch {
    /// 记录一次按键时刻；超窗或空串时从头累积。返回新的查询串。
    pub fn push(&mut self, text: &str, now: Duration) -> &str {
        let stale = self
            .last_at
            .is_none_or(|last| now.saturating_sub(last) > TYPE_SEARCH_WINDOW);
        if stale {
            self.query.clear();
        }
        for ch in text.chars() {
            if ch.is_ascii_alphabetic() {
                self.query.push(ch.to_ascii_lowercase());
            }
        }
        self.last_at = Some(now);
        &self.query
    }

    /// 超出时间窗口后清空；用于没有新按键的帧。
    pub fn expire(&mut self, now: Duration) {
        if self
            .last_at
            .is_some_and(|last| now.saturating_sub(last) > TYPE_SEARCH_WINDOW)
        {
            self.query.clear();
            self.last_at = None;
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.last_at = None;
    }
}

/// 忽略前导点后的文件名前缀匹配（大小写不敏感）。空查询不匹配。
pub fn matches(name: &str, query: &str) -> bool {
    if query.is_empty() {
        return false;
    }
    let trimmed = name.trim_start_matches('.');
    trimmed
        .get(..query.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(query))
}

/// 从 `start` 开始循环查找第一个匹配的下标；`names` 按显示顺序给出。
pub fn find_match(names: &[String], query: &str, start: usize) -> Option<usize> {
    if query.is_empty() || names.is_empty() {
        return None;
    }
    let begin = start % names.len();
    (0..names.len())
        .map(|offset| (begin + offset) % names.len())
        .find(|&index| matches(&names[index], query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn query_accumulates_within_window_and_resets_after() {
        let mut search = TypeSearch::default();
        assert_eq!(search.push("g", at(0)), "g");
        assert_eq!(search.push("i", at(300)), "gi");
        assert_eq!(search.push("t", at(900)), "git");
        // 超过窗口后重新开始。
        assert_eq!(search.push("d", at(1800)), "d");
        search.expire(at(2700));
        assert_eq!(search.query(), "");
        // 非英文字母不进入查询。
        assert_eq!(search.push("文", at(3000)), "");
        assert_eq!(search.push("a1 ", at(3100)), "a");
    }

    #[test]
    fn matches_ignores_leading_dots_and_is_case_insensitive() {
        assert!(matches(".gitignore", "git"));
        assert!(matches(".github", "git"));
        assert!(matches("GitHub.md", "git"));
        assert!(!matches("agenda.txt", "git"));
        assert!(!matches(".gitignore", ""));
        assert!(!matches("文.txt", "w"));
    }

    #[test]
    fn find_match_wraps_from_current_position() {
        let names = vec![
            "alpha".to_string(),
            "beta".to_string(),
            "gamma".to_string(),
            "golf".to_string(),
        ];
        assert_eq!(find_match(&names, "g", 0), Some(2));
        assert_eq!(find_match(&names, "g", 3), Some(3));
        assert_eq!(find_match(&names, "g", 4), Some(2));
        assert_eq!(find_match(&names, "z", 0), None);
    }
}

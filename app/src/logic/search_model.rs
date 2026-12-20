//! 搜索浮层的纯逻辑：范围、查询规范化、结果分组与高亮区间，只依赖标准库。
//!
//! 对齐 `SearchOverlay.tsx` 的交互语义（当前目录/全局范围、额外搜索位置去重、
//! 键盘活动项钳制）与 `src/search/query.rs` 的查询语法（`ext:` / `path:` / 引号短语）。

/// 搜索范围。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope {
    Current,
    Global,
}

impl SearchScope {
    /// 当前范围传给后端的根目录；全局范围为 `None`（由后端遍历已索引位置）。
    pub fn root(self, current_path: &str) -> Option<&str> {
        match self {
            SearchScope::Current => Some(current_path),
            SearchScope::Global => None,
        }
    }
}

/// 搜索选项，对应 `SearchOptions`（默认全部开启）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    pub hide_system_files: bool,
    pub hide_dot_files: bool,
    pub hide_dot_folders: bool,
    pub use_pinyin: bool,
    pub search_content: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            hide_system_files: true,
            hide_dot_files: true,
            hide_dot_folders: true,
            use_pinyin: true,
            search_content: true,
        }
    }
}

/// 搜索命中。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub path: String,
    pub name: String,
    pub snippet: Option<String>,
}

/// 解析后的查询：名称词、路径词、扩展名过滤（均为大写折叠）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub name_terms: Vec<String>,
    pub path_terms: Vec<String>,
    pub extensions: Vec<String>,
}

impl SearchQuery {
    /// 解析输入：支持 `ext:pdf,txt`、`path:foo`、引号短语与反斜杠转义；
    /// 未闭合的引号在用户输入过程中同样有效。
    pub fn parse(input: &str) -> Self {
        let mut names = Vec::new();
        let mut paths = Vec::new();
        let mut extensions = Vec::new();
        for token in tokenize(input) {
            let lower_prefix = token.get(..4).unwrap_or("").to_ascii_lowercase();
            if lower_prefix == "ext:" {
                for ext in token[4..].split(',') {
                    let ext = ext.trim().trim_start_matches('.');
                    if !ext.is_empty() {
                        push_unique(&mut extensions, fold(ext));
                    }
                }
            } else if token
                .get(..5)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("path:"))
            {
                if token.len() > 5 {
                    push_unique(&mut paths, fold(&token[5..]));
                }
            } else if !token.is_empty() {
                push_unique(&mut names, fold(&token));
            }
        }
        Self {
            name_terms: names,
            path_terms: paths,
            extensions,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.name_terms.is_empty() && self.path_terms.is_empty() && self.extensions.is_empty()
    }
}

/// 查询输入规范化：去除首尾空白（`SearchOverlay` 发送前调用 `trim`）。
pub fn normalize_query(input: &str) -> String {
    input.trim().to_string()
}

/// 规范化后是否为空查询。
pub fn is_blank_query(input: &str) -> bool {
    normalize_query(input).is_empty()
}

/// 词法切分：空白分隔，双引号内保留空白，`\"` 与 `\\` 转义。
pub fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('"') | Some('\\')) {
            current.push(chars.next().unwrap());
        } else if c == '"' {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// 搜索键折叠：转大写（不依赖平台规范化库）。
pub fn fold(value: &str) -> String {
    value.to_uppercase()
}

fn push_unique(list: &mut Vec<String>, value: String) {
    if !value.is_empty() && !list.contains(&value) {
        list.push(value);
    }
}

/// 全局范围索引目录：当前目录在前，随后是自定义目录；过滤空值与重复项。
pub fn global_index_folders(current_path: &str, custom_folders: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for value in std::iter::once(current_path).chain(custom_folders.iter().map(String::as_str)) {
        if !value.is_empty() && !out.iter().any(|existing| existing == value) {
            out.push(value.to_string());
        }
    }
    out
}

/// 解析设置 `global_search_custom_folders`：按行分割、去空白、丢弃空行。
pub fn parse_custom_folders(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// 高亮区间，按字符（Unicode 标量）下标计，`[start, end)`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub start: usize,
    pub end: usize,
}

/// 在文本中查找各词的全部出现位置（忽略大小写），合并重叠或相邻区间。
pub fn highlight_ranges(text: &str, terms: &[String]) -> Vec<Highlight> {
    let hay: Vec<char> = text.chars().map(lower_char).collect();
    let mut ranges = Vec::new();
    for term in terms {
        let needle: Vec<char> = term.trim().chars().map(lower_char).collect();
        if needle.is_empty() || needle.len() > hay.len() {
            continue;
        }
        let mut i = 0;
        while i + needle.len() <= hay.len() {
            if hay[i..i + needle.len()] == needle[..] {
                ranges.push(Highlight {
                    start: i,
                    end: i + needle.len(),
                });
                i += needle.len();
            } else {
                i += 1;
            }
        }
    }
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Highlight> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            if range.start <= last.end {
                last.end = last.end.max(range.end);
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

fn lower_char(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

/// 父目录路径；无分隔符时返回空串，根目录返回 `/`。
pub fn parent_directory(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(index) => &path[..index],
        None => "",
    }
}

fn directory_label(directory: &str) -> &str {
    if directory.is_empty() || directory == "/" {
        return directory;
    }
    match directory.rfind('/') {
        Some(index) => &directory[index + 1..],
        None => directory,
    }
}

/// 按父目录分组的结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultGroup {
    pub directory: String,
    pub label: String,
    pub hits: Vec<SearchHit>,
}

/// 把命中按父目录分组，保持分组与组内命中的首次出现顺序。
pub fn group_hits_by_directory(hits: &[SearchHit]) -> Vec<ResultGroup> {
    let mut groups: Vec<ResultGroup> = Vec::new();
    for hit in hits {
        let directory = parent_directory(&hit.path).to_string();
        if let Some(group) = groups.iter_mut().find(|group| group.directory == directory) {
            group.hits.push(hit.clone());
        } else {
            groups.push(ResultGroup {
                label: directory_label(&directory).to_string(),
                directory,
                hits: vec![hit.clone()],
            });
        }
    }
    groups
}

/// 内容片段前后保留的上下文字符数。
pub const SNIPPET_CONTEXT_CHARS: usize = 32;

/// 生成内容片段：取最早出现词的位置，向两侧扩展到词边界，保留 32 字符上下文，
/// 匹配部分用 `[ ]` 包裹，截断处加 `…`（对齐后端 `make_snippet`）。
pub fn make_snippet(content: &str, terms: &[String]) -> Option<String> {
    if content.is_empty() || terms.is_empty() {
        return None;
    }
    let chars: Vec<char> = content.chars().collect();
    let hay: Vec<char> = chars.iter().map(|ch| lower_char(*ch)).collect();
    let mut best: Option<(usize, usize)> = None;
    for term in terms {
        let needle: Vec<char> = term.chars().map(lower_char).collect();
        if needle.is_empty() || needle.len() > hay.len() {
            continue;
        }
        if let Some(position) = find_chars(&hay, &needle) {
            if best.is_none_or(|(current, _)| position < current) {
                best = Some((position, needle.len()));
            }
        }
    }
    let (position, length) = best?;
    let mut left = position;
    let mut right = position + length;
    while left > 0 && is_word_char(chars[left - 1]) {
        left -= 1;
    }
    while right < chars.len() && is_word_char(chars[right]) {
        right += 1;
    }
    let mut out = String::new();
    if left > SNIPPET_CONTEXT_CHARS {
        out.push('…');
    }
    let start = left.saturating_sub(SNIPPET_CONTEXT_CHARS);
    out.extend(&chars[start..left]);
    out.push('[');
    out.extend(&chars[left..right]);
    out.push(']');
    let end = (right + SNIPPET_CONTEXT_CHARS).min(chars.len());
    out.extend(&chars[right..end]);
    if chars.len() - right > SNIPPET_CONTEXT_CHARS {
        out.push('…');
    }
    Some(out)
}

fn find_chars(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == needle[..])
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// 把活动下标钳制到结果范围内；空结果返回 0。
pub fn clamp_active(current: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        current.min(len - 1)
    }
}

/// 按方向键移动活动下标（下移 `+1`，上移 `-1`），越界时停在两端。
pub fn move_active(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let last = (len - 1) as isize;
    let next = (current as isize + delta).clamp(0, last);
    next as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_root_follows_current_or_global() {
        assert_eq!(SearchScope::Current.root("/Users/me"), Some("/Users/me"));
        assert_eq!(SearchScope::Global.root("/Users/me"), None);
    }

    #[test]
    fn parses_ext_path_and_quoted_phrases() {
        let query = SearchQuery::parse(r#"report "my file" ext:.PDF,md path:Users/me"#);
        assert_eq!(query.name_terms, vec!["REPORT", "MY FILE"]);
        assert_eq!(query.path_terms, vec!["USERS/ME"]);
        assert_eq!(query.extensions, vec!["PDF", "MD"]);
        assert!(!query.is_empty());
    }

    #[test]
    fn unfinished_quote_and_escapes_are_valid() {
        let query = SearchQuery::parse("\"unfinished phrase");
        assert_eq!(query.name_terms, vec!["UNFINISHED PHRASE"]);
        let escaped = SearchQuery::parse(r#""say \"hi\"" "#);
        assert_eq!(escaped.name_terms, vec!["SAY \"HI\""]);
        assert!(SearchQuery::parse("   ").is_empty());
        assert_eq!(SearchQuery::parse("ext:").extensions, Vec::<String>::new());
        assert_eq!(SearchQuery::parse("path:").path_terms, Vec::<String>::new());
    }

    #[test]
    fn normalize_query_trims_and_fold_handles_unicode() {
        assert_eq!(normalize_query("  report  "), "report");
        assert!(is_blank_query(" \t\n"));
        assert_eq!(fold("straße"), "STRASSE");
        assert_eq!(fold("café"), "CAFÉ");
    }

    #[test]
    fn custom_folders_and_global_index_dedupe() {
        let folders = parse_custom_folders(" /a \n\n/b\n/a\n");
        assert_eq!(folders, vec!["/a", "/b", "/a"]);
        let index = global_index_folders("/current", &folders);
        assert_eq!(index, vec!["/current", "/a", "/b"]);
        assert!(global_index_folders("", &[]).is_empty());
    }

    #[test]
    fn highlight_ranges_are_case_insensitive_unicode_and_merged() {
        let ranges = highlight_ranges("Café CAFÉ", &["café".into()]);
        assert_eq!(
            ranges,
            vec![
                Highlight { start: 0, end: 4 },
                Highlight { start: 5, end: 9 }
            ]
        );
        let ranges = highlight_ranges("中文abc", &["ABC".into()]);
        assert_eq!(ranges, vec![Highlight { start: 2, end: 5 }]);
        let ranges = highlight_ranges("abc", &["ab".into(), "bc".into()]);
        assert_eq!(ranges, vec![Highlight { start: 0, end: 3 }]);
        assert!(highlight_ranges("", &["x".into()]).is_empty());
        assert!(highlight_ranges("abc", &["".into()]).is_empty());
        assert!(highlight_ranges("abc", &["abcd".into()]).is_empty());
    }

    #[test]
    fn groups_hits_by_parent_directory_in_first_seen_order() {
        let hit = |path: &str| SearchHit {
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or(path).into(),
            snippet: None,
        };
        let hits = vec![
            hit("/a/x.txt"),
            hit("/b/y.txt"),
            hit("/a/z.txt"),
            hit("top.txt"),
            hit("/root.txt"),
        ];
        let groups = group_hits_by_directory(&hits);
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].directory, "/a");
        assert_eq!(groups[0].label, "a");
        assert_eq!(groups[0].hits.len(), 2);
        assert_eq!(groups[1].directory, "/b");
        assert_eq!(groups[2].directory, "");
        assert_eq!(groups[2].label, "");
        assert_eq!(groups[3].directory, "/");
        assert_eq!(parent_directory("/a/b/c"), "/a/b");
    }

    #[test]
    fn snippet_marks_match_and_truncates_context() {
        let snippet = make_snippet("hello world report.pdf end", &["REPORT".into()]).unwrap();
        assert_eq!(snippet, "hello world [report].pdf end");
        let long = format!("{}needle{}", "a ".repeat(40), " b".repeat(40));
        let snippet = make_snippet(&long, &["NEEDLE".into()]).unwrap();
        assert!(snippet.starts_with('…'));
        assert!(snippet.ends_with('…'));
        assert!(snippet.contains("[needle]"));
        assert!(make_snippet("", &["x".into()]).is_none());
        assert!(make_snippet("abc", &[]).is_none());
        assert!(make_snippet("abc", &["zzz".into()]).is_none());
    }

    #[test]
    fn active_index_clamps_and_moves_within_bounds() {
        assert_eq!(clamp_active(5, 3), 2);
        assert_eq!(clamp_active(1, 0), 0);
        assert_eq!(move_active(0, 3, 1), 1);
        assert_eq!(move_active(2, 3, 1), 2);
        assert_eq!(move_active(0, 3, -1), 0);
        assert_eq!(move_active(1, 3, 1), 2);
        assert_eq!(move_active(0, 0, 1), 0);
    }
}

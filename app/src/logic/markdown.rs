//! Markdown 到富文本片段的纯逻辑解析，只依赖标准库。
//!
//! 语义对齐 `src/preview/lib.rs` 的 `render_markdown`（标题、段落、列表、引用、
//! 分隔线、围栏代码块、行内代码/粗体/斜体/安全链接），但输出结构化片段，
//! 由 CPUI 渲染层决定颜色与排版，不生成 HTML。

/// 行内片段。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Bold(Vec<Span>),
    Italic(Vec<Span>),
    Code(String),
    Link { label: Vec<Span>, url: String },
}

/// 列表项；`depth` 由缩进推导，0 为顶层。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub depth: usize,
    pub content: Vec<Span>,
}

/// 块级片段。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        content: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    Code {
        language: Option<String>,
        code: String,
    },
    List {
        ordered: bool,
        start: u32,
        items: Vec<ListItem>,
    },
    Quote(Vec<Span>),
    HorizontalRule,
}

/// 解析 Markdown 文档为块列表。
pub fn parse_markdown(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut list: Option<ListState> = None;
    let mut code: Option<CodeState> = None;

    for raw in source.lines() {
        if let Some(state) = code.as_mut() {
            if raw.trim_start().starts_with("```") {
                let finished = code.take().unwrap();
                blocks.push(finished.into_block());
            } else {
                state.lines.push(raw.to_string());
            }
            continue;
        }

        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("```") {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list);
            let info = rest.trim();
            let language = if info.is_empty() {
                None
            } else {
                Some(info.to_string())
            };
            code = Some(CodeState {
                language,
                lines: Vec::new(),
            });
            continue;
        }

        if trimmed.is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list);
            continue;
        }

        if let Some((level, rest)) = heading(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list);
            blocks.push(Block::Heading {
                level,
                content: parse_inline(rest),
            });
            continue;
        }

        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list);
            blocks.push(Block::HorizontalRule);
            continue;
        }

        if let Some(rest) = quote_content(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list);
            blocks.push(Block::Quote(parse_inline(rest)));
            continue;
        }

        if let Some((ordered, start, rest)) = list_item(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph);
            let depth = indent_depth(raw);
            let state = match list.as_mut() {
                Some(existing) if existing.ordered == ordered => existing,
                _ => {
                    flush_list(&mut blocks, &mut list);
                    list = Some(ListState {
                        ordered,
                        start,
                        items: Vec::new(),
                    });
                    list.as_mut().unwrap()
                }
            };
            state.items.push(ListItem {
                depth,
                content: parse_inline(rest),
            });
            continue;
        }

        flush_list(&mut blocks, &mut list);
        paragraph.push(trimmed.to_string());
    }

    if let Some(state) = code {
        blocks.push(state.into_block());
    }
    flush_paragraph(&mut blocks, &mut paragraph);
    flush_list(&mut blocks, &mut list);
    blocks
}

/// 解析单段行内文本为片段列表。
pub fn parse_inline(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    parse_inline_into(text, &mut out, 0);
    out
}

/// 提取片段中的纯文本（用于标题栏、搜索或测试）。
pub fn plain_text(spans: &[Span]) -> String {
    let mut out = String::new();
    for span in spans {
        match span {
            Span::Text(text) | Span::Code(text) => out.push_str(text),
            Span::Bold(inner) | Span::Italic(inner) => out.push_str(&plain_text(inner)),
            Span::Link { label, .. } => out.push_str(&plain_text(label)),
        }
    }
    out
}

struct ListState {
    ordered: bool,
    start: u32,
    items: Vec<ListItem>,
}

struct CodeState {
    language: Option<String>,
    lines: Vec<String>,
}

impl CodeState {
    fn into_block(self) -> Block {
        Block::Code {
            language: self.language,
            code: self.lines.join("\n"),
        }
    }
}

fn flush_paragraph(blocks: &mut Vec<Block>, paragraph: &mut Vec<String>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(parse_inline(&paragraph.join(" "))));
        paragraph.clear();
    }
}

fn flush_list(blocks: &mut Vec<Block>, list: &mut Option<ListState>) {
    if let Some(state) = list.take() {
        if !state.items.is_empty() {
            blocks.push(Block::List {
                ordered: state.ordered,
                start: state.start,
                items: state.items,
            });
        }
    }
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = line[level..].strip_prefix(' ')?;
    Some((level as u8, rest.trim_start()))
}

fn quote_content(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest).trim_start())
}

/// 识别无序（`- ` `* ` `+ `）与有序（`1. `）列表项。
fn list_item(line: &str) -> Option<(bool, u32, &str)> {
    if let Some(rest) = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("+ "))
    {
        return Some((false, 1, rest));
    }
    let digits_end = line.find(|c: char| !c.is_ascii_digit())?;
    if digits_end == 0 || digits_end > 9 {
        return None;
    }
    let rest = line[digits_end..].strip_prefix(". ")?;
    let start = line[..digits_end].parse().ok()?;
    Some((true, start, rest))
}

fn indent_depth(raw: &str) -> usize {
    let mut width = 0usize;
    for ch in raw.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width += 4,
            _ => break,
        }
    }
    (width / 2).min(16)
}

fn push_text(out: &mut Vec<Span>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Span::Text(existing)) = out.last_mut() {
        existing.push_str(text);
    } else {
        out.push(Span::Text(text.to_string()));
    }
}

fn flush_literal(out: &mut Vec<Span>, literal: &mut String) {
    if !literal.is_empty() {
        push_text(out, &std::mem::take(literal));
    }
}

fn parse_inline_into(text: &str, out: &mut Vec<Span>, depth: usize) {
    if depth > 16 {
        push_text(out, text);
        return;
    }
    let mut literal = String::new();
    let mut i = 0usize;
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap();
        match ch {
            '\\' => {
                let next_start = i + 1;
                if next_start < text.len() {
                    let next = text[next_start..].chars().next().unwrap();
                    if next.is_ascii_punctuation() {
                        literal.push(next);
                        i = next_start + next.len_utf8();
                        continue;
                    }
                }
                literal.push('\\');
                i += 1;
            }
            '`' => {
                if let Some(rel) = text[i + 1..].find('`') {
                    flush_literal(out, &mut literal);
                    out.push(Span::Code(text[i + 1..i + 1 + rel].to_string()));
                    i = i + 1 + rel + 1;
                } else {
                    literal.push('`');
                    i += 1;
                }
            }
            '*' => {
                if text[i..].starts_with("**") {
                    if let Some(rel) = text[i + 2..].find("**") {
                        let inner = &text[i + 2..i + 2 + rel];
                        if !inner.is_empty() {
                            flush_literal(out, &mut literal);
                            let mut spans = Vec::new();
                            parse_inline_into(inner, &mut spans, depth + 1);
                            out.push(Span::Bold(spans));
                            i = i + 2 + rel + 2;
                            continue;
                        }
                    }
                    literal.push('*');
                    i += 1;
                } else if let Some(rel) = text[i + 1..].find('*') {
                    let inner = &text[i + 1..i + 1 + rel];
                    if !inner.is_empty() {
                        flush_literal(out, &mut literal);
                        let mut spans = Vec::new();
                        parse_inline_into(inner, &mut spans, depth + 1);
                        out.push(Span::Italic(spans));
                        i = i + 1 + rel + 1;
                        continue;
                    }
                    literal.push('*');
                    i += 1;
                } else {
                    literal.push('*');
                    i += 1;
                }
            }
            '[' => {
                if let Some((consumed, label, url)) = parse_link(&text[i..]) {
                    flush_literal(out, &mut literal);
                    out.push(Span::Link {
                        label: parse_inline_at(label, depth + 1),
                        url: url.to_string(),
                    });
                    i += consumed;
                } else {
                    literal.push('[');
                    i += 1;
                }
            }
            _ => {
                literal.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    flush_literal(out, &mut literal);
}

fn parse_inline_at(text: &str, depth: usize) -> Vec<Span> {
    let mut out = Vec::new();
    parse_inline_into(text, &mut out, depth);
    out
}

fn parse_link(rest: &str) -> Option<(usize, &str, &str)> {
    let close = rest.find(']')?;
    let after = rest[close + 1..].strip_prefix('(')?;
    let end = after.find(')')?;
    let url = after[..end].trim();
    if !is_safe_url(url) {
        return None;
    }
    Some((close + end + 3, &rest[1..close], url))
}

fn is_safe_url(url: &str) -> bool {
    !url.is_empty()
        && (url.starts_with("http://") || url.starts_with("https://") || url.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_whitespace_source_yield_no_blocks() {
        assert!(parse_markdown("").is_empty());
        assert!(parse_markdown("  \n\n\t\n").is_empty());
    }

    #[test]
    fn headings_and_paragraph_join_lines() {
        let blocks = parse_markdown("# 标题\n\n第一行\n第二行\n\n###### 六级\n");
        assert_eq!(blocks.len(), 3);
        match &blocks[0] {
            Block::Heading { level, content } => {
                assert_eq!(*level, 1);
                assert_eq!(plain_text(content), "标题");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            blocks[1],
            Block::Paragraph(vec![Span::Text("第一行 第二行".into())])
        );
        match &blocks[2] {
            Block::Heading { level, .. } => assert_eq!(*level, 6),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn inline_formats_code_bold_italic_and_nested() {
        let spans = parse_inline("普通 **粗体 *斜体* 结尾** 和 `code` 文本");
        assert_eq!(
            spans,
            vec![
                Span::Text("普通 ".into()),
                Span::Bold(vec![
                    Span::Text("粗体 ".into()),
                    Span::Italic(vec![Span::Text("斜体".into())]),
                    Span::Text(" 结尾".into()),
                ]),
                Span::Text(" 和 ".into()),
                Span::Code("code".into()),
                Span::Text(" 文本".into()),
            ]
        );
    }

    #[test]
    fn links_only_allow_safe_schemes() {
        let spans = parse_inline("[ok](https://example.com) [bad](javascript:alert(1))");
        assert_eq!(
            spans[0],
            Span::Link {
                label: vec![Span::Text("ok".into())],
                url: "https://example.com".into(),
            }
        );
        let rest = plain_text(&spans[1..]);
        assert_eq!(rest, " [bad](javascript:alert(1))");
    }

    #[test]
    fn backslash_escapes_are_literal() {
        let spans = parse_inline(r"\*not italic\* \`tick\` \[x\]");
        assert_eq!(plain_text(&spans), "*not italic* `tick` [x]");
        assert!(matches!(spans.as_slice(), [Span::Text(_)]));
    }

    #[test]
    fn malformed_delimiters_stay_literal() {
        for raw in ["a * b", "** c", "` d", "[e](", "[x](ftp://a)"] {
            assert_eq!(parse_inline(raw), vec![Span::Text(raw.into())]);
        }
        assert_eq!(parse_inline("****"), vec![Span::Text("****".into())]);
    }

    #[test]
    fn fenced_code_blocks_preserve_content_and_language() {
        let blocks = parse_markdown("```rust\nfn main() {}\n\n// 中文\n```\n");
        assert_eq!(
            blocks,
            vec![Block::Code {
                language: Some("rust".into()),
                code: "fn main() {}\n\n// 中文".into(),
            }]
        );
        let unclosed = parse_markdown("```\nno end");
        assert_eq!(
            unclosed,
            vec![Block::Code {
                language: None,
                code: "no end".into(),
            }]
        );
    }

    #[test]
    fn lists_support_unordered_ordered_and_indent_depth() {
        let blocks = parse_markdown("- 一\n  - 嵌套\n- 二\n\n1. 甲\n2. 乙\n");
        assert_eq!(blocks.len(), 2);
        match &blocks[0] {
            Block::List {
                ordered,
                start,
                items,
            } => {
                assert!(!ordered);
                assert_eq!(*start, 1);
                assert_eq!(items.len(), 3);
                assert_eq!(items[1].depth, 1);
                assert_eq!(plain_text(&items[1].content), "嵌套");
            }
            other => panic!("unexpected {other:?}"),
        }
        match &blocks[1] {
            Block::List {
                ordered,
                start,
                items,
            } => {
                assert!(ordered);
                assert_eq!(*start, 1);
                assert_eq!(items.len(), 2);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn blockquote_hr_and_unicode_long_line() {
        let long = "长".repeat(10_000);
        let source = format!("> 引用 **强调**\n---\n{long}\n");
        let blocks = parse_markdown(&source);
        assert_eq!(blocks.len(), 3);
        match &blocks[0] {
            Block::Quote(spans) => assert_eq!(plain_text(spans), "引用 强调"),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(blocks[1], Block::HorizontalRule);
        match &blocks[2] {
            Block::Paragraph(spans) => assert_eq!(plain_text(spans), long),
            other => panic!("unexpected {other:?}"),
        }
    }
}

//! 预览面板的纯逻辑：安全 HTML 还原为 Markdown 块、思维导图转换与预览类型分派。
//! 不依赖 CPUI，也不读取磁盘。

use contracts::{PreviewContent, PreviewKind};

use crate::logic::diff::{self, DiffLine, DiffLineKind};
use crate::logic::markdown::{parse_markdown, Block, ListItem, Span};
use crate::logic::mindmap_layout;

/// 预览面板要展示的内容，由 `PreviewContent` 归一化而来。
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewTile {
    Markdown(Vec<Block>),
    Text(String),
    Diff(Vec<DiffLine>),
    Mindmap(contracts::Mindmap),
    Image,
    Placeholder(PreviewKind),
    Unsupported,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Text(String),
    Start { name: String, attrs: String },
    End(String),
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        rest = &rest[idx..];
        let Some(semi) = rest.find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            _ => entity.strip_prefix('#').and_then(|num| {
                let code =
                    if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        num.parse::<u32>().ok()
                    }?;
                char::from_u32(code)
            }),
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn tokenize(html: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            tokens.push(Token::Text(decode_entities(rest)));
            break;
        };
        if lt > 0 {
            tokens.push(Token::Text(decode_entities(&rest[..lt])));
        }
        let after = &rest[lt..];
        let Some(gt) = after.find('>') else {
            tokens.push(Token::Text(decode_entities(after)));
            break;
        };
        let inner = after[1..gt].trim();
        rest = &after[gt + 1..];
        if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
            continue;
        }
        if let Some(name) = inner.strip_prefix('/') {
            tokens.push(Token::End(name.trim().to_ascii_lowercase()));
            continue;
        }
        let name_end = inner
            .find(|ch: char| ch.is_whitespace() || ch == '/')
            .unwrap_or(inner.len());
        let name = inner[..name_end].to_ascii_lowercase();
        let attrs = inner[name_end..].trim_end_matches('/').trim().to_string();
        tokens.push(Token::Start { name, attrs });
    }
    tokens
}

fn find_matching(tokens: &[Token], start: usize, name: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, token) in tokens.iter().enumerate().skip(start + 1) {
        match token {
            Token::Start { name: n, .. } if n == name => depth += 1,
            Token::End(n) if n == name => {
                if depth == 0 {
                    return Some(idx);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn parse_inline(tokens: &[Token]) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut idx = 0usize;
    while idx < tokens.len() {
        match &tokens[idx] {
            Token::Text(text) => {
                if !text.is_empty() {
                    spans.push(Span::Text(text.clone()));
                }
                idx += 1;
            }
            Token::End(_) => idx += 1,
            Token::Start { name, attrs } => match name.as_str() {
                "strong" | "em" | "a" => {
                    let end = find_matching(tokens, idx, name).unwrap_or(tokens.len());
                    let inner = parse_inline(&tokens[idx + 1..end]);
                    match name.as_str() {
                        "strong" => spans.push(Span::Bold(inner)),
                        "em" => spans.push(Span::Italic(inner)),
                        _ => spans.push(Span::Link {
                            label: inner,
                            url: attr_value(attrs, "href").unwrap_or_default(),
                        }),
                    }
                    idx = end + 1;
                }
                "code" => {
                    let end = find_matching(tokens, idx, "code").unwrap_or(tokens.len());
                    let mut code = String::new();
                    for token in &tokens[idx + 1..end] {
                        if let Token::Text(text) = token {
                            code.push_str(text);
                        }
                    }
                    spans.push(Span::Code(code));
                    idx = end + 1;
                }
                _ => idx += 1,
            },
        }
    }
    spans
}

fn attr_value(attrs: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=\"");
    let start = attrs.find(&prefix)? + prefix.len();
    let rest = &attrs[start..];
    let end = rest.find('"')?;
    Some(decode_entities(&rest[..end]))
}

fn heading_level(name: &str) -> Option<u8> {
    match name {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn raw_text(tokens: &[Token]) -> String {
    let mut out = String::new();
    for token in tokens {
        if let Token::Text(text) = token {
            out.push_str(text);
        }
    }
    out
}

fn parse_list(tokens: &[Token], ordered: bool, attrs: &str) -> Block {
    let start = if ordered {
        attr_value(attrs, "start")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1)
    } else {
        1
    };
    let mut items = Vec::new();
    let mut idx = 0usize;
    while idx < tokens.len() {
        if let Token::Start { name, .. } = &tokens[idx] {
            if name == "li" {
                let end = find_matching(tokens, idx, "li").unwrap_or(tokens.len());
                items.push(ListItem {
                    depth: 0,
                    content: parse_inline(&tokens[idx + 1..end]),
                });
                idx = end + 1;
                continue;
            }
        }
        idx += 1;
    }
    Block::List {
        ordered,
        start,
        items,
    }
}

/// 取出一行表格（`tr` 内）的单元格文本。
fn table_row_cells(tokens: &[Token]) -> Vec<String> {
    let mut cells = Vec::new();
    let mut idx = 0usize;
    while idx < tokens.len() {
        if let Token::Start { name, .. } = &tokens[idx] {
            if name == "td" || name == "th" {
                let end = find_matching(tokens, idx, name).unwrap_or(tokens.len());
                cells.push(raw_text(&tokens[idx + 1..end]).trim().to_owned());
                idx = end + 1;
                continue;
            }
        }
        idx += 1;
    }
    cells
}

/// 把后端 `render_markdown` 输出的安全 HTML 还原为 `Block` 列表。
pub fn html_to_blocks(html: &str) -> Vec<Block> {
    let tokens = tokenize(html);
    let mut blocks = Vec::new();
    let mut idx = 0usize;
    while idx < tokens.len() {
        match &tokens[idx] {
            Token::End(_) => idx += 1,
            Token::Text(text) => {
                if text.trim().is_empty() {
                    idx += 1;
                } else {
                    let mut run = vec![tokens[idx].clone()];
                    let mut next = idx + 1;
                    while next < tokens.len() {
                        if let Token::Text(more) = &tokens[next] {
                            run.push(Token::Text(more.clone()));
                            next += 1;
                        } else {
                            break;
                        }
                    }
                    blocks.push(Block::Paragraph(parse_inline(&run)));
                    idx = next;
                }
            }
            Token::Start { name, attrs } => {
                if let Some(level) = heading_level(name) {
                    let end = find_matching(&tokens, idx, name).unwrap_or(tokens.len());
                    let content = parse_inline(&tokens[idx + 1..end]);
                    blocks.push(Block::Heading { level, content });
                    idx = end + 1;
                } else {
                    match name.as_str() {
                        "p" => {
                            let end = find_matching(&tokens, idx, "p").unwrap_or(tokens.len());
                            blocks.push(Block::Paragraph(parse_inline(&tokens[idx + 1..end])));
                            idx = end + 1;
                        }
                        "blockquote" => {
                            let end =
                                find_matching(&tokens, idx, "blockquote").unwrap_or(tokens.len());
                            blocks.push(Block::Quote(parse_inline(&tokens[idx + 1..end])));
                            idx = end + 1;
                        }
                        "ul" | "ol" => {
                            let ordered = name == "ol";
                            let end = find_matching(&tokens, idx, name).unwrap_or(tokens.len());
                            blocks.push(parse_list(&tokens[idx + 1..end], ordered, attrs));
                            idx = end + 1;
                        }
                        "tr" => {
                            // 办公文档的表格行：单元格用竖线连成一行，保留行列关系。
                            let end = find_matching(&tokens, idx, "tr").unwrap_or(tokens.len());
                            let cells = table_row_cells(&tokens[idx + 1..end]);
                            if !cells.is_empty() {
                                blocks
                                    .push(Block::Paragraph(vec![Span::Text(cells.join("  |  "))]));
                            }
                            idx = end + 1;
                        }
                        "hr" => {
                            blocks.push(Block::HorizontalRule);
                            idx += 1;
                        }
                        "pre" => {
                            let end = find_matching(&tokens, idx, "pre").unwrap_or(tokens.len());
                            let mut code = raw_text(&tokens[idx + 1..end]);
                            if code.ends_with('\n') {
                                code.pop();
                            }
                            blocks.push(Block::Code {
                                language: None,
                                code,
                            });
                            idx = end + 1;
                        }
                        _ => idx += 1,
                    }
                }
            }
        }
    }
    blocks
}

/// 把契约层的思维导图逐项转换为布局模块使用的结构。
pub fn to_layout_mindmap(map: &contracts::Mindmap) -> mindmap_layout::Mindmap {
    mindmap_layout::Mindmap {
        title: map.title.clone(),
        root: to_layout_node(&map.root),
    }
}

fn to_layout_node(node: &contracts::MindNode) -> mindmap_layout::MindNode {
    mindmap_layout::MindNode {
        title: node.title.clone(),
        note: node.note.clone(),
        children: node.children.iter().map(to_layout_node).collect(),
    }
}

fn convert_diff_line(line: &contracts::DiffLine) -> DiffLine {
    let kind = match line.kind {
        contracts::DiffLineKind::Context => DiffLineKind::Context,
        contracts::DiffLineKind::Add => DiffLineKind::Add,
        contracts::DiffLineKind::Remove => DiffLineKind::Remove,
    };
    DiffLine {
        kind,
        old_no: line.old_no,
        new_no: line.new_no,
        text: line.text.clone(),
    }
}

/// 从预览内容提取 Diff 行：优先使用后台返回的结构化 Diff，空 Diff 时尝试解析文本。
pub fn diff_lines_from_content(content: &PreviewContent) -> Vec<DiffLine> {
    match &content.diff {
        Some(lines) if !lines.is_empty() => lines.iter().map(convert_diff_line).collect(),
        Some(_) => content
            .text
            .as_deref()
            .map(diff::parse_unified_diff)
            .unwrap_or_default(),
        None => content
            .text
            .as_deref()
            .map(diff::parse_unified_diff)
            .unwrap_or_default(),
    }
}

/// 按 `PreviewContent` 的类型与字段决定面板要渲染的瓦片。
pub fn tile_from_content(content: &PreviewContent) -> PreviewTile {
    match content.kind {
        PreviewKind::Markdown => {
            if let Some(html) = &content.html {
                PreviewTile::Markdown(html_to_blocks(html))
            } else if let Some(text) = &content.text {
                PreviewTile::Markdown(parse_markdown(text))
            } else {
                PreviewTile::Unsupported
            }
        }
        PreviewKind::Code => {
            if let Some(lines) = &content.diff {
                if !lines.is_empty() {
                    PreviewTile::Diff(lines.iter().map(convert_diff_line).collect())
                } else if content.text.is_some() {
                    PreviewTile::Diff(diff_lines_from_content(content))
                } else {
                    PreviewTile::Diff(Vec::new())
                }
            } else if let Some(text) = &content.text {
                PreviewTile::Text(text.clone())
            } else {
                PreviewTile::Unsupported
            }
        }
        PreviewKind::Text => PreviewTile::Text(content.text.clone().unwrap_or_default()),
        PreviewKind::Mindmap => match &content.mindmap {
            Some(map) => PreviewTile::Mindmap(map.clone()),
            None => PreviewTile::Unsupported,
        },
        PreviewKind::Image => PreviewTile::Image,
        PreviewKind::Office => match &content.html {
            Some(html) => PreviewTile::Markdown(html_to_blocks(html)),
            None => PreviewTile::Placeholder(content.kind),
        },
        PreviewKind::Pdf | PreviewKind::Video | PreviewKind::Audio | PreviewKind::QuickLook => {
            PreviewTile::Placeholder(content.kind)
        }
        PreviewKind::Unsupported => PreviewTile::Unsupported,
    }
}

/// 把预览图片等比缩进 `max_w × max_h` 的框里（只缩小不放大），返回实际显示尺寸。
pub fn fit_image_size(width: u32, height: u32, max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (max_w / w).min(max_h / h).min(1.0);
    ((w * scale).max(1.0), (h * scale).max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span_text(spans: &[Span]) -> String {
        let mut out = String::new();
        for span in spans {
            match span {
                Span::Text(t) => out.push_str(t),
                Span::Bold(inner) | Span::Italic(inner) => out.push_str(&span_text(inner)),
                Span::Code(c) => out.push_str(c),
                Span::Link { label, .. } => out.push_str(&span_text(label)),
            }
        }
        out
    }

    #[test]
    fn html_to_blocks_restores_full_document() {
        let html = "<h1>标题</h1>\n<p>段落 <strong>粗体</strong> 与 <em>斜体</em> 和 <a href=\"https://example.com\">链接</a></p>\n<ul>\n<li>第一项</li>\n<li>第二项</li>\n</ul>\n<ol>\n<li>甲</li>\n<li>乙</li>\n</ol>\n<blockquote>引用文字</blockquote>\n<hr>\n<pre><code>let x = 1 &lt; 2;\nprintln!(\"{}\", x);\n</code></pre>\n";
        let blocks = html_to_blocks(html);
        assert_eq!(
            blocks,
            vec![
                Block::Heading {
                    level: 1,
                    content: vec![Span::Text("标题".into())],
                },
                Block::Paragraph(vec![
                    Span::Text("段落 ".into()),
                    Span::Bold(vec![Span::Text("粗体".into())]),
                    Span::Text(" 与 ".into()),
                    Span::Italic(vec![Span::Text("斜体".into())]),
                    Span::Text(" 和 ".into()),
                    Span::Link {
                        label: vec![Span::Text("链接".into())],
                        url: "https://example.com".into(),
                    },
                ]),
                Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![
                        ListItem {
                            depth: 0,
                            content: vec![Span::Text("第一项".into())],
                        },
                        ListItem {
                            depth: 0,
                            content: vec![Span::Text("第二项".into())],
                        },
                    ],
                },
                Block::List {
                    ordered: true,
                    start: 1,
                    items: vec![
                        ListItem {
                            depth: 0,
                            content: vec![Span::Text("甲".into())],
                        },
                        ListItem {
                            depth: 0,
                            content: vec![Span::Text("乙".into())],
                        },
                    ],
                },
                Block::Quote(vec![Span::Text("引用文字".into())]),
                Block::HorizontalRule,
                Block::Code {
                    language: None,
                    code: "let x = 1 < 2;\nprintln!(\"{}\", x);".into(),
                },
            ]
        );
    }

    #[test]
    fn html_to_blocks_handles_inline_code_and_entities() {
        let blocks = html_to_blocks("<p>a &amp; b <code>x &lt; y</code></p>");
        assert_eq!(
            blocks,
            vec![Block::Paragraph(vec![
                Span::Text("a & b ".into()),
                Span::Code("x < y".into()),
            ])]
        );
        assert_eq!(span_text(&[Span::Text("x".into())]), "x");
    }

    #[test]
    fn mindmap_converts_every_field() {
        let map = contracts::Mindmap {
            title: "文档".into(),
            root: contracts::MindNode {
                title: "根".into(),
                note: Some("备注".into()),
                children: vec![contracts::MindNode {
                    title: "子".into(),
                    note: None,
                    children: vec![contracts::MindNode {
                        title: "孙".into(),
                        note: Some("深层".into()),
                        children: vec![],
                    }],
                }],
            },
        };
        let converted = to_layout_mindmap(&map);
        assert_eq!(converted.title, "文档");
        assert_eq!(converted.root.title, "根");
        assert_eq!(converted.root.note.as_deref(), Some("备注"));
        assert_eq!(converted.root.children.len(), 1);
        let child = &converted.root.children[0];
        assert_eq!(child.title, "子");
        assert_eq!(child.note, None);
        assert_eq!(child.children[0].title, "孙");
        assert_eq!(child.children[0].note.as_deref(), Some("深层"));
    }

    fn content(kind: PreviewKind) -> PreviewContent {
        PreviewContent {
            kind,
            path: "/tmp/file".into(),
            html: None,
            text: None,
            diff: None,
            mindmap: None,
            truncated: false,
        }
    }

    #[test]
    fn fit_image_size_keeps_aspect_ratio_inside_box() {
        assert_eq!(fit_image_size(400, 200, 296.0, 480.0), (296.0, 148.0));
        assert_eq!(fit_image_size(100, 400, 296.0, 480.0), (100.0, 400.0));
        assert_eq!(fit_image_size(200, 1200, 296.0, 480.0), (80.0, 480.0));
        // 小图保持原始尺寸，不放大。
        assert_eq!(fit_image_size(50, 50, 296.0, 480.0), (50.0, 50.0));
        assert_eq!(fit_image_size(0, 0, 296.0, 480.0), (1.0, 1.0));
    }

    #[test]
    fn office_html_becomes_markdown_blocks_with_table_rows() {
        let mut c = content(PreviewKind::Office);
        c.html = Some(
            "<section class=\"office-sheet\"><h3>Sheet1</h3><table class=\"office-table\">\
             <tr><td>A</td><td>B</td></tr><tr><td>1</td><td>2</td></tr></table></section>"
                .into(),
        );
        let tile = tile_from_content(&c);
        let PreviewTile::Markdown(blocks) = tile else {
            panic!("office html should render as markdown blocks: {tile:?}");
        };
        assert!(matches!(&blocks[0], Block::Heading { level: 3, .. }));
        assert_eq!(
            blocks[1],
            Block::Paragraph(vec![Span::Text("A  |  B".into())])
        );
        assert_eq!(
            blocks[2],
            Block::Paragraph(vec![Span::Text("1  |  2".into())])
        );
    }

    #[test]
    fn tile_from_content_markdown_uses_html() {
        let mut c = content(PreviewKind::Markdown);
        c.html = Some("<h2>标题</h2><p>正文</p>".into());
        assert_eq!(
            tile_from_content(&c),
            PreviewTile::Markdown(vec![
                Block::Heading {
                    level: 2,
                    content: vec![Span::Text("标题".into())],
                },
                Block::Paragraph(vec![Span::Text("正文".into())]),
            ])
        );
    }

    #[test]
    fn tile_from_content_code_diff_and_text() {
        let mut c = content(PreviewKind::Code);
        c.diff = Some(vec![contracts::DiffLine {
            kind: contracts::DiffLineKind::Add,
            old_no: None,
            new_no: Some(3),
            text: "added".into(),
        }]);
        assert_eq!(
            tile_from_content(&c),
            PreviewTile::Diff(vec![DiffLine {
                kind: DiffLineKind::Add,
                old_no: None,
                new_no: Some(3),
                text: "added".into(),
            }])
        );

        let mut c = content(PreviewKind::Code);
        c.diff = Some(Vec::new());
        c.text = Some("@@ -1,1 +1,1 @@\n-old\n+new\n".into());
        assert_eq!(
            tile_from_content(&c),
            PreviewTile::Diff(diff::parse_unified_diff("@@ -1,1 +1,1 @@\n-old\n+new\n"))
        );

        let mut c = content(PreviewKind::Code);
        c.text = Some("fn main() {}".into());
        assert_eq!(
            tile_from_content(&c),
            PreviewTile::Text("fn main() {}".into())
        );
    }

    #[test]
    fn tile_from_content_text_mindmap_and_unsupported() {
        let mut c = content(PreviewKind::Text);
        c.text = Some("hello".into());
        assert_eq!(tile_from_content(&c), PreviewTile::Text("hello".into()));

        let map = contracts::Mindmap {
            title: "t".into(),
            root: contracts::MindNode {
                title: "r".into(),
                note: None,
                children: vec![],
            },
        };
        let mut c = content(PreviewKind::Mindmap);
        c.mindmap = Some(map.clone());
        assert_eq!(tile_from_content(&c), PreviewTile::Mindmap(map));

        let mut c = content(PreviewKind::Mindmap);
        c.mindmap = None;
        assert_eq!(tile_from_content(&c), PreviewTile::Unsupported);

        assert_eq!(
            tile_from_content(&content(PreviewKind::Unsupported)),
            PreviewTile::Unsupported
        );
        assert_eq!(
            tile_from_content(&content(PreviewKind::Image)),
            PreviewTile::Image
        );
        assert_eq!(
            tile_from_content(&content(PreviewKind::Pdf)),
            PreviewTile::Placeholder(PreviewKind::Pdf)
        );
    }
}

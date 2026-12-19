//! 文本类预览：Markdown 转安全 HTML、统一 Diff 解析与文本/二进制识别。
//! 图片、PDF、视频只做类型判定，实际解码交给 WebView（资源协议）或后续 Swift 桥。

use std::fs;
use std::io::Read;
use std::path::Path;

pub mod mindmap;
pub mod office;
pub mod zip;

pub use mindmap::MindmapService;

use contracts::{
    AppError, DiffLine, DiffLineKind, ErrorCode, MindmapParser, PreviewContent, PreviewKind,
    Previewer,
};

const MAX_TEXT_BYTES: u64 = 256 * 1024;
const MAX_OFFICE_BYTES: u64 = 128 * 1024 * 1024;

pub struct PreviewService;

impl Previewer for PreviewService {
    fn preview(&self, path: &str) -> Result<PreviewContent, AppError> {
        let file_path = Path::new(path);
        let kind = classify_path(file_path);
        let mut content = PreviewContent {
            kind,
            path: path.to_owned(),
            html: None,
            text: None,
            diff: None,
            mindmap: None,
            truncated: false,
        };
        if matches!(
            kind,
            PreviewKind::Image
                | PreviewKind::Pdf
                | PreviewKind::Video
                | PreviewKind::Audio
                | PreviewKind::QuickLook
                | PreviewKind::Unsupported
        ) {
            return Ok(content);
        }
        if kind == PreviewKind::Mindmap {
            content.mindmap = MindmapService.parse(path).ok();
            return Ok(content);
        }
        if kind == PreviewKind::Office {
            let meta = fs::metadata(file_path)?;
            if meta.len() > MAX_OFFICE_BYTES {
                return Err(AppError::new(
                    ErrorCode::Unsupported,
                    "文档过大，无法在预览面板中渲染",
                ));
            }
            let bytes = fs::read(file_path)?;
            let html = office::render(&extension(file_path), &bytes)
                .ok_or_else(|| AppError::new(ErrorCode::Unsupported, "无法读取此文档"))?;
            content.html = Some(html);
            return Ok(content);
        }

        let (bytes, truncated) = read_prefix(file_path, MAX_TEXT_BYTES)?;
        content.truncated = truncated;
        if bytes[..bytes.len().min(8192)].contains(&0) {
            content.kind = PreviewKind::Unsupported;
            return Ok(content);
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        match kind {
            PreviewKind::Markdown => content.html = Some(render_markdown(&text)),
            PreviewKind::Code if is_diff_file(file_path) => {
                content.diff = Some(parse_unified_diff(&text))
            }
            _ => content.text = Some(text),
        }
        Ok(content)
    }
}

fn read_prefix(path: &Path, limit: u64) -> Result<(Vec<u8>, bool), AppError> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    let truncated = bytes.len() as u64 > limit;
    bytes.truncate(limit as usize);
    Ok((bytes, truncated))
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_diff_file(path: &Path) -> bool {
    matches!(extension(path).as_str(), "diff" | "patch")
}

fn classify_path(path: &Path) -> PreviewKind {
    match extension(path).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "tiff" | "tif" => {
            PreviewKind::Image
        }
        "pdf" => PreviewKind::Pdf,
        "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" => PreviewKind::Video,
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" => PreviewKind::Audio,
        "md" | "markdown" => PreviewKind::Markdown,
        "diff" | "patch" | "rs" | "ts" | "tsx" | "js" | "jsx" | "json" | "toml" | "yaml"
        | "yml" | "css" | "html" | "sh" | "py" | "go" | "c" | "h" | "cpp" | "java" | "swift"
        | "sql" => PreviewKind::Code,
        "txt" | "log" | "csv" | "xml" | "ini" | "cfg" | "conf" => PreviewKind::Text,
        "docx" | "docm" | "dotx" | "xlsx" | "xlsm" | "xltx" | "pptx" | "pptm" | "potx" | "ppsx"
        | "odt" | "ods" | "odp" => PreviewKind::Office,
        "mm" | "opml" | "xmind" | "mmap" | "pos" => PreviewKind::Mindmap,
        "doc" | "xls" | "ppt" | "rtf" | "pages" | "numbers" | "key" => PreviewKind::QuickLook,
        _ => PreviewKind::Unsupported,
    }
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 行内格式：先转义 HTML，再处理 `code`、**粗体**、*斜体*、[链接](地址)。
fn render_inline(text: &str) -> String {
    let escaped = escape_html(text);
    let mut out = String::with_capacity(escaped.len());
    let mut rest = escaped.as_str();
    while let Some(ch) = rest.chars().next() {
        let (consumed, html) = match ch {
            '`' => match rest[1..].find('`') {
                Some(end) => (end + 2, format!("<code>{}</code>", &rest[1..1 + end])),
                None => (1, "`".into()),
            },
            '*' if rest.starts_with("**") => match rest[2..].find("**") {
                Some(end) => (end + 4, format!("<strong>{}</strong>", &rest[2..2 + end])),
                None => (1, "*".into()),
            },
            '*' => match rest[1..].find('*') {
                Some(end) if end > 0 => (end + 2, format!("<em>{}</em>", &rest[1..1 + end])),
                _ => (1, "*".into()),
            },
            '[' => render_link(rest).unwrap_or_else(|| (1, "[".into())),
            _ => {
                let len = ch.len_utf8();
                (len, rest[..len].to_owned())
            }
        };
        out.push_str(&html);
        rest = &rest[consumed..];
    }
    out
}

fn render_link(rest: &str) -> Option<(usize, String)> {
    let close = rest.find(']')?;
    let after = rest[close + 1..].strip_prefix('(')?;
    let end = after.find(')')?;
    let url = &after[..end];
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with('/')) {
        return None;
    }
    let label = &rest[1..close];
    let consumed = close + 1 + 1 + end + 1;
    Some((
        consumed,
        format!("<a href=\"{}\">{label}</a>", escape_html(url)),
    ))
}

/// 极简 Markdown 渲染：标题、段落、列表、引用、分隔线、围栏代码块。
pub fn render_markdown(source: &str) -> String {
    let mut out = String::new();
    let lines = source.lines();
    let mut in_code = false;
    let mut in_list = false;
    let mut paragraph: Vec<String> = Vec::new();

    let flush_paragraph = |out: &mut String, paragraph: &mut Vec<String>| {
        if !paragraph.is_empty() {
            out.push_str("<p>");
            out.push_str(&render_inline(&paragraph.join(" ")));
            out.push_str("</p>\n");
            paragraph.clear();
        }
    };

    for line in lines {
        if in_code {
            if line.trim_start().starts_with("```") {
                out.push_str("</code></pre>\n");
                in_code = false;
            } else {
                out.push_str(&escape_html(line));
                out.push('\n');
            }
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush_paragraph(&mut out, &mut paragraph);
            if in_list {
                out.push_str("</ul>\n");
                in_list = false;
            }
            out.push_str("<pre><code>");
            in_code = true;
            continue;
        }
        if trimmed.is_empty() {
            flush_paragraph(&mut out, &mut paragraph);
            if in_list {
                out.push_str("</ul>\n");
                in_list = false;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush_paragraph(&mut out, &mut paragraph);
            out.push_str(&format!("<h3>{}</h3>\n", render_inline(rest)));
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            flush_paragraph(&mut out, &mut paragraph);
            out.push_str(&format!("<h2>{}</h2>\n", render_inline(rest)));
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            flush_paragraph(&mut out, &mut paragraph);
            out.push_str(&format!("<h1>{}</h1>\n", render_inline(rest)));
        } else if trimmed == "---" || trimmed == "***" {
            flush_paragraph(&mut out, &mut paragraph);
            out.push_str("<hr>\n");
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            flush_paragraph(&mut out, &mut paragraph);
            out.push_str(&format!(
                "<blockquote>{}</blockquote>\n",
                render_inline(rest)
            ));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush_paragraph(&mut out, &mut paragraph);
            if !in_list {
                out.push_str("<ul>\n");
                in_list = true;
            }
            out.push_str(&format!("<li>{}</li>\n", render_inline(rest)));
        } else {
            paragraph.push(trimmed.to_owned());
        }
    }
    if in_code {
        out.push_str("</code></pre>\n");
    }
    flush_paragraph(&mut out, &mut paragraph);
    if in_list {
        out.push_str("</ul>\n");
    }
    out
}

/// 解析统一 Diff（`@@ -a,b +c,d @@` 分块），忽略文件头。
pub fn parse_unified_diff(text: &str) -> Vec<DiffLine> {
    let mut lines = Vec::new();
    let mut old_no = 0u32;
    let mut new_no = 0u32;
    let mut in_hunk = false;
    for raw in text.lines() {
        if let Some(header) = raw.strip_prefix("@@ ") {
            if let Some((old_start, new_start)) = parse_hunk_header(header) {
                old_no = old_start;
                new_no = new_start;
                in_hunk = true;
            }
            continue;
        }
        if !in_hunk {
            continue;
        }
        if let Some(rest) = raw.strip_prefix('+') {
            lines.push(DiffLine {
                kind: DiffLineKind::Add,
                old_no: None,
                new_no: Some(new_no),
                text: rest.to_owned(),
            });
            new_no += 1;
        } else if let Some(rest) = raw.strip_prefix('-') {
            lines.push(DiffLine {
                kind: DiffLineKind::Remove,
                old_no: Some(old_no),
                new_no: None,
                text: rest.to_owned(),
            });
            old_no += 1;
        } else if let Some(rest) = raw.strip_prefix(' ') {
            lines.push(DiffLine {
                kind: DiffLineKind::Context,
                old_no: Some(old_no),
                new_no: Some(new_no),
                text: rest.to_owned(),
            });
            old_no += 1;
            new_no += 1;
        }
    }
    lines
}

fn parse_hunk_header(header: &str) -> Option<(u32, u32)> {
    let mut parts = header.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let old_start = old.split(',').next()?.parse().ok()?;
    let new_start = new.split(',').next()?.parse().ok()?;
    Some((old_start, new_start))
}

/// 生成逐行 Diff（最长公共子序列），供双栏/统一 Diff 视图使用。
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let (n, m) = (old_lines.len(), new_lines.len());
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old_lines[i] == new_lines[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut result = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            result.push(DiffLine {
                kind: DiffLineKind::Context,
                old_no: Some(i as u32 + 1),
                new_no: Some(j as u32 + 1),
                text: old_lines[i].to_owned(),
            });
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            result.push(DiffLine {
                kind: DiffLineKind::Remove,
                old_no: Some(i as u32 + 1),
                new_no: None,
                text: old_lines[i].to_owned(),
            });
            i += 1;
        } else {
            result.push(DiffLine {
                kind: DiffLineKind::Add,
                old_no: None,
                new_no: Some(j as u32 + 1),
                text: new_lines[j].to_owned(),
            });
            j += 1;
        }
    }
    while i < n {
        result.push(DiffLine {
            kind: DiffLineKind::Remove,
            old_no: Some(i as u32 + 1),
            new_no: None,
            text: old_lines[i].to_owned(),
        });
        i += 1;
    }
    while j < m {
        result.push(DiffLine {
            kind: DiffLineKind::Add,
            old_no: None,
            new_no: Some(j as u32 + 1),
            text: new_lines[j].to_owned(),
        });
        j += 1;
    }
    result
}

//! 文档内容提取：
//! 文本 / Markdown / 代码、PDF、图片 OCR，以及 docx / xlsx / pptx（解压 XML 取文本）。

use std::fs;
use std::io::Read;
use std::path::Path;

use crate::ocr::OcrEngine;
use crate::pdf;

pub const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
pub const MAX_OFFICE_FILE_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_CHARS: usize = 1_000_000;

const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "log", "csv", "json", "toml", "yaml", "yml", "xml", "ini", "cfg",
    "conf", "rs", "ts", "tsx", "js", "jsx", "css", "html", "sh", "py", "go", "c", "h", "cpp",
    "java", "swift", "sql", "diff", "patch",
];

const OFFICE_EXTENSIONS: &[&str] = &["docx", "xlsx", "pptx"];
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "heic", "heif", "tiff", "tif", "webp", "gif", "bmp",
];

pub fn extension_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_image(name: &str) -> bool {
    IMAGE_EXTENSIONS.contains(&extension_of(name).as_str())
}

pub fn supports(extension: &str) -> bool {
    TEXT_EXTENSIONS.contains(&extension)
        || OFFICE_EXTENSIONS.contains(&extension)
        || IMAGE_EXTENSIONS.contains(&extension)
        || extension == "pdf"
}

fn is_temporary_office(extension: &str, name: &str) -> bool {
    OFFICE_EXTENSIONS.contains(&extension)
        && (name.starts_with("~$") || name.starts_with(".~") || name.starts_with("._"))
}

/// 提取可搜索文本；超过大小上限或临时文件返回空字符串（仍按文件名索引）。
pub fn extract_text(path: &Path, name: &str, ocr: Option<&dyn OcrEngine>) -> String {
    let extension = extension_of(name);
    if is_temporary_office(&extension, name) {
        return String::new();
    }
    let Ok(meta) = fs::metadata(path) else {
        return String::new();
    };
    if !meta.is_file() {
        return String::new();
    }
    if extension == "pdf" {
        if meta.len() > MAX_FILE_BYTES {
            return String::new();
        }
        return fs::read(path)
            .map(|bytes| truncate_chars(pdf::extract_pdf_text(&bytes)))
            .unwrap_or_default();
    }
    if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        return ocr
            .map(|engine| truncate_chars(engine.recognize(path)))
            .unwrap_or_default();
    }
    if OFFICE_EXTENSIONS.contains(&extension.as_str()) {
        if meta.len() > MAX_OFFICE_FILE_BYTES {
            return String::new();
        }
        return extract_office(path, &extension);
    }
    if TEXT_EXTENSIONS.contains(&extension.as_str()) {
        if meta.len() > MAX_FILE_BYTES {
            return String::new();
        }
        return extract_plain_text(path);
    }
    String::new()
}

fn extract_plain_text(path: &Path) -> String {
    let Ok(file) = fs::File::open(path) else {
        return String::new();
    };
    // UTF-8 每字符最多 4 字节；只读到上限，避免把超大文件整体读入内存。
    let limit = (MAX_CHARS * 4) as u64;
    let mut bytes = Vec::new();
    if file.take(limit).read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return String::new();
    }
    truncate_chars(String::from_utf8_lossy(&bytes).into_owned())
}

fn truncate_chars(text: String) -> String {
    if text.chars().count() <= MAX_CHARS {
        text
    } else {
        text.chars().take(MAX_CHARS).collect()
    }
}

fn extract_office(path: &Path, extension: &str) -> String {
    let Ok(file) = fs::File::open(path) else {
        return String::new();
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return String::new();
    };
    let mut out = String::new();
    match extension {
        "docx" => {
            if let Some(xml) = read_entry(&mut archive, "word/document.xml") {
                append_tag_text(&xml, "w:t", &mut out);
            }
        }
        "pptx" => {
            let mut slides: Vec<String> = archive
                .file_names()
                .filter(|name| name.starts_with("ppt/slides/slide") && name.ends_with(".xml"))
                .map(str::to_owned)
                .collect();
            slides.sort();
            for slide in slides {
                if out.chars().count() >= MAX_CHARS {
                    break;
                }
                if let Some(xml) = read_entry(&mut archive, &slide) {
                    append_tag_text(&xml, "a:t", &mut out);
                }
            }
        }
        "xlsx" => {
            if let Some(xml) = read_entry(&mut archive, "xl/sharedStrings.xml") {
                append_tag_text(&xml, "t", &mut out);
            }
            let mut sheets: Vec<String> = archive
                .file_names()
                .filter(|name| name.starts_with("xl/worksheets/") && name.ends_with(".xml"))
                .map(str::to_owned)
                .collect();
            sheets.sort();
            for sheet in sheets {
                if out.chars().count() >= MAX_CHARS {
                    break;
                }
                if let Some(xml) = read_entry(&mut archive, &sheet) {
                    append_tag_text(&xml, "t", &mut out);
                }
            }
        }
        _ => {}
    }
    truncate_chars(out)
}

fn read_entry(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let entry = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry
        .take((MAX_CHARS * 4) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// 按标签名收集 XML 文本节点（够搜索索引使用，不引入完整 XML 解析器）。
fn append_tag_text(xml: &str, tag: &str, out: &mut String) {
    let open_prefix = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut cursor = 0;
    while out.chars().count() < MAX_CHARS {
        let Some(rel) = xml[cursor..].find(&open_prefix) else {
            break;
        };
        let start = cursor + rel;
        let after_name = start + open_prefix.len();
        let next = xml[after_name..].chars().next();
        if !matches!(
            next,
            Some('>') | Some(' ') | Some('\t') | Some('\n') | Some('\r')
        ) {
            cursor = after_name;
            continue;
        }
        let Some(open_end_rel) = xml[start..].find('>') else {
            break;
        };
        let content_start = start + open_end_rel + 1;
        let Some(close_rel) = xml[content_start..].find(&close) else {
            break;
        };
        let content_end = content_start + close_rel;
        let raw = &xml[content_start..content_end];
        if !raw.is_empty() {
            out.push_str(&decode_xml_entities(raw));
            out.push('\n');
        }
        cursor = content_end + close.len();
    }
}

fn decode_xml_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..end];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                if let Ok(value) = u32::from_str_radix(&entity[2..], 16) {
                    if let Some(ch) = char::from_u32(value) {
                        out.push(ch);
                    }
                }
            }
            _ if entity.starts_with('#') => {
                if let Ok(value) = entity[1..].parse::<u32>() {
                    if let Some(ch) = char::from_u32(value) {
                        out.push(ch);
                    }
                }
            }
            _ => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_xml_entities() {
        assert_eq!(decode_xml_entities("a &amp; b &lt;c&gt;"), "a & b <c>");
    }

    #[test]
    fn collects_text_nodes() {
        let xml = r#"<w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t>World</w:t></w:r></w:p>"#;
        let mut out = String::new();
        append_tag_text(xml, "w:t", &mut out);
        assert_eq!(out.trim(), "Hello\nWorld");
    }
}

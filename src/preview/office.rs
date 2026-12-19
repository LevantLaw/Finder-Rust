//! Office 文档渲染：把 OOXML（docx / xlsx / pptx）与 ODF（odt / ods / odp）
//! 转成转义后的安全 HTML，供预览面板直接显示。

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::Reader;
use zip::ZipArchive;

const MAX_ROWS: usize = 500;
const MAX_COLS: usize = 60;

fn escape(text: &str) -> String {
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

trait HasLocalName {
    fn local_name_string(&self) -> String;
}

impl HasLocalName for quick_xml::events::BytesStart<'_> {
    fn local_name_string(&self) -> String {
        self.local_name().as_ref().to_owned()
    }
}

impl HasLocalName for quick_xml::events::BytesEnd<'_> {
    fn local_name_string(&self) -> String {
        self.local_name().as_ref().to_owned()
    }
}

fn local_name<T: HasLocalName>(e: &T) -> String {
    e.local_name_string()
}

fn attr(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    for attribute in e.attributes().flatten() {
        let name = attribute.key.as_ref();
        if name.eq_ignore_ascii_case(key) || name.ends_with(&format!(":{key}")) {
            return attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(|v| v.into_owned());
        }
    }
    None
}

fn entity_text(e: &quick_xml::events::BytesRef<'_>) -> String {
    let name: &str = e.as_ref();
    if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        return u32::from_str_radix(hex, 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_default();
    }
    if let Some(dec) = name.strip_prefix('#') {
        return dec
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_default();
    }
    match name {
        "amp" => "&".to_owned(),
        "lt" => "<".to_owned(),
        "gt" => ">".to_owned(),
        "quot" => "\"".to_owned(),
        "apos" => "'".to_owned(),
        _ => String::new(),
    }
}

fn read_entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut file = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn normalize_zip_path(base_dir: &str, target: &str) -> String {
    let target = target.trim_start_matches('/');
    let joined = if target.starts_with("xl/") {
        target.to_owned()
    } else {
        format!("{base_dir}/{target}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// 根据扩展名选择解析器；不是受支持的 Office 格式时返回 `None`。
pub fn render(extension: &str, bytes: &[u8]) -> Option<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
    match extension {
        "docx" | "docm" | "dotx" => render_docx(&mut archive),
        "xlsx" | "xlsm" | "xltx" => render_xlsx(&mut archive),
        "pptx" | "pptm" | "potx" | "ppsx" => render_pptx(&mut archive),
        "odt" | "ods" | "odp" => render_odf(&mut archive),
        _ => None,
    }
}

fn heading_tag(style: &str) -> &'static str {
    let lower = style.to_lowercase();
    if lower.contains("title") {
        return "h2";
    }
    if let Some(index) = lower.rfind(|c: char| c.is_ascii_digit()) {
        let level = lower[index..].chars().next().and_then(|c| c.to_digit(10));
        return match level {
            Some(1) => "h2",
            Some(_) => "h3",
            None => "p",
        };
    }
    if lower.contains("heading") {
        "h3"
    } else {
        "p"
    }
}

fn render_docx(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Option<String> {
    let xml = read_entry(archive, "word/document.xml")?;
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut paragraph_style = String::new();
    let mut in_text = false;
    let mut in_style = false;
    let mut cell_depth = 0usize;
    let mut cell_buffers: Vec<String> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "t" => in_text = true,
                "p" => {
                    paragraph.clear();
                    paragraph_style.clear();
                }
                "pStyle" => {
                    in_style = true;
                    if let Some(value) = attr(&e, "val") {
                        paragraph_style = value;
                    }
                }
                "tbl" => out.push_str("<table class=\"office-table\">"),
                "tr" => out.push_str("<tr>"),
                "tc" => {
                    cell_depth += 1;
                    cell_buffers.push(String::new());
                }
                "br" => paragraph.push_str("<br>"),
                "tab" => paragraph.push_str("&emsp;"),
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name(&e).as_str() {
                "pStyle" => {
                    if let Some(value) = attr(&e, "val") {
                        paragraph_style = value;
                    }
                }
                "br" => paragraph.push_str("<br>"),
                "tab" => paragraph.push_str("&emsp;"),
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if in_text {
                    paragraph.push_str(&escape(&e.xml10_content()));
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text {
                    paragraph.push_str(&escape(&entity_text(&e)));
                }
            }
            Ok(Event::CData(e)) => {
                if in_text {
                    paragraph.push_str(&escape(&e.xml10_content()));
                }
            }
            Ok(Event::End(e)) => match local_name(&e).as_str() {
                "t" => in_text = false,
                "pStyle" => in_style = false,
                "p" => {
                    let _ = in_style;
                    if cell_depth > 0 {
                        if let Some(buffer) = cell_buffers.last_mut() {
                            if !buffer.is_empty() {
                                buffer.push_str("<br>");
                            }
                            buffer.push_str(&paragraph);
                        }
                    } else if !paragraph.trim().is_empty() {
                        let tag = heading_tag(&paragraph_style);
                        out.push('<');
                        out.push_str(tag);
                        out.push('>');
                        out.push_str(&paragraph);
                        out.push_str("</");
                        out.push_str(tag);
                        out.push('>');
                    }
                    paragraph.clear();
                    paragraph_style.clear();
                }
                "tc" => {
                    let content = cell_buffers.pop().unwrap_or_default();
                    out.push_str("<td>");
                    out.push_str(&content);
                    out.push_str("</td>");
                    cell_depth = cell_depth.saturating_sub(1);
                }
                "tr" => out.push_str("</tr>"),
                "tbl" => out.push_str("</table>"),
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut strings = Vec::new();
    let mut current = String::new();
    let mut in_si = false;
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "si" => {
                    in_si = true;
                    current.clear();
                }
                "t" if in_si => in_text = true,
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if in_text {
                    current.push_str(&e.xml10_content());
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text {
                    current.push_str(&entity_text(&e));
                }
            }
            Ok(Event::End(e)) => match local_name(&e).as_str() {
                "t" => in_text = false,
                "si" => {
                    in_si = false;
                    strings.push(std::mem::take(&mut current));
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    strings
}

fn column_index(reference: &str) -> usize {
    let mut index = 0usize;
    for ch in reference.chars() {
        if ch.is_ascii_alphabetic() {
            index = index * 26 + (ch.to_ascii_uppercase() as usize - 'A' as usize + 1);
        } else {
            break;
        }
    }
    index.saturating_sub(1)
}

fn parse_sheet(xml: &str, shared: &[String]) -> Vec<BTreeMap<usize, String>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut rows: Vec<BTreeMap<usize, String>> = Vec::new();
    let mut row: BTreeMap<usize, String> = BTreeMap::new();
    let mut in_row = false;
    let mut cell_col = 0usize;
    let mut cell_type = String::new();
    let mut cell_value = String::new();
    let mut cell_inline = String::new();
    let mut in_value = false;
    let mut in_inline_text = false;
    let mut next_col = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "row" => {
                    in_row = true;
                    row.clear();
                    next_col = 0;
                }
                "c" => {
                    cell_type = attr(&e, "t").unwrap_or_default();
                    cell_value.clear();
                    cell_inline.clear();
                    cell_col = attr(&e, "r").map(|r| column_index(&r)).unwrap_or(next_col);
                    next_col = cell_col + 1;
                }
                "v" => in_value = true,
                "is" => {}
                "t" => in_inline_text = true,
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if local_name(&e).as_str() == "c" {
                    let col = attr(&e, "r").map(|r| column_index(&r)).unwrap_or(next_col);
                    next_col = col + 1;
                    row.insert(col, String::new());
                }
            }
            Ok(Event::Text(e)) => {
                if in_value {
                    cell_value.push_str(&e.xml10_content());
                } else if in_inline_text {
                    cell_inline.push_str(&e.xml10_content());
                }
            }
            Ok(Event::GeneralRef(e)) => {
                let text = entity_text(&e);
                if in_value {
                    cell_value.push_str(&text);
                } else if in_inline_text {
                    cell_inline.push_str(&text);
                }
            }
            Ok(Event::End(e)) => match local_name(&e).as_str() {
                "v" => in_value = false,
                "t" => in_inline_text = false,
                "c" => {
                    let value = match cell_type.as_str() {
                        "s" => cell_value
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|index| shared.get(index).cloned())
                            .unwrap_or_default(),
                        "inlineStr" => std::mem::take(&mut cell_inline),
                        "b" => {
                            if cell_value.trim() == "1" {
                                "TRUE".to_owned()
                            } else {
                                "FALSE".to_owned()
                            }
                        }
                        _ => std::mem::take(&mut cell_value),
                    };
                    if cell_col < MAX_COLS {
                        row.insert(cell_col, value);
                    }
                }
                "row" => {
                    if in_row && !row.is_empty() && rows.len() < MAX_ROWS {
                        rows.push(std::mem::take(&mut row));
                    }
                    in_row = false;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    rows
}

fn parse_workbook(xml: &str) -> Vec<(String, String)> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut sheets = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                if local_name(&e) == "sheet" {
                    let name = attr(&e, "name").unwrap_or_else(|| "Sheet".to_owned());
                    let id = attr(&e, "r:id")
                        .or_else(|| attr(&e, "id"))
                        .unwrap_or_default();
                    if !id.is_empty() {
                        sheets.push((name, id));
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    sheets
}

fn parse_relationships(xml: &str) -> BTreeMap<String, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut map = BTreeMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                if local_name(&e) == "Relationship" {
                    if let (Some(id), Some(target)) = (attr(&e, "Id"), attr(&e, "Target")) {
                        map.insert(id, target);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn render_xlsx(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Option<String> {
    let shared = read_entry(archive, "xl/sharedStrings.xml")
        .map(|xml| parse_shared_strings(&xml))
        .unwrap_or_default();
    let workbook = read_entry(archive, "xl/workbook.xml")?;
    let sheets = parse_workbook(&workbook);
    let rels = read_entry(archive, "xl/_rels/workbook.xml.rels")
        .map(|xml| parse_relationships(&xml))
        .unwrap_or_default();
    let mut out = String::new();
    let mut rendered = 0usize;
    for (index, (name, rel_id)) in sheets.iter().enumerate() {
        let target = rels
            .get(rel_id)
            .cloned()
            .unwrap_or_else(|| format!("worksheets/sheet{}.xml", index + 1));
        let path = normalize_zip_path("xl", &target);
        let Some(xml) = read_entry(archive, &path) else {
            continue;
        };
        let rows = parse_sheet(&xml, &shared);
        out.push_str("<section class=\"office-sheet\"><h3>");
        out.push_str(&escape(name));
        out.push_str("</h3><table class=\"office-table\">");
        for row in rows {
            out.push_str("<tr>");
            let max_col = row
                .keys()
                .next_back()
                .copied()
                .unwrap_or(0)
                .min(MAX_COLS - 1);
            for col in 0..=max_col {
                out.push_str("<td>");
                if let Some(value) = row.get(&col) {
                    out.push_str(&escape(value));
                }
                out.push_str("</td>");
            }
            out.push_str("</tr>");
        }
        out.push_str("</table></section>");
        rendered += 1;
    }
    (rendered > 0).then_some(out)
}

fn render_pptx(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Option<String> {
    let mut slides: Vec<(u32, String)> = archive
        .file_names()
        .filter_map(|name| {
            let stem = name
                .strip_prefix("ppt/slides/slide")?
                .strip_suffix(".xml")?;
            let number = stem.parse::<u32>().ok()?;
            Some((number, name.to_owned()))
        })
        .collect();
    slides.sort_by_key(|(number, _)| *number);
    if slides.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (number, name) in slides {
        let Some(xml) = read_entry(archive, &name) else {
            continue;
        };
        let paragraphs = parse_pptx_paragraphs(&xml);
        out.push_str("<section class=\"office-slide\"><h4>");
        out.push_str(&number.to_string());
        out.push_str("</h4>");
        for paragraph in paragraphs {
            if paragraph.trim().is_empty() {
                continue;
            }
            out.push_str("<p>");
            out.push_str(&escape(&paragraph));
            out.push_str("</p>");
        }
        out.push_str("</section>");
    }
    Some(out)
}

fn parse_pptx_paragraphs(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut in_paragraph = false;
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "p" => {
                    in_paragraph = true;
                    current.clear();
                }
                "t" if in_paragraph => in_text = true,
                "br" if in_paragraph => current.push('\n'),
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if local_name(&e) == "br" && in_paragraph {
                    current.push('\n');
                }
            }
            Ok(Event::Text(e)) => {
                if in_text {
                    current.push_str(&e.xml10_content());
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text {
                    current.push_str(&entity_text(&e));
                }
            }
            Ok(Event::End(e)) => match local_name(&e).as_str() {
                "t" => in_text = false,
                "p" if in_paragraph => {
                    in_paragraph = false;
                    paragraphs.push(std::mem::take(&mut current));
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    paragraphs
}

fn render_odf(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Option<String> {
    let xml = read_entry(archive, "content.xml")?;
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut in_paragraph = false;
    let mut paragraph_tag = "p";
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "p" => {
                    in_paragraph = true;
                    paragraph.clear();
                    paragraph_tag = "p";
                }
                "h" => {
                    in_paragraph = true;
                    paragraph.clear();
                    paragraph_tag = "h3";
                }
                "table" => out.push_str("<table class=\"office-table\">"),
                "table-row" => out.push_str("<tr>"),
                "table-cell" | "covered-table-cell" => out.push_str("<td>"),
                "page" => out.push_str("<section class=\"office-slide\">"),
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if local_name(&e) == "s" && in_paragraph {
                    paragraph.push(' ');
                }
            }
            Ok(Event::Text(e)) => {
                if in_paragraph {
                    paragraph.push_str(&escape(&e.xml10_content()));
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_paragraph {
                    paragraph.push_str(&escape(&entity_text(&e)));
                }
            }
            Ok(Event::End(e)) => match local_name(&e).as_str() {
                "p" | "h" if in_paragraph => {
                    in_paragraph = false;
                    if !paragraph.trim().is_empty() {
                        out.push('<');
                        out.push_str(paragraph_tag);
                        out.push('>');
                        out.push_str(&paragraph);
                        out.push_str("</");
                        out.push_str(paragraph_tag);
                        out.push('>');
                    }
                    paragraph.clear();
                }
                "table" => out.push_str("</table>"),
                "table-row" => out.push_str("</tr>"),
                "table-cell" | "covered-table-cell" => out.push_str("</td>"),
                "page" => out.push_str("</section>"),
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

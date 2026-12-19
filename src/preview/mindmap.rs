//! 思维导图只读解析：FreeMind (.mm)、OPML (.opml)、XMind (.xmind)。

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use contracts::{AppError, ErrorCode, MindNode, Mindmap, MindmapParser};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::Value;

use crate::zip::read_zip_entry;

pub struct MindmapService;

impl MindmapParser for MindmapService {
    fn parse(&self, path: &str) -> Result<Mindmap, AppError> {
        let file_path = Path::new(path);
        let extension = file_path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let map = match extension.as_str() {
            "mm" => parse_freemind(&read_text(file_path)?)?,
            "opml" => parse_opml(&read_text(file_path)?)?,
            "xmind" => parse_xmind(&fs::read(file_path)?)?,
            "mmap" => parse_mindmanager(&fs::read(file_path)?)?,
            "pos" => parse_processon(&read_text(file_path)?)?,
            other => {
                return Err(AppError::new(
                    ErrorCode::Unsupported,
                    format!("unsupported mindmap format: {other}"),
                ));
            }
        };
        Ok(Mindmap {
            title: map.title.clone(),
            root: map,
        })
    }
}

fn read_text(path: &Path) -> Result<String, AppError> {
    let bytes = fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidPath, message)
}

/// 通用 XML 嵌套节点解析：每个 `tag` 元素是一个节点，`attr` 属性是标题；
/// `title_tag` 子元素文本也可作为标题（XMind 用 `<title>`）。
fn parse_xml_tree(
    xml: &str,
    tag: &str,
    attr: &str,
    title_tag: Option<&str>,
    root_attr: Option<&str>,
) -> Result<MindNode, AppError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<(MindNode, bool)> = Vec::new();
    let mut root: Option<MindNode> = None;
    let mut extra_roots: Vec<MindNode> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let local = e.name();
                let local = local.as_ref();
                if local == tag {
                    let node = MindNode {
                        title: attr_value(&e, attr).unwrap_or_default(),
                        note: None,
                        children: Vec::new(),
                    };
                    stack.push((node, false));
                } else if Some(local) == title_tag {
                    if let Some(top) = stack.last_mut() {
                        top.1 = true;
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.name();
                if local.as_ref() == tag {
                    let node = MindNode {
                        title: attr_value(&e, attr).unwrap_or_default(),
                        note: None,
                        children: Vec::new(),
                    };
                    attach(&mut stack, &mut root, &mut extra_roots, node);
                }
            }
            Ok(Event::Text(e)) => {
                if let Some(top) = stack.last_mut() {
                    if top.1 {
                        top.0.title.push_str(&e.xml10_content());
                    }
                }
            }
            Ok(Event::End(e)) => {
                let local = e.name();
                let local = local.as_ref();
                if local == tag {
                    if let Some((node, _)) = stack.pop() {
                        attach(&mut stack, &mut root, &mut extra_roots, node);
                    }
                } else if Some(local) == title_tag {
                    if let Some(top) = stack.last_mut() {
                        top.1 = false;
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(invalid(format!("invalid xml: {err}"))),
            _ => {}
        }
    }
    let first = root.ok_or_else(|| invalid("mindmap has no root node"))?;
    if extra_roots.is_empty() {
        return Ok(first);
    }
    let mut children = vec![first];
    children.append(&mut extra_roots);
    Ok(MindNode {
        title: root_attr.unwrap_or("根").to_owned(),
        note: None,
        children,
    })
}

fn attach(
    stack: &mut [(MindNode, bool)],
    root: &mut Option<MindNode>,
    extra_roots: &mut Vec<MindNode>,
    node: MindNode,
) {
    match stack.last_mut() {
        Some(parent) => parent.0.children.push(node),
        None => {
            if root.is_none() {
                *root = Some(node);
            } else {
                extra_roots.push(node);
            }
        }
    }
}

fn attr_value(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    for attribute in e.attributes().flatten() {
        if attribute.key.as_ref().eq_ignore_ascii_case(key) {
            return attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(|v| v.into_owned());
        }
    }
    None
}

/// FreeMind：`<map><node TEXT="根"><node TEXT="子"/></node></map>`。
pub fn parse_freemind(xml: &str) -> Result<MindNode, AppError> {
    parse_xml_tree(xml, "node", "TEXT", None, None)
}

/// OPML：`<outline text="...">` 嵌套；多个顶层 outline 时加一个虚拟根。
pub fn parse_opml(xml: &str) -> Result<MindNode, AppError> {
    let mut node = parse_xml_tree(xml, "outline", "text", None, Some("大纲"))?;
    // OPML 的 outline 也可能用 title 属性而不是 text。
    if node.title.is_empty() {
        node.title = "大纲".to_owned();
    }
    Ok(node)
}

fn parse_xmind(bytes: &[u8]) -> Result<MindNode, AppError> {
    if let Some(json) = read_zip_entry(bytes, "content.json") {
        let text = String::from_utf8_lossy(&json);
        return parse_xmind_json(&text);
    }
    if let Some(xml) = read_zip_entry(bytes, "content.xml") {
        let text = String::from_utf8_lossy(&xml);
        return parse_xml_tree(&text, "topic", "title", Some("title"), None);
    }
    Err(invalid(
        "xmind archive has neither content.json nor content.xml",
    ))
}

/// XMind content.json：`[{ "rootTopic": { "title", "children": { "attached": [...] } } }]`。
pub fn parse_xmind_json(text: &str) -> Result<MindNode, AppError> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| invalid(format!("invalid xmind json: {e}")))?;
    let sheets = value
        .as_array()
        .ok_or_else(|| invalid("xmind json is not an array of sheets"))?;
    let sheet = sheets
        .first()
        .ok_or_else(|| invalid("xmind has no sheets"))?;
    let root = sheet
        .get("rootTopic")
        .ok_or_else(|| invalid("xmind sheet has no rootTopic"))?;
    Ok(topic_from_json(root))
}

fn topic_from_json(topic: &Value) -> MindNode {
    let title = topic
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("未命名")
        .to_owned();
    let note = topic
        .pointer("/notes/plain/content")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut children = Vec::new();
    if let Some(groups) = topic.get("children").and_then(Value::as_object) {
        for key in ["attached", "detached"] {
            if let Some(list) = groups.get(key).and_then(Value::as_array) {
                children.extend(list.iter().map(topic_from_json));
            }
        }
    }
    MindNode {
        title,
        note,
        children,
    }
}

/// MindManager：`.mmap` 是 ZIP，核心是 `Document.xml`：
/// `<Map><OneTopic><Topic><Text PlainText="标题"/><SubTopics><Topic>…`。
pub fn parse_mindmanager(bytes: &[u8]) -> Result<MindNode, AppError> {
    let xml = read_zip_entry(bytes, "Document.xml")
        .ok_or_else(|| invalid("mmap archive has no Document.xml"))?;
    let text = String::from_utf8_lossy(&xml);
    parse_mindmanager_xml(&text)
}

fn parse_mindmanager_xml(xml: &str) -> Result<MindNode, AppError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<MindNode> = Vec::new();
    let mut root: Option<MindNode> = None;
    let mut extra_roots: Vec<MindNode> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if e.name().as_ref() == "Topic" {
                    stack.push(MindNode {
                        title: String::new(),
                        note: None,
                        children: Vec::new(),
                    });
                } else if e.name().as_ref() == "Text" {
                    if let Some(top) = stack.last_mut() {
                        if top.title.is_empty() {
                            if let Some(title) = attr_value(&e, "PlainText") {
                                top.title = title;
                            }
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                if e.name().as_ref() == "Topic" {
                    let node = MindNode {
                        title: String::new(),
                        note: None,
                        children: Vec::new(),
                    };
                    attach_owned(&mut stack, &mut root, &mut extra_roots, node);
                } else if e.name().as_ref() == "Text" {
                    if let Some(top) = stack.last_mut() {
                        if top.title.is_empty() {
                            if let Some(title) = attr_value(&e, "PlainText") {
                                top.title = title;
                            }
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                if e.name().as_ref() == "Topic" {
                    if let Some(node) = stack.pop() {
                        attach_owned(&mut stack, &mut root, &mut extra_roots, node);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(invalid(format!("invalid mmap xml: {err}"))),
            _ => {}
        }
    }
    let first = root.ok_or_else(|| invalid("mmap has no topic"))?;
    if extra_roots.is_empty() {
        return Ok(first);
    }
    let mut children = vec![first];
    children.append(&mut extra_roots);
    Ok(MindNode {
        title: "根".to_owned(),
        note: None,
        children,
    })
}

fn attach_owned(
    stack: &mut [MindNode],
    root: &mut Option<MindNode>,
    extra_roots: &mut Vec<MindNode>,
    node: MindNode,
) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => {
            if root.is_none() {
                *root = Some(node);
            } else {
                extra_roots.push(node);
            }
        }
    }
}

/// ProcessOn（`.pos`）：容错的 JSON 结构，兼容嵌套包装、sheets 数组、树形 root 与扁平 id/parentId 列表。
pub fn parse_processon(text: &str) -> Result<MindNode, AppError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value =
        serde_json::from_str(text).map_err(|e| invalid(format!("invalid processon json: {e}")))?;
    processon_payload(&value, 0).ok_or_else(|| invalid("processon file has no mindmap tree"))
}

const PROCESSON_WRAPPERS: [&str; 9] = [
    "diagram",
    "definition",
    "content",
    "data",
    "mind",
    "mindmap",
    "json",
    "elements",
    "payload",
];
const PROCESSON_SHEETS: [&str; 4] = ["sheets", "pages", "diagrams", "canvases"];
const PROCESSON_ROOTS: [&str; 6] = [
    "root",
    "rootNode",
    "rootTopic",
    "topic",
    "center",
    "centralTopic",
];
const PROCESSON_CHILDREN: [&str; 5] = ["children", "childNodes", "topics", "branches", "nodes"];
const PROCESSON_FLAT: [&str; 4] = ["nodes", "elements", "items", "cells"];

fn processon_payload(payload: &Value, depth: usize) -> Option<MindNode> {
    if depth > 8 {
        return None;
    }
    let obj = payload.as_object()?;
    let metadata = obj.get("meta");
    let info = metadata.and_then(|m| m.get("diagramInfo"));
    let category = info
        .and_then(|i| i.get("category"))
        .or_else(|| obj.get("category"))
        .and_then(Value::as_str);
    let mut declared = false;
    if let Some(category) = category {
        let normalized = category.trim().to_lowercase();
        if !(normalized.starts_with("mind")) {
            return None;
        }
        declared = true;
    }
    if matches!(
        obj.get("type").and_then(Value::as_str),
        Some("flow" | "flowchart")
    ) {
        return None;
    }
    declared = declared
        || metadata
            .and_then(|m| m.get("type"))
            .and_then(Value::as_str)
            .is_some_and(|t| t.to_lowercase().contains("mind"))
        || obj.get("root").and_then(Value::as_bool) == Some(true);

    for key in PROCESSON_SHEETS {
        if let Some(list) = obj.get(key).and_then(Value::as_array) {
            if !list.is_empty() {
                return list
                    .iter()
                    .find_map(|sheet| processon_payload(sheet, depth + 1));
            }
        }
    }
    for key in PROCESSON_ROOTS {
        if let Some(root) = obj.get(key) {
            if root.is_object() && processon_is_tree(root, true) {
                return Some(processon_tree(root));
            }
        }
    }
    for key in PROCESSON_FLAT {
        if let Some(list) = obj.get(key).and_then(Value::as_array) {
            if let Some(node) = processon_flat(list, declared) {
                return Some(node);
            }
        }
    }
    if processon_is_tree(payload, declared) {
        return Some(processon_tree(payload));
    }
    for key in PROCESSON_WRAPPERS {
        let Some(nested) = obj.get(key) else { continue };
        match nested {
            Value::Object(_) | Value::Array(_) => {
                if let Some(node) = processon_payload(nested, depth + 1) {
                    return Some(node);
                }
            }
            Value::String(raw) => {
                let trimmed = raw.trim_start();
                if trimmed.starts_with('{') || trimmed.starts_with('[') {
                    if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                        if let Some(node) = processon_payload(&parsed, depth + 1) {
                            return Some(node);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn processon_is_tree(node: &Value, explicit_root: bool) -> bool {
    let Some(obj) = node.as_object() else {
        return false;
    };
    if obj.get("nodes").is_some_and(Value::is_array) {
        return false;
    }
    !processon_tree_children(node).is_empty()
        || (explicit_root && !processon_title(node).is_empty())
}

fn processon_tree_children(node: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    let Some(obj) = node.as_object() else {
        return out;
    };
    for key in PROCESSON_CHILDREN {
        if let Some(children) = obj.get(key) {
            match children {
                Value::Array(items) => out.extend(items.iter()),
                Value::Object(map) => {
                    for sub in ["attached", "detached", "children", "list"] {
                        if let Some(items) = map.get(sub).and_then(Value::as_array) {
                            out.extend(items.iter());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(left) = obj.get("leftChildren").and_then(Value::as_array) {
        out.extend(left.iter());
    }
    out
}

fn processon_tree(node: &Value) -> MindNode {
    MindNode {
        title: processon_title(node),
        note: None,
        children: processon_tree_children(node)
            .into_iter()
            .filter(|child| child.is_object())
            .map(processon_tree)
            .collect(),
    }
}

fn processon_flat(items: &[Value], declared: bool) -> Option<MindNode> {
    let mut nodes: HashMap<String, (&Value, Option<String>)> = HashMap::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        if obj.get("edge").and_then(Value::as_bool) == Some(true)
            || matches!(
                obj.get("type").and_then(Value::as_str),
                Some("edge" | "linker")
            )
            || obj.contains_key("source")
            || obj.contains_key("target")
            || obj.contains_key("sourceId")
            || obj.contains_key("targetId")
        {
            continue;
        }
        let Some(id) = processon_id(obj, &["id", "uuid", "key", "cellId"]) else {
            continue;
        };
        let parent = processon_id(obj, &["parentId", "parent", "pid", "pId"]);
        nodes.insert(id, (item, parent));
    }
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    let mut roots = Vec::new();
    for (id, (_, parent)) in &nodes {
        match parent {
            Some(parent) if nodes.contains_key(parent) => {
                children.entry(parent.clone()).or_default().push(id.clone());
            }
            _ => roots.push(id.clone()),
        }
    }
    if roots.is_empty() || (!declared && (roots.len() != 1 || children.is_empty())) {
        return None;
    }
    let mut visited = 0usize;
    let mut built: Vec<MindNode> = roots
        .iter()
        .filter_map(|id| processon_flat_build(id, &nodes, &children, &mut visited, 0))
        .collect();
    if visited != nodes.len() || built.is_empty() {
        return None;
    }
    if built.len() == 1 {
        built.pop()
    } else {
        Some(MindNode {
            title: "根".to_owned(),
            note: None,
            children: built,
        })
    }
}

fn processon_flat_build(
    id: &str,
    nodes: &HashMap<String, (&Value, Option<String>)>,
    children: &HashMap<String, Vec<String>>,
    visited: &mut usize,
    depth: usize,
) -> Option<MindNode> {
    if depth > 256 || *visited >= nodes.len().saturating_mul(2).max(1) {
        return None;
    }
    *visited += 1;
    let (item, _) = nodes.get(id)?;
    let mut kids = Vec::new();
    if let Some(branch) = children.get(id) {
        for child in branch {
            kids.push(processon_flat_build(
                child,
                nodes,
                children,
                visited,
                depth + 1,
            )?);
        }
    }
    Some(MindNode {
        title: processon_title(item),
        note: None,
        children: kids,
    })
}

fn processon_id(obj: &serde_json::Map<String, Value>, names: &[&str]) -> Option<String> {
    for name in names {
        match obj.get(*name) {
            Some(Value::Number(n)) => return Some(n.to_string()),
            Some(Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            _ => {}
        }
    }
    None
}

fn processon_title(node: &Value) -> String {
    let Some(obj) = node.as_object() else {
        return String::new();
    };
    let data = obj.get("data").and_then(Value::as_object);
    let raw = ["title", "text", "label", "value", "name"]
        .iter()
        .find_map(|key| obj.get(*key).and_then(Value::as_str))
        .or_else(|| {
            data.and_then(|d| {
                ["title", "text", "label"]
                    .iter()
                    .find_map(|key| d.get(*key).and_then(Value::as_str))
            })
        })
        .unwrap_or("");
    clean_html_text(raw)
}

fn clean_html_text(raw: &str) -> String {
    let mut with_breaks = String::with_capacity(raw.len());
    let lower = raw.to_lowercase();
    let mut i = 0;
    while i < raw.len() {
        if raw[i..].starts_with('<') {
            if let Some(end) = raw[i..].find('>') {
                let tag = &lower[i..i + end + 1];
                if tag.starts_with("<br")
                    || tag.starts_with("</p")
                    || tag.starts_with("</div")
                    || tag.starts_with("</li")
                {
                    with_breaks.push('\n');
                }
                i += end + 1;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        with_breaks.push(ch);
        i += ch.len_utf8();
    }
    with_breaks
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .trim()
        .to_owned()
}

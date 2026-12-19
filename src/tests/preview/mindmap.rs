use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{MindNode, MindmapParser};
use preview::mindmap::{parse_freemind, parse_opml, parse_xmind_json};
use preview::MindmapService;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("preview-mindmap-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn node(title: &str, children: Vec<MindNode>) -> MindNode {
    MindNode {
        title: title.to_owned(),
        note: None,
        children,
    }
}

/// 最小 ZIP（仅存储、CRC 填 0；本项目读取器不校验 CRC）。
fn stored_zip(name: &str, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let name = name.as_bytes();
    let size = content.len() as u32;
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(content);
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(name);
    let cd_size = out.len() as u32 - cd_offset;
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn freemind_parses_nested_nodes() {
    let xml = r#"<map version="1.0.1"><node TEXT="根"><node TEXT="子一"><node TEXT="孙"/></node><node TEXT="子二"/></node></map>"#;
    let root = parse_freemind(xml).unwrap();
    assert_eq!(
        root,
        node(
            "根",
            vec![node("子一", vec![node("孙", vec![])]), node("子二", vec![])]
        )
    );
}

#[test]
fn opml_parses_outline_tree() {
    let xml = r#"<opml version="2.0"><head><title>t</title></head><body><outline text="项目"><outline text="任务 A"/><outline text="任务 B"/></outline></body></opml>"#;
    let root = parse_opml(xml).unwrap();
    assert_eq!(
        root,
        node("项目", vec![node("任务 A", vec![]), node("任务 B", vec![])])
    );
}

#[test]
fn xmind_json_reads_titles_notes_and_children() {
    let json = r#"[{"title":"Sheet 1","rootTopic":{"title":"中心","notes":{"plain":{"content":"备注"}},"children":{"attached":[{"title":"分支一","children":{"attached":[{"title":"叶子"}]}},{"title":"分支二"}]}}}]"#;
    let root = parse_xmind_json(json).unwrap();
    assert_eq!(root.title, "中心");
    assert_eq!(root.note.as_deref(), Some("备注"));
    assert_eq!(root.children.len(), 2);
    assert_eq!(root.children[0].children[0].title, "叶子");
}

#[test]
fn service_reads_xmind_archive_and_rejects_unknown_extension() {
    let dir = TempDir::new("xmind");
    let json = r#"[{"rootTopic":{"title":"导图","children":{"attached":[{"title":"A"}]}}}]"#;
    let path = dir.path().join("plan.xmind");
    fs::write(&path, stored_zip("content.json", json.as_bytes())).unwrap();

    let map = MindmapService.parse(path.to_str().unwrap()).unwrap();
    assert_eq!(map.title, "导图");
    assert_eq!(map.root.children[0].title, "A");

    let bad = dir.path().join("plan.xyz");
    fs::write(&bad, b"x").unwrap();
    assert!(MindmapService.parse(bad.to_str().unwrap()).is_err());
}

#[test]
fn service_reads_xmind_xml_archive() {
    let dir = TempDir::new("xmind-xml");
    let xml = r#"<xmap-content><sheet><topic><title>根节点</title><children><topics type="attached"><topic><title>子</title></topic></topics></children></topic></sheet></xmap-content>"#;
    let path = dir.path().join("sample.xmind");
    fs::write(&path, stored_zip("content.xml", xml.as_bytes())).unwrap();

    let map = MindmapService.parse(path.to_str().unwrap()).unwrap();
    assert_eq!(map.root.title, "根节点");
    assert_eq!(map.root.children[0].title, "子");
}

#[test]
fn mindmanager_mmap_reads_topics_and_plain_text() {
    let dir = TempDir::new("mmap");
    let xml = r#"<Map><OneTopic><Topic><Text PlainText="中心主题"/><SubTopics><Topic><Text PlainText="分支一"/><SubTopics><Topic><Text PlainText="叶子"/></Topic></SubTopics></Topic><Topic><Text PlainText="分支二"/></Topic></SubTopics></Topic></OneTopic></Map>"#;
    let path = dir.path().join("plan.mmap");
    fs::write(&path, stored_zip("Document.xml", xml.as_bytes())).unwrap();

    let map = MindmapService.parse(path.to_str().unwrap()).unwrap();
    assert_eq!(map.root.title, "中心主题");
    assert_eq!(map.root.children.len(), 2);
    assert_eq!(map.root.children[0].children[0].title, "叶子");
}

#[test]
fn processon_reads_sheet_wrapper_and_flat_list() {
    let dir = TempDir::new("pos");
    let wrapped = r#"{"sheets":[{"title":"图","root":{"text":"中心","children":[{"text":"A"},{"text":"B<br>换行"}]}}]}"#;
    let path = dir.path().join("a.pos");
    fs::write(&path, wrapped).unwrap();
    let map = MindmapService.parse(path.to_str().unwrap()).unwrap();
    assert_eq!(map.root.title, "中心");
    assert_eq!(map.root.children[1].title, "B\n换行");

    let flat = r#"{"meta":{"type":"mindmap"},"nodes":[{"id":"r","text":"根"},{"id":"c1","parentId":"r","text":"子一"},{"id":"c2","parentId":"r","text":"子二"},{"id":"e","source":"r","target":"c1"}]}"#;
    let path = dir.path().join("b.pos");
    fs::write(&path, flat).unwrap();
    let map = MindmapService.parse(path.to_str().unwrap()).unwrap();
    assert_eq!(map.root.title, "根");
    assert_eq!(map.root.children.len(), 2);

    let flow = r#"{"type":"flowchart","root":{"text":"流程"}}"#;
    let path = dir.path().join("c.pos");
    fs::write(&path, flow).unwrap();
    assert!(MindmapService.parse(path.to_str().unwrap()).is_err());
}

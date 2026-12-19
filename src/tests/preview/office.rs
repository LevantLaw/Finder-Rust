use std::io::{Cursor, Write};

use contracts::{PreviewKind, Previewer};
use preview::office::render;
use preview::PreviewService;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn zip_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for (name, content) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn docx_renders_headings_paragraphs_and_tables() {
    let xml = r#"<?xml version="1.0"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>标题 &amp; 说明</w:t></w:r></w:p>
<w:p><w:r><w:t>正文</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
    let bytes = zip_bytes(&[("word/document.xml", xml)]);
    let html = render("docx", &bytes).unwrap();
    assert!(html.contains("<h2>标题 &amp; 说明</h2>"));
    assert!(html.contains("<p>正文</p>"));
    assert!(html.contains("<table class=\"office-table\"><tr><td>A1</td><td>B1</td></tr></table>"));
}

#[test]
fn xlsx_renders_shared_strings_and_cells() {
    let shared = r#"<sst><si><t>名称</t></si><si><t>数量</t></si></sst>"#;
    let workbook =
        r#"<workbook><sheets><sheet name="库存" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let rels = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#;
    let sheet = r#"<worksheet><sheetData>
<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>苹果</t></is></c><c r="B2"><v>12</v></c></row>
</sheetData></worksheet>"#;
    let bytes = zip_bytes(&[
        ("xl/sharedStrings.xml", shared),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/worksheets/sheet1.xml", sheet),
    ]);
    let html = render("xlsx", &bytes).unwrap();
    assert!(html.contains("<h3>库存</h3>"));
    assert!(html.contains("<tr><td>名称</td><td>数量</td></tr>"));
    assert!(html.contains("<tr><td>苹果</td><td>12</td></tr>"));
}

#[test]
fn pptx_renders_slide_paragraphs_in_order() {
    let slide1 = r#"<p:sld><p:cSld><p:spTree><p:sp><p:txBody>
<p:bodyPr/><a:p><a:r><a:t>第一页</a:t></a:r></a:p>
</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
    let slide2 = r#"<p:sld><p:cSld><p:spTree><p:sp><p:txBody>
<a:p><a:r><a:t>第二页 &lt;重点&gt;</a:t></a:r></a:p>
</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
    let bytes = zip_bytes(&[
        ("ppt/slides/slide10.xml", slide2),
        ("ppt/slides/slide2.xml", slide1),
    ]);
    let html = render("pptx", &bytes).unwrap();
    assert!(html.find("第一页").unwrap() < html.find("第二页").unwrap());
    assert!(html.contains("第二页 &lt;重点&gt;"));
}

#[test]
fn odt_renders_paragraphs() {
    let xml = r#"<office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text>
<text:h>标题</text:h><text:p>正文</text:p>
</office:text></office:body></office:document-content>"#;
    let bytes = zip_bytes(&[("content.xml", xml)]);
    let html = render("odt", &bytes).unwrap();
    assert!(html.contains("<h3>标题</h3>"));
    assert!(html.contains("<p>正文</p>"));
}

#[test]
fn preview_service_classifies_office_mindmap_and_quicklook() {
    let root = std::env::temp_dir().join(format!("preview-office-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let docx = root.join("a.docx");
    let docx_xml = r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>hello</w:t></w:r></w:p></w:body></w:document>"#;
    std::fs::write(&docx, zip_bytes(&[("word/document.xml", docx_xml)])).unwrap();
    let mm = root.join("map.mm");
    std::fs::write(
        &mm,
        r#"<map><node TEXT="根"><node TEXT="子"/></node></map>"#,
    )
    .unwrap();
    let doc = root.join("sample.doc");
    std::fs::write(&doc, b"sample").unwrap();

    let service = PreviewService;
    let office = service.preview(docx.to_str().unwrap()).unwrap();
    assert_eq!(office.kind, PreviewKind::Office);
    assert!(office.html.unwrap().contains("<p>hello</p>"));

    let map = service.preview(mm.to_str().unwrap()).unwrap();
    assert_eq!(map.kind, PreviewKind::Mindmap);
    assert_eq!(map.mindmap.unwrap().title, "根");

    let quicklook = service.preview(doc.to_str().unwrap()).unwrap();
    assert_eq!(quicklook.kind, PreviewKind::QuickLook);

    std::fs::remove_dir_all(&root).ok();
}

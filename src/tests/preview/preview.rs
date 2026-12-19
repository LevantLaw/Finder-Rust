use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{DiffLineKind, PreviewKind, Previewer};
use preview::{diff_lines, parse_unified_diff, render_markdown, PreviewService};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("preview-{tag}-{nanos}"));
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

#[test]
fn markdown_renders_blocks_and_escapes_html() {
    let html = render_markdown(
        "# 标题\n\n普通 **粗体** 和 `code` <script>\n\n- 一\n- 二\n\n```rust\nfn main() {}\n```\n",
    );
    assert!(html.contains("<h1>标题</h1>"));
    assert!(html.contains("<strong>粗体</strong>"));
    assert!(html.contains("<code>code</code>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("<li>一</li>"));
    assert!(html.contains("<pre><code>fn main() {}\n</code></pre>"));
}

#[test]
fn markdown_links_only_allow_safe_schemes() {
    let html = render_markdown("[ok](https://example.com) [bad](javascript:alert(1))");
    assert!(html.contains("<a href=\"https://example.com\">ok</a>"));
    assert!(!html.contains("href=\"javascript"));
}

#[test]
fn preview_classifies_and_reads_files() {
    let root = TempDir::new("files");
    let md = root.path().join("readme.md");
    fs::write(&md, "# hi").unwrap();
    let png = root.path().join("a.png");
    fs::write(&png, b"not really png").unwrap();
    let bin = root.path().join("x.txt");
    fs::write(&bin, [0u8, 1, 2, 3]).unwrap();

    let service = PreviewService;
    let md_content = service.preview(md.to_str().unwrap()).unwrap();
    assert_eq!(md_content.kind, PreviewKind::Markdown);
    assert_eq!(md_content.html.as_deref(), Some("<h1>hi</h1>\n"));

    let png_content = service.preview(png.to_str().unwrap()).unwrap();
    assert_eq!(png_content.kind, PreviewKind::Image);
    assert!(png_content.html.is_none() && png_content.text.is_none());

    let bin_content = service.preview(bin.to_str().unwrap()).unwrap();
    assert_eq!(bin_content.kind, PreviewKind::Unsupported);
}

#[test]
fn diff_parser_and_generator_agree() {
    let patch = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n";
    let parsed = parse_unified_diff(patch);
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].kind, DiffLineKind::Context);
    assert_eq!(parsed[1].kind, DiffLineKind::Remove);
    assert_eq!(parsed[1].old_no, Some(2));
    assert_eq!(parsed[2].kind, DiffLineKind::Add);
    assert_eq!(parsed[2].new_no, Some(2));

    let generated = diff_lines("a\nb\nc\n", "a\nx\nc\n");
    let kinds: Vec<_> = generated.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        [
            DiffLineKind::Context,
            DiffLineKind::Remove,
            DiffLineKind::Add,
            DiffLineKind::Context
        ]
    );
}

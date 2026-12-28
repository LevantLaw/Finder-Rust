//! S6a 集成测试：预览面板（Markdown/文本/图片/思维导图）与信息面板的字段、多选汇总与哈希。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::accesskit::Toggled;
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::{tr, tr0};
use finder_desktop::state::PanelMode;
use finder_desktop::ui::FinderApp;

/// 1×1 红色像素的合法 PNG（zlib 校验和正确，cpui 能解码）。
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x56, 0xC7, 0x2F, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Fixture {
    root: PathBuf,
    db_root: PathBuf,
    previous_home: Option<OsString>,
    previous_db: Option<OsString>,
    previous_thumbs: Option<OsString>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("finder-desktop-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-desktop-{name}-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&db_root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&db_root).unwrap();
        // 导航会解析成真实路径；临时目录可能位于 /tmp 符号链接下，先规范化。
        let root = std::fs::canonicalize(&root).unwrap();
        let db_root = std::fs::canonicalize(&db_root).unwrap();
        let previous_home = std::env::var_os("HOME");
        let previous_db = std::env::var_os("FINDER_RUST_DB_PATH");
        let previous_thumbs = std::env::var_os("FINDER_RUST_THUMBNAIL_CACHE");
        std::env::set_var("HOME", &root);
        std::env::set_var("FINDER_RUST_DB_PATH", db_root.join("index.db"));
        std::env::set_var("FINDER_RUST_THUMBNAIL_CACHE", db_root.join("thumbnails"));
        Self {
            root,
            db_root,
            previous_home,
            previous_db,
            previous_thumbs,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(home) = self.previous_home.take() {
            std::env::set_var("HOME", home);
        }
        if let Some(db) = self.previous_db.take() {
            std::env::set_var("FINDER_RUST_DB_PATH", db);
        }
        if let Some(thumbs) = self.previous_thumbs.take() {
            std::env::set_var("FINDER_RUST_THUMBNAIL_CACHE", thumbs);
        } else {
            std::env::remove_var("FINDER_RUST_THUMBNAIL_CACHE");
        }
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.db_root);
    }
}

fn label_names(harness: &Harness<FinderApp>) -> Vec<String> {
    harness
        .all(Role::Label)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

fn wait_for<F>(harness: &mut Harness<FinderApp>, what: &str, check: F)
where
    F: Fn(&Harness<FinderApp>) -> bool,
{
    for _ in 0..350 {
        harness.frame();
        if check(harness) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let labels: Vec<String> = harness
        .all(Role::Label)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    let buttons: Vec<String> = harness
        .all(Role::Button)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    panic!("timed out waiting for {what}; labels shown: {labels:?}; buttons: {buttons:?}");
}

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("a.txt"), b"hello world").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"second file").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    (fixture, harness)
}

#[test]
fn preview_panel_shows_markdown_heading() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s6-preview-md");
    std::fs::write(
        fixture.root.join("note.md"),
        "# Welcome\n\nSome paragraph text.\n",
    )
    .unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "note.md").is_some()
    });

    harness.click(Role::Label, "note.md");
    harness.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
    wait_for(&mut harness, "markdown heading", |harness| {
        // 标题按级别映射到 Heading 角色（不再是普通 Label）。
        harness.app.side_panel_visible() && harness.find(Role::Heading, "Welcome").is_some()
    });
}

#[test]
fn preview_panel_shows_plain_text() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-preview-text");

    harness.click(Role::Label, "a.txt");
    harness.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
    wait_for(&mut harness, "mono text preview", |harness| {
        harness.app.side_panel_visible() && harness.find(Role::Label, "hello world").is_some()
    });
    let _ = fixture;
}

#[test]
fn preview_panel_image_placeholder_and_close() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-preview-image");
    // 最小 PNG（1×1 透明像素），预览面板应显示占位或缩略图而不 panic。
    let png: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x62, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(fixture.root.join("pic.png"), png).unwrap();
    // 目录监听刷新后 pic.png 才出现在列表里。
    wait_for(&mut harness, "pic.png listed", |harness| {
        harness.find(Role::Label, "pic.png").is_some()
    });
    harness.click(Role::Label, "pic.png");
    harness.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
    wait_for(&mut harness, "image preview opens", |harness| {
        harness.app.side_panel_visible()
    });
    // 关闭面板。
    harness.click(Role::Button, &tr0("info-close"));
    wait_for(&mut harness, "panel closed", |harness| {
        !harness.app.side_panel_visible()
    });
}

#[test]
fn info_panel_shows_entry_fields() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6-info-fields");

    harness.click(Role::Label, "a.txt");
    harness.shortcut(cpui::Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "info panel fields", |harness| {
        harness.app.side_panel_visible()
            // 字段标签是 description list 的 Term 角色。
            && harness.find(Role::Term, &tr0("info-kind")).is_some()
            && harness.find(Role::Term, &tr0("info-size")).is_some()
            && harness.find(Role::Term, &tr0("info-path")).is_some()
    });
    // 种类与大小文案来自纯逻辑模块（纯文本 → 文件）。
    let labels = label_names(&harness);
    assert!(
        labels.iter().any(|name| name == "file"),
        "labels: {labels:?}"
    );
    assert!(
        labels.iter().any(|name| name == "11 B"),
        "labels: {labels:?}"
    );
}

#[test]
fn info_panel_open_keeps_file_context_menu() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6-info-context-menu");

    // 按用户实际路径先用右键「Get info」打开面板，再右键另一个文件。
    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "Get info entry", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.357")).is_some()
    });
    harness.click(Role::MenuItem, &tr0("ui.357"));
    wait_for(&mut harness, "info panel opens", |harness| {
        harness.app.side_panel_visible() && harness.app.side_panel_mode() == Some(PanelMode::Info)
    });
    // 面板打开后，选中的文件名在窗格和面板各出现一次；取屏幕最左侧的窗格行。
    let row = harness
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("b.txt"))
        .min_by(|left, right| left.rect().x.total_cmp(&right.rect().x))
        .expect("file row")
        .rect();
    harness.secondary_click_at((row.x + row.w * 0.5, row.y + row.h * 0.5));
    harness.frame();
    harness.frame();

    assert!(
        harness.find(Role::MenuItem, &tr0("ui.357")).is_some(),
        "Get info missing from context menu with info panel open"
    );
    assert!(
        harness.find(Role::MenuItem, &tr0("ui.180")).is_some(),
        "Open with missing from context menu with info panel open"
    );
}

#[test]
fn info_panel_multi_select_summary() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-multi");

    harness.click(Role::Label, "a.txt");
    harness.hold_command(true);
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    harness.shortcut(cpui::Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "selection summary", |harness| {
        harness.app.side_panel_visible()
            // 多选汇总标签（"2 selected · 22 B"），总大小 11+11=22 B。
            && label_names(harness)
                .iter()
                .any(|name| name.starts_with("2 selected") && name.contains("22 B"))
    });
    let _ = fixture;
}

#[test]
fn info_panel_hash_on_demand() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s6-info-hash");
    std::fs::write(fixture.root.join("a.txt"), b"hello world").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"second file").unwrap();
    // 更高的窗口让信息面板的 SHA-256 区块完整可见，无需滚动。
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 1000.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    harness.click(Role::Label, "a.txt");
    harness.shortcut(cpui::Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "info panel fields", |harness| {
        harness.app.side_panel_visible()
    });
    harness.click(Role::Button, &tr0("ui-577"));
    wait_for(&mut harness, "sha-256 computed", |harness| {
        harness.app.info_hash_for_selected().is_some()
    });
    let hash = harness.app.info_hash_for_selected().unwrap();
    assert_eq!(hash.len(), 64, "sha-256 hex is 64 chars: {hash}");
    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn info_panel_directory_target_shows_current_directory() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-dir");
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();

    // 无选区打开信息面板：目标回退到当前目录。
    harness.shortcut(cpui::Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "info panel no selection", |harness| {
        harness.app.side_panel_visible()
    });
    harness.frame();
    assert_eq!(
        harness.app.info_target(),
        Some(fixture.root.to_string_lossy().into_owned())
    );
    // 预览面板无选区时不设目标。
    harness.click(Role::Button, &tr0("info-close"));
    wait_for(&mut harness, "panel closed", |harness| {
        !harness.app.side_panel_visible()
    });
}

#[test]
fn side_panel_modes_switch_exclusively() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6-modes");

    harness.click(Role::Label, "a.txt");
    harness.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
    wait_for(&mut harness, "preview opens", |harness| {
        harness.app.side_panel_visible()
            && harness.app.side_panel_mode() == Some(PanelMode::Preview)
    });
    harness.shortcut(cpui::Shortcut::parse("cmd-i").unwrap());
    harness.frame();
    harness.frame();
    assert_eq!(harness.app.side_panel_mode(), Some(PanelMode::Info));
    // 再按一次 cmd-i 关闭。
    harness.shortcut(cpui::Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "panel closed", |harness| {
        !harness.app.side_panel_visible()
    });
}

#[test]
fn opening_info_panel_keeps_list_scroll_position() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s6-info-scroll");
    for index in 0..120 {
        std::fs::write(fixture.root.join(format!("file-{index:03}.txt")), b"x").unwrap();
    }
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "file-000.txt").is_some()
    });
    for _ in 0..12 {
        harness.scroll_at((600.0, 420.0), 0.0, 240.0);
        if harness.find(Role::Label, "file-000.txt").is_none() {
            break;
        }
    }
    assert!(
        harness.find(Role::Label, "file-000.txt").is_none(),
        "list should scroll past the first row"
    );
    let visible = harness
        .all(Role::Label)
        .into_iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .find(|name| name.starts_with("file-") && name.ends_with(".txt"))
        .expect("a visible file row");
    harness.click(Role::Label, &visible);
    harness.frame();
    assert_eq!(harness.app.pane(0).selected_paths.len(), 1);

    // 点工具条「简介」按钮打开信息面板：列表不应跳回顶部。
    harness.click(Role::Button, &tr0("toolbar-infoPanel"));
    wait_for(&mut harness, "info panel opens", |harness| {
        harness.app.side_panel_visible() && harness.app.side_panel_mode() == Some(PanelMode::Info)
    });
    harness.frame();
    assert!(
        harness.find(Role::Label, "file-000.txt").is_none(),
        "list jumped back to top after clicking Get Info"
    );

    // 关闭后按 cmd+i 重新打开：列表仍停在原处。
    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "info panel closes", |harness| {
        !harness.app.side_panel_visible()
    });
    harness.frame();
    assert!(
        harness.find(Role::Label, "file-000.txt").is_none(),
        "list jumped back to top after closing the info panel"
    );
    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "info panel reopens", |harness| {
        harness.app.side_panel_visible() && harness.app.side_panel_mode() == Some(PanelMode::Info)
    });
    harness.frame();
    assert!(
        harness.find(Role::Label, "file-000.txt").is_none(),
        "list jumped back to top after opening the info panel with cmd-i"
    );
}

// ---------- 以下用例覆盖 S6a 复核缺陷 ----------

fn png_bytes() -> &'static [u8] {
    PNG_1X1
}

/// 预置缩略图缓存文件，让图片预览不必依赖 sips/qlmanage 在测试环境里的行为。
fn seed_thumbnail_cache(png_path: &std::path::Path, bytes: &[u8]) {
    let cache_dir = std::path::PathBuf::from(
        std::env::var_os("FINDER_RUST_THUMBNAIL_CACHE").expect("thumbnail cache env"),
    );
    std::fs::create_dir_all(&cache_dir).unwrap();
    let meta = std::fs::metadata(png_path).unwrap();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = png_path.to_string_lossy().into_owned();
    // 与 fs-core/thumbnails.rs 的 cache_info 保持一致：image-v3、1600 像素。
    let key = format!("image-v3:{path}:{mtime}:{}:1600", meta.len());
    fn fnv1a(value: &str, seed: u64) -> u64 {
        let mut hash = seed;
        for byte in value.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }
    let file_name = format!(
        "{:016x}{:016x}.png",
        fnv1a(&key, 0xcbf29ce484222325),
        fnv1a(&key, 0x84222325cbf29ce4)
    );
    std::fs::write(cache_dir.join(file_name), bytes).unwrap();
}

fn open_info_for(harness: &mut Harness<FinderApp>, name: &str) {
    harness.click(Role::Label, name);
    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    wait_for(harness, "info panel opens", |harness| {
        harness.app.side_panel_visible() && harness.app.side_panel_mode() == Some(PanelMode::Info)
    });
}

fn open_preview_for(harness: &mut Harness<FinderApp>, name: &str) {
    harness.click(Role::Label, name);
    if harness.app.side_panel_mode() != Some(PanelMode::Preview) {
        harness.shortcut(Shortcut::parse("cmd-shift-p").unwrap());
    }
    wait_for(harness, "preview panel opens", |harness| {
        harness.app.side_panel_visible()
            && harness.app.side_panel_mode() == Some(PanelMode::Preview)
    });
}

/// 标签下拉里每个已选标签的清除按钮，无障碍描述就是标签名。
fn chip_close(harness: &Harness<FinderApp>, tag: &str) -> Option<cpui_test::Element> {
    harness
        .all(Role::Button)
        .into_iter()
        .find(|element| element.node.description() == Some(tag))
}

#[test]
fn info_panel_tags_and_rating_render() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-tags-render");
    let path = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();
    let tag = services.create_tag("Work".into(), None).unwrap();
    services
        .set_file_tags(path.clone(), vec![tag.id.clone()])
        .unwrap();
    services.set_rating(path, 3).unwrap();

    open_info_for(&mut harness, "a.txt");
    // 标签与评分各自走 UiSlot::InfoTags 槽位，后台结果应渲染到面板。
    wait_for(&mut harness, "tag badge and star rating", |harness| {
        harness.app.info_tags() == vec!["Work".to_owned()]
            && harness.app.info_rating() == 3
            && chip_close(harness, "Work").is_some()
    });
    let stars: Vec<_> = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("★"))
        .collect();
    assert_eq!(stars.len(), 5, "five star toggles are rendered");
    assert_eq!(
        stars[2].node.toggled(),
        Some(Toggled::True),
        "3rd star pressed"
    );
    assert_eq!(
        stars[3].node.toggled(),
        Some(Toggled::False),
        "4th star not pressed"
    );
    // 删除入口存在：每个标签带一个清除按钮，按钮的描述就是标签名。
    assert!(
        chip_close(&harness, "Work").is_some(),
        "tag chip should expose a clear button described by the tag name"
    );
}

#[test]
fn info_panel_tag_add_refreshes_and_delete_writes_back() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-tag-edit");
    let path = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();

    open_info_for(&mut harness, "a.txt");
    let placeholder = tr0("ui-582");
    wait_for(&mut harness, "tag input", |harness| {
        harness.find(Role::ComboBox, &placeholder).is_some()
    });
    harness.click(Role::ComboBox, &placeholder);
    harness.type_text("Urgent");
    harness.key(Key::Enter);
    // 写入后应重新读取标签；界面出现徽章。
    wait_for(&mut harness, "added tag rendered", |harness| {
        harness.app.info_tags() == vec!["Urgent".to_owned()]
            && chip_close(harness, "Urgent").is_some()
    });
    let stored = services.tags_for(path.clone()).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Urgent");

    // 连续添加第二个标签：提交基于最新的 info.tags，不能覆盖掉第一个。
    harness.click(Role::ComboBox, &placeholder);
    harness.type_text("Review");
    harness.key(Key::Enter);
    wait_for(&mut harness, "second tag rendered", |harness| {
        let tags = harness.app.info_tags();
        tags.len() == 2 && tags.contains(&"Review".to_owned())
    });
    let stored = services.tags_for(path.clone()).unwrap();
    let mut names: Vec<String> = stored.iter().map(|tag| tag.name.clone()).collect();
    names.sort();
    assert_eq!(names, vec!["Review".to_owned(), "Urgent".to_owned()]);

    // 点 Urgent 徽章的关闭按钮：写回剩余标签并刷新。
    let closer = chip_close(&harness, "Urgent").expect("Urgent tag clear button");
    harness.click_at(closer.center());
    wait_for(&mut harness, "tag removed", |harness| {
        harness.app.info_tags() == vec!["Review".to_owned()]
            && chip_close(harness, "Urgent").is_none()
            && chip_close(harness, "Review").is_some()
    });
    // 移除标签先更新界面再后台写回，等写回完成后再核对存储。
    let mut stored = services.tags_for(path.clone()).unwrap();
    for _ in 0..100 {
        stored = services.tags_for(path.clone()).unwrap();
        if stored.len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Review");
}

#[test]
fn info_panel_tag_dropdown_filters_existing_tags_as_you_type() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-tag-filter");
    let _ = fixture;
    let services = app_services::FinderServices::new();
    services.create_tag("Work".into(), None).unwrap();
    services.create_tag("Urgent".into(), None).unwrap();

    open_info_for(&mut harness, "a.txt");
    let placeholder = tr0("ui-582");
    wait_for(&mut harness, "tag input", |harness| {
        harness.find(Role::ComboBox, &placeholder).is_some()
    });
    harness.click(Role::ComboBox, &placeholder);
    harness.type_text("urg");
    // 下拉框随输入实时过滤：只留下匹配的标签。
    wait_for(&mut harness, "filtered tag option", |harness| {
        let options: Vec<_> = harness
            .all(Role::ListBoxOption)
            .into_iter()
            .map(|element| element.name().unwrap_or_default().to_owned())
            .collect();
        options.iter().any(|name| name == "Urgent") && !options.iter().any(|name| name == "Work")
    });
    harness.key(Key::Enter);
    wait_for(&mut harness, "filtered tag chosen", |harness| {
        harness.app.info_tags() == vec!["Urgent".to_owned()]
            && chip_close(harness, "Urgent").is_some()
    });
    // 添加标签先更新界面再后台写回，等写回完成后再核对存储。
    let path = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let mut stored = services.tags_for(path.clone()).unwrap();
    for _ in 0..100 {
        stored = services.tags_for(path.clone()).unwrap();
        if stored.len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Urgent");
}

#[test]
fn info_panel_rating_nth_star_sets_n_and_clear_resets() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-rating");
    let path = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();

    open_info_for(&mut harness, "a.txt");
    wait_for(&mut harness, "five stars", |harness| {
        harness
            .all(Role::Button)
            .iter()
            .filter(|element| element.name() == Some("★"))
            .count()
            == 5
    });

    // 点第 4 颗星 → 设为 4，而不是翻转置 0。
    let stars = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("★"))
        .collect::<Vec<_>>();
    harness.click_at(stars[3].center());
    wait_for(&mut harness, "rating set to 4", |_harness| {
        services.rating_for(path.clone()).unwrap() == 4
    });
    wait_for(&mut harness, "star 4 pressed in UI", |harness| {
        harness.app.info_rating() == 4
            && harness
                .all(Role::Button)
                .iter()
                .filter(|element| element.name() == Some("★"))
                .nth(3)
                .is_some_and(|element| element.node.toggled() == Some(Toggled::True))
    });

    // 再点同一颗星仍是 4（不是 0）。
    let stars = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("★"))
        .collect::<Vec<_>>();
    harness.click_at(stars[3].center());
    for _ in 0..10 {
        harness.frame();
    }
    std::thread::sleep(Duration::from_millis(100));
    harness.frame();
    assert_eq!(services.rating_for(path.clone()).unwrap(), 4);
    assert_eq!(harness.app.info_rating(), 4);

    // 清除按钮归零。
    harness.click(Role::Button, &tr0("info-rating-clear"));
    wait_for(&mut harness, "rating cleared", |harness| {
        services.rating_for(path.clone()).unwrap() == 0 && harness.app.info_rating() == 0
    });
}

#[test]
fn preview_image_failure_shows_unreadable_and_valid_png_renders_image() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-preview-image-states");

    // 1) 生成缩略图失败的图片：界面显示 preview-unreadable 而不是一直转圈。
    // 用超过 fs-core MAX_ENCODED_BYTES（32 MiB）的稀疏文件触发尺寸检查的快速失败，
    // 避免坏字节走 sips/qlmanage 时被外部命令的超时拖慢，也不依赖系统工具的行为。
    let bad = fixture.root.join("bad.png");
    let file = std::fs::File::create(&bad).unwrap();
    file.set_len(32 * 1024 * 1024 + 1).unwrap();
    drop(file);
    wait_for(&mut harness, "bad.png listed", |harness| {
        harness.find(Role::Label, "bad.png").is_some()
    });
    open_preview_for(&mut harness, "bad.png");
    wait_for(&mut harness, "unreadable state", |harness| {
        harness
            .find(Role::Label, &tr0("preview-unreadable"))
            .is_some()
    });
    assert!(
        harness.find(Role::Image, &tr0("preview-title")).is_none(),
        "failed image must not render the decoded picture"
    );

    // 2) 正常 PNG：预置缩略图缓存，确认解码后渲染出 Role::Image。
    let good = fixture.root.join("pic.png");
    let bytes = png_bytes();
    std::fs::write(&good, bytes).unwrap();
    seed_thumbnail_cache(&good, bytes);
    wait_for(&mut harness, "pic.png listed", |harness| {
        harness.find(Role::Label, "pic.png").is_some()
    });
    open_preview_for(&mut harness, "pic.png");
    wait_for(&mut harness, "decoded image rendered", |harness| {
        harness.find(Role::Image, &tr0("preview-title")).is_some()
    });
    assert!(harness
        .find(Role::Label, &tr0("preview-unreadable"))
        .is_none());
}

#[test]
fn preview_mindmap_zoom_buttons_and_collapse_toggle() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-preview-mindmap");
    std::fs::write(
        fixture.root.join("plan.mm"),
        r#"<map><node TEXT="Root"><node TEXT="Child A"/><node TEXT="Child B"/></node></map>"#,
    )
    .unwrap();
    wait_for(&mut harness, "plan.mm listed", |harness| {
        harness.find(Role::Label, "plan.mm").is_some()
    });
    open_preview_for(&mut harness, "plan.mm");
    wait_for(&mut harness, "mindmap toolbar", |harness| {
        harness
            .find(Role::Button, &tr0("preview-mind-map-zoom-out"))
            .is_some()
            && harness
                .find(Role::Button, &tr0("preview-action-zoom"))
                .is_some()
    });
    let initial = harness.app.preview_zoom();
    harness.click(Role::Button, &tr0("preview-mind-map-zoom-out"));
    wait_for(&mut harness, "zoom out applied", |harness| {
        harness.app.preview_zoom() < initial
    });
    let zoomed_out = harness.app.preview_zoom();
    harness.click(Role::Button, &tr0("preview-action-zoom"));
    wait_for(&mut harness, "zoom in applied", |harness| {
        harness.app.preview_zoom() > zoomed_out
    });
    harness.click(Role::Button, &tr0("preview-mind-map-fit"));
    wait_for(&mut harness, "fit resets zoom", |harness| {
        (harness.app.preview_zoom() - 1.0).abs() < 0.001
    });
    // 折叠根节点：按钮切换 collapsed，文案随之变为 Expand。
    harness.click(Role::Button, &tr0("preview-action-collapse"));
    wait_for(&mut harness, "root collapsed", |harness| {
        harness.app.preview_mindmap_root_collapsed()
            && harness
                .find(Role::Button, &tr0("preview-action-expand"))
                .is_some()
    });
    harness.click(Role::Button, &tr0("preview-action-expand"));
    wait_for(&mut harness, "root expanded", |harness| {
        !harness.app.preview_mindmap_root_collapsed()
    });
}

#[test]
fn info_panel_hash_copy_uses_clipboard() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s6-info-hash-copy");
    std::fs::write(fixture.root.join("a.txt"), b"hello world").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"second file").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 1000.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    open_info_for(&mut harness, "a.txt");
    harness.click(Role::Button, &tr0("ui-577"));
    wait_for(&mut harness, "sha-256 computed", |harness| {
        harness.app.info_hash_for_selected().is_some()
    });
    let hash = harness.app.info_hash_for_selected().unwrap();
    let output = harness.click(Role::Button, &tr0("ui-012"));
    // pending_copy_text 在同一帧的后续 pass 或下一帧写入剪贴板。
    let mut clipboard = output.clipboard;
    for _ in 0..50 {
        if clipboard.is_some() {
            break;
        }
        let output = harness.frame();
        clipboard = output.clipboard;
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(clipboard.as_deref(), Some(hash.as_str()));

    // 切换目标后旧哈希作废：换到 b.txt，界面不能再显示 a.txt 的哈希。
    harness.click(Role::Label, "b.txt");
    wait_for(&mut harness, "info target switches to b.txt", |harness| {
        harness.app.info_target() == Some(fixture.root.join("b.txt").to_string_lossy().into_owned())
    });
    harness.frame();
    let labels = label_names(&harness);
    assert!(
        !labels.iter().any(|name| name == &hash),
        "old target hash should not stay visible after switching: {labels:?}"
    );
}

#[test]
fn info_panel_no_selection_shows_directory_summary_not_empty_state() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-dir-summary");
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();

    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "directory summary rendered", |harness| {
        harness.app.side_panel_visible()
            && label_names(harness).iter().any(|name| name == "2 items")
            && harness.find(Role::Term, &tr0("info-kind")).is_some()
            && harness.find(Role::Term, &tr0("info-path")).is_some()
    });
    let labels = label_names(&harness);
    assert!(
        labels
            .iter()
            .any(|name| name == &fixture.root.to_string_lossy()),
        "directory path should be shown: {labels:?}"
    );
    assert!(!labels.iter().any(|name| name == &tr0("ui-084")));
    assert!(harness.find(Role::Label, "Folder").is_some());
}

#[test]
fn info_panel_open_error_and_exif_failure_render_distinctly() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-errors");
    let good = fixture.root.join("pic.png");
    std::fs::write(&good, png_bytes()).unwrap();
    wait_for(&mut harness, "pic.png listed", |harness| {
        harness.find(Role::Label, "pic.png").is_some()
    });
    open_info_for(&mut harness, "pic.png");
    wait_for(&mut harness, "info panel loaded", |harness| {
        harness.find(Role::Term, &tr0("info-path")).is_some()
    });

    // 1) EXIF 读取失败：显示错误文案而不是「没有 EXIF」。
    harness
        .app
        .debug_set_info_meta_error(Some("sips failed".into()));
    let expected_meta = tr("ui-runtime-254", &["sips failed".to_owned()]);
    wait_for(&mut harness, "exif failure message", |harness| {
        harness.find(Role::Label, &expected_meta).is_some()
    });
    assert!(harness.find(Role::Label, &tr0("info-noExif")).is_none());
    // 无错误但确实没有 EXIF 时显示 no-EXIF 文案。
    harness.app.debug_set_info_meta_error(None);
    wait_for(&mut harness, "no exif message", |harness| {
        harness.find(Role::Label, &tr0("info-noExif")).is_some()
    });

    // 2) 错误行：open_error 要能出现在面板里。
    harness
        .app
        .debug_set_info_open_error(Some("write failed".into()));
    wait_for(&mut harness, "open error line", |harness| {
        harness.find(Role::Label, "write failed").is_some()
    });
}

#[test]
fn info_panel_volume_eject_button_renders_and_reports_error() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6-info-volume");
    open_info_for(&mut harness, "a.txt");
    wait_for(&mut harness, "info panel loaded", |harness| {
        harness.find(Role::Term, &tr0("info-path")).is_some()
    });
    // 正常环境里没有可弹出的磁盘；注入一个卷信息验证：头部出现弹出按钮，点击后调用 disk_eject。
    let volume = contracts::DiskInfo {
        identity: "test-vol".into(),
        path: "/Volumes/TestVol".into(),
        name: "TestVol".into(),
        format: Some("APFS".into()),
        device_identifier: None,
        volume_uuid: None,
        total_bytes: 0,
        free_bytes: 0,
        is_read_only: false,
        is_external: true,
        is_disk_image: false,
        can_eject: true,
        used_percent: 0.0,
    };
    harness.app.debug_set_info_volume(Some(volume));
    wait_for(&mut harness, "eject button rendered", |harness| {
        harness.find(Role::Button, &tr0("disk-eject")).is_some()
    });
    // 点击弹出：真实 diskutil 在测试环境会失败，错误应写入 open_error 并显示。
    harness.click(Role::Button, &tr0("disk-eject"));
    wait_for(&mut harness, "eject result reported", |harness| {
        harness.app.info_open_error().is_some() || harness.app.info_volume_name().is_none()
    });
}

#[test]
fn info_panel_other_app_choice_is_handled() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-info-other-app");
    let _ = fixture;
    open_info_for(&mut harness, "a.txt");
    wait_for(&mut harness, "default app select", |harness| {
        harness.find(Role::ComboBox, &tr0("ui-754")).is_some()
    });
    // 打开下拉并选「其他…」：后台线程调 choose_application；测试环境里系统选择器
    // 会立即失败并返回 Ok(None)，界面保持可用、不应崩溃或卡住。
    harness.click(Role::ComboBox, &tr0("ui-754"));
    let other = tr0("ui-755");
    wait_for(&mut harness, "other option visible", |harness| {
        harness.find(Role::ListBoxOption, &other).is_some()
    });
    harness.click(Role::ListBoxOption, &other);
    for _ in 0..50 {
        harness.frame();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(harness.app.side_panel_visible());
    assert!(harness.find(Role::ComboBox, &tr0("ui-754")).is_some());
    // 选择器被取消（Ok(None)）时不应留下错误。
    assert_eq!(harness.app.info_open_error(), None);
}

#[test]
fn side_panel_splitter_drag_resizes_and_pin_freezes_target() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6-panel-resize-pin");
    open_preview_for(&mut harness, "a.txt");
    wait_for(&mut harness, "preview text", |harness| {
        harness.find(Role::Label, "hello world").is_some()
    });

    // 拖拽分隔符向左 60 像素：右侧面板变宽且不超过上限。
    let before = harness.app.side_panel_width();
    // 侧栏也能拖宽后有两个分隔符，取最右侧那个（窗格与预览面板之间）。
    let splitter = harness
        .all(Role::Splitter)
        .into_iter()
        .max_by(|a, b| a.center().0.total_cmp(&b.center().0))
        .expect("panel splitter");
    let center = splitter.center();
    harness.drag_at(center, (center.0 - 60.0, center.1));
    wait_for(&mut harness, "panel widened by splitter", |harness| {
        harness.app.side_panel_width() > before
    });
    assert!(harness.app.side_panel_width() <= 560.0);

    // 固定面板：切换选区后预览目标不跟着换。
    let pin_label = tr0("preview-pin");
    let toggle = harness.find(Role::Button, &pin_label).expect("pin toggle");
    assert_eq!(toggle.node.toggled(), Some(Toggled::False));
    harness.click(Role::Button, &pin_label);
    wait_for(&mut harness, "panel pinned", |harness| {
        harness.app.side_panel_pinned()
    });
    harness.click(Role::Label, "b.txt");
    for _ in 0..10 {
        harness.frame();
    }
    assert!(
        harness.find(Role::Label, "hello world").is_some(),
        "pinned preview should stay on a.txt"
    );
    assert!(harness.find(Role::Label, "second file").is_none());

    // 取消固定：预览跟随新选区切换到 b.txt。
    harness.click(Role::Button, &pin_label);
    wait_for(
        &mut harness,
        "panel unpinned and follows selection",
        |harness| {
            !harness.app.side_panel_pinned() && harness.find(Role::Label, "second file").is_some()
        },
    );

    // 信息面板头部同样有固定开关。
    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    wait_for(&mut harness, "info panel pin toggle", |harness| {
        harness.app.side_panel_mode() == Some(PanelMode::Info)
            && harness.find(Role::Button, &pin_label).is_some()
    });
}

/// 800×400 蓝色 PNG（宽高比 2:1），用来验证预览图片等比缩放。
const PNG_800X400: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 3, 32, 0, 0, 1, 144, 8, 6,
    0, 0, 0, 86, 37, 4, 52, 0, 0, 7, 39, 73, 68, 65, 84, 120, 218, 237, 215, 49, 1, 0, 0, 4, 0, 65,
    193, 4, 19, 81, 43, 82, 48, 221, 112, 5, 126, 251, 200, 234, 1, 0, 0, 248, 16, 34, 0, 0, 0, 6,
    4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0,
    0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0,
    12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12,
    8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0,
    24, 16, 33, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24,
    16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0,
    6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6,
    4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1,
    0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0,
    0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0,
    12, 8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2,
    0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0,
    0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0,
    0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 34, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0,
    0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128,
    1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1,
    1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0,
    0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 24, 16, 33, 0, 0, 0,
    3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 192, 128,
    0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192,
    128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32,
    0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0,
    0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0,
    128, 1, 1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96,
    64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0,
    0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0,
    192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0,
    192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 34, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0,
    48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48,
    32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8,
    0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0,
    96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 24, 16, 33, 0, 0, 0, 3, 2, 0, 0, 24,
    16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16,
    0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4,
    0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0,
    48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0,
    12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12,
    8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0,
    0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24,
    16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24,
    16, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6,
    4, 0, 0, 48, 32, 34, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4,
    0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0,
    0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0,
    12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2,
    0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 24, 16, 33, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0,
    0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0,
    0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0,
    0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1,
    1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1,
    0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0,
    12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2,
    0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0,
    24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0,
    0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 34, 0, 0,
    0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1,
    1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 128, 1, 1,
    0, 0, 12, 8, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0, 12, 8, 0, 0, 96, 64, 0, 0, 0,
    12, 8, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2, 0, 0, 96, 64, 0, 0, 0, 3, 2,
    0, 0, 24, 16, 33, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0, 0, 24, 16, 0, 0, 0, 3, 2, 0,
    0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0, 0, 0, 24, 16, 0, 0, 192, 128, 0,
    0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 192, 128, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0,
    0, 6, 4, 0, 0, 48, 32, 0, 0, 0, 6, 4, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 48, 32, 0, 0, 128,
    1, 1, 0, 0, 48, 32, 0, 0, 128, 1, 1, 0, 0, 12, 8, 0, 0, 192, 189, 5, 41, 38, 75, 180, 27, 110,
    24, 210, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn preview_image_fits_panel_width_without_stretching() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-preview-image-fit");
    let path = fixture.root.join("wide.png");
    std::fs::write(&path, PNG_800X400).unwrap();
    seed_thumbnail_cache(&path, PNG_800X400);
    wait_for(&mut harness, "wide.png listed", |harness| {
        harness.find(Role::Label, "wide.png").is_some()
    });
    open_preview_for(&mut harness, "wide.png");
    wait_for(&mut harness, "decoded wide image", |harness| {
        harness.find(Role::Image, &tr0("preview-title")).is_some()
    });
    harness.frame();
    let rect = harness
        .find(Role::Image, &tr0("preview-title"))
        .expect("image element")
        .rect();
    // 面板 320 宽，左右内边距加卡片内边距各 12：图片最大约 272 宽，不能按 800 像素原尺寸撑出面板。
    assert!(
        rect.w <= 280.0 && rect.w >= 200.0,
        "image should shrink to the panel width: {rect:?}"
    );
    assert!(
        (rect.w / rect.h - 2.0).abs() < 0.05,
        "aspect ratio must stay 2:1: {rect:?}"
    );
    assert!(
        rect.h <= 160.0,
        "height follows the width instead of the original 400 px: {rect:?}"
    );
    assert!(
        rect.x >= 880.0 && rect.x + rect.w <= 1200.0,
        "image must sit inside the right-side panel: {rect:?}"
    );
}

#[test]
fn preview_long_text_shows_full_content_and_scrolls() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-preview-text-scroll");
    let mut long = String::new();
    for index in 0..200 {
        long.push_str(&format!(
            "line {index:03} some text to make it long enough to wrap inside the preview panel\n"
        ));
    }
    std::fs::write(fixture.root.join("long.txt"), long).unwrap();
    wait_for(&mut harness, "long.txt listed", |harness| {
        harness.find(Role::Label, "long.txt").is_some()
    });
    open_preview_for(&mut harness, "long.txt");
    let find_long = |harness: &Harness<FinderApp>| -> Option<cpui::Rect> {
        harness
            .all(Role::Label)
            .iter()
            .find(|element| {
                element
                    .name()
                    .is_some_and(|name| name.starts_with("line 000") && name.contains("line 199"))
            })
            .map(|element| element.rect())
    };
    wait_for(&mut harness, "long text rendered in full", |harness| {
        find_long(harness).is_some()
    });
    harness.frame();
    let before = find_long(&harness).expect("long text label");
    assert!(
        before.h > 2000.0,
        "full text should be laid out, not just the visible part: {before:?}"
    );
    for _ in 0..4 {
        harness.scroll_at((1040.0, 420.0), 0.0, 400.0);
    }
    harness.frame();
    let after = find_long(&harness).expect("long text label after scroll");
    assert!(
        after.y < before.y - 100.0,
        "scrolling should move the full text: before {before:?}, after {after:?}"
    );
}

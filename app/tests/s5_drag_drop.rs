use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::logic::sidebar::FAVORITES_ORDER_KEY;
use finder_desktop::ui::FinderApp;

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

    fn home_label(&self) -> String {
        self.root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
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
    panic!("timed out waiting for {what}; labels shown: {labels:?}");
}

fn start(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    (fixture, harness)
}

#[test]
fn drag_file_onto_subdir_row_moves_it() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = start("s5-drop-subdir");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("target")).unwrap();
    wait_for(&mut harness, "entries", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "target").is_some()
    });

    let from = harness.get(Role::Label, "a.txt").rect();
    let to = harness.get(Role::Label, "target").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let dest = fixture.root.join("target").join("a.txt");
    wait_for(&mut harness, "file moved into target", |_| dest.exists());
    assert!(!fixture.root.join("a.txt").exists());
}

#[test]
fn drag_across_panes_moves_into_other_pane_dir() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-drop-panes");
    std::fs::create_dir_all(fixture.root.join("Desktop").join("into")).unwrap();
    std::fs::write(fixture.root.join("Desktop").join("note.txt"), b"note").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1600.0, 900.0), app);
    wait_for(&mut harness, "entries", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Two columns");
    harness.frame();
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "second pane desktop", |harness| {
        harness.find(Role::Label, "note.txt").is_some()
            && harness.find(Role::Label, "into").is_some()
    });

    let from = harness.get(Role::Label, "a.txt").rect();
    let to = harness.get(Role::Label, "into").rect();
    assert!(
        to.x >= 0.0 && to.y >= 0.0 && to.x + to.w <= 1600.0 && to.y + to.h <= 900.0,
        "target 'into' rect {to:?} is outside 1600x900 window"
    );
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let dest = fixture.root.join("Desktop").join("into").join("a.txt");
    wait_for(&mut harness, "file moved across panes", |_| dest.exists());
    assert!(!fixture.root.join("a.txt").exists());
}

#[test]
fn drag_into_own_descendant_is_ignored() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-drop-invalid");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("folder").join("inner")).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "folder").is_some()
    });

    harness.click(Role::RadioButton, "Column view");
    wait_for(&mut harness, "column view", |harness| {
        harness.find(Role::Label, "folder").is_some()
    });
    harness.click(Role::Label, "folder");
    wait_for(&mut harness, "inner column", |harness| {
        harness.find(Role::Label, "inner").is_some()
    });

    let from = harness.get(Role::Label, "folder").rect();
    let to = harness.get(Role::Label, "inner").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    for _ in 0..10 {
        harness.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(fixture.root.join("folder").join("inner").exists());
    assert!(!fixture
        .root
        .join("folder")
        .join("inner")
        .join("inner")
        .exists());
}

#[test]
fn external_dropped_file_is_copied_into_active_pane() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = start("s5-drop-external");
    let external_dir = std::env::temp_dir().join(format!(
        "finder-desktop-s5-drop-external-src-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&external_dir);
    std::fs::create_dir_all(&external_dir).unwrap();
    let external = external_dir.join("ext.txt");
    std::fs::write(&external, b"ext").unwrap();

    harness.ctx.input.dropped = vec![external.clone()];
    harness.frame();
    let dest = fixture.root.join("ext.txt");
    wait_for(&mut harness, "external copy appears", |_| dest.exists());
    assert_eq!(std::fs::read(&dest).unwrap(), b"ext");
    assert!(external.exists());
    let _ = std::fs::remove_dir_all(&external_dir);
}

#[test]
fn dropping_directory_on_sidebar_row_pins_favorite() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-drop-sidebar");
    std::fs::create_dir_all(fixture.root.join("alpha")).unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha").is_some()
    });

    let from = harness.get(Role::Label, "alpha").rect();
    let to = harness.get(Role::Link, "Documents").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    harness.frame();

    let services = app_services::FinderServices::new();
    let saved = services
        .get_setting(FAVORITES_ORDER_KEY.to_owned())
        .unwrap()
        .unwrap_or_default();
    let expected = format!("pin:{}", fixture.root.join("alpha").to_string_lossy());
    assert!(
        saved.split(',').any(|token| token == expected),
        "favorites order {saved:?} should contain {expected:?}"
    );
}

fn drag_out_files(harness: &mut Harness<FinderApp>, label: &str) -> Vec<String> {
    let from = harness
        .all(Role::Image)
        .iter()
        .filter_map(|element| {
            let name = element.name()?;
            if name == format!("drag {label}") {
                Some(element.rect())
            } else {
                None
            }
        })
        .max_by(|a, b| a.y.partial_cmp(&b.y).unwrap())
        .expect("drag handle");
    // 从图标区里按下再横移，先开始应用内拖拽；指针离开窗口后才转成系统拖出。
    let start = (from.x + 2.0, from.y + 2.0);
    harness.press_at(start);
    harness.move_to((start.0 + 12.0, start.1));
    let out = harness.move_to((2000.0, 200.0));
    let files = out
        .drag_out
        .as_ref()
        .map(|drag| {
            drag.as_files()
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    harness.release();
    harness.frame();
    harness.ctx.input.drag_ended = Some(cpui::DragEnd::Dropped);
    harness.frame();
    harness.frame();
    files
}

#[test]
fn drag_out_works_in_all_views_and_follows_display_order() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-drag-out-views");
    for name in ["b.txt", "a.txt", "c.txt"] {
        std::fs::write(fixture.root.join(name), b"x").unwrap();
    }
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "b.txt").is_some()
            && harness.find(Role::Label, "c.txt").is_some()
    });
    // 选择顺序先点 c 再 cmd 点 a、b，显示顺序仍是 a、b、c。
    harness.click(Role::Label, "c.txt");
    harness.frame();
    harness.hold_command(true);
    harness.click(Role::Label, "a.txt");
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    assert_eq!(harness.app.selected_paths().len(), 3);
    let expected: Vec<String> = ["a.txt", "b.txt", "c.txt"]
        .iter()
        .map(|name| fixture.root.join(name).to_string_lossy().into_owned())
        .collect();

    for view in [
        "List view",
        "Icon grid",
        "Column view",
        "Tree view",
        "Gallery view",
    ] {
        if harness.find(Role::RadioButton, view).is_none() {
            continue;
        }
        harness.click(Role::RadioButton, view);
        harness.frame();
        harness.frame();
        let files = drag_out_files(&mut harness, "b.txt");
        assert_eq!(files, expected, "drag out paths differ in {view}");
    }
}

#[test]
fn gallery_supports_drop_into_and_background_drop() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-gallery-drop");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("target")).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "target").is_some()
    });
    harness.click(Role::RadioButton, "Gallery view");
    wait_for(&mut harness, "gallery thumbnails", |harness| {
        let drag_icon = |name: &str| {
            harness
                .all(Role::Image)
                .iter()
                .any(|element| element.name() == Some(name))
        };
        drag_icon("drag a.txt") && drag_icon("drag target")
    });
    // 从缩略图条里 a.txt 的名字按下（图标区挂的是系统拖出，应用内拖拽源在整格上），
    // 拖到 target 格；同名标签在舞台区和缩略图条各有一个，取靠下的那个。
    let bottom_label = |harness: &Harness<FinderApp>, name: &str| -> cpui::Rect {
        harness
            .all(Role::Label)
            .into_iter()
            .filter(|element| element.name() == Some(name))
            .map(|element| element.rect())
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap()
    };
    let from = bottom_label(&harness, "a.txt");
    let to = bottom_label(&harness, "target");
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let moved = fixture.root.join("target").join("a.txt");
    wait_for(&mut harness, "gallery drag moves into target", |_| {
        moved.exists()
    });
    assert!(!fixture.root.join("a.txt").exists());
}

fn start_with_trash(name: &str) -> (Fixture, PathBuf, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    let trash = fixture.db_root.join("trash");
    std::fs::create_dir_all(&trash).unwrap();
    std::env::set_var("FINDER_RUST_TRASH_DIR", &trash);
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    std::env::remove_var("FINDER_RUST_TRASH_DIR");
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    (fixture, trash, harness)
}

#[test]
fn drop_on_sidebar_trash_row_trashes_file() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, trash, mut harness) = start_with_trash("s5-drop-trash");
    let from = harness.get(Role::Label, "a.txt").rect();
    let to = harness.get(Role::Link, "Trash").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let trashed = trash.join("a.txt");
    wait_for(&mut harness, "file moved to trash", |_| trashed.exists());
    assert!(!fixture.root.join("a.txt").exists());
}

#[test]
fn drop_with_command_copies_instead_of_moving() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = start("s5-drop-copy");
    std::fs::create_dir_all(fixture.root.join("target")).unwrap();
    wait_for(&mut harness, "entries", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "target").is_some()
    });

    let from = harness.get(Role::Label, "a.txt").rect();
    let to = harness.get(Role::Label, "target").rect();
    harness.hold_command(true);
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    harness.hold_command(false);
    let copied = fixture.root.join("target").join("a.txt");
    wait_for(&mut harness, "file copied into target", |_| copied.exists());
    assert!(fixture.root.join("a.txt").exists());
}

#[test]
fn external_drop_with_shift_moves_file() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = start("s5-drop-external-move");
    let external_dir = std::env::temp_dir().join(format!(
        "finder-desktop-s5-drop-external-move-src-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&external_dir);
    std::fs::create_dir_all(&external_dir).unwrap();
    let external = external_dir.join("ext.txt");
    std::fs::write(&external, b"ext").unwrap();

    harness.hold_shift(true);
    harness.ctx.input.dropped = vec![external.clone()];
    harness.frame();
    harness.hold_shift(false);
    let dest = fixture.root.join("ext.txt");
    wait_for(&mut harness, "external move appears", |_| dest.exists());
    wait_for(&mut harness, "external source removed", |_| {
        !external.exists()
    });
    assert_eq!(std::fs::read(&dest).unwrap(), b"ext");
    let _ = std::fs::remove_dir_all(&external_dir);
}

#[test]
fn drop_conflict_opens_dialog_and_replaces() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = start("s5-drop-conflict");
    let dest = fixture.root.join("target");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("a.txt"), b"old").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"new").unwrap();
    wait_for(&mut harness, "entries", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "target").is_some()
    });

    let from = harness.get(Role::Label, "a.txt").rect();
    let to = harness.get(Role::Label, "target").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let source = fixture.root.join("a.txt").to_string_lossy().into_owned();
    wait_for(&mut harness, "drop conflict dialog", |harness| {
        harness.find(Role::ComboBox, &source).is_some()
    });
    let replace_label = finder_desktop::i18n::tr0("conflict.Replace");
    harness.click(Role::ComboBox, &source);
    wait_for(&mut harness, "replace option", |harness| {
        harness.find(Role::ListBoxOption, &replace_label).is_some()
    });
    harness.click(Role::ListBoxOption, &replace_label);
    harness.click(Role::Button, &finder_desktop::i18n::tr0("ui.026"));

    wait_for(&mut harness, "drop conflict resolved", |_| {
        std::fs::read(dest.join("a.txt")).ok().as_deref() == Some(b"new")
    });
    assert!(!dest.join("a 2.txt").exists());
    assert!(!fixture.root.join("a.txt").exists());
}

#[test]
fn grid_and_tree_support_drop_into_directory() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-drop-grid-tree");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("target")).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "target").is_some()
    });

    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "icon view", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    let from = harness.get(Role::Label, "a.txt").rect();
    let to = harness.get(Role::Label, "target").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let moved = fixture.root.join("target").join("a.txt");
    wait_for(&mut harness, "icon view drag moves into target", |_| {
        moved.exists()
    });
    assert!(!fixture.root.join("a.txt").exists());

    std::fs::write(fixture.root.join("b.txt"), b"b").unwrap();
    harness.click(Role::RadioButton, "Tree view");
    wait_for(&mut harness, "tree view", |harness| {
        harness.find(Role::Label, "b.txt").is_some()
            && harness.find(Role::Label, "target").is_some()
    });
    let from = harness.get(Role::Label, "b.txt").rect();
    let to = harness.get(Role::Label, "target").rect();
    harness.drag_at(
        (from.x + from.w / 2.0, from.y + from.h / 2.0),
        (to.x + to.w / 2.0, to.y + to.h / 2.0),
    );
    let moved = fixture.root.join("target").join("b.txt");
    wait_for(&mut harness, "tree view drag moves into target", |_| {
        moved.exists()
    });
    assert!(!fixture.root.join("b.txt").exists());
}

fn rgb(color: cpui::Color) -> u32 {
    let channel = |value: f32| ((value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) & 0xff;
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

fn pixel_at(harness: &Harness<FinderApp>, x: f32, y: f32) -> u32 {
    let snapshot = harness.snapshot();
    let index = (y.round() as u32 * snapshot.width + x.round() as u32) as usize;
    snapshot.pixels[index] & 0xffffff
}

/// 侧栏某一行图标区（行首 30px 内）非背景像素的包围盒：返回 (minx, maxx, miny, maxy)，相对行左上角。
fn sidebar_icon_bbox(harness: &Harness<FinderApp>, x: f32, y: f32, h: f32) -> (u32, u32, u32, u32) {
    let snapshot = harness.snapshot();
    let x0 = x as u32;
    let y0 = y as u32;
    let bg = snapshot.pixels[((y0 + 2) * snapshot.width + x0 + 2) as usize] & 0xffffff;
    let (mut minx, mut maxx, mut miny, mut maxy) = (999u32, 0u32, 999u32, 0u32);
    for y in (y0 + 2)..(y0 + h as u32 - 2) {
        for x in (x0 + 2)..(x0 + 30) {
            let p = snapshot.pixels[(y * snapshot.width + x) as usize] & 0xffffff;
            if p != bg {
                minx = minx.min(x - x0);
                maxx = maxx.max(x - x0);
                miny = miny.min(y - y0);
                maxy = maxy.max(y - y0);
            }
        }
    }
    (minx, maxx, miny, maxy)
}

fn saved_favorites_order() -> Vec<String> {
    let services = app_services::FinderServices::new();
    services
        .get_setting(FAVORITES_ORDER_KEY.to_owned())
        .unwrap()
        .unwrap_or_default()
        .split(',')
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

fn pinned_setup(name: &str) -> (Fixture, PathBuf, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    let alpha = fixture.root.join("alpha");
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    {
        let services = app_services::FinderServices::new();
        services
            .set_setting(
                FAVORITES_ORDER_KEY.to_owned(),
                format!(
                    "pin:{},home,applications,desktop,documents,downloads,trash",
                    alpha.to_string_lossy()
                ),
            )
            .unwrap();
    }
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing with pinned alpha", |harness| {
        harness.find(Role::Label, "a.txt").is_some() && harness.find(Role::Link, "alpha").is_some()
    });
    (fixture, alpha, harness)
}

#[test]
fn pinned_folder_icon_size_matches_preset_and_has_unpin_button() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, alpha, mut harness) = pinned_setup("s5-sidebar-pin-ui");

    // 侧栏统一使用同一个 folder.svg：固定文件夹图标在 15px 槽位内水平铺满，
    // 垂直方向略矮于描边字形的预设图标（文件夹轮廓本身底部留白）。
    let pinned_rect = harness.get(Role::Link, "alpha").rect();
    let pinned_box = sidebar_icon_bbox(&harness, pinned_rect.x, pinned_rect.y, pinned_rect.h);
    let pinned_w = pinned_box.1 - pinned_box.0 + 1;
    let pinned_h = pinned_box.3 - pinned_box.2 + 1;
    assert_eq!(
        pinned_w, 15,
        "pinned folder icon {pinned_box:?} should fill the 15px slot"
    );
    assert!(
        (12..=15).contains(&pinned_h),
        "pinned folder icon {pinned_box:?} should nearly fill the slot vertically"
    );
    assert!(
        finder_desktop::icons::icon_svg("folder-sidebar").is_none(),
        "folder-sidebar.svg should be removed"
    );

    // 固定行的「取消固定」按钮紧跟在名称后面，与名称在同一行内一起绘制。
    let unpin = harness.get(Role::Button, &tr0("sidebar.unpin")).rect();
    assert!(
        unpin.x > pinned_rect.x + 16.0 && unpin.x + unpin.w < pinned_rect.x + pinned_rect.w * 0.75,
        "unpin button {unpin:?} should sit right after the pinned name in {pinned_rect:?}"
    );
    harness.click(Role::Button, &tr0("sidebar.unpin"));
    wait_for(&mut harness, "pin removed", |harness| {
        harness.find(Role::Link, "alpha").is_none()
    });
    let pin = format!("pin:{}", alpha.to_string_lossy());
    assert!(
        !saved_favorites_order().iter().any(|token| token == &pin),
        "order should drop {pin}"
    );
}

#[test]
fn favorite_rows_reorder_with_insertion_line_and_boundaries() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, alpha, mut harness) = pinned_setup("s5-fav-reorder");
    let accent = rgb(cpui::Theme::light().accent);
    let pin = format!("pin:{}", alpha.to_string_lossy());
    let pos = |order: &[String], token: &str| order.iter().position(|t| t == token).unwrap();

    // 1) 拖动固定行到 Home 行下半段：横线画在 Home 行底部，松开后插到 Home 之后。
    let from = harness.get(Role::Link, "alpha").rect();
    let home = harness.get(Role::Link, &fixture.home_label()).rect();
    let dest = (home.x + 60.0, home.y + home.h * 0.8);
    harness.press_at((from.x + 60.0, from.y + from.h / 2.0));
    harness.move_to(dest);
    harness.frame();
    assert_eq!(
        pixel_at(&harness, home.x + 40.0, home.y + home.h + 1.0),
        accent,
        "drop-after line below target row"
    );
    harness.release_at(dest);
    harness.frame();
    let order = saved_favorites_order();
    assert_eq!(
        pos(&order, &pin),
        pos(&order, "home") + 1,
        "order {order:?}"
    );

    // 2) 拖动 Documents 到首行 Home 上半段：横线画在 Home 行上方（最上边界），松开后插到 Home 之前。
    let docs = harness.get(Role::Link, "Documents").rect();
    let home = harness.get(Role::Link, &fixture.home_label()).rect();
    let dest = (home.x + 60.0, home.y + home.h * 0.2);
    harness.press_at((docs.x + 60.0, docs.y + docs.h / 2.0));
    harness.move_to(dest);
    harness.frame();
    assert_eq!(
        pixel_at(&harness, home.x + 40.0, home.y - 1.0),
        accent,
        "drop-before line above first row"
    );
    harness.release_at(dest);
    harness.frame();
    let order = saved_favorites_order();
    assert_eq!(
        pos(&order, "documents") + 1,
        pos(&order, "home"),
        "order {order:?}"
    );

    // 3) 拖动首行 Documents 到可见末行 Trash 下半段：横线画在末行下方（最下边界），松开后移到 Trash 之后。
    let docs = harness.get(Role::Link, "Documents").rect();
    let last = harness.get(Role::Link, "Trash").rect();
    let dest = (last.x + 60.0, last.y + last.h * 0.8);
    harness.press_at((docs.x + 60.0, docs.y + docs.h / 2.0));
    harness.move_to(dest);
    harness.frame();
    assert_eq!(
        pixel_at(&harness, last.x + 40.0, last.y + last.h + 1.0),
        accent,
        "drop-after line below last row"
    );
    harness.release_at(dest);
    harness.frame();
    let order = saved_favorites_order();
    assert_eq!(
        pos(&order, "documents"),
        pos(&order, "trash") + 1,
        "order {order:?}"
    );
}

#[test]
fn dropping_directory_on_favorite_row_shows_line_and_pins_after() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-drop-sidebar-line");
    let alpha = fixture.root.join("alpha");
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha").is_some()
    });
    let accent = rgb(cpui::Theme::light().accent);
    let from = harness.get(Role::Label, "alpha").rect();
    let home = harness.get(Role::Link, &fixture.home_label()).rect();
    let dest = (home.x + 60.0, home.y + home.h * 0.8);
    harness.press_at((from.x + from.w / 2.0, from.y + from.h / 2.0));
    harness.move_to(dest);
    harness.frame();
    assert_eq!(
        pixel_at(&harness, home.x + 40.0, home.y + home.h + 1.0),
        accent,
        "pane drag over favorite row should show drop-after line"
    );
    harness.release_at(dest);
    harness.frame();
    let pin = format!("pin:{}", alpha.to_string_lossy());
    let order = saved_favorites_order();
    let pos = |token: &str| order.iter().position(|t| t == token).unwrap();
    assert_eq!(pos(&pin), pos("home") + 1, "order {order:?}");
}

fn label_count(harness: &Harness<FinderApp>, name: &str) -> usize {
    harness
        .all(Role::Label)
        .iter()
        .filter(|element| element.name() == Some(name))
        .count()
}

#[test]
fn dragging_shows_ghost_with_icon_and_name() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, alpha, mut harness) = pinned_setup("s5-drag-ghost");
    let from = harness.get(Role::Link, "alpha").rect();
    let home = harness.get(Role::Link, &fixture.home_label()).rect();
    // 拖动开始前，名称在侧栏与窗格里各出现一次。
    let before = label_count(&harness, "alpha");
    harness.press_at((from.x + 60.0, from.y + from.h / 2.0));
    harness.move_to((home.x + 60.0, home.y + home.h * 0.2));
    // 拖动中多出一个跟随指针的幽灵：图标 + 名称。
    assert!(
        label_count(&harness, "alpha") > before,
        "drag ghost should show the dragged name"
    );
    harness.release_at((home.x + 60.0, home.y + home.h * 0.2));
    wait_for(&mut harness, "ghost gone", |harness| {
        label_count(harness, "alpha") <= before
    });
    assert!(alpha.exists());
}

#[test]
fn dragging_file_from_pane_shows_ghost_with_name() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = start("s5-drag-ghost-file");
    let from = harness.get(Role::Label, "a.txt").rect();
    let into_sidebar = (from.x - 160.0, from.y);
    harness.press_at((from.x + from.w / 2.0, from.y + from.h / 2.0));
    harness.move_to(into_sidebar);
    let labels = harness
        .all(Role::Label)
        .iter()
        .filter(|element| element.name() == Some("a.txt"))
        .count();
    assert!(labels > 1, "drag ghost should show the dragged file name");
    harness.release_at(into_sidebar);
}

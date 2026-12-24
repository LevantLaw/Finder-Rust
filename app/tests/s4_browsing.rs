use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use contracts::{EntryKind, FileEntry, IconDescriptor};
use cpui::{App, Key, Shortcut, Ui};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::images::ImageCache;
use finder_desktop::logic::panes::{pane_layout_def, PaneLayout};
use finder_desktop::logic::session::ViewMode;
use finder_desktop::logic::thumbnail::ThumbnailSettings;
use finder_desktop::logic::virtual_list::{compute_grid_window, compute_window};
use finder_desktop::shortcuts::build_keymap;
use finder_desktop::state::{AppEvent, PaneState};
use finder_desktop::ui::FinderApp;
use finder_desktop::views::{self, ViewCtx};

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

fn wait_for_text_input(harness: &mut Harness<FinderApp>) {
    for _ in 0..200 {
        harness.frame();
        let input = harness
            .find(Role::TextInput, "Click to edit path")
            .is_some();
        let focused_input = harness
            .focused()
            .and_then(|element| element.name().map(str::to_owned))
            .as_deref()
            == Some("Click to edit path");
        if input && focused_input {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("omnibox text input did not take focus");
}

fn label_names(harness: &Harness<FinderApp>) -> Vec<String> {
    harness
        .all(Role::Label)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

#[test]
fn five_views_render_and_navigate() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-views");
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    assert_eq!(harness.app.view_mode(), ViewMode::List);
    assert!(harness.find(Role::Link, "Applications").is_some());

    // 图标网格
    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "grid view", |harness| {
        harness.app.view_mode() == ViewMode::Grid
            && harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "subdir").is_some()
    });

    // 分栏：点击目录追加右列
    harness.click(Role::RadioButton, "Column view");
    wait_for(&mut harness, "column view", |harness| {
        harness.app.view_mode() == ViewMode::Columns && harness.find(Role::Label, "a.txt").is_some()
    });
    harness.click(Role::Label, "subdir");
    wait_for(&mut harness, "column child", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
    });

    // 树视图：点击目录按需展开
    harness.click(Role::RadioButton, "Tree view");
    wait_for(&mut harness, "tree view", |harness| {
        harness.app.view_mode() == ViewMode::Tree && harness.find(Role::Label, "a.txt").is_some()
    });
    {
        let label = harness.get(Role::Label, "subdir").rect();
        harness.click_at((label.x - 36.0, label.y + label.h / 2.0));
    }
    wait_for(&mut harness, "tree child", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
    });

    // 画廊：舞台 + 缩略图条 + 下一张
    harness.click(Role::RadioButton, "Gallery view");
    wait_for(&mut harness, "gallery view", |harness| {
        harness.app.view_mode() == ViewMode::Gallery && harness.find(Role::Label, "a.txt").is_some()
    });
    assert!(harness.find(Role::Button, "Next file").is_some());
    harness.click(Role::Button, "Next file");
    harness.frame();
    assert_eq!(
        harness.app.selected_paths(),
        vec![fixture.root.join("a.txt").to_string_lossy().into_owned()]
    );

    harness.click(Role::RadioButton, "List view");
    wait_for(&mut harness, "back to list", |harness| {
        harness.app.view_mode() == ViewMode::List
    });
}

fn switch_layout(harness: &mut Harness<FinderApp>, label: &str) {
    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, label);
    harness.frame();
}

#[test]
fn all_twelve_layouts_switch_pane_count() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-layouts");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    let labels = [
        "Single pane",
        "Two columns",
        "Two rows",
        "Three columns",
        "Three rows",
        "One left, two right",
        "Two left, one right",
        "Four panes",
        "Four columns",
        "Four rows",
        "One left, three right",
        "Three left, one right",
    ];
    assert_eq!(labels.len(), PaneLayout::ALL.len());
    for (layout, label) in PaneLayout::ALL.into_iter().zip(labels) {
        switch_layout(&mut harness, label);
        assert_eq!(
            harness.app.layout(),
            layout,
            "layout after clicking {label}"
        );
        assert_eq!(
            harness.app.pane_count(),
            pane_layout_def(layout).slots.len(),
            "pane count for {label}"
        );
    }
}

#[test]
fn layout_change_preserves_pane_paths() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-layout-paths");
    std::fs::create_dir_all(fixture.root.join("Desktop")).unwrap();
    std::fs::write(fixture.root.join("Desktop").join("note.txt"), b"note").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    switch_layout(&mut harness, "Two columns");
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "second pane desktop", |harness| {
        harness.find(Role::Label, "note.txt").is_some()
    });
    let desktop_suffix = std::path::MAIN_SEPARATOR.to_string() + "Desktop";
    assert!(harness.app.pane_paths()[1].ends_with(&desktop_suffix));

    switch_layout(&mut harness, "Two rows");
    assert_eq!(harness.app.pane_count(), 2);
    let paths = harness.app.pane_paths();
    assert!(
        paths[1].ends_with(&desktop_suffix),
        "second pane kept path after same-count layout switch: {paths:?}"
    );

    switch_layout(&mut harness, "Single pane");
    assert_eq!(harness.app.pane_count(), 1);
    assert_eq!(harness.app.current_path(), fixture.root.to_string_lossy());
}

#[test]
fn sort_direction_keeps_selection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-sort-select");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();
    std::fs::write(fixture.root.join("c.txt"), b"ccc").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "c.txt").is_some()
    });
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();

    harness.click(Role::Label, "a.txt");
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![a.clone()]);

    harness.click(Role::Button, "Sort and group");
    harness.frame();
    harness.click(Role::Button, "Descending");
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![a.clone()]);
    assert_eq!(harness.app.pane(0).focus_path.as_deref(), Some(a.as_str()));
}

#[test]
fn sort_keeps_columns() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-sort-columns");
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    harness.click(Role::RadioButton, "Column view");
    wait_for(&mut harness, "column view", |harness| {
        harness.app.view_mode() == ViewMode::Columns && harness.find(Role::Label, "a.txt").is_some()
    });
    harness.click(Role::Label, "subdir");
    wait_for(&mut harness, "column child", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
    });

    harness.click(Role::Button, "Sort and group");
    harness.frame();
    harness.click(Role::Button, "Descending");
    harness.frame();
    assert!(harness.find(Role::Label, "child.txt").is_some());
}

#[test]
fn cross_pane_watch_keeps_other_pane() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-cross-watch");
    std::fs::create_dir_all(fixture.root.join("Desktop")).unwrap();
    std::fs::write(fixture.root.join("Desktop").join("note.txt"), b"note").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    switch_layout(&mut harness, "Two columns");
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "second pane desktop", |harness| {
        harness.find(Role::Label, "note.txt").is_some()
    });

    std::fs::write(fixture.root.join("Desktop").join("fresh.txt"), b"fresh").unwrap();
    wait_for(&mut harness, "watched fresh file", |harness| {
        harness.find(Role::Label, "fresh.txt").is_some()
    });
    assert_eq!(harness.app.pane(0).path, fixture.root.to_string_lossy());
    assert!(harness
        .app
        .pane(0)
        .entries
        .iter()
        .any(|entry| entry.logic.name == "a.txt"));
}

#[test]
fn empty_single_row_and_tiny_window() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-empty-tiny");
    std::fs::create_dir_all(fixture.root.join("empty")).unwrap();
    std::fs::write(fixture.root.join("solo.txt"), b"solo").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "solo.txt").is_some()
    });

    harness.double_click(Role::Label, "empty");
    wait_for(&mut harness, "empty folder message", |harness| {
        harness.find(Role::Label, "This folder is empty").is_some()
    });
    assert!(
        label_names(&harness).iter().any(|name| name == "0 items"),
        "labels: {:?}",
        label_names(&harness)
    );

    harness.click(Role::Button, "Back");
    wait_for(&mut harness, "back home", |harness| {
        harness.find(Role::Label, "solo.txt").is_some()
    });

    // 根目录里 empty 排在 solo.txt 前面，第一次 Down 选中 empty。
    harness.key(Key::Down);
    harness.frame();
    let empty = fixture.root.join("empty").to_string_lossy().into_owned();
    let solo = fixture.root.join("solo.txt").to_string_lossy().into_owned();
    assert_eq!(harness.app.selected_paths(), vec![empty]);

    harness.key(Key::Down);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![solo.clone()]);
    // 单行末尾再按 Down 停在最后一项。
    harness.key(Key::Down);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![solo]);

    harness.resize(300.0, 100.0);
    harness.frame();
}

#[test]
fn large_directory_through_app() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-large-app");
    for index in 0..300 {
        std::fs::write(fixture.root.join(format!("file-{index:03}.txt")), b"x").unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), app);
    wait_for(&mut harness, "file-000", |harness| {
        harness.find(Role::Label, "file-000.txt").is_some()
    });
    assert!(harness.all(Role::Label).len() < 200);

    harness.key(Key::End);
    harness.frame();
    wait_for(&mut harness, "file-299", |harness| {
        harness.find(Role::Label, "file-299.txt").is_some()
    });
}

#[test]
fn keyboard_selection_and_status() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-keys");
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();
    std::fs::write(fixture.root.join("c.txt"), b"ccc").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    let subdir = fixture.root.join("subdir").to_string_lossy().into_owned();
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let b = fixture.root.join("b.txt").to_string_lossy().into_owned();
    let c = fixture.root.join("c.txt").to_string_lossy().into_owned();

    harness.key(Key::Down);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![subdir.clone()]);
    assert!(label_names(&harness)
        .iter()
        .any(|name| name.starts_with("1 selected")));

    harness.key(Key::Down);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![a.clone()]);

    harness.hold_shift(true);
    harness.key(Key::Down);
    harness.frame();
    harness.hold_shift(false);
    assert_eq!(harness.app.selected_paths(), vec![a.clone(), b.clone()]);

    harness.key(Key::Home);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![subdir.clone()]);

    harness.key(Key::End);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![c.clone()]);

    harness.key(Key::Up);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![b.clone()]);

    harness.key(Key::PageUp);
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![subdir.clone()]);

    // ⌘O 打开选中的目录（回车现在是重命名）
    harness.ctx.set_keymap(build_keymap());
    harness.shortcut(Shortcut::parse("cmd-o").unwrap());
    wait_for(&mut harness, "enter subdir", |harness| {
        harness.app.current_path() == fixture.root.join("subdir").to_string_lossy()
            && harness.find(Role::Label, "child.txt").is_some()
    });
    harness.click(Role::Button, "Back");
    wait_for(&mut harness, "back home", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    // ⌘ 点击多选
    harness.click(Role::Label, "a.txt");
    harness.frame();
    harness.hold_command(true);
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    let selected = harness.app.selected_paths();
    assert!(selected.contains(&a));
    assert!(selected.contains(&b));
    assert!(label_names(&harness)
        .iter()
        .any(|name| name.starts_with("2 selected")));
}

#[test]
fn multi_pane_layouts_and_focus() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-panes");
    std::fs::create_dir_all(fixture.root.join("Desktop")).unwrap();
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    std::fs::write(fixture.root.join("Desktop").join("note.txt"), b"note").unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    assert_eq!(harness.app.pane_count(), 1);
    assert_eq!(harness.app.layout(), PaneLayout::Single);

    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Two columns");
    harness.frame();
    assert_eq!(harness.app.pane_count(), 2);
    assert_eq!(harness.app.layout(), PaneLayout::TwoColumns);
    assert_ne!(harness.app.active_pool(), 0);

    // 新窗格默认从 home 开始；点击侧栏导航激活窗格。
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "second pane desktop", |harness| {
        harness.find(Role::Label, "note.txt").is_some()
    });
    assert_eq!(
        harness.app.current_path(),
        fixture.root.join("Desktop").to_string_lossy()
    );
    assert_ne!(harness.app.active_pool(), 0);

    // 点击第一个窗格里的条目切换焦点。
    harness.click(Role::Label, "a.txt");
    harness.frame();
    assert_eq!(harness.app.active_pool(), 0);

    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Four panes");
    harness.frame();
    assert_eq!(harness.app.pane_count(), 4);
    assert_eq!(harness.app.layout(), PaneLayout::FourGrid);
    assert_eq!(harness.app.active_pool(), 3);

    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Single pane");
    harness.frame();
    assert_eq!(harness.app.pane_count(), 1);
    assert_eq!(harness.app.layout(), PaneLayout::Single);
    assert_eq!(harness.app.active_pool(), 0);
    assert_eq!(harness.app.current_path(), fixture.root.to_string_lossy());
    wait_for(&mut harness, "single pane home", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
}

#[test]
fn escape_and_blank_click_clear_pane_selection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-clear-selection");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    // 多选两个文件。
    harness.click(Role::Label, "a.txt");
    harness.frame();
    harness.hold_command(true);
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    assert_eq!(harness.app.selected_paths().len(), 2);

    // ESC 清空。
    harness.key(Key::Escape);
    harness.frame();
    assert!(
        harness.app.selected_paths().is_empty(),
        "ESC should clear selection"
    );

    // 再选中，点窗格下方空白清空。
    harness.click(Role::Label, "a.txt");
    harness.frame();
    assert_eq!(harness.app.selected_paths().len(), 1);
    let bottom = harness.snapshot().height as f32;
    harness.click_at((300.0, bottom - 90.0));
    harness.frame();
    assert!(
        harness.app.selected_paths().is_empty(),
        "clicking blank area should clear selection"
    );
}

#[test]
fn drag_from_blank_marquee_selects_entries() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-marquee");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    let a = harness.find(Role::Label, "a.txt").unwrap().rect();
    let b = harness.find(Role::Label, "b.txt").unwrap().rect();
    // 从下方空白处按下，向上拖过两行：两行都应在框内。
    let start = (a.x - 6.0, b.y + b.h + 30.0);
    let end = (a.x + a.w + 20.0, a.y - 4.0);
    harness.press_at(start);
    harness.move_to(((start.0 + end.0) / 2.0, (start.1 + end.1) / 2.0));
    harness.move_to(end);
    harness.release_at(end);
    harness.frame();
    let selected = harness.app.selected_paths();
    assert_eq!(
        selected.len(),
        2,
        "marquee should select both rows: {selected:?}"
    );
}

#[test]
fn type_to_search_selects_by_prefix_ignoring_leading_dot() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-type-search");
    std::fs::write(fixture.root.join("alpha.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("beta.txt"), b"b").unwrap();
    std::fs::write(fixture.root.join(".gitignore"), b"g").unwrap();
    std::fs::write(fixture.root.join("gamma.txt"), b"c").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    // 显示隐藏文件，让 .gitignore 出现在列表里。
    harness.click(Role::Button, "Toggle hidden files");
    wait_for(&mut harness, "dotfile shown", |harness| {
        harness.find(Role::Label, ".gitignore").is_some()
    });

    let gitignore = fixture
        .root
        .join(".gitignore")
        .to_string_lossy()
        .into_owned();
    let beta = fixture.root.join("beta.txt").to_string_lossy().into_owned();

    // 敲 "git"：忽略前导点，命中 .gitignore。
    harness.type_text("git");
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![gitignore.clone()]);

    // 敲非英文不触发，选择不变。
    harness.type_text("文");
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![gitignore.clone()]);

    // 稍后敲 "be"（新窗口）命中 beta.txt。
    harness.advance(Duration::from_millis(900));
    harness.type_text("be");
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![beta.clone()]);
}

#[test]
fn pane_splitters_resize_columns_and_rows() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-pane-splitters");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    // 两列：取最右侧分隔符（窗格列之间）向右拖，左列变宽。
    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Two columns");
    wait_for(&mut harness, "two columns laid out", |harness| {
        harness.app.layout() == PaneLayout::TwoColumns
            && harness.app.pane_sizes().columns.len() == 2
    });
    for _ in 0..3 {
        harness.frame();
    }
    let before = harness.app.pane_sizes().columns[0];
    let splitter = harness
        .all(Role::Splitter)
        .into_iter()
        .max_by(|a, b| a.center().0.total_cmp(&b.center().0))
        .expect("pane column splitter");
    let center = splitter.center();
    harness.drag_at(center, (center.0 + 60.0, center.1));
    for _ in 0..3 {
        harness.frame();
    }
    let after = harness.app.pane_sizes().columns[0];
    assert!(
        after > before + 20.0,
        "left column should widen: before {before}, after {after}"
    );

    // 左一右二：右列内部上下分隔符向下拖，上行变高。
    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "One left, two right");
    wait_for(&mut harness, "left one right two laid out", |harness| {
        harness.app.layout() == PaneLayout::MainLeftTwoRowsRight
            && harness.app.pane_sizes().rows.len() == 2
            && harness.app.pane_sizes().rows[1].len() == 2
    });
    for _ in 0..3 {
        harness.frame();
    }
    let before_row = harness.app.pane_sizes().rows[1][0];
    let vertical = harness
        .all(Role::Splitter)
        .into_iter()
        .filter(|splitter| splitter.rect().w > splitter.rect().h * 2.0)
        .max_by(|a, b| a.center().1.total_cmp(&b.center().1))
        .expect("vertical pane row splitter");
    let center = vertical.center();
    harness.drag_at(center, (center.0, center.1 + 40.0));
    for _ in 0..3 {
        harness.frame();
    }
    let after_row = harness.app.pane_sizes().rows[1][0];
    assert!(
        after_row > before_row + 10.0,
        "upper right pane should grow: before {before_row}, after {after_row}"
    );

    // 拖出来的尺寸随会话写回。
    harness.advance(Duration::from_millis(600));
    wait_for(&mut harness, "session saved pane sizes", |harness| {
        harness
            .app
            .setting_value(finder_desktop::logic::session::SESSION_KEY)
            .is_some_and(|raw| raw.contains("\"paneSizes\""))
    });
}

#[test]
fn omnibox_sort_filter_group() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-omnibox");
    std::fs::create_dir_all(fixture.root.join("sub")).unwrap();
    std::fs::write(fixture.root.join("sub").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("small.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("large.txt"), vec![b'x'; 100]).unwrap();
    std::fs::write(fixture.root.join(".hidden.txt"), b"h").unwrap();
    std::fs::write(fixture.root.join(".DS_Store"), b"s").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "small.txt").is_some()
    });
    assert!(harness.find(Role::Label, ".hidden.txt").is_none());
    assert!(harness.find(Role::Label, ".DS_Store").is_none());

    // 隐藏点文件切换：显示点文件，但系统文件仍隐藏。
    harness.click(Role::Button, "Toggle hidden files");
    wait_for(&mut harness, "dot file shown", |harness| {
        harness.find(Role::Label, ".hidden.txt").is_some()
    });
    assert!(harness.find(Role::Label, ".DS_Store").is_none());
    harness.click(Role::Button, "Toggle hidden files");
    wait_for(&mut harness, "dot file hidden", |harness| {
        harness.find(Role::Label, ".hidden.txt").is_none()
    });

    // 地址栏输入完整路径并回车
    harness.click(Role::Label, "~");
    wait_for_text_input(&mut harness);
    harness.type_text(&fixture.root.join("sub").to_string_lossy());
    harness.key(Key::Enter);
    wait_for(&mut harness, "omnibox navigate", |harness| {
        harness.app.current_path() == fixture.root.join("sub").to_string_lossy()
            && harness.find(Role::Label, "child.txt").is_some()
    });

    // 回 home，地址栏输入相对路径回车跳转（不再弹出建议列表）
    harness.click(Role::Link, &fixture.home_label());
    wait_for(&mut harness, "home again", |harness| {
        harness.find(Role::Label, "small.txt").is_some()
    });
    harness.click(Role::Label, "~");
    wait_for_text_input(&mut harness);
    harness.type_text("sub");
    harness.key(Key::Enter);
    wait_for(&mut harness, "relative path navigate", |harness| {
        harness.app.current_path() == fixture.root.join("sub").to_string_lossy()
    });

    // Esc 关闭地址栏
    harness.click(Role::Link, &fixture.home_label());
    wait_for(&mut harness, "home third", |harness| {
        harness.find(Role::Label, "small.txt").is_some()
    });
    harness.click(Role::Label, "~");
    wait_for_text_input(&mut harness);
    harness.key(Key::Escape);
    wait_for(&mut harness, "omnibox closed", |harness| {
        harness
            .find(Role::TextInput, "Click to edit path")
            .is_none()
    });

    // 分组折叠：点击分组头
    assert!(harness.find(Role::Label, "Folders").is_some());
    harness.click(Role::Label, "Folders");
    harness.frame();
    assert!(harness.find(Role::Label, "sub").is_none());
    harness.click(Role::Label, "Folders");
    harness.frame();
    assert!(harness.find(Role::Label, "sub").is_some());

    // 排序与分组弹层：按大小排序、切换方向、取消分组
    harness.click(Role::Button, "Sort and group");
    harness.frame();
    harness.click(Role::Button, "Sort by Size");
    harness.frame();
    let small_y = harness.get(Role::Label, "small.txt").rect().y;
    let large_y = harness.get(Role::Label, "large.txt").rect().y;
    assert!(
        small_y < large_y,
        "ascending by size should put small first"
    );
    harness.click(Role::Button, "Sort by Size");
    harness.frame();
    let small_y = harness.get(Role::Label, "small.txt").rect().y;
    let large_y = harness.get(Role::Label, "large.txt").rect().y;
    assert!(large_y < small_y, "second click should reverse order");
    harness.click(Role::Button, "Group by No grouping");
    harness.frame();
    assert!(harness.find(Role::Label, "Folders").is_none());
    assert!(harness.find(Role::Label, "sub").is_some());
}

#[test]
fn streaming_cancel_and_directory_watch() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-stream");
    for index in 0..1200 {
        std::fs::write(fixture.root.join(format!("file-{index:05}.txt")), b"x").unwrap();
    }
    std::fs::create_dir_all(fixture.root.join("Desktop")).unwrap();
    for index in 0..2000 {
        std::fs::write(
            fixture
                .root
                .join("Desktop")
                .join(format!("desk-{index:05}.txt")),
            b"y",
        )
        .unwrap();
    }
    std::fs::write(fixture.root.join("Desktop").join("note.txt"), b"note").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), app);
    wait_for(&mut harness, "streamed home listing", |harness| {
        harness.app.entry_count() == 1201 && !harness.app.is_loading()
    });
    assert!(harness.app.pane(0).error.is_none());
    // 虚拟滚动只渲染可见的少量行
    assert!(harness.all(Role::Label).len() < 200);

    // 快速导航：旧目录的流式结果按请求号丢弃
    harness.click(Role::Link, "Desktop");
    harness.click(Role::Link, &fixture.home_label());
    wait_for(&mut harness, "home after rapid nav", |harness| {
        harness.app.current_path() == fixture.root.to_string_lossy()
            && !harness.app.is_loading()
            && harness.app.entry_count() == 1201
    });
    harness.frame();
    assert_eq!(harness.app.entry_count(), 1201);
    assert!(harness.find(Role::Label, "note.txt").is_none());

    // 外部新增文件触发目录监听刷新（大目录里新条目可能不在可视窗口，按计数验证）
    std::fs::write(fixture.root.join("watch_new.txt"), b"new").unwrap();
    wait_for(&mut harness, "watch new file", |harness| {
        harness.app.entry_count() == 1202 && !harness.app.is_loading()
    });
    std::fs::remove_file(fixture.root.join("watch_new.txt")).unwrap();
    wait_for(&mut harness, "watch removed file", |harness| {
        harness.app.entry_count() == 1201 && !harness.app.is_loading()
    });
}

struct ListProbe {
    pane: PaneState,
    images: ImageCache,
}

impl App for ListProbe {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let mut pending = Vec::new();
        let mut actions = Vec::new();
        let settings = ThumbnailSettings::default();
        let mut ctx = ViewCtx {
            images: &mut self.images,
            pending: &mut pending,
            actions: &mut actions,
            now_ms: 1_700_000_000_000,
            thumbnail_settings: &settings,
            device_pixel_ratio: 1.0,
            icon_label_size: 12.0,
            show_icon_file_size: false,
        };
        views::render(ui, &mut self.pane, &mut ctx);
    }
}

fn synthetic_entries(count: usize) -> Vec<FileEntry> {
    (0..count)
        .map(|index| FileEntry {
            name: format!("file-{index:05}.txt"),
            path: format!("/probe/file-{index:05}.txt"),
            kind: EntryKind::File,
            size: index as u64,
            modified_ms: Some(index as i64),
            created_ms: None,
            accessed_ms: None,
            is_hidden: false,
            icon: IconDescriptor::fallback(),
        })
        .collect()
}

#[test]
fn large_directory_virtual_window() {
    let range = compute_window(3_000_000.0, 600.0, 30.0, 100_000, 10);
    assert!(range.end <= 100_000);
    assert!(range.end - range.start <= 40);
    let grid = compute_grid_window(0.0, 600.0, 120.0, 8, 100_000, 5);
    assert!(grid.end - grid.start <= 8 * 20);

    let mut pane = PaneState::new("/probe".to_owned());
    pane.merge_batch(synthetic_entries(100_000));
    pane.rebuild_groups(1_700_000_000_000);
    assert_eq!(pane.flat_indices.len(), 100_000);
    let probe = ListProbe {
        pane,
        images: ImageCache::new(finder_desktop::images::MAX_CACHE_BYTES),
    };
    let mut harness = Harness::with(Setup::new().size(900.0, 600.0), probe);
    harness.frame();
    let rendered = harness.all(Role::Label).len();
    assert!(rendered > 0 && rendered < 500, "rendered {rendered} labels");
    assert!(harness.find(Role::Label, "file-00000.txt").is_some());

    harness.app.pane.pending_scroll = Some(99_999);
    harness.frame();
    harness.frame();
    assert!(harness.find(Role::Label, "file-99999.txt").is_some());

    // 网格视图同样只渲染可见行
    harness.app.pane.view_mode = ViewMode::Grid;
    harness.app.pane.content_width = 900.0;
    harness.app.pane.pending_scroll = Some(99_999);
    harness.frame();
    harness.frame();
    harness.frame();
    let rendered = harness.all(Role::Label).len();
    assert!(
        rendered > 0 && rendered < 500,
        "grid rendered {rendered} labels"
    );
    assert!(harness.find(Role::Label, "file-99999.txt").is_some());
}

#[test]
fn nonexistent_path_falls_back_to_start_path_without_error() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-error");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    let missing = fixture.root.join("missing-dir");
    harness.click(Role::Label, "~");
    wait_for_text_input(&mut harness);
    harness.type_text(&missing.to_string_lossy());
    harness.key(Key::Enter);
    // 失效目录不再把原始错误抛到状态栏，直接回到配置的初始位置（夹具里 Downloads 不存在，
    // 落到 home）。
    wait_for(&mut harness, "fallback to home", |harness| {
        harness.app.current_path() == fixture.root.to_string_lossy()
            && harness.app.pane(0).error.is_none()
            && !harness.app.is_loading()
            && harness.find(Role::Label, "a.txt").is_some()
    });
}

#[test]
fn thumbnail_settings_are_loaded_from_setting_keys() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-thumb-settings");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    // 预先写入设置库，验证应用启动时按设置键读取缩略图策略。
    {
        let services = app_services::FinderServices::new();
        services
            .set_setting("document_thumbnails_image".into(), "false".into())
            .unwrap();
        services
            .set_setting("document_thumbnails_video".into(), "0".into())
            .unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    let settings = app.thumbnail_settings();
    assert!(settings.document_thumbnails);
    assert!(!settings.document_thumbnails_image);
    assert!(!settings.document_thumbnails_video);
    assert!(!settings.document_thumbnails_pdf);

    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
}

#[test]
fn tree_child_click_selects_and_enter_navigates() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-tree-child");
    std::fs::create_dir_all(fixture.root.join("subdir").join("nested")).unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    harness.click(Role::RadioButton, "Tree view");
    wait_for(&mut harness, "tree view", |harness| {
        harness.app.view_mode() == ViewMode::Tree && harness.find(Role::Label, "subdir").is_some()
    });

    // 点击目录名只选中，不展开。
    harness.click(Role::Label, "subdir");
    harness.frame();
    let subdir = fixture.root.join("subdir").to_string_lossy().into_owned();
    assert_eq!(harness.app.selected_paths(), vec![subdir.clone()]);
    assert!(harness.find(Role::Label, "child.txt").is_none());

    // 点击 chevron 才展开。
    let label = harness.get(Role::Label, "subdir").rect();
    harness.click_at((label.x - 36.0, label.y + label.h / 2.0));
    wait_for(&mut harness, "tree child", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
    });

    // 点击子目录：选中并保留子项路径焦点。
    let child = fixture
        .root
        .join("subdir")
        .join("nested")
        .to_string_lossy()
        .into_owned();
    harness.click(Role::Label, "nested");
    harness.frame();
    assert_eq!(harness.app.selected_paths(), vec![child.clone()]);

    // ⌘O 进入子目录（回车现在是重命名）。
    harness.ctx.set_keymap(build_keymap());
    harness.shortcut(Shortcut::parse("cmd-o").unwrap());
    wait_for(&mut harness, "enter nested", |harness| {
        harness.app.current_path() == child && harness.find(Role::Label, "a.txt").is_none()
    });
}

#[test]
fn gallery_enters_with_first_selected() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-gallery-select");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    assert!(harness.app.selected_paths().is_empty());

    harness.click(Role::RadioButton, "Gallery view");
    wait_for(&mut harness, "gallery view", |harness| {
        harness.app.view_mode() == ViewMode::Gallery
            && harness.find(Role::Button, "Next file").is_some()
    });
    let selected = harness.app.selected_paths();
    assert_eq!(selected.len(), 1);
}

#[test]
fn omnibox_enter_submits_typed_text_without_picking_suggestion() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-omnibox-text");
    std::fs::create_dir_all(fixture.root.join("sub")).unwrap();
    std::fs::write(fixture.root.join("sub").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("small.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "small.txt").is_some()
    });

    // 输入一个与建议值不同的路径：回车应提交输入文本本身。
    harness.click(Role::Label, "~");
    wait_for_text_input(&mut harness);
    let target = fixture.root.join("sub").to_string_lossy().into_owned();
    harness.type_text(&target);
    harness.key(Key::Enter);
    wait_for(&mut harness, "omnibox typed path", |harness| {
        harness.app.current_path() == fixture.root.join("sub").to_string_lossy()
            && harness.find(Role::Label, "child.txt").is_some()
    });
    assert!(harness
        .find(Role::TextInput, "Click to edit path")
        .is_none());
}

#[test]
fn sidebar_highlights_active_pane_and_follows_pane_switch() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-sidebar-recent");
    std::fs::create_dir_all(fixture.root.join("Desktop")).unwrap();
    std::fs::write(fixture.root.join("Desktop").join("note.txt"), b"note").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    assert!(harness
        .get(Role::Link, &fixture.home_label())
        .node
        .aria_current()
        .is_some());

    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Two columns");
    harness.frame();
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "second pane desktop", |harness| {
        harness.find(Role::Label, "note.txt").is_some()
    });
    assert!(
        harness
            .get(Role::Link, "Desktop")
            .node
            .aria_current()
            .is_some(),
        "active pane directory should be highlighted"
    );
    assert!(harness
        .get(Role::Link, &fixture.home_label())
        .node
        .aria_current()
        .is_none());

    // 切回第一个窗格，高亮跟着活动窗格回到 Home。
    harness.click(Role::Label, "a.txt");
    harness.frame();
    assert_eq!(harness.app.active_pool(), 0);
    assert!(harness
        .get(Role::Link, &fixture.home_label())
        .node
        .aria_current()
        .is_some());
    assert!(harness
        .get(Role::Link, "Desktop")
        .node
        .aria_current()
        .is_none());
}

#[test]
fn entries_carry_distinct_type_icons_for_views() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-type-icons");
    std::fs::create_dir_all(fixture.root.join("Docs")).unwrap();
    std::fs::write(fixture.root.join("pic.png"), b"png").unwrap();
    std::fs::write(fixture.root.join("doc.pdf"), b"pdf").unwrap();
    std::fs::write(fixture.root.join("note.txt"), b"txt").unwrap();
    std::fs::write(fixture.root.join("sheet.xlsx"), b"xls").unwrap();
    std::fs::write(fixture.root.join("423-3.image"), b"img").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "listing with all types", |harness| {
        harness.find(Role::Label, "sheet.xlsx").is_some()
    });
    let entries = harness.app.pane(0).entries.clone();
    let key_of = |name: &str| -> String {
        let entry = entries
            .iter()
            .find(|entry| entry.logic.name == name)
            .unwrap_or_else(|| panic!("missing entry {name}"));
        match &entry.icon {
            IconDescriptor::FileType { key, .. } => key.clone(),
            IconDescriptor::Folder { .. } => "folder".to_owned(),
            other => panic!("unexpected icon for {name}: {other:?}"),
        }
    };
    assert_eq!(key_of("Docs"), "folder");
    assert_eq!(key_of("pic.png"), "image");
    assert_eq!(key_of("423-3.image"), "image");
    assert_eq!(key_of("doc.pdf"), "pdf");
    assert_eq!(key_of("note.txt"), "text");
    assert_eq!(key_of("sheet.xlsx"), "sheet");

    // 每个类型对应的 SVG 资产互不相同，且文件夹图标不再是单色描边。
    let image_svg = finder_desktop::icons::icon_svg("image").unwrap();
    let pdf_svg = finder_desktop::icons::icon_svg("pdf").unwrap();
    let generic_svg = finder_desktop::icons::icon_svg("generic").unwrap();
    assert_ne!(image_svg, pdf_svg);
    assert_ne!(image_svg, generic_svg);
    assert_ne!(pdf_svg, generic_svg);
    let folder_svg = finder_desktop::icons::icon_svg("folder").unwrap();
    assert!(!folder_svg.contains("currentColor"));
}

#[test]
fn multi_pane_column_layouts_render_every_pane_inside_window() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-multi-columns");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    // 多窗格（尤其带列的双列/三列/四列/左主右二）每个窗格的导航按钮都在窗口内，按列排开。
    for (label, expected) in [
        ("Two columns", 2),
        ("Three columns", 3),
        ("Four columns", 4),
        ("Four panes", 4),
        ("One left, two right", 3),
    ] {
        switch_layout(&mut harness, label);
        harness.frame();
        let backs: Vec<cpui_test::Element> = harness
            .all(Role::Button)
            .into_iter()
            .filter(|element| element.name() == Some("Back"))
            .collect();
        assert_eq!(backs.len(), expected, "pane count for {label}");
        let mut spots: Vec<(i32, i32)> = backs
            .iter()
            .map(|element| {
                let rect = element.rect();
                assert!(
                    rect.x >= 0.0
                        && rect.x + rect.w <= 1200.0
                        && rect.y >= 0.0
                        && rect.y + rect.h <= 800.0,
                    "pane toolbar of {label} outside window: {rect:?}"
                );
                (rect.x.round() as i32, rect.y.round() as i32)
            })
            .collect();
        spots.sort_unstable();
        spots.dedup();
        assert_eq!(spots.len(), expected, "panes of {label} overlap: {spots:?}");
    }
}

#[test]
fn multi_pane_column_view_works_per_pane_and_switches_active() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-multi-column-view");
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    switch_layout(&mut harness, "Two columns");
    harness.frame();
    assert_eq!(harness.app.pane_count(), 2);
    assert_eq!(harness.app.active_pool(), 1);
    let right_x = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("Back"))
        .map(|element| element.rect().x)
        .fold(f32::MIN, f32::max);

    // 只在右窗格切到分栏视图，左窗格保持列表视图。
    let column_radio = harness
        .all(Role::RadioButton)
        .into_iter()
        .find(|element| element.name() == Some("Column view") && element.rect().x >= right_x)
        .expect("right pane column view radio");
    harness.click_at(column_radio.center());
    wait_for(&mut harness, "right pane column view", |harness| {
        harness.app.pane(1).view_mode == ViewMode::Columns
    });
    assert_eq!(harness.app.pane(0).view_mode, ViewMode::List);

    // 在右窗格分栏里点子目录：右窗格打开下一列，左窗格路径不变。
    harness.frame();
    let subdir = harness
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some("subdir") && element.rect().x >= right_x)
        .expect("subdir in right pane");
    harness.click_at(subdir.center());
    wait_for(&mut harness, "right pane next column", |harness| {
        harness
            .app
            .pane(1)
            .columns
            .iter()
            .any(|column| column.path.ends_with("subdir"))
    });
    wait_for(&mut harness, "child column", |harness| {
        harness
            .find(Role::Label, "child.txt")
            .is_some_and(|element| element.rect().x >= right_x)
    });
    assert_eq!(
        harness.app.pane(0).path,
        fixture.root.to_string_lossy().into_owned()
    );

    // 点左窗格里的条目切回左窗格为活动窗格。
    let left_file = harness
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some("a.txt") && element.rect().x < right_x)
        .expect("a.txt in left pane");
    harness.click_at(left_file.center());
    wait_for(&mut harness, "active back to left pane", |harness| {
        harness.app.active_pool() == 0
    });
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

#[test]
fn multi_pane_highlight_follows_active_pane() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-pane-highlight");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    switch_layout(&mut harness, "Two columns");
    harness.frame();
    assert_eq!(harness.app.active_pool(), 1);

    let theme = cpui::Theme::light();
    let active_toolbar = rgb(theme.accent.mix(theme.background, 0.86));
    // 非活动窗格工具条与底部状态栏同为灰色底。
    let idle_toolbar = rgb(theme.muted);
    let toolbar_pixel = |harness: &Harness<FinderApp>, back: &cpui_test::Element| {
        let rect = back.rect();
        pixel_at(harness, rect.x - 4.0, rect.y + 8.0)
    };
    let mut backs: Vec<cpui_test::Element> = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("Back"))
        .collect();
    assert_eq!(backs.len(), 2);
    backs.sort_by(|a, b| a.rect().x.total_cmp(&b.rect().x));
    let (left, right) = (&backs[0], &backs[1]);
    assert_eq!(
        toolbar_pixel(&harness, left),
        idle_toolbar,
        "left pane starts inactive"
    );
    assert_eq!(
        toolbar_pixel(&harness, right),
        active_toolbar,
        "right pane starts active"
    );

    // 点左窗格里的文件：高亮跟着切到左窗格。
    let right_x = right.rect().x;
    let left_file = harness
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some("a.txt") && element.rect().x < right_x)
        .expect("a.txt in left pane");
    harness.click_at(left_file.center());
    wait_for(&mut harness, "left pane active", |harness| {
        harness.app.active_pool() == 0
    });
    harness.frame();
    assert_eq!(
        toolbar_pixel(&harness, left),
        active_toolbar,
        "left pane is highlighted after click"
    );
    assert_eq!(
        toolbar_pixel(&harness, right),
        idle_toolbar,
        "right pane is dimmed after click"
    );

    // 再点右窗格里的文件：高亮回到右窗格。
    let right_file = harness
        .all(Role::Label)
        .into_iter()
        .find(|element| element.name() == Some("a.txt") && element.rect().x >= right_x)
        .expect("a.txt in right pane");
    harness.click_at(right_file.center());
    wait_for(&mut harness, "right pane active", |harness| {
        harness.app.active_pool() == 1
    });
    harness.frame();
    assert_eq!(
        toolbar_pixel(&harness, left),
        idle_toolbar,
        "left pane is dimmed again"
    );
    assert_eq!(
        toolbar_pixel(&harness, right),
        active_toolbar,
        "right pane is highlighted again"
    );
}

#[test]
fn pane_chrome_layers_outline_and_single_pane_not_highlighted() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-pane-chrome");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    let theme = cpui::Theme::light();
    let muted = rgb(theme.muted);
    let highlight = rgb(theme.accent.mix(theme.background, 0.86));
    let accent = rgb(theme.accent);
    let border = rgb(theme.border);
    let back = harness
        .find(Role::Button, "Back")
        .expect("back button")
        .rect();
    let toolbar_px = |harness: &Harness<FinderApp>| pixel_at(harness, back.x - 4.0, back.y + 8.0);
    let bottom_y = harness.snapshot().height as f32 - 14.0;

    // 单窗格：顶部工具条与底部状态栏都是灰色，窗格边缘没有强调色高亮。
    assert_eq!(toolbar_px(&harness), muted);
    assert_eq!(pixel_at(&harness, 400.0, bottom_y), muted);
    let single_accent: Vec<f32> = (0..1200)
        .map(|x| x as f32)
        .filter(|&x| pixel_at(&harness, x, 400.0) == accent)
        .collect();
    assert!(
        single_accent.is_empty(),
        "single pane should not highlight its edge: {single_accent:?}"
    );

    // 多窗格：每个窗格都画轮廓；活动窗格顶部、底部状态栏由灰变高亮色，整个边缘高亮且连续。
    switch_layout(&mut harness, "Two columns");
    harness.frame();
    assert_eq!(harness.app.active_pool(), 1);
    let mut backs: Vec<cpui_test::Element> = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("Back"))
        .collect();
    assert_eq!(backs.len(), 2);
    backs.sort_by(|a, b| a.rect().x.total_cmp(&b.rect().x));
    let left_x = backs[0].rect().x - 4.0;
    let right_x = backs[1].rect().x - 4.0;
    let left_y = backs[0].rect().y + 8.0;
    assert_eq!(pixel_at(&harness, left_x, left_y), muted);
    assert_eq!(pixel_at(&harness, right_x, left_y), highlight);
    assert_eq!(pixel_at(&harness, 400.0, bottom_y), muted);
    assert_eq!(pixel_at(&harness, 800.0, bottom_y), highlight);

    // 非活动窗格有中性轮廓（现在由无边框分隔条隔开，接缝比旧的 8 像素间隙略靠右）。
    let outline_xs: Vec<f32> = (0..1200)
        .map(|x| x as f32)
        .filter(|&x| pixel_at(&harness, x, 400.0) == border)
        .collect();
    assert!(
        outline_xs.iter().any(|&x| (600.0..760.0).contains(&x)),
        "inactive pane should draw an outline: {outline_xs:?}"
    );

    // 活动窗格边缘：左右两边都是强调色，左边线从上到下连续不断。
    let accent_xs: Vec<f32> = (0..1200)
        .map(|x| x as f32)
        .filter(|&x| pixel_at(&harness, x, 400.0) == accent)
        .collect();
    let left_edge = *accent_xs
        .iter()
        .find(|&&x| x > 600.0)
        .expect("active pane left edge");
    let right_edge = *accent_xs
        .iter()
        .rev()
        .find(|&&x| x < 1200.0)
        .expect("active pane right edge");
    assert!(right_edge > left_edge + 400.0);
    let mid_x = ((left_edge + right_edge) / 2.0).round();
    let top_edge = (0..400)
        .map(|y| y as f32)
        .find(|&y| pixel_at(&harness, mid_x, y) == accent)
        .expect("active pane top edge");
    let bottom_edge = (0..800)
        .map(|y| y as f32)
        .rev()
        .find(|&y| pixel_at(&harness, mid_x, y) == accent)
        .expect("active pane bottom edge");
    assert!(bottom_edge - top_edge > 650.0);
    let height = bottom_edge - top_edge;
    let left_ys: Vec<f32> = (top_edge as u32..=bottom_edge as u32)
        .map(|y| y as f32)
        .filter(|&y| pixel_at(&harness, left_edge, y) == accent)
        .collect();
    assert!(
        left_ys.len() as f32 >= height - 30.0,
        "active pane left edge should be continuous, got {} of {height}",
        left_ys.len()
    );
    let right_ys: Vec<f32> = (top_edge as u32..=bottom_edge as u32)
        .map(|y| y as f32)
        .filter(|&y| pixel_at(&harness, right_edge, y) == accent)
        .collect();
    assert!(
        right_ys.len() as f32 >= height - 30.0,
        "active pane right edge should be continuous, got {} of {height}",
        right_ys.len()
    );
    for x in (left_edge as u32 + 20)..(right_edge as u32 - 20) {
        assert_eq!(
            pixel_at(&harness, x as f32, top_edge),
            accent,
            "active pane top edge broken at x={x}"
        );
        assert_eq!(
            pixel_at(&harness, x as f32, bottom_edge),
            accent,
            "active pane bottom edge broken at x={x}"
        );
    }
}

#[test]
fn grid_columns_follow_width_zoom_and_panes() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-grid-columns");
    for i in 0..40 {
        std::fs::write(fixture.root.join(format!("file-{i:02}.txt")), b"x").unwrap();
    }
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "file-00.txt").is_some()
    });
    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "grid view", |harness| {
        harness.app.view_mode() == ViewMode::Grid
            && harness.find(Role::Label, "file-00.txt").is_some()
    });
    // 1200 宽、默认缩放下是 8 列（格子至少容纳首行 8 个汉字，左右各留 8）。
    wait_for(&mut harness, "grid 9 cols", |harness| {
        harness.app.pane(0).grid_columns == 9
    });

    // 窗口变窄：每行列数跟着可视区域宽度变少，恢复宽度后变回来。
    harness.resize(900.0, 700.0);
    wait_for(&mut harness, "grid 6 cols after resize", |harness| {
        harness.app.pane(0).grid_columns == 6
    });
    harness.resize(1200.0, 800.0);
    wait_for(&mut harness, "grid 9 cols after restore", |harness| {
        harness.app.pane(0).grid_columns == 9
    });

    // cmd+ / cmd- 放大缩小图标与文件名，每行列数随之减少、恢复。
    harness.shortcut(Shortcut::parse("cmd-shift-=").unwrap());
    wait_for(&mut harness, "grid 8 cols zoom in", |harness| {
        harness.app.pane(0).grid_columns == 8
    });
    harness.shortcut(Shortcut::parse("cmd-shift-=").unwrap());
    wait_for(&mut harness, "grid 7 cols zoom in", |harness| {
        harness.app.pane(0).grid_columns == 7
    });
    harness.shortcut(Shortcut::parse("cmd--").unwrap());
    harness.shortcut(Shortcut::parse("cmd--").unwrap());
    wait_for(&mut harness, "grid 9 cols zoom back", |harness| {
        harness.app.pane(0).grid_columns == 9
    });

    // 多窗格：每个窗格按自己的可用宽度算列数。
    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, "Two columns");
    wait_for(&mut harness, "two panes", |harness| {
        harness.app.pane_count() == 2
    });
    wait_for(&mut harness, "left pane narrows to 4 cols", |harness| {
        harness.app.pane(0).grid_columns == 4
    });
    let right_file = harness
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("file-00.txt"))
        .max_by(|left, right| left.rect().x.total_cmp(&right.rect().x))
        .expect("file-00.txt in right pane");
    harness.click_at(right_file.center());
    wait_for(&mut harness, "right pane active", |harness| {
        harness.app.active_pool() == 1
    });
    harness.shortcut(Shortcut::parse("cmd-1").unwrap());
    wait_for(&mut harness, "right pane grid 4 cols", |harness| {
        harness.app.pane(1).view_mode == ViewMode::Grid && harness.app.pane(1).grid_columns == 4
    });
}

#[test]
fn grid_icons_top_align_when_labels_use_one_or_two_lines() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-grid-icon-align");
    let long_name = "这是一个非常非常长的中文文件名.txt";
    std::fs::write(fixture.root.join("short.txt"), b"x").unwrap();
    std::fs::write(fixture.root.join(long_name), b"x").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "grid entries", |harness| {
        harness.find(Role::Label, "short.txt").is_some()
            && harness.find(Role::Label, long_name).is_some()
    });
    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "grid icons", |harness| {
        harness
            .all(Role::Image)
            .iter()
            .any(|element| element.name() == Some("drag short.txt"))
            && harness
                .all(Role::Image)
                .iter()
                .any(|element| element.name() == Some(format!("drag {long_name}").as_str()))
    });
    let icon_y = |name: &str| {
        harness
            .all(Role::Image)
            .into_iter()
            .find(|element| element.name() == Some(format!("drag {name}").as_str()))
            .unwrap_or_else(|| panic!("missing icon for {name}"))
            .rect()
            .y
    };
    let short_y = icon_y("short.txt");
    let long_y = icon_y(long_name);
    assert!(
        (short_y - long_y).abs() < 0.5,
        "图标应顶部对齐：short={short_y}, long={long_y}"
    );
}

#[test]
fn list_font_stays_fixed_under_zoom() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-list-font");
    std::fs::write(fixture.root.join("alpha.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    assert_eq!(harness.app.view_mode(), ViewMode::List);
    let name_height = |harness: &Harness<FinderApp>| {
        harness
            .find(Role::Label, "alpha.txt")
            .expect("alpha.txt label")
            .rect()
            .h
    };
    let header_height = |harness: &Harness<FinderApp>| {
        harness
            .find(Role::Button, "Name ▲")
            .or_else(|| harness.find(Role::Button, "Name ▼"))
            .expect("name sort header")
            .rect()
            .h
    };
    let before_name = name_height(&harness);
    let before_header = header_height(&harness);

    harness.shortcut(Shortcut::parse("cmd-shift-=").unwrap());
    wait_for(&mut harness, "zoomed in", |harness| {
        harness.app.pane(0).view_scale_index == 2
    });
    harness.frame();
    assert_eq!(name_height(&harness), before_name);
    assert_eq!(header_height(&harness), before_header);

    harness.shortcut(Shortcut::parse("cmd--").unwrap());
    harness.shortcut(Shortcut::parse("cmd--").unwrap());
    wait_for(&mut harness, "zoomed out", |harness| {
        harness.app.pane(0).view_scale_index == 0
    });
    harness.frame();
    assert_eq!(name_height(&harness), before_name);
    assert_eq!(header_height(&harness), before_header);
}

/// 1×1 纯绿像素的合法 PNG（与 cpui::Bitmap::from_png 兼容）。
const PNG_GREEN_1X1: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0xF8, 0xCF, 0xF0,
    0x1F, 0x00, 0x04, 0x01, 0x01, 0xFF, 0x71, 0xEB, 0x47, 0xE5, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

#[test]
fn app_bundle_requests_native_icon_and_accepts_bitmap() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-app-icon");
    let app_dir = fixture.root.join("Demo.app");
    std::fs::create_dir_all(app_dir.join("Contents")).unwrap();
    std::fs::write(fixture.root.join("note.txt"), b"txt").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), app);
    wait_for(&mut harness, "listing with Demo.app", |harness| {
        harness.find(Role::Label, "Demo.app").is_some()
    });
    let entries = harness.app.pane(0).entries.clone();
    let demo = entries
        .iter()
        .find(|entry| entry.logic.name == "Demo.app")
        .expect("Demo.app entry");
    let path = match &demo.icon {
        IconDescriptor::AppIcon { path } => path.clone(),
        other => panic!("expected AppIcon for .app bundle, got {other:?}"),
    };
    assert_eq!(path, app_dir.to_string_lossy());

    // 视图第一帧就会请求系统原生图标（即使缩略图默认开关不影响它）。
    let key = format!("app:{path}");
    wait_for(&mut harness, "native app icon requested", |harness| {
        harness.app.debug_image_requested(&key)
    });

    // 后台把位图送回来：写入缓存，不再重复请求。
    let bitmap = cpui::Bitmap::from_png(PNG_GREEN_1X1).expect("green png");
    harness.app.debug_send_event(AppEvent::ImageLoaded {
        key: key.clone(),
        bitmap: Some(bitmap),
    });
    wait_for(&mut harness, "native app icon cached", |harness| {
        harness.app.debug_image_cached(&key)
    });
}

struct AppIconProbe {
    pane: PaneState,
    images: ImageCache,
    pending: Vec<(String, finder_desktop::images::ImageKind)>,
}

impl App for AppIconProbe {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.pending.clear();
        let mut actions = Vec::new();
        let settings = ThumbnailSettings::default();
        let mut ctx = ViewCtx {
            images: &mut self.images,
            pending: &mut self.pending,
            actions: &mut actions,
            now_ms: 1_700_000_000_000,
            thumbnail_settings: &settings,
            device_pixel_ratio: 1.0,
            icon_label_size: 12.0,
            show_icon_file_size: false,
        };
        views::render(ui, &mut self.pane, &mut ctx);
    }
}

#[test]
fn app_bundle_native_icon_rendered_in_every_view() {
    let app_path = "/Applications/Demo.app".to_owned();
    let entry = FileEntry {
        name: "Demo.app".into(),
        path: app_path.clone(),
        kind: EntryKind::Directory,
        size: 0,
        modified_ms: Some(1),
        created_ms: None,
        accessed_ms: None,
        is_hidden: false,
        icon: IconDescriptor::AppIcon {
            path: app_path.clone(),
        },
    };
    let key = format!("app:{app_path}");
    for mode in [
        ViewMode::List,
        ViewMode::Grid,
        ViewMode::Columns,
        ViewMode::Tree,
        ViewMode::Gallery,
    ] {
        let mut pane = PaneState::new("/Applications".to_owned());
        pane.merge_batch(vec![entry.clone()]);
        pane.rebuild_groups(1_700_000_000_000);
        pane.view_mode = mode;
        pane.content_width = 900.0;
        let mut harness = Harness::with(
            Setup::new().size(900.0, 600.0),
            AppIconProbe {
                pane,
                images: ImageCache::new(finder_desktop::images::MAX_CACHE_BYTES),
                pending: Vec::new(),
            },
        );
        harness.frame();
        // 首帧在 Harness::with 里已渲染过：请求要么还在本轮 pending 里，要么已被标记为加载中。
        let requested = harness.app.pending.iter().any(|(pending_key, kind)| {
            pending_key == &key
                && matches!(kind, finder_desktop::images::ImageKind::AppIcon { path } if path == &app_path)
        });
        assert!(
            requested || harness.app.images.is_pending(&key),
            "{mode:?} should request the native app icon, pending: {:?}",
            harness.app.pending
        );

        // 位图到位后：命中缓存，不再排加载。
        let bitmap = cpui::Bitmap::from_png(PNG_GREEN_1X1).expect("green png");
        harness.app.images.finish_pending(&key, Some(bitmap));
        harness.frame();
        assert!(
            harness.app.pending.is_empty(),
            "{mode:?} should reuse the cached native app icon, pending: {:?}",
            harness.app.pending
        );
        if mode == ViewMode::List {
            // 列表视图里图标在名称左侧：画出来的应是注入的绿色位图，而不是回退 SVG。
            let label = harness
                .find(Role::Label, "Demo.app")
                .expect("Demo.app label");
            let rect = label.rect();
            let icon_x = rect.x - 17.0;
            let icon_y = rect.y + rect.h / 2.0;
            let snapshot = harness.snapshot();
            let index = (icon_y.round() as u32 * snapshot.width + icon_x.round() as u32) as usize;
            assert_eq!(
                snapshot.pixels[index] & 0xffffff,
                0x00ff00,
                "list view should draw the native app icon bitmap"
            );
        }
    }
}

#[test]
fn applications_view_merges_system_apps_group() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _fixture = Fixture::new("s4-applications");
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Link, "Applications").is_some()
    });
    harness.click(Role::Link, "Applications");
    wait_for(&mut harness, "applications loaded", |harness| {
        let pane = harness.app.pane(0);
        pane.path == "/Applications" && !pane.loading && !pane.entries.is_empty()
    });
    assert!(
        harness
            .app
            .pane(0)
            .entries
            .iter()
            .any(|entry| entry.is_dir() && entry.logic.path.starts_with("/System/Applications/")),
        "applications view should merge system app entries"
    );
    wait_for(&mut harness, "system apps group header", |harness| {
        harness.find(Role::Label, "System Apps").is_some()
    });
}

#[test]
fn list_view_compact_header_left_aligned_tooltip_and_column_resize() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-list-layout");
    let long_name =
        "very_long_filename_that_should_truncate_cleanly_in_the_name_column_0123456789.txt";
    std::fs::write(fixture.root.join(long_name), vec![b'x'; 2048]).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "long file listed", |harness| {
        harness.find(Role::Label, long_name).is_some()
    });

    // 标题行降低高度：列头按钮高 20（小于数据行高 30），四列在同一行且列间留 12 像素间距。
    let name_hdr = harness
        .find(Role::Button, "Name ▲")
        .or_else(|| harness.find(Role::Button, "Name ▼"))
        .expect("name header")
        .rect();
    let mod_hdr = harness
        .find(Role::Button, "Date Modified")
        .expect("modified header")
        .rect();
    let size_hdr = harness
        .find(Role::Button, "Size")
        .expect("size header")
        .rect();
    let kind_hdr = harness
        .find(Role::Button, "Kind")
        .expect("kind header")
        .rect();
    assert_eq!(name_hdr.h, 20.0, "compact header button height");
    assert!((mod_hdr.y - name_hdr.y).abs() < 0.6);
    assert!((size_hdr.y - name_hdr.y).abs() < 0.6);
    assert!((kind_hdr.y - name_hdr.y).abs() < 0.6);
    assert!(
        (mod_hdr.x - (name_hdr.x + name_hdr.w) - 12.0).abs() < 1.0,
        "gap between Name and Date Modified should be 12"
    );
    assert!(
        (size_hdr.x - (mod_hdr.x + mod_hdr.w) - 12.0).abs() < 1.0,
        "gap between Date Modified and Size should be 12"
    );
    assert!(
        (kind_hdr.x - (size_hdr.x + size_hdr.w) - 12.0).abs() < 1.0,
        "gap between Size and Kind should be 12"
    );

    // 超长名称在名称列内截断，不侵占修改日期列；大小列改为左对齐。
    let name_label = harness.find(Role::Label, long_name).unwrap().rect();
    assert!(
        name_label.x + name_label.w <= mod_hdr.x - 10.0,
        "long name should stay truncated inside Name column: name={name_label:?}, mod={mod_hdr:?}"
    );
    let size_label = harness
        .all(Role::Label)
        .into_iter()
        .find(|el| {
            el.name()
                .is_some_and(|text| text.contains("KB") || text.contains("2,048") || text == "2 KB")
        })
        .expect("size cell label")
        .rect();
    assert!(
        (size_label.x - size_hdr.x).abs() < 3.0,
        "Size column should be left-aligned with its header: size={size_label:?}, hdr={size_hdr:?}"
    );

    // 鼠标悬停行显示完整文件名的 tooltip。
    harness.move_to((name_label.x + 10.0, name_label.y + name_label.h / 2.0));
    harness.advance(std::time::Duration::from_millis(800));
    harness.frame();
    let labels: Vec<String> = harness
        .all(Role::Label)
        .into_iter()
        .filter_map(|el| el.name().map(str::to_owned))
        .collect();
    assert!(
        labels.iter().any(|name| name == long_name),
        "hovering a list row should display the full name in a tooltip, labels: {labels:?}"
    );

    // 拖动「Resize Name」分隔条调整列宽，修改日期列随之右移。
    let resize_handle = harness
        .find(Role::Image, "Resize Name")
        .expect("Resize Name handle")
        .rect();
    let width_before = harness.app.pane(0).column_widths[0];
    let mod_x_before = mod_hdr.x;
    let start = (
        resize_handle.x + resize_handle.w / 2.0,
        resize_handle.y + resize_handle.h / 2.0,
    );
    harness.drag_at(start, (start.0 + 70.0, start.1));
    harness.frame();
    let width_after = harness.app.pane(0).column_widths[0];
    let mod_x_after = harness
        .find(Role::Button, "Date Modified")
        .expect("modified header after drag")
        .rect()
        .x;
    assert!(
        width_after - width_before >= 60.0,
        "dragging Resize Name should widen column 0: before={width_before}, after={width_after}"
    );
    assert!(
        mod_x_after - mod_x_before >= 60.0,
        "Date Modified header should shift right: before={mod_x_before}, after={mod_x_after}"
    );
}

#[test]
fn list_view_horizontal_scroll_is_per_pane_and_syncs_header() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s4-list-hscroll");
    std::fs::write(fixture.root.join("sample.txt"), b"hello").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1000.0, 700.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "sample.txt").is_some()
    });

    // 切到双列布局：每个窗格宽约 400px，小于四列总宽（~742px），各自出现横向滚动。
    harness.click(Role::Button, "Pane layout");
    wait_for(&mut harness, "layout popover", |harness| {
        harness.find(Role::Button, "Two columns").is_some()
    });
    harness.click(Role::Button, "Two columns");
    wait_for(&mut harness, "two panes rendered", |harness| {
        harness
            .all(Role::Button)
            .into_iter()
            .filter(|el| el.name() == Some("Date Modified"))
            .count()
            == 2
    });
    harness.frame();

    let sorted_headers = |harness: &Harness<FinderApp>| -> Vec<cpui::Rect> {
        let mut rects: Vec<_> = harness
            .all(Role::Button)
            .into_iter()
            .filter(|el| el.name() == Some("Date Modified"))
            .map(|el| el.rect())
            .collect();
        rects.sort_by(|a, b| a.x.total_cmp(&b.x));
        rects
    };
    let row_y = harness
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some("sample.txt"))
        .expect("sample.txt label")
        .rect()
        .y;
    let sorted_rows = |harness: &Harness<FinderApp>| -> Vec<cpui::Rect> {
        let mut rects: Vec<_> = harness
            .all(Role::Label)
            .into_iter()
            .filter(|el| el.name() == Some("sample.txt") && el.rect().y == row_y)
            .map(|el| el.rect())
            .collect();
        rects.sort_by(|a, b| a.x.total_cmp(&b.x));
        rects
    };

    let hdr_before = sorted_headers(&harness);
    let row_before = sorted_rows(&harness);
    assert_eq!(hdr_before.len(), 2);
    assert_eq!(row_before.len(), 2);

    // 在左窗格列表区域横向滚动：左窗格表头和行同步左移，右窗格保持不动。
    let left_pt = (row_before[0].x + 20.0, row_before[0].y + 10.0);
    harness.scroll_at(left_pt, 120.0, 0.0);
    harness.advance(std::time::Duration::from_millis(400));
    harness.frame();
    let hdr_after = sorted_headers(&harness);
    let row_after = sorted_rows(&harness);
    let hdr_delta = hdr_before[0].x - hdr_after[0].x;
    let row_delta = row_before[0].x - row_after[0].x;
    assert!(
        hdr_delta > 20.0,
        "left pane header should scroll horizontally: before={}, after={}",
        hdr_before[0].x,
        hdr_after[0].x
    );
    assert!(
        (hdr_delta - row_delta).abs() < 2.0,
        "header and row horizontal scroll should stay in lockstep: hdr_delta={hdr_delta}, row_delta={row_delta}"
    );
    assert!(
        (hdr_after[1].x - hdr_before[1].x).abs() < 1.0,
        "right pane should not scroll when left pane scrolls: before={}, after={}",
        hdr_before[1].x,
        hdr_after[1].x
    );
}

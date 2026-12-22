//! S6 第 28 行：启动时恢复会话与目录偏好。
//!
//! 覆盖：快照往返字段一致（纯函数）、启动恢复、500ms 防抖写回、失效目录回退、
//! 目录偏好应用、合并时保留未知字段、工具条重置目录偏好。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::Shortcut;
use cpui_test::{Harness, Role, Setup};
use finder_desktop::logic::panes::PaneLayout;
use finder_desktop::logic::path::History;
use finder_desktop::logic::session::{
    parse_session, serialize_session, SessionSnapshot, ViewMode, SESSION_KEY,
};
use finder_desktop::logic::sort::{
    GroupField, SortField, SortPriority, SortSettings, DEFAULT_SORT,
};
use finder_desktop::shortcuts::build_keymap;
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
        let root = std::env::temp_dir().join(format!("finder-sess-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-sess-{name}-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&db_root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&db_root).unwrap();
        // 导航会把目录解析成真实路径（展开符号链接）；临时目录常位于 /tmp 符号链接下，
        // 先规范化，避免测试里保存的偏好路径与导航后的真实路径对不上。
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

    fn subdir(&self) -> PathBuf {
        self.root.join("subdir")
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
    for _ in 0..500 {
        harness.frame();
        if check(harness) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn wait_for_db<F>(harness: &mut Harness<FinderApp>, what: &str, check: F)
where
    F: Fn() -> bool,
{
    for _ in 0..500 {
        harness.frame();
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn custom_sort() -> SortSettings {
    SortSettings {
        sort_field: SortField::Modified,
        sort_ascending: false,
        sort_priority: SortPriority::Files,
        group_field: GroupField::Size,
    }
}

#[test]
fn session_snapshot_round_trip_preserves_fields() {
    let snapshot = SessionSnapshot {
        path: "/Users/demo/projects".into(),
        history: History {
            entries: vec!["/Users/demo".into(), "/Users/demo/projects".into()],
            index: 1,
        },
        recent: vec!["/Users/demo".into(), "/Users/demo/projects".into()],
        view_mode: ViewMode::Columns,
        layout: Some("TwoColumns".into()),
        panes: Some(vec!["/Users/demo/projects".into(), "/Users/demo".into()]),
        active_pane: Some(1),
        sort: Some(custom_sort()),
    };
    let json = serialize_session(&snapshot);
    let parsed = parse_session(Some(&json), "/fallback");
    assert_eq!(parsed, snapshot);
}

#[test]
fn startup_restores_session_snapshot() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("restore");
    let subdir = fixture.subdir();
    std::fs::create_dir_all(&subdir).unwrap();
    std::fs::write(subdir.join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("root.txt"), b"root").unwrap();

    let root_s = fixture.root.to_string_lossy().into_owned();
    let sub_s = subdir.to_string_lossy().into_owned();
    {
        let services = app_services::FinderServices::new();
        let raw = format!(
            r#"{{"path":{},"history":{{"entries":[{},{}],"index":1}},"recent":[{}],"viewMode":"columns","layout":"TwoColumns","panes":[{},{}],"activePane":0,"sort":{{"sortField":"Modified","sortAscending":false,"sortPriority":"Files","groupField":"Size"}}}}"#,
            serde_str(&sub_s),
            serde_str(&root_s),
            serde_str(&sub_s),
            serde_str(&root_s),
            serde_str(&sub_s),
            serde_str(&root_s),
        );
        services.set_setting(SESSION_KEY.into(), raw).unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    // 首帧前已恢复：路径、历史、视图、排序、布局。
    assert_eq!(app.current_path(), sub_s);
    assert_eq!(app.view_mode(), ViewMode::Columns);
    assert_eq!(app.layout(), PaneLayout::TwoColumns);
    assert_eq!(app.pane(0).sort, custom_sort());
    assert_eq!(
        app.pane(0).history.entries,
        vec![root_s.clone(), sub_s.clone()]
    );
    assert_eq!(app.pane(0).history.index, 1);

    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "restored listing", |harness| {
        harness.app.entry_count() > 0 && harness.find(Role::Label, "child.txt").is_some()
    });
    assert_eq!(harness.app.current_path(), sub_s);
}

#[test]
fn session_save_is_debounced_500ms() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("debounce");
    std::fs::create_dir_all(fixture.subdir()).unwrap();
    std::fs::write(fixture.subdir().join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("root.txt"), b"root").unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "root.txt").is_some()
    });

    let services = app_services::FinderServices::new();
    assert!(services.get_setting(SESSION_KEY.into()).unwrap().is_none());

    harness.double_click(Role::Label, "subdir");
    wait_for(&mut harness, "subdir listing", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
    });

    // 防抖窗口内不写回。
    harness.advance(Duration::from_millis(100));
    harness.frame();
    std::thread::sleep(Duration::from_millis(60));
    harness.frame();
    assert!(
        services.get_setting(SESSION_KEY.into()).unwrap().is_none(),
        "session must not be saved before the 500ms debounce"
    );

    // 超过 500ms 后写回，内容是当前目录。
    harness.advance(Duration::from_millis(500));
    let sub_s = fixture.subdir().to_string_lossy().into_owned();
    wait_for_db(&mut harness, "session saved", || {
        services
            .get_setting(SESSION_KEY.into())
            .ok()
            .flatten()
            .is_some_and(|raw| raw.contains(&sub_s))
    });
}

#[test]
fn invalid_session_directory_falls_back_to_home_keeping_fields() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("fallback");
    std::fs::write(fixture.root.join("root.txt"), b"root").unwrap();
    let root_s = fixture.root.to_string_lossy().into_owned();
    let missing = format!("{}/no-such-dir", root_s);

    {
        let services = app_services::FinderServices::new();
        let raw = format!(
            r#"{{"path":{},"history":{{"entries":[{},{}],"index":1}},"viewMode":"list","layout":"TwoColumns","sort":{{"sortField":"Size","sortAscending":true,"sortPriority":"Folders","groupField":"Type"}}}}"#,
            serde_str(&missing),
            serde_str(&root_s),
            serde_str(&missing),
        );
        services.set_setting(SESSION_KEY.into(), raw).unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    assert_eq!(app.current_path(), root_s);
    assert_eq!(app.view_mode(), ViewMode::List);
    assert_eq!(app.layout(), PaneLayout::TwoColumns);
    assert_eq!(
        app.pane(0).sort,
        SortSettings {
            sort_field: SortField::Size,
            sort_ascending: true,
            sort_priority: SortPriority::Folders,
            group_field: GroupField::Type,
        }
    );
    // 历史保留，末项替换为回退后的 home，避免后退又跳回失效路径。
    assert_eq!(
        app.pane(0).history.entries,
        vec![root_s.clone(), root_s.clone()]
    );
    assert_eq!(app.pane(0).history.index, 1);
    // 快照没有窗格路径列表时，其余窗格补默认起始路径（此处未设置且不存在，回退 home）。
    assert_eq!(app.pane(1).path, root_s);

    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "fallback listing", |harness| {
        harness
            .all(Role::Label)
            .iter()
            .any(|element| element.name() == Some("root.txt"))
    });
    assert!(harness.app.pane(0).error.is_none());
}

#[test]
fn directory_preferences_apply_merge_unknown_fields_and_reset() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("dirprefs");
    let subdir = fixture.subdir();
    std::fs::create_dir_all(&subdir).unwrap();
    std::fs::write(subdir.join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("root.txt"), b"root").unwrap();
    let sub_s = subdir.to_string_lossy().into_owned();

    // 预写目录偏好：网格视图、按修改时间降序、文件优先、按大小分组，并带未知字段。
    {
        let services = app_services::FinderServices::new();
        services
            .save_directory_preferences(
                sub_s.clone(),
                r#"{"ViewMode":0,"Sort":1,"Ascending":false,"Priority":0,"GroupField":3,"UnknownField":"keep-me","Filters":{"FileName":"x"}}"#.into(),
            )
            .unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1700.0, 900.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "root.txt").is_some()
    });

    harness.double_click(Role::Label, "subdir");
    wait_for(&mut harness, "prefs applied", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
            && harness.app.view_mode() == ViewMode::Grid
            && harness.app.pane(0).sort == custom_sort()
    });
    assert_eq!(harness.app.current_path(), sub_s);

    // 改成列表视图：合并写回时保留未知字段，并更新 PascalCase 字段。
    harness.click(Role::RadioButton, "List view");
    let services = app_services::FinderServices::new();
    wait_for_db(&mut harness, "merged prefs saved", || {
        services
            .get_directory_preferences(sub_s.clone())
            .ok()
            .flatten()
            .is_some_and(|raw| {
                raw.contains("\"UnknownField\":\"keep-me\"")
                    && raw.contains("\"Filters\"")
                    && raw.contains("\"ViewMode\":1")
            })
    });
    assert_eq!(harness.app.view_mode(), ViewMode::List);

    // 再切到网格视图，然后点工具条「重置设置」：写回空对象并恢复全局默认。
    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "grid view", |harness| {
        harness.app.view_mode() == ViewMode::Grid
    });
    harness.click(Role::Button, "Sort and group");
    harness.frame();
    harness.click(Role::Button, "Reset settings");
    harness.frame();
    wait_for_db(&mut harness, "prefs reset", || {
        services
            .get_directory_preferences(sub_s.clone())
            .ok()
            .flatten()
            .as_deref()
            == Some("{}")
    });
    wait_for(&mut harness, "global defaults restored", |harness| {
        harness.app.view_mode() == ViewMode::List && harness.app.pane(0).sort == DEFAULT_SORT
    });
}

fn switch_layout(harness: &mut Harness<FinderApp>, label: &str) {
    harness.click(Role::Button, "Pane layout");
    harness.frame();
    harness.click(Role::Button, label);
    harness.frame();
}

/// 写入「设置-显示」的默认布局、起始路径、视图与排序（排序固定为 custom_sort）。
fn set_display_defaults(start: &str, layout: &str, view_mode: &str) {
    let services = app_services::FinderServices::new();
    services
        .set_setting("DefaultStartPath".into(), start.to_owned())
        .unwrap();
    services
        .set_setting("DefaultPaneLayout".into(), layout.to_owned())
        .unwrap();
    services
        .set_setting("ViewMode".into(), view_mode.to_owned())
        .unwrap();
    services
        .set_setting("SortField".into(), "Modified".into())
        .unwrap();
    services
        .set_setting("SortAscending".into(), "false".into())
        .unwrap();
    services
        .set_setting("SortPriority".into(), "Files".into())
        .unwrap();
    services
        .set_setting("GroupField".into(), "Size".into())
        .unwrap();
}

#[test]
fn startup_uses_display_defaults_without_session() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("startup-defaults");
    let start = fixture.root.join("start");
    std::fs::create_dir_all(&start).unwrap();
    std::fs::write(start.join("start.txt"), b"s").unwrap();
    let start_s = start.to_string_lossy().into_owned();
    set_display_defaults(&start_s, "TwoColumns", "Grid");

    let app = FinderApp::with_language(Some("en"));
    assert_eq!(app.layout(), PaneLayout::TwoColumns);
    assert_eq!(app.pane_count(), 2);
    assert_eq!(app.pane_paths(), vec![start_s.clone(), start_s.clone()]);
    assert_eq!(app.active_pool(), 0);
    for pool in 0..2 {
        assert_eq!(app.pane(pool).view_mode, ViewMode::Grid);
        assert_eq!(app.pane(pool).sort, custom_sort());
        assert_eq!(app.pane(pool).history.entries, vec![start_s.clone()]);
    }

    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "start listing in both panes", |harness| {
        harness
            .all(Role::Label)
            .iter()
            .filter(|element| element.name() == Some("start.txt"))
            .count()
            >= 2
    });
}

#[test]
fn new_pane_uses_display_defaults_and_start_path() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("new-pane-defaults");
    let start = fixture.root.join("start");
    std::fs::create_dir_all(&start).unwrap();
    std::fs::write(start.join("start.txt"), b"s").unwrap();
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let start_s = start.to_string_lossy().into_owned();
    set_display_defaults(&start_s, "Single", "Grid");

    let app = FinderApp::with_language(Some("en"));
    assert_eq!(app.layout(), PaneLayout::Single);
    assert_eq!(app.pane(0).path, start_s);
    assert_eq!(app.pane(0).view_mode, ViewMode::Grid);
    assert_eq!(app.pane(0).sort, custom_sort());
    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "start listing", |harness| {
        harness.find(Role::Label, "start.txt").is_some()
    });

    switch_layout(&mut harness, "Two columns");
    wait_for(&mut harness, "new pane loaded at start path", |harness| {
        harness.app.pane_count() == 2
            && harness.app.pane(1).path == start_s
            && harness.app.pane(1).total > 0
    });
    assert_eq!(harness.app.active_pool(), 1);
    assert_eq!(harness.app.pane(1).view_mode, ViewMode::Grid);
    assert_eq!(harness.app.pane(1).sort, custom_sort());
    assert_eq!(harness.app.pane(1).history.entries, vec![start_s]);
}

#[test]
fn new_pane_ignores_stale_directory_prefs_and_uses_global_defaults() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("new-pane-dirprefs");
    let start = fixture.root.join("start");
    std::fs::create_dir_all(&start).unwrap();
    std::fs::write(start.join("start.txt"), b"s").unwrap();
    let start_s = start.to_string_lossy().into_owned();
    set_display_defaults(&start_s, "Single", "Grid");
    // 默认起始目录留有旧偏好：列表视图、按名称升序，与全局默认完全相反。
    {
        let services = app_services::FinderServices::new();
        services
            .save_directory_preferences(
                start_s.clone(),
                r#"{"ViewMode":1,"Sort":0,"Ascending":true,"Priority":1,"GroupField":0}"#.into(),
            )
            .unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "start listing", |harness| {
        harness.find(Role::Label, "start.txt").is_some()
    });

    // 新增窗格严格走全局默认，不被旧目录偏好覆盖。
    switch_layout(&mut harness, "Two columns");
    wait_for(&mut harness, "new pane loaded at start path", |harness| {
        harness.app.pane_count() == 2
            && harness.app.pane(1).path == start_s
            && harness.app.pane(1).total > 0
    });
    // 多等几帧，确认异步回来的目录偏好不会把视图改回去。
    for _ in 0..10 {
        harness.frame();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(harness.app.pane(1).view_mode, ViewMode::Grid);
    assert_eq!(harness.app.pane(1).sort, custom_sort());
}

#[test]
fn layout_change_preserves_kept_pane_state_and_resets_removed() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("layout-memory");
    let start = fixture.root.join("start");
    let desktop = fixture.root.join("Desktop");
    std::fs::create_dir_all(&start).unwrap();
    std::fs::create_dir_all(&desktop).unwrap();
    std::fs::write(start.join("start.txt"), b"s").unwrap();
    std::fs::write(desktop.join("note.txt"), b"n").unwrap();
    let start_s = start.to_string_lossy().into_owned();
    let desktop_s = desktop.to_string_lossy().into_owned();
    let home_s = fixture.root.to_string_lossy().into_owned();
    {
        let services = app_services::FinderServices::new();
        services
            .set_setting("DefaultStartPath".into(), start_s.clone())
            .unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "start listing", |harness| {
        harness.find(Role::Label, "start.txt").is_some()
    });
    assert_eq!(harness.app.pane(0).path, start_s);

    // 单窗格 -> 双列：新增窗格打开默认起始路径并成为活动窗格。
    switch_layout(&mut harness, "Two columns");
    wait_for(&mut harness, "second pane at start", |harness| {
        harness.app.pane(1).path == start_s && harness.app.pane(1).total > 0
    });
    assert_eq!(harness.app.active_pool(), 1);
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "second pane desktop", |harness| {
        harness.app.pane(1).path == desktop_s && harness.app.pane(1).total > 0
    });
    harness.shortcut(Shortcut::parse("cmd-1").unwrap());
    wait_for(&mut harness, "second pane grid", |harness| {
        harness.app.pane(1).view_mode == ViewMode::Grid
    });

    // 双列 -> 四宫格：原窗格保留路径与视图，新窗格重新按默认值打开起始路径。
    switch_layout(&mut harness, "Four panes");
    wait_for(&mut harness, "two new panes at start", |harness| {
        harness.app.pane_count() == 4
            && harness.app.pane(2).path == start_s
            && harness.app.pane(2).total > 0
            && harness.app.pane(3).path == start_s
            && harness.app.pane(3).total > 0
    });
    assert_eq!(harness.app.active_pool(), 3);
    assert_eq!(harness.app.pane(0).path, start_s);
    assert_eq!(harness.app.pane(1).path, desktop_s);
    assert_eq!(harness.app.pane(1).view_mode, ViewMode::Grid);
    assert_eq!(harness.app.pane(2).view_mode, ViewMode::List);
    assert_eq!(harness.app.pane(2).sort, DEFAULT_SORT);
    assert_eq!(harness.app.pane(3).view_mode, ViewMode::List);

    // 点左下窗格（pool 2）里的条目切换活动窗格，改到 Desktop 并切网格。
    let bottom_left = harness
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("start.txt"))
        .max_by(|left, right| {
            let (left, right) = (left.rect(), right.rect());
            left.y
                .total_cmp(&right.y)
                .then_with(|| right.x.total_cmp(&left.x))
        })
        .expect("start.txt in bottom-left pane");
    harness.click_at(bottom_left.center());
    wait_for(&mut harness, "bottom-left pane active", |harness| {
        harness.app.active_pool() == 2
    });
    harness.click(Role::Link, "Desktop");
    wait_for(&mut harness, "kept pane desktop", |harness| {
        harness.app.pane(2).path == desktop_s && harness.app.pane(2).total > 0
    });
    harness.shortcut(Shortcut::parse("cmd-1").unwrap());
    wait_for(&mut harness, "kept pane grid", |harness| {
        harness.app.pane(2).view_mode == ViewMode::Grid
    });

    // 四宫格 -> 双列：保留左列（槽位 0、2，即 pool 0、2），右侧 pool 1、3 状态销毁。
    switch_layout(&mut harness, "Two columns");
    assert_eq!(harness.app.pane_count(), 2);
    assert_eq!(harness.app.active_pool(), 2);
    assert_eq!(harness.app.pane(0).path, start_s);
    assert_eq!(harness.app.pane(2).path, desktop_s);
    assert_eq!(harness.app.pane(2).view_mode, ViewMode::Grid);
    assert_eq!(harness.app.pane(1).path, home_s);
    assert_eq!(harness.app.pane(1).view_mode, ViewMode::List);
    assert_eq!(harness.app.pane(3).path, home_s);
    assert_eq!(harness.app.pane(3).view_mode, ViewMode::List);

    // 再加回窗格：pool 1、3 重新打开默认起始路径，不恢复被销毁的 Desktop/网格状态。
    switch_layout(&mut harness, "Four panes");
    wait_for(&mut harness, "re-added panes at start", |harness| {
        harness.app.pane(1).path == start_s
            && harness.app.pane(1).total > 0
            && harness.app.pane(3).path == start_s
            && harness.app.pane(3).total > 0
    });
    assert_eq!(harness.app.active_pool(), 3);
    assert_eq!(harness.app.pane(1).view_mode, ViewMode::List);
    assert_eq!(harness.app.pane(3).view_mode, ViewMode::List);
    assert_eq!(harness.app.pane(3).history.entries, vec![start_s.clone()]);
    assert_eq!(harness.app.pane(2).path, desktop_s);
    assert_eq!(harness.app.pane(2).view_mode, ViewMode::Grid);

    // 四宫格 -> 两行：按槽位保留左列（旧顺序 [0,2,1,3] 的槽位 0、2 即 pool 0、1）。
    switch_layout(&mut harness, "Two rows");
    assert_eq!(harness.app.pane_count(), 2);
    assert_eq!(harness.app.active_pool(), 0);
    assert_eq!(
        harness.app.pane_paths(),
        vec![start_s.clone(), start_s.clone()]
    );
    assert_eq!(harness.app.pane(2).path, home_s);
    assert_eq!(harness.app.pane(1).path, start_s);
}

#[test]
fn session_restores_layout_panes_and_active_pane() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("restore-panes");
    let sub = fixture.root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("root.txt"), b"root").unwrap();
    let root_s = fixture.root.to_string_lossy().into_owned();
    let sub_s = sub.to_string_lossy().into_owned();
    {
        let services = app_services::FinderServices::new();
        let raw = format!(
            r#"{{"path":{},"history":{{"entries":[{},{}],"index":1}},"recent":[{}],"viewMode":"grid","layout":"TwoColumns","panes":[{},{}],"activePane":1,"sort":{{"sortField":"Modified","sortAscending":false,"sortPriority":"Files","groupField":"Size"}}}}"#,
            serde_str(&sub_s),
            serde_str(&root_s),
            serde_str(&sub_s),
            serde_str(&root_s),
            serde_str(&root_s),
            serde_str(&sub_s),
        );
        services.set_setting(SESSION_KEY.into(), raw).unwrap();
    }

    let app = FinderApp::with_language(Some("en"));
    assert_eq!(app.layout(), PaneLayout::TwoColumns);
    assert_eq!(app.pane_count(), 2);
    assert_eq!(app.pane_paths(), vec![root_s.clone(), sub_s.clone()]);
    assert_eq!(app.active_pool(), 1);
    assert_eq!(app.current_path(), sub_s);
    assert_eq!(app.pane(0).path, root_s);
    assert_eq!(app.pane(0).history.entries, vec![root_s.clone()]);
    assert_eq!(app.pane(0).view_mode, ViewMode::List);
    assert_eq!(app.pane(0).sort, DEFAULT_SORT);
    assert_eq!(app.pane(1).path, sub_s);
    assert_eq!(
        app.pane(1).history.entries,
        vec![root_s.clone(), sub_s.clone()]
    );
    assert_eq!(app.pane(1).history.index, 1);
    assert_eq!(app.pane(1).view_mode, ViewMode::Grid);
    assert_eq!(app.pane(1).sort, custom_sort());

    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    wait_for(&mut harness, "both panes loaded", |harness| {
        harness.find(Role::Label, "root.txt").is_some()
            && harness.find(Role::Label, "child.txt").is_some()
    });
    assert_eq!(harness.app.pane(0).path, root_s);
    assert_eq!(harness.app.pane(1).path, sub_s);
}

fn click_blank(harness: &mut Harness<FinderApp>, x: f32, want: usize) {
    harness.click_at((x, 500.0));
    wait_for(harness, "blank click activates pane", |harness| {
        harness.app.active_pool() == want
    });
}

#[test]
fn blank_area_click_switches_active_pane_in_every_view() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("blank-activate");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"b").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    switch_layout(&mut harness, "Two columns");
    wait_for(&mut harness, "two panes listed", |harness| {
        harness
            .all(Role::Label)
            .iter()
            .filter(|element| element.name() == Some("a.txt"))
            .count()
            >= 2
    });
    assert_eq!(harness.app.active_pool(), 1);

    // 左窗格依次切到五种视图，每次先点右窗格空白激活右窗格，再点左窗格空白切回左窗格。
    for (shortcut, mode) in [
        ("cmd-2", ViewMode::List),
        ("cmd-1", ViewMode::Grid),
        ("cmd-3", ViewMode::Tree),
        ("cmd-4", ViewMode::Columns),
        ("cmd-5", ViewMode::Gallery),
    ] {
        click_blank(&mut harness, 300.0, 0);
        harness.shortcut(Shortcut::parse(shortcut).unwrap());
        wait_for(&mut harness, "left pane view mode", |harness| {
            harness.app.pane(0).view_mode == mode
        });
        click_blank(&mut harness, 900.0, 1);
        click_blank(&mut harness, 300.0, 0);
    }
}

#[test]
fn toolbar_nav_buttons_use_small_spacing() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("toolbar-spacing");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    // 第一行四个导航按钮改为小号按钮（高 24），相邻间距 8。
    let nav: Vec<_> = ["Back", "Forward", "Enclosing folder", "Refresh"]
        .iter()
        .map(|name| {
            harness
                .find(Role::Button, name)
                .unwrap_or_else(|| panic!("missing {name} button"))
                .rect()
        })
        .collect();
    for rect in &nav {
        assert_eq!(rect.h, 24.0, "nav button should be small");
    }
    let nav_gap = nav[1].x - (nav[0].x + nav[0].w);
    assert!(
        (nav_gap - 8.0).abs() < 0.6,
        "single-pane nav gap should be 8, got {nav_gap}"
    );

    // 第二行按钮间距 6：第一行比第二行略宽。
    let sort_rect = harness.find(Role::Button, "Sort and group").unwrap().rect();
    let mut row2: Vec<(f32, f32)> = harness
        .all(Role::Button)
        .into_iter()
        .map(|element| element.rect())
        .filter(|rect| (rect.y - sort_rect.y).abs() < 0.6)
        .map(|rect| (rect.x, rect.w))
        .collect();
    row2.sort_by(|a, b| a.0.total_cmp(&b.0));
    let row2_gap = row2
        .windows(2)
        .map(|pair| pair[1].0 - (pair[0].0 + pair[0].1))
        .fold(f32::MAX, f32::min);
    assert!(
        (row2_gap - 6.0).abs() < 0.6,
        "second row gap should be 6, got {row2_gap}"
    );
    assert!(nav_gap > row2_gap);

    // 多窗格紧凑模式：导航按钮仍是小号，间距收紧到 6。
    switch_layout(&mut harness, "Two columns");
    let mut backs: Vec<_> = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("Back"))
        .map(|element| element.rect())
        .collect();
    backs.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(backs.len(), 2);
    assert_eq!(backs[0].h, 24.0);
    let forward_left = harness
        .all(Role::Button)
        .into_iter()
        .filter(|element| element.name() == Some("Forward"))
        .map(|element| element.rect())
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .expect("left forward button");
    let compact_gap = forward_left.x - (backs[0].x + backs[0].w);
    assert!(
        (compact_gap - 6.0).abs() < 0.6,
        "compact nav gap should be 6, got {compact_gap}"
    );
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
fn single_pane_corners_show_window_background_not_border() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("single-pane-corners");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    let theme = cpui::Theme::light();
    let bg = rgb(theme.background);
    // 由工具条后退按钮反推窗格左上角：单窗格工具条左右内边距 12，首行高 40、按钮高 24。
    let back = harness.find(Role::Button, "Back").unwrap().rect();
    let left_edge = back.x - 12.0;
    let top_edge = back.y - 8.0;
    assert_eq!(
        pixel_at(&harness, left_edge + 1.0, top_edge + 1.0),
        bg,
        "corner outside rounded pane should show window background"
    );
    assert_eq!(
        pixel_at(&harness, left_edge, top_edge),
        bg,
        "outer frame next to rounded corner should not be grey border"
    );
}

fn serde_str(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

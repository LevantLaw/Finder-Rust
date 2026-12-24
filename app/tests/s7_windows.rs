//! S7d 窗口骨架测试：窗口表、主窗口关闭隐藏与 Dock 重开、新建/关闭/全屏命令、
//! 顶栏双击最大化与标题。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::{App, FrameOutput, Shortcut, Window};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::shortcuts::build_keymap;
use finder_desktop::state::AppEvent;
use finder_desktop::ui::FinderApp;
use finder_desktop::workspace::WorkspacePage;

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
        let root = std::env::temp_dir().join(format!("finder-s7d-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-s7d-{name}-db-{}", std::process::id()));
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

fn wait_for<F>(harness: &mut Harness<FinderApp>, what: &str, check: F) -> FrameOutput
where
    F: Fn(&Harness<FinderApp>) -> bool,
{
    for _ in 0..1500 {
        let out = harness.frame();
        if check(harness) {
            return out;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("alpha.txt"), b"alpha").unwrap();
    std::fs::write(fixture.root.join("beta.txt"), b"beta").unwrap();
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "initial listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

/// 直接驱动 `pump()`（不经过绘制）直到条件满足，用于多窗口路由测试固定当前窗口。
fn pump_until<F>(harness: &mut Harness<FinderApp>, what: &str, check: F)
where
    F: Fn(&FinderApp) -> bool,
{
    for _ in 0..500 {
        harness.app.debug_pump();
        if check(&harness.app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn main_window_close_hides_and_reopen_shows() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("close-hide");

    // 主窗口关闭请求被拒绝并记入 hide_on_close；非主窗口照常关闭。
    assert!(!harness.app.close_requested(Window::MAIN));
    assert!(harness.app.close_requested(Window::named(("main", 9))));
    assert_eq!(harness.app.active_window(), Window::MAIN);
    // 退出应用（Cmd+Q / 菜单）默认先弹确认框：第一次拒绝，确认框已显示时再按一次才放行。
    assert!(!harness.app.quit_requested(&[Window::MAIN]));
    assert!(harness.app.quit_requested(&[Window::MAIN]));

    let actions = harness.app.debug_update_actions(false, &[Window::MAIN]);
    assert_eq!(actions.hide, Some(Window::MAIN));
    assert_eq!(actions.show, None);
    assert_eq!(actions.focus, None);
    assert!(!actions.quit);

    // Dock 重开：产生显示与聚焦请求。
    let actions = harness.app.debug_update_actions(true, &[Window::MAIN]);
    assert_eq!(actions.hide, None);
    assert_eq!(actions.show, Some(Window::MAIN));
    assert_eq!(actions.focus, Some(Window::MAIN));
    assert!(!actions.quit);

    // 没有窗口时才退出。
    let actions = harness.app.debug_update_actions(false, &[]);
    assert!(actions.quit);
    assert_eq!(actions.show, None);
}

#[test]
fn quit_asks_for_confirmation_and_confirms() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("quit-confirm");

    // 第一次退出请求被拒绝并弹出确认框。
    assert!(!harness.app.quit_requested(&[Window::MAIN]));
    wait_for(&mut harness, "quit confirm dialog", |harness| {
        harness
            .find(Role::Button, &tr0("dialog.quit-confirm"))
            .is_some()
    });

    // 取消：确认框关闭，不退出。
    harness.click(Role::Button, &tr0("dialog.cancel"));
    harness.frame();
    assert!(!harness.output().quit);
    assert!(harness
        .find(Role::Button, &tr0("dialog.quit-confirm"))
        .is_none());

    // 再次请求退出，点确认后真正退出。
    assert!(!harness.app.quit_requested(&[Window::MAIN]));
    wait_for(&mut harness, "quit confirm dialog again", |harness| {
        harness
            .find(Role::Button, &tr0("dialog.quit-confirm"))
            .is_some()
    });
    let out = harness.click(Role::Button, &tr0("dialog.quit-confirm"));
    assert!(out.quit, "confirming quit should request app exit");
}

#[test]
fn new_close_and_fullscreen_commands() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("commands");

    // cmd+n：请求打开命名的新窗口。
    let out = harness.shortcut(Shortcut::parse("cmd-n").unwrap());
    let expected = Window::named(("main", 1));
    assert!(
        out.open_windows
            .iter()
            .any(|(window, _)| *window == expected),
        "open_windows should request the named window"
    );

    // 第二次新建用下一个编号。
    let out = harness.shortcut(Shortcut::parse("cmd-n").unwrap());
    assert!(out
        .open_windows
        .iter()
        .any(|(window, _)| *window == Window::named(("main", 2))));

    // cmd+w：发出关闭请求，不崩溃。
    let out = harness.shortcut(Shortcut::parse("cmd-w").unwrap());
    assert!(out.request_close);

    // cmd+ctrl+f：切换全屏。
    let out = harness.shortcut(Shortcut::parse("cmd-ctrl-f").unwrap());
    assert_eq!(out.fullscreen, Some(true));
    let out = harness.shortcut(Shortcut::parse("cmd-ctrl-f").unwrap());
    assert_eq!(out.fullscreen, Some(false));
    harness.frame();
}

/// 取最近一次交互帧里发出的标题；标题只在变化时发，可能要再抽几帧等状态落定。
fn next_title(harness: &mut Harness<FinderApp>, first: Option<String>) -> Option<String> {
    if first.is_some() {
        return first;
    }
    for _ in 0..500 {
        let out = harness.frame();
        if out.title.is_some() {
            return out.title;
        }
    }
    None
}

#[test]
fn top_bar_double_click_maximizes_and_title_follows_navigation() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("title");
    let home_name = fixture
        .root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(harness.app.window_title(), home_name);

    // 进入子目录后标题跟着变成目录名。
    let clicked = harness.double_click(Role::Label, "subdir");
    wait_for(&mut harness, "entered subdir", |harness| {
        harness.app.current_path().ends_with("/subdir")
    });
    assert_eq!(harness.app.window_title(), "subdir");
    let title = next_title(&mut harness, clicked.title);
    assert_eq!(title.as_deref(), Some("subdir"));

    // 工作区页面标题回到应用名。
    let clicked = harness.click(Role::Link, &tr0("toolbar.more.tools"));
    wait_for(&mut harness, "tools page", |harness| {
        harness.app.workspace_page() == Some(WorkspacePage::Tools)
    });
    assert_eq!(harness.app.window_title(), "Finder");
    let title = next_title(&mut harness, clicked.title);
    assert_eq!(title.as_deref(), Some("Finder"));

    // 双击顶栏请求最大化。
    // 标题栏不再显示 "Finder" 文字，双击顶栏空白处请求最大化。
    harness.click_at((600.0, 22.0));
    let out = harness.click_at((600.0, 22.0));
    let out = if out.window_maximized.is_some() {
        out
    } else {
        harness.frame()
    };
    assert_eq!(out.window_maximized, Some(true));
}

#[test]
fn sidebar_volumes_use_cached_native_icons_once() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("sidebar-volume-icons");
    let volume = contracts::DiskInfo {
        identity: "test-volume".into(),
        path: "/Volumes/ExternalDrive".into(),
        name: "ExternalDrive".into(),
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
    harness.app.debug_set_home_disks(vec![volume.clone()]);
    wait_for(
        &mut harness,
        "disk row rendered with icon cache",
        |harness| {
            harness.find(Role::Link, "ExternalDrive").is_some()
                && harness.app.mount_icon_cached(&volume.path)
        },
    );
    // 后续帧不得再触发重复读取：仍是同一个缓存条目（失败时也保留占位，回退通用图标）。
    for _ in 0..5 {
        harness.frame();
    }
    assert!(harness.app.mount_icon_cached(&volume.path));
    assert!(harness.find(Role::Link, "ExternalDrive").is_some());
    assert!(
        harness.find(Role::Button, &tr0("disk-eject")).is_some(),
        "外置磁盘应带推出按钮"
    );
}

#[test]
fn sidebar_mounts_lists_disk_images_and_ejects() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("sidebar-mounts");
    let image = contracts::DiskInfo {
        identity: "test-image".into(),
        path: "/Volumes/MountedImage".into(),
        name: "MountedImage".into(),
        format: Some("HFS+".into()),
        device_identifier: None,
        volume_uuid: None,
        total_bytes: 0,
        free_bytes: 0,
        is_read_only: true,
        is_external: false,
        is_disk_image: true,
        can_eject: true,
        used_percent: 0.0,
    };
    harness.app.debug_set_home_disks(vec![image]);
    wait_for(&mut harness, "mounted image row", |harness| {
        harness.find(Role::Link, "MountedImage").is_some()
    });
    let link = harness.find(Role::Link, "MountedImage").unwrap().rect();
    let eject = harness
        .find(Role::Button, &tr0("disk-eject"))
        .expect("eject button");
    // 推出按钮和名称在同一行、位于名称右侧。
    assert!(eject.rect().x > link.x && eject.rect().x < link.x + link.w + 120.0);
    harness.click(Role::Button, &tr0("disk-eject"));
    wait_for(&mut harness, "eject result reported", |harness| {
        harness.app.info_open_error().is_some()
    });
}

/// 多窗口后台事件路由：窗口 A 的目录加载结果即使窗口 B 是当前活动窗口，也要落进 A、
/// 结束 A 的加载态，且不污染 B。
#[test]
fn background_load_routes_to_originating_window() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("route-load");
    let window_b = Window::named(("main", 7));
    let root = fixture.root.to_string_lossy().into_owned();
    // 窗口 A 要加载的另一个目录，只有它自己的一个文件。
    let other = fixture.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("only.txt"), b"x").unwrap();
    let other = other.to_string_lossy().into_owned();

    // 窗口 B 先打开根目录（有 alpha/beta/subdir）并停在那里（作为当前活动上下文）。
    harness.app.debug_start_pane_load(window_b, 0, root.clone());
    pump_until(&mut harness, "window B loaded", |app| {
        !app.debug_window_pane_loading(window_b, 0)
            && app.debug_window_pane_entries(window_b, 0) > 0
    });
    let b_entries_before = harness.app.debug_window_pane_entries(window_b, 0);

    // 窗口 A（主窗口）发起一次真实目录加载，结束后切回 B 作为活动窗口。
    harness
        .app
        .debug_start_pane_load(Window::MAIN, 0, other.clone());
    harness.app.debug_focus_window(window_b);

    // 直接跑 pump：A 的批次事件在 B 为当前活动窗口时被消费，但必须路由回 A。
    pump_until(&mut harness, "window A finishes loading", |app| {
        !app.debug_window_pane_loading(Window::MAIN, 0)
    });
    assert_eq!(
        harness.app.debug_window_pane_path(Window::MAIN, 0),
        Some(other),
        "window A should have loaded its own directory"
    );
    assert!(
        harness.app.debug_window_pane_entries(Window::MAIN, 0) > 0,
        "window A should have received its directory entries"
    );
    // 窗口 B 不受影响：路径与条目数都没变，没混进 A 的 only.txt。
    assert_eq!(
        harness.app.debug_window_pane_path(window_b, 0),
        Some(root),
        "window B must stay at its own directory"
    );
    assert_eq!(
        harness.app.debug_window_pane_entries(window_b, 0),
        b_entries_before,
        "window B must not be polluted by window A's load"
    );
}

/// 已关闭窗口的延迟事件要被安全忽略，不崩溃也不落到别的窗口。
#[test]
fn closed_window_late_event_is_ignored() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("route-closed");
    let window_b = Window::named(("main", 8));

    harness.app.debug_focus_window(window_b);
    harness.app.debug_close_window(window_b);
    let main_entries_before = harness.app.pane(0).entries.len();

    // 给已关闭的窗口 B 投递一条归属它的目录批次事件，然后 pump。
    harness.app.debug_send_window_event(
        window_b,
        AppEvent::DirBatch {
            pool: 0,
            seq: 0,
            path: "/nonexistent".into(),
            entries: Vec::new(),
            total: 0,
            is_final: true,
        },
    );
    harness.app.debug_pump();
    harness.app.debug_pump();

    // 主窗口不应被这条事件影响。
    assert_eq!(harness.app.pane(0).entries.len(), main_entries_before);
}

/// DirectoryChanged 要刷新所有打开窗口里停在匹配目录的窗格，而不只是活动窗口。
#[test]
fn directory_changed_refreshes_non_active_window() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("route-dir-changed");
    let window_b = Window::named(("main", 9));
    let root = fixture.root.to_string_lossy().into_owned();

    // 窗口 B 打开主目录并加载完成，然后切回窗口 A（B 停在上下文表里，且已注册监听）。
    harness.app.debug_start_pane_load(window_b, 0, root.clone());
    pump_until(&mut harness, "window B loaded", |app| {
        !app.debug_window_pane_loading(window_b, 0)
            && app.debug_window_pane_entries(window_b, 0) > 0
    });
    harness.app.debug_focus_window(window_b);
    harness.app.debug_set_pane_watched(0, root.clone());
    harness.app.debug_focus_window(Window::MAIN);
    let b_entries_before = harness.app.debug_window_pane_entries(window_b, 0);

    // 新增一个文件并广播目录变化，然后 pump 消费。
    std::fs::write(fixture.root.join("newfile.txt"), b"x").unwrap();
    harness
        .app
        .debug_send_event(AppEvent::DirectoryChanged(vec![root.clone()]));
    pump_until(&mut harness, "window B refreshed", |app| {
        !app.debug_window_pane_loading(window_b, 0)
            && app.debug_window_pane_entries(window_b, 0) > b_entries_before
    });
    assert_eq!(
        harness.app.debug_window_pane_path(window_b, 0),
        Some(root),
        "window B should still be at the changed directory"
    );
}

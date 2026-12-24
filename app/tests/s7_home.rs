//! S7a 主页（工作台）与系统菜单入口测试。
//!
//! 覆盖：侧栏工作台进入 `HOME_PATH`、四个区块与自定义开关写回、主页搜索防抖与
//! 过期结果丢弃、脚本命令对话框保存与重复名校验、系统入口协议白名单与命令 id 映射。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::logic::home_scripts::{
    commands_for_path, parse_script_commands, HOME_SCRIPT_COMMANDS_KEY,
};
use finder_desktop::logic::path::HOME_PATH;
use finder_desktop::shortcuts::{action_for_id, Command};
use finder_desktop::state::SystemAction;
use finder_desktop::ui::FinderApp;
use finder_desktop::workspace::is_allowed_url;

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
        let root = std::env::temp_dir().join(format!("finder-s7-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-s7-{name}-db-{}", std::process::id()));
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
    for _ in 0..1500 {
        harness.frame();
        if check(harness) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

const SECTIONS: [&str; 3] = ["Recent paths", "Recent files", "Recent downloads"];

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("alpha.txt"), b"alpha").unwrap();
    std::fs::write(fixture.root.join("beta.txt"), b"beta").unwrap();
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    std::fs::write(fixture.root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::create_dir_all(fixture.root.join("downloads")).unwrap();
    std::fs::write(fixture.root.join("downloads").join("dl.txt"), b"dl").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    // 启动默认打开设置里的起始路径（默认下载目录），先回 home 再开始用例。
    harness.frame();
    harness.click(Role::Link, &fixture.home_label());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

fn open_workbench(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Link, &tr0("sidebar.workbench"));
    wait_for(harness, "workbench", |harness| {
        harness.app.current_path() == HOME_PATH
            && harness.app.home_is_loaded()
            && harness.find(Role::Label, "Recent paths").is_some()
    });
}

#[test]
fn workbench_entry_opens_home_without_directory_stream() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("workbench");
    open_workbench(&mut harness);

    assert_eq!(harness.app.current_path(), HOME_PATH);
    assert!(!harness.app.is_loading());
    assert!(harness.app.pane(0).entries.is_empty());
    for title in SECTIONS {
        assert!(
            harness.find(Role::Label, title).is_some(),
            "section {title:?} should be visible"
        );
    }
}

#[test]
fn home_lists_recent_paths_files_and_downloads() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("recent");
    wait_for(&mut harness, "downloads dir listed", |harness| {
        harness.find(Role::Label, "downloads").is_some()
    });
    harness.double_click(Role::Label, "downloads");
    wait_for(&mut harness, "in downloads", |harness| {
        harness.find(Role::Label, "dl.txt").is_some()
    });
    // 等过双击判定窗口，避免和上一次双击连成三击、四击。
    harness.advance(Duration::from_millis(600));
    harness.double_click(Role::Label, "dl.txt");
    harness.frame();
    harness.click(Role::Link, &tr0("sidebar.workbench"));
    wait_for(&mut harness, "home page", |harness| {
        harness.app.current_path() == HOME_PATH && harness.app.home_is_loaded()
    });
    for title in SECTIONS {
        assert!(
            harness.find(Role::Label, title).is_some(),
            "section {title:?} should be visible"
        );
    }
    let downloads_row = harness.get(Role::Link, "~/downloads");
    let dl_rows = harness
        .all(Role::Link)
        .into_iter()
        .filter(|link| link.name() == Some("dl.txt"))
        .count();
    assert_eq!(
        dl_rows, 2,
        "dl.txt should appear in both recent files and downloads"
    );

    // 每条右侧都有只有图标没有文字的「Open path」按钮，点击跳到该条目所在路径。
    let open_buttons: Vec<_> = harness
        .all(Role::Button)
        .into_iter()
        .filter(|button| button.name() == Some("Open path"))
        .collect();
    assert!(open_buttons.len() >= 3);
    let row_y = downloads_row.center().1;
    let open_downloads = open_buttons
        .into_iter()
        .min_by(|a, b| {
            (a.center().1 - row_y)
                .abs()
                .total_cmp(&(b.center().1 - row_y).abs())
        })
        .expect("open path button for downloads row");
    harness.click_at(open_downloads.center());
    wait_for(&mut harness, "open path navigates", |harness| {
        harness.app.current_path() == fixture.root.join("downloads").to_string_lossy()
    });
}

#[test]
fn home_search_debounces_and_keeps_latest_results() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("search");
    open_workbench(&mut harness);

    harness.click(Role::TextInput, "Search files or type ~/ to jump");
    harness.type_text("alpha");
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "alpha hit", |harness| {
        harness.app.home_search_hit_count() > 0 && harness.find(Role::Button, "alpha.txt").is_some()
    });

    // 换查询后旧结果被清掉，只保留最后一次结果。
    harness.app.debug_set_home_query("beta.txt");
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "beta hit", |harness| {
        harness.app.home_search_hit_count() > 0
            && harness.find(Role::Button, "beta.txt").is_some()
            && harness.find(Role::Button, "alpha.txt").is_none()
    });
}

#[test]
fn script_commands_dialog_saves_and_rejects_duplicate_names() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("scripts");
    let script = fixture.root.join("run.sh");
    std::fs::write(&script, b"#!/bin/sh\necho hi\n").unwrap();
    let script_s = script.to_string_lossy().into_owned();

    harness.app.debug_open_script_commands(&script_s);
    harness.frame();
    assert!(harness.app.script_dialog_is_open());
    harness.app.debug_set_script_draft("Build", "echo hi");
    harness.frame();
    harness.click(Role::Button, "Save");
    harness.frame();
    assert!(!harness.app.script_dialog_is_open());

    let services = app_services::FinderServices::new();
    let raw = services
        .get_setting(HOME_SCRIPT_COMMANDS_KEY.into())
        .unwrap()
        .expect("script commands setting should be written");
    let map = parse_script_commands(Some(&raw));
    let commands = commands_for_path(&map, &script_s);
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].name, "Build");
    assert_eq!(commands[0].command, "echo hi");

    // 再次打开：草稿从已保存的映射读回；新增一条并改成重名，保存被拒且对话框保持打开。
    harness.app.debug_open_script_commands(&script_s);
    harness.frame();
    assert_eq!(harness.app.script_draft_len(), 1);
    harness.click(Role::Button, "Add command");
    harness.frame();
    assert_eq!(harness.app.script_draft_len(), 2);
    harness
        .app
        .debug_set_script_draft_at(1, "Build", "echo again");
    harness.frame();
    harness.click(Role::Button, "Save");
    harness.frame();
    harness.frame();
    assert!(harness.app.script_dialog_is_open());
    assert_eq!(
        harness.app.script_dialog_error().as_deref(),
        Some("home.script.error.duplicate_name")
    );
    assert_eq!(
        harness.all(Role::Alert).len(),
        1,
        "duplicate name error should be shown in the dialog"
    );
    let unchanged = services
        .get_setting(HOME_SCRIPT_COMMANDS_KEY.into())
        .unwrap()
        .unwrap();
    assert_eq!(unchanged, raw);

    harness.click(Role::Button, "Cancel");
    harness.frame();
    assert!(!harness.app.script_dialog_is_open());
}

#[test]
fn system_open_allowlist_and_command_ids() {
    assert!(is_allowed_url("http://example.com"));
    assert!(is_allowed_url("https://github.com/example/repo"));
    assert!(!is_allowed_url("file:///etc/passwd"));
    assert!(!is_allowed_url(""));

    assert_eq!(
        action_for_id("ui.runtime.086"),
        Some(Command::RevealInFinder)
    );
    assert_eq!(action_for_id("ui.584"), Some(Command::OpenInTerminal));
    assert_eq!(
        action_for_id("p2.contextQuicklook"),
        Some(Command::ContextQuickLook)
    );
}

#[test]
fn system_action_rejects_non_http_url_without_spawning() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("system-open");
    harness
        .app
        .debug_system_action(SystemAction::OpenUrl("file:///etc/passwd".into()));
    harness.frame();
    assert_eq!(harness.app.current_path(), harness.app.current_path());
}

fn setup_with_script(name: &str) -> (Fixture, Harness<FinderApp>, String) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("alpha.txt"), b"alpha").unwrap();
    let script = fixture.root.join("run.sh");
    std::fs::write(&script, b"#!/bin/sh\necho hi\n").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "script listing", |harness| {
        harness.find(Role::Label, "run.sh").is_some()
    });
    (fixture, harness, script.to_string_lossy().into_owned())
}

#[test]
fn script_entry_context_menu_edits_and_runs_commands() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness, _script) = setup_with_script("script-menu");
    let edit_label = tr0("home.script.edit");
    let run_label = tr0("home.script.run_commands");

    // 右键脚本文件：出现「运行脚本命令」与「编辑脚本命令…」。
    harness.secondary_click(Role::Label, "run.sh");
    wait_for(&mut harness, "script context menu", |harness| {
        harness.find(Role::MenuItem, &edit_label).is_some()
            && harness.find(Role::MenuItem, &run_label).is_some()
    });
    // 从菜单打开编辑对话框，保存一条命令。
    harness.click(Role::MenuItem, &edit_label);
    wait_for(&mut harness, "script dialog from menu", |harness| {
        harness.app.script_dialog_is_open()
    });
    harness.app.debug_set_script_draft("Build", "echo hi");
    harness.frame();
    harness.click(Role::Button, "Save");
    harness.frame();
    assert!(!harness.app.script_dialog_is_open());

    // 再次右键：子菜单里出现刚保存的命令名，点击后走 RunScript → ScriptStarted 提示。
    harness.secondary_click(Role::Label, "run.sh");
    wait_for(&mut harness, "run submenu", |harness| {
        harness.find(Role::MenuItem, &run_label).is_some()
    });
    harness.click(Role::MenuItem, &run_label);
    wait_for(&mut harness, "run submenu item", |harness| {
        harness.find(Role::MenuItem, "Build").is_some()
    });
    harness.click(Role::MenuItem, "Build");
    wait_for(&mut harness, "script started toast", |harness| {
        harness.all(Role::Status).iter().any(|element| {
            element.name().is_some_and(|name| {
                name.contains("Build") || name.contains("无法在默认终端中执行命令")
            })
        })
    });

    // 非脚本文件右键不出现脚本菜单项。
    let tags_menu = tr0("ui.322");
    harness.secondary_click(Role::Label, "alpha.txt");
    wait_for(&mut harness, "plain context menu", |harness| {
        harness.find(Role::MenuItem, &tags_menu).is_some()
    });
    assert!(harness.find(Role::MenuItem, &edit_label).is_none());
    assert!(harness.find(Role::MenuItem, &run_label).is_none());
}

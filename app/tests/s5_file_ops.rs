use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::logic::path::{tag_path, HOME_PATH, TRASH_PATH};
use finder_desktop::logic::sidebar::{DEFAULT_WIDTH, SIDEBAR_GROUPS_KEY, SIDEBAR_PREFS_KEY};
use finder_desktop::state::{ClipMode, FileAction, PaneAction};
use finder_desktop::ui::FinderApp;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Fixture {
    root: PathBuf,
    db_root: PathBuf,
    previous_home: Option<OsString>,
    previous_db: Option<OsString>,
    previous_thumbs: Option<OsString>,
    previous_bridge: Option<OsString>,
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
        let previous_bridge = std::env::var_os("FINDER_RUST_BRIDGE_HELPER");
        std::env::set_var("HOME", &root);
        std::env::set_var("FINDER_RUST_DB_PATH", db_root.join("index.db"));
        std::env::set_var("FINDER_RUST_THUMBNAIL_CACHE", db_root.join("thumbnails"));
        Self {
            root,
            db_root,
            previous_home,
            previous_db,
            previous_thumbs,
            previous_bridge,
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
        if let Some(bridge) = self.previous_bridge.take() {
            std::env::set_var("FINDER_RUST_BRIDGE_HELPER", bridge);
        } else {
            std::env::remove_var("FINDER_RUST_BRIDGE_HELPER");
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
    let items: Vec<String> = harness
        .all(Role::MenuItem)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    let buttons: Vec<String> = harness
        .all(Role::Button)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    let links: Vec<String> = harness
        .all(Role::Link)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    panic!("timed out waiting for {what}; labels shown: {labels:?}; menu: {items:?}; buttons: {buttons:?}; links: {links:?}");
}

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some() && harness.find(Role::Label, "b.txt").is_some()
    });
    (fixture, harness)
}

#[test]
fn context_menu_copy_and_items() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-context");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextOpen"))
            .is_some()
    });
    assert!(harness.find(Role::Button, &tr0("ui.007")).is_some());
    assert!(harness.find(Role::Button, &tr0("ui.325")).is_some());
    assert!(harness.find(Role::Button, &tr0("ui.024")).is_some());

    harness.click(Role::Button, &tr0("ui.348"));
    wait_for(&mut harness, "clipboard copy", |harness| {
        harness.app.copied_paths()
            == vec![fixture.root.join("a.txt").to_string_lossy().into_owned()]
    });
}

#[test]
fn escape_cancels_cut_state() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-escape-cut");

    harness.click(Role::Label, "a.txt");
    harness.frame();
    harness.app.apply_file_action(0, FileAction::Cut);
    assert_eq!(harness.app.clipboard_mode(), ClipMode::Cut);
    assert_eq!(
        harness.app.copied_paths(),
        vec![fixture.root.join("a.txt").to_string_lossy().into_owned()]
    );

    harness.key(Key::Escape);
    wait_for(&mut harness, "cut cancelled by escape", |harness| {
        harness.app.clipboard_mode() == ClipMode::Copy && harness.app.copied_paths().is_empty()
    });
}

#[test]
fn toolbar_up_button_opens_parent() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-toolbar-up");
    let parent = fixture
        .root
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    harness.click(Role::Button, &tr0("toolbar.up"));
    wait_for(&mut harness, "toolbar up opens parent", |harness| {
        harness.app.current_path() == parent
    });
}

#[test]
fn copy_writes_selected_files_to_system_clipboard_bridge() {
    use std::os::unix::fs::PermissionsExt;

    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-system-clipboard");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    let capture = fixture.db_root.join("bridge-args.txt");
    let helper = fixture.db_root.join("ShellBridge");
    std::fs::write(
        &helper,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nexit 0\n",
            capture.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("FINDER_RUST_BRIDGE_HELPER", &helper);

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    harness.click(Role::Label, "a.txt");
    harness.frame();
    let output = harness.shortcut(Shortcut::parse("cmd-c").unwrap());
    assert_eq!(
        output.clipboard, None,
        "cmd-c wrote text to the clipboard instead of files"
    );
    let expected = format!("copy\n{}\n", fixture.root.join("a.txt").to_string_lossy());
    for _ in 0..350 {
        if std::fs::read_to_string(&capture).ok().as_deref() == Some(expected.as_str()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "bridge did not receive copy args: {:?}",
        std::fs::read_to_string(&capture)
    );
}

#[test]
fn delete_confirm_and_cancel() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-delete");
    let b_path = fixture.root.join("b.txt");
    let a_path = fixture.root.join("a.txt");

    // 取消：文件仍在
    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness.find(Role::Button, &tr0("ui.024")).is_some()
    });
    harness.click(Role::Button, &tr0("ui.024"));
    wait_for(&mut harness, "confirm dialog", |harness| {
        harness.app.dialog_is_open()
    });
    harness.click(Role::Button, &tr0("dialog.cancel"));
    wait_for(&mut harness, "dialog closed", |harness| {
        !harness.app.dialog_is_open()
    });
    assert!(a_path.exists());

    // 确认：永久删除确认框通过后文件消失（沙盒里系统废纸篓不可写，用永久删除验证确认路径）
    harness.click(Role::Label, "b.txt");
    wait_for(&mut harness, "b.txt selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &b_path.to_string_lossy())
    });
    harness
        .app
        .apply_file_action(0, FileAction::DeletePermanent);
    wait_for(&mut harness, "confirm dialog", |harness| {
        harness.app.dialog_is_open()
    });
    harness.click(Role::Button, &tr0("ui.358"));
    wait_for(&mut harness, "b.txt removed", |harness| {
        !b_path.exists() && harness.find(Role::Label, "b.txt").is_none()
    });
}

#[test]
fn permanent_delete_shortcut_always_confirms_and_skips_trash() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-delete-permanent-shortcut");
    let b_path = fixture.root.join("b.txt");
    // 关掉普通删除确认框：永久删除快捷键仍必须弹永久删除确认框。
    harness
        .app
        .debug_set_setting("confirm_before_trash", "false");

    harness.click(Role::Label, "b.txt");
    wait_for(&mut harness, "b.txt selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &b_path.to_string_lossy())
    });
    harness.shortcut(Shortcut::parse("cmd-shift-backspace").unwrap());
    wait_for(&mut harness, "permanent delete confirm", |harness| {
        harness.app.dialog_is_open() && harness.find(Role::Button, &tr0("ui.358")).is_some()
    });
    // 未确认不删除。
    harness.key(Key::Escape);
    wait_for(&mut harness, "dialog closed", |harness| {
        !harness.app.dialog_is_open()
    });
    assert!(b_path.exists(), "cancelled permanent delete keeps the file");

    // 确认后不经过废纸篓直接删除。
    harness.shortcut(Shortcut::parse("cmd-shift-backspace").unwrap());
    wait_for(&mut harness, "permanent delete confirm again", |harness| {
        harness.app.dialog_is_open()
    });
    harness.click(Role::Button, &tr0("ui.358"));
    wait_for(&mut harness, "b.txt deleted permanently", |_| {
        !b_path.exists()
    });
    assert!(!b_path.exists());
}

#[test]
fn permanent_delete_toast_persists_until_closed() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-permanent-delete-toast");
    let b_path = fixture.root.join("b.txt");
    let done = tr0("ui.runtime.114");

    harness.click(Role::Label, "b.txt");
    wait_for(&mut harness, "b.txt selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &b_path.to_string_lossy())
    });
    harness.shortcut(Shortcut::parse("cmd-shift-backspace").unwrap());
    wait_for(&mut harness, "permanent delete confirm", |harness| {
        harness.app.dialog_is_open() && harness.find(Role::Button, &tr0("ui.358")).is_some()
    });
    harness.click(Role::Button, &tr0("ui.358"));
    wait_for(&mut harness, "b.txt deleted permanently", |harness| {
        !b_path.exists() && harness.find(Role::Status, &done).is_some()
    });

    // 永久删除不可撤销，提示必须一直留着等用户确认关闭。
    harness.advance(Duration::from_secs(20));
    harness.frame();
    assert!(
        harness.find(Role::Status, &done).is_some(),
        "permanent delete toast should stay until closed"
    );

    harness.click(Role::Button, "Close");
    wait_for(&mut harness, "permanent delete toast closed", |harness| {
        harness.find(Role::Status, &done).is_none()
    });
}

#[test]
fn confirm_before_trash_setting_controls_delete_confirmation() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-confirm-before-trash");
    let a_path = fixture.root.join("a.txt");
    let b_path = fixture.root.join("b.txt");

    // 开启「移到废纸篓前确认」时：按删除弹出确认框，不直接删。
    harness
        .app
        .debug_set_setting("confirm_before_trash", "true");
    harness.click(Role::Label, "a.txt");
    wait_for(&mut harness, "a.txt selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &a_path.to_string_lossy())
    });
    harness.shortcut(Shortcut::parse("cmd-backspace").unwrap());
    wait_for(&mut harness, "trash confirm dialog opens", |harness| {
        harness.app.dialog_is_open()
    });
    harness.key(Key::Escape);
    wait_for(&mut harness, "trash confirm closed", |harness| {
        !harness.app.dialog_is_open()
    });
    assert!(a_path.exists(), "cancelling confirm must keep file");

    // 关闭「移到废纸篓前确认」时：即使旧错键 confirm_trash 为 true，按删除也不再弹确认框。
    harness.app.debug_set_setting("confirm_trash", "true");
    harness
        .app
        .debug_set_setting("confirm_before_trash", "false");
    harness.click(Role::Label, "b.txt");
    wait_for(&mut harness, "b.txt selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &b_path.to_string_lossy())
    });
    harness.shortcut(Shortcut::parse("cmd-backspace").unwrap());
    for _ in 0..8 {
        harness.frame();
        assert!(
            !harness.app.dialog_is_open(),
            "confirm_before_trash=false must skip the trash confirmation dialog"
        );
    }
}

#[test]
fn new_folder_shortcut_creates_and_selects() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-newfolder");
    let target = fixture.root.join("NewDir");

    harness.shortcut(Shortcut::parse("cmd-shift-n").unwrap());
    wait_for(&mut harness, "new folder dialog", |harness| {
        harness.app.dialog_is_open()
    });
    harness.frame();
    harness.type_text("NewDir");
    harness.key(Key::Enter);
    wait_for(&mut harness, "NewDir created and selected", |harness| {
        target.is_dir()
            && harness
                .app
                .selected_paths()
                .iter()
                .any(|path| path == &target.to_string_lossy())
    });
}

#[test]
fn rename_moves_file_and_selects_new_path() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-rename");
    let old_path = fixture.root.join("a.txt");
    let new_path = fixture.root.join("renamed.txt");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness.find(Role::Button, &tr0("ui.325")).is_some()
    });
    harness.click(Role::Button, &tr0("ui.325"));
    wait_for(&mut harness, "rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    harness.frame();
    harness.type_text("renamed");
    harness.key(Key::Enter);
    wait_for(&mut harness, "rename finished", |harness| {
        !old_path.exists()
            && new_path.exists()
            && harness
                .app
                .selected_paths()
                .iter()
                .any(|path| path == &new_path.to_string_lossy())
    });
}

#[test]
fn enter_starts_rename_on_selected_entry() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-enter-rename");
    let old_path = fixture.root.join("a.txt");
    let new_path = fixture.root.join("renamed.txt");

    harness.click(Role::Label, "a.txt");
    wait_for(&mut harness, "a.txt selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &old_path.to_string_lossy())
    });
    // 回车应该进入重命名，而不是打开文件。
    harness.key(Key::Enter);
    wait_for(&mut harness, "rename dialog from enter", |harness| {
        harness.app.dialog_is_open()
    });
    harness.frame();
    harness.type_text("renamed");
    harness.key(Key::Enter);
    wait_for(&mut harness, "renamed by enter", |_| {
        !old_path.exists() && new_path.exists()
    });
}

#[test]
fn multi_selection_rename_appends_numbers() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-multi-rename");
    let first = fixture.root.join("photo(1).txt");
    let second = fixture.root.join("photo(2).txt");

    harness.click(Role::Label, "a.txt");
    harness.frame();
    harness.hold_command(true);
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    assert_eq!(harness.app.selected_paths().len(), 2);

    // 多选后回车：输入一个名称，每个文件自动追加 (1)、(2) 编号。
    harness.key(Key::Enter);
    wait_for(&mut harness, "multi rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    harness.frame();
    harness.type_text("photo");
    harness.key(Key::Enter);
    wait_for(&mut harness, "numbered files created", |_| {
        first.exists() && second.exists()
    });
}

#[test]
fn trash_path_constant_is_sentinel() {
    assert_eq!(TRASH_PATH, "__system_trash__");
}

#[test]
fn context_menu_entry_has_missing_items() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-context-items");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextOpen"))
            .is_some()
    });
    // 旧前端有、之前缺的条目现在都在：Quick Look、打开方式、移动到…、复制路径、简介。
    for key in [
        "p2.contextQuicklook",
        "ui.180",
        "ui.359",
        "ui.355",
        "ui.357",
    ] {
        assert!(
            harness.find(Role::MenuItem, &tr0(key)).is_some(),
            "missing entry menu item: {key}"
        );
    }
    // 与快捷行「拷贝」重复的拷贝文件引用已移除。
    assert!(harness.find(Role::MenuItem, "Copy File").is_none());
    assert!(harness.find(Role::Button, "Copy File").is_none());
}

#[test]
fn background_menu_has_new_submenu_and_refresh() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-bg-menu");

    // 在列表背景（a.txt 行的下方）右键，避开任何行。
    let a = harness.get(Role::Label, "a.txt").rect();
    harness.secondary_click_at((a.x + a.w * 0.5, a.y + a.h + 60.0));
    wait_for(&mut harness, "background menu", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.344")).is_some()
    });
    for key in ["ui.021", "ui.344", "ui.180", "ui.584", "ui.355"] {
        assert!(
            harness.find(Role::MenuItem, &tr0(key)).is_some(),
            "missing background menu item: {key}"
        );
    }
    // 展开「新建」子菜单，确认新文件夹与新建文件都在。
    harness.click(Role::MenuItem, &tr0("ui.021"));
    wait_for(&mut harness, "new submenu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("tasks.literal.032"))
            .is_some()
    });
    assert!(harness
        .find(Role::MenuItem, &tr0("ui.runtime.167"))
        .is_some());
}

#[test]
fn new_file_from_background_menu_creates_and_selects() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-newfile");
    let expected = fixture
        .root
        .join(format!("{}.txt", tr0("menu.new.untitled")));

    let a = harness.get(Role::Label, "a.txt").rect();
    harness.secondary_click_at((a.x + a.w * 0.5, a.y + a.h + 60.0));
    wait_for(&mut harness, "background menu", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.021")).is_some()
    });
    harness.click(Role::MenuItem, &tr0("ui.021"));
    wait_for(&mut harness, "new submenu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("ui.runtime.167"))
            .is_some()
    });
    harness.click(Role::MenuItem, &tr0("ui.runtime.167"));
    wait_for(&mut harness, "new file created and selected", |harness| {
        expected.is_file()
            && harness
                .app
                .selected_paths()
                .iter()
                .any(|path| path == &expected.to_string_lossy())
    });
}

#[test]
fn select_all_shortcut_selects_every_entry() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-selectall");

    harness.shortcut(Shortcut::parse("cmd-a").unwrap());
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let b = fixture.root.join("b.txt").to_string_lossy().into_owned();
    wait_for(&mut harness, "all entries selected", |harness| {
        let selected = harness.app.selected_paths();
        selected.contains(&a) && selected.contains(&b)
    });
}

#[test]
fn apply_move_to_ignores_same_directory() {
    // 目标就是当前目录时不应入队（由 apply_pane_action 判定同目录跳过）。
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-move-same");
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let current = fixture.root.to_string_lossy().into_owned();
    let before = harness.app.latest_task_status();
    harness.app.apply_pane_action(
        0,
        PaneAction::MoveTo {
            paths: vec![a],
            dest_dir: current,
        },
    );
    assert_eq!(harness.app.latest_task_status(), before);
}

#[test]
fn context_menu_open_with_submenu_lists_system_entries() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-openwith-submenu");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.180")).is_some()
    });
    harness.click(Role::MenuItem, &tr0("ui.180"));
    wait_for(&mut harness, "open with submenu entries", |harness| {
        let names: Vec<String> = harness
            .all(Role::MenuItem)
            .iter()
            .filter_map(|element| element.name().map(str::to_owned))
            .collect();
        let finder = tr0("ui.runtime.086");
        let terminal = tr0("ui.584");
        let other = tr0("ui.755");
        // 「在 Finder 中显示」「在终端中打开」只在首层菜单出现一次，子菜单不再重复。
        names.iter().filter(|name| **name == finder).count() == 1
            && names.iter().filter(|name| **name == terminal).count() == 1
            && names.contains(&other)
    });
}

/// 按屏幕从上到下的顺序列出当前展开菜单里的条目名。
fn menu_item_order(harness: &Harness<FinderApp>) -> Vec<String> {
    let mut items: Vec<(f32, String)> = harness
        .all(Role::MenuItem)
        .into_iter()
        .filter_map(|element| {
            let name = element.name()?.to_owned();
            Some((element.rect().y, name))
        })
        .collect();
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn option_key_switches_open_with_to_always_open_with() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-openwith-option");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.180")).is_some()
    });

    // 按住 Option：右键「打开方式」改成「始终以此方式打开」。
    harness.ctx.input.alt = true;
    harness.frame();
    wait_for(&mut harness, "always open with", |harness| {
        harness.find(Role::MenuItem, &tr0("ui-756")).is_some()
    });
    assert!(harness.find(Role::MenuItem, &tr0("ui.180")).is_none());

    harness.ctx.input.alt = false;
    harness.frame();
    wait_for(&mut harness, "open with returns", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.180")).is_some()
    });
}

#[test]
fn context_menu_entry_order_matches_original() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-context-order");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("Docs")).unwrap();
    let helper = fixture.db_root.join("ShellBridge");
    std::fs::write(&helper, b"#!/bin/sh\nexit 0\n").unwrap();
    std::env::set_var("FINDER_RUST_BRIDGE_HELPER", &helper);
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some() && harness.find(Role::Label, "Docs").is_some()
    });

    // 文件：顺序与原前端 entryMenuItems 一致。
    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "file context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextOpen"))
            .is_some()
    });
    // 快捷行（重命名/拷贝/剪切/废纸篓）是纯图标按钮，不在菜单项序列里。
    for label in ["Rename", "Copy", "Cut", "Move to Trash"] {
        assert!(
            harness.find(Role::Button, label).is_some(),
            "missing quick action button: {label}"
        );
    }
    let file_items = menu_item_order(&harness);
    let expected_file = [
        tr0("p2.contextOpen"),
        tr0("p2.contextQuicklook"),
        tr0("ui.180"),
        tr0("ui.359"),
        tr0("context.send"),
        tr0("p2.contextStage"),
        tr0("context.createShortcut"),
        tr0("ui.355"),
        tr0("ui.runtime.086"),
        tr0("ui.584"),
        tr0("ui.322"),
        tr0("context.rating"),
        tr0("ui.357"),
    ];
    assert_eq!(file_items, expected_file, "file context menu order");
    // 分组之间有分隔线：相邻菜单项间距超过普通行距（约 30）的位置应当恰好出现在
    // 打开方式之后、投送之后、复制路径之后、简介之前。
    let mut spans: Vec<(f32, f32)> = harness
        .all(Role::MenuItem)
        .into_iter()
        .map(|element| {
            let rect = element.rect();
            (rect.y, rect.y + rect.h)
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let gaps: Vec<f32> = spans.windows(2).map(|pair| pair[1].0 - pair[0].1).collect();
    let normal = gaps.iter().copied().fold(f32::INFINITY, f32::min);
    let separated: Vec<usize> = gaps
        .iter()
        .enumerate()
        .filter(|(_, gap)| **gap > normal + 3.0)
        .map(|(index, _)| index)
        .collect();
    // 分隔线在：打开方式一组之后、投送之后、复制路径之后、评分之后。
    assert_eq!(separated, vec![2, 5, 7, 11], "gaps: {gaps:?}");
    harness.key(Key::Escape);
    harness.frame();

    // 文件夹：没有快速查看，多出固定项；置顶打开方式仍在标签前、简介在最后。
    harness.secondary_click(Role::Label, "Docs");
    wait_for(&mut harness, "folder context menu", |harness| {
        harness.find(Role::MenuItem, &tr0("ui.356")).is_some()
    });
    let folder_items = menu_item_order(&harness);
    let expected_folder = [
        tr0("p2.contextOpen"),
        tr0("ui.180"),
        tr0("ui.359"),
        tr0("context.send"),
        tr0("p2.contextStage"),
        tr0("context.createShortcut"),
        tr0("ui.355"),
        tr0("ui.runtime.086"),
        tr0("ui.584"),
        tr0("ui.356"),
        tr0("ui.322"),
        tr0("context.rating"),
        tr0("ui.357"),
    ];
    assert_eq!(folder_items, expected_folder, "folder context menu order");
}

#[test]
fn context_menu_stays_open_after_right_click_on_name() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-context-stays-open");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextOpen"))
            .is_some()
    });
    // 右键落在文件名（行内子控件）上，菜单也要在后续帧保持打开。
    for _ in 0..3 {
        harness.frame();
    }
    assert!(harness
        .find(Role::MenuItem, &tr0("p2.contextOpen"))
        .is_some());
}

#[test]
fn context_menu_create_shortcut_makes_symlink() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-create-shortcut");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("context.createShortcut"))
            .is_some()
    });
    harness.click(Role::MenuItem, &tr0("context.createShortcut"));
    let link = fixture.root.join("a.txt Shortcut");
    wait_for(&mut harness, "symlink created", |_| {
        link.symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
    });
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        fixture.root.join("a.txt")
    );
}

#[test]
fn context_menu_quick_row_buttons_close_menu_and_dispatch() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-quick-row");

    harness.secondary_click(Role::Label, "a.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextOpen"))
            .is_some()
    });
    // 快捷行四个按钮都在，且菜单里不再有拷贝文件引用。
    for key in ["ui.325", "ui.348", "ui.007", "ui.024"] {
        assert!(
            harness.find(Role::Button, &tr0(key)).is_some(),
            "missing quick action button: {key}"
        );
    }
    assert!(harness.find(Role::MenuItem, "Copy File").is_none());

    harness.click(Role::Button, &tr0("ui.348"));
    wait_for(&mut harness, "clipboard copy", |harness| {
        harness.app.copied_paths()
            == vec![fixture.root.join("a.txt").to_string_lossy().into_owned()]
    });
    // 点击图标按钮后菜单应当关闭。
    wait_for(&mut harness, "menu closed", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextOpen"))
            .is_none()
    });
}

#[test]
fn reveal_terminal_and_open_with_actions_dispatch_to_services() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-system-actions");

    // 空路径在参数校验阶段就失败，不会真的调用 /usr/bin/open；错误经 SystemOpenDone 弹成提示。
    harness
        .app
        .apply_pane_action(0, PaneAction::RevealInFinder { paths: vec![] });
    wait_for(&mut harness, "reveal error toast", |harness| {
        harness.find(Role::Status, "没有可操作的文件").is_some()
    });
    harness.app.apply_pane_action(
        0,
        PaneAction::OpenInTerminal {
            path: String::new(),
        },
    );
    wait_for(&mut harness, "terminal error toast", |harness| {
        harness.all(Role::Status).iter().any(|item| {
            item.name()
                .is_some_and(|name| name.starts_with("需要绝对路径"))
        })
    });
    // 无效 bundle id 同样在 open_with_app 校验阶段被拒绝，不启动外部程序。
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    harness.app.apply_pane_action(
        0,
        PaneAction::OpenWith {
            paths: vec![a],
            bundle_id: "bad id".into(),
        },
    );
    wait_for(&mut harness, "open with error toast", |harness| {
        harness.find(Role::Status, "无效的应用标识").is_some()
    });
}

#[test]
fn sidebar_settings_entry_opens_settings() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-sidebar-settings");
    let label = tr0("sidebar.settings");
    wait_for(&mut harness, "sidebar settings link", |harness| {
        harness.find(Role::Link, &label).is_some()
    });
    harness.click(Role::Link, &label);
    wait_for(&mut harness, "settings opened from sidebar", |harness| {
        harness.app.settings_is_open()
    });
}

#[test]
fn trash_page_toolbar_empty_trash_button_opens_confirm_dialog() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-trash-empty-trash");
    // 清空废纸篓入口已从侧栏底部移到废纸篓页面的工具条，先进入废纸篓页面。
    let trash = tr0("sidebar.trash");
    wait_for(&mut harness, "sidebar trash link", |harness| {
        harness.find(Role::Link, &trash).is_some()
    });
    harness.click(Role::Link, &trash);
    wait_for(&mut harness, "trash page", |harness| {
        harness.app.current_path() == TRASH_PATH
    });
    let label = tr0("ui.362");
    wait_for(
        &mut harness,
        "trash toolbar empty trash button",
        |harness| harness.find(Role::Button, &label).is_some(),
    );
    // 侧栏底部可能也有同名按钮，取最靠上的那个（工具条行）。
    let button = harness
        .all(Role::Button)
        .into_iter()
        .filter(|item| item.name() == Some(label.as_str()))
        .min_by(|a, b| a.center().1.total_cmp(&b.center().1))
        .expect("trash toolbar empty trash button");
    harness.click_at(button.center());
    wait_for(&mut harness, "empty trash confirm dialog", |harness| {
        harness.app.dialog_is_open()
    });
    harness.click(Role::Button, &tr0("dialog.cancel"));
    wait_for(&mut harness, "empty trash confirm cancelled", |harness| {
        !harness.app.dialog_is_open()
    });
}

#[test]
fn sidebar_shows_volumes_clouds_tags_and_custom_groups() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-sidebar-content");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("Dropbox")).unwrap();
    std::fs::create_dir_all(
        fixture
            .root
            .join("Library/Mobile Documents/com~apple~CloudDocs"),
    )
    .unwrap();
    let projects = fixture.root.join("Projects");
    std::fs::create_dir_all(&projects).unwrap();
    let services = app_services::FinderServices::new();
    services.create_tag("Work".into(), None).unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    // 标签随主页数据加载（maybe_load_home 只在主页路径触发），先点侧栏「工作台」进入主页。
    let workbench = tr0("sidebar.workbench");
    wait_for(&mut harness, "workbench link", |harness| {
        harness.find(Role::Link, &workbench).is_some()
    });
    harness.click(Role::Link, &workbench);
    let root_volume = tr0("sidebar.rootVolume");
    let icloud = tr0("ui.760");
    // Macintosh HD 固定显示：即便旧设置关掉也一样在侧栏。
    harness
        .app
        .debug_set_setting("sidebar_show_macintosh_hd", "false");
    wait_for(
        &mut harness,
        "volumes clouds and tags in sidebar",
        |harness| {
            harness.find(Role::Link, &root_volume).is_some()
                && harness.find(Role::Link, "Dropbox").is_some()
                && harness.find(Role::Link, &icloud).is_some()
                && harness.find(Role::Link, "Work").is_some()
        },
    );

    // 自定义分组写进设置后出现在侧栏，默认展开显示分组内目录，点标题可折叠。
    let groups = format!(
        "[{{\"id\":\"g1\",\"name\":\"Pinned\",\"paths\":[\"{}\"]}}]",
        projects.to_string_lossy()
    );
    harness.app.debug_set_setting(SIDEBAR_GROUPS_KEY, &groups);
    wait_for(&mut harness, "custom group in sidebar", |harness| {
        harness.find(Role::Label, "Pinned").is_some()
            && harness.find(Role::Link, "Projects").is_some()
    });
    harness.click(Role::Label, "Pinned");
    wait_for(&mut harness, "custom group collapsed", |harness| {
        harness.find(Role::Link, "Projects").is_none()
    });
}

#[test]
fn sidebar_collapse_persists_and_hides_section() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-sidebar-collapse");
    let tags = tr0("sidebar.tags");
    let empty = tr0("sidebar.emptyTags");
    wait_for(&mut harness, "tags section expanded", |harness| {
        harness.find(Role::Label, &tags).is_some() && harness.find(Role::Label, &empty).is_some()
    });
    harness.click(Role::Label, &tags);
    wait_for(&mut harness, "tags collapsed and persisted", |harness| {
        harness.find(Role::Label, &empty).is_none()
            && harness
                .app
                .setting_value(SIDEBAR_PREFS_KEY)
                .is_some_and(|raw| raw.contains("\"tags\":true"))
    });
    harness.click(Role::Label, &tags);
    wait_for(&mut harness, "tags expanded and persisted", |harness| {
        harness.find(Role::Label, &empty).is_some()
            && harness
                .app
                .setting_value(SIDEBAR_PREFS_KEY)
                .is_some_and(|raw| raw.contains("\"tags\":false"))
    });
}

#[test]
fn sidebar_width_drag_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-sidebar-width");
    let splitter = harness
        .all(Role::Splitter)
        .into_iter()
        .min_by(|a, b| a.center().0.total_cmp(&b.center().0))
        .expect("sidebar splitter");
    let center = splitter.center();
    harness.drag_at(center, (center.0 + 60.0, center.1));
    // 宽度写回有 300ms 防抖，推进测试时钟越过它。
    harness.advance(Duration::from_millis(400));
    wait_for(&mut harness, "sidebar width persisted", |harness| {
        harness
            .app
            .setting_value(SIDEBAR_PREFS_KEY)
            .is_some_and(|raw| {
                raw.strip_prefix("{\"width\":")
                    .and_then(|rest| rest.split(',').next())
                    .and_then(|value| value.parse::<i32>().ok())
                    .is_some_and(|width| width > DEFAULT_WIDTH)
            })
    });
}

#[test]
fn sidebar_tag_click_opens_tag_location_with_pane_layout() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-sidebar-tag-filter");
    let a_path = fixture.root.join("a.txt");
    let b_path = fixture.root.join("b.txt");
    std::fs::write(&a_path, b"a").unwrap();
    std::fs::write(&b_path, b"bb").unwrap();
    let services = app_services::FinderServices::new();
    let work = services.create_tag("Work".into(), None).unwrap();
    let personal = services.create_tag("Personal".into(), None).unwrap();
    services
        .set_file_tags(a_path.to_string_lossy().into_owned(), vec![work.id.clone()])
        .unwrap();
    services
        .set_file_tags(
            b_path.to_string_lossy().into_owned(),
            vec![personal.id.clone()],
        )
        .unwrap();

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some() && harness.find(Role::Label, "b.txt").is_some()
    });
    // 先点侧栏「工作台」进入主页路径，主页数据加载后侧栏才有标签行。
    let workbench = tr0("sidebar.workbench");
    wait_for(&mut harness, "workbench link", |harness| {
        harness.find(Role::Link, &workbench).is_some()
    });
    harness.click(Role::Link, &workbench);
    wait_for(&mut harness, "home page with tag rows", |harness| {
        harness.app.current_path() == HOME_PATH
            && harness.find(Role::Link, "Work").is_some()
            && harness.find(Role::Link, "Personal").is_some()
    });
    // 切到图标网格，验证标签位置沿用当前窗格布局。
    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "grid view", |harness| {
        harness.app.view_mode() == finder_desktop::logic::session::ViewMode::Grid
    });

    // 点侧栏标签 Work：进入该标签的虚拟位置，只列出带该标签的文件。
    harness.click(Role::Link, "Work");
    wait_for(&mut harness, "work tag location", |harness| {
        harness.app.current_path() == tag_path(&work.id)
            && harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "b.txt").is_none()
    });
    assert_eq!(
        harness.app.view_mode(),
        finder_desktop::logic::session::ViewMode::Grid
    );

    // 点侧栏标签 Personal：切到另一个标签位置。
    harness.click(Role::Link, "Personal");
    wait_for(&mut harness, "personal tag location", |harness| {
        harness.app.current_path() == tag_path(&personal.id)
            && harness.find(Role::Label, "b.txt").is_some()
            && harness.find(Role::Label, "a.txt").is_none()
    });

    // 后退回到 Work，前进回到 Personal，向上一级回到工作台。
    harness.click(Role::Button, "Back");
    wait_for(&mut harness, "back to work tag", |harness| {
        harness.app.current_path() == tag_path(&work.id)
            && harness.find(Role::Label, "a.txt").is_some()
    });
    harness.click(Role::Button, "Forward");
    wait_for(&mut harness, "forward to personal tag", |harness| {
        harness.app.current_path() == tag_path(&personal.id)
    });
    harness.shortcut(Shortcut::parse("cmd-up").unwrap());
    wait_for(&mut harness, "up from tag to home", |harness| {
        harness.app.current_path() == HOME_PATH
    });
}

#[test]
fn context_menu_right_click_anywhere_in_grid_cell_targets_entry() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-grid-probe");
    harness.click(Role::RadioButton, "Icon grid");
    wait_for(&mut harness, "grid view", |harness| {
        harness.app.view_mode() == finder_desktop::logic::session::ViewMode::Grid
    });
    let label = harness.get(Role::Label, "a.txt").rect();
    // 图标外框上半部分（缩略图/通用图标所在区域）与左上角留白都算这个图标。
    let points = [
        (label.x + label.w * 0.5, label.y - 24.0),
        (label.x - 1.0, label.y - 45.0),
    ];
    for at in points {
        harness.secondary_click_at(at);
        wait_for(&mut harness, "grid cell context menu", |harness| {
            harness
                .find(Role::MenuItem, &tr0("p2.contextOpen"))
                .is_some()
        });
        harness.key(Key::Escape);
        wait_for(&mut harness, "menu closed", |harness| {
            harness
                .find(Role::MenuItem, &tr0("p2.contextOpen"))
                .is_none()
        });
    }
}

#[test]
fn folder_selection_shows_total_size_in_status_and_info() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-folder-size");
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(fixture.root.join("Docs/nested")).unwrap();
    std::fs::write(fixture.root.join("Docs/nested/data.bin"), vec![0u8; 2048]).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some() && harness.find(Role::Label, "Docs").is_some()
    });
    harness.click(Role::Label, "Docs");
    wait_for(&mut harness, "folder selection size", |harness| {
        harness.app.selected_paths().len() == 1 && harness.app.selection_bytes() == Some(2048)
    });
    assert!(harness.find(Role::Label, "1 selected · 2 KB").is_some());
    harness.click(Role::Button, "Get Info");
    wait_for(&mut harness, "folder info size", |harness| {
        harness.find(Role::Label, "Folder · 2 KB").is_some()
    });
    harness.shortcut(Shortcut::parse("cmd-a").unwrap());
    wait_for(&mut harness, "multi selection folder size", |harness| {
        harness.app.selected_paths().len() == 2
            && harness.app.selection_bytes() == Some(2049)
            && harness.app.info_selection_bytes() == Some(2049)
    });
    let summaries = harness
        .all(Role::Label)
        .into_iter()
        .filter(|element| element.name() == Some("2 selected · 2 KB"))
        .count();
    assert_eq!(summaries, 2);
}

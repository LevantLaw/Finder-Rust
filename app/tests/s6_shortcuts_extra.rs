//! S6c 补充集成测试：快捷键表新增映射的命令（打开、新建文本文件、复制路径、
//! 关闭窗口、切换全屏）按键后触发对应行为，以及新命令在快捷键录制里的冲突检测。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::Shortcut;
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::shortcuts::{build_keymap, Command};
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
        let root = std::env::temp_dir().join(format!("finder-keys-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-keys-{name}-db-{}", std::process::id()));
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

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("alpha.txt"), b"hello world").unwrap();
    std::fs::write(fixture.root.join("beta.txt"), b"second file").unwrap();
    let subdir = fixture.root.join("subdir");
    std::fs::create_dir_all(&subdir).unwrap();
    std::fs::write(subdir.join("child.txt"), b"child").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

fn scroll_to(harness: &mut Harness<FinderApp>, role: Role, name: &str) -> bool {
    // 设置 sheet 的滚动视口大约在 y 70..872，只有中心点落在里面的控件才能点到。
    let in_window = |element: &cpui_test::Element| {
        let rect = element.rect();
        let center = rect.y + rect.h / 2.0;
        (70.0..=860.0).contains(&center)
    };
    for _ in 0..12 {
        harness.frame();
        if harness
            .find(role, name)
            .is_some_and(|element| in_window(&element))
        {
            return true;
        }
        // 设置 sheet 的滚动视口在右侧内容区（导航栏在左）。取内容区中部的点滚动，
        // 避免落在导航栏/间隙上导致滚动无效。
        harness.scroll_at((950.0, 420.0), 0.0, 140.0);
    }
    harness
        .find(role, name)
        .is_some_and(|element| in_window(&element))
}

#[test]
fn shortcut_copy_path_copies_selected_real_path() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("copy-path");
    harness.click(Role::Label, "alpha.txt");
    harness.frame();
    let expected = fixture
        .root
        .join("alpha.txt")
        .to_string_lossy()
        .into_owned();
    assert_eq!(harness.app.selected_paths(), vec![expected.clone()]);

    let mut output = harness.shortcut(Shortcut::parse("cmd-shift-c").unwrap());
    for _ in 0..20 {
        if output.clipboard.is_some() {
            break;
        }
        output = harness.frame();
    }
    assert_eq!(output.clipboard.as_deref(), Some(expected.as_str()));
}

#[test]
fn copy_path_shows_a_toast() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("copy-path-toast");
    harness.click(Role::Label, "alpha.txt");
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-shift-c").unwrap());
    let copied = tr0("ui.runtime.107");
    wait_for(&mut harness, "copy path toast", |harness| {
        harness.find(Role::Status, &copied).is_some()
    });
}

#[test]
fn shortcut_new_file_creates_untitled_and_selects_it() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("new-file");
    let name = format!("{}.txt", tr0("menu.new.untitled"));
    harness.shortcut(Shortcut::parse("cmd-alt-n").unwrap());
    wait_for(&mut harness, "new file created", |harness| {
        harness.find(Role::Label, &name).is_some()
    });
    let created = fixture.root.join(&name).to_string_lossy().into_owned();
    assert!(fixture.root.join(&name).is_file());
    assert_eq!(harness.app.selected_paths(), vec![created]);
}

#[test]
fn shortcut_open_enters_selected_directory() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("open-dir");
    harness.click(Role::Label, "subdir");
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-o").unwrap());
    let subdir = fixture.root.join("subdir").to_string_lossy().into_owned();
    wait_for(&mut harness, "entered subdir", |harness| {
        harness.app.current_path() == subdir && harness.find(Role::Label, "child.txt").is_some()
    });
}

#[test]
fn shortcut_toggles_fullscreen() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("fullscreen");
    let on = harness.shortcut(Shortcut::parse("cmd-ctrl-f").unwrap());
    assert_eq!(on.fullscreen, Some(true));
    let off = harness.shortcut(Shortcut::parse("cmd-ctrl-f").unwrap());
    assert_eq!(off.fullscreen, Some(false));
}

#[test]
fn shortcut_close_window_requests_close() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("close-window");
    let output = harness.shortcut(Shortcut::parse("cmd-w").unwrap());
    assert!(output.request_close);
}

#[test]
fn new_command_recording_checks_conflicts_and_takes_effect() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("conflict-new");
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    wait_for(&mut harness, "settings open", |harness| {
        harness.app.settings_is_open()
    });
    harness.click(Role::Link, &tr0("p2.page.shortcuts"));
    harness.frame();

    // file.new 默认绑定 ⌘ ⌥ N。
    let new_file_row = "⌘ ⌥ N";
    assert!(
        scroll_to(&mut harness, Role::Button, new_file_row),
        "file.new shortcut row not reachable"
    );
    let cancel = tr0("settings.cancel");

    // 录制成已有默认绑定 cmd+f（search.page）→ 弹冲突框。
    harness.click(Role::Button, new_file_row);
    harness.frame();
    assert!(harness.app.settings_is_recording());
    harness.shortcut(Shortcut::parse("cmd-f").unwrap());
    wait_for(&mut harness, "conflict with search.page", |harness| {
        harness.app.settings_conflict_open()
    });
    wait_for(&mut harness, "cancel button", |harness| {
        harness.find(Role::Button, &cancel).is_some()
    });
    harness.click(Role::Button, &cancel);
    wait_for(&mut harness, "conflict dismissed", |harness| {
        !harness.app.settings_conflict_open()
    });

    // 录制成 file.copyPath 的别名 cmd+shift+c → 同样识别为冲突。
    harness.frame();
    harness.click(Role::Button, new_file_row);
    harness.frame();
    assert!(harness.app.settings_is_recording());
    harness.shortcut(Shortcut::parse("cmd-shift-c").unwrap());
    wait_for(
        &mut harness,
        "conflict with file.copyPath alias",
        |harness| harness.app.settings_conflict_open(),
    );
    wait_for(&mut harness, "cancel button", |harness| {
        harness.find(Role::Button, &cancel).is_some()
    });
    harness.click(Role::Button, &cancel);
    wait_for(&mut harness, "conflict dismissed", |harness| {
        !harness.app.settings_conflict_open()
    });

    // 录制成空闲绑定 cmd+alt+j → 无冲突，保存后生效。
    harness.frame();
    harness.click(Role::Button, new_file_row);
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-alt-j").unwrap());
    harness.frame();
    assert!(!harness.app.settings_conflict_open());
    assert_eq!(harness.app.settings_draft(), Some("cmd+alt+j"));
    let save = tr0("settings.save");
    wait_for(&mut harness, "save button", |harness| {
        harness.find(Role::Button, &save).is_some()
    });
    harness.click(Role::Button, &save);
    wait_for(&mut harness, "file.new override persisted", |harness| {
        harness.app.shortcut_binding("file.new").as_deref() == Some("cmd+alt+j")
    });
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    wait_for(&mut harness, "settings closed", |harness| {
        !harness.app.settings_is_open()
    });
    harness.frame();
    assert!(harness
        .ctx
        .keymap()
        .keys(Command::NewFile)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-alt-j").unwrap()));

    // 关闭设置后按新绑定，确实触发新建文本文件。
    let name = format!("{}.txt", tr0("menu.new.untitled"));
    harness.shortcut(Shortcut::parse("cmd-alt-j").unwrap());
    wait_for(&mut harness, "new file via rebound shortcut", |harness| {
        harness.find(Role::Label, &name).is_some()
    });
}

#[test]
fn type_search_and_escape_ignore_text_input_focus_and_workspace() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6x-type-search-guard");
    let alpha = fixture.root.join("alpha.txt");
    let zebra = fixture.root.join("zebra.txt");
    std::fs::write(&alpha, b"a").unwrap();
    std::fs::write(&zebra, b"z").unwrap();

    // 重新加载以看到新文件并选中 alpha.txt。
    harness.shortcut(Shortcut::parse("cmd-r").unwrap());
    wait_for(&mut harness, "zebra visible", |harness| {
        harness.find(Role::Label, "zebra.txt").is_some()
    });
    harness.click(Role::Label, "alpha.txt");
    wait_for(&mut harness, "alpha selected", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|path| path == &alpha.to_string_lossy())
    });

    // 场景 1：信息面板打开并聚焦标签输入框时，输入 z 与按 Esc 不应改选或清空窗格选择。
    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    let tag_input_label = tr0("ui-582");
    wait_for(&mut harness, "info tag input visible", |harness| {
        harness.find(Role::ComboBox, &tag_input_label).is_some()
    });
    harness.click(Role::ComboBox, &tag_input_label);
    harness.frame();
    harness.type_text("z");
    harness.frame();
    assert_eq!(
        harness.app.selected_paths(),
        vec![alpha.to_string_lossy().into_owned()],
        "typing in focused text input must not trigger pane type-search"
    );
    harness.key(cpui::Key::Escape);
    harness.frame();
    assert_eq!(
        harness.app.selected_paths(),
        vec![alpha.to_string_lossy().into_owned()],
        "Escape in focused text input must not clear pane selection"
    );

    // 场景 2：切到工作台页面（工具）时，打字和 Esc 不应影响后台窗格。
    harness.shortcut(Shortcut::parse("cmd-i").unwrap());
    harness.frame();
    let tools_nav = tr0("toolbar.more.tools");
    wait_for(&mut harness, "tools sidebar item", |harness| {
        harness.find(Role::Link, &tools_nav).is_some()
            || harness.find(Role::Button, &tools_nav).is_some()
    });
    if harness.find(Role::Link, &tools_nav).is_some() {
        harness.click(Role::Link, &tools_nav);
    } else {
        harness.click(Role::Button, &tools_nav);
    }
    harness.frame();
    harness.type_text("z");
    harness.frame();
    harness.key(cpui::Key::Escape);
    harness.frame();
    assert_eq!(
        harness.app.selected_paths(),
        vec![alpha.to_string_lossy().into_owned()],
        "workspace page must suppress background pane type-search and Escape"
    );
}

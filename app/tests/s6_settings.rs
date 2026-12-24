//! S6c 集成测试：设置窗口十页导航、通用开关、外观字号即时生效、侧栏分组、
//! 搜索过滤开关、打开方式默认应用、快捷键录制保存/冲突/恢复。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::info::AppCandidate;
use finder_desktop::shortcuts::{build_keymap, Command};
use finder_desktop::state::{OpenWithData, SettingsPage, SettingsPageData};
use finder_desktop::ui::FinderApp;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct EnvGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvGuard {
    fn set(key: &'static str, value: String) -> Self {
        let previous = std::env::var_os(key);
        std::env::set_var(key, value);
        Self { key, previous }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        if let Some(value) = self.previous.take() {
            std::env::set_var(self.key, value);
        } else {
            std::env::remove_var(self.key);
        }
    }
}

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
            std::env::temp_dir().join(format!("finder-settings-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-settings-{name}-db-{}", std::process::id()));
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
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 900.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

fn open_settings(harness: &mut Harness<FinderApp>) {
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    harness.frame();
    wait_for(harness, "settings open", |harness| {
        harness.app.settings_is_open()
    });
}

fn open_page(harness: &mut Harness<FinderApp>, title_key: &str) {
    let title = tr0(title_key);
    harness.click(Role::Link, &title);
    harness.frame();
}

/// 长页面里滚动直到 `role`/`name` 控件完整出现在窗口内，返回是否找到。
fn scroll_to(harness: &mut Harness<FinderApp>, role: Role, name: &str) -> bool {
    // 设置 sheet 的滚动视口大约在 y 70..872，只有中心点落在里面的控件才能点到。
    let in_window = |element: &cpui_test::Element| {
        let rect = element.rect();
        let center = rect.y + rect.h / 2.0;
        (70.0..=860.0).contains(&center)
    };
    for _ in 0..8 {
        harness.frame();
        if harness
            .find(role, name)
            .is_some_and(|element| in_window(&element))
        {
            return true;
        }
        harness.scroll_at((650.0, 420.0), 0.0, 140.0);
    }
    harness
        .find(role, name)
        .is_some_and(|element| in_window(&element))
}

#[test]
fn cmd_comma_opens_and_closes_settings_with_ten_pages() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-open");
    open_settings(&mut harness);
    for page in SettingsPage::ALL {
        let title = tr0(page.title_key());
        assert!(
            harness.find(Role::Link, &title).is_some(),
            "nav item for page {} missing",
            page.as_str()
        );
    }
    assert_eq!(harness.app.settings_page(), SettingsPage::General);
    // 再按一次 cmd-, 关闭。
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    harness.frame();
    wait_for(&mut harness, "settings closed", |harness| {
        !harness.app.settings_is_open()
    });
}

#[test]
fn general_switch_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-general");
    open_settings(&mut harness);
    let label = tr0("settings.hide_status_bar_icon");
    wait_for(&mut harness, "general switch", |harness| {
        harness.find(Role::Switch, &label).is_some()
    });
    harness.click(Role::Switch, &label);
    wait_for(&mut harness, "setting written", |harness| {
        harness
            .app
            .setting_value("app.hide_status_bar_icon")
            .as_deref()
            == Some("false")
    });
}

#[test]
fn appearance_font_size_applies_immediately() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-font");
    open_settings(&mut harness);
    open_page(&mut harness, "settings.appearance");
    let ui_label = tr0("settings.font-ui-size");
    let pane_label = tr0("settings.font-pane-size");
    let icon_label = tr0("settings.font-icon-size");
    wait_for(&mut harness, "font size inputs", |harness| {
        harness.find(Role::SpinButton, &ui_label).is_some()
            && harness.find(Role::SpinButton, &pane_label).is_some()
            && harness.find(Role::SpinButton, &icon_label).is_some()
    });
    let input = harness.get(Role::SpinButton, &ui_label).center();
    harness.click_at(input);
    harness.key(Key::SelectAll);
    harness.type_text("16");
    harness.frame();
    assert_eq!(harness.ctx.theme().font_size, 16.0, "interface font size");
    wait_for(&mut harness, "ui font size written", |harness| {
        harness.app.setting_value("ui_font_size_px").as_deref() == Some("16")
    });
    let input = harness.get(Role::SpinButton, &icon_label).center();
    harness.click_at(input);
    harness.key(Key::SelectAll);
    harness.type_text("15");
    harness.frame();
    assert_eq!(harness.app.icon_label_size(), 15);
    wait_for(&mut harness, "icon label size written", |harness| {
        harness.app.setting_value("icon_label_size_px").as_deref() == Some("15")
    });
    let input = harness.get(Role::SpinButton, &pane_label).center();
    harness.click_at(input);
    harness.key(Key::SelectAll);
    harness.type_text("15");
    harness.frame();
    assert_eq!(harness.app.pane_font_size(), 15);
    wait_for(&mut harness, "pane font size written", |harness| {
        harness.app.setting_value("pane_font_size_px").as_deref() == Some("15")
    });
}

#[test]
fn display_show_file_size_toggle_and_shared_icon_font_size() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-size-toggle");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.display");

    // 「图标下方显示文件大小」默认关闭，打开后写入设置。
    let toggle = tr0("settings.show-icon-file-size");
    assert!(scroll_to(&mut harness, Role::Switch, &toggle));
    assert!(!harness.app.show_icon_file_size());
    harness.click(Role::Switch, &toggle);
    wait_for(&mut harness, "show file size written", |harness| {
        harness.app.setting_value("show_icon_file_size").as_deref() == Some("true")
    });
    harness.frame();
    assert!(harness.app.show_icon_file_size());

    // 图标字号和图标下方的文件大小共用一个设置：外观页只有「图标字号」一行，默认 10。
    open_page(&mut harness, "settings.appearance");
    let label = tr0("settings.font-icon-size");
    assert!(scroll_to(&mut harness, Role::SpinButton, &label));
    assert_eq!(harness.app.icon_label_size(), 10);
    assert!(harness
        .find(Role::SpinButton, "settings.font-annotation-size")
        .is_none());
    let input = harness.get(Role::SpinButton, &label).center();
    harness.click_at(input);
    harness.key(Key::SelectAll);
    harness.type_text("14");
    harness.frame();
    assert_eq!(harness.app.icon_label_size(), 14);
    wait_for(&mut harness, "icon label size written", |harness| {
        harness.app.setting_value("icon_label_size_px").as_deref() == Some("14")
    });
}

#[test]
fn appearance_pane_font_size_is_separate_from_ui() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-panel-font");
    open_settings(&mut harness);
    open_page(&mut harness, "settings.appearance");
    let pane_label = tr0("settings.font-pane-size");
    wait_for(&mut harness, "pane font input", |harness| {
        harness.find(Role::SpinButton, &pane_label).is_some()
    });
    let input = harness.get(Role::SpinButton, &pane_label).center();
    harness.click_at(input);
    harness.key(Key::SelectAll);
    harness.type_text("15");
    harness.frame();
    assert_eq!(harness.app.pane_font_size(), 15);
    assert_eq!(harness.app.ui_font_size(), 13);
    wait_for(&mut harness, "pane font size written", |harness| {
        harness.app.setting_value("pane_font_size_px").as_deref() == Some("15")
    });
}

#[test]
fn sidebar_toggle_and_group_add() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-sidebar");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.sidebar");
    // Macintosh HD 固定显示，不再是可切换项。
    assert!(
        harness
            .find(Role::Switch, &tr0("sidebar.rootVolume"))
            .is_none(),
        "Macintosh HD should not have a visibility switch"
    );
    let trash = tr0("sidebar.trash");
    wait_for(&mut harness, "sidebar switch", |harness| {
        harness.find(Role::Switch, &trash).is_some()
    });
    harness.click(Role::Switch, &trash);
    wait_for(&mut harness, "sidebar hide written", |harness| {
        harness.app.setting_value("sidebar_show_trash").as_deref() == Some("false")
    });

    // 分组输入在可见区域下方，先滚动到它。
    let name_placeholder = tr0("sidebar.groups.name");
    assert!(
        scroll_to(&mut harness, Role::TextInput, &name_placeholder),
        "group name input not reachable"
    );
    harness.click(Role::TextInput, &name_placeholder);
    harness.type_text("Work");
    let add = tr0("sidebar.groups.add");
    assert!(
        scroll_to(&mut harness, Role::Button, &add),
        "add group button not reachable"
    );
    harness.click(Role::Button, &add);
    wait_for(&mut harness, "group persisted", |harness| {
        harness
            .app
            .setting_value("sidebar_groups_v1")
            .is_some_and(|raw| raw.contains("Work"))
    });
}

#[test]
fn search_page_writes_filter_switches() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-search");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.search");
    let pinyin = tr0("search.option.pinyin");
    wait_for(&mut harness, "search toggle", |harness| {
        harness.find(Role::Switch, &pinyin).is_some()
    });
    harness.click(Role::Switch, &pinyin);
    wait_for(&mut harness, "pinyin written", |harness| {
        harness.app.setting_value("SearchPinyinEnabled").as_deref() == Some("false")
    });

    // 搜索页只剩五个过滤开关：不再出现建立索引按钮或自定义搜索文件夹输入框。
    assert!(
        harness.find(Role::Button, "Build index").is_none(),
        "build index button should be gone"
    );
    assert!(
        harness
            .find(Role::TextInput, "Add search location")
            .is_none(),
        "custom search folder input should be gone"
    );
}

#[test]
fn openwith_sets_default_application() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-openwith");
    open_settings(&mut harness);
    // 打开方式页依赖系统 LaunchServices，测试里直接注入候选数据。
    let mut data = OpenWithData::default();
    data.default_rows.insert(
        "txt".into(),
        vec![AppCandidate {
            bundle_id: "com.fake.app".into(),
            name: "FakeApp".into(),
            icon_base64: None,
        }],
    );
    harness
        .app
        .debug_inject_settings_data(SettingsPageData::OpenWith(data));
    harness.frame();
    let ext_label = ".txt";
    wait_for(&mut harness, "extension select", |harness| {
        harness.find(Role::ComboBox, ext_label).is_some()
    });
    harness.click(Role::ComboBox, ext_label);
    harness.frame();
    harness.click(Role::ListBoxOption, "FakeApp");
    wait_for(&mut harness, "default app chosen", |harness| {
        harness.app.settings_last_default_app() == Some(("txt".into(), "com.fake.app".into()))
    });
}

#[test]
fn shortcut_record_save_takes_effect() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-record");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.shortcuts");
    let record = "⌘ F";
    wait_for(&mut harness, "search.page shortcut row", |harness| {
        harness.find(Role::Button, record).is_some()
    });
    harness.click(Role::Button, record);
    harness.frame();
    assert!(
        harness.app.settings_is_recording(),
        "should enter recording"
    );

    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    assert_eq!(harness.app.settings_draft(), Some("cmd+shift+k"));

    let save = tr0("settings.save");
    wait_for(&mut harness, "save button", |harness| {
        harness.find(Role::Button, &save).is_some()
    });
    harness.click(Role::Button, &save);
    wait_for(&mut harness, "shortcut persisted", |harness| {
        harness.app.shortcut_binding("search.page").as_deref() == Some("cmd+shift+k")
    });
    harness.frame();
    // 新绑定已推给 keymap：cmd-shift-k 现在触发页面搜索。
    assert!(harness
        .ctx
        .keymap()
        .keys(Command::Search)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-shift-k").unwrap()));
    // 关闭设置窗口后按新绑定应打开搜索浮层。
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    harness.frame();
    wait_for(&mut harness, "settings closed", |harness| {
        !harness.app.settings_is_open()
    });
    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    wait_for(&mut harness, "search opened by new binding", |harness| {
        harness.app.search_is_open()
    });
}

#[test]
fn shortcut_conflict_cancel_and_confirm() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-conflict");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.shortcuts");
    let path_row = "⌘ L";
    wait_for(&mut harness, "nav.path shortcut row", |harness| {
        harness.find(Role::Button, path_row).is_some()
    });

    // 录制成已占用的 cmd+f → 弹冲突框，取消后绑定不变。
    harness.click(Role::Button, path_row);
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-f").unwrap());
    harness.frame();
    wait_for(&mut harness, "conflict dialog", |harness| {
        harness.app.settings_conflict_open()
    });
    let cancel = tr0("settings.cancel");
    wait_for(
        &mut harness,
        "cancel button in conflict dialog",
        |harness| harness.find(Role::Button, &cancel).is_some(),
    );
    harness.click(Role::Button, &cancel);
    harness.frame();
    wait_for(&mut harness, "conflict dismissed", |harness| {
        !harness.app.settings_conflict_open()
    });
    assert_eq!(
        harness.app.shortcut_binding("nav.path").as_deref(),
        Some("cmd+l")
    );

    // 先给对方（search.page，默认 ⌘ F）设一个自定义绑定 ⌘ ⇧ K，再让 nav.path 抢它。
    let page_row = "⌘ F";
    wait_for(&mut harness, "page row", |harness| {
        harness.find(Role::Button, page_row).is_some()
    });
    harness.click(Role::Button, page_row);
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    let save = tr0("settings.save");
    wait_for(&mut harness, "save override", |harness| {
        harness.find(Role::Button, &save).is_some()
    });
    harness.click(Role::Button, &save);
    wait_for(&mut harness, "page override persisted", |harness| {
        harness.app.shortcut_binding("search.page").as_deref() == Some("cmd+shift+k")
    });

    // nav.path 录制成对方自定义的 ⌘ ⇧ K → 冲突 → 确认替换。
    let replace = tr0("settings.shortcuts.conflict-replace");
    harness.click(Role::Button, path_row);
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    wait_for(&mut harness, "replace conflict dialog", |harness| {
        harness.app.settings_conflict_open()
    });
    wait_for(&mut harness, "replace button", |harness| {
        harness.find(Role::Button, &replace).is_some()
    });
    harness.click(Role::Button, &replace);
    wait_for(&mut harness, "path took the binding", |harness| {
        harness.app.shortcut_binding("nav.path").as_deref() == Some("cmd+shift+k")
    });
    assert_eq!(
        harness.app.shortcut_binding("search.page").as_deref(),
        Some("cmd+f")
    );
    harness.frame();
    // 新 keymap 已生效：关闭设置后 cmd-shift-k 触发编辑路径（打开 omnibox）。
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    harness.frame();
    wait_for(&mut harness, "settings closed", |harness| {
        !harness.app.settings_is_open()
    });
    harness.frame();
    assert!(harness
        .ctx
        .keymap()
        .keys(Command::FocusPath)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-shift-k").unwrap()));
    assert!(!harness
        .ctx
        .keymap()
        .keys(Command::Search)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-shift-k").unwrap()));
    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    wait_for(&mut harness, "path edit opened by new binding", |harness| {
        harness
            .find(Role::TextInput, &tr0("toolbar.editPath"))
            .is_some()
    });
}

#[test]
fn shortcut_conflict_replace_default_other_fails_with_error() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-conflict-default");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.shortcuts");
    let path_row = "⌘ L";
    wait_for(&mut harness, "nav.path shortcut row", |harness| {
        harness.find(Role::Button, path_row).is_some()
    });

    // 录制成 cmd+f：对方 search.page 用的就是默认绑定，reset 清不掉默认值，
    // 服务端仍拒绝冲突，界面必须显示错误而不是假装成功。
    harness.click(Role::Button, path_row);
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-f").unwrap());
    harness.frame();
    wait_for(&mut harness, "conflict dialog", |harness| {
        harness.app.settings_conflict_open()
    });
    let replace = tr0("settings.shortcuts.conflict-replace");
    wait_for(&mut harness, "replace button", |harness| {
        harness.find(Role::Button, &replace).is_some()
    });
    harness.click(Role::Button, &replace);
    wait_for(&mut harness, "conflict attempt recorded", |harness| {
        harness.app.settings_last_shortcut_attempt() == Some(("nav.path".into(), "cmd+f".into()))
    });
    wait_for(&mut harness, "conflict error shown", |harness| {
        harness.app.settings_error().is_some()
    });
    harness.frame();
    assert!(!harness.app.settings_conflict_open());
    assert_eq!(
        harness.app.shortcut_binding("nav.path").as_deref(),
        Some("cmd+l")
    );
    assert_eq!(
        harness.app.shortcut_binding("search.page").as_deref(),
        Some("cmd+f")
    );
}

#[test]
fn shortcut_reset_to_default() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-reset");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.shortcuts");
    let record = "⌘ F";
    wait_for(&mut harness, "search.page shortcut row", |harness| {
        harness.find(Role::Button, record).is_some()
    });
    harness.click(Role::Button, record);
    harness.frame();
    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    let save = tr0("settings.save");
    wait_for(&mut harness, "save button", |harness| {
        harness.find(Role::Button, &save).is_some()
    });
    harness.click(Role::Button, &save);
    wait_for(&mut harness, "override persisted", |harness| {
        harness.app.shortcut_binding("search.page").as_deref() == Some("cmd+shift+k")
    });

    let reset = tr0("ui.runtime.135");
    wait_for(&mut harness, "reset button", |harness| {
        harness.find(Role::Button, &reset).is_some()
    });
    harness.click(Role::Button, &reset);
    wait_for(&mut harness, "shortcut reset", |harness| {
        harness.app.shortcut_binding("search.page").as_deref() == Some("cmd+f")
    });
    harness.frame();
    assert!(harness
        .ctx
        .keymap()
        .keys(Command::Search)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-f").unwrap()));
}

#[test]
fn display_page_uses_segmented_controls_and_writes_settings() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-segmented");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.display");
    // 视图切换现在是分段控件（RadioButton），默认选中「Icon view」。
    wait_for(&mut harness, "view mode segments", |harness| {
        harness.find(Role::RadioButton, "Icon view").is_some()
    });
    assert!(harness.find(Role::ComboBox, &tr0("ui.763")).is_none());
    harness.click(Role::RadioButton, "Tree view");
    wait_for(&mut harness, "view mode written", |harness| {
        harness.app.setting_value("ViewMode").as_deref() == Some("Tree")
    });

    // 排序方向同样是分段控件，点「Descending ↓」应写入 false。
    let descending = tr0("ui.009");
    wait_for(&mut harness, "sort direction segment", |harness| {
        harness.find(Role::RadioButton, &descending).is_some()
    });
    harness.click(Role::RadioButton, &descending);
    wait_for(&mut harness, "sort direction written", |harness| {
        harness.app.setting_value("SortAscending").as_deref() == Some("false")
    });
}

#[test]
fn about_page_shows_data_dir_and_update_flow() {
    use finder_desktop::logic::update::ReleaseInfo;
    use finder_desktop::state::{AppEvent, SettingsAlert, UpdatePhase};

    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-about");
    open_settings(&mut harness);
    open_page(&mut harness, "settings.about");
    // 三个数据库路径合并为「用户数据」一项，右侧是打开路径按钮。
    wait_for(&mut harness, "about data row", |harness| {
        harness
            .find(Role::Button, &tr0("home.action.openPath"))
            .is_some()
    });
    let repo = "https://github.com/LevantLaw/Finder-Rust";
    // 仓库地址显示在标签下方作为说明文字，右侧是带箭头的跳转按钮。
    assert!(harness.find(Role::Label, repo).is_some(), "repo url");
    assert!(
        harness.find(Role::Button, repo).is_some(),
        "repo link button"
    );

    // 注入一次「发现新版本」检查结果。
    harness.app.debug_set_update_op_id(7001);
    harness.app.debug_send_event(AppEvent::UpdateChecked {
        op_id: 7001,
        result: Ok(ReleaseInfo {
            version: "99.0.0".into(),
            url: "https://example.com/release".into(),
            notes: String::new(),
            asset_url: Some("file:///nonexistent.dmg".into()),
        }),
    });
    wait_for(&mut harness, "update available", |harness| {
        harness.app.update_phase() == UpdatePhase::Available
    });
    assert_eq!(harness.app.update_version(), Some("99.0.0"));
    wait_for(&mut harness, "update now button", |harness| {
        harness.find(Role::Button, &tr0("ui.696")).is_some()
    });

    // 下载完成 → 版本号右侧的按钮变为「重启并更新」，点击后才弹确认框。
    harness.app.debug_set_update_op_id(7002);
    harness.app.debug_send_event(AppEvent::UpdateDownloaded {
        op_id: 7002,
        result: Ok("/tmp/Finder-Rust_99.0.0.dmg".into()),
    });
    wait_for(&mut harness, "restart button", |harness| {
        harness.app.update_phase() == UpdatePhase::Downloaded
            && harness
                .find(Role::Button, &tr0("settings.update.restart_confirm"))
                .is_some()
    });
    assert!(harness.app.settings_alert().is_none());
    harness.click(Role::Button, &tr0("settings.update.restart_confirm"));
    wait_for(&mut harness, "restart confirm dialog", |harness| {
        harness.app.settings_alert() == Some(SettingsAlert::RestartToUpdate)
            && harness
                .find(Role::Dialog, &tr0("settings.update.restart_title"))
                .is_some()
    });
    harness.click(Role::Button, &tr0("settings.update.restart_confirm"));
    wait_for(&mut harness, "restart accepted", |harness| {
        harness.app.settings_alert().is_none()
    });
}

#[test]
fn about_page_shows_logo_toggles_and_changelog_and_back() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-about-ui");
    open_settings(&mut harness);
    open_page(&mut harness, "settings.about");
    wait_for(&mut harness, "about logo", |harness| {
        harness.find(Role::Image, "Finder-Rust").is_some()
    });
    // 顶部结论文字：尚未检查更新。
    assert!(
        harness
            .find(Role::Label, &tr0("settings.about.update_idle"))
            .is_some(),
        "idle conclusion"
    );
    // 两个自动更新开关都写入设置。
    let auto_check = tr0("settings.about.auto_check");
    let auto_download = tr0("settings.about.auto_download");
    wait_for(&mut harness, "auto update switches", |harness| {
        harness.find(Role::Switch, &auto_check).is_some()
            && harness.find(Role::Switch, &auto_download).is_some()
    });
    harness.click(Role::Switch, &auto_check);
    wait_for(&mut harness, "auto check written", |harness| {
        harness.app.setting_value("update_auto_check").as_deref() == Some("false")
    });
    harness.click(Role::Switch, &auto_download);
    wait_for(&mut harness, "auto download written", |harness| {
        harness.app.setting_value("update_auto_download").as_deref() == Some("true")
    });
    // 「链接」分组下放仓库、用户数据和更新内容；更新内容默认折叠，点「查看」才展开。
    assert!(
        scroll_to(&mut harness, Role::Label, &tr0("settings.about.links")),
        "links section reachable"
    );
    let notes_title = finder_desktop::i18n::tr("ui.693", &[env!("CARGO_PKG_VERSION").to_string()]);
    assert!(
        harness.find(Role::Label, &notes_title).is_none(),
        "notes start collapsed"
    );
    let view = tr0("settings.about.view");
    assert!(
        scroll_to(&mut harness, Role::Button, &view),
        "view button reachable"
    );
    harness.click(Role::Button, &view);
    wait_for(&mut harness, "release notes expanded", |harness| {
        harness.find(Role::Label, &notes_title).is_some()
    });
    let collapse = tr0("settings.about.collapse");
    assert!(
        scroll_to(&mut harness, Role::Button, &collapse),
        "collapse button reachable"
    );
    harness.click(Role::Button, &collapse);
    wait_for(&mut harness, "release notes collapsed", |harness| {
        harness.find(Role::Label, &notes_title).is_none()
    });
    // 返回按钮回到进入关于页之前的设置页。
    let back = tr0("settings.about.back");
    assert!(harness.find(Role::Button, &back).is_some(), "back button");
    harness.click(Role::Button, &back);
    wait_for(&mut harness, "back to previous page", |harness| {
        harness.app.settings_page() == SettingsPage::General
    });
}

#[test]
fn auto_download_starts_download_when_enabled() {
    use finder_desktop::logic::update::ReleaseInfo;
    use finder_desktop::state::{AppEvent, UpdatePhase};

    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-about-autodl");
    open_settings(&mut harness);
    open_page(&mut harness, "settings.about");
    let auto_download = tr0("settings.about.auto_download");
    wait_for(&mut harness, "auto download switch", |harness| {
        harness.find(Role::Switch, &auto_download).is_some()
    });
    harness.click(Role::Switch, &auto_download);
    wait_for(&mut harness, "auto download written", |harness| {
        harness.app.setting_value("update_auto_download").as_deref() == Some("true")
    });
    // 发现新版本后不等用户点「立即更新」，直接开始下载。
    // 这里给的是不存在的本地文件，下载线程会很快失败，进入 Failed 说明确实发起了下载。
    harness.app.debug_set_update_op_id(7101);
    harness.app.debug_send_event(AppEvent::UpdateChecked {
        op_id: 7101,
        result: Ok(ReleaseInfo {
            version: "99.0.0".into(),
            url: "https://example.com/release".into(),
            notes: String::new(),
            asset_url: Some("file:///nonexistent-auto-download.dmg".into()),
        }),
    });
    wait_for(&mut harness, "auto download attempted", |harness| {
        harness.app.update_phase() == UpdatePhase::Failed
    });
}

#[test]
fn manual_check_downloads_when_auto_download_is_off() {
    use finder_desktop::state::UpdatePhase;

    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6c-about-manual");
    let release = fixture.root.join("latest.json");
    std::fs::write(
        &release,
        r#"{"tag_name":"v99.0.0","html_url":"https://example.com/release","body":"","assets":[{"name":"app.dmg","browser_download_url":"file:///nonexistent-manual.dmg"}]}"#,
    )
    .unwrap();
    let _url = EnvGuard::set(
        "FINDER_RUST_UPDATE_URL",
        format!("file://{}", release.display()),
    );
    open_settings(&mut harness);
    open_page(&mut harness, "settings.about");
    // 默认未开启「更新时自动下载」；点「检查更新」发现新版本后应直接开始下载。
    let check = tr0("settings.update.check");
    wait_for(&mut harness, "check button", |harness| {
        harness.find(Role::Button, &check).is_some()
    });
    harness.click(Role::Button, &check);
    wait_for(&mut harness, "manual check download attempted", |harness| {
        harness.app.update_phase() == UpdatePhase::Failed
    });
}

#[test]
fn notifications_section_writes_duration_and_categories() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-notify");
    open_settings(&mut harness);
    wait_for(&mut harness, "general page loaded", |harness| {
        harness.find(Role::Label, &tr0("settings.system")).is_some()
    });
    let section = tr0("settings.notifications.section");
    assert!(
        scroll_to(&mut harness, Role::Label, &section),
        "notifications section reachable"
    );
    // 时长分段控件写入 toast_duration。
    let duration = tr0("settings.notifications.duration");
    let six = tr0("settings.notifications.duration_6s");
    assert!(
        scroll_to(&mut harness, Role::RadioButton, &six),
        "duration segment reachable"
    );
    harness.click(Role::RadioButton, &six);
    wait_for(&mut harness, "toast duration written", |harness| {
        harness.app.setting_value("toast_duration").as_deref() == Some("6")
    });
    // 类目开关 writes toast_copy_path。
    let copy_path = tr0("settings.notifications.copy_path");
    assert!(
        scroll_to(&mut harness, Role::Switch, &copy_path),
        "copy path switch reachable"
    );
    harness.click(Role::Switch, &copy_path);
    wait_for(&mut harness, "copy path toggle written", |harness| {
        harness.app.setting_value("toast_copy_path").as_deref() == Some("false")
    });
    let _ = duration;
}

#[test]
fn workspace_page_channels_open_tools_and_network() {
    use finder_desktop::state::ToolsTab;
    use finder_desktop::workspace::WorkspacePage;

    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-workspace");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.integrations");
    // 工作台页把 LocalSend 的子项缩进到开关之下，且仍可交互。
    wait_for(&mut harness, "workspace page loaded", |harness| {
        !harness.all(Role::TextInput).is_empty()
    });
    let alias_input = harness.all(Role::TextInput).remove(0).center();
    assert!(alias_input.1 > 120.0, "localsend alias visible");
    let _ = tr0("p2.localsend.aliasPlaceholder");

    // 「工具」小节里的照片智能分析入口：点击后打开工具页并切到照片页签。
    let photo = tr0("p2.tools.photos");
    let photo_button = format!("{} {photo}", tr0("network.open"));
    assert!(
        scroll_to(&mut harness, Role::Button, &photo_button),
        "photo analysis entry reachable"
    );
    harness.click(Role::Button, &photo_button);
    wait_for(&mut harness, "tools photos tab", |harness| {
        !harness.app.settings_is_open()
            && harness.app.workspace_page() == Some(WorkspacePage::Tools)
            && harness.app.tools_state().tab == ToolsTab::Photos
    });
}

#[test]
fn files_page_concurrency_number_input_is_adjustable() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-concurrency");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.files");
    let label = tr0("tasks.concurrency");
    wait_for(&mut harness, "concurrency input", |harness| {
        harness.find(Role::SpinButton, &label).is_some()
    });
    harness.click(Role::SpinButton, &label);
    harness.key(Key::Up);
    wait_for(&mut harness, "concurrency written", |harness| {
        harness.app.setting_value("FileTaskConcurrency").as_deref() == Some("5")
    });
}

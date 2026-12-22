//! S6c 集成测试：设置窗口十页导航、通用开关、外观字号即时生效、侧栏分组、
//! 搜索索引清除确认、打开方式默认应用、快捷键录制保存/冲突/恢复。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::info::AppCandidate;
use finder_desktop::logic::search_model::SearchScope;
use finder_desktop::shortcuts::{build_keymap, Command};
use finder_desktop::state::{OpenWithData, SettingsPage, SettingsPageData};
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
            == Some("true")
    });
}

#[test]
fn appearance_font_size_applies_immediately() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-font");
    open_settings(&mut harness);
    open_page(&mut harness, "settings.appearance");
    let ui_label = tr0("settings.font-ui-size");
    let icon_label = tr0("settings.font-icon-size");
    wait_for(&mut harness, "font size inputs", |harness| {
        harness.find(Role::SpinButton, &ui_label).is_some()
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
}

#[test]
fn sidebar_toggle_and_group_add() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-sidebar");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.sidebar");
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
fn search_toggle_and_clear_index_confirm() {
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

    let clear = tr0("ui.068");
    assert!(
        scroll_to(&mut harness, Role::Button, &clear),
        "clear button not reachable"
    );
    harness.click(Role::Button, &clear);
    let dialog_title = tr0("settings.search_locations");
    wait_for(&mut harness, "clear confirm dialog", |harness| {
        harness.find(Role::Dialog, &dialog_title).is_some()
    });
    harness.click(Role::Button, &tr0("ui.070"));
    wait_for(&mut harness, "index cleared", |harness| {
        harness.app.settings_index_cleared()
    });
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
    let record = "⌘+F";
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
    let global_row = "⌘+K";
    wait_for(&mut harness, "search.global shortcut row", |harness| {
        harness.find(Role::Button, global_row).is_some()
    });

    // 录制成已占用的 cmd+f → 弹冲突框，取消后绑定不变。
    harness.click(Role::Button, global_row);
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
        harness.app.shortcut_binding("search.global").as_deref(),
        Some("cmd+k")
    );

    // 先给对方（search.page，默认 ⌘+F）设一个自定义绑定 ⌘+⇧+K，再让 search.global 抢它。
    let page_row = "⌘+F";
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

    // search.global 录制成对方自定义的 ⌘+⇧+K → 冲突 → 确认替换。
    let replace = tr0("settings.shortcuts.conflict-replace");
    harness.click(Role::Button, global_row);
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
    wait_for(&mut harness, "global took the binding", |harness| {
        harness.app.shortcut_binding("search.global").as_deref() == Some("cmd+shift+k")
    });
    assert_eq!(
        harness.app.shortcut_binding("search.page").as_deref(),
        Some("cmd+f")
    );
    harness.frame();
    // 新 keymap 已生效：关闭设置后 cmd-shift-k 触发全局搜索。
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    harness.frame();
    wait_for(&mut harness, "settings closed", |harness| {
        !harness.app.settings_is_open()
    });
    harness.frame();
    assert!(harness
        .ctx
        .keymap()
        .keys(Command::GlobalSearch)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-shift-k").unwrap()));
    assert!(!harness
        .ctx
        .keymap()
        .keys(Command::Search)
        .any(|shortcut| shortcut == Shortcut::parse("cmd-shift-k").unwrap()));
    harness.shortcut(Shortcut::parse("cmd-shift-k").unwrap());
    harness.frame();
    wait_for(
        &mut harness,
        "global search opened by new binding",
        |harness| harness.app.search_is_open() && harness.app.search_scope() == SearchScope::Global,
    );
}

#[test]
fn shortcut_conflict_replace_default_other_fails_with_error() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6c-conflict-default");
    open_settings(&mut harness);
    open_page(&mut harness, "p2.page.shortcuts");
    let global_row = "⌘+K";
    wait_for(&mut harness, "search.global shortcut row", |harness| {
        harness.find(Role::Button, global_row).is_some()
    });

    // 录制成 cmd+f：对方 search.page 用的就是默认绑定，reset 清不掉默认值，
    // 服务端仍拒绝冲突，界面必须显示错误而不是假装成功。
    harness.click(Role::Button, global_row);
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
        harness.app.settings_last_shortcut_attempt()
            == Some(("search.global".into(), "cmd+f".into()))
    });
    wait_for(&mut harness, "conflict error shown", |harness| {
        harness.app.settings_error().is_some()
    });
    harness.frame();
    assert!(!harness.app.settings_conflict_open());
    assert_eq!(
        harness.app.shortcut_binding("search.global").as_deref(),
        Some("cmd+k")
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
    let record = "⌘+F";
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

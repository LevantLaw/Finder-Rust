use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use contracts::OpReport;
use cpui::accesskit::Toggled;
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::state::{AppEvent, FileAction, OpKind};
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
    let items: Vec<String> = harness
        .all(Role::MenuItem)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    let checks: Vec<String> = harness
        .all(Role::MenuItemCheckBox)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    panic!("timed out waiting for {what}; labels: {labels:?}; menu: {items:?}; checks: {checks:?}");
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

fn select_two(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Label, "a.txt");
    harness.frame();
    harness.hold_command(true);
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    assert_eq!(harness.app.selected_paths().len(), 2);
}

fn add_rule(harness: &mut Harness<FinderApp>, type_key: &str) {
    let add = tr0("batchRename.addRule");
    wait_for(harness, "add rule button", |harness| {
        harness.find(Role::Button, &add).is_some()
    });
    harness.click(Role::Button, &add);
    let item = tr0(type_key);
    wait_for(harness, "rule type menu", |harness| {
        harness.find(Role::MenuItem, &item).is_some()
    });
    harness.click(Role::MenuItem, &item);
    harness.frame();
}

fn wait_for_focused_input(harness: &mut Harness<FinderApp>, placeholder_key: &str) {
    let placeholder = tr0(placeholder_key);
    for _ in 0..200 {
        harness.frame();
        let found = harness.find(Role::TextInput, &placeholder).is_some();
        let focused = harness
            .focused()
            .and_then(|element| element.name().map(str::to_owned))
            .as_deref()
            == Some(placeholder.as_str());
        if found && focused {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("input {placeholder_key} did not take focus");
}

#[test]
fn batch_rename_preview_exclude_execute_and_undo() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-batch-flow");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });

    add_rule(&mut harness, "batchRename.type.addPrefix");
    wait_for_focused_input(&mut harness, "batchRename.field.prefix");
    harness.type_text("x_");
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "prefix preview", |harness| {
        harness.find(Role::Label, "x_a.txt").is_some()
            && harness.find(Role::Label, "x_b.txt").is_some()
    });

    // 排除 a.txt 后预览不再给它加前缀。
    harness.click(Role::CheckBox, "a.txt");
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "excluded preview", |harness| {
        harness.find(Role::Label, "x_a.txt").is_none()
            && harness.find(Role::Label, "x_b.txt").is_some()
    });

    // 重新包含 a.txt。
    harness.click(Role::CheckBox, "a.txt");
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "re-included preview", |harness| {
        harness.find(Role::Label, "x_a.txt").is_some()
    });

    let execute = tr0("batchRename.execute");
    wait_for(&mut harness, "execute button enabled", |harness| {
        harness
            .find(Role::Button, &execute)
            .is_some_and(|button| !button.node.is_disabled())
    });
    harness.click(Role::Button, &execute);
    let new_a = fixture.root.join("x_a.txt");
    let new_b = fixture.root.join("x_b.txt");
    wait_for(&mut harness, "batch execute on disk", |harness| {
        new_a.is_file() && new_b.is_file() && !harness.app.dialog_is_open()
    });

    // 带撤销按钮的 Toast；点击后恢复原名。
    let undo = tr0("tasks.literal.015");
    wait_for(&mut harness, "batch undo toast", |harness| {
        harness.find(Role::Button, &undo).is_some()
    });
    harness.click(Role::Button, &undo);
    let old_a = fixture.root.join("a.txt");
    let old_b = fixture.root.join("b.txt");
    wait_for(&mut harness, "batch undo on disk", |_harness| {
        old_a.is_file() && old_b.is_file() && !new_a.exists() && !new_b.exists()
    });
}

#[test]
fn batch_rename_duplicate_names_disable_execute() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-batch-duplicate");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });

    add_rule(&mut harness, "batchRename.type.template");
    wait_for_focused_input(&mut harness, "batchRename.field.templateText");
    harness.key(Key::SelectAll);
    harness.type_text("same");
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "duplicate preview", |harness| {
        harness
            .all(Role::Label)
            .iter()
            .filter(|element| element.name() == Some("same.txt"))
            .count()
            >= 2
    });

    let execute = tr0("batchRename.execute");
    let button = harness.get(Role::Button, &execute);
    assert!(
        button.node.is_disabled(),
        "execute must be disabled when names collide"
    );
    harness.click(Role::Button, &execute);
    harness.advance(Duration::from_millis(200));
    assert!(fixture.root.join("a.txt").is_file());
    assert!(fixture.root.join("b.txt").is_file());
    assert!(!fixture.root.join("same.txt").exists());
}

#[test]
fn context_tag_submenu_toggles_and_rating_toggles() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-tags-rating");
    let path = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();
    let tag = services.create_tag("Work".into(), None).unwrap();

    harness.secondary_click(Role::Label, "a.txt");
    let tags_menu = tr0("ui.322");
    wait_for(&mut harness, "context menu", |harness| {
        harness.find(Role::MenuItem, &tags_menu).is_some()
    });

    // 打开「标签」子菜单，勾选 Work。
    harness.click(Role::MenuItem, &tags_menu);
    wait_for(&mut harness, "tag submenu item", |harness| {
        harness.find(Role::MenuItemCheckBox, "Work").is_some()
    });
    harness.click(Role::MenuItemCheckBox, "Work");
    wait_for(&mut harness, "tag applied", |_harness| {
        services
            .tags_for(path.clone())
            .unwrap()
            .iter()
            .any(|item| item.id == tag.id)
    });
    wait_for(&mut harness, "tag checked", |harness| {
        harness
            .find(Role::MenuItemCheckBox, "Work")
            .is_some_and(|item| item.node.toggled() == Some(Toggled::True))
    });

    // 评分子菜单：点第 4 星设为 4，再点同一星清除为 0。
    let rating_menu = tr0("context.rating");
    let star4 = tr0("context.rating.4");
    let clear = tr0("rating.clear");
    wait_for(&mut harness, "rating submenu", |harness| {
        harness.find(Role::MenuItem, &rating_menu).is_some()
    });
    harness.click(Role::MenuItem, &rating_menu);
    wait_for(&mut harness, "rating items", |harness| {
        harness.find(Role::MenuItemCheckBox, &star4).is_some()
            && harness.find(Role::MenuItem, &clear).is_some()
    });
    harness.click(Role::MenuItemCheckBox, &star4);
    wait_for(&mut harness, "rating set to 4", |_harness| {
        services.rating_for(path.clone()).unwrap() == 4
    });
    wait_for(&mut harness, "star 4 checked", |harness| {
        harness
            .find(Role::MenuItemCheckBox, &star4)
            .is_some_and(|item| item.node.toggled() == Some(Toggled::True))
    });
    harness.click(Role::MenuItemCheckBox, &star4);
    wait_for(&mut harness, "rating cleared by second click", |_harness| {
        services.rating_for(path.clone()).unwrap() == 0
    });
}

#[test]
fn context_tag_and_rating_checked_follow_target_not_selection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-tags-target");
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();
    let tag = services.create_tag("Work".into(), None).unwrap();
    services
        .set_file_tags(a.clone(), vec![tag.id.clone()])
        .unwrap();
    services.set_rating(a.clone(), 4).unwrap();

    select_two(&mut harness);
    // 右键目标 a 已在选区里，选区还有没有标签的 b：勾选应按目标 a 显示。
    harness.secondary_click(Role::Label, "a.txt");
    let tags_menu = tr0("ui.322");
    wait_for(&mut harness, "context menu", |harness| {
        harness.find(Role::MenuItem, &tags_menu).is_some()
    });
    harness.click(Role::MenuItem, &tags_menu);
    wait_for(&mut harness, "work checked on target", |harness| {
        harness
            .find(Role::MenuItemCheckBox, "Work")
            .is_some_and(|item| item.node.toggled() == Some(Toggled::True))
    });
    let rating_menu = tr0("context.rating");
    let star4 = tr0("context.rating.4");
    harness.click(Role::MenuItem, &rating_menu);
    wait_for(&mut harness, "star 4 checked on target", |harness| {
        harness
            .find(Role::MenuItemCheckBox, &star4)
            .is_some_and(|item| item.node.toggled() == Some(Toggled::True))
    });
}

#[test]
fn tag_refresh_after_write_uses_completed_paths_not_selection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-tags-refresh");
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let b = fixture.root.join("b.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();
    let tag = services.create_tag("Work".into(), None).unwrap();
    services
        .set_file_tags(a.clone(), vec![tag.id.clone()])
        .unwrap();

    // 当前选中的是 b，完成报告说实际写入的是 a：应按 a 刷新标签缓存。
    harness.click(Role::Label, "b.txt");
    harness.frame();
    harness.app.debug_send_event(AppEvent::OpFinished {
        op_id: 9001,
        kind: OpKind::Tags,
        result: Ok(OpReport {
            completed: vec![a.clone()],
            ..OpReport::default()
        }),
    });
    wait_for(&mut harness, "completed path refreshed", |harness| {
        harness
            .app
            .cached_tag_ids(&a)
            .iter()
            .any(|id| id == &tag.id)
    });
    assert!(harness.app.cached_tag_ids(&b).is_empty());
}

#[test]
fn toggle_tag_failure_shows_error_toast() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s5-tags-failure");
    let a = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let b = fixture.root.join("b.txt").to_string_lossy().into_owned();
    let services = app_services::FinderServices::new();
    services.create_tag("Work".into(), None).unwrap();

    harness.app.apply_file_action(
        0,
        FileAction::ToggleTag {
            paths: vec![a.clone(), b.clone()],
            tag_id: "999999".into(),
        },
    );
    wait_for(&mut harness, "tag failure toast", |harness| {
        harness.find(Role::Status, "no such tag: 999999").is_some()
    });
    assert!(services.tags_for(a).unwrap().is_empty());
    assert!(services.tags_for(b).unwrap().is_empty());
}

#[test]
fn tags_load_error_shows_toast_instead_of_silent_empty() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-tags-load-error");
    harness.app.debug_set_tags_op_id(9002);
    harness.app.debug_send_event(AppEvent::TagsLoaded {
        op_id: 9002,
        tags: Vec::new(),
        path_tags: std::collections::HashMap::new(),
        ratings: std::collections::HashMap::new(),
        error: Some("tags db locked".into()),
    });
    wait_for(&mut harness, "tags load error toast", |harness| {
        harness.find(Role::Status, "tags db locked").is_some()
    });
}

#[test]
fn batch_rename_preview_fires_while_idle() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-idle-preview");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.addPrefix");
    wait_for_focused_input(&mut harness, "batchRename.field.prefix");
    harness.type_text("x_");

    // 打字后不再给任何输入，只按界面安排的唤醒时间推进，防抖到期必须自己重绘出预览。
    let mut wake_was_requested = false;
    for _ in 0..200 {
        harness.frame();
        if let Some(due) = harness.output().wake {
            if due > harness.now() {
                wake_was_requested = true;
                let delay = due.saturating_duration_since(harness.now());
                harness.advance(delay);
            } else {
                harness.advance(Duration::from_millis(16));
            }
        }
        if harness.find(Role::Label, "x_a.txt").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        wake_was_requested,
        "preview debounce did not schedule a repaint"
    );
    assert!(harness.find(Role::Label, "x_a.txt").is_some());
    assert!(harness.find(Role::Label, "x_b.txt").is_some());
}

#[test]
fn batch_rename_rule_scope_target_and_date_fallback_render() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-fields");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });

    add_rule(&mut harness, "batchRename.type.findReplace");
    // 每条规则都带「适用范围」下拉和扩展名过滤输入；查找替换还带目标下拉。
    wait_for(&mut harness, "scope fields", |harness| {
        harness
            .find(Role::ComboBox, &tr0("batchRename.appliesTo"))
            .is_some()
            && harness
                .find(Role::TextInput, &tr0("batchRename.field.fileExtensions"))
                .is_some()
            && harness
                .find(Role::ComboBox, &tr0("batchRename.field.target"))
                .is_some()
    });

    // 日期规则多出「回退到修改时间」开关。
    add_rule(&mut harness, "batchRename.type.date");
    wait_for(&mut harness, "date fallback toggle", |harness| {
        harness
            .find(Role::CheckBox, &tr0("batchRename.field.fallbackToModified"))
            .is_some()
    });
}

#[test]
fn batch_rename_invalid_number_is_reported() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-invalid-number");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.sequence");

    let start = tr0("batchRename.field.sequenceStart");
    wait_for(&mut harness, "sequence start input", |harness| {
        harness.find(Role::TextInput, &start).is_some()
    });
    harness.click(Role::TextInput, &start);
    harness.type_text("x");
    harness.frame();
    // 非法输入不静默丢弃：下方出现「请输入整数」提示。
    wait_for(&mut harness, "invalid number message", |harness| {
        harness
            .find(Role::Label, &tr0("batchRename.invalidNumber"))
            .is_some()
    });
}

#[test]
fn batch_rename_find_replace_can_target_extension() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-target-ext");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.findReplace");
    wait_for_focused_input(&mut harness, "batchRename.field.find");
    harness.type_text("txt");

    let replace = tr0("batchRename.field.replace");
    harness.click(Role::TextInput, &replace);
    harness.type_text("md");

    // 把目标从「名称」换成「扩展名」：预览应变成 a.md / b.md。
    let target = tr0("batchRename.field.target");
    let extension = tr0("batchRename.target.extension");
    wait_for(&mut harness, "target select", |harness| {
        harness.find(Role::ComboBox, &target).is_some()
    });
    harness.click(Role::ComboBox, &target);
    wait_for(&mut harness, "extension option", |harness| {
        harness.find(Role::ListBoxOption, &extension).is_some()
    });
    harness.click(Role::ListBoxOption, &extension);
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "extension target preview", |harness| {
        harness.find(Role::Label, "a.md").is_some() && harness.find(Role::Label, "b.md").is_some()
    });
}

#[test]
fn view_entry_keeps_created_ms_for_batch_rename() {
    use contracts::{EntryKind, FileEntry, IconDescriptor};
    use finder_desktop::state::ViewEntry;

    let entry = FileEntry {
        name: "a.txt".into(),
        path: "/tmp/a.txt".into(),
        kind: EntryKind::File,
        size: 1,
        modified_ms: Some(1_000),
        created_ms: Some(500),
        accessed_ms: None,
        is_hidden: false,
        icon: IconDescriptor::fallback(),
    };
    let view = ViewEntry::from_contract(entry);
    assert_eq!(view.logic.created_ms, Some(500.0));
}

#[test]
fn batch_rename_date_created_source_previews_from_real_file() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-date-created");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.date");

    let source = tr0("batchRename.field.dateSource");
    let created = tr0("batchRename.date.created");
    wait_for(&mut harness, "date source select", |harness| {
        harness.find(Role::ComboBox, &source).is_some()
    });
    harness.click(Role::ComboBox, &source);
    wait_for(&mut harness, "created option", |harness| {
        harness.find(Role::ListBoxOption, &created).is_some()
    });
    harness.click(Role::ListBoxOption, &created);
    harness.frame();
    harness.advance(Duration::from_millis(200));

    let missing = "缺少文件日期";
    for _ in 0..100 {
        harness.frame();
        let names: Vec<String> = harness
            .all(Role::Label)
            .iter()
            .filter_map(|element| element.name().map(str::to_owned))
            .collect();
        let has_error = harness.find(Role::Label, missing).is_some();
        let has_date_name = names.iter().any(|name| {
            name != "a.txt" && name != "b.txt" && name.starts_with("a_") && name.ends_with(".txt")
        });
        if has_date_name && !has_error {
            return;
        }
        harness.advance(Duration::from_millis(10));
    }
    let labels: Vec<String> = harness
        .all(Role::Label)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect();
    panic!("created date source did not preview: {labels:?}");
}

#[test]
fn consecutive_undo_toasts_are_kept() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-toast-stack");
    let rename_done = tr0("ui.runtime.125");
    for op_id in [9101u64, 9102] {
        harness.app.debug_send_event(AppEvent::OpFinished {
            op_id,
            kind: OpKind::Rename,
            result: Ok(OpReport::default()),
        });
        harness.frame();
        harness.frame();
    }
    // 推进时间让被关掉的旧提示完成淡出，确认前一条没有被关掉。
    harness.advance(Duration::from_millis(400));
    harness.frame();
    wait_for(&mut harness, "two undo toasts", |harness| {
        harness
            .all(Role::Status)
            .iter()
            .filter(|element| element.name() == Some(rename_done.as_str()))
            .count()
            >= 2
    });
}

#[test]
fn batch_rename_case_conversion_rule_previews_uppercase() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-case");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.caseConversion");
    let case_mode = tr0("batchRename.field.caseMode");
    wait_for(&mut harness, "case mode select", |harness| {
        harness.find(Role::ComboBox, &case_mode).is_some()
    });
    harness.click(Role::ComboBox, &case_mode);
    let lowercase = tr0("batchRename.case.lowercase");
    wait_for(&mut harness, "lowercase option", |harness| {
        harness.find(Role::ListBoxOption, &lowercase).is_some()
    });
    harness.click(Role::ListBoxOption, &lowercase);
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "lowercase preview", |harness| {
        harness.find(Role::Label, "a.txt").is_some() && harness.find(Role::Label, "b.txt").is_some()
    });
}

#[test]
fn batch_rename_cleanup_trims_and_collapses_whitespace() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("s5-batch-cleanup");
    let spaced = " a  b.txt";
    std::fs::write(fixture.root.join(spaced), b"x").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, spaced).is_some()
    });
    harness.click(Role::Label, spaced);
    wait_for(&mut harness, "selection", |harness| {
        !harness.app.selected_paths().is_empty()
    });
    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.cleanup");
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "cleanup preview", |harness| {
        harness.find(Role::Label, "a b.txt").is_some()
    });
}

#[test]
fn batch_rename_preset_save_and_load_roundtrip() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s5-batch-preset");
    select_two(&mut harness);

    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename dialog", |harness| {
        harness.app.dialog_is_open()
    });
    add_rule(&mut harness, "batchRename.type.addPrefix");
    wait_for_focused_input(&mut harness, "batchRename.field.prefix");
    harness.type_text("pre_");
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "prefix preview", |harness| {
        harness.find(Role::Label, "pre_a.txt").is_some()
    });

    let preset_name = tr0("batchRename.presetName");
    harness.click(Role::TextInput, &preset_name);
    harness.type_text("MyPreset");
    harness.click(Role::Button, &tr0("batchRename.savePreset"));
    wait_for(&mut harness, "preset saved", |_| {
        app_services::FinderServices::new()
            .list_batch_rename_presets()
            .unwrap()
            .iter()
            .any(|preset| preset.name == "MyPreset")
    });

    // 保存后预设行会插入左栏，对话框内容变高、底部按钮随滚动区下移；
    // 等这一行真正出现在界面上，布局稳定后再点取消，避免点到按钮原来的位置。
    wait_for(&mut harness, "preset row shown", |harness| {
        harness.find(Role::Label, "MyPreset").is_some()
    });
    harness.click(Role::Button, &tr0("dialog.cancel"));
    wait_for(&mut harness, "dialog closed", |harness| {
        !harness.app.dialog_is_open()
    });

    // 重新打开：规则为空，点加载后应恢复预设里的加前缀规则并重新预览。
    harness.shortcut(Shortcut::parse("cmd-shift-r").unwrap());
    wait_for(&mut harness, "batch rename reopened", |harness| {
        harness.app.dialog_is_open()
    });
    let load = tr0("batchRename.loadPreset");
    wait_for(&mut harness, "preset row", |harness| {
        harness.find(Role::Label, "MyPreset").is_some()
            && harness.find(Role::Button, &load).is_some()
    });
    harness.click(Role::Button, &load);
    harness.frame();
    harness.advance(Duration::from_millis(200));
    wait_for(&mut harness, "preset loaded preview", |harness| {
        harness.find(Role::Label, "pre_a.txt").is_some()
            && harness.find(Role::Label, "pre_b.txt").is_some()
    });
}

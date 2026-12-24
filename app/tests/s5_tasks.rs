use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use contracts::TaskStatus;
use cpui::Shortcut;
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::state::{AppEvent, FileAction};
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
    panic!("timed out waiting for {what}");
}

/// 每次推进 250ms 界面时钟再画一帧，驱动 200ms 任务轮询。
fn wait_for_poll<F>(harness: &mut Harness<FinderApp>, what: &str, check: F)
where
    F: Fn(&Harness<FinderApp>) -> bool,
{
    for _ in 0..350 {
        harness.advance(Duration::from_millis(250));
        if check(harness) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let statuses: Vec<String> = harness
        .app
        .task_snapshots()
        .iter()
        .map(|task| format!("{:?}", task.status))
        .collect();
    panic!("timed out waiting for {what}; task statuses: {statuses:?}");
}

fn has_status(harness: &Harness<FinderApp>, status: TaskStatus) -> bool {
    harness
        .app
        .task_snapshots()
        .iter()
        .any(|task| task.status == status)
}

fn setup_with_files(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("a.txt"), b"a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();
    std::fs::create_dir_all(fixture.root.join("dest")).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "b.txt").is_some()
            && harness.find(Role::Label, "dest").is_some()
    });
    (fixture, harness)
}

fn enter_dest(harness: &mut Harness<FinderApp>, root: &std::path::Path) {
    let dest = root.join("dest");
    harness.double_click(Role::Label, "dest");
    wait_for(harness, "enter dest", |harness| {
        harness.app.current_path() == dest.to_string_lossy()
    });
}

fn select(harness: &mut Harness<FinderApp>, name: &str, root: &std::path::Path) {
    let path = root.join(name).to_string_lossy().into_owned();
    harness.click(Role::Label, name);
    wait_for(harness, "selection", |harness| {
        harness
            .app
            .selected_paths()
            .iter()
            .any(|item| item == &path)
    });
}

fn open_task_panel(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Button, &tr0("tasks.literal.000"));
    wait_for(harness, "task panel open", |harness| {
        harness.app.task_panel_is_open()
            && harness
                .find(Role::Label, &tr0("tasks.literal.000"))
                .is_some()
    });
}

fn make_big_dir(root: &std::path::Path, name: &str, files: usize) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for index in 0..files {
        std::fs::write(dir.join(format!("f{index:05}.txt")), b"x").unwrap();
    }
}

#[test]
fn task_button_toggles_panel() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup_with_files("s5-tasks-panel");
    open_task_panel(&mut harness);
    harness.click(Role::Button, &tr0("tasks.literal.000"));
    wait_for(&mut harness, "task panel closed", |harness| {
        !harness.app.task_panel_is_open()
    });
}

#[test]
fn copy_task_completes_and_toast_undo_removes_copy() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-copy");
    let target = fixture.root.join("dest").join("a.txt");

    select(&mut harness, "a.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);

    wait_for_poll(&mut harness, "copy task completed", |harness| {
        target.is_file() && has_status(harness, TaskStatus::Completed)
    });

    wait_for(&mut harness, "toast undo button", |harness| {
        harness
            .find(Role::Button, &tr0("tasks.literal.015"))
            .is_some()
    });
    harness.click(Role::Button, &tr0("tasks.literal.015"));
    wait_for_poll(&mut harness, "copy undone", |harness| {
        !target.exists() && has_status(harness, TaskStatus::Undone)
    });
}

#[test]
fn move_task_undo_with_cmd_z_restores_file() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-move-undo");
    let source = fixture.root.join("b.txt");
    let moved = fixture.root.join("dest").join("b.txt");

    select(&mut harness, "b.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Cut);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);

    wait_for_poll(&mut harness, "move task completed", |harness| {
        moved.is_file() && !source.exists() && has_status(harness, TaskStatus::Completed)
    });

    harness.shortcut(Shortcut::parse("cmd-z").unwrap());
    wait_for_poll(&mut harness, "move undone with cmd-z", |_harness| {
        source.is_file() && !moved.exists()
    });

    // 撤销之后按 Command+Shift+Z 重做，文件应再次移回目标目录。
    harness.shortcut(Shortcut::parse("cmd-shift-z").unwrap());
    wait_for_poll(&mut harness, "move redone with cmd-shift-z", |_harness| {
        moved.is_file() && !source.exists()
    });
}

#[test]
fn pause_resume_and_complete_task() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-pause");
    make_big_dir(&fixture.root, "big", 2500);
    // 让文件列表重新读取到新目录。
    harness.app.apply_file_action(0, FileAction::Cut);
    harness.shortcut(Shortcut::parse("cmd-r").unwrap());
    wait_for(&mut harness, "big dir listed", |harness| {
        harness.find(Role::Label, "big").is_some()
    });

    select(&mut harness, "big", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    open_task_panel(&mut harness);
    harness.app.apply_file_action(0, FileAction::Paste);

    wait_for_poll(&mut harness, "task running", |harness| {
        has_status(harness, TaskStatus::Running)
    });
    harness.click(Role::Button, &tr0("operation.pause"));
    wait_for_poll(&mut harness, "task paused", |harness| {
        has_status(harness, TaskStatus::Paused)
    });

    harness.click(Role::Button, &tr0("operation.resume"));
    wait_for_poll(&mut harness, "task completed", |harness| {
        has_status(harness, TaskStatus::Completed)
            && fixture
                .root
                .join("dest")
                .join("big")
                .join("f00000.txt")
                .is_file()
    });
}

#[test]
fn cancel_task_stops_copy() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-cancel");
    make_big_dir(&fixture.root, "big", 2500);
    harness.shortcut(Shortcut::parse("cmd-r").unwrap());
    wait_for(&mut harness, "big dir listed", |harness| {
        harness.find(Role::Label, "big").is_some()
    });

    select(&mut harness, "big", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    open_task_panel(&mut harness);
    harness.app.apply_file_action(0, FileAction::Paste);

    wait_for_poll(&mut harness, "task running", |harness| {
        has_status(harness, TaskStatus::Running)
    });
    harness.click(Role::Button, &tr0("operation.stop"));
    wait_for_poll(&mut harness, "task cancelled", |harness| {
        has_status(harness, TaskStatus::Cancelled)
    });
}

#[test]
fn failed_task_can_be_retried() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-retry");
    let source = fixture.root.join("a.txt");

    select(&mut harness, "a.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    std::fs::remove_file(&source).unwrap();
    enter_dest(&mut harness, &fixture.root);
    open_task_panel(&mut harness);
    harness.app.apply_file_action(0, FileAction::Paste);

    wait_for_poll(&mut harness, "task failed", |harness| {
        has_status(harness, TaskStatus::Failed)
    });
    std::fs::write(&source, b"a").unwrap();

    harness.click(Role::Button, &tr0("operation.retry"));
    wait_for_poll(&mut harness, "task queued after retry", |harness| {
        has_status(harness, TaskStatus::Queued)
    });
    wait_for(&mut harness, "stop button shown", |harness| {
        harness.find(Role::Button, &tr0("operation.stop")).is_some()
    });
}

#[test]
fn conflict_dialog_choices_apply_per_item_and_apply_to_remaining() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-conflict-per-item");
    let dest = fixture.root.join("dest");
    std::fs::write(fixture.root.join("a.txt"), b"new-a").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"new-b").unwrap();
    std::fs::write(dest.join("a.txt"), b"old-a").unwrap();
    std::fs::write(dest.join("b.txt"), b"old-b").unwrap();
    std::fs::write(dest.join("c.txt"), b"old-c").unwrap();

    select(&mut harness, "a.txt", &fixture.root);
    harness.hold_command(true);
    harness.click(Role::Label, "b.txt");
    harness.hold_command(false);
    harness.frame();
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);

    let a_source = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let b_source = fixture.root.join("b.txt").to_string_lossy().into_owned();
    wait_for(&mut harness, "conflict dialog", |harness| {
        harness.find(Role::ComboBox, &a_source).is_some()
            && harness.find(Role::ComboBox, &b_source).is_some()
    });
    let apply_label = tr0("dialog.conflict.applyRemaining");
    let replace_label = tr0("conflict.Replace");
    // 先勾「应用到剩余项」，再把第一项改成替换：后续项跟随替换。
    harness.click(Role::CheckBox, &apply_label);
    harness.click(Role::ComboBox, &a_source);
    wait_for(&mut harness, "replace option", |harness| {
        harness.find(Role::ListBoxOption, &replace_label).is_some()
    });
    harness.click(Role::ListBoxOption, &replace_label);
    // 再把第二项单独改成跳过：第一项保持替换，后面的项跟随跳过。
    harness.click(Role::ComboBox, &b_source);
    wait_for(&mut harness, "skip option", |harness| {
        harness
            .find(Role::ListBoxOption, &tr0("conflict.Skip"))
            .is_some()
    });
    harness.click(Role::ListBoxOption, &tr0("conflict.Skip"));
    harness.click(Role::Button, &tr0("ui.026"));

    wait_for_poll(&mut harness, "conflict paste completed", |harness| {
        has_status(harness, TaskStatus::Completed)
            && std::fs::read(dest.join("a.txt")).ok().as_deref() == Some(b"new-a")
    });
    assert_eq!(std::fs::read(dest.join("a.txt")).unwrap(), b"new-a");
    assert_eq!(std::fs::read(dest.join("b.txt")).unwrap(), b"old-b");
    assert_eq!(std::fs::read(dest.join("c.txt")).unwrap(), b"old-c");
    assert!(!dest.join("b 2.txt").exists());
}

#[test]
fn conflict_check_arriving_during_dialog_is_queued_and_keeps_origin_mode() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-conflict-queued");
    let dest = fixture.root.join("dest");
    std::fs::write(dest.join("a.txt"), b"old-a").unwrap();
    std::fs::write(dest.join("b.txt"), b"old-b").unwrap();

    select(&mut harness, "a.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Cut);
    enter_dest(&mut harness, &fixture.root);
    let dest_dir = dest.to_string_lossy().into_owned();
    let a_source = fixture.root.join("a.txt").to_string_lossy().into_owned();
    let b_source = fixture.root.join("b.txt").to_string_lossy().into_owned();
    // 对话框打开时到达的检查结果不应被丢弃；mode 取事件携带的 Cut。
    harness
        .app
        .debug_send_event(finder_desktop::state::AppEvent::ConflictChecked {
            op_id: 9001,
            sources: vec![a_source.clone()],
            dest_dir: dest_dir.clone(),
            conflicts: vec![a_source.clone()],
            mode: finder_desktop::state::ClipMode::Cut,
        });
    harness
        .app
        .debug_send_event(finder_desktop::state::AppEvent::ConflictChecked {
            op_id: 9002,
            sources: vec![b_source.clone()],
            dest_dir: dest_dir.clone(),
            conflicts: vec![b_source.clone()],
            mode: finder_desktop::state::ClipMode::Cut,
        });
    wait_for(&mut harness, "first conflict dialog", |harness| {
        harness.find(Role::ComboBox, &a_source).is_some()
    });
    harness.click(Role::ComboBox, &a_source);
    wait_for(&mut harness, "replace option", |harness| {
        harness
            .find(Role::ListBoxOption, &tr0("conflict.Replace"))
            .is_some()
    });
    harness.click(Role::ListBoxOption, &tr0("conflict.Replace"));
    harness.click(Role::Button, &tr0("ui.026"));

    wait_for(
        &mut harness,
        "second conflict dialog after first closes",
        |harness| harness.find(Role::ComboBox, &b_source).is_some(),
    );
    harness.click(Role::Button, &tr0("dialog.cancel"));
    wait_for_poll(&mut harness, "first move completed as move", |harness| {
        has_status(harness, TaskStatus::Completed)
            && !fixture.root.join("a.txt").exists()
            && std::fs::read(dest.join("a.txt")).ok().as_deref() == Some(b"a")
    });
    assert!(fixture.root.join("b.txt").is_file());
}

#[test]
fn task_polling_advances_without_input_until_done() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-idle-poll");
    let dest = fixture.root.join("dest");
    make_big_dir(&fixture.root, "big", 40);
    harness.shortcut(Shortcut::parse("cmd-r").unwrap());
    wait_for(&mut harness, "big dir listed", |harness| {
        harness.find(Role::Label, "big").is_some()
    });

    select(&mut harness, "big", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);

    // 粘贴后完全不给界面新的输入，只按界面自己安排的唤醒时间推进。
    let mut wake_was_requested = false;
    for _ in 0..400 {
        harness.frame();
        if let Some(due) = harness.output().wake {
            if due > harness.now() {
                wake_was_requested = true;
                let delay = due.saturating_duration_since(harness.now());
                harness.advance(delay);
            } else {
                harness.advance(Duration::from_millis(16));
            }
        } else if wake_was_requested && has_status(&harness, TaskStatus::Completed) {
            break;
        }
        if has_status(&harness, TaskStatus::Completed) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        has_status(&harness, TaskStatus::Completed),
        "task never finished without input; wake requested: {wake_was_requested}"
    );
    assert!(wake_was_requested, "polling did not schedule a repaint");
    assert!(dest.join("big").join("f00000.txt").is_file());
}

#[test]
fn stale_task_poll_result_is_discarded() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-tasks-stale-poll");
    let target = fixture.root.join("dest").join("a.txt");

    select(&mut harness, "a.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);
    wait_for_poll(&mut harness, "copy task completed", |harness| {
        target.is_file() && has_status(harness, TaskStatus::Completed)
    });

    let before = harness.app.task_snapshots().len();
    // 迟到的旧轮询结果（op_id 已过期）不能覆盖当前任务快照。
    harness.app.debug_send_event(AppEvent::TasksPolled {
        op_id: 0,
        snapshots: Vec::new(),
    });
    harness.frame();
    harness.frame();
    assert_eq!(harness.app.task_snapshots().len(), before);
    assert!(has_status(&harness, TaskStatus::Completed));
}

fn status_names(harness: &Harness<FinderApp>) -> Vec<String> {
    harness
        .all(Role::Status)
        .iter()
        .filter_map(|element| element.name().map(str::to_owned))
        .collect()
}

#[test]
fn move_undo_toast_uses_configured_duration() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-toast-move-duration");
    let moved = fixture.root.join("dest").join("b.txt");
    // 把可撤销提示的显示时长设成 6 秒。
    harness.app.debug_set_setting("toast_duration", "6");
    harness.frame();

    select(&mut harness, "b.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Cut);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);
    wait_for_poll(&mut harness, "move completed", |harness| {
        moved.is_file() && has_status(harness, TaskStatus::Completed)
    });
    let undo = tr0("tasks.literal.015");
    wait_for(&mut harness, "move undo toast", |harness| {
        harness.find(Role::Button, &undo).is_some()
    });
    // 移动（剪切粘贴）可以撤销，按设置里的时长显示，不常驻。
    harness.advance(Duration::from_secs(2));
    harness.frame();
    assert!(
        harness.find(Role::Button, &undo).is_some(),
        "undo toast should still be visible before its duration: {:?}",
        status_names(&harness)
    );
    harness.advance(Duration::from_secs(6));
    harness.frame();
    assert!(
        harness.find(Role::Button, &undo).is_none(),
        "undo toast should close after its duration: {:?}",
        status_names(&harness)
    );
}

#[test]
fn normal_copy_undo_toast_expires_after_configured_duration() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-toast-expire");
    let target = fixture.root.join("dest").join("a.txt");

    select(&mut harness, "a.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);
    wait_for_poll(&mut harness, "copy completed", |harness| {
        target.is_file() && has_status(harness, TaskStatus::Completed)
    });
    let undo = tr0("tasks.literal.015");
    wait_for(&mut harness, "copy undo toast", |harness| {
        harness.find(Role::Button, &undo).is_some()
    });
    // 普通可撤销提示按默认的 4 秒自动关闭。
    harness.advance(Duration::from_secs(10));
    harness.frame();
    assert!(
        harness.find(Role::Button, &undo).is_none(),
        "normal undo toast should close: {:?}",
        status_names(&harness)
    );
}

#[test]
fn disabling_file_op_category_suppresses_toast() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup_with_files("s5-toast-off");
    let target = fixture.root.join("dest").join("a.txt");
    harness.app.debug_set_setting("toast_file_ops", "false");
    // 设置版本变化后下一帧刷新 toast_settings。
    harness.frame();

    select(&mut harness, "a.txt", &fixture.root);
    harness.app.apply_file_action(0, FileAction::Copy);
    enter_dest(&mut harness, &fixture.root);
    harness.app.apply_file_action(0, FileAction::Paste);
    wait_for_poll(&mut harness, "copy completed", |harness| {
        target.is_file() && has_status(harness, TaskStatus::Completed)
    });
    harness.advance(Duration::from_millis(300));
    harness.frame();
    assert!(
        !status_names(&harness)
            .iter()
            .any(|name| name.starts_with("Copied")),
        "file-op toast should be suppressed: {:?}",
        status_names(&harness)
    );
}

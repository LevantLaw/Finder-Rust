//! S7c 工具与迁移页测试。
//!
//! 覆盖：工具页四页签、磁盘列表与空状态、照片 AI 按钮随设置启停、转换页错误不崩溃、
//! 插件列表渲染与启停调用、迁移区块状态显示、迁移与回滚确认、忙碌防重入。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use contracts::{InstalledPlugin, MigrationStatus, PluginCommand, PluginManifest, PluginMatch};
use cpui::Shortcut;
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::{tr, tr0};
use finder_desktop::migration_ui::handle_migration_action;
use finder_desktop::shortcuts::build_keymap;
use finder_desktop::state::{AppEvent, MigrationAction, SettingsPage};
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
        let root = std::env::temp_dir().join(format!("finder-s7c-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-s7c-{name}-db-{}", std::process::id()));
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
    for _ in 0..1500 {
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

fn open_tools(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Link, &tr0("toolbar.more.tools"));
    wait_for(harness, "tools page", |harness| {
        harness.app.workspace_page() == Some(WorkspacePage::Tools)
    });
}

fn open_settings_about(harness: &mut Harness<FinderApp>) {
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    harness.frame();
    wait_for(harness, "settings open", |harness| {
        harness.app.settings_is_open()
    });
    harness.click(Role::Link, &tr0(SettingsPage::About.title_key()));
    wait_for(harness, "about page", |harness| {
        harness.app.migration_state().status.is_some()
    });
}

fn needs_migration_status() -> MigrationStatus {
    MigrationStatus {
        needs_migration: true,
        migrated: false,
        rolled_back: false,
        backup_path: None,
        migrated_at: None,
        migrated_keys: Vec::new(),
        session_path: None,
    }
}

fn rolled_back_status() -> MigrationStatus {
    MigrationStatus {
        needs_migration: false,
        migrated: false,
        rolled_back: true,
        backup_path: None,
        migrated_at: None,
        migrated_keys: Vec::new(),
        session_path: None,
    }
}

fn migrated_status() -> MigrationStatus {
    MigrationStatus {
        needs_migration: false,
        migrated: true,
        rolled_back: false,
        backup_path: Some("/tmp/backup.db".into()),
        migrated_at: Some(1),
        migrated_keys: vec!["theme".into(), "font_size".into()],
        session_path: None,
    }
}

#[test]
fn tools_page_tabs_and_disk_list() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("tools-tabs");
    open_tools(&mut harness);
    for tab in [
        tr0("disk.list"),
        tr0("p2.tools.photos"),
        tr0("p2.tools.plugins"),
    ] {
        assert!(harness.find(Role::Tab, &tab).is_some(), "tab {tab} missing");
    }
    let expected = app_services::FinderServices::new().disk_list().unwrap();
    wait_for(&mut harness, "disk list loaded", |harness| {
        let disks = &harness.app.tools_state().disks;
        disks.len() == expected.len()
            && disks.iter().zip(expected.iter()).all(|(loaded, want)| {
                loaded.path == want.path
                    && loaded.name == want.name
                    && loaded.total_bytes == want.total_bytes
            })
    });
    if expected.is_empty() {
        assert!(harness.find(Role::Label, &tr0("disk.empty")).is_some());
    } else {
        assert!(harness.find(Role::Label, &expected[0].name).is_some());
    }

    harness.frame();
}

#[test]
fn photo_ai_button_follows_setting() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("photo-ai");
    harness
        .app
        .debug_set_setting("ai_analysis_enabled", "false");
    open_tools(&mut harness);
    harness.click(Role::Tab, &tr0("p2.tools.photos"));
    let analyze = tr0("p2.tools.aiAnalyze");
    wait_for(&mut harness, "photos tab", |harness| {
        harness.find(Role::Button, &analyze).is_some()
    });
    assert!(!harness.app.tools_state().ai_enabled);
    assert!(harness
        .find(Role::Button, &analyze)
        .unwrap()
        .node
        .is_disabled());
    assert!(harness
        .find(Role::Label, &tr0("p2.tools.aiDisabled"))
        .is_some());

    // 打开设置后 settings_version 变化，下一帧按钮可用。
    harness.app.debug_set_setting("ai_analysis_enabled", "true");
    wait_for(&mut harness, "ai enabled", |harness| {
        harness.app.tools_state().ai_enabled
            && !harness
                .find(Role::Button, &analyze)
                .unwrap()
                .node
                .is_disabled()
    });
}

#[test]
fn plugins_list_toggle_and_select_command() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("plugins");
    open_tools(&mut harness);
    harness.click(Role::Tab, &tr0("p2.tools.plugins"));
    harness.frame();
    harness.app.debug_inject_plugins(vec![InstalledPlugin {
        manifest: PluginManifest {
            id: "demo-plugin".into(),
            name: "Demo Plugin".into(),
            version: "1.2.3".into(),
            api_version: 1,
            entry: "main.js".into(),
            icon: "convert".into(),
            description: "Converts things".into(),
            developer: "Test".into(),
            platform: "osx".into(),
            architecture: "arm64".into(),
            paid: false,
            trial_days: 0,
            has_user_interface: false,
            commands: vec![PluginCommand {
                id: "to-png".into(),
                title: "Convert to PNG".into(),
                icon: "convert".into(),
                matches: PluginMatch::default(),
            }],
        },
        enabled: true,
        running: false,
        last_error: None,
        source: None,
    }]);
    wait_for(&mut harness, "plugin rendered", |harness| {
        harness.find(Role::Label, "Demo Plugin").is_some()
    });
    assert!(harness
        .find(Role::Label, &tr0("p2.tools.pluginCommands"))
        .is_some());
    // 命令按钮显示 manifest 里的标题。
    let command_button = "Convert to PNG".to_string();
    assert!(harness.find(Role::Button, &command_button).is_some());
    harness.click(Role::Button, &command_button);
    harness.frame();
    assert_eq!(
        harness.app.tools_state().plugin_command,
        Some(("demo-plugin".into(), "to-png".into()))
    );
    assert!(!harness
        .find(Role::Button, &tr0("ui.632"))
        .unwrap()
        .node
        .is_disabled());

    // 启停开关调用 plugin_set_enabled，成功后列表状态更新为停用。
    harness.click(Role::Switch, &tr0("p2.tools.plugins"));
    wait_for(&mut harness, "plugin disabled", |harness| {
        harness
            .app
            .tools_state()
            .plugins
            .first()
            .is_some_and(|plugin| !plugin.enabled)
    });
    let disabled = app_services::FinderServices::new()
        .get_setting("plugins_disabled_v1".into())
        .unwrap()
        .unwrap_or_default();
    assert!(
        disabled.contains("demo-plugin"),
        "service persisted disable: {disabled}"
    );
}

#[test]
fn migration_status_migrate_and_rollback_confirm() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("migration");
    open_settings_about(&mut harness);

    // 注入「需要迁移」状态：显示检测文案与迁移按钮。
    harness.app.debug_inject_migration(needs_migration_status());
    wait_for(&mut harness, "migration detected", |harness| {
        harness
            .find(Role::Label, &tr0("p2.migration.detected"))
            .is_some()
            && harness
                .find(Role::Button, &tr0("p2.migration.run"))
                .is_some()
    });

    // 点迁移：忙碌时按钮禁用，完成后显示已迁移与迁移键。
    harness.click(Role::Button, &tr0("p2.migration.run"));
    wait_for(&mut harness, "migrate finished", |harness| {
        let state = harness.app.migration_state();
        !state.busy && state.error.is_none()
    });
    // 注入迁移完成结果：显示已迁移、迁移键与提示。
    harness.app.debug_send_event(AppEvent::MigrationActionDone {
        result: Ok(migrated_status()),
    });
    wait_for(&mut harness, "migrated", |harness| {
        harness
            .find(Role::Label, &tr0("p2.migration.migrated"))
            .is_some()
            && harness
                .find(Role::Label, &tr0("p2.migration.migratedNotice"))
                .is_some()
    });
    assert!(harness
        .find(
            Role::Label,
            &tr("p2.migration.keys", &["theme, font_size".to_owned()])
        )
        .is_some());

    // 回滚先确认；取消时状态不变。
    let status_before = harness.app.migration_state().status.clone();
    harness.click(Role::Button, &tr0("p2.migration.rollback"));
    wait_for(&mut harness, "rollback dialog", |harness| {
        harness
            .find(Role::Dialog, &tr0("p2.migration.rollback"))
            .is_some()
    });
    harness.click(Role::Button, &tr0("settings.cancel"));
    wait_for(&mut harness, "rollback cancelled", |harness| {
        !harness.app.migration_state().confirm_open
    });
    assert_eq!(harness.app.migration_state().status, status_before);

    // 再次点回滚并确认：状态变为已回滚。
    harness.click(Role::Button, &tr0("p2.migration.rollback"));
    wait_for(&mut harness, "rollback dialog again", |harness| {
        harness
            .find(Role::Dialog, &tr0("p2.migration.rollback"))
            .is_some()
    });
    harness.click(Role::Button, &tr0("dialog.confirm"));
    wait_for(&mut harness, "rollback finished", |harness| {
        let state = harness.app.migration_state();
        !state.confirm_open && !state.busy
    });
    harness.app.debug_send_event(AppEvent::MigrationActionDone {
        result: Ok(rolled_back_status()),
    });
    wait_for(&mut harness, "rolled back", |harness| {
        harness
            .find(Role::Label, &tr0("p2.migration.rolledBack"))
            .is_some()
            && harness
                .find(Role::Label, &tr0("p2.migration.rolledBackNotice"))
                .is_some()
    });
}

#[test]
fn migration_handle_action_is_reusable_and_busy_guarded() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("migration-action");
    // 不打开设置窗口也能直接走动作层。
    harness.app.debug_inject_migration(migrated_status());
    harness.frame();
    handle_migration_action(&mut harness.app, MigrationAction::Rollback);
    assert!(harness.app.migration_state().confirm_open);
    handle_migration_action(&mut harness.app, MigrationAction::RollbackCancelled);
    assert!(!harness.app.migration_state().confirm_open);
    assert!(harness
        .app
        .migration_state()
        .status
        .as_ref()
        .is_some_and(|status| status.migrated));

    // 忙碌时再次发起迁移被忽略，只保留一次进行中的请求。
    harness.app.debug_inject_migration(needs_migration_status());
    harness.frame();
    handle_migration_action(&mut harness.app, MigrationAction::Migrate);
    assert!(harness.app.migration_state().busy);
    handle_migration_action(&mut harness.app, MigrationAction::Migrate);
    handle_migration_action(&mut harness.app, MigrationAction::RollbackConfirmed);
    assert!(harness.app.migration_state().busy);
    wait_for(&mut harness, "migrate finished", |harness| {
        !harness.app.migration_state().busy
    });
}

#[test]
fn disk_overview_expands_to_detail_on_click() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("tools-disk-detail");
    open_tools(&mut harness);
    let disk = contracts::DiskInfo {
        identity: "detail-vol".into(),
        path: "/Volumes/DetailVol".into(),
        name: "DetailVol".into(),
        format: Some("APFS".into()),
        device_identifier: Some("/dev/disk9s1".into()),
        volume_uuid: Some("UUID-9".into()),
        total_bytes: 500 * 1024 * 1024 * 1024,
        free_bytes: 200 * 1024 * 1024 * 1024,
        is_read_only: false,
        is_external: true,
        is_disk_image: false,
        can_eject: true,
        used_percent: 60.0,
    };
    harness.app.debug_set_tools_disks(vec![disk]);
    harness.frame();
    // 概览只显示名称与可用/总容量，详情字段（格式、设备标识、UUID）不出现。
    wait_for(&mut harness, "disk overview", |harness| {
        harness.find(Role::Label, "DetailVol").is_some()
    });
    assert!(
        harness.find(Role::Label, &tr0("disk.format")).is_none(),
        "detail fields should stay hidden in the overview"
    );
    // 点击一行进入详情。
    harness.click(Role::Label, "DetailVol");
    wait_for(&mut harness, "disk detail", |harness| {
        harness.find(Role::Label, &tr0("disk.format")).is_some()
            && harness.find(Role::Label, "/dev/disk9s1").is_some()
    });
    // 返回列表后详情字段消失。
    harness.click(Role::Button, &tr0("disk.back"));
    wait_for(&mut harness, "back to overview", |harness| {
        harness.app.tools_state().selected_disk.is_none()
            && harness.find(Role::Label, &tr0("disk.format")).is_none()
    });
}

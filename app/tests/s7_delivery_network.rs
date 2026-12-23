//! S7b 投送与网络 SFTP 测试。
//!
//! 覆盖：投送页两页签、暂存区加载/清空/空状态、右键「投送」、LocalSend 设备名保存、
//! 未连接禁用发送、PIN 对话框清空草稿、接收轮询随页面关闭停止、隔空投送禁用、
//! 网络页四页签、挂载地址 200ms 防抖解析、位置保存/删除、侧栏挂载区卸载确认、
//! SFTP 未填指纹提示、发现结果预填 SFTP 表单与关闭页面清空密码。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use contracts::{
    AppError, DiskInfo, ErrorCode, LocalSendSendResult, MountInfo, NetworkServer, RemoteServiceType,
};
use cpui::Shortcut;
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::logic::path::History;
use finder_desktop::logic::session::{serialize_session, SessionSnapshot, ViewMode, SESSION_KEY};
use finder_desktop::logic::sidebar::FAVORITES_ORDER_KEY;
use finder_desktop::state::{AppEvent, DeliveryTab, NetworkTab};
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
        let root = std::env::temp_dir().join(format!("finder-s7b-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-s7b-{name}-db-{}", std::process::id()));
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

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::write(fixture.root.join("alpha.txt"), b"alpha").unwrap();
    std::fs::write(fixture.root.join("beta.txt"), b"beta").unwrap();
    std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "initial listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

fn open_delivery(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Link, &tr0("ui.552"));
    wait_for(harness, "delivery page", |harness| {
        harness.app.workspace_page() == Some(WorkspacePage::Delivery)
            && harness.app.delivery_state().status.is_some()
    });
}

fn open_network(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Link, &tr0("sidebar.network"));
    wait_for(harness, "network page", |harness| {
        harness.app.workspace_page() == Some(WorkspacePage::Network)
            && harness
                .find(Role::Tab, &tr0("p2.network.discover"))
                .is_some()
    });
}

#[test]
fn delivery_page_tabs_staging_clear_and_airdrop_disabled() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("delivery-staging");
    let staged_dir = fixture.root.join("stage-me");
    std::fs::create_dir_all(&staged_dir).unwrap();
    let services = app_services::FinderServices::new();
    services
        .delivery_add_staging(vec![staged_dir.to_string_lossy().into_owned()])
        .unwrap();

    open_delivery(&mut harness);
    wait_for(&mut harness, "staging loaded", |harness| {
        harness.app.delivery_state().staging.len() == 1
            && harness.find(Role::Label, "stage-me").is_some()
    });
    assert!(harness
        .find(Role::Tab, &tr0("p2.delivery.staging"))
        .is_some());
    assert!(harness
        .find(Role::Tab, &tr0("settings.localsend"))
        .is_some());

    // 隔空投送可用性由服务探测决定：桥接缺失时按钮禁用。
    let airdrop_ok = harness.app.delivery_state().airdrop_ok.unwrap();
    let airdrop = harness
        .find(Role::Button, &tr0("p2.delivery.airdropSend"))
        .expect("airdrop button");
    assert_eq!(airdrop.node.is_disabled(), !airdrop_ok);

    // 清空后列表为空并显示空状态文案。
    harness.click(Role::Button, &tr0("p2.delivery.clear"));
    wait_for(&mut harness, "staging cleared", |harness| {
        harness.app.delivery_state().staging.is_empty()
            && harness
                .find(Role::Label, &tr0("p2.delivery.empty"))
                .is_some()
    });
    assert!(services.delivery_list_staging().unwrap().is_empty());
}

#[test]
fn delivery_context_menu_stages_and_opens_delivery() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("delivery-menu");
    harness.secondary_click(Role::Label, "alpha.txt");
    wait_for(&mut harness, "context menu item", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextStage"))
            .is_some()
    });
    harness.click(Role::MenuItem, &tr0("p2.contextStage"));
    let expected = fixture
        .root
        .join("alpha.txt")
        .to_string_lossy()
        .into_owned();
    wait_for(
        &mut harness,
        "delivery opened with staged path",
        |harness| {
            harness.app.workspace_page() == Some(WorkspacePage::Delivery)
                && harness.app.delivery_state().tab == DeliveryTab::Staging
                && harness
                    .app
                    .delivery_state()
                    .staging
                    .iter()
                    .any(|entry| entry.location == expected)
        },
    );
    assert!(harness.find(Role::Label, "alpha.txt").is_some());
}

#[test]
fn localsend_alias_save_and_send_disabled_until_connected() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("localsend-alias");
    open_delivery(&mut harness);
    harness.click(Role::Tab, &tr0("settings.localsend"));
    wait_for(&mut harness, "localsend tab", |harness| {
        harness
            .find(Role::TextInput, &tr0("p2.localsend.aliasPlaceholder"))
            .is_some()
    });

    // 未连接设备时发送按钮禁用。
    let send = harness
        .find(Role::Button, &tr0("context.send"))
        .expect("send button");
    assert!(
        send.node.is_disabled(),
        "send must be disabled without a device"
    );

    let alias_input = tr0("p2.localsend.aliasPlaceholder");
    harness.click(Role::TextInput, &alias_input);
    harness.type_text("MacTest");
    harness.frame();
    harness.click(Role::Button, &tr0("p2.localsend.saveAlias"));
    wait_for(&mut harness, "alias saved", |harness| {
        let services = app_services::FinderServices::new();
        services.localsend_status().alias.contains("MacTest")
            && harness
                .app
                .delivery_state()
                .status
                .as_ref()
                .is_some_and(|status| status.alias.contains("MacTest"))
    });

    // 启用开关调用 localsend_set_enabled。
    let before = app_services::FinderServices::new()
        .localsend_status()
        .enabled;
    let switch_label = if before {
        tr0("p2.localsend.disableReceive")
    } else {
        tr0("p2.localsend.enableReceive")
    };
    harness.click(Role::Switch, &switch_label);
    wait_for(&mut harness, "enabled toggled", |harness| {
        app_services::FinderServices::new()
            .localsend_status()
            .enabled
            != before
            && harness
                .app
                .delivery_state()
                .status
                .as_ref()
                .is_some_and(|status| status.enabled != before)
    });
}

#[test]
fn pin_dialog_clears_draft_and_poll_stops_when_page_closes() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("pin-and-poll");
    open_delivery(&mut harness);
    wait_for(&mut harness, "incoming poll", |harness| {
        harness.app.incoming_poll_count() >= 1
    });

    // 发送失败含 PIN 时打开 PIN 对话框，确认后清空 PIN 草稿。
    harness.app.debug_send_localsend_result(Err(AppError::new(
        ErrorCode::PermissionDenied,
        "PIN required",
    )));
    wait_for(&mut harness, "pin dialog", |harness| {
        harness.find(Role::Dialog, &tr0("ui.500")).is_some()
    });
    let pin_input = tr0("ui.501");
    harness.click(Role::PasswordInput, &pin_input);
    harness.type_text("4321");
    harness.frame();
    assert_eq!(harness.app.delivery_state().pin_value, "4321");
    harness.click(Role::Button, &tr0("ui.502"));
    harness.frame();
    harness.frame();
    assert!(!harness.app.delivery_state().pin_prompt);
    assert!(harness.app.delivery_state().pin_value.is_empty());
    assert!(harness.find(Role::Dialog, &tr0("ui.500")).is_none());

    // 点侧栏离开投送页后不再发起接收轮询。
    harness.click(Role::Link, &fixture.home_label());
    wait_for(&mut harness, "left delivery page", |harness| {
        harness.app.workspace_page().is_none() && harness.find(Role::Label, "alpha.txt").is_some()
    });
    let polls = harness.app.incoming_poll_count();
    harness.advance(Duration::from_millis(2500));
    for _ in 0..5 {
        harness.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(harness.app.incoming_poll_count(), polls);
}

#[test]
fn network_page_tabs_mount_validation_locations_and_mounts_confirm() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("network-page");
    open_network(&mut harness);
    for tab in [
        tr0("p2.network.discover"),
        tr0("p2.network.mount"),
        tr0("p2.network.locations"),
        tr0("p2.network.sftp"),
    ] {
        assert!(harness.find(Role::Tab, &tab).is_some(), "tab {tab} missing");
    }
    // 发现结果为空时显示空状态。
    wait_for(&mut harness, "empty discover state", |harness| {
        harness.find(Role::Label, &tr0("p2.network.none")).is_some()
    });

    // 挂载页：输入合法地址，200ms 防抖后解析出主机与共享名。
    harness.click(Role::Tab, &tr0("p2.network.mount"));
    wait_for(&mut harness, "mount tab", |harness| {
        harness
            .find(Role::TextInput, &tr0("p2.network.mountPlaceholder"))
            .is_some()
    });
    harness.click(Role::TextInput, &tr0("p2.network.mountPlaceholder"));
    harness.type_text("smb://user@host/share");
    harness.advance(Duration::from_millis(250));
    wait_for(&mut harness, "mount parsed", |harness| {
        harness
            .app
            .network_state()
            .parsed
            .as_ref()
            .is_some_and(|parsed| parsed.host == "host" && parsed.share == "share")
    });

    // 保存位置后服务层位置列表包含它。
    harness.click(Role::TextInput, &tr0("p2.network.locationName"));
    harness.type_text("NAS");
    harness.frame();
    harness.click(Role::Button, &tr0("p2.network.saveLocation"));
    wait_for(&mut harness, "location saved", |harness| {
        let services = app_services::FinderServices::new();
        services
            .network_list_locations()
            .unwrap()
            .iter()
            .any(|location| location.name == "NAS" && location.input == "smb://user@host/share")
            && harness
                .app
                .network_state()
                .locations
                .iter()
                .any(|location| location.name == "NAS")
    });

    // 位置页签显示并删除。
    harness.click(Role::Tab, &tr0("p2.network.locations"));
    wait_for(&mut harness, "location row", |harness| {
        harness.find(Role::Label, "NAS").is_some()
    });
    harness.click(Role::Button, &tr0("tasks.action.delete"));
    wait_for(&mut harness, "location deleted", |harness| {
        let services = app_services::FinderServices::new();
        !services
            .network_list_locations()
            .unwrap()
            .iter()
            .any(|location| location.name == "NAS")
            && harness
                .app
                .network_state()
                .locations
                .iter()
                .all(|location| location.name != "NAS")
    });

    // 非法地址显示校验错误。
    harness.click(Role::Tab, &tr0("p2.network.mount"));
    harness.frame();
    harness.app.debug_set_mount_input("smb://");
    harness.advance(Duration::from_millis(250));
    wait_for(&mut harness, "invalid address error", |harness| {
        harness.app.network_state().parse_error.as_deref() == Some("network.invalid-address")
            && harness
                .find(Role::Label, &tr0("network.invalid-address"))
                .is_some()
    });

    // 挂载列表为空时显示空状态。
    harness.app.debug_send_event(AppEvent::MountsLoaded {
        op_id: 0,
        mounts: Vec::new(),
    });
    wait_for(&mut harness, "no mounts", |harness| {
        harness
            .find(Role::Label, &tr0("p2.network.noMounts"))
            .is_some()
    });

    // 侧栏挂载区用预置 MountInfo 渲染；卸载按钮先弹确认框。
    harness.app.debug_send_event(AppEvent::MountsLoaded {
        op_id: 0,
        mounts: vec![MountInfo {
            remote: "//nas/share".into(),
            mount_point: "/Volumes/share".into(),
            service: RemoteServiceType::Smb,
        }],
    });
    wait_for(&mut harness, "sidebar mount row", |harness| {
        harness
            .find(Role::Button, &tr0("network.disconnect"))
            .is_some()
    });
    assert!(harness.app.mount_icon_cached("/Volumes/share"));
    harness.click(Role::Button, &tr0("network.disconnect"));
    wait_for(&mut harness, "unmount confirm dialog", |harness| {
        harness
            .find(Role::Dialog, &tr0("network.disconnect-confirm"))
            .is_some()
    });
    harness.click(Role::Button, &tr0("settings.cancel"));
    wait_for(&mut harness, "confirm cancelled", |harness| {
        harness.app.network_state().unmount_confirm.is_none()
    });
}

#[test]
fn sidebar_network_mount_highlights_once_and_opens_mount_point() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("sidebar-network-mount");
    let share = fixture.root.join("share");
    std::fs::create_dir_all(share.join("child")).unwrap();
    let share = std::fs::canonicalize(&share)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    // 同一个网络卷既会被磁盘枚举返回，也会出现在网络挂载列表里。
    harness.app.debug_set_home_disks(vec![DiskInfo {
        identity: "share".into(),
        path: share.clone(),
        name: "share".into(),
        format: None,
        device_identifier: None,
        volume_uuid: None,
        total_bytes: 0,
        free_bytes: 0,
        is_read_only: false,
        is_external: false,
        is_disk_image: false,
        can_eject: false,
        used_percent: 0.0,
    }]);
    // 等启动时的真实挂载列表刷新完成，避免它随后覆盖预置的网络挂载。
    std::thread::sleep(Duration::from_millis(150));
    for _ in 0..5 {
        harness.frame();
    }
    harness.app.debug_send_event(AppEvent::MountsLoaded {
        op_id: 0,
        mounts: vec![MountInfo {
            remote: "//nas/share".into(),
            mount_point: share.clone(),
            service: RemoteServiceType::Smb,
        }],
    });
    wait_for(&mut harness, "network mount link", |harness| {
        harness.find(Role::Link, &share).is_some()
    });
    // 同一网络卷只在侧栏出现一次，不再以磁盘名重复渲染。
    assert!(harness.find(Role::Link, "share").is_none());
    assert_eq!(
        harness
            .all(Role::Link)
            .iter()
            .filter(|element| element.name() == Some(share.as_str()))
            .count(),
        1
    );

    let selected = |harness: &Harness<FinderApp>| -> Vec<String> {
        harness
            .all(Role::Link)
            .iter()
            .filter(|element| element.node.aria_current().is_some())
            .filter_map(|element| element.name().map(str::to_owned))
            .collect()
    };

    // 点击挂载项应真正打开挂载点，且只有它处于选中态。
    harness.click(Role::Link, &share);
    wait_for(&mut harness, "network mount opened", |harness| {
        harness.app.current_path() == share.as_str()
    });
    assert_eq!(selected(&harness), vec![share.clone()]);

    // 进入挂载点下的子目录后，挂载项仍保持高亮；再点挂载项回到挂载点根。
    harness.double_click(Role::Label, "child");
    wait_for(&mut harness, "network mount child", |harness| {
        harness.app.current_path() == format!("{share}/child")
    });
    assert_eq!(selected(&harness), vec![share.clone()]);
    harness.click(Role::Link, &share);
    wait_for(&mut harness, "network mount root", |harness| {
        harness.app.current_path() == share.as_str()
    });
    assert_eq!(selected(&harness), vec![share.clone()]);

    // 打开「连接服务器」页面后，路径项不再和页面项同时高亮。
    harness.click(Role::Link, &tr0("sidebar.network"));
    wait_for(&mut harness, "network page", |harness| {
        harness.app.workspace_page() == Some(WorkspacePage::Network)
    });
    // 进入网络页会刷新真实挂载列表，等刷新结束后重新注入预置挂载。
    std::thread::sleep(Duration::from_millis(150));
    for _ in 0..5 {
        harness.frame();
    }
    harness.app.debug_send_event(AppEvent::MountsLoaded {
        op_id: 0,
        mounts: vec![MountInfo {
            remote: "//nas/share".into(),
            mount_point: share.clone(),
            service: RemoteServiceType::Smb,
        }],
    });
    harness.frame();
    assert_eq!(selected(&harness), vec![tr0("sidebar.network")]);

    // 再点回挂载项应退出页面并恢复挂载点高亮。
    harness.click(Role::Link, &share);
    wait_for(&mut harness, "back to network mount", |harness| {
        harness.app.current_path() == share.as_str() && harness.app.workspace_page().is_none()
    });
    assert_eq!(selected(&harness), vec![share]);
}

#[test]
fn sidebar_cloud_and_pinned_symlink_highlight_after_restore() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("sidebar-cloud-symlink");
    let cloud_real = fixture.root.join("Library/CloudStorage/GoogleDrive-test");
    std::fs::create_dir_all(&cloud_real).unwrap();
    let cloud_link = fixture.root.join("Google Drive");
    std::os::unix::fs::symlink(&cloud_real, &cloud_link).unwrap();
    let pinned_real = cloud_real.join("Weekly Report");
    std::fs::create_dir_all(&pinned_real).unwrap();
    let pinned_link = cloud_link.join("Weekly Report");
    let real_s = cloud_real.to_string_lossy().into_owned();
    let pinned_s = pinned_real.to_string_lossy().into_owned();
    let pinned_link_s = pinned_link.to_string_lossy().into_owned();
    {
        let services = app_services::FinderServices::new();
        let snapshot = SessionSnapshot {
            path: real_s.clone(),
            history: History {
                entries: vec![real_s.clone()],
                index: 0,
            },
            recent: Vec::new(),
            view_mode: ViewMode::Grid,
            layout: Some("Single".into()),
            panes: Some(vec![real_s.clone()]),
            active_pane: Some(0),
            sort: None,
            pane_sizes: None,
        };
        services
            .set_setting(SESSION_KEY.into(), serialize_session(&snapshot))
            .unwrap();
        services
            .set_setting(FAVORITES_ORDER_KEY.into(), format!("pin:{pinned_link_s}"))
            .unwrap();
    }
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    let cloud = "Google Drive";
    let pinned = "Weekly Report";
    wait_for(&mut harness, "cloud link", |harness| {
        harness.find(Role::Link, cloud).is_some()
    });
    let selected = |harness: &Harness<FinderApp>| -> Vec<String> {
        harness
            .all(Role::Link)
            .iter()
            .filter(|element| element.node.aria_current().is_some())
            .filter_map(|element| element.name().map(str::to_owned))
            .collect()
    };

    // 启动恢复到云盘真实路径时，符号链接形态的云盘项仍保持唯一高亮。
    assert_eq!(selected(&harness), vec![cloud.to_owned()]);

    // 点击云盘项后仍停留在同一真实路径，高亮不消失。
    harness.click(Role::Link, cloud);
    wait_for(&mut harness, "cloud opened", |harness| {
        harness.app.current_path() == real_s.as_str()
    });
    assert_eq!(selected(&harness), vec![cloud.to_owned()]);

    // 固定项保存的是符号链接路径，点击后导航到真实路径，高亮不消失。
    wait_for(&mut harness, "pinned link", |harness| {
        harness.find(Role::Link, pinned).is_some()
    });
    harness.click(Role::Link, pinned);
    wait_for(&mut harness, "pinned opened", |harness| {
        harness.app.current_path() == pinned_s.as_str()
    });
    assert_eq!(selected(&harness), vec![pinned.to_owned()]);
}

#[test]
fn sidebar_cloud_stays_highlighted_inside_nested_symlink() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("sidebar-cloud-nested-symlink");
    let cloud_real = fixture.root.join("Library/CloudStorage/GoogleDrive-test");
    std::fs::create_dir_all(&cloud_real).unwrap();
    let cloud_link = fixture.root.join("Google Drive");
    std::os::unix::fs::symlink(&cloud_real, &cloud_link).unwrap();
    let my_drive = fixture.root.join("我的云端硬盘");
    std::fs::create_dir_all(my_drive.join("小红书")).unwrap();
    std::fs::write(my_drive.join("placeholder.txt"), b"placeholder").unwrap();
    std::os::unix::fs::symlink(&my_drive, cloud_real.join("我的云端硬盘")).unwrap();
    let cloud_s = cloud_real.to_string_lossy().into_owned();
    let my_drive_s = std::fs::canonicalize(&my_drive)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let sub_s = format!("{my_drive_s}/小红书");
    {
        let services = app_services::FinderServices::new();
        let snapshot = SessionSnapshot {
            path: cloud_s.clone(),
            history: History {
                entries: vec![cloud_s.clone()],
                index: 0,
            },
            recent: Vec::new(),
            view_mode: ViewMode::Grid,
            layout: Some("Single".into()),
            panes: Some(vec![cloud_s.clone()]),
            active_pane: Some(0),
            sort: None,
            pane_sizes: None,
        };
        services
            .set_setting(SESSION_KEY.into(), serialize_session(&snapshot))
            .unwrap();
    }
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    let cloud = "Google Drive";
    let selected = |harness: &Harness<FinderApp>| -> Vec<String> {
        harness
            .all(Role::Link)
            .iter()
            .filter(|element| element.node.aria_current().is_some())
            .filter_map(|element| element.name().map(str::to_owned))
            .collect()
    };
    wait_for(&mut harness, "cloud root listing", |harness| {
        harness.app.current_path() == cloud_s.as_str()
            && harness.find(Role::Label, "我的云端硬盘").is_some()
    });
    assert_eq!(selected(&harness), vec![cloud.to_owned()]);

    // 进入云盘里的符号链接目录后，仍归到 Google Drive 项高亮。
    harness.double_click(Role::Label, "我的云端硬盘");
    wait_for(&mut harness, "nested cloud folder", |harness| {
        harness.app.current_path() == my_drive_s.as_str()
            && harness.find(Role::Label, "小红书").is_some()
            && harness.find(Role::Label, "placeholder.txt").is_some()
    });
    assert_eq!(selected(&harness), vec![cloud.to_owned()]);

    // 隔开上一次双击，避免被测试框架合并成连击。
    harness.click(Role::Label, "placeholder.txt");
    harness.frame();
    harness.double_click(Role::Label, "小红书");
    wait_for(&mut harness, "nested cloud child", |harness| {
        harness.app.current_path() == sub_s.as_str()
    });
    assert_eq!(selected(&harness), vec![cloud.to_owned()]);

    // 地址栏所在目录是解析后的真实目录，Cmd+Shift+C 复制同一路径，可直接 cd/open。
    let mut output = harness.shortcut(Shortcut::parse("cmd-shift-c").unwrap());
    for _ in 0..20 {
        if output.clipboard.is_some() {
            break;
        }
        output = harness.frame();
    }
    assert_eq!(output.clipboard.as_deref(), Some(sub_s.as_str()));

    // 点侧栏云盘项回到云盘根。
    harness.click(Role::Link, cloud);
    wait_for(&mut harness, "cloud root reopened", |harness| {
        harness.app.current_path() == cloud_s.as_str()
    });
    assert_eq!(selected(&harness), vec![cloud.to_owned()]);
}

#[test]
fn sftp_requires_fingerprint_clears_password_and_prefills_from_discover() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("sftp");
    open_network(&mut harness);
    harness.click(Role::Tab, &tr0("p2.network.sftp"));
    wait_for(&mut harness, "sftp tab", |harness| {
        harness
            .find(Role::TextInput, &tr0("p2.network.host"))
            .is_some()
    });

    let password_label = tr0("ui.510");
    harness.click(Role::PasswordInput, &password_label);
    harness.type_text("secret");
    harness.frame();
    assert_eq!(harness.app.network_state().sftp_form.password, "secret");

    // 未填可信指纹点「信任并连接」显示提示，不发起连接。
    harness.click(Role::Button, &tr0("p2.network.trustConnect"));
    wait_for(&mut harness, "need fingerprint", |harness| {
        harness.app.network_state().error.as_deref()
            == Some(tr0("p2.network.needFingerprint").as_str())
            && harness.all(Role::Alert).len() == 1
    });
    assert!(harness.app.network_state().sftp_request.is_none());

    // 关闭页面（点侧栏回到目录）后密码与口令清空。
    harness.click(Role::Link, &fixture.home_label());
    wait_for(&mut harness, "left network page", |harness| {
        harness.app.workspace_page().is_none()
    });
    assert!(harness.app.network_state().sftp_form.password.is_empty());
    assert!(harness.app.network_state().sftp_form.passphrase.is_empty());

    // 发现结果里的 SFTP 服务可一键跳 SFTP 页签并预填主机端口。
    open_network(&mut harness);
    harness.app.debug_inject_servers(vec![
        NetworkServer {
            id: "s1".into(),
            name: "NAS".into(),
            host: "nas.local".into(),
            port: 2200,
            service: RemoteServiceType::Sftp,
        },
        NetworkServer {
            id: "s2".into(),
            name: "Share".into(),
            host: "smb.local".into(),
            port: 445,
            service: RemoteServiceType::Smb,
        },
    ]);
    harness.click(Role::Tab, &tr0("p2.network.discover"));
    wait_for(&mut harness, "server rows", |harness| {
        harness.find(Role::Label, "NAS").is_some()
    });
    harness.click(Role::Button, &tr0("network.connect-short"));
    wait_for(&mut harness, "sftp prefilled", |harness| {
        harness.app.network_state().tab == NetworkTab::Sftp
            && harness.app.network_state().sftp_form.host == "nas.local"
            && harness.app.network_state().sftp_form.port == "2200"
    });

    // 非 SFTP 服务点「挂载」跳到挂载页签并填好地址。
    harness.click(Role::Tab, &tr0("p2.network.discover"));
    harness.frame();
    harness.click(Role::Button, &tr0("p2.network.goMount"));
    wait_for(&mut harness, "mount prefilled", |harness| {
        harness.app.network_state().tab == NetworkTab::Mount
            && harness.app.network_state().mount_input == "smb://smb.local/share"
    });
    harness.advance(Duration::from_millis(250));
    wait_for(&mut harness, "prefilled address parsed", |harness| {
        harness
            .app
            .network_state()
            .parsed
            .as_ref()
            .is_some_and(|parsed| parsed.host == "smb.local")
    });
}

#[test]
fn localsend_sent_result_toasts_and_clears_busy() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("sent");
    open_delivery(&mut harness);
    harness
        .app
        .debug_send_localsend_result(Ok(LocalSendSendResult {
            sent: 0,
            skipped: vec!["/missing".into()],
        }));
    harness.frame();
    harness.frame();
    assert!(!harness.app.delivery_state().busy);
    assert!(!harness.app.delivery_state().pin_prompt);
}

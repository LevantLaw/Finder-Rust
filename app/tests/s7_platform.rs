//! S7d 独立部分（沙盒、默认管理器、桥接资源）测试。
//!
//! 覆盖：桥接资源可执行位与环境变量启用 QuickLook、沙盒区块展示与撤销确认后列表减少、
//! 目录选择取消（`Ok(None)`）不改任何状态、桥接 `quicklook` 为假时禁用 QuickLook 与隔空投送入口。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use contracts::BridgeStatus;
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::shortcuts::build_keymap;
use finder_desktop::state::{AppEvent, ChooseFolderPurpose, PanelMode};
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

/// 临时设置环境变量，Drop 时恢复（测试并发改 env 由 `ENV_LOCK` 串行化）。
struct EnvVarGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvVarGuard {
    fn set(key: &'static str, value: impl AsRef<std::ffi::OsStr>) -> Self {
        let previous = std::env::var_os(key);
        std::env::set_var(key, value);
        Self { key, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(value) => std::env::set_var(self.key, value),
            None => std::env::remove_var(self.key),
        }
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
    std::fs::write(fixture.root.join("a.txt"), b"hello").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"beta").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "initial listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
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

/// 设置通用页很长，滚动直到出现目标开关。
fn scroll_to_switch(harness: &mut Harness<FinderApp>, name: &str) -> bool {
    // 设置 sheet 的滚动视口大约在 y 70..872，只有中心点落在里面的控件才能点到。
    let in_window = |element: &cpui_test::Element| {
        let rect = element.rect();
        let center = rect.y + rect.h / 2.0;
        (70.0..=860.0).contains(&center)
    };
    for _ in 0..20 {
        harness.frame();
        if harness
            .find(Role::Switch, name)
            .is_some_and(|element| in_window(&element))
        {
            return true;
        }
        harness.scroll_at((650.0, 420.0), 0.0, 140.0);
    }
    harness
        .find(Role::Switch, name)
        .is_some_and(|element| in_window(&element))
}

fn bridge_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/bridges")
}

#[test]
fn bridge_helpers_env_enables_quicklook_and_keeps_executable_bits() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _fixture = Fixture::new("bridge-env");
    use std::os::unix::fs::PermissionsExt;
    let dir = bridge_dir();
    let shell = dir.join("ShellBridge");
    let menubar = dir.join("DeliveryMenuBar");
    for path in [&shell, &menubar] {
        assert!(path.is_file(), "missing bridge helper {}", path.display());
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert!(
            mode & 0o111 != 0,
            "{} must keep its executable bit",
            path.display()
        );
    }

    let _bridge = EnvVarGuard::set("FINDER_RUST_BRIDGE_HELPER", &shell);
    let _menubar = EnvVarGuard::set("FINDER_RUST_MENUBAR_HELPER", &menubar);
    let services = app_services::FinderServices::new();
    let status = services.bridge_status();
    assert!(
        status.quicklook,
        "quicklook should be available with the helper env"
    );
    assert!(status.file_promise);

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "bridge status loaded", |harness| {
        harness.app.bridge_status_value().is_some()
    });
    assert!(harness.app.bridge_status_value().unwrap().quicklook);
}

#[test]
fn general_page_lists_macos_permissions_and_switch_opens_settings() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_no_open, _fixture, mut harness) = {
        let no_open = EnvVarGuard::set("FINDER_RUST_NO_OPEN", "1");
        let (fixture, harness) = setup("permissions-rows");
        (no_open, fixture, harness)
    };
    open_settings(&mut harness);
    wait_for(&mut harness, "general page loaded", |harness| {
        harness.find(Role::Label, &tr0("settings.system")).is_some()
    });

    // 五项系统权限逐行出现，旧的「选择文件夹」入口已删除。
    for key in [
        "permissions.full_disk_access",
        "permissions.accessibility",
        "permissions.desktop",
        "permissions.documents",
        "permissions.downloads",
    ] {
        let label = tr0(key);
        assert!(
            scroll_to_switch(&mut harness, &label),
            "permission switch for {label:?} should render in the General page"
        );
        assert!(
            harness.find(Role::Label, &label).is_some(),
            "expected permission label {label:?}"
        );
    }
    assert!(harness
        .find(Role::Button, &tr0("sandbox.choose_folder"))
        .is_none());
    let hint = tr0("permissions.hint");
    assert!(
        harness.find(Role::Label, &hint).is_some(),
        "expected permissions hint"
    );

    // 点「辅助功能」开关：跳转请求被记录，对应系统设置深链接。
    let accessibility = tr0("permissions.accessibility");
    harness.click(Role::Switch, &accessibility);
    wait_for(&mut harness, "permission open recorded", |harness| {
        harness.app.last_opened_permission()
            == Some(finder_desktop::permissions::PermissionKind::Accessibility)
    });
}

#[test]
fn directory_choose_cancel_changes_nothing() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("choose-cancel");
    harness
        .app
        .debug_begin_choose(ChooseFolderPurpose::LocalSendReceiveDir);
    let before = harness.app.setting_value("localsend_receive_directory");
    harness.app.debug_send_event(AppEvent::FolderChosen {
        op_id: 0,
        purpose: ChooseFolderPurpose::LocalSendReceiveDir,
        result: Ok(None),
    });
    harness.frame();
    assert_eq!(harness.app.debug_pending_choose(), None);
    assert_eq!(
        harness.app.setting_value("localsend_receive_directory"),
        before
    );
}

#[test]
fn bridge_status_false_disables_quicklook_and_airdrop_entries() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new("bridge-disabled");
    std::fs::write(fixture.root.join("a.txt"), b"hello").unwrap();
    std::fs::write(fixture.root.join("b.txt"), b"beta").unwrap();
    // 先让桥接程序可用，右键菜单才会出现隔空投送项；再注入 quicklook=false。
    let _bridge = EnvVarGuard::set(
        "FINDER_RUST_BRIDGE_HELPER",
        bridge_dir().join("ShellBridge"),
    );
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness.ctx.set_keymap(build_keymap());
    wait_for(&mut harness, "initial listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });
    wait_for(&mut harness, "bridge status loaded", |harness| {
        harness.app.bridge_status_value().is_some()
    });

    harness.app.debug_set_bridge_status(BridgeStatus {
        quicklook: false,
        file_promise: true,
    });
    // 预览面板的 QuickLook 按钮禁用。
    harness.click(Role::Label, "a.txt");
    harness.shortcut(Shortcut::parse("cmd-shift-p").unwrap());
    wait_for(&mut harness, "preview panel opens", |harness| {
        harness.app.side_panel_visible()
            && harness.app.side_panel_mode() == Some(PanelMode::Preview)
    });
    harness.frame();
    let button = harness
        .find(Role::Button, &tr0("preview-quicklook-open"))
        .expect("preview quicklook button");
    assert!(
        button.node.is_disabled(),
        "QuickLook disabled when bridge is missing"
    );

    // 桥接可用后按钮恢复可点。
    harness.app.debug_set_bridge_status(BridgeStatus {
        quicklook: true,
        file_promise: true,
    });
    harness.frame();
    let button = harness
        .find(Role::Button, &tr0("preview-quicklook-open"))
        .expect("preview quicklook button");
    assert!(
        !button.node.is_disabled(),
        "QuickLook enabled when bridge is available"
    );

    // 右键菜单：QuickLook 与隔空投送项都禁用。
    harness.app.debug_set_bridge_status(BridgeStatus {
        quicklook: false,
        file_promise: true,
    });
    harness.secondary_click(Role::Label, "b.txt");
    wait_for(&mut harness, "context menu", |harness| {
        harness
            .find(Role::MenuItem, &tr0("p2.contextQuicklook"))
            .is_some()
    });
    assert!(harness
        .find(Role::MenuItem, &tr0("p2.contextQuicklook"))
        .unwrap()
        .node
        .is_disabled());
    harness.click(Role::MenuItem, &tr0("context.send"));
    wait_for(&mut harness, "send submenu", |harness| {
        harness.find(Role::MenuItem, &tr0("airdrop.send")).is_some()
    });
    assert!(
        harness
            .find(Role::MenuItem, &tr0("airdrop.send"))
            .unwrap()
            .node
            .is_disabled(),
        "AirDrop disabled when bridge is missing"
    );
    harness.key(Key::Escape);
    harness.frame();

    // 投送页的隔空投送按钮同样禁用。
    harness.click(Role::Link, &tr0("ui.552"));
    wait_for(&mut harness, "delivery page", |harness| {
        harness.app.workspace_page() == Some(WorkspacePage::Delivery)
            && harness.app.delivery_state().status.is_some()
    });
    harness.frame();
    let airdrop = harness
        .find(Role::Button, &tr0("p2.delivery.airdropSend"))
        .expect("delivery airdrop button");
    assert!(
        airdrop.node.is_disabled(),
        "delivery AirDrop disabled when bridge is missing"
    );
}

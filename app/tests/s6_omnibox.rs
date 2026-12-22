//! S6 覆盖补充：地址栏显示、回车跳转与失焦收起。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::Key;
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::logic::path::TRASH_PATH;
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

fn setup(name: &str) -> (Fixture, Harness<FinderApp>) {
    let fixture = Fixture::new(name);
    std::fs::create_dir_all(fixture.root.join("sub")).unwrap();
    std::fs::write(fixture.root.join("sub").join("child.txt"), b"child").unwrap();
    std::fs::write(fixture.root.join("alpha.txt"), b"alpha").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

fn open_omnibox(harness: &mut Harness<FinderApp>) {
    harness.click(Role::Label, "~");
    wait_for(harness, "omnibox input", |harness| {
        harness
            .find(Role::TextInput, "Click to edit path")
            .is_some()
    });
}

#[test]
fn omnibox_shows_display_path_and_navigates_with_enter() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-omnibox-display");
    let sub = fixture.root.join("sub").to_string_lossy().into_owned();

    // 点击路径进入编辑：显示 ~ 开头的完整路径，而不是只有当前目录名。
    open_omnibox(&mut harness);
    assert_eq!(
        harness
            .get(Role::TextInput, "Click to edit path")
            .node
            .value(),
        Some("~")
    );

    // 输入相对路径回车跳转；编辑态不再出现建议下拉。
    harness.type_text("sub");
    assert!(harness.find(Role::Button, "sub").is_none());
    harness.key(Key::Enter);
    wait_for(&mut harness, "navigated to sub", |harness| {
        harness.app.current_path() == sub && harness.find(Role::Label, "child.txt").is_some()
    });
    assert!(harness
        .find(Role::TextInput, "Click to edit path")
        .is_none());

    // 进入子目录后点当前层「sub」再次编辑，显示 ~/sub。
    harness.click(Role::Label, "sub");
    wait_for(&mut harness, "omnibox reopened", |harness| {
        harness
            .find(Role::TextInput, "Click to edit path")
            .is_some()
    });
    assert_eq!(
        harness
            .get(Role::TextInput, "Click to edit path")
            .node
            .value(),
        Some("~/sub")
    );
    harness.key(Key::Escape);
    wait_for(&mut harness, "omnibox closed by escape", |harness| {
        harness
            .find(Role::TextInput, "Click to edit path")
            .is_none()
    });
}

#[test]
fn omnibox_closes_on_outside_click_and_breadcrumb_layers_navigate() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (fixture, mut harness) = setup("s6-omnibox-outside");
    let sub = fixture.root.join("sub").to_string_lossy().into_owned();
    let nested = fixture.root.join("sub").join("nested");
    let nested_text = nested.to_string_lossy().into_owned();
    std::fs::create_dir_all(&nested).unwrap();

    // 编辑态不弹建议列表；点空白或别处（文件行）就收起，不需要按 Esc。
    open_omnibox(&mut harness);
    harness.type_text("Settings");
    assert!(harness.find(Role::Button, "Settings").is_none());
    harness.click(Role::Label, "alpha.txt");
    wait_for(&mut harness, "omnibox closed on outside click", |harness| {
        harness
            .find(Role::TextInput, "Click to edit path")
            .is_none()
    });

    // 路径每一层分开显示；点上层「sub」跳回该层，不会顺带进入编辑态。
    harness.double_click(Role::Label, "sub");
    wait_for(&mut harness, "entered sub", |harness| {
        harness.app.current_path() == sub && harness.find(Role::Label, "nested").is_some()
    });
    // 先单击另一行，隔开上一次双击，避免被测试框架合并成连击。
    harness.click(Role::Label, "child.txt");
    harness.frame();
    harness.double_click(Role::Label, "nested");
    wait_for(&mut harness, "entered nested", |harness| {
        harness.app.current_path() == nested_text
    });
    harness.click(Role::Link, "sub");
    wait_for(&mut harness, "navigated to sub crumb", |harness| {
        harness.app.current_path() == sub
            && harness
                .find(Role::TextInput, "Click to edit path")
                .is_none()
    });

    // 废纸篓页只显示一段「Trash」面包屑。
    let trash = tr0("sidebar.trash");
    wait_for(&mut harness, "sidebar trash link", |harness| {
        harness.find(Role::Link, &trash).is_some()
    });
    harness.click(Role::Link, &trash);
    wait_for(&mut harness, "trash page with single crumb", |harness| {
        harness.app.current_path() == TRASH_PATH
            && harness.find(Role::Label, &tr0("ui.173")).is_some()
    });
}

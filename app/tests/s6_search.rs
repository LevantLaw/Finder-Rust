//! S6b 集成测试：搜索浮层的流式结果、防抖丢弃、方向键与回车、Escape 取消与空状态。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::state::AppEvent;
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
            std::env::temp_dir().join(format!("finder-search-{name}-{}", std::process::id()));
        let db_root =
            std::env::temp_dir().join(format!("finder-search-{name}-db-{}", std::process::id()));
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
    for _ in 0..400 {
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
    std::fs::create_dir_all(fixture.root.join("sub")).unwrap();
    std::fs::write(fixture.root.join("sub/gamma.md"), b"# title").unwrap();
    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1200.0, 800.0), app);
    harness
        .ctx
        .set_keymap(finder_desktop::shortcuts::build_keymap());
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "alpha.txt").is_some()
    });
    (fixture, harness)
}

/// 打开当前目录搜索浮层并输入查询，等待结果出现。
fn search_for(harness: &mut Harness<FinderApp>, query: &str) {
    harness.shortcut(Shortcut::parse("cmd-f").unwrap());
    harness.frame();
    assert!(harness.app.search_is_open(), "search should open on cmd+f");
    harness.type_text(query);
    harness.advance(Duration::from_millis(150));
    wait_for(harness, "search results", |harness| {
        harness.app.search_hit_count() > 0
    });
}

#[test]
fn search_streams_hits_for_query() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-hits");
    search_for(&mut harness, "ext:txt");
    // 结果只包含 txt 文件（两个）。
    for _ in 0..40 {
        harness.frame();
        if harness.app.search_hit_count() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(harness.app.search_hit_count() >= 2);
}

#[test]
fn new_query_cancels_previous_and_keeps_latest() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, harness) = setup("s6b-debounce");
    let mut harness = harness;
    search_for(&mut harness, "ext:txt");
    // 第一次查询完成后 request_id 已清空，不应出现在取消列表里。
    wait_for(&mut harness, "first request finished", |harness| {
        harness.app.search_hit_count() >= 2 && harness.app.search_request_id().is_empty()
    });
    // 模拟旧请求仍在进行，再输入第二个查询：旧编号应被取消并记录。
    harness.app.debug_set_search_request_id("search-inflight");
    harness.key(Key::SelectAll);
    harness.type_text("alpha");
    harness.advance(Duration::from_millis(150));
    wait_for(&mut harness, "second query runs", |harness| {
        harness.app.search_hit_count() == 1 && harness.app.search_request_id().is_empty()
    });
    assert!(harness
        .app
        .cancelled_search_request_ids()
        .iter()
        .any(|id| id == "search-inflight"));
    // 最新查询只匹配 alpha.txt。
    assert!(harness
        .app
        .search_active_hit()
        .is_some_and(|path| path.ends_with("alpha.txt")));
}

#[test]
fn arrow_keys_and_enter_open_active_hit() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-enter");
    search_for(&mut harness, "ext:txt");
    // 两个结果：先按下移到第二项。
    harness.key(Key::Down);
    harness.frame();
    let active_before = harness.app.search_active_hit().expect("an active hit");
    harness.key(Key::Enter);
    harness.frame();
    wait_for(&mut harness, "search closed after enter", |harness| {
        !harness.app.search_is_open()
    });
    // 当前目录即命中文件父目录，应选中该文件。
    let selected = harness.app.selected_paths();
    assert_eq!(selected, vec![active_before]);
}

#[test]
fn escape_closes_and_cancels() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-escape");
    search_for(&mut harness, "ext:txt");
    // 已完成的请求不再取消；模拟一个仍在进行的请求再关闭浮层。
    wait_for(&mut harness, "request finished", |harness| {
        harness.app.search_request_id().is_empty()
    });
    harness.app.debug_set_search_request_id("search-inflight");
    harness.key(Key::Escape);
    harness.frame();
    wait_for(&mut harness, "search closed after escape", |harness| {
        !harness.app.search_is_open()
    });
    assert!(harness
        .app
        .cancelled_search_request_ids()
        .iter()
        .any(|id| id == "search-inflight"));
}

#[test]
fn overlay_has_no_preview_and_filters_are_collapsible() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-layout");
    search_for(&mut harness, "alpha");
    // 浮层不再有右侧预览列：命中文件的内容不会作为预览文字出现。
    harness.advance(Duration::from_millis(400));
    harness.frame();
    assert!(
        harness.find(Role::Label, "hello world").is_none(),
        "overlay preview column should be gone"
    );
    // 五个过滤开关收在折叠的「筛选」区里：默认不显示复选框，展开后才出现。
    let filter = tr0("search.option.pinyin");
    assert!(harness.find(Role::CheckBox, &filter).is_none());
    let filters_title = tr0("search.filters");
    wait_for(&mut harness, "filters section", |harness| {
        harness.find(Role::Button, &filters_title).is_some()
    });
    harness.click(Role::Button, &filters_title);
    wait_for(&mut harness, "filters expanded", |harness| {
        harness.find(Role::CheckBox, &filter).is_some()
    });
    // 输入框独占一行，宽度撑满对话框内容区。
    let inputs = harness.all(Role::TextInput);
    assert_eq!(inputs.len(), 1, "one search input");
    let input = inputs[0].rect();
    assert!(
        input.w > 300.0,
        "search input should span the dialog: {input:?}"
    );
}

#[test]
fn stale_tail_event_does_not_overwrite_hits() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-stale");
    search_for(&mut harness, "ext:txt");
    wait_for(&mut harness, "first results", |harness| {
        harness.app.search_hit_count() >= 2 && harness.app.search_request_id().is_empty()
    });
    let old_op = harness.app.debug_search_op_id();
    let old_request = "search-old".to_owned();
    // 用旧 op_id 注入一条尾部快照：应被丢弃，命中保持不变。
    harness.app.debug_send_event(AppEvent::SearchUpdated {
        op_id: old_op.wrapping_sub(1),
        request_id: old_request.clone(),
        event: contracts::SearchStreamEvent {
            hits: vec![contracts::SearchHit {
                path: "/bogus/stale.txt".into(),
                name: "stale.txt".into(),
                snippet: None,
            }],
            status: contracts::SearchStatus {
                indexed: 0,
                roots: Vec::new(),
                scanning: false,
            },
            has_more: false,
            done: true,
        },
    });
    // 同一 op_id 但过期 request_id 同样丢弃。
    harness.app.debug_send_event(AppEvent::SearchUpdated {
        op_id: old_op,
        request_id: old_request,
        event: contracts::SearchStreamEvent {
            hits: Vec::new(),
            status: contracts::SearchStatus {
                indexed: 0,
                roots: Vec::new(),
                scanning: false,
            },
            has_more: false,
            done: true,
        },
    });
    harness.frame();
    assert!(harness.app.search_hit_count() >= 2);
    assert!(
        harness
            .app
            .search_active_hit()
            .is_some_and(|path| !path.contains("/bogus/")),
        "active hit: {:?}",
        harness.app.search_active_hit()
    );
}

#[test]
fn has_more_renders_truncation_hint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-status");
    search_for(&mut harness, "alpha");
    wait_for(&mut harness, "request finished", |harness| {
        harness.app.search_request_id().is_empty()
    });
    let op_id = harness.app.debug_search_op_id();
    // 模拟一个仍在进行的请求，注入还有更多结果的快照。
    harness.app.debug_set_search_request_id("search-status");
    harness.app.debug_send_event(AppEvent::SearchUpdated {
        op_id,
        request_id: "search-status".into(),
        event: contracts::SearchStreamEvent {
            hits: vec![contracts::SearchHit {
                path: "/status/alpha.txt".into(),
                name: "alpha.txt".into(),
                snippet: None,
            }],
            status: contracts::SearchStatus {
                indexed: 12,
                roots: vec!["/one".into(), "/two".into()],
                scanning: true,
            },
            has_more: true,
            done: false,
        },
    });
    harness.frame();
    assert!(harness.find(Role::Label, &tr0("search.hasMore")).is_some());
}

#[test]
fn empty_query_shows_hint_blank_results() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_fixture, mut harness) = setup("s6b-empty");
    harness.shortcut(Shortcut::parse("cmd-f").unwrap());
    harness.frame();
    // 空查询显示语法提示，不发起搜索。
    assert!(harness.app.search_is_open());
    assert_eq!(harness.app.search_hit_count(), 0);
    harness.frame();
    assert!(harness
        .find(Role::Label, &tr0("search.syntaxHint"))
        .is_some());

    // 输入一个匹配不到的查询，出现空状态。
    harness.type_text("zzzznomatch");
    harness.advance(Duration::from_millis(150));
    // 等待一次非空但无命中的结果落地（loading 结束）。
    for _ in 0..100 {
        harness.frame();
        std::thread::sleep(Duration::from_millis(20));
        if harness.find(Role::Label, &tr0("search.empty")).is_some() {
            return;
        }
    }
    panic!("expected search.empty state");
}

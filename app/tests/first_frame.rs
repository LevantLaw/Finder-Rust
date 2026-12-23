use std::time::Duration;

use cpui::{Appearance, Shortcut};
use cpui_test::{Harness, Role, Setup};
use finder_desktop::i18n::tr0;
use finder_desktop::shortcuts::build_keymap;
use finder_desktop::ui::FinderApp;

fn wait_for<F>(harness: &mut Harness<FinderApp>, what: &str, check: F)
where
    F: Fn(&Harness<FinderApp>) -> bool,
{
    for _ in 0..250 {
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
    panic!("timed out waiting for {what}; labels shown: {labels:?}");
}

#[test]
fn first_frame_renders_and_navigates() {
    let root =
        std::env::temp_dir().join(format!("finder-desktop-first-frame-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Desktop")).unwrap();
    std::fs::create_dir_all(root.join("subdir")).unwrap();
    std::fs::create_dir_all(root.join("Downloads")).unwrap();
    // 导航会解析成真实路径；临时目录可能位于 /tmp 符号链接下，先规范化。
    let root = std::fs::canonicalize(&root).unwrap();
    let home_label = root.file_name().unwrap().to_string_lossy().into_owned();
    std::fs::write(root.join("a.txt"), b"a").unwrap();
    std::fs::write(root.join("b.txt"), b"bb").unwrap();
    std::fs::write(root.join("Desktop").join("note.txt"), b"note").unwrap();
    std::fs::write(root.join("subdir").join("child.txt"), b"child").unwrap();
    std::fs::write(root.join("Downloads").join("download.txt"), b"dl").unwrap();

    let previous_home = std::env::var_os("HOME");
    let previous_db = std::env::var_os("FINDER_RUST_DB_PATH");
    let previous_thumbs = std::env::var_os("FINDER_RUST_THUMBNAIL_CACHE");
    let db_root = std::env::temp_dir().join(format!(
        "finder-desktop-first-frame-db-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&db_root);
    std::fs::create_dir_all(&db_root).unwrap();
    std::env::set_var("HOME", &root);
    std::env::set_var("FINDER_RUST_DB_PATH", db_root.join("index.db"));
    std::env::set_var("FINDER_RUST_THUMBNAIL_CACHE", db_root.join("thumbnails"));

    let app = FinderApp::with_language(Some("en"));
    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), app);

    // 默认起始路径是设置里的 ~/Downloads/，首帧打开该目录。
    wait_for(&mut harness, "default start listing", |harness| {
        harness.find(Role::Label, "download.txt").is_some()
    });
    harness.click(Role::Link, &home_label);
    wait_for(&mut harness, "home listing", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
    });

    for link in [
        home_label.as_str(),
        "Desktop",
        "Documents",
        "Downloads",
        "Trash",
    ] {
        assert!(
            harness.find(Role::Link, link).is_some(),
            "sidebar link {link:?} missing"
        );
    }
    assert!(harness.find(Role::Label, "b.txt").is_some());
    assert!(harness.find(Role::Label, "subdir").is_some());
    assert!(harness.find(Role::Label, "Desktop").is_some());
    assert!(harness.find(Role::Label, "5 items").is_some());

    // 双击目录进入子目录。
    harness.double_click(Role::Label, "subdir");
    wait_for(&mut harness, "subdir listing", |harness| {
        harness.find(Role::Label, "child.txt").is_some()
            && harness.find(Role::Label, "a.txt").is_none()
    });
    assert_eq!(
        harness.app.current_path(),
        root.join("subdir").to_string_lossy()
    );

    // 后退返回主目录。
    harness.click(Role::Button, "Back");
    wait_for(&mut harness, "back to home", |harness| {
        harness.find(Role::Label, "a.txt").is_some()
            && harness.find(Role::Label, "child.txt").is_none()
    });

    // 切换排序方向：目录内降序，subdir 排到 Desktop 前面，b.txt 排到 a.txt 前面。
    // 排序方向已合并进「排序与分组」弹层，先打开弹层再点「降序」。
    harness.click(Role::Button, "Sort and group");
    harness.frame();
    harness.click(Role::Button, "Descending");
    harness.frame();
    let subdir_y = harness.get(Role::Label, "subdir").rect().y;
    let desktop_y = harness.get(Role::Label, "Desktop").rect().y;
    let b_y = harness.get(Role::Label, "b.txt").rect().y;
    let a_y = harness.get(Role::Label, "a.txt").rect().y;
    assert!(subdir_y < desktop_y, "subdir should sort before Desktop");
    assert!(b_y < a_y, "b.txt should sort before a.txt");

    // 顶栏不再放主题与语言按钮，改从设置页切换深浅色。
    harness.ctx.set_keymap(build_keymap());
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    wait_for(&mut harness, "settings open", |harness| {
        harness.app.settings_is_open()
    });
    harness.click(Role::Link, &tr0("settings.appearance"));
    harness.frame();
    harness.click(Role::ComboBox, "Theme");
    wait_for(&mut harness, "theme options", |harness| {
        harness.find(Role::ListBoxOption, "Dark").is_some()
    });
    harness.click(Role::ListBoxOption, "Dark");
    harness.frame();
    harness.click(Role::Button, "Apply");
    wait_for(&mut harness, "dark theme", |harness| {
        harness.app.appearance() == Appearance::Dark
    });

    // 切换语言到法语。
    harness.click(Role::Link, &tr0("settings.general"));
    wait_for(&mut harness, "general page", |harness| {
        harness.find(Role::ComboBox, "Display language").is_some()
    });
    harness.click(Role::ComboBox, "Display language");
    wait_for(&mut harness, "language options", |harness| {
        harness.find(Role::ListBoxOption, "Français").is_some()
    });
    harness.click(Role::ListBoxOption, "Français");
    wait_for(&mut harness, "french language", |harness| {
        harness.app.language() == "fr"
    });
    harness.shortcut(Shortcut::parse("cmd-,").unwrap());
    wait_for(&mut harness, "settings closed", |harness| {
        !harness.app.settings_is_open()
    });
    harness.frame();
    assert!(harness.find(Role::Link, &home_label).is_some());
    assert!(harness.find(Role::Label, "5 éléments").is_some());

    drop(harness);
    if let Some(home) = previous_home {
        std::env::set_var("HOME", home);
    }
    if let Some(db) = previous_db {
        std::env::set_var("FINDER_RUST_DB_PATH", db);
    }
    if let Some(thumbs) = previous_thumbs {
        std::env::set_var("FINDER_RUST_THUMBNAIL_CACHE", thumbs);
    } else {
        std::env::remove_var("FINDER_RUST_THUMBNAIL_CACHE");
    }
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&db_root);
}

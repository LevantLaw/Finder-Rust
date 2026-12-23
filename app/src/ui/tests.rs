use super::settings::{can_move_to, default_new_file_name};
use super::tr0;

#[test]
fn builtin_open_with_includes_finder_and_terminal() {
    for bundle_id in [
        "fkfinder.builtin.reveal-in-finder",
        "fkfinder.builtin.open-in-terminal",
        "com.apple.finder",
        "com.apple.Terminal",
    ] {
        assert!(super::is_builtin_open_with(bundle_id), "{bundle_id}");
    }
    assert!(!super::is_builtin_open_with("com.example.app"));
}

#[test]
fn open_with_picker_puts_default_first_and_removes_it_from_the_rest() {
    let app = |bundle_id: &str| crate::info::AppCandidate {
        bundle_id: bundle_id.into(),
        name: bundle_id.into(),
        icon_base64: None,
    };
    let apps = vec![
        app("com.example.a"),
        app("com.example.b"),
        app("com.example.c"),
    ];
    let (default, rest) = super::app_picker::split_default(&apps, Some("com.example.b"));
    assert_eq!(default.map(|a| a.bundle_id.as_str()), Some("com.example.b"));
    let rest_ids: Vec<&str> = rest.iter().map(|a| a.bundle_id.as_str()).collect();
    assert_eq!(rest_ids, vec!["com.example.a", "com.example.c"]);
    let (none, all) = super::app_picker::split_default(&apps, Some("com.example.missing"));
    assert!(none.is_none());
    assert_eq!(all.len(), 3);
}

#[test]
fn open_with_extension_reads_the_suffix_only() {
    assert_eq!(
        super::app_icons::open_with_extension("/tmp/Report.TXT").as_deref(),
        Some("txt")
    );
    assert_eq!(
        super::app_icons::open_with_extension("/tmp/.hidden").as_deref(),
        None
    );
    assert_eq!(super::app_icons::open_with_extension("/tmp/noext"), None);
}

#[test]
fn open_with_action_sets_default_only_with_an_extension_and_option() {
    let always = super::open_with_action(
        vec!["/tmp/a.txt".into()],
        "com.example.app".into(),
        Some("txt"),
        true,
    );
    match always {
        super::PaneAction::OpenWithAlways { extension, .. } => assert_eq!(extension, "txt"),
        other => panic!("expected OpenWithAlways, got {other:?}"),
    }
    let plain = super::open_with_action(
        vec!["/tmp/a.txt".into()],
        "com.example.app".into(),
        Some("txt"),
        false,
    );
    assert!(matches!(plain, super::PaneAction::OpenWith { .. }));
    let no_ext = super::open_with_action(
        vec!["/tmp/noext".into()],
        "com.example.app".into(),
        None,
        true,
    );
    assert!(matches!(no_ext, super::PaneAction::OpenWith { .. }));
}

#[test]
fn open_with_action_maps_finder_and_terminal_to_directory_actions() {
    let paths = vec!["/tmp/a.txt".to_string(), "/tmp/b.txt".to_string()];
    let finder =
        super::open_with_action(paths.clone(), "com.apple.finder".into(), Some("txt"), true);
    assert!(matches!(finder, super::PaneAction::RevealInFinder { .. }));
    let terminal = super::open_with_action(paths, "com.apple.Terminal".into(), Some("txt"), true);
    assert!(matches!(terminal, super::PaneAction::OpenInTerminal { .. }));
}

#[test]
fn can_move_to_excludes_self_parent_and_descendants() {
    let target = "/Users/me/Documents/a.txt".to_string();
    let targets = std::slice::from_ref(&target);
    // 自身、父目录、自身内部都不可作为目标。
    assert!(!can_move_to(targets, &target));
    assert!(!can_move_to(targets, "/Users/me/Documents"));
    let dir = "/Users/me/Documents/folder";
    assert!(!can_move_to(
        &[dir.to_string()],
        "/Users/me/Documents/folder/sub"
    ));
    // 同级的其他目录可以。
    assert!(can_move_to(targets, "/Users/me/Desktop"));
    // 末尾斜杠不影响判定。
    assert!(!can_move_to(targets, "/Users/me/Documents/"));
}

#[test]
fn default_new_file_name_uses_document_kinds() {
    assert_eq!(
        default_new_file_name(".txt"),
        format!("{}.txt", tr0("menu.new.untitled"))
    );
    assert_eq!(
        default_new_file_name(".md"),
        format!("{}.md", tr0("menu.new.untitled"))
    );
    assert_eq!(
        default_new_file_name(".docx"),
        format!("{}.docx", tr0("menu.new.document"))
    );
    assert_eq!(
        default_new_file_name(".xlsx"),
        format!("{}.xlsx", tr0("menu.new.sheet"))
    );
    assert_eq!(
        default_new_file_name(".key"),
        format!("{}.key", tr0("menu.new.slides"))
    );
}

#[test]
fn open_external_paths_navigates_dir_and_reveals_file() {
    let dir = std::env::temp_dir().join(format!("finder-rust-open-ext-{}", std::process::id()));
    let file = dir.join("sample.txt");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&file, "ok").unwrap();
    let canonical_dir = std::fs::canonicalize(&dir).unwrap();

    let mut app = super::FinderApp::with_language(Some("en"));
    assert!(app.open_external_paths(std::slice::from_ref(&dir)));
    assert_eq!(app.window.active().path, canonical_dir.to_string_lossy());
    assert_eq!(app.pending_select, None);

    assert!(app.open_external_paths(std::slice::from_ref(&file)));
    assert_eq!(app.window.active().path, canonical_dir.to_string_lossy());
    assert_eq!(
        app.pending_select.as_deref(),
        Some(file.to_string_lossy().as_ref())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn navigate_resolves_symlink_directory_to_canonical_path() {
    let base = std::env::temp_dir().join(format!("finder-rust-symlink-nav-{}", std::process::id()));
    let real_dir = base.join("real-drive");
    let link_dir = base.join("cloud-link");
    std::fs::create_dir_all(&real_dir).unwrap();
    let _ = std::fs::remove_file(&link_dir);
    std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();
    let canonical_real = std::fs::canonicalize(&real_dir).unwrap();

    let mut app = super::FinderApp::with_language(Some("en"));
    let pool = app.window.active_pool;
    app.navigate(pool, link_dir.to_string_lossy().into_owned());
    assert_eq!(app.window.active().path, canonical_real.to_string_lossy());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn shortcut_tooltips_use_symbols_and_consistent_layout() {
    assert_eq!(super::binding_tooltip("Copy", "cmd+c"), "Copy (⌘ C)");
    assert_eq!(super::binding_tooltip("Up", "cmd+arrowup"), "Up (⌘ ↑)");
    let shortcut = cpui::Shortcut::parse("cmd-shift-.").unwrap();
    assert_eq!(super::format_shortcut_symbols(&shortcut), "⌘ ⇧ .");
    let keymap = super::build_keymap();
    assert_eq!(
        super::command_tooltip(&keymap, "Back", super::Command::Back),
        "Back (⌘ [)"
    );
    assert_eq!(
        super::command_tooltip(&keymap, "Copy", super::Command::Copy),
        "Copy (⌘ C)"
    );
}

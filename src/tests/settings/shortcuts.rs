use std::sync::Arc;

use contracts::{SettingsStore, ShortcutStore};
use settings::shortcuts::{normalize_binding, ShortcutManager};
use settings::SqliteSettings;

fn manager() -> (Arc<SqliteSettings>, ShortcutManager) {
    let store: Arc<SqliteSettings> = Arc::new(SqliteSettings::open_in_memory().unwrap());
    let manager = ShortcutManager::new(store.clone());
    (store, manager)
}

#[test]
fn normalize_binding_orders_modifiers_and_validates() {
    assert_eq!(normalize_binding("Shift+Cmd+N").unwrap(), "cmd+shift+n");
    assert_eq!(normalize_binding("alt + cmd + [").unwrap(), "cmd+alt+[");
    assert!(normalize_binding("k").unwrap_err().contains("Cmd"));
    assert!(normalize_binding("cmd+shift").unwrap_err().contains("主键"));
    assert!(normalize_binding("cmd+escape").unwrap_err().contains("Esc"));
    assert_eq!(normalize_binding("Shift+Cmd+.").unwrap(), "cmd+shift+.");
    assert_eq!(normalize_binding("Shift+Cmd+>").unwrap(), "cmd+shift+.");
    assert_eq!(normalize_binding("cmd+=").unwrap(), "cmd+=");
}

#[test]
fn default_definitions_cover_expected_actions_without_conflicts() {
    let (_, manager) = manager();
    let list = manager.list_shortcuts().unwrap();
    for id in [
        "search.page",
        "search.global",
        "nav.path",
        "nav.home",
        "file.copyPath",
        "file.newFolder",
        "view.preview",
        "view.toggleHidden",
        "view.tree",
        "view.column",
        "view.gallery",
        "app.settings",
        "window.close",
        "window.fullscreen",
    ] {
        assert!(list.iter().any(|s| s.id == id), "缺少快捷键 {id}");
    }
    let toggle_hidden = list.iter().find(|s| s.id == "view.toggleHidden").unwrap();
    assert_eq!(toggle_hidden.label, "切换隐藏文件");
    assert_eq!(toggle_hidden.binding, "cmd+shift+.");
    assert_eq!(toggle_hidden.group, "视图");
    assert!(toggle_hidden.editable);
    let close_window = list.iter().find(|s| s.id == "window.close").unwrap();
    assert_eq!(close_window.label, "关闭窗口");
    assert_eq!(close_window.binding, "cmd+w");
    assert_eq!(close_window.group, "窗口");
    assert!(close_window.editable);
    assert!(!list.iter().any(|s| s.id.starts_with("tab.")
        || s.id.starts_with("fixed.nextTab")
        || s.id.starts_with("fixed.previousTab")));
    let mut bindings: Vec<&str> = list.iter().map(|s| s.binding.as_str()).collect();
    bindings.sort_unstable();
    bindings.dedup();
    assert_eq!(bindings.len(), list.len(), "默认快捷键存在重复组合");
}

#[test]
fn set_shortcut_persists_rejects_conflicts_and_reserved() {
    let (store, manager) = manager();
    let list = manager.list_shortcuts().unwrap();
    let back = list.iter().find(|s| s.id == "nav.back").unwrap();
    assert_eq!(back.binding, "cmd+[");

    // 冲突：把 nav.back 改成 nav.forward 的默认键。
    let err = manager.set_shortcut("nav.back", "cmd+]").unwrap_err();
    assert!(err.message.contains("前进"), "{}", err.message);

    // 系统保留组合。
    assert!(manager.set_shortcut("nav.back", "cmd+tab").is_err());
    assert!(manager.set_shortcut("nav.back", "cmd+space").is_err());
    // 不存在的命令。
    assert!(manager.set_shortcut("nope", "cmd+j").is_err());

    let updated = manager.set_shortcut("nav.back", "shift+cmd+j").unwrap();
    let back = updated.iter().find(|s| s.id == "nav.back").unwrap();
    assert_eq!(back.binding, "cmd+shift+j");

    // 换一个实例（模拟重启）仍能读到覆盖值。
    let reloaded = ShortcutManager::new(store.clone());
    let back = reloaded
        .list_shortcuts()
        .unwrap()
        .into_iter()
        .find(|s| s.id == "nav.back")
        .unwrap();
    assert_eq!(back.binding, "cmd+shift+j");

    let reset = reloaded.reset_shortcut("nav.back").unwrap();
    assert_eq!(
        reset.iter().find(|s| s.id == "nav.back").unwrap().binding,
        "cmd+["
    );
    reloaded.set_shortcut("nav.back", "cmd+j").unwrap();
    let all = reloaded.reset_all_shortcuts().unwrap();
    assert!(all.iter().all(|s| s.binding == s.default_binding));
}

#[test]
fn pascal_case_overrides_are_migrated() {
    let (store, manager) = manager();
    // 对象格式：Modifiers 位掩码 8=Meta、4=Shift，Key 为按键名。
    store
        .set_setting(
            "shortcut_bindings_v1",
            r#"{"nav.back":{"Key":"J","Modifiers":12}}"#,
        )
        .unwrap();
    let back = manager
        .list_shortcuts()
        .unwrap()
        .into_iter()
        .find(|s| s.id == "nav.back")
        .unwrap();
    assert_eq!(back.binding, "cmd+shift+j");
}

#[test]
fn default_aliases_apply_and_clear_after_override() {
    let (_, manager) = manager();
    let list = manager.list_shortcuts().unwrap();
    let forward = list.iter().find(|s| s.id == "nav.forward").unwrap();
    assert_eq!(forward.binding, "cmd+]");
    assert!(forward.aliases.iter().any(|a| a == "cmd+arrowright"));
    assert!(forward.aliases.iter().any(|a| a == "ctrl+]"));
    let zoom_in = list.iter().find(|s| s.id == "view.zoomIn").unwrap();
    assert!(zoom_in.aliases.iter().any(|a| a == "cmd+shift+="));

    // 与别的命令的别名冲突时拒绝。
    assert!(manager.set_shortcut("nav.back", "cmd+arrowright").is_err());

    // 覆盖主绑定后别名不再生效。
    let updated = manager.set_shortcut("nav.forward", "cmd+j").unwrap();
    let forward = updated.iter().find(|s| s.id == "nav.forward").unwrap();
    assert_eq!(forward.binding, "cmd+j");
    assert!(forward.aliases.is_empty());
}

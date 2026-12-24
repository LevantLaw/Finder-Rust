//! 用 `logic::shortcuts` 的旧绑定表构建 CPUI `Keymap` 与动作枚举。

use std::collections::{BTreeMap, HashSet};

use cpui::{Keymap, Shortcut};

use crate::logic::shortcuts::{build_shortcuts, parse_binding};

cpui::actions! {
    /// 文件浏览器常用动作。
    pub enum Command {
        Back = "nav.back",
        Forward = "nav.forward",
        Up = "nav.up",
        Home = "nav.home",
        Refresh = "nav.refresh",
        FocusPath = "nav.path",
        ViewGrid = "view.grid",
        ViewList = "view.list",
        ViewTree = "view.tree",
        ViewColumns = "view.column",
        ViewGallery = "view.gallery",
        SortName = "sort.name",
        SortSize = "sort.size",
        SortModified = "sort.modified",
        ToggleSortDirection = "sort.toggle",
        ToggleHidden = "view.toggleHidden",
        ZoomIn = "view.zoomIn",
        ZoomOut = "view.zoomOut",
        Settings = "app.settings",
        ToggleTheme = "app.toggleTheme",
        ToggleLanguage = "app.toggleLanguage",
        Copy = "file.copy",
        Cut = "file.cut",
        Paste = "file.paste",
        SelectAll = "file.selectAll",
        Open = "file.open",
        NewFile = "file.new",
        NewFolder = "file.newFolder",
        CopyPath = "file.copyPath",
        Delete = "file.delete",
        DeletePermanent = "file.deletePermanent",
        Rename = "file.rename",
        Undo = "file.undo",
        Redo = "file.redo",
        BatchRename = "file.batchRename",
        TogglePreview = "view.preview",
        QuickLook = "fixed.preview",
        ToggleInfo = "file.info",
        GetInfo = "file.info",
        NewWindow = "app.newWindow",
        CloseWindow = "window.close",
        ToggleFullscreen = "window.fullscreen",
        Search = "search.page",
        Escape = "fixed.escape",
        RevealInFinder = "ui.runtime.086",
        OpenInTerminal = "ui.584",
        ContextQuickLook = "p2.contextQuicklook",
    }
}

/// 把 `logic::shortcuts` 的 id 映射到 CPUI 动作；未覆盖的 id 返回 None。
pub fn action_for_id(id: &str) -> Option<Command> {
    Some(match id {
        "nav.back" => Command::Back,
        "nav.forward" => Command::Forward,
        "nav.up" => Command::Up,
        "nav.home" => Command::Home,
        "nav.refresh" => Command::Refresh,
        "nav.path" => Command::FocusPath,
        "view.grid" => Command::ViewGrid,
        "view.list" => Command::ViewList,
        "view.tree" => Command::ViewTree,
        "view.column" => Command::ViewColumns,
        "view.gallery" => Command::ViewGallery,
        "sort.name" => Command::SortName,
        "sort.size" => Command::SortSize,
        "sort.modified" => Command::SortModified,
        "sort.toggle" => Command::ToggleSortDirection,
        "view.toggleHidden" => Command::ToggleHidden,
        "view.zoomIn" => Command::ZoomIn,
        "view.zoomOut" => Command::ZoomOut,
        "app.settings" => Command::Settings,
        "file.copy" => Command::Copy,
        "file.cut" => Command::Cut,
        "file.paste" => Command::Paste,
        "file.selectAll" => Command::SelectAll,
        "file.open" => Command::Open,
        "file.new" => Command::NewFile,
        "file.newFolder" => Command::NewFolder,
        "file.copyPath" => Command::CopyPath,
        "file.delete" | "fixed.delete" => Command::Delete,
        "file.deletePermanent" => Command::DeletePermanent,
        "file.rename" | "fixed.rename" => Command::Rename,
        "file.undo" => Command::Undo,
        "file.redo" => Command::Redo,
        "file.batchRename" => Command::BatchRename,
        "view.preview" => Command::TogglePreview,
        "fixed.preview" => Command::QuickLook,
        "fixed.up" => Command::Up,
        "file.info" => Command::ToggleInfo,
        "app.newWindow" => Command::NewWindow,
        "window.close" => Command::CloseWindow,
        "window.fullscreen" => Command::ToggleFullscreen,
        "search.page" => Command::Search,
        "ui.runtime.086" => Command::RevealInFinder,
        "ui.584" => Command::OpenInTerminal,
        "p2.contextQuicklook" => Command::ContextQuickLook,
        _ => return None,
    })
}

/// 把旧绑定（`cmd+arrowup`、`cmd+-` 等）转成 CPUI `Shortcut::parse` 接受的形式。
pub fn to_cpui_binding(binding: &str) -> Option<String> {
    let parts = parse_binding(binding);
    let key = match parts.key.as_str() {
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "" => return None,
        other => other,
    };
    let mut mods = Vec::new();
    if parts.cmd {
        mods.push("cmd");
    }
    if parts.ctrl {
        mods.push("ctrl");
    }
    if parts.alt {
        mods.push("alt");
    }
    if parts.shift {
        mods.push("shift");
    }
    let text = if key == "-" {
        if mods.is_empty() {
            "-".to_owned()
        } else {
            format!("{}--", mods.join("-"))
        }
    } else if mods.is_empty() {
        key.to_owned()
    } else {
        format!("{}-{}", mods.join("-"), key)
    };
    Shortcut::parse(&text).map(|_| text)
}

/// 从默认绑定与别名构建 Keymap，跳过未覆盖动作、不可解析或重复的键。
pub fn build_keymap() -> Keymap {
    build_keymap_with(&BTreeMap::new())
}

/// 同 [`build_keymap`]，但用 `overrides`（命令 id → 绑定串）替换对应命令的默认绑定；
/// 覆盖后的命令不再附带默认别名。未映射 id、无法转换或重复的键跳过（先到先得）。
pub fn build_keymap_with(overrides: &BTreeMap<String, String>) -> Keymap {
    let mut keymap = Keymap::new();
    let mut used: HashSet<Shortcut> = HashSet::new();
    for shortcut in build_shortcuts(overrides) {
        let Some(action) = action_for_id(&shortcut.id) else {
            continue;
        };
        for binding in std::iter::once(&shortcut.binding).chain(shortcut.aliases.iter()) {
            let Some(text) = to_cpui_binding(binding) else {
                continue;
            };
            let Some(parsed) = Shortcut::parse(&text) else {
                continue;
            };
            if used.insert(parsed) {
                keymap = keymap.bind(&text, action);
            }
        }
    }
    keymap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_bindings_convert_to_cpui_shortcuts() {
        assert_eq!(to_cpui_binding("cmd+arrowup").as_deref(), Some("cmd-up"));
        assert_eq!(
            to_cpui_binding("cmd+arrowright").as_deref(),
            Some("cmd-right")
        );
        assert_eq!(to_cpui_binding("cmd+-").as_deref(), Some("cmd--"));
        assert_eq!(to_cpui_binding("cmd+=").as_deref(), Some("cmd-="));
        assert_eq!(
            to_cpui_binding("cmd+shift+.").as_deref(),
            Some("cmd-shift-.")
        );
        assert_eq!(to_cpui_binding("enter").as_deref(), Some("enter"));

        let keymap = build_keymap();
        assert_eq!(keymap.keys(Command::Back).next(), Shortcut::parse("cmd-["));
        assert!(keymap
            .keys(Command::Up)
            .any(|shortcut| shortcut == Shortcut::parse("cmd-up").unwrap()));
        assert!(keymap
            .keys(Command::ZoomOut)
            .any(|shortcut| shortcut == Shortcut::parse("cmd--").unwrap()));
        assert!(keymap
            .keys(Command::ToggleHidden)
            .any(|shortcut| shortcut == Shortcut::parse("cmd-shift-.").unwrap()));
        assert!(keymap
            .keys(Command::FocusPath)
            .any(|shortcut| shortcut == Shortcut::parse("cmd-l").unwrap()));
        assert!(keymap
            .keys(Command::ViewGallery)
            .any(|shortcut| shortcut == Shortcut::parse("cmd-5").unwrap()));
        assert!(keymap
            .keys(Command::Settings)
            .any(|shortcut| shortcut == Shortcut::parse("cmd-,").unwrap()));
    }

    #[test]
    fn build_keymap_with_prefers_overrides_and_skips_invalid() {
        let mut overrides = BTreeMap::new();
        // 覆盖值优先于默认绑定，且不再保留默认别名。
        overrides.insert("search.page".into(), "cmd+shift+j".into());
        overrides.insert("file.copy".into(), "cmd+shift+c".into());
        // 未知 id、无法解析的绑定与重复绑定都被跳过。
        overrides.insert("no.such.command".into(), "cmd+shift+z".into());
        overrides.insert("nav.refresh".into(), "cmd+".into());
        // 与 file.copy 的默认别名 ctrl+shift+p（view.preview）冲突：先出现的保留。
        overrides.insert("view.preview".into(), "ctrl+shift+p".into());

        let keymap = build_keymap_with(&overrides);
        let search: Vec<_> = keymap.keys(Command::Search).collect();
        assert_eq!(search, vec![Shortcut::parse("cmd-shift-j").unwrap()]);
        assert!(keymap
            .keys(Command::Search)
            .all(|s| s != Shortcut::parse("cmd-f").unwrap()));
        assert!(keymap
            .keys(Command::Copy)
            .any(|s| s == Shortcut::parse("cmd-shift-c").unwrap()));
        // 覆盖 search.page 不影响其它默认项。
        assert!(keymap
            .keys(Command::Settings)
            .any(|s| s == Shortcut::parse("cmd-,").unwrap()));
        // nav.refresh 的非法覆盖被跳过；默认 cmd+r 仍被别处占用时不重复绑定。
        assert!(keymap
            .keys(Command::Refresh)
            .all(|s| s != Shortcut::parse("cmd-").unwrap()));
        // 默认绑定仍有效。
        let defaults = build_keymap_with(&BTreeMap::new());
        assert!(defaults
            .keys(Command::FocusPath)
            .any(|s| s == Shortcut::parse("cmd-l").unwrap()));
    }
}

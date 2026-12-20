//! 快捷键纯逻辑：绑定串解析、键盘事件匹配、展示格式化、录制、快捷键表、别名与冲突检查。
//! 对应 `apps/src/lib/shortcuts.ts` 与 `src/settings/shortcuts.rs` 中的纯逻辑部分；
//! 设置库读写与持久化由后端设置层负责，这里不重复实现。

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutEvent {
    pub meta_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub shift_key: bool,
    pub key: String,
    pub code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutBindingParts {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

pub fn parse_binding(binding: &str) -> ShortcutBindingParts {
    let mut parts: Vec<String> = binding
        .to_lowercase()
        .split('+')
        .map(str::to_owned)
        .collect();
    let key = parts.pop().unwrap_or_default();
    let has = |name: &str| parts.iter().any(|part| part == name);
    ShortcutBindingParts {
        cmd: has("cmd"),
        ctrl: has("ctrl"),
        alt: has("alt"),
        shift: has("shift"),
        key,
    }
}

pub fn normalize_event_key(key: &str, code: Option<&str>) -> String {
    // 布局差异下 Shift+句号的 key 可能是 ">"、"。" 等，用物理键位兜底。
    if code == Some("Period") {
        return ".".to_owned();
    }
    match key {
        " " => "space".to_owned(),
        "ArrowUp" => "arrowup".to_owned(),
        "ArrowDown" => "arrowdown".to_owned(),
        "ArrowLeft" => "arrowleft".to_owned(),
        "ArrowRight" => "arrowright".to_owned(),
        "Backspace" => "backspace".to_owned(),
        "Delete" => "delete".to_owned(),
        "Enter" => "enter".to_owned(),
        "Tab" => "tab".to_owned(),
        "Escape" => "escape".to_owned(),
        ">" | "。" => ".".to_owned(),
        "+" => "=".to_owned(),
        other => other.to_lowercase(),
    }
}

/// 按设置库里保存的绑定串匹配键盘事件（修饰键需完全一致）。
pub fn matches_shortcut(e: &ShortcutEvent, binding: Option<&str>) -> bool {
    let Some(binding) = binding else {
        return false;
    };
    if binding.is_empty() {
        return false;
    }
    let parsed = parse_binding(binding);
    if e.meta_key != parsed.cmd
        || e.ctrl_key != parsed.ctrl
        || e.alt_key != parsed.alt
        || e.shift_key != parsed.shift
    {
        return false;
    }
    normalize_event_key(&e.key, e.code.as_deref()) == parsed.key
}

/// 主绑定或任一别名命中即算匹配。
pub fn matches_any_shortcut<S: AsRef<str>>(
    e: &ShortcutEvent,
    binding: Option<&str>,
    aliases: &[S],
) -> bool {
    if matches_shortcut(e, binding) {
        return true;
    }
    aliases
        .iter()
        .any(|alias| matches_shortcut(e, Some(alias.as_ref())))
}

fn modifier_label(modifier: &str) -> Option<&'static str> {
    match modifier {
        "cmd" => Some("⌘"),
        "ctrl" => Some("⌃"),
        "alt" => Some("⌥"),
        "shift" => Some("⇧"),
        _ => None,
    }
}

fn key_label(key: &str) -> String {
    match key {
        "arrowup" => "↑".to_owned(),
        "arrowdown" => "↓".to_owned(),
        "arrowleft" => "←".to_owned(),
        "arrowright" => "→".to_owned(),
        "space" => "Space".to_owned(),
        "enter" => "Enter".to_owned(),
        "backspace" => "⌫".to_owned(),
        "delete" => "⌦".to_owned(),
        "tab" => "Tab".to_owned(),
        "escape" => "Esc".to_owned(),
        other if other.chars().count() == 1 => other.to_uppercase(),
        other => other.to_owned(),
    }
}

/// 把绑定串转成设置页展示格式，例如 cmd+ctrl+k → ⌘+⌃+K。
pub fn format_binding_display(binding: &str) -> String {
    if binding.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = binding
        .to_lowercase()
        .split('+')
        .map(str::to_owned)
        .collect();
    let key = parts.pop().unwrap_or_default();
    let mut labels: Vec<String> = Vec::new();
    for modifier in ["cmd", "ctrl", "alt", "shift"] {
        if parts.iter().any(|part| part == modifier) {
            if let Some(label) = modifier_label(modifier) {
                labels.push(label.to_owned());
            }
        }
    }
    let key_text = key_label(&key);
    if !key_text.is_empty() {
        labels.push(key_text);
    }
    labels.join("+")
}

fn is_modifier_key(key: &str) -> bool {
    matches!(
        key,
        "Meta" | "Control" | "Alt" | "Shift" | "OS" | "AltGraph"
    )
}

/// 把快捷键录制时的键盘事件转成绑定串；只按下修饰键时返回 None。
pub fn binding_from_key_event(event: &ShortcutEvent) -> Option<String> {
    if event.key.is_empty()
        || is_modifier_key(&event.key)
        || event.key == "Dead"
        || event.key == "Unidentified"
    {
        return None;
    }
    let key = normalize_event_key(&event.key, event.code.as_deref());
    if key.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if event.meta_key {
        parts.push("cmd".to_owned());
    }
    if event.ctrl_key {
        parts.push("ctrl".to_owned());
    }
    if event.alt_key {
        parts.push("alt".to_owned());
    }
    if event.shift_key {
        parts.push("shift".to_owned());
    }
    parts.push(key);
    Some(parts.join("+"))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInputTarget {
    pub tag_name: Option<String>,
    pub is_content_editable: bool,
}

/// 输入框、文本域、下拉框或可编辑区域聚焦时不触发文件快捷键。
pub fn is_text_input_target(target: Option<&TextInputTarget>) -> bool {
    let Some(target) = target else {
        return false;
    };
    let tag = target
        .tag_name
        .as_deref()
        .map(str::to_uppercase)
        .unwrap_or_default();
    tag == "INPUT" || tag == "TEXTAREA" || tag == "SELECT" || target.is_content_editable
}

// ---- 快捷键表、别名与冲突检查（源自 src/settings/shortcuts.rs，不包含存储） ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutDefinition {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub default_binding: &'static str,
    pub editable: bool,
}

pub const SHORTCUT_DEFINITIONS: &[ShortcutDefinition] = &[
    ShortcutDefinition {
        id: "search.page",
        label: "页面搜索",
        group: "搜索",
        default_binding: "cmd+f",
        editable: true,
    },
    ShortcutDefinition {
        id: "search.global",
        label: "全局搜索",
        group: "搜索",
        default_binding: "cmd+k",
        editable: true,
    },
    ShortcutDefinition {
        id: "nav.path",
        label: "编辑路径",
        group: "导航",
        default_binding: "cmd+l",
        editable: true,
    },
    ShortcutDefinition {
        id: "nav.home",
        label: "回到工作台",
        group: "导航",
        default_binding: "cmd+shift+h",
        editable: true,
    },
    ShortcutDefinition {
        id: "nav.up",
        label: "上级目录",
        group: "导航",
        default_binding: "cmd+arrowup",
        editable: true,
    },
    ShortcutDefinition {
        id: "nav.back",
        label: "返回",
        group: "导航",
        default_binding: "cmd+[",
        editable: true,
    },
    ShortcutDefinition {
        id: "nav.forward",
        label: "前进",
        group: "导航",
        default_binding: "cmd+]",
        editable: true,
    },
    ShortcutDefinition {
        id: "nav.refresh",
        label: "刷新",
        group: "导航",
        default_binding: "cmd+r",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.copy",
        label: "复制",
        group: "文件操作",
        default_binding: "cmd+c",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.cut",
        label: "剪切",
        group: "文件操作",
        default_binding: "cmd+x",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.paste",
        label: "粘贴",
        group: "文件操作",
        default_binding: "cmd+v",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.selectAll",
        label: "全选",
        group: "文件操作",
        default_binding: "cmd+a",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.open",
        label: "打开",
        group: "文件操作",
        default_binding: "cmd+o",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.info",
        label: "显示简介",
        group: "文件操作",
        default_binding: "cmd+i",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.new",
        label: "新建文本文件",
        group: "文件操作",
        default_binding: "cmd+alt+n",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.newFolder",
        label: "新建文件夹",
        group: "文件操作",
        default_binding: "cmd+shift+n",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.batchRename",
        label: "批量重命名",
        group: "文件操作",
        default_binding: "cmd+shift+r",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.copyPath",
        label: "复制路径",
        group: "文件操作",
        default_binding: "cmd+shift+c",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.delete",
        label: "移到废纸篓",
        group: "文件操作",
        default_binding: "cmd+backspace",
        editable: true,
    },
    ShortcutDefinition {
        id: "file.undo",
        label: "撤销文件操作",
        group: "文件操作",
        default_binding: "cmd+z",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.preview",
        label: "切换预览面板",
        group: "文件操作",
        default_binding: "cmd+shift+p",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.grid",
        label: "图标视图",
        group: "视图",
        default_binding: "cmd+1",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.list",
        label: "列表视图",
        group: "视图",
        default_binding: "cmd+2",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.tree",
        label: "树形列表",
        group: "视图",
        default_binding: "cmd+3",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.column",
        label: "分栏视图",
        group: "视图",
        default_binding: "cmd+4",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.gallery",
        label: "画廊视图",
        group: "视图",
        default_binding: "cmd+5",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.toggleHidden",
        label: "切换隐藏文件",
        group: "视图",
        default_binding: "cmd+shift+.",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.zoomIn",
        label: "放大视图",
        group: "视图",
        default_binding: "cmd+=",
        editable: true,
    },
    ShortcutDefinition {
        id: "view.zoomOut",
        label: "缩小视图",
        group: "视图",
        default_binding: "cmd+-",
        editable: true,
    },
    ShortcutDefinition {
        id: "app.settings",
        label: "打开设置",
        group: "应用",
        default_binding: "cmd+,",
        editable: true,
    },
    ShortcutDefinition {
        id: "app.newWindow",
        label: "新建窗口",
        group: "应用",
        default_binding: "cmd+n",
        editable: true,
    },
    ShortcutDefinition {
        id: "window.close",
        label: "关闭窗口",
        group: "窗口",
        default_binding: "cmd+w",
        editable: true,
    },
    ShortcutDefinition {
        id: "window.fullscreen",
        label: "切换全屏",
        group: "窗口",
        default_binding: "cmd+ctrl+f",
        editable: true,
    },
    ShortcutDefinition {
        id: "fixed.rename",
        label: "重命名",
        group: "固定操作",
        default_binding: "enter",
        editable: false,
    },
    ShortcutDefinition {
        id: "fixed.preview",
        label: "预览文件",
        group: "固定操作",
        default_binding: "space",
        editable: false,
    },
    ShortcutDefinition {
        id: "fixed.delete",
        label: "移到废纸篓",
        group: "固定操作",
        default_binding: "delete",
        editable: false,
    },
    ShortcutDefinition {
        id: "fixed.up",
        label: "上级目录",
        group: "固定操作",
        default_binding: "backspace",
        editable: false,
    },
    ShortcutDefinition {
        id: "fixed.escape",
        label: "关闭弹层／取消",
        group: "固定操作",
        default_binding: "escape",
        editable: false,
    },
];

/// 导航与文件命令附带的别名：Ctrl 变体，以及前进的 ⌘→、全局搜索的 ⇧⌘F、放大的 ⇧⌘=。
pub fn default_aliases(id: &str) -> &'static [&'static str] {
    match id {
        "search.global" => &["cmd+shift+f"],
        "nav.home" => &["ctrl+shift+h"],
        "nav.up" => &["ctrl+arrowup"],
        "nav.back" => &["ctrl+["],
        "nav.forward" => &["ctrl+]", "cmd+arrowright"],
        "nav.refresh" => &["ctrl+r"],
        "file.copy" => &["ctrl+c"],
        "file.cut" => &["ctrl+x"],
        "file.paste" => &["ctrl+v"],
        "file.selectAll" => &["ctrl+a"],
        "file.open" => &["ctrl+o"],
        "file.info" => &["ctrl+i"],
        "file.new" => &["ctrl+alt+n"],
        "file.newFolder" => &["ctrl+shift+n"],
        "file.batchRename" => &["ctrl+shift+r"],
        "file.copyPath" => &["ctrl+shift+c"],
        "file.delete" => &["ctrl+backspace"],
        "view.preview" => &["ctrl+shift+p"],
        "view.zoomIn" => &["cmd+shift+="],
        _ => &[],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub id: String,
    pub label: String,
    pub group: String,
    pub default_binding: String,
    pub binding: String,
    pub aliases: Vec<String>,
    pub editable: bool,
}

/// 根据覆盖表构造完整快捷键列表；被覆盖的命令不再附带默认别名。
pub fn build_shortcuts(overrides: &BTreeMap<String, String>) -> Vec<Shortcut> {
    SHORTCUT_DEFINITIONS
        .iter()
        .map(|def| {
            let (binding, aliases) = match overrides.get(def.id) {
                Some(override_binding) => (override_binding.clone(), Vec::new()),
                None => (
                    def.default_binding.to_owned(),
                    default_aliases(def.id)
                        .iter()
                        .map(|alias| (*alias).to_owned())
                        .collect(),
                ),
            };
            Shortcut {
                id: def.id.to_owned(),
                label: def.label.to_owned(),
                group: def.group.to_owned(),
                default_binding: def.default_binding.to_owned(),
                binding,
                aliases,
                editable: def.editable,
            }
        })
        .collect()
}

/// 规范化组合串：修饰键顺序固定为 cmd、ctrl、alt、shift，键名小写。
pub fn normalize_binding(input: &str) -> Result<String, String> {
    let mut cmd = false;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut key: Option<String> = None;
    for raw in input.split('+') {
        let token = raw.trim().to_lowercase();
        if token.is_empty() {
            continue;
        }
        match token.as_str() {
            "cmd" | "command" | "meta" | "super" | "⌘" => cmd = true,
            "ctrl" | "control" | "⌃" => ctrl = true,
            "alt" | "option" | "opt" | "⌥" => alt = true,
            "shift" | "⇧" => shift = true,
            other => {
                if key.is_some() {
                    return Err("只能包含一个主键".into());
                }
                key = Some(match other {
                    ">" | "。" => ".".to_owned(),
                    _ => other.to_owned(),
                });
            }
        }
    }
    let Some(key) = key else {
        return Err("请按下一个主键".into());
    };
    if key == "escape" || key == "esc" {
        return Err("Esc 用于取消录制".into());
    }
    if !cmd {
        return Err("组合必须包含 Cmd".into());
    }
    let mut parts = Vec::new();
    if cmd {
        parts.push("cmd");
    }
    if ctrl {
        parts.push("ctrl");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    parts.push(&key);
    Ok(parts.join("+"))
}

/// 系统保留组合（规范化后的绑定串）。
pub fn is_system_reserved(binding: &str) -> bool {
    let mut parts: Vec<&str> = binding.split('+').collect();
    let Some(key) = parts.pop() else {
        return false;
    };
    let mut canonical: Vec<&str> = Vec::new();
    for modifier in ["cmd", "ctrl", "alt", "shift"] {
        if parts.contains(&modifier) {
            canonical.push(modifier);
        }
    }
    let mods = canonical.join("+");
    match key {
        "tab" => matches!(mods.as_str(), "cmd" | "cmd+shift"),
        "space" => matches!(mods.as_str(), "cmd" | "cmd+ctrl" | "cmd+alt"),
        "q" => matches!(mods.as_str(), "cmd+ctrl" | "cmd+shift" | "cmd+alt+shift"),
        "d" => mods == "cmd+alt",
        "escape" | "esc" => mods == "cmd+alt",
        "3" | "4" | "5" | "6" => matches!(mods.as_str(), "cmd+shift" | "cmd+ctrl+shift"),
        "`" => matches!(mods.as_str(), "cmd" | "cmd+shift"),
        _ => false,
    }
}

/// 两条快捷键的主绑定或别名是否互相占用同一个组合。
pub fn shortcuts_conflict(a: &Shortcut, b: &Shortcut) -> bool {
    a.binding == b.binding
        || a.aliases.iter().any(|alias| alias == &b.binding)
        || b.aliases.iter().any(|alias| alias == &a.binding)
}

/// 检查把 id 绑定到 normalized_binding 时是否与其他命令冲突（含别名）。
pub fn find_conflict<'a>(
    shortcuts: &'a [Shortcut],
    id: &str,
    normalized_binding: &str,
) -> Option<&'a Shortcut> {
    shortcuts.iter().find(|shortcut| {
        shortcut.id != id
            && (shortcut.binding == normalized_binding
                || shortcut
                    .aliases
                    .iter()
                    .any(|alias| alias == normalized_binding))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(key: &str) -> ShortcutEvent {
        ShortcutEvent {
            meta_key: false,
            ctrl_key: false,
            alt_key: false,
            shift_key: false,
            key: key.to_owned(),
            code: None,
        }
    }

    fn meta(key: &str) -> ShortcutEvent {
        ShortcutEvent {
            meta_key: true,
            ..event(key)
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn parse_binding_and_normalize_event_key() {
        assert_eq!(
            parse_binding("cmd+shift+="),
            ShortcutBindingParts {
                cmd: true,
                ctrl: false,
                alt: false,
                shift: true,
                key: "=".to_owned(),
            }
        );
        assert_eq!(normalize_event_key(" ", None), "space");
        assert_eq!(normalize_event_key("Backspace", None), "backspace");
        assert_eq!(normalize_event_key("Delete", None), "delete");
        assert_eq!(normalize_event_key("Enter", None), "enter");
        assert_eq!(normalize_event_key("ArrowUp", None), "arrowup");
        assert_eq!(normalize_event_key("+", None), "=");
        assert_eq!(normalize_event_key(">", None), ".");
    }

    #[test]
    fn fixed_keys_match_only_without_modifiers() {
        assert!(matches_shortcut(&event("Backspace"), Some("backspace")));
        assert!(!matches_shortcut(
            &ShortcutEvent {
                meta_key: true,
                ..event("Backspace")
            },
            Some("backspace")
        ));
        assert!(matches_shortcut(&event("Delete"), Some("delete")));
        assert!(matches_shortcut(&event("Enter"), Some("enter")));
        assert!(matches_shortcut(&event(" "), Some("space")));
    }

    #[test]
    fn navigation_and_zoom_combos_match_exactly() {
        assert!(matches_shortcut(&meta("ArrowUp"), Some("cmd+arrowup")));
        assert!(matches_shortcut(&meta("ArrowDown"), Some("cmd+arrowdown")));
        assert!(matches_shortcut(&meta("["), Some("cmd+[")));
        assert!(matches_shortcut(&meta("="), Some("cmd+=")));
        assert!(matches_shortcut(
            &ShortcutEvent {
                meta_key: true,
                shift_key: true,
                ..event("+")
            },
            Some("cmd+shift+=")
        ));
        assert!(matches_shortcut(&meta("-"), Some("cmd+-")));
        assert!(!matches_shortcut(
            &ShortcutEvent {
                meta_key: true,
                shift_key: true,
                ..event("=")
            },
            Some("cmd+=")
        ));
    }

    #[test]
    fn aliases_match_shortcut() {
        assert!(matches_any_shortcut(
            &meta("ArrowRight"),
            Some("cmd+]"),
            &strings(&["ctrl+]", "cmd+arrowright"])
        ));
        assert!(matches_any_shortcut(
            &ShortcutEvent {
                meta_key: true,
                shift_key: true,
                ..event("f")
            },
            Some("cmd+k"),
            &strings(&["cmd+shift+f"])
        ));
        assert!(matches_any_shortcut(
            &ShortcutEvent {
                meta_key: true,
                shift_key: true,
                ..event("=")
            },
            Some("cmd+="),
            &strings(&["cmd+shift+="])
        ));
        assert!(matches_any_shortcut(
            &ShortcutEvent {
                ctrl_key: true,
                ..event("c")
            },
            Some("cmd+c"),
            &strings(&["ctrl+c"])
        ));
        assert!(matches_any_shortcut(
            &meta("c"),
            Some("cmd+c"),
            &strings(&["ctrl+c"])
        ));
        assert!(!matches_any_shortcut(
            &meta("j"),
            Some("cmd+c"),
            &strings(&["ctrl+c"])
        ));
    }

    #[test]
    fn text_input_targets_suppress_shortcuts() {
        let target = |tag: &str, editable: bool| TextInputTarget {
            tag_name: Some(tag.to_owned()),
            is_content_editable: editable,
        };
        assert!(is_text_input_target(Some(&target("INPUT", false))));
        assert!(is_text_input_target(Some(&target("textarea", false))));
        assert!(is_text_input_target(Some(&target("SELECT", false))));
        assert!(is_text_input_target(Some(&target("DIV", true))));
        assert!(!is_text_input_target(Some(&target("DIV", false))));
        assert!(!is_text_input_target(None));
    }

    #[test]
    fn format_binding_display_symbols() {
        assert_eq!(format_binding_display("cmd+ctrl+k"), "⌘+⌃+K");
        assert_eq!(format_binding_display("cmd+shift+alt+arrowup"), "⌘+⌥+⇧+↑");
        assert_eq!(format_binding_display("cmd+="), "⌘+=");
        assert_eq!(format_binding_display("cmd+["), "⌘+[");
        assert_eq!(format_binding_display("space"), "Space");
        assert_eq!(format_binding_display("backspace"), "⌫");
    }

    #[test]
    fn binding_from_key_event_ignores_modifiers() {
        assert_eq!(
            binding_from_key_event(&ShortcutEvent {
                meta_key: true,
                ctrl_key: true,
                ..event("k")
            }),
            Some("cmd+ctrl+k".to_owned())
        );
        assert_eq!(
            binding_from_key_event(&ShortcutEvent {
                meta_key: true,
                shift_key: true,
                ..event("K")
            }),
            Some("cmd+shift+k".to_owned())
        );
        assert_eq!(
            binding_from_key_event(&meta("ArrowUp")),
            Some("cmd+arrowup".to_owned())
        );
        assert_eq!(
            binding_from_key_event(&ShortcutEvent {
                meta_key: true,
                ..event("Meta")
            }),
            None
        );
        assert_eq!(
            binding_from_key_event(&ShortcutEvent {
                shift_key: true,
                ..event("Shift")
            }),
            None
        );
        assert_eq!(
            binding_from_key_event(&ShortcutEvent {
                ctrl_key: true,
                ..event("Control")
            }),
            None
        );
        assert_eq!(
            binding_from_key_event(&ShortcutEvent {
                alt_key: true,
                ..event("Alt")
            }),
            None
        );
    }

    #[test]
    fn cmd_shift_period_matches_variants() {
        let with_mods = |key: &str, code: Option<&str>| ShortcutEvent {
            meta_key: true,
            shift_key: true,
            key: key.to_owned(),
            code: code.map(str::to_owned),
            ..event("")
        };
        assert!(matches_shortcut(&with_mods(".", None), Some("cmd+shift+.")));
        assert!(matches_shortcut(&with_mods(">", None), Some("cmd+shift+.")));
        assert!(matches_shortcut(
            &with_mods("。", None),
            Some("cmd+shift+.")
        ));
        assert!(matches_shortcut(
            &with_mods("x", Some("Period")),
            Some("cmd+shift+.")
        ));
        assert!(!matches_shortcut(
            &ShortcutEvent {
                shift_key: false,
                ..with_mods(".", None)
            },
            Some("cmd+shift+.")
        ));
        assert_eq!(format_binding_display("cmd+shift+."), "⌘+⇧+.");
        assert_eq!(
            binding_from_key_event(&with_mods(".", None)),
            Some("cmd+shift+.".to_owned())
        );
        assert_eq!(
            binding_from_key_event(&with_mods(">", Some("Period"))),
            Some("cmd+shift+.".to_owned())
        );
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
        let list = build_shortcuts(&BTreeMap::new());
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
            assert!(list.iter().any(|item| item.id == id), "缺少快捷键 {id}");
        }
        let toggle_hidden = list
            .iter()
            .find(|item| item.id == "view.toggleHidden")
            .unwrap();
        assert_eq!(toggle_hidden.label, "切换隐藏文件");
        assert_eq!(toggle_hidden.binding, "cmd+shift+.");
        assert_eq!(toggle_hidden.group, "视图");
        assert!(toggle_hidden.editable);
        let close_window = list.iter().find(|item| item.id == "window.close").unwrap();
        assert_eq!(close_window.label, "关闭窗口");
        assert_eq!(close_window.binding, "cmd+w");
        assert_eq!(close_window.group, "窗口");
        assert!(close_window.editable);
        assert!(!list.iter().any(|item| item.id.starts_with("tab.")
            || item.id.starts_with("fixed.nextTab")
            || item.id.starts_with("fixed.previousTab")));
        let mut bindings: Vec<&str> = list.iter().map(|item| item.binding.as_str()).collect();
        bindings.sort_unstable();
        bindings.dedup();
        assert_eq!(bindings.len(), list.len(), "默认快捷键存在重复组合");
    }

    #[test]
    fn conflict_check_covers_binding_and_aliases() {
        let list = build_shortcuts(&BTreeMap::new());
        assert_eq!(
            find_conflict(&list, "nav.back", "cmd+]").map(|item| item.id.as_str()),
            Some("nav.forward")
        );
        assert_eq!(
            find_conflict(&list, "search.page", "ctrl+c").map(|item| item.id.as_str()),
            Some("file.copy")
        );
        assert_eq!(
            find_conflict(&list, "nav.back", "cmd+]").map(|item| item.id.as_str()),
            Some("nav.forward")
        );
        let back = list.iter().find(|item| item.id == "nav.back").unwrap();
        let forward = list.iter().find(|item| item.id == "nav.forward").unwrap();
        assert!(!shortcuts_conflict(back, forward));
        let copy_alias_owner = list.iter().find(|item| item.id == "file.copy").unwrap();
        let fake = Shortcut {
            binding: "ctrl+c".to_owned(),
            aliases: Vec::new(),
            ..copy_alias_owner.clone()
        };
        assert!(shortcuts_conflict(copy_alias_owner, &fake));
        let overrides = BTreeMap::from([("file.copy".to_owned(), "cmd+alt+c".to_owned())]);
        let overridden = build_shortcuts(&overrides);
        let copy = overridden
            .iter()
            .find(|item| item.id == "file.copy")
            .unwrap();
        assert_eq!(copy.binding, "cmd+alt+c");
        assert!(copy.aliases.is_empty());
        assert!(is_system_reserved("cmd+tab"));
        assert!(is_system_reserved("cmd+space"));
        assert!(is_system_reserved("cmd+alt+d"));
        assert!(!is_system_reserved("cmd+shift+k"));
    }
}

//! 快捷键改键：规范化组合串、检查系统保留组合与跨命令冲突，覆盖值存到设置库 `shortcut_bindings_v1`。

use std::collections::BTreeMap;
use std::sync::Arc;

use contracts::{AppError, ErrorCode, SettingsStore, Shortcut, ShortcutStore};
use serde_json::Value;

const BINDINGS_KEY: &str = "shortcut_bindings_v1";

struct Definition {
    id: &'static str,
    label: &'static str,
    group: &'static str,
    default: &'static str,
    editable: bool,
}

const DEFINITIONS: &[Definition] = &[
    Definition {
        id: "search.page",
        label: "页面搜索",
        group: "搜索",
        default: "cmd+f",
        editable: true,
    },
    Definition {
        id: "search.global",
        label: "全局搜索",
        group: "搜索",
        default: "cmd+k",
        editable: true,
    },
    Definition {
        id: "nav.path",
        label: "编辑路径",
        group: "导航",
        default: "cmd+l",
        editable: true,
    },
    Definition {
        id: "nav.home",
        label: "回到工作台",
        group: "导航",
        default: "cmd+shift+h",
        editable: true,
    },
    Definition {
        id: "nav.up",
        label: "上级目录",
        group: "导航",
        default: "cmd+arrowup",
        editable: true,
    },
    Definition {
        id: "nav.back",
        label: "返回",
        group: "导航",
        default: "cmd+[",
        editable: true,
    },
    Definition {
        id: "nav.forward",
        label: "前进",
        group: "导航",
        default: "cmd+]",
        editable: true,
    },
    Definition {
        id: "nav.refresh",
        label: "刷新",
        group: "导航",
        default: "cmd+r",
        editable: true,
    },
    Definition {
        id: "file.copy",
        label: "复制",
        group: "文件操作",
        default: "cmd+c",
        editable: true,
    },
    Definition {
        id: "file.cut",
        label: "剪切",
        group: "文件操作",
        default: "cmd+x",
        editable: true,
    },
    Definition {
        id: "file.paste",
        label: "粘贴",
        group: "文件操作",
        default: "cmd+v",
        editable: true,
    },
    Definition {
        id: "file.selectAll",
        label: "全选",
        group: "文件操作",
        default: "cmd+a",
        editable: true,
    },
    Definition {
        id: "file.open",
        label: "打开",
        group: "文件操作",
        default: "cmd+o",
        editable: true,
    },
    Definition {
        id: "file.info",
        label: "显示简介",
        group: "文件操作",
        default: "cmd+i",
        editable: true,
    },
    Definition {
        id: "file.new",
        label: "新建文本文件",
        group: "文件操作",
        default: "cmd+alt+n",
        editable: true,
    },
    Definition {
        id: "file.newFolder",
        label: "新建文件夹",
        group: "文件操作",
        default: "cmd+shift+n",
        editable: true,
    },
    Definition {
        id: "file.batchRename",
        label: "批量重命名",
        group: "文件操作",
        default: "cmd+shift+r",
        editable: true,
    },
    Definition {
        id: "file.copyPath",
        label: "复制路径",
        group: "文件操作",
        default: "cmd+shift+c",
        editable: true,
    },
    Definition {
        id: "file.delete",
        label: "移到废纸篓",
        group: "文件操作",
        default: "cmd+backspace",
        editable: true,
    },
    Definition {
        id: "file.undo",
        label: "撤销文件操作",
        group: "文件操作",
        default: "cmd+z",
        editable: true,
    },
    Definition {
        id: "view.preview",
        label: "切换预览面板",
        group: "文件操作",
        default: "cmd+shift+p",
        editable: true,
    },
    Definition {
        id: "view.grid",
        label: "图标视图",
        group: "视图",
        default: "cmd+1",
        editable: true,
    },
    Definition {
        id: "view.list",
        label: "列表视图",
        group: "视图",
        default: "cmd+2",
        editable: true,
    },
    Definition {
        id: "view.tree",
        label: "树形列表",
        group: "视图",
        default: "cmd+3",
        editable: true,
    },
    Definition {
        id: "view.column",
        label: "分栏视图",
        group: "视图",
        default: "cmd+4",
        editable: true,
    },
    Definition {
        id: "view.gallery",
        label: "画廊视图",
        group: "视图",
        default: "cmd+5",
        editable: true,
    },
    Definition {
        id: "view.toggleHidden",
        label: "切换隐藏文件",
        group: "视图",
        default: "cmd+shift+.",
        editable: true,
    },
    Definition {
        id: "view.zoomIn",
        label: "放大视图",
        group: "视图",
        default: "cmd+=",
        editable: true,
    },
    Definition {
        id: "view.zoomOut",
        label: "缩小视图",
        group: "视图",
        default: "cmd+-",
        editable: true,
    },
    Definition {
        id: "app.settings",
        label: "打开设置",
        group: "应用",
        default: "cmd+,",
        editable: true,
    },
    Definition {
        id: "app.newWindow",
        label: "新建窗口",
        group: "应用",
        default: "cmd+n",
        editable: true,
    },
    Definition {
        id: "window.close",
        label: "关闭窗口",
        group: "窗口",
        default: "cmd+w",
        editable: true,
    },
    Definition {
        id: "window.fullscreen",
        label: "切换全屏",
        group: "窗口",
        default: "cmd+ctrl+f",
        editable: true,
    },
    Definition {
        id: "fixed.rename",
        label: "重命名",
        group: "固定操作",
        default: "enter",
        editable: false,
    },
    Definition {
        id: "fixed.preview",
        label: "预览文件",
        group: "固定操作",
        default: "space",
        editable: false,
    },
    Definition {
        id: "fixed.delete",
        label: "移到废纸篓",
        group: "固定操作",
        default: "delete",
        editable: false,
    },
    Definition {
        id: "fixed.up",
        label: "上级目录",
        group: "固定操作",
        default: "backspace",
        editable: false,
    },
    Definition {
        id: "fixed.escape",
        label: "关闭弹层／取消",
        group: "固定操作",
        default: "escape",
        editable: false,
    },
];

/// 导航与文件命令附带的别名：Ctrl 变体，以及前进的 ⌘→、全局搜索的 ⇧⌘F、放大的 ⇧⌘=。
fn default_aliases(id: &str) -> &'static [&'static str] {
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

fn conflicts(a: &Shortcut, b: &Shortcut) -> bool {
    a.binding == b.binding || a.aliases.contains(&b.binding) || b.aliases.contains(&a.binding)
}

pub struct ShortcutManager {
    settings: Arc<dyn SettingsStore>,
}

impl ShortcutManager {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self { settings }
    }

    fn overrides(&self) -> BTreeMap<String, String> {
        let raw = self.settings.get_setting(BINDINGS_KEY).ok().flatten();
        let Some(raw) = raw else {
            return BTreeMap::new();
        };
        let Ok(value) = serde_json::from_str::<Value>(&raw) else {
            return BTreeMap::new();
        };
        let Some(map) = value.as_object() else {
            return BTreeMap::new();
        };
        let mut result = BTreeMap::new();
        for (id, raw_binding) in map {
            let Some(def) = DEFINITIONS.iter().find(|d| d.id == id) else {
                continue;
            };
            let Some(binding) = parse_binding_value(raw_binding) else {
                continue;
            };
            let Ok(normalized) = normalize_binding(&binding) else {
                continue;
            };
            if validate(def, &normalized).is_ok() {
                result.insert(id.clone(), normalized);
            }
        }
        // 一起校验，允许把默认键让给另一个命令后重启仍有效。
        loop {
            let snapshot = self.build(&result);
            let mut conflict = None;
            for (index, a) in snapshot.iter().enumerate() {
                for b in snapshot.iter().skip(index + 1) {
                    if conflicts(a, b) {
                        // 优先丢弃后出现的覆盖项。
                        conflict = Some(
                            result
                                .contains_key(&b.id)
                                .then(|| b.id.clone())
                                .or_else(|| result.contains_key(&a.id).then(|| a.id.clone())),
                        );
                        break;
                    }
                }
                if conflict.is_some() {
                    break;
                }
            }
            match conflict.flatten() {
                Some(id) => {
                    result.remove(&id);
                }
                None => break,
            }
        }
        result
    }

    fn build(&self, overrides: &BTreeMap<String, String>) -> Vec<Shortcut> {
        DEFINITIONS
            .iter()
            .map(|def| {
                let (binding, aliases) = match overrides.get(def.id) {
                    Some(override_binding) => (override_binding.clone(), Vec::new()),
                    None => (
                        def.default.to_owned(),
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
                    default_binding: def.default.to_owned(),
                    binding,
                    aliases,
                    editable: def.editable,
                }
            })
            .collect()
    }

    fn save(&self, overrides: &BTreeMap<String, String>) -> Result<(), AppError> {
        let json = serde_json::to_string(overrides)
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        self.settings.set_setting(BINDINGS_KEY, &json)
    }
}

impl ShortcutStore for ShortcutManager {
    fn list_shortcuts(&self) -> Result<Vec<Shortcut>, AppError> {
        Ok(self.build(&self.overrides()))
    }

    fn set_shortcut(&self, id: &str, binding: &str) -> Result<Vec<Shortcut>, AppError> {
        let def = DEFINITIONS
            .iter()
            .find(|d| d.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("no such shortcut: {id}")))?;
        let normalized =
            normalize_binding(binding).map_err(|msg| AppError::new(ErrorCode::InvalidPath, msg))?;
        validate(def, &normalized).map_err(|msg| AppError::new(ErrorCode::InvalidPath, msg))?;

        let mut overrides = self.overrides();
        let snapshot = self.build(&overrides);
        if let Some(other) = snapshot
            .iter()
            .find(|s| s.id != id && (s.binding == normalized || s.aliases.contains(&normalized)))
        {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("与「{}」冲突（{}）", other.label, other.binding),
            ));
        }
        if normalized == def.default {
            overrides.remove(id);
        } else {
            overrides.insert(id.to_owned(), normalized);
        }
        self.save(&overrides)?;
        Ok(self.build(&overrides))
    }

    fn reset_shortcut(&self, id: &str) -> Result<Vec<Shortcut>, AppError> {
        if !DEFINITIONS.iter().any(|d| d.id == id) {
            return Err(AppError::new(
                ErrorCode::NotFound,
                format!("no such shortcut: {id}"),
            ));
        }
        let mut overrides = self.overrides();
        overrides.remove(id);
        self.save(&overrides)?;
        Ok(self.build(&overrides))
    }

    fn reset_all_shortcuts(&self) -> Result<Vec<Shortcut>, AppError> {
        self.save(&BTreeMap::new())?;
        Ok(self.build(&BTreeMap::new()))
    }
}

fn parse_binding_value(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    // 兼容对象格式：{ "Key": "K", "Modifiers": 12 }，KeyModifiers：Alt=1, Control=2, Shift=4, Meta=8。
    let obj = value.as_object()?;
    let key = obj.get("Key").or_else(|| obj.get("key"))?.as_str()?;
    let mut parts = Vec::new();
    match obj.get("Modifiers").or_else(|| obj.get("modifiers")) {
        Some(Value::Number(n)) => {
            let bits = n.as_u64()?;
            if bits & 8 != 0 {
                parts.push("cmd".to_owned());
            }
            if bits & 2 != 0 {
                parts.push("ctrl".to_owned());
            }
            if bits & 1 != 0 {
                parts.push("alt".to_owned());
            }
            if bits & 4 != 0 {
                parts.push("shift".to_owned());
            }
        }
        Some(Value::String(s)) => parts.extend(
            s.split(',')
                .map(|p| p.trim().to_lowercase())
                .filter(|p| !p.is_empty()),
        ),
        _ => {}
    }
    parts.push(key.to_lowercase());
    Some(parts.join("+"))
}

/// 规范化组合串：修饰键顺序固定为 cmd、ctrl、alt、shift，键名小写。
pub fn normalize_binding(input: &str) -> Result<String, String> {
    let mut cmd = false;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut key = None;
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
                if matches!(
                    other,
                    "cmd" | "command" | "ctrl" | "control" | "alt" | "option" | "shift"
                ) {
                    return Err("请按下一个主键".into());
                }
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

fn validate(def: &Definition, normalized: &str) -> Result<(), String> {
    if !def.editable {
        return Err("此快捷键不可修改".into());
    }
    if is_system_reserved(normalized) {
        return Err("此组合由 macOS 使用".into());
    }
    Ok(())
}

fn is_system_reserved(binding: &str) -> bool {
    let mut parts: Vec<&str> = binding.split('+').collect();
    let Some(key) = parts.pop() else {
        return false;
    };
    parts.sort_unstable();
    let mods = parts.join("+");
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

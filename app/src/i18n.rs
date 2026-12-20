//! Fluent 文案接入与 `tr(key, args)` 包装。

use std::collections::HashMap;

use cpui::i18n::{Message, Translations};

use crate::logic::locale::{normalize_legacy_key, resolve_language, LocaleFile};

/// 四种内置语言的 Fluent 文案（从旧语言 JSON 迁移，现为手工维护）。
pub const LANGUAGE_IDS: [&str; 4] = ["zh-CN", "zh-Hant", "en", "fr"];

const LEGACY_LITERALS: [(&str, &str); 7] = [
    (
        "macOS 阻止读取此附件。请选择“{0}”文件夹并授权，将继续保存。授权包括其子文件夹，后续拖入可复用此授权。",
        "legacy-literal-0",
    ),
    ("允许读取附件文件夹", "legacy-literal-1"),
    ("授权并保存", "legacy-literal-2"),
    ("无法继续保存拖入的文件。", "legacy-literal-3"),
    ("未能启用文件夹授权，请重新选择包含此附件的文件夹。", "legacy-literal-4"),
    ("本次授权已启用，但无法记住此文件夹：{0}", "legacy-literal-5"),
    ("请选择包含“{0}”的文件夹。", "legacy-literal-6"),
];

const ARG_NAMES: [&str; 16] = [
    "arg0", "arg1", "arg2", "arg3", "arg4", "arg5", "arg6", "arg7", "arg8", "arg9", "arg10",
    "arg11", "arg12", "arg13", "arg14", "arg15",
];

/// 构建带四份内嵌 app.ftl 的翻译集合。
pub fn translations() -> Translations {
    Translations::new()
        .add("zh-CN", include_str!("../locales/zh-CN/app.ftl"))
        .add("zh-Hant", include_str!("../locales/zh-Hant/app.ftl"))
        .add("en", include_str!("../locales/en/app.ftl"))
        .add("fr", include_str!("../locales/fr/app.ftl"))
}

fn locale_files() -> Vec<LocaleFile> {
    let file = |id: &str,
                native: &str,
                culture: &str,
                order: i32,
                fallback: Option<&str>,
                aliases: &[&str]| {
        LocaleFile {
            id: id.to_owned(),
            native_name: native.to_owned(),
            culture: culture.to_owned(),
            order,
            fallback: fallback.map(str::to_owned),
            aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
            strings: HashMap::new(),
        }
    };
    vec![
        file("zh-CN", "简体中文", "zh-CN", 0, None, &[]),
        file(
            "zh-Hant",
            "繁體中文",
            "zh-Hant",
            1,
            Some("zh-CN"),
            &["zh-TW"],
        ),
        file("en", "English", "en-US", 2, Some("zh-CN"), &[]),
        file("fr", "Français", "fr-FR", 3, Some("en"), &[]),
    ]
}

/// 系统首选语言（用于 `system` 偏好）。
pub fn system_language() -> Option<String> {
    cpui::preferred_languages()
        .into_iter()
        .next()
        .or_else(|| std::env::var("LANG").ok())
}

/// 解析语言偏好（`system`、别名或父语言）到四种内置语言之一。
pub fn resolve(pref: Option<&str>, system: Option<&str>) -> String {
    resolve_language(pref, &locale_files(), system)
}

/// 安装翻译并切换到解析后的语言。
pub fn install_for(pref: &str) -> String {
    translations().install();
    let resolved = resolve(Some(pref), system_language().as_deref());
    cpui::i18n::set_language(&resolved);
    resolved
}

/// 把旧 key 规范化为 Fluent 消息 id（点号换短横线，7 个非 ASCII key 映射到 legacy-literal-N）。
pub fn normalize_key(key: &str) -> String {
    if let Some((_, id)) = LEGACY_LITERALS.iter().find(|(literal, _)| *literal == key) {
        return (*id).to_owned();
    }
    normalize_legacy_key(key)
}

/// 翻译旧 key；位置参数按 `arg0`、`arg1`… 传入。
pub fn tr(key: &str, args: &[String]) -> String {
    let id = normalize_key(key);
    let mut message = Message::new(&id);
    for (name, value) in ARG_NAMES.iter().zip(args.iter()) {
        message = message.arg(name, value.as_str());
    }
    message.to_string()
}

/// 无参数翻译的便捷写法。
pub fn tr0(key: &str) -> String {
    tr(key, &[])
}

/// 循环切换到下一种语言。
pub fn next_language(current: &str) -> &'static str {
    let index = LANGUAGE_IDS
        .iter()
        .position(|id| *id == current)
        .unwrap_or(0);
    LANGUAGE_IDS[(index + 1) % LANGUAGE_IDS.len()]
}

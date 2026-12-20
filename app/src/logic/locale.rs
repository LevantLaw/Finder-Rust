//! 语言解析、回退、别名与占位符替换。
//! 对应 `apps/src/i18n/locale.ts` 与 `index.ts` 中的纯逻辑；
//! 同时保留旧 JSON key 到 Fluent id 的规范化辅助函数，规则与 P1 转换脚本一致。

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct LocaleFile {
    pub id: String,
    pub native_name: String,
    pub culture: String,
    pub order: i32,
    pub fallback: Option<String>,
    pub aliases: Vec<String>,
    pub strings: HashMap<String, String>,
}

fn region_alias(lower: &str) -> Option<&'static str> {
    match lower {
        "zh" => Some("zh-CN"),
        "zh-tw" | "zh-hk" | "zh-mo" => Some("zh-Hant"),
        "en" => Some("en"),
        "fr" => Some("fr"),
        _ => None,
    }
}

/// 把语言偏好（含 system、culture、别名、父语言）解析成可用的语言 id，未知时回退简体中文。
pub fn resolve_language(
    pref: Option<&str>,
    locales: &[LocaleFile],
    system_language: Option<&str>,
) -> String {
    let raw = match pref {
        None | Some("") | Some("system") => system_language.unwrap_or("zh-CN"),
        Some(pref) => pref,
    };
    let wanted = raw.trim().to_lowercase().replace('_', "-");
    if wanted.is_empty() {
        return "zh-CN".to_owned();
    }
    if let Some(exact) = locales
        .iter()
        .find(|locale| locale.id.to_lowercase() == wanted)
    {
        return exact.id.clone();
    }
    if let Some(by_culture) = locales
        .iter()
        .find(|locale| locale.culture.to_lowercase() == wanted)
    {
        return by_culture.id.clone();
    }
    if let Some(by_alias) = locales.iter().find(|locale| {
        locale
            .aliases
            .iter()
            .any(|alias| alias.to_lowercase() == wanted)
    }) {
        return by_alias.id.clone();
    }
    if let Some(target) = region_alias(&wanted) {
        if locales.iter().any(|locale| locale.id == target) {
            return target.to_owned();
        }
    }
    let parent = wanted.split('-').next().unwrap_or("");
    if !parent.is_empty() {
        if let Some(target) = region_alias(parent) {
            if locales.iter().any(|locale| locale.id == target) {
                return target.to_owned();
            }
        }
        if let Some(by_parent) = locales
            .iter()
            .find(|locale| locale.id.to_lowercase() == parent)
        {
            return by_parent.id.clone();
        }
    }
    "zh-CN".to_owned()
}

fn interpolate(template: &str, args: &[String]) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{' {
            let mut end = index + 1;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            if end > index + 1 && end < chars.len() && chars[end] == '}' {
                let digits: String = chars[index + 1..end].iter().collect();
                let arg_index = digits.parse::<usize>().unwrap_or(usize::MAX);
                if let Some(value) = args.get(arg_index) {
                    out.push_str(value);
                } else {
                    for ch in &chars[index..=end] {
                        out.push(*ch);
                    }
                }
                index = end + 1;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

/// 查找顺序：当前语言 → fallback → en → zh-CN → 原样返回 key。
pub fn translate(locales: &[LocaleFile], language_id: &str, key: &str, args: &[String]) -> String {
    let by_id: HashMap<&str, &LocaleFile> = locales
        .iter()
        .map(|locale| (locale.id.as_str(), locale))
        .collect();
    let mut chain: Vec<String> = Vec::new();
    let mut push = |id: Option<&str>| {
        if let Some(id) = id {
            if !chain.iter().any(|existing| existing == id) && by_id.contains_key(id) {
                chain.push(id.to_owned());
            }
        }
    };
    push(Some(language_id));
    push(
        by_id
            .get(language_id)
            .and_then(|locale| locale.fallback.as_deref()),
    );
    push(Some("en"));
    push(Some("zh-CN"));
    for id in chain {
        if let Some(value) = by_id
            .get(id.as_str())
            .and_then(|locale| locale.strings.get(key))
        {
            return interpolate(value, args);
        }
    }
    key.to_owned()
}

/// 语言列表按 order、id 排序。
pub fn sort_locales(locales: &[LocaleFile]) -> Vec<LocaleFile> {
    let mut sorted = locales.to_vec();
    sorted.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
    sorted
}

/// 把旧 JSON 文案 key 规范化为 Fluent 消息 id：点号换成连字符。
pub fn normalize_legacy_key(key: &str) -> String {
    key.replace('.', "-")
}

/// 把旧模板里的 `{0}`、`{name}` 占位符转成 Fluent 形式 `{ $arg0 }`、`{ $name }`；
/// 带冒号格式说明的 `{1:0}` 保持字面文本，与 P1 转换脚本一致。
pub fn normalize_legacy_template(template: &str) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{' {
            if let Some(offset) = chars[index + 1..].iter().position(|ch| *ch == '}') {
                let end = index + 1 + offset;
                let inner: String = chars[index + 1..end].iter().collect();
                let placeholder =
                    if !inner.is_empty() && inner.chars().all(|ch| ch.is_ascii_digit()) {
                        Some(format!("{{ $arg{inner} }}"))
                    } else if is_placeholder_name(&inner) {
                        Some(format!("{{ ${inner} }}"))
                    } else {
                        None
                    };
                if let Some(placeholder) = placeholder {
                    out.push_str(&placeholder);
                    index = end + 1;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn is_placeholder_name(inner: &str) -> bool {
    let mut chars = inner.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[(&str, &str)]) -> HashMap<String, String> {
        items
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn locales() -> Vec<LocaleFile> {
        vec![
            LocaleFile {
                id: "zh-CN".to_owned(),
                native_name: "简体中文".to_owned(),
                culture: "zh-CN".to_owned(),
                order: 0,
                fallback: None,
                aliases: Vec::new(),
                strings: strings(&[("a", "甲"), ("onlyZh", "仅中文"), ("num", "共 {0} 项")]),
            },
            LocaleFile {
                id: "zh-Hant".to_owned(),
                native_name: "繁體中文".to_owned(),
                culture: "zh-Hant".to_owned(),
                order: 1,
                fallback: Some("zh-CN".to_owned()),
                aliases: vec!["zh-TW".to_owned()],
                strings: strings(&[("a", "甲（繁）")]),
            },
            LocaleFile {
                id: "en".to_owned(),
                native_name: "English".to_owned(),
                culture: "en-US".to_owned(),
                order: 2,
                fallback: Some("zh-CN".to_owned()),
                aliases: Vec::new(),
                strings: strings(&[("a", "A"), ("num", "{0} items")]),
            },
            LocaleFile {
                id: "fr".to_owned(),
                native_name: "Français".to_owned(),
                culture: "fr-FR".to_owned(),
                order: 3,
                fallback: Some("en".to_owned()),
                aliases: Vec::new(),
                strings: strings(&[("a", "A (fr)")]),
            },
        ]
    }

    #[test]
    fn resolve_language_system_culture_alias_parent() {
        let locales = locales();
        assert_eq!(resolve_language(None, &locales, Some("fr-FR")), "fr");
        assert_eq!(
            resolve_language(Some("system"), &locales, Some("en-US")),
            "en"
        );
        assert_eq!(resolve_language(Some("zh-HK"), &locales, None), "zh-Hant");
        assert_eq!(resolve_language(Some("zh-TW"), &locales, None), "zh-Hant");
        assert_eq!(resolve_language(Some("en-US"), &locales, None), "en");
        assert_eq!(resolve_language(Some("zh"), &locales, None), "zh-CN");
        assert_eq!(resolve_language(Some("de-DE"), &locales, None), "zh-CN");
        assert_eq!(resolve_language(Some(""), &locales, Some("")), "zh-CN");
    }

    #[test]
    fn translate_fallback_chain_and_placeholders() {
        let locales = locales();
        assert_eq!(translate(&locales, "zh-Hant", "onlyZh", &[]), "仅中文");
        assert_eq!(translate(&locales, "fr", "onlyZh", &[]), "仅中文");
        assert_eq!(
            translate(&locales, "fr", "num", &["3".to_owned()]),
            "3 items"
        );
        assert_eq!(
            translate(&locales, "zh-CN", "num", &["5".to_owned()]),
            "共 5 项"
        );
        assert_eq!(translate(&locales, "en", "missing.key", &[]), "missing.key");
        assert_eq!(translate(&locales, "zh-CN", "num", &[]), "共 {0} 项");
    }

    #[test]
    fn sort_locales_by_order_and_id() {
        let locales = locales();
        let shuffled = vec![
            locales[2].clone(),
            locales[0].clone(),
            locales[3].clone(),
            locales[1].clone(),
        ];
        let ids: Vec<String> = sort_locales(&shuffled)
            .into_iter()
            .map(|locale| locale.id)
            .collect();
        assert_eq!(ids, vec!["zh-CN", "zh-Hant", "en", "fr"]);
    }

    #[test]
    fn normalize_legacy_key_and_template_match_fluent_rules() {
        assert_eq!(
            normalize_legacy_key("sidebar.downloads"),
            "sidebar-downloads"
        );
        assert_eq!(normalize_legacy_key("ui.615"), "ui-615");
        assert_eq!(normalize_legacy_template("共 {0} 项"), "共 { $arg0 } 项");
        assert_eq!(
            normalize_legacy_template("{name} 已删除 {1}"),
            "{ $name } 已删除 { $arg1 }"
        );
        assert_eq!(normalize_legacy_template("格式 {1:0}"), "格式 {1:0}");
    }
}

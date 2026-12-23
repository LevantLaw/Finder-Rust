//! 设置页字号档位与主题应用的纯映射逻辑（对应 `apps/src/features/settings/font-settings.ts`
//! 与 `theme-apply.ts`）。
//!
//! 只移植纯逻辑：读写 `document.documentElement`、`matchMedia` 监听与设置存储调用
//! 属于界面/存储副作用，留在应用层；这里提供档位解析、旧值迁移、字体栈与颜色变体映射。

/// 字号档位：设置页只提供这 4 档。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FontSizeTier {
    Small,
    #[default]
    Standard,
    Large,
    XLarge,
}

pub const FONT_SIZE_TIERS: [FontSizeTier; 4] = [
    FontSizeTier::Small,
    FontSizeTier::Standard,
    FontSizeTier::Large,
    FontSizeTier::XLarge,
];

pub const DEFAULT_FONT_SIZE_TIER: FontSizeTier = FontSizeTier::Standard;

pub const FONT_SIZE_KEY: &str = "font_size_tier";
pub const LEGACY_FONT_SIZE_PT_KEY: &str = "font_size_pt";
pub const LEGACY_FONT_SIZE_PRESET_KEY: &str = "font_size_preset";
pub const FONT_FAMILY_KEY: &str = "font_family";
/// 界面字体大小（像素）。
pub const FONT_UI_SIZE_KEY: &str = "ui_font_size_px";
/// 图标名称大小（像素）。
pub const FONT_ICON_LABEL_SIZE_KEY: &str = "icon_label_size_px";
/// 窗格内文件名字号（像素）。
pub const FONT_PANE_SIZE_KEY: &str = "pane_font_size_px";
pub const DEFAULT_UI_FONT_SIZE: u32 = 13;
pub const DEFAULT_ICON_LABEL_SIZE: u32 = 11;
pub const MIN_UI_FONT_SIZE: u32 = 10;
pub const MAX_UI_FONT_SIZE: u32 = 22;
pub const MIN_ICON_LABEL_SIZE: u32 = 8;
pub const MAX_ICON_LABEL_SIZE: u32 = 22;

pub fn clamp_ui_font_size(value: u32) -> u32 {
    value.clamp(MIN_UI_FONT_SIZE, MAX_UI_FONT_SIZE)
}

pub fn clamp_icon_label_size(value: u32) -> u32 {
    value.clamp(MIN_ICON_LABEL_SIZE, MAX_ICON_LABEL_SIZE)
}

fn parse_px(raw: Option<&str>) -> Option<u32> {
    raw?.trim().parse::<u32>().ok()
}

/// 读取界面字体大小；没有新键时按旧字号档位换算。
pub fn resolve_ui_font_size(
    stored: Option<&str>,
    tier_stored: Option<&str>,
    legacy_pt: Option<&str>,
    legacy_preset: Option<&str>,
) -> u32 {
    match parse_px(stored) {
        Some(value) => clamp_ui_font_size(value),
        None => resolve_font_size_tier(tier_stored, legacy_pt, legacy_preset).body_size() as u32,
    }
}

/// 读取图标名称大小；没有新键时按旧字号档位换算。
pub fn resolve_icon_label_size(
    stored: Option<&str>,
    tier_stored: Option<&str>,
    legacy_pt: Option<&str>,
    legacy_preset: Option<&str>,
) -> u32 {
    match parse_px(stored) {
        Some(value) => clamp_icon_label_size(value),
        None => {
            let has_tier = [tier_stored, legacy_pt, legacy_preset]
                .iter()
                .any(|raw| raw.map(str::trim).is_some_and(|value| !value.is_empty()));
            if has_tier {
                resolve_font_size_tier(tier_stored, legacy_pt, legacy_preset).sm_size() as u32
            } else {
                DEFAULT_ICON_LABEL_SIZE
            }
        }
    }
}

/// 读取窗格字号；没有新键时按旧字号档位换算。
pub fn resolve_pane_font_size(
    stored: Option<&str>,
    tier_stored: Option<&str>,
    legacy_pt: Option<&str>,
    legacy_preset: Option<&str>,
) -> u32 {
    match parse_px(stored) {
        Some(value) => clamp_ui_font_size(value),
        None => resolve_font_size_tier(tier_stored, legacy_pt, legacy_preset).body_size() as u32,
    }
}

pub const DEFAULT_FONT_FAMILY: &str = "pingfang-sc";

pub const DEFAULT_FONT_STACK: &str =
    "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"PingFang SC\", sans-serif";

impl FontSizeTier {
    pub fn as_str(self) -> &'static str {
        match self {
            FontSizeTier::Small => "small",
            FontSizeTier::Standard => "standard",
            FontSizeTier::Large => "large",
            FontSizeTier::XLarge => "xlarge",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "small" => Some(FontSizeTier::Small),
            "standard" => Some(FontSizeTier::Standard),
            "large" => Some(FontSizeTier::Large),
            "xlarge" => Some(FontSizeTier::XLarge),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            FontSizeTier::Small => "settings.font-size-small",
            FontSizeTier::Standard => "settings.font-size-standard",
            FontSizeTier::Large => "settings.font-size-large",
            FontSizeTier::XLarge => "settings.font-size-xlarge",
        }
    }

    /// 正文像素大小（与原前端四档 CSS 变量一致）。
    pub fn body_size(self) -> f32 {
        match self {
            FontSizeTier::Small => 12.0,
            FontSizeTier::Standard => 13.0,
            FontSizeTier::Large => 14.0,
            FontSizeTier::XLarge => 15.0,
        }
    }

    pub fn sm_size(self) -> f32 {
        match self {
            FontSizeTier::Small => 11.0,
            FontSizeTier::Standard => 12.0,
            FontSizeTier::Large => 13.0,
            FontSizeTier::XLarge => 14.0,
        }
    }

    pub fn title_size(self) -> f32 {
        match self {
            FontSizeTier::Small => 14.0,
            FontSizeTier::Standard => 15.0,
            FontSizeTier::Large => 16.0,
            FontSizeTier::XLarge => 18.0,
        }
    }
}

/// 可选字体限定为 macOS 自带、显示可靠的四款。
pub const FONT_FAMILIES: [(&str, &str); 4] = [
    ("system", DEFAULT_FONT_STACK),
    (
        "pingfang-sc",
        "\"PingFang SC\", -apple-system, BlinkMacSystemFont, sans-serif",
    ),
    ("songti-sc", "\"Songti SC\", \"STSong\", serif"),
    ("kaiti-sc", "\"Kaiti SC\", \"STKaiti\", serif"),
];

pub fn font_family_stack(family: &str) -> Option<&'static str> {
    FONT_FAMILIES
        .iter()
        .find(|(value, _)| *value == family)
        .map(|(_, stack)| *stack)
}

pub struct FontFamilyOption {
    pub value: &'static str,
    pub label_key: Option<&'static str>,
    pub label: Option<&'static str>,
}

pub const FONT_FAMILY_OPTIONS: [FontFamilyOption; 4] = [
    FontFamilyOption {
        value: "system",
        label_key: Some("settings.font-system"),
        label: None,
    },
    FontFamilyOption {
        value: "pingfang-sc",
        label_key: None,
        label: Some("PingFang SC"),
    },
    FontFamilyOption {
        value: "songti-sc",
        label_key: None,
        label: Some("Songti SC"),
    },
    FontFamilyOption {
        value: "kaiti-sc",
        label_key: None,
        label: Some("Kaiti SC"),
    },
];

pub fn is_font_size_tier(value: &str) -> bool {
    FontSizeTier::parse(value).is_some()
}

pub fn parse_font_size_tier(raw: Option<&str>) -> Option<FontSizeTier> {
    let raw = raw.filter(|value| !value.is_empty())?;
    FontSizeTier::parse(raw)
}

fn tier_from_legacy_value(raw: Option<&str>) -> Option<FontSizeTier> {
    let raw = raw.filter(|value| !value.is_empty())?;
    let value = raw.trim().to_lowercase();
    if value.is_empty() {
        return None;
    }
    if let Some(tier) = FontSizeTier::parse(&value) {
        return Some(tier);
    }
    // 只接受十进制数字；JS 的 Number("0x10") 等宽松解析不移植。
    let parsed: f64 = value.parse().ok()?;
    if !parsed.is_finite() {
        return None;
    }
    Some(if parsed <= 12.0 {
        FontSizeTier::Small
    } else if parsed <= 14.0 {
        FontSizeTier::Standard
    } else if parsed <= 16.0 {
        FontSizeTier::Large
    } else {
        FontSizeTier::XLarge
    })
}

/// 原有 pt 数值和 small/standard/large 预设统一迁移到新档位。
pub fn migrate_font_size_tier(
    pt_raw: Option<&str>,
    preset_raw: Option<&str>,
) -> Option<FontSizeTier> {
    tier_from_legacy_value(pt_raw).or_else(|| tier_from_legacy_value(preset_raw))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    System,
    Light,
    Dark,
}

impl ColorScheme {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "system" => Some(ColorScheme::System),
            "light" => Some(ColorScheme::Light),
            "dark" => Some(ColorScheme::Dark),
            _ => None,
        }
    }
}

/// `system` 模式解析成实际的 light/dark，避免样式变量与系统色关键字各自跟随不同来源。
pub fn effective_variant(scheme: ColorScheme, prefers_dark: bool) -> &'static str {
    match scheme {
        ColorScheme::Light => "light",
        ColorScheme::Dark => "dark",
        ColorScheme::System => {
            if prefers_dark {
                "dark"
            } else {
                "light"
            }
        }
    }
}

/// 对应 `loadFontSizeTier` 的纯逻辑部分：先读新键，再迁移旧 pt/预设，最后回退标准档。
pub fn resolve_font_size_tier(
    stored: Option<&str>,
    legacy_pt: Option<&str>,
    legacy_preset: Option<&str>,
) -> FontSizeTier {
    if let Some(tier) = parse_font_size_tier(stored) {
        return tier;
    }
    migrate_font_size_tier(legacy_pt, legacy_preset).unwrap_or(DEFAULT_FONT_SIZE_TIER)
}

/// 对应 `applyFontFamily` 的纯逻辑部分：空白或未知字体回退系统默认字体栈。
pub fn resolve_font_stack(family: Option<&str>) -> &'static str {
    let key = family.map(str::trim).unwrap_or("");
    let key = if key.is_empty() {
        DEFAULT_FONT_FAMILY
    } else {
        key
    };
    font_family_stack(key).unwrap_or(DEFAULT_FONT_STACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_size_tiers_parse_and_default() {
        assert_eq!(
            FONT_SIZE_TIERS.map(FontSizeTier::as_str),
            ["small", "standard", "large", "xlarge"]
        );
        assert_eq!(DEFAULT_FONT_SIZE_TIER, FontSizeTier::Standard);
        assert_eq!(
            parse_font_size_tier(Some(" standard ")),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(
            parse_font_size_tier(Some("xlarge")),
            Some(FontSizeTier::XLarge)
        );
        assert_eq!(parse_font_size_tier(Some("huge")), None);
        assert_eq!(parse_font_size_tier(None), None);
    }

    #[test]
    fn migrate_legacy_font_size_pt_and_preset() {
        assert_eq!(
            migrate_font_size_tier(Some("10"), None),
            Some(FontSizeTier::Small)
        );
        assert_eq!(
            migrate_font_size_tier(Some("12"), None),
            Some(FontSizeTier::Small)
        );
        assert_eq!(
            migrate_font_size_tier(Some("13"), None),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(
            migrate_font_size_tier(Some("14"), None),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(
            migrate_font_size_tier(Some("15"), None),
            Some(FontSizeTier::Large)
        );
        assert_eq!(
            migrate_font_size_tier(Some("16"), None),
            Some(FontSizeTier::Large)
        );
        assert_eq!(
            migrate_font_size_tier(Some("20"), None),
            Some(FontSizeTier::XLarge)
        );
        assert_eq!(
            migrate_font_size_tier(None, Some("small")),
            Some(FontSizeTier::Small)
        );
        assert_eq!(
            migrate_font_size_tier(None, Some("standard")),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(
            migrate_font_size_tier(None, Some("large")),
            Some(FontSizeTier::Large)
        );
        assert_eq!(
            migrate_font_size_tier(Some("13"), Some("large")),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(migrate_font_size_tier(Some("abc"), Some("nope")), None);
        assert_eq!(migrate_font_size_tier(None, None), None);
    }

    #[test]
    fn font_family_options_four_families() {
        assert_eq!(FONT_FAMILY_OPTIONS.len(), 4);
        let values: Vec<&str> = FONT_FAMILY_OPTIONS
            .iter()
            .map(|option| option.value)
            .collect();
        assert_eq!(values, ["system", "pingfang-sc", "songti-sc", "kaiti-sc"]);
        for option in &FONT_FAMILY_OPTIONS {
            assert!(font_family_stack(option.value).is_some());
        }
    }

    #[test]
    fn font_tier_maps_to_theme_size() {
        // 原 base.css 测试改为档位到主题字号的映射断言。
        assert_eq!(FontSizeTier::Small.body_size(), 12.0);
        assert_eq!(FontSizeTier::Standard.body_size(), 13.0);
        assert_eq!(FontSizeTier::Large.body_size(), 14.0);
        assert_eq!(FontSizeTier::XLarge.body_size(), 15.0);
        assert_eq!(FontSizeTier::Standard.sm_size(), 12.0);
        assert_eq!(FontSizeTier::Standard.title_size(), 15.0);
        assert_eq!(FontSizeTier::XLarge.title_size(), 18.0);
        assert_eq!(FontSizeTier::Small.label_key(), "settings.font-size-small");
    }

    #[test]
    fn pane_font_size_resolves_and_clamps() {
        assert_eq!(resolve_pane_font_size(None, None, None, None), 13);
        assert_eq!(resolve_pane_font_size(None, Some("large"), None, None), 14);
        assert_eq!(resolve_pane_font_size(Some("18"), None, None, None), 18);
        assert_eq!(
            resolve_pane_font_size(Some("99"), None, None, None),
            MAX_UI_FONT_SIZE
        );
    }

    #[test]
    fn theme_apply_maps_variant_and_fonts() {
        assert_eq!(effective_variant(ColorScheme::Light, true), "light");
        assert_eq!(effective_variant(ColorScheme::Dark, false), "dark");
        assert_eq!(effective_variant(ColorScheme::System, false), "light");
        assert_eq!(effective_variant(ColorScheme::System, true), "dark");

        let pingfang = font_family_stack("pingfang-sc").unwrap();
        assert_eq!(resolve_font_stack(None), pingfang);
        assert_eq!(resolve_font_stack(Some("   ")), pingfang);
        assert_eq!(resolve_font_stack(Some(" pingfang-sc ")), pingfang);
        assert_eq!(resolve_font_stack(Some("unknown")), DEFAULT_FONT_STACK);

        assert_eq!(
            resolve_font_size_tier(Some("large"), Some("10"), None),
            FontSizeTier::Large
        );
        assert_eq!(
            resolve_font_size_tier(Some("bogus"), Some("20"), None),
            FontSizeTier::XLarge
        );
        assert_eq!(
            resolve_font_size_tier(None, None, None),
            FontSizeTier::Standard
        );
    }
}

//! 设置到 CPUI 主题、外观与字体集的映射。

use contracts::{ColorScheme, SettingsStore};
use cpui::{Appearance, Color, FontSet, FontSpec, Theme};

/// 四档字号档位，对应旧设置 `font_size_tier`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontSizeTier {
    Small,
    #[default]
    Standard,
    Large,
    XLarge,
}

impl FontSizeTier {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "small" => Some(Self::Small),
            "standard" => Some(Self::Standard),
            "large" => Some(Self::Large),
            "xlarge" => Some(Self::XLarge),
            _ => None,
        }
    }

    fn from_legacy(raw: &str) -> Option<Self> {
        let value = raw.trim().to_lowercase();
        if let Some(tier) = Self::parse(&value) {
            return Some(tier);
        }
        let pt: f64 = value.parse().ok()?;
        Some(if pt <= 12.0 {
            Self::Small
        } else if pt <= 14.0 {
            Self::Standard
        } else if pt <= 16.0 {
            Self::Large
        } else {
            Self::XLarge
        })
    }

    pub fn body_size(self) -> f32 {
        match self {
            Self::Small => 12.0,
            Self::Standard => 13.0,
            Self::Large => 14.0,
            Self::XLarge => 15.0,
        }
    }

    pub fn sm_size(self) -> f32 {
        match self {
            Self::Small => 11.0,
            Self::Standard => 12.0,
            Self::Large => 13.0,
            Self::XLarge => 14.0,
        }
    }

    pub fn title_size(self) -> f32 {
        match self {
            Self::Small => 14.0,
            Self::Standard => 15.0,
            Self::Large => 16.0,
            Self::XLarge => 18.0,
        }
    }
}

pub fn appearance_from(scheme: ColorScheme) -> Appearance {
    match scheme {
        ColorScheme::System => Appearance::System,
        ColorScheme::Light => Appearance::Light,
        ColorScheme::Dark => Appearance::Dark,
    }
}

pub fn scheme_from(appearance: Appearance) -> ColorScheme {
    match appearance {
        Appearance::System => ColorScheme::System,
        Appearance::Light => ColorScheme::Light,
        Appearance::Dark => ColorScheme::Dark,
    }
}

/// 从设置读取字号档位，兼容旧 `font_size_pt` / `font_size_preset`。
pub fn read_font_size(store: &dyn SettingsStore) -> FontSizeTier {
    let read = |key: &str| store.get_setting(key).ok().flatten();
    if let Some(tier) = read("font_size_tier").and_then(|v| FontSizeTier::parse(&v)) {
        return tier;
    }
    for legacy in ["font_size_pt", "font_size_preset"] {
        if let Some(tier) = read(legacy).and_then(|v| FontSizeTier::from_legacy(&v)) {
            return tier;
        }
    }
    FontSizeTier::Standard
}

/// 各类文字的字号，单位像素。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontSizes {
    pub ui: u32,
    pub pane: u32,
    pub icon_label: u32,
}

/// 从设置读取各类文字大小；没有新键时按旧字号档位换算。
pub fn read_font_sizes(store: &dyn SettingsStore) -> FontSizes {
    use crate::logic::settings_model::{
        resolve_icon_label_size, resolve_pane_font_size, resolve_ui_font_size,
        FONT_ICON_LABEL_SIZE_KEY, FONT_PANE_SIZE_KEY, FONT_UI_SIZE_KEY,
    };
    let read = |key: &str| store.get_setting(key).ok().flatten();
    let tier = read("font_size_tier");
    let legacy_pt = read("font_size_pt");
    let legacy_preset = read("font_size_preset");
    let ui = resolve_ui_font_size(
        read(FONT_UI_SIZE_KEY).as_deref(),
        tier.as_deref(),
        legacy_pt.as_deref(),
        legacy_preset.as_deref(),
    );
    let icon_label = resolve_icon_label_size(
        read(FONT_ICON_LABEL_SIZE_KEY).as_deref(),
        tier.as_deref(),
        legacy_pt.as_deref(),
        legacy_preset.as_deref(),
    );
    FontSizes {
        ui,
        pane: resolve_pane_font_size(
            read(FONT_PANE_SIZE_KEY).as_deref(),
            tier.as_deref(),
            legacy_pt.as_deref(),
            legacy_preset.as_deref(),
        ),
        icon_label,
    }
}

/// 生成浅色与深色主题，正文大小按界面字体大小（像素）设置并覆盖标题/行高。
pub fn themes(ui_size: u32) -> (Theme, Theme) {
    let body = ui_size.clamp(10, 22) as f32;
    let tune = |base: Theme, light: bool| {
        let theme = base.with_font_size(body).with_radius(8.0);
        let mut theme = Theme {
            font_size_sm: (body - 1.0).max(9.0),
            font_size_title: body + 2.0,
            row_height: 30.0,
            ..theme
        };
        // 不用纯黑纯白：浅色底略偏灰、深色底略抬亮，文字与底色保持足够对比。
        if light {
            theme.background = Color::hex(0xf5f6f8);
            theme.surface = Color::hex(0xfbfbfc);
            theme.foreground = Color::hex(0x1f2328);
            theme.muted = Color::hex(0xeceef2);
            theme.muted_foreground = Color::hex(0x5c6470);
            theme.border = Color::hex(0xd7dbe2);
            theme.border_strong = Color::hex(0xb6bcc6);
            theme.accent_foreground = Color::hex(0xf8fafc);
            theme.secondary_foreground = Color::hex(0x1f2328);
            theme.danger_foreground = Color::hex(0xf8fafc);
        } else {
            theme.background = Color::hex(0x1c1e23);
            theme.surface = Color::hex(0x22252b);
            theme.foreground = Color::hex(0xe7e9ec);
            theme.muted = Color::hex(0x2b2e35);
            theme.muted_foreground = Color::hex(0x9ba2ad);
            theme.border = Color::hex(0x373b44);
            theme.border_strong = Color::hex(0x4b505b);
            theme.accent_foreground = Color::hex(0xf8fafc);
            theme.secondary_foreground = Color::hex(0xe7e9ec);
            theme.danger_foreground = Color::hex(0xf8fafc);
        }
        theme
    };
    (tune(Theme::light(), true), tune(Theme::dark(), false))
}

/// 启动期字体集：字体族按旧设置映射，cjk_language 跟随界面语言。
pub fn font_set(family: &str, language: &str) -> FontSet {
    let mut fonts = FontSet::default();
    let name = match family.trim() {
        "pingfang-sc" => Some("PingFang SC"),
        "songti-sc" => Some("Songti SC"),
        "kaiti-sc" => Some("Kaiti SC"),
        _ => None,
    };
    if let Some(name) = name {
        fonts.ui = vec![FontSpec::Name(name.to_owned())];
    }
    fonts.cjk_language = match language {
        "zh-CN" => Some("zh-CN".to_owned()),
        "zh-Hant" => Some("zh-TW".to_owned()),
        _ => None,
    };
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::AppError;
    use std::collections::HashMap;

    struct FakeSettings(HashMap<String, String>);

    impl SettingsStore for FakeSettings {
        fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
            Ok(self.0.get(key).cloned())
        }
        fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
            let _ = (key, value);
            Ok(())
        }
        fn get_directory_preferences(&self, _path: &str) -> Result<Option<String>, AppError> {
            Ok(None)
        }
        fn save_directory_preferences(&self, _path: &str, _json: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn remove_directory_preferences(&self, _path: &str) -> Result<(), AppError> {
            Ok(())
        }
    }

    fn luminance(color: Color) -> f32 {
        let channel = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn themes_avoid_pure_black_white_and_keep_contrast() {
        let (light, dark) = themes(13);
        for theme in [light, dark] {
            for color in [
                theme.background,
                theme.surface,
                theme.foreground,
                theme.muted,
                theme.accent_foreground,
            ] {
                let bytes = [
                    (color.r * 255.0).round() as u8,
                    (color.g * 255.0).round() as u8,
                    (color.b * 255.0).round() as u8,
                ];
                assert_ne!(bytes, [0, 0, 0], "pure black found");
                assert_ne!(bytes, [255, 255, 255], "pure white found");
            }
            assert!(contrast(theme.foreground, theme.background) >= 7.0);
            assert!(contrast(theme.muted_foreground, theme.background) >= 4.5);
        }
    }

    #[test]
    fn appearance_and_scheme_roundtrip() {
        for scheme in [ColorScheme::System, ColorScheme::Light, ColorScheme::Dark] {
            let appearance = appearance_from(scheme);
            assert_eq!(scheme_from(appearance), scheme);
        }
        assert_eq!(appearance_from(ColorScheme::Light), Appearance::Light);
        assert_eq!(appearance_from(ColorScheme::Dark), Appearance::Dark);
        assert_eq!(appearance_from(ColorScheme::System), Appearance::System);
    }

    #[test]
    fn font_size_tier_parse_legacy_and_sizes() {
        assert_eq!(FontSizeTier::parse("small"), Some(FontSizeTier::Small));
        assert_eq!(
            FontSizeTier::parse(" STANDARD "),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(FontSizeTier::parse("large"), Some(FontSizeTier::Large));
        assert_eq!(FontSizeTier::parse("xlarge"), Some(FontSizeTier::XLarge));
        assert_eq!(FontSizeTier::parse("huge"), None);

        assert_eq!(FontSizeTier::from_legacy("12"), Some(FontSizeTier::Small));
        assert_eq!(
            FontSizeTier::from_legacy("14"),
            Some(FontSizeTier::Standard)
        );
        assert_eq!(FontSizeTier::from_legacy("16"), Some(FontSizeTier::Large));
        assert_eq!(FontSizeTier::from_legacy("18"), Some(FontSizeTier::XLarge));
        assert_eq!(
            FontSizeTier::from_legacy("large"),
            Some(FontSizeTier::Large)
        );
        assert_eq!(FontSizeTier::from_legacy("nope"), None);

        assert_eq!(FontSizeTier::Small.body_size(), 12.0);
        assert_eq!(FontSizeTier::Standard.body_size(), 13.0);
        assert_eq!(FontSizeTier::Large.sm_size(), 13.0);
        assert_eq!(FontSizeTier::XLarge.title_size(), 18.0);
    }

    #[test]
    fn read_font_size_reads_tier_and_legacy_keys() {
        let empty = FakeSettings(HashMap::new());
        assert_eq!(read_font_size(&empty), FontSizeTier::Standard);

        let modern = FakeSettings(HashMap::from([(
            "font_size_tier".to_owned(),
            "large".to_owned(),
        )]));
        assert_eq!(read_font_size(&modern), FontSizeTier::Large);

        let legacy_pt = FakeSettings(HashMap::from([(
            "font_size_pt".to_owned(),
            "11".to_owned(),
        )]));
        assert_eq!(read_font_size(&legacy_pt), FontSizeTier::Small);

        let legacy_preset = FakeSettings(HashMap::from([(
            "font_size_preset".to_owned(),
            "17".to_owned(),
        )]));
        assert_eq!(read_font_size(&legacy_preset), FontSizeTier::XLarge);

        // 新键优先于旧键。
        let both = FakeSettings(HashMap::from([
            ("font_size_tier".to_owned(), "small".to_owned()),
            ("font_size_pt".to_owned(), "18".to_owned()),
        ]));
        assert_eq!(read_font_size(&both), FontSizeTier::Small);
    }

    #[test]
    fn read_font_sizes_reads_each_scope() {
        let empty = FakeSettings(HashMap::new());
        assert_eq!(
            read_font_sizes(&empty),
            FontSizes {
                ui: 13,
                pane: 13,
                icon_label: 12,
            }
        );
        let custom = FakeSettings(HashMap::from([
            ("ui_font_size_px".to_owned(), "14".to_owned()),
            ("icon_label_size_px".to_owned(), "15".to_owned()),
            ("pane_font_size_px".to_owned(), "16".to_owned()),
        ]));
        assert_eq!(
            read_font_sizes(&custom),
            FontSizes {
                ui: 14,
                pane: 16,
                icon_label: 15,
            }
        );
        let fallback = FakeSettings(HashMap::from([(
            "font_size_tier".to_owned(),
            "large".to_owned(),
        )]));
        let sizes = read_font_sizes(&fallback);
        assert_eq!((sizes.ui, sizes.pane, sizes.icon_label), (14, 14, 13));
    }

    #[test]
    fn themes_apply_tier_sizes() {
        let (light, dark) = themes(14);
        assert_eq!(light.font_size, 14.0);
        assert_eq!(light.font_size_sm, 13.0);
        assert_eq!(light.font_size_title, 16.0);
        assert_eq!(light.row_height, 30.0);
        assert_eq!(light.radius, 8.0);
        assert_eq!(dark.font_size, 14.0);
        assert_eq!(dark.row_height, 30.0);
        assert!(!light.is_dark());
        assert!(dark.is_dark());
    }

    #[test]
    fn font_set_maps_family_and_language() {
        let default = font_set("system", "en");
        assert!(default.ui.is_empty());
        assert_eq!(default.cjk_language, None);

        let pingfang = font_set("pingfang-sc", "zh-CN");
        assert!(matches!(
            pingfang.ui.as_slice(),
            [FontSpec::Name(name)] if name == "PingFang SC"
        ));
        assert_eq!(pingfang.cjk_language.as_deref(), Some("zh-CN"));

        let songti = font_set("songti-sc", "zh-Hant");
        assert!(matches!(
            songti.ui.as_slice(),
            [FontSpec::Name(name)] if name == "Songti SC"
        ));
        assert_eq!(songti.cjk_language.as_deref(), Some("zh-TW"));

        let kaiti = font_set("kaiti-sc", "fr");
        assert!(matches!(
            kaiti.ui.as_slice(),
            [FontSpec::Name(name)] if name == "Kaiti SC"
        ));
        assert_eq!(kaiti.cjk_language, None);
    }
}

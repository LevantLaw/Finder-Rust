//! 缩略图策略纯逻辑：总开关、文件类型分类、设置键映射与请求像素尺寸。
//! 对应 `apps/src/features/thumbnails/thumbnail-policy.ts` 与 `thumbnail-settings.ts` 的纯逻辑部分。

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThumbnailSettingKey {
    Master,
    Pdf,
    Office,
    Text,
    Image,
    Audio,
    Video,
}

impl ThumbnailSettingKey {
    pub fn as_str(self) -> &'static str {
        match self {
            ThumbnailSettingKey::Master => "document_thumbnails",
            ThumbnailSettingKey::Pdf => "document_thumbnails_pdf",
            ThumbnailSettingKey::Office => "document_thumbnails_office",
            ThumbnailSettingKey::Text => "document_thumbnails_text",
            ThumbnailSettingKey::Image => "document_thumbnails_image",
            ThumbnailSettingKey::Audio => "document_thumbnails_audio",
            ThumbnailSettingKey::Video => "document_thumbnails_video",
        }
    }

    pub fn parse(value: &str) -> Option<ThumbnailSettingKey> {
        THUMBNAIL_SETTING_KEYS
            .iter()
            .copied()
            .find(|key| key.as_str() == value)
    }
}

pub const THUMBNAIL_SETTING_KEYS: [ThumbnailSettingKey; 7] = [
    ThumbnailSettingKey::Master,
    ThumbnailSettingKey::Pdf,
    ThumbnailSettingKey::Office,
    ThumbnailSettingKey::Text,
    ThumbnailSettingKey::Image,
    ThumbnailSettingKey::Audio,
    ThumbnailSettingKey::Video,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailSettings {
    pub document_thumbnails: bool,
    pub document_thumbnails_pdf: bool,
    pub document_thumbnails_office: bool,
    pub document_thumbnails_text: bool,
    pub document_thumbnails_image: bool,
    pub document_thumbnails_audio: bool,
    pub document_thumbnails_video: bool,
}

impl Default for ThumbnailSettings {
    fn default() -> Self {
        Self {
            document_thumbnails: true,
            document_thumbnails_pdf: false,
            document_thumbnails_office: false,
            document_thumbnails_text: false,
            document_thumbnails_image: true,
            document_thumbnails_audio: true,
            document_thumbnails_video: true,
        }
    }
}

impl ThumbnailSettings {
    pub fn get(&self, key: ThumbnailSettingKey) -> bool {
        match key {
            ThumbnailSettingKey::Master => self.document_thumbnails,
            ThumbnailSettingKey::Pdf => self.document_thumbnails_pdf,
            ThumbnailSettingKey::Office => self.document_thumbnails_office,
            ThumbnailSettingKey::Text => self.document_thumbnails_text,
            ThumbnailSettingKey::Image => self.document_thumbnails_image,
            ThumbnailSettingKey::Audio => self.document_thumbnails_audio,
            ThumbnailSettingKey::Video => self.document_thumbnails_video,
        }
    }

    pub fn set(&mut self, key: ThumbnailSettingKey, value: bool) {
        match key {
            ThumbnailSettingKey::Master => self.document_thumbnails = value,
            ThumbnailSettingKey::Pdf => self.document_thumbnails_pdf = value,
            ThumbnailSettingKey::Office => self.document_thumbnails_office = value,
            ThumbnailSettingKey::Text => self.document_thumbnails_text = value,
            ThumbnailSettingKey::Image => self.document_thumbnails_image = value,
            ThumbnailSettingKey::Audio => self.document_thumbnails_audio = value,
            ThumbnailSettingKey::Video => self.document_thumbnails_video = value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailCategory {
    Pdf,
    Office,
    Text,
    Image,
    Audio,
    Video,
}

impl ThumbnailCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            ThumbnailCategory::Pdf => "pdf",
            ThumbnailCategory::Office => "office",
            ThumbnailCategory::Text => "text",
            ThumbnailCategory::Image => "image",
            ThumbnailCategory::Audio => "audio",
            ThumbnailCategory::Video => "video",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailIcon {
    pub variant: String,
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailEntry {
    pub kind: String,
    pub icon: ThumbnailIcon,
}

pub fn thumbnail_category_for_icon_key(key: Option<&str>) -> Option<ThumbnailCategory> {
    let key = key?;
    match key {
        "pdf" => Some(ThumbnailCategory::Pdf),
        "doc" | "sheet" | "slide" => Some(ThumbnailCategory::Office),
        "text" | "markdown" => Some(ThumbnailCategory::Text),
        "image" | "webimage" => Some(ThumbnailCategory::Image),
        "audio" => Some(ThumbnailCategory::Audio),
        "video" => Some(ThumbnailCategory::Video),
        _ => None,
    }
}

pub fn thumbnail_setting_key(category: ThumbnailCategory) -> ThumbnailSettingKey {
    match category {
        ThumbnailCategory::Pdf => ThumbnailSettingKey::Pdf,
        ThumbnailCategory::Office => ThumbnailSettingKey::Office,
        ThumbnailCategory::Text => ThumbnailSettingKey::Text,
        ThumbnailCategory::Image => ThumbnailSettingKey::Image,
        ThumbnailCategory::Audio => ThumbnailSettingKey::Audio,
        ThumbnailCategory::Video => ThumbnailSettingKey::Video,
    }
}

/// 只有文件类型图标才需要请求缩略图；目录、应用图标和已有的 thumbnail 描述符直接渲染。
pub fn thumbnail_category(entry: &ThumbnailEntry) -> Option<ThumbnailCategory> {
    if entry.kind == "directory" || entry.icon.variant != "fileType" {
        return None;
    }
    thumbnail_category_for_icon_key(entry.icon.key.as_deref())
}

/// 总开关关闭时全部隐藏；分类开关只影响对应类型。
pub fn should_show_thumbnail(entry: &ThumbnailEntry, settings: &ThumbnailSettings) -> bool {
    if !settings.document_thumbnails {
        return false;
    }
    let Some(category) = thumbnail_category(entry) else {
        return false;
    };
    settings.get(thumbnail_setting_key(category))
}

pub const MIN_THUMBNAIL_SCALE: f64 = 2.0;
pub const MAX_THUMBNAIL_PIXEL_SIZE: f64 = 2048.0;

/// 按 CSS 显示尺寸与设备像素比计算缩略图请求像素尺寸：
/// 至少 2x（即使 1x 屏也按 2x 生成，避免缩放发虚），上限 2048。
pub fn thumbnail_pixel_size(css_size: f64, device_pixel_ratio: f64) -> i64 {
    thumbnail_pixel_size_with_cap(css_size, device_pixel_ratio, MAX_THUMBNAIL_PIXEL_SIZE)
}

pub fn thumbnail_pixel_size_with_cap(css_size: f64, device_pixel_ratio: f64, cap: f64) -> i64 {
    let dpr = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0.0 {
        device_pixel_ratio
    } else {
        1.0
    };
    let scale = dpr.max(MIN_THUMBNAIL_SCALE);
    let css = if css_size.is_finite() && css_size > 0.0 {
        css_size
    } else {
        1.0
    };
    let requested = (css * scale).ceil() as i64;
    let max = if cap.is_finite() && cap > 0.0 {
        cap.floor() as i64
    } else {
        MAX_THUMBNAIL_PIXEL_SIZE as i64
    };
    requested.min(max).max(1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResolveThumbnailOptions {
    pub device_pixel_ratio: Option<f64>,
    pub min_pixel_size: Option<f64>,
    pub cap: Option<f64>,
}

/// 组合 CSS 尺寸计算与调用方指定的最小像素尺寸，仍受 2048 上限约束。
pub fn resolve_thumbnail_pixel_size(css_size: f64, options: &ResolveThumbnailOptions) -> i64 {
    let cap = options.cap.unwrap_or(MAX_THUMBNAIL_PIXEL_SIZE);
    let computed =
        thumbnail_pixel_size_with_cap(css_size, options.device_pixel_ratio.unwrap_or(1.0), cap)
            as f64;
    let min = options.min_pixel_size.unwrap_or(0.0).max(0.0).floor();
    let result = cap.min(computed.max(min));
    result as i64
}

// ---- thumbnail-settings.ts 的纯逻辑部分 ----

/// 设置库字符串布尔解析：true/1 为真，false/0 为假，其余回退默认值。
pub fn parse_bool_setting(raw: Option<&str>, fallback: bool) -> bool {
    let Some(raw) = raw else {
        return fallback;
    };
    match raw.to_lowercase().as_str() {
        "true" | "1" => true,
        "false" | "0" => false,
        _ => fallback,
    }
}

/// 把设置页已读到的原始值同步到设置结构；返回新设置与是否发生变化。
pub fn apply_thumbnail_settings(
    current: &ThumbnailSettings,
    raw: &BTreeMap<ThumbnailSettingKey, Option<String>>,
) -> (ThumbnailSettings, bool) {
    let mut next = current.clone();
    let mut changed = false;
    for key in THUMBNAIL_SETTING_KEYS {
        let Some(value) = raw.get(&key) else {
            continue;
        };
        let fallback = current.get(key);
        let parsed = parse_bool_setting(value.as_deref(), fallback);
        if next.get(key) != parsed {
            next.set(key, parsed);
            changed = true;
        }
    }
    (next, changed)
}

/// 立即更新单个开关（持久化由调用方负责）。
pub fn with_thumbnail_setting(
    settings: &ThumbnailSettings,
    key: ThumbnailSettingKey,
    checked: bool,
) -> ThumbnailSettings {
    let mut next = settings.clone();
    next.set(key, checked);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, key: &str, variant: &str) -> ThumbnailEntry {
        ThumbnailEntry {
            kind: kind.to_owned(),
            icon: ThumbnailIcon {
                variant: variant.to_owned(),
                key: Some(key.to_owned()),
            },
        }
    }

    #[test]
    fn thumbnail_category_maps_icon_keys() {
        assert_eq!(
            thumbnail_category(&entry("file", "image", "fileType")),
            Some(ThumbnailCategory::Image)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "webimage", "fileType")),
            Some(ThumbnailCategory::Image)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "video", "fileType")),
            Some(ThumbnailCategory::Video)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "audio", "fileType")),
            Some(ThumbnailCategory::Audio)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "pdf", "fileType")),
            Some(ThumbnailCategory::Pdf)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "doc", "fileType")),
            Some(ThumbnailCategory::Office)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "sheet", "fileType")),
            Some(ThumbnailCategory::Office)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "slide", "fileType")),
            Some(ThumbnailCategory::Office)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "text", "fileType")),
            Some(ThumbnailCategory::Text)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "markdown", "fileType")),
            Some(ThumbnailCategory::Text)
        );
        assert_eq!(
            thumbnail_category(&entry("file", "archive", "fileType")),
            None
        );
        assert_eq!(
            thumbnail_category(&entry("directory", "folder", "fileType")),
            None
        );
        assert_eq!(
            thumbnail_category(&entry("file", "image", "thumbnail")),
            None
        );
        assert_eq!(
            thumbnail_setting_key(ThumbnailCategory::Image),
            ThumbnailSettingKey::Image
        );
    }

    #[test]
    fn thumbnail_master_switch_off_hides_all() {
        let off = ThumbnailSettings {
            document_thumbnails: false,
            ..ThumbnailSettings::default()
        };
        for key in ["image", "video", "audio", "pdf", "doc", "text"] {
            assert!(
                !should_show_thumbnail(&entry("file", key, "fileType"), &off),
                "{key}"
            );
        }
    }

    #[test]
    fn thumbnail_category_switches_independent() {
        let only_images = ThumbnailSettings {
            document_thumbnails_image: true,
            document_thumbnails_video: false,
            document_thumbnails_audio: false,
            ..ThumbnailSettings::default()
        };
        assert!(should_show_thumbnail(
            &entry("file", "image", "fileType"),
            &only_images
        ));
        assert!(!should_show_thumbnail(
            &entry("file", "video", "fileType"),
            &only_images
        ));
        assert!(!should_show_thumbnail(
            &entry("file", "audio", "fileType"),
            &only_images
        ));
        assert!(!should_show_thumbnail(
            &entry("directory", "image", "fileType"),
            &only_images
        ));
    }

    #[test]
    fn thumbnail_pixel_size_dpr_min2x_cap() {
        assert_eq!(thumbnail_pixel_size(44.0, 1.0), 88);
        assert_eq!(thumbnail_pixel_size(44.0, 2.0), 88);
        assert_eq!(thumbnail_pixel_size(44.0, 3.0), 132);
        assert_eq!(thumbnail_pixel_size(56.0, 2.0), 112);
        assert_eq!(thumbnail_pixel_size(16.0, 2.0), 32);
        assert_eq!(thumbnail_pixel_size(1500.0, 2.0), 2048);
        assert_eq!(thumbnail_pixel_size(44.0, 0.0), 88);
        assert_eq!(thumbnail_pixel_size(0.0, 2.0), 2);
        assert_eq!(thumbnail_pixel_size(44.2, 2.0), 89);
    }

    #[test]
    fn resolve_thumbnail_pixel_size_min_and_cap() {
        assert_eq!(
            resolve_thumbnail_pixel_size(
                96.0,
                &ResolveThumbnailOptions {
                    device_pixel_ratio: Some(2.0),
                    min_pixel_size: Some(2048.0),
                    cap: None,
                }
            ),
            2048
        );
        assert_eq!(
            resolve_thumbnail_pixel_size(
                56.0,
                &ResolveThumbnailOptions {
                    device_pixel_ratio: Some(2.0),
                    min_pixel_size: Some(256.0),
                    cap: None,
                }
            ),
            256
        );
        assert_eq!(
            resolve_thumbnail_pixel_size(
                44.0,
                &ResolveThumbnailOptions {
                    device_pixel_ratio: Some(2.0),
                    min_pixel_size: None,
                    cap: None,
                }
            ),
            88
        );
        assert_eq!(
            resolve_thumbnail_pixel_size(
                1500.0,
                &ResolveThumbnailOptions {
                    device_pixel_ratio: Some(2.0),
                    min_pixel_size: Some(4096.0),
                    cap: None,
                }
            ),
            2048
        );
    }

    #[test]
    fn apply_thumbnail_settings_parses_and_reports_changes() {
        let current = ThumbnailSettings::default();
        let raw = BTreeMap::from([
            (ThumbnailSettingKey::Video, Some("false".to_owned())),
            (ThumbnailSettingKey::Image, Some("1".to_owned())),
            (ThumbnailSettingKey::Pdf, Some("true".to_owned())),
        ]);
        let (next, changed) = apply_thumbnail_settings(&current, &raw);
        assert!(changed);
        assert!(!next.document_thumbnails_video);
        assert!(next.document_thumbnails_image);
        assert!(next.document_thumbnails_pdf);
        let (same, changed_again) = apply_thumbnail_settings(&next, &raw);
        assert!(!changed_again);
        assert_eq!(same, next);
        assert!(parse_bool_setting(Some("TRUE"), false));
        assert!(!parse_bool_setting(Some("0"), true));
        assert!(parse_bool_setting(Some("garbage"), true));
        assert!(
            !with_thumbnail_setting(&current, ThumbnailSettingKey::Master, false)
                .document_thumbnails
        );
    }
}

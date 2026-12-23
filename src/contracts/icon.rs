use serde::{Deserialize, Serialize};

use crate::EntryKind;

/// 系统能直接解码的位图图片扩展名（小写、不含点）。
///
/// 分类（图标类型）和缩略图生成（缓存前缀与渲染方式）都以这张表为准，
/// 两处各自维护一份的话，新增格式时必然漏掉一边。
pub const RASTER_IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "png", "apng", "gif", "bmp", "dib", "tiff", "tif", "webp", "heic",
    "heif", "heics", "heifs", "avif", "avifs", "jxl", "jp2", "j2k", "jpf", "jpx", "ppm", "pgm",
    "pbm", "pnm", "pam", "tga", "dds", "ico", "icns", "3fr", "arw", "bay", "cr2", "cr3", "crw",
    "dcr", "dng", "erf", "fff", "gpr", "iiq", "k25", "kdc", "mef", "mos", "mrw", "nef", "nrw",
    "orf", "pef", "raf", "raw", "rw2", "rwl", "sr2", "srf", "srw", "x3f", "image",
];

/// 矢量图片扩展名，缩略图交给系统 Quick Look 渲染。
pub const SVG_IMAGE_EXTENSIONS: &[&str] = &["svg", "svgz"];

/// 该扩展名（小写、不含点）是否属于图片类型。
pub fn is_image_extension(ext: &str) -> bool {
    RASTER_IMAGE_EXTENSIONS.contains(&ext) || SVG_IMAGE_EXTENSIONS.contains(&ext)
}

/// 该扩展名是否属于需要按位图解码的图片类型（不含矢量图）。
pub fn is_raster_image_extension(ext: &str) -> bool {
    RASTER_IMAGE_EXTENSIONS.contains(&ext)
}

/// 该扩展名是否属于矢量图片。
pub fn is_svg_image_extension(ext: &str) -> bool {
    SVG_IMAGE_EXTENSIONS.contains(&ext)
}

/// 路径 → 图标描述符。实现放在 `src/icons`，`fs-core` 只通过这个契约调用。
pub trait IconClassifier: Send + Sync {
    fn classify(&self, path: &str, kind: EntryKind) -> IconDescriptor;
}

/// 图标的纯数据描述。分支只允许发生在 variant 上，渲染方按 variant 固定：
/// 矢量 variant 由前端内联 SVG 绘制，位图 variant 由 Rust/Swift 生成后交给前端显示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "variant", rename_all = "camelCase")]
pub enum IconDescriptor {
    Glyph {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tint: Option<String>,
    },
    FileType {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        badge: Option<String>,
    },
    Composite {
        base: Box<IconDescriptor>,
        badge: String,
    },
    Folder {
        style: FolderStyle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cover: Option<String>,
    },
    AppIcon {
        path: String,
    },
    Thumbnail {
        path: String,
        fit: ThumbnailFit,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderStyle {
    Default,
    Frosted,
    Skeuomorphic,
    Portfolio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThumbnailFit {
    Contain,
    Cover,
}

impl IconDescriptor {
    /// 位图 variant 需要 Rust/Swift 生成像素；其余由前端内联 SVG 绘制。
    pub fn is_bitmap(&self) -> bool {
        match self {
            Self::AppIcon { .. } | Self::Thumbnail { .. } => true,
            Self::Folder { style, .. } => *style != FolderStyle::Default,
            Self::Glyph { .. } | Self::FileType { .. } | Self::Composite { .. } => false,
        }
    }

    /// 未知类型统一回退到通用文件图标。
    pub fn fallback() -> Self {
        Self::FileType {
            key: "generic".into(),
            badge: None,
        }
    }
}

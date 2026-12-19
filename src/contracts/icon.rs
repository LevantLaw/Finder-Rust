use serde::{Deserialize, Serialize};
use specta::Type;

use crate::EntryKind;

/// 路径 → 图标描述符。实现放在 `src/icons`，`fs-core` 只通过这个契约调用。
pub trait IconClassifier: Send + Sync {
    fn classify(&self, path: &str, kind: EntryKind) -> IconDescriptor;
}

/// 图标的纯数据描述。分支只允许发生在 variant 上，渲染方按 variant 固定：
/// 矢量 variant 由前端内联 SVG 绘制，位图 variant 由 Rust/Swift 生成后交给前端显示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FolderStyle {
    Default,
    Frosted,
    Skeuomorphic,
    Portfolio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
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

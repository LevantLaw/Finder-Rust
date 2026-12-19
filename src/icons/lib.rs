//! 图标分类：把路径与条目类型映射成 [`IconDescriptor`]（纯数据，不含像素）。
//!
//! 像素渲染不在这个 crate：矢量由前端内联 SVG 绘制，位图由 Rust/Swift 生成。

use std::path::Path;

use contracts::{EntryKind, FolderStyle, IconClassifier, IconDescriptor};

mod classify;

pub use classify::{file_type_key, KNOWN_KEYS};

/// [`IconClassifier`] 的默认实现。
pub struct Classifier;

impl IconClassifier for Classifier {
    fn classify(&self, path: &str, kind: EntryKind) -> IconDescriptor {
        classify(Path::new(path), kind)
    }
}

/// 分类入口。全仓所有视图都从这里拿到图标描述符。
pub fn classify(path: &Path, kind: EntryKind) -> IconDescriptor {
    match kind {
        EntryKind::Directory => folder_descriptor(path),
        EntryKind::File | EntryKind::Symlink | EntryKind::Other => file_descriptor(path),
    }
}

fn folder_descriptor(path: &Path) -> IconDescriptor {
    let is_app_bundle = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
    if is_app_bundle {
        IconDescriptor::AppIcon {
            path: path.to_string_lossy().into_owned(),
        }
    } else {
        IconDescriptor::Folder {
            style: FolderStyle::Default,
            cover: None,
        }
    }
}

fn file_descriptor(path: &Path) -> IconDescriptor {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    IconDescriptor::FileType {
        key: file_type_key(name).to_string(),
        badge: None,
    }
}

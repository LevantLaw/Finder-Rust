//! 「打开方式」菜单与下拉框共用的应用图标：把 `iconBase64` 解码成小位图并按内容缓存。
//!
//! 右键菜单、信息面板和设置页的打开方式都拿到同一份 base64（来自 `applications_for_path`
//! 与 `bundle_infos` 的 128px PNG），解码一次后共享 `Bitmap`。

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use cpui::{Bitmap, IconSource};

use super::*;

static APP_ICON_CACHE: LazyLock<Mutex<HashMap<(usize, u64), Bitmap>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 缓存条目上限：打开方式菜单与设置页的候选应用远少于此。
const MAX_APP_ICON_ENTRIES: usize = 256;

/// 用长度加 FNV-1a 哈希作缓存键，免得把整段 base64 留在缓存里。
fn icon_key(encoded: &str) -> (usize, u64) {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in encoded.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (encoded.len(), hash)
}

/// 解码 `iconBase64` 为位图并缓存；空串或坏数据返回 `None`，由调用方回退到字形图标。
pub(crate) fn app_icon_source(base64: Option<&str>) -> Option<IconSource> {
    let encoded = base64.filter(|encoded| !encoded.is_empty())?;
    let key = icon_key(encoded);
    if let Some(bitmap) = APP_ICON_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
    {
        return Some(IconSource::Bitmap(bitmap.clone()));
    }
    let bytes = images::decode_base64(encoded)?;
    let bitmap = images::decode_bytes(&bytes)?;
    let mut cache = APP_ICON_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if cache.len() >= MAX_APP_ICON_ENTRIES {
        cache.clear();
    }
    cache.insert(key, bitmap.clone());
    Some(IconSource::Bitmap(bitmap))
}

/// 打开方式菜单项的图标：有应用位图用位图，否则回退到通用的应用窗口字形。
pub(crate) fn open_with_icon(ui: &Ui<'_>, base64: Option<&str>) -> IconSource {
    app_icon_source(base64)
        .unwrap_or_else(|| glyph_for_color(ui, "app-window", ui.theme().foreground, 14.0))
}

/// 路径能设默认应用的扩展名（小写，跳过以点开头的隐藏文件）；无扩展名返回 `None`。
pub(super) fn open_with_extension(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().filter(|name| !name.is_empty())?;
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

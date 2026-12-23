//! 位图（缩略图与应用图标）后台解码、带字节/条目上限的 LRU 缓存、失败负缓存与 Waker 唤醒。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use contracts::{IconDescriptor, SettingsStore};
use cpui::Bitmap;

use crate::logic::thumbnail::{
    apply_thumbnail_settings, resolve_thumbnail_pixel_size, should_show_thumbnail,
    ResolveThumbnailOptions, ThumbnailEntry, ThumbnailIcon, ThumbnailSettings,
    THUMBNAIL_SETTING_KEYS,
};
use crate::state::{AppEvent, EventSink, SharedState, ViewEntry};

/// 缓存字节上限（RGBA 像素数据）。
pub const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
/// 缓存条目上限，避免大量小位图撑爆哈希表。
pub const MAX_CACHE_ENTRIES: usize = 512;
/// 失败负缓存条目上限；超过后淘汰最久失败的记录，允许重新尝试。
pub const MAX_FAILED_ENTRIES: usize = 1024;
/// 后台图片解码 worker 数量上限。
pub const MAX_IMAGE_WORKERS: usize = 4;

#[derive(Clone)]
struct CacheEntry {
    bitmap: Bitmap,
    bytes: usize,
    last_used: u64,
}

/// 带字节与条目上限的 LRU 位图缓存；键由路径、类型与像素尺寸组成。
pub struct ImageCache {
    entries: HashMap<String, CacheEntry>,
    pending: HashSet<String>,
    failed: HashMap<String, u64>,
    total_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    max_failed: usize,
    tick: u64,
}

impl ImageCache {
    pub fn new(max_bytes: usize) -> Self {
        Self::with_limits(max_bytes, MAX_CACHE_ENTRIES)
    }

    pub fn with_limits(max_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            pending: HashSet::new(),
            failed: HashMap::new(),
            total_bytes: 0,
            max_bytes,
            max_entries: max_entries.max(1),
            max_failed: MAX_FAILED_ENTRIES,
            tick: 0,
        }
    }

    pub fn get(&mut self, key: &str) -> Option<Bitmap> {
        self.tick += 1;
        let tick = self.tick;
        let entry = self.entries.get_mut(key)?;
        entry.last_used = tick;
        Some(entry.bitmap.clone())
    }

    pub fn insert(&mut self, key: String, bitmap: Bitmap) {
        let bytes = bitmap.rgba().len();
        if bytes > self.max_bytes {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }
        self.failed.remove(&key);
        self.tick += 1;
        self.total_bytes += bytes;
        self.entries.insert(
            key,
            CacheEntry {
                bitmap,
                bytes,
                last_used: self.tick,
            },
        );
        while self.total_bytes > self.max_bytes || self.entries.len() > self.max_entries {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
            }
        }
    }

    /// 标记待加载；已在缓存、已在加载或已记录失败时返回 false。
    pub fn mark_pending(&mut self, key: &str) -> bool {
        if self.entries.contains_key(key)
            || self.pending.contains(key)
            || self.failed.contains_key(key)
        {
            return false;
        }
        self.pending.insert(key.to_owned());
        true
    }

    /// 结束一次加载：成功写入缓存；失败记入负缓存，后续不再重试。
    pub fn finish_pending(&mut self, key: &str, bitmap: Option<Bitmap>) {
        self.pending.remove(key);
        match bitmap {
            Some(bitmap) => self.insert(key.to_owned(), bitmap),
            None => self.mark_failed(key),
        }
    }

    fn mark_failed(&mut self, key: &str) {
        self.tick += 1;
        let tick = self.tick;
        self.failed.insert(key.to_owned(), tick);
        while self.failed.len() > self.max_failed {
            let Some(oldest) = self
                .failed
                .iter()
                .min_by_key(|(_, used)| **used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.failed.remove(&oldest);
        }
    }

    pub fn is_failed(&self, key: &str) -> bool {
        self.failed.contains_key(key)
    }

    /// 该键的位图是否已在缓存里。
    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// 该键是否正在后台加载。
    pub fn is_pending(&self, key: &str) -> bool {
        self.pending.contains(key)
    }

    #[cfg(test)]
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    #[cfg(test)]
    pub fn failed_len(&self) -> usize {
        self.failed.len()
    }
}

/// 后台加载任务描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageKind {
    Thumbnail { path: String, max_pixel_size: u32 },
    AppIcon { path: String },
}

/// 按设置库中的七个缩略图开关键读取策略配置；缺省全部开启。
pub fn read_thumbnail_settings(store: &dyn SettingsStore) -> ThumbnailSettings {
    let mut raw = BTreeMap::new();
    for key in THUMBNAIL_SETTING_KEYS {
        let value = store.get_setting(key.as_str()).ok().flatten();
        raw.insert(key, value);
    }
    apply_thumbnail_settings(&ThumbnailSettings::default(), &raw).0
}

/// 按显示尺寸（CSS 像素）与设备像素比计算缩略图请求像素尺寸，最小 2x、上限 2048。
pub fn thumbnail_pixel_size(
    css_size: f64,
    device_pixel_ratio: f64,
    min_pixel_size: Option<f64>,
) -> u32 {
    resolve_thumbnail_pixel_size(
        css_size,
        &ResolveThumbnailOptions {
            device_pixel_ratio: Some(device_pixel_ratio),
            min_pixel_size,
            cap: None,
        },
    )
    .max(1) as u32
}

/// 把界面条目转成 `logic::thumbnail` 策略使用的形状。
pub fn thumbnail_policy_entry(entry: &ViewEntry) -> ThumbnailEntry {
    ThumbnailEntry {
        kind: entry.kind_str().to_owned(),
        icon: thumbnail_policy_icon(&entry.icon),
    }
}

fn thumbnail_policy_icon(descriptor: &IconDescriptor) -> ThumbnailIcon {
    match descriptor {
        IconDescriptor::FileType { key, .. } => ThumbnailIcon {
            variant: "fileType".to_owned(),
            key: Some(key.clone()),
        },
        IconDescriptor::Composite { base, .. } => thumbnail_policy_icon(base),
        IconDescriptor::Thumbnail { .. } => ThumbnailIcon {
            variant: "thumbnail".to_owned(),
            key: None,
        },
        IconDescriptor::Folder { .. } => ThumbnailIcon {
            variant: "folder".to_owned(),
            key: None,
        },
        IconDescriptor::AppIcon { .. } => ThumbnailIcon {
            variant: "appIcon".to_owned(),
            key: None,
        },
        IconDescriptor::Glyph { .. } => ThumbnailIcon {
            variant: "glyph".to_owned(),
            key: None,
        },
    }
}

/// 位图描述符对应的缓存键与加载任务；纯矢量描述符返回 None。
pub fn request_for_descriptor(
    descriptor: &IconDescriptor,
    max_pixel_size: u32,
) -> Option<(String, ImageKind)> {
    let max_pixel_size = max_pixel_size.max(1);
    match descriptor {
        IconDescriptor::Thumbnail { path, .. } => Some((
            format!("thumb:{path}:{max_pixel_size}"),
            ImageKind::Thumbnail {
                path: path.clone(),
                max_pixel_size,
            },
        )),
        IconDescriptor::AppIcon { path } => Some((
            format!("app:{path}"),
            ImageKind::AppIcon { path: path.clone() },
        )),
        IconDescriptor::Composite { base, .. } => request_for_descriptor(base, max_pixel_size),
        IconDescriptor::Folder {
            cover: Some(path), ..
        } => Some((
            format!("thumb:{path}:{max_pixel_size}"),
            ImageKind::Thumbnail {
                path: path.clone(),
                max_pixel_size,
            },
        )),
        _ => None,
    }
}

/// 顺着 `Composite` 找到最终 base：角标不改变图标语义，分类与请求都按 base 判定。
fn resolved_base(descriptor: &IconDescriptor) -> &IconDescriptor {
    let mut current = descriptor;
    while let IconDescriptor::Composite { base, .. } = current {
        current = base;
    }
    current
}

/// 按缩略图策略过滤后生成请求：文件类型图标受总开关与分类开关约束，
/// 显式的 thumbnail/folder cover 描述符只受总开关约束。
pub fn request_for_entry(
    entry: &ViewEntry,
    settings: &ThumbnailSettings,
    max_pixel_size: u32,
) -> Option<(String, ImageKind)> {
    // `.app` 显示系统原生应用图标（NSWorkspace），不生成缩略图，也不受缩略图开关影响；
    // 指向应用的替身/软链同样按应用图标处理。
    if matches!(resolved_base(&entry.icon), IconDescriptor::AppIcon { .. }) {
        return request_for_descriptor(&entry.icon, max_pixel_size);
    }
    let policy_entry = thumbnail_policy_entry(entry);
    if policy_entry.icon.variant == "fileType" {
        if !should_show_thumbnail(&policy_entry, settings) {
            return None;
        }
        let max_pixel_size = max_pixel_size.max(1);
        let path = entry.logic.path.clone();
        return Some((
            format!("thumb:{path}:{max_pixel_size}"),
            ImageKind::Thumbnail {
                path,
                max_pixel_size,
            },
        ));
    } else {
        let has_thumbnail = matches!(
            &entry.icon,
            IconDescriptor::Thumbnail { .. }
                | IconDescriptor::Folder { cover: Some(_), .. }
                | IconDescriptor::Composite { .. }
        );
        if !has_thumbnail || !settings.document_thumbnails {
            return None;
        }
    }
    request_for_descriptor(&entry.icon, max_pixel_size)
}

struct ImageJob {
    key: String,
    kind: ImageKind,
}

type Decoder = Arc<dyn Fn(&ImageKind) -> Option<Bitmap> + Send + Sync>;

/// 固定数量 worker 的后台图片解码器，避免每个可见行直接创建线程。
pub struct ImageLoader {
    tx: Mutex<Option<Sender<ImageJob>>>,
}

impl ImageLoader {
    pub fn new(services: Arc<app_services::FinderServices>, sink: Arc<EventSink>) -> Self {
        let decoder: Decoder = Arc::new(move |kind| decode_image(&services, kind));
        Self::with_decoder(decoder, sink, MAX_IMAGE_WORKERS)
    }

    pub fn with_decoder(decoder: Decoder, sink: Arc<EventSink>, workers: usize) -> Self {
        let (tx, rx) = mpsc::channel::<ImageJob>();
        let rx = Arc::new(Mutex::new(rx));
        for index in 0..workers.max(1) {
            let rx = Arc::clone(&rx);
            let decoder = Arc::clone(&decoder);
            let sink = Arc::clone(&sink);
            let spawned = std::thread::Builder::new()
                .name(format!("finder-image-{index}"))
                .spawn(move || loop {
                    let job = {
                        let guard = rx.lock().unwrap_or_else(|poison| poison.into_inner());
                        guard.recv()
                    };
                    let Ok(job) = job else {
                        break;
                    };
                    let bitmap = decoder(&job.kind);
                    sink.send(AppEvent::ImageLoaded {
                        key: job.key,
                        bitmap,
                    });
                });
            if let Err(err) = spawned {
                eprintln!("image worker {index} failed to start: {err}");
            }
        }
        Self {
            tx: Mutex::new(Some(tx)),
        }
    }

    /// 把加载任务排入队列；worker 在后台解码并发送 `ImageLoaded`。
    pub fn submit(&self, key: String, kind: ImageKind) {
        let guard = self.tx.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(tx) = guard.as_ref() {
            let _ = tx.send(ImageJob { key, kind });
        }
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        // 丢弃发送端后，阻塞在 recv 上的 worker 会收到断开信号并退出。
        let mut guard = self.tx.lock().unwrap_or_else(|poison| poison.into_inner());
        guard.take();
    }
}

/// 在后台队列加载并解码位图，完成后发送 `ImageLoaded` 并唤醒界面。
pub fn spawn_image_load(shared: &SharedState, key: String, kind: ImageKind) {
    shared.image_loader.submit(key, kind);
}

fn decode_image(services: &app_services::FinderServices, kind: &ImageKind) -> Option<Bitmap> {
    match kind {
        ImageKind::Thumbnail {
            path,
            max_pixel_size,
        } => {
            let cache_path = services
                .thumbnail(path.clone(), Some(*max_pixel_size))
                .ok()
                .flatten()?;
            let bytes = std::fs::read(cache_path).ok()?;
            decode_bytes(&bytes)
        }
        ImageKind::AppIcon { path } => {
            let encoded = services.icon_for_path(path.clone())?;
            let bytes = decode_base64(&encoded)?;
            Bitmap::from_png(&bytes).ok()
        }
    }
}

/// 按文件头把 PNG/JPEG/WEBP 字节解码为位图，其余格式按 PNG 再试一次。
pub fn decode_bytes(bytes: &[u8]) -> Option<Bitmap> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Bitmap::from_png(bytes).ok();
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Bitmap::from_jpeg(bytes).ok();
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Bitmap::from_webp(bytes).ok();
    }
    Bitmap::from_png(bytes).ok()
}

/// 最小 base64 解码（支持标准与 URL 安全字符、忽略空白与填充）。
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        } as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::sort::FileEntry as LogicFileEntry;
    use contracts::{AppError, EntryKind};

    fn bitmap(width: u32, height: u32, fill: u8) -> Bitmap {
        let pixels = vec![fill; (width * height * 4) as usize];
        Bitmap::from_rgba(width, height, pixels).expect("valid rgba")
    }

    fn view_entry(kind: EntryKind, icon: IconDescriptor) -> ViewEntry {
        ViewEntry {
            logic: LogicFileEntry {
                name: "file".to_owned(),
                path: "/tmp/file".to_owned(),
                kind: match kind {
                    EntryKind::File => crate::logic::sort::EntryKind::File,
                    EntryKind::Directory => crate::logic::sort::EntryKind::Directory,
                    EntryKind::Symlink => crate::logic::sort::EntryKind::Symlink,
                    EntryKind::Other => crate::logic::sort::EntryKind::Other,
                },
                size: 0.0,
                modified_ms: None,
                created_ms: None,
            },
            icon,
        }
    }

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

    #[test]
    fn lru_evicts_oldest_and_respects_byte_cap() {
        let mut cache = ImageCache::new(8);
        cache.insert("a".into(), bitmap(1, 1, 1));
        cache.insert("b".into(), bitmap(1, 1, 2));
        assert_eq!(cache.len(), 2);
        assert!(cache.get("a").is_some());
        // 再插入 4 字节，应淘汰最久未使用的 b。
        cache.insert("c".into(), bitmap(1, 1, 3));
        assert!(cache.get("b").is_none());
        assert!(cache.get("a").is_some());
        assert!(cache.get("c").is_some());
        assert!(cache.total_bytes() <= 8);
        assert!(!cache.mark_pending("a"));
        assert!(cache.mark_pending("d"));
        assert!(!cache.mark_pending("d"));
    }

    #[test]
    fn cache_respects_entry_cap() {
        let mut cache = ImageCache::with_limits(usize::MAX, 2);
        cache.insert("a".into(), bitmap(1, 1, 1));
        cache.insert("b".into(), bitmap(1, 1, 2));
        assert!(cache.get("a").is_some());
        cache.insert("c".into(), bitmap(1, 1, 3));
        assert_eq!(cache.len(), 2);
        assert!(cache.get("b").is_none());
        assert!(cache.get("a").is_some());
        assert!(cache.get("c").is_some());
    }

    #[test]
    fn failed_loads_are_cached_and_not_retried() {
        let mut cache = ImageCache::new(1024);
        assert!(cache.mark_pending("bad"));
        cache.finish_pending("bad", None);
        assert!(cache.is_failed("bad"));
        assert!(!cache.mark_pending("bad"));
        assert!(cache.get("bad").is_none());

        // 成功结果会清除同键的失败记录。
        let mut cache = ImageCache::new(1024);
        cache.finish_pending("recovered", None);
        assert!(!cache.mark_pending("recovered"));
        cache.insert("recovered".into(), bitmap(1, 1, 1));
        assert!(!cache.is_failed("recovered"));
    }

    #[test]
    fn failure_cache_is_bounded() {
        let mut cache = ImageCache::new(1024);
        for index in 0..=MAX_FAILED_ENTRIES {
            cache.finish_pending(&format!("bad-{index}"), None);
        }
        assert_eq!(cache.failed_len(), MAX_FAILED_ENTRIES);
        assert!(!cache.is_failed("bad-0"));
        assert!(cache.is_failed(&format!("bad-{MAX_FAILED_ENTRIES}")));
    }

    #[test]
    fn request_for_descriptor_embeds_pixel_size() {
        let thumb = IconDescriptor::Thumbnail {
            path: "/tmp/pic.png".into(),
            fit: contracts::ThumbnailFit::Cover,
        };
        let (key, kind) = request_for_descriptor(&thumb, 512).unwrap();
        assert_eq!(key, "thumb:/tmp/pic.png:512");
        assert_eq!(
            kind,
            ImageKind::Thumbnail {
                path: "/tmp/pic.png".into(),
                max_pixel_size: 512
            }
        );
        let cover = IconDescriptor::Folder {
            style: contracts::FolderStyle::Default,
            cover: Some("/tmp/cover.jpg".into()),
        };
        assert_eq!(
            request_for_descriptor(&cover, 88).unwrap().0,
            "thumb:/tmp/cover.jpg:88"
        );
        let composite = IconDescriptor::Composite {
            base: Box::new(IconDescriptor::AppIcon {
                path: "/Applications/A.app".into(),
            }),
            badge: "badge".into(),
        };
        assert_eq!(
            request_for_descriptor(&composite, 64).unwrap().0,
            "app:/Applications/A.app"
        );
        assert!(request_for_descriptor(&IconDescriptor::fallback(), 64).is_none());
    }

    #[test]
    fn request_for_entry_applies_thumbnail_settings() {
        let image = view_entry(
            EntryKind::File,
            IconDescriptor::FileType {
                key: "image".into(),
                badge: None,
            },
        );
        let defaults = ThumbnailSettings::default();
        let (key, _) = request_for_entry(&image, &defaults, 88).unwrap();
        assert_eq!(key, "thumb:/tmp/file:88");

        let image_off = ThumbnailSettings {
            document_thumbnails_image: false,
            ..ThumbnailSettings::default()
        };
        assert!(request_for_entry(&image, &image_off, 88).is_none());

        let master_off = ThumbnailSettings {
            document_thumbnails: false,
            ..ThumbnailSettings::default()
        };
        assert!(request_for_entry(&image, &master_off, 88).is_none());

        // 目录不生成缩略图。
        let directory = view_entry(
            EntryKind::Directory,
            IconDescriptor::FileType {
                key: "image".into(),
                badge: None,
            },
        );
        assert!(request_for_entry(&directory, &defaults, 88).is_none());

        // 非缩略图分类的通用文件图标也不请求。
        let generic = view_entry(
            EntryKind::File,
            IconDescriptor::FileType {
                key: "generic".into(),
                badge: None,
            },
        );
        assert!(request_for_entry(&generic, &defaults, 88).is_none());

        // 显式 cover 只受总开关约束。
        let folder = view_entry(
            EntryKind::Directory,
            IconDescriptor::Folder {
                style: contracts::FolderStyle::Default,
                cover: Some("/tmp/cover.png".into()),
            },
        );
        assert!(request_for_entry(&folder, &defaults, 128).is_some());
        assert!(request_for_entry(&folder, &master_off, 128).is_none());

        // `.app` 用系统原生应用图标：不受缩略图总开关或分类开关约束。
        let app = view_entry(
            EntryKind::Directory,
            IconDescriptor::AppIcon {
                path: "/Applications/Demo.app".into(),
            },
        );
        for settings in [&defaults, &master_off, &image_off] {
            let (key, kind) = request_for_entry(&app, settings, 88).expect("app icon request");
            assert_eq!(key, "app:/Applications/Demo.app");
            assert!(
                matches!(kind, ImageKind::AppIcon { path } if path == "/Applications/Demo.app")
            );
        }

        // 带替身角标的条目按最终 base 判定分类：指向图片的替身仍受「图片」开关约束。
        let alias_image = view_entry(
            EntryKind::Symlink,
            IconDescriptor::Composite {
                base: Box::new(IconDescriptor::FileType {
                    key: "image".into(),
                    badge: None,
                }),
                badge: "alias".into(),
            },
        );
        assert_eq!(
            request_for_entry(&alias_image, &defaults, 88)
                .expect("alias image request")
                .0,
            "thumb:/tmp/file:88"
        );
        assert!(request_for_entry(&alias_image, &image_off, 88).is_none());
        assert!(request_for_entry(&alias_image, &master_off, 88).is_none());

        // 指向应用的替身走应用图标，不受缩略图开关影响。
        let alias_app = view_entry(
            EntryKind::Symlink,
            IconDescriptor::Composite {
                base: Box::new(IconDescriptor::AppIcon {
                    path: "/Applications/Demo.app".into(),
                }),
                badge: "alias".into(),
            },
        );
        for settings in [&defaults, &master_off, &image_off] {
            let (key, kind) = request_for_entry(&alias_app, settings, 88).expect("alias app");
            assert_eq!(key, "app:/Applications/Demo.app");
            assert!(matches!(kind, ImageKind::AppIcon { .. }));
        }
    }

    #[test]
    fn thumbnail_pixel_size_uses_dpr_and_cap() {
        assert_eq!(thumbnail_pixel_size(44.0, 1.0, None), 88);
        assert_eq!(thumbnail_pixel_size(44.0, 3.0, None), 132);
        assert_eq!(thumbnail_pixel_size(44.0, 2.0, Some(256.0)), 256);
        assert_eq!(thumbnail_pixel_size(1500.0, 2.0, None), 2048);
        assert_eq!(thumbnail_pixel_size(0.0, 0.0, None), 2);
    }

    #[test]
    fn read_thumbnail_settings_reads_setting_keys() {
        let store = FakeSettings(HashMap::from([
            ("document_thumbnails".to_owned(), "true".to_owned()),
            ("document_thumbnails_pdf".to_owned(), "false".to_owned()),
            ("document_thumbnails_video".to_owned(), "0".to_owned()),
            ("document_thumbnails_audio".to_owned(), "TRUE".to_owned()),
        ]));
        let settings = read_thumbnail_settings(&store);
        assert!(settings.document_thumbnails);
        assert!(!settings.document_thumbnails_pdf);
        assert!(!settings.document_thumbnails_video);
        assert!(settings.document_thumbnails_audio);
        assert!(settings.document_thumbnails_image);
    }

    #[test]
    fn image_loader_limits_concurrent_workers() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;

        let (tx, rx) = mpsc::channel();
        let sink = Arc::new(EventSink::new(tx));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let decode_active = Arc::clone(&active);
        let decode_peak = Arc::clone(&peak);
        let decoder: Decoder = Arc::new(move |_kind: &ImageKind| {
            let now = decode_active.fetch_add(1, Ordering::SeqCst) + 1;
            decode_peak.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            decode_active.fetch_sub(1, Ordering::SeqCst);
            Some(bitmap(1, 1, 7))
        });
        let loader = ImageLoader::with_decoder(decoder, sink, 3);
        for index in 0..12 {
            loader.submit(
                format!("job-{index}"),
                ImageKind::AppIcon {
                    path: format!("/tmp/{index}"),
                },
            );
        }
        let mut received = 0;
        while received < 12 {
            let event = rx
                .recv_timeout(Duration::from_secs(5))
                .expect("image event");
            match event.event {
                AppEvent::ImageLoaded { bitmap, .. } => {
                    assert!(bitmap.is_some());
                    received += 1;
                }
                other => panic!("unexpected event: {other:?}"),
            }
        }
        let peak = peak.load(Ordering::SeqCst);
        assert!(peak <= 3, "worker peak {peak} exceeded limit");
        assert!(peak >= 2, "expected parallel workers, peak was {peak}");
    }

    #[test]
    fn decodes_base64() {
        assert_eq!(decode_base64("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("aGVs\nbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("!!!"), None);
    }
}

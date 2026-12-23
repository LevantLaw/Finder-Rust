//! 进程内读取 macOS 应用/文件图标：直接用 AppKit 的 `NSWorkspace.iconForFile` 绘制到
//! 指定像素的位图，再编码成 PNG base64。取代原先每个图标都起 `osascript -l JavaScript`
//! 子进程的做法（单次冷启动数百毫秒），并带一层按「路径 + 修改时间」索引的磁盘缓存，
//! 重启后再次命中即可零系统调用。
//!
//! 非 macOS 平台整体退化为全 `None`，保持上层调用无需区分平台。

/// 生成图标的像素边长：Retina 下菜单行与列表取 128 足够清晰。
const ICON_SIZE: usize = 128;

pub(crate) fn fetch_icons(paths: &[String]) -> Vec<Option<String>> {
    platform::fetch_icons(paths, ICON_SIZE)
}

#[cfg(target_os = "macos")]
mod platform {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSBitmapImageRepPropertyKey,
        NSDeviceRGBColorSpace, NSGraphicsContext, NSImage, NSWorkspace,
    };
    use objc2_foundation::{
        NSData, NSDataBase64EncodingOptions, NSDictionary, NSPoint, NSRect, NSSize, NSString,
    };

    pub(super) fn fetch_icons(paths: &[String], size: usize) -> Vec<Option<String>> {
        autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            paths
                .iter()
                .map(|path| fetch_one(&workspace, path, size))
                .collect()
        })
    }

    fn fetch_one(workspace: &NSWorkspace, path: &str, size: usize) -> Option<String> {
        let mtime = mtime_of(path);
        if let Some(cached) = read_disk_cache(path, mtime) {
            return Some(cached);
        }
        let encoded = render(workspace, path, size)?;
        write_disk_cache(path, mtime, &encoded);
        Some(encoded)
    }

    /// `NSWorkspace.iconForFile` → 绘制到 `size×size` 位图 → PNG → base64。
    fn render(workspace: &NSWorkspace, path: &str, size: usize) -> Option<String> {
        let icon: Retained<NSImage> = workspace.iconForFile(&NSString::from_str(path));
        let rep = build_rep(size)?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        let previous = NSGraphicsContext::currentContext();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let side = size as f64;
        icon.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side)));
        NSGraphicsContext::setCurrentContext(previous.as_deref());
        let props: Retained<NSDictionary<NSBitmapImageRepPropertyKey, AnyObject>> =
            NSDictionary::new();
        let data =
            unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
        Some(encode_base64(&data))
    }

    fn build_rep(size: usize) -> Option<Retained<NSBitmapImageRep>> {
        let bytes_per_row = (size * 4) as isize;
        unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                size as isize,
                size as isize,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                bytes_per_row,
                32,
            )
        }
    }

    fn encode_base64(data: &NSData) -> String {
        data.base64EncodedStringWithOptions(NSDataBase64EncodingOptions(0))
            .to_string()
    }

    fn mtime_of(path: &str) -> Option<SystemTime> {
        std::fs::metadata(path)
            .ok()
            .and_then(|meta| meta.modified().ok())
    }

    // ---- 磁盘缓存：路径 + 修改时间 → base64 文本 ----
    //
    // 每项一个文件，按哈希命名；修改时间变大会生成新文件，旧文件不主动回收。
    // ponytail: 不做文件数上限；应用图标总量小，需要时再加定期清理。

    fn cache_dir() -> Option<PathBuf> {
        if let Some(custom) = std::env::var_os("FINDER_RUST_APP_ICON_CACHE") {
            return Some(PathBuf::from(custom));
        }
        super::super::default_db_path()
            .parent()
            .map(|dir| dir.join("appicons"))
    }

    fn cache_file(path: &str, mtime: Option<SystemTime>) -> Option<PathBuf> {
        let mut hasher = DefaultHasher::new();
        path.hash(&mut hasher);
        if let Some(stamp) = mtime.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
            stamp.as_nanos().hash(&mut hasher);
        }
        let name = format!("{:016x}.b64", hasher.finish());
        Some(cache_dir()?.join(name))
    }

    fn read_disk_cache(path: &str, mtime: Option<SystemTime>) -> Option<String> {
        let file = cache_file(path, mtime)?;
        let text = std::fs::read_to_string(file).ok()?;
        (!text.trim().is_empty()).then_some(text)
    }

    fn write_disk_cache(path: &str, mtime: Option<SystemTime>, encoded: &str) {
        let Some(file) = cache_file(path, mtime) else {
            return;
        };
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(file, encoded);
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    pub(super) fn fetch_icons(paths: &[String], _size: usize) -> Vec<Option<String>> {
        vec![None; paths.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_returns_empty() {
        assert!(fetch_icons(&[]).is_empty());
    }

    /// 冒烟 + 基准：真实读取系统应用图标，验证返回合法 PNG base64，并打印冷/热耗时。
    /// `FINDER_RUST_ICON_BENCH=1 cargo test -p settings -- --ignored --nocapture icon_bench`
    #[test]
    #[ignore]
    fn icon_bench_cold_and_warm() {
        if std::env::var_os("FINDER_RUST_ICON_BENCH").is_none() {
            return;
        }
        let mut paths: Vec<String> = Vec::new();
        for root in [
            "/System/Applications",
            "/System/Applications/Utilities",
            "/Applications",
        ] {
            if let Ok(read) = std::fs::read_dir(root) {
                for entry in read.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("app") {
                        paths.push(path.to_string_lossy().into_owned());
                    }
                }
            }
            if paths.len() >= 50 {
                break;
            }
        }
        paths.truncate(50);

        let cold = std::time::Instant::now();
        let first = fetch_icons(&paths);
        let cold_ms = cold.elapsed().as_secs_f64() * 1000.0;
        assert!(
            first
                .iter()
                .any(|icon| icon.as_ref().is_some_and(|i| i.starts_with("iVBOR"))),
            "expected at least one PNG base64 icon"
        );

        let warm = std::time::Instant::now();
        let _ = fetch_icons(&paths);
        let warm_ms = warm.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "icon_bench: {} icons cold={cold_ms:.1}ms warm={warm_ms:.1}ms",
            paths.len()
        );
    }
}

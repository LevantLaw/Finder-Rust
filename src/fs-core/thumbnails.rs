//! 缩略图缓存与解码限制：内存 LRU（200 条 / 16MB）、磁盘缓存（256MB，裁到 80%）、
//! 输入 32MB 上限、工作集估算与并发闸门。生成优先用系统 sips，失败后回退 QuickLook。

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use contracts::AppError;

pub const MAX_MEMORY_ENTRIES: usize = 200;
pub const MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;
pub const DEFAULT_MAX_DISK_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_DISK_TARGET_RATIO: f64 = 0.8;
pub const MAX_ENCODED_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_OUTPUT_EDGE: u32 = 2048;
pub const MAX_WORKING_BYTES: u64 = 128 * 1024 * 1024;
pub const DECODE_CONCURRENCY: usize = 2;
const FAILURE_TTL: Duration = Duration::from_secs(60);
const EXTERNAL_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_STRIPES: usize = 64;

#[derive(Debug, Clone)]
pub struct ThumbnailResult {
    pub bytes: Arc<Vec<u8>>,
    pub cache_path: PathBuf,
}

/// 信号量式并发闸门，不依赖异步运行时。
struct Gate {
    capacity: usize,
    state: Mutex<usize>,
    wake: Condvar,
}

struct GateGuard<'a> {
    gate: &'a Gate,
}

impl Gate {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            state: Mutex::new(0),
            wake: Condvar::new(),
        }
    }

    fn acquire(&self) -> GateGuard<'_> {
        let mut active = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while *active >= self.capacity {
            active = self.wake.wait(active).unwrap_or_else(|e| e.into_inner());
        }
        *active += 1;
        GateGuard { gate: self }
    }
}

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        let mut active = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
        self.gate.wake.notify_one();
    }
}

struct MemoryCache {
    entries: HashMap<String, Arc<Vec<u8>>>,
    order: VecDeque<String>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl MemoryCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            max_entries,
            max_bytes,
        }
    }

    fn get(&mut self, key: &str) -> Option<Arc<Vec<u8>>> {
        let value = self.entries.get(key).cloned()?;
        self.touch(key);
        Some(value)
    }

    fn touch(&mut self, key: &str) {
        self.order.retain(|item| item != key);
        self.order.push_back(key.to_string());
    }

    fn insert(&mut self, key: String, value: Arc<Vec<u8>>) {
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(previous.len());
        }
        self.bytes = self.bytes.saturating_add(value.len());
        self.entries.insert(key.clone(), value);
        self.touch(&key);
        while self.entries.len() > self.max_entries || self.bytes > self.max_bytes {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(removed.len());
            }
        }
    }

    fn remove(&mut self, key: &str) {
        if let Some(removed) = self.entries.remove(key) {
            self.bytes = self.bytes.saturating_sub(removed.len());
            self.order.retain(|item| item != key);
        }
    }
}

pub struct ThumbnailService {
    cache_dir: PathBuf,
    max_disk_bytes: u64,
    target_disk_bytes: u64,
    max_encoded_bytes: u64,
    max_working_bytes: u64,
    max_output_edge: u32,
    generation_gate: Gate,
    decode_gate: Gate,
    request_stripes: Vec<Mutex<()>>,
    memory: Mutex<MemoryCache>,
    failed: Mutex<HashMap<String, Instant>>,
    disk_lock: Mutex<()>,
    seq: AtomicU64,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self::new()
    }
}

impl ThumbnailService {
    pub fn new() -> Self {
        let cache_dir = std::env::var_os("FINDER_RUST_THUMBNAIL_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(default_cache_dir);
        let generations = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(1, 4))
            .unwrap_or(2);
        Self::with_config(
            cache_dir,
            DEFAULT_MAX_DISK_BYTES,
            DEFAULT_DISK_TARGET_RATIO,
            generations,
        )
    }

    pub fn with_cache_dir(cache_dir: impl Into<PathBuf>) -> Self {
        Self::with_config(
            cache_dir.into(),
            DEFAULT_MAX_DISK_BYTES,
            DEFAULT_DISK_TARGET_RATIO,
            2,
        )
    }

    fn with_config(
        cache_dir: PathBuf,
        max_disk_bytes: u64,
        target_ratio: f64,
        max_generations: usize,
    ) -> Self {
        let target_disk_bytes =
            ((max_disk_bytes as f64) * target_ratio.clamp(0.1, 1.0)).max(1.0) as u64;
        Self {
            cache_dir,
            max_disk_bytes,
            target_disk_bytes,
            max_encoded_bytes: MAX_ENCODED_BYTES,
            max_working_bytes: MAX_WORKING_BYTES,
            max_output_edge: MAX_OUTPUT_EDGE,
            generation_gate: Gate::new(max_generations.clamp(1, 4)),
            decode_gate: Gate::new(DECODE_CONCURRENCY),
            request_stripes: (0..REQUEST_STRIPES).map(|_| Mutex::new(())).collect(),
            memory: Mutex::new(MemoryCache::new(MAX_MEMORY_ENTRIES, MAX_MEMORY_BYTES)),
            failed: Mutex::new(HashMap::new()),
            disk_lock: Mutex::new(()),
            seq: AtomicU64::new(0),
        }
    }

    /// 生成或读取缩略图，返回缓存文件的绝对路径；不支持或生成失败返回 `None`。
    pub fn thumbnail_path(
        &self,
        path: &str,
        max_pixel_size: u32,
    ) -> Result<Option<String>, AppError> {
        let max_edge = max_pixel_size.clamp(1, self.max_output_edge);
        let result = self.get_or_create(path, max_edge, |staging| {
            self.generate_thumbnail(path, max_edge, staging)
        })?;
        Ok(result.map(|item| item.cache_path.to_string_lossy().into_owned()))
    }

    pub fn clear_cache(&self) {
        let _disk = self.disk_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(read) = fs::read_dir(&self.cache_dir) {
            for entry in read.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        memory.entries.clear();
        memory.order.clear();
        memory.bytes = 0;
        self.failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn get_or_create<F>(
        &self,
        path: &str,
        max_pixel_size: u32,
        generate: F,
    ) -> Result<Option<ThumbnailResult>, AppError>
    where
        F: FnOnce(&Path) -> Result<bool, AppError>,
    {
        let Some(info) = cache_info(path, max_pixel_size)? else {
            return Ok(None);
        };
        let key = info.key;
        let cache_path = self.cache_dir.join(info.file_name);
        if self.failed_recently(&key) {
            return Ok(None);
        }
        if let Some(result) = self.memory_hit(&key, &cache_path) {
            return Ok(Some(result));
        }
        if let Some(result) = self.disk_hit(&key, &cache_path)? {
            return Ok(Some(result));
        }

        let stripe = &self.request_stripes[stable_hash(&key) as usize % self.request_stripes.len()];
        let _stripe_guard = stripe.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(result) = self.memory_hit(&key, &cache_path) {
            return Ok(Some(result));
        }
        if let Some(result) = self.disk_hit(&key, &cache_path)? {
            return Ok(Some(result));
        }
        if self.failed_recently(&key) {
            return Ok(None);
        }

        self.ensure_cache_dir()?;
        let staging = self.cache_dir.join(format!(
            ".staging-{}-{}.tmp",
            std::process::id(),
            self.seq.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_file(&staging);
        let generated = match generate(&staging) {
            Ok(true) => fs::metadata(&staging)
                .map(|meta| meta.is_file() && meta.len() > 0)
                .unwrap_or(false),
            Ok(false) | Err(_) => false,
        };
        if !generated {
            let _ = fs::remove_file(&staging);
            self.remember_failure(&key);
            return Ok(None);
        }
        let bytes = match fs::read(&staging) {
            Ok(bytes) if !bytes.is_empty() => Arc::new(bytes),
            _ => {
                let _ = fs::remove_file(&staging);
                self.remember_failure(&key);
                return Ok(None);
            }
        };
        {
            let _disk = self.disk_lock.lock().unwrap_or_else(|e| e.into_inner());
            if cache_path.exists() {
                let _ = fs::remove_file(&cache_path);
            }
            if let Err(err) = fs::rename(&staging, &cache_path) {
                let _ = fs::remove_file(&staging);
                self.remember_failure(&key);
                return Err(AppError::from(err));
            }
            self.trim_disk_locked();
        }
        self.memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, Arc::clone(&bytes));
        Ok(Some(ThumbnailResult { bytes, cache_path }))
    }

    fn memory_hit(&self, key: &str, cache_path: &Path) -> Option<ThumbnailResult> {
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = memory.get(key)?;
        if !cache_path.is_file() {
            memory.remove(key);
            return None;
        }
        touch_cache_file(cache_path);
        Some(ThumbnailResult {
            bytes,
            cache_path: cache_path.to_path_buf(),
        })
    }

    fn disk_hit(&self, key: &str, cache_path: &Path) -> Result<Option<ThumbnailResult>, AppError> {
        if !cache_path.is_file() {
            return Ok(None);
        }
        let bytes = match fs::read(cache_path) {
            Ok(bytes) if !bytes.is_empty() => Arc::new(bytes),
            _ => return Ok(None),
        };
        touch_cache_file(cache_path);
        self.memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), Arc::clone(&bytes));
        Ok(Some(ThumbnailResult {
            bytes,
            cache_path: cache_path.to_path_buf(),
        }))
    }

    fn ensure_cache_dir(&self) -> Result<(), AppError> {
        fs::create_dir_all(&self.cache_dir).map_err(AppError::from)
    }

    fn failed_recently(&self, key: &str) -> bool {
        let mut failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        match failed.get(key) {
            Some(at) if at.elapsed() < FAILURE_TTL => true,
            Some(_) => {
                failed.remove(key);
                false
            }
            None => false,
        }
    }

    fn remember_failure(&self, key: &str) {
        let mut failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        if failed.len() >= 1024 {
            failed.retain(|_, at| at.elapsed() < FAILURE_TTL);
        }
        failed.insert(key.to_string(), Instant::now());
    }

    fn trim_disk_locked(&self) {
        let Ok(read) = fs::read_dir(&self.cache_dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
        let mut total = 0u64;
        for entry in read.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !path.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            total = total.saturating_add(meta.len());
            files.push((path, modified, meta.len()));
        }
        if total <= self.max_disk_bytes {
            return;
        }
        files.sort_by_key(|(_, modified, _)| *modified);
        for (path, _, len) in files {
            if total <= self.target_disk_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }

    fn generate_thumbnail(
        &self,
        path: &str,
        max_edge: u32,
        staging: &Path,
    ) -> Result<bool, AppError> {
        let meta = fs::metadata(path)?;
        let ext = extension_of(path);
        if !meta.is_file() || meta.len() > encoded_limit(self.max_encoded_bytes, &ext) {
            return Ok(false);
        }
        if is_raster_image_ext(&ext) {
            let encoded_len = meta.len();
            if let Some((width, height)) = image_dimensions(path) {
                if width > 0 && height > 0 {
                    let (target_w, target_h) = fit_within(width, height, max_edge);
                    if estimate_working_bytes(width, height, target_w, target_h, encoded_len)
                        > self.max_working_bytes
                    {
                        return Ok(false);
                    }
                }
            }
            {
                let _decode = self.decode_gate.acquire();
                if run_sips(path, max_edge, staging) {
                    return Ok(true);
                }
            }
            return self.quicklook_thumbnail(path, max_edge, staging);
        }
        if is_svg_ext(&ext) || is_quicklook_ext(&ext) || is_audio_ext(&ext) {
            return self.quicklook_thumbnail(path, max_edge, staging);
        }
        Ok(false)
    }

    fn quicklook_thumbnail(
        &self,
        path: &str,
        max_edge: u32,
        staging: &Path,
    ) -> Result<bool, AppError> {
        let _generation = self.generation_gate.acquire();
        let temp_dir = self.cache_dir.join(format!(
            ".ql-{}-{}",
            std::process::id(),
            self.seq.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir)?;
        let result = run_quicklook(path, max_edge, &temp_dir, staging);
        let _ = fs::remove_dir_all(&temp_dir);
        Ok(result)
    }
}

struct CacheInfo {
    key: String,
    file_name: String,
}

fn cache_info(path: &str, max_pixel_size: u32) -> Result<Option<CacheInfo>, AppError> {
    let ext = extension_of(path);
    let prefix = if is_raster_image_ext(&ext) || is_svg_ext(&ext) {
        "image-v3"
    } else if is_audio_ext(&ext) {
        "audio-artwork-v1"
    } else if is_quicklook_ext(&ext) {
        "quicklook-v1"
    } else {
        return Ok(None);
    };
    let meta = match fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Ok(None),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(AppError::from(err)),
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let key = format!("{prefix}:{path}:{mtime}:{}:{max_pixel_size}", meta.len());
    let file_name = format!(
        "{:016x}{:016x}.png",
        fnv1a(&key, 0xcbf29ce484222325),
        fnv1a(&key, 0x84222325cbf29ce4)
    );
    Ok(Some(CacheInfo { key, file_name }))
}

fn stable_hash(value: &str) -> u64 {
    fnv1a(value, 0xcbf29ce484222325)
}

fn fnv1a(value: &str, seed: u64) -> u64 {
    let mut hash = seed;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn default_cache_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Library/Caches/Finder-Rust/thumbnail-cache")
}

fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn touch_cache_file(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// 等比缩放到最长边不超过 `max_edge`。
pub fn fit_within(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }
    let edge = max_edge.clamp(1, MAX_OUTPUT_EDGE);
    let max_dimension = width.max(height);
    if max_dimension <= edge {
        return (width, height);
    }
    let scale = edge as f64 / max_dimension as f64;
    (
        ((width as f64 * scale) as u32).max(1),
        ((height as f64 * scale) as u32).max(1),
    )
}

/// 解码前的工作集估算，超过 128MB 的图片在分配像素前拒绝。
pub fn estimate_working_bytes(
    width: u32,
    height: u32,
    target_width: u32,
    target_height: u32,
    encoded_len: u64,
) -> u64 {
    let sampled_pixels = u64::from(width).saturating_mul(u64::from(height));
    let target_pixels = u64::from(target_width).saturating_mul(u64::from(target_height));
    sampled_pixels
        .saturating_mul(8)
        .saturating_add(target_pixels.saturating_mul(12))
        .saturating_add(encoded_len.saturating_mul(2))
}

fn image_dimensions(path: &str) -> Option<(u32, u32)> {
    let output = Command::new("/usr/bin/sips")
        .args(["-g", "pixelWidth", "-g", "pixelHeight"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut width = None;
    let mut height = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "pixelWidth" => width = value.trim().parse::<u32>().ok(),
            "pixelHeight" => height = value.trim().parse::<u32>().ok(),
            _ => {}
        }
    }
    Some((width?, height?))
}

fn run_command_with_timeout(command: &mut Command, timeout: Duration) -> bool {
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn run_sips(path: &str, max_edge: u32, output: &Path) -> bool {
    let size = max_edge.to_string();
    let mut command = Command::new("/usr/bin/sips");
    command
        .args(["-s", "format", "png", "-Z", &size])
        .arg(path)
        .arg("--out")
        .arg(output);
    run_command_with_timeout(&mut command, EXTERNAL_TIMEOUT)
        && fs::metadata(output)
            .map(|meta| meta.is_file() && meta.len() > 0)
            .unwrap_or(false)
}

fn run_quicklook(path: &str, max_edge: u32, temp_dir: &Path, staging: &Path) -> bool {
    let size = max_edge.to_string();
    let mut command = Command::new("/usr/bin/qlmanage");
    command
        .args(["-t", "-s", &size, "-o"])
        .arg(temp_dir)
        .arg(path);
    if !run_command_with_timeout(&mut command, EXTERNAL_TIMEOUT) {
        return false;
    }
    let Some(produced) = fs::read_dir(temp_dir).ok().and_then(|mut read| {
        read.find_map(|entry| {
            let path = entry.ok()?.path();
            path.is_file().then_some(path)
        })
    }) else {
        return false;
    };
    fs::copy(&produced, staging)
        .map(|len| len > 0)
        .unwrap_or(false)
}

fn is_raster_image_ext(ext: &str) -> bool {
    contracts::is_raster_image_extension(ext)
}

fn is_svg_ext(ext: &str) -> bool {
    contracts::is_svg_image_extension(ext)
}

fn is_audio_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp3"
            | "m4a"
            | "m4b"
            | "aac"
            | "caf"
            | "aiff"
            | "aif"
            | "aifc"
            | "wav"
            | "wave"
            | "bwf"
            | "flac"
            | "ogg"
            | "oga"
            | "opus"
            | "wma"
            | "amr"
    )
}

const QUICKLOOK_EXTS: &[&str] = &[
    "pdf",
    "doc",
    "docx",
    "docm",
    "dot",
    "dotx",
    "xls",
    "xlsx",
    "xlsm",
    "xlt",
    "xltx",
    "ppt",
    "pptx",
    "pptm",
    "pps",
    "ppsx",
    "pot",
    "potx",
    "pages",
    "numbers",
    "key",
    "rtf",
    "odt",
    "ott",
    "ods",
    "ots",
    "odp",
    "otp",
    "epub",
    "ibooks",
    "pub",
    "vsd",
    "vsdx",
    "one",
    "onepkg",
    "psd",
    "psb",
    "txt",
    "text",
    "md",
    "markdown",
    "csv",
    "tsv",
    "log",
    "json",
    "jsonl",
    "xml",
    "yaml",
    "yml",
    "toml",
    "ini",
    "conf",
    "config",
    "properties",
    "env",
    "html",
    "htm",
    "mht",
    "mhtml",
    "webarchive",
    "css",
    "scss",
    "less",
    "rst",
    "tex",
    "adoc",
    "asciidoc",
    "org",
    "nfo",
    "srt",
    "vtt",
    "ass",
    "ssa",
    "lrc",
    "cue",
    "js",
    "jsx",
    "ts",
    "tsx",
    "swift",
    "c",
    "h",
    "cpp",
    "hpp",
    "cs",
    "fs",
    "vb",
    "java",
    "kt",
    "kts",
    "py",
    "rb",
    "php",
    "sh",
    "zsh",
    "bash",
    "fish",
    "ps1",
    "sql",
    "go",
    "rs",
    "lua",
    "r",
    "scala",
    "groovy",
    "dart",
    "ex",
    "exs",
    "erl",
    "pl",
    "pm",
    "vim",
    "asm",
    "s",
    "f",
    "f90",
    "pas",
    "d",
    "zig",
    "sol",
    "vue",
    "svelte",
    "astro",
    "ipynb",
    "graphql",
    "gql",
    "ogg",
    "oga",
    "opus",
    "wma",
    "amr",
    "mp4",
    "mov",
    "m4v",
    "avi",
    "mkv",
    "webm",
    "wmv",
    "flv",
    "3gp",
    "3g2",
    "mpeg",
    "mpg",
    "mpe",
    "mts",
    "m2ts",
    "m2t",
    "mxf",
    "mpv",
    "ogv",
    "dv",
    "asf",
    "rm",
    "rmvb",
    "vob",
    "ts",
    "m1v",
    "m2v",
    "dmg",
    "iso",
];

fn is_quicklook_ext(ext: &str) -> bool {
    QUICKLOOK_EXTS.contains(&ext)
}

fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4"
            | "mov"
            | "m4v"
            | "avi"
            | "mkv"
            | "webm"
            | "wmv"
            | "flv"
            | "3gp"
            | "3g2"
            | "mpeg"
            | "mpg"
            | "mpe"
            | "mts"
            | "m2ts"
            | "m2t"
            | "mxf"
            | "mpv"
            | "ogv"
            | "dv"
            | "asf"
            | "rm"
            | "rmvb"
            | "vob"
            | "ts"
            | "m1v"
            | "m2v"
    )
}

/// 视频交给系统 QuickLook 抽帧，不占用应用内存，单独放宽大小上限；其他文件仍按图片上限。
fn encoded_limit(image_limit: u64, ext: &str) -> u64 {
    if is_video_ext(ext) {
        image_limit.max(MAX_VIDEO_BYTES)
    } else {
        image_limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "finder-rust-thumbs-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn service_with_limits(
        dir: &TempDir,
        max_disk: u64,
        target_ratio: f64,
        max_entries: usize,
        max_bytes: usize,
    ) -> ThumbnailService {
        let mut service =
            ThumbnailService::with_config(dir.0.join("cache"), max_disk, target_ratio, 2);
        service.memory = Mutex::new(MemoryCache::new(max_entries, max_bytes));
        service
    }

    #[test]
    fn memory_cache_defaults_stay_bounded() {
        const {
            assert!(MAX_MEMORY_ENTRIES <= 200);
            assert!(MAX_MEMORY_BYTES <= 16 * 1024 * 1024);
        }
    }

    #[test]
    fn fit_and_working_set_match_decoder_limits() {
        assert_eq!(fit_within(4000, 3000, 256), (256, 192));
        assert_eq!(fit_within(100, 50, 256), (100, 50));
        assert_eq!(fit_within(0, 10, 256), (0, 0));
        let small = estimate_working_bytes(1000, 1000, 256, 256, 1024);
        assert!(small < MAX_WORKING_BYTES);
        let huge = estimate_working_bytes(20_000, 20_000, 2048, 2048, 1024);
        assert!(huge > MAX_WORKING_BYTES);
    }

    #[test]
    fn caches_generated_bytes_and_reuses_them() {
        let dir = TempDir::new("reuse");
        let source = dir.0.join("photo.png");
        fs::write(&source, b"source").unwrap();
        let service = service_with_limits(&dir, 1024 * 1024, 0.8, 10, 1024 * 1024);
        let calls = Arc::new(AtomicUsize::new(0));
        let generate = |staging: &Path| {
            calls.fetch_add(1, Ordering::SeqCst);
            fs::write(staging, vec![7u8; 128]).unwrap();
            Ok(true)
        };
        let first = service
            .get_or_create(&source.to_string_lossy(), 128, generate)
            .unwrap()
            .unwrap();
        assert_eq!(first.bytes.len(), 128);
        assert!(first.cache_path.is_file());
        let second = service
            .get_or_create(&source.to_string_lossy(), 128, |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(true)
            })
            .unwrap()
            .unwrap();
        assert_eq!(second.cache_path, first.cache_path);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn evicts_memory_lru_and_trims_disk_to_target_ratio() {
        let dir = TempDir::new("limits");
        let service = service_with_limits(&dir, 1000, 0.5, 1, 1024 * 1024);
        for index in 0..3 {
            let source = dir.0.join(format!("photo{index}.png"));
            fs::write(&source, b"source").unwrap();
            service
                .get_or_create(&source.to_string_lossy(), 128, |staging| {
                    fs::write(staging, vec![1u8; 400]).unwrap();
                    Ok(true)
                })
                .unwrap()
                .unwrap();
        }
        let memory = service.memory.lock().unwrap();
        assert_eq!(memory.entries.len(), 1);
        let total: u64 = fs::read_dir(&service.cache_dir)
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.metadata().ok())
            .map(|meta| meta.len())
            .sum();
        assert!(
            total <= 500,
            "disk cache should trim to target, got {total}"
        );
    }

    #[test]
    fn rejects_oversized_source_and_unsupported_extension() {
        let dir = TempDir::new("reject");
        let source = dir.0.join("big.png");
        fs::write(&source, b"0123456789abcdef").unwrap();
        let mut service = service_with_limits(&dir, 1024 * 1024, 0.8, 10, 1024 * 1024);
        service.max_encoded_bytes = 8;
        assert!(service
            .thumbnail_path(&source.to_string_lossy(), 128)
            .unwrap()
            .is_none());
        let unsupported = dir.0.join("archive.zip");
        fs::write(&unsupported, b"zip").unwrap();
        assert!(service
            .thumbnail_path(&unsupported.to_string_lossy(), 128)
            .unwrap()
            .is_none());
    }

    #[test]
    fn video_encoded_limit_is_larger_than_image_limit() {
        assert_eq!(encoded_limit(MAX_ENCODED_BYTES, "mp4"), MAX_VIDEO_BYTES);
        assert_eq!(encoded_limit(MAX_ENCODED_BYTES, "mov"), MAX_VIDEO_BYTES);
        assert_eq!(encoded_limit(MAX_ENCODED_BYTES, "png"), MAX_ENCODED_BYTES);
        assert_eq!(encoded_limit(MAX_ENCODED_BYTES, "pdf"), MAX_ENCODED_BYTES);
    }

    #[test]
    fn routes_image_video_audio_and_quicklook_extensions() {
        let dir = TempDir::new("routes");
        for name in [
            "photo.png",
            "photo.heic",
            "clip.mp4",
            "clip.mov",
            "song.mp3",
            "song.ogg",
            "doc.pdf",
            "notes.txt",
        ] {
            let path = dir.0.join(name);
            fs::write(&path, b"x").unwrap();
            let info = cache_info(&path.to_string_lossy(), 256).unwrap().unwrap();
            let ext = extension_of(&path.to_string_lossy());
            assert!(
                is_raster_image_ext(&ext)
                    || is_svg_ext(&ext)
                    || is_audio_ext(&ext)
                    || is_quicklook_ext(&ext)
            );
            assert!(!info.file_name.is_empty());
        }
        assert!(
            cache_info(&dir.0.join("missing.png").to_string_lossy(), 256)
                .unwrap()
                .is_none()
        );
        assert!(is_raster_image_ext("png"));
        assert!(is_svg_ext("svg"));
        assert!(is_audio_ext("mp3"));
        assert!(is_audio_ext("ogg"));
        assert!(is_quicklook_ext("mp4"));
        assert!(is_quicklook_ext("mov"));
        assert!(!is_quicklook_ext("zip"));
    }
}

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use contracts::{
    AppError, BridgeStatus, DiskInfo, DiskService, ErrorCode, PhotoCover, PhotoMetadata,
    PhotoService, PlatformBridge,
};

pub mod disk;
pub mod sandbox;
pub mod vision;

pub use sandbox::{default_bookmark_store_path, SecurityScopeManager};
pub use vision::VisionPhotoAnalyzer;

pub struct SystemManager {
    bridge_helper: Option<PathBuf>,
    disk_info_cache: Mutex<HashMap<(String, String), DiskInfoFields>>,
}

impl Default for SystemManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemManager {
    pub fn new() -> Self {
        let bridge_helper = std::env::var_os("FINDER_RUST_BRIDGE_HELPER")
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .map(|exe| exe.with_file_name("ShellBridge"))
                    .filter(|path| path.is_file())
            });
        Self {
            bridge_helper,
            disk_info_cache: Mutex::new(HashMap::new()),
        }
    }

    /// 测试用：直接指定 Swift 桥接程序路径。
    pub fn with_bridge_helper(path: PathBuf) -> Self {
        Self {
            bridge_helper: Some(path),
            disk_info_cache: Mutex::new(HashMap::new()),
        }
    }

    fn run_bridge(&self, args: &[&str]) -> Result<(), AppError> {
        let helper = self
            .bridge_helper
            .as_ref()
            .ok_or_else(|| AppError::new(ErrorCode::Unsupported, "该功能需要 macOS 桥接程序"))?;
        let output = Command::new(helper)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法启动桥接程序: {e}")))?;
        if output.status.success() {
            return Ok(());
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let message = stdout
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .and_then(|v| {
                v.get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            })
            .or_else(|| {
                let stderr = String::from_utf8_lossy(&output.stderr);
                (!stderr.trim().is_empty()).then(|| stderr.trim().to_string())
            })
            .unwrap_or_else(|| "桥接程序执行失败".to_string());
        let code = if output.status.code() == Some(2) && message.contains("取消") {
            ErrorCode::Cancelled
        } else {
            ErrorCode::Internal
        };
        Err(AppError::new(code, message))
    }
}

impl PlatformBridge for SystemManager {
    fn quicklook(&self, path: &str) -> Result<(), AppError> {
        if !Path::new(path).is_absolute() {
            return Err(AppError::new(ErrorCode::InvalidPath, "需要绝对路径"));
        }
        self.run_bridge(&["quicklook", path])
    }

    fn copy_file_promises(&self, paths: Vec<String>) -> Result<(), AppError> {
        if paths.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidPath, "没有可复制的文件"));
        }
        let mut args = vec!["promise"];
        args.extend(paths.iter().map(String::as_str));
        self.run_bridge(&args)
    }

    fn bridge_status(&self) -> BridgeStatus {
        let available = self.bridge_helper.is_some();
        BridgeStatus {
            quicklook: available,
            file_promise: available,
        }
    }
}

fn run(cmd: &mut Command) -> Result<String, AppError> {
    let out = cmd
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法执行系统命令: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(AppError::new(
            ErrorCode::Io,
            if stderr.trim().is_empty() {
                "系统命令执行失败".to_string()
            } else {
                stderr.trim().to_string()
            },
        ))
    }
}

pub fn parse_df_k(text: &str) -> Vec<(String, String, u64, u64)> {
    let mut rows = Vec::new();
    for line in text.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 6 {
            continue;
        }
        let mount = parts[5..].join(" ");
        if !mount.starts_with('/')
            || mount.starts_with("/System/Volumes/")
            || matches!(parts[0], "devfs" | "map" | "autofs")
        {
            continue;
        }
        let total = parts[1].parse::<u64>().unwrap_or(0) * 1024;
        let avail = parts[3].parse::<u64>().unwrap_or(0) * 1024;
        rows.push((parts[0].to_string(), mount, total, avail));
    }
    rows
}

pub fn parse_diskutil_info(text: &str) -> DiskInfoFields {
    let mut fields = DiskInfoFields::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Volume Name" => fields.name = Some(value.to_string()),
            "File System Personality" => fields.format = Some(value.to_lowercase()),
            "Device Node" => fields.device = Some(value.to_string()),
            "Volume UUID" => fields.uuid = Some(value.to_string()),
            "Internal" => fields.internal = Some(value.eq_ignore_ascii_case("yes")),
            "Device Location" => {
                fields.internal = Some(value.eq_ignore_ascii_case("internal"));
            }
            "Ejectable" => fields.ejectable = Some(value.eq_ignore_ascii_case("yes")),
            "Removable Media" => {
                if value.eq_ignore_ascii_case("removable") {
                    fields.ejectable = Some(true);
                }
            }
            "Media Removal" => {
                if value.to_ascii_lowercase().contains("software") {
                    fields.ejectable = Some(true);
                }
            }
            "Virtual" => fields.virtual_disk = Some(value.eq_ignore_ascii_case("yes")),
            "Protocol" => {
                if value.eq_ignore_ascii_case("disk image") {
                    fields.virtual_disk = Some(true);
                    fields.ejectable = Some(true);
                }
            }
            "Read Only Volume" | "Volume Read-Only" => {
                fields.read_only = Some(value.to_ascii_lowercase().starts_with("yes"));
            }
            _ => {}
        }
    }
    fields
}

#[derive(Default, Clone)]
pub struct DiskInfoFields {
    pub name: Option<String>,
    pub format: Option<String>,
    pub device: Option<String>,
    pub uuid: Option<String>,
    pub internal: Option<bool>,
    pub ejectable: Option<bool>,
    pub virtual_disk: Option<bool>,
    pub read_only: Option<bool>,
}

fn is_internal_system_mount(mount: &str) -> bool {
    mount.starts_with("/System/Volumes/") || mount.contains("/AppTranslocation/")
}

impl DiskService for SystemManager {
    fn list_disks(&self) -> Result<Vec<DiskInfo>, AppError> {
        let rows = match disk::list_mounts() {
            Some(entries) => entries
                .into_iter()
                .map(|m| (m.device, m.mount, m.total, m.avail))
                .filter(|(_, mount, _, _)| mount.starts_with('/'))
                .collect::<Vec<_>>(),
            None => parse_df_k(&run(Command::new("/bin/df").args(["-kP"]))?),
        };
        let mut disks = Vec::new();
        let mut active_keys: HashSet<(String, String)> = HashSet::new();
        for (device, mount, total, avail) in rows {
            if device == "devfs"
                || device == "map"
                || device == "autofs"
                || total == 0
                || is_internal_system_mount(&mount)
            {
                continue;
            }
            let key = (device.clone(), mount.clone());
            active_keys.insert(key.clone());
            let cached = self
                .disk_info_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&key)
                .cloned();
            let info = match cached {
                Some(info) => info,
                None => {
                    let fetched = run(Command::new("/usr/sbin/diskutil").arg("info").arg(&mount))
                        .map(|text| parse_diskutil_info(&text))
                        .unwrap_or_default();
                    self.disk_info_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(key, fetched.clone());
                    fetched
                }
            };
            let name = info.name.filter(|n| !n.is_empty()).unwrap_or_else(|| {
                if mount == "/" {
                    "Macintosh HD".into()
                } else {
                    Path::new(&mount)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| mount.clone())
                }
            });
            // 容量口径统一到系统「储存空间」：优先原生 URLResourceValues 的
            // 总容量与重要用途可用空间（含 APFS 可清除空间）；取不到再退回 `df`。
            let capacity = disk::read_capacity(&mount);
            let total = capacity
                .map(|c| c.total)
                .filter(|t| *t > 0)
                .unwrap_or(total);
            let free = capacity
                .map(|c| c.available())
                .filter(|a| *a > 0)
                .unwrap_or(avail);
            let used_percent = if total > 0 {
                ((total.saturating_sub(free)) as f64 * 100.0 / total as f64).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let is_external = info.internal.map(|i| !i).unwrap_or(false);
            let can_eject = info.ejectable.unwrap_or(false) || is_external;
            disks.push(DiskInfo {
                identity: info.uuid.clone().unwrap_or_else(|| mount.clone()),
                path: mount.clone(),
                name,
                format: info.format,
                device_identifier: info.device,
                volume_uuid: info.uuid,
                total_bytes: total,
                free_bytes: free,
                is_read_only: info.read_only.unwrap_or(false),
                is_external,
                is_disk_image: info.virtual_disk.unwrap_or(false),
                can_eject,
                used_percent,
            });
        }
        self.disk_info_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| active_keys.contains(key));
        Ok(disks)
    }

    fn eject(&self, path: &str) -> Result<(), AppError> {
        if !path.starts_with('/') || path == "/" {
            return Err(AppError::new(ErrorCode::InvalidPath, "不能弹出系统根卷"));
        }
        run(Command::new("/usr/sbin/diskutil").arg("eject").arg(path)).map(|_| ())
    }
}

const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "tiff", "tif", "bmp",
];

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn parse_sips(text: &str) -> (Option<u32>, Option<u32>, Option<String>) {
    let mut width = None;
    let mut height = None;
    let mut creation = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "pixelWidth" => width = value.parse().ok(),
            "pixelHeight" => height = value.parse().ok(),
            "creation" if !value.is_empty() && value != "<nil>" => {
                creation = Some(value.to_string());
            }
            _ => {}
        }
    }
    (width, height, creation)
}

pub fn parse_mdls_lines(text: &str) -> (Option<f64>, Option<f64>) {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let lat = lines.first().and_then(|v| v.parse::<f64>().ok());
    let lon = lines.get(1).and_then(|v| v.parse::<f64>().ok());
    (lat, lon)
}

impl PhotoService for SystemManager {
    fn metadata(&self, path: &str) -> Result<PhotoMetadata, AppError> {
        if !Path::new(path).is_file() {
            return Err(AppError::new(ErrorCode::NotFound, "图片文件不存在"));
        }
        let sips = run(Command::new("/usr/bin/sips")
            .args(["-g", "pixelWidth", "-g", "pixelHeight", "-g", "creation"])
            .arg(path))?;
        let (width, height, creation) = parse_sips(&sips);
        let mdls = run(Command::new("/usr/bin/mdls")
            .args([
                "-raw",
                "-name",
                "kMDItemLatitude",
                "-name",
                "kMDItemLongitude",
            ])
            .arg(path))
        .unwrap_or_default();
        let (latitude, longitude) = parse_mdls_lines(&mdls);
        Ok(PhotoMetadata {
            path: path.to_string(),
            taken_at: creation,
            latitude,
            longitude,
            width,
            height,
            scene: None,
            ocr_text: None,
        })
    }

    fn folder_cover(&self, directory: &str) -> Result<Option<PhotoCover>, AppError> {
        let dir = Path::new(directory);
        if !dir.is_dir() {
            return Err(AppError::new(ErrorCode::NotFound, "目录不存在"));
        }
        let mut best: Option<(u128, PathBuf)> = None;
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() || !is_image(&path) {
                    continue;
                }
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                if best.as_ref().map(|(m, _)| modified > *m).unwrap_or(true) {
                    best = Some((modified, path));
                }
            }
        }
        let Some((_, path)) = best else {
            return Ok(None);
        };
        let taken_at = self
            .metadata(&path.to_string_lossy())
            .ok()
            .and_then(|m| m.taken_at);
        Ok(Some(PhotoCover {
            path: path.to_string_lossy().into_owned(),
            taken_at,
        }))
    }
}

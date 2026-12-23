//! 目录枚举：分页、排序、取消检查与条目元数据读取。

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use contracts::{
    AppError, Cancellation, DirectoryListing, EntryKind, ErrorCode, FileEntry, IconClassifier,
    ListDirBatch, ListDirRequest, ListDirResponse, DEFAULT_PAGE_SIZE, DEFAULT_STREAM_BATCH_SIZE,
};

/// 增量快照最小发布间隔，默认 100ms。
const STREAM_PUBLISH_INTERVAL: Duration = Duration::from_millis(100);

use crate::trash;

/// 图标分类与取消登记都由调用方注入，这里只通过 contracts 的 trait 使用。
pub struct FsCore {
    classifier: Arc<dyn IconClassifier>,
    cancellation: Arc<dyn Cancellation>,
    /// 同一次打开（requestId 相同）的多页请求复用已排好序的目录名，避免每页重扫整个目录。
    /// 新的一次打开会带新的 requestId，因此不会读到过期结果；没有 requestId 时不缓存。
    listing_cache: Mutex<Option<CachedListing>>,
}

struct CachedListing {
    path: String,
    include_hidden: bool,
    request_id: String,
    names: Arc<Vec<NameEntry>>,
}

impl FsCore {
    pub fn new(classifier: Arc<dyn IconClassifier>, cancellation: Arc<dyn Cancellation>) -> Self {
        Self {
            classifier,
            cancellation,
            listing_cache: Mutex::new(None),
        }
    }
}

impl DirectoryListing for FsCore {
    fn entry_for_path(&self, path: &str) -> Option<FileEntry> {
        let path = Path::new(path);
        let name = path.file_name()?.to_string_lossy().into_owned();
        fs::symlink_metadata(path).ok()?;
        Some(read_entry(self.classifier.as_ref(), name, path))
    }

    fn list_dir(&self, request: &ListDirRequest) -> Result<ListDirResponse, AppError> {
        let path = Path::new(&request.path);
        let is_trash = trash::is_trash_path(&request.path);
        if !is_trash {
            validate_directory(path)?;
        }

        let request_id = request.request_id.as_deref();
        let limit = request.limit.unwrap_or(DEFAULT_PAGE_SIZE).max(1) as usize;

        let names: Arc<Vec<NameEntry>> = {
            let mut cache = self.listing_cache.lock().unwrap_or_else(|e| e.into_inner());
            let hit = match (&*cache, request_id) {
                (Some(c), Some(id)) => {
                    c.path == request.path
                        && c.include_hidden == request.include_hidden
                        && c.request_id == id
                }
                _ => false,
            };
            if hit {
                Arc::clone(&cache.as_ref().unwrap().names)
            } else {
                let mut names = if is_trash {
                    collect_trash_names(
                        request.include_hidden,
                        self.cancellation.as_ref(),
                        request_id,
                    )?
                } else {
                    collect_names(
                        path,
                        request.include_hidden,
                        self.cancellation.as_ref(),
                        request_id,
                    )?
                };
                names.sort_by(compare_names);
                let names = Arc::new(names);
                if let Some(id) = request_id {
                    *cache = Some(CachedListing {
                        path: request.path.clone(),
                        include_hidden: request.include_hidden,
                        request_id: id.to_owned(),
                        names: Arc::clone(&names),
                    });
                } else {
                    *cache = None;
                }
                names
            }
        };

        let offset = (request.offset as usize).min(names.len());
        let end = (offset + limit).min(names.len());
        let total = names.len();
        let mut entries = Vec::with_capacity(end - offset);
        for (index, item) in names[offset..end].iter().enumerate() {
            if index % 64 == 0 {
                check_cancelled(self.cancellation.as_ref(), request_id)?;
            }
            entries.push(read_entry(
                self.classifier.as_ref(),
                item.name.clone(),
                &item.path,
            ));
        }

        let next_offset = if end < total { Some(end as u32) } else { None };
        Ok(ListDirResponse {
            path: request.path.clone(),
            entries,
            total: total as u32,
            next_offset,
        })
    }

    fn stream_dir(
        &self,
        request: &ListDirRequest,
        emit: &mut dyn FnMut(ListDirBatch) -> bool,
    ) -> Result<(), AppError> {
        let path = Path::new(&request.path);
        let is_trash = trash::is_trash_path(&request.path);
        if !is_trash {
            validate_directory(path)?;
        }
        let request_id = request.request_id.as_deref();
        let batch_size = request.limit.unwrap_or(DEFAULT_STREAM_BATCH_SIZE).max(1) as usize;

        if is_trash {
            let mut names = collect_trash_names(
                request.include_hidden,
                self.cancellation.as_ref(),
                request_id,
            )?;
            names.sort_by(compare_names);
            let total = names.len() as u32;
            let mut offset = 0usize;
            while offset < names.len() {
                check_cancelled(self.cancellation.as_ref(), request_id)?;
                let end = (offset + batch_size).min(names.len());
                let entries = read_entries(
                    self.classifier.as_ref(),
                    names[offset..end].iter().cloned(),
                    self.cancellation.as_ref(),
                    request_id,
                )?;
                offset = end;
                let is_final = offset >= names.len();
                if !emit(ListDirBatch {
                    path: request.path.clone(),
                    entries,
                    total: if is_final { total } else { offset as u32 },
                    is_final,
                }) {
                    return Ok(());
                }
            }
            if names.is_empty() {
                emit(ListDirBatch {
                    path: request.path.clone(),
                    entries: Vec::new(),
                    total: 0,
                    is_final: true,
                });
            }
            return Ok(());
        }

        let read = fs::read_dir(path).map_err(|err| map_fs_error(path, err))?;
        let mut pending_names: Vec<NameEntry> = Vec::with_capacity(batch_size);
        let mut pending_entries: Vec<FileEntry> = Vec::new();
        let mut emitted_total: u32 = 0;
        let mut emitted_any = false;
        let mut last_emit = Instant::now();

        for (index, item) in read.enumerate() {
            if index % 256 == 0 {
                check_cancelled(self.cancellation.as_ref(), request_id)?;
            }
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            if !request.include_hidden && name.starts_with('.') {
                continue;
            }
            let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
            pending_names.push(NameEntry {
                lower: name.to_lowercase(),
                name,
                path: item.path(),
                is_dir,
            });

            if pending_names.len() >= batch_size {
                check_cancelled(self.cancellation.as_ref(), request_id)?;
                pending_entries.extend(read_entries(
                    self.classifier.as_ref(),
                    pending_names.drain(..),
                    self.cancellation.as_ref(),
                    request_id,
                )?);
                let now = Instant::now();
                if !emitted_any || now.duration_since(last_emit) >= STREAM_PUBLISH_INTERVAL {
                    let entries = std::mem::take(&mut pending_entries);
                    if !emit_entry_chunks(
                        &request.path,
                        entries,
                        batch_size,
                        &mut emitted_total,
                        false,
                        emit,
                    ) {
                        return Ok(());
                    }
                    emitted_any = true;
                    last_emit = now;
                }
            }
        }

        check_cancelled(self.cancellation.as_ref(), request_id)?;
        if !pending_names.is_empty() {
            pending_entries.extend(read_entries(
                self.classifier.as_ref(),
                pending_names.drain(..),
                self.cancellation.as_ref(),
                request_id,
            )?);
        }
        emit_entry_chunks(
            &request.path,
            pending_entries,
            batch_size,
            &mut emitted_total,
            true,
            emit,
        );
        Ok(())
    }
}

/// 按枚举批次大小切分待发布条目；最终批次只在最后一片标记 `is_final`。
fn emit_entry_chunks(
    path: &str,
    mut entries: Vec<FileEntry>,
    batch_size: usize,
    emitted_total: &mut u32,
    final_batch: bool,
    emit: &mut dyn FnMut(ListDirBatch) -> bool,
) -> bool {
    if entries.is_empty() {
        return if final_batch {
            emit(ListDirBatch {
                path: path.to_string(),
                entries: Vec::new(),
                total: *emitted_total,
                is_final: true,
            })
        } else {
            true
        };
    }
    while !entries.is_empty() {
        let take = batch_size.min(entries.len());
        let chunk: Vec<FileEntry> = entries.drain(..take).collect();
        *emitted_total = emitted_total.saturating_add(chunk.len() as u32);
        let is_final = final_batch && entries.is_empty();
        if !emit(ListDirBatch {
            path: path.to_string(),
            entries: chunk,
            total: *emitted_total,
            is_final,
        }) {
            return false;
        }
    }
    true
}

fn validate_directory(path: &Path) -> Result<(), AppError> {
    let meta = fs::metadata(path).map_err(|err| map_fs_error(path, err))?;
    if !meta.is_dir() {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            format!("not a directory: {}", path.display()),
        ));
    }
    Ok(())
}

/// 把一批名字按与分页接口一致的顺序排好并读取元数据。
fn read_entries(
    classifier: &dyn IconClassifier,
    names: impl Iterator<Item = NameEntry>,
    cancellation: &dyn Cancellation,
    request_id: Option<&str>,
) -> Result<Vec<FileEntry>, AppError> {
    let mut names: Vec<NameEntry> = names.collect();
    names.sort_by(compare_names);
    let mut entries = Vec::with_capacity(names.len());
    for (index, item) in names.into_iter().enumerate() {
        if index % 64 == 0 {
            check_cancelled(cancellation, request_id)?;
        }
        entries.push(read_entry(classifier, item.name, &item.path));
    }
    Ok(entries)
}

fn check_cancelled(
    cancellation: &dyn Cancellation,
    request_id: Option<&str>,
) -> Result<(), AppError> {
    if let Some(id) = request_id {
        if cancellation.is_cancelled(id) {
            return Err(AppError::new(ErrorCode::Cancelled, "request cancelled"));
        }
    }
    Ok(())
}

/// 目录条目：排序键（小写名）在收集时算好，避免每次比较都重新分配字符串。
#[derive(Clone)]
struct NameEntry {
    name: String,
    lower: String,
    path: PathBuf,
    is_dir: bool,
}

fn map_fs_error(path: &Path, err: std::io::Error) -> AppError {
    if err.kind() == std::io::ErrorKind::PermissionDenied {
        AppError::new(
            ErrorCode::PermissionDenied,
            format!(
                "没有权限访问 {}（macOS 可能需要在系统设置中授予完全磁盘访问权限）",
                path.display()
            ),
        )
    } else {
        AppError::from(err)
    }
}

fn collect_names(
    path: &Path,
    include_hidden: bool,
    cancellation: &dyn Cancellation,
    request_id: Option<&str>,
) -> Result<Vec<NameEntry>, AppError> {
    let mut names = Vec::new();
    let read = fs::read_dir(path).map_err(|err| map_fs_error(path, err))?;
    for (index, item) in read.enumerate() {
        if index % 256 == 0 {
            check_cancelled(cancellation, request_id)?;
        }
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if !include_hidden && name.starts_with('.') {
            continue;
        }
        // file_type 直接来自 readdir 的 d_type，不额外 stat；符号链接按非目录排序。
        let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
        names.push(NameEntry {
            lower: name.to_lowercase(),
            name,
            path: item.path(),
            is_dir,
        });
    }
    Ok(names)
}

/// 废纸篓条目由访达枚举，路径已经是可操作的 POSIX 绝对路径。
fn collect_trash_names(
    include_hidden: bool,
    cancellation: &dyn Cancellation,
    request_id: Option<&str>,
) -> Result<Vec<NameEntry>, AppError> {
    check_cancelled(cancellation, request_id)?;
    let paths = trash::list_trash_paths()?;
    let mut names = Vec::with_capacity(paths.len());
    for (index, path) in paths.into_iter().enumerate() {
        if index % 64 == 0 {
            check_cancelled(cancellation, request_id)?;
        }
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !include_hidden && name.starts_with('.') {
            continue;
        }
        let is_dir = fs::metadata(&path)
            .map(|meta| meta.is_dir())
            .unwrap_or(false);
        names.push(NameEntry {
            lower: name.to_lowercase(),
            name,
            path,
            is_dir,
        });
    }
    Ok(names)
}

/// 访达替身（alias 文件）的文件头魔数。
const ALIAS_MAGIC: &[u8; 4] = b"book";
/// 替身/软链图标左下角叠加的徽标名。
const ALIAS_BADGE: &str = "alias";

/// 访达替身一般只有 1–2KB；大文件和不足 4 字节的空文件不读文件头，避免给每次目录列举的普通文件多一次 open。
fn is_alias_file(path: &Path, size: u64) -> bool {
    use std::io::Read;
    if !(4..=8 * 1024).contains(&size) {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 4];
    file.read_exact(&mut head).is_ok() && &head == ALIAS_MAGIC
}

/// 解析访达替身指向的目标路径与类型；解析失败（目标被删等）时退回 None。
#[cfg(target_os = "macos")]
fn alias_target(path: &Path) -> Option<(PathBuf, EntryKind)> {
    use objc2_foundation::{NSString, NSURLBookmarkResolutionOptions, NSURL};

    let path_text = path.to_str()?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path_text));
    let resolved = NSURL::URLByResolvingAliasFileAtURL_options_error(
        &url,
        NSURLBookmarkResolutionOptions::WithoutUI | NSURLBookmarkResolutionOptions::WithoutMounting,
    )
    .ok()?;
    let target_path = resolved.path()?;
    let target = PathBuf::from(target_path.to_string());
    let kind = fs::metadata(&target)
        .map(|meta| {
            if meta.is_dir() {
                EntryKind::Directory
            } else {
                EntryKind::File
            }
        })
        .unwrap_or(EntryKind::File);
    Some((target, kind))
}

#[cfg(not(target_os = "macos"))]
fn alias_target(_path: &Path) -> Option<(PathBuf, EntryKind)> {
    None
}

/// 云盘根目录下的「我的云端硬盘」等目录常以符号链接呈现；指向目录的链接按目录处理，
/// 双击时在窗格内导航，而不是交给 `/usr/bin/open` 去启动访达。
/// 指向目录的软链与替身在图标上用 `Composite { base, badge: "alias" }` 标出是链接。
fn read_entry(classifier: &dyn IconClassifier, name: String, path: &Path) -> FileEntry {
    let meta = fs::symlink_metadata(path).ok();
    let is_symlink = meta.as_ref().is_some_and(|m| m.file_type().is_symlink());
    let kind = match meta.as_ref() {
        Some(_) if is_symlink => {
            if fs::metadata(path)
                .map(|target| target.is_dir())
                .unwrap_or(false)
            {
                EntryKind::Directory
            } else {
                EntryKind::Symlink
            }
        }
        Some(m) if m.is_dir() => EntryKind::Directory,
        Some(m) if m.is_file() => EntryKind::File,
        _ => EntryKind::Other,
    };
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let is_alias = kind == EntryKind::File && !is_symlink && is_alias_file(path, size);
    // 符号链接与替身按指向目标的路径与类型选图标；目标不可读时退回链接本身。
    let mut icon_kind = kind;
    let mut icon_path: PathBuf = path.to_path_buf();
    if is_symlink {
        icon_kind = match fs::metadata(path) {
            Ok(target) if target.is_dir() => EntryKind::Directory,
            Ok(_) => EntryKind::File,
            Err(_) => EntryKind::Symlink,
        };
        if let Ok(target) = fs::canonicalize(path) {
            icon_path = target;
        }
    } else if is_alias {
        if let Some((target, target_kind)) = alias_target(path) {
            icon_kind = target_kind;
            icon_path = target;
        }
    }
    let is_link_icon = is_symlink || is_alias;

    let path_text = path.to_string_lossy().into_owned();
    let icon_text = icon_path.to_string_lossy();
    let mut icon = classifier.classify(&icon_text, icon_kind);
    if is_link_icon {
        // 只给「指向常规文件/目录」的链接叠角标；应用图标本身已表明类型，保持原样。
        if !matches!(icon, contracts::IconDescriptor::AppIcon { .. }) {
            icon = contracts::IconDescriptor::Composite {
                base: Box::new(icon),
                badge: ALIAS_BADGE.to_owned(),
            };
        }
    }
    FileEntry {
        is_hidden: name.starts_with('.'),
        icon,
        size,
        modified_ms: meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(to_ms),
        created_ms: meta.as_ref().and_then(|m| m.created().ok()).and_then(to_ms),
        accessed_ms: meta
            .as_ref()
            .and_then(|m| m.accessed().ok())
            .and_then(to_ms),
        path: path_text,
        name,
        kind,
    }
}

fn to_ms(time: SystemTime) -> Option<i64> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
}

/// 目录在前，其余按名称不区分大小写排序；同名时再按原字符串比较，保证顺序稳定。
fn compare_names(a: &NameEntry, b: &NameEntry) -> Ordering {
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| a.lower.cmp(&b.lower))
        .then_with(|| a.name.cmp(&b.name))
}

//! 本地文件操作：复制、移动、删除到废纸篓、新建文件夹与重命名。
//!
//! 冲突策略：KeepBoth 生成 `名字 (1).扩展名`；ReplaceOlder 只在源文件更新时覆盖。
//! macOS 上删除走 `NSFileManager trashItemAtURL:resultingItemURL:error:`，由系统决定废纸篓位置并处理权限。

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use contracts::{
    AppError, ConflictAction, ErrorCode, FileOps, NoopControl, OpFailure, OpPair, OpReport,
    OperationControl, TaskKind,
};

/// 并发工作线程上限：大量小文件时把逐文件的元数据开销分散到多个线程。
const MAX_WORKERS: usize = 8;

/// 按索引并发执行 `run`，结果按原顺序返回；任一线程发现取消时尽快停止其余项。
fn parallel_map<T: Send>(
    count: usize,
    max_workers: usize,
    control: &dyn OperationControl,
    run: impl Fn(usize) -> Result<T, AppError> + Sync,
) -> Result<Vec<Result<T, AppError>>, AppError> {
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(count)
        .min(max_workers.clamp(1, MAX_WORKERS));
    if workers <= 1 {
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            control.checkpoint()?;
            out.push(run(i));
        }
        return Ok(out);
    }
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let cancel_err: Mutex<Option<AppError>> = Mutex::new(None);
    let slots: Vec<Mutex<Option<Result<T, AppError>>>> =
        (0..count).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= count {
                    break;
                }
                if let Err(err) = control.checkpoint() {
                    *cancel_err.lock().unwrap_or_else(|e| e.into_inner()) = Some(err);
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                let result = run(index);
                if matches!(&result, Err(err) if err.code == ErrorCode::Cancelled) {
                    stop.store(true, Ordering::Relaxed);
                }
                *slots[index].lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            });
        }
    });
    if let Some(err) = cancel_err.into_inner().unwrap_or_else(|e| e.into_inner()) {
        return Err(err);
    }
    let mut results = Vec::with_capacity(count);
    for slot in slots {
        match slot.into_inner().unwrap_or_else(|e| e.into_inner()) {
            Some(result) => {
                if matches!(&result, Err(err) if err.code == ErrorCode::Cancelled) {
                    return Err(AppError::new(ErrorCode::Cancelled, "task cancelled"));
                }
                results.push(result);
            }
            None => {
                return Err(AppError::new(ErrorCode::Cancelled, "task cancelled"));
            }
        }
    }
    Ok(results)
}

pub struct FsOps {
    trash_dir: PathBuf,
    /// 记录「移入废纸篓后的路径 → 原路径」，供放回原处使用。
    trash_map_path: PathBuf,
    /// 是否调用系统 NSFileManager 移入废纸篓；测试用 `with_trash_dir` 时走本地目录模拟。
    native_trash: bool,
    /// 用户设置的文件任务并行上限，实际线程数仍受 CPU 核心数和任务数限制。
    max_workers: AtomicUsize,
}

impl Default for FsOps {
    fn default() -> Self {
        Self::new()
    }
}

impl FsOps {
    pub fn new() -> Self {
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
        // 测试用：指定本地废纸篓目录，走目录模拟而不调用系统 NSFileManager。
        if let Some(dir) = std::env::var_os("FINDER_RUST_TRASH_DIR") {
            return Self::with_trash_dir(PathBuf::from(dir));
        }
        Self {
            trash_dir: home.join(".Trash"),
            trash_map_path: default_trash_map_path(&home),
            native_trash: cfg!(target_os = "macos"),
            max_workers: AtomicUsize::new(MAX_WORKERS),
        }
    }

    pub fn with_trash_dir(trash_dir: impl Into<PathBuf>) -> Self {
        let trash_dir = trash_dir.into();
        let trash_map_path = trash_dir
            .parent()
            .map(|parent| parent.join("trash-map.json"))
            .unwrap_or_else(|| PathBuf::from("trash-map.json"));
        Self {
            trash_dir,
            trash_map_path,
            native_trash: false,
            max_workers: AtomicUsize::new(MAX_WORKERS),
        }
    }

    /// 设置文件任务并行上限，超出范围的值会被夹到 1 到 `MAX_WORKERS`。
    pub fn set_max_workers(&self, workers: usize) {
        self.max_workers
            .store(workers.clamp(1, MAX_WORKERS), Ordering::Relaxed);
    }

    fn max_workers(&self) -> usize {
        self.max_workers.load(Ordering::Relaxed)
    }

    fn load_trash_map(&self) -> BTreeMap<String, String> {
        fs::read_to_string(&self.trash_map_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    fn save_trash_map(&self, map: &BTreeMap<String, String>) {
        if map.is_empty() {
            let _ = fs::remove_file(&self.trash_map_path);
            return;
        }
        if let Some(parent) = self.trash_map_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(map) {
            let _ = fs::write(&self.trash_map_path, json);
        }
    }

    fn transfer(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
        is_move: bool,
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        let dest_dir = Path::new(dest_dir);
        if !dest_dir.is_dir() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("not a directory: {}", dest_dir.display()),
            ));
        }
        let canonical_cache: Mutex<std::collections::HashMap<PathBuf, Option<PathBuf>>> =
            Mutex::new(std::collections::HashMap::new());
        let results = parallel_map(sources.len(), self.max_workers(), control, |index| {
            transfer_one(
                Path::new(&sources[index]),
                dest_dir,
                conflict,
                is_move,
                control,
                &canonical_cache,
            )
        })?;
        let mut report = OpReport::default();
        for (source, result) in sources.iter().zip(results) {
            match result {
                Ok(TransferOutcome::Completed(path)) => {
                    let target = path.to_string_lossy().into_owned();
                    report.pairs.push(OpPair {
                        source: source.clone(),
                        target: target.clone(),
                    });
                    report.completed.push(target);
                }
                Ok(TransferOutcome::Skipped) => report.skipped.push(source.clone()),
                Err(err) => report.failures.push(OpFailure {
                    path: source.clone(),
                    message: err.to_string(),
                }),
            }
        }
        Ok(report)
    }

    fn trash_one(&self, source: &str) -> Result<PathBuf, AppError> {
        let source_path = Path::new(source);
        if self.native_trash {
            return native_trash(source_path);
        }
        let name = file_name(source_path)?;
        fs::create_dir_all(&self.trash_dir)?;
        let is_dir = source_path
            .symlink_metadata()
            .map(|m| m.is_dir())
            .unwrap_or(false);
        let mut target = self.trash_dir.join(&name);
        if target.symlink_metadata().is_ok() {
            target = unique_path(&target, is_dir);
        }
        // ponytail: 先 rename，跨卷失败时退回复制后删除；模拟废纸篓用于测试。
        if fs::rename(source_path, &target).is_err() {
            let meta = fs::symlink_metadata(source_path)?;
            copy_recursive(source_path, &target, &meta, &NoopControl, &mut 0, 0)?;
            remove_existing(source_path)?;
        }
        Ok(target)
    }

    fn delete_to_trash_impl(
        &self,
        paths: &[String],
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        let mut report = OpReport::default();
        let mut map = self.load_trash_map();
        let mut map_changed = false;
        for source in paths {
            control.checkpoint()?;
            let result = self.trash_one(source);
            match result {
                Ok(target) => {
                    let target = target.to_string_lossy().into_owned();
                    map.insert(target.clone(), source.clone());
                    map_changed = true;
                    report.pairs.push(OpPair {
                        source: source.clone(),
                        target: target.clone(),
                    });
                    report.completed.push(target);
                }
                Err(err) => report.failures.push(OpFailure {
                    path: source.clone(),
                    message: err.message,
                }),
            }
        }
        if map_changed {
            self.save_trash_map(&map);
        }
        Ok(report)
    }
}

impl FileOps for FsOps {
    fn copy(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
    ) -> Result<OpReport, AppError> {
        self.transfer(sources, dest_dir, conflict, false, &NoopControl)
    }

    fn move_entries(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
    ) -> Result<OpReport, AppError> {
        self.transfer(sources, dest_dir, conflict, true, &NoopControl)
    }

    fn copy_with_control(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        self.transfer(sources, dest_dir, conflict, false, control)
    }

    fn move_entries_with_control(
        &self,
        sources: &[String],
        dest_dir: &str,
        conflict: ConflictAction,
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        self.transfer(sources, dest_dir, conflict, true, control)
    }

    fn delete_to_trash(&self, paths: &[String]) -> Result<OpReport, AppError> {
        self.delete_to_trash_impl(paths, &NoopControl)
    }

    fn delete_to_trash_with_control(
        &self,
        paths: &[String],
        control: &dyn OperationControl,
    ) -> Result<OpReport, AppError> {
        self.delete_to_trash_impl(paths, control)
    }

    fn delete_permanent(&self, paths: &[String]) -> Result<OpReport, AppError> {
        let mut report = OpReport::default();
        let mut map = self.load_trash_map();
        let mut map_changed = false;
        let results = parallel_map(paths.len(), self.max_workers(), &NoopControl, |index| {
            let source = &paths[index];
            let path = Path::new(source);
            if source == "/" {
                return Err(AppError::new(ErrorCode::InvalidPath, "不能删除根目录"));
            }
            if !path.is_absolute() {
                return Err(AppError::new(
                    ErrorCode::InvalidPath,
                    format!("需要绝对路径: {source}"),
                ));
            }
            remove_existing(path)?;
            Ok(())
        })?;
        for (source, result) in paths.iter().zip(results) {
            match result {
                Ok(()) => {
                    if map.remove(source).is_some() {
                        map_changed = true;
                    }
                    report.completed.push(source.clone());
                }
                Err(err) => report.failures.push(OpFailure {
                    path: source.clone(),
                    message: err.to_string(),
                }),
            }
        }
        if map_changed {
            self.save_trash_map(&map);
        }
        Ok(report)
    }

    fn put_back_from_trash(&self, paths: &[String]) -> Result<OpReport, AppError> {
        let mut report = OpReport::default();
        let mut map = self.load_trash_map();
        let mut map_changed = false;
        for source in paths {
            let result = (|| -> Result<PathBuf, AppError> {
                let original = map.get(source).ok_or_else(|| {
                    AppError::new(ErrorCode::NotFound, "无法准确定位废纸篓中的项目。")
                })?;
                let source_path = Path::new(source);
                let original_path = Path::new(original);
                let meta = fs::symlink_metadata(source_path)?;
                let parent = original_path.parent().ok_or_else(|| {
                    AppError::new(ErrorCode::InvalidPath, format!("无效的原路径: {original}"))
                })?;
                fs::create_dir_all(parent)?;
                let mut target = original_path.to_path_buf();
                if target.symlink_metadata().is_ok() {
                    target = unique_path(&target, meta.is_dir());
                }
                move_recursive(source_path, &target, &meta, &NoopControl, &mut 0, 0)?;
                Ok(target)
            })();
            match result {
                Ok(target) => {
                    let target = target.to_string_lossy().into_owned();
                    map.remove(source);
                    map_changed = true;
                    report.pairs.push(OpPair {
                        source: source.clone(),
                        target: target.clone(),
                    });
                    report.completed.push(target);
                }
                Err(err) => report.failures.push(OpFailure {
                    path: source.clone(),
                    message: err.message,
                }),
            }
        }
        if map_changed {
            self.save_trash_map(&map);
        }
        Ok(report)
    }

    fn empty_trash(&self) -> Result<(), AppError> {
        crate::trash::empty_trash()?;
        self.save_trash_map(&BTreeMap::new());
        Ok(())
    }

    fn create_folder(&self, parent: &str, name: &str) -> Result<String, AppError> {
        validate_name(name)?;
        let path = Path::new(parent).join(name);
        fs::create_dir(&path)?;
        Ok(path.to_string_lossy().into_owned())
    }

    fn rename(&self, path: &str, new_name: &str) -> Result<String, AppError> {
        validate_name(new_name)?;
        let source = Path::new(path);
        let parent = source
            .parent()
            .ok_or_else(|| AppError::new(ErrorCode::InvalidPath, format!("no parent: {path}")))?;
        let target = parent.join(new_name);
        if target != source && target.symlink_metadata().is_ok() {
            return Err(AppError::new(
                ErrorCode::Io,
                format!("already exists: {}", target.display()),
            ));
        }
        fs::rename(source, &target)?;
        Ok(target.to_string_lossy().into_owned())
    }

    fn undo_pair(&self, kind: TaskKind, pair: &OpPair) -> Result<(), AppError> {
        match kind {
            TaskKind::Copy => remove_target(&pair.target),
            TaskKind::Move => move_back(pair),
            TaskKind::Trash => {
                move_back(pair)?;
                let mut map = self.load_trash_map();
                if map.remove(&pair.target).is_some() {
                    self.save_trash_map(&map);
                }
                Ok(())
            }
        }
    }
}

enum TransferOutcome {
    Completed(PathBuf),
    Skipped,
}

fn transfer_one(
    source: &Path,
    dest_dir: &Path,
    conflict: ConflictAction,
    is_move: bool,
    control: &dyn OperationControl,
    canonical_cache: &Mutex<std::collections::HashMap<PathBuf, Option<PathBuf>>>,
) -> Result<TransferOutcome, AppError> {
    let meta = fs::symlink_metadata(source)?;
    let name = file_name(source)?;
    let mut target = dest_dir.join(&name);
    if target == source || same_canonical_path_cached(source, &target, canonical_cache) {
        return Ok(TransferOutcome::Skipped);
    }
    let mut replace_existing = false;
    if let Ok(dest_meta) = target.symlink_metadata() {
        match conflict {
            ConflictAction::Skip => return Ok(TransferOutcome::Skipped),
            ConflictAction::KeepBoth => {
                // 并发工作池下多个同名源可能同时生成目标名，查重与改名需要串行。
                let _guard = canonical_cache.lock().unwrap_or_else(|e| e.into_inner());
                target = unique_path(&target, meta.is_dir());
            }
            ConflictAction::Replace => replace_existing = true,
            ConflictAction::ReplaceOlder => {
                let same_kind = meta.is_dir() == dest_meta.is_dir();
                let dest_is_newer = match (meta.modified(), dest_meta.modified()) {
                    (Ok(src), Ok(dest)) => src <= dest,
                    _ => false,
                };
                if !same_kind || dest_is_newer {
                    return Ok(TransferOutcome::Skipped);
                }
                replace_existing = true;
            }
        }
    }
    if replace_existing {
        // 并发工作池下多个源可能同名，暂存名必须串行分配，避免两个任务共用同一暂存文件。
        let staging = {
            let _guard = canonical_cache.lock().unwrap_or_else(|e| e.into_inner());
            staging_path(dest_dir, &name)
        };
        let mut done = 0u32;
        let total = copy_total(source, &meta, is_move, control);
        let result = if is_move {
            move_recursive(source, &staging, &meta, control, &mut done, total)
        } else {
            copy_recursive(source, &staging, &meta, control, &mut done, total)
        };
        if let Err(err) = result {
            if source.symlink_metadata().is_ok() {
                let _ = remove_existing(&staging);
            }
            return Err(err);
        }
        let backup = {
            let _guard = canonical_cache.lock().unwrap_or_else(|e| e.into_inner());
            staging_path(dest_dir, &format!("{name}.bak"))
        };
        if let Err(err) = fs::rename(&target, &backup) {
            let _ = remove_existing(&staging);
            return Err(err.into());
        }
        if let Err(err) = fs::rename(&staging, &target) {
            let _ = fs::rename(&backup, &target);
            let _ = remove_existing(&staging);
            return Err(err.into());
        }
        let _ = remove_existing(&backup);
        return Ok(TransferOutcome::Completed(target));
    }
    let mut done = 0u32;
    let total = copy_total(source, &meta, is_move, control);
    let result = if is_move {
        move_recursive(source, &target, &meta, control, &mut done, total)
    } else {
        copy_recursive(source, &target, &meta, control, &mut done, total)
    };
    if let Err(err) = result {
        // 中途取消或失败时清理已经写出的半成品，仅当源文件仍在时才删除目标。
        if source.symlink_metadata().is_ok() {
            let _ = remove_existing(&target);
        }
        return Err(err);
    }
    Ok(TransferOutcome::Completed(target))
}

fn default_trash_map_path(home: &Path) -> PathBuf {
    if let Some(db) = std::env::var_os("FINDER_RUST_DB_PATH").map(PathBuf::from) {
        if let Some(parent) = db.parent() {
            return parent.join("trash-map.json");
        }
    }
    home.join("Library/Application Support/Finder-Rust/trash-map.json")
}

fn file_name(path: &Path) -> Result<String, AppError> {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::InvalidPath,
                format!("no name: {}", path.display()),
            )
        })
}

fn validate_name(name: &str) -> Result<(), AppError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            format!("invalid name: {name}"),
        ));
    }
    Ok(())
}

/// 生成唯一路径：`名字 (1).扩展名`、`名字 (2).扩展名`…；目录没有扩展名。
fn unique_path(path: &Path, is_dir: bool) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("/"));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, extension) = split_extension(&name, is_dir);
    let mut number = 1;
    loop {
        let candidate = parent.join(format!("{stem} ({number}){extension}"));
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
        number += 1;
    }
}

fn split_extension(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return (name.to_owned(), String::new());
    }
    match name.rfind('.') {
        Some(index) if index > 0 => (name[..index].to_owned(), name[index..].to_owned()),
        _ => (name.to_owned(), String::new()),
    }
}

fn remove_existing(path: &Path) -> Result<(), AppError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// 统计目录内部的文件数，供任务进度显示；同卷移动只做重命名，不需要统计。
fn copy_total(
    source: &Path,
    meta: &fs::Metadata,
    is_move: bool,
    control: &dyn OperationControl,
) -> u32 {
    if is_move || !meta.is_dir() {
        return 0;
    }
    let total = count_files(source, meta.file_type());
    if total > 0 {
        control.report_files(0, total);
    }
    total
}

fn count_files(path: &Path, file_type: fs::FileType) -> u32 {
    if file_type.is_dir() {
        let mut total = 0u32;
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                if let Ok(child_type) = entry.file_type() {
                    total = total.saturating_add(count_files(&entry.path(), child_type));
                }
            }
        }
        total
    } else if file_type.is_file() {
        1
    } else {
        0
    }
}

fn copy_recursive(
    source: &Path,
    target: &Path,
    meta: &fs::Metadata,
    control: &dyn OperationControl,
    done: &mut u32,
    total: u32,
) -> Result<(), AppError> {
    control.checkpoint()?;
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        let link = fs::read_link(source)?;
        symlink(&link, target)?;
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            control.checkpoint()?;
            let entry = entry?;
            let child_source = entry.path();
            let child_meta = fs::symlink_metadata(&child_source)?;
            let child_target = target.join(entry.file_name());
            copy_recursive(
                &child_source,
                &child_target,
                &child_meta,
                control,
                done,
                total,
            )?;
        }
        return Ok(());
    }
    fs::copy(source, target)?;
    *done = done.saturating_add(1);
    if total > 0 {
        control.report_files(*done, total);
    }
    Ok(())
}

/// 判断源与目标是否指向同一个文件，按目录缓存规范化结果：同一批源文件通常来自同一个目录，
/// 只需规范化一次目录路径，避免每个文件各做两次 `canonicalize`。
fn same_canonical_path_cached(
    source: &Path,
    target: &Path,
    cache: &Mutex<std::collections::HashMap<PathBuf, Option<PathBuf>>>,
) -> bool {
    let canonical_dir = |path: &Path| -> Option<PathBuf> {
        let dir = path.parent()?;
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.get(dir) {
            return cached.clone();
        }
        let resolved = fs::canonicalize(dir).ok();
        cache.insert(dir.to_path_buf(), resolved.clone());
        resolved
    };
    let (Some(source_dir), Some(target_dir)) = (canonical_dir(source), canonical_dir(target))
    else {
        return false;
    };
    source_dir == target_dir && source.file_name() == target.file_name()
}

fn staging_path(dir: &Path, name: &str) -> PathBuf {
    let pid = std::process::id();
    for i in 0u32..10_000 {
        let candidate = dir.join(format!(".finder-rust-stage-{pid}-{i}-{name}"));
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    dir.join(format!(".finder-rust-stage-{pid}-{name}"))
}

fn is_cross_device_error(err: &std::io::Error) -> bool {
    #[cfg(unix)]
    const EXDEV: i32 = 18;
    #[cfg(unix)]
    if err.raw_os_error() == Some(EXDEV) {
        return true;
    }
    err.kind() == std::io::ErrorKind::CrossesDevices
}

fn move_recursive(
    source: &Path,
    target: &Path,
    meta: &fs::Metadata,
    control: &dyn OperationControl,
    done: &mut u32,
    total: u32,
) -> Result<(), AppError> {
    control.checkpoint()?;
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(err) if is_cross_device_error(&err) && (meta.is_dir() || meta.is_file()) => {
            // 仅在跨卷移动（EXDEV）时退回复制后删除。
            let total = if total > 0 {
                total
            } else if meta.is_dir() {
                let total = count_files(source, meta.file_type());
                if total > 0 {
                    control.report_files(0, total);
                }
                total
            } else {
                0
            };
            copy_recursive(source, target, meta, control, done, total)?;
            control.checkpoint()?;
            remove_existing(source)?;
            Ok(())
        }
        Err(err) => Err(err.into()),
    }
}

fn remove_target(target: &str) -> Result<(), AppError> {
    let path = Path::new(target);
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn move_back(pair: &OpPair) -> Result<(), AppError> {
    let target = Path::new(&pair.target);
    if target.symlink_metadata().is_err() {
        // 目标已经不在了，没有可还原的东西。
        return Ok(());
    }
    let source = Path::new(&pair.source);
    if source.symlink_metadata().is_ok() {
        return Err(AppError::new(
            ErrorCode::Io,
            format!("source already exists: {}", pair.source),
        ));
    }
    let parent = source.parent().ok_or_else(|| {
        AppError::new(
            ErrorCode::InvalidPath,
            format!("no parent: {}", pair.source),
        )
    })?;
    fs::create_dir_all(parent)?;
    fs::rename(target, source)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn native_trash(path: &Path) -> Result<PathBuf, AppError> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let path_text = path.to_str().ok_or_else(|| {
        AppError::new(
            ErrorCode::InvalidPath,
            format!("路径不是有效 UTF-8: {}", path.display()),
        )
    })?;
    let ns_path = NSString::from_str(path_text);
    let url = NSURL::fileURLWithPath(&ns_path);
    let manager = NSFileManager::defaultManager();
    let mut resulting: Option<objc2::rc::Retained<NSURL>> = None;
    manager
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting))
        .map_err(|err| {
            AppError::new(
                ErrorCode::Io,
                format!("无法移入废纸篓：{}", err.localizedDescription()),
            )
        })?;
    if let Some(result_url) = resulting {
        if let Some(result_path) = result_url.path() {
            return Ok(PathBuf::from(result_path.to_string()));
        }
    }
    // 极少数系统版本不返回 resultingItemURL，按约定路径兜底。
    let name = file_name(path)?;
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    Ok(home.join(".Trash").join(name))
}

#[cfg(not(target_os = "macos"))]
fn native_trash(path: &Path) -> Result<PathBuf, AppError> {
    Err(AppError::new(
        ErrorCode::Unsupported,
        format!("当前平台不支持系统废纸篓: {}", path.display()),
    ))
}

#[cfg(unix)]
fn symlink(link: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(link, target)
}

#[cfg(not(unix))]
fn symlink(_link: &Path, _target: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlink copy not supported",
    ))
}

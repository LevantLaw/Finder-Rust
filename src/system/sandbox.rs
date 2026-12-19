//! 安全作用域书签与目录授权。
//!
//! App Sandbox 版本在启动时恢复已保存的书签并持有访问作用域；用户通过系统
//! `NSOpenPanel` 选择目录后立即创建并保存书签，进程存活期间一直保持授权。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use contracts::{AppError, ErrorCode, SandboxStatus};
use serde::{Deserialize, Serialize};

const RESTORE_ERROR_CORRUPT: &str = "目录授权记录格式损坏，请重新选择文件夹。原记录已备份。";
const RESTORE_ERROR_CORRUPT_BACKUP: &str =
    "目录授权记录损坏且备份失败，原文件未改写。请修复存储后重试。";
const RESTORE_ERROR_IO: &str = "目录授权记录读取失败，原文件未改写。请修复存储后重试。";

#[derive(Debug, Clone)]
pub struct OpenedBookmark {
    pub path: String,
    pub refreshed: Option<String>,
    pub stale: bool,
    pub scope: usize,
}

#[derive(Debug, Clone)]
pub struct PickedFolder {
    pub path: String,
    pub bookmark: Option<String>,
}

/// 书签后端：生产走 macOS 原生实现，测试可替换为内存实现。
pub trait BookmarkBackend: Send + Sync {
    fn create(&self, path: &str, explicit_scope: bool) -> Result<String, AppError>;
    fn open(&self, bookmark: &str) -> Result<OpenedBookmark, AppError>;
    fn close(&self, scope: usize);
    fn pick_folder(&self) -> Result<Option<PickedFolder>, AppError>;
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookmarkStore {
    #[serde(default)]
    bookmarks: BTreeMap<String, String>,
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

struct Grant {
    bookmark: String,
    scope: usize,
    canonical_root: String,
}

#[derive(Default)]
struct Inner {
    grants: HashMap<String, Grant>,
    aliases: BTreeMap<String, String>,
    unavailable: BTreeMap<String, String>,
    restore_error: Option<String>,
    load_failed: bool,
}

#[derive(Default)]
struct LoadedStore {
    store: BookmarkStore,
    error: Option<String>,
    load_failed: bool,
}

pub struct SecurityScopeManager {
    restricted: bool,
    store_path: PathBuf,
    backend: Arc<dyn BookmarkBackend>,
    internal_roots: Vec<String>,
    inner: Mutex<Inner>,
}

impl SecurityScopeManager {
    /// 生产构造：使用原生 AppKit/Foundation 书签实现，并在受限模式下恢复书签。
    pub fn new(store_path: PathBuf, restricted: bool, internal_roots: Vec<PathBuf>) -> Self {
        Self::with_backend(
            store_path,
            restricted,
            Arc::new(NativeBookmarkBackend),
            internal_roots,
        )
    }

    pub fn with_backend(
        store_path: PathBuf,
        restricted: bool,
        backend: Arc<dyn BookmarkBackend>,
        internal_roots: Vec<PathBuf>,
    ) -> Self {
        let internal_roots = internal_roots
            .into_iter()
            .map(|path| real_path(&path.to_string_lossy()))
            .collect();
        let manager = Self {
            restricted,
            store_path,
            backend,
            internal_roots,
            inner: Mutex::new(Inner::default()),
        };
        if restricted {
            let loaded = manager.read_store();
            let initial_error = loaded.error.clone();
            let has_error = loaded.error.is_some();
            let mut inner = manager.lock();
            inner.restore_error = loaded.error;
            inner.load_failed = loaded.load_failed;
            if !loaded.load_failed && !has_error {
                manager.restore_locked(&mut inner, loaded.store);
                if inner.restore_error.is_none() {
                    inner.restore_error = initial_error;
                }
            }
        }
        manager
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_store(&self) -> LoadedStore {
        let raw = match std::fs::read_to_string(&self.store_path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return LoadedStore::default()
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotADirectory => {
                return LoadedStore::default()
            }
            Err(err) => {
                return LoadedStore {
                    error: Some(format!("{RESTORE_ERROR_IO}: {err}")),
                    load_failed: true,
                    ..LoadedStore::default()
                }
            }
        };
        let parsed = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|value| {
                if value.get("bookmarks").is_some() {
                    serde_json::from_value::<BookmarkStore>(value).ok()
                } else {
                    serde_json::from_value::<BTreeMap<String, String>>(value)
                        .ok()
                        .map(|bookmarks| BookmarkStore {
                            bookmarks,
                            aliases: BTreeMap::new(),
                        })
                }
            });
        let valid = parsed.filter(|store| {
            store
                .bookmarks
                .iter()
                .all(|(path, bookmark)| is_absolute(path) && !bookmark.is_empty())
                && store.aliases.iter().all(|(alias, target)| {
                    is_absolute(alias) && is_absolute(target) && !target.is_empty()
                })
        });
        match valid {
            Some(store) => LoadedStore {
                store,
                ..LoadedStore::default()
            },
            None => {
                let backup = backup_invalid(&self.store_path);
                match backup {
                    Ok(()) => LoadedStore {
                        error: Some(RESTORE_ERROR_CORRUPT.to_string()),
                        ..LoadedStore::default()
                    },
                    Err(err) => LoadedStore {
                        error: Some(format!("{RESTORE_ERROR_CORRUPT_BACKUP}: {err}")),
                        load_failed: true,
                        ..LoadedStore::default()
                    },
                }
            }
        }
    }

    fn save_store(&self, store: &BookmarkStore) -> Result<(), AppError> {
        if let Some(parent) = self.store_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut temp = self.store_path.clone().into_os_string();
        temp.push(".tmp");
        let temp = PathBuf::from(temp);
        let json = serde_json::to_string(store)
            .map_err(|e| AppError::new(ErrorCode::Internal, format!("序列化书签失败: {e}")))?;
        std::fs::write(&temp, json)?;
        if let Err(err) = std::fs::rename(&temp, &self.store_path) {
            let _ = std::fs::remove_file(&temp);
            return Err(err.into());
        }
        Ok(())
    }

    fn restore_locked(&self, inner: &mut Inner, saved: BookmarkStore) {
        let mut restored: HashMap<String, Grant> = HashMap::new();
        let mut aliases = saved.aliases.clone();
        let mut bookmarks = saved.bookmarks.clone();
        let mut unavailable = BTreeMap::new();
        for (old_path, bookmark) in &saved.bookmarks {
            let opened = match self.backend.open(bookmark) {
                Ok(opened) if opened.scope != 0 => opened,
                _ => {
                    unavailable.insert(old_path.clone(), bookmark.clone());
                    continue;
                }
            };
            let canonical = real_path(&opened.path);
            if let Some(previous) = restored.remove(&canonical) {
                self.backend.close(previous.scope);
            }
            let refreshed = opened.refreshed.unwrap_or_else(|| bookmark.clone());
            bookmarks.remove(old_path);
            if canonical != *old_path {
                for value in aliases.values_mut() {
                    if is_within(value, old_path) {
                        *value = rebase(value, old_path, &canonical);
                    }
                }
                aliases.insert(old_path.clone(), canonical.clone());
            }
            bookmarks.insert(canonical.clone(), refreshed.clone());
            restored.insert(
                canonical.clone(),
                Grant {
                    bookmark: refreshed,
                    scope: opened.scope,
                    canonical_root: canonical,
                },
            );
        }
        if let Err(err) = self.save_store(&BookmarkStore {
            bookmarks: bookmarks.clone(),
            aliases: aliases.clone(),
        }) {
            for grant in restored.values() {
                self.backend.close(grant.scope);
            }
            inner.unavailable = saved.bookmarks.into_iter().collect::<BTreeMap<_, _>>();
            inner.restore_error = Some(format!(
                "目录授权恢复未完成，当前未授权，原记录已保留。请修复存储后重试：{err}"
            ));
            return;
        }
        for grant in inner.grants.values() {
            self.backend.close(grant.scope);
        }
        inner.grants = restored;
        inner.aliases = aliases;
        inner.unavailable = unavailable;
        inner.restore_error = None;
    }

    /// 重新尝试恢复之前不可用的书签。
    pub fn retry_unavailable(&self) {
        if !self.restricted {
            return;
        }
        let loaded = self.read_store();
        let initial_error = loaded.error.clone();
        let has_error = loaded.error.is_some();
        let mut inner = self.lock();
        inner.restore_error = loaded.error;
        inner.load_failed = loaded.load_failed;
        if !loaded.load_failed && !has_error {
            self.restore_locked(&mut inner, loaded.store);
            if inner.restore_error.is_none() {
                inner.restore_error = initial_error;
            }
        }
    }

    /// 通过系统打开面板选择目录；受限模式下立即保存书签并持有访问作用域。
    pub fn choose_folder(&self) -> Result<Option<String>, AppError> {
        let Some(picked) = self.backend.pick_folder()? else {
            return Ok(None);
        };
        let path = normalize_root(&picked.path);
        if self.restricted {
            if let Some(bookmark) = picked.bookmark.filter(|b| !b.is_empty()) {
                self.remember_bookmark(&bookmark, Some(&path))?;
            } else {
                self.remember_selection(&path)?;
            }
        }
        Ok(Some(path))
    }

    pub fn remember_selection(&self, path: &str) -> Result<(), AppError> {
        if !self.restricted {
            return Ok(());
        }
        if !is_absolute(path) {
            return Err(AppError::new(ErrorCode::InvalidPath, "需要绝对路径"));
        }
        let path = normalize_root(path);
        let bookmark = self.backend.create(&path, true)?;
        self.remember_bookmark(&bookmark, Some(&path))
    }

    fn remember_bookmark(
        &self,
        bookmark: &str,
        original_path: Option<&str>,
    ) -> Result<(), AppError> {
        let opened = self.backend.open(bookmark)?;
        if opened.scope == 0 {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "无法启用安全作用域访问",
            ));
        }
        let canonical = real_path(&opened.path);
        let path = original_path
            .map(normalize_root)
            .unwrap_or_else(|| canonical.clone());
        let refreshed = opened
            .refreshed
            .clone()
            .unwrap_or_else(|| bookmark.to_string());
        let mut inner = self.lock();
        let mut saved = BookmarkStore {
            bookmarks: inner
                .grants
                .iter()
                .map(|(root, grant)| (root.clone(), grant.bookmark.clone()))
                .chain(
                    inner
                        .unavailable
                        .iter()
                        .map(|(root, bookmark)| (root.clone(), bookmark.clone())),
                )
                .collect(),
            aliases: inner.aliases.clone(),
        };
        if inner.load_failed {
            // 上次读取失败时先重新读取；仍失败就拒绝写入，避免覆盖原有授权记录。
            let loaded = self.read_store();
            if loaded.load_failed {
                return Err(AppError::new(
                    ErrorCode::Io,
                    loaded
                        .error
                        .unwrap_or_else(|| "目录授权记录读取失败，原文件未改写。".to_string()),
                ));
            }
            saved = BookmarkStore {
                bookmarks: loaded.store.bookmarks,
                aliases: loaded.store.aliases,
            };
        } else if saved.bookmarks.is_empty() {
            // 首次保存时以磁盘记录为基础，避免覆盖其他实例写入的条目。
            if let Ok(raw) = std::fs::read_to_string(&self.store_path) {
                if let Ok(store) = serde_json::from_str::<BookmarkStore>(&raw) {
                    saved = store;
                }
            }
        }
        saved.bookmarks.remove(&path);
        saved.bookmarks.insert(canonical.clone(), refreshed.clone());
        if path != canonical {
            saved.aliases.insert(path.clone(), canonical.clone());
        }
        if let Err(err) = self.save_store(&saved) {
            self.backend.close(opened.scope);
            return Err(err);
        }
        if let Some(old) = inner.grants.remove(&canonical) {
            self.backend.close(old.scope);
        }
        inner.grants.insert(
            canonical.clone(),
            Grant {
                bookmark: refreshed,
                scope: opened.scope,
                canonical_root: canonical.clone(),
            },
        );
        inner.aliases = saved.aliases;
        inner.unavailable.remove(&path);
        inner.unavailable.remove(&canonical);
        inner.restore_error = None;
        inner.load_failed = false;
        Ok(())
    }

    pub fn revoke(&self, path: &str) -> Result<(), AppError> {
        if !self.restricted {
            return Ok(());
        }
        let canonical = real_path(path);
        let mut inner = self.lock();
        let mut saved = BookmarkStore {
            bookmarks: inner
                .grants
                .iter()
                .map(|(root, grant)| (root.clone(), grant.bookmark.clone()))
                .chain(
                    inner
                        .unavailable
                        .iter()
                        .map(|(root, bookmark)| (root.clone(), bookmark.clone())),
                )
                .collect(),
            aliases: inner.aliases.clone(),
        };
        saved
            .bookmarks
            .retain(|root, _| root != path && root != &canonical);
        saved
            .aliases
            .retain(|alias, target| alias != path && !is_within(target, &canonical));
        self.save_store(&saved)?;
        for key in [path.to_string(), canonical.clone()] {
            if let Some(grant) = inner.grants.remove(&key) {
                self.backend.close(grant.scope);
            }
        }
        inner.aliases = saved.aliases;
        inner.unavailable.remove(path);
        inner.unavailable.remove(&canonical);
        Ok(())
    }

    pub fn resolve_path(&self, path: &str) -> String {
        let inner = self.lock();
        let mut candidates: Vec<(&String, &String)> = inner.aliases.iter().collect();
        candidates.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
        for (old_root, new_root) in candidates {
            if is_within(path, old_root) {
                return rebase(path, old_root, new_root);
            }
        }
        path.to_string()
    }

    pub fn can_access(&self, path: &str) -> bool {
        if !self.restricted {
            return true;
        }
        if !is_absolute(path) {
            return false;
        }
        let canonical = real_path(path);
        if self
            .internal_roots
            .iter()
            .any(|root| is_within(&canonical, root))
        {
            return true;
        }
        let inner = self.lock();
        inner
            .grants
            .values()
            .any(|grant| is_within(&canonical, &grant.canonical_root))
    }

    pub fn ensure_access(&self, path: &str) -> Result<(), AppError> {
        if self.can_access(path) {
            Ok(())
        } else {
            Err(AppError::new(
                ErrorCode::PermissionDenied,
                "此位置尚未授权或授权已失效。请通过“选择文件夹”重新授权；离线磁盘请先连接。",
            ))
        }
    }

    pub fn status(&self) -> SandboxStatus {
        let inner = self.lock();
        let mut authorized: Vec<String> = inner.grants.keys().cloned().collect();
        authorized.sort();
        SandboxStatus {
            restricted: self.restricted,
            authorized_roots: authorized,
            unavailable_roots: inner.unavailable.keys().cloned().collect(),
            restore_error: inner.restore_error.clone(),
        }
    }

    pub fn restricted(&self) -> bool {
        self.restricted
    }
}

impl Drop for SecurityScopeManager {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            for (_, grant) in inner.grants.drain() {
                self.backend.close(grant.scope);
            }
        }
    }
}

fn backup_invalid(store: &Path) -> Result<(), std::io::Error> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut backup = store.as_os_str().to_os_string();
    backup.push(format!(".invalid-{nanos}"));
    std::fs::copy(store, PathBuf::from(backup))?;
    Ok(())
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

fn normalize_root(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn real_path(path: &str) -> String {
    let path = Path::new(path);
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return resolved.to_string_lossy().into_owned();
    }
    let mut existing = path.to_path_buf();
    let mut suffix = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(|n| n.to_os_string()) else {
            break;
        };
        suffix.push(name);
        if !existing.pop() {
            break;
        }
    }
    let mut base = std::fs::canonicalize(&existing).unwrap_or(existing);
    for part in suffix.iter().rev() {
        base.push(part);
    }
    base.to_string_lossy().into_owned()
}

pub fn is_within(path: &str, root: &str) -> bool {
    let root = normalize_root(root);
    if root == "/" {
        return path.starts_with('/');
    }
    path == root
        || path
            .strip_prefix(&root)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn rebase(path: &str, old_root: &str, new_root: &str) -> String {
    let old = normalize_root(old_root);
    let new = normalize_root(new_root);
    if old == "/" {
        return format!("{}{}", new.trim_end_matches('/'), path);
    }
    let rest = if path == old {
        ""
    } else {
        path.strip_prefix(&old).unwrap_or(path)
    };
    format!("{}{}", new.trim_end_matches('/'), rest)
}

/// 默认书签文件路径：`~/Library/Application Support/Finder-Rust/directory-bookmarks.json`。
pub fn default_bookmark_store_path() -> PathBuf {
    if let Some(custom) = std::env::var_os("FINDER_RUST_BOOKMARK_STORE") {
        return PathBuf::from(custom);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library")
        .join("Application Support")
        .join("Finder-Rust")
        .join("directory-bookmarks.json")
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int, c_void};

    extern "C" {
        pub fn me_sandbox_free_string(value: *mut c_char);
        pub fn me_sandbox_pick_folder(
            out_path: *mut *mut c_char,
            out_bookmark: *mut *mut c_char,
            out_error: *mut *mut c_char,
        ) -> c_int;
        pub fn me_sandbox_bookmark_create(
            path: *const c_char,
            explicit_scope: bool,
            out_error: *mut *mut c_char,
        ) -> *mut c_char;
        pub fn me_sandbox_bookmark_open(
            bookmark: *const c_char,
            out_path: *mut *mut c_char,
            out_refreshed: *mut *mut c_char,
            out_stale: *mut bool,
            out_error: *mut *mut c_char,
        ) -> *mut c_void;
        pub fn me_sandbox_bookmark_close(scope: *mut c_void);
    }

    pub fn take(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let value = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { me_sandbox_free_string(ptr) };
        Some(value)
    }

    pub struct NativeBookmarkBackend;

    impl super::BookmarkBackend for NativeBookmarkBackend {
        fn create(&self, path: &str, explicit_scope: bool) -> Result<String, AppError> {
            let path = CString::new(path)
                .map_err(|_| AppError::new(ErrorCode::InvalidPath, "路径包含无效字符"))?;
            let mut error = std::ptr::null_mut();
            let result =
                unsafe { me_sandbox_bookmark_create(path.as_ptr(), explicit_scope, &mut error) };
            let message = take(error);
            match take(result) {
                Some(bookmark) => Ok(bookmark),
                None => Err(AppError::new(
                    ErrorCode::PermissionDenied,
                    message.unwrap_or_else(|| "无法创建安全作用域书签".to_string()),
                )),
            }
        }

        fn open(&self, bookmark: &str) -> Result<OpenedBookmark, AppError> {
            let bookmark = CString::new(bookmark)
                .map_err(|_| AppError::new(ErrorCode::InvalidPath, "书签包含无效字符"))?;
            let mut out_path = std::ptr::null_mut();
            let mut out_refreshed = std::ptr::null_mut();
            let mut stale = false;
            let mut error = std::ptr::null_mut();
            let scope = unsafe {
                me_sandbox_bookmark_open(
                    bookmark.as_ptr(),
                    &mut out_path,
                    &mut out_refreshed,
                    &mut stale,
                    &mut error,
                )
            };
            let message = take(error);
            let path = take(out_path);
            let refreshed = take(out_refreshed);
            match (scope.is_null(), path) {
                (false, Some(path)) => Ok(OpenedBookmark {
                    path,
                    refreshed,
                    stale,
                    scope: scope as usize,
                }),
                (false, None) => {
                    unsafe { me_sandbox_bookmark_close(scope) };
                    Err(AppError::new(
                        ErrorCode::PermissionDenied,
                        message.unwrap_or_else(|| "无法读取书签路径".to_string()),
                    ))
                }
                (true, _) => Err(AppError::new(
                    ErrorCode::PermissionDenied,
                    message.unwrap_or_else(|| "无法解析安全作用域书签".to_string()),
                )),
            }
        }

        fn close(&self, scope: usize) {
            if scope != 0 {
                unsafe { me_sandbox_bookmark_close(scope as *mut c_void) };
            }
        }

        fn pick_folder(&self) -> Result<Option<PickedFolder>, AppError> {
            let mut out_path = std::ptr::null_mut();
            let mut out_bookmark = std::ptr::null_mut();
            let mut error = std::ptr::null_mut();
            let result =
                unsafe { me_sandbox_pick_folder(&mut out_path, &mut out_bookmark, &mut error) };
            let message = take(error);
            let path = take(out_path);
            let bookmark = take(out_bookmark);
            match result {
                1 => match path {
                    Some(path) => Ok(Some(PickedFolder { path, bookmark })),
                    None => Err(AppError::new(
                        ErrorCode::Internal,
                        "文件夹选择器没有返回路径",
                    )),
                },
                0 => Ok(None),
                _ => Err(AppError::new(
                    ErrorCode::Internal,
                    message.unwrap_or_else(|| "无法打开文件夹选择器".to_string()),
                )),
            }
        }
    }
}

#[cfg(target_os = "macos")]
use native::NativeBookmarkBackend;

#[cfg(not(target_os = "macos"))]
struct NativeBookmarkBackend;

#[cfg(not(target_os = "macos"))]
impl BookmarkBackend for NativeBookmarkBackend {
    fn create(&self, _path: &str, _explicit_scope: bool) -> Result<String, AppError> {
        Err(AppError::new(
            ErrorCode::Unsupported,
            "仅 macOS 支持安全作用域书签",
        ))
    }
    fn open(&self, _bookmark: &str) -> Result<OpenedBookmark, AppError> {
        Err(AppError::new(
            ErrorCode::Unsupported,
            "仅 macOS 支持安全作用域书签",
        ))
    }
    fn close(&self, _scope: usize) {}
    fn pick_folder(&self) -> Result<Option<PickedFolder>, AppError> {
        Err(AppError::new(
            ErrorCode::Unsupported,
            "仅 macOS 支持文件夹选择器",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeState {
        next_scope: usize,
        closed: Vec<usize>,
        pick: Option<PickedFolder>,
        moved: HashMap<String, String>,
        refreshed: HashMap<String, String>,
        create_error: bool,
    }

    struct FakeBackend {
        state: Mutex<FakeState>,
    }

    impl FakeBackend {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(FakeState::default()),
            })
        }

        fn set_pick(&self, pick: Option<PickedFolder>) {
            self.state.lock().unwrap().pick = pick;
        }

        fn move_path(&self, from: &str, to: &str) {
            self.state
                .lock()
                .unwrap()
                .moved
                .insert(from.to_string(), to.to_string());
        }

        fn refresh_bookmark(&self, old: &str, new: &str) {
            self.state
                .lock()
                .unwrap()
                .refreshed
                .insert(old.to_string(), new.to_string());
        }

        fn closed(&self) -> Vec<usize> {
            self.state.lock().unwrap().closed.clone()
        }
    }

    impl BookmarkBackend for FakeBackend {
        fn create(&self, path: &str, _explicit_scope: bool) -> Result<String, AppError> {
            if self.state.lock().unwrap().create_error {
                return Err(AppError::new(ErrorCode::PermissionDenied, "create failed"));
            }
            Ok(format!("bm:{path}"))
        }

        fn open(&self, bookmark: &str) -> Result<OpenedBookmark, AppError> {
            let Some(raw_path) = bookmark.strip_prefix("bm:") else {
                return Err(AppError::new(ErrorCode::PermissionDenied, "bad bookmark"));
            };
            let mut state = self.state.lock().unwrap();
            state.next_scope += 1;
            let scope = state.next_scope;
            let path = state
                .moved
                .get(raw_path)
                .cloned()
                .unwrap_or_else(|| raw_path.to_string());
            let refreshed = state.refreshed.get(bookmark).cloned();
            Ok(OpenedBookmark {
                path,
                refreshed,
                stale: false,
                scope,
            })
        }

        fn close(&self, scope: usize) {
            self.state.lock().unwrap().closed.push(scope);
        }

        fn pick_folder(&self) -> Result<Option<PickedFolder>, AppError> {
            Ok(self.state.lock().unwrap().pick.clone())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "finder-rust-sandbox-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unrestricted_manager_allows_everything_without_bookmarks() {
        let root = temp_dir("unrestricted");
        let backend = FakeBackend::new();
        let store = root.join("bookmarks.json");
        let manager =
            SecurityScopeManager::with_backend(store.clone(), false, backend.clone(), Vec::new());
        assert!(!manager.restricted());
        assert!(manager.can_access("/definitely/not/here"));
        manager.remember_selection("/anywhere").unwrap();
        assert!(!store.exists());
        assert!(manager.status().authorized_roots.is_empty());
        let picked = root.join("picked");
        std::fs::create_dir_all(&picked).unwrap();
        backend.set_pick(Some(PickedFolder {
            path: picked.to_string_lossy().into_owned(),
            bookmark: None,
        }));
        let chosen = manager.choose_folder().unwrap();
        assert_eq!(chosen, Some(normalize_root(&picked.to_string_lossy())));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn restricted_choose_persists_bookmark_and_revokes() {
        let root = temp_dir("choose");
        let allowed = root.join("allowed");
        let child = allowed.join("child.txt");
        let outside = root.join("outside.txt");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::write(&child, b"x").unwrap();
        std::fs::write(&outside, b"x").unwrap();
        let backend = FakeBackend::new();
        let store = root.join("state").join("bookmarks.json");
        let manager =
            SecurityScopeManager::with_backend(store.clone(), true, backend.clone(), Vec::new());
        let canonical = real_path(&allowed.to_string_lossy());
        backend.set_pick(Some(PickedFolder {
            path: allowed.to_string_lossy().into_owned(),
            bookmark: Some(format!("bm:{}", allowed.to_string_lossy())),
        }));
        assert_eq!(
            manager.choose_folder().unwrap(),
            Some(allowed.to_string_lossy().into_owned())
        );
        assert!(manager.can_access(&child.to_string_lossy()));
        assert!(!manager.can_access(&outside.to_string_lossy()));
        assert!(manager.ensure_access(&outside.to_string_lossy()).is_err());
        assert_eq!(manager.status().authorized_roots, vec![canonical.clone()]);
        let saved = std::fs::read_to_string(&store).unwrap();
        assert!(saved.contains(&canonical));
        manager.revoke(&allowed.to_string_lossy()).unwrap();
        assert!(!manager.can_access(&child.to_string_lossy()));
        assert_eq!(backend.closed().len(), 1);
        assert!(!std::fs::read_to_string(&store)
            .unwrap()
            .contains(&canonical));
        backend.set_pick(None);
        assert_eq!(manager.choose_folder().unwrap(), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn restricted_restores_saved_bookmarks_and_aliases_moved_roots() {
        let root = temp_dir("restore");
        let old_root = root.join("old");
        let new_root = root.join("new");
        let child = new_root.join("nested").join("file.txt");
        std::fs::create_dir_all(child.parent().unwrap()).unwrap();
        std::fs::write(&child, b"x").unwrap();
        let backend = FakeBackend::new();
        backend.move_path(&old_root.to_string_lossy(), &new_root.to_string_lossy());
        let old_bookmark = format!("bm:{}", old_root.to_string_lossy());
        backend.refresh_bookmark(&old_bookmark, "new-bookmark");
        let store = root.join("bookmarks.json");
        let saved = serde_json::json!({
            "bookmarks": { old_root.to_string_lossy().as_ref(): old_bookmark },
            "aliases": {}
        });
        std::fs::write(&store, saved.to_string()).unwrap();
        let manager =
            SecurityScopeManager::with_backend(store.clone(), true, backend.clone(), Vec::new());
        let canonical_new = real_path(&new_root.to_string_lossy());
        let status = manager.status();
        assert_eq!(status.authorized_roots, vec![canonical_new.clone()]);
        assert!(status.unavailable_roots.is_empty());
        let old_child = old_root.join("nested").join("file.txt");
        let resolved = manager.resolve_path(&old_child.to_string_lossy());
        assert_eq!(resolved, real_path(&child.to_string_lossy()));
        assert!(manager.can_access(&resolved));
        let stored = std::fs::read_to_string(&store).unwrap();
        assert!(stored.contains("new-bookmark"));
        drop(manager);
        assert!(!backend.closed().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn corrupt_store_is_backed_up_and_replaced_on_next_grant() {
        let root = temp_dir("corrupt");
        let allowed = root.join("allowed");
        std::fs::create_dir_all(&allowed).unwrap();
        let backend = FakeBackend::new();
        let store = root.join("bookmarks.json");
        std::fs::write(&store, b"not json").unwrap();
        let manager =
            SecurityScopeManager::with_backend(store.clone(), true, backend.clone(), Vec::new());
        let status = manager.status();
        assert!(status.restore_error.is_some());
        assert!(status.authorized_roots.is_empty());
        assert!(std::fs::read_to_string(&store).unwrap() == "not json");
        let backups: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains(".invalid-"))
            .collect();
        assert_eq!(backups.len(), 1);
        backend.set_pick(Some(PickedFolder {
            path: allowed.to_string_lossy().into_owned(),
            bookmark: Some(format!("bm:{}", allowed.to_string_lossy())),
        }));
        manager.choose_folder().unwrap();
        let status = manager.status();
        assert!(status.restore_error.is_none());
        assert_eq!(status.authorized_roots.len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unavailable_bookmarks_and_internal_roots_are_reported() {
        let root = temp_dir("internal");
        let internal = root.join("internal");
        std::fs::create_dir_all(&internal).unwrap();
        let allowed = root.join("allowed");
        std::fs::create_dir_all(&allowed).unwrap();
        let store = root.join("bookmarks.json");
        let saved = serde_json::json!({
            "bookmarks": { "/missing/volume": "broken-bookmark" },
            "aliases": {}
        });
        std::fs::write(&store, saved.to_string()).unwrap();
        let backend = FakeBackend::new();
        let manager = SecurityScopeManager::with_backend(
            store.clone(),
            true,
            backend.clone(),
            vec![internal.clone()],
        );
        let status = manager.status();
        assert_eq!(
            status.unavailable_roots,
            vec!["/missing/volume".to_string()]
        );
        assert!(manager.can_access(&internal.join("child").to_string_lossy()));
        assert!(!manager.can_access("/missing/volume/file"));
        backend.set_pick(Some(PickedFolder {
            path: allowed.to_string_lossy().into_owned(),
            bookmark: Some(format!("bm:{}", allowed.to_string_lossy())),
        }));
        manager.choose_folder().unwrap();
        let status = manager.status();
        assert_eq!(status.authorized_roots.len(), 1);
        assert_eq!(
            status.unavailable_roots,
            vec!["/missing/volume".to_string()]
        );
        let stored = std::fs::read_to_string(&store).unwrap();
        assert!(stored.contains("broken-bookmark"));
        let _ = std::fs::remove_dir_all(root);
    }
}

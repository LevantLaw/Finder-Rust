use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use contracts::{
    AppError, BatchRenamePlan, BatchRenamePreset, BatchRenameRequest, BridgeStatus, ConflictAction,
    DiagnosticsInfo, DiskInfo, ErrorCode, FavoriteFolder, FileDeliveryEntry, FileEntry,
    InstalledPlugin, ListDirBatch, ListDirRequest, ListDirResponse, LocalSendDevice,
    LocalSendIncomingRequest, LocalSendSendResult, LocalSendStatus, MigrationStatus, Mindmap,
    MountInfo, NetworkLocation, NetworkMountAddress, NetworkServer, OpReport, PhotoAnalysis,
    PhotoAnalysisService, PhotoAnalysisStats, PhotoAnalysisStore, PhotoCover, PhotoMetadata,
    PluginExecuteRequest, PluginExecutionResult, PreviewContent, SandboxStatus, SearchHit,
    SearchIndex, SearchRequest, SearchStatus, SearchStreamEvent, SettingsStore,
    SftpConnectionRequest, SftpEntry, Shortcut, SidebarSnapshot, Tag, TaskConflictOverride,
    TaskKind, TaskSnapshot, ThemeSettings,
};
use delivery::DeliveryManager;
use fs_core::sidebar::SystemSidebar;
use fs_core::{CancelRegistry, DirectoryWatcher, FsCore, FsOps, TaskRunner, ThumbnailService};
use icons::Classifier;
use migrate::MigrationManager;
use network::NetworkManager;
use preview::{MindmapService, PreviewService};
use rename::RenameManager;
use search::{SqliteSearch, VisionOcr};
use settings::shortcuts::ShortcutManager;
use settings::theme::ThemeManager;
use settings::{default_db_path, SqliteSettings};
use system::{SecurityScopeManager, SystemManager, VisionPhotoAnalyzer};
use tags::SqliteTags;

use crate::{file_ops, home_script, photo_analysis, settings_system, shell_args};

/// 一个未能打开、已退回内存库的持久化存储。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDegradation {
    /// 存储名称：`settings`、`tags` 或 `search`。
    pub storage: &'static str,
    pub path: String,
    pub reason: String,
}

/// 应用级服务。界面层只持有契约 trait 对象，不直接依赖具体实现。
pub struct FinderServices {
    pub listing: Arc<dyn contracts::DirectoryListing>,
    pub cancellation: Arc<dyn contracts::Cancellation>,
    pub sidebar: Arc<dyn contracts::SidebarProvider>,
    pub settings: Arc<dyn SettingsStore>,
    pub settings_store: Arc<SqliteSettings>,
    pub ops: Arc<dyn contracts::FileOps>,
    fs_ops: Arc<FsOps>,
    pub tasks: Arc<dyn contracts::TaskQueue>,
    pub preview: Arc<dyn contracts::Previewer>,
    pub mindmap: Arc<dyn contracts::MindmapParser>,
    pub search: Arc<dyn SearchIndex>,
    pub tags: Arc<dyn contracts::TagStore>,
    pub shortcuts: Arc<dyn contracts::ShortcutStore>,
    pub theme: Arc<dyn contracts::ThemeStore>,
    pub rename: Arc<dyn contracts::BatchRenameService>,
    pub network: Arc<dyn contracts::NetworkService>,
    pub delivery: Arc<dyn contracts::DeliveryService>,
    pub disks: Arc<dyn contracts::DiskService>,
    pub photos: Arc<dyn contracts::PhotoService>,
    pub photo_ai: Arc<dyn PhotoAnalysisService>,
    pub photo_analysis_store: Arc<dyn PhotoAnalysisStore>,
    pub plugins: Arc<dyn contracts::PluginService>,
    pub sandbox: Arc<SecurityScopeManager>,
    pub platform: Arc<dyn contracts::PlatformBridge>,
    pub migration: Arc<dyn contracts::MigrationService>,
    /// 文件夹大小与类型统计缓存；同一目录重复打开信息面板时不再遍历。
    pub folder_stats: Arc<fs_core::stats::FolderStatsCache>,
    /// 目录监听器；构造时传入事件回调。
    pub watcher: Option<DirectoryWatcher>,
    pub thumbnails: Arc<ThumbnailService>,
    settings_version: AtomicU64,
    degraded_storages: Vec<StorageDegradation>,
    /// 最近被撤销的操作栈（`task:<id>` 或 `batch-rename`），按撤销顺序记录，供重做时弹出。
    undo_history: Mutex<Vec<String>>,
}

impl FinderServices {
    pub fn new() -> Self {
        Self::with_directory_events(|_| {})
    }

    /// 构造服务层，并把目录外部变化交给传入的回调。
    pub fn with_directory_events<F>(on_directory_changed: F) -> Self
    where
        F: Fn(Vec<String>) + Send + 'static,
    {
        let classifier: Arc<dyn contracts::IconClassifier> = Arc::new(Classifier);
        let cancellation: Arc<dyn contracts::Cancellation> = Arc::new(CancelRegistry::default());
        // 打不开用户数据库时退回内存库，保证浏览功能仍可用；同时记录降级原因供界面提示。
        let mut degraded_storages = Vec::new();
        let settings_path = default_db_path();
        let settings_store = open_or_memory(
            "settings",
            &settings_path,
            SqliteSettings::open,
            SqliteSettings::open_in_memory,
            &mut degraded_storages,
        );
        let settings_store = Arc::new(settings_store);
        let settings: Arc<dyn SettingsStore> = settings_store.clone();
        let tags_path = default_tags_db_path();
        let tags_impl: Arc<SqliteTags> = Arc::new(open_or_memory(
            "tags",
            &tags_path,
            SqliteTags::open,
            SqliteTags::open_in_memory,
            &mut degraded_storages,
        ));
        let tags: Arc<dyn contracts::TagStore> = tags_impl.clone();
        let photo_analysis_store: Arc<dyn PhotoAnalysisStore> = tags_impl;
        let photo_ai: Arc<dyn PhotoAnalysisService> = Arc::new(VisionPhotoAnalyzer::new());
        let open_search = |index: SqliteSearch| -> Arc<dyn SearchIndex> {
            let index = index
                .with_photo_analysis(Arc::clone(&photo_analysis_store))
                .with_photo_analyzer(Arc::clone(&photo_ai), Arc::clone(&settings));
            match VisionOcr::from_env() {
                Some(ocr) => Arc::new(index.with_ocr(Arc::new(ocr))),
                None => Arc::new(index),
            }
        };
        let search_path = default_search_db_path();
        let search_index = open_or_memory(
            "search",
            &search_path,
            SqliteSearch::open,
            SqliteSearch::open_in_memory,
            &mut degraded_storages,
        );
        let search: Arc<dyn SearchIndex> = open_search(search_index);
        let shortcuts: Arc<dyn contracts::ShortcutStore> =
            Arc::new(ShortcutManager::new(Arc::clone(&settings)));
        let theme: Arc<dyn contracts::ThemeStore> =
            Arc::new(ThemeManager::new(Arc::clone(&settings)));
        let rename: Arc<dyn contracts::BatchRenameService> =
            Arc::new(RenameManager::new(Arc::clone(&settings)));
        let delivery: Arc<dyn contracts::DeliveryService> =
            Arc::new(DeliveryManager::new(Arc::clone(&settings)));
        let disks: Arc<dyn contracts::DiskService> = Arc::new(SystemManager::new());
        let photos: Arc<dyn contracts::PhotoService> = Arc::new(SystemManager::new());
        let plugins: Arc<dyn contracts::PluginService> =
            Arc::new(plugins::PluginManager::new(Some(Arc::clone(&settings))));
        let restricted = std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
            || std::env::var("FINDER_RUST_SANDBOX").is_ok_and(|value| value == "1");
        let data_root = default_db_path()
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let cache_root = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .map(|home| home.join("Library/Caches/Finder-Rust"))
            .unwrap_or_default();
        let mut internal_roots = vec![data_root, cache_root, std::env::temp_dir()];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                internal_roots.push(parent.to_path_buf());
            }
        }
        let sandbox = Arc::new(SecurityScopeManager::new(
            system::default_bookmark_store_path(),
            restricted,
            internal_roots,
        ));
        let platform: Arc<dyn contracts::PlatformBridge> = Arc::new(SystemManager::new());
        let migration: Arc<dyn contracts::MigrationService> =
            Arc::new(MigrationManager::new(Arc::clone(&settings)));
        let network: Arc<dyn contracts::NetworkService> =
            Arc::new(NetworkManager::new(Arc::clone(&settings)));
        let fs_ops = Arc::new(FsOps::new());
        let concurrency = settings
            .get_setting("FileTaskConcurrency")
            .ok()
            .flatten()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .map(|value| value.clamp(1, 8))
            .unwrap_or(4);
        fs_ops.set_max_workers(concurrency);
        let ops: Arc<dyn contracts::FileOps> = fs_ops.clone();
        let tasks: Arc<dyn contracts::TaskQueue> =
            Arc::new(TaskRunner::with_tags(Arc::clone(&ops), Arc::clone(&tags)));
        let watcher = match DirectoryWatcher::new(on_directory_changed) {
            Ok(watcher) => Some(watcher),
            Err(err) => {
                eprintln!("directory watcher unavailable: {err}");
                None
            }
        };
        Self {
            listing: Arc::new(FsCore::new(classifier, cancellation.clone())),
            cancellation,
            sidebar: Arc::new(SystemSidebar),
            settings,
            settings_store,
            ops,
            fs_ops,
            tasks,
            folder_stats: Arc::new(fs_core::stats::FolderStatsCache::new()),
            preview: Arc::new(PreviewService),
            mindmap: Arc::new(MindmapService),
            search,
            tags,
            shortcuts,
            theme,
            rename,
            network,
            delivery,
            disks,
            photos,
            photo_ai,
            photo_analysis_store,
            plugins,
            sandbox,
            platform,
            migration,
            watcher,
            thumbnails: Arc::new(ThumbnailService::new()),
            settings_version: AtomicU64::new(0),
            degraded_storages,
            undo_history: Mutex::new(Vec::new()),
        }
    }

    /// 设置写入后的内存版本号，供界面判断是否需要重新读取。
    pub fn settings_version(&self) -> u64 {
        self.settings_version.load(Ordering::SeqCst)
    }

    /// 已退回内存库的持久化存储列表；为空表示所有数据库均正常打开。
    pub fn degraded_storages(&self) -> &[StorageDegradation] {
        &self.degraded_storages
    }

    // ---------- DirectoryService ----------

    pub fn list_dir(&self, mut request: ListDirRequest) -> Result<ListDirResponse, AppError> {
        request.path = self.sandbox.resolve_path(&request.path);
        self.sandbox.ensure_access(&request.path)?;
        self.listing.list_dir(&request)
    }

    /// 流式加载目录：生产端与转发端之间容量为 1，避免大目录把条目一次性堆进内存。
    pub fn stream_dir<F>(
        &self,
        mut request: ListDirRequest,
        mut on_batch: F,
    ) -> Result<(), AppError>
    where
        F: FnMut(ListDirBatch) -> bool,
    {
        request.path = self.sandbox.resolve_path(&request.path);
        self.sandbox.ensure_access(&request.path)?;
        let listing = Arc::clone(&self.listing);
        let (tx, rx) = std::sync::mpsc::sync_channel::<ListDirBatch>(1);
        let producer = std::thread::Builder::new()
            .name("list-dir-stream".into())
            .spawn(move || listing.stream_dir(&request, &mut |batch| tx.send(batch).is_ok()))
            .map_err(|err| AppError::new(ErrorCode::Internal, err.to_string()))?;
        while let Ok(batch) = rx.recv() {
            if !on_batch(batch) {
                break;
            }
        }
        drop(rx);
        producer
            .join()
            .map_err(|_| AppError::new(ErrorCode::Internal, "list stream thread panicked"))??;
        Ok(())
    }

    /// 按路径批量读取条目，保持传入顺序；不存在或无权访问的路径跳过。
    pub fn entries_for_paths(&self, paths: Vec<String>) -> Vec<FileEntry> {
        paths
            .into_iter()
            .filter_map(|path| {
                let resolved = self.sandbox.resolve_path(&path);
                if self.sandbox.ensure_access(&resolved).is_err() {
                    return None;
                }
                self.listing.entry_for_path(&resolved)
            })
            .collect()
    }

    pub fn cancel_request(&self, request_id: String) {
        self.cancellation.cancel(&request_id);
    }

    /// 监听当前打开的目录；同一目录被多个窗格打开时按引用计数保留。
    pub fn watch_directory(&self, path: String) -> Result<(), AppError> {
        let path = self.sandbox.resolve_path(&path);
        self.sandbox.ensure_access(&path)?;
        match &self.watcher {
            Some(watcher) => watcher.watch(&path),
            None => Ok(()),
        }
    }

    pub fn unwatch_directory(&self, path: String) {
        let path = self.sandbox.resolve_path(&path);
        if let Some(watcher) = &self.watcher {
            watcher.unwatch(&path);
        }
    }

    /// 读取或生成缓存缩略图，返回缓存文件路径；生成失败返回 None，由界面回退原图/图标。
    pub fn thumbnail(
        &self,
        path: String,
        max_pixel_size: Option<u32>,
    ) -> Result<Option<String>, AppError> {
        let path = self.sandbox.resolve_path(&path);
        self.sandbox.ensure_access(&path)?;
        let max_pixel_size = max_pixel_size.unwrap_or(256);
        self.thumbnails.thumbnail_path(&path, max_pixel_size)
    }

    // ---------- SettingsService ----------

    pub fn sidebar_snapshot(&self) -> SidebarSnapshot {
        self.sidebar.snapshot()
    }

    pub fn get_setting(&self, key: String) -> Result<Option<String>, AppError> {
        self.settings.get_setting(&key)
    }

    pub fn set_setting(&self, key: String, value: String) -> Result<(), AppError> {
        self.settings.set_setting(&key, &value)?;
        self.settings_version.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    pub fn database_storage_status(&self) -> Result<String, AppError> {
        self.settings_store.storage_status_json()
    }

    pub fn optimize_database(&self) -> Result<String, AppError> {
        self.settings_store.optimize_database_json()
    }

    pub fn get_directory_preferences(&self, path: String) -> Result<Option<String>, AppError> {
        self.settings.get_directory_preferences(&path)
    }

    pub fn save_directory_preferences(&self, path: String, json: String) -> Result<(), AppError> {
        self.settings.save_directory_preferences(&path, &json)?;
        self.settings_version.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    // ---------- AppCatalogService ----------

    pub fn list_installed_apps(&self, include_icons: bool) -> String {
        installed_apps_json(include_icons)
    }

    pub fn applications_for_path(&self, path: String) -> Result<String, AppError> {
        shell_args::validate_absolute_paths(std::slice::from_ref(&path))?;
        Ok(settings::launch_services::applications_for_path(&path))
    }

    pub fn applications_for_extension(&self, extension: String) -> String {
        applications_for_extension_json(&extension)
    }

    pub fn applications_for_extensions(&self, extensions: Vec<String>) -> String {
        applications_for_extensions_json(&extensions)
    }

    pub fn set_default_application_for_extension(
        &self,
        extension: String,
        bundle_id: String,
    ) -> Result<bool, AppError> {
        let bundle_id = shell_args::validate_bundle_id(&bundle_id)?;
        Ok(
            settings::launch_services::set_default_application_for_extension(
                &extension, &bundle_id,
            ),
        )
    }

    pub fn list_open_with_apps(&self) -> Result<String, AppError> {
        self.settings_store.list_open_with_apps_json()
    }

    pub fn add_open_with_app(
        &self,
        bundle_id: String,
        label: String,
        is_top_level: bool,
    ) -> Result<String, AppError> {
        self.settings_store
            .add_open_with_app_json(&bundle_id, &label, is_top_level)
    }

    pub fn update_open_with_app(
        &self,
        id: i64,
        label: Option<String>,
        is_top_level: Option<bool>,
    ) -> Result<String, AppError> {
        self.settings_store
            .update_open_with_app_json(id, label.as_deref(), is_top_level)
    }

    pub fn remove_open_with_app(&self, id: i64) -> Result<String, AppError> {
        self.settings_store.remove_open_with_app_json(id)
    }

    pub fn choose_application(&self) -> Result<Option<String>, AppError> {
        let output = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", "POSIX path of (choose application)"])
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|err| AppError::new(ErrorCode::Internal, err.to_string()))?;
        if !output.status.success() {
            return Ok(None);
        }
        let raw = String::from_utf8_lossy(&output.stdout)
            .trim()
            .trim_end_matches('/')
            .to_string();
        if raw.is_empty() {
            return Ok(None);
        }
        let Some((bundle_id, name)) = settings::apps::app_identity(std::path::Path::new(&raw))
        else {
            return Err(AppError::new(ErrorCode::NotFound, "无法读取所选应用的信息"));
        };
        let icon = settings::launch_services::icon_for_path(&raw);
        Ok(Some(
            serde_json::json!({
                "bundleId": bundle_id,
                "name": name,
                "path": raw,
                "iconBase64": icon,
            })
            .to_string(),
        ))
    }

    pub fn default_application(&self, path: String) -> Result<Option<String>, AppError> {
        shell_args::validate_absolute_paths(std::slice::from_ref(&path))?;
        Ok(settings::launch_services::default_application(&path))
    }

    pub fn application_path_for_bundle_id(&self, bundle_id: String) -> Option<String> {
        application_path_for_bundle_id(&bundle_id)
    }

    pub fn icon_for_path(&self, path: String) -> Option<String> {
        icon_for_path_base64(&path)
    }

    pub fn icons_for_paths(&self, paths: Vec<String>) -> Vec<Option<String>> {
        icons_for_paths_base64(&paths)
    }

    // ---------- ShellService ----------

    pub fn choose_folder(&self) -> Result<Option<String>, AppError> {
        self.sandbox.choose_folder()
    }

    pub fn sandbox_status(&self) -> SandboxStatus {
        self.sandbox.status()
    }

    pub fn revoke_folder_access(&self, path: String) -> Result<(), AppError> {
        self.sandbox.revoke(&path)
    }

    pub fn sandbox_retry_unavailable(&self) -> SandboxStatus {
        self.sandbox.retry_unavailable();
        self.sandbox.status()
    }

    /// 用系统默认浏览器打开 http/https 链接。
    pub fn open_url(&self, url: String) -> Result<(), AppError> {
        shell_args::validate_web_url(&url)?;
        std::process::Command::new("/usr/bin/open")
            .arg(url.trim())
            .spawn()
            .map(|_| ())
            .map_err(|err| AppError::new(ErrorCode::Internal, err.to_string()))
    }

    /// 用系统默认应用打开文件或文件夹。
    pub fn open_entries(&self, paths: Vec<String>) -> Result<(), AppError> {
        shell_args::validate_absolute_paths(&paths)?;
        shell_args::spawn_open(&shell_args::open_entries_args(&paths))
    }

    /// 用指定 bundle id 的应用打开文件；访达与终端改为打开条目所在目录。
    pub fn open_with_app(&self, paths: Vec<String>, bundle_id: String) -> Result<(), AppError> {
        shell_args::validate_absolute_paths(&paths)?;
        let bundle_id = shell_args::validate_bundle_id(&bundle_id)?;
        shell_args::spawn_open(&shell_args::open_with_app_args(&paths, &bundle_id))
    }

    /// 在访达中打开条目所在目录。
    pub fn reveal_in_finder(&self, paths: Vec<String>) -> Result<(), AppError> {
        shell_args::validate_absolute_paths(&paths)?;
        shell_args::spawn_open(&shell_args::reveal_in_finder_args(&paths))
    }

    /// 在终端中打开条目所在目录。
    pub fn open_in_terminal(&self, path: String) -> Result<(), AppError> {
        shell_args::validate_absolute_paths(std::slice::from_ref(&path))?;
        let directory = shell_args::containing_directory(&path);
        shell_args::spawn_open(&shell_args::open_in_terminal_args(&directory))
    }

    // ---------- FileOpsService ----------

    pub fn copy_entries(
        &self,
        sources: Vec<String>,
        dest_dir: String,
        conflict: ConflictAction,
    ) -> Result<OpReport, AppError> {
        let report = self.ops.copy(&sources, &dest_dir, conflict)?;
        sync_tags_report(self.tags.as_ref(), &report, true);
        Ok(report)
    }

    pub fn move_entries(
        &self,
        sources: Vec<String>,
        dest_dir: String,
        conflict: ConflictAction,
    ) -> Result<OpReport, AppError> {
        let report = self.ops.move_entries(&sources, &dest_dir, conflict)?;
        sync_tags_report(self.tags.as_ref(), &report, false);
        Ok(report)
    }

    pub fn find_conflicts(&self, sources: Vec<String>, dest_dir: String) -> Vec<String> {
        self.ops.find_conflicts(&sources, &dest_dir)
    }

    pub fn delete_to_trash(&self, paths: Vec<String>) -> Result<OpReport, AppError> {
        let report = self.ops.delete_to_trash(&paths)?;
        sync_tags_report(self.tags.as_ref(), &report, false);
        Ok(report)
    }

    pub fn delete_permanent(&self, paths: Vec<String>) -> Result<OpReport, AppError> {
        shell_args::validate_absolute_paths(&paths)?;
        let report = self.ops.delete_permanent(&paths)?;
        for path in &report.completed {
            let _ = self.tags.delete_path(path);
        }
        Ok(report)
    }

    pub fn put_back_from_trash(&self, paths: Vec<String>) -> Result<OpReport, AppError> {
        shell_args::validate_absolute_paths(&paths)?;
        let report = self.ops.put_back_from_trash(&paths)?;
        sync_tags_report(self.tags.as_ref(), &report, false);
        Ok(report)
    }

    pub fn empty_trash(&self) -> Result<(), AppError> {
        self.ops.empty_trash()
    }

    pub fn create_folder(&self, parent: String, name: String) -> Result<String, AppError> {
        self.ops.create_folder(&parent, &name)
    }

    pub fn create_file(&self, parent: String, name: String) -> Result<String, AppError> {
        file_ops::create_file(&parent, &name)
    }

    /// 在源文件所在目录创建指向它的软链接（符号链接）。
    pub fn create_symlink(&self, source: String, name: String) -> Result<String, AppError> {
        shell_args::validate_absolute_paths(std::slice::from_ref(&source))?;
        let src = std::path::Path::new(&source);
        let parent = src
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or_else(|| AppError::new(ErrorCode::InvalidPath, format!("no parent: {source}")))?;
        let link = parent.join(&name);
        if link.symlink_metadata().is_ok() {
            return Err(AppError::new(
                ErrorCode::Io,
                format!("already exists: {}", link.display()),
            ));
        }
        std::os::unix::fs::symlink(src, &link)?;
        Ok(link.to_string_lossy().into_owned())
    }

    pub fn rename_entry(&self, path: String, new_name: String) -> Result<String, AppError> {
        let target = self.ops.rename(&path, &new_name)?;
        let _ = self.tags.transfer_path(&path, &target, false);
        Ok(target)
    }

    pub fn file_hash(&self, path: String) -> Result<String, AppError> {
        file_ops::file_hash(&path)
    }

    /// 更新文件任务的并行上限；设置页保存后立即生效。
    pub fn set_ops_concurrency(&self, workers: usize) {
        self.fs_ops.set_max_workers(workers);
    }

    /// 统计文件夹大小与类型分布；命中缓存时不遍历磁盘。
    pub fn folder_stats(&self, path: String) -> Result<fs_core::stats::FolderStats, AppError> {
        self.folder_stats.stats(std::path::Path::new(&path))
    }

    pub fn copy_files(&self, paths: Vec<String>) -> Result<(), AppError> {
        self.platform.copy_files(paths)
    }

    pub fn bridge_status(&self) -> BridgeStatus {
        self.platform.bridge_status()
    }

    // ---------- TaskService ----------

    pub fn enqueue_task(
        &self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
    ) -> Result<String, AppError> {
        self.clear_undo_history();
        self.tasks.enqueue(kind, sources, dest_dir, conflict)
    }

    pub fn enqueue_task_with_conflicts(
        &self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
        conflicts: Vec<TaskConflictOverride>,
    ) -> Result<String, AppError> {
        self.clear_undo_history();
        self.tasks
            .enqueue_with_conflicts(kind, sources, dest_dir, conflict, conflicts)
    }

    /// 在后台线程启动任务，立即返回；进度通过 `task_snapshot` 查询。
    pub fn start_task(&self, id: String) -> Result<(), AppError> {
        let tasks = Arc::clone(&self.tasks);
        std::thread::spawn(move || {
            let _ = tasks.start(&id);
        });
        Ok(())
    }

    pub fn pause_task(&self, id: String) -> Result<(), AppError> {
        self.tasks.pause(&id)
    }

    pub fn resume_task(&self, id: String) -> Result<(), AppError> {
        self.tasks.resume(&id)
    }

    pub fn cancel_task(&self, id: String) -> Result<(), AppError> {
        self.tasks.cancel(&id)
    }

    pub fn retry_task(&self, id: String) -> Result<(), AppError> {
        self.tasks.retry(&id)
    }

    pub fn undo_task(&self, id: String) -> Result<(), AppError> {
        self.tasks.undo(&id)
    }

    pub fn task_snapshot(&self) -> Vec<TaskSnapshot> {
        self.tasks.snapshot()
    }

    /// 撤销最近一个可撤销的文件操作（任务队列优先，其次批量重命名）；返回被撤销的对象标识。
    pub fn undo_last_operation(&self) -> Result<Option<String>, AppError> {
        let task = self
            .tasks
            .snapshot()
            .into_iter()
            .rev()
            .find(|item| item.can_undo);
        let rename_at = self.rename.last_undo_at();
        if !should_prefer_rename(task.as_ref(), rename_at) {
            if let Some(item) = task {
                self.tasks.undo(&item.id)?;
                let id = format!("task:{}", item.id);
                self.push_undo_history(id.clone());
                return Ok(Some(id));
            }
        }
        match self.rename.undo() {
            Ok(report) => {
                for pair in report.pairs.iter().rev() {
                    let _ = self.tags.transfer_path(&pair.target, &pair.source, false);
                }
                self.push_undo_history("batch-rename".to_string());
                Ok(Some("batch-rename".to_string()))
            }
            Err(err) if err.code == ErrorCode::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// 重做最近一次撤销的文件操作；返回被重做的对象标识，没有可重做内容时返回 `None`。
    pub fn redo_last_operation(&self) -> Result<Option<String>, AppError> {
        loop {
            let Some(entry) = self.pop_undo_history() else {
                return Ok(None);
            };
            if entry == "batch-rename" {
                match self.redo_batch_rename() {
                    Ok(report) => {
                        let _ = report;
                        return Ok(Some(entry));
                    }
                    Err(err) if err.code == ErrorCode::NotFound => continue,
                    Err(err) => return Err(err),
                }
            }
            if let Some(id) = entry.strip_prefix("task:") {
                match self.tasks.redo(id) {
                    Ok(()) => return Ok(Some(entry)),
                    Err(err) if err.code == ErrorCode::NotFound => continue,
                    Err(err) => return Err(err),
                }
            }
        }
    }

    pub fn redo_batch_rename(&self) -> Result<OpReport, AppError> {
        let report = self.rename.redo()?;
        for pair in &report.pairs {
            let _ = self.tags.transfer_path(&pair.source, &pair.target, false);
        }
        Ok(report)
    }

    fn push_undo_history(&self, entry: String) {
        self.undo_history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(entry);
    }

    fn pop_undo_history(&self) -> Option<String> {
        self.undo_history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop()
    }

    /// 新的文件操作会让之前的重做记录失效。
    fn clear_undo_history(&self) {
        self.undo_history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    // ---------- PreviewService ----------

    pub fn preview_file(&self, path: String) -> Result<PreviewContent, AppError> {
        let path = self.sandbox.resolve_path(&path);
        self.sandbox.ensure_access(&path)?;
        self.preview.preview(&path)
    }

    pub fn parse_mindmap(&self, path: String) -> Result<Mindmap, AppError> {
        let path = self.sandbox.resolve_path(&path);
        self.sandbox.ensure_access(&path)?;
        self.mindmap.parse(&path)
    }

    // ---------- SearchService ----------

    pub fn index_directory(&self, root: String) -> Result<SearchStatus, AppError> {
        let root = self.sandbox.resolve_path(&root);
        self.sandbox.ensure_access(&root)?;
        self.search.index_directory(&root)
    }

    pub fn search_files(&self, mut request: SearchRequest) -> Result<Vec<SearchHit>, AppError> {
        if let Some(root) = request.root.take() {
            let root = self.sandbox.resolve_path(&root);
            self.sandbox.ensure_access(&root)?;
            request.root = Some(root);
        }
        self.search.search(&request)
    }

    /// 流式搜索：通过回调推送索引补全过程中的结果快照。
    pub fn search_stream<F>(
        &self,
        mut request: SearchRequest,
        request_id: &str,
        mut on_event: F,
    ) -> Result<(), AppError>
    where
        F: FnMut(SearchStreamEvent),
    {
        if let Some(root) = request.root.take() {
            let root = self.sandbox.resolve_path(&root);
            self.sandbox.ensure_access(&root)?;
            request.root = Some(root);
        }
        self.search
            .search_stream(&request, request_id, &mut |event| on_event(event))
    }

    pub fn cancel_search(&self, request_id: String) {
        self.search.cancel_search(&request_id);
    }

    pub fn search_status(&self) -> Result<SearchStatus, AppError> {
        self.search.status()
    }

    pub fn clear_search_index(&self) -> Result<(), AppError> {
        self.search.clear()
    }

    // ---------- TagService ----------

    pub fn list_tags(&self) -> Result<Vec<Tag>, AppError> {
        self.tags.list_tags()
    }

    pub fn list_tags_by_usage(&self) -> Result<Vec<Tag>, AppError> {
        self.tags.list_tags_by_usage()
    }

    pub fn create_tag(&self, name: String, color: Option<String>) -> Result<Tag, AppError> {
        self.tags.create_tag(&name, color)
    }

    pub fn delete_tag(&self, id: String) -> Result<(), AppError> {
        self.tags.delete_tag(&id)
    }

    pub fn tags_for(&self, path: String) -> Result<Vec<Tag>, AppError> {
        self.tags.tags_for(&path)
    }

    pub fn set_file_tags(&self, path: String, tag_ids: Vec<String>) -> Result<(), AppError> {
        self.tags.set_tags(&path, &tag_ids)
    }

    pub fn paths_for_tag(&self, tag_id: String) -> Result<Vec<String>, AppError> {
        self.tags.paths_for_tag(&tag_id)
    }

    pub fn set_rating(&self, path: String, stars: u8) -> Result<(), AppError> {
        self.tags.set_rating(&path, stars)
    }

    pub fn rating_for(&self, path: String) -> Result<u8, AppError> {
        self.tags.rating_for(&path)
    }

    pub fn list_favorite_folders(&self) -> Result<Vec<FavoriteFolder>, AppError> {
        self.tags.list_folders()
    }

    pub fn save_favorite_folder(&self, folder: FavoriteFolder) -> Result<(), AppError> {
        self.tags.save_folder(folder)
    }

    pub fn delete_favorite_folder(&self, id: String) -> Result<(), AppError> {
        self.tags.delete_folder(&id)
    }

    // ---------- PreferencesService ----------

    pub fn list_shortcuts(&self) -> Result<Vec<Shortcut>, AppError> {
        self.shortcuts.list_shortcuts()
    }

    pub fn set_shortcut(&self, id: String, binding: String) -> Result<Vec<Shortcut>, AppError> {
        self.shortcuts.set_shortcut(&id, &binding)
    }

    pub fn reset_shortcut(&self, id: String) -> Result<Vec<Shortcut>, AppError> {
        self.shortcuts.reset_shortcut(&id)
    }

    pub fn reset_all_shortcuts(&self) -> Result<Vec<Shortcut>, AppError> {
        self.shortcuts.reset_all_shortcuts()
    }

    /// 诊断反馈：应用版本、系统与数据库位置。
    pub fn diagnostics_info(&self) -> DiagnosticsInfo {
        DiagnosticsInfo {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            db_path: settings::default_db_path().to_string_lossy().into_owned(),
            search_db_path: default_search_db_path().to_string_lossy().into_owned(),
            tags_db_path: default_tags_db_path().to_string_lossy().into_owned(),
        }
    }

    pub fn get_theme(&self) -> Result<ThemeSettings, AppError> {
        self.theme.get_theme()
    }

    pub fn save_theme(&self, settings: ThemeSettings) -> Result<ThemeSettings, AppError> {
        self.theme.save_theme(settings)
    }

    // ---------- RenameService ----------

    pub fn preview_batch_rename(
        &self,
        request: BatchRenameRequest,
    ) -> Result<BatchRenamePlan, AppError> {
        self.rename.preview(&request)
    }

    pub fn execute_batch_rename(&self, request: BatchRenameRequest) -> Result<OpReport, AppError> {
        self.clear_undo_history();
        let report = self.rename.execute(&request)?;
        for pair in &report.pairs {
            let _ = self.tags.transfer_path(&pair.source, &pair.target, false);
        }
        Ok(report)
    }

    pub fn undo_batch_rename(&self) -> Result<OpReport, AppError> {
        let report = self.rename.undo()?;
        for pair in &report.pairs {
            let _ = self.tags.transfer_path(&pair.target, &pair.source, false);
        }
        Ok(report)
    }

    pub fn list_batch_rename_presets(&self) -> Result<Vec<BatchRenamePreset>, AppError> {
        self.rename.list_presets()
    }

    pub fn save_batch_rename_preset(
        &self,
        preset: BatchRenamePreset,
    ) -> Result<Vec<BatchRenamePreset>, AppError> {
        self.rename.save_preset(preset)
    }

    pub fn delete_batch_rename_preset(
        &self,
        name: String,
    ) -> Result<Vec<BatchRenamePreset>, AppError> {
        self.rename.delete_preset(&name)
    }

    // ---------- NetworkService ----------

    pub fn network_parse_mount_address(
        &self,
        input: String,
    ) -> Result<NetworkMountAddress, AppError> {
        self.network.parse_mount_address(&input)
    }

    pub fn network_mount(&self, input: String) -> Result<MountInfo, AppError> {
        self.network.mount(&input)
    }

    pub fn network_unmount(&self, mount_point: String) -> Result<(), AppError> {
        self.network.unmount(&mount_point)
    }

    pub fn network_list_mounts(&self) -> Vec<MountInfo> {
        self.network.list_mounts()
    }

    pub fn network_discover(&self, timeout_ms: u64) -> Vec<NetworkServer> {
        self.network.discover(timeout_ms)
    }

    pub fn network_list_locations(&self) -> Result<Vec<NetworkLocation>, AppError> {
        self.network.list_locations()
    }

    pub fn network_save_location(
        &self,
        location: NetworkLocation,
    ) -> Result<Vec<NetworkLocation>, AppError> {
        self.network.save_location(location)
    }

    pub fn network_delete_location(&self, id: String) -> Result<Vec<NetworkLocation>, AppError> {
        self.network.delete_location(&id)
    }

    pub fn sftp_host_fingerprint(
        &self,
        request: SftpConnectionRequest,
    ) -> Result<String, AppError> {
        self.network.sftp_host_fingerprint(&request)
    }

    pub fn sftp_list(
        &self,
        request: SftpConnectionRequest,
        path: String,
    ) -> Result<Vec<SftpEntry>, AppError> {
        self.network.sftp_list(&request, &path)
    }

    pub fn sftp_read(
        &self,
        request: SftpConnectionRequest,
        path: String,
    ) -> Result<Vec<u8>, AppError> {
        self.network.sftp_read(&request, &path)
    }

    pub fn sftp_write(
        &self,
        request: SftpConnectionRequest,
        path: String,
        data: Vec<u8>,
    ) -> Result<(), AppError> {
        self.network.sftp_write(&request, &path, &data)
    }

    // ---------- DeliveryService ----------

    pub fn delivery_list_staging(&self) -> Result<Vec<FileDeliveryEntry>, AppError> {
        self.delivery.list_staging()
    }

    pub fn delivery_add_staging(
        &self,
        paths: Vec<String>,
    ) -> Result<Vec<FileDeliveryEntry>, AppError> {
        self.delivery.add_staging(paths)
    }

    pub fn delivery_remove_staging(&self, id: String) -> Result<Vec<FileDeliveryEntry>, AppError> {
        self.delivery.remove_staging(&id)
    }

    pub fn delivery_clear_staging(&self) -> Result<(), AppError> {
        self.delivery.clear_staging()
    }

    pub fn delivery_update_staging(
        &self,
        id: String,
        current_location: Option<String>,
    ) -> Result<Vec<FileDeliveryEntry>, AppError> {
        self.delivery.update_staging(&id, current_location)
    }

    pub fn localsend_status(&self) -> LocalSendStatus {
        self.delivery.localsend_status()
    }

    pub fn localsend_set_enabled(&self, enabled: bool) -> Result<LocalSendStatus, AppError> {
        self.delivery.localsend_set_enabled(enabled)
    }

    pub fn localsend_set_alias(&self, alias: String) -> Result<LocalSendStatus, AppError> {
        self.delivery.localsend_set_alias(&alias)
    }

    pub fn localsend_set_receive_directory(
        &self,
        path: String,
    ) -> Result<LocalSendStatus, AppError> {
        self.delivery.localsend_set_receive_directory(&path)
    }

    pub fn localsend_start(&self) -> Result<LocalSendStatus, AppError> {
        self.delivery.localsend_start()
    }

    pub fn localsend_stop(&self) -> Result<LocalSendStatus, AppError> {
        self.delivery.localsend_stop()
    }

    pub fn localsend_connect(
        &self,
        address: String,
        port: u16,
    ) -> Result<LocalSendDevice, AppError> {
        self.delivery.localsend_connect(&address, port)
    }

    pub fn localsend_send(
        &self,
        device: LocalSendDevice,
        paths: Vec<String>,
        pin: Option<String>,
    ) -> Result<LocalSendSendResult, AppError> {
        self.delivery.localsend_send(&device, paths, pin)
    }

    pub fn localsend_pending_incoming(&self) -> Option<LocalSendIncomingRequest> {
        self.delivery.localsend_pending_incoming()
    }

    pub fn localsend_respond_incoming(
        &self,
        id: String,
        accepted: bool,
        directory: Option<String>,
    ) -> Result<(), AppError> {
        self.delivery
            .localsend_respond_incoming(&id, accepted, directory)
    }

    pub fn airdrop_supported(&self) -> bool {
        self.delivery.airdrop_supported()
    }

    pub fn airdrop_send(&self, paths: Vec<String>) -> Result<(), AppError> {
        self.delivery.airdrop_send(paths)
    }

    pub fn delivery_menu_bar_running(&self) -> bool {
        self.delivery.menu_bar_running()
    }

    pub fn delivery_menu_bar_start(&self) -> Result<(), AppError> {
        let open_command = std::env::current_exe()
            .ok()
            .and_then(|exe| {
                exe.ancestors()
                    .find(|p| p.extension().is_some_and(|ext| ext == "app"))
                    .map(|bundle| format!("/usr/bin/open '{}'", bundle.display()))
            })
            .unwrap_or_else(|| "/usr/bin/open -a Finder-Rust".to_string());
        self.delivery.menu_bar_start(open_command)
    }

    pub fn delivery_menu_bar_stop(&self) -> Result<(), AppError> {
        self.delivery.menu_bar_stop()
    }

    // ---------- MediaToolsService ----------

    pub fn disk_list(&self) -> Result<Vec<DiskInfo>, AppError> {
        self.disks.list_disks()
    }

    pub fn disk_eject(&self, path: String) -> Result<(), AppError> {
        self.disks.eject(&path)
    }

    pub fn photo_metadata(&self, path: String) -> Result<PhotoMetadata, AppError> {
        self.sandbox.ensure_access(&path)?;
        self.photos.metadata(&path)
    }

    /// 用 macOS Vision 分析图片：场景分类、AI 标签、OCR 与人脸观测。
    /// 结果写入持久化存储并刷新该文件的搜索索引。
    pub fn photo_analyze(&self, path: String) -> Result<PhotoAnalysis, AppError> {
        if !photo_analysis::ai_analysis_enabled(self.settings.as_ref())? {
            return Err(AppError::new(
                ErrorCode::Unsupported,
                "AI 分析已在设置中关闭",
            ));
        }
        self.sandbox.ensure_access(&path)?;
        photo_analysis::analyze_photo(
            self.settings.as_ref(),
            self.photo_ai.as_ref(),
            self.photo_analysis_store.as_ref(),
            self.search.as_ref(),
            &path,
        )
    }

    pub fn photo_analysis_stats(&self) -> Result<PhotoAnalysisStats, AppError> {
        self.photo_analysis_store.stats()
    }

    pub fn photo_folder_cover(&self, directory: String) -> Result<Option<PhotoCover>, AppError> {
        let directory = self.sandbox.resolve_path(&directory);
        self.sandbox.ensure_access(&directory)?;
        self.photos.folder_cover(&directory)
    }

    pub fn list_plugins(&self) -> Result<Vec<InstalledPlugin>, AppError> {
        self.plugins.list_plugins()
    }

    pub fn refresh_plugins(&self) -> Result<Vec<InstalledPlugin>, AppError> {
        self.plugins.refresh_plugins()
    }

    pub fn plugin_set_enabled(&self, plugin_id: String, enabled: bool) -> Result<(), AppError> {
        self.plugins.set_enabled(&plugin_id, enabled)
    }

    /// 执行插件命令。
    pub fn execute_plugin_command(
        &self,
        request: PluginExecuteRequest,
    ) -> Result<PluginExecutionResult, AppError> {
        for file in &request.files {
            self.sandbox.ensure_access(&file.path)?;
        }
        if let Some(dir) = &request.output_dir {
            if !dir.trim().is_empty() {
                self.sandbox.ensure_access(dir)?;
            }
        }
        self.plugins.execute(request)
    }

    // ---------- DesktopService ----------

    pub fn quicklook_open(&self, path: String) -> Result<(), AppError> {
        self.platform.quicklook(&path)
    }

    pub fn run_home_script(
        &self,
        path: String,
        name: String,
        command: String,
        shell: String,
        working_directory: String,
    ) -> Result<(), AppError> {
        home_script::run(&path, &name, &command, &shell, &working_directory)
    }

    pub fn default_folder_handler_status(&self) -> settings_system::DefaultFolderHandlerStatus {
        settings_system::folder_handler_status()
    }

    pub fn set_default_folder_handler(&self, restore: bool) -> Result<String, AppError> {
        settings_system::set_folder_handler(restore)
    }

    pub fn migration_status(&self) -> Result<MigrationStatus, AppError> {
        self.migration.status()
    }

    pub fn migrate_data(&self) -> Result<MigrationStatus, AppError> {
        self.migration.migrate()
    }

    pub fn rollback_migration(&self) -> Result<MigrationStatus, AppError> {
        self.migration.rollback()
    }
}

impl Default for FinderServices {
    fn default() -> Self {
        Self::new()
    }
}

fn open_or_memory<T>(
    storage: &'static str,
    path: &std::path::Path,
    open: impl FnOnce(&std::path::Path) -> Result<T, AppError>,
    memory: impl FnOnce() -> Result<T, AppError>,
    degraded: &mut Vec<StorageDegradation>,
) -> T {
    match open(path) {
        Ok(store) => store,
        Err(err) => {
            let reason = err.to_string();
            eprintln!(
                "{storage} database unavailable at {}: {reason}; falling back to in-memory storage",
                path.display()
            );
            degraded.push(StorageDegradation {
                storage,
                path: path.to_string_lossy().into_owned(),
                reason,
            });
            memory().expect("in-memory storage")
        }
    }
}

fn sync_tags_report(tags: &dyn contracts::TagStore, report: &OpReport, copy: bool) {
    for pair in &report.pairs {
        let _ = tags.transfer_path(&pair.source, &pair.target, copy);
    }
}

fn should_prefer_rename(task: Option<&TaskSnapshot>, rename_at: Option<i64>) -> bool {
    match (task, rename_at) {
        (None, Some(_)) => true,
        (Some(item), Some(at)) => at > item.created_at_ms,
        _ => false,
    }
}

pub fn installed_apps_json(include_icons: bool) -> String {
    settings::apps::installed_apps_json(include_icons)
}

pub fn applications_for_extension_json(extension: &str) -> String {
    settings::launch_services::applications_for_extension(extension)
}

pub fn applications_for_extensions_json(extensions: &[String]) -> String {
    settings::launch_services::applications_for_extensions(extensions)
}

pub fn application_path_for_bundle_id(bundle_id: &str) -> Option<String> {
    settings::launch_services::application_path_for_bundle_id(bundle_id)
}

pub fn icon_for_path_base64(path: &str) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    settings::launch_services::icon_for_path(path)
}

pub fn icons_for_paths_base64(paths: &[String]) -> Vec<Option<String>> {
    let is_valid_path = |path: &str| path.starts_with('/');
    let valid: Vec<String> = paths
        .iter()
        .filter(|path| is_valid_path(path))
        .cloned()
        .collect();
    let mut icons = settings::launch_services::icons_for_paths(&valid).into_iter();
    paths
        .iter()
        .map(|path| {
            if is_valid_path(path) {
                icons.next().flatten()
            } else {
                None
            }
        })
        .collect()
}

pub fn default_tags_db_path() -> std::path::PathBuf {
    default_search_db_path().with_file_name("tags.db")
}

pub fn default_search_db_path() -> std::path::PathBuf {
    let base = std::env::var_os("FINDER_RUST_DB_PATH")
        .map(std::path::PathBuf::from)
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME")
                .map_or_else(|| std::path::PathBuf::from("."), std::path::PathBuf::from);
            home.join("Library/Application Support/Finder-Rust")
        });
    base.join("search.db")
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::{OpPair, OpReport, TagStore, TaskStatus};
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn degraded_storages_report_fallback_reasons() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let root =
            std::env::temp_dir().join(format!("finder-services-degraded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("index.db")).unwrap();
        std::fs::create_dir_all(root.join("search.db")).unwrap();
        std::fs::create_dir_all(root.join("tags.db")).unwrap();
        let previous = std::env::var_os("FINDER_RUST_DB_PATH");
        std::env::set_var("FINDER_RUST_DB_PATH", root.join("index.db"));

        let services = FinderServices::new();
        let degraded = services.degraded_storages();
        let names: Vec<&str> = degraded.iter().map(|item| item.storage).collect();
        assert_eq!(degraded.len(), 3, "degraded: {degraded:?}");
        for expected in ["settings", "tags", "search"] {
            assert!(names.contains(&expected), "missing {expected} in {names:?}");
        }
        for item in degraded {
            assert!(!item.path.is_empty());
            assert!(!item.reason.is_empty());
        }
        // 内存库仍可正常读写设置。
        services
            .set_setting("fallback_key".into(), "value".into())
            .unwrap();
        assert_eq!(
            services
                .get_setting("fallback_key".into())
                .unwrap()
                .as_deref(),
            Some("value")
        );

        drop(services);
        if let Some(path) = previous {
            std::env::set_var("FINDER_RUST_DB_PATH", path);
        } else {
            std::env::remove_var("FINDER_RUST_DB_PATH");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    fn snapshot(id: &str, created_at_ms: i64) -> TaskSnapshot {
        TaskSnapshot {
            id: id.to_string(),
            kind: TaskKind::Copy,
            status: TaskStatus::Completed,
            total: 1,
            completed: 1,
            skipped: 0,
            failed: 0,
            can_undo: true,
            dest_dir: None,
            failures: Vec::new(),
            completed_paths: Vec::new(),
            created_at_ms,
            files_done: 0,
            files_total: 0,
        }
    }

    #[test]
    fn undo_prefers_newer_operation() {
        let task = snapshot("t1", 100);
        assert!(should_prefer_rename(Some(&task), Some(101)));
        assert!(!should_prefer_rename(Some(&task), Some(100)));
        assert!(!should_prefer_rename(Some(&task), Some(99)));
        assert!(should_prefer_rename(None, Some(1)));
        assert!(!should_prefer_rename(None, None));
        assert!(!should_prefer_rename(Some(&task), None));
    }

    #[test]
    fn tag_transfer_moves_and_copies_along_pairs() {
        let tags = tags::SqliteTags::open_in_memory().unwrap();
        let tag = tags.create_tag("重要", None).unwrap();
        tags.set_tags("/tmp/source", std::slice::from_ref(&tag.id))
            .unwrap();
        let report = OpReport {
            completed: vec!["/tmp/copied".to_string()],
            skipped: Vec::new(),
            failures: Vec::new(),
            pairs: vec![OpPair {
                source: "/tmp/source".to_string(),
                target: "/tmp/copied".to_string(),
            }],
        };
        sync_tags_report(&tags, &report, true);
        assert_eq!(tags.tags_for("/tmp/source").unwrap().len(), 1);
        assert_eq!(tags.tags_for("/tmp/copied").unwrap().len(), 1);

        let moved = OpReport {
            completed: vec!["/tmp/moved".to_string()],
            skipped: Vec::new(),
            failures: Vec::new(),
            pairs: vec![OpPair {
                source: "/tmp/source".to_string(),
                target: "/tmp/moved".to_string(),
            }],
        };
        sync_tags_report(&tags, &moved, false);
        assert!(tags.tags_for("/tmp/source").unwrap().is_empty());
        assert_eq!(tags.tags_for("/tmp/moved").unwrap().len(), 1);
    }
}

use std::sync::{Arc, OnceLock};

use contracts::{
    BatchRenameService, Cancellation, ConvertService, DeliveryService, DirectoryListing,
    DiskService, FileOps, IconClassifier, MigrationService, MindmapParser, NetworkService,
    PhotoAnalysisService, PhotoAnalysisStore, PhotoService, PlatformBridge, PluginService,
    Previewer, SearchIndex, SettingsStore, ShortcutStore, SidebarProvider, TagStore, TaskQueue,
    ThemeStore,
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

/// 应用级状态。命令层只持有契约 trait 对象，不直接依赖具体实现。
pub struct AppState {
    pub listing: Arc<dyn DirectoryListing>,
    pub cancellation: Arc<dyn Cancellation>,
    pub sidebar: Arc<dyn SidebarProvider>,
    pub settings: Arc<dyn SettingsStore>,
    pub settings_store: Arc<SqliteSettings>,
    pub ops: Arc<dyn FileOps>,
    pub tasks: Arc<dyn TaskQueue>,
    pub preview: Arc<dyn Previewer>,
    pub mindmap: Arc<dyn MindmapParser>,
    pub search: Arc<dyn SearchIndex>,
    pub tags: Arc<dyn TagStore>,
    pub shortcuts: Arc<dyn ShortcutStore>,
    pub theme: Arc<dyn ThemeStore>,
    pub rename: Arc<dyn BatchRenameService>,
    pub network: Arc<dyn NetworkService>,
    pub delivery: Arc<dyn DeliveryService>,
    pub disks: Arc<dyn DiskService>,
    pub photos: Arc<dyn PhotoService>,
    pub photo_ai: Arc<dyn PhotoAnalysisService>,
    pub photo_analysis_store: Arc<dyn PhotoAnalysisStore>,
    pub convert: Arc<dyn ConvertService>,
    pub plugins: Arc<dyn PluginService>,
    pub sandbox: Arc<SecurityScopeManager>,
    pub platform: Arc<dyn PlatformBridge>,
    pub migration: Arc<dyn MigrationService>,
    /// 当前打开目录的监听器；在 Tauri setup 里拿到 AppHandle 后初始化。
    pub watcher: OnceLock<DirectoryWatcher>,
    pub thumbnails: Arc<ThumbnailService>,
}

impl AppState {
    pub fn new() -> Self {
        let classifier: Arc<dyn IconClassifier> = Arc::new(Classifier);
        let cancellation: Arc<dyn Cancellation> = Arc::new(CancelRegistry::default());
        // 打不开用户数据库时退回内存库，保证浏览功能仍可用。
        let settings_store = match SqliteSettings::open(&default_db_path()) {
            Ok(store) => Arc::new(store),
            Err(_) => Arc::new(SqliteSettings::open_in_memory().expect("in-memory settings")),
        };
        let settings: Arc<dyn SettingsStore> = settings_store.clone();
        let tags_impl: Arc<SqliteTags> = match SqliteTags::open(&default_tags_db_path()) {
            Ok(store) => Arc::new(store),
            Err(_) => Arc::new(SqliteTags::open_in_memory().expect("in-memory tags")),
        };
        let tags: Arc<dyn TagStore> = tags_impl.clone();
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
        let search: Arc<dyn SearchIndex> = match SqliteSearch::open(&default_search_db_path()) {
            Ok(index) => open_search(index),
            Err(_) => open_search(SqliteSearch::open_in_memory().expect("in-memory search")),
        };
        let shortcuts: Arc<dyn ShortcutStore> =
            Arc::new(ShortcutManager::new(Arc::clone(&settings)));
        let theme: Arc<dyn ThemeStore> = Arc::new(ThemeManager::new(Arc::clone(&settings)));
        let rename: Arc<dyn BatchRenameService> =
            Arc::new(RenameManager::new(Arc::clone(&settings)));
        let delivery: Arc<dyn DeliveryService> =
            Arc::new(DeliveryManager::new(Arc::clone(&settings)));
        let disks: Arc<dyn DiskService> = Arc::new(SystemManager::new());
        let photos: Arc<dyn PhotoService> = Arc::new(SystemManager::new());
        let convert: Arc<dyn ConvertService> = Arc::new(conversion::FileConversionService::new());
        let plugins: Arc<dyn PluginService> =
            Arc::new(conversion::PluginManager::new(Some(Arc::clone(&settings))));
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
        let platform: Arc<dyn PlatformBridge> = Arc::new(SystemManager::new());
        let migration: Arc<dyn MigrationService> =
            Arc::new(MigrationManager::new(Arc::clone(&settings)));
        let network: Arc<dyn NetworkService> = Arc::new(NetworkManager::new(Arc::clone(&settings)));
        let ops: Arc<dyn FileOps> = Arc::new(FsOps::new());
        let tasks: Arc<dyn TaskQueue> =
            Arc::new(TaskRunner::with_tags(Arc::clone(&ops), Arc::clone(&tags)));
        Self {
            listing: Arc::new(FsCore::new(classifier, cancellation.clone())),
            cancellation,
            sidebar: Arc::new(SystemSidebar),
            settings,
            settings_store,
            ops,
            tasks,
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
            convert,
            plugins,
            sandbox,
            platform,
            migration,
            watcher: OnceLock::new(),
            thumbnails: Arc::new(ThumbnailService::new()),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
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

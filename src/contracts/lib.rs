//! 纯数据契约：零 UI、零平台依赖。
//!
//! 其他 crate 之间只通过这里交互；界面层也只返回这里定义的类型。

mod bridge;
mod delivery;
mod dir;
mod disk;
mod entry;
mod error;
mod icon;
mod migrate;
mod mindmap;
mod network;
mod ops;
mod photo;
mod plugin;
mod preview;
mod rename;
mod sandbox;
mod search;
mod settings;
mod shortcuts;
mod sidebar;
mod tags;
mod theme;

pub use bridge::{BridgeStatus, PlatformBridge};
pub use delivery::{
    DeliveryService, FileDeliveryEntry, LocalSendDevice, LocalSendIncomingFile,
    LocalSendIncomingRequest, LocalSendSendResult, LocalSendStatus,
};
pub use dir::{
    Cancellation, DirectoryListing, ListDirBatch, ListDirRequest, ListDirResponse,
    DEFAULT_PAGE_SIZE, DEFAULT_STREAM_BATCH_SIZE,
};
pub use disk::{DiskInfo, DiskService};
pub use entry::{EntryKind, FileEntry};
pub use error::{AppError, ErrorCode};
pub use icon::{
    is_image_extension, is_raster_image_extension, is_svg_image_extension, FolderStyle,
    IconClassifier, IconDescriptor, ThumbnailFit, RASTER_IMAGE_EXTENSIONS, SVG_IMAGE_EXTENSIONS,
};
pub use migrate::{MigrationService, MigrationStatus};
pub use mindmap::{MindNode, Mindmap, MindmapParser};
pub use network::{
    MountInfo, NetworkLocation, NetworkMountAddress, NetworkServer, NetworkService,
    RemoteServiceType, SftpConnectionRequest, SftpEntry,
};
pub use ops::{
    ConflictAction, FileOps, NoopControl, OpFailure, OpPair, OpReport, OperationControl,
};
pub use photo::{
    FaceObservation, PhotoAnalysis, PhotoAnalysisService, PhotoAnalysisStats, PhotoAnalysisStore,
    PhotoClassification, PhotoCover, PhotoMetadata, PhotoService,
};
pub use plugin::{
    InstalledPlugin, PluginCommand, PluginExecuteRequest, PluginExecutionResult, PluginFile,
    PluginManifest, PluginMatch, PluginOutput, PluginService,
};
pub use preview::{DiffLine, DiffLineKind, PreviewContent, PreviewKind, Previewer};
pub use rename::{
    BatchRenameOptions, BatchRenamePlan, BatchRenamePreset, BatchRenamePreviewItem,
    BatchRenameRequest, BatchRenameRule, BatchRenameRuleType, BatchRenameService,
    CaseConversionMode, RenameAppliesTo, RenameDateSource, RenamePosition, RenameSort,
    RenameTarget,
};
pub use sandbox::SandboxStatus;
pub use search::{
    SearchHit, SearchIndex, SearchOptions, SearchRequest, SearchStatus, SearchStreamEvent,
};
pub use shortcuts::{DiagnosticsInfo, Shortcut, ShortcutStore};
pub use tags::{FavoriteFolder, Tag, TagStore};
pub use theme::{ColorScheme, ThemeSettings, ThemeStore};
mod task;
pub use settings::SettingsStore;
pub use sidebar::{
    SidebarItem, SidebarItemKind, SidebarProvider, SidebarSection, SidebarSectionKind,
    SidebarSnapshot,
};
pub use task::{TaskConflictOverride, TaskKind, TaskQueue, TaskSnapshot, TaskStatus};

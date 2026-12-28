//! 后台事件、唤醒器与共享状态。

use super::*;
use crate::images::ImageLoader;
use crate::logic::drop::DropAction;
use app_services::FinderServices;
use contracts::{
    AppError, BridgeStatus, DiskInfo, FileDeliveryEntry, FileEntry, InstalledPlugin,
    LocalSendDevice, LocalSendIncomingRequest, LocalSendSendResult, LocalSendStatus,
    MigrationStatus, MountInfo, NetworkLocation, NetworkMountAddress, NetworkServer, OpReport,
    PhotoAnalysis, PhotoAnalysisStats, PhotoCover, PhotoMetadata, PluginExecutionResult, SearchHit,
    SftpEntry, Tag, TaskSnapshot,
};
use cpui::{Bitmap, Waker, Window};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub enum AppEvent {
    /// 流式目录加载的一批条目。
    DirBatch {
        pool: usize,
        seq: u64,
        path: String,
        entries: Vec<FileEntry>,
        total: u32,
        is_final: bool,
    },
    DirFailed {
        pool: usize,
        seq: u64,
        path: String,
        code: contracts::ErrorCode,
        message: String,
    },
    /// 分栏视图里子目录列的加载结果。
    ColumnLoaded {
        pool: usize,
        seq: u64,
        path: String,
        result: Result<Vec<FileEntry>, String>,
    },
    /// 树视图里展开子目录的加载结果。
    TreeLoaded {
        pool: usize,
        seq: u64,
        path: String,
        result: Result<Vec<FileEntry>, String>,
    },
    DirectoryChanged(Vec<String>),
    ImageLoaded {
        key: String,
        bitmap: Option<Bitmap>,
    },
    /// 一次性文件操作在后台线程完成。
    OpFinished {
        op_id: u64,
        kind: OpKind,
        result: Result<OpReport, AppError>,
    },
    /// 粘贴前检查目标目录同名项的结果。
    ConflictChecked {
        op_id: u64,
        sources: Vec<String>,
        dest_dir: String,
        conflicts: Vec<String>,
        /// 发起粘贴时的剪贴板模式，结果到达时可能已被用户改掉。
        mode: ClipMode,
    },
    /// 任务启动包装线程返回。
    TaskStarted {
        op_id: u64,
        task_id: String,
        result: Result<(), AppError>,
    },
    /// 任务轮询线程取得的最新快照。
    TasksPolled {
        op_id: u64,
        snapshots: Vec<TaskSnapshot>,
    },
    /// 暂停、继续、取消、重试、撤销单个任务的结果。
    TaskActionDone {
        op_id: u64,
        task_id: String,
        kind: TaskActionKind,
        result: Result<(), AppError>,
    },
    /// 批量重命名预览结果；按 `OpSlot::BatchPreview` 丢弃过期结果。
    BatchPreviewReady {
        op_id: u64,
        result: Result<contracts::BatchRenamePlan, AppError>,
    },
    /// 打开批量重命名页时读到的预设列表。
    PresetsLoaded {
        op_id: u64,
        presets: Vec<contracts::BatchRenamePreset>,
    },
    /// 标签、路径标签与评分缓存。
    TagsLoaded {
        op_id: u64,
        tags: Vec<contracts::Tag>,
        path_tags: HashMap<String, Vec<contracts::Tag>>,
        ratings: HashMap<String, u8>,
        /// 任一次读取失败时的错误信息，其余读取成功的部分照常带回。
        error: Option<String>,
    },
    /// 外部拖入的文件已完成路径规范化与沙盒可读检查。
    ExternalDropChecked {
        op_id: u64,
        paths: Vec<String>,
        dest_dir: String,
        needs_access: Vec<String>,
        /// 拖入时按住的修饰键覆盖的默认动作，`None` 表示按默认复制。
        force: Option<DropAction>,
    },
    /// 预览面板的后台预览结果；按 `UiSlot::Preview` 与路径丢弃过期结果。
    PreviewReady {
        op_id: u64,
        path: String,
        result: Result<contracts::PreviewContent, AppError>,
    },
    /// 信息面板按需计算的 SHA-256；按 `UiSlot::Hash` 与路径丢弃过期结果。
    HashComputed {
        op_id: u64,
        path: String,
        result: Result<String, AppError>,
    },
    /// 信息面板里目录的大小与类型统计；按 `UiSlot::FolderStats` 与路径丢弃过期结果。
    FolderStatsLoaded {
        op_id: u64,
        path: String,
        result: Result<app_services::FolderStats, AppError>,
    },
    /// 图片条目的 EXIF 元数据；按 `UiSlot::InfoMeta` 与路径丢弃过期结果。
    PhotoMetaLoaded {
        op_id: u64,
        path: String,
        result: Result<contracts::PhotoMetadata, AppError>,
    },
    /// 当前路径所在卷的信息；按 `UiSlot::Volume` 与路径丢弃过期结果。
    VolumeLoaded {
        op_id: u64,
        path: String,
        volume: Option<contracts::DiskInfo>,
    },
    /// 默认应用与候选应用列表；按 `UiSlot::DefaultApp` 与路径丢弃过期结果。
    AppsLoaded {
        op_id: u64,
        path: String,
        default_app: Option<crate::info::DefaultApplication>,
        candidates: Vec<crate::info::AppCandidate>,
        error: Option<String>,
    },
    /// 「其他应用…」系统选择器的结果；按 `UiSlot::DefaultApp` 与路径丢弃过期结果。
    OtherAppChosen {
        op_id: u64,
        path: String,
        result: Result<Option<crate::info::AppChoice>, AppError>,
    },
    /// 信息面板评分写入结果。
    RatingSaved {
        op_id: u64,
        path: String,
        stars: u8,
        result: Result<(), AppError>,
    },
    /// 弹出卷结果；成功时刷新窗格。
    VolumeEjected {
        op_id: u64,
        path: String,
        result: Result<(), AppError>,
    },
    /// 信息面板标签写入结果；成功后重新读取该目标的标签与评分。
    InfoTagsWritten {
        path: String,
        result: Result<(), AppError>,
    },
    /// 信息面板「打开」结果；失败时写入 `open_error`。
    InfoOpenDone {
        path: String,
        result: Result<(), AppError>,
    },
    /// 信息面板目标条目的标签、全部标签与评分。
    InfoTagsLoaded {
        op_id: u64,
        path: String,
        tags: Vec<Tag>,
        all_tags: Vec<Tag>,
        rating: u8,
        /// 任一次读取失败时的错误信息，其余读取成功的部分照常带回。
        error: Option<String>,
    },
    /// 流式搜索的一次结果快照；按 `UiSlot::Search` 与 `request_id` 丢弃过期结果。
    SearchUpdated {
        op_id: u64,
        request_id: String,
        event: contracts::SearchStreamEvent,
    },
    /// 流式搜索线程结束（含取消）；按同样条件只清 `loading` 或写错误。
    SearchFinished {
        op_id: u64,
        request_id: String,
        result: Result<(), AppError>,
    },
    /// 搜索浮层打开时读到的五个过滤选项。
    SearchConfigLoaded {
        options: crate::logic::search_model::SearchOptions,
    },
    /// 设置页一页的数据读取完成；按 `op_id` 与 `page` 丢弃过期结果。
    SettingsLoaded {
        op_id: u64,
        page: SettingsPage,
        data: SettingsPageData,
    },
    /// 单个普通设置键写入失败（成功不发送事件）。
    SettingSaved {
        key: String,
        value: String,
        result: Result<(), AppError>,
    },
    /// 语言或默认管理器等需要确认的写入完成后返回的状态。
    AppSettingsSaveDone {
        key: String,
        previous: Option<String>,
        result: Result<(), AppError>,
        /// 写回成功后更新到应用层的语言（已解析的内置语言 id）。
        language: Option<String>,
        /// 写回成功后更新到应用层的默认管理器状态。
        manager: Option<ManagerOutcome>,
        /// 主题保存成功后要切换到的外观（`system`/`light`/`dark`）。
        appearance: Option<String>,
    },
    /// 快捷键列表或保存/恢复操作返回的完整列表。
    ShortcutsLoaded {
        op_id: u64,
        action: ShortcutOp,
        id: Option<String>,
        result: Result<Vec<contracts::Shortcut>, AppError>,
    },
    /// 迁移或回滚完成。
    MigrationActionDone {
        result: Result<contracts::MigrationStatus, AppError>,
    },
    /// 打开方式页候选应用、已装应用与上下文菜单项读取完成。
    OpenWithLoaded {
        op_id: u64,
        data: OpenWithData,
    },
    /// 右键菜单「打开方式」：某路径的候选应用查询完成。
    ContextOpenWithLoaded {
        op_id: u64,
        path: String,
        default_app: Option<crate::info::DefaultApplication>,
        candidates: Vec<crate::info::AppCandidate>,
    },
    /// 「移动到…→ 选取…」选完目标目录的结果。
    MoveFolderChosen {
        paths: Vec<String>,
        dest_dir: Option<String>,
    },
    /// 会话快照防抖写回完成（失败只记提示，不改浏览状态）。
    SessionSaved {
        result: Result<(), AppError>,
    },
    /// 导航到某目录后读到的目录偏好（`None` 表示没有保存过）。
    DirectoryPrefsLoaded {
        pool: usize,
        path: String,
        raw: Option<String>,
    },
    /// 目录偏好保存完成（成功用于重置后重载，失败记提示）。
    DirectoryPrefsSaved {
        pool: usize,
        path: String,
        reset: bool,
        result: Result<(), AppError>,
    },
    /// 主页打开时并行读到的数据（磁盘、收藏、标签与标签路径、脚本命令、区块开关）。
    HomeDataLoaded {
        op_id: u64,
        result: Result<HomeData, AppError>,
    },
    /// 主页搜索防抖后的结果；过期结果按 `OpSlot::HomeSearch` 丢弃。
    HomeSearchDone {
        op_id: u64,
        query: String,
        result: Result<Vec<SearchHit>, AppError>,
    },
    /// 主页存储区弹出磁盘的结果。
    DiskEjected {
        op_id: u64,
        path: String,
        result: Result<(), AppError>,
    },
    /// 脚本命令在终端启动的结果。
    ScriptStarted {
        op_id: u64,
        name: String,
        result: Result<(), AppError>,
    },
    /// 系统菜单入口（打开链接、访达显示、终端、快速查看）的后台结果。
    SystemOpenDone {
        op_id: u64,
        kind: SystemOpenKind,
        result: Result<(), AppError>,
    },
    /// 投送暂存区列表（首次加载与增删清空后的刷新）。
    StagingLoaded {
        op_id: u64,
        result: Result<Vec<FileDeliveryEntry>, AppError>,
    },
    /// 投送页 LocalSend 状态、隔空投送支持与菜单栏状态。
    LocalSendLoaded {
        op_id: u64,
        status: LocalSendStatus,
        airdrop_ok: bool,
        menu_bar: bool,
    },
    /// LocalSend 设置与启停操作结果。
    LocalSendActionDone {
        op_id: u64,
        kind: LocalSendActionKind,
        result: Result<LocalSendStatus, AppError>,
    },
    /// 连接 LocalSend 设备的结果。
    LocalSendConnected {
        op_id: u64,
        result: Result<LocalSendDevice, AppError>,
    },
    /// 发送文件到 LocalSend 设备的结果。
    LocalSendSent {
        op_id: u64,
        result: Result<LocalSendSendResult, AppError>,
    },
    /// 接收请求轮询结果；`request` 为 None 表示没有待确认的请求。
    LocalSendIncoming {
        op_id: u64,
        request: Option<LocalSendIncomingRequest>,
    },
    /// 确认或拒绝接收请求的结果。
    IncomingResponded {
        op_id: u64,
        accepted: bool,
        result: Result<(), AppError>,
    },
    /// 隔空投送结果。
    AirdropDone {
        op_id: u64,
        result: Result<(), AppError>,
    },
    /// 菜单栏速递入口启停结果。
    MenuBarToggled {
        op_id: u64,
        running: bool,
        result: Result<(), AppError>,
    },
    /// 局域网发现结果。
    NetworkDiscovered {
        op_id: u64,
        servers: Vec<NetworkServer>,
    },
    /// 挂载地址防抖解析结果；`input` 为发起解析时的输入文本。
    MountParsed {
        op_id: u64,
        input: String,
        result: Result<NetworkMountAddress, AppError>,
    },
    /// 挂载结果。
    MountDone {
        op_id: u64,
        result: Result<MountInfo, AppError>,
    },
    /// 卸载结果。
    UnmountDone {
        op_id: u64,
        mount_point: String,
        result: Result<(), AppError>,
    },
    /// 当前挂载列表刷新。
    MountsLoaded {
        op_id: u64,
        mounts: Vec<MountInfo>,
    },
    /// 网络挂载点的系统原生图标（PNG base64），首次遇到某个挂载点时读取一次。
    MountIconsLoaded {
        icons: Vec<(String, Option<String>)>,
    },
    /// 网络位置列表。
    LocationsLoaded {
        op_id: u64,
        result: Result<Vec<NetworkLocation>, AppError>,
    },
    /// 保存网络位置后的完整列表。
    LocationSaved {
        op_id: u64,
        result: Result<Vec<NetworkLocation>, AppError>,
    },
    /// 删除网络位置后的完整列表。
    LocationDeleted {
        op_id: u64,
        result: Result<Vec<NetworkLocation>, AppError>,
    },
    /// 获取 SFTP 主机指纹的结果。
    SftpFingerprintDone {
        op_id: u64,
        result: Result<String, AppError>,
    },
    /// SFTP 列目录结果。
    SftpListed {
        op_id: u64,
        path: String,
        result: Result<Vec<SftpEntry>, AppError>,
    },
    /// SFTP 读取远程文件内容的结果。
    SftpReadDone {
        op_id: u64,
        path: String,
        result: Result<Vec<u8>, AppError>,
    },
    /// SFTP 回写远程文件的结果。
    SftpWriteDone {
        op_id: u64,
        path: String,
        result: Result<(), AppError>,
    },
    /// 系统目录选择完成。
    FolderChosen {
        op_id: u64,
        purpose: ChooseFolderPurpose,
        result: Result<Option<String>, AppError>,
    },
    /// 启动时读取的桥接能力。
    BridgeStatusLoaded {
        op_id: u64,
        status: BridgeStatus,
    },
    /// 工具页磁盘列表读取完成。
    DiskListLoaded {
        op_id: u64,
        result: Result<Vec<DiskInfo>, AppError>,
    },
    /// 后台探测的容器运行时列表（Docker、OrbStack、Rancher Desktop）。
    ContainerMountsLoaded {
        mounts: Vec<crate::logic::sidebar::ContainerMount>,
    },
    /// 照片元数据读取完成。
    PhotoMetaDone {
        op_id: u64,
        path: String,
        result: Result<PhotoMetadata, AppError>,
    },
    /// 照片 AI 分析完成。
    PhotoAnalysisDone {
        op_id: u64,
        path: String,
        result: Result<PhotoAnalysis, AppError>,
    },
    /// 文件夹封面读取完成。
    PhotoCoverDone {
        op_id: u64,
        directory: String,
        result: Result<Option<PhotoCover>, AppError>,
    },
    /// 照片分析统计读取完成。
    PhotoStatsLoaded {
        op_id: u64,
        result: Result<PhotoAnalysisStats, AppError>,
    },
    /// 插件列表读取或刷新完成。
    PluginsLoaded {
        op_id: u64,
        result: Result<Vec<InstalledPlugin>, AppError>,
    },
    /// 插件启用状态切换完成。
    PluginToggled {
        op_id: u64,
        plugin_id: String,
        enabled: bool,
        result: Result<(), AppError>,
    },
    /// 插件命令执行完成。
    PluginExecuted {
        op_id: u64,
        result: Result<PluginExecutionResult, AppError>,
    },
    /// 迁移状态读取完成。
    MigrationLoaded {
        op_id: u64,
        result: Result<MigrationStatus, AppError>,
    },
    /// 关于页检查更新的结果。
    UpdateChecked {
        op_id: u64,
        result: Result<crate::logic::update::ReleaseInfo, AppError>,
    },
    /// 窗格选区（含文件夹）的总占用字节数，后台统计完成后回填到对应窗格。
    SelectionSizeLoaded {
        pane: usize,
        key: String,
        bytes: u64,
    },
    /// 关于页下载安装包的进度。
    UpdateProgress {
        op_id: u64,
        progress: crate::logic::update::DownloadProgress,
    },
    /// 关于页下载安装包的结果；`path` 为保存位置。
    UpdateDownloaded {
        op_id: u64,
        result: Result<String, AppError>,
    },
}

/// 事件通道信封：`target` 指明这个事件读写哪个窗口的私有上下文，`None` 表示应用级全局事件。
#[derive(Debug)]
pub struct RoutedEvent {
    pub target: Option<Window>,
    pub event: AppEvent,
}

/// 事件通道加当前窗口的 Waker；后台线程发送事件后唤醒界面重绘。
pub struct EventSink {
    tx: Sender<RoutedEvent>,
    waker: Mutex<Option<Waker>>,
}

impl EventSink {
    pub fn new(tx: Sender<RoutedEvent>) -> Self {
        Self {
            tx,
            waker: Mutex::new(None),
        }
    }

    /// 全局事件（不属于某个窗口）：多窗口共享的缓存类事件走这里。
    pub fn send(&self, event: AppEvent) {
        self.send_to(None, event);
    }

    /// 归属某个窗口的事件：消费时会在该窗口的上下文里处理。
    pub fn send_to(&self, target: Option<Window>, event: AppEvent) {
        if self.tx.send(RoutedEvent { target, event }).is_err() {
            return;
        }
        let waker = self.waker.lock().ok().and_then(|slot| slot.clone());
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = Some(waker);
        }
    }
}

/// 绑定单个窗口的事件出口：内部持有线程安全的 `EventSink`，可克隆进后台线程。
#[derive(Clone)]
pub struct WindowSink {
    sink: Arc<EventSink>,
    target: Window,
}

impl WindowSink {
    pub fn new(sink: Arc<EventSink>, target: Window) -> Self {
        Self { sink, target }
    }

    pub fn send(&self, event: AppEvent) {
        self.sink.send_to(Some(self.target), event);
    }
}

/// 多个模块共享的服务层与事件出口。
pub struct SharedState {
    pub services: Arc<FinderServices>,
    pub sink: Arc<EventSink>,
    pub image_loader: ImageLoader,
}

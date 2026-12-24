//! Finder 桌面应用：多窗格浏览、工具栏/地址栏、五种视图、流式加载与选择。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_services::FinderServices;
use contracts::{
    AppError, BatchRenameRequest, ColorScheme, ConflictAction, ErrorCode, FileEntry,
    ListDirRequest, LocalSendStatus, MountInfo, NetworkLocation, OpFailure, OpReport,
    PluginExecuteRequest, PluginFile, RemoteServiceType, SearchRequest, SftpConnectionRequest, Tag,
    TaskConflictOverride, TaskKind, TaskSnapshot, TaskStatus, ThemeSettings,
};
use cpui::{
    Align, App, AppControl, Appearance, Key, KeyCode, Options, Response, Shortcut, Side, Ui, Window,
};

use crate::i18n::{self, next_language, tr, tr0};
use crate::icons::{glyph_for, glyph_for_color, show_icon_decorative};
use crate::images::{self, ImageCache, ImageKind, ImageLoader};
use crate::info;
use crate::logic::applications::APPLICATIONS_PATH;
use crate::logic::batch_rename as br;
use crate::logic::drop::{self, DropAction};
use crate::logic::home::{
    parse_home_prefs, serialize_home_prefs, toggle_home_module, with_collection_view_mode,
    HOME_SECTIONS_KEY,
};
use crate::logic::home_scripts::{
    commands_for_path, is_script_path, new_script_command, new_script_command_with_name,
    parse_script_commands, save_script_commands, serialize_script_commands, HomeScriptMenuIcon,
    ScriptCommandError, HOME_SCRIPT_COMMANDS_KEY, SCRIPT_SHELLS,
};
use crate::logic::mindmap_layout as mm_layout;
use crate::logic::omnibox::add_recent;
use crate::logic::panes::{
    pane_layout_def, pane_pool_index, plan_layout_change, PaneLayout, PaneSizes, PaneSlot,
};
use crate::logic::path::{
    breadcrumb_segments, can_go_back, can_go_forward, current_entry, display_path, expand_tilde,
    go_back, go_forward, is_tag_path, normalize_path, parent_path, push_history, real_path,
    tag_id_from_path, tag_path, EMPTY_HISTORY, HOME_PATH, TRASH_PATH,
};
use crate::logic::search_model::{is_blank_query, move_active, parent_directory};
use crate::logic::selection::{move_selection_index, page_step};
use crate::logic::session::{
    merge_directory_prefs, parse_directory_prefs, parse_session, serialize_session, DirectoryPrefs,
    SessionSnapshot, ViewMode, SESSION_KEY,
};
use crate::logic::sidebar::{
    insert_favorite_tokens, is_pin_token, load_prefs, merge_favorite_order, move_favorite_token,
    parse_favorite_order, parse_sidebar_groups, pin_path_from_token, pin_token,
    serialize_favorite_order, serialize_prefs, SidebarGroup, SidebarPrefs, FAVORITES_ORDER_KEY,
    SIDEBAR_GROUPS_KEY, SIDEBAR_PREFS_KEY, SIDEBAR_VISIBILITY_ITEMS,
};
use crate::logic::sort::{
    filter_entries, sort_entries, GroupField, SortField, SortPriority, SortSettings,
};
use crate::logic::status::{summarize_selection, SelectionEntry, SelectionSummary};
use crate::logic::thumbnail::ThumbnailSettings;
use crate::logic::trash;
use crate::logic::view_scale::{adjust_view_scale_index, view_scale_at};
use crate::shortcuts::{build_keymap, build_keymap_with, Command};
use crate::state::{
    apply_choice_to_rest, clamp_side_panel_width, conflict_overrides, default_manager_view,
    due_incoming_poll, mount_address_for_server, parse_localsend_port, sftp_parent_dir,
    sftp_request_from_form, split_send_paths, task_actions, task_kind_label, task_progress,
    task_status_label, ActiveDialog, AppEvent, ChooseFolderPurpose, ClipMode, ColumnState,
    ConflictChoice, ContextTarget, DeliveryAction, DeliveryState, DeliveryTab, DialogBuffers,
    DragPaths, EventSink, FileAction, FileClipboard, HomeAction, HomeData, HomeState, InfoState,
    LocalSendActionKind, ManagerOutcome, MigrationAction, MigrationState, NetworkAction,
    NetworkState, NetworkTab, OmniboxState, OpKind, OpSlot, PaneAction, PaneState, PanelMode,
    PreviewState, PreviewTarget, RoutedEvent, SearchAction, SearchState, SelectMode,
    SettingsAction, SettingsAlert, SettingsPage, SettingsPageData, SettingsState, SftpEdit,
    SharedState, ShortcutConflict, ShortcutOp, SidePanelState, SystemAction, SystemOpenKind,
    TaskActionKind, ToolsAction, ToolsState, ToolsTab, UiSlot, UpdatePhase, ViewEntry,
    WindowContext, WindowSink, WindowState, INCOMING_POLL_INTERVAL,
};
use crate::theme::{self, appearance_from, scheme_from};
use crate::views::{self, ViewCtx, ViewExtras};
use crate::workspace::delivery_ui;
use crate::workspace::home_ui::{self, HomeView};
use crate::workspace::is_allowed_url;
use crate::workspace::network_ui;
use crate::workspace::tools_ui;
use crate::workspace::WorkspacePage;

const LIST_LIMIT: u32 = 100_000;

/// 「打开方式」配置里的内置动作：在 Finder 中显示。
const BUILTIN_REVEAL_IN_FINDER: &str = "fkfinder.builtin.reveal-in-finder";
/// 「打开方式」配置里的内置动作：在终端中打开。
const BUILTIN_OPEN_IN_TERMINAL: &str = "fkfinder.builtin.open-in-terminal";

fn is_builtin_open_with(bundle_id: &str) -> bool {
    bundle_id == BUILTIN_REVEAL_IN_FINDER
        || bundle_id == BUILTIN_OPEN_IN_TERMINAL
        || info::is_system_open_with(bundle_id)
}

/// 「打开方式」菜单项的动作：按住 Option 且扩展名可设默认时，改成打开并设为默认。
fn open_with_action(
    paths: Vec<String>,
    bundle_id: String,
    extension: Option<&str>,
    always: bool,
) -> PaneAction {
    if info::is_finder_bundle(&bundle_id) {
        return PaneAction::RevealInFinder { paths };
    }
    if info::is_terminal_bundle(&bundle_id) {
        if let Some(path) = paths.first().cloned() {
            return PaneAction::OpenInTerminal { path };
        }
    }
    match extension.filter(|_| always) {
        Some(extension) => PaneAction::OpenWithAlways {
            paths,
            bundle_id,
            extension: extension.to_owned(),
        },
        None => PaneAction::OpenWith { paths, bundle_id },
    }
}

/// 侧栏常用位置行拖拽重排时携带的 token（内置项 id 或 `pin:<path>`），
/// 外加拖动幽灵要显示的图标与名称。
#[derive(Clone, Debug)]
pub struct FavoriteDrag {
    pub token: String,
    pub label: String,
    pub icon: String,
}

pub struct FinderApp {
    shared: Arc<SharedState>,
    events: Receiver<RoutedEvent>,
    home_dir: String,
    /// 当前绘制窗口的窗格状态（活动窗口在绘制期间留在同名字段，切换窗口时与 `windows` 互换）。
    window: WindowState,
    /// 非活动窗口的上下文表，按 `Window` 索引。
    windows: HashMap<Window, WindowContext>,
    /// 已知窗口的打开顺序。
    window_order: Vec<Window>,
    /// 新窗口编号，从 1 开始，不复用。
    next_window_id: u64,
    /// 最近绘制或聚焦的窗口。
    active_window: Window,
    /// `close_requested` 返回 false 的窗口，`update` 里隐藏后清掉。
    hide_on_close: HashSet<Window>,
    /// 同名字段当前属于哪个窗口；`None` 表示没有活动上下文。
    scratch_owner: Option<Window>,
    appearance: Appearance,
    /// 界面字体大小（像素）。
    ui_font_size: u32,
    /// 窗格文件名字号（像素）。
    pane_font_size: u32,
    /// 图标名称大小（像素），图标下方的文件大小文字也用这个字号。
    icon_label_size: u32,
    /// 是否在图标下方展示文件大小。
    show_icon_file_size: bool,
    /// 退出应用前是否弹出确认对话框。
    confirm_before_quit: bool,
    /// 退出确认对话框是否正在等待用户选择。
    quit_confirm_open: bool,
    quit_dialog_open: bool,
    font_family: String,
    language: String,
    images: ImageCache,
    thumbnail_settings: ThumbnailSettings,
    settings_version: u64,
    clipboard: FileClipboard,
    dialog: Option<ActiveDialog>,
    dialog_open: bool,
    dialog_op: Option<u64>,
    modal_open: bool,
    input_buffers: DialogBuffers,
    next_op_id: u64,
    pending_select: Option<String>,
    task_panel_open: bool,
    task_snapshots: Vec<TaskSnapshot>,
    next_poll_at: Option<Duration>,
    last_elapsed: Duration,
    /// 下一次重新扫描磁盘与容器运行时的到期时间（`last_elapsed` 口径）。
    next_disk_refresh_at: Duration,
    /// 正在运行的容器运行时，侧栏「挂载」分组的动态条目。
    container_mounts: Vec<crate::logic::sidebar::ContainerMount>,
    /// 是否探测宿主机上运行的容器运行时；测试构造关闭，避免依赖本机进程。
    container_mounts_enabled: bool,
    latest_op: std::collections::HashMap<OpSlot, u64>,
    pending_toasts: Vec<PendingToast>,
    /// 对话框占用时到达的粘贴冲突检查结果，等对话框关闭后依次处理。
    pending_conflicts: std::collections::VecDeque<ConflictCheck>,
    /// 下一帧要安排的一次性重绘截止时间（渲染闭包外无法直接调用 ui）。
    repaint_due: Option<Duration>,
    tags_cache: Vec<Tag>,
    path_tags: HashMap<String, Vec<Tag>>,
    ratings: HashMap<String, u8>,
    side_panel: SidePanelState,
    preview: PreviewState,
    info: InfoState,
    search: SearchState,
    settings: SettingsState,
    /// 当前生效的快捷键映射缓存（改键后重建）。
    keymap_cache: cpui::Keymap,
    /// 设置窗口下一帧要聚焦的录制控件命令 id。
    settings_focus_pending: Option<String>,
    /// 搜索输入防抖截止时间（`ui.elapsed()` 口径）；None 表示没有待发搜索。
    search_debounce_deadline: Option<Duration>,
    search_request_seq: u64,
    search_dialog_open: bool,
    settings_dialog_open: bool,
    /// 上一帧窗口是否有焦点；从「无」回到「有」时重读系统权限。
    window_was_focused: bool,
    /// 最近一次系统权限探测结果，顶栏入口按钮和设置页共用。
    permissions: Vec<crate::permissions::PermissionState>,
    permissions_checked: bool,
    /// 是否允许弹出首次启动的系统权限授权提示；只有正式入口打开。
    permissions_prompt_enabled: bool,
    permissions_prompt_open: bool,
    permissions_dialog_open: bool,
    permissions_prompt_done: bool,
    /// 快捷键映射缓存变化后，下一帧需要推给 `ui.set_keymap`。
    keymap_dirty: bool,
    /// 字号回滚后，下一帧需要按当前字号重推主题。
    themes_dirty: bool,
    /// 主题保存后下一帧要推给 `ui.set_appearance` 的外观。
    pending_appearance: Option<Appearance>,
    /// 当前是否处于全屏（CPUI 只提供设置、不提供读取，自己记一份用于切换）。
    fullscreen: bool,
    /// 通知（toast）的时长与类目开关，随 `settings_version` 刷新。
    toast_settings: crate::logic::notify::ToastSettings,
    /// 会话快照防抖写回到期时间（`last_elapsed` 口径）；None 表示没有待写。
    next_session_save_at: Option<Duration>,
    /// 最近一次触发防抖的原因是否已排定后台写回（避免重复起线程）。
    session_save_spawned: bool,
    /// 启动恢复的目录偏好是否已发起读取（首帧前不读，避免阻塞启动）。
    directory_prefs_loaded: bool,
    search_focus_pending: bool,
    /// 已发送取消的搜索请求编号（测试访问器用）。
    cancelled_search_ids: Vec<String>,
    ui_latest_op: HashMap<UiSlot, u64>,
    /// 下一帧要写入系统剪贴板的文本（渲染闭包借用期间不能调用 ui.copy_text）。
    pending_copy_text: Option<String>,
    /// 右键菜单「打开方式」候选：查询目标路径 → 候选应用列表（异步加载后填入）。
    context_open_with_path: Option<String>,
    context_open_with: Vec<crate::info::AppCandidate>,
    /// 右键菜单「打开方式」对应的系统默认应用，用于置顶显示并标注「（默认）」。
    context_open_with_default: Option<crate::info::DefaultApplication>,
    /// 右键菜单「打开方式」里用户配置的应用（置顶项会直接出现在首层菜单）。
    context_open_with_apps: Vec<crate::state::OpenWithApp>,
    /// 最近一次候选查询的 op 编号，用于丢弃过期结果。
    context_open_with_op: u64,
    /// 当前已固定的路径（决定菜单显示「固定」还是「取消固定」）。
    pinned_paths: Vec<String>,
    /// 「移动到…」菜单的固定目标（侧栏常用位置里的 pin 路径）。
    context_move_targets: Vec<String>,
    /// 右键菜单「发送」是否显示 AirDrop / LocalSend（打开菜单时探测一次）。
    airdrop_available: bool,
    localsend_available: bool,
    /// 主页（工作台）页面状态；应用级缓存，多个窗口共用。
    home: HomeState,
    /// 主页数据是否已加载过（首次进入主页时读一次）。
    home_loaded: bool,
    /// 主页区块开关是否被本地改过（晚到的加载结果不覆盖本地开关）。
    home_prefs_local: bool,
    /// 主页搜索框防抖截止时间（`last_elapsed` 口径）。
    next_home_search_at: Option<Duration>,
    /// 脚本命令对话框是否已调用 `ui.open_dialog`。
    script_dialog_open: bool,
    /// 投送页状态；应用级缓存，多个窗口共用。
    delivery: DeliveryState,
    /// 投送页数据是否已加载过。
    delivery_loaded: bool,
    /// 暂存区操作完成后的收尾（Toast 或打开投送页）。
    staging_after: Option<StagingAfter>,
    /// 下一次接收请求轮询的到期时间（`last_elapsed` 口径）；None 表示还没排定。
    next_incoming_poll_at: Option<Duration>,
    /// 接收请求对话框是否已调用 `ui.open_dialog`。
    incoming_dialog_open: bool,
    /// PIN 对话框是否已调用 `ui.open_dialog`。
    pin_dialog_open: bool,
    /// 网络页状态；应用级缓存，多个窗口共用。
    network: NetworkState,
    /// 网络页数据是否已加载过。
    network_loaded: bool,
    /// 侧栏挂载列表是否已加载过。
    mounts_loaded: bool,
    /// 网络挂载点的系统原生图标缓存（挂载点 → 解码后的位图；`None` 表示已尝试但读取失败）。
    mount_icons: std::collections::HashMap<String, Option<cpui::Bitmap>>,
    /// 状态栏容量显示用的磁盘列表是否已加载过（加载结果写入 `tools.disks`）。
    status_disks_loaded: bool,
    /// 挂载地址输入防抖截止时间（`last_elapsed` 口径）。
    next_mount_parse_at: Option<Duration>,
    /// 正在等待结果的系统目录选择用途。
    pending_choose: Option<ChooseFolderPurpose>,
    /// 首次连接 SFTP 的请求：列目录成功后才写入 `network.sftp_request`。
    pending_sftp_request: Option<SftpConnectionRequest>,
    /// 侧栏卸载确认框是否已调用 `ui.open_dialog`。
    unmount_dialog_open: bool,
    /// 接收请求轮询次数（测试访问器用，关闭页面后应不再增加）。
    incoming_polls: u64,
    /// 工具页状态；应用级缓存，多个窗口共用。
    tools: ToolsState,
    /// 工具页数据是否已加载过。
    tools_loaded: bool,
    /// 迁移区块状态（设置关于页调用）。
    migration: MigrationState,
    /// 启动时读一次的桥接能力；`None` 表示还没读回来。
    bridge_status: Option<contracts::BridgeStatus>,
    /// 是否已发起启动时的桥接能力读取。
    bridge_loaded: bool,
    /// 侧栏偏好（宽度、折叠、固定目录）与分组、可见性缓存，按 `settings_version` 刷新。
    sidebar_prefs: SidebarPrefs,
    sidebar_groups: Vec<SidebarGroup>,
    sidebar_hidden: HashMap<String, bool>,
    /// 侧栏「常用位置」顺序（已解析的 token）；随 `settings_version` 刷新，侧栏每帧直接读这里。
    sidebar_favorites_order: Vec<String>,
    /// 侧栏云盘目录缓存（路径、显示名）；启动与低频刷新时探测，避免每帧 `is_dir()`。
    sidebar_clouds: Vec<(String, String)>,
    /// 云盘根目录内指向真实目录的符号链接：`(解析后的目标, 侧栏云盘项路径)`。
    sidebar_cloud_aliases: Vec<(String, String)>,
    sidebar_cache_version: Option<u64>,
    /// 拖宽后待写回的宽度与防抖到期时间。
    sidebar_width_pending: Option<i32>,
    sidebar_width_due: Option<Duration>,
}

/// 暂存区操作成功后要做的收尾。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StagingAfter {
    ToastStaged,
    ToastCleared,
    OpenDelivery,
}

/// 搜索浮层对话框的 CPUI 键。
const SEARCH_DIALOG_KEY: &str = "finder-search";
/// 搜索输入防抖时长（对齐旧 `SearchOverlay.tsx` 的 120ms）。
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(120);
/// 会话快照写回防抖时长。
const SESSION_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// 主页搜索框防抖时长。
const HOME_SEARCH_DEBOUNCE: Duration = Duration::from_millis(150);
/// 脚本命令对话框的 CPUI 键。
const SCRIPT_DIALOG_KEY: &str = "finder-script-commands";
/// 挂载地址输入防抖时长。
const MOUNT_PARSE_DEBOUNCE: Duration = Duration::from_millis(200);
/// 局域网发现超时。
const DISCOVER_TIMEOUT_MS: u64 = 3000;
const LOCALSEND_PIN_DIALOG_KEY: &str = "localsend-pin";
const LOCALSEND_INCOMING_DIALOG_KEY: &str = "localsend-incoming";
const NETWORK_UNMOUNT_DIALOG_KEY: &str = "network-unmount-confirm";

/// 会话恢复路径校验：绝对路径且目录存在才用原值，否则回退 `home_dir`。
/// 哨兵路径（`/@home`、废纸篓）不是普通绝对目录，也回退 home。
pub(crate) fn resolve_session_path(path: &str, home_dir: &str) -> String {
    if path == HOME_PATH || path == TRASH_PATH {
        return home_dir.to_owned();
    }
    if path.starts_with('/') && path != "/" && Path::new(path).is_dir() {
        return path.to_owned();
    }
    home_dir.to_owned()
}

struct PendingToast {
    text: String,
    key: String,
    undo: bool,
    danger: bool,
    /// 危险操作（删除、移动、剪切式粘贴）：撤销按钮用红色。
    destructive: bool,
    /// 常驻提示：只有永久删除会用，需要用户确认关闭。
    persistent: bool,
    category: crate::logic::notify::ToastCategory,
}

/// 后台冲突检查完成、等待界面处理的数据。
struct ConflictCheck {
    op_id: u64,
    sources: Vec<String>,
    dest_dir: String,
    conflicts: Vec<String>,
    mode: ClipMode,
}

/// 把 CPUI 快捷键转成与设置页一致的符号展示，例如 ⌘C → ⌘ C。
pub(super) fn format_shortcut_symbols(shortcut: &cpui::Shortcut) -> String {
    let text = shortcut.to_string();
    let mut rest = text.as_str();
    let mut mods = [false; 4];
    while let Some(ch) = rest.chars().next() {
        let index = match ch {
            '⌘' => 0,
            '⌃' => 1,
            '⌥' => 2,
            '⇧' => 3,
            _ => break,
        };
        mods[index] = true;
        rest = &rest[ch.len_utf8()..];
    }
    let symbols = ['⌘', '⌃', '⌥', '⇧'];
    let mut parts: Vec<String> = symbols
        .iter()
        .zip(mods)
        .filter(|&(_, held)| held)
        .map(|(symbol, _)| symbol.to_string())
        .collect();
    if !rest.is_empty() {
        parts.push(rest.to_owned());
    }
    parts.join(" ")
}

/// 按钮 Tooltip：功能名称在前，快捷键符号在后，统一用括号包住。
pub(super) fn command_tooltip(keymap: &cpui::Keymap, label: &str, command: Command) -> String {
    match keymap.keys(command).next() {
        Some(shortcut) => format!("{label} ({})", format_shortcut_symbols(&shortcut)),
        None => label.to_owned(),
    }
}

/// 按绑定串生成统一格式的 Tooltip，例如 label + cmd+c → `拷贝 (⌘ C)`。
pub(super) fn binding_tooltip(label: &str, binding: &str) -> String {
    let text = crate::logic::shortcuts::format_binding_display(binding);
    if text.is_empty() {
        label.to_owned()
    } else {
        format!("{label} ({text})")
    }
}

/// 记录「是否已经自动接管过默认文件夹处理程序」的设置键。
pub(super) const DEFAULT_MANAGER_INITIALIZED_KEY: &str = "app.default_manager_initialized";

impl FinderApp {
    pub fn new() -> Self {
        let mut app = Self::with_language(None);
        app.container_mounts_enabled = true;
        app.permissions_prompt_enabled = true;
        // 首帧就拿到容器挂载，避免磁盘先返回时容器卷短暂出现在「磁盘」组。
        app.container_mounts = crate::logic::sidebar::detect_container_mounts();
        app.ensure_default_manager();
        app
    }

    /// 首次启动默认接管「在访达中打开」，只自动执行一次，用户之后可以手动关闭。
    fn ensure_default_manager(&self) {
        let services = Arc::clone(&self.shared.services);
        let _ = thread::Builder::new()
            .name("finder-default-manager".into())
            .spawn(move || {
                Self::try_take_over_default_manager(&services);
            });
    }

    /// 自动接管「在 Finder 中打开」：只有接管成功或已经是默认处理程序时才记下已初始化标记，
    /// 失败（例如还没拿到完全磁盘访问权限）时留待权限变化后再试。
    fn try_take_over_default_manager(services: &FinderServices) {
        if services
            .get_setting(DEFAULT_MANAGER_INITIALIZED_KEY.to_owned())
            .ok()
            .flatten()
            .is_some()
        {
            return;
        }
        let status = services.default_folder_handler_status();
        if status.is_default.is_none() {
            return;
        }
        if status.is_default == Some(false) && services.set_default_folder_handler(false).is_err() {
            return;
        }
        let _ = services.set_setting(
            DEFAULT_MANAGER_INITIALIZED_KEY.to_owned(),
            "true".to_owned(),
        );
    }

    /// 处理系统（如 macOS「在 Finder 中打开」/ LaunchServices）或命令行传入的外部路径。
    /// 目录直接导航进入；文件导航到其父目录并选中该文件。返回是否有有效路径被处理。
    pub fn open_external_paths(&mut self, paths: &[std::path::PathBuf]) -> bool {
        let mut handled = false;
        let pool = self.window.active_pool;
        for path in paths {
            let Some(text) = path.to_str() else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            if path.is_dir() {
                self.pending_select = None;
                self.navigate(pool, text.to_owned());
                handled = true;
            } else if let Some(parent) = path.parent().and_then(|p| p.to_str()) {
                let target_dir = if parent.is_empty() { "/" } else { parent };
                self.pending_select = Some(text.to_owned());
                self.navigate(pool, target_dir.to_owned());
                handled = true;
            }
        }
        handled
    }

    /// 测试用构造：可强制界面语言，避免依赖系统语言。
    pub fn with_language(language: Option<&str>) -> Self {
        let (tx, rx) = mpsc::channel();
        let sink = Arc::new(EventSink::new(tx));
        let callback_sink = Arc::clone(&sink);
        let services = Arc::new(FinderServices::with_directory_events(move |paths| {
            callback_sink.send(AppEvent::DirectoryChanged(paths));
        }));
        let image_loader = ImageLoader::new(Arc::clone(&services), Arc::clone(&sink));
        let shared = Arc::new(SharedState {
            services,
            sink,
            image_loader,
        });
        Self::from_parts(shared, rx, language)
    }

    fn from_parts(
        shared: Arc<SharedState>,
        events: Receiver<RoutedEvent>,
        language_override: Option<&str>,
    ) -> Self {
        let services = &shared.services;
        let pref = language_override
            .map(str::to_owned)
            .or_else(|| services.get_setting("app_language".into()).ok().flatten())
            .unwrap_or_else(|| "system".to_owned());
        let language = i18n::install_for(&pref);

        let appearance = appearance_from(
            services
                .get_theme()
                .map(|theme| theme.color_scheme)
                .unwrap_or(ColorScheme::System),
        );
        let font_sizes = theme::read_font_sizes(services.settings.as_ref());
        let show_icon_file_size = services
            .get_setting("show_icon_file_size".into())
            .ok()
            .flatten()
            .map(|value| value != "false")
            .unwrap_or(false);
        let confirm_before_quit = services
            .get_setting("confirm_before_quit".into())
            .ok()
            .flatten()
            .map(|value| value != "false")
            .unwrap_or(true);
        let thumbnail_settings = images::read_thumbnail_settings(services.settings.as_ref());
        let toast_settings = crate::logic::notify::read_settings(services.settings.as_ref());
        let settings_version = services.settings_version();
        let font_family = services
            .get_setting("font_family".into())
            .ok()
            .flatten()
            .unwrap_or_else(|| crate::logic::settings_model::DEFAULT_FONT_FAMILY.to_owned());
        let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/".to_owned());
        let window = WindowState::new(&home_dir);
        let mut app = Self {
            shared,
            events,
            home_dir,
            window,
            windows: HashMap::new(),
            window_order: vec![Window::MAIN],
            next_window_id: 1,
            active_window: Window::MAIN,
            hide_on_close: HashSet::new(),
            scratch_owner: Some(Window::MAIN),
            appearance,
            ui_font_size: font_sizes.ui,
            pane_font_size: font_sizes.pane,
            icon_label_size: font_sizes.icon_label,
            show_icon_file_size,
            confirm_before_quit,
            quit_confirm_open: false,
            quit_dialog_open: false,
            font_family,
            language,
            images: ImageCache::new(images::MAX_CACHE_BYTES),
            thumbnail_settings,
            settings_version,
            clipboard: FileClipboard::default(),
            dialog: None,
            dialog_open: false,
            dialog_op: None,
            modal_open: false,
            input_buffers: DialogBuffers::default(),
            next_op_id: 1,
            pending_select: None,
            task_panel_open: false,
            task_snapshots: Vec::new(),
            next_poll_at: None,
            last_elapsed: Duration::ZERO,
            next_disk_refresh_at: Duration::from_secs(2),
            container_mounts: Vec::new(),
            container_mounts_enabled: false,
            latest_op: std::collections::HashMap::new(),
            pending_toasts: Vec::new(),
            pending_conflicts: std::collections::VecDeque::new(),
            repaint_due: None,
            tags_cache: Vec::new(),
            path_tags: HashMap::new(),
            ratings: HashMap::new(),
            side_panel: SidePanelState::default(),
            preview: PreviewState::default(),
            info: InfoState::default(),
            search: SearchState::default(),
            settings: SettingsState::default(),
            keymap_cache: build_keymap(),
            settings_focus_pending: None,
            search_debounce_deadline: None,
            search_request_seq: 0,
            search_dialog_open: false,
            settings_dialog_open: false,
            window_was_focused: false,
            permissions: Vec::new(),
            permissions_checked: false,
            permissions_prompt_enabled: false,
            permissions_prompt_open: false,
            permissions_dialog_open: false,
            permissions_prompt_done: false,
            keymap_dirty: false,
            themes_dirty: false,
            pending_appearance: None,
            fullscreen: false,
            toast_settings,
            next_session_save_at: None,
            session_save_spawned: false,
            directory_prefs_loaded: false,
            search_focus_pending: false,
            cancelled_search_ids: Vec::new(),
            ui_latest_op: HashMap::new(),
            pending_copy_text: None,
            context_open_with_path: None,
            context_open_with: Vec::new(),
            context_open_with_default: None,
            context_open_with_apps: Vec::new(),
            context_open_with_op: 0,
            pinned_paths: Vec::new(),
            context_move_targets: Vec::new(),
            airdrop_available: false,
            localsend_available: false,
            home: HomeState::default(),
            home_loaded: false,
            home_prefs_local: false,
            next_home_search_at: None,
            script_dialog_open: false,
            delivery: DeliveryState::default(),
            delivery_loaded: false,
            staging_after: None,
            next_incoming_poll_at: None,
            incoming_dialog_open: false,
            pin_dialog_open: false,
            network: NetworkState::default(),
            network_loaded: false,
            mounts_loaded: false,
            mount_icons: std::collections::HashMap::new(),
            status_disks_loaded: false,
            next_mount_parse_at: None,
            pending_choose: None,
            pending_sftp_request: None,
            unmount_dialog_open: false,
            incoming_polls: 0,
            tools: ToolsState::default(),
            tools_loaded: false,
            migration: MigrationState::default(),
            bridge_status: None,
            bridge_loaded: false,
            sidebar_prefs: SidebarPrefs::default(),
            sidebar_groups: Vec::new(),
            sidebar_hidden: HashMap::new(),
            sidebar_favorites_order: Vec::new(),
            sidebar_clouds: Vec::new(),
            sidebar_cloud_aliases: Vec::new(),
            sidebar_cache_version: None,
            sidebar_width_pending: None,
            sidebar_width_due: None,
        };
        let home = app.home_dir.clone();
        // 首帧前同步读一次会话快照与「设置-显示」默认值；损坏或失效目录回退 home。
        let raw = app
            .shared
            .services
            .get_setting(SESSION_KEY.into())
            .ok()
            .flatten()
            .filter(|raw| !raw.trim().is_empty());
        let snapshot = raw.as_deref().map(|raw| parse_session(Some(raw), &home));
        let setting_layout = app
            .shared
            .services
            .get_setting("DefaultPaneLayout".into())
            .ok()
            .flatten()
            .as_deref()
            .and_then(PaneLayout::from_str)
            .unwrap_or(PaneLayout::Single);
        let raw_start = app
            .shared
            .services
            .get_setting("DefaultStartPath".into())
            .ok()
            .flatten();
        let start_path =
            crate::logic::tabs::resolve_default_start_path(raw_start.as_deref(), &home, |dir| {
                Ok::<bool, std::io::Error>(Path::new(dir).is_dir())
            });
        app.apply_session_snapshot(snapshot, setting_layout, start_path);
        let order = app.window.order.clone();
        let active = app.window.active_pool;
        let path = app.window.panes[active].path.clone();
        // 会话恢复的是普通目录时，首帧前同步读目录偏好并应用，避免先闪一下默认排序。
        if app.is_plain_dir(&path) {
            let raw = app
                .shared
                .services
                .get_directory_preferences(path)
                .ok()
                .flatten();
            app.apply_directory_prefs(active, raw.as_deref());
            app.directory_prefs_loaded = true;
        }
        // 其它窗格异步读目录偏好，所有窗格同时加载各自目录。
        for &pool in &order {
            if pool != active {
                app.load_directory_prefs(pool);
            }
        }
        for &pool in &order {
            let path = app.window.panes[pool].path.clone();
            app.start_load(pool, path, false);
        }
        // 云盘目录只探测这一次，之后随低频刷新更新，渲染不再每帧 `is_dir()`。
        app.probe_sidebar_clouds();
        // 启动时自动检查一次更新；结果异步到达，失败只写进关于页，不打扰主界面。
        app.maybe_auto_check_update();
        app
    }

    pub fn options(&self) -> Options {
        let (light, dark) = theme::themes(self.ui_font_size);
        Options::new("Finder")
            .size(1100, 700)
            .appearance(self.appearance)
            .themes(light, dark)
            .fonts(theme::font_set(&self.font_family, &self.language))
            .keymap(build_keymap())
            .integrated_title_bar(true)
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// 当前绘制窗口的事件出口：窗口私有后台任务把结果回传到发起它的窗口。
    /// 以 `scratch_owner` 为准（`pump()` 处理某窗口事件期间它就是该窗口），
    /// 没有活动上下文时退回 `active_window`，避免取错窗口。
    pub(super) fn window_sink(&self) -> WindowSink {
        WindowSink::new(
            Arc::clone(&self.shared.sink),
            self.scratch_owner.unwrap_or(self.active_window),
        )
    }

    // ---------- 测试与外部访问器 ----------

    pub fn current_path(&self) -> &str {
        &self.window.active().path
    }

    pub fn pane(&self, pool: usize) -> &PaneState {
        &self.window.panes[pool.min(3)]
    }

    pub fn pane_count(&self) -> usize {
        self.window.order.len()
    }

    pub fn pane_paths(&self) -> Vec<String> {
        self.window
            .order
            .iter()
            .filter_map(|pool| self.window.panes.get(*pool))
            .map(|pane| pane.path.clone())
            .collect()
    }

    pub fn layout(&self) -> PaneLayout {
        self.window.layout
    }

    /// 测试访问器：窗格网格的列宽与列内行高（像素）。
    pub fn pane_sizes(&self) -> &PaneSizes {
        &self.window.pane_sizes
    }

    pub fn active_pool(&self) -> usize {
        self.window.active_pool
    }

    pub fn view_mode(&self) -> ViewMode {
        self.window.active().view_mode
    }

    pub fn view_scale_index(&self) -> i32 {
        self.window.active().view_scale_index
    }

    pub fn entry_count(&self) -> usize {
        self.window.active().entries.len()
    }

    pub fn is_loading(&self) -> bool {
        self.window.active().loading
    }

    /// 测试访问器：当前窗格选区的总占用字节数（含文件夹，后台统计完成后可用）。
    pub fn selection_bytes(&self) -> Option<u64> {
        self.window.active().selection_bytes
    }

    /// 测试访问器：简介面板多选汇总的字节数。
    pub fn info_selection_bytes(&self) -> Option<u64> {
        self.info.selection_bytes
    }

    pub fn selected_paths(&self) -> Vec<String> {
        self.window
            .active()
            .selected_paths
            .iter()
            .cloned()
            .collect()
    }

    pub fn is_popup_open(&self) -> bool {
        self.window.popup_open
    }

    pub fn thumbnail_settings(&self) -> &ThumbnailSettings {
        &self.thumbnail_settings
    }

    /// 测试用访问器：当前文件剪贴板里的路径。
    pub fn copied_paths(&self) -> Vec<String> {
        self.clipboard.paths.clone()
    }

    pub fn clipboard_mode(&self) -> ClipMode {
        self.clipboard.mode
    }

    pub fn dialog_is_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// 测试用访问器：任务面板是否展开。
    pub fn task_panel_is_open(&self) -> bool {
        self.task_panel_open
    }

    /// 测试用访问器：最近一次轮询得到的任务快照。
    pub fn task_snapshots(&self) -> &[TaskSnapshot] {
        &self.task_snapshots
    }

    pub fn latest_task_status(&self) -> Option<TaskStatus> {
        self.task_snapshots.last().map(|task| task.status)
    }

    /// 测试用访问器：右侧面板是否展开。
    pub fn side_panel_visible(&self) -> bool {
        self.side_panel.visible
    }

    /// 测试用访问器：右侧面板当前模式。
    pub fn side_panel_mode(&self) -> Option<PanelMode> {
        self.side_panel.visible.then_some(self.side_panel.mode)
    }

    /// 测试用访问器：右侧面板宽度（逻辑像素）。
    pub fn side_panel_width(&self) -> f32 {
        self.side_panel.width
    }

    /// 测试用访问器：右侧面板是否已固定。
    pub fn side_panel_pinned(&self) -> bool {
        self.side_panel.pinned
    }

    /// 测试用访问器：信息面板当前目标路径。
    pub fn info_target(&self) -> Option<String> {
        self.info.target.clone()
    }

    /// 测试用访问器：当前信息目标的 SHA-256（若已计算）。
    pub fn info_hash_for_selected(&self) -> Option<String> {
        let target = self.info.target.as_deref()?;
        self.info.hash_cache.get(target).cloned()
    }

    /// 测试用访问器：信息面板当前目标的标签名列表。
    pub fn info_tags(&self) -> Vec<String> {
        self.info.tags.iter().map(|tag| tag.name.clone()).collect()
    }

    /// 测试用访问器：信息面板当前目标的评分（0–5）。
    pub fn info_rating(&self) -> u8 {
        self.info.rating
    }

    /// 测试用访问器：右键菜单缓存里指定路径的标签 id。
    pub fn cached_tag_ids(&self, path: &str) -> Vec<String> {
        self.path_tags
            .get(path)
            .map(|tags| tags.iter().map(|tag| tag.id.clone()).collect())
            .unwrap_or_default()
    }

    /// 测试用访问器：右键菜单缓存里指定路径的评分；未加载时为 `None`。
    pub fn cached_rating(&self, path: &str) -> Option<u8> {
        self.ratings.get(path).copied()
    }

    /// 测试用访问器：信息面板当前错误提示。
    pub fn info_open_error(&self) -> Option<String> {
        self.info.open_error.clone()
    }

    /// 测试用访问器：EXIF 读取失败原因（区别于「没有 EXIF」）。
    pub fn info_meta_error(&self) -> Option<String> {
        self.info.meta_error.clone()
    }

    /// 测试用访问器：是否已收到 EXIF 结果。
    pub fn info_meta_loaded(&self) -> bool {
        self.info.meta_loaded
    }

    /// 测试用访问器：当前识别到的可弹出卷名。
    pub fn info_volume_name(&self) -> Option<String> {
        self.info.volume.as_ref().map(|volume| volume.name.clone())
    }

    /// 测试用访问器：思维导图当前缩放（已钳制）。
    pub fn preview_zoom(&self) -> f32 {
        crate::logic::mindmap_layout::clamp_zoom(self.preview.zoom)
    }

    /// 测试用访问器：思维导图是否折叠了根节点。
    pub fn preview_mindmap_root_collapsed(&self) -> bool {
        self.preview.collapsed.contains("0")
    }

    /// 测试用访问器：注入一条信息面板错误，用来验证错误行渲染（真实服务在测试环境里很难失败）。
    pub fn debug_set_info_open_error(&mut self, message: Option<String>) {
        self.info.open_error = message;
    }

    /// 测试用访问器：注入 EXIF 读取失败态。
    pub fn debug_set_info_meta_error(&mut self, message: Option<String>) {
        self.info.meta = None;
        self.info.meta_loaded = true;
        self.info.meta_error = message;
    }

    /// 测试用访问器：模拟已识别到可弹出卷。
    pub fn debug_set_info_volume(&mut self, volume: Option<contracts::DiskInfo>) {
        self.info.volume = volume;
    }

    /// 测试用访问器：替换主页磁盘列表（侧栏「磁盘」「挂载」分组的数据源）。
    pub fn debug_set_home_disks(&mut self, disks: Vec<contracts::DiskInfo>) {
        self.home.disks = disks;
    }

    // ---------- 多窗口事件路由测试钩子（#[doc(hidden)]，仅测试使用） ----------

    /// 模拟「切到另一个窗口」：把当前窗口上下文存回，并装入（或新建）目标窗口上下文。
    /// 不改动 `active_window`，也不触发首帧加载，仅用于在测试里驱动第二个窗口。
    #[doc(hidden)]
    pub fn debug_focus_window(&mut self, window: Window) {
        if !self.window_order.contains(&window) {
            self.window_order.push(window);
        }
        if self.scratch_owner == Some(window) {
            return;
        }
        self.park_window_scratch();
        let ctx = self
            .windows
            .remove(&window)
            .unwrap_or_else(|| self.fresh_window_context());
        self.load_window_scratch(ctx);
        self.scratch_owner = Some(window);
    }

    /// 模拟关闭某个窗口：移出打开列表与上下文表；若正停在它上面则清掉活动上下文。
    #[doc(hidden)]
    pub fn debug_close_window(&mut self, window: Window) {
        self.window_order.retain(|open| *open != window);
        self.windows.remove(&window);
        if self.scratch_owner == Some(window) {
            self.load_window_scratch(WindowContext::new(&self.home_dir));
            self.scratch_owner = None;
        }
    }

    /// 以指定窗口发起一次目录加载（结果作为 `target=Some(window)` 事件回传）。
    #[doc(hidden)]
    pub fn debug_start_pane_load(&mut self, window: Window, pool: usize, path: String) {
        self.debug_focus_window(window);
        self.start_load(pool, path, false);
    }

    /// 向指定窗口的队列投递一条归属该窗口的事件。
    #[doc(hidden)]
    pub fn debug_send_window_event(&self, window: Window, event: AppEvent) {
        self.shared.sink.send_to(Some(window), event);
    }

    /// 直接跑一次 `pump()`，不经过绘制：用于在测试里固定活动窗口后验证路由。
    #[doc(hidden)]
    pub fn debug_pump(&mut self) {
        self.pump();
    }

    /// 强制把某个窗格标记为已注册目录监听，便于测试 DirectoryChanged 的匹配逻辑。
    #[doc(hidden)]
    pub fn debug_set_pane_watched(&mut self, pool: usize, path: String) {
        if let Some(pane) = self.window.panes.get_mut(pool) {
            pane.watched_path = Some(path);
        }
    }

    /// 指定窗口某个窗格是否仍在加载。
    #[doc(hidden)]
    pub fn debug_window_pane_loading(&self, window: Window, pool: usize) -> bool {
        if self.scratch_owner == Some(window) {
            return self.window.panes.get(pool).is_some_and(|pane| pane.loading);
        }
        self.windows
            .get(&window)
            .and_then(|ctx| ctx.state.panes.get(pool))
            .is_some_and(|pane| pane.loading)
    }

    /// 指定窗口某个窗格的条目数。
    #[doc(hidden)]
    pub fn debug_window_pane_entries(&self, window: Window, pool: usize) -> usize {
        if self.scratch_owner == Some(window) {
            return self
                .window
                .panes
                .get(pool)
                .map_or(0, |pane| pane.entries.len());
        }
        self.windows
            .get(&window)
            .and_then(|ctx| ctx.state.panes.get(pool))
            .map_or(0, |pane| pane.entries.len())
    }

    /// 指定窗口某个窗格当前目录路径。
    #[doc(hidden)]
    pub fn debug_window_pane_path(&self, window: Window, pool: usize) -> Option<String> {
        if self.scratch_owner == Some(window) {
            return self.window.panes.get(pool).map(|pane| pane.path.clone());
        }
        self.windows
            .get(&window)
            .and_then(|ctx| ctx.state.panes.get(pool))
            .map(|pane| pane.path.clone())
    }

    // ---------- 目录加载与事件 ----------

    // ---------- 启动恢复与目录偏好 ----------
}

impl Default for FinderApp {
    fn default() -> Self {
        Self::new()
    }
}

impl App for FinderApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.activate_window(ui.window());
        self.shared.sink.set_waker(ui.waker());
        self.last_elapsed = ui.elapsed();
        let version = self.shared.services.settings_version();
        if version != self.settings_version {
            self.settings_version = version;
            self.thumbnail_settings =
                images::read_thumbnail_settings(self.shared.services.settings.as_ref());
            self.show_icon_file_size = self
                .shared
                .services
                .get_setting("show_icon_file_size".into())
                .ok()
                .flatten()
                .map(|value| value != "false")
                .unwrap_or(false);
            self.confirm_before_quit = self
                .shared
                .services
                .get_setting("confirm_before_quit".into())
                .ok()
                .flatten()
                .map(|value| value != "false")
                .unwrap_or(true);
            self.toast_settings =
                crate::logic::notify::read_settings(self.shared.services.settings.as_ref());
            self.refresh_tools_ai_enabled();
        }
        self.pump();
        let focused = ui.window_focused();
        if !self.permissions_checked || (focused && !self.window_was_focused) {
            self.refresh_permission_rows();
            self.permissions_checked = true;
        }
        self.window_was_focused = focused;
        if self.permissions_prompt_enabled
            && !self.permissions_prompt_done
            && !self.permissions_prompt_open
            && self.permissions.iter().any(|state| !state.granted)
        {
            self.permissions_prompt_open = true;
        }
        self.flush_session_save_if_due(ui);
        self.refresh_sidebar_cache();
        self.flush_sidebar_width(ui);
        if !self.directory_prefs_loaded {
            self.directory_prefs_loaded = true;
            let pool = self.window.active_pool;
            self.load_directory_prefs(pool);
        }
        self.maybe_load_home();
        self.maybe_load_bridge_status();
        self.maybe_run_home_search(ui);
        self.maybe_load_delivery();
        self.maybe_poll_incoming(ui);
        self.maybe_load_network();
        self.maybe_load_mounts();
        self.maybe_load_status_disks();
        // 磁盘列表/挂载列表可能在任意帧更新：补齐新路径的原生图标（已缓存的不重复读取）。
        self.sync_volume_icons();
        // 挂载是动态的：定时重扫磁盘与容器运行时，让 dmg/iso 和 Docker 类应用出现或退出后
        // 侧栏「挂载」分组自动出现、更新或消失。容器探测与磁盘列表在同一后台线程里成对发送，
        // 保证侧栏拿到磁盘时容器挂载已经就位。
        if self.last_elapsed >= self.next_disk_refresh_at {
            self.next_disk_refresh_at = self.last_elapsed + Duration::from_secs(5);
            self.spawn_disk_load();
            self.probe_sidebar_clouds();
        }
        self.maybe_parse_mount(ui);
        self.maybe_load_tools();
        self.maybe_run_search(ui);
        if let Some(text) = self.pending_copy_text.take() {
            ui.copy_text(text);
        }
        let dropped: Vec<String> = ui
            .dropped_files()
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if !dropped.is_empty() {
            let force = drop::forced_drop_action(ui.input().command, ui.input().shift);
            self.start_external_drop_check(dropped, force);
        }
        self.maybe_spawn_batch_preview(ui);
        self.poll_tasks_if_due(ui);
        if self.keymap_dirty {
            self.keymap_dirty = false;
            ui.set_keymap(self.keymap_cache.clone());
        }
        if let Some(appearance) = self.pending_appearance.take() {
            ui.set_appearance(appearance);
        }
        if self.themes_dirty {
            self.themes_dirty = false;
            let (light, dark) = theme::themes(self.ui_font_size);
            ui.set_themes(light, dark);
        }
        self.rebuild_dirty();
        self.modal_open = self.dialog.is_some() || self.search.open || self.settings.open;
        if self.settings.open {
            let was_recording = self.settings.recording.is_some();
            self.handle_recording_input(ui);
            if !was_recording
                && !self.settings_escape_guarded()
                && self.settings_shortcut_pressed(ui)
            {
                self.close_settings(ui);
            }
        }
        self.handle_commands(ui);
        self.modal_open = self.dialog.is_some() || self.search.open || self.settings.open;
        self.handle_keys(ui);
        self.window.popup_open = false;
        ui.column().fill().children(|ui| {
            self.top_bar(ui);
            ui.row().fill().children(|ui| {
                let mut sidebar_width = self.sidebar_prefs.width as f32;
                ui.resizable(&mut sidebar_width)
                    .borderless()
                    .min(crate::logic::sidebar::MIN_WIDTH as f32)
                    .max(crate::logic::sidebar::MAX_WIDTH as f32)
                    .first(|ui| {
                        self.sidebar(ui);
                    })
                    .second(|ui| {
                        if self.window.workspace.is_some() {
                            self.render_workspace_page(ui);
                        } else {
                            self.pane_area(ui);
                        }
                    });
                let width = sidebar_width.round() as i32;
                if width != self.sidebar_prefs.width {
                    self.sidebar_prefs.width = width;
                    self.sidebar_width_pending = Some(width);
                    self.sidebar_width_due = Some(self.last_elapsed + Duration::from_millis(300));
                }
            });
        });
        self.rebuild_dirty();
        self.render_dialogs(ui);
        self.render_quit_confirm(ui);
        self.render_search_overlay(ui);
        self.render_permission_prompt(ui);
        self.render_settings(ui);
        self.render_drag_preview(ui);
        if let Some(due) = self.repaint_due.take() {
            ui.request_repaint_after(due.saturating_sub(ui.elapsed()));
        }
        // 同帧到达的多条提示一起交给 cpui 堆叠，不再关掉前一条可撤销提示。
        // 类目被关掉的直接丢弃；危险操作的可撤销提示常驻，普通提示按设置时长。
        for pending in self.pending_toasts.drain(..) {
            if !self.toast_settings.enabled(pending.category) {
                continue;
            }
            let mut toast = ui.toast(&pending.text).key(pending.key);
            if pending.danger {
                toast = toast.danger();
            }
            if pending.undo {
                let tone = if pending.destructive {
                    cpui::Tone::Danger
                } else {
                    cpui::Tone::Accent
                };
                toast = toast
                    .action_tone(tone)
                    .action(tr0("tasks.literal.015"), Command::Undo);
            }
            if pending.persistent {
                toast = toast.persistent();
            } else {
                toast = toast.duration(self.toast_settings.duration);
            }
            drop(toast);
        }
        ui.set_title(self.window_title());
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == Window::MAIN {
            // 主窗口关闭改为隐藏，保住运行状态，Dock 重开时再显示。
            self.hide_on_close.insert(window);
            false
        } else {
            true
        }
    }

    fn quit_requested(&mut self, _windows: &[Window]) -> bool {
        // 退出前先弹确认框；确认框已在显示时再按一次 ⌘Q 视为确认。
        if !self.confirm_before_quit || self.quit_confirm_open {
            return true;
        }
        self.quit_confirm_open = true;
        false
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.shared.sink.set_waker(app.waker());
        self.pump();
        let opened = self.open_external_paths(app.opened_paths());
        let open: Vec<Window> = app.windows().to_vec();
        let actions = self.update_actions(app.reopened() || opened, &open);
        if let Some(window) = actions.hide {
            app.hide_window(window);
        }
        if let Some(window) = actions.show {
            app.show_window(window);
        }
        if let Some(window) = actions.focus {
            app.focus_window(window);
        }
        if actions.quit {
            app.quit();
        }
    }
}

/// `update` 根据打开窗口列表与 Dock 重开标志算出的窗口操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowUpdateActions {
    pub hide: Option<Window>,
    pub show: Option<Window>,
    pub focus: Option<Window>,
    pub quit: bool,
}

// ---------- 设置页数据构造（后台线程调用） ----------

mod app_icons;
mod app_picker;
mod chrome;
mod drag;
mod files;
mod home;
mod navigate;
mod pane;
mod panels;
mod pump;
mod search;
mod settings;
mod startup;
mod tasks;
mod tools;
mod workspace;

#[cfg(test)]
mod tests;

pub(crate) use app_picker::{compact_menu_theme, open_with_picker, PickedApp, PICKER_WIDTH};
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use chrome::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use files::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use home::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use navigate::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use pane::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use panels::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use pump::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use search::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use settings::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use startup::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use tasks::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use tools::*;
#[allow(unused_imports)] // 供子模块通过 `use super::*` 使用
use workspace::*;

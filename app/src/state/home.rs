//! 主页数据、状态与动作。

use crate::logic::home::{CollectionViewMode, HomePrefs, InboxFilter};
use crate::logic::home_scripts::{HomeScriptCommand, ScriptCommandMap};
use contracts::{DiskInfo, FavoriteFolder, SearchHit, Tag};
use std::collections::HashMap;

/// 主页一次加载回来的数据。
#[derive(Debug, Clone)]
pub struct HomeData {
    pub prefs: HomePrefs,
    pub disks: Vec<DiskInfo>,
    pub favorites: Vec<FavoriteFolder>,
    pub tags: Vec<Tag>,
    pub tag_paths: HashMap<String, Vec<String>>,
    pub script_map: ScriptCommandMap,
}

/// 主页（工作台）页面状态；应用级缓存，多个窗口共用。
#[derive(Debug, Clone)]
pub struct HomeState {
    pub prefs: HomePrefs,
    pub disks: Vec<DiskInfo>,
    pub favorites: Vec<FavoriteFolder>,
    pub tags: Vec<Tag>,
    pub tag_paths: HashMap<String, Vec<String>>,
    pub inbox_filter: InboxFilter,
    /// 选中的标签 id；空串表示「全部」。
    pub collection_key: String,
    pub query: String,
    pub search_hits: Vec<SearchHit>,
    pub script_map: ScriptCommandMap,
    /// 正在编辑脚本命令的脚本路径；None 表示对话框关闭。
    pub script_dialog_path: Option<String>,
    pub script_draft: Vec<HomeScriptCommand>,
    /// 校验失败时的 i18n key（`home.script.error.*`）。
    pub script_error: Option<String>,
    pub new_tag_open: bool,
    pub new_tag_name: String,
    pub loading: bool,
    pub error: Option<String>,
}

impl Default for HomeState {
    fn default() -> Self {
        Self {
            prefs: HomePrefs::default(),
            disks: Vec::new(),
            favorites: Vec::new(),
            tags: Vec::new(),
            tag_paths: HashMap::new(),
            inbox_filter: InboxFilter::All,
            collection_key: String::new(),
            query: String::new(),
            search_hits: Vec::new(),
            script_map: ScriptCommandMap::new(),
            script_dialog_path: None,
            script_draft: Vec::new(),
            script_error: None,
            new_tag_open: false,
            new_tag_name: String::new(),
            loading: false,
            error: None,
        }
    }
}

/// 主页交互只记录请求；服务调用与状态变化统一在 `handle_home_action` / `pump` 里做。
#[derive(Debug, Clone)]
pub enum HomeAction {
    Navigate(String),
    ToggleModule(crate::logic::home::HomeModuleId),
    SetCollectionView(CollectionViewMode),
    SetInboxFilter(InboxFilter),
    SelectCollection(String),
    OpenNewTag,
    CancelNewTag,
    CreateTag(String),
    /// 搜索框内容已变（已在 `HomeState.query` 里）；处理函数负责重排 150ms 防抖。
    SearchChanged,
    ClearSearch,
    OpenSearchHit(SearchHit),
    OpenFile(String),
    EjectDisk(String),
    EditScriptCommands(String),
    RunScript {
        path: String,
        command: HomeScriptCommand,
    },
    ScriptAdd,
    ScriptRemove(usize),
    ScriptSave,
    ScriptCancel,
    Reveal(String),
    QuickLook(String),
    Refresh,
}

/// 系统菜单入口动作：打开链接、在访达中显示、在终端中打开、快速查看。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemAction {
    OpenUrl(String),
    Reveal(Vec<String>),
    Terminal(String),
    QuickLook(String),
}

/// `SystemOpenDone` 回传时用来匹配入口类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemOpenKind {
    OpenUrl,
    Reveal,
    Terminal,
    QuickLook,
}

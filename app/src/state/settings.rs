//! 设置页数据、动作与状态。

use super::*;
use std::collections::HashMap;

/// 快捷键冲突：待保存组合被另一条命令占用。`other_label` 用于冲突说明文案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutConflict {
    pub id: String,
    pub binding: String,
    pub other_id: String,
    pub other_label: String,
}

/// 快捷键页异步操作类型（决定 `ShortcutsLoaded` 如何更新列表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutOp {
    Load,
    Set,
    Reset,
    ResetAll,
}

/// 默认文件管理器切换返回的状态与提示。
#[derive(Debug, Clone)]
pub struct ManagerOutcome {
    pub status: app_services::settings_system::DefaultFolderHandlerStatus,
    pub message: String,
}

/// 安装的应用（打开方式页「其他应用」选择器）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstalledApp {
    pub bundle_id: String,
    pub name: String,
    pub path: String,
    pub icon_base64: Option<String>,
}

/// 上下文菜单「打开方式」自定义项。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenWithApp {
    pub id: i64,
    pub bundle_id: String,
    pub label: String,
    pub is_top_level: bool,
    pub sort_order: i64,
    pub icon_base64: Option<String>,
}

/// 设置窗口的十个页面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Appearance,
    Display,
    Sidebar,
    Files,
    Search,
    OpenWith,
    Integrations,
    Shortcuts,
    About,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 10] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Display,
        SettingsPage::Sidebar,
        SettingsPage::Files,
        SettingsPage::Search,
        SettingsPage::OpenWith,
        SettingsPage::Integrations,
        SettingsPage::Shortcuts,
        SettingsPage::About,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SettingsPage::General => "general",
            SettingsPage::Appearance => "appearance",
            SettingsPage::Display => "display",
            SettingsPage::Sidebar => "sidebar",
            SettingsPage::Files => "files",
            SettingsPage::Search => "search",
            SettingsPage::OpenWith => "openwith",
            SettingsPage::Integrations => "integrations",
            SettingsPage::Shortcuts => "shortcuts",
            SettingsPage::About => "about",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.as_str() == raw)
    }

    pub fn title_key(self) -> &'static str {
        match self {
            SettingsPage::General => "settings.general",
            SettingsPage::Appearance => "settings.appearance",
            SettingsPage::Display => "p2.page.display",
            SettingsPage::Sidebar => "p2.page.sidebar",
            SettingsPage::Files => "p2.page.files",
            SettingsPage::Search => "p2.page.search",
            SettingsPage::OpenWith => "p2.page.openwith",
            SettingsPage::Integrations => "p2.page.integrations",
            SettingsPage::Shortcuts => "p2.page.shortcuts",
            SettingsPage::About => "settings.about",
        }
    }
}

/// 通用页数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneralData {
    pub language: String,
    pub hide_status_bar_icon: bool,
    /// 退出应用前是否弹出确认对话框。
    pub confirm_before_quit: bool,
    pub photo_location: bool,
    pub manager_is_default: bool,
    pub manager_message: String,
    pub manager_status_known: bool,
    /// 默认管理器的提示是否在等重启应用生效（用强调色显示）。
    pub manager_restart_pending: bool,
    pub db_status: String,
    pub db_message: String,
    pub busy: bool,
    pub confirm_photo: bool,
    /// macOS 系统权限逐项探测结果，顺序同 `PermissionKind::ALL`。
    pub permissions: Vec<crate::permissions::PermissionState>,
    /// Toast 显示时长选项（`"follow"` 跟随动作时长，或秒数如 `"4"`）。
    pub notify_duration: String,
    /// 各类操作是否弹 toast：文件操作、复制路径、其他。
    pub notify_file_ops: bool,
    pub notify_copy_path: bool,
    pub notify_other: bool,
}

impl Default for GeneralData {
    fn default() -> Self {
        Self {
            language: "system".into(),
            hide_status_bar_icon: true,
            confirm_before_quit: true,
            photo_location: false,
            manager_is_default: false,
            manager_message: String::new(),
            manager_status_known: false,
            manager_restart_pending: false,
            db_status: String::new(),
            db_message: String::new(),
            busy: false,
            confirm_photo: false,
            permissions: Vec::new(),
            notify_duration: "4".into(),
            notify_file_ops: true,
            notify_copy_path: true,
            notify_other: true,
        }
    }
}

/// 外观页数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppearanceData {
    pub color_scheme: String,
    pub font_family: String,
    pub ui_font_size: u32,
    pub pane_font_size: u32,
    pub icon_label_size: u32,
    pub restart_hint: bool,
}

impl Default for AppearanceData {
    fn default() -> Self {
        Self {
            color_scheme: "system".into(),
            font_family: crate::logic::settings_model::DEFAULT_FONT_FAMILY.into(),
            ui_font_size: crate::logic::settings_model::DEFAULT_UI_FONT_SIZE,
            pane_font_size: crate::logic::settings_model::DEFAULT_UI_FONT_SIZE,
            icon_label_size: crate::logic::settings_model::DEFAULT_ICON_LABEL_SIZE,
            restart_hint: false,
        }
    }
}

/// 显示页数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayData {
    pub view_mode: String,
    pub sort_field: String,
    pub group_field: String,
    pub sort_priority: String,
    pub sort_ascending: bool,
    pub hide_system_files: bool,
    pub hide_dot_files: bool,
    pub hide_dot_folders: bool,
    pub start_path: String,
    pub pane_layout: String,
    pub show_toolbar_tags: bool,
    pub folder_photo_covers: bool,
    /// 是否在图标下方展示文件大小。
    pub show_icon_file_size: bool,
    pub thumbnails: crate::logic::thumbnail::ThumbnailSettings,
}

impl Default for DisplayData {
    fn default() -> Self {
        Self {
            view_mode: "Grid".into(),
            sort_field: "Name".into(),
            group_field: "Type".into(),
            sort_priority: "Folders".into(),
            sort_ascending: true,
            hide_system_files: true,
            hide_dot_files: true,
            hide_dot_folders: true,
            start_path: "~/Downloads/".into(),
            pane_layout: "Single".into(),
            show_toolbar_tags: true,
            folder_photo_covers: false,
            show_icon_file_size: false,
            thumbnails: crate::logic::thumbnail::ThumbnailSettings::default(),
        }
    }
}

/// 侧栏页数据。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SidebarData {
    pub visibility: std::collections::BTreeMap<String, bool>,
    pub ai: std::collections::BTreeMap<String, bool>,
    pub groups: Vec<crate::logic::sidebar::SidebarGroup>,
    pub group_error: Option<String>,
}

/// 文件页数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesData {
    pub concurrency: i64,
    pub select_after_paste: bool,
    pub confirm_before_trash: bool,
    pub double_click_empty_area_go_up: bool,
    pub open_with_apps: Vec<OpenWithApp>,
    pub new_app_label: String,
}

impl Default for FilesData {
    fn default() -> Self {
        Self {
            concurrency: 4,
            select_after_paste: true,
            confirm_before_trash: true,
            double_click_empty_area_go_up: false,
            open_with_apps: Vec::new(),
            new_app_label: String::new(),
        }
    }
}

/// 搜索页数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchData {
    pub pinyin: bool,
    pub include_content: bool,
    pub hide_system: bool,
    pub hide_dot_files: bool,
    pub hide_dot_folders: bool,
}

impl Default for SearchData {
    fn default() -> Self {
        Self {
            pinyin: true,
            include_content: true,
            hide_system: true,
            hide_dot_files: true,
            hide_dot_folders: true,
        }
    }
}

/// 打开方式页数据。
#[derive(Debug, Clone, Default)]
pub struct OpenWithData {
    pub default_rows: std::collections::BTreeMap<String, Vec<crate::info::AppCandidate>>,
    pub installed: Vec<InstalledApp>,
    pub apps: Vec<OpenWithApp>,
    pub default_apps: std::collections::BTreeMap<String, String>,
    pub loading: bool,
    pub error: Option<String>,
    pub custom_extension: String,
    pub other_extension: Option<String>,
    pub other_query: String,
}

/// 集成页数据。
#[derive(Debug, Clone)]
pub struct IntegrationsData {
    pub file_delivery_enabled: bool,
    pub ai_analysis_enabled: bool,
    pub ai_stats: String,
    pub localsend: contracts::LocalSendStatus,
    pub alias: String,
    pub receive_dir: String,
    pub busy: bool,
    pub error: Option<String>,
}

impl Default for IntegrationsData {
    fn default() -> Self {
        Self {
            file_delivery_enabled: false,
            ai_analysis_enabled: true,
            ai_stats: String::new(),
            localsend: contracts::LocalSendStatus {
                enabled: false,
                running: false,
                listening_port: 0,
                alias: String::new(),
                receive_directory: String::new(),
                fingerprint: String::new(),
                last_error: None,
            },
            alias: String::new(),
            receive_dir: String::new(),
            busy: false,
            error: None,
        }
    }
}

/// 快捷键页数据。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShortcutsData {
    pub shortcuts: Vec<contracts::Shortcut>,
    pub hints_enabled: bool,
}

/// 关于页数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutData {
    pub info: contracts::DiagnosticsInfo,
    pub report: String,
    pub redact: bool,
    pub include_logs: bool,
    pub notice: Option<String>,
    pub busy: bool,
    /// 是否自动检测更新（启动时检测，距上次检测超过 24 小时再检测一次）。
    pub auto_check: bool,
    /// 发现新版本后是否自动下载安装包。
    pub auto_download: bool,
}

impl Default for AboutData {
    fn default() -> Self {
        Self {
            info: contracts::DiagnosticsInfo {
                app_version: String::new(),
                os: String::new(),
                arch: String::new(),
                db_path: String::new(),
                search_db_path: String::new(),
                tags_db_path: String::new(),
            },
            report: String::new(),
            redact: true,
            include_logs: false,
            notice: None,
            busy: false,
            auto_check: true,
            auto_download: false,
        }
    }
}

/// 按页一一对应的已读数据。
#[derive(Debug, Clone)]
pub enum SettingsPageData {
    General(GeneralData),
    Appearance(AppearanceData),
    Display(DisplayData),
    Sidebar(SidebarData),
    Files(FilesData),
    Search(SearchData),
    OpenWith(OpenWithData),
    Integrations(IntegrationsData),
    Shortcuts(ShortcutsData),
    About(AboutData),
}

impl SettingsPageData {
    pub fn page(&self) -> SettingsPage {
        match self {
            SettingsPageData::General(_) => SettingsPage::General,
            SettingsPageData::Appearance(_) => SettingsPage::Appearance,
            SettingsPageData::Display(_) => SettingsPage::Display,
            SettingsPageData::Sidebar(_) => SettingsPage::Sidebar,
            SettingsPageData::Files(_) => SettingsPage::Files,
            SettingsPageData::Search(_) => SettingsPage::Search,
            SettingsPageData::OpenWith(_) => SettingsPage::OpenWith,
            SettingsPageData::Integrations(_) => SettingsPage::Integrations,
            SettingsPageData::Shortcuts(_) => SettingsPage::Shortcuts,
            SettingsPageData::About(_) => SettingsPage::About,
        }
    }

    /// 从设置库读到的键值构造一页数据（不含服务附加状态）。
    pub fn from_settings(page: SettingsPage, read: &dyn Fn(&str) -> Option<String>) -> Self {
        use crate::logic::settings_model::{
            resolve_icon_label_size, resolve_pane_font_size, resolve_ui_font_size, FONT_FAMILY_KEY,
            FONT_FAMILY_OPTIONS, FONT_ICON_LABEL_SIZE_KEY, FONT_PANE_SIZE_KEY, FONT_UI_SIZE_KEY,
        };
        use crate::logic::thumbnail::parse_bool_setting as bool_of;
        use crate::logic::thumbnail::{ThumbnailSettingKey, ThumbnailSettings};
        match page {
            SettingsPage::General => SettingsPageData::General(GeneralData {
                language: read("app_language").unwrap_or_else(|| "system".into()),
                hide_status_bar_icon: bool_of(read("app.hide_status_bar_icon").as_deref(), true),
                confirm_before_quit: bool_of(read("confirm_before_quit").as_deref(), true),
                notify_duration: read("toast_duration")
                    .filter(|v| matches!(v.as_str(), "3" | "4" | "6" | "8"))
                    .unwrap_or_else(|| "4".into()),
                notify_file_ops: bool_of(read("toast_file_ops").as_deref(), true),
                notify_copy_path: bool_of(read("toast_copy_path").as_deref(), true),
                notify_other: bool_of(read("toast_other").as_deref(), true),
                photo_location: bool_of(read("privacy.photo-location-network").as_deref(), false),
                ..GeneralData::default()
            }),
            SettingsPage::Appearance => {
                let tier_stored = read(crate::logic::settings_model::FONT_SIZE_KEY);
                let legacy_pt = read(crate::logic::settings_model::LEGACY_FONT_SIZE_PT_KEY);
                let legacy_preset = read(crate::logic::settings_model::LEGACY_FONT_SIZE_PRESET_KEY);
                let ui_font_size = resolve_ui_font_size(
                    read(FONT_UI_SIZE_KEY).as_deref(),
                    tier_stored.as_deref(),
                    legacy_pt.as_deref(),
                    legacy_preset.as_deref(),
                );
                let icon_label_size = resolve_icon_label_size(
                    read(FONT_ICON_LABEL_SIZE_KEY).as_deref(),
                    tier_stored.as_deref(),
                    legacy_pt.as_deref(),
                    legacy_preset.as_deref(),
                );
                let pane_font_size = resolve_pane_font_size(
                    read(FONT_PANE_SIZE_KEY).as_deref(),
                    tier_stored.as_deref(),
                    legacy_pt.as_deref(),
                    legacy_preset.as_deref(),
                );
                let family = read(FONT_FAMILY_KEY).unwrap_or_default();
                let family = if FONT_FAMILY_OPTIONS.iter().any(|o| o.value == family) {
                    family
                } else {
                    crate::logic::settings_model::DEFAULT_FONT_FAMILY.into()
                };
                let scheme = crate::logic::settings_model::ColorScheme::parse(
                    &read("theme_settings_v1").unwrap_or_default(),
                )
                .or_else(|| {
                    read("theme_mode")
                        .and_then(|v| crate::logic::settings_model::ColorScheme::parse(&v))
                })
                .unwrap_or(crate::logic::settings_model::ColorScheme::System);
                SettingsPageData::Appearance(AppearanceData {
                    color_scheme: match scheme {
                        crate::logic::settings_model::ColorScheme::System => "system",
                        crate::logic::settings_model::ColorScheme::Light => "light",
                        crate::logic::settings_model::ColorScheme::Dark => "dark",
                    }
                    .into(),
                    font_family: family,
                    ui_font_size,
                    pane_font_size,
                    icon_label_size,
                    restart_hint: false,
                })
            }
            SettingsPage::Display => {
                let mut thumbnails = ThumbnailSettings::default();
                for key in crate::logic::thumbnail::THUMBNAIL_SETTING_KEYS {
                    let fallback = thumbnails.get(key);
                    thumbnails.set(key, bool_of(read(key.as_str()).as_deref(), fallback));
                }
                let _ = ThumbnailSettingKey::Master;
                SettingsPageData::Display(DisplayData {
                    view_mode: normalize_view_mode(read("ViewMode").as_deref()),
                    sort_field: normalize_sort_field(read("SortField").as_deref()),
                    group_field: normalize_group_field(read("GroupField").as_deref()),
                    sort_priority: normalize_sort_priority(read("SortPriority").as_deref()),
                    sort_ascending: bool_of(read("SortAscending").as_deref(), true),
                    hide_system_files: bool_of(read("HideSystemFiles").as_deref(), true),
                    hide_dot_files: bool_of(read("HideDotFiles").as_deref(), true),
                    hide_dot_folders: bool_of(read("HideDotFolders").as_deref(), true),
                    start_path: read("DefaultStartPath")
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or_else(|| "~/Downloads/".into()),
                    pane_layout: read("DefaultPaneLayout")
                        .filter(|v| crate::logic::panes::is_pane_layout(v))
                        .unwrap_or_else(|| "Single".into()),
                    show_toolbar_tags: bool_of(read("show_toolbar_tags").as_deref(), true),
                    folder_photo_covers: bool_of(read("folder_photo_covers").as_deref(), false),
                    show_icon_file_size: bool_of(read("show_icon_file_size").as_deref(), false),
                    thumbnails,
                })
            }
            SettingsPage::Sidebar => {
                let mut visibility = std::collections::BTreeMap::new();
                for item in crate::logic::sidebar::SIDEBAR_VISIBILITY_ITEMS {
                    visibility.insert(
                        item.setting_key.to_owned(),
                        bool_of(read(item.setting_key).as_deref(), true),
                    );
                }
                let mut ai = std::collections::BTreeMap::new();
                for (key, _) in SIDEBAR_AI_ITEMS {
                    ai.insert((*key).to_owned(), bool_of(read(key).as_deref(), true));
                }
                let groups = crate::logic::sidebar::parse_sidebar_groups(
                    read("sidebar_groups_v1").as_deref(),
                );
                SettingsPageData::Sidebar(SidebarData {
                    visibility,
                    ai,
                    groups,
                    group_error: None,
                })
            }
            SettingsPage::Files => {
                let concurrency = read("FileTaskConcurrency")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .map(|n| n.clamp(1, 8))
                    .unwrap_or(4);
                SettingsPageData::Files(FilesData {
                    concurrency,
                    select_after_paste: bool_of(read("select_after_paste").as_deref(), true),
                    confirm_before_trash: bool_of(read("confirm_before_trash").as_deref(), true),
                    double_click_empty_area_go_up: bool_of(
                        read("double_click_empty_area_go_up").as_deref(),
                        false,
                    ),
                    ..FilesData::default()
                })
            }
            SettingsPage::Search => SettingsPageData::Search(SearchData {
                pinyin: bool_of(read("SearchPinyinEnabled").as_deref(), true),
                include_content: bool_of(read("SearchIncludeContent").as_deref(), true),
                hide_system: bool_of(read("HideSystemFiles").as_deref(), true),
                hide_dot_files: bool_of(read("HideDotFiles").as_deref(), true),
                hide_dot_folders: bool_of(read("HideDotFolders").as_deref(), true),
            }),
            SettingsPage::OpenWith => SettingsPageData::OpenWith(OpenWithData::default()),
            SettingsPage::Integrations => SettingsPageData::Integrations(IntegrationsData {
                file_delivery_enabled: bool_of(read("file_delivery_enabled").as_deref(), false),
                ai_analysis_enabled: bool_of(read("ai_analysis_enabled").as_deref(), true),
                ..IntegrationsData::default()
            }),
            SettingsPage::Shortcuts => SettingsPageData::Shortcuts(ShortcutsData {
                shortcuts: Vec::new(),
                hints_enabled: bool_of(read("shortcut_hints_enabled").as_deref(), true),
            }),
            SettingsPage::About => SettingsPageData::About(AboutData {
                auto_check: bool_of(read("update_auto_check").as_deref(), true),
                auto_download: bool_of(read("update_auto_download").as_deref(), false),
                ..AboutData::default()
            }),
        }
    }

    /// 乐观更新：把某个设置键的字符串值写入对应字段；找不到字段返回 false。
    pub fn apply_setting(&mut self, key: &str, value: &str) -> bool {
        let b = value == "true" || value == "1";
        match self {
            SettingsPageData::General(d) => match key {
                "app_language" => d.language = value.to_owned(),
                "app.hide_status_bar_icon" => d.hide_status_bar_icon = b,
                "confirm_before_quit" => d.confirm_before_quit = b,
                "privacy.photo-location-network" => d.photo_location = b,
                "toast_duration" => d.notify_duration = value.to_owned(),
                "toast_file_ops" => d.notify_file_ops = b,
                "toast_copy_path" => d.notify_copy_path = b,
                "toast_other" => d.notify_other = b,
                _ => return false,
            },
            SettingsPageData::Appearance(d) => match key {
                "font_family" => d.font_family = value.to_owned(),
                "ui_font_size_px" => match value.trim().parse::<u32>() {
                    Ok(size) => {
                        d.ui_font_size = crate::logic::settings_model::clamp_ui_font_size(size)
                    }
                    Err(_) => return false,
                },
                "icon_label_size_px" => match value.trim().parse::<u32>() {
                    Ok(size) => {
                        d.icon_label_size =
                            crate::logic::settings_model::clamp_icon_label_size(size)
                    }
                    Err(_) => return false,
                },
                "pane_font_size_px" => match value.trim().parse::<u32>() {
                    Ok(size) => {
                        d.pane_font_size = crate::logic::settings_model::clamp_ui_font_size(size)
                    }
                    Err(_) => return false,
                },
                _ => return false,
            },
            SettingsPageData::Display(d) => match key {
                "ViewMode" => d.view_mode = value.to_owned(),
                "SortField" => d.sort_field = value.to_owned(),
                "GroupField" => d.group_field = value.to_owned(),
                "SortPriority" => d.sort_priority = value.to_owned(),
                "SortAscending" => d.sort_ascending = b,
                "HideSystemFiles" => d.hide_system_files = b,
                "HideDotFiles" => d.hide_dot_files = b,
                "HideDotFolders" => d.hide_dot_folders = b,
                "DefaultStartPath" => d.start_path = value.to_owned(),
                "DefaultPaneLayout" => d.pane_layout = value.to_owned(),
                "show_toolbar_tags" => d.show_toolbar_tags = b,
                "folder_photo_covers" => d.folder_photo_covers = b,
                "show_icon_file_size" => d.show_icon_file_size = b,
                other => match crate::logic::thumbnail::ThumbnailSettingKey::parse(other) {
                    Some(tk) => d.thumbnails.set(tk, b),
                    None => return false,
                },
            },
            SettingsPageData::Sidebar(d) => {
                if let Some(slot) = d.visibility.get_mut(key) {
                    *slot = b;
                } else if let Some(slot) = d.ai.get_mut(key) {
                    *slot = b;
                } else {
                    return false;
                }
            }
            SettingsPageData::Files(d) => match key {
                "FileTaskConcurrency" => {
                    d.concurrency = value.parse().unwrap_or(d.concurrency).clamp(1, 8)
                }
                "select_after_paste" => d.select_after_paste = b,
                "confirm_before_trash" => d.confirm_before_trash = b,
                "double_click_empty_area_go_up" => d.double_click_empty_area_go_up = b,
                _ => return false,
            },
            SettingsPageData::Search(d) => match key {
                "SearchPinyinEnabled" => d.pinyin = b,
                "SearchIncludeContent" => d.include_content = b,
                "HideSystemFiles" => d.hide_system = b,
                "HideDotFiles" => d.hide_dot_files = b,
                "HideDotFolders" => d.hide_dot_folders = b,
                _ => return false,
            },
            SettingsPageData::OpenWith(_) => return false,
            SettingsPageData::Integrations(d) => match key {
                "file_delivery_enabled" => d.file_delivery_enabled = b,
                "ai_analysis_enabled" => d.ai_analysis_enabled = b,
                _ => return false,
            },
            SettingsPageData::Shortcuts(d) => match key {
                "shortcut_hints_enabled" => d.hints_enabled = b,
                _ => return false,
            },
            SettingsPageData::About(d) => match key {
                "update_auto_check" => d.auto_check = b,
                "update_auto_download" => d.auto_download = b,
                _ => return false,
            },
        };
        true
    }
}

/// 侧栏页的五个 AI 分组开关（设置键与文案 key）。
pub const SIDEBAR_AI_ITEMS: [(&str, &str); 5] = [
    ("sidebar_show_ai_people", "ui.203"),
    ("sidebar_show_ai_categories", "ui.204"),
    ("sidebar_show_ai_locations", "ui.206"),
    ("sidebar_show_ai_dates", "ui.211"),
    ("sidebar_show_ai_text_search", "ui.209"),
];

/// 常见默认应用扩展名（打开方式页）。
pub const COMMON_DEFAULT_APP_EXTENSIONS: [&str; 15] = [
    "txt", "md", "doc", "docx", "pdf", "xls", "xlsx", "ppt", "pptx", "jpg", "png", "mp4", "mp3",
    "zip", "html",
];

fn normalize_view_mode(raw: Option<&str>) -> String {
    let value = raw.unwrap_or("");
    let parsed =
        crate::logic::session::parse_view_mode(&crate::logic::sort::SettingValue::String(value));
    crate::logic::session::view_mode_setting_name(
        parsed.unwrap_or(crate::logic::session::ViewMode::Grid),
    )
    .to_owned()
}

fn normalize_sort_field(raw: Option<&str>) -> String {
    let value = raw.unwrap_or("");
    let parsed =
        crate::logic::sort::parse_sort_field(&crate::logic::sort::SettingValue::String(value));
    crate::logic::sort::sort_field_setting_name(
        parsed.unwrap_or(crate::logic::sort::SortField::Name),
    )
    .to_owned()
}

fn normalize_group_field(raw: Option<&str>) -> String {
    let value = raw.unwrap_or("");
    let parsed =
        crate::logic::sort::parse_group_field(&crate::logic::sort::SettingValue::String(value));
    crate::logic::sort::group_field_setting_name(
        parsed.unwrap_or(crate::logic::sort::GroupField::Type),
    )
    .to_owned()
}

fn normalize_sort_priority(raw: Option<&str>) -> String {
    let value = raw.unwrap_or("");
    let parsed =
        crate::logic::sort::parse_sort_priority(&crate::logic::sort::SettingValue::String(value));
    crate::logic::sort::sort_priority_setting_name(
        parsed.unwrap_or(crate::logic::sort::SortPriority::Folders),
    )
    .to_owned()
}

/// 关于页版本更新的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Downloaded,
    Failed,
}

/// 关于页版本更新状态（应用级，切换页面或重开设置窗口不丢）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateView {
    pub phase: UpdatePhase,
    pub version: String,
    pub notes: String,
    pub release_url: String,
    pub asset_url: Option<String>,
    pub download_path: Option<String>,
    pub error: Option<String>,
}

/// 设置页渲染时记录的待确认对话框。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAlert {
    ResetAllShortcuts,
    PhotoLocationConfirm,
    RestartToUpdate,
}

/// 设置页渲染时记录的动作；渲染闭包不直接改应用状态。
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    Close,
    SelectPage(SettingsPage),
    Reload,
    /// 普通布尔设置写入。
    BoolChanged {
        key: String,
        value: bool,
    },
    /// 普通文本/枚举设置写入。
    StringChanged {
        key: String,
        value: String,
    },
    LanguageChanged(String),
    /// 点开某项 macOS 权限对应的系统设置面板。
    OpenPermission(crate::permissions::PermissionKind),
    PhotoLocationToggle(bool),
    PhotoLocationConfirmed,
    PhotoLocationCancelled,
    DefaultManagerToggle(bool),
    OptimizeDatabase,
    ColorSchemeChanged(String),
    SaveTheme,
    FontFamilyChanged(String),
    UiFontSizeChanged(u32),
    PaneFontSizeChanged(u32),
    IconLabelSizeChanged(u32),
    ChooseStartPath,
    GroupDraftChanged(String),
    AddGroup,
    DeleteGroup(String),
    AddGroupPath(String),
    RemoveGroupPath {
        id: String,
        path: String,
    },
    ConcurrencyChanged(i64),
    OpenWithAppTopLevel {
        id: i64,
        on: bool,
    },
    OpenWithAppRemove(i64),
    OpenWithLabelChanged {
        id: i64,
        label: String,
    },
    OpenWithLabelCommit(i64),
    NewAppLabelChanged(String),
    AddOpenWithApp,
    SetDefaultApp {
        extension: String,
        bundle_id: String,
    },
    CustomExtensionChanged(String),
    ShowOtherApps(String),
    OtherQueryChanged(String),
    ChooseOtherApp(String),
    CloseOtherApps,
    LocalSendToggle(bool),
    LocalSendAliasChanged(String),
    LocalSendAliasCommit,
    ChooseReceiveDir,
    LocalSendStart,
    LocalSendStop,
    OpenGithub,
    /// 打开用户数据目录（关于页）。
    OpenDataDir,
    /// 关于页：展开或收起更新内容。
    ToggleAboutNotes,
    /// 跳转到某个工作台页面（设置页「工作台」里的入口）。
    OpenWorkspace(crate::workspace::WorkspacePage),
    /// 打开工具页并切到指定页签（设置页「工作台」里的入口）。
    OpenToolsTab(ToolsTab),
    /// 关于页：立即检查更新。
    CheckUpdate,
    /// 关于页：发现新版本后开始下载安装包。
    StartUpdateDownload,
    /// 关于页：下载失败后重试。
    RetryUpdate,
    /// 关于页：点击「重启并更新」后打开确认框。
    RestartToUpdateRequested,
    /// 关于页：下载完成后的「重启并更新」确认。
    RestartToUpdateConfirmed,
    RestartToUpdateCancelled,
    /// 关于页顶部「返回」：回到进入关于页之前的设置页。
    AboutBack,
    /// 迁移区块动作，转交 `FinderApp::handle_migration_action`。
    Migration(MigrationAction),
    HintsToggle(bool),
    StartRecording(String),
    CancelRecording,
    SaveShortcut(String),
    ResetShortcut(String),
    ResetAllShortcuts,
    ResetAllConfirmed,
    ResetAllCancelled,
    ConflictReplace,
    ConflictCancel,
}

/// 设置窗口状态（见 S6 规格 4.4）。
#[derive(Debug, Clone, Default)]
pub struct SettingsState {
    pub open: bool,
    pub page: SettingsPage,
    pub loading: bool,
    pub error: Option<String>,
    pub data: Option<SettingsPageData>,
    pub saving: HashMap<String, bool>,
    pub shortcuts: Vec<contracts::Shortcut>,
    pub recording: Option<String>,
    pub draft: Option<String>,
    pub conflict: Option<ShortcutConflict>,
    pub collections_open: bool,
    pub tag_draft: String,
    pub group_draft: String,
    pub open_with: Option<OpenWithData>,
    pub diagnostics: Option<contracts::DiagnosticsInfo>,
    pub report: String,
    pub report_redact: bool,
    pub report_include_logs: bool,
    pub notice: Option<String>,
    /// 录制校验错误（显示在录制按钮下方）。
    pub recording_error: Option<String>,
    /// 待确认的对话框。
    pub alert: Option<SettingsAlert>,
    /// 快捷键页当前正在编辑草稿的命令 id（保存/重置失败时保留错误）。
    pub draft_id: Option<String>,
    /// 最近一次写入的默认应用（扩展名、bundle id）；测试用。
    pub last_default_app: Option<(String, String)>,
    /// 最近一次尝试保存的快捷键（命令 id、绑定串）；测试用。
    pub last_shortcut_attempt: Option<(String, String)>,
    /// 乐观写入前的旧值，失败回滚时使用。
    pub pending_previous: HashMap<String, String>,
    /// 最近一次点开关请求打开的权限项；测试用。
    pub last_opened_permission: Option<crate::permissions::PermissionKind>,
    /// 关于页的版本更新状态。
    pub update: UpdateView,
    /// 是否已发起过一次启动自动检查。
    pub update_checked_once: bool,
    /// 当前这次更新检查是否由用户手动触发。
    pub update_check_manual: bool,
    /// 关于页「更新内容」是否展开。
    pub about_notes_open: bool,
    /// 进入关于页之前所在的设置页，「返回」按钮回到这里。
    pub previous_page: SettingsPage,
}

impl SettingsState {
    /// 把某个设置键的当前页值改为 `value`（乐观更新与回滚共用）。
    pub fn apply_setting(&mut self, key: &str, value: &str) {
        if let Some(data) = self.data.as_mut() {
            data.apply_setting(key, value);
        }
    }

    /// 默认管理器切换完成后更新状态文本与开关。
    pub fn apply_manager(&mut self, outcome: ManagerOutcome) {
        let status = outcome.status;
        if let Some(SettingsPageData::General(d)) = self.data.as_mut() {
            d.manager_is_default = status.is_default.unwrap_or(false);
            d.manager_status_known = status.is_default.is_some();
            d.manager_message = manager_status_text(&status, &outcome.message);
            d.busy = false;
        }
    }

    /// 关闭设置窗口时清掉临时状态，保留当前页。
    pub fn reset_transient(&mut self) {
        self.recording = None;
        self.conflict = None;
        self.draft = None;
        self.recording_error = None;
        self.draft_id = None;
        self.notice = None;
        self.error = None;
        self.alert = None;
    }
}

/// 默认管理器区块的显示映射（纯函数）：开关取值、状态是否已知、提示 key。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultManagerView {
    pub checked: bool,
    pub known: bool,
    pub hint: Option<&'static str>,
}

/// 把 `DefaultFolderHandlerStatus` 的三种 `is_default` 取值与 `requires_restart`/`is_partial`
/// 映射为开关与提示。
pub fn default_manager_view(
    status: &app_services::settings_system::DefaultFolderHandlerStatus,
) -> DefaultManagerView {
    let known = status.is_default.is_some() && status.requires_restart.is_some();
    let checked = status.is_default == Some(true);
    let hint = if !known {
        Some("settings.default_manager.read_failed")
    } else if status.is_partial {
        Some("settings.default_manager.partial")
    } else if status.requires_restart == Some(true) {
        Some(if checked {
            "settings.default_manager.pending"
        } else {
            "settings.default_manager.restore_pending"
        })
    } else {
        None
    };
    DefaultManagerView {
        checked,
        known,
        hint,
    }
}

/// 默认管理器状态文本：未知状态、部分接管、需重启，否则用服务返回的消息。
pub fn manager_status_text(
    status: &app_services::settings_system::DefaultFolderHandlerStatus,
    message: &str,
) -> String {
    match default_manager_view(status).hint {
        Some(key) => crate::i18n::tr0(key),
        None => message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_manager_view_maps_three_is_default_values_and_restart() {
        use app_services::settings_system::DefaultFolderHandlerStatus as Status;
        let status = |is_default, requires_restart, is_partial| Status {
            is_default,
            requires_restart,
            is_partial,
        };
        // 三种 is_default 取值：未知、是、否。
        let unknown = default_manager_view(&status(None, Some(false), false));
        assert!(!unknown.known && !unknown.checked);
        assert_eq!(unknown.hint, Some("settings.default_manager.read_failed"));
        let yes = default_manager_view(&status(Some(true), Some(false), false));
        assert!(yes.known && yes.checked);
        assert_eq!(yes.hint, None);
        let no = default_manager_view(&status(Some(false), Some(false), false));
        assert!(no.known && !no.checked);
        assert_eq!(no.hint, None);
        // requires_restart：未知按读取失败，true 按开关区分接管/恢复待重启。
        assert_eq!(
            default_manager_view(&status(Some(true), None, false)).hint,
            Some("settings.default_manager.read_failed")
        );
        assert_eq!(
            default_manager_view(&status(Some(true), Some(true), false)).hint,
            Some("settings.default_manager.pending")
        );
        assert_eq!(
            default_manager_view(&status(Some(false), Some(true), false)).hint,
            Some("settings.default_manager.restore_pending")
        );
        // is_partial 优先于重启提示。
        assert_eq!(
            default_manager_view(&status(Some(true), Some(true), true)).hint,
            Some("settings.default_manager.partial")
        );
        assert_eq!(
            manager_status_text(&status(Some(true), Some(false), false), "ok"),
            "ok"
        );
        assert_eq!(
            manager_status_text(&status(None, Some(false), false), "ok"),
            crate::i18n::tr0("settings.default_manager.read_failed")
        );
    }
}

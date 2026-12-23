//! 应用服务层：业务逻辑集中在这里，界面层直接调用。

pub mod file_ops;
pub mod home_script;
pub mod photo_analysis;
pub mod services;
pub mod settings_system;
pub mod shell_args;

pub use fs_core::stats::{FolderStats, FolderStatsCache};
pub use services::{
    application_path_for_bundle_id, applications_for_extension_json,
    applications_for_extensions_json, default_search_db_path, default_tags_db_path,
    icon_for_path_base64, icons_for_paths_base64, installed_apps_json, FinderServices,
};
pub use shell_args::next_window_label;

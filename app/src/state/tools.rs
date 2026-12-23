//! 工具页与迁移状态、动作。

use contracts::{
    DiskInfo, InstalledPlugin, MigrationStatus, PhotoAnalysis, PhotoMetadata, PluginExecutionResult,
};

/// 工具页页签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsTab {
    Disks,
    Photos,
    Plugins,
}

/// 工具页状态；应用级缓存，多个窗口共用。
#[derive(Debug, Clone)]
pub struct ToolsState {
    pub tab: ToolsTab,
    pub disks: Vec<DiskInfo>,
    /// 磁盘管理页当前展开详情的卷路径；`None` 显示概览列表。
    pub selected_disk: Option<String>,
    pub photo_path: String,
    pub meta: Option<PhotoMetadata>,
    pub cover: Option<String>,
    pub analysis: Option<PhotoAnalysis>,
    pub ai_enabled: bool,
    pub analyzing: bool,
    pub plugins: Vec<InstalledPlugin>,
    pub plugin_file: String,
    pub plugin_output: String,
    pub plugin_command: Option<(String, String)>,
    pub plugin_result: Option<PluginExecutionResult>,
    pub busy: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub op_id: u64,
}

impl Default for ToolsState {
    fn default() -> Self {
        Self {
            tab: ToolsTab::Disks,
            disks: Vec::new(),
            selected_disk: None,
            photo_path: String::new(),
            meta: None,
            cover: None,
            analysis: None,
            ai_enabled: false,
            analyzing: false,
            plugins: Vec::new(),
            plugin_file: String::new(),
            plugin_output: String::new(),
            plugin_command: None,
            plugin_result: None,
            busy: false,
            error: None,
            notice: None,
            op_id: 0,
        }
    }
}

/// 工具页交互动作；服务调用与状态变化在 `handle_tools_action` / `pump` 里做。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolsAction {
    SetTab(ToolsTab),
    /// 点开某个卷的详情。
    SelectDisk(String),
    /// 从详情返回概览列表。
    BackToDisks,
    Close,
    Refresh,
    Eject(String),
    ReadMeta,
    PickCover,
    Analyze,
    PluginToggle {
        plugin_id: String,
        enabled: bool,
    },
    SelectPluginCommand {
        plugin_id: String,
        command_id: String,
    },
    ExecutePlugin,
}

/// 插件命令的展示标题：使用 manifest 里的标题。
pub fn plugin_command_title(_command_id: &str, title: &str) -> String {
    title.to_owned()
}

/// 迁移区块状态。
#[derive(Debug, Clone, Default)]
pub struct MigrationState {
    pub status: Option<MigrationStatus>,
    pub busy: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
    /// 回滚确认框是否打开。
    pub confirm_open: bool,
}

/// 迁移区块动作；由 `handle_migration_action` 统一处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationAction {
    Load,
    Migrate,
    Rollback,
    RollbackConfirmed,
    RollbackCancelled,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_command_title_uses_manifest_title() {
        assert_eq!(plugin_command_title("custom", "My command"), "My command");
    }
}

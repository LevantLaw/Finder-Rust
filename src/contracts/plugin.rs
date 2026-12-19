use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

/// `plugin.json` 的匹配规则。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginMatch {
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub file_names: Vec<String>,
    #[serde(default)]
    pub text_files: bool,
    #[serde(default = "default_min_selection")]
    pub min_selection: u32,
    #[serde(default = "default_max_selection")]
    pub max_selection: u32,
}

fn default_min_selection() -> u32 {
    1
}

fn default_max_selection() -> u32 {
    1
}

impl Default for PluginMatch {
    fn default() -> Self {
        Self {
            extensions: Vec::new(),
            file_names: Vec::new(),
            text_files: false,
            min_selection: 1,
            max_selection: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(rename = "match", default)]
    pub matches: PluginMatch,
}

fn default_icon() -> String {
    "convert".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub api_version: u32,
    #[serde(default)]
    pub entry: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub developer: String,
    #[serde(default = "default_platform")]
    pub platform: String,
    #[serde(default = "default_architecture")]
    pub architecture: String,
    #[serde(default)]
    pub paid: bool,
    #[serde(default)]
    pub trial_days: u32,
    #[serde(default)]
    pub has_user_interface: bool,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
}

fn default_platform() -> String {
    "osx".to_string()
}

fn default_architecture() -> String {
    "arm64".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginFile {
    pub path: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub is_directory: bool,
}

fn default_source() -> String {
    "local".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginOutput {
    pub path: String,
    pub suggested_name: String,
    #[serde(default)]
    pub source_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginExecutionResult {
    pub success: bool,
    pub message: String,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub enabled: bool,
    pub running: bool,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginExecuteRequest {
    pub plugin_id: String,
    pub command_id: String,
    pub files: Vec<PluginFile>,
    #[serde(default)]
    pub output_dir: Option<String>,
}

pub trait PluginService: Send + Sync {
    fn list_plugins(&self) -> Result<Vec<InstalledPlugin>, AppError>;
    fn refresh_plugins(&self) -> Result<Vec<InstalledPlugin>, AppError>;
    fn set_enabled(&self, plugin_id: &str, enabled: bool) -> Result<(), AppError>;
    fn execute(&self, request: PluginExecuteRequest) -> Result<PluginExecutionResult, AppError>;
}

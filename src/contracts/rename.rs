use serde::{Deserialize, Serialize};

use crate::{AppError, ErrorCode, FileEntry, OpReport};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatchRenameRuleType {
    FindReplace,
    AddPrefix,
    AddSuffix,
    Sequence,
    Date,
    CaseConversion,
    InsertText,
    RemoveText,
    Template,
    Cleanup,
    Extension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaseConversionMode {
    Uppercase,
    Lowercase,
    TitleCase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameTarget {
    Name,
    Extension,
    FullName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenamePosition {
    Before,
    After,
    AtPosition,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameDateSource {
    #[default]
    Current,
    Created,
    Modified,
    PhotoTaken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameSort {
    Input,
    Name,
    Created,
    Modified,
    PhotoTaken,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameAppliesTo {
    All,
    Files,
    Folders,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameRule {
    #[serde(rename = "type")]
    pub kind: BatchRenameRuleType,
    #[serde(default)]
    pub find_text: String,
    #[serde(default)]
    pub replace_text: String,
    #[serde(default)]
    pub prefix_text: String,
    #[serde(default)]
    pub suffix_text: String,
    #[serde(default = "default_start")]
    pub sequence_start: i64,
    #[serde(default = "default_step")]
    pub sequence_step: i64,
    #[serde(default = "default_padding")]
    pub sequence_padding: u32,
    #[serde(default = "default_separator")]
    pub separator: String,
    #[serde(default = "default_date_format")]
    pub date_format: String,
    #[serde(default = "default_case")]
    pub case_mode: CaseConversionMode,
    #[serde(default)]
    pub apply_to_extension: bool,
    #[serde(default = "default_true")]
    pub is_enabled: bool,
    #[serde(default = "default_target")]
    pub target: RenameTarget,
    #[serde(default)]
    pub use_regex: bool,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub match_occurrence: i32,
    #[serde(default = "default_position")]
    pub placement: RenamePosition,
    #[serde(default)]
    pub position: i32,
    #[serde(default = "default_one")]
    pub remove_length: i32,
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_template")]
    pub template_text: String,
    #[serde(default)]
    pub date_source: RenameDateSource,
    #[serde(default)]
    pub fallback_to_modified: bool,
    #[serde(default = "default_true")]
    pub trim_whitespace: bool,
    #[serde(default = "default_true")]
    pub collapse_whitespace: bool,
    #[serde(default)]
    pub normalize_separators: bool,
    #[serde(default)]
    pub extension_text: String,
    #[serde(default = "default_applies")]
    pub applies_to: RenameAppliesTo,
    #[serde(default)]
    pub file_extensions: String,
}

fn default_start() -> i64 {
    1
}
fn default_step() -> i64 {
    1
}
fn default_padding() -> u32 {
    3
}
fn default_separator() -> String {
    "_".into()
}
fn default_date_format() -> String {
    "yyyy-MM-dd".into()
}
fn default_case() -> CaseConversionMode {
    CaseConversionMode::Uppercase
}
fn default_target() -> RenameTarget {
    RenameTarget::Name
}
fn default_position() -> RenamePosition {
    RenamePosition::After
}
fn default_one() -> i32 {
    1
}
fn default_template() -> String {
    "{name}_{n:000}".into()
}
fn default_applies() -> RenameAppliesTo {
    RenameAppliesTo::All
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameOptions {
    #[serde(default = "default_sort")]
    pub sort: RenameSort,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub restart_per_directory: bool,
    #[serde(default)]
    pub resolve_conflicts: bool,
    #[serde(default)]
    pub photo_sort_fallback_to_modified: bool,
}

fn default_sort() -> RenameSort {
    RenameSort::Input
}

impl Default for BatchRenameOptions {
    fn default() -> Self {
        Self {
            sort: RenameSort::Input,
            descending: false,
            restart_per_directory: false,
            resolve_conflicts: false,
            photo_sort_fallback_to_modified: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameRequest {
    #[serde(default)]
    pub entries: Vec<FileEntry>,
    #[serde(default)]
    pub rules: Vec<BatchRenameRule>,
    #[serde(default)]
    pub options: BatchRenameOptions,
    #[serde(default)]
    pub excluded_paths: Vec<String>,
    #[serde(default)]
    pub manual_names: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub captured_at: i64,
    #[serde(default)]
    pub photo_dates: std::collections::HashMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenamePreviewItem {
    pub original_path: String,
    pub original_name: String,
    pub new_name: String,
    pub new_path: String,
    pub is_included: bool,
    pub is_manual: bool,
    pub is_changed: bool,
    pub has_error: bool,
    pub has_conflict: bool,
    pub error_reason: String,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenamePlan {
    pub items: Vec<BatchRenamePreviewItem>,
    pub can_execute: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenamePreset {
    pub name: String,
    pub rules: Vec<BatchRenameRule>,
    pub options: BatchRenameOptions,
}

pub trait BatchRenameService: Send + Sync {
    fn preview(&self, request: &BatchRenameRequest) -> Result<BatchRenamePlan, AppError>;
    fn execute(&self, request: &BatchRenameRequest) -> Result<OpReport, AppError>;
    fn undo(&self) -> Result<OpReport, AppError>;
    /// 重做最近一次撤销的批量重命名；没有可重做的内容时返回 `NotFound`。
    fn redo(&self) -> Result<OpReport, AppError> {
        Err(AppError::new(ErrorCode::NotFound, "没有可重做的批量重命名"))
    }
    /// 最近一次可撤销批量重命名的完成时间（毫秒），用于与任务队列比较先后。
    fn last_undo_at(&self) -> Option<i64> {
        None
    }
    fn list_presets(&self) -> Result<Vec<BatchRenamePreset>, AppError>;
    fn save_preset(&self, preset: BatchRenamePreset) -> Result<Vec<BatchRenamePreset>, AppError>;
    fn delete_preset(&self, name: &str) -> Result<Vec<BatchRenamePreset>, AppError>;
}

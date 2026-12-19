use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{AppError, Mindmap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PreviewKind {
    Image,
    Pdf,
    Video,
    Audio,
    Markdown,
    Code,
    Text,
    Office,
    Mindmap,
    QuickLook,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Context,
    Add,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

/// 预览结果：位图/视频/PDF 由前端通过资源协议直接显示；Markdown 已转成安全 HTML；文本与 Diff 返回结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewContent {
    pub kind: PreviewKind,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<Vec<DiffLine>>,
    /// 思维导图文档（`kind` 为 `Mindmap` 时提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mindmap: Option<Mindmap>,
    pub truncated: bool,
}

pub trait Previewer: Send + Sync {
    fn preview(&self, path: &str) -> Result<PreviewContent, AppError>;
}

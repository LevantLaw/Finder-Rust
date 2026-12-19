use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConvertImageRequest {
    pub input: String,
    pub output: String,
    /// `png` 或 `jpeg`。
    pub format: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConvertDocumentRequest {
    pub input: String,
    pub output: String,
    /// `pdf`、`docx`、`rtf`、`html`、`txt`。
    pub format: String,
}

pub trait ConvertService: Send + Sync {
    fn convert_image(&self, request: ConvertImageRequest) -> Result<(), AppError>;
    fn convert_document(&self, request: ConvertDocumentRequest) -> Result<(), AppError>;
}

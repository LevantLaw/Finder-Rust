use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoMetadata {
    pub path: String,
    #[serde(default)]
    pub taken_at: Option<String>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// 场景分类、画面文字 OCR、人物识别结果由独立的 AI 分析命令返回。
    #[serde(default)]
    pub scene: Option<String>,
    #[serde(default)]
    pub ocr_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoCover {
    pub path: String,
    pub taken_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoClassification {
    pub identifier: String,
    pub display_name: String,
    pub tag_type: String,
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FaceObservation {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// 人脸区域特征向量（base64），用于后续相似人脸聚类。
    #[serde(default)]
    pub feature_print: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoAnalysis {
    pub path: String,
    #[serde(default)]
    pub classifications: Vec<PhotoClassification>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub ocr_text: Option<String>,
    #[serde(default)]
    pub faces: Vec<FaceObservation>,
}

pub trait PhotoService: Send + Sync {
    fn metadata(&self, path: &str) -> Result<PhotoMetadata, AppError>;
    fn folder_cover(&self, directory: &str) -> Result<Option<PhotoCover>, AppError>;
}

pub trait PhotoAnalysisService: Send + Sync {
    fn analyze(&self, path: &str) -> Result<PhotoAnalysis, AppError>;
}

/// 照片 AI 分析统计：用于设置页展示分析覆盖情况与失败次数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoAnalysisStats {
    pub analyzed_count: u32,
    pub tagged_count: u32,
    pub ocr_count: u32,
    pub face_count: u32,
    pub failed_count: u32,
    pub last_analyzed_at_ms: Option<i64>,
}

/// 照片 AI 分析结果的持久化存储：按文件路径保存标签、分类、OCR 与人脸观测。
pub trait PhotoAnalysisStore: Send + Sync {
    fn save_analysis(&self, analysis: &PhotoAnalysis) -> Result<(), AppError>;
    /// 保存分析结果并记录对应文件的 mtime/大小，用于判断文件变化后是否需要重新分析。
    fn save_analysis_with_source(
        &self,
        analysis: &PhotoAnalysis,
        _mtime_ms: i64,
        _size: i64,
    ) -> Result<(), AppError> {
        self.save_analysis(analysis)
    }
    fn analysis_for(&self, path: &str) -> Result<Option<PhotoAnalysis>, AppError>;
    /// 返回分析结果对应的文件 mtime 与大小；未知时返回 `None`。
    fn analysis_source(&self, path: &str) -> Result<Option<(i64, i64)>, AppError> {
        let _ = path;
        Ok(None)
    }
    fn delete_analysis(&self, path: &str) -> Result<(), AppError>;
    fn record_failure(&self, path: &str, message: &str) -> Result<(), AppError> {
        let _ = (path, message);
        Ok(())
    }
    fn stats(&self) -> Result<PhotoAnalysisStats, AppError> {
        Ok(PhotoAnalysisStats::default())
    }
}

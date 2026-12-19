//! 照片 AI 分析：通过 macOS Vision 做场景分类、OCR 与人脸框/特征向量观测。

use std::path::Path;

use contracts::{
    AppError, ErrorCode, FaceObservation, PhotoAnalysis, PhotoAnalysisService, PhotoClassification,
};
use serde::Deserialize;

const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "tiff", "tif", "bmp",
];

pub struct VisionPhotoAnalyzer;

impl VisionPhotoAnalyzer {
    pub fn new() -> Self {
        Self
    }
}

impl Default for VisionPhotoAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeAnalysis {
    #[serde(default)]
    classifications: Vec<NativeClassification>,
    #[serde(default)]
    texts: Vec<NativeText>,
    #[serde(default)]
    faces: Vec<NativeFace>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeClassification {
    identifier: String,
    confidence: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeText {
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeFace {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    #[serde(default)]
    feature_print: Option<String>,
}

impl PhotoAnalysisService for VisionPhotoAnalyzer {
    fn analyze(&self, path: &str) -> Result<PhotoAnalysis, AppError> {
        let input = Path::new(path);
        if !input.is_file() {
            return Err(AppError::new(ErrorCode::NotFound, "图片文件不存在"));
        }
        let extension = input
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !IMAGE_EXTS.contains(&extension.as_str()) {
            return Err(AppError::new(
                ErrorCode::Unsupported,
                format!("不支持的图片格式: {extension}"),
            ));
        }
        let json = analyze_native(path)?;
        let native: NativeAnalysis = serde_json::from_str(&json).map_err(|e| {
            AppError::new(ErrorCode::Internal, format!("解析 Vision 结果失败: {e}"))
        })?;
        Ok(build_analysis(path, native))
    }
}

fn build_analysis(path: &str, native: NativeAnalysis) -> PhotoAnalysis {
    let mut classifications: Vec<PhotoClassification> = native
        .classifications
        .into_iter()
        .filter(|item| !item.identifier.is_empty())
        .map(|item| {
            let (tag_type, display_name) = map_classifier(&item.identifier);
            PhotoClassification {
                identifier: item.identifier,
                display_name,
                tag_type: tag_type.to_string(),
                confidence: item.confidence,
            }
        })
        .collect();
    classifications.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut tags = Vec::new();
    for item in &classifications {
        if !tags.iter().any(|tag| tag == &item.display_name) {
            tags.push(item.display_name.clone());
        }
    }
    let lines: Vec<String> = native
        .texts
        .into_iter()
        .filter(|item| !item.text.trim().is_empty())
        .map(|item| item.text.trim().to_string())
        .collect();
    let ocr_text = (!lines.is_empty()).then(|| lines.join("\n"));
    let faces = native
        .faces
        .into_iter()
        .map(|face| FaceObservation {
            x: face.x,
            y: face.y,
            width: face.width,
            height: face.height,
            feature_print: face.feature_print,
        })
        .collect();
    PhotoAnalysis {
        path: path.to_string(),
        classifications,
        tags,
        ocr_text,
        faces,
    }
}

/// 图片分析标签映射。
pub fn map_classifier(identifier: &str) -> (&'static str, String) {
    let lower = identifier.to_ascii_lowercase();
    let (tag_type, display) = match lower.as_str() {
        "animal_cat" => ("animal", "猫"),
        "animal_dog" => ("animal", "狗"),
        "animal_bird" => ("animal", "鸟"),
        "animal_fish" => ("animal", "鱼"),
        "animal_horse" => ("animal", "马"),
        "animal_butterfly" => ("animal", "蝴蝶"),
        "animal_insect" => ("animal", "昆虫"),
        "animal_reptile" => ("animal", "爬行动物"),
        "animal_rabbit" => ("animal", "兔子"),
        "animal_bear" => ("animal", "熊"),
        "animal_cow" => ("animal", "牛"),
        "animal_sheep" => ("animal", "羊"),
        "animal_pig" => ("animal", "猪"),
        "animal_elephant" => ("animal", "大象"),
        "animal_lion" => ("animal", "狮子"),
        "animal_tiger" => ("animal", "老虎"),
        "animal_monkey" => ("animal", "猴子"),
        "animal_deer" => ("animal", "鹿"),
        "animal_penguin" => ("animal", "企鹅"),
        "outdoor_beach" => ("scene", "海滩"),
        "outdoor_mountain" => ("scene", "山脉"),
        "outdoor_forest" => ("scene", "森林"),
        "outdoor_city" => ("scene", "城市"),
        "outdoor_garden" => ("scene", "花园"),
        "outdoor_lake" => ("scene", "湖泊"),
        "outdoor_ocean" => ("scene", "海洋"),
        "outdoor_river" => ("scene", "河流"),
        "outdoor_snow" => ("scene", "雪景"),
        "outdoor_sunset" => ("scene", "日落"),
        "outdoor_sky" => ("scene", "天空"),
        "outdoor_field" => ("scene", "田野"),
        "outdoor_park" => ("scene", "公园"),
        "outdoor_street" => ("scene", "街道"),
        "outdoor_bridge" => ("scene", "桥梁"),
        "indoor_kitchen" => ("scene", "厨房"),
        "indoor_bedroom" => ("scene", "卧室"),
        "indoor_bathroom" => ("scene", "浴室"),
        "indoor_office" => ("scene", "办公室"),
        "indoor_restaurant" => ("scene", "餐厅"),
        "indoor_gym" => ("scene", "健身房"),
        "indoor_classroom" => ("scene", "教室"),
        "indoor_library" => ("scene", "图书馆"),
        "food" => ("object", "食物"),
        "food_cake" => ("object", "蛋糕"),
        "food_fruit" => ("object", "水果"),
        "food_vegetable" => ("object", "蔬菜"),
        "vehicle_car" => ("object", "汽车"),
        "vehicle_bicycle" => ("object", "自行车"),
        "vehicle_motorcycle" => ("object", "摩托车"),
        "vehicle_bus" => ("object", "公共汽车"),
        "vehicle_train" => ("object", "火车"),
        "vehicle_airplane" => ("object", "飞机"),
        "vehicle_boat" => ("object", "船"),
        "flower" => ("object", "花朵"),
        "plant" => ("object", "植物"),
        "tree" => ("object", "树木"),
        "document" => ("object", "文档"),
        "document_receipt" => ("object", "收据"),
        "document_letter" => ("object", "信件"),
        "screenshot" => ("object", "截图"),
        "book" => ("object", "书籍"),
        "building" => ("object", "建筑"),
        "toy" => ("object", "玩具"),
        "furniture" => ("object", "家具"),
        "electronic" => ("object", "电子产品"),
        "clothing" => ("object", "服装"),
        "sports" => ("object", "运动"),
        "music" => ("object", "音乐"),
        "art" => ("object", "艺术"),
        _ => return ("object", identifier.replace('_', " ")),
    };
    (tag_type, display.to_string())
}

#[cfg(target_os = "macos")]
fn analyze_native(path: &str) -> Result<String, AppError> {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    extern "C" {
        fn me_vision_free_string(value: *mut c_char);
        fn me_vision_analyze(path: *const c_char, out_error: *mut *mut c_char) -> *mut c_char;
    }
    fn take(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let value = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { me_vision_free_string(ptr) };
        Some(value)
    }
    let c_path = CString::new(path)
        .map_err(|_| AppError::new(ErrorCode::InvalidPath, "路径包含无效字符"))?;
    let mut error = std::ptr::null_mut();
    let result = unsafe { me_vision_analyze(c_path.as_ptr(), &mut error) };
    let message = take(error);
    match take(result) {
        Some(json) => Ok(json),
        None => Err(AppError::new(
            ErrorCode::Io,
            message.unwrap_or_else(|| "Vision 分析失败".to_string()),
        )),
    }
}

#[cfg(not(target_os = "macos"))]
fn analyze_native(_path: &str) -> Result<String, AppError> {
    Err(AppError::new(
        ErrorCode::Unsupported,
        "仅 macOS 支持 Vision 图片分析",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_known_and_unknown_classifiers() {
        assert_eq!(map_classifier("animal_cat"), ("animal", "猫".to_string()));
        assert_eq!(
            map_classifier("outdoor_mountain"),
            ("scene", "山脉".to_string())
        );
        assert_eq!(
            map_classifier("custom_thing"),
            ("object", "custom thing".to_string())
        );
    }

    #[test]
    fn builds_sorted_tags_and_ocr_text() {
        let native = NativeAnalysis {
            classifications: vec![
                NativeClassification {
                    identifier: "custom_thing".into(),
                    confidence: 0.4,
                },
                NativeClassification {
                    identifier: "animal_cat".into(),
                    confidence: 0.9,
                },
            ],
            texts: vec![
                NativeText {
                    text: " hello ".into(),
                },
                NativeText { text: " ".into() },
            ],
            faces: vec![NativeFace {
                x: 0.1,
                y: 0.2,
                width: 0.3,
                height: 0.4,
                feature_print: Some("AAAA".into()),
            }],
        };
        let analysis = build_analysis("/tmp/a.png", native);
        assert_eq!(
            analysis.tags,
            vec!["猫".to_string(), "custom thing".to_string()]
        );
        assert_eq!(analysis.ocr_text.as_deref(), Some("hello"));
        assert_eq!(analysis.faces.len(), 1);
        assert_eq!(analysis.faces[0].feature_print.as_deref(), Some("AAAA"));
    }
}

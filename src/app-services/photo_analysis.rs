//! 照片 AI 分析流程：设置开关检查、失败记录、来源时间戳保存与搜索重建索引。

use contracts::{
    AppError, ErrorCode, PhotoAnalysis, PhotoAnalysisService, PhotoAnalysisStore, SearchIndex,
    SettingsStore,
};

pub fn ai_analysis_enabled(settings: &dyn SettingsStore) -> Result<bool, AppError> {
    Ok(settings
        .get_setting("ai_analysis_enabled")?
        .is_some_and(|value| value.eq_ignore_ascii_case("true")))
}

fn photo_source_stamp(path: &str) -> (i64, i64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as i64);
    (mtime_ms, meta.len() as i64)
}

pub fn analyze_photo(
    settings: &dyn SettingsStore,
    analyzer: &dyn PhotoAnalysisService,
    store: &dyn PhotoAnalysisStore,
    search: &dyn SearchIndex,
    path: &str,
) -> Result<PhotoAnalysis, AppError> {
    if !ai_analysis_enabled(settings)? {
        return Err(AppError::new(
            ErrorCode::Unsupported,
            "AI 分析已在设置中关闭",
        ));
    }
    let analysis = match analyzer.analyze(path) {
        Ok(analysis) => analysis,
        Err(err) => {
            let _ = store.record_failure(path, &err.message);
            return Err(err);
        }
    };
    let (mtime_ms, size) = photo_source_stamp(path);
    store.save_analysis_with_source(&analysis, mtime_ms, size)?;
    search.reindex_path(path)?;
    Ok(analysis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::{
        PhotoAnalysis, PhotoAnalysisService, PhotoAnalysisStore, PhotoClassification, SearchIndex,
        SearchRequest, SearchStatus,
    };
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct CountingAnalyzer {
        calls: AtomicUsize,
        result: Result<PhotoAnalysis, AppError>,
    }

    impl PhotoAnalysisService for CountingAnalyzer {
        fn analyze(&self, _path: &str) -> Result<PhotoAnalysis, AppError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.result.clone()
        }
    }

    fn photo_analysis(path: &str) -> PhotoAnalysis {
        PhotoAnalysis {
            path: path.to_owned(),
            classifications: vec![PhotoClassification {
                identifier: "animal_cat".into(),
                display_name: "猫".into(),
                tag_type: "animal".into(),
                confidence: 0.9,
            }],
            tags: vec!["猫".into()],
            ocr_text: Some("holiday receipt".into()),
            faces: Vec::new(),
        }
    }

    fn temp_photo() -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!(
            "finder-rust-ai-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("photo.png");
        std::fs::write(&path, b"fake image").unwrap();
        let text = path.to_string_lossy().into_owned();
        (dir, text)
    }

    #[test]
    fn ai_analysis_defaults_to_disabled() {
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        let store = tags::SqliteTags::open_in_memory().unwrap();
        let search = search::SqliteSearch::open_in_memory().unwrap();
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Ok(photo_analysis("/tmp/not-used.png")),
        };
        let err =
            analyze_photo(&settings, &analyzer, &store, &search, "/tmp/not-used.png").unwrap_err();
        assert_eq!(err.code, ErrorCode::Unsupported);
        assert_eq!(analyzer.calls.load(Ordering::SeqCst), 0);
        assert_eq!(search.status().unwrap().indexed, 0);
    }

    #[test]
    fn disabled_ai_setting_skips_analysis_store_and_index() {
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        settings
            .set_setting("ai_analysis_enabled", "false")
            .unwrap();
        let store = tags::SqliteTags::open_in_memory().unwrap();
        let search = search::SqliteSearch::open_in_memory().unwrap();
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Ok(photo_analysis("/tmp/not-used.png")),
        };
        let err =
            analyze_photo(&settings, &analyzer, &store, &search, "/tmp/not-used.png").unwrap_err();
        assert_eq!(err.code, ErrorCode::Unsupported);
        assert_eq!(analyzer.calls.load(Ordering::SeqCst), 0);
        assert!(store.analysis_for("/tmp/not-used.png").unwrap().is_none());
        assert_eq!(search.status().unwrap().indexed, 0);
    }

    #[test]
    fn enabled_analysis_persists_and_updates_search_index() {
        let (dir, path) = temp_photo();
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        settings.set_setting("ai_analysis_enabled", "true").unwrap();
        let store = Arc::new(tags::SqliteTags::open_in_memory().unwrap());
        let store_trait: Arc<dyn PhotoAnalysisStore> = store.clone();
        let search = search::SqliteSearch::open_in_memory()
            .unwrap()
            .with_photo_analysis(store_trait);
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Ok(photo_analysis(&path)),
        };
        let analysis = analyze_photo(&settings, &analyzer, store.as_ref(), &search, &path).unwrap();
        assert_eq!(analyzer.calls.load(Ordering::SeqCst), 1);
        assert_eq!(analysis.path, path);
        assert_eq!(store.analysis_for(&path).unwrap(), Some(analysis));
        let stats = store.stats().unwrap();
        assert_eq!(stats.analyzed_count, 1);
        assert_eq!(stats.tagged_count, 1);
        assert_eq!(stats.ocr_count, 1);
        assert_eq!(stats.failed_count, 0);
        assert!(stats.last_analyzed_at_ms.is_some());

        let by_tag = search
            .search(&SearchRequest {
                query: "猫".into(),
                root: None,
                limit: None,
                options: None,
            })
            .unwrap();
        assert_eq!(by_tag.len(), 1);
        let by_ocr = search
            .search(&SearchRequest {
                query: "holiday".into(),
                root: None,
                limit: None,
                options: None,
            })
            .unwrap();
        assert_eq!(by_ocr.len(), 1);
        let status: SearchStatus = search.status().unwrap();
        assert_eq!(status.indexed, 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn failed_analysis_is_counted_without_persisting_result() {
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        settings.set_setting("ai_analysis_enabled", "true").unwrap();
        let store = tags::SqliteTags::open_in_memory().unwrap();
        let search = search::SqliteSearch::open_in_memory().unwrap();
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Err(AppError::new(ErrorCode::Io, "vision failed")),
        };
        assert!(analyze_photo(&settings, &analyzer, &store, &search, "/tmp/bad.png").is_err());
        assert!(store.analysis_for("/tmp/bad.png").unwrap().is_none());
        let stats = store.stats().unwrap();
        assert_eq!(stats.analyzed_count, 0);
        assert_eq!(stats.failed_count, 1);
    }
}

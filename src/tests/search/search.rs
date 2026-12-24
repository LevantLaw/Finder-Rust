use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{
    AppError, ErrorCode, FaceObservation, PhotoAnalysis, PhotoAnalysisService, PhotoAnalysisStats,
    PhotoAnalysisStore, PhotoClassification, SearchIndex, SearchRequest, SettingsStore,
};
use search::SqliteSearch;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("search-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn request(query: &str) -> SearchRequest {
    SearchRequest {
        query: query.to_owned(),
        root: None,
        limit: None,
        options: None,
    }
}

#[test]
fn indexes_files_and_searches_name_and_content() {
    let root = TempDir::new("basic");
    fs::write(root.path().join("notes.txt"), "hello rust world").unwrap();
    fs::write(root.path().join("计划.md"), "项目计划内容").unwrap();
    fs::write(root.path().join("blob.bin"), [0u8, 1, 2]).unwrap();
    fs::create_dir(root.path().join("sub")).unwrap();
    fs::write(root.path().join("sub/deep.txt"), "deep rust note").unwrap();

    let index = SqliteSearch::open_in_memory().unwrap();
    let status = index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(status.indexed, 4);
    assert_eq!(status.roots.len(), 1);

    let hits = index.search(&request("rust")).unwrap();
    let names: Vec<_> = hits.iter().map(|h| h.name.as_str()).collect();
    assert!(names.contains(&"notes.txt") && names.contains(&"deep.txt"));
    assert!(hits
        .iter()
        .any(|h| h.snippet.as_deref().is_some_and(|s| s.contains("[rust]"))));

    let hits = index.search(&request("项目")).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "计划.md");

    assert!(index.search(&request("   ")).unwrap().is_empty());
}

#[test]
fn root_filter_and_limit_apply() {
    let root = TempDir::new("filter");
    fs::create_dir(root.path().join("sub")).unwrap();
    fs::write(root.path().join("top.txt"), "alpha").unwrap();
    fs::write(root.path().join("sub/inner.txt"), "alpha").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();

    let sub = root.path().join("sub");
    let hits = index
        .search(&SearchRequest {
            query: "alpha".into(),
            root: Some(sub.to_string_lossy().into_owned()),
            limit: Some(10),
            options: None,
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "inner.txt");

    let limited = index
        .search(&SearchRequest {
            query: "alpha".into(),
            root: None,
            limit: Some(1),
            options: None,
        })
        .unwrap();
    assert_eq!(limited.len(), 1);
}

#[test]
fn incremental_reindex_picks_up_changes_and_skips_unchanged() {
    let root = TempDir::new("incremental");
    let file = root.path().join("doc.txt");
    fs::write(&file, "first version").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(index.search(&request("first")).unwrap().len(), 1);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&file, "second version").unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert!(index.search(&request("first")).unwrap().is_empty());
    assert_eq!(index.search(&request("second")).unwrap().len(), 1);
}

#[test]
fn index_persists_in_sqlite_file_and_can_be_cleared() {
    let root = TempDir::new("persist");
    fs::write(root.path().join("a.txt"), "persisted token").unwrap();
    let db_dir = TempDir::new("db");
    let db = db_dir.path().join("search.db");

    {
        let index = SqliteSearch::open(&db).unwrap();
        index
            .index_directory(root.path().to_str().unwrap())
            .unwrap();
    }
    let index = SqliteSearch::open(&db).unwrap();
    assert_eq!(index.status().unwrap().indexed, 1);
    assert_eq!(index.search(&request("persisted")).unwrap().len(), 1);

    index.clear().unwrap();
    assert_eq!(index.status().unwrap().indexed, 0);
    assert!(index.search(&request("persisted")).unwrap().is_empty());
}

fn build_pdf(content: &[u8], compress: bool) -> Vec<u8> {
    use std::io::Write;
    let (stream_bytes, filter) = if compress {
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(content).unwrap();
        (encoder.finish().unwrap(), " /Filter /FlateDecode")
    } else {
        (content.to_vec(), "")
    };
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Length ");
    pdf.extend_from_slice(stream_bytes.len().to_string().as_bytes());
    pdf.extend_from_slice(filter.as_bytes());
    pdf.extend_from_slice(b" >>\nstream\n");
    pdf.extend_from_slice(&stream_bytes);
    pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF\n");
    pdf
}

#[test]
fn pdf_text_is_extracted_and_searchable() {
    let root = TempDir::new("pdf");
    let content = b"BT /F1 12 Tf (Hello PDF Report) Tj ET BT [(Second) -20 (Line)] TJ ET";
    fs::write(root.path().join("plain.pdf"), build_pdf(content, false)).unwrap();
    fs::write(root.path().join("packed.pdf"), build_pdf(content, true)).unwrap();
    fs::write(root.path().join("junk.pdf"), b"not a pdf").unwrap();

    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();

    let hits = index.search(&request("Report")).unwrap();
    assert_eq!(hits.len(), 2);
    let hits = index.search(&request("Second")).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().any(|h| h
        .snippet
        .as_deref()
        .is_some_and(|s| s.contains("SecondLine"))));
}

struct FakeOcr;

impl search::OcrEngine for FakeOcr {
    fn recognize(&self, path: &Path) -> String {
        format!("recognized {}", path.file_name().unwrap().to_string_lossy())
    }
}

#[test]
fn image_ocr_engine_text_is_indexed() {
    let root = TempDir::new("ocr");
    fs::write(root.path().join("scan.png"), b"fake image bytes").unwrap();
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_ocr(std::sync::Arc::new(FakeOcr));
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();

    let hits = index.search(&request("recognized")).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "scan.png");
}

#[test]
fn advanced_syntax_filters_and_pinyin() {
    let root = TempDir::new("syntax");
    fs::create_dir(root.path().join("projects")).unwrap();
    fs::write(root.path().join("projects/合同2026.pdf"), b"not a real pdf").unwrap();
    fs::write(
        root.path().join("projects/my report.txt"),
        "quarterly summary",
    )
    .unwrap();
    fs::write(root.path().join("projects/other.md"), "nothing").unwrap();

    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();

    // ext: 过滤
    let pdfs = index.search(&request("ext:pdf")).unwrap();
    assert_eq!(pdfs.len(), 1);
    assert_eq!(pdfs[0].name, "合同2026.pdf");

    // path: 过滤 + 引号短语
    let hits = index
        .search(&request("path:projects \"my report\""))
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "my report.txt");

    // 拼音首字母（合同 -> HT）
    let hits = index.search(&request("ht2026")).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "合同2026.pdf");

    // 关闭拼音后不再命中
    let hits = index
        .search(&SearchRequest {
            query: "ht2026".into(),
            root: None,
            limit: None,
            options: Some(contracts::SearchOptions {
                use_pinyin: false,
                ..Default::default()
            }),
        })
        .unwrap();
    assert!(hits.is_empty());
}

#[test]
fn content_search_can_be_disabled() {
    let root = TempDir::new("content-toggle");
    fs::write(root.path().join("doc.txt"), "hidden token").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(index.search(&request("hidden")).unwrap().len(), 1);
    let hits = index
        .search(&SearchRequest {
            query: "hidden".into(),
            root: None,
            limit: None,
            options: Some(contracts::SearchOptions {
                search_content: false,
                ..Default::default()
            }),
        })
        .unwrap();
    assert!(hits.is_empty());
}

#[test]
fn rescan_removes_deleted_files() {
    let root = TempDir::new("delete");
    let file = root.path().join("gone.txt");
    fs::write(&file, "temporary token").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(index.search(&request("temporary")).unwrap().len(), 1);
    fs::remove_file(&file).unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert!(index.search(&request("temporary")).unwrap().is_empty());
    assert_eq!(index.status().unwrap().indexed, 0);
}

#[test]
fn docx_content_is_extracted() {
    use std::io::Write;
    let root = TempDir::new("docx");
    let path = root.path().join("report.docx");
    let file = fs::File::create(&path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("word/document.xml", options).unwrap();
    writer
        .write_all(
            br#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t>Annual Budget Plan</w:t></w:r></w:p></w:body></w:document>"#,
        )
        .unwrap();
    writer.finish().unwrap();

    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    let hits = index.search(&request("budget")).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "report.docx");
}

#[test]
fn stream_indexes_unindexed_root_and_emits_final_snapshot() {
    let root = TempDir::new("stream");
    fs::write(root.path().join("alpha.txt"), "streaming alpha").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    let mut events = Vec::new();
    index
        .search_stream(
            &SearchRequest {
                query: "alpha".into(),
                root: Some(root.path().to_string_lossy().into_owned()),
                limit: None,
                options: None,
            },
            "req-1",
            &mut |event| events.push(event),
        )
        .unwrap();
    assert!(!events.is_empty());
    let last = events.last().unwrap();
    assert!(last.done);
    assert_eq!(last.hits.len(), 1);
    assert!(!last.status.scanning);
}

#[test]
fn stream_limit_defaults_to_500() {
    let root = TempDir::new("stream-limit");
    for i in 0..510 {
        fs::write(root.path().join(format!("item-{i:03}.txt")), "common").unwrap();
    }
    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    let mut events = Vec::new();
    index
        .search_stream(
            &SearchRequest {
                query: "item".into(),
                root: None,
                limit: None,
                options: None,
            },
            "req-2",
            &mut |event| events.push(event),
        )
        .unwrap();
    let last = events.last().unwrap();
    assert_eq!(last.hits.len(), 500);
    assert!(last.has_more);
}

#[test]
fn stream_rescans_when_directory_changed() {
    let root = TempDir::new("stream-change");
    fs::write(root.path().join("first.txt"), "initial token").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    let req = SearchRequest {
        query: "fresh".into(),
        root: Some(root.path().to_string_lossy().into_owned()),
        limit: None,
        options: None,
    };
    let mut events = Vec::new();
    index
        .search_stream(&req, "req-a", &mut |event| events.push(event))
        .unwrap();
    assert!(events.last().unwrap().hits.is_empty());

    fs::write(root.path().join("second.txt"), "fresh content").unwrap();
    let mut found = false;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut events = Vec::new();
        index
            .search_stream(&req, "req-b", &mut |event| events.push(event))
            .unwrap();
        if !events.last().unwrap().hits.is_empty() {
            found = true;
            break;
        }
    }
    assert!(found, "stream did not pick up new file after watcher event");
}

#[test]
fn watcher_updates_index_after_new_file() {
    let root = TempDir::new("watch");
    fs::write(root.path().join("first.txt"), "initial").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert!(index.search(&request("watched")).unwrap().is_empty());
    fs::write(root.path().join("second.txt"), "watched content").unwrap();
    let mut found = false;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !index.search(&request("watched")).unwrap().is_empty() {
            found = true;
            break;
        }
    }
    assert!(found, "watcher did not pick up new file in time");
}

#[derive(Default)]
struct MemoryAnalysisStore {
    items: std::sync::Mutex<std::collections::HashMap<String, PhotoAnalysis>>,
    sources: std::sync::Mutex<std::collections::HashMap<String, (i64, i64)>>,
    failures: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

impl PhotoAnalysisStore for MemoryAnalysisStore {
    fn save_analysis(&self, analysis: &PhotoAnalysis) -> Result<(), AppError> {
        self.save_analysis_with_source(analysis, 0, 0)
    }

    fn save_analysis_with_source(
        &self,
        analysis: &PhotoAnalysis,
        mtime_ms: i64,
        size: i64,
    ) -> Result<(), AppError> {
        self.items
            .lock()
            .unwrap()
            .insert(analysis.path.clone(), analysis.clone());
        self.sources
            .lock()
            .unwrap()
            .insert(analysis.path.clone(), (mtime_ms, size));
        self.failures.lock().unwrap().remove(&analysis.path);
        Ok(())
    }

    fn analysis_for(&self, path: &str) -> Result<Option<PhotoAnalysis>, AppError> {
        Ok(self.items.lock().unwrap().get(path).cloned())
    }

    fn analysis_source(&self, path: &str) -> Result<Option<(i64, i64)>, AppError> {
        Ok(self.sources.lock().unwrap().get(path).copied())
    }

    fn delete_analysis(&self, path: &str) -> Result<(), AppError> {
        self.items.lock().unwrap().remove(path);
        self.sources.lock().unwrap().remove(path);
        self.failures.lock().unwrap().remove(path);
        Ok(())
    }

    fn record_failure(&self, path: &str, message: &str) -> Result<(), AppError> {
        self.failures
            .lock()
            .unwrap()
            .insert(path.to_owned(), message.to_owned());
        Ok(())
    }

    fn stats(&self) -> Result<PhotoAnalysisStats, AppError> {
        let items = self.items.lock().unwrap();
        Ok(PhotoAnalysisStats {
            analyzed_count: items.len() as u32,
            tagged_count: items.values().filter(|a| !a.tags.is_empty()).count() as u32,
            ocr_count: items
                .values()
                .filter(|a| a.ocr_text.as_deref().is_some_and(|t| !t.trim().is_empty()))
                .count() as u32,
            face_count: items.values().filter(|a| !a.faces.is_empty()).count() as u32,
            failed_count: self.failures.lock().unwrap().len() as u32,
            last_analyzed_at_ms: (!items.is_empty()).then_some(1),
        })
    }
}

fn sample_photo_analysis(path: &str) -> PhotoAnalysis {
    PhotoAnalysis {
        path: path.to_owned(),
        classifications: vec![PhotoClassification {
            identifier: "animal_cat".into(),
            display_name: "猫".into(),
            tag_type: "animal".into(),
            confidence: 0.9,
        }],
        tags: vec!["猫".into()],
        ocr_text: Some("海边日落 birthday".into()),
        faces: vec![FaceObservation {
            x: 0.1,
            y: 0.2,
            width: 0.3,
            height: 0.4,
            feature_print: None,
        }],
    }
}

#[test]
fn reindex_path_exposes_ai_tags_and_ocr_to_search() {
    let root = TempDir::new("photo-ai");
    let photo = root.path().join("IMG_0001.png");
    fs::write(&photo, b"fake image bytes").unwrap();
    let store = std::sync::Arc::new(MemoryAnalysisStore::default());
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_photo_analysis(store.clone());
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert!(index.search(&request("海边")).unwrap().is_empty());

    let path = photo.to_string_lossy().into_owned();
    store.save_analysis(&sample_photo_analysis(&path)).unwrap();
    index.reindex_path(&path).unwrap();

    let by_tag = index.search(&request("猫")).unwrap();
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].name, "IMG_0001.png");
    assert_eq!(index.search(&request("海边")).unwrap().len(), 1);
    assert_eq!(index.search(&request("birthday")).unwrap().len(), 1);
    assert_eq!(index.search(&request("animal_cat")).unwrap().len(), 1);
}

#[test]
fn directory_scan_includes_persisted_ai_analysis() {
    let root = TempDir::new("photo-ai-scan");
    let photo = root.path().join("scene.png");
    fs::write(&photo, b"fake image bytes").unwrap();
    let store = std::sync::Arc::new(MemoryAnalysisStore::default());
    store
        .save_analysis(&sample_photo_analysis(&photo.to_string_lossy()))
        .unwrap();
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_photo_analysis(store);
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    let hits = index.search(&request("海边")).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "scene.png");
}

struct TestSettings {
    ai: Option<String>,
}

impl SettingsStore for TestSettings {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        if key == "ai_analysis_enabled" {
            Ok(self.ai.clone())
        } else {
            Ok(None)
        }
    }
    fn set_setting(&self, _key: &str, _value: &str) -> Result<(), AppError> {
        Ok(())
    }
    fn get_directory_preferences(&self, _path: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
    fn save_directory_preferences(&self, _path: &str, _json: &str) -> Result<(), AppError> {
        Ok(())
    }
    fn remove_directory_preferences(&self, _path: &str) -> Result<(), AppError> {
        Ok(())
    }
}

struct FakePhotoAnalyzer {
    calls: std::sync::atomic::AtomicUsize,
    tag: std::sync::Mutex<String>,
    ocr: std::sync::Mutex<String>,
    fail: std::sync::atomic::AtomicBool,
}

impl FakePhotoAnalyzer {
    fn new(tag: &str, ocr: &str) -> Self {
        Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            tag: std::sync::Mutex::new(tag.to_owned()),
            ocr: std::sync::Mutex::new(ocr.to_owned()),
            fail: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn set_result(&self, tag: &str, ocr: &str) {
        *self.tag.lock().unwrap() = tag.to_owned();
        *self.ocr.lock().unwrap() = ocr.to_owned();
    }
}

impl PhotoAnalysisService for FakePhotoAnalyzer {
    fn analyze(&self, path: &str) -> Result<PhotoAnalysis, AppError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(AppError::new(ErrorCode::Io, "vision failed"));
        }
        let tag = self.tag.lock().unwrap().clone();
        let ocr = self.ocr.lock().unwrap().clone();
        Ok(PhotoAnalysis {
            path: path.to_owned(),
            classifications: vec![PhotoClassification {
                identifier: "animal_cat".into(),
                display_name: tag.clone(),
                tag_type: "animal".into(),
                confidence: 0.9,
            }],
            tags: vec![tag],
            ocr_text: Some(ocr),
            faces: Vec::new(),
        })
    }
}

#[test]
fn auto_analysis_defaults_on_and_respects_setting() {
    // 没保存过设置时按开启处理，扫描图片会自动分析并写入索引。
    let root = TempDir::new("auto-ai-default");
    let photo = root.path().join("photo.png");
    fs::write(&photo, b"fake image").unwrap();
    let store = std::sync::Arc::new(MemoryAnalysisStore::default());
    let analyzer = std::sync::Arc::new(FakePhotoAnalyzer::new("猫", "secret text"));
    let settings = std::sync::Arc::new(TestSettings { ai: None });
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_photo_analysis(store.clone())
        .with_photo_analyzer(analyzer.clone(), settings);
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 1);
    assert!(store
        .analysis_for(&photo.to_string_lossy())
        .unwrap()
        .is_some());
    assert_eq!(index.search(&request("secret")).unwrap().len(), 1);
}

#[test]
fn auto_analysis_off_when_setting_disabled() {
    let root = TempDir::new("auto-ai-off");
    let photo = root.path().join("photo.png");
    fs::write(&photo, b"fake image").unwrap();
    let store = std::sync::Arc::new(MemoryAnalysisStore::default());
    let analyzer = std::sync::Arc::new(FakePhotoAnalyzer::new("猫", "secret text"));
    let settings = std::sync::Arc::new(TestSettings {
        ai: Some("false".into()),
    });
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_photo_analysis(store.clone())
        .with_photo_analyzer(analyzer.clone(), settings);
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 0);
    assert!(store
        .analysis_for(&photo.to_string_lossy())
        .unwrap()
        .is_none());
    assert!(index.search(&request("secret")).unwrap().is_empty());
}

#[test]
fn auto_analysis_indexes_and_reanalyzes_changed_images() {
    let root = TempDir::new("auto-ai-on");
    let photo = root.path().join("photo.png");
    fs::write(&photo, b"first image bytes").unwrap();
    let store = std::sync::Arc::new(MemoryAnalysisStore::default());
    let analyzer = std::sync::Arc::new(FakePhotoAnalyzer::new("猫", "firstocr"));
    let settings = std::sync::Arc::new(TestSettings {
        ai: Some("true".into()),
    });
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_photo_analysis(store.clone())
        .with_photo_analyzer(analyzer.clone(), settings);
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 1);
    assert_eq!(index.search(&request("猫")).unwrap().len(), 1);
    assert_eq!(index.search(&request("firstocr")).unwrap().len(), 1);

    // 文件未变时重新扫描不会重复分析。
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 1);

    // 文件内容变化后重新扫描应重新分析并替换先前结果。
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&photo, b"second image bytes changed").unwrap();
    analyzer.set_result("狗", "secondocr");
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 2);
    assert!(index.search(&request("firstocr")).unwrap().is_empty());
    assert_eq!(index.search(&request("狗")).unwrap().len(), 1);
    assert_eq!(index.search(&request("secondocr")).unwrap().len(), 1);
    let stored = store
        .analysis_for(&photo.to_string_lossy())
        .unwrap()
        .unwrap();
    assert_eq!(stored.tags, vec!["狗".to_string()]);
}

#[test]
fn failed_auto_analysis_records_failure_and_removes_stale_result() {
    let root = TempDir::new("auto-ai-fail");
    let photo = root.path().join("photo.png");
    fs::write(&photo, b"first image bytes").unwrap();
    let store = std::sync::Arc::new(MemoryAnalysisStore::default());
    let analyzer = std::sync::Arc::new(FakePhotoAnalyzer::new("猫", "firstocr"));
    let settings = std::sync::Arc::new(TestSettings {
        ai: Some("true".into()),
    });
    let index = SqliteSearch::open_in_memory()
        .unwrap()
        .with_photo_analysis(store.clone())
        .with_photo_analyzer(analyzer.clone(), settings);
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 1);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&photo, b"changed image bytes").unwrap();
    analyzer
        .fail
        .store(true, std::sync::atomic::Ordering::SeqCst);
    index
        .index_directory(root.path().to_str().unwrap())
        .unwrap();
    assert_eq!(analyzer.calls(), 2);
    assert!(store
        .analysis_for(&photo.to_string_lossy())
        .unwrap()
        .is_none());
    assert_eq!(store.stats().unwrap().failed_count, 1);
    assert!(index.search(&request("firstocr")).unwrap().is_empty());
}

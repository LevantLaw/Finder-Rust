//! 本地搜索索引：SQLite + FTS5（trigram，折叠大写键）+ 拼音首字母 + 内容索引。
//!
//! - 扫描按 mtime/大小增量跳过未变文件，并用 `scan_id` 清理已删除项；
//! - 索引过的目录通过 `notify`（macOS 上为 FSEvents）监听，120ms 防抖后增量更新；
//! - 查询支持 `ext:`、`path:`、引号短语、拼音首字母与内容匹配；
//! - 流式搜索在目录补全过程中持续返回快照，结果上限 500 条。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, UNIX_EPOCH};

use contracts::{
    AppError, ErrorCode, PhotoAnalysisService, PhotoAnalysisStore, SearchHit, SearchIndex,
    SearchOptions, SearchRequest, SearchStatus, SearchStreamEvent, SettingsStore,
};
use notify::{Config, PollWatcher, RecursiveMode, Watcher};

use crate::query::SearchQuery;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

pub mod content;
pub mod ocr;
pub mod pdf;
pub mod query;

pub use ocr::{OcrEngine, VisionOcr};

const DEFAULT_LIMIT: u32 = 500;
const MAX_LIMIT: u32 = 500;
const WATCH_DEBOUNCE_MS: u64 = 120;
const STREAM_PROGRESS_MS: u64 = 120;
const SCAN_BATCH: usize = 64;

const SCHEMA_SQL: &str = "
    CREATE TABLE IF NOT EXISTS search_documents (
        path TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        parent_path TEXT NOT NULL DEFAULT '',
        extension TEXT NOT NULL DEFAULT '',
        name_key TEXT NOT NULL DEFAULT '',
        initials_key TEXT NOT NULL DEFAULT '',
        parent_key TEXT NOT NULL DEFAULT '',
        extension_key TEXT NOT NULL DEFAULT '',
        content TEXT NOT NULL DEFAULT '',
        content_key TEXT NOT NULL DEFAULT '',
        mtime_ms INTEGER NOT NULL DEFAULT 0,
        size INTEGER NOT NULL DEFAULT 0,
        is_directory INTEGER NOT NULL DEFAULT 0,
        is_hidden INTEGER NOT NULL DEFAULT 0,
        scan_id INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE IF NOT EXISTS search_roots (root TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS search_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

const FTS_SQL: &str = "
    CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
        path UNINDEXED, name_key, initials_key, parent_key, content_key,
        tokenize = 'trigram case_sensitive 1'
    );
";

struct Inner {
    conn: Mutex<Connection>,
    fts_enabled: bool,
    ocr: OnceLock<Arc<dyn OcrEngine>>,
    photo_analysis: OnceLock<Arc<dyn PhotoAnalysisStore>>,
    photo_analyzer: OnceLock<Arc<dyn PhotoAnalysisService>>,
    settings: OnceLock<Arc<dyn SettingsStore>>,
    watchers: Mutex<HashMap<String, Box<dyn Watcher + Send>>>,
    cancelled: Mutex<HashSet<String>>,
    scanning: Mutex<HashSet<String>>,
    background_roots: Mutex<HashSet<String>>,
    watch_state: Mutex<HashMap<String, WatchState>>,
}

/// 某个目录监听根的事件计数：`events` 是监听回调收到的事件数，`applied` 是已应用的事件数。
/// 完整扫描过且 `applied == events` 时，说明索引与磁盘一致，可以直接跳过重扫。
#[derive(Default)]
struct WatchState {
    events: u64,
    applied: u64,
    complete: bool,
}

pub struct SqliteSearch {
    inner: Arc<Inner>,
}

impl SqliteSearch {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        // WAL 让写入不必等每批事务落盘，查询也不会被写入阻塞；同步级别用 NORMAL 兼顾速度与安全。
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
            .map_err(db_err)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, AppError> {
        Self::init(Connection::open_in_memory().map_err(db_err)?)
    }

    fn init(conn: Connection) -> Result<Self, AppError> {
        let fts_enabled = init_schema(&conn)?;
        Ok(Self {
            inner: Arc::new(Inner {
                conn: Mutex::new(conn),
                fts_enabled,
                ocr: OnceLock::new(),
                photo_analysis: OnceLock::new(),
                photo_analyzer: OnceLock::new(),
                settings: OnceLock::new(),
                watchers: Mutex::new(HashMap::new()),
                cancelled: Mutex::new(HashSet::new()),
                scanning: Mutex::new(HashSet::new()),
                background_roots: Mutex::new(HashSet::new()),
                watch_state: Mutex::new(HashMap::new()),
            }),
        })
    }

    /// 注入图片 OCR 引擎（例如 macOS Vision）；不注入时图片只按文件名索引。
    pub fn with_ocr(self, ocr: Arc<dyn OcrEngine>) -> Self {
        let _ = self.inner.ocr.set(ocr);
        self
    }

    /// 注入照片 AI 分析存储；索引图片时会把已保存的 AI 标签与 OCR 文字并入内容。
    pub fn with_photo_analysis(self, store: Arc<dyn PhotoAnalysisStore>) -> Self {
        let _ = self.inner.photo_analysis.set(store);
        self
    }

    /// 注入照片 AI 分析器与设置存储：开启 AI 分析时在扫描/监听索引阶段自动分析图片。
    pub fn with_photo_analyzer(
        self,
        analyzer: Arc<dyn PhotoAnalysisService>,
        settings: Arc<dyn SettingsStore>,
    ) -> Self {
        let _ = self.inner.photo_analyzer.set(analyzer);
        let _ = self.inner.settings.set(settings);
        self
    }
}

fn init_schema(conn: &Connection) -> Result<bool, AppError> {
    let doc_columns = table_columns(conn, "search_documents")?;
    let needs_rebuild = !doc_columns.is_empty() && !doc_columns.iter().any(|c| c == "parent_path");
    if needs_rebuild {
        // 已有索引是派生数据，结构升级时直接重建。
        conn.execute_batch(
            "DROP TABLE IF EXISTS search_documents;
             DROP TABLE IF EXISTS search_fts;
             DROP TABLE IF EXISTS search_roots;
             DROP TABLE IF EXISTS search_state;",
        )
        .map_err(schema_err)?;
    }
    conn.execute_batch(SCHEMA_SQL).map_err(schema_err)?;
    let fts_columns = table_columns(conn, "search_fts")?;
    let fts_valid = fts_columns
        == vec![
            "path".to_owned(),
            "name_key".to_owned(),
            "initials_key".to_owned(),
            "parent_key".to_owned(),
            "content_key".to_owned(),
        ];
    if !fts_columns.is_empty() && !fts_valid {
        conn.execute_batch("DROP TABLE IF EXISTS search_fts;")
            .map_err(schema_err)?;
    }
    let fts_enabled = match conn.execute_batch(FTS_SQL) {
        Ok(()) => true,
        Err(_) => {
            // 当前 SQLite 不支持 trigram 分词时退回纯 SQL 匹配（结果仍正确，只是少了 FTS 预筛）。
            let _ = conn.execute_batch("DROP TABLE IF EXISTS search_fts;");
            false
        }
    };
    if fts_enabled && (fts_columns.is_empty() || !fts_valid) {
        // 重建 FTS 候选表，保持与 search_documents 一致。
        conn.execute_batch(
            "INSERT INTO search_fts (path, name_key, initials_key, parent_key, content_key)
             SELECT path, name_key, initials_key, parent_key, content_key FROM search_documents;",
        )
        .map_err(schema_err)?;
    }
    Ok(fts_enabled)
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_err)?;
    let mut columns = Vec::new();
    for row in rows {
        columns.push(row.map_err(db_err)?);
    }
    Ok(columns)
}

fn db_err(err: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Internal, format!("search db: {err}"))
}

fn schema_err(err: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Internal, format!("init search db: {err}"))
}

fn normalize_root(root: &str) -> String {
    let trimmed = root.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn stat_file(path: &Path) -> Option<BasicMeta> {
    let meta = fs::symlink_metadata(path).ok()?;
    basic_meta(path, &meta)
}

/// 用已经读到的元数据构造文件信息，避免同一文件再 stat 一次。
fn basic_meta(path: &Path, meta: &fs::Metadata) -> Option<BasicMeta> {
    if !meta.is_file() {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().into_owned();
    if name.ends_with(".fkfinder-tmp") {
        return None;
    }
    let path_str = path.to_string_lossy().into_owned();
    let parent_path = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = content::extension_of(&name);
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    Some(BasicMeta {
        path: path.to_path_buf(),
        path_str,
        name,
        parent_path,
        extension,
        mtime_ms,
        size: meta.len() as i64,
    })
}

#[derive(Clone)]
struct BasicMeta {
    path: PathBuf,
    path_str: String,
    name: String,
    parent_path: String,
    extension: String,
    mtime_ms: i64,
    size: i64,
}

struct DocumentRow {
    path: String,
    name: String,
    parent_path: String,
    extension: String,
    name_key: String,
    initials_key: String,
    parent_key: String,
    extension_key: String,
    content: String,
    content_key: String,
    mtime_ms: i64,
    size: i64,
    scan_id: i64,
}

fn auto_analysis_enabled(inner: &Inner) -> bool {
    let Some(settings) = inner.settings.get() else {
        return false;
    };
    match settings.get_setting("ai_analysis_enabled") {
        Ok(None) => true,
        Ok(Some(value)) => !value.eq_ignore_ascii_case("false"),
        Err(_) => false,
    }
}

/// 图片需要自动分析时运行 Vision 分析并写入存储；返回是否更新了分析结果。
fn maybe_analyze_photo(inner: &Inner, basic: &BasicMeta) -> bool {
    if !content::is_image(&basic.name) || !auto_analysis_enabled(inner) {
        return false;
    }
    let (Some(analyzer), Some(store)) = (inner.photo_analyzer.get(), inner.photo_analysis.get())
    else {
        return false;
    };
    if let Ok(Some((mtime_ms, size))) = store.analysis_source(&basic.path_str) {
        if mtime_ms == basic.mtime_ms && size == basic.size {
            return false;
        }
    }
    match analyzer.analyze(&basic.path_str) {
        Ok(analysis) => store
            .save_analysis_with_source(&analysis, basic.mtime_ms, basic.size)
            .is_ok(),
        Err(err) => {
            // 文件已变化但重新分析失败时，移除过期结果并记录失败。
            let _ = store.delete_analysis(&basic.path_str);
            let _ = store.record_failure(&basic.path_str, &err.message);
            false
        }
    }
}

fn analysis_search_text(store: &dyn PhotoAnalysisStore, path: &str) -> String {
    let Ok(Some(analysis)) = store.analysis_for(path) else {
        return String::new();
    };
    let mut parts: Vec<String> = Vec::new();
    let mut push = |value: &str| {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !parts.iter().any(|part| part == trimmed) {
            parts.push(trimmed.to_owned());
        }
    };
    for tag in &analysis.tags {
        push(tag);
    }
    for classification in &analysis.classifications {
        push(&classification.display_name);
        push(&classification.identifier);
    }
    if let Some(ocr) = &analysis.ocr_text {
        push(ocr);
    }
    parts.join("\n")
}

fn build_row(inner: &Inner, basic: BasicMeta, scan_id: i64) -> DocumentRow {
    let mut content = content::extract_text(
        &basic.path,
        &basic.name,
        inner.ocr.get().map(|o| o.as_ref()),
    );
    if let Some(store) = inner.photo_analysis.get() {
        let extra = analysis_search_text(store.as_ref(), &basic.path_str);
        if !extra.is_empty() {
            if !content.is_empty() {
                content.push('\n');
            }
            content.push_str(&extra);
        }
    }
    let content_key = query::fold(&content);
    DocumentRow {
        name_key: query::fold(&basic.name),
        initials_key: query::pinyin_initials(&basic.name),
        parent_key: query::fold(&basic.parent_path),
        extension_key: query::fold(&basic.extension),
        content,
        content_key,
        path: basic.path_str,
        name: basic.name,
        parent_path: basic.parent_path,
        extension: basic.extension,
        mtime_ms: basic.mtime_ms,
        size: basic.size,
        scan_id,
    }
}

/// 写入或更新一条索引；`replace` 为真时先删旧的全文索引行。
/// `search_fts.path` 不建索引，删除要全表扫描，新文件没有旧行就不必删。
fn upsert_row(
    conn: &Connection,
    row: &DocumentRow,
    fts_enabled: bool,
    replace: bool,
) -> Result<(), AppError> {
    if fts_enabled && replace {
        conn.execute("DELETE FROM search_fts WHERE path = ?1", params![row.path])
            .map_err(db_err)?;
    }
    conn.execute(
        "INSERT INTO search_documents (
            path, name, parent_path, extension, name_key, initials_key, parent_key,
            extension_key, content, content_key, mtime_ms, size, is_directory, is_hidden, scan_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, 0, ?13)
         ON CONFLICT(path) DO UPDATE SET
            name = excluded.name, parent_path = excluded.parent_path,
            extension = excluded.extension, name_key = excluded.name_key,
            initials_key = excluded.initials_key, parent_key = excluded.parent_key,
            extension_key = excluded.extension_key, content = excluded.content,
            content_key = excluded.content_key, mtime_ms = excluded.mtime_ms,
            size = excluded.size, scan_id = excluded.scan_id",
        params![
            row.path,
            row.name,
            row.parent_path,
            row.extension,
            row.name_key,
            row.initials_key,
            row.parent_key,
            row.extension_key,
            row.content,
            row.content_key,
            row.mtime_ms,
            row.size,
            row.scan_id
        ],
    )
    .map_err(db_err)?;
    if fts_enabled {
        conn.execute(
            "INSERT INTO search_fts (path, name_key, initials_key, parent_key, content_key)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                row.path,
                row.name_key,
                row.initials_key,
                row.parent_key,
                row.content_key
            ],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

fn index_one(inner: &Inner, path: &Path) -> Result<bool, AppError> {
    let Some(basic) = stat_file(path) else {
        return Ok(false);
    };
    let existing: Option<(i64, i64)> = {
        let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT mtime_ms, size FROM search_documents WHERE path = ?1",
            params![basic.path_str],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(db_err)?
    };
    if existing == Some((basic.mtime_ms, basic.size)) {
        return Ok(false);
    }
    maybe_analyze_photo(inner, &basic);
    let row = build_row(inner, basic, 0);
    let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
    upsert_row(&conn, &row, inner.fts_enabled, true)?;
    Ok(true)
}

const MAX_BUILD_WORKERS: usize = 4;

/// 多个线程并行构造索引行（读文件、提取正文、转拼音），结果保持原顺序。
fn build_rows_parallel(
    inner: &Arc<Inner>,
    pending: Vec<(BasicMeta, bool)>,
    scan_id: i64,
    cancel_id: Option<&str>,
) -> (Vec<(DocumentRow, bool)>, bool) {
    let count = pending.len();
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(count)
        .min(MAX_BUILD_WORKERS);
    if workers <= 1 {
        let mut rows = Vec::with_capacity(count);
        for (basic, replace) in pending {
            if cancel_id.is_some_and(|id| is_cancelled(inner, id)) {
                return (rows, false);
            }
            rows.push((build_row(inner, basic, scan_id), replace));
        }
        return (rows, true);
    }
    let chunk_size = count.div_ceil(workers);
    let mut chunks: Vec<Vec<(BasicMeta, bool)>> = Vec::new();
    let mut iter = pending.into_iter();
    loop {
        let chunk: Vec<_> = iter.by_ref().take(chunk_size).collect();
        if chunk.is_empty() {
            break;
        }
        chunks.push(chunk);
    }
    let mut rows = Vec::with_capacity(count);
    let mut complete = true;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in chunks {
            let inner = Arc::clone(inner);
            handles.push(scope.spawn(move || {
                let mut built = Vec::with_capacity(chunk.len());
                let mut done = true;
                for (basic, replace) in chunk {
                    if cancel_id.is_some_and(|id| is_cancelled(&inner, id)) {
                        done = false;
                        break;
                    }
                    built.push((build_row(&inner, basic, scan_id), replace));
                }
                (built, done)
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok((built, done)) => {
                    rows.extend(built);
                    complete &= done;
                }
                Err(_) => complete = false,
            }
        }
    });
    (rows, complete)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".fkfinder-tmp") {
            continue;
        }
        if meta.is_dir() {
            collect_files(&path, out);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}

/// 遍历目录并直接收集文件信息：目录项枚举时读到的元数据同时用于判断类型和后续索引，
/// 不再对每个文件单独 stat 一次。
fn collect_file_metas(dir: &Path, out: &mut Vec<BasicMeta>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_file_metas(&path, out);
        } else if let Some(basic) = basic_meta(&path, &meta) {
            out.push(basic);
        }
    }
}

fn root_scope(root: &str) -> (String, Vec<Value>) {
    if root == "/" {
        ("1".to_owned(), Vec::new())
    } else {
        let prefix = format!("{root}/");
        (
            "(path = ? OR instr(path, ?) = 1)".to_owned(),
            vec![Value::Text(root.to_owned()), Value::Text(prefix)],
        )
    }
}

fn is_cancelled(inner: &Inner, request_id: &str) -> bool {
    inner
        .cancelled
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(request_id)
}

fn status_of(inner: &Inner) -> Result<SearchStatus, AppError> {
    let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
    let indexed: i64 = conn
        .query_row("SELECT COUNT(*) FROM search_documents", [], |row| {
            row.get(0)
        })
        .map_err(db_err)?;
    let mut stmt = conn
        .prepare("SELECT root FROM search_roots ORDER BY root")
        .map_err(db_err)?;
    let roots: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .map_err(db_err)?
        .filter_map(Result::ok)
        .collect();
    let scanning = !inner
        .scanning
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty();
    Ok(SearchStatus {
        indexed: indexed as u32,
        roots,
        scanning,
    })
}

fn scan_root(
    inner: &Arc<Inner>,
    root: &str,
    cancel_id: Option<&str>,
    skip_if_clean: bool,
    progress: &mut dyn FnMut(&Arc<Inner>),
) -> Result<SearchStatus, AppError> {
    let normalized = normalize_root(root);
    let root_path = Path::new(&normalized);
    if !root_path.is_dir() {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            format!("not a directory: {root}"),
        ));
    }
    if skip_if_clean && root_is_clean(inner, &normalized) {
        return status_of(inner);
    }
    {
        let mut scanning = inner.scanning.lock().unwrap_or_else(|e| e.into_inner());
        if !scanning.insert(normalized.clone()) {
            drop(scanning);
            return status_of(inner);
        }
    }
    let _ = ensure_watcher(inner, &normalized);
    let events_at_start = watch_events(inner, &normalized);
    let mut complete = true;
    let outcome = (|| -> Result<(), AppError> {
        let mut files = Vec::new();
        collect_file_metas(root_path, &mut files);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let scan_id: i64 = {
            let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
            conn.execute(
                "INSERT OR IGNORE INTO search_roots (root) VALUES (?1)",
                params![normalized],
            )
            .map_err(db_err)?;
            conn.query_row(
                "SELECT COALESCE(MAX(scan_id), 0) + 1 FROM search_documents",
                [],
                |row| row.get(0),
            )
            .map_err(db_err)?
        };
        for chunk in files.chunks(SCAN_BATCH) {
            if cancel_id.is_some_and(|id| is_cancelled(inner, id)) {
                complete = false;
                break;
            }
            let mut metas: Vec<(&BasicMeta, bool)> = Vec::with_capacity(chunk.len());
            for basic in chunk {
                if cancel_id.is_some_and(|id| is_cancelled(inner, id)) {
                    complete = false;
                    break;
                }
                let analyzed = maybe_analyze_photo(inner, basic);
                metas.push((basic, analyzed));
            }
            if !complete {
                break;
            }
            let mut pending: Vec<(BasicMeta, bool)> = Vec::new();
            {
                let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
                // 一批文件用一条 IN 查询取回已索引的 mtime 与大小，未变化的再一条 UPDATE 刷新 scan_id。
                let placeholders = vec!["?"; metas.len()].join(",");
                let select_sql = format!(
                    "SELECT path, mtime_ms, size FROM search_documents WHERE path IN ({placeholders})"
                );
                let mut existing: HashMap<String, (i64, i64)> = HashMap::new();
                {
                    let mut select = conn.prepare(&select_sql).map_err(db_err)?;
                    let params = metas
                        .iter()
                        .map(|(basic, _)| Value::Text(basic.path_str.clone()));
                    let rows = select
                        .query_map(params_from_iter(params), |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, i64>(1)?,
                                row.get::<_, i64>(2)?,
                            ))
                        })
                        .map_err(db_err)?;
                    for row in rows {
                        let (path, mtime_ms, size) = row.map_err(db_err)?;
                        existing.insert(path, (mtime_ms, size));
                    }
                }
                let mut unchanged: Vec<Value> = Vec::new();
                for (basic, analyzed) in metas {
                    if existing.get(&basic.path_str) == Some(&(basic.mtime_ms, basic.size))
                        && !analyzed
                    {
                        unchanged.push(Value::Text(basic.path_str.clone()));
                    } else {
                        // 新文件没有旧的全文索引行，写入时不必先删一次。
                        let existed = existing.contains_key(&basic.path_str);
                        pending.push(((*basic).clone(), existed));
                    }
                }
                if !unchanged.is_empty() {
                    let placeholders = vec!["?"; unchanged.len()].join(",");
                    let update_sql = format!(
                        "UPDATE search_documents SET scan_id = ?1 WHERE path IN ({placeholders})"
                    );
                    let mut mark = conn.prepare(&update_sql).map_err(db_err)?;
                    let mut all: Vec<Value> = Vec::with_capacity(unchanged.len() + 1);
                    all.push(Value::Integer(scan_id));
                    all.extend(unchanged);
                    mark.execute(params_from_iter(all.iter())).map_err(db_err)?;
                }
            }
            if !pending.is_empty() {
                let (rows, built_complete) =
                    build_rows_parallel(inner, pending, scan_id, cancel_id);
                if !built_complete {
                    complete = false;
                }
                if !rows.is_empty() {
                    let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
                    let tx = conn.unchecked_transaction().map_err(db_err)?;
                    for (row, replace) in &rows {
                        upsert_row(&tx, row, inner.fts_enabled, *replace)?;
                    }
                    tx.commit().map_err(db_err)?;
                }
            }
            if !complete {
                break;
            }
            progress(inner);
        }
        if complete {
            let (scope, mut scope_params) = root_scope(&normalized);
            scope_params.push(Value::Integer(scan_id));
            let delete_fts = format!(
                "DELETE FROM search_fts WHERE path IN (
                    SELECT path FROM search_documents WHERE {scope} AND scan_id <> ?
                 )"
            );
            let delete_docs =
                format!("DELETE FROM search_documents WHERE {scope} AND scan_id <> ?");
            let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
            let tx = conn.unchecked_transaction().map_err(db_err)?;
            if inner.fts_enabled {
                tx.execute(&delete_fts, params_from_iter(scope_params.iter()))
                    .map_err(db_err)?;
            }
            tx.execute(&delete_docs, params_from_iter(scope_params.iter()))
                .map_err(db_err)?;
            tx.commit().map_err(db_err)?;
        }
        Ok(())
    })();
    inner
        .scanning
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&normalized);
    outcome?;
    if complete {
        mark_root_clean(inner, &normalized, events_at_start);
    }
    status_of(inner)
}

fn root_is_clean(inner: &Inner, root: &str) -> bool {
    let states = inner.watch_state.lock().unwrap_or_else(|e| e.into_inner());
    states
        .get(root)
        .is_some_and(|state| state.complete && state.applied == state.events)
}

fn watch_events(inner: &Inner, root: &str) -> u64 {
    inner
        .watch_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(root)
        .map_or(0, |state| state.events)
}

/// 扫描期间没有新事件时，把该根标记为与磁盘一致，后续搜索可直接跳过重扫。
fn mark_root_clean(inner: &Inner, root: &str, events_at_start: u64) {
    let mut states = inner.watch_state.lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = states.get_mut(root) else {
        return;
    };
    if state.events == events_at_start {
        state.complete = true;
        state.applied = state.events;
    }
}

fn ensure_known_watchers(inner: &Arc<Inner>) {
    let roots: Vec<String> = {
        let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut stmt) = conn.prepare("SELECT root FROM search_roots") else {
            return;
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
            return;
        };
        rows.filter_map(Result::ok).collect()
    };
    for root in roots {
        let _ = ensure_watcher(inner, &root);
    }
}

fn auto_ensure_root(inner: &Arc<Inner>, root: &str) {
    let normalized = normalize_root(root);
    if !Path::new(&normalized).is_dir() {
        return;
    }
    let already_watched = inner
        .watchers
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&normalized);
    if already_watched {
        return;
    }
    {
        let mut background = inner
            .background_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !background.insert(normalized.clone()) {
            return;
        }
    }
    let _ = ensure_watcher(inner, &normalized);
    let inner_clone = Arc::clone(inner);
    let root_owned = normalized.clone();
    std::thread::spawn(move || {
        let _ = scan_root(&inner_clone, &root_owned, None, false, &mut |_| {});
        inner_clone
            .background_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&root_owned);
    });
}

fn ensure_watcher(inner: &Arc<Inner>, root: &str) -> Result<(), AppError> {
    {
        let watchers = inner.watchers.lock().unwrap_or_else(|e| e.into_inner());
        if watchers.contains_key(root) {
            return Ok(());
        }
    }
    let root_path = Path::new(root);
    if !root_path.is_dir() {
        return Ok(());
    }
    let mut last_error = String::new();
    // 首选 FSEvents（macOS 上 notify 的 recommended_watcher）；受限环境退回轮询目录监听。
    for use_poll in [false, true] {
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let weak_for_cb = Arc::downgrade(inner);
        let root_for_cb = root.to_owned();
        let callback = move |result: notify::Result<notify::Event>| {
            if let Ok(event) = result {
                if let Some(inner) = weak_for_cb.upgrade() {
                    let mut states = inner.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                    states.entry(root_for_cb.clone()).or_default().events += 1;
                }
                for path in event.paths {
                    let _ = tx.send(path);
                }
            }
        };
        let mut watcher: Box<dyn Watcher + Send> = if use_poll {
            match PollWatcher::new(
                callback,
                Config::default().with_poll_interval(Duration::from_millis(300)),
            ) {
                Ok(watcher) => Box::new(watcher),
                Err(err) => {
                    last_error = err.to_string();
                    continue;
                }
            }
        } else {
            match notify::recommended_watcher(callback) {
                Ok(watcher) => Box::new(watcher),
                Err(err) => {
                    last_error = err.to_string();
                    continue;
                }
            }
        };
        if let Err(err) = watcher.watch(root_path, RecursiveMode::Recursive) {
            last_error = err.to_string();
            continue;
        }
        let weak = Arc::downgrade(inner);
        let root_for_loop = root.to_owned();
        std::thread::spawn(move || debounce_loop(weak, rx, root_for_loop));
        inner
            .watchers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(root.to_owned(), watcher);
        inner
            .watch_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(root.to_owned())
            .or_default();
        return Ok(());
    }
    Err(AppError::new(
        ErrorCode::Internal,
        format!("search watch: {last_error}"),
    ))
}

fn debounce_loop(weak: Weak<Inner>, rx: mpsc::Receiver<PathBuf>, root: String) {
    while let Ok(first) = rx.recv() {
        let mut paths = vec![first];
        let deadline = Instant::now() + Duration::from_millis(WATCH_DEBOUNCE_MS);
        let mut disconnected = false;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(remaining) {
                Ok(path) => paths.push(path),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if let Some(inner) = weak.upgrade() {
            let seen = watch_events(&inner, &root);
            apply_fs_changes(&inner, &paths);
            let mut states = inner.watch_state.lock().unwrap_or_else(|e| e.into_inner());
            let state = states.entry(root.clone()).or_default();
            state.applied = state.applied.max(seen);
        }
        if disconnected {
            break;
        }
    }
}

fn apply_fs_changes(inner: &Arc<Inner>, paths: &[PathBuf]) {
    let mut seen = HashSet::new();
    for path in paths {
        let path_str = path.to_string_lossy();
        if path_str.ends_with(".fkfinder-tmp") || !seen.insert(path.clone()) {
            continue;
        }
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {
                let mut files = Vec::new();
                collect_files(path, &mut files);
                for file in files {
                    let _ = index_one(inner, &file);
                }
            }
            Ok(meta) if meta.is_file() => {
                let _ = index_one(inner, path);
            }
            Ok(_) => {}
            Err(_) => remove_path(inner, &path_str),
        }
    }
}

fn remove_path(inner: &Inner, path: &str) {
    let Ok(conn) = inner.conn.lock().map_err(|e| e.into_inner()) else {
        return;
    };
    let prefix = format!("{path}/");
    if inner.fts_enabled {
        let _ = conn.execute(
            "DELETE FROM search_fts WHERE path = ?1 OR instr(path, ?2) = 1",
            params![path, prefix],
        );
    }
    let _ = conn.execute(
        "DELETE FROM search_documents WHERE path = ?1 OR instr(path, ?2) = 1",
        params![path, prefix],
    );
}

fn fts_expression(query: &SearchQuery, options: &SearchOptions) -> Option<String> {
    let mut clauses = Vec::new();
    let quote = |term: &str| format!("\"{}\"", term.replace('"', "\"\""));
    let usable = |term: &str| {
        term.chars().count() >= 3 && term.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    for term in &query.name_terms {
        if !usable(term) {
            continue;
        }
        let literal = quote(term);
        let mut columns: Vec<&str> = vec!["name_key"];
        if options.use_pinyin {
            columns.push("initials_key");
        }
        if options.search_content {
            columns.push("content_key");
        }
        if columns.len() == 1 {
            clauses.push(format!("name_key : {literal}"));
        } else {
            clauses.push(format!("{{ {} }} : {literal}", columns.join(" ")));
        }
    }
    for term in &query.path_terms {
        if usable(term) {
            clauses.push(format!("parent_key : {}", quote(term)));
        }
    }
    (!clauses.is_empty()).then(|| clauses.join(" AND "))
}

fn query_index(
    conn: &Connection,
    query: &SearchQuery,
    options: &SearchOptions,
    root: Option<&str>,
    limit: usize,
    fts_enabled: bool,
) -> Result<(Vec<SearchHit>, bool), AppError> {
    if query.is_empty() || limit == 0 {
        return Ok((Vec::new(), false));
    }
    let mut sql = String::from(
        "SELECT d.path, d.name, d.content, d.is_directory FROM search_documents d WHERE 1 = 1",
    );
    let mut params: Vec<Value> = Vec::new();
    let root_normalized = root.map(normalize_root);
    if let Some(root) = &root_normalized {
        let prefix = if root == "/" {
            "/".to_owned()
        } else {
            format!("{root}/")
        };
        sql.push_str(" AND instr(d.path, ?) = 1");
        params.push(Value::Text(prefix));
    }
    if fts_enabled {
        if let Some(expression) = fts_expression(query, options) {
            sql.push_str(" AND d.path IN (SELECT path FROM search_fts WHERE search_fts MATCH ?)");
            params.push(Value::Text(expression));
        }
    }
    for term in &query.name_terms {
        sql.push_str(" AND (instr(d.name_key, ?) > 0");
        params.push(Value::Text(term.clone()));
        if options.use_pinyin {
            sql.push_str(" OR instr(d.initials_key, ?) > 0");
            params.push(Value::Text(term.clone()));
        }
        if options.search_content {
            sql.push_str(" OR instr(d.content_key, ?) > 0");
            params.push(Value::Text(term.clone()));
        }
        sql.push(')');
    }
    for term in &query.path_terms {
        sql.push_str(" AND instr(d.parent_key, ?) > 0");
        params.push(Value::Text(term.clone()));
    }
    if !query.extensions.is_empty() {
        sql.push_str(" AND d.extension_key IN (");
        for (index, extension) in query.extensions.iter().enumerate() {
            if index > 0 {
                sql.push(',');
            }
            sql.push('?');
            params.push(Value::Text(extension.clone()));
        }
        sql.push(')');
    }
    // 名称层面的可见性规则直接下推到 SQL，避免把整行（含正文）取出来再丢弃。
    sql.push_str(" AND d.name NOT LIKE '%.fkfinder-tmp'");
    if options.hide_system_files {
        sql.push_str(
            " AND d.name COLLATE NOCASE NOT IN ('\''.DS_Store'\'', '\''Thumbs.db'\'', '\''desktop.ini'\'', '\''.Spotlight-V100'\'', '\''.Trashes'\'', '\''.fseventsd'\'', '\''.localized'\'')",
        );
    }
    if options.hide_dot_files {
        sql.push_str(" AND (d.is_directory = 1 OR substr(d.name, 1, 1) <> '\''.'\'')");
    }
    if options.hide_dot_folders {
        sql.push_str(" AND (d.is_directory = 0 OR substr(d.name, 1, 1) <> '\''.'\'')");
    }
    let exact = query.name_terms.join(" ");
    let first = query.name_terms.first().cloned().unwrap_or_default();
    sql.push_str(
        " ORDER BY CASE WHEN d.name_key = ? THEN 0
                        WHEN ? <> '' AND instr(d.name_key, ?) = 1 THEN 1
                        ELSE 2 END,
                   d.name_key COLLATE BINARY, d.path COLLATE BINARY",
    );
    params.push(Value::Text(exact));
    params.push(Value::Text(first.clone()));
    params.push(Value::Text(first));

    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let mut rows = stmt
        .query(params_from_iter(params.iter()))
        .map_err(db_err)?;
    let library = query::home_library();
    let mut hits = Vec::new();
    while let Some(row) = rows.next().map_err(db_err)? {
        let path: String = row.get(0).map_err(db_err)?;
        let name: String = row.get(1).map_err(db_err)?;
        let content: String = row.get(2).map_err(db_err)?;
        let is_directory: i64 = row.get(3).map_err(db_err)?;
        if !query::is_visible(
            options,
            &path,
            &name,
            is_directory != 0,
            root_normalized.as_deref(),
            library.as_deref(),
        ) {
            continue;
        }
        hits.push(SearchHit {
            path,
            name,
            snippet: make_snippet(&content, &query.name_terms),
        });
        if hits.len() > limit {
            break;
        }
    }
    let has_more = hits.len() > limit;
    if has_more {
        hits.truncate(limit);
    }
    Ok((hits, has_more))
}

fn make_snippet(content: &str, terms: &[String]) -> Option<String> {
    if content.is_empty() || terms.is_empty() {
        return None;
    }
    let folded = query::fold(content);
    let mut best: Option<(usize, usize)> = None;
    for term in terms {
        if term.is_empty() {
            continue;
        }
        if let Some(position) = folded.find(term.as_str()) {
            if best.is_none_or(|(current, _)| position < current) {
                best = Some((position, term.len()));
            }
        }
    }
    let (position, length) = best?;
    let mut left = floor_char_boundary(content, position.min(content.len()));
    let mut right = ceil_char_boundary(content, (position + length).min(content.len()));
    while left > 0 {
        let Some(previous) = content[..left].chars().next_back() else {
            break;
        };
        if previous.is_alphanumeric() || previous == '_' {
            left -= previous.len_utf8();
        } else {
            break;
        }
    }
    while right < content.len() {
        let Some(next) = content[right..].chars().next() else {
            break;
        };
        if next.is_alphanumeric() || next == '_' {
            right += next.len_utf8();
        } else {
            break;
        }
    }
    const CONTEXT_CHARS: usize = 32;
    let before = &content[..left];
    let after = &content[right..];
    let mut snippet = String::new();
    let before_chars = before.chars().count();
    if before_chars > CONTEXT_CHARS {
        snippet.push('…');
    }
    let before_tail: String = before
        .chars()
        .rev()
        .take(CONTEXT_CHARS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    snippet.push_str(&before_tail);
    snippet.push('[');
    snippet.push_str(&content[left..right]);
    snippet.push(']');
    let after_head: String = after.chars().take(CONTEXT_CHARS).collect();
    snippet.push_str(&after_head);
    if after.chars().count() > CONTEXT_CHARS {
        snippet.push('…');
    }
    Some(snippet)
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn ceil_char_boundary(text: &str, mut index: usize) -> usize {
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

fn snapshot(
    inner: &Inner,
    query: &SearchQuery,
    options: &SearchOptions,
    root: Option<&str>,
    limit: usize,
) -> Result<(Vec<SearchHit>, bool, SearchStatus), AppError> {
    let status = status_of(inner)?;
    let (hits, has_more) = {
        let conn = inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        query_index(&conn, query, options, root, limit, inner.fts_enabled)?
    };
    Ok((hits, has_more, status))
}

impl SearchIndex for SqliteSearch {
    fn index_directory(&self, root: &str) -> Result<SearchStatus, AppError> {
        scan_root(&self.inner, root, None, false, &mut |_| {})
    }

    fn search(&self, request: &SearchRequest) -> Result<Vec<SearchHit>, AppError> {
        let query = SearchQuery::parse(&request.query);
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let options = request.options.clone().unwrap_or_default();
        let limit = request.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as usize;
        if let Some(root) = request.root.as_deref() {
            auto_ensure_root(&self.inner, root);
        } else {
            ensure_known_watchers(&self.inner);
        }
        let conn = self.inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        let (hits, _) = query_index(
            &conn,
            &query,
            &options,
            request.root.as_deref(),
            limit,
            self.inner.fts_enabled,
        )?;
        Ok(hits)
    }

    fn search_stream(
        &self,
        request: &SearchRequest,
        request_id: &str,
        emit: &mut dyn FnMut(SearchStreamEvent),
    ) -> Result<(), AppError> {
        let query = SearchQuery::parse(&request.query);
        let options = request.options.clone().unwrap_or_default();
        let limit = request.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as usize;
        let root = request.root.as_deref().map(normalize_root);
        if query.is_empty() {
            let (hits, has_more, status) =
                snapshot(&self.inner, &query, &options, root.as_deref(), limit)?;
            emit(SearchStreamEvent {
                hits,
                status,
                has_more,
                done: true,
            });
            return Ok(());
        }
        ensure_known_watchers(&self.inner);
        let scan_target = root.clone().filter(|r| Path::new(r).is_dir());
        let Some(target) = scan_target else {
            let (hits, has_more, status) =
                snapshot(&self.inner, &query, &options, root.as_deref(), limit)?;
            emit(SearchStreamEvent {
                hits,
                status,
                has_more,
                done: true,
            });
            return Ok(());
        };
        // 先返回已有索引快照，再在目录增量扫描过程中持续推送。
        let (hits, has_more, status) =
            snapshot(&self.inner, &query, &options, root.as_deref(), limit)?;
        emit(SearchStreamEvent {
            hits,
            status,
            has_more,
            done: false,
        });
        let mut last_emit = Instant::now();
        let mut progress = |inner: &Arc<Inner>| {
            if last_emit.elapsed() < Duration::from_millis(STREAM_PROGRESS_MS) {
                return;
            }
            last_emit = Instant::now();
            if let Ok((hits, has_more, status)) =
                snapshot(inner, &query, &options, root.as_deref(), limit)
            {
                emit(SearchStreamEvent {
                    hits,
                    status,
                    has_more,
                    done: false,
                });
            }
        };
        let result = scan_root(&self.inner, &target, Some(request_id), true, &mut progress);
        let cancelled = is_cancelled(&self.inner, request_id);
        self.inner
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(request_id);
        result?;
        if cancelled {
            return Ok(());
        }
        let (hits, has_more, status) =
            snapshot(&self.inner, &query, &options, root.as_deref(), limit)?;
        emit(SearchStreamEvent {
            hits,
            status,
            has_more,
            done: true,
        });
        Ok(())
    }

    fn cancel_search(&self, request_id: &str) {
        self.inner
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(request_id.to_owned());
    }

    fn status(&self) -> Result<SearchStatus, AppError> {
        ensure_known_watchers(&self.inner);
        status_of(&self.inner)
    }

    fn reindex_path(&self, path: &str) -> Result<(), AppError> {
        let Some(basic) = stat_file(Path::new(path)) else {
            return Ok(());
        };
        let row = build_row(&self.inner, basic, 0);
        let conn = self.inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        upsert_row(&conn, &row, self.inner.fts_enabled, true)
    }

    fn clear(&self) -> Result<(), AppError> {
        self.inner
            .watchers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.inner
            .watch_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let conn = self.inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        let fts_delete = if self.inner.fts_enabled {
            "DELETE FROM search_fts;"
        } else {
            ""
        };
        conn.execute_batch(&format!(
            "DELETE FROM search_documents; {fts_delete} DELETE FROM search_roots; DELETE FROM search_state;"
        ))
        .map_err(db_err)?;
        Ok(())
    }
}

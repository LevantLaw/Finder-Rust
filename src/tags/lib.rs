//! 标签、星级评级与嵌套收藏夹：使用 SQLite 数据库文件，表由本模块自行创建。

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use contracts::{
    AppError, ErrorCode, FavoriteFolder, PhotoAnalysis, PhotoAnalysisStats, PhotoAnalysisStore,
    Tag, TagStore,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

pub struct SqliteTags {
    conn: Mutex<Connection>,
}

impl SqliteTags {
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path).map_err(db_err)?)
    }

    pub fn open_in_memory() -> Result<Self, AppError> {
        Self::init(Connection::open_in_memory().map_err(db_err)?)
    }

    fn init(conn: Connection) -> Result<Self, AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                color TEXT
            );
            CREATE TABLE IF NOT EXISTS file_tags (
                path TEXT NOT NULL,
                tag_id INTEGER NOT NULL,
                PRIMARY KEY (path, tag_id)
            );
            CREATE TABLE IF NOT EXISTS file_ratings (
                path TEXT PRIMARY KEY,
                stars INTEGER NOT NULL CHECK (stars BETWEEN 0 AND 5)
            );
            CREATE TABLE IF NOT EXISTS favorite_folders (
                id TEXT PRIMARY KEY,
                parent_id TEXT,
                name TEXT NOT NULL,
                path TEXT,
                sort INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS photo_analysis (
                path TEXT PRIMARY KEY,
                classifications TEXT NOT NULL DEFAULT '[]',
                tags TEXT NOT NULL DEFAULT '[]',
                ocr_text TEXT,
                faces TEXT NOT NULL DEFAULT '[]',
                source_mtime_ms INTEGER NOT NULL DEFAULT 0,
                source_size INTEGER NOT NULL DEFAULT 0,
                analyzed_at_ms INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS photo_analysis_failures (
                path TEXT PRIMARY KEY,
                failed_at_ms INTEGER NOT NULL DEFAULT 0,
                message TEXT NOT NULL DEFAULT ''
            );",
        )
        .map_err(db_err)?;
        ensure_column(
            &conn,
            "photo_analysis",
            "source_mtime_ms",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(
            &conn,
            "photo_analysis",
            "source_size",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(
            &conn,
            "photo_analysis",
            "analyzed_at_ms",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(&conn, "tags", "usage_count", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_column(&conn, "tags", "last_used_ms", "INTEGER NOT NULL DEFAULT 0")?;
        // 旧库没有使用记录：用当前挂了该标签的文件数作为初始使用次数。
        conn.execute(
            "UPDATE tags SET usage_count = (
                 SELECT COUNT(*) FROM file_tags WHERE file_tags.tag_id = tags.id
             ) WHERE usage_count = 0",
            [],
        )
        .map_err(db_err)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
}

fn db_err(err: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Internal, format!("tags db: {err}"))
}

fn row_to_tag(id: i64, name: String, color: Option<String>) -> Tag {
    Tag {
        id: format!("tag-{id}"),
        name,
        color,
    }
}

fn parse_tag_id(id: &str) -> Option<i64> {
    id.strip_prefix("tag-")?.parse().ok()
}

fn json_err(err: serde_json::Error) -> AppError {
    AppError::new(ErrorCode::Internal, format!("photo analysis json: {err}"))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

fn ensure_column(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(db_err)?;
    let exists = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_err)?
        .filter_map(Result::ok)
        .any(|name| name == column);
    drop(stmt);
    if !exists {
        conn.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {definition};"
        ))
        .map_err(db_err)?;
    }
    Ok(())
}

impl PhotoAnalysisStore for SqliteTags {
    fn save_analysis(&self, analysis: &PhotoAnalysis) -> Result<(), AppError> {
        self.save_analysis_with_source(analysis, 0, 0)
    }

    fn save_analysis_with_source(
        &self,
        analysis: &PhotoAnalysis,
        mtime_ms: i64,
        size: i64,
    ) -> Result<(), AppError> {
        let classifications = serde_json::to_string(&analysis.classifications).map_err(json_err)?;
        let tags = serde_json::to_string(&analysis.tags).map_err(json_err)?;
        let faces = serde_json::to_string(&analysis.faces).map_err(json_err)?;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO photo_analysis (
                path, classifications, tags, ocr_text, faces,
                source_mtime_ms, source_size, analyzed_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(path) DO UPDATE SET
                classifications = excluded.classifications,
                tags = excluded.tags,
                ocr_text = excluded.ocr_text,
                faces = excluded.faces,
                source_mtime_ms = excluded.source_mtime_ms,
                source_size = excluded.source_size,
                analyzed_at_ms = excluded.analyzed_at_ms",
            params![
                analysis.path,
                classifications,
                tags,
                analysis.ocr_text,
                faces,
                mtime_ms,
                size,
                now_ms()
            ],
        )
        .map_err(db_err)?;
        conn.execute(
            "DELETE FROM photo_analysis_failures WHERE path = ?1",
            params![analysis.path],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn analysis_for(&self, path: &str) -> Result<Option<PhotoAnalysis>, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let row: Option<(String, String, Option<String>, String)> = conn
            .query_row(
                "SELECT classifications, tags, ocr_text, faces FROM photo_analysis WHERE path = ?1",
                params![path],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(db_err)?;
        let Some((classifications, tags, ocr_text, faces)) = row else {
            return Ok(None);
        };
        Ok(Some(PhotoAnalysis {
            path: path.to_owned(),
            classifications: serde_json::from_str(&classifications).map_err(json_err)?,
            tags: serde_json::from_str(&tags).map_err(json_err)?,
            ocr_text,
            faces: serde_json::from_str(&faces).map_err(json_err)?,
        }))
    }

    fn analysis_source(&self, path: &str) -> Result<Option<(i64, i64)>, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT source_mtime_ms, source_size FROM photo_analysis WHERE path = ?1",
            params![path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(db_err)
    }

    fn delete_analysis(&self, path: &str) -> Result<(), AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("DELETE FROM photo_analysis WHERE path = ?1", params![path])
            .map_err(db_err)?;
        conn.execute(
            "DELETE FROM photo_analysis_failures WHERE path = ?1",
            params![path],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn record_failure(&self, path: &str, message: &str) -> Result<(), AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO photo_analysis_failures (path, failed_at_ms, message)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET
                failed_at_ms = excluded.failed_at_ms,
                message = excluded.message",
            params![path, now_ms(), message],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn stats(&self) -> Result<PhotoAnalysisStats, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let (analyzed, tagged, ocr, faces, last_success): (i64, i64, i64, i64, i64) = conn
            .query_row(
                "SELECT
                    (SELECT COUNT(*) FROM photo_analysis),
                    (SELECT COUNT(*) FROM photo_analysis WHERE tags NOT IN ('', '[]')),
                    (SELECT COUNT(*) FROM photo_analysis
                     WHERE ocr_text IS NOT NULL AND trim(ocr_text) <> ''),
                    (SELECT COUNT(*) FROM photo_analysis WHERE faces NOT IN ('', '[]')),
                    (SELECT COALESCE(MAX(analyzed_at_ms), 0) FROM photo_analysis)",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .map_err(db_err)?;
        let (failed, last_failed): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(MAX(failed_at_ms), 0) FROM photo_analysis_failures",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(db_err)?;
        let last = last_success.max(last_failed);
        Ok(PhotoAnalysisStats {
            analyzed_count: analyzed as u32,
            tagged_count: tagged as u32,
            ocr_count: ocr as u32,
            face_count: faces as u32,
            failed_count: failed as u32,
            last_analyzed_at_ms: (last > 0).then_some(last),
        })
    }
}

impl TagStore for SqliteTags {
    fn list_tags(&self) -> Result<Vec<Tag>, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare("SELECT id, name, color FROM tags ORDER BY name COLLATE NOCASE")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(row_to_tag(row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    fn list_tags_by_usage(&self) -> Result<Vec<Tag>, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare(
                "SELECT id, name, color FROM tags
                 ORDER BY usage_count DESC, last_used_ms DESC, name COLLATE NOCASE",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(row_to_tag(row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    fn create_tag(&self, name: &str, color: Option<String>) -> Result<Tag, AppError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidPath, "tag name is empty"));
        }
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO tags (name, color) VALUES (?1, ?2)",
            params![trimmed, color],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                AppError::new(ErrorCode::Io, format!("tag already exists: {trimmed}"))
            }
            other => db_err(other),
        })?;
        let id = conn.last_insert_rowid();
        Ok(row_to_tag(id, trimmed.to_owned(), color))
    }

    fn delete_tag(&self, id: &str) -> Result<(), AppError> {
        let Some(numeric) = parse_tag_id(id) else {
            return Err(AppError::new(
                ErrorCode::NotFound,
                format!("no such tag: {id}"),
            ));
        };
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("DELETE FROM file_tags WHERE tag_id = ?1", params![numeric])
            .map_err(db_err)?;
        let changed = conn
            .execute("DELETE FROM tags WHERE id = ?1", params![numeric])
            .map_err(db_err)?;
        if changed == 0 {
            return Err(AppError::new(
                ErrorCode::NotFound,
                format!("no such tag: {id}"),
            ));
        }
        Ok(())
    }

    fn tags_for(&self, path: &str) -> Result<Vec<Tag>, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare(
                "SELECT t.id, t.name, t.color FROM tags t
                 JOIN file_tags ft ON ft.tag_id = t.id
                 WHERE ft.path = ?1 ORDER BY t.name COLLATE NOCASE",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![path], |row| {
                Ok(row_to_tag(row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    fn set_tags(&self, path: &str, tag_ids: &[String]) -> Result<(), AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute_batch("BEGIN").map_err(db_err)?;
        let result = (|| -> Result<(), AppError> {
            let existing: HashSet<i64> = {
                let mut stmt = conn
                    .prepare("SELECT tag_id FROM file_tags WHERE path = ?1")
                    .map_err(db_err)?;
                let rows = stmt
                    .query_map(params![path], |row| row.get(0))
                    .map_err(db_err)?;
                rows.collect::<Result<HashSet<i64>, _>>().map_err(db_err)?
            };
            let mut counted: HashSet<i64> = HashSet::new();
            conn.execute("DELETE FROM file_tags WHERE path = ?1", params![path])
                .map_err(db_err)?;
            for tag_id in tag_ids {
                let numeric = parse_tag_id(tag_id).ok_or_else(|| {
                    AppError::new(ErrorCode::NotFound, format!("no such tag: {tag_id}"))
                })?;
                let exists: Option<i64> = conn
                    .query_row("SELECT id FROM tags WHERE id = ?1", params![numeric], |r| {
                        r.get(0)
                    })
                    .optional()
                    .map_err(db_err)?;
                if exists.is_none() {
                    return Err(AppError::new(
                        ErrorCode::NotFound,
                        format!("no such tag: {tag_id}"),
                    ));
                }
                conn.execute(
                    "INSERT OR IGNORE INTO file_tags (path, tag_id) VALUES (?1, ?2)",
                    params![path, numeric],
                )
                .map_err(db_err)?;
                // 新挂上的标签记一次使用，用于下拉推荐的排序。
                if !existing.contains(&numeric) && counted.insert(numeric) {
                    conn.execute(
                        "UPDATE tags SET usage_count = usage_count + 1, last_used_ms = ?1
                         WHERE id = ?2",
                        params![now_ms(), numeric],
                    )
                    .map_err(db_err)?;
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT").map_err(db_err)?;
                Ok(())
            }
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    }

    fn paths_for_tag(&self, tag_id: &str) -> Result<Vec<String>, AppError> {
        let Some(numeric) = parse_tag_id(tag_id) else {
            return Ok(Vec::new());
        };
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare("SELECT path FROM file_tags WHERE tag_id = ?1 ORDER BY path")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![numeric], |row| row.get(0))
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    fn set_rating(&self, path: &str, stars: u8) -> Result<(), AppError> {
        if stars > 5 {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("rating must be 0..=5, got {stars}"),
            ));
        }
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if stars == 0 {
            conn.execute("DELETE FROM file_ratings WHERE path = ?1", params![path])
                .map_err(db_err)?;
        } else {
            conn.execute(
                "INSERT INTO file_ratings (path, stars) VALUES (?1, ?2)
                 ON CONFLICT(path) DO UPDATE SET stars = excluded.stars",
                params![path, stars],
            )
            .map_err(db_err)?;
        }
        Ok(())
    }

    fn rating_for(&self, path: &str) -> Result<u8, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let stars: Option<u8> = conn
            .query_row(
                "SELECT stars FROM file_ratings WHERE path = ?1",
                params![path],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        Ok(stars.unwrap_or(0))
    }

    fn list_folders(&self) -> Result<Vec<FavoriteFolder>, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn
            .prepare(
                "SELECT id, parent_id, name, path, sort FROM favorite_folders
                 ORDER BY sort, name COLLATE NOCASE",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(FavoriteFolder {
                    id: row.get(0)?,
                    parent_id: row.get(1)?,
                    name: row.get(2)?,
                    path: row.get(3)?,
                    sort: row.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    fn save_folder(&self, folder: FavoriteFolder) -> Result<(), AppError> {
        if folder.id.trim().is_empty() || folder.name.trim().is_empty() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "folder id and name are required",
            ));
        }
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(parent_id) = &folder.parent_id {
            if parent_id == &folder.id {
                return Err(AppError::new(
                    ErrorCode::InvalidPath,
                    "folder cannot be its own parent",
                ));
            }
            // 沿父链向上检查：父节点必须存在，且不能回到自己（避免环）。
            let mut cursor = Some(parent_id.clone());
            let mut guard = 0;
            while let Some(current) = cursor {
                if current == folder.id {
                    return Err(AppError::new(
                        ErrorCode::InvalidPath,
                        "folder cycle detected",
                    ));
                }
                guard += 1;
                if guard > 256 {
                    return Err(AppError::new(
                        ErrorCode::InvalidPath,
                        "folder hierarchy too deep",
                    ));
                }
                cursor = conn
                    .query_row(
                        "SELECT parent_id FROM favorite_folders WHERE id = ?1",
                        params![current],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()
                    .map_err(db_err)?
                    .ok_or_else(|| {
                        AppError::new(
                            ErrorCode::NotFound,
                            format!("no such parent folder: {current}"),
                        )
                    })?;
            }
        }
        conn.execute(
            "INSERT INTO favorite_folders (id, parent_id, name, path, sort) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                parent_id = excluded.parent_id, name = excluded.name, path = excluded.path, sort = excluded.sort",
            params![folder.id, folder.parent_id, folder.name, folder.path, folder.sort],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn delete_folder(&self, id: &str) -> Result<(), AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let changed = conn
            .execute("DELETE FROM favorite_folders WHERE id = ?1", params![id])
            .map_err(db_err)?;
        if changed == 0 {
            return Err(AppError::new(
                ErrorCode::NotFound,
                format!("no such folder: {id}"),
            ));
        }
        // 递归删除子节点（嵌套收藏夹整棵子树一起移除）。
        let mut queue = vec![id.to_owned()];
        while let Some(current) = queue.pop() {
            let mut stmt = conn
                .prepare("SELECT id FROM favorite_folders WHERE parent_id = ?1")
                .map_err(db_err)?;
            let children: Vec<String> = stmt
                .query_map(params![current], |row| row.get(0))
                .map_err(db_err)?
                .filter_map(Result::ok)
                .collect();
            drop(stmt);
            for child in children {
                conn.execute("DELETE FROM favorite_folders WHERE id = ?1", params![child])
                    .map_err(db_err)?;
                queue.push(child);
            }
        }
        Ok(())
    }

    fn transfer_path(&self, source: &str, target: &str, copy: bool) -> Result<(), AppError> {
        if source == target {
            return Ok(());
        }
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute_batch("BEGIN").map_err(db_err)?;
        let result = (|| -> Result<(), AppError> {
            conn.execute("DELETE FROM file_tags WHERE path = ?1", params![target])
                .map_err(db_err)?;
            conn.execute(
                "INSERT OR IGNORE INTO file_tags (path, tag_id)
                 SELECT ?2, tag_id FROM file_tags WHERE path = ?1",
                params![source, target],
            )
            .map_err(db_err)?;
            conn.execute("DELETE FROM file_ratings WHERE path = ?1", params![target])
                .map_err(db_err)?;
            conn.execute(
                "INSERT INTO file_ratings (path, stars)
                 SELECT ?2, stars FROM file_ratings WHERE path = ?1",
                params![source, target],
            )
            .map_err(db_err)?;
            conn.execute(
                "DELETE FROM photo_analysis WHERE path = ?1",
                params![target],
            )
            .map_err(db_err)?;
            conn.execute(
                "INSERT INTO photo_analysis (
                    path, classifications, tags, ocr_text, faces,
                    source_mtime_ms, source_size, analyzed_at_ms
                 )
                 SELECT ?2, classifications, tags, ocr_text, faces,
                        source_mtime_ms, source_size, analyzed_at_ms
                 FROM photo_analysis WHERE path = ?1",
                params![source, target],
            )
            .map_err(db_err)?;
            conn.execute(
                "DELETE FROM photo_analysis_failures WHERE path = ?1",
                params![target],
            )
            .map_err(db_err)?;
            conn.execute(
                "INSERT INTO photo_analysis_failures (path, failed_at_ms, message)
                 SELECT ?2, failed_at_ms, message
                 FROM photo_analysis_failures WHERE path = ?1",
                params![source, target],
            )
            .map_err(db_err)?;
            if !copy {
                conn.execute("DELETE FROM file_tags WHERE path = ?1", params![source])
                    .map_err(db_err)?;
                conn.execute("DELETE FROM file_ratings WHERE path = ?1", params![source])
                    .map_err(db_err)?;
                conn.execute(
                    "DELETE FROM photo_analysis WHERE path = ?1",
                    params![source],
                )
                .map_err(db_err)?;
                conn.execute(
                    "DELETE FROM photo_analysis_failures WHERE path = ?1",
                    params![source],
                )
                .map_err(db_err)?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT").map_err(db_err)?;
                Ok(())
            }
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    }

    fn delete_path(&self, path: &str) -> Result<(), AppError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("DELETE FROM file_tags WHERE path = ?1", params![path])
            .map_err(db_err)?;
        conn.execute("DELETE FROM file_ratings WHERE path = ?1", params![path])
            .map_err(db_err)?;
        conn.execute("DELETE FROM photo_analysis WHERE path = ?1", params![path])
            .map_err(db_err)?;
        conn.execute(
            "DELETE FROM photo_analysis_failures WHERE path = ?1",
            params![path],
        )
        .map_err(db_err)?;
        Ok(())
    }
}

//! 文件夹大小与文件类型统计，带按目录修改时间校验的缓存。
//!
//! 遍历只读取元数据，不打开文件内容；符号链接不跟随，按链接本身计入文件数。
//! 缓存只在顶层目录的修改时间未变时命中：目录内更深层子目录的改动不会改变顶层
//! 目录的修改时间，这类改动要等目录本身或缓存被清空后才会反映出来。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use contracts::{AppError, ErrorCode};

/// 文件夹统计结果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderStats {
    /// 所有普通文件与符号链接的大小之和（字节）。
    pub bytes: u64,
    /// 普通文件与符号链接的数量。
    pub files: u64,
    /// 子目录数量（不含顶层目录自身）。
    pub dirs: u64,
    /// 按扩展名（小写，无扩展名记为空串）汇总的字节数，按字节数从大到小。
    pub by_extension: Vec<(String, u64)>,
}

/// 带缓存的统计入口；缓存键是目录路径，命中条件是顶层目录修改时间未变。
#[derive(Default)]
pub struct FolderStatsCache {
    entries: Mutex<HashMap<PathBuf, (Option<SystemTime>, FolderStats)>>,
}

impl FolderStatsCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// 统计 `path` 下的内容；结果来自缓存时不再遍历磁盘。
    pub fn stats(&self, path: &Path) -> Result<FolderStats, AppError> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_dir() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("not a directory: {}", path.display()),
            ));
        }
        let modified = meta.modified().ok();
        if let Some((cached_modified, stats)) = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .cloned()
        {
            if cached_modified == modified {
                return Ok(stats);
            }
        }
        let stats = walk(path)?;
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), (modified, stats.clone()));
        Ok(stats)
    }

    /// 丢弃全部缓存，例如外部批量改动文件之后调用。
    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

fn walk(root: &Path) -> Result<FolderStats, AppError> {
    let mut stats = FolderStats::default();
    let mut extensions: HashMap<String, u64> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                stats.dirs += 1;
                stack.push(entry.path());
            } else {
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                stats.files += 1;
                stats.bytes = stats.bytes.saturating_add(meta.len());
                let extension = entry
                    .path()
                    .extension()
                    .map(|ext| ext.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                *extensions.entry(extension).or_default() += meta.len();
            }
        }
    }
    let mut by_extension: Vec<(String, u64)> = extensions.into_iter().collect();
    by_extension.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    stats.by_extension = by_extension;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fs-core-stats-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn counts_bytes_files_dirs_and_extensions() {
        let root = temp_dir("count");
        let nested = root.join("sub");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("a.txt"), "12345").unwrap();
        fs::write(root.join("b.TXT"), "12").unwrap();
        fs::write(nested.join("c.png"), "1234567").unwrap();
        fs::write(nested.join("noext"), "1").unwrap();

        let cache = FolderStatsCache::new();
        let stats = cache.stats(&root).unwrap();
        assert_eq!(stats.bytes, 15);
        assert_eq!(stats.files, 4);
        assert_eq!(stats.dirs, 1);
        assert_eq!(
            stats.by_extension[0],
            ("png".to_string(), 7),
            "扩展名统一转小写，字节数相同时按名字排序"
        );
        assert_eq!(stats.by_extension[1], ("txt".to_string(), 7));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn cache_returns_stale_result_until_dir_changes_or_cleared() {
        let root = temp_dir("cache");
        fs::write(root.join("a.txt"), "12345").unwrap();
        let cache = FolderStatsCache::new();
        assert_eq!(cache.stats(&root).unwrap().bytes, 5);
        fs::write(root.join("b.txt"), "123").unwrap();
        // 顶层目录修改时间变了，缓存失效重新统计。
        let stats = cache.stats(&root).unwrap();
        assert_eq!(stats.bytes, 8);
        // 清空缓存后同样得到最新结果。
        cache.clear();
        assert_eq!(cache.stats(&root).unwrap().files, 2);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn rejects_non_directory_paths() {
        let root = temp_dir("notdir");
        let file = root.join("a.txt");
        fs::write(&file, "x").unwrap();
        let cache = FolderStatsCache::new();
        let err = cache.stats(&file).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidPath);
        fs::remove_dir_all(&root).ok();
    }
}

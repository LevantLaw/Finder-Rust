//! 当前打开目录的实时监听：FSEvents（经 notify）收集路径，200ms 去抖后通知受影响的目录。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use contracts::{AppError, ErrorCode};
use notify::{Config, Event, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE: Duration = Duration::from_millis(200);
const FSEVENT_LATENCY: Duration = Duration::from_millis(500);

/// 目录监听器。同一路径可被多个窗格重复监听，引用计数归零时才真正取消。
pub struct DirectoryWatcher {
    watcher: Mutex<Box<dyn Watcher + Send>>,
    tx: mpsc::Sender<Vec<PathBuf>>,
    watched: Arc<Mutex<HashMap<PathBuf, usize>>>,
}

impl DirectoryWatcher {
    pub fn new<F>(on_change: F) -> notify::Result<Self>
    where
        F: Fn(Vec<String>) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<Vec<PathBuf>>();
        let watched: Arc<Mutex<HashMap<PathBuf, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let watched_for_thread = Arc::clone(&watched);
        thread::Builder::new()
            .name("directory-watcher".into())
            .spawn(move || debounce_loop(rx, watched_for_thread, on_change))
            .expect("spawn directory watcher");
        let config = Config::default().with_fsevent_latency(FSEVENT_LATENCY);
        let callback_tx = tx.clone();
        let watcher = RecommendedWatcher::new(
            move |result: notify::Result<Event>| {
                if let Ok(event) = result {
                    let _ = callback_tx.send(event.paths);
                }
            },
            config,
        )?;
        Ok(Self {
            watcher: Mutex::new(Box::new(watcher)),
            tx,
            watched,
        })
    }

    /// 监听一个目录；重复调用只增加引用计数。
    pub fn watch(&self, path: &str) -> Result<(), AppError> {
        let Some(key) = normalize_watch_path(path) else {
            return Err(AppError::new(ErrorCode::InvalidPath, "目录路径为空"));
        };
        let mut watched = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = watched.get_mut(&key) {
            *count += 1;
            return Ok(());
        }
        let mut watcher = self.watcher.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(fsevent_error) = watcher.watch(Path::new(&key), RecursiveMode::NonRecursive) {
            // 沙箱或受限环境里 FSEvents 可能启动失败，退回轮询监听，保证目录仍能自动刷新。
            let tx = self.tx.clone();
            let mut poll = PollWatcher::new(
                move |result: notify::Result<Event>| {
                    if let Ok(event) = result {
                        let _ = tx.send(event.paths);
                    }
                },
                Config::default().with_poll_interval(Duration::from_millis(400)),
            )
            .map_err(|err| AppError::new(ErrorCode::Io, format!("无法创建目录监听: {err}")))?;
            let mut keys: Vec<PathBuf> = watched.keys().cloned().collect();
            keys.push(key.clone());
            for item in &keys {
                poll.watch(item, RecursiveMode::NonRecursive)
                    .map_err(|err| {
                        AppError::new(
                            ErrorCode::Io,
                            format!("无法监听目录: {err} (FSEvents: {fsevent_error})"),
                        )
                    })?;
            }
            *watcher = Box::new(poll);
        }
        watched.insert(key, 1);
        Ok(())
    }

    /// 取消一个目录监听；引用计数大于 1 时只递减。
    pub fn unwatch(&self, path: &str) {
        let Some(key) = normalize_watch_path(path) else {
            return;
        };
        let mut watched = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        let Some(count) = watched.get_mut(&key) else {
            return;
        };
        if *count > 1 {
            *count -= 1;
            return;
        }
        watched.remove(&key);
        let mut watcher = self.watcher.lock().unwrap_or_else(|e| e.into_inner());
        let _ = watcher.unwatch(Path::new(&key));
    }
}

fn debounce_loop<F>(
    rx: mpsc::Receiver<Vec<PathBuf>>,
    watched: Arc<Mutex<HashMap<PathBuf, usize>>>,
    on_change: F,
) where
    F: Fn(Vec<String>) + Send + 'static,
{
    let mut pending: Vec<PathBuf> = Vec::new();
    loop {
        let first = match rx.recv() {
            Ok(paths) => paths,
            Err(_) => return,
        };
        pending.extend(first);
        loop {
            match rx.recv_timeout(DEBOUNCE) {
                Ok(paths) => pending.extend(paths),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let watched_paths: HashSet<PathBuf> = watched
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        let dirs = affected_directories(&pending, &watched_paths);
        pending.clear();
        if !dirs.is_empty() {
            on_change(dirs);
        }
    }
}

/// 把文件系统事件路径映射回正在监听的目录：事件本身或它的直接父目录。
fn affected_directories(paths: &[PathBuf], watched: &HashSet<PathBuf>) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        let candidates = [Some(path.clone()), path.parent().map(Path::to_path_buf)];
        for candidate in candidates.into_iter().flatten() {
            let Some(normalized) = normalize_watch_path(&candidate.to_string_lossy()) else {
                continue;
            };
            let key = Path::new(&normalized);
            if watched.contains(key) && seen.insert(normalized.clone()) {
                dirs.push(key.to_string_lossy().into_owned());
            }
        }
    }
    dirs
}

fn normalize_watch_path(path: &str) -> Option<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if trimmed.len() > 1 {
        trimmed.trim_end_matches('/')
    } else {
        trimmed
    };
    Some(PathBuf::from(if normalized.is_empty() {
        "/"
    } else {
        normalized
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_child_events_back_to_watched_directory() {
        let watched: HashSet<PathBuf> = [PathBuf::from("/Users/me/Desktop")].into_iter().collect();
        let paths = vec![
            PathBuf::from("/Users/me/Desktop/new.txt"),
            PathBuf::from("/Users/me/Desktop"),
            PathBuf::from("/Users/me/Other/ignored.txt"),
        ];
        assert_eq!(
            affected_directories(&paths, &watched),
            vec!["/Users/me/Desktop".to_string()]
        );
    }

    #[test]
    fn normalizes_trailing_slash_except_root() {
        assert_eq!(
            normalize_watch_path("/Users/me/Desktop/"),
            Some(PathBuf::from("/Users/me/Desktop"))
        );
        assert_eq!(normalize_watch_path("/"), Some(PathBuf::from("/")));
        assert_eq!(normalize_watch_path("  "), None);
    }
}

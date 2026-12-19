use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use fs_core::DirectoryWatcher;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "finder-rust-watch-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn notifies_after_external_file_creation() {
    let dir = TempDir::new("create");
    let (tx, rx) = mpsc::channel();
    let watcher = DirectoryWatcher::new(move |paths| {
        let _ = tx.send(paths);
    })
    .unwrap();
    let path = dir.0.to_string_lossy().into_owned();
    watcher.watch(&path).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    fs::write(dir.0.join("external.txt"), b"x").unwrap();
    let changed = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("watcher should report the changed directory");
    assert!(changed.iter().any(|item| item == &path), "got {changed:?}");
    watcher.unwatch(&path);
}

use std::fs;
use std::path::{Path, PathBuf};

use contracts::FileOps;
use fs_core::FsOps;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "fs-core-trash-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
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

fn strings(paths: &[&Path]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn put_back_restores_original_path() {
    let root = TempDir::new("put-back");
    let trash = root.path().join("trash");
    let original = root.path().join("docs").join("a.txt");
    fs::create_dir_all(original.parent().unwrap()).unwrap();
    fs::write(&original, b"hello").unwrap();
    let ops = FsOps::with_trash_dir(&trash);

    let trashed = ops.delete_to_trash(&strings(&[&original])).unwrap();
    let trashed_path = trashed.completed[0].clone();
    assert!(!original.exists());
    assert!(Path::new(&trashed_path).exists());

    let restored = ops
        .put_back_from_trash(std::slice::from_ref(&trashed_path))
        .unwrap();
    assert!(restored.failures.is_empty());
    assert_eq!(
        restored.completed,
        vec![original.to_string_lossy().into_owned()]
    );
    assert_eq!(fs::read(&original).unwrap(), b"hello");
    assert!(!Path::new(&trashed_path).exists());
}

#[test]
fn put_back_unknown_trash_item_reports_failure() {
    let root = TempDir::new("put-back-unknown");
    let trash = root.path().join("trash");
    fs::create_dir_all(&trash).unwrap();
    let item = trash.join("foreign.txt");
    fs::write(&item, b"x").unwrap();
    let ops = FsOps::with_trash_dir(&trash);

    let report = ops
        .put_back_from_trash(&[item.to_string_lossy().into_owned()])
        .unwrap();
    assert!(report.completed.is_empty());
    assert_eq!(report.failures.len(), 1);
    assert!(report.failures[0].message.contains("废纸篓"));
    assert!(item.exists());
}

#[test]
fn delete_permanent_removes_files_and_directories() {
    let root = TempDir::new("permanent");
    let file = root.path().join("a.txt");
    let dir = root.path().join("folder");
    fs::write(&file, b"x").unwrap();
    fs::create_dir_all(dir.join("nested")).unwrap();
    let ops = FsOps::with_trash_dir(root.path().join("trash"));

    let report = ops.delete_permanent(&strings(&[&file, &dir])).unwrap();
    assert!(report.failures.is_empty());
    assert!(!file.exists());
    assert!(!dir.exists());
    assert_eq!(report.completed.len(), 2);
}

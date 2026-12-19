use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use contracts::{ConflictAction, FileOps};
use fs_core::FsOps;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fs-core-ops-{tag}-{nanos}"));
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

#[test]
fn copy_file_and_directory() {
    let root = TempDir::new("copy");
    let src = root.path().join("src");
    let dest = root.path().join("dest");
    fs::create_dir_all(src.join("nested")).unwrap();
    fs::write(src.join("a.txt"), b"hello").unwrap();
    fs::write(src.join("nested/b.txt"), b"world").unwrap();
    fs::create_dir(&dest).unwrap();

    let ops = FsOps::new();
    let report = ops
        .copy(
            &[src.to_string_lossy().into_owned()],
            &dest.to_string_lossy(),
            ConflictAction::Skip,
        )
        .unwrap();

    assert_eq!(
        report.completed,
        vec![dest.join("src").to_string_lossy().into_owned()]
    );
    assert!(report.skipped.is_empty() && report.failures.is_empty());
    assert_eq!(fs::read(dest.join("src/a.txt")).unwrap(), b"hello");
    assert_eq!(fs::read(dest.join("src/nested/b.txt")).unwrap(), b"world");
    assert!(src.join("a.txt").exists(), "copy must keep source");
}

#[test]
fn copy_conflicts_skip_keep_both_replace() {
    let root = TempDir::new("conflict");
    let src = root.path().join("a.txt");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(&src, b"new").unwrap();
    fs::write(dest.join("a.txt"), b"old").unwrap();

    let ops = FsOps::new();
    let source = vec![src.to_string_lossy().into_owned()];
    let dest_str = dest.to_string_lossy().into_owned();

    let skipped = ops.copy(&source, &dest_str, ConflictAction::Skip).unwrap();
    assert_eq!(skipped.skipped, source);
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"old");

    let both = ops
        .copy(&source, &dest_str, ConflictAction::KeepBoth)
        .unwrap();
    assert_eq!(
        both.completed,
        vec![dest.join("a (1).txt").to_string_lossy().into_owned()]
    );
    let both_again = ops
        .copy(&source, &dest_str, ConflictAction::KeepBoth)
        .unwrap();
    assert_eq!(
        both_again.completed,
        vec![dest.join("a (2).txt").to_string_lossy().into_owned()]
    );

    let replaced = ops
        .copy(&source, &dest_str, ConflictAction::Replace)
        .unwrap();
    assert_eq!(
        replaced.completed,
        vec![dest.join("a.txt").to_string_lossy().into_owned()]
    );
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"new");
}

#[test]
fn copy_keep_both_for_directory_uses_whole_name() {
    let root = TempDir::new("keepboth-dir");
    let src = root.path().join("folder.v1");
    let dest = root.path().join("dest");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir(&dest).unwrap();
    fs::create_dir(dest.join("folder.v1")).unwrap();

    let ops = FsOps::new();
    let report = ops
        .copy(
            &[src.to_string_lossy().into_owned()],
            &dest.to_string_lossy(),
            ConflictAction::KeepBoth,
        )
        .unwrap();

    assert_eq!(
        report.completed,
        vec![dest.join("folder.v1 (1)").to_string_lossy().into_owned()]
    );
}

#[test]
fn copy_replace_older_only_when_source_is_newer() {
    let root = TempDir::new("older");
    let src = root.path().join("a.txt");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("a.txt"), b"old").unwrap();
    sleep(Duration::from_millis(30));
    fs::write(&src, b"new").unwrap();

    let ops = FsOps::new();
    let source = vec![src.to_string_lossy().into_owned()];
    let dest_str = dest.to_string_lossy().into_owned();

    let newer = ops
        .copy(&source, &dest_str, ConflictAction::ReplaceOlder)
        .unwrap();
    assert_eq!(
        newer.completed,
        vec![dest.join("a.txt").to_string_lossy().into_owned()]
    );
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"new");

    // 源文件修改时间早于目标：跳过。
    sleep(Duration::from_millis(30));
    fs::write(dest.join("a.txt"), b"newer-dest").unwrap();
    let older = ops
        .copy(&source, &dest_str, ConflictAction::ReplaceOlder)
        .unwrap();
    assert_eq!(older.skipped, source);
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"newer-dest");
}

#[test]
fn move_entries_moves_source_and_skips_same_location() {
    let root = TempDir::new("move");
    let src = root.path().join("m.txt");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(&src, b"data").unwrap();

    let ops = FsOps::new();
    let report = ops
        .move_entries(
            &[src.to_string_lossy().into_owned()],
            &dest.to_string_lossy(),
            ConflictAction::Skip,
        )
        .unwrap();

    assert_eq!(
        report.completed,
        vec![dest.join("m.txt").to_string_lossy().into_owned()]
    );
    assert!(!src.exists());
    assert_eq!(fs::read(dest.join("m.txt")).unwrap(), b"data");

    let same = ops
        .move_entries(
            &[dest.join("m.txt").to_string_lossy().into_owned()],
            &dest.to_string_lossy(),
            ConflictAction::Skip,
        )
        .unwrap();
    assert_eq!(same.skipped.len(), 1);
    assert!(dest.join("m.txt").exists());
}

#[test]
fn delete_to_trash_moves_and_avoids_name_collision() {
    let root = TempDir::new("trash");
    let trash = root.path().join("trash");
    let src = root.path().join("a.txt");
    fs::write(&src, b"one").unwrap();
    let ops = FsOps::with_trash_dir(&trash);

    let first = ops
        .delete_to_trash(&[src.to_string_lossy().into_owned()])
        .unwrap();
    assert_eq!(
        first.completed,
        vec![trash.join("a.txt").to_string_lossy().into_owned()]
    );
    assert!(!src.exists());

    fs::write(&src, b"two").unwrap();
    let second = ops
        .delete_to_trash(&[src.to_string_lossy().into_owned()])
        .unwrap();
    assert_eq!(
        second.completed,
        vec![trash.join("a (1).txt").to_string_lossy().into_owned()]
    );
    assert_eq!(fs::read(trash.join("a.txt")).unwrap(), b"one");
    assert_eq!(fs::read(trash.join("a (1).txt")).unwrap(), b"two");
}

#[test]
fn create_folder_and_rename_validate_names() {
    let root = TempDir::new("names");
    let ops = FsOps::new();

    let created = ops
        .create_folder(&root.path().to_string_lossy(), "新建文件夹")
        .unwrap();
    assert!(Path::new(&created).is_dir());
    assert!(ops
        .create_folder(&root.path().to_string_lossy(), "")
        .is_err());
    assert!(ops
        .create_folder(&root.path().to_string_lossy(), "../x")
        .is_err());

    let renamed = ops.rename(&created, "renamed").unwrap();
    assert!(Path::new(&renamed).is_dir());
    assert!(!Path::new(&created).exists());

    let other = ops
        .create_folder(&root.path().to_string_lossy(), "other")
        .unwrap();
    assert!(ops.rename(&other, "renamed").is_err());
    assert!(ops.rename(&other, "a/b").is_err());
}

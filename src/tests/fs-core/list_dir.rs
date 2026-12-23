use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use contracts::{
    Cancellation, DirectoryListing, EntryKind, ErrorCode, IconClassifier, IconDescriptor,
    ListDirRequest,
};
use fs_core::{CancelRegistry, FsCore};

struct StubClassifier;

impl IconClassifier for StubClassifier {
    fn classify(&self, _path: &str, _kind: EntryKind) -> IconDescriptor {
        IconDescriptor::fallback()
    }
}

fn fs_core() -> FsCore {
    FsCore::new(
        Arc::new(StubClassifier),
        Arc::new(CancelRegistry::default()),
    )
}

fn fs_core_with(cancellation: Arc<dyn Cancellation>) -> FsCore {
    FsCore::new(Arc::new(StubClassifier), cancellation)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "finder-rust-fs-core-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(path: &Path, include_hidden: bool) -> ListDirRequest {
    ListDirRequest {
        path: path.to_string_lossy().into_owned(),
        include_hidden,
        offset: 0,
        limit: None,
        request_id: None,
    }
}

#[test]
fn lists_directory_with_dirs_first_and_skips_hidden() {
    let dir = TempDir::new("basic");
    fs::create_dir(dir.0.join("beta")).unwrap();
    fs::write(dir.0.join("Alpha.txt"), b"hi").unwrap();
    fs::write(dir.0.join(".hidden"), b"x").unwrap();

    let res = fs_core().list_dir(&request(&dir.0, false)).unwrap();
    let names: Vec<_> = res.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["beta", "Alpha.txt"]);
    assert_eq!(res.entries[0].kind, EntryKind::Directory);
    assert_eq!(res.entries[1].size, 2);
    assert_eq!(res.entries[1].icon, IconDescriptor::fallback());
    assert_eq!(res.total, 2);
    assert_eq!(res.next_offset, None);
}

#[test]
fn pagination_returns_stable_order_and_next_offset() {
    let dir = TempDir::new("pages");
    for i in 0..5 {
        fs::write(dir.0.join(format!("file{i}.txt")), b"x").unwrap();
    }

    let mut seen = Vec::new();
    let mut offset = 0;
    loop {
        let mut req = request(&dir.0, false);
        req.offset = offset;
        req.limit = Some(2);
        let res = fs_core().list_dir(&req).unwrap();
        assert_eq!(res.total, 5);
        seen.extend(res.entries.iter().map(|e| e.name.clone()));
        match res.next_offset {
            Some(next) => offset = next,
            None => break,
        }
    }
    assert_eq!(
        seen,
        vec![
            "file0.txt",
            "file1.txt",
            "file2.txt",
            "file3.txt",
            "file4.txt"
        ]
    );
}

#[test]
fn offset_past_total_returns_empty_page() {
    let dir = TempDir::new("past-end");
    fs::write(dir.0.join("only.txt"), b"x").unwrap();
    let mut req = request(&dir.0, false);
    req.offset = 99;
    let res = fs_core().list_dir(&req).unwrap();
    assert!(res.entries.is_empty());
    assert_eq!(res.total, 1);
    assert_eq!(res.next_offset, None);
}

#[test]
fn cancelled_request_returns_cancelled_error() {
    let dir = TempDir::new("cancel");
    fs::write(dir.0.join("a.txt"), b"x").unwrap();
    let cancellation = Arc::new(CancelRegistry::default());
    let mut req = request(&dir.0, false);
    req.request_id = Some("req-1".into());
    cancellation.cancel("req-1");

    let err = fs_core_with(cancellation).list_dir(&req).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
}

#[test]
fn include_hidden_returns_dotfiles() {
    let dir = TempDir::new("hidden");
    fs::write(dir.0.join(".env"), b"x").unwrap();

    let res = fs_core().list_dir(&request(&dir.0, true)).unwrap();
    assert_eq!(res.entries.len(), 1);
    assert!(res.entries[0].is_hidden);
}

#[test]
fn missing_path_maps_to_not_found() {
    let err = fs_core()
        .list_dir(&ListDirRequest {
            path: "/definitely/not/here".into(),
            include_hidden: false,
            offset: 0,
            limit: None,
            request_id: None,
        })
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn file_path_is_rejected_as_invalid_path() {
    let dir = TempDir::new("file");
    let file = dir.0.join("plain.txt");
    fs::write(&file, b"x").unwrap();

    let err = fs_core().list_dir(&request(&file, false)).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidPath);
}

#[cfg(unix)]
#[test]
fn symlink_to_directory_is_listed_as_directory() {
    let dir = TempDir::new("symlink-dir");
    let target = dir.0.join("target");
    fs::create_dir(&target).unwrap();
    std::os::unix::fs::symlink(&target, dir.0.join("alias")).unwrap();

    let res = fs_core().list_dir(&request(&dir.0, false)).unwrap();
    let alias = res
        .entries
        .iter()
        .find(|entry| entry.name == "alias")
        .unwrap();
    assert_eq!(alias.kind, EntryKind::Directory);
    // 软链图标带 alias 角标。
    assert_eq!(
        alias.icon,
        IconDescriptor::Composite {
            base: Box::new(IconDescriptor::fallback()),
            badge: "alias".into(),
        }
    );
}

#[cfg(unix)]
#[test]
fn symlink_to_file_gets_alias_badge() {
    let dir = TempDir::new("symlink-file");
    let target = dir.0.join("target.txt");
    fs::write(&target, b"x").unwrap();
    std::os::unix::fs::symlink(&target, dir.0.join("link")).unwrap();

    let res = fs_core().list_dir(&request(&dir.0, false)).unwrap();
    let link = res
        .entries
        .iter()
        .find(|entry| entry.name == "link")
        .unwrap();
    assert_eq!(link.kind, EntryKind::Symlink);
    assert!(matches!(
        &link.icon,
        IconDescriptor::Composite { badge, .. } if badge == "alias"
    ));
    let target_entry = res
        .entries
        .iter()
        .find(|entry| entry.name == "target.txt")
        .unwrap();
    assert!(!matches!(
        target_entry.icon,
        IconDescriptor::Composite { .. }
    ));
}

#[test]
fn alias_file_gets_alias_badge() {
    let dir = TempDir::new("alias-file");
    fs::write(dir.0.join("bookmark"), b"book\0\0\0\0mark").unwrap();
    fs::write(dir.0.join("plain.txt"), b"plain").unwrap();

    let res = fs_core().list_dir(&request(&dir.0, false)).unwrap();
    let alias = res
        .entries
        .iter()
        .find(|entry| entry.name == "bookmark")
        .unwrap();
    assert!(matches!(
        &alias.icon,
        IconDescriptor::Composite { badge, .. } if badge == "alias"
    ));
    let plain = res
        .entries
        .iter()
        .find(|entry| entry.name == "plain.txt")
        .unwrap();
    assert!(!matches!(plain.icon, IconDescriptor::Composite { .. }));
}

#[test]
fn stream_dir_emits_bounded_batches_with_final_total() {
    let dir = TempDir::new("stream");
    for i in 0..7 {
        fs::write(dir.0.join(format!("file{i}.txt")), b"x").unwrap();
    }
    let mut req = request(&dir.0, false);
    req.limit = Some(2);
    req.request_id = Some("stream-1".into());
    let mut batches = Vec::new();
    fs_core()
        .stream_dir(&req, &mut |batch| {
            batches.push(batch);
            true
        })
        .unwrap();
    assert!(batches.len() >= 2);
    assert!(batches.iter().all(|batch| batch.entries.len() <= 2));
    assert_eq!(batches.last().unwrap().total, 7);
    assert!(batches.last().unwrap().is_final);
    let names: Vec<String> = batches
        .into_iter()
        .flat_map(|batch| batch.entries.into_iter().map(|entry| entry.name))
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        vec![
            "file0.txt",
            "file1.txt",
            "file2.txt",
            "file3.txt",
            "file4.txt",
            "file5.txt",
            "file6.txt"
        ]
    );
}

#[test]
fn stream_dir_stops_when_consumer_closes() {
    let dir = TempDir::new("stream-stop");
    for i in 0..5 {
        fs::write(dir.0.join(format!("file{i}.txt")), b"x").unwrap();
    }
    let mut req = request(&dir.0, false);
    req.limit = Some(1);
    let mut calls = 0;
    fs_core()
        .stream_dir(&req, &mut |_| {
            calls += 1;
            false
        })
        .unwrap();
    assert_eq!(calls, 1);
}

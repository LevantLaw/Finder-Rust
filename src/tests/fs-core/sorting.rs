// 排序规则：目录优先，名称按不区分大小写升序。
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{DirectoryListing, EntryKind, IconClassifier, IconDescriptor, ListDirRequest};
use fs_core::{CancelRegistry, FsCore};

struct PlainClassifier;

impl IconClassifier for PlainClassifier {
    fn classify(&self, _path: &str, _kind: EntryKind) -> IconDescriptor {
        IconDescriptor::fallback()
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fs-core-sort-{tag}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sort_folders_first_then_case_insensitive_name() {
    let dir = temp_dir("sort");
    for name in ["b.txt", "A.txt", "c.txt"] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    fs::create_dir(dir.join("Zeta")).unwrap();
    fs::create_dir(dir.join("alpha")).unwrap();
    fs::create_dir(dir.join("Beta")).unwrap();

    let core = FsCore::new(
        Arc::new(PlainClassifier),
        Arc::new(CancelRegistry::default()),
    );
    let res = core
        .list_dir(&ListDirRequest {
            path: dir.to_string_lossy().into_owned(),
            include_hidden: false,
            offset: 0,
            limit: None,
            request_id: None,
        })
        .unwrap();
    let names: Vec<_> = res.entries.into_iter().map(|e| e.name).collect();

    assert_eq!(&names[..3], ["alpha", "Beta", "Zeta"]);
    assert_eq!(&names[3..], ["A.txt", "b.txt", "c.txt"]);

    fs::remove_dir_all(dir).ok();
}

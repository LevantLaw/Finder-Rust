// 100k 行性能基准：默认忽略，用 `cargo test -p fs-core --release --test perf_100k -- --ignored --nocapture` 运行。
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use contracts::{DirectoryListing, EntryKind, IconClassifier, IconDescriptor, ListDirRequest};
use fs_core::{CancelRegistry, FsCore};

struct PlainClassifier;

impl IconClassifier for PlainClassifier {
    fn classify(&self, _path: &str, _kind: EntryKind) -> IconDescriptor {
        IconDescriptor::fallback()
    }
}

fn create_files(count: usize) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fs-core-perf-{count}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    for i in 0..count {
        File::create(dir.join(format!("file-{i:06}.txt"))).unwrap();
    }
    dir
}

fn measure(dir: &Path) -> f64 {
    let core = FsCore::new(
        Arc::new(PlainClassifier),
        Arc::new(CancelRegistry::default()),
    );
    let req = ListDirRequest {
        path: dir.to_string_lossy().into_owned(),
        include_hidden: false,
        offset: 0,
        limit: None,
        request_id: None,
    };
    let started = Instant::now();
    let mut offset = 0u32;
    let mut total_seen = 0usize;
    loop {
        let res = core
            .list_dir(&ListDirRequest {
                offset,
                request_id: Some("perf-open".into()),
                ..req.clone()
            })
            .unwrap();
        total_seen += res.entries.len();
        match res.next_offset {
            Some(next) => offset = next,
            None => {
                assert_eq!(res.total as usize, total_seen);
                break;
            }
        }
    }
    started.elapsed().as_secs_f64()
}

#[test]
#[ignore]
fn perf_open_1k_and_100k_dirs() {
    for (count, baseline) in [(1_000usize, 0.10), (100_000, 0.59)] {
        let dir = create_files(count);
        let elapsed = measure(&dir);
        fs::remove_dir_all(&dir).ok();
        println!("{count} files: {elapsed:.3}s (baseline {baseline:.2}s)");
    }
}

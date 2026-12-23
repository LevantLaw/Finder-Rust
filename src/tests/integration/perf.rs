// 性能基准：默认忽略，用 `cargo test -p integration-tests --release --test perf -- --ignored --nocapture` 运行。
// 只在本进程创建的临时目录里读写；跨卷基准由环境变量 FINDER_RUST_PERF_CROSS_VOL 指定另一个卷上的临时目录。
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use contracts::{
    ConflictAction, DirectoryListing, DiskService, EntryKind, FileOps, IconClassifier,
    IconDescriptor, ListDirRequest, SearchIndex, SearchRequest,
};
use fs_core::stats::FolderStatsCache;
use fs_core::{CancelRegistry, FsCore, FsOps};
use search::SqliteSearch;
use system::SystemManager;

struct PlainClassifier;

impl IconClassifier for PlainClassifier {
    fn classify(&self, _path: &str, _kind: EntryKind) -> IconDescriptor {
        IconDescriptor::fallback()
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("finder-perf-{tag}-{nanos}"));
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

fn make_small_files(dir: &Path, count: usize, bytes: usize) {
    fs::create_dir_all(dir).unwrap();
    let payload = vec![b'a'; bytes];
    for i in 0..count {
        let mut file = File::create(dir.join(format!("f-{i:06}.txt"))).unwrap();
        file.write_all(&payload).unwrap();
    }
}

fn make_big_files(dir: &Path, count: usize, bytes: usize) {
    fs::create_dir_all(dir).unwrap();
    let payload = vec![b'b'; bytes];
    for i in 0..count {
        let mut file = File::create(dir.join(format!("big-{i:03}.bin"))).unwrap();
        file.write_all(&payload).unwrap();
    }
}

fn paths_in(dir: &Path) -> Vec<String> {
    let mut paths: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path().to_string_lossy().into_owned())
        .collect();
    paths.sort();
    paths
}

#[test]
#[ignore]
fn perf_copy_move_delete_small_files() {
    const COUNT: usize = 10_000;
    let root = TempDir::new("ops-small");
    let src = root.path().join("src");
    let dest = root.path().join("dest");
    fs::create_dir_all(&dest).unwrap();
    make_small_files(&src, COUNT, 4096);
    let ops = FsOps::new();

    let sources = paths_in(&src);
    let started = Instant::now();
    let report = ops
        .copy(&sources, dest.to_str().unwrap(), ConflictAction::Replace)
        .unwrap();
    let copy = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), COUNT);

    let copied = paths_in(&dest);
    let started = Instant::now();
    let report = ops.delete_permanent(&copied).unwrap();
    let delete = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), COUNT);

    let moved_dir = root.path().join("moved");
    fs::create_dir_all(&moved_dir).unwrap();
    let started = Instant::now();
    let report = ops
        .move_entries(
            &sources,
            moved_dir.to_str().unwrap(),
            ConflictAction::Replace,
        )
        .unwrap();
    let move_time = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), COUNT);

    println!(
        "PERF ops.small({COUNT} x 4KB): copy={copy:.3}s delete={delete:.3}s move={move_time:.3}s"
    );
}

#[test]
#[ignore]
fn perf_copy_big_files() {
    const COUNT: usize = 100;
    const SIZE: usize = 2 * 1024 * 1024;
    let root = TempDir::new("ops-big");
    let src = root.path().join("src");
    let dest = root.path().join("dest");
    fs::create_dir_all(&dest).unwrap();
    make_big_files(&src, COUNT, SIZE);
    let ops = FsOps::new();

    let sources = paths_in(&src);
    let started = Instant::now();
    let report = ops
        .copy(&sources, dest.to_str().unwrap(), ConflictAction::Replace)
        .unwrap();
    let copy = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), COUNT);

    let copied = paths_in(&dest);
    let started = Instant::now();
    ops.delete_permanent(&copied).unwrap();
    let delete = started.elapsed().as_secs_f64();

    println!("PERF ops.big({COUNT} x 2MB): copy={copy:.3}s delete={delete:.3}s");
}

fn make_large_file(path: &Path, bytes: u64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut file = File::create(path).unwrap();
    let chunk = vec![b'c'; 1024 * 1024];
    let mut written = 0u64;
    while written < bytes {
        let step = (bytes - written).min(chunk.len() as u64) as usize;
        file.write_all(&chunk[..step]).unwrap();
        written += step as u64;
    }
}

#[test]
#[ignore]
fn perf_large_files() {
    let ops = FsOps::new();
    let sizes: [(u64, &str); 3] = [
        (64 * 1024 * 1024, "64MB"),
        (256 * 1024 * 1024, "256MB"),
        (1024 * 1024 * 1024, "1GB"),
    ];
    let cross = std::env::var_os("FINDER_RUST_PERF_CROSS_VOL").map(PathBuf::from);
    let cross = cross.filter(|p| p.is_dir());
    for (bytes, label) in sizes {
        let root = TempDir::new("ops-large");
        let src_dir = root.path().join("src");
        let dest_dir = root.path().join("dest");
        let moved_dir = root.path().join("moved");
        fs::create_dir_all(&dest_dir).unwrap();
        fs::create_dir_all(&moved_dir).unwrap();
        let src = src_dir.join("large.bin");
        make_large_file(&src, bytes);
        let source = vec![src.to_string_lossy().into_owned()];

        let started = Instant::now();
        ops.copy(&source, dest_dir.to_str().unwrap(), ConflictAction::Replace)
            .unwrap();
        let copy = started.elapsed().as_secs_f64();

        let started = Instant::now();
        ops.move_entries(
            &source,
            moved_dir.to_str().unwrap(),
            ConflictAction::Replace,
        )
        .unwrap();
        let moved = started.elapsed().as_secs_f64();

        let started = Instant::now();
        ops.delete_permanent(&[moved_dir.join("large.bin").to_string_lossy().into_owned()])
            .unwrap();
        let delete = started.elapsed().as_secs_f64();
        ops.delete_permanent(&[dest_dir.join("large.bin").to_string_lossy().into_owned()])
            .unwrap();

        let mut line = format!(
            "PERF ops.large({label}): copy={copy:.3}s move={moved:.3}s delete={delete:.3}s"
        );
        if let Some(vol) = &cross {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let cross_dir = vol.join(format!("finder-perf-large-{nanos}"));
            fs::create_dir_all(&cross_dir).unwrap();
            let src2 = src_dir.join("large2.bin");
            make_large_file(&src2, bytes);
            let source2 = vec![src2.to_string_lossy().into_owned()];
            let started = Instant::now();
            let result = ops.copy(
                &source2,
                cross_dir.to_str().unwrap(),
                ConflictAction::Replace,
            );
            let cross_copy = started.elapsed().as_secs_f64();
            match result {
                Ok(report) if report.completed.len() == 1 => {
                    let mb = bytes as f64 / (1024.0 * 1024.0);
                    line.push_str(&format!(
                        " cross_copy={cross_copy:.3}s ({:.0}MB/s)",
                        mb / cross_copy.max(0.001)
                    ));
                    ops.delete_permanent(&[cross_dir
                        .join("large2.bin")
                        .to_string_lossy()
                        .into_owned()])
                        .unwrap();
                }
                other => {
                    line.push_str(&format!(" cross_copy=failed({other:?})"));
                }
            }
            ops.delete_permanent(&[src2.to_string_lossy().into_owned()])
                .unwrap();
            fs::remove_dir_all(&cross_dir).ok();
        }
        println!("{line}");
    }
}

#[test]
#[ignore]
fn perf_cross_volume() {
    let Some(target) = std::env::var_os("FINDER_RUST_PERF_CROSS_VOL") else {
        println!("PERF ops.cross: skipped (FINDER_RUST_PERF_CROSS_VOL not set)");
        return;
    };
    let target = PathBuf::from(target);
    if !target.is_dir() {
        println!(
            "PERF ops.cross: skipped ({} is not a directory)",
            target.display()
        );
        return;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = TempDir::new("ops-cross");
    let src = root.path().join("src");
    let small_dest = target.join(format!("finder-perf-cross-small-{nanos}"));
    let big_dest = target.join(format!("finder-perf-cross-big-{nanos}"));
    let moved = target.join(format!("finder-perf-cross-move-{nanos}"));
    fs::create_dir_all(&small_dest).unwrap();
    fs::create_dir_all(&big_dest).unwrap();
    fs::create_dir_all(&moved).unwrap();
    make_small_files(&src.join("small"), 1_000, 4096);
    make_big_files(&src.join("big"), 20, 2 * 1024 * 1024);
    let ops = FsOps::new();

    let small_sources = paths_in(&src.join("small"));
    let started = Instant::now();
    let report = ops
        .copy(
            &small_sources,
            small_dest.to_str().unwrap(),
            ConflictAction::Replace,
        )
        .unwrap();
    let small_copy = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), small_sources.len());

    let big_sources = paths_in(&src.join("big"));
    let started = Instant::now();
    let report = ops
        .copy(
            &big_sources,
            big_dest.to_str().unwrap(),
            ConflictAction::Replace,
        )
        .unwrap();
    let big_copy = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), big_sources.len());

    let started = Instant::now();
    let report = ops
        .move_entries(
            &small_sources,
            moved.to_str().unwrap(),
            ConflictAction::Replace,
        )
        .unwrap();
    let small_move = started.elapsed().as_secs_f64();
    assert_eq!(report.completed.len(), small_sources.len());

    ops.delete_permanent(&paths_in(&small_dest)).unwrap();
    ops.delete_permanent(&paths_in(&big_dest)).unwrap();
    ops.delete_permanent(&paths_in(&moved)).unwrap();
    println!(
        "PERF ops.cross: small_copy(1000 x 4KB)={small_copy:.3}s big_copy(20 x 2MB)={big_copy:.3}s small_move(1000 x 4KB)={small_move:.3}s"
    );
}

fn search_request(query: &str, root: &Path) -> SearchRequest {
    SearchRequest {
        query: query.to_owned(),
        root: Some(root.to_string_lossy().into_owned()),
        limit: None,
        options: None,
    }
}

fn stream_once(index: &SqliteSearch, request: &SearchRequest, id: &str) -> f64 {
    let started = Instant::now();
    index.search_stream(request, id, &mut |_| {}).unwrap();
    started.elapsed().as_secs_f64()
}

fn make_search_corpus(dir: &Path, count: usize) {
    fs::create_dir_all(dir).unwrap();
    let body = "alpha beta gamma delta 项目 计划 文档 rust 文件管理器 搜索 性能 基准 测试\n";
    for i in 0..count {
        let sub = dir.join(format!("sub-{:02}", i % 20));
        if i < 20 {
            fs::create_dir_all(&sub).unwrap();
        }
        fs::write(sub.join(format!("note-{i:05}.txt")), format!("{body}{i}\n")).unwrap();
    }
}

#[test]
#[ignore]
fn perf_search_repeat_and_short_query() {
    const COUNT: usize = 2_000;
    let root = TempDir::new("search");
    let corpus = root.path().join("corpus");
    make_search_corpus(&corpus, COUNT);
    let index = SqliteSearch::open(&root.path().join("index.db")).unwrap();

    let first = stream_once(&index, &search_request("rust", &corpus), "first");
    let repeat = stream_once(&index, &search_request("rust", &corpus), "repeat");
    let other_query = stream_once(&index, &search_request("gamma", &corpus), "other");
    let short = stream_once(&index, &search_request("计划", &corpus), "short");

    println!(
        "PERF search({COUNT} files): first={first:.3}s repeat_same_query={repeat:.3}s repeat_other_query={other_query:.3}s short_query={short:.3}s"
    );
}

#[test]
#[ignore]
fn perf_search_content_extraction() {
    const COUNT: usize = 200;
    let root = TempDir::new("search-content");
    let corpus = root.path().join("corpus");
    fs::create_dir_all(&corpus).unwrap();
    let line = "这是用于测试正文提取的内容，包含中文与 english words，用来衡量纯文本索引速度。\n";
    for i in 0..COUNT {
        let mut text = String::with_capacity(64 * 1024);
        while text.len() < 64 * 1024 {
            text.push_str(line);
        }
        text.push_str(&format!("unique-marker-{i}\n"));
        fs::write(corpus.join(format!("doc-{i:04}.txt")), text).unwrap();
    }
    let index = SqliteSearch::open(&root.path().join("index.db")).unwrap();

    let first = stream_once(
        &index,
        &search_request("unique-marker-7", &corpus),
        "content-first",
    );
    let repeat = stream_once(
        &index,
        &search_request("unique-marker-7", &corpus),
        "content-repeat",
    );
    let hits = index
        .search(&search_request("unique-marker-7", &corpus))
        .unwrap();
    assert!(!hits.is_empty());
    println!("PERF search.content({COUNT} x 64KB text): first={first:.3}s repeat={repeat:.3}s");
}

fn list_dir_time(dir: &Path) -> f64 {
    let core = FsCore::new(
        Arc::new(PlainClassifier),
        Arc::new(CancelRegistry::default()),
    );
    let request = ListDirRequest {
        path: dir.to_string_lossy().into_owned(),
        include_hidden: false,
        offset: 0,
        limit: None,
        request_id: Some("perf-list".into()),
    };
    let started = Instant::now();
    let mut offset = 0u32;
    loop {
        let res = core
            .list_dir(&ListDirRequest {
                offset,
                request_id: Some("perf-list".into()),
                ..request.clone()
            })
            .unwrap();
        match res.next_offset {
            Some(next) => offset = next,
            None => break,
        }
    }
    started.elapsed().as_secs_f64()
}

fn folder_size_walk_time(dir: &Path) -> (f64, u64) {
    fn walk(dir: &Path, total: &mut u64) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, total);
            } else if meta.is_file() {
                *total += meta.len();
            }
        }
    }
    let started = Instant::now();
    let mut total = 0u64;
    walk(dir, &mut total);
    (started.elapsed().as_secs_f64(), total)
}

#[test]
#[ignore]
fn perf_list_dir_and_folder_size() {
    for count in [10_000usize, 100_000] {
        let dir = TempDir::new("list");
        for i in 0..count {
            File::create(dir.path().join(format!("file-{i:06}.txt"))).unwrap();
        }
        let list = list_dir_time(dir.path());
        let (walk, total) = folder_size_walk_time(dir.path());
        println!(
            "PERF list_dir({count} files): list={list:.3}s folder_size_walk={walk:.3}s (bytes={total})"
        );
    }
}

#[test]
#[ignore]
fn perf_disk_capacity() {
    let manager = SystemManager::new();
    let started = Instant::now();
    let disks = manager.list_disks().unwrap();
    let first = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let _ = manager.list_disks().unwrap();
    let second = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let capacity = system::disk::read_capacity("/");
    let capacity_time = started.elapsed().as_secs_f64();
    println!(
        "PERF disk: list_disks_first={first:.4}s list_disks_second={second:.4}s read_capacity('/')={capacity_time:.4}s disks={} cap_total={}",
        disks.len(),
        capacity.map_or(0, |c| c.total)
    );
}

#[test]
#[ignore]
fn perf_folder_stats() {
    let root = TempDir::new("folder-stats");
    let dir = root.path().join("tree");
    for bucket in 0..20 {
        let sub = dir.join(format!("bucket-{bucket}"));
        fs::create_dir_all(&sub).unwrap();
        for i in 0..500 {
            let file = sub.join(format!(
                "file-{i}.{}",
                if i % 3 == 0 { "txt" } else { "bin" }
            ));
            fs::write(&file, b"0123456789").unwrap();
        }
    }
    let cache = FolderStatsCache::new();
    let started = Instant::now();
    let stats = cache.stats(&dir).unwrap();
    let first = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let cached = cache.stats(&dir).unwrap();
    let second = started.elapsed().as_secs_f64();
    assert_eq!(stats, cached);
    println!(
        "PERF folder_stats(10000 files): first={first:.4}s cached={second:.6}s bytes={} files={} dirs={} types={}",
        stats.bytes,
        stats.files,
        stats.dirs,
        stats.by_extension.len()
    );
}

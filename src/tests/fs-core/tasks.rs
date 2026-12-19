use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use contracts::{ConflictAction, TaskKind, TaskQueue, TaskStatus};
use fs_core::{FsOps, TaskRunner};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fs-core-tasks-{tag}-{nanos}"));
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

fn runner(trash: &Path) -> TaskRunner {
    TaskRunner::new(Arc::new(FsOps::with_trash_dir(trash)))
}

fn s(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn copy_task_progress_and_undo() {
    let root = TempDir::new("copy");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let sources: Vec<String> = ["a.txt", "b.txt", "c.txt"]
        .iter()
        .map(|name| {
            let path = root.path().join(name);
            fs::write(&path, name).unwrap();
            s(path)
        })
        .collect();
    let queue = runner(&root.path().join("trash"));
    let id = queue
        .enqueue(
            TaskKind::Copy,
            sources,
            Some(s(dest.clone())),
            ConflictAction::Skip,
        )
        .unwrap();
    queue.start(&id).unwrap();

    let snap = &queue.snapshot()[0];
    assert_eq!(snap.status, TaskStatus::Completed);
    assert_eq!((snap.total, snap.completed, snap.failed), (3, 3, 0));
    assert!(snap.can_undo);
    assert!(dest.join("a.txt").exists() && dest.join("c.txt").exists());

    queue.undo(&id).unwrap();
    let snap = &queue.snapshot()[0];
    assert_eq!(snap.status, TaskStatus::Undone);
    assert!(!dest.join("a.txt").exists());
    assert!(root.path().join("a.txt").exists(), "撤销复制不能删源文件");
}

#[test]
fn move_and_trash_tasks_undo_restores_sources() {
    let root = TempDir::new("move");
    let dest = root.path().join("dest");
    let trash = root.path().join("trash");
    fs::create_dir(&dest).unwrap();
    let src = root.path().join("m.txt");
    fs::write(&src, b"data").unwrap();

    let queue = runner(&trash);
    let move_id = queue
        .enqueue(
            TaskKind::Move,
            vec![s(src.clone())],
            Some(s(dest.clone())),
            ConflictAction::Skip,
        )
        .unwrap();
    queue.start(&move_id).unwrap();
    assert!(dest.join("m.txt").exists() && !src.exists());
    queue.undo(&move_id).unwrap();
    assert!(src.exists() && !dest.join("m.txt").exists());

    let trash_id = queue
        .enqueue(
            TaskKind::Trash,
            vec![s(src.clone())],
            None,
            ConflictAction::Skip,
        )
        .unwrap();
    queue.start(&trash_id).unwrap();
    assert!(!src.exists() && trash.join("m.txt").exists());
    queue.undo(&trash_id).unwrap();
    assert!(src.exists() && !trash.join("m.txt").exists());
}

#[test]
fn pause_blocks_until_resume_and_cancel_stops_remaining() {
    let root = TempDir::new("control");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let src = root.path().join("p.txt");
    fs::write(&src, b"x").unwrap();
    let queue = Arc::new(runner(&root.path().join("trash")));
    let id = queue
        .enqueue(
            TaskKind::Copy,
            vec![s(src)],
            Some(s(dest)),
            ConflictAction::KeepBoth,
        )
        .unwrap();

    queue.pause(&id).unwrap();
    let q = Arc::clone(&queue);
    let worker_id = id.clone();
    let handle = thread::spawn(move || q.start(&worker_id));
    thread::sleep(Duration::from_millis(40));
    assert_eq!(queue.snapshot()[0].status, TaskStatus::Paused);
    queue.resume(&id).unwrap();
    handle.join().unwrap().unwrap();
    assert_eq!(queue.snapshot()[0].status, TaskStatus::Completed);

    let dest2 = root.path().join("dest2");
    fs::create_dir(&dest2).unwrap();
    let missing = root.path().join("not-there.txt");
    let cancel_id = queue
        .enqueue(
            TaskKind::Copy,
            vec![s(missing)],
            Some(s(dest2)),
            ConflictAction::Skip,
        )
        .unwrap();
    queue.cancel(&cancel_id).unwrap();
    queue.start(&cancel_id).unwrap();
    let snap = queue
        .snapshot()
        .into_iter()
        .find(|t| t.id == cancel_id)
        .unwrap();
    assert_eq!(snap.status, TaskStatus::Cancelled);
    assert_eq!(snap.completed, 0);
}

#[test]
fn failed_item_can_be_retried() {
    let root = TempDir::new("retry");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let src = root.path().join("late.txt");
    let queue = runner(&root.path().join("trash"));
    let id = queue
        .enqueue(
            TaskKind::Copy,
            vec![s(src.clone())],
            Some(s(dest.clone())),
            ConflictAction::Skip,
        )
        .unwrap();
    queue.start(&id).unwrap();
    assert_eq!(queue.snapshot()[0].status, TaskStatus::Failed);
    assert_eq!(queue.snapshot()[0].failed, 1);

    fs::write(&src, b"now exists").unwrap();
    queue.retry(&id).unwrap();
    queue.start(&id).unwrap();
    let snap = &queue.snapshot()[0];
    assert_eq!(snap.status, TaskStatus::Completed);
    assert_eq!(snap.failed, 0);
    assert_eq!(snap.completed, 1);
    assert!(dest.join("late.txt").exists());
}

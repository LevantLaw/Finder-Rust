// 跨 crate 集成测试。
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{
    AppError, BatchRenameOptions, BatchRenameRequest, BatchRenameRule, BatchRenameService,
    DeliveryService, DirectoryListing, EntryKind, FileEntry, IconClassifier, IconDescriptor,
    ListDirRequest, NetworkService, SearchIndex, SearchRequest, SettingsStore, TagStore,
};
use delivery::DeliveryManager;
use fs_core::{CancelRegistry, FsCore};
use network::NetworkManager;
use rename::RenameManager;
use search::SqliteSearch;
use tags::SqliteTags;

struct PlainClassifier;

impl IconClassifier for PlainClassifier {
    fn classify(&self, _path: &str, _kind: EntryKind) -> IconDescriptor {
        IconDescriptor::fallback()
    }
}

struct MemSettings(Mutex<Vec<(String, String)>>);

impl SettingsStore for MemSettings {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone()))
    }
    fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        let mut guard = self.0.lock().unwrap();
        guard.retain(|(k, _)| k != key);
        guard.push((key.to_string(), value.to_string()));
        Ok(())
    }
    fn get_directory_preferences(&self, _path: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
    fn save_directory_preferences(&self, _path: &str, _json: &str) -> Result<(), AppError> {
        Ok(())
    }
    fn remove_directory_preferences(&self, _path: &str) -> Result<(), AppError> {
        Ok(())
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("integration-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn browse_sorts_folders_first_and_hides_dotfiles() {
    let dir = temp_dir("browse");
    fs::write(dir.join("b.txt"), b"b").unwrap();
    fs::write(dir.join("A.txt"), b"a").unwrap();
    fs::write(dir.join(".hidden"), b"h").unwrap();
    fs::create_dir(dir.join("Zeta")).unwrap();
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
    assert_eq!(res.total, 3);
    let names: Vec<_> = res.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["Zeta", "A.txt", "b.txt"]);
    assert_eq!(res.entries[0].kind, EntryKind::Directory);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn search_indexes_names_and_content() {
    let dir = temp_dir("search");
    fs::write(dir.join("notes.txt"), "hello rust world").unwrap();
    fs::write(dir.join("other.txt"), "nothing here").unwrap();
    let index = SqliteSearch::open_in_memory().unwrap();
    let status = index
        .index_directory(dir.to_string_lossy().as_ref())
        .unwrap();
    assert_eq!(status.indexed, 2);
    let hits = index
        .search(&SearchRequest {
            query: "rust".into(),
            root: None,
            limit: None,
            options: None,
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "notes.txt");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn batch_rename_preview_chains_rules() {
    let settings = Arc::new(MemSettings(Mutex::new(Vec::new())));
    let manager = RenameManager::new(settings);
    let entries = vec![
        FileEntry {
            name: "a.txt".into(),
            path: "/tmp/a.txt".into(),
            kind: EntryKind::File,
            size: 1,
            modified_ms: Some(0),
            created_ms: Some(0),
            accessed_ms: None,
            is_hidden: false,
            icon: IconDescriptor::FileType {
                key: "txt".into(),
                badge: None,
            },
        },
        FileEntry {
            name: "b.txt".into(),
            path: "/tmp/b.txt".into(),
            kind: EntryKind::File,
            size: 1,
            modified_ms: Some(0),
            created_ms: Some(0),
            accessed_ms: None,
            is_hidden: false,
            icon: IconDescriptor::FileType {
                key: "txt".into(),
                badge: None,
            },
        },
    ];
    let rules: Vec<BatchRenameRule> = vec![
        serde_json::from_value(serde_json::json!({"type": "addPrefix", "prefixText": "img_"})).unwrap(),
        serde_json::from_value(serde_json::json!({"type": "sequence", "sequenceStart": 1, "sequencePadding": 2, "placement": "after", "separator": "_"})).unwrap(),
    ];
    let plan = manager
        .preview(&BatchRenameRequest {
            entries,
            rules,
            options: BatchRenameOptions::default(),
            excluded_paths: vec![],
            manual_names: HashMap::new(),
            captured_at: 0,
            photo_dates: HashMap::new(),
        })
        .unwrap();
    let names: Vec<_> = plan.items.iter().map(|i| i.new_name.as_str()).collect();
    assert_eq!(names, vec!["img_a_01.txt", "img_b_02.txt"]);
    assert!(plan.can_execute);
}

#[test]
fn tags_assign_and_filter() {
    let store = SqliteTags::open_in_memory().unwrap();
    let tag = store.create_tag("工作", None).unwrap();
    store
        .set_tags("/tmp/a.txt", std::slice::from_ref(&tag.id))
        .unwrap();
    assert_eq!(store.tags_for("/tmp/a.txt").unwrap().len(), 1);
    assert_eq!(store.paths_for_tag(&tag.id).unwrap(), vec!["/tmp/a.txt"]);
    store.set_rating("/tmp/a.txt", 4).unwrap();
    assert_eq!(store.rating_for("/tmp/a.txt").unwrap(), 4);
}

#[test]
fn network_parses_smb_webdav_and_rejects_unknown() {
    let settings = Arc::new(MemSettings(Mutex::new(Vec::new())));
    let manager = NetworkManager::new(settings);
    let smb = manager
        .parse_mount_address("smb://alice:pw@nas.local/share/docs")
        .unwrap();
    assert_eq!(smb.host, "nas.local");
    assert_eq!(smb.share, "share/docs");
    assert_eq!(smb.username.as_deref(), Some("alice"));
    let webdav = manager
        .parse_mount_address("webdav://files.example.com:8080/dav/home")
        .unwrap();
    assert_eq!(webdav.port, Some(8080));
    assert!(manager.parse_mount_address("ftp://host/x").is_err());
}

#[test]
fn delivery_staging_dedupes_and_clears() {
    let settings = Arc::new(MemSettings(Mutex::new(Vec::new())));
    let manager = DeliveryManager::new(settings);
    let entries = manager
        .add_staging(vec![
            "/tmp/a.txt".into(),
            "/tmp/b.txt".into(),
            "/tmp/a.txt".into(),
        ])
        .unwrap();
    assert_eq!(entries.len(), 2);
    let id = entries[0].id.clone();
    assert_eq!(manager.remove_staging(&id).unwrap().len(), 1);
    manager.clear_staging().unwrap();
    assert!(manager.list_staging().unwrap().is_empty());
}

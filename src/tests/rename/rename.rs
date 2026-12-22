use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use contracts::{
    AppError, BatchRenameOptions, BatchRenamePreset, BatchRenameRequest, BatchRenameRule,
    BatchRenameService, EntryKind, FileEntry, IconDescriptor, SettingsStore,
};
use rename::RenameManager;

struct MemSettings(Mutex<HashMap<String, String>>);

impl SettingsStore for MemSettings {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn get_directory_preferences(&self, _: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
    fn save_directory_preferences(&self, _: &str, _: &str) -> Result<(), AppError> {
        Ok(())
    }
    fn remove_directory_preferences(&self, _: &str) -> Result<(), AppError> {
        Ok(())
    }
}

fn manager() -> RenameManager {
    RenameManager::new(std::sync::Arc::new(MemSettings(Mutex::new(HashMap::new()))))
}

fn rule(json: serde_json::Value) -> BatchRenameRule {
    serde_json::from_value(json).unwrap()
}

fn entry(path: &str, is_dir: bool) -> FileEntry {
    let name = path.rsplit('/').next().unwrap().to_string();
    FileEntry {
        name,
        path: path.to_string(),
        kind: if is_dir {
            EntryKind::Directory
        } else {
            EntryKind::File
        },
        size: 1,
        modified_ms: Some(0),
        created_ms: Some(0),
        accessed_ms: None,
        is_hidden: false,
        icon: IconDescriptor::FileType {
            key: "txt".into(),
            badge: None,
        },
    }
}

fn request(entries: Vec<FileEntry>, rules: Vec<BatchRenameRule>) -> BatchRenameRequest {
    BatchRenameRequest {
        entries,
        rules,
        options: BatchRenameOptions::default(),
        excluded_paths: vec![],
        manual_names: HashMap::new(),
        captured_at: 0,
        photo_dates: HashMap::new(),
    }
}

#[test]
fn chains_rules_in_order() {
    let svc = manager();
    let plan = svc
        .preview(&request(
            vec![entry("/tmp/a.txt", false), entry("/tmp/b.txt", false)],
            vec![
                rule(serde_json::json!({"type": "addPrefix", "prefixText": "img_"})),
                rule(serde_json::json!({"type": "findReplace", "findText": "a", "replaceText": "x"})),
                rule(serde_json::json!({"type": "sequence", "sequenceStart": 1, "sequencePadding": 2, "placement": "after", "separator": "_"})),
            ],
        ))
        .unwrap();
    let names: Vec<_> = plan.items.iter().map(|i| i.new_name.as_str()).collect();
    assert_eq!(names, vec!["img_x_01.txt", "img_b_02.txt"]);
    assert!(plan.can_execute);
    assert_eq!(plan.items[0].steps.len(), 3);
}

#[test]
fn template_and_case_rules() {
    let svc = manager();
    let plan = svc
        .preview(&request(
            vec![entry("/tmp/photo.JPG", false)],
            vec![
                rule(serde_json::json!({"type": "template", "templateText": "{name}_{n:000}"})),
                rule(serde_json::json!({"type": "caseConversion", "caseMode": "lowercase", "applyToExtension": true})),
            ],
        ))
        .unwrap();
    assert_eq!(plan.items[0].new_name, "photo_001.jpg");
}

#[test]
fn detects_conflicts_and_resolves_with_suffix() {
    let svc = manager();
    let mut req = request(
        vec![entry("/tmp/a.txt", false), entry("/tmp/b.txt", false)],
        vec![rule(
            serde_json::json!({"type": "extension", "extensionText": "md"}),
        )],
    );
    // 两个都改成 .md 不冲突（名字不同）；改成同名用 findReplace + template。
    req.rules = vec![rule(
        serde_json::json!({"type": "template", "templateText": "same"}),
    )];
    let plan = svc.preview(&req).unwrap();
    assert!(plan.items.iter().all(|i| i.has_conflict));
    assert!(!plan.can_execute);

    req.options.resolve_conflicts = true;
    let plan = svc.preview(&req).unwrap();
    let names: Vec<_> = plan.items.iter().map(|i| i.new_name.as_str()).collect();
    assert_eq!(names, vec!["same.txt", "same (2).txt"]);
    assert!(plan.can_execute);
}

#[test]
fn execute_renames_files_and_undo_restores() {
    let svc = manager();
    let dir = std::env::temp_dir().join(format!("finder-rust-rename-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    let entries = vec![
        entry(a.to_str().unwrap(), false),
        entry(b.to_str().unwrap(), false),
    ];
    let req = request(
        entries,
        vec![rule(
            serde_json::json!({"type": "addPrefix", "prefixText": "new_"}),
        )],
    );
    let report = svc.execute(&req).unwrap();
    assert_eq!(report.completed.len(), 2);
    assert!(report.failures.is_empty());
    assert!(dir.join("new_a.txt").exists());
    assert!(dir.join("new_b.txt").exists());
    let undone = svc.undo().unwrap();
    assert_eq!(undone.completed.len(), 2);
    assert!(a.exists() && b.exists());
    assert!(!dir.join("new_a.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_names_and_parent_rename_are_reported() {
    let svc = manager();
    let plan = svc
        .preview(&request(
            vec![entry("/tmp/a.txt", false)],
            vec![rule(
                serde_json::json!({"type": "findReplace", "findText": "a", "replaceText": "a/b"}),
            )],
        ))
        .unwrap();
    assert!(plan.items[0].has_error);
    assert!(!plan.can_execute);

    let plan = svc
        .preview(&request(
            vec![
                entry("/tmp/folder", true),
                entry("/tmp/folder/x.txt", false),
            ],
            vec![rule(
                serde_json::json!({"type": "addPrefix", "prefixText": "p_"}),
            )],
        ))
        .unwrap();
    assert!(plan.items.iter().all(|i| i.has_error));
}

#[test]
fn presets_round_trip() {
    let svc = manager();
    let preset = BatchRenamePreset {
        name: "加日期".into(),
        rules: vec![rule(
            serde_json::json!({"type": "date", "dateSource": "modified"}),
        )],
        options: BatchRenameOptions::default(),
    };
    let saved = svc.save_preset(preset).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(svc.list_presets().unwrap()[0].name, "加日期");
    assert_eq!(svc.delete_preset("加日期").unwrap().len(), 0);
    let _ = PathBuf::new();
}

#[test]
fn swap_rename_and_undo_preserves_both_files() {
    let dir = std::env::temp_dir().join(format!("finder-rust-rename-swap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "content-A").unwrap();
    fs::write(&b, "content-B").unwrap();

    let svc = manager();
    let mut req = request(
        vec![
            entry(&a.to_string_lossy(), false),
            entry(&b.to_string_lossy(), false),
        ],
        vec![],
    );
    req.manual_names
        .insert(a.to_string_lossy().into_owned(), "b.txt".into());
    req.manual_names
        .insert(b.to_string_lossy().into_owned(), "a.txt".into());

    let report = svc.execute(&req).unwrap();
    assert!(report.failures.is_empty());
    assert_eq!(fs::read_to_string(&a).unwrap(), "content-B");
    assert_eq!(fs::read_to_string(&b).unwrap(), "content-A");

    let undo = svc.undo().unwrap();
    assert!(undo.failures.is_empty());
    assert_eq!(fs::read_to_string(&a).unwrap(), "content-A");
    assert_eq!(fs::read_to_string(&b).unwrap(), "content-B");

    let _ = fs::remove_dir_all(&dir);
}

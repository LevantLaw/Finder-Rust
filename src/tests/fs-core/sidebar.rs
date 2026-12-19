use std::fs;
use std::path::PathBuf;

use contracts::IconDescriptor;
use fs_core::sidebar::{snapshot_with, SidebarEnv};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "finder-rust-sidebar-{label}-{}",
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

#[test]
fn snapshot_lists_existing_home_folders_and_volumes() {
    let root = TempDir::new("env");
    let home = root.0.join("home");
    let volumes = root.0.join("volumes");
    let apps = root.0.join("Applications");
    for dir in [
        home.join("Desktop"),
        home.join("Documents"),
        volumes.join("Backup"),
        apps.clone(),
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    let backup = volumes.join("Backup");
    let env = SidebarEnv {
        home: Some(home.clone()),
        applications_dir: apps,
        volumes_dir: volumes,
    };

    let snapshot = snapshot_with(&env);
    let favorites = &snapshot.sections[0];
    let ids: Vec<_> = favorites.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "workbench",
            "trash",
            "home",
            "applications",
            "desktop",
            "documents"
        ]
    );
    assert_eq!(
        favorites.items[1].path.as_deref(),
        Some(fs_core::trash::SYSTEM_TRASH_PATH)
    );

    let locations = &snapshot.sections[1];
    let labels: Vec<_> = locations.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["sidebar.rootVolume", "Backup", "sidebar.network"]
    );
    assert_eq!(
        locations.items[1].path.as_deref(),
        Some(backup.to_string_lossy().as_ref())
    );
    assert_eq!(locations.items[2].path, None);
    assert!(matches!(
        &locations.items[0].icon,
        IconDescriptor::Glyph { name, .. } if name == "hard-drive"
    ));
    assert!(matches!(
        &locations.items[1].icon,
        IconDescriptor::Glyph { name, .. } if name == "external-drive"
    ));
    assert!(matches!(
        &locations.items[2].icon,
        IconDescriptor::Glyph { name, .. } if name == "network"
    ));
}

#[test]
fn missing_volumes_dir_still_returns_root_and_network() {
    let env = SidebarEnv {
        home: None,
        applications_dir: PathBuf::from("/nonexistent-apps"),
        volumes_dir: PathBuf::from("/nonexistent-volumes"),
    };
    let snapshot = snapshot_with(&env);
    assert_eq!(snapshot.sections[0].items.len(), 2);
    assert_eq!(snapshot.sections[1].items.len(), 2);
}

#[cfg(unix)]
#[test]
fn cloud_locations_include_symlinked_provider_directories() {
    let root = TempDir::new("cloud");
    let home = root.0.join("home");
    let storage = home.join("Library/CloudStorage");
    let real = root.0.join("real-drive");
    fs::create_dir_all(&storage).unwrap();
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, storage.join("GoogleDrive-test@example.com")).unwrap();
    let env = SidebarEnv {
        home: Some(home),
        applications_dir: PathBuf::from("/nonexistent-apps"),
        volumes_dir: PathBuf::from("/nonexistent-volumes"),
    };

    let snapshot = snapshot_with(&env);
    let locations = &snapshot.sections[1];
    let cloud = locations
        .items
        .iter()
        .find(|item| item.id.starts_with("cloud:"))
        .expect("cloud provider entry");
    assert_eq!(cloud.label, "Google Drive");
    assert!(cloud
        .path
        .as_deref()
        .unwrap()
        .ends_with("GoogleDrive-test@example.com"));
    assert!(matches!(
        &cloud.icon,
        IconDescriptor::Glyph { name, .. } if name == "google-drive"
    ));
}

#[cfg(unix)]
#[test]
fn cloud_locations_use_provider_glyphs_and_keep_labels() {
    let root = TempDir::new("cloud-glyphs");
    let home = root.0.join("home");
    let storage = home.join("Library/CloudStorage");
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    for dir in [
        icloud.clone(),
        storage.join("OneDrive-personal"),
        storage.join("GoogleDrive-test@example.com"),
        storage.join("Dropbox"),
        storage.join("Box-user@example.com"),
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    let env = SidebarEnv {
        home: Some(home),
        applications_dir: PathBuf::from("/nonexistent-apps"),
        volumes_dir: PathBuf::from("/nonexistent-volumes"),
    };

    let snapshot = snapshot_with(&env);
    let locations = &snapshot.sections[1];
    let cloud: Vec<_> = locations
        .items
        .iter()
        .filter(|item| item.id.starts_with("cloud:"))
        .collect();
    let glyph_for = |label: &str| {
        let item = cloud
            .iter()
            .find(|item| item.label == label)
            .unwrap_or_else(|| panic!("missing cloud entry {label}"));
        match &item.icon {
            IconDescriptor::Glyph { name, .. } => name.as_str(),
            other => panic!("unexpected icon for {label}: {other:?}"),
        }
    };
    assert_eq!(glyph_for("ui.760"), "icloud");
    assert_eq!(glyph_for("OneDrive"), "onedrive");
    assert_eq!(glyph_for("Google Drive"), "google-drive");
    assert_eq!(glyph_for("Dropbox"), "dropbox");
    assert_eq!(glyph_for("Box"), "cloud");
    let icloud_item = cloud
        .iter()
        .find(|item| item.label == "ui.760")
        .expect("iCloud entry");
    assert_eq!(
        icloud_item.path.as_deref(),
        Some(icloud.to_string_lossy().as_ref())
    );
}

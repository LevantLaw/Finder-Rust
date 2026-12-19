use std::path::Path;

use contracts::{EntryKind, FolderStyle, IconDescriptor};
use icons::{classify, file_type_key, KNOWN_KEYS};

#[test]
fn directory_is_default_folder() {
    assert_eq!(
        classify(Path::new("/tmp/photos"), EntryKind::Directory),
        IconDescriptor::Folder {
            style: FolderStyle::Default,
            cover: None
        }
    );
}

#[test]
fn app_bundle_uses_native_app_icon() {
    assert!(matches!(
        classify(Path::new("/Applications/Safari.app"), EntryKind::Directory),
        IconDescriptor::AppIcon { .. }
    ));
}

#[test]
fn unknown_extension_falls_back_to_generic() {
    assert_eq!(
        classify(Path::new("/tmp/blob.xyz"), EntryKind::File),
        IconDescriptor::fallback()
    );
}

#[test]
fn extension_mapping_is_case_insensitive() {
    assert_eq!(file_type_key("Photo.JPG"), "image");
    assert_eq!(file_type_key("report.pdf"), "pdf");
    assert_eq!(file_type_key("archive.zip"), "archive");
    assert_eq!(file_type_key("README"), "generic");
    assert_eq!(file_type_key(".gitignore"), "text");
    assert_eq!(file_type_key("Makefile"), "code");
    assert_eq!(file_type_key("backup.TAR.XZ"), "archive");
    assert_eq!(file_type_key(".DS_Store"), "text");
}

#[test]
fn every_mapped_key_is_known() {
    for name in [
        "a.png", "a.mp4", "a.pdf", "a.docx", "a.xlsx", "a.pptx", "a.md", "a.rs", "a.zip", "a.dmg",
        "a.ttf", "a.exe", "a.bin",
    ] {
        let key = file_type_key(name);
        assert!(KNOWN_KEYS.contains(&key), "unknown key {key} for {name}");
    }
}

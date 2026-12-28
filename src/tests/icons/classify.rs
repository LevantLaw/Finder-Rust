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
fn every_generatable_image_extension_is_image_type() {
    // 缩略图生成支持的图片扩展名必须全部映射成 image；任何新格式只加了一边就会在这里失败。
    for ext in contracts::RASTER_IMAGE_EXTENSIONS
        .iter()
        .chain(contracts::SVG_IMAGE_EXTENSIONS)
    {
        assert_eq!(
            file_type_key(&format!("sample.{ext}")),
            "image",
            "{ext} 能生成缩略图却没有被归类为图片"
        );
        assert_eq!(
            file_type_key(&format!("sample.{}", ext.to_uppercase())),
            "image"
        );
    }
    assert_eq!(
        contracts::RASTER_IMAGE_EXTENSIONS
            .iter()
            .copied()
            .filter(|ext| !contracts::is_image_extension(ext))
            .count(),
        0
    );
    assert!(!contracts::is_image_extension("zip"));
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
        "a.png", "a.mp4", "a.pdf", "a.docx", "a.xlsx", "a.pptx", "a.md", "a.cs", "a.js", "a.ts",
        "a.py", "a.java", "a.cpp", "a.rs", "a.zip", "a.dmg", "a.ttf", "a.exe", "a.apk", "a.msi",
        "a.deb", "a.rpm", "a.pkg", "a.ipa", "a.dmg", "a.iso", "a.sh", "a.bat", "a.bin",
    ] {
        let key = file_type_key(name);
        assert!(KNOWN_KEYS.contains(&key), "unknown key {key} for {name}");
    }
}

#[test]
fn language_extensions_use_language_icons() {
    for (name, key) in [
        ("Program.cs", "code-cs"),
        ("app.js", "code-js"),
        ("app.tsx", "code-ts"),
        ("script.py", "code-py"),
        ("Main.java", "code-java"),
        ("main.cpp", "code-cpp"),
        ("lib.rs", "code-rs"),
        ("other.rb", "code-ruby"),
        ("data.json", "code-json"),
        ("events.jsonl", "code-json"),
        ("index.html", "code-html"),
        ("page.htm", "code-html"),
        ("style.scss", "code-css"),
        ("style.less", "code-css"),
        ("style.sass", "code-css"),
        ("schema.sql", "code-sql"),
        ("main.go", "code-go"),
        ("App.swift", "code-swift"),
        ("Main.kt", "code-kotlin"),
        ("build.gradle.kts", "code-kotlin"),
        ("index.php", "code-php"),
        ("init.lua", "code-lua"),
        ("util.c", "code-c"),
        ("util.h", "code-c"),
        ("util.mm", "code-c"),
        ("data.tsv", "sheet"),
    ] {
        assert_eq!(file_type_key(name), key, "{name}");
    }

    for (name, key) in [
        ("app-debug.apk", "apk"),
        ("setup.exe", "exe"),
        ("installer.msi", "msi"),
        ("setup.msix", "msi"),
        ("app.appx", "msi"),
        ("disk.dmg", "dmg"),
        ("installer.pkg", "pkg"),
        ("installer.mpkg", "pkg"),
        ("app.ipa", "ipa"),
        ("pkg.deb", "deb"),
        ("pkg.rpm", "rpm"),
        ("app.appimage", "package"),
        ("app.snap", "package"),
        ("run.sh", "script"),
        ("build.bat", "script"),
        ("deploy.ps1", "script"),
    ] {
        assert_eq!(file_type_key(name), key, "{name}");
    }
}

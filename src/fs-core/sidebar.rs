//! 侧栏快照：常用位置、磁盘卷与网络入口。
//!
//! 固定文件夹与展开状态由前端保存，这里只提供系统侧的默认条目。

use std::fs;
use std::path::{Path, PathBuf};

use contracts::{
    IconDescriptor, SidebarItem, SidebarItemKind, SidebarProvider, SidebarSection,
    SidebarSectionKind, SidebarSnapshot,
};

use crate::trash::SYSTEM_TRASH_PATH;

/// 系统侧栏：[`SidebarProvider`] 的默认实现。
pub struct SystemSidebar;

impl SidebarProvider for SystemSidebar {
    fn snapshot(&self) -> SidebarSnapshot {
        snapshot_with(&SidebarEnv::system())
    }
}

/// 快照依赖的路径，测试里换成临时目录。
pub struct SidebarEnv {
    pub home: Option<PathBuf>,
    pub applications_dir: PathBuf,
    pub volumes_dir: PathBuf,
}

impl SidebarEnv {
    pub fn system() -> Self {
        Self {
            home: std::env::var_os("HOME").map(PathBuf::from),
            applications_dir: PathBuf::from("/Applications"),
            volumes_dir: PathBuf::from("/Volumes"),
        }
    }
}

pub fn snapshot_with(env: &SidebarEnv) -> SidebarSnapshot {
    let mut favorites = vec![glyph_item(
        "workbench",
        "sidebar.workbench",
        Some("/@home".into()),
        SidebarItemKind::Workbench,
        "layout-dashboard",
    )];

    favorites.push(glyph_item(
        "trash",
        "sidebar.trash",
        Some(SYSTEM_TRASH_PATH.into()),
        SidebarItemKind::Trash,
        "trash",
    ));

    if let Some(home) = &env.home {
        let home_label = home
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sidebar.home".to_string());
        let builtin = |id: &str, label: &str, path: PathBuf, kind: SidebarItemKind, glyph: &str| {
            path.exists().then(|| {
                glyph_item(
                    id,
                    label,
                    Some(path.to_string_lossy().into_owned()),
                    kind,
                    glyph,
                )
            })
        };
        let mut add = |item: Option<SidebarItem>| {
            if let Some(item) = item {
                favorites.push(item);
            }
        };
        add(builtin(
            "home",
            &home_label,
            home.clone(),
            SidebarItemKind::Home,
            "home",
        ));
        add(builtin(
            "applications",
            "sidebar.applications",
            env.applications_dir.clone(),
            SidebarItemKind::Folder,
            "app-window",
        ));
        add(builtin(
            "desktop",
            "sidebar.desktop",
            home.join("Desktop"),
            SidebarItemKind::Folder,
            "monitor",
        ));
        add(builtin(
            "documents",
            "sidebar.documents",
            home.join("Documents"),
            SidebarItemKind::Folder,
            "file-text",
        ));
        add(builtin(
            "downloads",
            "sidebar.downloads",
            home.join("Downloads"),
            SidebarItemKind::Folder,
            "download",
        ));
        add(builtin(
            "pictures",
            "sidebar.pictures",
            home.join("Pictures"),
            SidebarItemKind::Folder,
            "image",
        ));
        add(builtin(
            "music",
            "sidebar.music",
            home.join("Music"),
            SidebarItemKind::Folder,
            "music",
        ));
        add(builtin(
            "movies",
            "sidebar.movies",
            home.join("Movies"),
            SidebarItemKind::Folder,
            "film",
        ));
    }

    let mut locations = vec![volume_item(Path::new("/"), "sidebar.rootVolume")];
    for (name, path) in list_volumes(&env.volumes_dir) {
        locations.push(volume_item(&path, &name));
    }
    locations.push(glyph_item(
        "network",
        "sidebar.network",
        None,
        SidebarItemKind::Network,
        "network",
    ));
    if let Some(home) = &env.home {
        locations.extend(cloud_locations(home));
    }

    SidebarSnapshot {
        sections: vec![
            SidebarSection {
                id: "favorites".into(),
                kind: SidebarSectionKind::Favorites,
                items: favorites,
            },
            SidebarSection {
                id: "locations".into(),
                kind: SidebarSectionKind::Locations,
                items: locations,
            },
            SidebarSection {
                id: "tags".into(),
                kind: SidebarSectionKind::Tags,
                items: Vec::new(),
            },
        ],
    }
}

fn list_volumes(volumes_dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(read) = fs::read_dir(volumes_dir) else {
        return Vec::new();
    };
    let mut volumes: Vec<(String, PathBuf)> = read
        .filter_map(|item| item.ok())
        .filter(|item| item.path() != Path::new("/"))
        .filter(|item| item.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|item| (item.file_name().to_string_lossy().into_owned(), item.path()))
        .collect();
    volumes.sort_by_key(|a| a.0.to_lowercase());
    volumes
}

fn glyph_item(
    id: &str,
    label: &str,
    path: Option<String>,
    kind: SidebarItemKind,
    glyph: &str,
) -> SidebarItem {
    SidebarItem {
        id: id.to_string(),
        label: label.to_string(),
        path,
        kind,
        icon: IconDescriptor::Glyph {
            name: glyph.to_string(),
            tint: None,
        },
    }
}

fn volume_item(path: &Path, label: &str) -> SidebarItem {
    // 根卷是系统盘，其余 /Volumes/* 是外置或移动磁盘。
    let glyph = if path == Path::new("/") {
        "hard-drive"
    } else {
        "external-drive"
    };
    glyph_item(
        &format!("volume:{}", path.display()),
        label,
        Some(path.to_string_lossy().into_owned()),
        SidebarItemKind::Volume,
        glyph,
    )
}

/// iCloud 云盘与 ~/Library/CloudStorage 下的第三方云盘。
fn cloud_locations(home: &Path) -> Vec<SidebarItem> {
    let mut items = Vec::new();
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if icloud.is_dir() {
        items.push(cloud_item("ui.760", &icloud, "icloud"));
    }
    let storage = home.join("Library/CloudStorage");
    let Ok(read) = fs::read_dir(&storage) else {
        return items;
    };
    let mut providers: Vec<(String, String, &'static str, PathBuf)> = read
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let folder = entry.file_name().to_string_lossy().into_owned();
            (!folder.starts_with('.')).then(|| {
                let (name, glyph) = provider_name(&folder);
                (folder.clone(), name, glyph, entry.path())
            })
        })
        .collect();
    providers.sort_by_key(|(folder, _, _, _)| folder.to_lowercase());
    items.extend(
        providers
            .into_iter()
            .map(|(_, name, glyph, path)| cloud_item(&name, &path, glyph)),
    );
    items
}

fn provider_name(folder: &str) -> (String, &'static str) {
    let lower = folder.to_ascii_lowercase();
    if lower.starts_with("onedrive") {
        ("OneDrive".into(), "onedrive")
    } else if lower.starts_with("googledrive") {
        ("Google Drive".into(), "google-drive")
    } else if lower.starts_with("dropbox") {
        ("Dropbox".into(), "dropbox")
    } else if lower.starts_with("icloud") {
        ("ui.760".into(), "icloud")
    } else {
        let name = folder
            .split_once('-')
            .map(|(name, _)| name.to_string())
            .unwrap_or_else(|| folder.to_string());
        (name, "cloud")
    }
}

fn cloud_item(label: &str, path: &Path, glyph: &str) -> SidebarItem {
    glyph_item(
        &format!("cloud:{}", path.display()),
        label,
        Some(path.to_string_lossy().into_owned()),
        SidebarItemKind::Folder,
        glyph,
    )
}

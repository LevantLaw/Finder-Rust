//! 信息面板的纯逻辑：应用信息 JSON 解析、字段格式化与多选汇总。

use contracts::FileEntry;

use crate::logic::format::{self, IconDescriptor};
use crate::logic::json::{self, JsonValue};
use crate::logic::sort::EntryKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultApplication {
    pub bundle_id: String,
    pub name: String,
    pub path: String,
    pub icon_base64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppCandidate {
    pub bundle_id: String,
    pub name: String,
    pub icon_base64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppChoice {
    pub bundle_id: String,
    pub name: String,
    pub icon_base64: Option<String>,
}

fn field<'a>(value: &'a JsonValue, key: &str) -> Option<&'a str> {
    value.as_object()?.get(key)?.as_str()
}

fn icon_field(value: &JsonValue) -> Option<String> {
    field(value, "iconBase64")
        .filter(|icon| !icon.is_empty())
        .map(str::to_owned)
}

fn app_identity(value: &JsonValue) -> Option<(String, String)> {
    let bundle_id = field(value, "bundleId")?.to_owned();
    if bundle_id.is_empty() {
        return None;
    }
    let name = field(value, "name")
        .filter(|name| !name.is_empty())
        .unwrap_or(&bundle_id)
        .to_owned();
    Some((bundle_id, name))
}

/// 解析 `default_application` 返回的 `{ bundleId, name, path, iconBase64 }`。
pub fn parse_default_application(raw: &str) -> Option<DefaultApplication> {
    let value = json::parse(raw)?;
    let (bundle_id, name) = app_identity(&value)?;
    Some(DefaultApplication {
        bundle_id,
        name,
        path: field(&value, "path").unwrap_or_default().to_owned(),
        icon_base64: icon_field(&value),
    })
}

fn parse_candidate(value: &JsonValue) -> Option<AppCandidate> {
    let (bundle_id, name) = app_identity(value)?;
    if is_system_open_with(&bundle_id) {
        return None;
    }
    Some(AppCandidate {
        bundle_id,
        name,
        icon_base64: icon_field(value),
    })
}

pub fn is_finder_bundle(bundle_id: &str) -> bool {
    app_services::shell_args::is_finder_bundle(bundle_id)
}

pub fn is_terminal_bundle(bundle_id: &str) -> bool {
    app_services::shell_args::is_terminal_bundle(bundle_id)
}

/// 访达与终端在右键菜单里有自己的「显示」「打开」动作，不能当成普通「打开方式」应用。
pub fn is_system_open_with(bundle_id: &str) -> bool {
    is_finder_bundle(bundle_id) || is_terminal_bundle(bundle_id)
}

/// 解析 `applications_for_path` 返回的应用数组，非法项跳过。
pub fn parse_app_candidates(raw: &str) -> Vec<AppCandidate> {
    let Some(value) = json::parse(raw) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items.iter().filter_map(parse_candidate).collect()
}

/// 解析 `choose_application` 返回的 `{ bundleId, name, iconBase64 }`。
pub fn parse_app_choice(raw: &str) -> Option<AppChoice> {
    let value = json::parse(raw)?;
    let (bundle_id, name) = app_identity(&value)?;
    Some(AppChoice {
        bundle_id,
        name,
        icon_base64: icon_field(&value),
    })
}

fn logic_kind(kind: contracts::EntryKind) -> EntryKind {
    match kind {
        contracts::EntryKind::File => EntryKind::File,
        contracts::EntryKind::Directory => EntryKind::Directory,
        contracts::EntryKind::Symlink => EntryKind::Symlink,
        contracts::EntryKind::Other => EntryKind::Other,
    }
}

fn logic_icon(icon: &contracts::IconDescriptor) -> IconDescriptor {
    match icon {
        contracts::IconDescriptor::Glyph { name, .. } => {
            IconDescriptor::Glyph { name: name.clone() }
        }
        contracts::IconDescriptor::FileType { key, .. } => {
            IconDescriptor::FileType { key: key.clone() }
        }
        contracts::IconDescriptor::Composite { base, badge } => IconDescriptor::Composite {
            base: Box::new(logic_icon(base)),
            badge: badge.clone(),
        },
        contracts::IconDescriptor::Folder { .. } => IconDescriptor::Folder,
        contracts::IconDescriptor::AppIcon { .. } => IconDescriptor::AppIcon,
        contracts::IconDescriptor::Thumbnail { .. } => IconDescriptor::Thumbnail,
    }
}

/// 条目种类文案。
pub fn kind_text(entry: &FileEntry) -> String {
    crate::i18n::tr0(format::kind_label_key(
        logic_kind(entry.kind),
        &logic_icon(&entry.icon),
    ))
}

/// 条目大小文案；目录不计算大小，显示破折号。
pub fn size_text(entry: &FileEntry) -> String {
    if entry.kind == contracts::EntryKind::Directory {
        "—".to_string()
    } else {
        format::format_size(entry.size as f64)
    }
}

/// 时间戳文案（毫秒，本地时间）。
pub fn time_text(ms: Option<i64>) -> String {
    format::format_timestamp(ms.map(|value| value as f64))
}

/// 多选汇总：条数与总字节数；含目录时总字节数为 `None`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionSummary {
    pub count: usize,
    pub bytes: Option<u64>,
}

pub fn selection_summary(entries: &[FileEntry]) -> SelectionSummary {
    let count = entries.len();
    if entries
        .iter()
        .any(|entry| entry.kind == contracts::EntryKind::Directory)
    {
        return SelectionSummary { count, bytes: None };
    }
    let bytes = entries.iter().map(|entry| entry.size).sum();
    SelectionSummary {
        count,
        bytes: Some(bytes),
    }
}

/// 在卷列表里找出活动窗格路径所属的可弹出卷：路径等于挂载点，或位于其下。
/// 选中的是文件时，卷由它所在窗格的目录决定，而不是文件路径本身。
pub fn pick_volume_for_pane(
    disks: Vec<contracts::DiskInfo>,
    pane_path: &str,
) -> Option<contracts::DiskInfo> {
    // 多个卷可能同时是路径前缀（例如根卷 `/` 和 `/Volumes/USB`），取挂载点最长的那个。
    // 挂载在 `/` 上的系统卷不可弹出（`disk_eject` 本身会拒绝），直接排除。
    disks
        .into_iter()
        .filter(|disk| {
            if !disk.can_eject {
                return false;
            }
            let mount = disk.path.trim_end_matches('/');
            !mount.is_empty() && (pane_path == mount || pane_path.starts_with(&format!("{mount}/")))
        })
        .max_by_key(|disk| disk.path.trim_end_matches('/').len())
}

/// EXIF 元数据里是否有可显示的字段（尺寸、拍摄时间或经纬度任一）。
pub fn has_exif_fields(meta: &contracts::PhotoMetadata) -> bool {
    meta.width.is_some()
        || meta.height.is_some()
        || meta.taken_at.is_some()
        || meta.latitude.is_some()
        || meta.longitude.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::{EntryKind as ContractEntryKind, FileEntry, FolderStyle, ThumbnailFit};

    fn file_entry(
        kind: ContractEntryKind,
        size: u64,
        icon: contracts::IconDescriptor,
    ) -> FileEntry {
        FileEntry {
            name: "a.txt".into(),
            path: "/tmp/a.txt".into(),
            kind,
            size,
            modified_ms: Some(0),
            created_ms: None,
            accessed_ms: None,
            is_hidden: false,
            icon,
        }
    }

    #[test]
    fn parses_valid_app_json() {
        let app = parse_default_application(
            r#"{"bundleId":"com.apple.TextEdit","name":"文本编辑","path":"/System/Applications/TextEdit.app","iconBase64":"abc"}"#,
        )
        .unwrap();
        assert_eq!(
            app,
            DefaultApplication {
                bundle_id: "com.apple.TextEdit".into(),
                name: "文本编辑".into(),
                path: "/System/Applications/TextEdit.app".into(),
                icon_base64: Some("abc".into()),
            }
        );

        let candidates = parse_app_candidates(
            r#"[{"bundleId":"a","name":"A","iconBase64":null},{"bundleId":"b","name":"B","iconBase64":"x"}]"#,
        );
        assert_eq!(
            candidates,
            vec![
                AppCandidate {
                    bundle_id: "a".into(),
                    name: "A".into(),
                    icon_base64: None,
                },
                AppCandidate {
                    bundle_id: "b".into(),
                    name: "B".into(),
                    icon_base64: Some("x".into()),
                },
            ]
        );

        let choice = parse_app_choice(
            r#"{"bundleId":"com.apple.Preview","name":"预览","path":"/Applications/Preview.app","iconBase64":null}"#,
        )
        .unwrap();
        assert_eq!(
            choice,
            AppChoice {
                bundle_id: "com.apple.Preview".into(),
                name: "预览".into(),
                icon_base64: None,
            }
        );
    }

    #[test]
    fn handles_missing_fields_empty_and_invalid_json() {
        assert!(parse_default_application("").is_none());
        assert!(parse_default_application("not json").is_none());
        assert!(parse_default_application("{}").is_none());
        assert!(parse_default_application(r#"{"name":"无标识"}"#).is_none());
        assert!(parse_default_application(r#"{"bundleId":""}"#).is_none());
        assert!(parse_default_application("[]").is_none());

        let fallback = parse_default_application(r#"{"bundleId":"com.x"}"#).unwrap();
        assert_eq!(fallback.name, "com.x");
        assert_eq!(fallback.path, "");

        assert!(parse_app_candidates("").is_empty());
        assert!(parse_app_candidates("oops").is_empty());
        assert!(parse_app_candidates("{}").is_empty());
        assert!(
            parse_app_candidates(r#"[{"name":"无标识"},{"bundleId":"ok"}]"#)
                .iter()
                .map(|c| c.bundle_id.as_str())
                .collect::<Vec<_>>()
                == vec!["ok"]
        );

        assert!(parse_app_choice("").is_none());
        assert!(parse_app_choice("null").is_none());
        assert!(parse_app_choice(r#"{"name":"x"}"#).is_none());
    }

    #[test]
    fn skips_finder_and_terminal_candidates() {
        let candidates = parse_app_candidates(
            r#"[
                {"bundleId":"com.apple.finder","name":"Finder"},
                {"bundleId":"com.apple.Terminal","name":"Terminal"},
                {"bundleId":"com.example.app","name":"Example"}
            ]"#,
        );
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.bundle_id.as_str())
                .collect::<Vec<_>>(),
            vec!["com.example.app"]
        );
    }

    #[test]
    fn formats_kind_size_and_time() {
        crate::i18n::install_for("zh-CN");
        let dir = file_entry(
            ContractEntryKind::Directory,
            4096,
            contracts::IconDescriptor::Folder {
                style: FolderStyle::Default,
                cover: None,
            },
        );
        assert_eq!(kind_text(&dir), "文件夹");
        assert_eq!(size_text(&dir), "—");

        let image = file_entry(
            ContractEntryKind::File,
            1536,
            contracts::IconDescriptor::FileType {
                key: "image".into(),
                badge: None,
            },
        );
        assert_eq!(kind_text(&image), "图像");
        assert_eq!(size_text(&image), "1.5 KB");

        let thumb = file_entry(
            ContractEntryKind::File,
            10,
            contracts::IconDescriptor::Thumbnail {
                path: "/tmp/a.png".into(),
                fit: ThumbnailFit::Cover,
            },
        );
        assert_eq!(kind_text(&thumb), "媒体文件");

        let symlink = file_entry(
            ContractEntryKind::Symlink,
            0,
            contracts::IconDescriptor::Glyph {
                name: "link".into(),
                tint: None,
            },
        );
        assert_eq!(kind_text(&symlink), "替身");
        assert_eq!(size_text(&symlink), "0 B");

        assert_eq!(time_text(None), "—");
        assert_eq!(time_text(Some(0)), format::format_timestamp(Some(0.0)));
    }

    #[test]
    fn summarizes_selection_with_and_without_directories() {
        let icon = contracts::IconDescriptor::FileType {
            key: "generic".into(),
            badge: None,
        };
        let files = vec![
            file_entry(ContractEntryKind::File, 100, icon.clone()),
            file_entry(ContractEntryKind::File, 250, icon.clone()),
        ];
        assert_eq!(
            selection_summary(&files),
            SelectionSummary {
                count: 2,
                bytes: Some(350),
            }
        );

        let with_dir = vec![
            file_entry(ContractEntryKind::File, 100, icon.clone()),
            file_entry(
                ContractEntryKind::Directory,
                4096,
                contracts::IconDescriptor::Folder {
                    style: FolderStyle::Default,
                    cover: None,
                },
            ),
        ];
        assert_eq!(
            selection_summary(&with_dir),
            SelectionSummary {
                count: 2,
                bytes: None,
            }
        );

        assert_eq!(
            selection_summary(&[]),
            SelectionSummary {
                count: 0,
                bytes: Some(0),
            }
        );
    }

    fn disk(path: &str, can_eject: bool) -> contracts::DiskInfo {
        contracts::DiskInfo {
            identity: path.into(),
            path: path.into(),
            name: "Volume".into(),
            format: None,
            device_identifier: None,
            volume_uuid: None,
            total_bytes: 0,
            free_bytes: 0,
            is_read_only: false,
            is_external: true,
            is_disk_image: false,
            can_eject,
            used_percent: 0.0,
        }
    }

    #[test]
    fn volume_pick_matches_pane_path_prefix_and_ejectable() {
        let disks = vec![
            disk("/", true),
            disk("/Volumes/USB", true),
            disk("/Volumes/USB/Inner", true),
            disk("/Volumes/ReadOnly", false),
        ];
        assert_eq!(
            pick_volume_for_pane(disks.clone(), "/Volumes/USB/photo.jpg").map(|disk| disk.path),
            Some("/Volumes/USB".to_owned())
        );
        // 嵌套卷取最长前缀。
        assert_eq!(
            pick_volume_for_pane(disks.clone(), "/Volumes/USB/Inner/x").map(|disk| disk.path),
            Some("/Volumes/USB/Inner".to_owned())
        );
        assert_eq!(
            pick_volume_for_pane(disks.clone(), "/Volumes/USB").map(|disk| disk.path),
            Some("/Volumes/USB".to_owned())
        );
        // 仅前缀相似不算同一卷。
        assert!(pick_volume_for_pane(disks.clone(), "/Volumes/USB2/file").is_none());
        assert!(pick_volume_for_pane(disks.clone(), "/Volumes/ReadOnly/x").is_none());
        // 根卷挂载点 `/` 即使可弹出也忽略；文件目标不会误判到别的卷。
        assert!(pick_volume_for_pane(disks, "/Users/me/file").is_none());
    }

    #[test]
    fn exif_fields_include_lat_lon_only_metadata() {
        let empty = contracts::PhotoMetadata {
            path: "/tmp/a.png".into(),
            taken_at: None,
            latitude: None,
            longitude: None,
            width: None,
            height: None,
            scene: None,
            ocr_text: None,
        };
        assert!(!has_exif_fields(&empty));

        let mut location_only = empty.clone();
        location_only.latitude = Some(31.23);
        location_only.longitude = Some(121.47);
        assert!(has_exif_fields(&location_only));

        let mut with_time = empty;
        with_time.taken_at = Some("2024:01:02 03:04:05".into());
        assert!(has_exif_fields(&with_time));
    }
}

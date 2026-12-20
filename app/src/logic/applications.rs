//! 应用程序视图：合并用户应用与系统应用目录，并按路径去重（对应 TS 的 panes/applications.ts）。

use std::sync::atomic::{AtomicUsize, Ordering};

pub const APPLICATIONS_PATH: &str = "/Applications";

static APPLICATION_REQUEST_SEQ: AtomicUsize = AtomicUsize::new(0);

pub fn application_dirs(home: &str) -> Vec<String> {
    let mut dirs = vec![APPLICATIONS_PATH.to_string()];
    let trimmed = home.trim().trim_end_matches('/');
    if !trimmed.is_empty() {
        dirs.push(format!("{}/Applications", trimmed));
    }
    dirs.push("/System/Applications".to_string());
    dirs.push("/System/Applications/Utilities".to_string());
    let mut unique = Vec::new();
    for dir in dirs {
        if !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    unique
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppEntry {
    pub path: String,
    pub name: String,
    pub kind: String,
}

impl AppEntry {
    pub fn directory(path: &str) -> AppEntry {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        AppEntry {
            path: path.to_string(),
            name,
            kind: "directory".to_string(),
        }
    }
}

pub fn is_app_bundle(entry: &AppEntry) -> bool {
    entry.kind == "directory" && entry.name.to_lowercase().ends_with(".app")
}

/// 合并多个应用目录的原始条目：只保留目录（应用包与普通文件夹），按路径去重，保持目录顺序。
/// 应用程序视图加载时用它合并 /Applications、~/Applications 与系统应用目录，
/// 让 /System/ 下的应用进入「系统应用」分组。
pub fn merge_application_file_entries(
    lists: &[Vec<contracts::FileEntry>],
) -> Vec<contracts::FileEntry> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for list in lists {
        for entry in list {
            if entry.kind != contracts::EntryKind::Directory {
                continue;
            }
            if seen.insert(entry.path.clone()) {
                out.push(entry.clone());
            }
        }
    }
    out
}

pub fn merge_application_entries(lists: &[Vec<AppEntry>]) -> Vec<AppEntry> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for list in lists {
        for entry in list {
            // 保留应用包和普通文件夹（如 Utilities），只过滤普通文件。
            if entry.kind != "directory" {
                continue;
            }
            if seen.contains(&entry.path) {
                continue;
            }
            seen.push(entry.path.clone());
            out.push(entry.clone());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListDirPage {
    pub entries: Vec<AppEntry>,
    pub total: usize,
    pub next_offset: Option<usize>,
}

fn list_all<F>(list_dir: &mut F, dir: &str, request_id: &str) -> Result<Vec<AppEntry>, String>
where
    F: FnMut(&str, usize, &str) -> Result<ListDirPage, String>,
{
    let mut entries = Vec::new();
    let mut offset = 0;
    loop {
        let page = list_dir(dir, offset, request_id)?;
        entries.extend(page.entries);
        match page.next_offset {
            Some(next) => offset = next,
            None => break,
        }
    }
    Ok(entries)
}

/// 合并多个应用目录；每个目录返回后立即通过 `on_update` 回传当前合并结果。
/// 分页请求共享 requestId，后端可复用目录扫描结果。
///
/// 与 TS 的差异：这里按目录顺序同步拉取，没有并发；回调顺序固定为目录顺序，
/// 但每次回调仍是“当前已完成目录的合并结果”。
/// 目录分批返回时回传当前合并结果的回调。
pub type AppListCallback<'a> = &'a mut dyn FnMut(&[AppEntry]);

pub fn list_applications<F>(
    mut list_dir: F,
    home: &str,
    mut on_update: Option<AppListCallback<'_>>,
) -> Vec<AppEntry>
where
    F: FnMut(&str, usize, &str) -> Result<ListDirPage, String>,
{
    let dirs = application_dirs(home);
    let seq = APPLICATION_REQUEST_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let request_base = format!("apps-{}", seq);
    let mut lists: Vec<Vec<AppEntry>> = vec![Vec::new(); dirs.len()];
    for (index, dir) in dirs.iter().enumerate() {
        let request_id = format!("{}-{}", request_base, index);
        if let Ok(entries) = list_all(&mut list_dir, dir, &request_id) {
            lists[index] = entries;
            if let Some(callback) = on_update.as_deref_mut() {
                let merged = merge_application_entries(&lists);
                callback(&merged);
            }
        }
    }
    merge_application_entries(&lists)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn file(path: &str) -> AppEntry {
        let mut entry = AppEntry::directory(path);
        entry.kind = "file".to_string();
        entry
    }

    #[test]
    fn application_dirs_merges_and_dedupes() {
        assert_eq!(
            application_dirs("/Users/me"),
            vec![
                "/Applications",
                "/Users/me/Applications",
                "/System/Applications",
                "/System/Applications/Utilities",
            ]
        );
        assert_eq!(
            application_dirs(""),
            vec![
                "/Applications",
                "/System/Applications",
                "/System/Applications/Utilities",
            ]
        );
        assert_eq!(
            application_dirs("/Users/me/"),
            application_dirs("/Users/me")
        );
    }

    #[test]
    fn merge_application_entries_keeps_dirs_and_dedupes() {
        let merged = merge_application_entries(&[
            vec![
                AppEntry::directory("/Applications/Safari.app"),
                AppEntry::directory("/Applications/Utilities"),
                file("/Applications/readme.txt"),
            ],
            vec![
                AppEntry::directory("/Applications/Safari.app"),
                AppEntry::directory("/Applications/Utilities"),
                AppEntry::directory("/System/Applications/Mail.app"),
                AppEntry::directory("/System/Applications/Foo.APP"),
            ],
        ]);
        let paths: Vec<&str> = merged.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "/Applications/Safari.app",
                "/Applications/Utilities",
                "/System/Applications/Mail.app",
                "/System/Applications/Foo.APP",
            ]
        );
    }

    #[test]
    fn list_applications_paginates_and_ignores_failed_dirs() {
        let mut pages: BTreeMap<&str, Vec<Vec<AppEntry>>> = BTreeMap::new();
        pages.insert(
            "/Applications",
            vec![
                vec![
                    AppEntry::directory("/Applications/A.app"),
                    AppEntry::directory("/Applications/Folder"),
                ],
                vec![AppEntry::directory("/Applications/B.app")],
            ],
        );
        pages.insert(
            "/Users/me/Applications",
            vec![vec![AppEntry::directory("/Users/me/Applications/C.app")]],
        );
        pages.insert(
            "/System/Applications",
            vec![vec![
                AppEntry::directory("/System/Applications/Mail.app"),
                AppEntry::directory("/System/Applications/Utilities"),
            ]],
        );
        pages.insert(
            "/System/Applications/Utilities",
            vec![vec![AppEntry::directory(
                "/System/Applications/Utilities/Terminal.app",
            )]],
        );
        let mut calls: Vec<String> = Vec::new();
        let mut request_ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let list_dir =
            |path: &str, offset: usize, request_id: &str| -> Result<ListDirPage, String> {
                let list = pages.get(path).ok_or_else(|| "missing".to_string())?;
                calls.push(format!("{}@{}", path, offset));
                request_ids
                    .entry(path.to_string())
                    .or_default()
                    .insert(request_id.to_string());
                let next_offset = if offset + 1 < list.len() {
                    Some(offset + 1)
                } else {
                    None
                };
                Ok(ListDirPage {
                    entries: list[offset].clone(),
                    total: list.len(),
                    next_offset,
                })
            };
        let result = list_applications(list_dir, "/Users/me", None);
        let paths: Vec<&str> = result.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "/Applications/A.app",
                "/Applications/Folder",
                "/Applications/B.app",
                "/Users/me/Applications/C.app",
                "/System/Applications/Mail.app",
                "/System/Applications/Utilities",
                "/System/Applications/Utilities/Terminal.app",
            ]
        );
        assert!(calls.iter().any(|call| call == "/Applications@1"));
        // 同一目录的分页共享 requestId，不同目录之间互不相同。
        assert_eq!(
            request_ids.get("/Applications").map(|set| set.len()),
            Some(1)
        );
        let unique_ids: BTreeSet<&String> = request_ids.values().flatten().collect();
        assert_eq!(unique_ids.len(), 4);

        let partial = list_applications(
            |path: &str, _offset: usize, _request_id: &str| -> Result<ListDirPage, String> {
                if path == "/Applications" {
                    Ok(ListDirPage {
                        entries: vec![AppEntry::directory("/Applications/X.app")],
                        total: 1,
                        next_offset: None,
                    })
                } else {
                    Err("no access".to_string())
                }
            },
            "",
            None,
        );
        let partial_paths: Vec<&str> = partial.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(partial_paths, vec!["/Applications/X.app"]);
    }

    #[test]
    fn list_applications_reports_partial_updates() {
        let mut updates: Vec<Vec<String>> = Vec::new();
        let mut callback = |entries: &[AppEntry]| {
            updates.push(entries.iter().map(|item| item.path.clone()).collect());
        };
        let result = list_applications(
            |path: &str, _offset: usize, _request_id: &str| -> Result<ListDirPage, String> {
                if path == "/Applications" {
                    Ok(ListDirPage {
                        entries: vec![AppEntry::directory("/Applications/Safari.app")],
                        total: 1,
                        next_offset: None,
                    })
                } else if path == "/System/Applications/Utilities" {
                    Ok(ListDirPage {
                        entries: vec![AppEntry::directory(
                            "/System/Applications/Utilities/Terminal.app",
                        )],
                        total: 1,
                        next_offset: None,
                    })
                } else {
                    Ok(ListDirPage {
                        entries: Vec::new(),
                        total: 0,
                        next_offset: None,
                    })
                }
            },
            "/Users/me",
            Some(&mut callback),
        );
        let final_paths: Vec<&str> = result.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(
            final_paths,
            vec![
                "/Applications/Safari.app",
                "/System/Applications/Utilities/Terminal.app",
            ]
        );
        assert_eq!(updates.len(), 4);
        assert_eq!(
            updates.last().unwrap(),
            &final_paths
                .iter()
                .map(|path| path.to_string())
                .collect::<Vec<_>>()
        );
        // 每次回调都是当前已合并结果，且随目录完成逐步增长。
        let mut previous_len = 0;
        for update in &updates {
            assert!(update.len() >= previous_len);
            previous_len = update.len();
        }
    }

    fn contract_entry(path: &str, kind: contracts::EntryKind) -> contracts::FileEntry {
        contracts::FileEntry {
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            path: path.to_string(),
            kind,
            size: 0,
            modified_ms: None,
            created_ms: None,
            accessed_ms: None,
            is_hidden: false,
            icon: contracts::IconDescriptor::Glyph {
                name: "folder".to_string(),
                tint: None,
            },
        }
    }

    #[test]
    fn merge_application_file_entries_keeps_system_apps_and_folders() {
        let merged = merge_application_file_entries(&[
            vec![
                contract_entry("/Applications/Safari.app", contracts::EntryKind::Directory),
                contract_entry("/Applications/readme.txt", contracts::EntryKind::File),
            ],
            vec![
                contract_entry("/Applications/Safari.app", contracts::EntryKind::Directory),
                contract_entry(
                    "/System/Applications/Mail.app",
                    contracts::EntryKind::Directory,
                ),
                contract_entry(
                    "/System/Applications/Utilities/Terminal.app",
                    contracts::EntryKind::Directory,
                ),
            ],
        ]);
        let paths: Vec<&str> = merged.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "/Applications/Safari.app",
                "/System/Applications/Mail.app",
                "/System/Applications/Utilities/Terminal.app",
            ]
        );
    }
}

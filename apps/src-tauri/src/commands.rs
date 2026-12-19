use contracts::{
    AppError, BatchRenamePlan, BatchRenamePreset, BatchRenameRequest, BridgeStatus, ConflictAction,
    ConvertDocumentRequest, ConvertImageRequest, DiagnosticsInfo, DiskInfo, FavoriteFolder,
    FileDeliveryEntry, InstalledPlugin, ListDirBatch, ListDirRequest, ListDirResponse,
    LocalSendDevice, LocalSendIncomingRequest, LocalSendSendResult, LocalSendStatus,
    MigrationStatus, Mindmap, MountInfo, NetworkLocation, NetworkMountAddress, NetworkServer,
    OpReport, PhotoAnalysis, PhotoAnalysisService, PhotoAnalysisStats, PhotoAnalysisStore,
    PhotoCover, PhotoMetadata, PluginExecuteRequest, PluginExecutionResult, PreviewContent,
    SandboxStatus, SearchHit, SearchIndex, SearchRequest, SearchStatus, SearchStreamEvent,
    SettingsStore, SftpConnectionRequest, SftpEntry, Shortcut, SidebarSnapshot, Tag,
    TaskConflictOverride, TaskKind, TaskSnapshot, ThemeSettings,
};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use tauri::{Manager, State};

use crate::state::AppState;

fn task_error(context: &str, err: impl std::fmt::Display) -> AppError {
    AppError::new(contracts::ErrorCode::Internal, format!("{context}: {err}"))
}

/// 命令薄层：只做转发，业务逻辑在 `src/*`。
#[tauri::command]
pub async fn list_dir(
    state: State<'_, AppState>,
    mut request: ListDirRequest,
) -> Result<ListDirResponse, AppError> {
    request.path = state.sandbox.resolve_path(&request.path);
    state.sandbox.ensure_access(&request.path)?;
    let listing = Arc::clone(&state.listing);
    tauri::async_runtime::spawn_blocking(move || listing.list_dir(&request))
        .await
        .map_err(|err| task_error("list_dir task", err))?
}

/// 取消带 `requestId` 的长任务。
#[tauri::command]
pub fn cancel_request(state: State<'_, AppState>, request_id: String) {
    state.cancellation.cancel(&request_id);
}

/// 流式加载目录：生产端与转发端之间容量为 1，避免大目录把条目一次性堆进 IPC。
#[tauri::command]
pub async fn stream_dir(
    state: State<'_, AppState>,
    mut request: ListDirRequest,
    on_batch: tauri::ipc::Channel<ListDirBatch>,
) -> Result<(), AppError> {
    request.path = state.sandbox.resolve_path(&request.path);
    state.sandbox.ensure_access(&request.path)?;
    let listing = std::sync::Arc::clone(&state.listing);
    let (tx, rx) = std::sync::mpsc::sync_channel::<ListDirBatch>(1);
    let producer = std::thread::Builder::new()
        .name("list-dir-stream".into())
        .spawn(move || listing.stream_dir(&request, &mut |batch| tx.send(batch).is_ok()))
        .map_err(|err| AppError::new(contracts::ErrorCode::Internal, err.to_string()))?;
    tauri::async_runtime::spawn_blocking(move || {
        while let Ok(batch) = rx.recv() {
            if on_batch.send(batch).is_err() {
                break;
            }
        }
        drop(rx);
        producer.join()
    })
    .await
    .map_err(|err| {
        AppError::new(
            contracts::ErrorCode::Internal,
            format!("list stream task: {err}"),
        )
    })?
    .map_err(|_| {
        AppError::new(
            contracts::ErrorCode::Internal,
            "list stream thread panicked",
        )
    })?
}

/// 监听当前打开的目录；同一目录被多个窗格打开时按引用计数保留。
#[tauri::command]
pub fn watch_directory(state: State<'_, AppState>, path: String) -> Result<(), AppError> {
    let path = state.sandbox.resolve_path(&path);
    state.sandbox.ensure_access(&path)?;
    match state.watcher.get() {
        Some(watcher) => watcher.watch(&path),
        None => Ok(()),
    }
}

/// 取消一个目录监听。
#[tauri::command]
pub fn unwatch_directory(state: State<'_, AppState>, path: String) {
    let path = state.sandbox.resolve_path(&path);
    if let Some(watcher) = state.watcher.get() {
        watcher.unwatch(&path);
    }
}

/// 读取或生成缓存缩略图，返回缓存文件路径；生成失败返回 None，由前端回退原图/图标。
#[tauri::command]
pub async fn thumbnail(
    state: State<'_, AppState>,
    path: String,
    max_pixel_size: Option<u32>,
) -> Result<Option<String>, AppError> {
    let path = state.sandbox.resolve_path(&path);
    state.sandbox.ensure_access(&path)?;
    let service = std::sync::Arc::clone(&state.thumbnails);
    let max_pixel_size = max_pixel_size.unwrap_or(256);
    tauri::async_runtime::spawn_blocking(move || service.thumbnail_path(&path, max_pixel_size))
        .await
        .map_err(|err| {
            AppError::new(
                contracts::ErrorCode::Internal,
                format!("thumbnail task: {err}"),
            )
        })?
}

/// 侧栏快照：常用位置、磁盘卷与网络入口。
#[tauri::command]
pub fn sidebar_snapshot(state: State<'_, AppState>) -> SidebarSnapshot {
    state.sidebar.snapshot()
}

/// 读取键值设置。
#[tauri::command]
pub fn get_setting(state: State<'_, AppState>, key: String) -> Result<Option<String>, AppError> {
    state.settings.get_setting(&key)
}

/// 写入键值设置。
#[tauri::command]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) -> Result<(), AppError> {
    state.settings.set_setting(&key, &value)
}

/// 设置数据库的空间占用与回收模式，返回 JSON。
#[tauri::command]
pub fn database_storage_status(state: State<'_, AppState>) -> Result<String, AppError> {
    state.settings_store.storage_status_json()
}

/// 把设置数据库切换为增量回收模式并压缩一次，返回 JSON。
#[tauri::command]
pub fn optimize_database(state: State<'_, AppState>) -> Result<String, AppError> {
    state.settings_store.optimize_database_json()
}

/// 扫描常见目录列出已安装应用，返回 JSON 数组；按需附带应用图标。
#[tauri::command]
pub async fn list_installed_apps(include_icons: bool) -> String {
    tauri::async_runtime::spawn_blocking(move || settings::apps::installed_apps_json(include_icons))
        .await
        .unwrap_or_else(|_| "[]".to_string())
}

/// 查询系统上能打开该路径的应用（Launch Services 候选，默认应用在前）。
#[tauri::command]
pub async fn applications_for_path(path: String) -> Result<String, AppError> {
    validate_absolute_paths(std::slice::from_ref(&path))?;
    tauri::async_runtime::spawn_blocking(move || {
        settings::launch_services::applications_for_path(&path)
    })
    .await
    .map_err(|err| task_error("applications_for_path task", err))
}

/// 按扩展名查询能打开该类型文件的系统候选应用（默认应用在前）。
#[tauri::command]
pub async fn applications_for_extension(extension: String) -> String {
    tauri::async_runtime::spawn_blocking(move || {
        settings::launch_services::applications_for_extension(&extension)
    })
    .await
    .unwrap_or_else(|_| "[]".to_string())
}

/// 批量按扩展名查询候选应用，返回与输入顺序一致的 JSON 数组的数组。
#[tauri::command]
pub async fn applications_for_extensions(extensions: Vec<String>) -> String {
    tauri::async_runtime::spawn_blocking(move || {
        settings::launch_services::applications_for_extensions(&extensions)
    })
    .await
    .unwrap_or_else(|_| "[]".to_string())
}

/// 为扩展名设置系统默认打开应用。
#[tauri::command]
pub async fn set_default_application_for_extension(
    extension: String,
    bundle_id: String,
) -> Result<bool, AppError> {
    let bundle_id = validate_bundle_id(&bundle_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        settings::launch_services::set_default_application_for_extension(&extension, &bundle_id)
    })
    .await
    .map_err(|err| task_error("set_default_application task", err))
}

/// 列出「打开方式」右键菜单配置。
#[tauri::command]
pub async fn list_open_with_apps(state: State<'_, AppState>) -> Result<String, AppError> {
    let store = Arc::clone(&state.settings_store);
    tauri::async_runtime::spawn_blocking(move || store.list_open_with_apps_json())
        .await
        .map_err(|err| task_error("list_open_with_apps task", err))?
}

/// 添加或更新一个「打开方式」应用。
#[tauri::command]
pub async fn add_open_with_app(
    state: State<'_, AppState>,
    bundle_id: String,
    label: String,
    is_top_level: bool,
) -> Result<String, AppError> {
    let store = Arc::clone(&state.settings_store);
    tauri::async_runtime::spawn_blocking(move || {
        store.add_open_with_app_json(&bundle_id, &label, is_top_level)
    })
    .await
    .map_err(|err| task_error("add_open_with_app task", err))?
}

/// 修改已配置应用的名称或菜单层级。
#[tauri::command]
pub async fn update_open_with_app(
    state: State<'_, AppState>,
    id: i64,
    label: Option<String>,
    is_top_level: Option<bool>,
) -> Result<String, AppError> {
    let store = Arc::clone(&state.settings_store);
    tauri::async_runtime::spawn_blocking(move || {
        store.update_open_with_app_json(id, label.as_deref(), is_top_level)
    })
    .await
    .map_err(|err| task_error("update_open_with_app task", err))?
}

/// 移除一个已配置的「打开方式」应用。
#[tauri::command]
pub async fn remove_open_with_app(state: State<'_, AppState>, id: i64) -> Result<String, AppError> {
    let store = Arc::clone(&state.settings_store);
    tauri::async_runtime::spawn_blocking(move || store.remove_open_with_app_json(id))
        .await
        .map_err(|err| task_error("remove_open_with_app task", err))?
}

/// 调用原生 `NSOpenPanel` 选择文件夹；受限模式下同时保存安全作用域书签。
#[tauri::command]
pub fn choose_folder(state: State<'_, AppState>) -> Result<Option<String>, AppError> {
    state.sandbox.choose_folder()
}

/// 查询沙盒授权状态与已恢复的目录书签。
#[tauri::command]
pub fn sandbox_status(state: State<'_, AppState>) -> SandboxStatus {
    state.sandbox.status()
}

/// 撤销一个目录的安全作用域授权并关闭访问句柄。
#[tauri::command]
pub fn revoke_folder_access(state: State<'_, AppState>, path: String) -> Result<(), AppError> {
    state.sandbox.revoke(&path)
}

/// 用系统默认浏览器打开 http/https 链接。
#[tauri::command]
pub fn open_url(url: String) -> Result<(), AppError> {
    validate_web_url(&url)?;
    std::process::Command::new("/usr/bin/open")
        .arg(url.trim())
        .spawn()
        .map(|_| ())
        .map_err(|err| AppError::new(contracts::ErrorCode::Internal, err.to_string()))
}

fn validate_web_url(url: &str) -> Result<(), AppError> {
    let value = url.trim();
    if value.starts_with("https://") || value.starts_with("http://") {
        Ok(())
    } else {
        Err(AppError::new(
            contracts::ErrorCode::InvalidPath,
            "只允许打开 http/https 链接",
        ))
    }
}

fn validate_absolute_paths(paths: &[String]) -> Result<(), AppError> {
    if paths.is_empty() {
        return Err(AppError::new(
            contracts::ErrorCode::InvalidPath,
            "没有可操作的文件",
        ));
    }
    for path in paths {
        if !path.starts_with('/') {
            return Err(AppError::new(
                contracts::ErrorCode::InvalidPath,
                format!("需要绝对路径: {path}"),
            ));
        }
    }
    Ok(())
}

fn validate_bundle_id(bundle_id: &str) -> Result<String, AppError> {
    let id = bundle_id.trim();
    if id.is_empty()
        || id.starts_with('-')
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
    {
        return Err(AppError::new(
            contracts::ErrorCode::InvalidPath,
            "无效的应用标识",
        ));
    }
    Ok(id.to_owned())
}

fn open_entries_args(paths: &[String]) -> Vec<String> {
    paths.to_vec()
}

fn open_with_app_args(paths: &[String], bundle_id: &str) -> Vec<String> {
    let mut args = vec!["-b".to_string(), bundle_id.to_string()];
    args.extend(paths.iter().cloned());
    args
}

fn reveal_in_finder_args(paths: &[String]) -> Vec<String> {
    let mut args = vec!["-R".to_string()];
    args.extend(paths.iter().cloned());
    args
}

fn terminal_directory(path: &str) -> String {
    let target = Path::new(path);
    if target.is_dir() {
        return path.to_owned();
    }
    target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".to_string())
}

fn open_in_terminal_args(directory: &str) -> Vec<String> {
    vec![
        "-a".to_string(),
        "Terminal".to_string(),
        directory.to_string(),
    ]
}

fn spawn_open(args: &[String]) -> Result<(), AppError> {
    std::process::Command::new("/usr/bin/open")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|err| AppError::new(contracts::ErrorCode::Internal, err.to_string()))
}

/// 用系统默认应用打开文件或文件夹。
#[tauri::command]
pub fn open_entries(paths: Vec<String>) -> Result<(), AppError> {
    validate_absolute_paths(&paths)?;
    spawn_open(&open_entries_args(&paths))
}

/// 用指定 bundle id 的应用打开文件。
#[tauri::command]
pub fn open_with_app(paths: Vec<String>, bundle_id: String) -> Result<(), AppError> {
    validate_absolute_paths(&paths)?;
    let bundle_id = validate_bundle_id(&bundle_id)?;
    spawn_open(&open_with_app_args(&paths, &bundle_id))
}

/// 在访达中显示条目（选中目标）。
#[tauri::command]
pub fn reveal_in_finder(paths: Vec<String>) -> Result<(), AppError> {
    validate_absolute_paths(&paths)?;
    spawn_open(&reveal_in_finder_args(&paths))
}

/// 在终端中打开条目所在目录。
#[tauri::command]
pub fn open_in_terminal(path: String) -> Result<(), AppError> {
    validate_absolute_paths(std::slice::from_ref(&path))?;
    let directory = terminal_directory(&path);
    spawn_open(&open_in_terminal_args(&directory))
}

/// 调用系统应用选择器，取消时返回 `None`；否则返回 `{ bundleId, name, path }` 的 JSON。
#[tauri::command]
pub async fn choose_application() -> Result<Option<String>, AppError> {
    tauri::async_runtime::spawn_blocking(|| {
        let output = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", "POSIX path of (choose application)"])
            .stdin(Stdio::null())
            .output()
            .map_err(|err| AppError::new(contracts::ErrorCode::Internal, err.to_string()))?;
        if !output.status.success() {
            return Ok(None);
        }
        let raw = String::from_utf8_lossy(&output.stdout)
            .trim()
            .trim_end_matches('/')
            .to_string();
        if raw.is_empty() {
            return Ok(None);
        }
        let Some((bundle_id, name)) = settings::apps::app_identity(Path::new(&raw)) else {
            return Err(AppError::new(
                contracts::ErrorCode::NotFound,
                "无法读取所选应用的信息",
            ));
        };
        let icon = settings::launch_services::icon_for_path(&raw);
        Ok(Some(
            serde_json::json!({
                "bundleId": bundle_id,
                "name": name,
                "path": raw,
                "iconBase64": icon,
            })
            .to_string(),
        ))
    })
    .await
    .map_err(|err| task_error("choose_application task", err))?
}

/// 查询系统当前用于打开该路径的默认应用，返回 `{ bundleId, name, path, iconBase64 }` 的 JSON。
#[tauri::command]
pub async fn default_application(path: String) -> Result<Option<String>, AppError> {
    validate_absolute_paths(std::slice::from_ref(&path))?;
    tauri::async_runtime::spawn_blocking(move || {
        settings::launch_services::default_application(&path)
    })
    .await
    .map_err(|err| task_error("default_application task", err))
}

/// 按 bundle id 查找系统中的应用包路径；找不到返回 None。
#[tauri::command]
pub async fn application_path_for_bundle_id(bundle_id: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        settings::launch_services::application_path_for_bundle_id(&bundle_id)
    })
    .await
    .unwrap_or(None)
}

/// 读取某个路径（通常是应用包）的系统图标，返回 256px PNG 的 base64；失败返回 None。
#[tauri::command]
pub async fn icon_for_path(path: String) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    tauri::async_runtime::spawn_blocking(move || settings::launch_services::icon_for_path(&path))
        .await
        .unwrap_or(None)
}

/// 批量读取多个路径（应用包、文件夹等）的系统图标；非法路径对应位置返回 None。
#[tauri::command]
pub async fn icons_for_paths(paths: Vec<String>) -> Vec<Option<String>> {
    let count = paths.len();
    tauri::async_runtime::spawn_blocking(move || {
        let is_valid_path = |path: &str| path.starts_with('/');
        let valid: Vec<String> = paths
            .iter()
            .filter(|path| is_valid_path(path))
            .cloned()
            .collect();
        let mut icons = settings::launch_services::icons_for_paths(&valid).into_iter();
        paths
            .iter()
            .map(|path| {
                if is_valid_path(path) {
                    icons.next().flatten()
                } else {
                    None
                }
            })
            .collect()
    })
    .await
    .unwrap_or_else(|_| vec![None; count])
}

/// 读取某个目录的偏好 JSON。
#[tauri::command]
pub fn get_directory_preferences(
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<String>, AppError> {
    state.settings.get_directory_preferences(&path)
}

/// 保存某个目录的偏好 JSON，保留未知字段由调用方负责。
#[tauri::command]
pub fn save_directory_preferences(
    state: State<'_, AppState>,
    path: String,
    json: String,
) -> Result<(), AppError> {
    state.settings.save_directory_preferences(&path, &json)
}

/// 复制条目到目标目录；冲突按整批策略处理。
#[tauri::command]
pub fn copy_entries(
    state: State<'_, AppState>,
    sources: Vec<String>,
    dest_dir: String,
    conflict: ConflictAction,
) -> Result<OpReport, AppError> {
    let report = state.ops.copy(&sources, &dest_dir, conflict)?;
    sync_tags_report(&state, &report, true);
    Ok(report)
}

/// 移动条目到目标目录。
#[tauri::command]
pub fn move_entries(
    state: State<'_, AppState>,
    sources: Vec<String>,
    dest_dir: String,
    conflict: ConflictAction,
) -> Result<OpReport, AppError> {
    let report = state.ops.move_entries(&sources, &dest_dir, conflict)?;
    sync_tags_report(&state, &report, false);
    Ok(report)
}

/// 返回目标目录中已经存在同名项的源路径，供粘贴前逐项询问冲突处理。
#[tauri::command]
pub fn find_conflicts(
    state: State<'_, AppState>,
    sources: Vec<String>,
    dest_dir: String,
) -> Vec<String> {
    state.ops.find_conflicts(&sources, &dest_dir)
}

/// 把条目移到废纸篓（macOS 上走系统 NSFileManager）。
#[tauri::command]
pub fn delete_to_trash(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<OpReport, AppError> {
    let report = state.ops.delete_to_trash(&paths)?;
    sync_tags_report(&state, &report, false);
    Ok(report)
}

/// 永久删除条目（不经过废纸篓）。
#[tauri::command]
pub fn delete_permanent(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<OpReport, AppError> {
    validate_absolute_paths(&paths)?;
    let report = state.ops.delete_permanent(&paths)?;
    for path in &report.completed {
        let _ = state.tags.delete_path(path);
    }
    Ok(report)
}

/// 把废纸篓里的条目放回原路径。
#[tauri::command]
pub fn put_back_from_trash(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<OpReport, AppError> {
    validate_absolute_paths(&paths)?;
    let report = state.ops.put_back_from_trash(&paths)?;
    sync_tags_report(&state, &report, false);
    Ok(report)
}

fn sync_tags_report(state: &State<'_, AppState>, report: &OpReport, copy: bool) {
    for pair in &report.pairs {
        let _ = state.tags.transfer_path(&pair.source, &pair.target, copy);
    }
}

/// 清空系统废纸篓（经访达执行）。
#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>) -> Result<(), AppError> {
    state.ops.empty_trash()
}

/// 在父目录下新建文件夹，返回新目录路径。
#[tauri::command]
pub fn create_folder(
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> Result<String, AppError> {
    state.ops.create_folder(&parent, &name)
}

/// 在父目录下新建文件；重名时追加「 2」「 3」…，并按扩展名写入最小模板。
#[tauri::command]
pub fn create_file(parent: String, name: String) -> Result<String, AppError> {
    validate_absolute_paths(std::slice::from_ref(&parent))?;
    validate_new_file_name(&name)?;
    let parent_dir = Path::new(&parent);
    if !parent_dir.is_dir() {
        return Err(AppError::new(
            contracts::ErrorCode::InvalidPath,
            format!("不是目录: {parent}"),
        ));
    }
    let target = unique_new_file_path(parent_dir, &name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|err| AppError::new(contracts::ErrorCode::Io, err.to_string()))?;
    if let Some(bytes) = new_file_template(&target) {
        file.write_all(&bytes)
            .map_err(|err| AppError::new(contracts::ErrorCode::Io, err.to_string()))?;
    }
    Ok(target.to_string_lossy().into_owned())
}

fn validate_new_file_name(name: &str) -> Result<(), AppError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(AppError::new(
            contracts::ErrorCode::InvalidPath,
            format!("无效的文件名: {name}"),
        ));
    }
    Ok(())
}

/// 重名时生成 `名字 2.ext`、`名字 3.ext`…；没有扩展名时追加到末尾。
fn unique_new_file_path(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    let (stem, extension) = match name.rfind('.') {
        Some(index) if index > 0 => (&name[..index], &name[index..]),
        _ => (name, ""),
    };
    for number in 2.. {
        let candidate = parent.join(format!("{stem} {number}{extension}"));
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    unreachable!()
}

fn new_file_template(path: &Path) -> Option<Vec<u8>> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())?;
    let entries: Vec<(&str, &[u8])> = match extension.as_str() {
        "docx" => docx_entries(),
        "xlsx" => xlsx_entries(),
        "pptx" => pptx_entries(),
        "pages" => iwork_entries("com.apple.iwork.pages"),
        "numbers" => iwork_entries("com.apple.iwork.numbers"),
        "key" => iwork_entries("com.apple.iwork.keynote"),
        _ => return None,
    };
    Some(stored_zip(&entries))
}

fn docx_entries() -> Vec<(&'static str, &'static [u8])> {
    vec![
        (
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
        ),
        (
            "word/document.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document>"#,
        ),
    ]
}

fn xlsx_entries() -> Vec<(&'static str, &'static [u8])> {
    vec![
        (
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetData/></worksheet>"#,
        ),
    ]
}

fn pptx_entries() -> Vec<(&'static str, &'static [u8])> {
    vec![
        (
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#,
        ),
        (
            "ppt/presentation.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId2"/></p:sldMasterIdLst><p:sldIdLst><p:sldId id="256" r:id="rId3"/></p:sldIdLst><p:sldSz cx="9144000" cy="6858000" type="screen4x3"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"#,
        ),
        (
            "ppt/slides/slide1.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#,
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#,
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank" preserve="1"><p:cSld name="Blank"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sldLayout>"#,
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#,
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#,
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#,
        ),
    ]
}

fn iwork_entries(document_type: &'static str) -> Vec<(&'static str, &'static [u8])> {
    // iWork 是私有格式，只写入元数据 plist 和空的 Document.iwa 占位。
    let properties: &'static [u8] = match document_type {
        "com.apple.iwork.pages" => br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>documentUUID</key>
    <string>00000000-0000-0000-0000-000000000000</string>
    <key>fileFormatVersion</key>
    <string>2024.1</string>
    <key>documentType</key>
    <string>com.apple.iwork.pages</string>
</dict>
</plist>"#,
        "com.apple.iwork.numbers" => br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>documentUUID</key>
    <string>00000000-0000-0000-0000-000000000000</string>
    <key>fileFormatVersion</key>
    <string>2024.1</string>
    <key>documentType</key>
    <string>com.apple.iwork.numbers</string>
</dict>
</plist>"#,
        _ => br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>documentUUID</key>
    <string>00000000-0000-0000-0000-000000000000</string>
    <key>fileFormatVersion</key>
    <string>2024.1</string>
    <key>documentType</key>
    <string>com.apple.iwork.keynote</string>
</dict>
</plist>"#,
    };
    vec![
        (
            "Metadata/BuildVersionHistory.plist",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>BuildVersionHistory</key>
    <array>
        <string>Template</string>
    </array>
</dict>
</plist>"#,
        ),
        ("Metadata/Properties.plist", properties),
        ("Index/Document.iwa", &[0u8]),
    ]
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// 只用 stored 模式写 ZIP，避免给桌面端引入压缩库。
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// 重命名条目，返回新路径。
#[tauri::command]
pub fn rename_entry(
    state: State<'_, AppState>,
    path: String,
    new_name: String,
) -> Result<String, AppError> {
    let target = state.ops.rename(&path, &new_name)?;
    let _ = state.tags.transfer_path(&path, &target, false);
    Ok(target)
}

/// 入队一个文件操作任务，返回任务 id。
#[tauri::command]
pub fn enqueue_task(
    state: State<'_, AppState>,
    kind: TaskKind,
    sources: Vec<String>,
    dest_dir: Option<String>,
    conflict: ConflictAction,
) -> Result<String, AppError> {
    state.tasks.enqueue(kind, sources, dest_dir, conflict)
}

/// 入队一个任务，并为冲突项携带逐项选择的冲突策略。
#[tauri::command]
pub fn enqueue_task_with_conflicts(
    state: State<'_, AppState>,
    kind: TaskKind,
    sources: Vec<String>,
    dest_dir: Option<String>,
    conflict: ConflictAction,
    conflicts: Vec<TaskConflictOverride>,
) -> Result<String, AppError> {
    state
        .tasks
        .enqueue_with_conflicts(kind, sources, dest_dir, conflict, conflicts)
}

/// 在后台线程启动任务，立即返回；进度通过 `task_snapshot` 查询。
#[tauri::command]
pub fn start_task(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    let tasks = std::sync::Arc::clone(&state.tasks);
    std::thread::spawn(move || {
        let _ = tasks.start(&id);
    });
    Ok(())
}

#[tauri::command]
pub fn pause_task(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tasks.pause(&id)
}

#[tauri::command]
pub fn resume_task(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tasks.resume(&id)
}

#[tauri::command]
pub fn cancel_task(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tasks.cancel(&id)
}

/// 重置失败项后需再调用 `start_task` 重新执行。
#[tauri::command]
pub fn retry_task(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tasks.retry(&id)
}

#[tauri::command]
pub fn undo_task(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tasks.undo(&id)
}

#[tauri::command]
pub fn task_snapshot(state: State<'_, AppState>) -> Vec<TaskSnapshot> {
    state.tasks.snapshot()
}

/// 撤销最近一个可撤销的文件操作（任务队列优先，其次批量重命名）；返回被撤销的对象标识。
#[tauri::command]
pub fn undo_last_operation(state: State<'_, AppState>) -> Result<Option<String>, AppError> {
    let task = state
        .tasks
        .snapshot()
        .into_iter()
        .rev()
        .find(|item| item.can_undo);
    let rename_at = state.rename.last_undo_at();
    let prefer_rename = match (&task, rename_at) {
        (None, Some(_)) => true,
        (Some(item), Some(at)) => at > item.created_at_ms,
        _ => false,
    };
    if !prefer_rename {
        if let Some(item) = task {
            state.tasks.undo(&item.id)?;
            return Ok(Some(format!("task:{}", item.id)));
        }
    }
    match state.rename.undo() {
        Ok(report) => {
            for pair in report.pairs.iter().rev() {
                let _ = state.tags.transfer_path(&pair.target, &pair.source, false);
            }
            Ok(Some("batch-rename".to_string()))
        }
        Err(err) if err.code == contracts::ErrorCode::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// 生成文件预览内容（Markdown 转 HTML、文本与 Diff 返回结构，其余只判定类型）。
#[tauri::command]
pub fn preview_file(state: State<'_, AppState>, path: String) -> Result<PreviewContent, AppError> {
    let path = state.sandbox.resolve_path(&path);
    state.sandbox.ensure_access(&path)?;
    state.preview.preview(&path)
}

/// 解析思维导图文件（FreeMind / OPML / XMind）。
#[tauri::command]
pub fn parse_mindmap(state: State<'_, AppState>, path: String) -> Result<Mindmap, AppError> {
    let path = state.sandbox.resolve_path(&path);
    state.sandbox.ensure_access(&path)?;
    state.mindmap.parse(&path)
}

/// 扫描目录并更新搜索索引（增量：未变文件跳过）。
#[tauri::command]
pub fn index_directory(state: State<'_, AppState>, root: String) -> Result<SearchStatus, AppError> {
    let root = state.sandbox.resolve_path(&root);
    state.sandbox.ensure_access(&root)?;
    state.search.index_directory(&root)
}

#[tauri::command]
pub fn search_files(
    state: State<'_, AppState>,
    mut request: SearchRequest,
) -> Result<Vec<SearchHit>, AppError> {
    if let Some(root) = request.root.take() {
        let root = state.sandbox.resolve_path(&root);
        state.sandbox.ensure_access(&root)?;
        request.root = Some(root);
    }
    state.search.search(&request)
}

/// 流式搜索：通过 channel 推送索引补全过程中的结果快照。
#[tauri::command]
pub async fn search_stream(
    state: State<'_, AppState>,
    mut request: SearchRequest,
    request_id: String,
    on_event: tauri::ipc::Channel<SearchStreamEvent>,
) -> Result<(), AppError> {
    if let Some(root) = request.root.take() {
        let root = state.sandbox.resolve_path(&root);
        state.sandbox.ensure_access(&root)?;
        request.root = Some(root);
    }
    let search = std::sync::Arc::clone(&state.search);
    tauri::async_runtime::spawn_blocking(move || {
        search.search_stream(&request, &request_id, &mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
    .map_err(|err| {
        AppError::new(
            contracts::ErrorCode::Internal,
            format!("search stream task: {err}"),
        )
    })?
}

/// 取消进行中的流式搜索。
#[tauri::command]
pub fn cancel_search(state: State<'_, AppState>, request_id: String) {
    state.search.cancel_search(&request_id);
}

#[tauri::command]
pub fn search_status(state: State<'_, AppState>) -> Result<SearchStatus, AppError> {
    state.search.status()
}

#[tauri::command]
pub fn clear_search_index(state: State<'_, AppState>) -> Result<(), AppError> {
    state.search.clear()
}

#[tauri::command]
pub fn list_tags(state: State<'_, AppState>) -> Result<Vec<Tag>, AppError> {
    state.tags.list_tags()
}

#[tauri::command]
pub fn create_tag(
    state: State<'_, AppState>,
    name: String,
    color: Option<String>,
) -> Result<Tag, AppError> {
    state.tags.create_tag(&name, color)
}

#[tauri::command]
pub fn delete_tag(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tags.delete_tag(&id)
}

#[tauri::command]
pub fn tags_for(state: State<'_, AppState>, path: String) -> Result<Vec<Tag>, AppError> {
    state.tags.tags_for(&path)
}

#[tauri::command]
pub fn set_file_tags(
    state: State<'_, AppState>,
    path: String,
    tag_ids: Vec<String>,
) -> Result<(), AppError> {
    state.tags.set_tags(&path, &tag_ids)
}

#[tauri::command]
pub fn paths_for_tag(state: State<'_, AppState>, tag_id: String) -> Result<Vec<String>, AppError> {
    state.tags.paths_for_tag(&tag_id)
}

#[tauri::command]
pub fn set_rating(state: State<'_, AppState>, path: String, stars: u8) -> Result<(), AppError> {
    state.tags.set_rating(&path, stars)
}

#[tauri::command]
pub fn rating_for(state: State<'_, AppState>, path: String) -> Result<u8, AppError> {
    state.tags.rating_for(&path)
}

#[tauri::command]
pub fn list_favorite_folders(state: State<'_, AppState>) -> Result<Vec<FavoriteFolder>, AppError> {
    state.tags.list_folders()
}

#[tauri::command]
pub fn save_favorite_folder(
    state: State<'_, AppState>,
    folder: FavoriteFolder,
) -> Result<(), AppError> {
    state.tags.save_folder(folder)
}

#[tauri::command]
pub fn delete_favorite_folder(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.tags.delete_folder(&id)
}

#[tauri::command]
pub fn list_shortcuts(state: State<'_, AppState>) -> Result<Vec<Shortcut>, AppError> {
    state.shortcuts.list_shortcuts()
}

#[tauri::command]
pub fn set_shortcut(
    state: State<'_, AppState>,
    id: String,
    binding: String,
) -> Result<Vec<Shortcut>, AppError> {
    state.shortcuts.set_shortcut(&id, &binding)
}

#[tauri::command]
pub fn reset_shortcut(state: State<'_, AppState>, id: String) -> Result<Vec<Shortcut>, AppError> {
    state.shortcuts.reset_shortcut(&id)
}

#[tauri::command]
pub fn reset_all_shortcuts(state: State<'_, AppState>) -> Result<Vec<Shortcut>, AppError> {
    state.shortcuts.reset_all_shortcuts()
}

/// 诊断反馈：应用版本、系统与数据库位置。
#[tauri::command]
pub fn diagnostics_info() -> DiagnosticsInfo {
    DiagnosticsInfo {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        db_path: settings::default_db_path().to_string_lossy().into_owned(),
        search_db_path: crate::state::default_search_db_path()
            .to_string_lossy()
            .into_owned(),
        tags_db_path: crate::state::default_tags_db_path()
            .to_string_lossy()
            .into_owned(),
    }
}

#[tauri::command]
pub fn get_theme(state: State<'_, AppState>) -> Result<ThemeSettings, AppError> {
    state.theme.get_theme()
}

#[tauri::command]
pub fn save_theme(
    state: State<'_, AppState>,
    settings: ThemeSettings,
) -> Result<ThemeSettings, AppError> {
    state.theme.save_theme(settings)
}

#[tauri::command]
pub fn preview_batch_rename(
    state: State<'_, AppState>,
    request: BatchRenameRequest,
) -> Result<BatchRenamePlan, AppError> {
    state.rename.preview(&request)
}

#[tauri::command]
pub fn execute_batch_rename(
    state: State<'_, AppState>,
    request: BatchRenameRequest,
) -> Result<OpReport, AppError> {
    let report = state.rename.execute(&request)?;
    for pair in &report.pairs {
        let _ = state.tags.transfer_path(&pair.source, &pair.target, false);
    }
    Ok(report)
}

#[tauri::command]
pub fn undo_batch_rename(state: State<'_, AppState>) -> Result<OpReport, AppError> {
    let report = state.rename.undo()?;
    for pair in &report.pairs {
        let _ = state.tags.transfer_path(&pair.target, &pair.source, false);
    }
    Ok(report)
}

#[tauri::command]
pub fn list_batch_rename_presets(
    state: State<'_, AppState>,
) -> Result<Vec<BatchRenamePreset>, AppError> {
    state.rename.list_presets()
}

#[tauri::command]
pub fn save_batch_rename_preset(
    state: State<'_, AppState>,
    preset: BatchRenamePreset,
) -> Result<Vec<BatchRenamePreset>, AppError> {
    state.rename.save_preset(preset)
}

#[tauri::command]
pub fn delete_batch_rename_preset(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<BatchRenamePreset>, AppError> {
    state.rename.delete_preset(&name)
}

#[tauri::command]
pub fn network_parse_mount_address(
    state: State<'_, AppState>,
    input: String,
) -> Result<NetworkMountAddress, AppError> {
    state.network.parse_mount_address(&input)
}

#[tauri::command]
pub fn network_mount(state: State<'_, AppState>, input: String) -> Result<MountInfo, AppError> {
    state.network.mount(&input)
}

#[tauri::command]
pub fn network_unmount(state: State<'_, AppState>, mount_point: String) -> Result<(), AppError> {
    state.network.unmount(&mount_point)
}

#[tauri::command]
pub fn network_list_mounts(state: State<'_, AppState>) -> Vec<MountInfo> {
    state.network.list_mounts()
}

#[tauri::command]
pub fn network_discover(state: State<'_, AppState>, timeout_ms: u64) -> Vec<NetworkServer> {
    state.network.discover(timeout_ms)
}

#[tauri::command]
pub fn network_list_locations(
    state: State<'_, AppState>,
) -> Result<Vec<NetworkLocation>, AppError> {
    state.network.list_locations()
}

#[tauri::command]
pub fn network_save_location(
    state: State<'_, AppState>,
    location: NetworkLocation,
) -> Result<Vec<NetworkLocation>, AppError> {
    state.network.save_location(location)
}

#[tauri::command]
pub fn network_delete_location(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<NetworkLocation>, AppError> {
    state.network.delete_location(&id)
}

#[tauri::command]
pub fn sftp_host_fingerprint(
    state: State<'_, AppState>,
    request: SftpConnectionRequest,
) -> Result<String, AppError> {
    state.network.sftp_host_fingerprint(&request)
}

#[tauri::command]
pub fn sftp_list(
    state: State<'_, AppState>,
    request: SftpConnectionRequest,
    path: String,
) -> Result<Vec<SftpEntry>, AppError> {
    state.network.sftp_list(&request, &path)
}

#[tauri::command]
pub fn sftp_read(
    state: State<'_, AppState>,
    request: SftpConnectionRequest,
    path: String,
) -> Result<Vec<u8>, AppError> {
    state.network.sftp_read(&request, &path)
}

#[tauri::command]
pub fn sftp_write(
    state: State<'_, AppState>,
    request: SftpConnectionRequest,
    path: String,
    data: Vec<u8>,
) -> Result<(), AppError> {
    state.network.sftp_write(&request, &path, &data)
}

#[tauri::command]
pub fn delivery_list_staging(
    state: State<'_, AppState>,
) -> Result<Vec<FileDeliveryEntry>, AppError> {
    state.delivery.list_staging()
}

#[tauri::command]
pub fn delivery_add_staging(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<FileDeliveryEntry>, AppError> {
    state.delivery.add_staging(paths)
}

#[tauri::command]
pub fn delivery_remove_staging(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<FileDeliveryEntry>, AppError> {
    state.delivery.remove_staging(&id)
}

#[tauri::command]
pub fn delivery_clear_staging(state: State<'_, AppState>) -> Result<(), AppError> {
    state.delivery.clear_staging()
}

#[tauri::command]
pub fn delivery_update_staging(
    state: State<'_, AppState>,
    id: String,
    current_location: Option<String>,
) -> Result<Vec<FileDeliveryEntry>, AppError> {
    state.delivery.update_staging(&id, current_location)
}

#[tauri::command]
pub fn localsend_status(state: State<'_, AppState>) -> LocalSendStatus {
    state.delivery.localsend_status()
}

#[tauri::command]
pub fn localsend_set_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<LocalSendStatus, AppError> {
    state.delivery.localsend_set_enabled(enabled)
}

#[tauri::command]
pub fn localsend_set_alias(
    state: State<'_, AppState>,
    alias: String,
) -> Result<LocalSendStatus, AppError> {
    state.delivery.localsend_set_alias(&alias)
}

#[tauri::command]
pub fn localsend_set_receive_directory(
    state: State<'_, AppState>,
    path: String,
) -> Result<LocalSendStatus, AppError> {
    state.delivery.localsend_set_receive_directory(&path)
}

#[tauri::command]
pub fn localsend_start(state: State<'_, AppState>) -> Result<LocalSendStatus, AppError> {
    state.delivery.localsend_start()
}

#[tauri::command]
pub fn localsend_stop(state: State<'_, AppState>) -> Result<LocalSendStatus, AppError> {
    state.delivery.localsend_stop()
}

#[tauri::command]
pub fn localsend_connect(
    state: State<'_, AppState>,
    address: String,
    port: u16,
) -> Result<LocalSendDevice, AppError> {
    state.delivery.localsend_connect(&address, port)
}

#[tauri::command]
pub fn localsend_send(
    state: State<'_, AppState>,
    device: LocalSendDevice,
    paths: Vec<String>,
    pin: Option<String>,
) -> Result<LocalSendSendResult, AppError> {
    state.delivery.localsend_send(&device, paths, pin)
}

#[tauri::command]
pub fn localsend_pending_incoming(state: State<'_, AppState>) -> Option<LocalSendIncomingRequest> {
    state.delivery.localsend_pending_incoming()
}

#[tauri::command]
pub fn localsend_respond_incoming(
    state: State<'_, AppState>,
    id: String,
    accepted: bool,
    directory: Option<String>,
) -> Result<(), AppError> {
    state
        .delivery
        .localsend_respond_incoming(&id, accepted, directory)
}

#[tauri::command]
pub fn airdrop_supported(state: State<'_, AppState>) -> bool {
    state.delivery.airdrop_supported()
}

#[tauri::command]
pub fn airdrop_send(state: State<'_, AppState>, paths: Vec<String>) -> Result<(), AppError> {
    state.delivery.airdrop_send(paths)
}

#[tauri::command]
pub fn disk_list(state: State<'_, AppState>) -> Result<Vec<DiskInfo>, AppError> {
    state.disks.list_disks()
}

#[tauri::command]
pub fn disk_eject(state: State<'_, AppState>, path: String) -> Result<(), AppError> {
    state.disks.eject(&path)
}

#[tauri::command]
pub fn photo_metadata(state: State<'_, AppState>, path: String) -> Result<PhotoMetadata, AppError> {
    state.sandbox.ensure_access(&path)?;
    state.photos.metadata(&path)
}

fn ai_analysis_enabled(settings: &dyn SettingsStore) -> Result<bool, AppError> {
    Ok(settings
        .get_setting("ai_analysis_enabled")?
        .is_some_and(|value| value.eq_ignore_ascii_case("true")))
}

fn photo_source_stamp(path: &str) -> (i64, i64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as i64);
    (mtime_ms, meta.len() as i64)
}

fn analyze_photo(
    settings: &dyn SettingsStore,
    analyzer: &dyn PhotoAnalysisService,
    store: &dyn PhotoAnalysisStore,
    search: &dyn SearchIndex,
    path: &str,
) -> Result<PhotoAnalysis, AppError> {
    if !ai_analysis_enabled(settings)? {
        return Err(AppError::new(
            contracts::ErrorCode::Unsupported,
            "AI 分析已在设置中关闭",
        ));
    }
    let analysis = match analyzer.analyze(path) {
        Ok(analysis) => analysis,
        Err(err) => {
            let _ = store.record_failure(path, &err.message);
            return Err(err);
        }
    };
    let (mtime_ms, size) = photo_source_stamp(path);
    store.save_analysis_with_source(&analysis, mtime_ms, size)?;
    search.reindex_path(path)?;
    Ok(analysis)
}

/// 用 macOS Vision 分析图片：场景分类、AI 标签、OCR 与人脸观测。
/// 结果写入持久化存储并刷新该文件的搜索索引。
#[tauri::command]
pub async fn photo_analyze(
    state: State<'_, AppState>,
    path: String,
) -> Result<PhotoAnalysis, AppError> {
    if !ai_analysis_enabled(state.settings.as_ref())? {
        return Err(AppError::new(
            contracts::ErrorCode::Unsupported,
            "AI 分析已在设置中关闭",
        ));
    }
    state.sandbox.ensure_access(&path)?;
    let settings = std::sync::Arc::clone(&state.settings);
    let analyzer = std::sync::Arc::clone(&state.photo_ai);
    let store = std::sync::Arc::clone(&state.photo_analysis_store);
    let search = std::sync::Arc::clone(&state.search);
    let target = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        analyze_photo(
            settings.as_ref(),
            analyzer.as_ref(),
            store.as_ref(),
            search.as_ref(),
            &target,
        )
    })
    .await
    .map_err(|err| {
        AppError::new(
            contracts::ErrorCode::Internal,
            format!("photo analysis task: {err}"),
        )
    })?
}

#[tauri::command]
pub fn photo_analysis_stats(state: State<'_, AppState>) -> Result<PhotoAnalysisStats, AppError> {
    state.photo_analysis_store.stats()
}

#[tauri::command]
pub fn photo_folder_cover(
    state: State<'_, AppState>,
    directory: String,
) -> Result<Option<PhotoCover>, AppError> {
    let directory = state.sandbox.resolve_path(&directory);
    state.sandbox.ensure_access(&directory)?;
    state.photos.folder_cover(&directory)
}

/// 计算文件的 SHA-256 十六进制摘要。
#[tauri::command]
pub fn file_hash(path: String) -> Result<String, AppError> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(&path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[tauri::command]
pub fn convert_image(
    state: State<'_, AppState>,
    request: ConvertImageRequest,
) -> Result<(), AppError> {
    state.sandbox.ensure_access(&request.input)?;
    state.sandbox.ensure_access(&request.output)?;
    state.convert.convert_image(request)
}

#[tauri::command]
pub fn convert_document(
    state: State<'_, AppState>,
    request: ConvertDocumentRequest,
) -> Result<(), AppError> {
    state.sandbox.ensure_access(&request.input)?;
    state.sandbox.ensure_access(&request.output)?;
    state.convert.convert_document(request)
}

/// 列出内置与用户插件目录中的插件。
#[tauri::command]
pub fn list_plugins(state: State<'_, AppState>) -> Result<Vec<InstalledPlugin>, AppError> {
    state.plugins.list_plugins()
}

/// 重新扫描插件目录。
#[tauri::command]
pub fn refresh_plugins(state: State<'_, AppState>) -> Result<Vec<InstalledPlugin>, AppError> {
    state.plugins.refresh_plugins()
}

/// 启用或停用插件（持久化到设置键 `plugins_disabled_v1`）。
#[tauri::command]
pub fn plugin_set_enabled(
    state: State<'_, AppState>,
    plugin_id: String,
    enabled: bool,
) -> Result<(), AppError> {
    state.plugins.set_enabled(&plugin_id, enabled)
}

/// 执行插件命令；内置文件转换插件直接调用独立转换服务。
#[tauri::command]
pub async fn execute_plugin_command(
    state: State<'_, AppState>,
    request: PluginExecuteRequest,
) -> Result<PluginExecutionResult, AppError> {
    for file in &request.files {
        state.sandbox.ensure_access(&file.path)?;
    }
    if let Some(dir) = &request.output_dir {
        if !dir.trim().is_empty() {
            state.sandbox.ensure_access(dir)?;
        }
    }
    let plugins = std::sync::Arc::clone(&state.plugins);
    tauri::async_runtime::spawn_blocking(move || plugins.execute(request))
        .await
        .map_err(|err| {
            AppError::new(
                contracts::ErrorCode::Internal,
                format!("plugin task: {err}"),
            )
        })?
}

#[tauri::command]
pub fn quicklook_open(state: State<'_, AppState>, path: String) -> Result<(), AppError> {
    state.platform.quicklook(&path)
}

/// 从应用内拖出文件到访达或其他应用（原生拖拽会话）。
#[tauri::command]
pub fn start_file_drag(
    window: tauri::WebviewWindow,
    paths: Vec<String>,
    x: f64,
    y: f64,
    source_dir: Option<String>,
) -> Result<(), AppError> {
    crate::file_drag::begin(&window, &paths, x, y, source_dir)
}

/// 判断落点是否来自应用内拖拽；是则返回源目录。
#[tauri::command]
pub fn internal_drag_source(paths: Vec<String>) -> Option<String> {
    crate::file_drag::internal_source(&paths)
}

#[tauri::command]
pub fn run_home_script(
    path: String,
    name: String,
    command: String,
    shell: String,
    working_directory: String,
) -> Result<(), AppError> {
    crate::home_script::run(&path, &name, &command, &shell, &working_directory)
}

#[tauri::command]
pub fn default_folder_handler_status() -> crate::settings_system::DefaultFolderHandlerStatus {
    crate::settings_system::folder_handler_status()
}

#[tauri::command]
pub fn set_default_folder_handler(restore: bool) -> Result<String, AppError> {
    crate::settings_system::set_folder_handler(restore)
}

#[tauri::command]
pub fn sandbox_retry_unavailable(state: State<'_, AppState>) -> SandboxStatus {
    state.sandbox.retry_unavailable();
    state.sandbox.status()
}

#[tauri::command]
pub fn copy_file_promises(state: State<'_, AppState>, paths: Vec<String>) -> Result<(), AppError> {
    state.platform.copy_file_promises(paths)
}

#[tauri::command]
pub fn bridge_status(state: State<'_, AppState>) -> BridgeStatus {
    state.platform.bridge_status()
}

#[tauri::command]
pub fn delivery_menu_bar_running(state: State<'_, AppState>) -> bool {
    state.delivery.menu_bar_running()
}

#[tauri::command]
pub fn delivery_menu_bar_start(state: State<'_, AppState>) -> Result<(), AppError> {
    let open_command = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.ancestors()
                .find(|p| p.extension().is_some_and(|ext| ext == "app"))
                .map(|bundle| format!("/usr/bin/open '{}'", bundle.display()))
        })
        .unwrap_or_else(|| "/usr/bin/open -a Finder-Rust".to_string());
    state.delivery.menu_bar_start(open_command)
}

#[tauri::command]
pub fn delivery_menu_bar_stop(state: State<'_, AppState>) -> Result<(), AppError> {
    state.delivery.menu_bar_stop()
}

#[tauri::command]
pub fn migration_status(state: State<'_, AppState>) -> Result<MigrationStatus, AppError> {
    state.migration.status()
}

#[tauri::command]
pub fn migrate_data(state: State<'_, AppState>) -> Result<MigrationStatus, AppError> {
    state.migration.migrate()
}

#[tauri::command]
pub fn rollback_migration(state: State<'_, AppState>) -> Result<MigrationStatus, AppError> {
    state.migration.rollback()
}

/// 新建一个独立窗口，返回新窗口标签；新窗口启动后按设置页的默认布局和默认打开路径初始化。
#[tauri::command]
pub fn new_window(app: tauri::AppHandle) -> Result<String, AppError> {
    let existing: Vec<String> = app.webview_windows().into_keys().collect();
    let label = next_window_label(&existing);
    create_window(&app, &label)?;
    Ok(label)
}

pub(crate) fn create_window(app: &tauri::AppHandle, label: &str) -> Result<(), AppError> {
    let builder =
        tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App("index.html".into()))
            .title("Finder-Rust")
            .inner_size(1280.0, 800.0)
            .min_inner_size(720.0, 480.0)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .transparent(true);
    let window = builder
        .build()
        .map_err(|err| AppError::new(contracts::ErrorCode::Internal, err.to_string()))?;
    #[cfg(target_os = "macos")]
    let _ = window_vibrancy::apply_vibrancy(
        &window,
        window_vibrancy::NSVisualEffectMaterial::HudWindow,
        None,
        Some(14.0),
    );
    let _ = window.set_focus();
    Ok(())
}

fn next_window_label(existing: &[String]) -> String {
    let max = existing
        .iter()
        .filter_map(|label| label.strip_prefix("window-")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("window-{}", max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_url_rejects_non_web_schemes() {
        assert!(validate_web_url("https://github.com/LevantLaw/Finder-Rust").is_ok());
        assert!(validate_web_url("file:///etc/passwd").is_err());
        assert!(validate_web_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn next_window_label_uses_first_free_sequence() {
        assert_eq!(next_window_label(&[]), "window-1");
        assert_eq!(next_window_label(&["main".to_string()]), "window-1");
        assert_eq!(
            next_window_label(&["main".to_string(), "window-1".to_string()]),
            "window-2"
        );
        assert_eq!(next_window_label(&["window-3".to_string()]), "window-4");
    }

    #[test]
    fn open_command_arguments_are_built_without_shell_quoting() {
        let paths = vec!["/tmp/a b.txt".to_string(), "/tmp/c.txt".to_string()];
        assert_eq!(open_entries_args(&paths), paths);
        assert_eq!(
            open_with_app_args(&paths, "com.example.demo"),
            vec![
                "-b".to_string(),
                "com.example.demo".to_string(),
                "/tmp/a b.txt".to_string(),
                "/tmp/c.txt".to_string(),
            ]
        );
        assert_eq!(
            reveal_in_finder_args(&paths),
            vec![
                "-R".to_string(),
                "/tmp/a b.txt".to_string(),
                "/tmp/c.txt".to_string(),
            ]
        );
    }

    #[test]
    fn open_in_terminal_uses_parent_for_files() {
        let dir = std::env::temp_dir().join(format!("finder-rust-term-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("demo.txt");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            terminal_directory(&file.to_string_lossy()),
            dir.to_string_lossy()
        );
        assert_eq!(
            terminal_directory(&dir.to_string_lossy()),
            dir.to_string_lossy()
        );
        assert_eq!(
            open_in_terminal_args("/tmp/dir"),
            vec![
                "-a".to_string(),
                "Terminal".to_string(),
                "/tmp/dir".to_string()
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn validates_bundle_ids_and_paths() {
        assert!(validate_bundle_id("com.microsoft.VSCode").is_ok());
        assert!(validate_bundle_id("").is_err());
        assert!(validate_bundle_id("-b").is_err());
        assert!(validate_bundle_id("com.example;rm").is_err());
        assert!(validate_absolute_paths(&["/tmp/a".to_string()]).is_ok());
        assert!(validate_absolute_paths(&["relative".to_string()]).is_err());
        assert!(validate_absolute_paths(&[]).is_err());
    }

    #[test]
    fn file_hash_matches_known_sha256() {
        let path = std::env::temp_dir().join(format!("finder-rust-hash-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let hash = file_hash(path.to_string_lossy().into_owned()).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn create_file_picks_unique_name_and_writes_template() {
        let dir = std::env::temp_dir().join(format!("finder-rust-create-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("未命名文稿.docx");
        let second = dir.join("未命名文稿 2.docx");
        let _ = std::fs::remove_file(&first);
        let _ = std::fs::remove_file(&second);
        let parent = dir.to_string_lossy().into_owned();
        let created = create_file(parent.clone(), "未命名文稿.docx".to_string()).unwrap();
        let created2 = create_file(parent, "未命名文稿.docx".to_string()).unwrap();
        assert_eq!(Path::new(&created), first);
        assert_eq!(Path::new(&created2), second);
        let bytes = std::fs::read(&created).unwrap();
        assert!(bytes.starts_with(b"PK"));
        assert!(bytes.windows(17).any(|w| w == b"word/document.xml"));
        std::fs::remove_dir_all(&dir).ok();
    }

    use contracts::{PhotoClassification, SearchRequest, SearchStatus};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct CountingAnalyzer {
        calls: AtomicUsize,
        result: Result<PhotoAnalysis, AppError>,
    }

    impl PhotoAnalysisService for CountingAnalyzer {
        fn analyze(&self, _path: &str) -> Result<PhotoAnalysis, AppError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.result.clone()
        }
    }

    fn photo_analysis(path: &str) -> PhotoAnalysis {
        PhotoAnalysis {
            path: path.to_owned(),
            classifications: vec![PhotoClassification {
                identifier: "animal_cat".into(),
                display_name: "猫".into(),
                tag_type: "animal".into(),
                confidence: 0.9,
            }],
            tags: vec!["猫".into()],
            ocr_text: Some("holiday receipt".into()),
            faces: Vec::new(),
        }
    }

    fn temp_photo() -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!(
            "finder-rust-ai-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("photo.png");
        std::fs::write(&path, b"fake image").unwrap();
        let text = path.to_string_lossy().into_owned();
        (dir, text)
    }

    #[test]
    fn ai_analysis_defaults_to_disabled() {
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        let store = tags::SqliteTags::open_in_memory().unwrap();
        let search = search::SqliteSearch::open_in_memory().unwrap();
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Ok(photo_analysis("/tmp/not-used.png")),
        };
        let err =
            analyze_photo(&settings, &analyzer, &store, &search, "/tmp/not-used.png").unwrap_err();
        assert_eq!(err.code, contracts::ErrorCode::Unsupported);
        assert_eq!(analyzer.calls.load(Ordering::SeqCst), 0);
        assert_eq!(search.status().unwrap().indexed, 0);
    }

    #[test]
    fn disabled_ai_setting_skips_analysis_store_and_index() {
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        settings
            .set_setting("ai_analysis_enabled", "false")
            .unwrap();
        let store = tags::SqliteTags::open_in_memory().unwrap();
        let search = search::SqliteSearch::open_in_memory().unwrap();
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Ok(photo_analysis("/tmp/not-used.png")),
        };
        let err =
            analyze_photo(&settings, &analyzer, &store, &search, "/tmp/not-used.png").unwrap_err();
        assert_eq!(err.code, contracts::ErrorCode::Unsupported);
        assert_eq!(analyzer.calls.load(Ordering::SeqCst), 0);
        assert!(store.analysis_for("/tmp/not-used.png").unwrap().is_none());
        assert_eq!(search.status().unwrap().indexed, 0);
    }

    #[test]
    fn enabled_analysis_persists_and_updates_search_index() {
        let (dir, path) = temp_photo();
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        settings.set_setting("ai_analysis_enabled", "true").unwrap();
        let store = Arc::new(tags::SqliteTags::open_in_memory().unwrap());
        let store_trait: Arc<dyn PhotoAnalysisStore> = store.clone();
        let search = search::SqliteSearch::open_in_memory()
            .unwrap()
            .with_photo_analysis(store_trait);
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Ok(photo_analysis(&path)),
        };
        let analysis = analyze_photo(&settings, &analyzer, store.as_ref(), &search, &path).unwrap();
        assert_eq!(analyzer.calls.load(Ordering::SeqCst), 1);
        assert_eq!(analysis.path, path);
        assert_eq!(store.analysis_for(&path).unwrap(), Some(analysis));
        let stats = store.stats().unwrap();
        assert_eq!(stats.analyzed_count, 1);
        assert_eq!(stats.tagged_count, 1);
        assert_eq!(stats.ocr_count, 1);
        assert_eq!(stats.failed_count, 0);
        assert!(stats.last_analyzed_at_ms.is_some());

        let by_tag = search
            .search(&SearchRequest {
                query: "猫".into(),
                root: None,
                limit: None,
                options: None,
            })
            .unwrap();
        assert_eq!(by_tag.len(), 1);
        let by_ocr = search
            .search(&SearchRequest {
                query: "holiday".into(),
                root: None,
                limit: None,
                options: None,
            })
            .unwrap();
        assert_eq!(by_ocr.len(), 1);
        let status: SearchStatus = search.status().unwrap();
        assert_eq!(status.indexed, 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn failed_analysis_is_counted_without_persisting_result() {
        let settings = settings::SqliteSettings::open_in_memory().unwrap();
        settings.set_setting("ai_analysis_enabled", "true").unwrap();
        let store = tags::SqliteTags::open_in_memory().unwrap();
        let search = search::SqliteSearch::open_in_memory().unwrap();
        let analyzer = CountingAnalyzer {
            calls: AtomicUsize::new(0),
            result: Err(AppError::new(contracts::ErrorCode::Io, "vision failed")),
        };
        assert!(analyze_photo(&settings, &analyzer, &store, &search, "/tmp/bad.png").is_err());
        assert!(store.analysis_for("/tmp/bad.png").unwrap().is_none());
        let stats = store.stats().unwrap();
        assert_eq!(stats.analyzed_count, 0);
        assert_eq!(stats.failed_count, 1);
    }
}

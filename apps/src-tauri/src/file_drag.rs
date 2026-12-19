//! 从应用内拖出文件到访达/其他应用：调用原生 NSDraggingSession。

use contracts::{AppError, ErrorCode};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
extern "C" {
    fn me_begin_file_drag(
        view: *mut std::ffi::c_void,
        x: f64,
        y: f64,
        paths: *const u8,
        len: i32,
        operation_mask: i32,
    ) -> i32;
}

struct DragRecord {
    paths: Vec<String>,
    source_dir: Option<String>,
    started: Instant,
    ended: Option<Instant>,
}

static ACTIVE_DRAG: Mutex<Option<DragRecord>> = Mutex::new(None);
const DRAG_GRACE: Duration = Duration::from_secs(10);

/// 拖拽会话结束时由原生侧回调，记录结束时间；短时间内的落点事件仍能识别为内部拖拽。
#[no_mangle]
pub extern "C" fn me_drag_ended_callback(
    _context: *mut std::ffi::c_void,
    phase: i32,
    _x: f64,
    _y: f64,
    _operation: i32,
) {
    if phase != 2 {
        return;
    }
    if let Ok(mut guard) = ACTIVE_DRAG.lock() {
        if let Some(record) = guard.as_mut() {
            record.ended = Some(Instant::now());
        }
    }
}

/// 查询这次拖入是否来自应用内刚刚开始的拖拽，是则返回源目录（用于判断移动还是复制）。
pub fn internal_source(paths: &[String]) -> Option<String> {
    let now = Instant::now();
    let mut guard = ACTIVE_DRAG.lock().ok()?;
    let record = guard.as_ref()?;
    if let Some(ended) = record.ended {
        if now.duration_since(ended) > DRAG_GRACE {
            *guard = None;
            return None;
        }
    } else if now.duration_since(record.started) > Duration::from_secs(300) {
        *guard = None;
        return None;
    }
    let mut a: Vec<&String> = record.paths.iter().collect();
    let mut b: Vec<&String> = paths.iter().collect();
    a.sort();
    b.sort();
    if a == b {
        record.source_dir.clone()
    } else {
        None
    }
}

/// 以窗口视图为源启动系统拖拽；坐标是相对 webview 左上角的 CSS 像素。
pub fn begin(
    window: &tauri::WebviewWindow,
    paths: &[String],
    x: f64,
    y: f64,
    source_dir: Option<String>,
) -> Result<(), AppError> {
    if paths.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidPath, "没有可拖出的文件"));
    }
    for path in paths {
        if !path.starts_with('/') {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("需要绝对路径: {path}"),
            ));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut bytes = Vec::new();
        for path in paths {
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(0);
        }
        let view = window.ns_view().map_err(|err| {
            AppError::new(ErrorCode::Internal, format!("无法获取窗口视图: {err}"))
        })?;
        // NSDragOperationCopy(1) | Link(2) | Move(16)
        let operation_mask = 1 | 2 | 16;
        let started = unsafe {
            me_begin_file_drag(
                view,
                x,
                y,
                bytes.as_ptr(),
                bytes.len() as i32,
                operation_mask,
            )
        };
        if started == 0 {
            return Err(AppError::new(ErrorCode::Internal, "无法开始文件拖拽"));
        }
        if let Ok(mut guard) = ACTIVE_DRAG.lock() {
            *guard = Some(DragRecord {
                paths: paths.to_vec(),
                source_dir,
                started: Instant::now(),
                ended: None,
            });
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, x, y, source_dir);
        Err(AppError::new(
            ErrorCode::Unsupported,
            "当前平台不支持拖出文件",
        ))
    }
}

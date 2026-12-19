//! 默认文件管理器切换与沙盒目录授权。

use contracts::{AppError, ErrorCode};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DefaultFolderHandlerStatus {
    pub is_default: Option<bool>,
    pub requires_restart: Option<bool>,
    pub is_partial: bool,
}

#[cfg(target_os = "macos")]
mod native {
    use std::ffi::{c_char, c_int, CStr};

    extern "C" {
        pub fn me_free_string(value: *mut c_char);
        pub fn me_folder_handler_status(
            is_default: *mut c_int,
            requires_restart: *mut c_int,
            partial: *mut c_int,
        ) -> c_int;
        pub fn me_set_folder_handler(ours: c_int, out_message: *mut *mut c_char) -> c_int;
    }

    pub fn take_string(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let value = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { me_free_string(ptr) };
        Some(value)
    }
}

pub fn folder_handler_status() -> DefaultFolderHandlerStatus {
    #[cfg(target_os = "macos")]
    {
        let mut is_default: std::ffi::c_int = -1;
        let mut requires_restart: std::ffi::c_int = -1;
        let mut partial: std::ffi::c_int = 0;
        let ok = unsafe {
            native::me_folder_handler_status(&mut is_default, &mut requires_restart, &mut partial)
        };
        if ok == 0 {
            return DefaultFolderHandlerStatus {
                is_default: None,
                requires_restart: None,
                is_partial: false,
            };
        }
        let to_opt = |value: std::ffi::c_int| match value {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        };
        DefaultFolderHandlerStatus {
            is_default: to_opt(is_default),
            requires_restart: to_opt(requires_restart),
            is_partial: partial == 1,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        DefaultFolderHandlerStatus {
            is_default: None,
            requires_restart: None,
            is_partial: false,
        }
    }
}

pub fn set_folder_handler(restore: bool) -> Result<String, AppError> {
    #[cfg(target_os = "macos")]
    {
        let mut message: *mut std::ffi::c_char = std::ptr::null_mut();
        let ok =
            unsafe { native::me_set_folder_handler(if restore { 0 } else { 1 }, &mut message) };
        let text =
            native::take_string(message).unwrap_or_else(|| "默认文件管理器设置未完成".to_string());
        if ok == 1 {
            Ok(text)
        } else {
            Err(AppError::new(ErrorCode::Internal, text))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = restore;
        Err(AppError::new(
            ErrorCode::Unsupported,
            "当前平台不支持切换默认文件管理器",
        ))
    }
}

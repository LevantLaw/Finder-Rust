//! 卷容量读取：优先用 macOS 原生 `URLResourceValues`，口径与「存储空间」一致。
//!
//! `df` 的 `Available` 只统计当前可分配块，不含 APFS 可清除（purgeable）空间，
//! 因此系统「储存空间」显示的可用空间往往更大。这里改用原生 API 取三个值，
//! 由调用方决定用哪个口径；拿不到时回退到 `df`。

use serde::Deserialize;

/// 原生读到的一组容量值（单位字节）。缺字段表示系统没给该项。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct VolumeCapacity {
    /// 卷总容量（`volumeTotalCapacity`）。
    #[serde(default)]
    pub total: u64,
    /// 重要用途可用空间（`volumeAvailableCapacityForImportantUsage`），含 purgeable。
    #[serde(default)]
    pub important: u64,
    /// 机会性可用空间（`volumeAvailableCapacityForOpportunisticUsage`）。
    #[serde(default)]
    pub opportunistic: u64,
}

impl VolumeCapacity {
    /// 用于界面的「可用空间」：优先重要用途口径（贴近系统「储存空间」），没有再退到机会性。
    pub fn available(&self) -> u64 {
        if self.important > 0 {
            self.important
        } else {
            self.opportunistic
        }
    }
}

/// 解析原生返回的 JSON；`0`/负数一律收敛为 0。
pub fn parse_capacity_json(json: &str) -> Option<VolumeCapacity> {
    let raw: RawCapacity = serde_json::from_str(json).ok()?;
    Some(VolumeCapacity {
        total: raw.total.unwrap_or(0).max(0) as u64,
        important: raw.important.unwrap_or(0).max(0) as u64,
        opportunistic: raw.opportunistic.unwrap_or(0).max(0) as u64,
    })
}

#[derive(Debug, Deserialize)]
struct RawCapacity {
    total: Option<i64>,
    important: Option<i64>,
    opportunistic: Option<i64>,
}

/// 已挂载卷的一条记录，字段与 `df -kP` 解析结果一致（字节）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MountEntry {
    pub device: String,
    pub mount: String,
    pub total: u64,
    pub avail: u64,
}

/// 进程内枚举已挂载的卷（macOS 用 `getmntinfo`），避免每次刷新都 fork `/bin/df`。
#[cfg(target_os = "macos")]
pub fn list_mounts() -> Option<Vec<MountEntry>> {
    use std::ffi::CStr;
    use std::os::raw::c_char;

    extern "C" {
        fn me_disk_free_string(value: *mut c_char);
        fn me_disk_mounts(out_error: *mut *mut c_char) -> *mut c_char;
    }
    let mut error = std::ptr::null_mut();
    let ptr = unsafe { me_disk_mounts(&mut error) };
    if !error.is_null() {
        unsafe { me_disk_free_string(error) };
    }
    if ptr.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { me_disk_free_string(ptr) };
    serde_json::from_str(&text).ok()
}

#[cfg(not(target_os = "macos"))]
pub fn list_mounts() -> Option<Vec<MountEntry>> {
    None
}

#[cfg(target_os = "macos")]
pub fn read_capacity(path: &str) -> Option<VolumeCapacity> {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    extern "C" {
        fn me_disk_free_string(value: *mut c_char);
        fn me_disk_capacity(path: *const c_char, out_error: *mut *mut c_char) -> *mut c_char;
    }
    fn take(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let value = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { me_disk_free_string(ptr) };
        Some(value)
    }
    let c_path = CString::new(path).ok()?;
    let mut error = std::ptr::null_mut();
    let result = unsafe { me_disk_capacity(c_path.as_ptr(), &mut error) };
    drop(take(error));
    parse_capacity_json(&take(result)?)
}

#[cfg(not(target_os = "macos"))]
pub fn read_capacity(_path: &str) -> Option<VolumeCapacity> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_native_json_and_prefers_important_usage() {
        let capacity = parse_capacity_json(r#"{"total":1000,"important":400,"opportunistic":450}"#)
            .expect("valid json");
        assert_eq!(capacity.total, 1000);
        assert_eq!(capacity.available(), 400);
    }

    #[test]
    fn missing_important_falls_back_to_opportunistic() {
        let capacity =
            parse_capacity_json(r#"{"total":1000,"opportunistic":450}"#).expect("valid json");
        assert_eq!(capacity.available(), 450);
    }

    #[test]
    fn negative_and_garbage_values_are_clamped() {
        let capacity = parse_capacity_json(r#"{"total":-5,"important":-1}"#).expect("valid json");
        assert_eq!(capacity.total, 0);
        assert_eq!(capacity.available(), 0);
        assert!(parse_capacity_json("not json").is_none());
    }
}

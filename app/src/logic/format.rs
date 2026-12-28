//! 文件大小、种类文案与本地时间格式化（对应 TS 的 file-list/format.ts 与 info-panel/format.ts）。
//!
//! 仅使用标准库。本地时间通过系统 C 库的 `localtime_r` / `mktime` 获取，
//! 因为 TS 的 `Date` 使用本地时区，直接按 UTC 计算会让日期分组与时间戳测试依赖时区。
//! 非 Unix 平台退化为 UTC 日历计算。

use super::sort::EntryKind;

/// 图标描述符（对应 TS `IconDescriptor` 的各 variant）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconDescriptor {
    Glyph {
        name: String,
    },
    FileType {
        key: String,
    },
    Composite {
        base: Box<IconDescriptor>,
        badge: String,
    },
    Folder,
    AppIcon,
    Thumbnail,
}

const KIND_LABEL_KEYS: &[(&str, &str)] = &[
    ("image", "p2-kind-image"),
    ("video", "p2-kind-video"),
    ("audio", "p2-kind-audio"),
    ("pdf", "p2-kind-pdf"),
    ("doc", "p2-kind-doc"),
    ("sheet", "p2-kind-sheet"),
    ("slide", "p2-kind-slide"),
    ("text", "p2-kind-text"),
    ("markdown", "p2-kind-markdown"),
    ("code", "p2-kind-code"),
    ("archive", "p2-kind-archive"),
    ("disk-image", "p2-kind-diskImage"),
    ("font", "p2-kind-font"),
    ("executable", "p2-kind-executable"),
    ("apk", "p2-kind-apk"),
    ("exe", "p2-kind-exe"),
    ("msi", "p2-kind-msi"),
    ("dmg", "p2-kind-dmg"),
    ("pkg", "p2-kind-pkg"),
    ("ipa", "p2-kind-ipa"),
    ("deb", "p2-kind-deb"),
    ("rpm", "p2-kind-rpm"),
    ("package", "p2-kind-package"),
    ("script", "p2-kind-script"),
    ("generic", "p2-kind-generic"),
];

fn file_type_label_key(key: &str) -> &'static str {
    if key.starts_with("code-") {
        return "p2-kind-code";
    }
    KIND_LABEL_KEYS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| *label)
        .unwrap_or("p2-kind-generic")
}

/// 把条目的种类与图标描述符映射成「种类」文案的翻译键，由界面层翻译。
pub fn kind_label_key(kind: EntryKind, icon: &IconDescriptor) -> &'static str {
    if kind == EntryKind::Directory {
        return "p2-kind-folder";
    }
    if kind == EntryKind::Symlink {
        return "p2-kind-alias";
    }
    match icon {
        IconDescriptor::FileType { key } => file_type_label_key(key),
        IconDescriptor::Composite { base, .. } => match base.as_ref() {
            IconDescriptor::FileType { key } => file_type_label_key(key),
            _ => "p2-kind-generic",
        },
        IconDescriptor::AppIcon => "p2-kind-executable",
        IconDescriptor::Thumbnail => "p2-kind-media",
        _ => "p2-kind-generic",
    }
}

/// 把字节数格式化成便于阅读的大小（1024 进位，最多两位小数）。
///
/// TS 用 `Math.round(value * 100) / 100`；这里用 `floor(x + 0.5)` 保持同样的
/// 四舍五入（正数）行为。Rust 的 f64 Display 输出最短十进制表示，与 JS 数字转字符串
/// 对整数和小数（如 `1.5`、`10`、`1.25`）结果一致。
pub fn format_size(bytes: f64) -> String {
    if bytes <= 0.0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let rounded = js_round(value * 100.0) / 100.0;
    format!("{} {}", rounded, UNITS[unit])
}

/// JS `Math.round`：正数时等同于 `floor(x + 0.5)`（Rust `round` 对负数远离零取整）。
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// 按大小分组。
pub fn size_group(bytes: f64) -> &'static str {
    if bytes == 0.0 {
        return "空文件";
    }
    if bytes < 1024.0 {
        return "小于 1 KB";
    }
    if bytes < 1024.0 * 1024.0 {
        return "小于 1 MB";
    }
    if bytes < 100.0 * 1024.0 * 1024.0 {
        return "1-100 MB";
    }
    if bytes < 1024.0 * 1024.0 * 1024.0 {
        return "100 MB-1 GB";
    }
    "大于 1 GB"
}

fn pad2(value: u32) -> String {
    if value < 10 {
        format!("0{}", value)
    } else {
        value.to_string()
    }
}

/// 毫秒时间戳 → 本地时间 `YYYY-MM-DD HH:mm`；`None`、非有限数或越界值返回破折号。
///
/// TS 的 `Date` 有效范围是 ±8.64e15 毫秒，超出时 `getTime()` 为 NaN。
pub fn format_timestamp(ms: Option<f64>) -> String {
    let Some(value) = ms else {
        return "—".to_string();
    };
    if !value.is_finite() || value.abs() > 8.64e15 {
        return "—".to_string();
    }
    let ms_i = value.trunc() as i64;
    let Some((year, month, day, hour, minute)) = local_date_parts(ms_i) else {
        return "—".to_string();
    };
    format!(
        "{}-{}-{} {}:{}",
        year,
        pad2(month),
        pad2(day),
        pad2(hour),
        pad2(minute)
    )
}

// ---- 本地时间（供本模块与 sort.rs 的日期分组共用） ----

/// 把毫秒时间戳转成本地日期时间 `(年, 月 1-12, 日, 时, 分)`。
pub(crate) fn local_date_parts(ms: i64) -> Option<(i32, u32, u32, u32, u32)> {
    platform_time::date_parts(ms)
}

/// 本地时间的某天零点（毫秒）。`month` 为 1 起始，允许越界由系统规范化（如 0 或 13）。
pub(crate) fn local_midnight_ms(year: i32, month: i32, day: i32) -> Option<i64> {
    platform_time::datetime_ms(year, month, day, 0, 0)
}

/// 本地时间的指定时刻（毫秒）。`month` 为 1 起始，允许越界。
#[cfg(test)]
pub(crate) fn local_datetime_ms(
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
) -> Option<i64> {
    platform_time::datetime_ms(year, month, day, hour, minute)
}

#[cfg(unix)]
mod platform_time {
    use std::ffi::{c_char, c_int, c_long};

    // `struct tm` 在 macOS 与 Linux(glibc) 上的公共前缀都是 9 个 int，
    // 后面跟 `tm_gmtoff` 与 `tm_zone`。我们只读取前 6 个字段。
    #[repr(C)]
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *const c_char,
    }

    extern "C" {
        fn localtime_r(timep: *const c_long, result: *mut Tm) -> *mut Tm;
        fn mktime(tm: *mut Tm) -> c_long;
    }

    pub fn date_parts(ms: i64) -> Option<(i32, u32, u32, u32, u32)> {
        // 向下取整到秒，保证负时间戳（1970 之前）也正确。
        let secs = ms.div_euclid(1000) as c_long;
        let mut tm: Tm = unsafe { std::mem::zeroed() };
        let result = unsafe { localtime_r(&secs, &mut tm) };
        if result.is_null() {
            return None;
        }
        Some((
            tm.tm_year + 1900,
            (tm.tm_mon + 1) as u32,
            tm.tm_mday as u32,
            tm.tm_hour as u32,
            tm.tm_min as u32,
        ))
    }

    pub fn datetime_ms(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Option<i64> {
        let mut tm: Tm = unsafe { std::mem::zeroed() };
        tm.tm_year = year - 1900;
        tm.tm_mon = month - 1;
        tm.tm_mday = day;
        tm.tm_hour = hour;
        tm.tm_min = minute;
        tm.tm_sec = 0;
        tm.tm_isdst = -1;
        let t = unsafe { mktime(&mut tm) };
        if t == -1 {
            None
        } else {
            Some(t as i64 * 1000)
        }
    }
}

#[cfg(not(unix))]
mod platform_time {
    pub fn date_parts(ms: i64) -> Option<(i32, u32, u32, u32, u32)> {
        let secs = ms.div_euclid(1000);
        let days = secs.div_euclid(86400);
        let rem = secs.rem_euclid(86400);
        let (year, month, day) = civil_from_days(days);
        Some((
            year,
            month,
            day,
            (rem / 3600) as u32,
            ((rem % 3600) / 60) as u32,
        ))
    }

    pub fn datetime_ms(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Option<i64> {
        let m0 = month - 1;
        let norm_year = year + m0.div_euclid(12);
        let norm_month = m0.rem_euclid(12) + 1;
        let days = days_from_civil(norm_year as i64, norm_month as u32, day as u32);
        Some(days * 86_400_000 + hour as i64 * 3_600_000 + minute as i64 * 60_000)
    }

    fn civil_from_days(z: i64) -> (i32, u32, u32) {
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        (y as i32, m as u32, d as u32)
    }

    fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = if m > 2 { m as i64 - 3 } else { m as i64 + 9 };
        let doy = (153 * mp + 2) / 5 + d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_size_uses_1024_units() {
        assert_eq!(format_size(0.0), "0 B");
        assert_eq!(format_size(1023.0), "1023 B");
        assert_eq!(format_size(1536.0), "1.5 KB");
        assert_eq!(format_size(10.0 * 1024.0 * 1024.0), "10 MB");
    }

    #[test]
    fn format_size_boundaries_and_units() {
        assert_eq!(format_size(0.0), "0 B");
        assert_eq!(format_size(-5.0), "0 B");
        assert_eq!(format_size(1023.0), "1023 B");
        assert_eq!(format_size(1024.0), "1 KB");
        assert_eq!(format_size(1536.0), "1.5 KB");
        assert_eq!(format_size((15.5 * 1024.0_f64).round()), "15.5 KB");
        assert_eq!(format_size(10.0 * 1024.0 * 1024.0), "10 MB");
        assert_eq!(format_size((1.25 * 1024.0 * 1024.0_f64).round()), "1.25 MB");
        assert_eq!(format_size(1024.0_f64.powi(3)), "1 GB");
        assert_eq!(format_size(1024.0_f64.powi(5)), "1 PB");
    }

    #[test]
    fn size_group_thresholds() {
        assert_eq!(size_group(0.0), "空文件");
        assert_eq!(size_group(1023.0), "小于 1 KB");
        assert_eq!(size_group(1024.0), "小于 1 MB");
        assert_eq!(size_group(1024.0 * 1024.0 - 1.0), "小于 1 MB");
        assert_eq!(size_group(1024.0 * 1024.0), "1-100 MB");
        assert_eq!(size_group(100.0 * 1024.0 * 1024.0 - 1.0), "1-100 MB");
        assert_eq!(size_group(100.0 * 1024.0 * 1024.0), "100 MB-1 GB");
        assert_eq!(size_group(1024.0_f64.powi(3)), "大于 1 GB");
    }

    #[test]
    fn kind_label_key_maps_icon_and_kind() {
        let file = |key: &str| IconDescriptor::FileType {
            key: key.to_string(),
        };
        assert_eq!(
            kind_label_key(EntryKind::File, &file("image")),
            "p2-kind-image"
        );
        assert_eq!(
            kind_label_key(EntryKind::File, &file("code-rs")),
            "p2-kind-code"
        );
        assert_eq!(
            kind_label_key(EntryKind::File, &file("disk-image")),
            "p2-kind-diskImage"
        );
        assert_eq!(kind_label_key(EntryKind::File, &file("apk")), "p2-kind-apk");
        assert_eq!(kind_label_key(EntryKind::File, &file("exe")), "p2-kind-exe");
        assert_eq!(kind_label_key(EntryKind::File, &file("msi")), "p2-kind-msi");
        assert_eq!(kind_label_key(EntryKind::File, &file("dmg")), "p2-kind-dmg");
        assert_eq!(kind_label_key(EntryKind::File, &file("pkg")), "p2-kind-pkg");
        assert_eq!(kind_label_key(EntryKind::File, &file("ipa")), "p2-kind-ipa");
        assert_eq!(kind_label_key(EntryKind::File, &file("deb")), "p2-kind-deb");
        assert_eq!(kind_label_key(EntryKind::File, &file("rpm")), "p2-kind-rpm");
        assert_eq!(
            kind_label_key(EntryKind::File, &file("package")),
            "p2-kind-package"
        );
        assert_eq!(
            kind_label_key(EntryKind::File, &file("script")),
            "p2-kind-script"
        );
        assert_eq!(
            kind_label_key(EntryKind::Directory, &IconDescriptor::Folder),
            "p2-kind-folder"
        );
        assert_eq!(
            kind_label_key(EntryKind::Symlink, &file("generic")),
            "p2-kind-alias"
        );
        assert_eq!(
            kind_label_key(EntryKind::File, &file("unknown-key")),
            "p2-kind-generic"
        );
        assert_eq!(
            kind_label_key(EntryKind::File, &IconDescriptor::Thumbnail),
            "p2-kind-media"
        );
    }

    #[test]
    fn format_timestamp_local_and_invalid() {
        let local = local_datetime_ms(2026, 12, 18, 9, 5).unwrap();
        assert_eq!(format_timestamp(Some(local as f64)), "2026-12-18 09:05");
        assert_eq!(format_timestamp(None), "—");
        assert_eq!(format_timestamp(Some(f64::NAN)), "—");
    }
}

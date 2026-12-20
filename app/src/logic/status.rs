//! 状态栏的纯逻辑：项数汇总、磁盘容量格式化与位置匹配（对应 TS 的 panes/status.ts）。

/// 磁盘容量按 1000 进位，最多两位小数。
pub fn format_drive_size(bytes: f64) -> String {
    if bytes <= 0.0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let rounded = (value * 100.0).round() / 100.0;
    format!("{} {}", rounded, UNITS[unit])
}

pub trait Root {
    fn root(&self) -> &str;
}

/// 找出包含 path 的最长根路径（磁盘卷或网络挂载点）；根「/」匹配所有绝对路径。
pub fn match_root<'a, T: Root>(path: &str, candidates: &'a [T]) -> Option<&'a T> {
    let normalized = path.trim_end_matches('/');
    let normalized = if normalized.is_empty() {
        "/"
    } else {
        normalized
    };
    let mut best: Option<&T> = None;
    for candidate in candidates {
        let root = candidate.root().trim_end_matches('/');
        let root = if root.is_empty() { "/" } else { root };
        let within = if root == "/" {
            normalized.starts_with('/')
        } else {
            normalized == root || normalized.starts_with(&format!("{}/", root))
        };
        if within
            && best
                .map(|current| candidate.root().len() > current.root().len())
                .unwrap_or(true)
        {
            best = Some(candidate);
        }
    }
    best
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectionEntry {
    pub kind: String,
    pub size: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SelectionSummary {
    Total { count: usize },
    Selected { count: usize, bytes: Option<f64> },
}

/// 选中项汇总：无选中显示总数；选中含文件夹只给项数；否则附带文件总大小。
pub fn summarize_selection(total: usize, selected: &[SelectionEntry]) -> SelectionSummary {
    if selected.is_empty() {
        return SelectionSummary::Total { count: total };
    }
    let count = selected.len();
    if selected.iter().any(|entry| entry.kind == "directory") {
        return SelectionSummary::Selected { count, bytes: None };
    }
    let bytes = selected.iter().map(|entry| entry.size.max(0.0)).sum();
    SelectionSummary::Selected {
        count,
        bytes: Some(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestRoot {
        root: String,
    }

    impl Root for TestRoot {
        fn root(&self) -> &str {
            &self.root
        }
    }

    fn root(value: &str) -> TestRoot {
        TestRoot {
            root: value.to_string(),
        }
    }

    fn entry(kind: &str, size: f64) -> SelectionEntry {
        SelectionEntry {
            kind: kind.to_string(),
            size,
        }
    }

    #[test]
    fn format_drive_size_uses_1000_units() {
        assert_eq!(format_drive_size(0.0), "0 B");
        assert_eq!(format_drive_size(999.0), "999 B");
        assert_eq!(format_drive_size(1000.0), "1 KB");
        assert_eq!(format_drive_size(1_500_000.0), "1.5 MB");
        assert_eq!(format_drive_size(2_345_678_901.0), "2.35 GB");
    }

    #[test]
    fn match_root_picks_longest_prefix() {
        let roots = [root("/"), root("/Volumes/Data"), root("/Volumes")];
        assert_eq!(
            match_root("/Volumes/Data/docs", &roots).map(|r| r.root.as_str()),
            Some("/Volumes/Data")
        );
        assert_eq!(
            match_root("/Volumes/Data", &roots).map(|r| r.root.as_str()),
            Some("/Volumes/Data")
        );
        assert_eq!(
            match_root("/Volumes/Other", &roots).map(|r| r.root.as_str()),
            Some("/Volumes")
        );
        assert_eq!(
            match_root("/Users/me", &roots).map(|r| r.root.as_str()),
            Some("/")
        );
        assert!(match_root("/x", &[] as &[TestRoot]).is_none());
    }

    #[test]
    fn summarize_selection_total_selected_bytes() {
        assert_eq!(
            summarize_selection(12, &[]),
            SelectionSummary::Total { count: 12 }
        );
        assert_eq!(
            summarize_selection(12, &[entry("file", 100.0), entry("file", 250.0)]),
            SelectionSummary::Selected {
                count: 2,
                bytes: Some(350.0)
            }
        );
        assert_eq!(
            summarize_selection(12, &[entry("file", 100.0), entry("directory", 0.0)]),
            SelectionSummary::Selected {
                count: 2,
                bytes: None
            }
        );
    }
}

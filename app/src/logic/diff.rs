//! 文本与统一 Diff 的解析及增删改标记，只依赖标准库。
//!
//! 对齐 `src/preview/lib.rs` 的 `parse_unified_diff` / `diff_lines` 与
//! `PreviewPanel.tsx` 的行显示语义（旧行号、新行号、增删标记）。

/// Diff 行类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Add,
    Remove,
}

impl DiffLineKind {
    /// 统一 Diff 行首标记。
    pub fn marker(self) -> char {
        match self {
            DiffLineKind::Context => ' ',
            DiffLineKind::Add => '+',
            DiffLineKind::Remove => '-',
        }
    }

    /// 界面样式后缀，对应 `diff-{kind}`。
    pub fn css_suffix(self) -> &'static str {
        match self {
            DiffLineKind::Context => "context",
            DiffLineKind::Add => "add",
            DiffLineKind::Remove => "remove",
        }
    }
}

/// 单行 Diff。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

/// 增删统计。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
    pub context: usize,
}

impl DiffStats {
    pub fn changed(&self) -> usize {
        self.added + self.removed
    }
}

/// 解析统一 Diff（`@@ -a,b +c,d @@` 分块），忽略文件头与 hunk 外的行。
pub fn parse_unified_diff(text: &str) -> Vec<DiffLine> {
    let mut lines = Vec::new();
    let mut old_no = 0u32;
    let mut new_no = 0u32;
    let mut in_hunk = false;
    for raw in text.lines() {
        if let Some(header) = raw.strip_prefix("@@ ") {
            if let Some((old_start, new_start)) = parse_hunk_header(header) {
                old_no = old_start;
                new_no = new_start;
                in_hunk = true;
            }
            continue;
        }
        if !in_hunk {
            continue;
        }
        if raw.starts_with('\\') {
            // `\ No newline at end of file` 等元信息不占行号。
            continue;
        }
        if let Some(rest) = raw.strip_prefix('+') {
            lines.push(DiffLine {
                kind: DiffLineKind::Add,
                old_no: None,
                new_no: Some(new_no),
                text: rest.to_owned(),
            });
            new_no += 1;
        } else if let Some(rest) = raw.strip_prefix('-') {
            lines.push(DiffLine {
                kind: DiffLineKind::Remove,
                old_no: Some(old_no),
                new_no: None,
                text: rest.to_owned(),
            });
            old_no += 1;
        } else if let Some(rest) = raw.strip_prefix(' ') {
            lines.push(DiffLine {
                kind: DiffLineKind::Context,
                old_no: Some(old_no),
                new_no: Some(new_no),
                text: rest.to_owned(),
            });
            old_no += 1;
            new_no += 1;
        }
    }
    lines
}

fn parse_hunk_header(header: &str) -> Option<(u32, u32)> {
    let mut parts = header.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let old_start = old.split(',').next()?.parse().ok()?;
    let new_start = new.split(',').next()?.parse().ok()?;
    Some((old_start, new_start))
}

/// 生成逐行 Diff（最长公共子序列），供统一或并排 Diff 视图使用。
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let (n, m) = (old_lines.len(), new_lines.len());
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old_lines[i] == new_lines[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut result = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            result.push(DiffLine {
                kind: DiffLineKind::Context,
                old_no: Some(i as u32 + 1),
                new_no: Some(j as u32 + 1),
                text: old_lines[i].to_owned(),
            });
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            result.push(DiffLine {
                kind: DiffLineKind::Remove,
                old_no: Some(i as u32 + 1),
                new_no: None,
                text: old_lines[i].to_owned(),
            });
            i += 1;
        } else {
            result.push(DiffLine {
                kind: DiffLineKind::Add,
                old_no: None,
                new_no: Some(j as u32 + 1),
                text: new_lines[j].to_owned(),
            });
            j += 1;
        }
    }
    while i < n {
        result.push(DiffLine {
            kind: DiffLineKind::Remove,
            old_no: Some(i as u32 + 1),
            new_no: None,
            text: old_lines[i].to_owned(),
        });
        i += 1;
    }
    while j < m {
        result.push(DiffLine {
            kind: DiffLineKind::Add,
            old_no: None,
            new_no: Some(j as u32 + 1),
            text: new_lines[j].to_owned(),
        });
        j += 1;
    }
    result
}

/// 统计增删行数。
pub fn diff_stats(lines: &[DiffLine]) -> DiffStats {
    let mut stats = DiffStats::default();
    for line in lines {
        match line.kind {
            DiffLineKind::Add => stats.added += 1,
            DiffLineKind::Remove => stats.removed += 1,
            DiffLineKind::Context => stats.context += 1,
        }
    }
    stats
}

/// 把 Diff 行还原为统一 Diff 文本（带标记与行号可选的纯文本视图）。
pub fn render_unified_diff(lines: &[DiffLine]) -> String {
    let mut out = String::new();
    for line in lines {
        out.push(line.kind.marker());
        out.push_str(&line.text);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unified_diff_with_multiple_hunks() {
        let patch = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n@@ -10,1 +10,2 @@\n ctx\n+extra\n";
        let lines = parse_unified_diff(patch);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].kind, DiffLineKind::Context);
        assert_eq!(lines[0].old_no, Some(1));
        assert_eq!(lines[0].new_no, Some(1));
        assert_eq!(lines[1].kind, DiffLineKind::Remove);
        assert_eq!(lines[1].old_no, Some(2));
        assert_eq!(lines[1].new_no, None);
        assert_eq!(lines[2].kind, DiffLineKind::Add);
        assert_eq!(lines[2].old_no, None);
        assert_eq!(lines[2].new_no, Some(2));
        assert_eq!(lines[3].old_no, Some(10));
        assert_eq!(lines[3].new_no, Some(10));
        assert_eq!(lines[4].new_no, Some(11));
        assert_eq!(lines[4].text, "extra");
    }

    #[test]
    fn ignores_headers_meta_lines_and_garbage() {
        assert!(parse_unified_diff("").is_empty());
        assert!(parse_unified_diff("--- a\n+++ b\n+not in hunk\n").is_empty());
        let lines = parse_unified_diff("@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+a\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].kind, DiffLineKind::Remove);
        assert_eq!(lines[1].kind, DiffLineKind::Add);
    }

    #[test]
    fn diff_lines_handles_identical_insert_delete_and_change() {
        assert!(diff_lines("", "").is_empty());
        let same = diff_lines("a\nb\n", "a\nb\n");
        assert!(same.iter().all(|l| l.kind == DiffLineKind::Context));
        assert_eq!(same.len(), 2);

        let changed = diff_lines("a\nb\nc\n", "a\nx\nc\n");
        let kinds: Vec<_> = changed.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [
                DiffLineKind::Context,
                DiffLineKind::Remove,
                DiffLineKind::Add,
                DiffLineKind::Context
            ]
        );
        assert_eq!(changed[1].old_no, Some(2));
        assert_eq!(changed[2].new_no, Some(2));

        let inserted = diff_lines("a\nc\n", "a\nb\nc\n");
        assert_eq!(inserted.len(), 3);
        assert_eq!(inserted[1].kind, DiffLineKind::Add);
        assert_eq!(inserted[1].text, "b");

        let deleted = diff_lines("a\nb\nc\n", "a\nc\n");
        assert_eq!(deleted.len(), 3);
        assert_eq!(deleted[1].kind, DiffLineKind::Remove);
    }

    #[test]
    fn stats_markers_and_roundtrip() {
        let lines = diff_lines("一\n二\n", "一\n三\n四\n");
        let stats = diff_stats(&lines);
        assert_eq!(stats.removed, 1);
        assert_eq!(stats.added, 2);
        assert_eq!(stats.context, 1);
        assert_eq!(stats.changed(), 3);
        assert_eq!(DiffLineKind::Add.marker(), '+');
        assert_eq!(DiffLineKind::Remove.css_suffix(), "remove");
        let rendered = render_unified_diff(&lines);
        assert!(rendered.contains("-二\n"));
        assert!(rendered.contains("+三\n"));
    }

    #[test]
    fn unicode_and_long_lines_are_preserved() {
        let long = "字".repeat(20_000);
        let lines = diff_lines(&format!("{long}\n"), "短行\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, long);
        assert_eq!(lines[1].text, "短行");
    }
}

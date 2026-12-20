//! 虚拟列表可见窗口计算（对应 TS 的 file-list/virtual.ts）。
//!
//! 数值沿用 TS 的浮点语义（行高、滚动偏移都是 f64），行数/列数/overscan 为非负整数。

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowRange {
    pub start: usize,
    pub end: usize,
    pub top_pad: f64,
    pub bottom_pad: f64,
}

impl WindowRange {
    pub const EMPTY: WindowRange = WindowRange {
        start: 0,
        end: 0,
        top_pad: 0.0,
        bottom_pad: 0.0,
    };
}

/// 根据滚动位置算出需要渲染的行区间，以及上下留白高度（单位 px）。
pub fn compute_window(
    scroll_top: f64,
    viewport_height: f64,
    row_height: f64,
    count: usize,
    overscan: usize,
) -> WindowRange {
    if row_height <= 0.0 || count == 0 || viewport_height <= 0.0 {
        return WindowRange::EMPTY;
    }
    let top = scroll_top.max(0.0);
    let first_row = (top / row_height).floor();
    let first = if first_row <= overscan as f64 {
        0
    } else {
        (first_row - overscan as f64) as usize
    };
    let visible = (viewport_height / row_height).ceil() as usize + 1;
    let end = count.min(first + visible + overscan * 2);
    WindowRange {
        start: first,
        end,
        top_pad: first as f64 * row_height,
        bottom_pad: (count - end) as f64 * row_height,
    }
}

/// 网格视图：给定列数与行高，返回要渲染的条目区间与上下留白。
pub fn compute_grid_window(
    scroll_top: f64,
    viewport_height: f64,
    row_height: f64,
    columns: usize,
    count: usize,
    overscan: usize,
) -> WindowRange {
    if columns == 0 {
        return WindowRange::EMPTY;
    }
    let rows = count.div_ceil(columns);
    let range = compute_window(scroll_top, viewport_height, row_height, rows, overscan);
    WindowRange {
        start: range.start * columns,
        end: count.min(range.end * columns),
        top_pad: range.top_pad,
        bottom_pad: range.bottom_pad,
    }
}

/// 变高行窗口（分组网格用）：按每行实际高度计算可见区间与上下留白。
/// 行数可能是条目数/列数，二分查找避免每次滚动都线性扫描。
pub fn compute_variable_window(
    scroll_top: f64,
    viewport_height: f64,
    heights: &[f64],
    overscan: usize,
) -> WindowRange {
    let count = heights.len();
    if count == 0 || viewport_height <= 0.0 {
        return WindowRange::EMPTY;
    }
    let mut offsets = vec![0.0f64; count + 1];
    for index in 0..count {
        let height = heights[index];
        offsets[index + 1] = offsets[index] + if height > 0.0 { height } else { 0.0 };
    }
    let total = offsets[count];
    if total <= 0.0 {
        return WindowRange {
            start: 0,
            end: count.min(overscan * 2 + 1),
            top_pad: 0.0,
            bottom_pad: 0.0,
        };
    }
    let top = scroll_top.max(0.0).min(total);
    let bottom = total.min(top + viewport_height);

    // 第一个结束位置大于 top 的行（即第一条可见行）。
    let mut lo = 0usize;
    let mut hi = count;
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if offsets[mid + 1] <= top {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let first_visible = lo;

    // 第一条起始位置 >= bottom 的行；其前一行是最后一条可见行。
    hi = count;
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if offsets[mid] < bottom {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let last_visible = first_visible.max(lo.saturating_sub(1).min(count - 1));
    let start = first_visible.saturating_sub(overscan);
    let end = count.min(last_visible + 1 + overscan);
    WindowRange {
        start,
        end,
        top_pad: offsets[start],
        bottom_pad: total - offsets[end],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_window_visible_rows_with_overscan() {
        let w = compute_window(0.0, 100.0, 20.0, 1000, 2);
        assert_eq!(w.start, 0);
        assert_eq!(w.end, 5 + 1 + 4);
        assert_eq!(w.top_pad, 0.0);
        assert_eq!(w.bottom_pad, (1000 - w.end) as f64 * 20.0);
    }

    #[test]
    fn compute_window_middle_scroll_padding() {
        let w = compute_window(200.0, 100.0, 20.0, 1000, 2);
        assert_eq!(w.start, 8);
        assert_eq!(w.top_pad, 160.0);
        assert_eq!(w.bottom_pad, (1000 - w.end) as f64 * 20.0);
    }

    #[test]
    fn compute_window_empty_and_end_clamped() {
        assert_eq!(compute_window(0.0, 100.0, 20.0, 0, 5), WindowRange::EMPTY);
        let w = compute_window(999999.0, 100.0, 20.0, 10, 2);
        assert_eq!(w.end, 10);
        assert_eq!(w.bottom_pad, 0.0);
        // 非法行高与视口高度返回空窗口。
        assert_eq!(compute_window(0.0, 100.0, 0.0, 10, 5), WindowRange::EMPTY);
        assert_eq!(compute_window(0.0, 0.0, 20.0, 10, 5), WindowRange::EMPTY);
    }

    #[test]
    fn compute_grid_window_maps_columns_to_entries() {
        let w = compute_grid_window(0.0, 200.0, 100.0, 4, 40, 1);
        assert_eq!(w.start, 0);
        assert_eq!(w.end, 4 * 5); // 可见 3 行 + 上下 overscan 各 1 行
        assert_eq!(w.bottom_pad, (10 - 5) as f64 * 100.0);
        assert_eq!(
            compute_grid_window(0.0, 200.0, 100.0, 0, 40, 1),
            WindowRange::EMPTY
        );
    }

    #[test]
    fn compute_variable_window_mixed_heights() {
        let heights = [30.0, 100.0, 100.0, 30.0, 100.0, 100.0, 100.0];
        let at_top = compute_variable_window(0.0, 120.0, &heights, 0);
        assert_eq!(at_top.start, 0);
        assert_eq!(at_top.end, 2);
        assert_eq!(at_top.top_pad, 0.0);
        assert_eq!(at_top.bottom_pad, 560.0 - 130.0);

        let middle = compute_variable_window(230.0, 120.0, &heights, 0);
        assert_eq!(middle.start, 3);
        assert_eq!(middle.end, 5);
        assert_eq!(middle.top_pad, 230.0);
        assert_eq!(middle.bottom_pad, 560.0 - 360.0);

        let bottom = compute_variable_window(99999.0, 120.0, &heights, 1);
        assert_eq!(bottom.end, heights.len());
        assert_eq!(bottom.bottom_pad, 0.0);
    }

    #[test]
    fn compute_variable_window_zero_heights_and_empty() {
        assert_eq!(
            compute_variable_window(0.0, 100.0, &[], 2),
            WindowRange::EMPTY
        );
        let all_zero = compute_variable_window(0.0, 100.0, &[0.0, 0.0, 0.0], 2);
        assert_eq!(all_zero.start, 0);
        assert_eq!(all_zero.end, 3);
        assert_eq!(all_zero.top_pad, 0.0);
        assert_eq!(all_zero.bottom_pad, 0.0);
    }

    #[test]
    fn virtual_window_100k_rows_bounds() {
        // 对应 TS 的 perf 测试：去掉耗时断言，只保留窗口大小与覆盖范围。
        let range = compute_window(50000.0 * 26.0, 800.0, 26.0, 100_000, 5);
        assert!(
            range.end - range.start < 60,
            "窗口过大: {}",
            range.end - range.start
        );
        assert!(range.start <= 50000 && range.end >= 50000);
    }
}

//! 列表选择移动的纯计算：方向键、翻页、首尾（对应 TS 的 panes/selection.ts）。

pub fn clamp_selection_index(index: i32, count: i32) -> i32 {
    if count <= 0 {
        return -1;
    }
    (count - 1).min(0.max(index))
}

/// 当前没有选中项时从首项开始。
pub fn move_selection_index(current_index: i32, count: i32, delta: i32) -> i32 {
    if count <= 0 {
        return -1;
    }
    if current_index < 0 {
        return 0;
    }
    clamp_selection_index(current_index + delta, count)
}

/// 一页的条目数：可视高度能容纳的行数减一，网格再乘以列数。
pub fn page_step(viewport_height: f64, row_height: f64, columns: f64) -> i32 {
    let rows = if row_height <= 0.0 {
        1
    } else {
        (viewport_height.max(0.0) / row_height).floor().max(1.0) as i32 - 1
    };
    let rows = rows.max(1);
    rows * (columns.floor().max(1.0) as i32)
}

/// Shift 扩展选择时返回 anchor 与目标之间的闭区间。
pub fn selection_range(anchor_index: i32, target_index: i32) -> (i32, i32) {
    if anchor_index <= target_index {
        (anchor_index, target_index)
    } else {
        (target_index, anchor_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_selection_index_clamps_and_starts_first() {
        assert_eq!(move_selection_index(-1, 10, 1), 0);
        assert_eq!(move_selection_index(-1, 10, -1), 0);
        assert_eq!(move_selection_index(0, 10, -1), 0);
        assert_eq!(move_selection_index(9, 10, 1), 9);
        assert_eq!(move_selection_index(4, 10, 1), 5);
        assert_eq!(move_selection_index(4, 10, -3), 1);
        assert_eq!(move_selection_index(0, 0, 1), -1);
        assert_eq!(clamp_selection_index(12, 10), 9);
    }

    #[test]
    fn page_step_uses_rows_minus_one_and_columns() {
        assert_eq!(page_step(600.0, 30.0, 1.0), 19);
        assert_eq!(page_step(600.0, 30.0, 4.0), 76);
        assert_eq!(page_step(20.0, 30.0, 1.0), 1);
        assert_eq!(page_step(0.0, 30.0, 1.0), 1);
        assert_eq!(page_step(600.0, 0.0, 0.0), 1);
    }

    #[test]
    fn selection_range_returns_closed_ordered_interval() {
        assert_eq!(selection_range(2, 5), (2, 5));
        assert_eq!(selection_range(5, 2), (2, 5));
        assert_eq!(selection_range(3, 3), (3, 3));
    }
}

//! 窗格布局定义、槽位保留与窗格池映射（对应 TS 的 panes/layout.ts）。

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneLayout {
    Single,
    TwoColumns,
    TwoRows,
    ThreeColumns,
    ThreeRows,
    MainLeftTwoRowsRight,
    MainRightTwoRowsLeft,
    FourGrid,
    FourColumns,
    FourRows,
    MainLeftThreeRowsRight,
    MainRightThreeRowsLeft,
}

impl PaneLayout {
    pub const ALL: [PaneLayout; 12] = [
        PaneLayout::Single,
        PaneLayout::TwoColumns,
        PaneLayout::TwoRows,
        PaneLayout::ThreeColumns,
        PaneLayout::ThreeRows,
        PaneLayout::MainLeftTwoRowsRight,
        PaneLayout::MainRightTwoRowsLeft,
        PaneLayout::FourGrid,
        PaneLayout::FourColumns,
        PaneLayout::FourRows,
        PaneLayout::MainLeftThreeRowsRight,
        PaneLayout::MainRightThreeRowsLeft,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PaneLayout::Single => "Single",
            PaneLayout::TwoColumns => "TwoColumns",
            PaneLayout::TwoRows => "TwoRows",
            PaneLayout::ThreeColumns => "ThreeColumns",
            PaneLayout::ThreeRows => "ThreeRows",
            PaneLayout::MainLeftTwoRowsRight => "MainLeftTwoRowsRight",
            PaneLayout::MainRightTwoRowsLeft => "MainRightTwoRowsLeft",
            PaneLayout::FourGrid => "FourGrid",
            PaneLayout::FourColumns => "FourColumns",
            PaneLayout::FourRows => "FourRows",
            PaneLayout::MainLeftThreeRowsRight => "MainLeftThreeRowsRight",
            PaneLayout::MainRightThreeRowsLeft => "MainRightThreeRowsLeft",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<PaneLayout> {
        PaneLayout::ALL
            .into_iter()
            .find(|item| item.as_str() == value)
    }

    /// 布局按钮图标（`app/assets/icons/pane-layout-*.svg`）。
    pub fn icon_name(self) -> &'static str {
        match self {
            PaneLayout::Single => "pane-layout-single",
            PaneLayout::TwoColumns => "pane-layout-two-columns",
            PaneLayout::TwoRows => "pane-layout-two-rows",
            PaneLayout::ThreeColumns => "pane-layout-three-columns",
            PaneLayout::ThreeRows => "pane-layout-three-rows",
            PaneLayout::MainLeftTwoRowsRight => "pane-layout-main-left-two-rows-right",
            PaneLayout::MainRightTwoRowsLeft => "pane-layout-main-right-two-rows-left",
            PaneLayout::FourGrid => "pane-layout-four-grid",
            PaneLayout::FourColumns => "pane-layout-four-columns",
            PaneLayout::FourRows => "pane-layout-four-rows",
            PaneLayout::MainLeftThreeRowsRight => "pane-layout-main-left-three-rows-right",
            PaneLayout::MainRightThreeRowsLeft => "pane-layout-main-right-three-rows-left",
        }
    }

    /// 设置项文案 key。
    pub fn label_key(self) -> &'static str {
        match self {
            PaneLayout::Single => "ui.044",
            PaneLayout::TwoColumns => "ui.059",
            PaneLayout::TwoRows => "ui.037",
            PaneLayout::ThreeColumns => "ui.035",
            PaneLayout::ThreeRows => "ui.036",
            PaneLayout::MainLeftTwoRowsRight => "ui.056",
            PaneLayout::MainRightTwoRowsLeft => "ui.058",
            PaneLayout::FourGrid => "ui.050",
            PaneLayout::FourColumns => "ui.049",
            PaneLayout::FourRows => "ui.051",
            PaneLayout::MainLeftThreeRowsRight => "ui.055",
            PaneLayout::MainRightThreeRowsLeft => "ui.057",
        }
    }
}

pub fn is_pane_layout(value: &str) -> bool {
    PaneLayout::from_str(value).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneSlot {
    pub row: u32,
    pub col: u32,
    pub row_span: u32,
    pub col_span: u32,
}

const fn slot(row: u32, col: u32, row_span: u32, col_span: u32) -> PaneSlot {
    PaneSlot {
        row,
        col,
        row_span,
        col_span,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaneLayoutDef {
    pub columns: u32,
    pub rows: u32,
    pub slots: Vec<PaneSlot>,
    pub column_weights: Option<Vec<u32>>,
    pub row_weights: Option<Vec<u32>>,
}

/// 窗格布局定义；第一个槽位是主窗格。
pub fn pane_layout_def(layout: PaneLayout) -> PaneLayoutDef {
    let plain = |rows: u32, columns: u32, slots: Vec<PaneSlot>| PaneLayoutDef {
        columns,
        rows,
        slots,
        column_weights: None,
        row_weights: None,
    };
    match layout {
        PaneLayout::Single => plain(1, 1, vec![slot(0, 0, 1, 1)]),
        PaneLayout::TwoColumns => plain(1, 2, vec![slot(0, 0, 1, 1), slot(0, 1, 1, 1)]),
        PaneLayout::TwoRows => plain(2, 1, vec![slot(0, 0, 1, 1), slot(1, 0, 1, 1)]),
        PaneLayout::ThreeColumns => plain(
            1,
            3,
            vec![slot(0, 0, 1, 1), slot(0, 1, 1, 1), slot(0, 2, 1, 1)],
        ),
        PaneLayout::ThreeRows => plain(
            3,
            1,
            vec![slot(0, 0, 1, 1), slot(1, 0, 1, 1), slot(2, 0, 1, 1)],
        ),
        PaneLayout::MainLeftTwoRowsRight => PaneLayoutDef {
            columns: 2,
            rows: 2,
            slots: vec![slot(0, 0, 2, 1), slot(0, 1, 1, 1), slot(1, 1, 1, 1)],
            column_weights: Some(vec![2, 1]),
            row_weights: None,
        },
        PaneLayout::MainRightTwoRowsLeft => PaneLayoutDef {
            columns: 2,
            rows: 2,
            slots: vec![slot(0, 1, 2, 1), slot(0, 0, 1, 1), slot(1, 0, 1, 1)],
            column_weights: Some(vec![1, 2]),
            row_weights: None,
        },
        PaneLayout::FourGrid => plain(
            2,
            2,
            vec![
                slot(0, 0, 1, 1),
                slot(0, 1, 1, 1),
                slot(1, 0, 1, 1),
                slot(1, 1, 1, 1),
            ],
        ),
        PaneLayout::FourColumns => plain(
            1,
            4,
            vec![
                slot(0, 0, 1, 1),
                slot(0, 1, 1, 1),
                slot(0, 2, 1, 1),
                slot(0, 3, 1, 1),
            ],
        ),
        PaneLayout::FourRows => plain(
            4,
            1,
            vec![
                slot(0, 0, 1, 1),
                slot(1, 0, 1, 1),
                slot(2, 0, 1, 1),
                slot(3, 0, 1, 1),
            ],
        ),
        PaneLayout::MainLeftThreeRowsRight => PaneLayoutDef {
            columns: 2,
            rows: 3,
            slots: vec![
                slot(0, 0, 3, 1),
                slot(0, 1, 1, 1),
                slot(1, 1, 1, 1),
                slot(2, 1, 1, 1),
            ],
            column_weights: Some(vec![2, 1]),
            row_weights: None,
        },
        PaneLayout::MainRightThreeRowsLeft => PaneLayoutDef {
            columns: 2,
            rows: 3,
            slots: vec![
                slot(0, 1, 3, 1),
                slot(0, 0, 1, 1),
                slot(1, 0, 1, 1),
                slot(2, 0, 1, 1),
            ],
            column_weights: Some(vec![1, 2]),
            row_weights: None,
        },
    }
}

/// 按「左>右、上>下」给当前窗格排序后取前 count 个下标；同位置按原索引。
pub fn kept_pane_indices(layout: PaneLayout, count: usize) -> Vec<usize> {
    let slots = pane_layout_def(layout).slots;
    let keep = count.min(slots.len());
    let mut indices: Vec<usize> = (0..slots.len()).collect();
    indices.sort_by_key(|&index| {
        let s = slots[index];
        (s.col, s.row, index)
    });
    indices.truncate(keep);
    indices
}

/// 槽位对应的窗格池下标；窗格顺序尚未同步时回退到槽位本身。
pub fn pane_pool_index(order: &[usize], slot: usize) -> usize {
    order.get(slot).copied().unwrap_or(slot)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutPlan {
    pub kept: Vec<usize>,
    pub added: usize,
    pub removed: usize,
}

/// 布局切换时窗格槽位的增减计划。
pub fn plan_layout_change(prev: PaneLayout, next: PaneLayout) -> LayoutPlan {
    let prev_count = pane_layout_def(prev).slots.len();
    let next_count = pane_layout_def(next).slots.len();
    if next_count > prev_count {
        return LayoutPlan {
            kept: (0..prev_count).collect(),
            added: next_count - prev_count,
            removed: 0,
        };
    }
    if next_count < prev_count {
        return LayoutPlan {
            kept: kept_pane_indices(prev, next_count),
            added: 0,
            removed: prev_count - next_count,
        };
    }
    LayoutPlan {
        kept: (0..prev_count).collect(),
        added: 0,
        removed: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_pane_layout_validates_twelve_layouts() {
        assert!(is_pane_layout("Single"));
        assert!(is_pane_layout("MainRightTwoRowsLeft"));
        assert!(is_pane_layout("TwoColumns"));
        assert_eq!(PaneLayout::ALL.len(), 12);
        assert!(!is_pane_layout("Grid"));
        assert!(!is_pane_layout(""));
        assert!(!is_pane_layout("2"));
        assert_eq!(PaneLayout::from_str("Single"), Some(PaneLayout::Single));
    }

    #[test]
    fn plan_layout_change_adds_slots() {
        assert_eq!(
            plan_layout_change(PaneLayout::Single, PaneLayout::TwoColumns),
            LayoutPlan {
                kept: vec![0],
                added: 1,
                removed: 0
            }
        );
        assert_eq!(
            plan_layout_change(PaneLayout::TwoColumns, PaneLayout::FourGrid),
            LayoutPlan {
                kept: vec![0, 1],
                added: 2,
                removed: 0
            }
        );
    }

    #[test]
    fn plan_layout_change_keeps_left_top_when_shrinking() {
        assert_eq!(
            plan_layout_change(PaneLayout::TwoColumns, PaneLayout::Single),
            LayoutPlan {
                kept: vec![0],
                added: 0,
                removed: 1
            }
        );
        assert_eq!(
            plan_layout_change(PaneLayout::FourGrid, PaneLayout::TwoColumns),
            LayoutPlan {
                kept: vec![0, 2],
                added: 0,
                removed: 2
            }
        );
        assert_eq!(
            plan_layout_change(PaneLayout::FourRows, PaneLayout::ThreeRows),
            LayoutPlan {
                kept: vec![0, 1, 2],
                added: 0,
                removed: 1
            }
        );
        assert_eq!(
            plan_layout_change(PaneLayout::MainRightTwoRowsLeft, PaneLayout::TwoColumns),
            LayoutPlan {
                kept: vec![1, 2],
                added: 0,
                removed: 1
            }
        );
    }

    #[test]
    fn plan_layout_change_same_count_keeps_all() {
        assert_eq!(
            plan_layout_change(PaneLayout::TwoColumns, PaneLayout::TwoRows),
            LayoutPlan {
                kept: vec![0, 1],
                added: 0,
                removed: 0
            }
        );
    }

    #[test]
    fn kept_pane_indices_sorts_columns_then_rows() {
        assert_eq!(kept_pane_indices(PaneLayout::FourGrid, 2), vec![0, 2]);
        assert_eq!(
            kept_pane_indices(PaneLayout::MainRightTwoRowsLeft, 2),
            vec![1, 2]
        );
        assert_eq!(
            kept_pane_indices(PaneLayout::MainLeftTwoRowsRight, 2),
            vec![0, 1]
        );
        assert_eq!(kept_pane_indices(PaneLayout::Single, 1), vec![0]);
    }

    #[test]
    fn pane_pool_index_falls_back_when_unsynced() {
        assert_eq!(pane_pool_index(&[], 0), 0);
        assert_eq!(pane_pool_index(&[], 1), 1);
        let plan = plan_layout_change(PaneLayout::FourGrid, PaneLayout::TwoColumns);
        assert_eq!(plan.kept, vec![0, 2]);
        let order = [0, 2];
        assert_eq!(pane_pool_index(&order, 0), 0);
        assert_eq!(pane_pool_index(&order, 1), 2);
    }
}

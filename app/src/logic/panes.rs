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

/// 窗格网格里用户拖出来的尺寸：所属布局、每列宽度，以及每列内部的行高，单位是逻辑像素。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaneSizes {
    pub layout: Option<PaneLayout>,
    pub columns: Vec<f32>,
    pub rows: Vec<Vec<f32>>,
}

impl PaneSizes {
    /// 让尺寸对上当前布局模板；布局或形状不符（切换过布局或首次渲染）时按权重与窗口大小重算默认值。
    pub fn fit(&mut self, layout: PaneLayout, def: &PaneLayoutDef, width: f32, height: f32) {
        let count = def.columns as usize;
        let mut per_column = vec![0usize; count];
        for slot in &def.slots {
            per_column[slot.col as usize] += 1;
        }
        let same_layout = self.layout == Some(layout);
        let shaped = same_layout
            && self.columns.len() == count
            && self.rows.len() == count
            && self
                .rows
                .iter()
                .zip(&per_column)
                .all(|(row, &slots)| row.len() == slots.max(1))
            && self
                .columns
                .iter()
                .chain(self.rows.iter().flatten())
                .all(|size| *size > 0.0);
        if shaped {
            return;
        }
        let weights: Vec<f32> = (0..count)
            .map(|col| {
                def.column_weights
                    .as_ref()
                    .and_then(|weights| weights.get(col))
                    .copied()
                    .unwrap_or(1) as f32
            })
            .collect();
        let total: f32 = weights.iter().sum::<f32>().max(1.0);
        // 侧栏、外框与顶部工具栏先按估计值扣掉，`resizable` 会按真实尺寸再钳制。
        let usable_width = (width - 200.0).max(240.0);
        self.layout = Some(layout);
        self.columns = weights
            .iter()
            .map(|weight| usable_width * weight / total)
            .collect();
        let usable_height = (height - 160.0).max(200.0);
        self.rows = per_column
            .iter()
            .map(|&slots| {
                let rows = slots.max(1);
                vec![usable_height / rows as f32; rows]
            })
            .collect();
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
    fn pane_sizes_fit_rebuilds_defaults_and_keeps_user_sizes() {
        let def = pane_layout_def(PaneLayout::MainLeftTwoRowsRight);
        let mut sizes = PaneSizes::default();
        sizes.fit(PaneLayout::MainLeftTwoRowsRight, &def, 1200.0, 800.0);
        assert_eq!(sizes.layout, Some(PaneLayout::MainLeftTwoRowsRight));
        assert_eq!(sizes.columns.len(), 2);
        assert_eq!(sizes.rows.len(), 2);
        // 左列跨两行，右列两行。
        assert_eq!(sizes.rows[0].len(), 1);
        assert_eq!(sizes.rows[1].len(), 2);
        assert!(sizes.columns[0] > sizes.columns[1]);
        assert_eq!(sizes.rows[1][0], sizes.rows[1][1]);

        let kept = sizes.clone();
        sizes.fit(PaneLayout::MainLeftTwoRowsRight, &def, 400.0, 300.0);
        assert_eq!(sizes, kept, "同一布局且形状没变时保留用户拖动过的尺寸");

        // 换到列形状不同的布局后按新模板重算。
        let grid = pane_layout_def(PaneLayout::FourGrid);
        sizes.fit(PaneLayout::FourGrid, &grid, 1200.0, 800.0);
        assert_eq!(sizes.layout, Some(PaneLayout::FourGrid));
        assert_eq!(sizes.columns.len(), 2);
        assert_eq!(sizes.rows, vec![vec![320.0; 2]; 2]);
    }

    #[test]
    fn pane_sizes_fit_recomputes_on_mirrored_layout_switch() {
        let mut sizes = PaneSizes::default();
        let left_main = pane_layout_def(PaneLayout::MainLeftTwoRowsRight);
        let right_main = pane_layout_def(PaneLayout::MainRightTwoRowsLeft);
        sizes.fit(PaneLayout::MainLeftTwoRowsRight, &left_main, 1200.0, 800.0);
        assert!(sizes.columns[0] > sizes.columns[1]);

        // 切换到镜像布局，即使手动把列宽改成旧形状也要按新布局权重重算，主列落在右侧。
        sizes.fit(PaneLayout::MainRightTwoRowsLeft, &right_main, 1200.0, 800.0);
        assert_eq!(sizes.layout, Some(PaneLayout::MainRightTwoRowsLeft));
        assert!(
            sizes.columns[1] > sizes.columns[0],
            "MainRightTwoRowsLeft should put wider main column on the right: {:?}",
            sizes.columns
        );

        // 即使两个布局形状向量完全相同（如预设列宽被人工塞进同形状的不同布局），
        // 布局标识变更也会触发重算。
        let mut same_shape = PaneSizes {
            layout: Some(PaneLayout::MainLeftTwoRowsRight),
            columns: vec![700.0, 300.0],
            rows: vec![vec![320.0, 320.0], vec![640.0]],
        };
        same_shape.fit(PaneLayout::MainRightTwoRowsLeft, &right_main, 1200.0, 800.0);
        assert!(same_shape.columns[1] > same_shape.columns[0]);

        // 三行镜像布局同样按新布局重算。
        let left_three = pane_layout_def(PaneLayout::MainLeftThreeRowsRight);
        let right_three = pane_layout_def(PaneLayout::MainRightThreeRowsLeft);
        sizes.fit(
            PaneLayout::MainLeftThreeRowsRight,
            &left_three,
            1200.0,
            800.0,
        );
        assert!(sizes.columns[0] > sizes.columns[1]);
        sizes.fit(
            PaneLayout::MainRightThreeRowsLeft,
            &right_three,
            1200.0,
            800.0,
        );
        assert!(sizes.columns[1] > sizes.columns[0]);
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

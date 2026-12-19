/** 窗格布局名称，设置键为 DefaultPaneLayout。 */
export type PaneLayout =
  | "Single"
  | "TwoColumns"
  | "TwoRows"
  | "ThreeColumns"
  | "ThreeRows"
  | "MainLeftTwoRowsRight"
  | "MainRightTwoRowsLeft"
  | "FourGrid"
  | "FourColumns"
  | "FourRows"
  | "MainLeftThreeRowsRight"
  | "MainRightThreeRowsLeft";

export type PaneSlot = { row: number; col: number; rowSpan: number; colSpan: number };
export type PaneLayoutDef = {
  columns: number;
  rows: number;
  slots: PaneSlot[];
  columnWeights?: number[];
  rowWeights?: number[];
};

const slot = (row: number, col: number, rowSpan = 1, colSpan = 1): PaneSlot => ({ row, col, rowSpan, colSpan });

export const PANE_LAYOUTS: { key: PaneLayout; labelKey: string }[] = [
  { key: "Single", labelKey: "ui.044" },
  { key: "TwoColumns", labelKey: "ui.059" },
  { key: "TwoRows", labelKey: "ui.037" },
  { key: "ThreeColumns", labelKey: "ui.035" },
  { key: "ThreeRows", labelKey: "ui.036" },
  { key: "MainLeftTwoRowsRight", labelKey: "ui.056" },
  { key: "MainRightTwoRowsLeft", labelKey: "ui.058" },
  { key: "FourGrid", labelKey: "ui.050" },
  { key: "FourColumns", labelKey: "ui.049" },
  { key: "FourRows", labelKey: "ui.051" },
  { key: "MainLeftThreeRowsRight", labelKey: "ui.055" },
  { key: "MainRightThreeRowsLeft", labelKey: "ui.057" },
];

export function isPaneLayout(value: unknown): value is PaneLayout {
  return typeof value === "string" && PANE_LAYOUTS.some((item) => item.key === value);
}

/** 窗格布局定义；第一个槽位是主窗格。 */
export function paneLayoutDef(layout: PaneLayout): PaneLayoutDef {
  switch (layout) {
    case "TwoColumns":
      return { rows: 1, columns: 2, slots: [slot(0, 0), slot(0, 1)] };
    case "TwoRows":
      return { rows: 2, columns: 1, slots: [slot(0, 0), slot(1, 0)] };
    case "ThreeColumns":
      return { rows: 1, columns: 3, slots: [slot(0, 0), slot(0, 1), slot(0, 2)] };
    case "ThreeRows":
      return { rows: 3, columns: 1, slots: [slot(0, 0), slot(1, 0), slot(2, 0)] };
    case "MainLeftTwoRowsRight":
      return { rows: 2, columns: 2, slots: [slot(0, 0, 2), slot(0, 1), slot(1, 1)], columnWeights: [2, 1] };
    case "MainRightTwoRowsLeft":
      return { rows: 2, columns: 2, slots: [slot(0, 1, 2), slot(0, 0), slot(1, 0)], columnWeights: [1, 2] };
    case "FourGrid":
      return { rows: 2, columns: 2, slots: [slot(0, 0), slot(0, 1), slot(1, 0), slot(1, 1)] };
    case "FourColumns":
      return { rows: 1, columns: 4, slots: [slot(0, 0), slot(0, 1), slot(0, 2), slot(0, 3)] };
    case "FourRows":
      return { rows: 4, columns: 1, slots: [slot(0, 0), slot(1, 0), slot(2, 0), slot(3, 0)] };
    case "MainLeftThreeRowsRight":
      return { rows: 3, columns: 2, slots: [slot(0, 0, 3), slot(0, 1), slot(1, 1), slot(2, 1)], columnWeights: [2, 1] };
    case "MainRightThreeRowsLeft":
      return { rows: 3, columns: 2, slots: [slot(0, 1, 3), slot(0, 0), slot(1, 0), slot(2, 0)], columnWeights: [1, 2] };
    default:
      return { rows: 1, columns: 1, slots: [slot(0, 0)] };
  }
}

/** 按「左>右、上>下」给当前窗格排序后取前 count 个下标；同位置按原索引。 */
export function keptPaneIndices(layout: PaneLayout, count: number): number[] {
  const slots = paneLayoutDef(layout).slots;
  const keep = Math.max(0, Math.min(count, slots.length));
  return slots
    .map((_, index) => index)
    .sort((a, b) => {
      const sa = slots[a]!;
      const sb = slots[b]!;
      return sa.col - sb.col || sa.row - sb.row || a - b;
    })
    .slice(0, keep);
}

/** 槽位对应的窗格池下标；窗格顺序尚未同步时回退到槽位本身，避免渲染拿到 undefined。 */
export function panePoolIndex(order: readonly number[], slot: number): number {
  return order[slot] ?? slot;
}

export type LayoutPlan = { kept: number[]; added: number; removed: number };

/** 布局切换时窗格槽位的增减计划：多出的按左>右、上>下保留，减少时关掉更右、更下的。 */
export function planLayoutChange(prev: PaneLayout, next: PaneLayout): LayoutPlan {
  const prevCount = paneLayoutDef(prev).slots.length;
  const nextCount = paneLayoutDef(next).slots.length;
  if (nextCount > prevCount) {
    return { kept: Array.from({ length: prevCount }, (_, i) => i), added: nextCount - prevCount, removed: 0 };
  }
  if (nextCount < prevCount) {
    return { kept: keptPaneIndices(prev, nextCount), added: 0, removed: prevCount - nextCount };
  }
  return { kept: Array.from({ length: prevCount }, (_, i) => i), added: 0, removed: 0 };
}

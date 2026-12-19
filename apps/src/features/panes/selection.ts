/** 列表选择移动的纯计算：方向键、翻页、首尾。 */

export function clampSelectionIndex(index: number, count: number): number {
  if (count <= 0) return -1;
  return Math.min(count - 1, Math.max(0, index));
}

/** 当前没有选中项时从首项开始。 */
export function moveSelectionIndex(currentIndex: number, count: number, delta: number): number {
  if (count <= 0) return -1;
  if (currentIndex < 0) return 0;
  return clampSelectionIndex(currentIndex + delta, count);
}

/** 一页的条目数：可视高度能容纳的行数减一，网格再乘以列数。 */
export function pageStep(viewportHeight: number, rowHeight: number, columns = 1): number {
  const rows =
    rowHeight <= 0 ? 1 : Math.max(1, Math.floor(Math.max(0, viewportHeight) / rowHeight) - 1);
  return rows * Math.max(1, Math.floor(columns));
}

/** Shift 扩展选择时返回 anchor 与目标之间的闭区间。 */
export function selectionRange(anchorIndex: number, targetIndex: number): [number, number] {
  return anchorIndex <= targetIndex ? [anchorIndex, targetIndex] : [targetIndex, anchorIndex];
}

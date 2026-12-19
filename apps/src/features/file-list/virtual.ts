export type WindowRange = { start: number; end: number; topPad: number; bottomPad: number };

/** 根据滚动位置算出需要渲染的行区间，以及上下留白高度（单位 px）。 */
export function computeWindow(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  count: number,
  overscan = 5,
): WindowRange {
  if (rowHeight <= 0 || count <= 0 || viewportHeight <= 0) {
    return { start: 0, end: 0, topPad: 0, bottomPad: 0 };
  }
  const top = Math.max(0, scrollTop);
  const first = Math.max(0, Math.floor(top / rowHeight) - overscan);
  const visible = Math.ceil(viewportHeight / rowHeight) + 1;
  const end = Math.min(count, first + visible + overscan * 2);
  return {
    start: first,
    end,
    topPad: first * rowHeight,
    bottomPad: (count - end) * rowHeight,
  };
}

/** 网格视图：给定列数与行高，返回要渲染的条目区间与上下留白。 */
export function computeGridWindow(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  columns: number,
  count: number,
  overscan = 2,
): { start: number; end: number; topPad: number; bottomPad: number } {
  if (columns <= 0) return { start: 0, end: 0, topPad: 0, bottomPad: 0 };
  const rows = Math.ceil(count / columns);
  const range = computeWindow(scrollTop, viewportHeight, rowHeight, rows, overscan);
  return {
    start: range.start * columns,
    end: Math.min(count, range.end * columns),
    topPad: range.topPad,
    bottomPad: range.bottomPad,
  };
}

/**
 * 变高行窗口（分组网格用）：按每行实际高度计算可见区间与上下留白。
 * 行数可能是条目数/列数，二分查找避免每次滚动都线性扫描。
 */
export function computeVariableWindow(
  scrollTop: number,
  viewportHeight: number,
  heights: number[],
  overscan = 2,
): WindowRange {
  const count = heights.length;
  if (count === 0 || viewportHeight <= 0) {
    return { start: 0, end: 0, topPad: 0, bottomPad: 0 };
  }
  const offsets = new Array<number>(count + 1);
  offsets[0] = 0;
  for (let index = 0; index < count; index++) {
    offsets[index + 1] = offsets[index]! + Math.max(0, heights[index] ?? 0);
  }
  const total = offsets[count]!;
  if (total <= 0) return { start: 0, end: Math.min(count, overscan * 2 + 1), topPad: 0, bottomPad: 0 };
  const top = Math.min(Math.max(0, scrollTop), total);
  const bottom = Math.min(total, top + viewportHeight);

  // 第一个结束位置大于 top 的行（即第一条可见行）。
  let lo = 0;
  let hi = count;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (offsets[mid + 1]! <= top) lo = mid + 1;
    else hi = mid;
  }
  const firstVisible = lo;

  // 第一条起始位置 >= bottom 的行；其前一行是最后一条可见行。
  lo = firstVisible;
  hi = count;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (offsets[mid]! < bottom) lo = mid + 1;
    else hi = mid;
  }
  const lastVisible = Math.max(firstVisible, Math.min(count - 1, lo - 1));
  const start = Math.max(0, firstVisible - overscan);
  const end = Math.min(count, lastVisible + 1 + overscan);
  return {
    start,
    end,
    topPad: offsets[start]!,
    bottomPad: total - offsets[end]!,
  };
}

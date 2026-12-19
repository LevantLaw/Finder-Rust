import { test } from "node:test";
import assert from "node:assert/strict";
import { computeGridWindow, computeVariableWindow, computeWindow } from "../../src/features/file-list/virtual.ts";

test("computeWindow 只渲染可见行加 overscan", () => {
  const w = computeWindow(0, 100, 20, 1000, 2);
  assert.equal(w.start, 0);
  assert.equal(w.end, 5 + 1 + 4);
  assert.equal(w.topPad, 0);
  assert.equal(w.bottomPad, (1000 - w.end) * 20);
});

test("computeWindow 滚动到中部时上下留白正确", () => {
  const w = computeWindow(200, 100, 20, 1000, 2);
  assert.equal(w.start, 8);
  assert.equal(w.topPad, 160);
  assert.equal(w.bottomPad, (1000 - w.end) * 20);
});

test("computeWindow 处理空列表与末尾越界", () => {
  assert.deepEqual(computeWindow(0, 100, 20, 0), { start: 0, end: 0, topPad: 0, bottomPad: 0 });
  const w = computeWindow(999999, 100, 20, 10, 2);
  assert.equal(w.end, 10);
  assert.equal(w.bottomPad, 0);
});

test("computeGridWindow 按列换算成条目区间", () => {
  const w = computeGridWindow(0, 200, 100, 4, 40, 1);
  assert.equal(w.start, 0);
  assert.equal(w.end, 4 * 5); // 可见 3 行 + 上下 overscan 各 1 行
  assert.equal(w.bottomPad, (10 - 5) * 100);
});

test("computeVariableWindow 处理分组标题与网格行混合高度", () => {
  const heights = [30, 100, 100, 30, 100, 100, 100];
  const atTop = computeVariableWindow(0, 120, heights, 0);
  assert.equal(atTop.start, 0);
  assert.equal(atTop.end, 2);
  assert.equal(atTop.topPad, 0);
  assert.equal(atTop.bottomPad, 560 - 130);

  const middle = computeVariableWindow(230, 120, heights, 0);
  assert.equal(middle.start, 3);
  assert.equal(middle.end, 5);
  assert.equal(middle.topPad, 230);
  assert.equal(middle.bottomPad, 560 - 360);

  const bottom = computeVariableWindow(99999, 120, heights, 1);
  assert.equal(bottom.end, heights.length);
  assert.equal(bottom.bottomPad, 0);
});

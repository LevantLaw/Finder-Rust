import { test } from "node:test";
import assert from "node:assert/strict";
import { clampSelectionIndex, moveSelectionIndex, pageStep, selectionRange } from "../../src/features/panes/selection.ts";

test("移动选择索引在边界处夹紧，无选中时从首项开始", () => {
  assert.equal(moveSelectionIndex(-1, 10, 1), 0);
  assert.equal(moveSelectionIndex(-1, 10, -1), 0);
  assert.equal(moveSelectionIndex(0, 10, -1), 0);
  assert.equal(moveSelectionIndex(9, 10, 1), 9);
  assert.equal(moveSelectionIndex(4, 10, 1), 5);
  assert.equal(moveSelectionIndex(4, 10, -3), 1);
  assert.equal(moveSelectionIndex(0, 0, 1), -1);
  assert.equal(clampSelectionIndex(12, 10), 9);
});

test("翻页步长按可视高度减一行计算，网格乘以列数", () => {
  assert.equal(pageStep(600, 30), 19);
  assert.equal(pageStep(600, 30, 4), 76);
  assert.equal(pageStep(20, 30), 1);
  assert.equal(pageStep(0, 30), 1);
  assert.equal(pageStep(600, 0, 0), 1);
});

test("扩展选择区间始终返回较小到较大的闭区间", () => {
  assert.deepEqual(selectionRange(2, 5), [2, 5]);
  assert.deepEqual(selectionRange(5, 2), [2, 5]);
  assert.deepEqual(selectionRange(3, 3), [3, 3]);
});

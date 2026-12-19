import { test } from "node:test";
import assert from "node:assert/strict";
import { isPaneLayout, keptPaneIndices, panePoolIndex, planLayoutChange } from "../../src/features/panes/layout.ts";

test("isPaneLayout 校验 12 种布局", () => {
  assert.equal(isPaneLayout("Single"), true);
  assert.equal(isPaneLayout("MainRightTwoRowsLeft"), true);
  assert.equal(isPaneLayout("TwoColumns"), true);
  assert.equal(isPaneLayout("Grid"), false);
  assert.equal(isPaneLayout(""), false);
  assert.equal(isPaneLayout(null), false);
  assert.equal(isPaneLayout(2), false);
});

test("planLayoutChange 增加槽位时保留原有窗格并追加新窗格", () => {
  assert.deepEqual(planLayoutChange("Single", "TwoColumns"), { kept: [0], added: 1, removed: 0 });
  assert.deepEqual(planLayoutChange("TwoColumns", "FourGrid"), { kept: [0, 1], added: 2, removed: 0 });
});

test("planLayoutChange 减少槽位时按左>右、上>下保留", () => {
  assert.deepEqual(planLayoutChange("TwoColumns", "Single"), { kept: [0], added: 0, removed: 1 });
  assert.deepEqual(planLayoutChange("FourGrid", "TwoColumns"), { kept: [0, 2], added: 0, removed: 2 });
  assert.deepEqual(planLayoutChange("FourRows", "ThreeRows"), { kept: [0, 1, 2], added: 0, removed: 1 });
  assert.deepEqual(planLayoutChange("MainRightTwoRowsLeft", "TwoColumns"), { kept: [1, 2], added: 0, removed: 1 });
});

test("planLayoutChange 槽位数不变时原样保留", () => {
  assert.deepEqual(planLayoutChange("TwoColumns", "TwoRows"), { kept: [0, 1], added: 0, removed: 0 });
});

test("keptPaneIndices 按列升序再行升序取前 count 个", () => {
  assert.deepEqual(keptPaneIndices("FourGrid", 2), [0, 2]);
  assert.deepEqual(keptPaneIndices("MainRightTwoRowsLeft", 2), [1, 2]);
  assert.deepEqual(keptPaneIndices("MainLeftTwoRowsRight", 2), [0, 1]);
  assert.deepEqual(keptPaneIndices("Single", 1), [0]);
});

test("布局切换时槽位到窗格的映射有兜底，避免渲染中断导致侧栏点击失效", () => {
  // 布局先变、paneOrder 尚未同步的瞬间，槽位映射不能返回 undefined。
  assert.equal(panePoolIndex([], 0), 0);
  assert.equal(panePoolIndex([], 1), 1);
  // 正常同步后按 paneOrder 映射（例如从 FourGrid 缩到 TwoColumns 保留 0 和 2）。
  const plan = planLayoutChange("FourGrid", "TwoColumns");
  assert.deepEqual(plan.kept, [0, 2]);
  const order = [0, 2];
  assert.equal(panePoolIndex(order, 0), 0);
  assert.equal(panePoolIndex(order, 1), 2);
});

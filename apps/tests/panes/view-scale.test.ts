import { test } from "node:test";
import assert from "node:assert/strict";
import {
  adjustViewScaleIndex,
  clampViewScaleIndex,
  DEFAULT_VIEW_SCALE_INDEX,
  VIEW_SCALES,
  viewScaleAt,
} from "../../src/features/panes/view-scale.ts";

test("视图缩放共 5 档、按固定步长线性递增，默认 1.0 档", () => {
  assert.equal(VIEW_SCALES.length, 5);
  assert.deepEqual([...VIEW_SCALES], [0.85, 1.0, 1.15, 1.3, 1.45]);
  const step = VIEW_SCALES[1]! - VIEW_SCALES[0]!;
  for (let i = 2; i < VIEW_SCALES.length; i += 1) {
    assert.ok(Math.abs(VIEW_SCALES[i]! - VIEW_SCALES[i - 1]! - step) < 1e-9);
  }
  assert.equal(DEFAULT_VIEW_SCALE_INDEX, 1);
  assert.equal(viewScaleAt(DEFAULT_VIEW_SCALE_INDEX), 1.0);
  assert.equal(viewScaleAt(DEFAULT_VIEW_SCALE_INDEX - 1), 0.85);
});

test("缩放步进在两端夹紧", () => {
  assert.equal(adjustViewScaleIndex(1, 1), 2);
  assert.equal(adjustViewScaleIndex(1, -1), 0);
  assert.equal(adjustViewScaleIndex(4, 1), 4);
  assert.equal(adjustViewScaleIndex(0, -1), 0);
  assert.equal(clampViewScaleIndex(99), 4);
  assert.equal(clampViewScaleIndex(-3), 0);
  assert.equal(viewScaleAt(99), 1.45);
});

import { test } from "node:test";
import assert from "node:assert/strict";
import { formatDriveSize, matchRoot, summarizeSelection } from "../../src/features/panes/status.ts";

test("formatDriveSize 按 1000 进位并保留最多两位小数", () => {
  assert.equal(formatDriveSize(0), "0 B");
  assert.equal(formatDriveSize(999), "999 B");
  assert.equal(formatDriveSize(1000), "1 KB");
  assert.equal(formatDriveSize(1_500_000), "1.5 MB");
  assert.equal(formatDriveSize(2_345_678_901), "2.35 GB");
});

test("matchRoot 取最长匹配的根路径，根 / 兜底", () => {
  const roots = [{ root: "/" }, { root: "/Volumes/Data" }, { root: "/Volumes" }];
  assert.equal(matchRoot("/Volumes/Data/docs", roots)?.root, "/Volumes/Data");
  assert.equal(matchRoot("/Volumes/Data", roots)?.root, "/Volumes/Data");
  assert.equal(matchRoot("/Volumes/Other", roots)?.root, "/Volumes");
  assert.equal(matchRoot("/Users/me", roots)?.root, "/");
  assert.equal(matchRoot("/x", []), undefined);
});

test("summarizeSelection 三项汇总规则", () => {
  assert.deepEqual(summarizeSelection(12, []), { kind: "total", count: 12 });
  assert.deepEqual(
    summarizeSelection(12, [{ kind: "file", size: 100 }, { kind: "file", size: 250 }]),
    { kind: "selected", count: 2, bytes: 350 },
  );
  assert.deepEqual(
    summarizeSelection(12, [{ kind: "file", size: 100 }, { kind: "directory", size: 0 }]),
    { kind: "selected", count: 2 },
  );
});

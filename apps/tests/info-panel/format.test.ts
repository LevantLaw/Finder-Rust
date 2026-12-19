import { test } from "node:test";
import assert from "node:assert/strict";
import { formatTimestamp, kindLabel } from "../../src/features/info-panel/format.ts";

test("kindLabel 区分文件夹、替身与文件类型", () => {
  const base = { kind: "file" as const, icon: { variant: "fileType" as const, key: "image" } };
  assert.equal(kindLabel(base), "图像");
  assert.equal(kindLabel({ kind: "directory", icon: { variant: "folder", style: "default" } }), "文件夹");
  assert.equal(kindLabel({ kind: "symlink", icon: { variant: "fileType", key: "generic" } }), "替身");
  assert.equal(kindLabel({ kind: "file", icon: { variant: "fileType", key: "unknown-key" } }), "文件");
});

test("formatTimestamp 输出本地时间，无效值返回破折号", () => {
  const local = new Date(2026, 11, 18, 9, 5);
  assert.equal(formatTimestamp(local.getTime()), "2026-12-18 09:05");
  assert.equal(formatTimestamp(null), "—");
  assert.equal(formatTimestamp(Number.NaN), "—");
});

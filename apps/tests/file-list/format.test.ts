import { test } from "node:test";
import assert from "node:assert/strict";
import { formatSize } from "../../src/features/file-list/format.ts";

test("formatSize 按 1024 进位", () => {
  assert.equal(formatSize(0), "0 B");
  assert.equal(formatSize(1023), "1023 B");
  assert.equal(formatSize(1536), "1.5 KB");
  assert.equal(formatSize(10 * 1024 * 1024), "10 MB");
});

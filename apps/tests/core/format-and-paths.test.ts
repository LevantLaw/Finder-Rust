// 文件大小格式化、路径处理与虚拟滚动窗口计算。
import { test } from "node:test";
import assert from "node:assert/strict";
import { formatSize, sizeGroup } from "../../src/features/file-list/format.ts";
import { breadcrumbSegments, normalizePath, parentPath } from "../../src/features/toolbar/path.ts";
import { computeWindow } from "../../src/features/file-list/virtual.ts";

test("formatSize 格式化字节大小", () => {
  assert.equal(formatSize(0), "0 B");
  assert.equal(formatSize(-5), "0 B");
  assert.equal(formatSize(1023), "1023 B");
  assert.equal(formatSize(1024), "1 KB");
  assert.equal(formatSize(1536), "1.5 KB");
  assert.equal(formatSize(Math.round(15.5 * 1024)), "15.5 KB");
  assert.equal(formatSize(10 * 1024 * 1024), "10 MB");
  assert.equal(formatSize(Math.round(1.25 * 1024 * 1024)), "1.25 MB");
  assert.equal(formatSize(1024 ** 3), "1 GB");
  assert.equal(formatSize(1024 ** 5), "1 PB");
});

test("sizeGroup 按文件大小分档", () => {
  assert.equal(sizeGroup(0), "空文件");
  assert.equal(sizeGroup(1023), "小于 1 KB");
  assert.equal(sizeGroup(1024), "小于 1 MB");
  assert.equal(sizeGroup(1024 * 1024 - 1), "小于 1 MB");
  assert.equal(sizeGroup(1024 * 1024), "1-100 MB");
  assert.equal(sizeGroup(100 * 1024 * 1024 - 1), "1-100 MB");
  assert.equal(sizeGroup(100 * 1024 * 1024), "100 MB-1 GB");
  assert.equal(sizeGroup(1024 ** 3), "大于 1 GB");
});

test("路径规范化、面包屑与上一级", () => {
  assert.equal(normalizePath("  /Users//me/ "), "/Users/me");
  assert.equal(normalizePath("/"), "/");
  assert.equal(normalizePath(""), "/");
  assert.deepEqual(breadcrumbSegments("/Users/me/"), [
    { name: "/", path: "/" },
    { name: "Users", path: "/Users" },
    { name: "me", path: "/Users/me" },
  ]);
  assert.equal(parentPath("/Users/me"), "/Users");
  assert.equal(parentPath("/Users"), "/");
  assert.equal(parentPath("/"), "/");
});

test("perf: 100k 行虚拟滚动只计算可见窗口", () => {
  const start = performance.now();
  const range = computeWindow(50000 * 26, 800, 26, 100_000);
  const elapsed = performance.now() - start;
  assert.ok(range.end - range.start < 60, `窗口过大: ${range.end - range.start}`);
  assert.ok(range.start <= 50000 && range.end >= 50000);
  assert.ok(elapsed < 5, `计算耗时过长: ${elapsed}ms`);
});

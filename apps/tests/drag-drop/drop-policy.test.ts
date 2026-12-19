import { test } from "node:test";
import assert from "node:assert/strict";
import {
  dragPositionToClient,
  insertionForY,
  isSelfOrDescendant,
  normalizeDropPath,
  parentDir,
  resolveDrop,
} from "../../src/features/drag-drop/drop-policy.ts";

test("normalizeDropPath 去掉末尾斜杠并保留根目录", () => {
  assert.equal(normalizeDropPath("/Users/a/"), "/Users/a");
  assert.equal(normalizeDropPath("/"), "/");
});

test("isSelfOrDescendant 区分同名前缀目录", () => {
  assert.equal(isSelfOrDescendant("/Users/a", "/Users/a"), true);
  assert.equal(isSelfOrDescendant("/Users/a/b", "/Users/a"), true);
  assert.equal(isSelfOrDescendant("/Users/ab", "/Users/a"), false);
  assert.equal(isSelfOrDescendant("/Users/a", "/"), true);
});

test("parentDir 计算父目录", () => {
  assert.equal(parentDir("/Users/a/file.txt"), "/Users/a");
  assert.equal(parentDir("/file.txt"), "/");
});

test("resolveDrop 外部拖入复制，拒绝拖进自身或子目录", () => {
  const result = resolveDrop(["/Users/a/file.txt"], "/Users/a/dest");
  assert.deepEqual(result, { action: "copy", paths: ["/Users/a/file.txt"] });
  const intoSelf = resolveDrop(["/Users/a/folder"], "/Users/a/folder/sub");
  assert.deepEqual(intoSelf, { action: "none", paths: [] });
  const ontoSelf = resolveDrop(["/Users/a/folder"], "/Users/a/folder");
  assert.deepEqual(ontoSelf, { action: "none", paths: [] });
});

test("resolveDrop 应用内拖拽移动，同目录忽略，混合选择过滤同目录项", () => {
  const moved = resolveDrop(["/Users/a/file.txt"], "/Users/a/b", "/Users/a");
  assert.deepEqual(moved, { action: "move", paths: ["/Users/a/file.txt"] });
  const sameDir = resolveDrop(["/Users/a/file.txt"], "/Users/a", "/Users/a");
  assert.deepEqual(sameDir, { action: "none", paths: [] });
  const mixed = resolveDrop(["/Users/a/file.txt", "/Users/a/b/other.txt"], "/Users/a/b", "/Users/a");
  assert.deepEqual(mixed, { action: "move", paths: ["/Users/a/file.txt"] });
});

test("insertionForY 覆盖首行之前、行间、末行之后和空列表", () => {
  const rows = [
    { token: "a", top: 0, height: 20 },
    { token: "b", top: 20, height: 20 },
    { token: "c", top: 40, height: 20 },
  ];
  assert.deepEqual(insertionForY(rows, -5), { token: "a", after: false });
  assert.deepEqual(insertionForY(rows, 5), { token: "a", after: false });
  assert.deepEqual(insertionForY(rows, 15), { token: "b", after: false });
  assert.deepEqual(insertionForY(rows, 30), { token: "c", after: false });
  assert.deepEqual(insertionForY(rows, 45), { token: "c", after: false });
  assert.deepEqual(insertionForY(rows, 55), { token: "c", after: true });
  assert.equal(insertionForY([], 10), null);
});

test("dragPositionToClient 仅 Windows 按设备像素比换算", () => {
  assert.deepEqual(dragPositionToClient({ x: 120, y: 80 }, "MacIntel", 2), { x: 120, y: 80 });
  assert.deepEqual(dragPositionToClient({ x: 120, y: 80 }, "Linux x86_64", 2), { x: 120, y: 80 });
  assert.deepEqual(dragPositionToClient({ x: 120, y: 80 }, "Win32", 2), { x: 60, y: 40 });
});

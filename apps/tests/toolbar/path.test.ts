import { test } from "node:test";
import assert from "node:assert/strict";
import {
  breadcrumbSegments,
  displayPath,
  expandTilde,
  HOME_PATH,
  normalizePath,
  parentPath,
  realPath,
} from "../../src/features/toolbar/path.ts";
import { TRASH_PATH } from "../../src/features/trash/trash.ts";

test("normalizePath 处理重复斜杠与末尾斜杠", () => {
  assert.equal(normalizePath(""), "/");
  assert.equal(normalizePath("/Users//me/"), "/Users/me");
  assert.equal(normalizePath("  /tmp/  "), "/tmp");
});

test("breadcrumbSegments 逐级给出路径", () => {
  assert.deepEqual(breadcrumbSegments("/"), [{ name: "/", path: "/" }]);
  assert.deepEqual(breadcrumbSegments("/Users/me/Documents/"), [
    { name: "/", path: "/" },
    { name: "Users", path: "/Users" },
    { name: "me", path: "/Users/me" },
    { name: "Documents", path: "/Users/me/Documents" },
  ]);
});

test("parentPath 到根为止", () => {
  assert.equal(parentPath("/Users/me"), "/Users");
  assert.equal(parentPath("/Users"), "/");
  assert.equal(parentPath("/"), "/");
});

test("displayPath 把工作台与家目录显示为 ~", () => {
  assert.equal(displayPath(HOME_PATH, "/Users/me"), "~/");
  assert.equal(displayPath(HOME_PATH, ""), "~/");
  assert.equal(displayPath("/Users/me", "/Users/me"), "~");
  assert.equal(displayPath("/Users/me/Desktop", "/Users/me"), "~/Desktop");
  assert.equal(displayPath("/tmp", "/Users/me"), "/tmp");
  assert.equal(displayPath("/Users/me/Desktop", ""), "/Users/me/Desktop");
});

test("expandTilde 展开 ~ 与 ~/...", () => {
  assert.equal(expandTilde("  ", "/Users/me"), "");
  assert.equal(expandTilde("~", "/Users/me"), "/Users/me");
  assert.equal(expandTilde("~/Desktop", "/Users/me"), "/Users/me/Desktop");
  assert.equal(expandTilde("/tmp", "/Users/me"), "/tmp");
  assert.equal(expandTilde("~/Desktop", ""), "~/Desktop");
});

test("breadcrumbSegments 家目录显示 ~ 段且不出现哨兵", () => {
  assert.deepEqual(breadcrumbSegments(HOME_PATH, "/Users/me"), [{ name: "~", path: HOME_PATH }]);
  assert.deepEqual(breadcrumbSegments(HOME_PATH), [{ name: "~", path: HOME_PATH }]);
  assert.deepEqual(breadcrumbSegments("/Users/me", "/Users/me"), [{ name: "~", path: HOME_PATH }]);
  assert.deepEqual(breadcrumbSegments("/Users/me/Desktop", "/Users/me"), [
    { name: "~", path: HOME_PATH },
    { name: "Desktop", path: "/Users/me/Desktop" },
  ]);
  assert.deepEqual(breadcrumbSegments("/tmp", "/Users/me"), [
    { name: "/", path: "/" },
    { name: "tmp", path: "/tmp" },
  ]);
});

test("realPath 把哨兵映射为真实路径，不复制哨兵", () => {
  assert.equal(realPath(HOME_PATH, "/Users/me"), "/Users/me");
  assert.equal(realPath(TRASH_PATH, "/Users/me"), "/Users/me/.Trash");
  assert.equal(realPath("/tmp/x", "/Users/me"), "/tmp/x");
  assert.notEqual(realPath(HOME_PATH, ""), HOME_PATH);
  assert.notEqual(realPath(TRASH_PATH, ""), TRASH_PATH);
});

import { test } from "node:test";
import assert from "node:assert/strict";
import { entryDisplayName, isTrashPath, selectionSubject, TRASH_PATH } from "../../src/features/trash/trash.ts";

test("isTrashPath 只识别哨兵路径", () => {
  assert.equal(isTrashPath(TRASH_PATH), true);
  assert.equal(isTrashPath("/Users/me/.Trash"), false);
});

test("entryDisplayName 取路径最后一段", () => {
  assert.equal(entryDisplayName("/Users/me/.Trash/a.txt"), "a.txt");
  assert.equal(entryDisplayName("plain"), "plain");
});

test("selectionSubject 区分单个与多选", () => {
  const quote = (name: string) => `“${name}”`;
  const selected = (count: number) => `选中的 ${count} 个项目`;
  assert.equal(selectionSubject(["a.txt"], quote, selected), "“a.txt”");
  assert.equal(selectionSubject(["a.txt", "b.txt"], quote, selected), "选中的 2 个项目");
});

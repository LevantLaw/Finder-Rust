import test from "node:test";
import assert from "node:assert/strict";
import {
  addGroupPaths,
  addSidebarGroup,
  deleteSidebarGroup,
  parseSidebarGroups,
  removeGroupPath,
  renameSidebarGroup,
  serializeSidebarGroups,
} from "../../src/features/sidebar/sidebar-model.ts";

test("sidebar groups round trip and validate names", () => {
  const created = addSidebarGroup([], " 工作 ", "g1");
  assert.equal(created.error, undefined);
  assert.equal(created.groups[0]?.name, "工作");
  assert.equal(addSidebarGroup(created.groups, "工作", "g2").error, "duplicate");
  assert.equal(addSidebarGroup(created.groups, "   ", "g3").error, "invalid");
  assert.equal(addSidebarGroup(created.groups, "x".repeat(81), "g3").error, "invalid");
  const restored = parseSidebarGroups(serializeSidebarGroups(created.groups));
  assert.deepEqual(restored, created.groups);
});

test("sidebar group rename, paths and delete", () => {
  let groups = addSidebarGroup([], "A", "g1").groups;
  groups = renameSidebarGroup(groups, "g1", "B").groups;
  assert.equal(groups[0]?.name, "B");
  assert.equal(renameSidebarGroup(groups, "missing", "C").error, "not_found");
  groups = addGroupPaths(groups, "g1", ["/Users/me/Docs", "/Users/me/Docs", "relative"]).groups;
  assert.deepEqual(groups[0]?.paths, ["/Users/me/Docs"]);
  groups = removeGroupPath(groups, "g1", "/Users/me/Docs").groups;
  assert.deepEqual(groups[0]?.paths, []);
  groups = deleteSidebarGroup(groups, "g1").groups;
  assert.equal(groups.length, 0);
});

test("sidebar groups parsing ignores corrupt data", () => {
  assert.deepEqual(parseSidebarGroups(null), []);
  assert.deepEqual(parseSidebarGroups("{bad"), []);
  assert.deepEqual(parseSidebarGroups("{}"), []);
  const parsed = parseSidebarGroups(JSON.stringify([{ id: "a", name: "A", paths: ["/x", "y"] }, { id: "a", name: "dup" }]));
  assert.deepEqual(parsed, [{ id: "a", name: "A", paths: ["/x"] }]);
});

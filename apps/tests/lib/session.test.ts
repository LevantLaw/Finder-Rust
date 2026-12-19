import { test } from "node:test";
import assert from "node:assert/strict";
import { parseSession, serializeSession, mergeDirectoryPrefs, parseDirectoryPrefs } from "../../src/lib/session.ts";

test("parseSession 对损坏输入回退默认值（默认视图是网格）", () => {
  assert.deepEqual(parseSession(null), {
    path: "/Users",
    history: { entries: [], index: -1 },
    recent: [],
    viewMode: "grid",
  });
  assert.deepEqual(parseSession("not json"), parseSession(null));
  assert.deepEqual(parseSession(JSON.stringify({ path: "relative", viewMode: "grid" })), {
    path: "/Users",
    history: { entries: [], index: -1 },
    recent: [],
    viewMode: "grid",
  });
});

test("parseSession 修正越界的历史指针", () => {
  const session = parseSession(JSON.stringify({ path: "/a", history: { entries: ["/a", "/b"], index: 9 }, recent: ["/b", 1] }));
  assert.equal(session.history.index, 1);
  assert.deepEqual(session.recent, ["/b"]);
});

test("会话序列化后可原样读回", () => {
  const session = { path: "/a", history: { entries: ["/a", "/b"], index: 1 }, recent: ["/b"], viewMode: "grid" as const };
  assert.deepEqual(parseSession(serializeSession(session)), session);
});

test("会话新字段 layout/panes/activePane 往返一致", () => {
  const session = {
    path: "/a",
    history: { entries: ["/a", "/b"], index: 1 },
    recent: ["/b"],
    viewMode: "grid" as const,
    layout: "TwoColumns" as const,
    panes: ["/a", "/b"],
    activePane: 1,
  };
  assert.deepEqual(parseSession(serializeSession(session)), session);
});

test("会话新字段非法时忽略且不影响其他字段", () => {
  const session = parseSession(
    JSON.stringify({ path: "/a", layout: "Grid", panes: ["/a", "relative"], activePane: 0 }),
  );
  assert.equal(session.layout, undefined);
  assert.equal(session.panes, undefined);
  assert.equal(session.activePane, undefined);
  assert.equal("layout" in session, false);
  const outOfRange = parseSession(JSON.stringify({ path: "/a", layout: "TwoRows", panes: ["/a"], activePane: 1 }));
  assert.equal(outOfRange.layout, "TwoRows");
  assert.deepEqual(outOfRange.panes, ["/a"]);
  assert.equal(outOfRange.activePane, undefined);
  const empty = parseSession(JSON.stringify({ path: "/a", panes: [] }));
  assert.equal(empty.panes, undefined);
});

test("会话新字段 sort 往返一致，非法值忽略", () => {
  const session = {
    path: "/a",
    history: { entries: ["/a"], index: 0 },
    recent: [],
    viewMode: "list" as const,
    sort: { sortField: "modified" as const, sortAscending: false, sortPriority: "files" as const, groupField: "size" as const },
  };
  assert.deepEqual(parseSession(serializeSession(session)), session);
  const invalid = parseSession(
    JSON.stringify({ path: "/a", sort: { sortField: "unknown", sortAscending: false, sortPriority: "files", groupField: "size" } }),
  );
  assert.equal(invalid.sort, undefined);
  assert.equal("sort" in invalid, false);
});

test("会话快照不包含额外字段", () => {
  const session = parseSession(JSON.stringify({ path: "/a", history: { entries: ["/a"], index: 0 }, recent: [], viewMode: "list" }));
  assert.deepEqual(session, { path: "/a", history: { entries: ["/a"], index: 0 }, recent: [], viewMode: "list" });
});

test("parseDirectoryPrefs 兼容数字枚举与字段名", () => {
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ ViewMode: 0 })), { viewMode: "grid" });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ ViewMode: 1 })), { viewMode: "list" });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ ViewMode: 2 })), { viewMode: "columns" });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ ViewMode: 3 })), { viewMode: "gallery" });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ ViewMode: 4 })), { viewMode: "tree" });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ viewMode: "grid" })), { viewMode: "grid" });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ InfoPanel: false })), { infoPanel: false });
  assert.deepEqual(parseDirectoryPrefs(JSON.stringify({ PreviewPane: true })), { previewPane: true });
  assert.deepEqual(parseDirectoryPrefs("broken"), {});
});

test("parseDirectoryPrefs 读取排序与分组字段", () => {
  const prefs = parseDirectoryPrefs(JSON.stringify({ Sort: 3, Ascending: false, Priority: 0, GroupField: 2, ViewMode: 1 }));
  assert.deepEqual(prefs, {
    viewMode: "list",
    sortField: "type",
    sortAscending: false,
    sortPriority: "files",
    groupField: "modified",
  });
});

test("mergeDirectoryPrefs 保留未知字段并写回兼容字段名与数字枚举", () => {
  const merged = mergeDirectoryPrefs(JSON.stringify({ Filters: { FileName: "" }, Columns: [100, 200] }), {
    viewMode: "grid",
    sortField: "size",
    sortAscending: false,
    sortPriority: "none",
    groupField: "type",
  });
  assert.deepEqual(JSON.parse(merged), {
    Filters: { FileName: "" },
    Columns: [100, 200],
    ViewMode: 0,
    Sort: 2,
    Ascending: false,
    Priority: 2,
    GroupField: 1,
  });
});

test("mergeDirectoryPrefs 用 PreviewPane 字段保存预览栏开关", () => {
  const merged = mergeDirectoryPrefs(JSON.stringify({ InfoPanel: true }), { previewPane: true });
  assert.deepEqual(JSON.parse(merged), { InfoPanel: true, PreviewPane: true });
});

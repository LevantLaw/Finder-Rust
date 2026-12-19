import { test } from "node:test";
import assert from "node:assert/strict";
import {
  allModulesHidden,
  buildFrequentFolders,
  DEFAULT_HOME_PREFS,
  filterInboxPaths,
  formatAddedTime,
  formatParentPath,
  parseHomePrefs,
  serializeHomePrefs,
  toggleHomeModule,
  withCollectionViewMode,
} from "../../src/features/home/home-model.ts";

test("parseHomePrefs 兼容 PascalCase 对象并归一化视图模式", () => {
  const raw = JSON.stringify({
    ShowStorage: false,
    ShowWorkspaces: true,
    ShowInbox: false,
    ShowCollections: true,
    CollectionViewMode: "GRID",
  });
  assert.deepEqual(parseHomePrefs(raw), {
    showStorage: false,
    showWorkspaces: true,
    showInbox: false,
    showCollections: true,
    collectionViewMode: "grid",
  });
});

test("parseHomePrefs 兼容早期数组格式，损坏输入回退默认值", () => {
  assert.deepEqual(parseHomePrefs(JSON.stringify(["storage", "collections"])), {
    showStorage: true,
    showWorkspaces: false,
    showInbox: false,
    showCollections: true,
    collectionViewMode: "list",
  });
  assert.deepEqual(parseHomePrefs(null), DEFAULT_HOME_PREFS);
  assert.deepEqual(parseHomePrefs("{oops"), DEFAULT_HOME_PREFS);
  assert.deepEqual(parseHomePrefs("42"), DEFAULT_HOME_PREFS);
});

test("serializeHomePrefs 写回对象字段且可原样读回", () => {
  const prefs = {
    showStorage: false,
    showWorkspaces: true,
    showInbox: false,
    showCollections: true,
    collectionViewMode: "grid" as const,
  };
  const raw = serializeHomePrefs(prefs);
  assert.deepEqual(JSON.parse(raw), {
    ShowStorage: false,
    ShowWorkspaces: true,
    ShowInbox: false,
    ShowCollections: true,
    CollectionViewMode: "grid",
  });
  assert.deepEqual(parseHomePrefs(raw), prefs);
});

test("toggleHomeModule 与全部隐藏判断", () => {
  let prefs = DEFAULT_HOME_PREFS;
  prefs = toggleHomeModule(prefs, "storage");
  prefs = toggleHomeModule(prefs, "workspaces");
  prefs = toggleHomeModule(prefs, "inbox");
  prefs = toggleHomeModule(prefs, "collections");
  assert.equal(allModulesHidden(prefs), true);
  assert.equal(allModulesHidden(DEFAULT_HOME_PREFS), false);
  assert.equal(withCollectionViewMode(prefs, "grid").collectionViewMode, "grid");
});

test("filterInboxPaths 区分下载目录与最近使用", () => {
  const paths = ["/Users/me/Downloads/a.pdf", "/Users/me/Downloads/Sub/b.zip", "/Users/me/Documents/c.txt"];
  assert.deepEqual(filterInboxPaths(paths, "all"), paths);
  assert.deepEqual(filterInboxPaths(paths, "downloads"), [
    "/Users/me/Downloads/a.pdf",
    "/Users/me/Downloads/Sub/b.zip",
  ]);
  assert.deepEqual(filterInboxPaths(paths, "edited"), ["/Users/me/Documents/c.txt"]);
});

test("formatParentPath 在家目录下显示 ~", () => {
  assert.equal(formatParentPath("/Users/me/Documents/a.txt", "/Users/me"), "~/Documents");
  assert.equal(formatParentPath("/Users/me/a.txt", "/Users/me"), "~");
  assert.equal(formatParentPath("/Volumes/Data/a.txt", "/Users/me"), "/Volumes/Data");
  assert.equal(formatParentPath("/a.txt", ""), "/");
});

test("buildFrequentFolders 去重、排除并限量", () => {
  const paths = buildFrequentFolders(
    [["/a", "/b", "/a"], ["/c", "/b", "/d"]],
    new Set(["/b"]),
    3,
  );
  assert.deepEqual(paths, ["/a", "/c", "/d"]);
});

test("formatAddedTime 输出相对时间", () => {
  const now = 1_800_000_000_000;
  assert.deepEqual(formatAddedTime(now - 10_000, now), { kind: "key", key: "ui.615", args: [] });
  assert.deepEqual(formatAddedTime(now - 5 * 60_000, now), { kind: "key", key: "ui.616", args: [5] });
  assert.deepEqual(formatAddedTime(now - 3 * 3_600_000, now), { kind: "key", key: "ui.617", args: [3] });
  assert.deepEqual(formatAddedTime(now - 2 * 86_400_000, now), { kind: "key", key: "ui.618", args: [2] });
  assert.equal(formatAddedTime(now - 30 * 86_400_000, now).kind, "text");
});

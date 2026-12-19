import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_SORT,
  entriesComparer,
  filterEntries,
  groupEntries,
  groupLabelKey,
  mergeSortedEntries,
  parseGlobalSettings,
  sortEntries,
  toggleDotVisibility,
  type SortSettings,
} from "../../src/features/file-list/sort.ts";
import type { FileEntry } from "../../src/lib/ipc.ts";

function entry(name: string, kind: "file" | "directory", size: number, modifiedMs: number): FileEntry {
  return {
    name,
    path: `/tmp/${name}`,
    kind,
    size,
    modifiedMs,
    createdMs: modifiedMs,
    accessedMs: modifiedMs,
    isHidden: false,
    icon: { variant: "fileType", key: "generic" },
  } as FileEntry;
}

const settings = (patch: Partial<SortSettings> = {}): SortSettings => ({ ...DEFAULT_SORT, ...patch });

test("sortEntries 默认名称升序、文件夹优先", () => {
  const items = [
    entry("b.txt", "file", 20, 100),
    entry("A.txt", "file", 30, 300),
    entry("zdir", "directory", 0, 50),
    entry("adir", "directory", 0, 400),
  ];
  assert.deepEqual(
    sortEntries(items, settings()).map((e) => e.name),
    ["adir", "zdir", "A.txt", "b.txt"],
  );
  assert.deepEqual(
    sortEntries(items, settings({ sortAscending: false })).map((e) => e.name),
    ["zdir", "adir", "b.txt", "A.txt"],
  );
});

test("sortEntries 文件夹/文件优先不受升降序影响，不区分大小写且不做自然排序", () => {
  const items = [entry("a10", "file", 0, 0), entry("A2", "file", 0, 0), entry("dir", "directory", 0, 0)];
  assert.deepEqual(
    sortEntries(items, settings({ sortField: "name", sortAscending: false })).map((e) => e.name),
    ["dir", "A2", "a10"],
  );
  assert.deepEqual(
    sortEntries(items, settings({ sortPriority: "files" })).map((e) => e.name),
    ["a10", "A2", "dir"],
  );
  assert.deepEqual(
    sortEntries(items, settings({ sortPriority: "none" })).map((e) => e.name),
    ["a10", "A2", "dir"],
  );
});

test("sortEntries 种类按扩展名排序，同名次按名称始终升序", () => {
  const items = [entry("z.pdf", "file", 0, 0), entry("a.txt", "file", 0, 0), entry("b.png", "file", 0, 0), entry("A.pdf", "file", 0, 0)];
  assert.deepEqual(
    sortEntries(items, settings({ sortField: "type", sortPriority: "none" })).map((e) => e.name),
    ["A.pdf", "z.pdf", "b.png", "a.txt"],
  );
  assert.deepEqual(
    sortEntries(items, settings({ sortField: "type", sortPriority: "none", sortAscending: false })).map((e) => e.name),
    ["a.txt", "b.png", "A.pdf", "z.pdf"],
  );
});

test("filterEntries 隐藏系统文件与点文件", () => {
  const items = [
    entry(".DS_Store", "file", 0, 0),
    entry("Thumbs.db", "file", 0, 0),
    entry(".hidden", "file", 0, 0),
    entry(".git", "directory", 0, 0),
    entry("keep.txt", "file", 0, 0),
  ];
  assert.deepEqual(
    filterEntries(items, { hideSystemFiles: true, hideDotFiles: true, hideDotFolders: true }).map((e) => e.name),
    ["keep.txt"],
  );
  assert.deepEqual(
    filterEntries(items, { hideSystemFiles: false, hideDotFiles: false, hideDotFolders: false }).map((e) => e.name),
    [".DS_Store", "Thumbs.db", ".hidden", ".git", "keep.txt"],
  );
});

test("groupEntries 按种类分组且文件夹优先决定组顺序", () => {
  const sorted = [
    entry("Docs", "directory", 0, 0),
    entry("a.pdf", "file", 0, 0),
    entry("b.png", "file", 0, 0),
    entry("c.unknown", "file", 0, 0),
  ];
  const groups = groupEntries(sorted, settings({ groupField: "type", sortPriority: "folders" }));
  assert.deepEqual(
    groups.map((g) => g.key),
    ["folder", "pdf", "image", "other"],
  );
  assert.equal(groupLabelKey("folder"), "ui.020");
  assert.equal(groupLabelKey("other"), "ui.401");
  const filesFirst = groupEntries(sorted, settings({ groupField: "type", sortPriority: "files" }));
  assert.deepEqual(
    filesFirst.map((g) => g.key),
    ["pdf", "image", "other", "folder"],
  );
});

test("groupEntries 按修改日期与大小分组，none 时返回单组", () => {
  const now = new Date(2026, 5, 15, 12, 0, 0);
  const today = new Date(2026, 5, 15, 9, 0, 0).getTime();
  const older = new Date(2020, 0, 1).getTime();
  const items = [entry("new.txt", "file", 0, today), entry("old.txt", "file", 2048, older)];
  assert.deepEqual(
    groupEntries(items, settings({ groupField: "modified" }), now).map((g) => g.key),
    ["today", "earlier"],
  );
  assert.deepEqual(
    groupEntries(items, settings({ groupField: "size" }), now).map((g) => g.key),
    ["<1mb", "empty"],
  );
  assert.deepEqual(
    groupEntries(items, settings({ groupField: "none" }), now).map((g) => g.key),
    [""],
  );
});

test("parseGlobalSettings 读取设置键并容错", () => {
  const values: Record<string, string> = {
    SortField: "Modified",
    SortAscending: "False",
    SortPriority: "Files",
    GroupField: "Size",
    HideSystemFiles: "false",
  };
  const parsed = parseGlobalSettings((key) => values[key] ?? null);
  assert.deepEqual(parsed.sort, {
    sortField: "modified",
    sortAscending: false,
    sortPriority: "files",
    groupField: "size",
  });
  assert.equal(parsed.hide.hideSystemFiles, false);
  assert.equal(parsed.hide.hideDotFiles, true);
  assert.deepEqual(parseGlobalSettings(() => "garbage").sort, DEFAULT_SORT);
});

test("mergeSortedEntries 线性合并两批已排序条目并保持稳定顺序", () => {
  const current = settings();
  const left = sortEntries([entry("b.txt", "file", 0, 0), entry("dir", "directory", 0, 0)], current);
  const right = sortEntries([entry("a.txt", "file", 0, 0), entry("c.txt", "file", 0, 0)], current);
  const merged = mergeSortedEntries(left, right, entriesComparer(current));
  assert.deepEqual(
    merged.map((item) => item.name),
    ["dir", "a.txt", "b.txt", "c.txt"],
  );
  assert.equal(merged.length, 4);
  assert.equal(mergeSortedEntries(left, [], entriesComparer(current)), left);
});

test("toggleDotVisibility 同时切换点文件与点文件夹", () => {
  const hidden = toggleDotVisibility({ hideSystemFiles: true, hideDotFiles: true, hideDotFolders: true });
  assert.deepEqual(hidden, { hideSystemFiles: true, hideDotFiles: false, hideDotFolders: false });
  const mixed = toggleDotVisibility({ hideSystemFiles: false, hideDotFiles: true, hideDotFolders: false });
  assert.deepEqual(mixed, { hideSystemFiles: false, hideDotFiles: false, hideDotFolders: false });
  assert.deepEqual(toggleDotVisibility(mixed), { hideSystemFiles: false, hideDotFiles: true, hideDotFolders: true });
});

test("toggleDotVisibility 结果可同时显示或隐藏点文件与点文件夹", () => {
  const items = [
    entry(".hidden", "file", 0, 0),
    entry(".git", "directory", 0, 0),
    entry("keep.txt", "file", 0, 0),
  ];
  const shown = toggleDotVisibility({ hideSystemFiles: true, hideDotFiles: true, hideDotFolders: true });
  assert.deepEqual(filterEntries(items, shown).map((e) => e.name), [".hidden", ".git", "keep.txt"]);
  const hidden = toggleDotVisibility(shown);
  assert.deepEqual(filterEntries(items, hidden).map((e) => e.name), ["keep.txt"]);
});

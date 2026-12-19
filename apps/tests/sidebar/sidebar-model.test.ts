import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addPin,
  clampWidth,
  cloudServiceFor,
  filterSidebarSnapshot,
  DEFAULT_FAVORITE_ORDER,
  DEFAULT_PREFS,
  folderName,
  insertFavoriteToken,
  insertFavoriteTokens,
  loadPrefs,
  mergeFavoriteOrder,
  moveFavoriteToken,
  movePin,
  MAX_WIDTH,
  parseFavoriteOrder,
  pinToken,
  removePin,
  serializeFavoriteOrder,
  serializePrefs,
  toggleSectionCollapsed,
} from "../../src/features/sidebar/sidebar-model.ts";

test("loadPrefs 对损坏输入回退默认值", () => {
  assert.deepEqual(loadPrefs(null), DEFAULT_PREFS);
  assert.deepEqual(loadPrefs("{oops"), DEFAULT_PREFS);
  assert.deepEqual(loadPrefs(JSON.stringify({ width: 9999, pins: ["/a", 42, "relative"] })), {
    width: MAX_WIDTH,
    collapsed: {},
    pins: ["/a"],
  });
});

test("偏好序列化后可原样读回", () => {
  const prefs = { width: 200, collapsed: { locations: true }, pins: ["/Users"] };
  assert.deepEqual(loadPrefs(serializePrefs(prefs)), prefs);
});

test("clampWidth 限制范围", () => {
  assert.equal(clampWidth(10), 150);
  assert.equal(clampWidth(240), 240);
  assert.equal(clampWidth(999), MAX_WIDTH);
  assert.equal(clampWidth(Number.NaN), DEFAULT_PREFS.width);
});

test("toggleSectionCollapsed 切换单个分组", () => {
  const first = toggleSectionCollapsed({}, "favorites");
  assert.equal(first.favorites, true);
  assert.equal(toggleSectionCollapsed(first, "favorites").favorites, false);
});

test("movePin 与增删固定目录", () => {
  assert.deepEqual(movePin(["/a", "/b", "/c"], 0, 2), ["/b", "/c", "/a"]);
  assert.deepEqual(movePin(["/a", "/b"], 5, 0), ["/a", "/b"]);
  assert.deepEqual(addPin(["/a"], "/b"), ["/a", "/b"]);
  assert.deepEqual(addPin(["/a"], "/a"), ["/a"]);
  assert.deepEqual(removePin(["/a", "/b"], "/a"), ["/b"]);
});

test("folderName 取最后一段路径", () => {
  assert.equal(folderName("/Users/me/Documents"), "Documents");
  assert.equal(folderName("/"), "/");
});

test("cloudServiceFor 根据路径和 label 识别云盘服务", () => {
  assert.equal(
    cloudServiceFor({
      label: "ui.760",
      path: "/Users/me/Library/Mobile Documents/com~apple~CloudDocs",
    }),
    "icloud",
  );
  assert.equal(
    cloudServiceFor({ label: "OneDrive", path: "/Users/me/Library/CloudStorage/OneDrive-Personal" }),
    "onedrive",
  );
  assert.equal(
    cloudServiceFor({
      label: "Google Drive",
      path: "/Users/me/Library/CloudStorage/GoogleDrive-me@example.com",
    }),
    "google-drive",
  );
  assert.equal(
    cloudServiceFor({ label: "Dropbox", path: "/Users/me/Library/CloudStorage/Dropbox" }),
    "dropbox",
  );
  assert.equal(
    cloudServiceFor({ label: "Box", path: "/Users/me/Library/CloudStorage/Box-Box" }),
    "cloud",
  );
});

test("filterSidebarSnapshot 隐藏 sidebar_show_* 为 false 的条目", () => {
  const snapshot = {
    sections: [
      { id: "favorites", items: [{ id: "workbench" }, { id: "trash" }, { id: "home" }] },
      { id: "locations", items: [{ id: "volume:/" }, { id: "network" }] },
    ],
  };
  const filtered = filterSidebarSnapshot(snapshot, { trash: true, "volume:/": true });
  assert.deepEqual(
    filtered.sections.map((section) => section.items.map((item) => item.id)),
    [["workbench", "home"], ["network"]],
  );
  assert.equal(filterSidebarSnapshot(snapshot, {}), snapshot);
});

test("parseFavoriteOrder 兼容逗号分隔格式并补齐内置项", () => {
  assert.deepEqual(parseFavoriteOrder(null), DEFAULT_FAVORITE_ORDER);
  const parsed = parseFavoriteOrder("pin:/Users/me/Work, downloads, trash, pin:/Users/me/Work, bogus");
  assert.equal(parsed[0], "pin:/Users/me/Work");
  assert.equal(parsed[1], "downloads");
  assert.equal(parsed[2], "trash");
  for (const id of DEFAULT_FAVORITE_ORDER) assert.ok(parsed.includes(id));
  assert.equal(serializeFavoriteOrder(parsed), parsed.join(","));
});

test("mergeFavoriteOrder 保留顺序、清理失效 pin 并追加新 pin", () => {
  const merged = mergeFavoriteOrder(
    ["pin:/old", "downloads", "pin:/a", "trash"],
    ["/a", "/b"],
  );
  assert.deepEqual(merged.slice(0, 3), ["downloads", "pin:/a", "trash"]);
  assert.ok(!merged.includes("pin:/old"));
  assert.equal(merged[merged.length - 1], "pin:/b");
});

test("moveFavoriteToken 与 insertFavoriteToken 调整顺序", () => {
  const order = ["trash", "home", "pin:/a"];
  assert.deepEqual(moveFavoriteToken(order, "trash", "home", true), ["home", "trash", "pin:/a"]);
  assert.deepEqual(moveFavoriteToken(order, "pin:/a", "home", false), ["trash", "pin:/a", "home"]);
  assert.deepEqual(moveFavoriteToken(order, "trash", "trash", true), order);
  assert.deepEqual(insertFavoriteToken(order, pinToken("/b"), "home", false), ["trash", "pin:/b", "home", "pin:/a"]);
  assert.deepEqual(insertFavoriteToken(order, pinToken("/b")), ["trash", "home", "pin:/a", "pin:/b"]);
});

test("insertFavoriteTokens 多选按顺序插入", () => {
  const order = ["trash", "home", "pin:/a"];
  assert.deepEqual(insertFavoriteTokens(order, ["pin:/b", "pin:/c"], "home", false), [
    "trash",
    "pin:/b",
    "pin:/c",
    "home",
    "pin:/a",
  ]);
  assert.deepEqual(insertFavoriteTokens(order, ["pin:/b", "pin:/c"], "home", true), [
    "trash",
    "home",
    "pin:/b",
    "pin:/c",
    "pin:/a",
  ]);
  assert.deepEqual(insertFavoriteTokens(order, ["pin:/b", "pin:/c"]), [
    "trash",
    "home",
    "pin:/a",
    "pin:/b",
    "pin:/c",
  ]);
});

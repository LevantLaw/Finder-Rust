import { test } from "node:test";
import assert from "node:assert/strict";
import { addRecent, buildSuggestions } from "../../src/features/toolbar/omnibox.ts";

const sources = {
  recent: ["/Users/me/Downloads", "/Users/me/Documents"],
  pins: ["/Users/me/Work"],
  commands: [{ label: "打开设置", value: "command:settings" }],
};

test("addRecent 去重并保留最新在前", () => {
  assert.deepEqual(addRecent(["/a", "/b"], "/b"), ["/b", "/a"]);
  assert.deepEqual(addRecent(["/a", "/b", "/c"], "/d", 2), ["/d", "/a"]);
});

test("buildSuggestions 按固定、最近、命令分组匹配", () => {
  const all = buildSuggestions("", sources);
  assert.deepEqual(
    all.map((s) => s.kind),
    ["pin", "recent", "recent", "command"],
  );
});

test("buildSuggestions 按子串过滤并追加搜索入口", () => {
  const result = buildSuggestions("doc", sources);
  assert.deepEqual(
    result.map((s) => `${s.kind}:${s.value}`),
    ["recent:/Users/me/Documents", "search:doc"],
  );
});

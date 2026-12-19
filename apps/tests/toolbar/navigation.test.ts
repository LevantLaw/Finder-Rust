import { test } from "node:test";
import assert from "node:assert/strict";
import {
  canGoBack,
  canGoForward,
  currentEntry,
  EMPTY_HISTORY,
  goBack,
  goForward,
  pushHistory,
} from "../../src/features/toolbar/navigation.ts";

test("pushHistory 去重连续相同路径", () => {
  const h1 = pushHistory(EMPTY_HISTORY, "/a");
  assert.equal(pushHistory(h1, "/a"), h1);
  assert.deepEqual(pushHistory(h1, "/b"), { entries: ["/a", "/b"], index: 1 });
});

test("后退与前进移动指针，不删记录", () => {
  let h = pushHistory(pushHistory(pushHistory(EMPTY_HISTORY, "/a"), "/b"), "/c");
  h = goBack(h);
  assert.equal(currentEntry(h), "/b");
  assert.equal(canGoBack(h), true);
  assert.equal(canGoForward(h), true);
  h = goForward(h);
  assert.equal(currentEntry(h), "/c");
  assert.equal(goForward(h), h);
});

test("后退后导航会丢弃前进记录", () => {
  let h = pushHistory(pushHistory(EMPTY_HISTORY, "/a"), "/b");
  h = goBack(h);
  h = pushHistory(h, "/c");
  assert.deepEqual(h, { entries: ["/a", "/c"], index: 1 });
  assert.equal(canGoForward(h), false);
});

test("空历史不能后退或前进", () => {
  assert.equal(canGoBack(EMPTY_HISTORY), false);
  assert.equal(canGoForward(EMPTY_HISTORY), false);
  assert.equal(goBack(EMPTY_HISTORY), EMPTY_HISTORY);
});

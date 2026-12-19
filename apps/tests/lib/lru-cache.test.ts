import { test } from "node:test";
import assert from "node:assert/strict";
import { LruCache } from "../../src/lib/lru-cache.ts";
import { appIconSrc } from "../../src/lib/icon-data-url.ts";

test("LruCache 按条目上限淘汰最久未使用的项", () => {
  const cache = new LruCache<string, number>(2);
  cache.set("a", 1);
  cache.set("b", 2);
  assert.equal(cache.get("a"), 1);
  cache.set("c", 3);
  assert.equal(cache.has("a"), true);
  assert.equal(cache.has("b"), false);
  assert.equal(cache.has("c"), true);
  assert.equal(cache.size, 2);
});

test("LruCache 按权重上限淘汰并正确累计权重", () => {
  const cache = new LruCache<string, string>(10, 5);
  cache.set("a", "123", 3);
  cache.set("b", "456", 3);
  assert.equal(cache.has("a"), false);
  assert.equal(cache.get("b"), "456");
  assert.equal(cache.weight, 3);
  cache.delete("b");
  assert.equal(cache.weight, 0);
  assert.equal(cache.size, 0);
});

test("appIconSrc 生成 data URL 并复用相同内容", () => {
  assert.equal(appIconSrc(null), undefined);
  assert.equal(appIconSrc(""), undefined);
  const first = appIconSrc("QUJD");
  assert.equal(first, "data:image/png;base64,QUJD");
  assert.equal(appIconSrc("QUJD"), first);
});

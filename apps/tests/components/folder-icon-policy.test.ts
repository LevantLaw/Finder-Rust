import { test } from "node:test";
import assert from "node:assert/strict";
import {
  folderCoverCacheKey,
  folderCoverLookupKey,
  folderThumbCacheKey,
  isNativeFolderPath,
  resolveFolderIconSource,
  shouldUseNativeFolderIcon,
} from "../../src/components/icon/folder-icon-policy.ts";

test("目录条目走原生文件夹图标，.app 与文件不走", () => {
  assert.equal(shouldUseNativeFolderIcon({ kind: "directory", path: "/Users/a/Photos" }), true);
  assert.equal(shouldUseNativeFolderIcon({ kind: "directory", path: "/Applications/Safari.app" }), false);
  assert.equal(shouldUseNativeFolderIcon({ kind: "directory", path: "/Applications/Foo.APP" }), false);
  assert.equal(shouldUseNativeFolderIcon({ kind: "file", path: "/Users/a/photo.jpg" }), false);
  assert.equal(isNativeFolderPath(""), false);
});

test("照片封面缓存键按目录、修改时间与尺寸区分", () => {
  assert.notEqual(folderCoverCacheKey("/a", 1, 16), folderCoverCacheKey("/a", 2, 16));
  assert.notEqual(folderCoverCacheKey("/a", 1, 16), folderCoverCacheKey("/a", 1, 64));
  assert.equal(folderCoverLookupKey("/a", 1), folderCoverLookupKey("/a", 1));
  assert.notEqual(folderCoverLookupKey("/a", 1), folderCoverLookupKey("/a", 2));
  assert.notEqual(folderThumbCacheKey("/p.jpg", "2024-01-01", 16), folderThumbCacheKey("/p.jpg", "2024-02-01", 16));
  assert.notEqual(folderThumbCacheKey("/p.jpg", "2024-01-01", 16), folderThumbCacheKey("/p.jpg", "2024-01-01", 64));
});

test("封面开启且命中时优先封面，否则原生图标，最后回退 SVG", () => {
  const base = { coverUrl: "/cover.png", nativeUrl: "/native.png" };
  assert.equal(resolveFolderIconSource({ ...base, coversEnabled: true }), "cover");
  assert.equal(resolveFolderIconSource({ ...base, coversEnabled: false }), "native");
  assert.equal(resolveFolderIconSource({ coversEnabled: true, coverUrl: null, nativeUrl: "/native.png" }), "native");
  assert.equal(resolveFolderIconSource({ coversEnabled: true, coverUrl: undefined, nativeUrl: undefined }), "fallback");
  assert.equal(resolveFolderIconSource({ coversEnabled: false, coverUrl: null, nativeUrl: null }), "fallback");
});

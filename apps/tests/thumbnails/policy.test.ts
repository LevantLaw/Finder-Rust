import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_THUMBNAIL_SETTINGS,
  shouldShowThumbnail,
  resolveThumbnailPixelSize,
  thumbnailCategory,
  thumbnailPixelSize,
  thumbnailSettingKey,
  type ThumbnailEntry,
  type ThumbnailSettings,
} from "../../src/features/thumbnails/thumbnail-policy.ts";

function entry(kind: string, key: string, variant = "fileType"): ThumbnailEntry {
  return { kind, icon: { variant, key } };
}

function settings(patch: Partial<ThumbnailSettings> = {}): ThumbnailSettings {
  return { ...DEFAULT_THUMBNAIL_SETTINGS, ...patch };
}

test("文件类型键映射到设置页的分类开关", () => {
  assert.equal(thumbnailCategory(entry("file", "image")), "image");
  assert.equal(thumbnailCategory(entry("file", "video")), "video");
  assert.equal(thumbnailCategory(entry("file", "audio")), "audio");
  assert.equal(thumbnailCategory(entry("file", "pdf")), "pdf");
  assert.equal(thumbnailCategory(entry("file", "doc")), "office");
  assert.equal(thumbnailCategory(entry("file", "sheet")), "office");
  assert.equal(thumbnailCategory(entry("file", "slide")), "office");
  assert.equal(thumbnailCategory(entry("file", "text")), "text");
  assert.equal(thumbnailCategory(entry("file", "markdown")), "text");
  assert.equal(thumbnailCategory(entry("file", "archive")), null);
  assert.equal(thumbnailCategory(entry("directory", "folder")), null);
  assert.equal(thumbnailCategory(entry("file", "image", "thumbnail")), null);
  assert.equal(thumbnailSettingKey("image"), "document_thumbnails_image");
});

test("总开关关闭时所有类型都不显示缩略图", () => {
  const off = settings({ document_thumbnails: false });
  for (const key of ["image", "video", "audio", "pdf", "doc", "text"]) {
    assert.equal(shouldShowThumbnail(entry("file", key), off), false, key);
  }
});

test("分类开关只影响对应类型", () => {
  const onlyImages = settings({
    document_thumbnails_image: true,
    document_thumbnails_video: false,
    document_thumbnails_audio: false,
  });
  assert.equal(shouldShowThumbnail(entry("file", "image"), onlyImages), true);
  assert.equal(shouldShowThumbnail(entry("file", "video"), onlyImages), false);
  assert.equal(shouldShowThumbnail(entry("file", "audio"), onlyImages), false);
  assert.equal(shouldShowThumbnail(entry("directory", "image"), onlyImages), false);
});


test("缩略图请求尺寸按 CSS 尺寸与 DPR 计算，至少 2x，上限 2048", () => {
  assert.equal(thumbnailPixelSize(44, 1), 88);
  assert.equal(thumbnailPixelSize(44, 2), 88);
  assert.equal(thumbnailPixelSize(44, 3), 132);
  assert.equal(thumbnailPixelSize(56, 2), 112);
  assert.equal(thumbnailPixelSize(16, 2), 32);
  assert.equal(thumbnailPixelSize(1500, 2), 2048);
  assert.equal(thumbnailPixelSize(44, 0), 88);
  assert.equal(thumbnailPixelSize(0, 2), 2);
  assert.equal(thumbnailPixelSize(44.2, 2), 89);
});

test("resolveThumbnailPixelSize 兼顾调用方最小像素尺寸与上限", () => {
  assert.equal(resolveThumbnailPixelSize(96, { devicePixelRatio: 2, minPixelSize: 2048 }), 2048);
  assert.equal(resolveThumbnailPixelSize(56, { devicePixelRatio: 2, minPixelSize: 256 }), 256);
  assert.equal(resolveThumbnailPixelSize(44, { devicePixelRatio: 2 }), 88);
  assert.equal(resolveThumbnailPixelSize(1500, { devicePixelRatio: 2, minPixelSize: 4096 }), 2048);
});

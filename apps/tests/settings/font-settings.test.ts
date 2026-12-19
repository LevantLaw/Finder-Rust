import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  DEFAULT_FONT_SIZE_TIER,
  FONT_FAMILIES,
  FONT_FAMILY_OPTIONS,
  FONT_SIZE_TIERS,
  migrateFontSizeTier,
  parseFontSizeTier,
} from "../../src/features/settings/font-settings.ts";

test("字号固定为 4 档，默认标准档", () => {
  assert.deepEqual([...FONT_SIZE_TIERS], ["small", "standard", "large", "xlarge"]);
  assert.equal(DEFAULT_FONT_SIZE_TIER, "standard");
  assert.equal(parseFontSizeTier(" standard "), "standard");
  assert.equal(parseFontSizeTier("xlarge"), "xlarge");
  assert.equal(parseFontSizeTier("huge"), undefined);
  assert.equal(parseFontSizeTier(null), undefined);
});

test("原有 pt 数值和预设迁移到新档位", () => {
  assert.equal(migrateFontSizeTier("10", null), "small");
  assert.equal(migrateFontSizeTier("12", null), "small");
  assert.equal(migrateFontSizeTier("13", null), "standard");
  assert.equal(migrateFontSizeTier("14", null), "standard");
  assert.equal(migrateFontSizeTier("15", null), "large");
  assert.equal(migrateFontSizeTier("16", null), "large");
  assert.equal(migrateFontSizeTier("20", null), "xlarge");
  assert.equal(migrateFontSizeTier(null, "small"), "small");
  assert.equal(migrateFontSizeTier(null, "standard"), "standard");
  assert.equal(migrateFontSizeTier(null, "large"), "large");
  assert.equal(migrateFontSizeTier("13", "large"), "standard");
  assert.equal(migrateFontSizeTier("abc", "nope"), undefined);
  assert.equal(migrateFontSizeTier(null, null), undefined);
});

test("可选字体限定为 macOS 自带的 4 款", () => {
  assert.equal(FONT_FAMILY_OPTIONS.length, 4);
  assert.deepEqual(FONT_FAMILY_OPTIONS.map((option) => option.value), [
    "system",
    "pingfang-sc",
    "songti-sc",
    "kaiti-sc",
  ]);
  for (const option of FONT_FAMILY_OPTIONS) {
    assert.ok(FONT_FAMILIES[option.value]);
  }
});

test("base.css 的四档字号变量覆盖所有文字，且不存在散落的 px 字号", () => {
  const css = readFileSync(new URL("../../src/styles/base.css", import.meta.url), "utf8");
  for (const tier of FONT_SIZE_TIERS) {
    if (tier === "standard") continue;
    assert.match(css, new RegExp(`:root\\[data-font-size="${tier}"\\]`));
  }
  for (const variable of ["caption", "secondary", "body", "title"]) {
    assert.match(css, new RegExp(`--font-size-${variable}: \\d+px;`));
  }
  assert.doesNotMatch(css, /font-size:\s*\d+px/);
  assert.doesNotMatch(css, /font-size:\s*calc\(/);
  assert.doesNotMatch(css, /\bfont:\s*\d/);
  assert.match(css, /:root\s*\{[\s\S]*?--font-size-body: 13px;/);
});

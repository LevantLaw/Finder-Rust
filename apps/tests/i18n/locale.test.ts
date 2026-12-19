import { test } from "node:test";
import assert from "node:assert/strict";
import { resolveLanguage, sortLocales, translate, type LocaleFile } from "../../src/i18n/locale.ts";

const locales: LocaleFile[] = [
  { id: "zh-CN", nativeName: "简体中文", culture: "zh-CN", order: 0, strings: { a: "甲", onlyZh: "仅中文", num: "共 {0} 项" } },
  { id: "zh-Hant", nativeName: "繁體中文", culture: "zh-Hant", order: 1, fallback: "zh-CN", aliases: ["zh-TW"], strings: { a: "甲（繁）" } },
  { id: "en", nativeName: "English", culture: "en-US", order: 2, fallback: "zh-CN", strings: { a: "A", num: "{0} items" } },
  { id: "fr", nativeName: "Français", culture: "fr-FR", order: 3, fallback: "en", strings: { a: "A (fr)" } },
];

test("resolveLanguage 支持 system、culture、别名与父语言", () => {
  assert.equal(resolveLanguage(null, locales, "fr-FR"), "fr");
  assert.equal(resolveLanguage("system", locales, "en-US"), "en");
  assert.equal(resolveLanguage("zh-HK", locales), "zh-Hant");
  assert.equal(resolveLanguage("zh-TW", locales), "zh-Hant");
  assert.equal(resolveLanguage("en-US", locales), "en");
  assert.equal(resolveLanguage("zh", locales), "zh-CN");
  assert.equal(resolveLanguage("de-DE", locales), "zh-CN");
  assert.equal(resolveLanguage("", locales, ""), "zh-CN");
});

test("translate 按 fallback 链查找并替换占位符", () => {
  assert.equal(translate(locales, "zh-Hant", "onlyZh"), "仅中文");
  assert.equal(translate(locales, "fr", "onlyZh"), "仅中文");
  assert.equal(translate(locales, "fr", "num", [3]), "3 items");
  assert.equal(translate(locales, "zh-CN", "num", [5]), "共 5 项");
  assert.equal(translate(locales, "en", "missing.key"), "missing.key");
});

test("sortLocales 按 order 与 id 排序", () => {
  const shuffled = [locales[2]!, locales[0]!, locales[3]!, locales[1]!];
  assert.deepEqual(sortLocales(shuffled).map((l) => l.id), ["zh-CN", "zh-Hant", "en", "fr"]);
});

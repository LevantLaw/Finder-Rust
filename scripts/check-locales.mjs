// 校验 language/*.json：文件名与 id 一致、四种语言 key 完全一致、占位符一致、literalKeys 有效。
import { readFileSync, readdirSync } from "node:fs";
import { join, basename } from "node:path";

const dir = join(process.cwd(), "language");
const files = readdirSync(dir).filter((f) => f.endsWith(".json")).sort();
const errors = [];
const placeholders = (text) => [...text.matchAll(/\{(\d+)\}/g)].map((m) => m[1]).sort().join(",");
const locales = new Map();

for (const file of files) {
  const id = basename(file, ".json");
  let data;
  try {
    data = JSON.parse(readFileSync(join(dir, file), "utf8"));
  } catch (err) {
    errors.push(`${file}: JSON 解析失败: ${err.message}`);
    continue;
  }
  if (data.id !== id) errors.push(`${file}: id 为 ${data.id}，与文件名不一致`);
  if (!data.nativeName || !data.culture || typeof data.order !== "number") {
    errors.push(`${file}: 缺少 nativeName / culture / order`);
  }
  if (!data.strings || typeof data.strings !== "object") {
    errors.push(`${file}: 缺少 strings`);
    continue;
  }
  for (const [key, value] of Object.entries(data.strings)) {
    if (typeof value !== "string") errors.push(`${file}: ${key} 不是字符串`);
  }
  for (const key of data.literalKeys ?? []) {
    if (!(key in data.strings)) errors.push(`${file}: literalKeys 中的 ${key} 不在 strings 里`);
  }
  locales.set(id, data);
}

const reference = "zh-CN";
const ref = locales.get(reference);
if (!ref) {
  errors.push(`缺少基准语言 ${reference}.json`);
} else {
  for (const [id, data] of locales) {
    if (id === reference) continue;
    for (const key of Object.keys(ref.strings)) {
      if (!(key in data.strings)) {
        errors.push(`${id}: 缺少 key ${key}`);
      } else if (placeholders(ref.strings[key]) !== placeholders(data.strings[key])) {
        errors.push(`${id}: ${key} 占位符不一致`);
      }
    }
    for (const key of Object.keys(data.strings)) {
      if (!(key in ref.strings)) errors.push(`${id}: 多出 key ${key}`);
    }
  }
}

const seenAliases = new Map();
for (const [id, data] of locales) {
  for (const alias of data.aliases ?? []) {
    if (seenAliases.has(alias)) errors.push(`别名 ${alias} 同时出现在 ${seenAliases.get(alias)} 和 ${id}`);
    seenAliases.set(alias, id);
  }
}

if (errors.length > 0) {
  console.error(`本地化校验失败（${errors.length} 处）：`);
  for (const line of errors.slice(0, 50)) console.error(`  - ${line}`);
  process.exit(1);
}
console.log(`本地化校验通过：${locales.size} 种语言，${Object.keys(ref.strings).length} 个 key`);

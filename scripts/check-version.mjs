#!/usr/bin/env node
// 检查项目各处声明的版本号是否一致。只用 Node 标准库，可直接 `node scripts/check-version.mjs`。
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const read = (path) => readFileSync(join(root, path), "utf8");

function cargoWorkspaceVersion() {
  let section = "";
  for (const raw of read("Cargo.toml").split("\n")) {
    const line = raw.trim();
    const header = line.match(/^\[([^\]]+)\]$/);
    if (header) {
      section = header[1];
      continue;
    }
    if (section !== "workspace.package") continue;
    const match = line.match(/^version\s*=\s*"([^"]+)"/);
    if (match) return match[1];
  }
  return null;
}

function pyprojectVersion() {
  let section = "";
  for (const raw of read("scripts/pyproject.toml").split("\n")) {
    const line = raw.trim();
    const header = line.match(/^\[([^\]]+)\]$/);
    if (header) {
      section = header[1];
      continue;
    }
    if (section !== "project") continue;
    const match = line.match(/^version\s*=\s*"([^"]+)"/);
    if (match) return match[1];
  }
  return null;
}

const versions = new Map([
  ["Cargo.toml [workspace.package]", cargoWorkspaceVersion()],
  ["apps/package.json", JSON.parse(read("apps/package.json")).version],
  ["apps/src-tauri/tauri.conf.json", JSON.parse(read("apps/src-tauri/tauri.conf.json")).version],
  ["scripts/pyproject.toml", pyprojectVersion()],
]);

for (const name of readdirSync(join(root, "apps/src-tauri"))) {
  if (!/^tauri\..+\.conf\.json$/.test(name)) continue;
  const config = JSON.parse(read(`apps/src-tauri/${name}`));
  if (config.version !== undefined) versions.set(`apps/src-tauri/${name}`, config.version);
}

const expected = versions.get("Cargo.toml [workspace.package]");
const errors = [];
if (!expected) errors.push("Cargo.toml 缺少 [workspace.package].version");
for (const [name, version] of versions) {
  if (!version) errors.push(`${name} 缺少 version`);
  else if (version !== expected) errors.push(`${name} 版本 ${version} 与 Cargo.toml 的 ${expected} 不一致`);
}

if (errors.length > 0) {
  console.error("版本检查未通过：");
  for (const error of errors) console.error(`  - ${error}`);
  process.exit(1);
}
console.log(`版本检查通过：${expected}`);

#!/usr/bin/env node
// 检查依赖方向规则。只用 Node 标准库，可直接 `node scripts/check-deps.mjs`。
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const errors = [];
const rel = (p) => relative(root, p).split(sep).join("/");

const CRATE_NAMES = {
  contracts: "contracts",
  icons: "icons",
  "fs-core": "fs_core",
};

function walk(dir, exts, out = []) {
  if (!existsSync(dir)) return out;
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    if (statSync(full).isDirectory()) {
      if (name === "node_modules" || name === "target" || name === "gen") continue;
      walk(full, exts, out);
    } else if (exts.some((ext) => name.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

/** 读取 Cargo.toml 中 [dependencies] / [build-dependencies] 里指向 workspace crate 的依赖名。 */
function pathDeps(cargoToml) {
  const deps = new Set();
  let section = "";
  for (const raw of readFileSync(cargoToml, "utf8").split("\n")) {
    const line = raw.trim();
    const header = line.match(/^\[([^\]]+)\]$/);
    if (header) {
      section = header[1];
      continue;
    }
    if (section !== "dependencies" && section !== "build-dependencies") continue;
    const match = line.match(/^([A-Za-z0-9_-]+)\s*(?:\.workspace\s*=\s*true|=.*path\s*=)/);
    if (match && CRATE_NAMES[match[1]]) deps.add(match[1]);
  }
  return deps;
}

const contractsDir = join(root, "src/contracts");
const contractsToml = join(contractsDir, "Cargo.toml");
if (pathDeps(contractsToml).size > 0) {
  errors.push("src/contracts 不能依赖其他 workspace crate");
}

for (const crate of readdirSync(join(root, "src"))) {
  const dir = join(root, "src", crate);
  // app-services 是应用服务层，负责组合各领域 crate，不受“只能经 contracts 交互”约束。
  if (crate === "contracts" || crate === "app-services" || !existsSync(join(dir, "Cargo.toml"))) continue;
  for (const dep of pathDeps(join(dir, "Cargo.toml"))) {
    if (dep !== "contracts") {
      errors.push(`src/${crate} 不能直接依赖 ${dep}，只能经 contracts 交互`);
    }
  }
  for (const file of walk(dir, [".rs"])) {
    const source = readFileSync(file, "utf8");
    for (const [pkg, snake] of Object.entries(CRATE_NAMES)) {
      if (pkg === crate) continue;
      if (new RegExp(`\\b${snake}::`).test(source) && pkg !== "contracts") {
        errors.push(`${rel(file)} 直接引用了 ${pkg}，只能经 contracts 交互`);
      }
    }
  }
}

if (errors.length > 0) {
  console.error("依赖方向检查未通过：");
  for (const err of errors) console.error(`  - ${err}`);
  process.exit(1);
}
console.log("依赖方向检查通过");

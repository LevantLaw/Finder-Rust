# 发布与版本管理

本文记录 Finder-Rust 的版本约定、发版前需要同步修改的位置，以及本地构建与 GitHub Releases 发布流程。

## 版本约定

项目使用 [Semantic Versioning](https://semver.org/lang/zh-CN/)：版本号格式为 `MAJOR.MINOR.PATCH`。

- `MAJOR`：不兼容的接口、数据格式或用户可见行为变更。
- `MINOR`：向后兼容的新功能。
- `PATCH`：向后兼容的缺陷修复、文案或构建调整。

当前版本为 `1.0.0`。所有对外发布版本都必须同时更新下面几处版本号，并运行 `node scripts/check-version.mjs` 校验一致。

| 文件 | 字段 | 说明 |
| --- | --- | --- |
| `Cargo.toml` | `[workspace.package].version` | Rust workspace 版本来源，所有 crate 通过 `version.workspace = true` 继承 |
| `apps/package.json` | `version` | 前端包版本 |
| `apps/src-tauri/tauri.conf.json` | `version` | Tauri 应用与安装包版本 |
| `scripts/pyproject.toml` | `[project].version` | Python 构建与检查工具包版本 |

`Cargo.lock` 中各 workspace 成员记录的版本会由 Cargo 在运行 `cargo check` 或 `cargo build` 时自动更新，不需要手工修改。

## 发版时更新 CHANGELOG

`CHANGELOG.md` 采用 Keep a Changelog 格式，顶部始终保留 `## [Unreleased]`。

1. 确认 `Unreleased` 下的改动已经按 `Added`、`Changed`、`Removed`、`Fixed`、`Security` 等分类整理，没有遗漏。
2. 发布当天在 `Unreleased` 下方新增 `## [x.y.z] - YYYY-MM-DD` 标题，把本轮条目移入该版本；`Unreleased` 留空供下一轮使用。
3. 把四处版本号同步改为 `x.y.z`，运行 `node scripts/check-version.mjs`，再运行 `cargo check --workspace --offline` 刷新 `Cargo.lock`。
4. 运行验证命令：`cargo check --workspace --offline`、`cargo test --offline --workspace`、`cd apps && pnpm check && pnpm test && pnpm build`、`node scripts/check-locales.mjs`、`node scripts/check-deps.mjs`、`python3 -m unittest discover -s scripts/tests -t scripts`。
5. 确认无误后再提交并打版本标签；当前工作流不自动执行 git commit 或发布。

## 本地构建流程

发布构建需要 macOS、Xcode 命令行工具（`swiftc`、`codesign`、`hdiutil`）、Rust 工具链与 pnpm。前端依赖先用 `pnpm install --frozen-lockfile` 安装。

1. 构建前端：`cd apps && pnpm build`，产物写入 `apps/dist`。
2. 编译 Rust release 二进制：在仓库根目录运行 `cargo build --release --offline -p finder-rust`，产物位于 `target/release/finder-rust`。
3. 构建 Swift 桥接程序：`scripts/finder_rust_tools/bundle.py` 会调用 `swiftc` 把 `bridges/macos/{ShellBridge,DeliveryMenuBar}.swift` 编译到 `apps/src-tauri/resources/bridges/`。
4. 打包 `.app`：在 `apps` 目录运行 `cargo tauri build --bundles app -- --offline`；也可以运行 `python3 scripts/run.py release build` 一次完成桥接程序编译与 Tauri 打包。产物位于 `target/release/bundle/macos/Finder-Rust.app`。
5. 生成 DMG：运行 `python3 scripts/run.py release create-dmg <Finder-Rust.app> <输出路径.dmg>`，或直接使用 `hdiutil create` 创建包含 `.app` 与 `/Applications` 符号链接的磁盘映像。

## 签名与发布

本地构建默认使用 ad-hoc 签名（`apps/src-tauri/tauri.conf.json` 中 `signingIdentity` 为 `-`），并启用 macOS Hardened Runtime 与 `apps/src-tauri/Entitlements.plist`。可以用 `codesign --verify --deep --strict Finder-Rust.app` 检查签名。

GitHub Releases 发布流程：

1. 按上面的流程在本地构建 `.app` 与 `.dmg`。
2. 在 GitHub 仓库创建版本标签（例如 `v1.0.0`），并撰写对应的 Release 说明。
3. 把 `Finder-Rust.app` 压缩包或 `Finder-Rust-<version>-macos-arm64.dmg` 上传到该 Release。
4. 用户从 GitHub Releases 页面下载并安装。应用内不连接外部更新服务，用户直接从 GitHub Releases 下载新版本。

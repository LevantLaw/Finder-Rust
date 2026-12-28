# 发布与版本管理

本文记录 Finder-Rust 的版本约定、发版前需要同步修改的位置，以及本地构建与 GitHub Releases 发布流程。

## 版本约定

版本号格式为 `X.Y.Z`，从左到右对应 `MAJOR.MINOR.PATCH`。项目的做法是逐位小幅递进，日常发布只改最后一位 `Z`，不做跨度很大的版本跃升。

| 位 | 什么时候升 | 举例 |
| --- | --- | --- |
| `X`（MAJOR） | 不兼容的接口、数据格式或用户可见行为变更 | 数据存储格式不兼容旧版 |
| `Y`（MINOR） | 成规模的大版本，包含一批跨模块的新能力或整体结构调整 | 整体重构、大批新功能一起发布 |
| `Z`（PATCH） | 日常发布：缺陷修复、文案调整、新图标、单个小功能等向后兼容的改动 | `2.5.3` → `2.5.4` |

大多数改动只升 `Z`。新增几个图标、增加一个开关、改一处交互都属于 `Z`，不要因为「算新功能」就升 `Y`，更不要从 `2.5` 直接跳到 `2.6`；只有像上面第二行那样成规模的一批改动才升 `Y`。这样每个版本之间的差异小、升级风险低，用户也能从版本号看出改动规模。

项目历史上沿用 [Semantic Versioning](https://semver.org/lang/zh-CN/) 的叫法，上面这张表就是它在实际发布中的具体口径。

当前版本为 `2.5.5`。所有对外发布版本都必须同时更新下面两处版本号，并运行 `node scripts/check-version.mjs` 校验一致。

打包配置使用本机证书 `FinderRust Local Signing` 签名；在没有该证书的机器上打包时，需要把 `app/Cargo.toml` 里的 `signing-identity` 改成自己的证书名，或改回 `-` 使用临时签名。

| 文件 | 字段 | 说明 |
| --- | --- | --- |
| `Cargo.toml` | `[workspace.package].version` | Rust workspace 版本来源，所有 crate 通过 `version.workspace = true` 继承 |
| `scripts/pyproject.toml` | `[project].version` | Python 构建与检查工具包版本 |

`Cargo.lock` 中各 workspace 成员记录的版本会由 Cargo 在运行 `cargo check` 或 `cargo build` 时自动更新，不需要手工修改。

## 发版时更新 CHANGELOG

`CHANGELOG.md` 采用 Keep a Changelog 格式，顶部始终保留 `## [Unreleased]`。

1. 确认 `Unreleased` 下的改动已经按 `Added`、`Changed`、`Removed`、`Fixed`、`Security` 等分类整理，没有遗漏。
2. 发布当天在 `Unreleased` 下方新增 `## [x.y.z] - YYYY-MM-DD` 标题，把本轮条目移入该版本；`Unreleased` 留空供下一轮使用。
3. 把两处版本号同步改为 `x.y.z`，运行 `node scripts/check-version.mjs`，再运行 `cargo check --workspace --offline` 刷新 `Cargo.lock`。
4. 运行验证命令：`cargo check --workspace --offline`、`cargo test --offline --workspace`、`node scripts/check-deps.mjs`、`node scripts/check-version.mjs`、`python3 -m unittest discover -s scripts/tests -t scripts`。
5. 确认无误后再提交并打版本标签；当前工作流不自动执行 git commit 或发布。

## 本地构建流程

发布构建需要 macOS、Xcode 命令行工具（`swiftc`、`codesign`、`hdiutil`）与 Rust 工具链。打包工具 cargo-packager 只需安装一次：

```sh
cargo install cargo-packager --locked
```

1. 在仓库根目录运行 `cargo packager --release -p finder-desktop --formats app,dmg`。cargo-packager 会先执行 `app/Cargo.toml` 中 `before-packaging-command` 配置的命令，编译 `bridges/macos/{ShellBridge,DeliveryMenuBar}.swift` 到 `app/resources/bridges/` 并构建 `target/release/finder-desktop`，然后生成应用包与磁盘映像。
2. 也可以先运行 `python3 scripts/run.py release build` 只做桥接程序编译与 release 二进制构建（产物位于 `target/release/finder-desktop`），再运行 `cargo packager --release -p finder-desktop --formats app,dmg`；`python3 scripts/run.py release package` 会把编译桥接程序与 cargo-packager 打包一次做完。
3. 产物位于 `target/release/bundle/Finder-Rust.app` 与 `target/release/bundle/Finder-Rust_<version>_aarch64.dmg`（本机 arm64，版本取 `Cargo.toml` 的 `[workspace.package].version`）。应用包的 `Contents/MacOS/` 下同时包含 `finder-desktop`、`ShellBridge` 与 `DeliveryMenuBar`。
4. 备用手段：`python3 scripts/run.py release create-dmg <Finder-Rust.app> <输出路径.dmg>` 或 `hdiutil create` 可以手工制作磁盘映像。

## 签名与发布

打包配置在 `app/Cargo.toml` 的 `[package.metadata.packager]` 与 `[package.metadata.packager.macos]`，本地构建默认使用 ad-hoc 签名身份 `-`，权限配置在 `app/Entitlements.plist`（`com.apple.security.automation.apple-events`），应用图标在 `app/assets/app-icon/`。可以用 `codesign --verify --deep --strict target/release/bundle/Finder-Rust.app` 检查签名，用 `codesign -d --entitlements :- --verbose=4 target/release/bundle/Finder-Rust.app` 确认权限与 hardened runtime。

ad-hoc 签名能通过 `codesign --verify --deep --strict`，但不能通过 Gatekeeper 的分发校验（`spctl --assess` 会拒绝），带 quarantine 标记的下载副本会被系统拦截；对外分发需要配置 Developer ID 签名并公证。

GitHub Releases 发布流程：

1. 按上面的流程在本地构建 `.app` 与 `.dmg`。
2. 在 GitHub 仓库创建版本标签（例如 `v1.0.0`），并撰写对应的 Release 说明。
3. 把 `Finder-Rust.app` 压缩包或 `Finder-Rust_<version>_aarch64.dmg` 上传到该 Release。
4. 用户从 GitHub Releases 页面下载并安装。应用内不连接外部更新服务，用户直接从 GitHub Releases 下载新版本。

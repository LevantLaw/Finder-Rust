# AGENTS.md

Finder-Rust 是一款面向 macOS 的开源文件管理器，用 Rust 和仓库内置的 CPUI 界面框架（`vendor/cpui`）编写。桌面应用在 `app/`，领域逻辑在 `src/*`，由 `src/app-services` 组合后直接供界面调用，不经过 IPC。功能与架构总览见 `README.md`，打包与发布流程见 `docs/release.md`，版本变化见 `CHANGELOG.md`。

## 代码放在哪里

| 改动类型 | 位置 |
| --- | --- |
| 界面、交互、应用内逻辑 | `app/src/` |
| 数据契约、DTO、trait | `src/contracts/` |
| 领域实现 | 对应的 `src/*` crate |
| 组合各领域的服务层 | `src/app-services/` |
| 界面控件与渲染 | `vendor/cpui/` |
| 桌面应用集成测试 | `app/tests/` |
| 界面文案 | `app/locales/{zh-CN,zh-Hant,en,fr}/app.ftl` |
| macOS 桥接 | `bridges/macos/` |

## 常用命令

```sh
cargo run -p finder-desktop            # 启动应用
cargo test -p finder-desktop           # 应用与界面测试
cargo test --workspace                 # 全部 Rust 测试
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
node scripts/check-deps.mjs
node scripts/check-version.mjs
python3 scripts/run.py testing run --quick   # 依赖方向、版本、译文和脚本测试
```

CI（`.github/workflows/ci.yml`）运行的就是这些检查，提交前应全部通过。

## 硬性约束

- 版本号按 `X.Y.Z` 逐位递进，日常发布只动最后一位：缺陷修复、文案调整、新图标、单个小功能这类向后兼容的改动，一律把 `Z` 加一（例如 `2.5.3` → `2.5.4`），不要为了新功能把 `Y` 加一、更不要从 `2.5` 跳到 `2.6`。只有成规模的大版本（整体架构、一批跨模块的新能力）才升 `Y`，不兼容的接口或数据格式变更才升 `X`。升版本时同时修改 `Cargo.toml` 的 `[workspace.package].version` 和 `scripts/pyproject.toml` 的 `[project].version`，`Cargo.lock` 由 Cargo 自动更新，再运行 `node scripts/check-version.mjs` 校验一致。
- 每次用户可见的改动都在 `CHANGELOG.md` 的 `[Unreleased]` 下按 Keep a Changelog 分类记录（Added、Changed、Removed、Fixed、Security）。发版时把条目移入新的 `## [x.y.z] - YYYY-MM-DD` 标题，并同步 `docs/release.md` 里的「当前版本」。
- 依赖方向：`src/contracts` 不依赖任何 workspace crate；除 `app-services` 外，`src/*` 只能依赖 `contracts`，跨 crate 调用只经过 `contracts` 里的 trait。`node scripts/check-deps.mjs` 会检查。
- 新增或修改界面文案必须同时补齐四种语言，key 保持一致；用 `cargo test -p finder-desktop --test i18n` 验证。
- 界面使用 CPUI 的控件与主题。需要新能力时可以直接改 `vendor/cpui`，但它被排除在 workspace 之外，不要加回 `members`。
- 保持控件的无障碍名称（`aria_label`、`tr0(...)` 文案），集成测试和辅助功能都依赖它们。
- 不要删改或绕过测试来让改动通过；修问题时先找根因，再补一条能覆盖它的测试。

## 改动前先动手，别过度调查

- 小改动先落地一版最小实现，跑测试，按失败项再查细节。不要为了「保险」提前通读布局、滚动、裁剪、弹层等框架实现，多数细节用不上。
- 同一文件不要分段反复打印；需要看哪段读哪段，一次读完相关函数。
- 尺寸、间距这类改动先按现有档位或最小新增落地，视觉微调留到跑通之后再调。

## 写作约定

- `CHANGELOG.md`、`docs/` 和面向用户的说明用中文，平实直白，先结论后细节。
- 界面文案不写内部代号，领域里通用的术语保留原词。

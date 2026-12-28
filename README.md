# Finder-Rust

<img src="app/assets/app-icon/logo.svg" width="128" height="128" alt="Finder-Rust logo">

Finder-Rust 是一款面向 macOS 的开源文件管理器，用 Rust 与 CPUI 构建，适合希望在一个应用里完成文件浏览、整理、搜索、预览和传输的日常使用者，也适合希望基于现有结构继续开发的开发者。

- 项目仓库：<https://github.com/LevantLaw/Finder-Rust>
- 发布版本：[GitHub Releases](https://github.com/LevantLaw/Finder-Rust/releases)
- 变更记录：[CHANGELOG.md](CHANGELOG.md)
- 发布流程：[docs/release.md](docs/release.md)

## 功能

### 浏览与视图

- 提供列表、网格、树形、分栏和画廊五种文件视图，可以按名称、大小、类型、时间等字段排序和分组。
- 按类型分组时固定按「位置与应用 → 文档 → 多媒体 → 压缩与安装 → 开发与其他」五大类排列，类内按当前语言的分组名排序；「开发与其他」细分网页文件、源代码、数据文件、配置文件和「其他」。
- 支持页签、多窗格布局、前进后退、侧栏常用位置、面包屑路径和直接输入路径跳转。
- 提供工作台首页，可自行安排存储、工作区、收件箱和收藏等模块。
- 支持隐藏文件过滤、显示缩放、固定目录和最近访问记录。

### 文件操作

- 支持复制、移动、删除到废纸篓、从废纸篓恢复、清空废纸篓、新建文件和文件夹、重命名以及重名冲突处理。
- 文件操作进入任务队列，可以查看进度、暂停、继续、取消、重试，也可以整批撤销。
- 提供批量重命名，支持编号、日期、大小写、正则、模板、前后缀、预览、冲突检测、预设和撤销。
- 支持在应用内拖拽文件、从系统拖入文件，以及把文件拖出到 Finder 或其他应用。

### 搜索

- 可以为指定文件夹建立搜索索引，按文件名、文件内容或 PDF 正文查找文件。
- 支持拼音首字母、搜索语法、条件筛选和边输入边显示结果。
- 照片分析得到的场景、文字和人物信息也会进入搜索范围。
- 索引支持增量扫描和中断后继续，无需每次从头建立。

### 预览与信息

- 可直接预览文本、Markdown、代码差异、图片、音视频和 PDF，支持系统 QuickLook 和 Office 文档预览。
- 支持查看 FreeMind、OPML、XMind、MindManager 和 ProcessOn 思维导图。
- 信息面板展示文件基本属性、图片 EXIF、标签和常用操作。

### 标签与收藏

- 可以创建、编辑和删除标签，为文件添加标签与 0–5 星评级。
- 收藏夹支持嵌套分组，并会避免循环引用。

### 网络与传输

- 支持连接 SMB、WebDAV 和 SFTP 位置，自动发现局域网服务，并保存常用网络位置。
- 支持 LocalSend 收发文件、速递暂存区、AirDrop 桥接和菜单栏入口。

### 磁盘、工具与照片分析

- 可以查看和弹出磁盘，读取照片元数据并设置目录封面。
- 提供插件管理，可扫描并启停外部插件。
- 照片分析默认关闭，开启后会在本机使用 macOS Vision 识别图片中的场景、文字和人物，并保存结果。

### 个性化与数据管理

- 提供浅色、深色和跟随系统三种外观，以及背景预设、文件夹样式和不透明度设置。
- 支持快捷键改键与冲突检测、默认打开方式设置、诊断信息，以及简体中文、繁体中文、英文和法文四种界面语言。
- 可以授权访问文件夹、管理授权记录、重试不可用目录，并在需要时迁移旧数据、备份数据库或回退。

## 项目架构

项目按桌面应用、Rust 领域模块、桥接、测试和脚本分层组织：

| 路径 | 作用 |
| --- | --- |
| `app/` | CPUI 桌面应用：界面层、逻辑模块、测试与 `locales/` 下的四种语言文案 |
| `src/contracts/` | 纯数据契约、DTO、错误码与 trait，不依赖界面和平台实现 |
| `src/fs-core/` | 目录枚举、文件操作、任务队列、侧栏、缩略图、废纸篓和目录监听 |
| `src/preview/` | 文本、Markdown、Diff、Office、思维导图和压缩包解析 |
| `src/search/` | 搜索索引、内容提取与 OCR 接入 |
| `src/tags/` | 标签、评级、收藏夹与照片分析记录 |
| `src/settings/` | 设置、快捷键、主题和默认打开方式的本地存储 |
| `src/rename/` | 批量重命名规则与撤销 |
| `src/network/` | SMB、WebDAV、SFTP 与网络位置 |
| `src/delivery/` | LocalSend、速递暂存区和 AirDrop 桥接 |
| `src/system/` | 磁盘、照片元数据、Vision 图像分析、文件夹授权与系统桥接 |
| `src/plugins/` | 插件清单校验、扫描与启停 |
| `src/migrate/` | 数据迁移、备份与回退 |
| `src/icons/` | 根据路径和条目类型生成图标描述 |
| `src/tests/` | 按 crate 存放 Rust 集成测试，`integration/` 放置跨 crate 测试 |
| `bridges/macos/` | Swift 桥接源码，包括 ShellBridge、DeliveryMenuBar 和 OCR 辅助程序 |
| `scripts/` | 构建入口 `run.py`、DMG 工具、依赖方向检查、版本检查和脚本单元测试 |
| `plugins/` | 内置插件清单 |

## 下载与安装

### 从 GitHub Releases 安装

- 前往 [GitHub Releases](https://github.com/LevantLaw/Finder-Rust/releases) 下载最新版本。
- 当前发布产物为 Apple Silicon 版本，需要 macOS 13 或更高版本。
- 下载 `Finder-Rust-<version>-macos-arm64.dmg`，打开后将 Finder-Rust.app 拖入 Applications。
- 或者下载 `Finder-Rust-<version>-macos-arm64.zip`，解压后把 Finder-Rust.app 放到 Applications 目录。
- 当前构建使用 ad-hoc 签名，未做 Apple 公证。首次打开时如果系统提示无法验证开发者，可以在 Finder 中右键点击应用并选择“打开”，或执行 `xattr -dr com.apple.quarantine /Applications/Finder-Rust.app` 移除隔离属性后再打开。
- 应用不连接外部更新服务，新版本请直接从 GitHub Releases 下载。

### 从源码构建安装

准备 macOS 13 或更高版本、Rust stable、Python 3 和 Xcode 命令行工具。

1. 在仓库根目录用脚本编译 Swift 桥接程序并构建应用：

   ```sh
   python3 scripts/run.py release build
   ```

   脚本会调用 `swiftc` 编译 `bridges/macos/` 下的桥接程序到 `app/resources/bridges/`，再执行 `cargo build --release -p finder-desktop`，产物位于 `target/release/finder-desktop`。也可以手动执行 `cargo build --release -p finder-desktop`，离线构建时在末尾加 `--offline`。

2. 打包成应用包与磁盘映像：

   ```sh
   cargo install cargo-packager --locked   # 首次需要
   cargo packager --release -p finder-desktop --formats app,dmg
   ```

   cargo-packager 会先执行 `before-packaging-command` 编译桥接程序并构建 release 二进制，产物位于 `target/release/bundle/Finder-Rust.app` 与 `target/release/bundle/Finder-Rust_<version>_aarch64.dmg`。也可以运行 `python3 scripts/run.py release package` 一次完成。需要手工制作磁盘映像时，可执行 `python3 scripts/run.py release create-dmg <Finder-Rust.app> <输出路径.dmg>`。

## 二次开发

### 开发环境

- 需要 macOS 13 或更高版本、Rust stable、Python 3 和 Xcode 命令行工具。
- Xcode 命令行工具用于 Rust 链接所需的 clang 与 macOS SDK，也用于编译项目中的 Swift 桥接程序。执行 `xcode-select --install` 安装即可，不需要完整 Xcode。
- 依赖方向检查与版本检查脚本需要 Node.js 22。

### 启动开发

```sh
cargo run -p finder-desktop
```

### 修改代码与契约

- 数据契约、DTO 与 trait 放在 `src/contracts/`，业务逻辑放在对应的 `src/*` crate。
- 应用服务层放在 `src/app-services/`，界面层在 `app/src/`，直接调用服务层，不经过 IPC。
- 界面控件与渲染使用 CPUI（`vendor/cpui`）。

### 测试与文案

- Rust 集成测试放在 `src/tests/<crate>/`，并在对应 crate 的 `Cargo.toml` 中添加 `[[test]]` 条目；跨 crate 测试放在 `src/tests/integration/`。
- 桌面应用的测试放在 `app/tests/`。
- 界面文案修改 `app/locales/*/app.ftl`，保持四种语言的 key 一致，然后运行 `cargo test -p finder-desktop --test i18n --offline`。
- 版本号按 `X.Y.Z` 逐位递进，日常改动只升最后一位 `Z`（如 `2.5.3` → `2.5.4`），不要为小功能把 `Y` 加一或跳到下一个大版本；需要同时修改 `Cargo.toml` 与 `scripts/pyproject.toml`，具体规则和说明见 `docs/release.md`。
- 快速检查可运行 `python3 scripts/run.py testing run --quick`，它会执行依赖方向检查、版本检查、译文完整性测试和脚本单元测试。

## 许可证与第三方声明

本项目采用 MIT 协议，详见 [LICENSE](LICENSE)。文件类型与文件夹图标为本项目自行绘制，编程语言标记来自 Devicon；第三方素材的归属声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

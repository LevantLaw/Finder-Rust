# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 格式，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [2.1.0] - 2026-12-21

### Added

- 左侧栏新增动态「挂载」分组：列出已挂载的磁盘映像（dmg、iso 等）和正在运行的 Docker Desktop、OrbStack、Rancher Desktop 容器运行时，每项带「推出」按钮；没有挂载项时整组不显示，挂载或退出后自动出现、更新和消失。
- 设置 → 外观 → 字体新增「界面字体大小」「图标名称大小」两项按像素设置的数值输入，替换原来的「小、标准、大、特大」四档字号；字体类型仍通过原有下拉选择。

### Changed

- 窗格到分割线、上、右、下四边的间距统一为 8 像素；侧栏到窗口左边、下边的间距也统一为 8 像素，比之前更宽。
- 常用位置拖动排序：预设图标和手动固定的文件夹都能作为落点，拖到第一项之前或最后一项之后也显示插入横线；从窗格拖动文件夹到常用位置同样显示横线；拖动过程中不再出现悬停高亮。
- 固定在常用位置的文件夹，名称与取消固定按钮绘制在同一行，按钮紧跟在名称后面。
- 标题栏移除红绿灯右侧的 “Finder” 文字。
- 从窗格图标拖动时先在应用内拖拽，指针离开窗口后再转为系统拖出，使侧栏能收到拖动事件并显示插入线。
- 打包产物（`.app` 与 `.dmg`）统一输出到 `target/release/bundle/`，不再和中间构建文件混在 `target/release/` 根目录。

### Fixed

- 修复按 Cmd+Q 无法退出应用的问题：退出请求不再被主窗口「关闭即隐藏」的逻辑拦截。
- 修复固定文件夹的取消固定按钮虽然绘制出来、却从无障碍树中消失的问题。

## [2.0.0] - 2026-12-21

### Added

- 基于 CPUI 的纯 Rust 桌面应用 `app/`（包名 `finder-desktop`），以 Rust 重写文件浏览、工作台、搜索、预览、批量重命名、设置、迁移与沙盒授权等界面。
- 新增 `src/app-services` 服务层 crate，集中提供文件操作、首页脚本、照片分析、设置系统、应用查找与图标读取等能力。
- 新增独立的 `src/plugins` crate，负责插件清单校验、扫描与执行。
- 引入 vendored 的 CPUI 界面框架源码（`vendor/cpui`），作为桌面应用的界面与渲染依赖。
- 桌面应用提供简体中文、繁体中文、英文与法文四种界面语言（`app/locales`）。

### Changed

- 打包从 Tauri 迁移到 cargo-packager，使用 `cargo packager --release -p finder-desktop --formats app,dmg` 生成 `.app` 与 `.dmg`，打包配置移到 `app/Cargo.toml` 的 `[package.metadata.packager]`。

### Removed

- 移除未采用的商业分发与在线服务相关模块，项目仅保留本地构建与 GitHub Releases 发布流程。
- 删除旧 Tauri 桌面外壳、SolidJS 前端构建链与旧语言 JSON，桌面应用统一由纯 Rust 的 `finder-desktop` 提供。
- 移除契约层 `specta::Type` 派生与对应的 workspace 依赖。
- 移除图片与文档格式转换功能（转换页签、`src/conversion` 转换服务、`ConvertService` 契约、内置 FileConversion 插件与相关文案）；插件管理保留在独立 crate `src/plugins`。

## [1.0.0] - 2026-12-19

### Added

- 基于 Tauri v2、SolidJS 与 Rust 构建的 Finder-Rust 1.0.0，支持已有数据迁移。
- 文件浏览：列表、网格、树形、分栏、画廊五种视图，虚拟滚动，多列排序与分组，侧栏、工具栏、面包屑、omnibox、前进后退、页签与 12 种窗格布局，工作台首页与模块自定义。
- 文件操作：复制、移动、删除到废纸篓、恢复、清空废纸篓、新建文件/文件夹、重命名、冲突处理；任务队列支持进度、暂停、继续、取消、重试与整批撤销。
- 批量重命名：规则链、正则、编号、日期、大小写、插入/删除、模板、前后缀、预览、冲突检测、预设与撤销。
- 文件拖放：应用内拖拽移动、系统拖入复制/移动、拖出到 Finder，以及固定目录和侧栏分组的拖放目标。
- 搜索：SQLite FTS5 索引、增量扫描、断点续扫、文件名/内容/PDF 正文检索、OCR 钩子、拼音首字母、查询语法与流式结果；支持 AI 分析结果进入搜索索引。
- 预览：Markdown 安全渲染、统一 Diff、文本/二进制识别、图片/音视频/PDF 资源协议预览、QuickLook 桥接、Office 预览，以及 FreeMind、OPML、XMind、MindManager、ProcessOn 思维导图解析。
- 标签与收藏：标签 CRUD、文件标签、0–5 星评级、嵌套收藏夹及环检测。
- 设置与外观：SQLite 设置持久化、浅色/深色/跟随系统主题、9 款背景预设、文件夹样式与不透明度、快捷键改键与冲突检测、诊断信息、默认打开方式页签与 4 种语言（zh-CN、zh-Hant、en、fr）。
- 网络与传输：SMB/WebDAV 地址解析与系统挂载、局域网服务发现、SFTP 浏览与读写、网络位置持久化；LocalSend v2 收发、速递暂存区、AirDrop 桥接与菜单栏入口。
- 磁盘与工具：磁盘列表与弹出、照片元数据与目录封面、插件管理。
- 照片 AI 分析：默认关闭，开启后对索引目录中的图片执行场景分类、OCR 与人物检测，结果持久化并写入搜索索引，支持失败记录与统计；依赖 macOS Vision。
- 沙盒权限：安全作用域书签、授权目录管理与撤销、不可用目录重试，以及文件拖拽、QuickLook、文件承诺等原生桥接。
- 数据迁移：会话快照转换、数据库备份与回退。
- 发布与工程：GitHub 开源仓库结构（`apps/`、`src/`、`src/tests/`），Swift 桥接程序（ShellBridge、DeliveryMenuBar），本地构建脚本、DMG 打包与 CI 检查。
- 性能：目录枚举与 10 万行虚拟滚动基准，10 万文件枚举实测约 0.444 秒。
- 新增 MIT 协议（`LICENSE`）。

### Changed

- 统一项目版本号为 1.0.0，并新增版本同步检查脚本与发布说明。
- 前端与 Rust 契约通过 tauri-specta 由 Rust 类型生成 TypeScript 绑定，减少手写 IPC 类型。
- 本地化文案扩展到 4 种语言、2485 个 key，并通过 `scripts/check-locales.mjs` 校验。
- 数据迁移默认保留备份，搜索与标签索引在迁移后重建。

### Security

- 启用 macOS Hardened Runtime、窗口透明与原生振动材质，并提供基础 entitlements 配置。
- 本地构建默认使用 ad-hoc 签名。

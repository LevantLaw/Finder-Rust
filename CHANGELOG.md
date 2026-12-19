# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 格式，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### Removed

- 移除未采用的商业分发与在线服务相关模块，项目仅保留本地构建与 GitHub Releases 发布流程。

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
- 磁盘与工具：磁盘列表与弹出、照片元数据与目录封面、图片/文档格式转换、插件管理与内置 FileConversion 插件。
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

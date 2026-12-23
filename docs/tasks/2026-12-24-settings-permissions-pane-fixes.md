---
title: 系统权限入口、设置默认值与窗格细节整改
date: 2026-12-24
status: done
source: 用户真机验收反馈（2026-12-24）
---

# 系统权限入口、设置默认值与窗格细节整改

这份文档记录 2026-12-24 用户提出的一批整改意见，以及调查到的现状和根因。每项任务用复选框列出，完成后勾选并在该项下补充实际改动。

## 调查背景

### 系统权限为什么授权后仍显示未授权

`app/src/permissions.rs` 每次探测都是现算的，不缓存结果：

- 「完全磁盘访问」通过尝试打开 `/Library/Application Support/com.apple.TCC/TCC.db` 判断；
- 「辅助功能」调用 `AXIsProcessTrusted()`；
- 桌面、文稿、下载三个文件夹通过 `read_dir` 是否能成功打开判断。

macOS 的隐私授权（TCC）绑定到应用的代码签名身份。当前应用用临时签名（ad-hoc）打包，没有固定的 Team ID；每次重新打包安装，二进制哈希都会变化，系统会把新包当成另一个应用，所以重新安装后可能需要重新授权。正式发行需要用固定的 Developer ID 签名，授权才能跨版本保留。

另外，系统设置里打开「完全磁盘访问」后，macOS 要求退出并重新打开应用才会生效；只把窗口切回来重新探测仍然会读到旧状态。现有设置页只在窗口重新获得焦点时刷新一次权限行，没有提示需要重启，也没有首次启动的统一授权弹窗。

### 各项默认值现状

外观页的字号默认值来自 `app/src/logic/settings_model.rs`：界面字号和窗格字号默认 13，图标字号默认 12（需要改成 11）；默认字体是 `system`（需要改成 `pingfang-sc`，即 PingFang SC）。没有保存过字号键时，图标字号走的是标准档位的 `sm_size()`，返回 12，需要一起调整。

显示页的默认值在 `app/src/state/settings.rs` 里已经是图标视图、名称升序、按类型分组、文件夹优先、单窗格；新安装没有旧设置时会直接使用这些值。

缩略图的默认值在 `app/src/logic/thumbnail.rs::ThumbnailSettings::default()`，目前总开关和 PDF、Office、文本、图片、音频、视频六类全部为开。需要改成总开关开，图片、音频、视频开，PDF、Office、文本关。

LocalSend 的启用默认值在 `src/delivery/lib.rs::status()`，没有保存过设置时默认是开（`unwrap_or(true)`），需要改成默认关。设备别名默认值在 `alias()` 和 `localsend_set_alias()` 里拼成「应用名 · 主机名」，需要改成只显示电脑主机名。

快捷键展示格式由 `app/src/logic/shortcuts.rs::format_binding_display()` 生成，现在用 `+` 连接修饰键和主键（例如 `⌘+C`），需要改成用空格分隔（例如 `⌘ C`）。

### 窗格底部状态栏

每个窗格底部的状态栏在 `app/src/ui/chrome.rs::status_bar()`，当前固定高度 28，文字用 `text_sm()`。地址栏面包屑在 CPUI 的 `breadcrumb.rs` 里用主题的小号字（`font_size_sm`）。状态栏需要降低高度，并把文字明确设为与地址栏一致的小号字。

### 多选文件夹的大小

单选目录时，简介面板会通过 `folder_stats` 后台统计该目录的占用空间。多选时，`app/src/info.rs::selection_summary()` 和 `app/src/ui/panels.rs` 的选区汇总逻辑遇到任何目录都会把总字节数置为空，状态栏的 `app/src/logic/status.rs::summarize_selection()` 也同样跳过含目录的选区。因此单选或多选文件夹时，简介和底部状态栏都不显示占用空间。需要为选中的文件夹后台统计大小，并把文件夹大小和文件大小一起汇总。

### 视频缩略图

视频缩略图统一交给系统 `qlmanage` 生成，代码在 `src/fs-core/thumbnails.rs`。生成前有一道文件大小限制：超过 32MB（`MAX_ENCODED_BYTES`）的文件直接跳过，不生成缩略图；所以大视频没有缩略图、小视频有，是最直接的一种可能。另外 `qlmanage` 生成失败时（编码格式系统不支持、文件损坏、没有视频轨道、超时等）也会静默退回通用图标，没有错误提示。需要先确认用户实际文件分别属于哪种情况，再决定是否放宽大小限制或改用能抽帧的方案。

## 任务清单

- [x] 系统权限：首次启动统一弹窗，列出未授权项并可直接打开对应系统设置
- [x] 系统权限：修复授权后仍显示未授权的问题，补重启提示并在回到窗口时刷新状态
- [x] 系统权限：窗口顶部显示临时入口按钮，仅在存在未授权权限时出现，点击进入设置的「系统权限」页
- [x] 外观默认值：界面字号、窗格字号 13，图标字号 11，默认字体 PingFang SC
- [x] 显示默认值：图标视图、名称升序、按类型分组、文件夹优先、单窗格
- [x] 缩略图默认值：总开关开，图片、音频、视频开，PDF、Office、文本与 Markdown 关
- [x] 工作台：LocalSend 默认关闭；设备名称只显示电脑名称，不加前缀
- [x] 快捷键显示：去掉加号，改用空格分隔
- [x] 窗格底部状态栏：降低高度，字号与地址栏一致
- [x] 多选文件夹：简介面板和底部状态栏显示文件夹占用空间总大小
- [x] 鼠标悬停按钮的 Tooltip 显示快捷键，符号形式与设置页一致，文字与快捷键的排列顺序统一
- [x] 通用默认值：「接管所有“在 Finder 中打开”」首次启动默认开启；「隐藏顶部状态栏图标」默认开启
- [x] 本地开发签名：配置自签代码签名证书与启动脚本，系统权限授权可跨重新编译保留
- [x] 补测试、更新 `CHANGELOG.md` 并跑完检查
- [x] 调查：为什么有的 MP4 视频文件有缩略图、有的没有，并给出改进方案（已把视频大小上限从 32MB 放宽到 256MB）
- [x] 工作台「AI 智能分析」默认开启
- [x] 文件操作并行上限从 4 提高到 8
- [x] 「并行文件任务」改为可调节数字输入框并接入实际文件操作，默认 4、范围 1 到 8
- [x] 废纸篓页面顶部「清倒废纸篓」按钮高度减小
- [x] 权限不足时的顶部入口改为浅灰底、文字为「权限」的小按钮
- [x] 工作台工具页分段控件高亮改为蓝色，并检查其余分段控件

## 各项改动记录

### 系统权限

首次启动提示放在 `app/src/ui/settings.rs::render_permission_prompt`，只有正式入口 `FinderApp::new()` 会把 `permissions_prompt_enabled` 设为真，集成测试走 `with_language` 不会弹窗。弹窗列出未授权项，可以直接打开系统设置，也可以稍后处理。顶栏入口按钮在 `app/src/ui/chrome.rs::top_bar`，只在存在未授权项时出现；窄窗口（宽度小于 760）会隐藏，避免挤掉原有按钮。权限探测和焦点刷新移到 `FinderApp::ui()`，设置页的权限行和顶栏按钮共用同一份结果，回到窗口时重新探测；权限页里新增了「授权后需要退出并重新打开应用」的提示。新增的七条文案在四个语言文件里都已补齐。

需要说明的是，授权状态跨版本保留依赖固定的 Developer ID 签名。当前发行包使用临时签名，重新打包后系统会把它当成新应用，仍可能要求重新授权；应用层能做的是及时提示和重新探测，无法改变系统绑定签名身份的行为。

### 外观、显示与缩略图默认值

图标字号默认值在 `app/src/logic/settings_model.rs` 改为 11，同时调整了没有保存过字号时的回退逻辑；默认字体改为 `pingfang-sc`，设置页校验失败和启动读取的兜底都跟着改。显示页原本就是图标视图、名称升序、按类型分组、文件夹优先、单窗格，本次只核对了默认值，没有改代码。缩略图默认值在 `app/src/logic/thumbnail.rs` 改为 PDF、Office、文本关，图片、音频、视频开；同时修正了设置读取时把缺省值一律当成开启的问题，未保存的键现在跟随默认策略。

### 工作台与快捷键

`src/delivery/lib.rs` 里 LocalSend 的启用默认值改为关闭，设备别名默认值和清空后的回退都只返回主机名。`app/src/logic/shortcuts.rs::format_binding_display` 改为用空格连接修饰键与主键，解析用的加号格式保持不变。

### 窗格底部状态栏

`app/src/ui/chrome.rs::status_bar` 的行高从 28 降到 24，文字统一用 `theme.font_size_sm`。地址栏面包屑和文本输入本来就用同一个字号，所以两边字号一致，实际变化是高度变矮。

### 多选文件夹占用空间

`app/src/state/view.rs` 的 `PaneState` 新增了选区大小缓存和对应的选区签名；`app/src/state/events.rs` 新增 `SelectionSizeLoaded` 事件，后台线程在 `app/src/ui/panels.rs::sync_pane_selection_size` 里逐个统计选中文件夹的大小，通过 `WindowSink` 发回对应窗格。选区不含文件夹时仍然同步求和，保持原来的即时显示。简介面板和每个窗格的底部状态栏都读这份缓存；单目录的简介面板继续使用原有的 `folder_stats`。

### Tooltip 快捷键

`app/src/ui/mod.rs` 新增三个共用格式化函数，统一输出「功能名 (⌘ C)」这种文字在前、快捷键在后的单行形式；修饰键顺序与设置页一致（⌘ ⌃ ⌥ ⇧）。窗格工具条、右键菜单等带快捷键的按钮都改用这套格式，快捷键取自当前生效的键位映射。

### 通用默认值与本地签名

`app/src/state/settings.rs` 里「隐藏顶部状态栏图标」的默认值改为开启。`app/src/ui/mod.rs::FinderApp::new` 增加了一次性的首次启动逻辑：检查系统当前是否已由本应用接管「在访达中打开」，如果尚未接管就自动设置，并记录 `app.default_manager_initialized`，之后用户手动关闭不会被再次打开。

本地签名使用自签证书「FinderRust Local Signing」，证书和私钥放在 `~/Library/Application Support/FinderRust/signing`，已导入登录钥匙串并设为信任。新增 `scripts/run-dev.sh`，构建后自动用该证书签名 `target/debug/finder-desktop` 再启动。签名后的指定要求绑定证书而不是二进制哈希，所以重新编译不会丢失系统权限授权。打包配置仍保留 ad-hoc 签名，避免影响其他环境构建。

### AI 智能分析默认值与并行文件任务

`app/src/state/settings.rs`、`src/app-services/photo_analysis.rs`、`src/search/lib.rs` 和 `app/src/ui/tools.rs` 中，未保存 `ai_analysis_enabled` 时都按开启处理，用户手动关闭后仍按关闭处理。

`src/fs-core/ops.rs` 的 `MAX_WORKERS` 从 4 提高到 8，实际线程数仍取 CPU 核心数与任务数的较小值。设置里的「并行文件任务」改为可调节的数字输入框（默认 4、范围 1 到 8），并通过 `FinderServices::set_ops_concurrency` 接入 `FsOps`，保存后立即作用于复制、移动和删除；启动时也会读取已保存的值。

### 废纸篓按钮、权限入口与分段控件高亮
- 「清倒废纸篓」按钮在 `app/src/ui/chrome.rs::top_bar` 改为小号按钮，高度从 32 降到 28。
- 权限不足时的顶部入口改为默认浅灰底的小号文字按钮，文字为「权限」，四语分别为 权限 / 權限 / Permissions / Autorisations，仍保留提示「点击前往系统权限设置」。
- 检查了全部控件：应用里只有设置页和视图切换使用 `ui.segmented`（原本就是蓝色高亮）；工作台的「工具」「文件传送」「网络」三个页面使用 `ui.tabs`，其选中卡片原来是表面色加阴影，已改为与分段控件相同的强调色 16% 底色，三处一并生效。

### 测试与检查

新增和更新的测试包括：`app/src/ui/tests.rs` 的快捷键 Tooltip 格式单测，`app/tests/s5_file_ops.rs` 的文件夹选区大小集成测试（单目录、简介面板、多选汇总），以及因默认值变化而同步调整的缩略图、图标字号、快捷键文案和网格列数断言。右键菜单顺序测试改为在测试内显式提供桥接程序，避免依赖运行环境。

`CHANGELOG.md` 的 `[Unreleased]` 已补记上述改动。检查结果：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`node scripts/check-deps.mjs`、`node scripts/check-version.mjs`、`python3 scripts/run.py testing run --quick` 均通过；`cargo test -p finder-desktop` 全部通过；`cargo test --workspace` 中 `tools_page_tabs_and_disk_list` 在并行负载下超时，单独重跑通过。

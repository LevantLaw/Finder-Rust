---
title: 移除 Command+K 全局搜索
date: 2026-12-23
status: done
closed: true
assignee: 图标机制与交互
source: 用户反馈「检索能力太低，远不如 macOS 自带功能」
---

# 移除 Command+K 全局搜索

用户决定：移除 Command+K 全局搜索及相关代码和逻辑。**保留 Command+F 当前目录搜索浮层**（含拼音、文件内容、隐藏系统文件/点文件/点文件夹五个过滤选项）。

## 待办

- [x] 快捷键：删除 `search.global` 定义与别名 `cmd+shift+f`
  - `app/src/logic/shortcuts.rs`（`SHORTCUT_DEFINITIONS`、`default_aliases`、相关单测）
  - `src/settings/shortcuts.rs`（`DEFINITIONS`、`default_aliases`）与 `src/tests/settings/shortcuts.rs`
  - `app/src/shortcuts.rs` 删 `Command::GlobalSearch` 与 `action_for_id` 映射
  - `app/src/ui/chrome.rs` 删 `Command::GlobalSearch` 分支，`open_search(false)` 改为 `open_search()`
  - `app/tests/s6_shortcuts_extra.rs` 的别名冲突用例改用其他快捷键的别名
  - `app/tests/s6_settings.rs` 的冲突/重置用例改用其他可编辑快捷键（不要用 `search.global`）

- [x] 搜索浮层与状态：去掉范围切换、建立索引按钮与全局索引状态
  - `app/src/logic/search_model.rs` 删 `SearchScope`、`global_index_folders`、`parse_custom_folders` 及对应单测
  - `app/src/state/search.rs` 删 `scope`、`custom_folders`、`indexing`、`config_loaded`、`status`；`SearchAction` 删 `ScopeChanged`、`Index`
  - `app/src/search_ui.rs` 删范围分段控件、`Index` 按钮与 spinner、`status_line`、`clean_custom_folders`；`build_request` 固定 `root: Some(current_path)`；结果区保留 `has_more` 与加载/空状态；更新单测
  - `app/src/ui/search.rs` 删 `spawn_index_directories`、`SearchConfigLoaded` 的目录与状态字段（只保留读取五个过滤选项）、测试访问器 `search_scope`/`search_status`/`search_indexing`/`debug_search_config_loaded`
  - `app/src/ui/pump.rs` 删 `IndexUpdated`、`SearchIndexCleared` 分支，简化 `SearchConfigLoaded`
  - `app/src/state/events.rs` 删 `IndexUpdated`、`SearchIndexCleared`，`SearchConfigLoaded` 只留 `options`
  - `app/src/state/panels.rs` 删 `UiSlot::SearchIndex`

- [x] 设置页搜索页：只保留五个过滤开关
  - `app/src/settings_ui.rs` 的 `render_search` 删除「搜索文件夹」区块、自定义目录列表、建立索引/清空按钮、`SettingsAlert::ClearIndex`；只留 `search.options.title` 下的五个开关（标题文案改成「搜索选项」类，四语言同步）
  - `app/src/state/settings.rs`：`SearchData` 删 `custom_folders`/`folder_draft`/`index_status`/`scanning`/`busy`/`message`；删 `SettingsAlert::ClearIndex`、`SettingsAction::{SearchFolderDraftChanged,AddSearchFolder,RemoveSearchFolder,ChooseSearchFolder,BuildIndex,ClearIndex,ClearIndexConfirmed,ClearIndexCancelled}`、`SettingsState.index_cleared`
  - `app/src/ui/settings.rs` 删对应动作处理与 `persist_search_folders`、`settings_index_cleared` 访问器、搜索页加载里的 `search_status` 读取；保留五个选项的加载与 `sync_search_option`
  - `app/src/state/delivery.rs` 删 `ChooseFolderPurpose::SearchFolder`
  - `app/src/ui/mod.rs` 去掉 `global_index_folders`、`SearchScope` 导入

- [x] 文案与测试
  - 删除仅被以上代码引用的四语言 key（如 `ui.170`、`ui.190`、`ui.229`、`ui.232`、`ui.233`、`ui.239`、`ui.240`、`ui.068`、`settings.search_locations`、`search.index`、`search.scope`、`search.scope.current`、`search.scope.global` 等，先确认无其他引用再删）
  - `app/tests/s6_search.rs` 删除全局范围与索引状态用例；`has_more_and_scanning_render_in_status` 改为只验证「仅显示前 500 项」；其余用例去掉 scope/indexing/status 断言
  - `app/tests/s6_settings.rs` 的搜索页用例只保留过滤开关写入验证
  - `CHANGELOG.md` `[Unreleased]` 的 `Removed` 记录移除 Command+K 全局搜索
  - 跑 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p finder-desktop`、`python3 scripts/run.py testing run --quick`

## 不改动

- `src/contracts`、`src/search`、`src/app-services`：`SearchRequest.root`、`index_directory`、`search_status`、`clear` 仍被当前目录搜索、照片分析与领域测试使用，保留。
- 主页搜索框、侧栏预览面板、Command+F 当前目录搜索行为保持不变。

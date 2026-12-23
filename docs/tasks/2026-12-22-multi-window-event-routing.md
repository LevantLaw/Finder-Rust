---
title: 多窗口后台事件路由重构
date: 2026-12-22
status: closed
closed: true
closed_at: 2026-12-22
assignee: finder-rust-28
---

# 多窗口后台事件路由重构

日期：2026-12-22

## 背景与问题现状

Finder-Rust 支持多窗口浏览（`Cmd+N` 新建窗口）。目前 `FinderApp` 同一时刻只把一个窗口的运行状态装在 `self.window`（及对应的弹窗、侧面板、搜索等临时字段）中，其余非活动窗口暂存在 `self.windows` 哈希表里，每次绘制某个窗口前通过 `app/src/ui/startup.rs` 中的 `activate_window` 切换上下文。

后台异步任务（目录枚举、分栏加载、树视图展开、预览、信息面板、搜索、文件操作等）共用 `app/src/state/events.rs` 中同一条不带窗口标识的 `mpsc` 事件通道，`app/src/ui/pump.rs` 中的 `pump()` 始终直接读写当前的 `self.window`。这在多窗口并发使用时会引发三类问题：

| 场景 | 当前表现 | 根因 |
| --- | --- | --- |
| 窗口 A 正在加载目录，期间窗口 B 触发绘制或 `update()` 消费事件 | 窗口 A 的 `DirBatch` 落到窗口 B，因 `seq`/`path` 不匹配被丢弃，`is_final` 丢失导致窗口 A 永久停留在加载态 | 事件不带发起窗口标识，`pump()` 无条件写当前 `self.window` |
| 两窗口同时浏览同一目录且 `request_seq` 恰好相同 | 窗口 A 的条目被合并进窗口 B，两个窗口状态串扰 | 同上，缺少按窗口隔离 |
| 两窗口同时打开同一目录，外部新增或删除文件 | 只有当前活动窗口刷新，另一窗口内容过期 | `DirectoryChanged` 只遍历 `self.window.panes` |

## 重构目标与设计方案

采用外层信封 `RoutedEvent` 做最小侵入重构，不改写 `AppEvent` 现有的 84 个变体，也不重写 `pump.rs` 内的大段 `match` 逻辑。

| 层次 | 改造要点 |
| --- | --- |
| 事件通道与发送端（`app/src/state/events.rs`） | 将通道元素包装为 `RoutedEvent { target: Option<Window>, event: AppEvent }`；为 `EventSink` 提供 `send_to(target, event)`，并新增轻量 `WindowSink` 绑定单个 `Window` |
| 任务派发端（`app/src/ui/*.rs`） | 在 `FinderApp` 提供 `window_sink(&self) -> WindowSink`；所有归属特定窗口的后台线程改用 `self.window_sink()` 发送事件，全局共享任务（缩略图、磁盘列表、容器探测、网络挂载、设置等）继续使用 `self.shared.sink`（`target: None`） |
| 事件消费端（`app/src/ui/pump.rs`、`startup.rs`） | `pump()` 记录进入前的 `prev_owner = self.scratch_owner`；消费 `target: Some(win)` 事件前先检查窗口是否仍存活（已关闭直接丢弃），再用不产生新窗口加载也不改 `active_window` 的轻量方法切换上下文，消费结束统一恢复 `prev_owner` |
| 跨窗口广播（`app/src/ui/pump.rs`、`navigate.rs`） | `DirectoryChanged` 与文件操作完成后的刷新遍历所有打开的窗口，避免停在同一目录的非活动窗口内容陈旧 |

## 重构任务清单

- [x] 在 `app/src/state/events.rs` 中新增 `RoutedEvent` 与 `WindowSink`，将 `EventSink` 通道元素改为 `RoutedEvent`，保持全局 `send(event)` 发送 `target: None` 并新增 `send_to(target, event)`。
- [x] 在 `app/src/ui/mod.rs` 更新 `events: Receiver<RoutedEvent>` 并新增 `FinderApp::window_sink(&self) -> WindowSink` 辅助方法。
- [x] 梳理 `app/src/ui/` 下 12 个使用 `shared.sink` 的文件（`navigate.rs`、`panels.rs`、`search.rs`、`files.rs`、`tasks.rs`、`startup.rs`、`chrome.rs`、`home.rs`、`tools.rs`、`workspace.rs`、`settings.rs`、`mod.rs`），将所有读写窗口私有上下文（`window`、`dialog`、`side_panel`、`preview`、`info`、`search`、`pending_select`）的后台任务切换为 `self.window_sink()`，全局共享事件保持 `self.shared.sink`。
- [x] 在 `app/src/ui/startup.rs` 新增无副作用的窗口上下文切换辅助（如 `switch_scratch_for_event(&mut self, window: Window) -> bool`），仅在目标窗口仍位于 `window_order`（或已是 `scratch_owner`）时切换，不改写 `active_window` 也不触发新窗口首帧加载。
- [x] 在 `app/src/ui/pump.rs` 接入按 `RoutedEvent.target` 路由：已关闭窗口的事件直接丢弃；窗口事件在目标上下文内处理；本轮 `pump()` 结束后恢复原本的 `scratch_owner`。
- [x] 改造 `DirectoryChanged` 处理逻辑，遍历 `window_order` 中全部打开的窗口，对匹配路径的窗格发起刷新（注意刷新时使用该窗口对应的 `WindowSink`）。
- [x] 在 `app/tests/s7_windows.rs` 新增多窗口事件路由集成测试：验证窗口 A 发起的目录加载在窗口 B 为活动窗口时到达，能正确写入窗口 A、结束加载态且不污染窗口 B；验证已关闭窗口的延迟事件被安全忽略；验证 `DirectoryChanged` 能刷新非活动窗口。
- [x] 同步更新 `CHANGELOG.md` 的 `[Unreleased]` 区块与本任务清单复选框，运行全量检查确认通过。

## 验收标准

1. `cargo fmt --all --check` 无格式差异。
2. `cargo clippy --workspace --all-targets -- -D warnings` 零警告。
3. `cargo test -p finder-desktop` 全部通过（含新增多窗口路由测试）。
4. `python3 scripts/run.py testing run --quick` 通过。

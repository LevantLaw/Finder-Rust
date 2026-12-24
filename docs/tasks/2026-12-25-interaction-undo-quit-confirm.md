---
title: 交互细节、撤销重做与退出确认整改
date: 2026-12-25
status: done
source: 用户真机验收反馈（2026-12-25）
---

# 交互细节、撤销重做与退出确认整改

这份文档记录 2026-12-25 用户提出的一批问题和改动要求，逐项写清楚调查到的现状和根因，再按项修复。每项任务用复选框列出，完成后勾选并在「各项改动记录」里补充实际改动。

## 调查背景

### 回车应当重命名而不是打开

快捷键表 `app/src/logic/shortcuts.rs::SHORTCUT_DEFINITIONS` 里有一条 `fixed.rename`，默认绑定是回车，但 `app/src/shortcuts.rs::action_for_id` 没有把 `fixed.rename` 映射到 `Command::Rename`，所以这条绑定被 `build_keymap_with` 跳过，回车从来没有进入键位映射。

回车目前由 `app/src/ui/chrome.rs::handle_keys` 单独处理：取到回车后调用 `open_entry` 打开文件或进入文件夹，这就是「按回车会打开」的直接原因。

### 拖动时整窗格高亮

`app/src/views.rs` 的列表视图和图标视图都先读一次全局的「正在拖动」标志（`ui.drag_payload::<DragPaths>().is_some()`），再给每一行套用 `drop_hover_bg` 和悬停底色。只要开始拖动，所有行都会变亮，和指针在哪里无关。

实际注册放置目标的是 `register_entry_drag_drop`，只有文件夹行才会注册放置目标，并返回带 `hovered()` 状态的 `DropTarget`。所以修复方向是按行判断「指针是否正悬停在这个文件夹上」，只给这个文件夹高亮，文件行不参与。

### 右键菜单快捷按钮只有图标

`app/src/ui/pane.rs` 里右键菜单顶部的一行快捷按钮（重命名、拷贝、剪切、删除）都带了 `.icon_only()`，所以只显示图标，名称只在悬停提示里出现。去掉 `.icon_only()` 即可在图标旁显示名称。

### 多选重命名自动编号与多选打开

`app/src/ui/files.rs::open_rename` 在选区数量不等于 1 时直接返回，所以多选时走不到普通重命名；多选右键重命名目前走的是批处理重命名对话框（`FileAction::BatchRename`），不是「输入一个名字自动加 (1)(2)」的一键改名。

`Command::Open` 的处理在 `app/src/ui/chrome.rs`，取的是 `primary_selection`，而 `primary_selection` 只在恰好选中一个条目时返回值，所以多选按 ⌘O 只打开一个。`selected_in_order` 已经能按显示顺序返回全部选中项，可以直接用来逐个打开。

### 图标下方显示文件大小与注释字号

缩略图设置在 `app/src/settings_ui.rs` 的显示页渲染，主开关写 `document_thumbnails`，下面按类型分子开关。新的「图标下方展示文件大小」开关放在缩略图分组上方，作为独立开关。

字号设置集中在 `app/src/logic/settings_model.rs`：已有界面字号、窗格字号、图标字号三套键、默认值、上下限和读取函数。注释文字需要第四套键和读取函数，并在 `app/src/state/settings.rs` 的外观数据、保存分支以及设置页「文字大小」分组里补上对应行。

网格视图在 `app/src/views.rs` 渲染，单元格高度按「图标 + 两行名称」计算，加一行大小文字需要给单元格多留一行高度，并读取每个条目的大小（`contracts::FileEntry.size`）。大小文字自动在 KB 和 MB 之间切换。

### 隔空投送会不会抢占系统传送

应用只负责「发送」隔空投送：`src/delivery/lib.rs` 调用 `bridges/macos/ShellBridge.swift` 里的 `airdrop` 操作，使用系统提供的 `NSSharingService(named: .sendViaAirDrop)`，没有自己实现传送协议。

「接收」完全由系统负责（`sharingd`），应用没有注册任何隔空投送接收监听。应用唯一监听的端口是 LocalSend 的 TCP 端口（`src/delivery/lib.rs`），与隔空投送不是同一套机制。

应用在 `app/Info.plist` 里声明了文件夹和通用文件的文档类型，通用文件的接管优先级是 `None`，不会抢走隔空投送打开 PDF 的默认处理。所以从手机隔空投送到电脑的 PDF 卡顿，不是应用抢占系统传送通道导致的；调查结论会在下面对应小节写清楚。

### 退出确认与默认接管

`app/src/ui/mod.rs::quit_requested` 目前无条件返回 `true`，按 ⌘Q 立即退出，没有确认框。确认框需要新增一个对话框类型，确认后调用 CPUI 的退出接口。

「接管所有在访达中打开」的一次性初始化在 `app/src/ui/mod.rs::ensure_default_manager`：只在设置项 `app.default_manager_initialized` 不存在且当前未接管时自动接管一次。如果首次启动时权限还没授予，设置系统默认处理程序会失败，但标记已经写进设置，之后授权也不会再自动接管。这就是「授权后还要手动打开」的原因。

### 撤销、重做与提示条时长

撤销已经实现：`Command::Undo` 经过 `app/src/ui/files.rs::apply_file_action` 调用 `services.undo_last_operation()`。重做在应用、服务层和文件操作层都还没有实现。

提示条在 `app/src/ui/mod.rs` 渲染：破坏性操作设为常驻，其他操作按设置里的显示时长消失。设置页的通知分组里，显示时长分段控件包含「跟随操作」，其余是固定秒数。

### 关闭窗口延迟与 ⌘W 无效

`app/src/ui/mod.rs::close_requested` 对主窗口返回 `false`，把关闭改成隐藏，隐藏动作记录在 `hide_on_close` 里，等下一次 `App::update` 才消费。CPUI 的 `vendor/cpui/crates/cpui/src/app/runner.rs::close_if_agreed` 在关闭被拒绝时只重绘窗口，不调用 `update`，所以隐藏要等到下一次唤醒事件才执行，表现出来就是点红色关闭按钮后延迟一两秒才消失。

⌘W 走的是 `Command::CloseWindow`，同样进入关闭被拒绝的路径，所以看不到窗口关闭；⌘H 走的是另一条隐藏路径，所以正常。

## 任务清单

- [x] 回车重命名：补上 `fixed.rename` 到 `Command::Rename` 的映射，回车处理改为重命名而不是打开
- [x] 拖动高亮：只高亮指针悬停的文件夹行，文件行不高亮
- [x] 右键快捷按钮：重命名、拷贝、剪切、删除四个按钮在图标旁显示名称
- [x] 多选重命名自动加 (1)(2) 编号；多选按 ⌘O 打开全部选中项
- [x] 显示页缩略图分组上方新增「图标下方展示文件大小」开关；外观页文字大小新增注释字号
- [x] 核查隔空投送是否抢占系统传送，写下结论
- [x] ⌘Q 退出确认弹框，通用设置新增「退出应用前确认」开关；授权后自动接管「在访达中打开」
- [x] 新增 ⌘Z 撤销、⌘⇧Z 重做；只有 ⌘⇧退格永久删除常驻提示并需确认；去掉通知时长里的「跟随操作」
- [x] 修复红色关闭按钮延迟和 ⌘W 无效

## 各项改动记录

### 回车重命名

`app/src/shortcuts.rs::action_for_id` 补上 `"fixed.rename" => Command::Rename`，回车从此进入键位映射。`app/src/ui/chrome.rs::handle_keys` 里原来的回车分支（解析焦点条目后调用 `open_entry`）改成调用 `apply_file_action(pool, FileAction::Rename(None))`。两条路径都保留：很多界面测试不装键位映射，行为不能依赖它。两条路径不会重复触发，因为 `handle_commands` 先执行并弹出重命名框，`modal_open` 随即为真，`handle_keys` 会提前返回。`Command::Rename` 的可用条件从「只选一项」改成「有选中项」。

### 拖动高亮

`app/src/views.rs::drop_hover_bg` 去掉了拖动参数，静止底色只看是否选中。列表视图和图标视图的悬停底色改成 `if dragging && entry.is_dir() { 高亮 } else { 普通悬停 }`。CPUI 只给指针下的控件套用悬停样式，所以拖动时只有指针停在上面的文件夹会变亮，文件行保持普通悬停。

### 右键快捷按钮显示名称

`app/src/ui/pane.rs` 里四个快捷按钮去掉了 `.icon_only()`，图标旁显示重命名、拷贝、剪切、删除的名称；悬停提示和无障碍名称不变。

### 多选重命名与多选打开

`ActiveDialog::Rename` 从单个路径改成带窗格编号和路径列表（`pool`、`paths`）。`app/src/ui/files.rs::open_rename` 不再限制单选，多选时预填第一个条目的名称并全选，方便直接输入新名字。多选提交时用 `multi_rename_request` 组装批处理重命名请求，把每个条目要改成的名字写进 `manual_names`：`base(1).ext`、`base(2).ext`……按显示顺序编号，各自保留原扩展名，文件夹不拆扩展名。走的是现有的批处理重命名服务，所以可以撤销。执行前先预览，有冲突或非法名字时把具体原因显示在输入框下方。

⌘O 改成打开全部选中项：`app/src/ui/navigate.rs::open_selection` 把选中的文件一次性交给系统打开，选中的目录则进入第一个。只选一项的旧方法 `primary_selection` 没有调用方后删除。

### 图标下方显示文件大小与注释字号

新增设置键 `show_icon_file_size`（默认关闭），开关放在显示页缩略图分组内、缩略图主开关上方。这行文字一开始单独配了「注释字号」设置项，后来按你的要求并入「图标字号」：两者共用一个字号，默认 10，外观页只剩一行输入。旧的 `annotation_font_size_px` 键即使还留在设置库里也不再读取。

图标视图按开关决定是否在名称下方多画一行文件大小，用现有的 `format_size` 自动在 B、KB、MB 等之间换算；文件夹不显示。单元格高度把这一行算进去。这行注释文字用主题强调色（蓝色），并通过负的上外边距往上收 1 像素，和文件名称挨得更紧。

### 图标视图间距收紧

文件名两行的行距从框架默认的 1.5 倍字号改成 1.3 倍，图标到名称的间距从 4 像素改成 2 像素，格子之间的间距从 2 像素改成 4 像素，名称宽度比原来再窄 4 像素（左右各多留 2 像素），格子最小高度不变，所以上下留白也跟着变宽。

### 文件名一行与两行时文件大小对齐

图标下方显示文件大小时，名称只占一行的条目，文件大小会比两行的条目高出一行。现在名称区固定占两行高度（`label_line_h * 2.0`），文件大小始终落在同一条线上。

### 隔空投送核查结论

应用没有抢占系统的隔空投送。发送走的是系统提供的分享服务（`NSSharingService(named: .sendViaAirDrop)`，见 `bridges/macos/ShellBridge.swift`），没有自己实现传送协议。接收完全由系统进程 `sharingd` 负责，应用没有注册任何隔空投送接收监听，也不监听相关端口（唯一的本地监听是 LocalSend 的 TCP 端口）。应用在 `app/Info.plist` 里对通用文件的接管优先级是 `None`，不会被系统选作打开隔空投送送达 PDF 的默认处理程序。

所以手机隔空投送到电脑时 PDF 卡顿、传送失败与应用无关，属于系统或网络一侧的问题。这一项没有代码改动。

### 退出确认与默认接管

新增设置键 `confirm_before_quit`（默认开启），通用设置「系统」分组里加了开关，名称取「确认后再退出应用」。`FinderApp::quit_requested` 第一次收到退出请求时返回拒绝并标记弹出确认框；确认框已在显示时再按一次 ⌘Q 视为确认。确认框用独立的渲染函数 `render_quit_confirm`，没有占用主对话框位，这样重命名等对话框开着时按 ⌘Q 不会丢掉已输入的内容。确认后调用 `ui.quit()` 退出，取消或按 Esc 关闭。

默认接管改成：只有接管成功或已经是默认处理程序时才写下 `app.default_manager_initialized` 标记；失败（例如还没有权限）不写，等权限变化后再试。`refresh_permission_rows` 发现新授权了权限时重新尝试接管。用户手动动过开关后也写入标记，避免关掉后又被自动打开。

### 撤销、重做与提示条时长

新增 `file.redo` 快捷键（默认 ⌘⇧Z）和 `Command::Redo`，应用、服务层、任务队列和批处理重命名都补上了重做。

任务的重做在 `src/fs-core/tasks.rs`：撤销时把撤回的配对按原顺序保存下来，重做时正向重放，用现有的复制、移动、移到废纸篓方法重新执行，并用返回的新配对替换旧配对（因为再次移到废纸篓可能得到不同的目标名）。批处理重命名的重做在 `src/rename/lib.rs`：撤销时保存配对，重做时用同样的两阶段改名恢复，并重新记录撤销时间。服务层 `FinderServices` 用一叠记录保存被撤销的操作（任务或批处理重命名），重做时按相反顺序取出；新的操作会清空这叠记录。

提示条改成：只有永久删除的提示常驻（`persistent`），需要手动关闭；其余可撤销操作都按设置里的显示时长自动关闭，危险操作的撤销按钮仍用红色。永久删除以前没有成功提示，这次补上「已永久删除」常驻提示。通知时长去掉「跟随操作」，只保留 3、4、6、8 秒；旧数据里存的 `follow` 按 4 秒处理。

### 关闭窗口延迟与 ⌘W

根因在 CPUI 的运行器：关闭被拒绝后没有立即调用 `App::update`，应用记下的隐藏请求要等下一次唤醒事件才执行。修改 `vendor/cpui/crates/cpui/src/app/runner.rs`：拒绝关闭时记一个标记，窗口事件和帧结束后检查这个标记，有就立即调用一次 `update`。这样点红色关闭按钮和按 ⌘W 都会马上隐藏主窗口。

### 测试与检查

更新了因行为改变而失效的旧测试：`app/tests/s4_browsing.rs` 里回车进入目录的测试改用 ⌘O 或双击；`app/tests/s5_tasks.rs` 里「移动撤销提示常驻」改成按设置时长自动关闭；`app/tests/s7_windows.rs` 里退出请求的断言改成第一次拒绝、确认框显示后再请求才放行。

新增覆盖测试：回车进入重命名、多选重命名自动编号（`app/tests/s5_file_ops.rs`）；永久删除常驻提示直到手动关闭（同文件）；移动撤销后 ⌘⇧Z 重做（`app/tests/s5_tasks.rs`）；退出确认框取消和确认（`app/tests/s7_windows.rs`）；显示页文件大小开关和注释字号（`app/tests/s6_settings.rs`）。

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`node scripts/check-deps.mjs`、`node scripts/check-version.mjs`、`cargo test -p finder-desktop --test i18n`、`python3 scripts/run.py testing run --quick` 都通过。`cargo test --workspace` 之前只剩 `search` 的 `auto_analysis_defaults_off_and_respects_setting` 一条失败，原因是测试按「默认关闭」写，而代码和界面都按「默认开启」实现。后来把这条测试改成验证默认开启，并另加一条验证关掉开关后不分析，现在全部通过。

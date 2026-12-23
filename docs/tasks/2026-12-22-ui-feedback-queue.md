---
title: UI 反馈修复队列
date: 2026-12-22
status: closed
closed: true
closed_at: 2026-12-23
assignees: [图标机制与交互, 设置页与侧栏]
source: 用户真机验收反馈
---

# UI 反馈修复队列

日期：2026-12-22
来源：用户真机验收后的 21 条待办，另有 1 条调研项保留备查。

前置：多窗口事件路由与 Arke 图标两轮改动已完成、尚未 commit，本批任务在其之后执行。两条并行轨道分别交给「图标机制与交互」与「设置页与侧栏」两个会话，各自完成后跑四项检查并回报路由会话。

## 并行分工

| 轨道 | 会话 | 任务数 | 主改范围 |
| --- | --- | --- | --- |
| A 行为、交互与图标机制 | 图标机制与交互 | 11 | `src/*` 领域层、`app/src/ui/{pane,navigate,startup,panels}.rs`、`app/src/icons.rs`、`app/assets/icons/`（除 locate 与 settings-*） |
| B 设置页、侧栏 UI 与文案 | 设置页与侧栏 | 10 | `app/src/settings_ui.rs`、`app/src/ui/{settings,chrome,home}.rs`、`app/locales/*`、`vendor/cpui/`、`app/assets/icons/{locate,settings-*}.svg` |

### 协调规则

- 轨道 A 不编辑 `app/locales/*` 与 `vendor/cpui/`；需要新文案时把 key 和四种语言文本交给轨道 B 统一落盘。
- 轨道 B 不修改 `src/*` 领域契约与 `app/src/icons.rs` 的 `Composite` 光栅化逻辑。
- 任务 A7 含「设计」页打开方式下拉框（在设置页文件里）：动手前先确认轨道 B 未在改该文件，或放到 A 快结束时做；右键、Option 变体、Cmd+I 三处在 A 的常规文件里，先做。
- 任务 B8 放轨道 B 最后；若任务 A1 尚未完成，先做 B 内部其他项。
- B9 磁盘存储口径任务允许轨道 B 修改 `src/system/lib.rs` 与 `src/contracts/disk.rs`（原生容量 API 口径统一）；轨道 A 本批不碰这两处，如 A11 需要原生代码优先放 settings crate 或 fs-core，确有冲突先报路由会话。
- 每完成一条勾选对应复选框；未完成的不勾。

## 轨道 A：行为、交互与图标机制（会话：图标机制与交互）

### A1 侧栏容器项重复：磁盘与挂载同时出现

- [x] 已完成

Docker Desktop / Rancher Desktop / OrbStack 等容器运行时，其虚拟磁盘同时出现在侧栏「磁盘」和「挂载」两组，且选中一项另一项也跟着高亮（同一数据源渲染了两遍）。

决定：**只保留在「挂载」组**，「磁盘」组不再列出容器/虚拟机的已挂载卷。排查选中高亮联动是否源于同一路径的重复条目，去重后自然消失。

挂载条目的图标换成 `refs/ui-feedback-19-container-icons.png` 的样式；若现有图标集没有对应形状，在 `app/assets/icons/` 新增并保持 24×24 规范（通用字形 `stroke="currentColor"`）。

### A2 目录失效时状态栏报错并跳转初始位置

- [x] 已完成

文件夹路径被删除或推出后，窗格底部状态栏显示「NotFound: No such file or directory (os error 2)」。期望：检测到当前目录已不存在时，不再把原始错误抛到状态栏，直接跳转到设置页里配置的初始位置目录。

### A3 常用位置拖拽缺少拖动视觉反馈

- [x] 已完成

两处补齐「抓住图标+文字的半透明拖拽幽灵」：

- 侧栏「常用位置」内的预设图标/固定文件夹重新排序拖动时，目前只有鼠标指针变成抓住态，没有跟随鼠标的拖拽幽灵控件。
- 从窗格拖动文件夹到「常用位置」快速固定时，同样没有拖拽幽灵。

参考窗格间拖动文件已有实现（拖拽幽灵 + 松手动画），复用同一套机制。

### A4 缩略图类型覆盖

- [x] 已完成

image、webimage 等图片类型全部纳入缩略图；开关开启后真实渲染缩略图而不是占位图标。改动点在文件类型到缩略图策略的映射（`src/` 领域层）与视图渲染条件（`app/`）两处。设置页「显示-略缩图」的开关布局由轨道 B 处理，此条只管类型映射与渲染。

### A5 文件夹图标统一为一套

- [x] 已完成

现状两套：窗格用 `folder.svg`，侧栏用 `folder-sidebar.svg`（同一图形放大 1.25 的版本，见该文件内的 `scale(1.25)` 变换）。统一：

- 删除 `folder-sidebar.svg` 及全部引用，侧栏、窗格、右键菜单等所有位置都用 `folder.svg`。
- 把 `folder.svg` 图形在 24×24 viewBox 内的四周留白稍微减小（图形整体放大约 1.1–1.15，向 2–22 边界收拢），使侧栏小尺寸下观感与现在接近；**渲染尺寸一律不变**。
- 跑 i18n/图标测试，确认没有残留 `folder-sidebar` 引用。
- **先于 A6 做**：A6 的替身徽标要叠在统一后的文件夹图标上。

### A6 替身/软链接专属图标

- [x] 已完成

macOS 替身（alias 文件）、符号链接（文件夹/文件的软链）目前无专属图标，走 `ft-generic` 兜底。任务：

- 类型识别：在文件条目描述符构建处识别 symlink 与 alias 文件，产出 `IconDescriptor::Composite { base, badge }`（`base` 用被指向类型的常规图标，角标为替身徽标）。
- 徽标采用**访达同款：左下角小箭头**（最终样式见 `refs/ui-feedback-26-alias-badge-curved.png`：**深色箭头、白色描边、箭尾是弯曲的弧线**，朝右上 ↗，无圆盘底；`refs/ui-feedback-23-alias-badge-finder.png` 为最初参照，`refs/ui-feedback-22-alias-badge-project.png` 仅作对照）。
- 徽标**动态合成，不预制合体 SVG**：base 图标随指向类型变化（folder/ft-* 全系列），预制会组合爆炸；在光栅化阶段把徽标画在 base 左下角（约占 base 边长 1/3，内距约 2px）一次画完。`Composite` 缓存键带上徽标名即可。徽标本体是一个独立小 SVG（深色箭头 + 白色描边，箭尾弯曲，见 `refs/ui-feedback-26-alias-badge-curved.png`）。
- 渲染：`app/src/icons.rs` 的 `Composite` 分支目前丢弃角标（见 `cpui-icon-mapping.md`），这次实现角标合成。

### A7 打开方式下拉框补应用 logo

- [x] 已完成

四处「打开方式」下拉框目前只列应用名，没有应用图标；原生 Finder 和原方案都是图标+名称并排：

- 右键菜单「打开方式」；按住 Option 变成的「默认打开方式」。
- `Cmd+I` 简介窗（信息面板）里的打开方式。
- 「设计」页里的「默认打开方式」（改前按协调规则确认该文件无并发编辑）。
- 复用现有 `IconDescriptor::AppIcon` 的 NSWorkspace 位图加载与缓存，图标与名称并排、基线对齐；若三处取图标方式重复，沉淀一个共享辅助函数。

### A8 窗格间分隔条拖动调宽高

- [x] 已完成

现状只支持左侧栏与窗格边界、以及窗格四至的宽度调整；窗格与窗格相邻处（左右、上下）不能拖动。方案决定：**每列宽度独立可调 + 每列内部行高独立可调**。理由：现有布局模板（如主左+右两行）本身就有列内分隔，天然对应「列宽 + 列内行高」两级分隔条模型；统一行列宽度会把两列锁成同宽，实际使用几乎总想要一宽一窄。实现上复用 cpui 既有分隔器（无边框可调分隔器已在 cec1227 落地），按布局模板登记各分隔条的可拖轴与比例范围，比例存入窗格布局状态并随会话恢复。

### A9 窗格多选交互与英文快速检索

- [x] 已完成

用户真机反馈的四点窗格交互缺陷：

- **多选取消**：在窗格中按 Shift / Command 多选文件后，按 ESC 不能取消选中，点击窗格空白处（非其他条目）也不能取消选中；两处都要能清空当前窗格选择。
- **拖动框选**：不能通过拖动（框选）来多选文件夹和文件；补齐从空白处按下拖动拉出选框、命中条目加入多选的能力。
- **英文输入法快速检索（type-to-search）**：窗格聚焦时直接敲英文字母无法快速定位文件，原生访达可以。实现按字母键在短时间窗口内累积输入串，按前缀匹配当前目录条目并定位/选中；匹配时**忽略以点开头的文件夹和文件的前导点**（例如输入 `git` 能命中 `.gitignore`、`.github`），非英文按键不触发。

### A10 Command+Shift+Backspace 永久删除必须弹框确认

- [x] 已完成

用户要求：永久删除是**不可逆**操作，必须弹确认框，用户确认后才能删。它在普通窗格直接生效（不需要先进入废纸篓），行为相当于在普通删除（Command+Backspace / Fn+Delete，已有确认框）的基础上进一步强化为直接永久删除。

默认快捷键定为 **`cmd+shift+backspace`（Command+Shift+退格）**，不走访达的 Option+Command+Delete：Option 在 Windows 上对应 Alt，跨平台语义不一致；用户如需其他组合可在快捷键设置面板自行修改。

现状核查：当前快捷键表里没有永久删除绑定（`app/src/logic/shortcuts.rs` 只有 `file.delete` = `cmd+backspace` 与 `fixed.delete` = `delete`，都映射到 `FileAction::Delete` 进废纸篓；`matches_shortcut` 修饰键完全匹配）。永久删除目前只有废纸篓内右键菜单入口，且已经走 `confirm_permanent_delete` 弹框。

任务：新增 `file.deletePermanent` 快捷键定义（默认 `cmd+shift+backspace`，可在快捷键设置中编辑），在普通窗格与废纸篓都映射到新的永久删除动作；触发后无论当前是否在废纸篓都必须调用 `confirm_permanent_delete` 弹框（文案是永久删除警告，不受普通删除确认开关影响，始终弹），确认后才执行 `delete_permanent`。禁止把它映射到普通 `FileAction::Delete`，也不得先移入废纸篓。补一条测试覆盖「普通窗格按 Command+Shift+Backspace 打开永久删除确认框、未确认不删除、确认后不经过废纸篓直接 delete_permanent」。

### A11 应用原生图标加载提速（替换 osascript/JXA 子进程）

- [x] 已完成

现状调研结论：`src/settings/launch_services.rs` 的 `run_script` 每次调用都启动 `/usr/bin/osascript -l JavaScript -e SCRIPT` 子进程，JXA 脚本里 `NSWorkspace.sharedWorkspace.iconForFile(path)` → `TIFFRepresentation` → `NSBitmapImageRep` → `CGBitmapContext` 重绘 256 → PNG → base64。慢因：每次图标未命中都冷启动 osascript/JXA（数百 ms 到 1s）；`icon_fetch_lock` 全局串行；单路径 `icon_for_path` 也是 1 个进程/图标；`apps`/`default`/`bundles` 各起进程，`fill_app_icons` 再起一轮；256px PNG base64 体积大；内存缓存仅 256 项/8MB，未命中就回 JXA；文件列表 `.app` 图标走 `icon_for_path` 同样每次新进程；`open_with_apps` SQLite 只缓存已配置应用。

方案（目标同批 50 个应用图标从数秒降到 <100ms，约 100 倍）：

1. 在进程内用 `objc2-app-kit` / `objc2-foundation` 直接调用 `NSWorkspace.iconForFile`、`NSBitmapImageRep`、`NSData`，彻底去掉图标路径上的 `osascript` 子进程（settings crate 加 macOS target 依赖；若依赖方向检查不允许，可把原生实现放到已有 objc2 依赖的 crate 并通过 contracts trait 暴露）。
2. 图标尺寸降到 64/128px（下拉行与列表足够，Retina 取 128），不做 256px 重绘与超大 base64。
3. 缓存：内存 LRU + 磁盘缓存（按路径/bundle id + mtime 存 PNG 字节或 SQLite blob），首次之后零系统调用；`icons_for_paths` 按路径去重并发抓取，去掉全局串行锁；应用侧按路径缓存解码后的 `Bitmap`。
4. `apps`/`default`/`bundles` 查询与图标分离，候选应用一次性批量并行取图标，不重复起进程；`icons_for_paths` 单次调用完成全部路径。
5. 与 A7 联动：打开方式下拉框图标直接走新通道；补基准/测试记录冷启动与缓存命中耗时。

### 轨道 A 调研记录

开工前逐条读过的代码与结论，实现过程中如有出入在此补更新。

**A1 侧栏容器项重复。** 侧栏数据在 `app/src/ui/chrome.rs` 的 `sidebar()` 里拼装：先把 `home.disks` 与 `tools.disks` 合并去重成 `disks`（约 620 行），再按 `is_disk_image` 拆出 `disk_images` 并从 `disks` 移除；容器挂载来自 `self.container_mounts`（`detect_container_mounts()` 的结果），在「挂载」组渲染。根因是 `list_disks` 把 OrbStack 的虚拟卷 `OrbStack:/OrbStack → ~/OrbStack` 也当普通卷返回，而容器探测又单独返回同一条挂载，两个 `sidebar_item` 用同一个路径字符串作选中值，`current` 相等就同时高亮。修法：用 `container_mounts` 的 `path` 过滤 `disks`，只保留「挂载」组。图标参照 `refs/ui-feedback-19` 是显示器轮廓（屏幕 + 底座），仓库里 `app/assets/icons/monitor.svg` 形状完全一致，直接复用，不新增 SVG。

**A2 目录失效跳初始位置。** 加载失败在 `app/src/ui/navigate.rs` 的 `start_load` 里转成 `AppEvent::DirFailed { pool, seq, path, message }`，`app/src/ui/pump.rs` 只把 `message` 塞进 `pane.error`，状态栏（`chrome.rs` 末尾）原样打印，所以出现 `NotFound: … (os error 2)`。方案：事件改为携带错误码（取 `AppError::code`，与 `src/contracts` 的既有错误模型一致），`pump` 遇到 NotFound 时把窗格跳到 `startup::default_start_path()` 并清空 `pane.error`，其余错误照旧显示。不靠匹配错误字符串前缀判断。

**A3 拖拽幽灵。** `app/src/views.rs` 里拖动文件只做了 `drag_source` + 落点高亮，全仓没有任何 `ui.drag_preview` 调用——任务描述的「窗格间已有拖拽幽灵」在当前代码中并不存在，这次是首次接入。侧栏常用位置行在 `chrome.rs`（约 690–800 行）已挂 `drag_source(&response, || FavoriteDrag { token })` 与两种 `drop_target`；`FavoriteDrag` 定义在 `app/src/ui/mod.rs`，只有 `token`，预览要显示图标和名字，需要补字段。实现：在 `ui()` 末尾、所有窗格渲染完之后，按 `ui.drag_payload::<DragPaths>()` 和 `ui.drag_payload::<FavoriteDrag>()` 各调一次 `drag_preview`，内容为图标 + 首项文件名，多选时附「等 N 项」。cpui 的 `drag_preview` 自带指针旁 12 像素偏移与 0.9 透明度，松手动画也是它给的，不用另写。

**A4 缩略图类型覆盖。** 映射在 `app/src/logic/thumbnail.rs` 的 `thumbnail_category_for_icon_key`（只认 pdf/doc/sheet/slide/text/markdown/image/audio/video）与 `should_show_thumbnail`（先总开关再分类开关），渲染判断在 `app/src/images.rs` 的 `request_for_entry` 与 `app/src/views.rs` 的 `entry_bitmap`。领域侧 `src/icons/classify.rs` 的 `file_type_key` 已把 svg、ico、icns、raw、heic、webp 等归到 `image`，`KNOWN_KEYS` 里没有 `webimage` 这个 key，原 TS 前端也没有——任务里的「webimage」在本仓库没有对应类型，实际要覆盖的是 `image` 全量。已放行却仍显示占位图标的情况来自两处：`AppIcon`/`Composite` 只有在总开关下才请求，以及软链指向的图片被当普通条目分类。修法以「按最终 base 图标判定分类」为准，让指向图片的软链也走图片分类开关。

> 实现更新：`src/icons/classify.rs` 与 `src/fs-core/thumbnails.rs` 各写了一份图片扩展名表，前者只有 20 个、后者能生成缩略图的 63 个（jxl/avif/jp2/heic 变体、各相机 RAW 等），漏掉的格式落到 `generic` 不进图片分类。已把表收到 `src/contracts/icon.rs`（`RASTER_IMAGE_EXTENSIONS`/`SVG_IMAGE_EXTENSIONS` 与判定函数），`classify` 与 `fs-core` 共用；`src/tests/icons/classify.rs` 加测试守住两边一致。`app/src/images.rs::request_for_entry` 改为先剥掉 `Composite` 找到最终 base 再判断 `.app` 与分类，补了「替身指向图片仍走图片开关、替身指向应用仍走应用图标」单测；`thumbnail_category_for_icon_key` 的 `webimage` 映射保留轨道 B 的改动。

**A5 文件夹图标统一。** `folder-sidebar.svg` 是同图形外包 `translate(12 11.9) scale(1.25) translate(-12 -11.9)`，引用点在 `chrome.rs` 的两处 `glyph_for(ui, "folder-sidebar", …)`。方案：`folder.svg` 外包一层 `translate(12 12) scale(1.12) translate(-12 -12)`（图形落在 2–22 左右），删掉 `folder-sidebar.svg` 与引用，渲染尺寸不动。连带影响：`app/tests/s5_drag_drop.rs` 的 `pinned_folder_icon_size_matches_preset_and_has_unpin_button` 依赖旧图标的 1.25 放大，断言要按「统一后仍 15×15、与预设同尺寸」重写；`app/tests/s4_browsing.rs` 里「folder 不含 currentColor」等断言仍然成立。

> 实现更新：`folder-sidebar.svg` 已删除，`chrome.rs` 常用位置与自定义分组两处改用 `folder`，`FavoriteDrag` 的 icon 也统一为 `folder`；`folder.svg` 外包 `translate(12 12) scale(1.12) translate(-12 -12)`。`docs/artifacts/icons.html` 预览页同步删除该条目并更新 folder 的图形。`s5_drag_drop` 测试改为断言文件夹图标在 15px 槽位内水平铺满、高度 12–15px，并断言 `icon_svg("folder-sidebar")` 为 `None`。

**A6 替身与软链图标。** 契约在 `src/contracts/icon.rs` 已有 `Composite { base, badge }`，但两处都丢弃角标：`app/src/icons.rs` 的 `icon_for_descriptor_source` 递归到 base 就返回，`app/src/images.rs` 的 `thumbnail_policy_icon` 同样。识别要放在 `src/fs-core/listing.rs` 的 `read_entry`：现在指向目录的软链被直接报成 `Directory`，上层拿不到「这是软链」的信息，需先用 `symlink_metadata().file_type().is_symlink()` 判定，再按目标类型选 base 并包 `Composite`；别名文件用 bookmark 文件头（前四字节 `book`）识别，目标类型用 `NSURL::URLByResolvingAliasFileAtURL`，fs-core 已有 objc2 依赖，`native_trash` 是可照抄的用法。光栅化侧在 `app/src/icons.rs`：缓存键 `IconKey` 增加徽标名，合成时把徽标位图画到左下角（最终尺寸约 base 边长 1/3、内距约 2px）。徽标最终样式按 `refs/ui-feedback-26-alias-badge-curved.png`：深色箭头 + 白色描边、箭尾弯曲、朝右上 ↗、无圆盘底。`Composite` 的现有测试断言「输出等同 base」，要改为断言带徽标。

> 实现更新：`src/fs-core/listing.rs::read_entry` 对软链（`symlink_metadata` 判 `is_symlink`，目标路径用 `canonicalize`）和替身（`is_alias_file` 读前四字节 `book`，8KB 以上不探测；目标用 `NSURL::URLByResolvingAliasFileAtURL_options_error` + `WithoutUI|WithoutMounting` 解析）按目标路径与类型调 `classify`，再包 `Composite { base, badge: "alias" }`；`AppIcon` 不叠角标；指向目录的软链 `kind` 仍是 `Directory`（导航语义不变）。徽标资产为 `app/assets/icons/alias.svg`（深色圆底 + 白色箭头，24×24，无 `currentColor`，故不进通用字形清单）。`app/src/icons.rs` 的 `IconKey` 加 `badge: Option<String>`，`cached_icon` 在光栅化后把徽标按 `px/2`（最小 8px）画到左下角内距 1px 处，按非预乘 RGBA 的 source-over 混合；`icon_for_descriptor_source` 的 `Composite` 分支传徽标名。`app/src/images.rs::request_for_entry` 先剥 `Composite` 找 base 再判断。测试：fs-core `list_dir` 三条（目录软链、文件软链、替身），`app/src/icons.rs` 的 `composite_draws_badge_in_bottom_left_corner`，images 的替身分类测试。

> 修复更新：真机又反馈徽标样式不对——原来画成大黑圆盘 + 白色箭头指向左下（↙），与访达参照图不符。按参照图（`docs/tasks/refs/ui-feedback-23-alias-badge-finder.png`）重画 `alias.svg`：去掉深色圆盘，只画一个白色实心斜箭头 + 一截白杆，箭头朝右上（↗，箭头在 (20.5,3.5)、两翼 (20.5,13)/(11,3.5)、斜杆到左下 (8,16)），下面垫同一路径的深色描边（杆 4、头 1.3）保证浅底可读。`cached_icon` 把徽标尺寸从 `px/2` 缩到 `px*3/8`（最小 8px），`composite_badge` 内距从 1px 增到 2px、左下角贴合。测试改为 `alias_badge_is_small_white_arrow_pointing_up_right`：对每个尺寸取有角标与无角标两张图逐像素比对，统计徽标方块内「改动过的像素」，断言白色像素存在、深色像素少于白色（无大黑盘）、改动像素不足方块面积一半（小而克制）、白色像素质心偏向方块右上（箭头 ↗）。已验证把箭头改成 ↙ 时测试失败。前面的「多乘一次 255」反预乘修复保留。
> 修复更新（第二次）：真机再次反馈箭头样式不对（`refs/ui-feedback-27-alias-badge-current.png` 为当时效果：白色直线箭头、箭尾不弯）。最终样式以 `refs/ui-feedback-26-alias-badge-curved.png` 为准：**深色（黑）实心箭头本体 + 外圈细白描边，箭尾为弯曲弧线（二次贝塞尔 `M17.3 8.9 Q9.5 12.2 6.8 17.9`），指向右上 ↗，无圆盘底**。`alias.svg` 已按此重写：弯杆白描边 5.6 / 黑本体 3.2，箭头三角外沿白描边 2.6，消除箭头与杆的割裂。徽标尺寸维持 `px*3/8`（约 base 边长 1/3）、左下角内距 2px。测试改为 `alias_badge_is_dark_arrow_with_white_outline_pointing_up_right`：24/32/48/64px 下差分断言有深色箭头本体、深色像素不足半块、≥32px 有白色描边像素、改动像素不足方块 3/4、质心偏向右上。

**A7 打开方式应用 logo。** 三处文字菜单在 `app/src/ui/pane.rs`（右键「打开方式」子菜单约 447–547、首层置顶应用约 716–773、背景菜单约 950–976），cpui 的 `menu_item` 与 `submenu` 都支持 `.icon(IconSource)`，直接给位图即可。Cmd+I 信息面板在 `app/src/ui/panels.rs` 约 991–1037，用的是 `ui.select`，它只接受「值 + 文本」，不支持图标，需要改成 `dropdown_menu` + `menu_item().icon()` 自绘；设置页同理（`app/src/settings_ui.rs` 的 `render_open_with`）。图标数据已经在 `app/src/info.rs` 的 `AppCandidate.icon_base64` / `DefaultApplication.icon_base64` 里，解码用 `app/src/images.rs` 的 `decode_base64`，按字符串哈希做一个小位图缓存供四处共用。「设为默认」动作在 `app/src/ui/files.rs` 的 `apply_pane_action` 加分支，调已有的 `set_default_application_for_extension`。**限制**：Option 变体读不到状态——cpui 的 `Input` 只有 `shift` 与 `command`，`app/view.rs` 的 `ModifiersChanged` 也只写这两个，需要轨道 B 在 `vendor/cpui` 增加 `Input.alt` 并在该事件里填充，A 侧只读 `ui.input().alt`；文案复用现有 `ui-756`（始终以此方式打开），无需新增 key。

> 实现更新：新增 `app/src/ui/app_icons.rs`，按字符串 FNV-1a 哈希缓存 base64→`Bitmap`（上限 256 项，超限清空），提供 `app_icon_source`（无图标返回 `None`，调用方可退回字形）与 `open_with_icon`（无图标时退回 `app-window` 字形），并把扩展名提取 `open_with_extension` 也放这里。右键菜单三处（上下文子菜单、首层置顶、背景菜单）全部给应用项加位图图标；`app/src/ui/mod.rs` 加 `open_with_action(paths, bundle_id, extension, always)` 统一构造 `PaneAction::OpenWith` / 新增的 `PaneAction::OpenWithAlways`，后者在 `app/src/ui/files.rs` 先 `open_with_app` 再 `set_default_application_for_extension`。按住 `ui.input().alt` 时菜单标题换成 `ui-756`。信息面板 `app/src/ui/panels.rs` 把 `ui.select` 换成按钮 + `dropdown_menu` 自绘，按钮保留 `.aria_role(ComboBox)` 与 `ui-754` 无障碍名，菜单项 `.aria_role(ListBoxOption)`，末尾「其他…」项走原 `choose_other`；设置页 `app/src/settings_ui.rs` 抽出 `app_picker` 供各扩展名行共用，同样保留 `ComboBox`/`ListBoxOption` 角色。`app/src/images.rs::decode_bytes` 改 `pub` 供解码使用。测试：单元测试 2 条（扩展名提取、`open_with_action` 构造），集成测试 `s5_file_ops::option_key_switches_open_with_to_always_open_with`；既有 `s6_panels::info_panel_other_app_choice_is_handled` 与 `s6_settings::openwith_sets_default_application` 不改断言通过。

**A8 窗格间分隔条。** 布局模板在 `app/src/logic/panes.rs`：`PaneLayoutDef` 给列与行权重，`pane_area` 用 `Sizing::Grow(weight)` 建列、列内再 `Grow(row_span)` 建行，没有可拖分隔条；侧面板那条 `ui.resizable` 是现成的写法。方案：列间与列内行间都改成嵌套 `ui.resizable`，`HANDLE=5.0` 的抓取区由 cpui 提供，链式 `.borderless()` 去边框；用户拖动的结果按像素存进窗格布局状态（列宽向量 + 每列行高向量），写回 `SessionSnapshot` 新增的可选字段。快照是手写 JSON，字段新增要同步全仓 14 处结构体字面量（含测试与 `app/tests/s6_session.rs`）。取最左/最右 `Role::Splitter` 的既有测试仍成立，但多窗格下 Splitter 数量会变，要复查。

> 实现更新：`app/src/logic/panes.rs` 新增 `PaneSizes { columns, rows }`（列宽 + 每列内部行高，像素）与 `fit(def, width, height)`：形状对上当前模板就保留用户拖动值，否则按 `column_weights` 与窗口尺寸重算默认值。`app/src/ui/pane.rs` 的 `pane_area` 改成嵌套 `ui.resizable`：相邻列之间放横向无边框分隔条（`pane_columns_from` 递归），列内相邻行放竖直分隔条（`pane_rows_from` 递归），最末一栏/一行用 `fill()` 吃剩余空间，最小 140×100 像素。尺寸存进 `WindowState.pane_sizes`，用户拖动改动后 `schedule_session_save()`；`SessionSnapshot` 新增可选 `pane_sizes` 字段（序列化为 `paneSizes.columns/rows`，解析时校验为正数），`session_snapshot()`/`apply_session_snapshot()` 读写它。测试：`pane_sizes_fit_*` 单测，集成 `s4_browsing::pane_splitters_resize_columns_and_rows`（拖列分隔条变宽、拖行分隔条变高、尺寸写回会话）；`pane_chrome_layers_outline...` 的非活动轮廓搜索区间放宽到 600–760（无边框分隔条把接缝从 8px 间隙挪到 5px 手柄处）。

**A9 窗格多选与快速检索。** 选择状态在 `app/src/state/view.rs` 的 `PaneState`（`selection` 为选中路径集合，`anchor` 记多选起点），点击条目与 Shift/Cmd 多选的判定在 `app/src/ui/pane.rs` 的条目行渲染处；ESC 与空白点击目前没有对应分支——ESC 只被对话框消费，空白区没有响应区。框选需要 cpui 的拖动响应（条目区是一整个可滚动容器，需在空白按下处记录起点、拖动时按矩形命中条目）。type-to-search 目前完全不存在，cpui 的 `Input` 提供 `text` 与 `keys`，可以在窗格聚焦且无对话框时累积字母；匹配规则要在选中后滚动到可见处（`ui.scroll_to`/既有滚动调用）。前导点忽略放在匹配函数里，非 ASCII 字母不进入缓冲。

> 实现更新：新增 `app/src/logic/type_search.rs`（`TypeSearch` 累积查询、800ms 窗口；`matches` 忽略前导点、大小写不敏感；`find_match` 从当前位置循环查找）并加 3 条单测。`PaneState` 新增 `type_search` 与 `marquee/marquee_moved/marquee_additive/marquee_base`；`chrome.rs::handle_keys` 在对话框未打开时先处理 `Escape` 清空选择，再在方向键之前调 `apply_type_search`（`Input.text` 里的 ASCII 字母累积、命中后 `apply_select(Replace)` 并 `pending_scroll`）。`views.rs` 的 `ViewExtras` 记录每行窗口矩形与是否按下行内，`capture_background` 改为调 `update_marquee`：空白处按下（列表控件是按下目标且未落在条目行上）才开始框选，超过 3px 阈值后按矩形与行矩形相交更新 `selected_paths`（Shift/Command 按下时与原有选择并集），松开时若未拖动且未按修饰键则清空选择；框选过程在 `pane.rs` 里用 `ui.overlay(Place::At)` 画半透明选框。新增 `PaneAction::SelectionChanged` 只触发会话写回。测试：`s4_browsing::escape_and_blank_click_clear_pane_selection`、`drag_from_blank_marquee_selects_entries`、`type_to_search_selects_by_prefix_ignoring_leading_dot`（含显示隐藏文件、非英文字母不触发、时间窗口后重新累积）。

**A10 永久删除快捷键。** 两处快捷键定义表要同步：`app/src/logic/shortcuts.rs` 的 `SHORTCUT_DEFINITIONS`（界面显示与可编辑）与 `src/settings/shortcuts.rs` 的 `DEFINITIONS`（`list_shortcuts` 口径）。`app/src/shortcuts.rs` 的 `cpui::actions!` 枚举与 `action_for_id` 管映射，`app/src/ui/chrome.rs` 里既有的 `ui.set_action_enabled(Command::Delete, …)` / `ui.action(Command::Delete)` 是同款写法。动作侧直接复用 `FileAction::DeletePermanent`：`apply_file_action` 里它总是走 `confirm_permanent_delete`（`ui.358` 文案），确认后 `execute_file_action` 调 `services.delete_permanent`，不经废纸篓，也不受 `confirm_trash` 开关影响。

> 实现更新：`SHORTCUT_DEFINITIONS` 与 `src/settings/shortcuts.rs::DEFINITIONS` 各加一条 `file.deletePermanent`（默认 `cmd+shift+backspace`，可编辑）；`Command::DeletePermanent` 加入 `cpui::actions!` 并在 `action_for_id` 映射；`chrome.rs` 按 `has_selection` 启用并分发到 `FileAction::DeletePermanent`，复用既有确认流程。集成测试 `s5_file_ops::permanent_delete_shortcut_always_confirms_and_skips_trash` 覆盖「关掉 `confirm_trash` 仍弹框、Escape 不删、确认后直接永久删除」。

**A11 应用原生图标加载提速。** 图标生成从 `/usr/bin/osascript -l JavaScript` 子进程迁到进程内 AppKit，脚本只留应用候选、默认应用、设置默认与路径查询。

> 实现更新：新增 `src/settings/icons_native.rs`，用 `objc2-app-kit` 直接调 `NSWorkspace::iconForFile` 把图标画到 128×128 的 `NSBitmapImageRep`，经 `representationUsingType_properties(PNG)` 编码成 base64；非 macOS 退化为全 `None`。每项按「路径 + 修改时间」哈希写一个 `.b64` 文件到数据库目录下的 `appicons/`（可用 `FINDER_RUST_APP_ICON_CACHE` 改位置），重启后命中磁盘缓存即零系统调用；内存 LRU 仍保留在 `launch_services::IconCache`。去掉 `icon_fetch_lock` 全局串行锁，`icons_for_paths_impl` 按去重后的路径并行抓取。`launch_services.rs` 的 JXA 脚本删掉 `pngBase64`/`ICON_SIZE`/`icons` 模式，`default_application` 与 `bundle_infos` 改为返回信息后再经 `fill_app_icons` 补图标。settings crate 加 macOS 目标依赖 `objc2-app-kit`/`objc2-foundation`（`Cargo.lock` 随之更新）。基准（`FINDER_RUST_ICON_BENCH=1 cargo test -p settings -- --ignored --nocapture icon_bench`）：50 个系统应用图标冷启动 68ms、磁盘缓存命中 0.7ms；`FINDER_RUST_LS_SMOKE=1 cargo test -p settings` 的候选与图标冒烟用例通过。

**轨道 A 收尾**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p finder-desktop`、`python3 scripts/run.py testing run --quick` 全绿后向路由会话回报。

## 轨道 B：设置页、侧栏 UI 与文案（会话：设置页与侧栏）

### B1 设置页-通用

- [x] 已完成

- 「系统」组里标注「已接管，待重启生效」的开关，说明文字有歧义（重启电脑还是重启应用？）。文案明确为「重启应用后生效」，并改成红色或蓝色强调色。
- 「文件夹访问权限」区整块重做：按 macOS 实际权限逐项列出，一项一行 + 一个开关（例如：辅助功能 Accessibility、完全磁盘访问、文件与文件夹/Documents/Desktop/Downloads 等），点开关直接跳转对应的系统设置面板并如实反映当前授权状态。现在这版「选择文件夹」的实现脱离实际且不生效，删除。

### B2 设置页-显示

- [x] 已完成

- 「默认窗格布局」目前是 5 个下拉框控件，改成和「升序/降序」一致的分段控件（segmented）样式。
- 「略缩图」（缩略图）开关下方的子选项没有缩进层级关系：调整布局，开关下的子选项缩进，明确是子项。**这个缩进样式是 B8 LocalSend 子项的参照，先做。**
- 缩略图类型的开关覆盖与轨道 A 的 A4 联动：A4 把 image/webimage 等纳入映射，此条确认设置页展示与开关对全部图片类型生效。

### B3 设置页-侧栏

- [x] 已完成

- 「常用位置」下的「Macintosh HD」是必选项，不需要开关控制，从开关列表中移除，固定显示。
- 按钮高度统一：窗口及设置页中的红色、蓝色、灰色按钮高度一致，且整体比现在矮一档（参考系统控件高度），视觉更协调。

### B4 设置页-快捷键

- [x] 已完成

分组名 label 错误绘制进了选项表格内部，应在表格上方独立一行。

### B5 设置页-关于

- [x] 已完成

- 版本号、仓库地址、用户数据三个数据库路径合并为一项「用户数据」：label 显示数据位置路径，右侧一个「打开路径」按钮。
- 仓库地址改为可点击超链接，跳转浏览器。
- 新增自动检查更新：启动/进入关于页时从远程仓库拉取最新版本；发现新版本提供下载，下载完成后弹出「重启并更新」确认框，按钮文案用「重启并更新」（替换现有的「检查更新」）。

### B6 Toast 通知收窄与设置入口

- [x] 已完成

移动/删除等操作在**窗口**右下角弹 toast（截图 `refs/ui-feedback-20-toast.png`）。现状：宽度固定 360 逻辑像素（随字号档位缩放），普通 4 秒、带「撤销」动作 8 秒，最多同时可见 3 条，常量在 `vendor/cpui/crates/cpui/src/ui/toast.rs`（`WIDTH`/`DURATION`/`DURATION_WITH_ACTION`）。

- 宽度收窄到约 280 逻辑像素（改 `WIDTH` 常量，cpui 在 vendor 内可直接改）；确认窄窗口回退（`NARROW` 以下占满）不受影响。
- 可撤销 toast 的「撤销操作」按钮按操作性质着色：危险操作（删除、移动、覆盖式粘贴等）用危险红，普通可撤销操作（重命名等）用强调蓝。当前 `Toast` 的 action 按钮是默认中性小按钮（`toast.rs:672-681`），需要给 cpui 的 `Toast` 增加动作按钮色调接口，并在 `app/src/ui/mod.rs` 的 `PendingToast`/调用点区分危险与普通操作传入。
- **危险操作的可撤销 toast 不自动关闭**：用 `Toast::persistent()`，直到用户点「撤销操作」或手动关闭才消失（现状带动作的 toast 8 秒后自动关，关掉后只能去废纸篓找回来，体验差）。普通可撤销 toast 仍按 8 秒自动关闭（或遵循设置时长）。
- 设置页**塞进「通用」页**，新增「通知」小节（不单开侧栏页）。可管理项：显示时长（如 3/4/6/8 秒或「跟随动作时长」）、哪些操作类目要弹 toast（文件操作/复制路径/其他）。

### B7 侧栏「最近使用」条目表格化 + locate 图标重绘

- [x] 已完成

- 三类分组（今天/昨天/最近几天之类）下的条目改用设置页主题「表格」的同款行样式（行分隔、悬浮态、统一左右内距），现在是散乱文本堆叠。
- locate 按钮图标按 `refs/ui-feedback-21-locate-icon.png` 的轮廓重绘：学习其形状，保持白色线条矢量（`stroke="currentColor"` 24×24 规范），**不要**彩色矢量。

### B8 工作台叙事统一（更名、迁移、设置页集中管理）

- [x] 已完成

用户拍板的改名与结构调整，涉及侧栏、工作台页签、设置页三处（i18n 四语言同步）。**依赖轨道 A 的 A1 完成与轨道 B 的 B2 缩进样式，放最后做。**

- 侧栏「工作台」组：**文件速递 → 「传输与共享」**（页面标题、侧栏项、相关文案与 `settings-file_delivery*` key 一并理顺）。
- **网络页迁出「工作台」，放到侧栏「磁盘」分组最底部**，并更名 **「连接服务器」**。网络页内部的「挂载」页签**保持原名不改**：经查它是真·系统挂载（SMB/WebDAV 经桥接挂载成本地卷，见 `app/src/workspace/network_ui.rs:110` 与 `src/network/lib.rs`），不是 WebDAV 同步。
- 工具页三个页签更名：**磁盘 → 「磁盘管理」、照片 → 「照片智能分析」、插件保持**。
- 设置页：**「集成」→「工作台」**，把工作台各项收进来集中管理，每项一个小节：传输与共享（菜单栏入口开关）、连接服务器（网络位置管理）、工具（磁盘管理/照片智能分析/插件，照片智能分析小节下说明文字注明「基于 macOS 内置 Vision 框架在本机完成，数据不离开这台 Mac」并把 AI 分析开关归入此节）。**LocalSend 开关下的子项（别名、接收目录、启停）缩进为子层级**，样式按 B2 的缩进处理。原「集成」页图标 `settings-integrations.svg` 视需要更名/重绘。

### B9 磁盘管理存储口径统一与详情分级

- [x] 已完成

用户反馈：工作台「磁盘管理」统计的储存空间口径与系统（macOS 设置-通用-储存空间）可能不一致，且系统储存空间看不出详情。任务：

- 口径调研与统一：`src/system/lib.rs` 的 `list_disks` 现在用 `/bin/df -kP` 取 `total`/`avail`，再用 `/usr/sbin/diskutil info` 补名称/格式/UUID 等；`DiskInfo` 字段在 `src/contracts/disk.rs`（`total_bytes`/`free_bytes`/`used_percent`）。核对 `df` 可用块与 macOS「储存空间」口径差异（APFS 容器共享空闲、可清除 purgeable 空间等），优先改用原生 API（如 `URLResourceValues` 的 `volumeTotalCapacity`/`volumeAvailableCapacityForImportantUsage`/`volumeAvailableCapacityForOpportunisticUsage`）统一口径，并在 UI 上写清「可用空间」的含义。
- 列表分级：磁盘管理首屏只展示本地磁盘、网络磁盘的概览占用（名称、容量/可用/百分比进度条），详情（格式、挂载位置、读写状态、连接方式、设备标识、UUID、容器、型号等）点击磁盘进入后再展示，不把所有字段堆在列表里。
- 不做空间清理/内存清理等危险功能，不提供一键清理按钮。
- 核对设置-通用「存储空间」小节：当前展示的是「索引与配置数据库」占用（`storage.section`），与系统磁盘储存不是同一概念；文案要明确区分，避免用户误以为是磁盘空间。
- 涉及 `src/system/lib.rs` 或 `src/contracts/disk.rs` 改动时先与路由会话/轨道 A 协调，避免并发冲突；调研结论写入「轨道 B 调研记录」。

### B10 搜索浮层（Command+K / Command+F）移除预览并重排界面

- [x] 已完成

用户反馈：Command+K 召唤的搜索浮层东西堆叠、没有重点，且不需要预览。任务：

- **彻底移除搜索浮层右侧预览**：删除 `app/src/search_ui.rs` 的 `preview` 参数、`PREVIEW_COLUMN_WIDTH`/`PREVIEW_COLUMN_HEIGHT` 与右侧预览列（约 389–399 行）；`app/src/ui/search.rs::render_search_overlay` 不再传 `render_preview_panel`；清理仅服务于浮层预览的 `sync_search_preview`、`search.preview_target` 耦合与对应测试断言（侧栏预览面板本身不受影响）。
- **重排布局**：搜索输入框作为视觉重点置顶独占一行；范围切换（当前/全局）与索引/关闭放下一行，状态与错误各占一行；五个过滤开关（拼音、搜索内容、隐藏系统文件、隐藏点文件、隐藏点文件夹）收进可展开的「筛选」区或紧凑分组，不再平铺一行挤压；结果列表占满剩余宽度和高度，行高/分组标题保持清晰。
- 保持现有键盘操作（方向键、Enter）与搜索行为不变；跑相关测试并更新文案（如需要）。

### 轨道 B 调研记录

动手前先把现状与方案落在这里，后续实现有变化再补一行。

**B1 设置页-通用**

- 位置：`app/src/settings_ui.rs::render_general`（约 325–414 行）渲染「系统」组，并在 391 行调用 `app/src/sandbox_ui.rs::render`；整个 `sandbox_ui.rs` 就是现在的「选择文件夹／撤销」授权区块，含 `REVOKE_DIALOG_KEY` 与撤销确认框。
- 现状：`SandboxState` 的授权根目录来自 `contracts::SandboxStatus`（沙盒受限时才列目录），与 macOS 系统权限无关，所以用户点「选择文件夹」并不会让系统放行。根因是它描述的是应用自己的沙盒目录白名单，不是 TCC 隐私授权。
- 方案：删除该区块的「选择文件夹／撤销」交互，改为逐项列出 macOS 实际权限（完全磁盘访问、辅助功能、桌面/文稿/下载文件夹），每行一个开关；状态用无提示方式探测——完全磁盘访问读 `/Library/Application Support/com.apple.TCC/TCC.db`（失败即未授权），辅助功能调 `AXIsProcessTrusted()`，三个文件夹用 `read_dir` 尝试。点开关用 `/usr/bin/open "x-apple.systempreferences:com.apple.preference.security?Privacy_*"` 跳系统设置。**坑**：`services.open_url` 与 `is_allowed_url` 只放行 http/https，深链接不能走服务层，只能在 `app/src/` 里用固定白名单常量直接调 `/usr/bin/open`；不碰 `src/*` 契约。
- 文案：「已接管，待重启生效」改「重启应用后生效」，改用强调色。

**B2 设置页-显示**

- 位置：`app/src/settings_ui.rs::render_display`（约 507–718 行）。「默认窗格布局」分区（key `settings-defaults`）里是 5 个 `ui.select` 下拉；缩略图总开关与 6 个子开关平铺，无缩进。
- 方案：改用 `ui.segmented(&mut value).small().aria_label(..).children(..)`（`vendor/cpui/crates/cpui/src/ui/segmented.rs`，`app/src/ui/pane.rs:1301` 已有用法）。视图/排序/分组/优先用文字段，窗格布局 12 种用 `pane-layout-*.svg` 图标段加 tooltip；排序方向本来就是分段式。子选项缩进用可复用的 `sub_group` 包装：容器左侧 2px 竖线 + `pl(16)`，后续 B8 的 LocalSend 子项直接复用。
- A4 联动：`src/icons/classify.rs::file_type_key` 把所有图片扩展名（含 svg/ico/heic/raw 等）统一映射为 `"image"`，仓库里不存在 `webimage` 这个键；因此设置页的「图片」开关已覆盖全部图片类型，只需确认 `app/src/logic/thumbnail.rs::thumbnail_category_for_icon_key` 的映射没有漏键。

**B3 设置页-侧栏 + 按钮高度**

- 位置：`app/src/logic/sidebar.rs` 的 `SIDEBAR_VISIBILITY_ITEMS`（约 422–426 行）含 `volume:/`（Macintosh HD）；`app/src/ui/chrome.rs::sidebar`（807–820 行）据 `hidden.get("volume:/")` 决定是否隐藏。
- 方案：从开关清单移除该项，侧栏固定显示；`chrome.rs` 的隐藏判断已整段删除（旧设置值不再生效，Macintosh HD 始终显示）。
- 按钮高度：CPUI `Button` 的高度取 `Theme::control_height`（32）或 `.small()` 的 `control_height_sm`（24）。设置页里一部分按钮用默认尺寸、一部分 `.small()`，造成红/蓝/灰按钮高低不一。统一到小号 24px（贴近系统控件高度），并确认 `.danger()`/`.primary()`/`.ghost()` 只改配色不改尺寸。

**B4 设置页-快捷键**

- 位置：`app/src/settings_ui.rs::render_shortcuts`（约 1349 行起）。全部快捷键组都放在同一个 `group` 卡片里，组名用 `section_title` 画在卡片内部的行中。
- 方案：每组单独一张卡片，组名作为卡片上方的独立一行（沿用 `section` 的标题＋卡片结构），组内行之间用 `ui.separator()`。

**B5 设置页-关于**

- 位置：`app/src/settings_ui.rs::render_about`；`REPO_URL` 常量与 `SettingsAction::OpenGithub`（`app/src/ui/settings.rs:1015` 调 `handle_system_action(SystemAction::OpenUrl)`）。
- 方案：把版本号、仓库、三个数据库路径合并为「用户数据」一项（展示数据目录路径 + 「打开路径」按钮）；仓库地址改为可点击链接。自动更新：`app/Cargo.toml` 没有 HTTP 客户端，但已依赖 `serde_json`，用 `/usr/bin/curl` 拉 GitHub releases 最新 tag，下载完成后弹「重启并更新」确认框。**坑**：下载与应用替换涉及签名与包结构，先只做到「发现新版本 → 下载到临时目录 → 提示重启并更新」，替换安装的落点需按打包结构确认。
- 落地：新增 `app/src/logic/update.rs`（解析 releases JSON、比较版本，纯函数）、`app/src/updater.rs`（`curl` 拉取与下载、挂载 dmg 后由游离脚本替换 bundle 并重开）；更新状态放在 `SettingsState.update`（应用级，切页不丢），`UpdatePhase` 七态驱动关于页按钮。三库路径合并成一行「用户数据」，仓库改成 `.link()` 按钮。自动检查在启动时与进入关于页时各触发一次，用 `settings.update_checked_once` 去重；只在打包后的 `.app`（`updater::running_in_bundle`）里发起，开发裸二进制不联网。测试用 `FINDER_RUST_UPDATE_URL` 指到 `file://` JSON、`FINDER_RUST_NO_OPEN` 拦住重开。

**B6 Toast 通知收窄与设置入口**

- 位置：`vendor/cpui/crates/cpui/src/ui/toast.rs`（`WIDTH = 360.0`、`NARROW = 480.0`、`DURATION = 4s`、`DURATION_WITH_ACTION = 8s`、`VISIBLE = 3`，`Toast::duration(..)` 已存在）；发出点集中在 `app/src/ui/mod.rs`（约 1035 行遍历 `pending_toasts`）。
- 方案：`WIDTH` 改 280，`NARROW` 回退逻辑不动；设置「通用」页新增「通知」小节（显示时长 3/4/6/8 秒 + 类目开关），类目在发 toast 处按来源分流。
- 落地：cpui `Toast` 新增 `action_tone(Tone)`（`toast.rs`），动作按钮按 Danger/Accent 着色；`PendingToast` 带 `destructive` 与 `category`，发提示处按「文件操作 / 复制路径 / 其他」分流，`app/src/logic/notify.rs` 解析 `toast_duration` 与三个类目开关。危险操作（移动、废纸篓、剪切式粘贴）用 `persistent()`，普通可撤销提示取设置时长（默认跟随 8 秒）。**坑**：粘贴成功会先清空剪贴板并把模式复位成 Copy，所以「是否剪切粘贴」必须在收尾前取快照，否则危险标记丢失。

**B7 最近使用表格化 + locate 图标**

- 位置：`app/src/workspace/home_ui.rs` 三组条目用 `sidebar_item` + `open_path_button` 平铺；图标 `app/assets/icons/locate.svg` 现为十字准星圆。
- 方案：改设置页卡片行样式（分隔线、悬浮态、统一左右内距）；locate 按参照图重绘成白色描边的「打开文件夹」轮廓，保持 `stroke="currentColor"` 24×24。

**B8 工作台叙事统一**

- 侧栏：`app/src/ui/chrome.rs` 里网络项从「工作区」组挪到「磁盘」（`sidebar.locations`）组末尾，文案 `sidebar.network`/`network.title` 改「连接服务器」；工作区组留下「传输与共享」（`ui.552`）与「工具」。
- 页签：`tools_ui.rs` 的 `disk.list`/`p2.tools.photos` 改「磁盘管理」「照片智能分析」，插件不变；`delivery_ui.rs` 标题随 `ui.552` 改「传输与共享」。
- 设置页：`render_integrations` 重构为三个小节——「传输与共享」（菜单栏开关 + LocalSend 开关，别名/接收目录/启停用 `sub_group` 缩进）、「连接服务器」（打开网络页入口）、「工具」（磁盘管理/照片智能分析/插件三个入口 + Vision 本机说明 + `sub_group` 里的 AI 分析开关）。新增 `SettingsAction::{OpenWorkspace, OpenToolsTab}` 负责关闭设置并跳转；入口按钮加 `aria_label`，避免一排同名「打开」按钮在无障碍树里无法区分。
- 页面标题：`settings-integrations` 键保持原 key，值改「工作台」；`p2.page.integrations` 改「工作台」。未重命名 `settings-integrations.svg`（导航图标按 `settings-<page>` 拼名，改名要动图标注册表与测试，收益不大）。
- `src/` 无改动。

**B10 搜索浮层移除预览并重排**

- 位置：`app/src/search_ui.rs`（`PREVIEW_COLUMN_WIDTH`/`HEIGHT`、`render_preview_panel`、五个过滤开关平铺）、`app/src/ui/search.rs::render_search_overlay`、`sync_search_preview` 与 `search.preview_target`。
- 方案：删掉浮层右侧预览列与仅供它使用的预览同步；输入框置顶独占一行，范围切换与索引/关闭下一行，状态/错误各一行，五个过滤开关收进可展开「筛选」区，结果列表占满剩余空间。键盘导航（方向键/Enter）与搜索请求逻辑不动。侧栏预览面板与 `SearchState` 的其它字段保持不变。

**B9 磁盘管理存储口径统一与详情分级**

- 口径：`df -kP` 的 `Available` 只算当前可分配块，不含 APFS 可清除（purgeable）空间，所以系统「储存空间」通常显示更多可用。改用原生 `URLResourceValues`（新增 `src/system/native/disk.mm` + `src/system/disk.rs`）读 `volumeTotalCapacity` / `volumeAvailableCapacityForImportantUsage` / `volumeAvailableCapacityForOpportunisticUsage`，界面「可用空间」取重要用途口径、缺失时退到机会性，再缺失才回退 `df`。`DiskInfo` 字段与 serde 不变，只换取值来源。
- 详情分级：`app/src/workspace/tools_ui.rs` 拆成概览（名称、类别标签、进度条、可用/共）与点击展开的详情（总容量、可用、读写、连接、挂载位置、格式、设备标识、UUID）；`ToolsState.selected_disk` 记录展开项，`ToolsAction::{SelectDisk, BackToDisks}` 驱动。不做任何清理/一键优化。
- 设置澄清：`storage.section`/`storage.database` 四语言改写明「应用数据，是索引与配置数据库，不是磁盘剩余空间」，避免与应用自用的数据库占用混淆。
- 无清理功能：概览与详情都不提供删除文件或清理空间的入口。

**轨道 B 收尾**：同一套四项检查全绿，更新 `CHANGELOG.md` 的 `[Unreleased]`，向路由会话回报。

## 备查（暂不做，不删）

### 右下角默认打开方式 App 角标（仅调研）

Arke 会在文件图标右下角叠加默认打开方式的 App logo。本仓库技术上可行：App 图标已有 NSWorkspace 位图加载通道（`IconDescriptor::AppIcon`），A6 会铺好角标合成机制，按扩展名解析默认打开 App 再叠加位图即可。**用户决定：暂不做，留到以后，本条不删**——文件类型图标 + 缩略图上再叠 App logo 视觉噪音大，且每个扩展名多一次系统查询。将来要做时，基建在 A6 完成后是现成的。

## 截图参照

`docs/tasks/refs/` 下：`ui-feedback-18-settings.png`（设置页现状）、`ui-feedback-19-container-icons.png`（容器目标图标）、`ui-feedback-20-toast.png`（toast 现状）、`ui-feedback-21-locate-icon.png`（locate 目标轮廓）、`ui-feedback-22-alias-badge-project.png`（替身徽标对照项目）、`ui-feedback-23-alias-badge-finder.png`（替身徽标访达方案）、`ui-feedback-24-alias-badge-rendered.png`（替身徽标错误渲染：白圆盘）、`ui-feedback-25-qspace-pane-toolbar.png`（QSpace 窗格工具条参照）、`ui-feedback-26-alias-badge-curved.png`（替身徽标最终参照：深色弯尾箭头 + 白描边）、`ui-feedback-27-alias-badge-current.png`（替身徽标当时效果：白直箭头，已否决）。改图标/控件样式前先看对应截图。

---
title: 复制移动删除、搜索与磁盘统计的性能调研
date: 2026-12-23
status: research
---

# 复制移动删除、搜索与磁盘统计的性能调研

## 结论

文件复制、移动、删除目前完全单线程串行，没有并发、没有批量系统调用；在大量小文件的场景里，每个文件要串行付出约 4 到 6 次系统调用，这是最大的浪费。大文件复制本身已经走 `std::fs::copy`，macOS 上会先尝试 `fclonefileat`（APFS 写时复制，几乎瞬时），所以同卷大文件的复制已经很快，可提升空间小；跨卷大文件受磁盘读写带宽限制，不可能提升一个数量级。

当前目录搜索每次输入停顿 120 毫秒后，都会把整个目录树重新走一遍，每个文件读两次元数据、查一次 SQLite，然后对变化的文件同步提取正文（纯文本、PDF、Office、图片 OCR），全部在同一个线程里完成。重复搜索、目录没变化时，这些工作大部分是白做的，这里有 10 倍以上的空间；首次给一个装满文本文件的大目录建索引受 CPU 和磁盘读取限制，并行化最多换来几倍，到不了 100 倍。

文件夹大小统计和文件类型统计目前**没有实现**：目录大小在信息面板和状态栏里一律显示破折号，选中多个含目录的条目时不汇总字节数。磁盘容量已经用 macOS 原生 `URLResourceValues` 读取，但每次刷新还会额外 `fork` 一次 `/bin/df`，且每 5 秒触发一次；这一块改成进程内读取能快一到两个数量级，但因为它本来就在后台线程里跑，用户几乎感觉不到，优先级最低。

「能不能提升 100 倍」的诚实回答：**重复搜索未变化目录、磁盘容量读取这两处可以接近 100 倍；大量小文件的复制/删除靠并行化加批量读取元数据，现实预期是 3 到 8 倍；大文件复制、首次全量建索引、超大目录的文件夹大小统计受磁盘带宽或元数据 IOPS 限制，数量级提升不可能。**

## 一、复制、移动、删除

### 现状

实现分三层。领域层 `src/fs-core/ops.rs` 的 `FsOps` 实现 `FileOps`，负责真正的复制、移动、移入废纸篓和永久删除；任务队列 `src/fs-core/tasks.rs` 的 `TaskRunner` 负责排队、暂停、取消、重试和撤销；应用层 `src/app-services/services.rs` 只在 `start_task`（`src/app-services/services.rs:590`）为整个任务起一个后台线程，然后调用 `TaskRunner::start`。

`TaskRunner::run_items`（`src/fs-core/tasks.rs:153`）从待办列表里一次取一个顶层条目，调用 `copy_with_control`、`move_entries_with_control` 或 `delete_to_trash_with_control`。这三个方法最后都进 `FsOps::transfer`（`src/fs-core/ops.rs:77`），里面就是一个 `for source in sources` 串行循环，每个条目调用 `transfer_one`（`src/fs-core/ops.rs:359`）。所以不管一次复制多少文件，都只有一个线程、一条顺序队列。

`copy_recursive`（`src/fs-core/ops.rs:500`）对目录逐层递归，对每个子文件先 `symlink_metadata`，再 `fs::copy`；`fs::copy` 在 macOS 标准库里会先 `open` 源文件、尝试 `fclonefileat` 克隆，失败时退回 `fcopyfile`，所以每个普通文件至少要付出「stat + open + clone（或创建目标 + 拷贝）+ 关闭」这几次系统调用，全部串行。目录本身还要 `create_dir` 和 `read_dir`。`move_recursive`（`src/fs-core/ops.rs:557`）先尝试 `fs::rename`，同卷移动是一次原子重命名，几乎没有成本；只有跨卷报 `EXDEV` 时才退回「复制后删除」，跨卷目录的每个文件都要完整走一遍上面的复制流程。

移入废纸篓在 macOS 上走 `native_trash`（`src/fs-core/ops.rs:612`），每个条目调用一次 `NSFileManager trashItemAtURL`，也是串行；永久删除走 `fs::remove_dir_all`，单个线程递归删除。冲突处理里，`KeepBoth` 通过 `unique_path`（`src/fs-core/ops.rs:463`）逐个候选名 `stat`，`Replace` 先把目标改名为备份、再改名暂存文件、最后删备份（`src/fs-core/ops.rs:391`）；`transfer_one` 每个源还会调一次 `same_canonical_path`（`src/fs-core/ops.rs:529`），对源和目标各做一次 `canonicalize`。

进度、暂停、取消都通过 `OperationControl::checkpoint`（`src/fs-core/tasks.rs:83`）实现：每处理一个文件就锁一次任务状态的互斥锁，暂停时在条件变量上等待，取消时返回错误。界面每 200 毫秒轮询一次任务快照（`app/src/ui/tasks.rs:80`、`app/src/ui/pump.rs:377`）。由于队列按顶层条目推进，复制一个包含几万文件的目录时，完成数在整个目录结束前一直不变。

任务完成后 `sync_tags`（`src/fs-core/tasks.rs:134`）对每个完成的顶层条目调用 `tags.transfer_path`（`src/tags/lib.rs:570`），每次单独 `BEGIN`/`COMMIT` 一个 SQLite 事务，且没有开启 WAL；这一步只按顶层条目计数，不是按文件计数，通常影响不大。

`bridges/macos/ShellBridge.swift` 只处理快速查看、隔空投送和文件承诺（file promise），没有原生的批量复制或移动接口；整个仓库里没有 `copyfile`、`NSFileManager copyItem` 批量接口或自建线程池。

### 主要瓶颈

| 位置 | 问题 |
| --- | --- |
| `src/fs-core/ops.rs:93` | 顶层条目串行，没有工作线程池，多核只用到一核 |
| `src/fs-core/ops.rs:500` | 每个文件固定 4 到 6 次系统调用，小文件场景元数据开销占主导 |
| `src/fs-core/ops.rs:612` | 移入废纸篓逐条调用 `NSFileManager`，未合并批次 |
| `src/fs-core/tasks.rs:153` | 进度和暂停按顶层条目推进，大目录内部无进度 |
| `src/fs-core/ops.rs:529` | 每个源做两次 `canonicalize`，批量时是额外系统调用 |
| `src/fs-core/ops.rs:463` | `KeepBoth` 重名检查逐个 `stat`，批量同名文件时可能退化 |

复杂度上没有 O(n²) 或反复 stat 同一文件的问题，主要是常数因子和单线程。

### 可优化方向与预期量级

1. **并发文件工作池**：把 `copy_recursive` 收集到的文件任务分给固定数量的工作线程（比如 `available_parallelism` 的 1 到 2 倍），每个线程独立复制文件，共享一个原子完成计数；暂停和取消仍然在文件级检查，只是检查频率按线程分布。同卷小文件复制是元数据密集型，多核并行在 SSD 上通常能到 3 到 6 倍；跨卷或机械硬盘受带宽限制，收益降到 1.5 到 2 倍。改动集中在 `src/fs-core/ops.rs` 和 `src/fs-core/tasks.rs`，需要保留 `OperationControl` 的语义并让进度按文件回报。
2. **减少每文件系统调用**：在 `copy_recursive` 里用目录枚举得到的 `DirEntry::file_type` 代替对子项的第一次 `symlink_metadata`（只有符号链接和特殊文件才需要额外 stat）；`canonicalize` 改成只在必要时做（例如目标已存在时）。收益约 10% 到 20%，改动小。
3. **进度细化**：在复制目录前先快速计数或边复制边回报文件数，让任务面板的完成数在目录内部也动起来。这主要改善体验，不影响吞吐。
4. **移入废纸篓与永久删除并行化**：`NSFileManager` 逐条调用和 `remove_dir_all` 都可以并行，量级与复制类似，但删除单个大目录时元数据 IOPS 是上限，预期 2 到 4 倍。

100 倍在这一块不现实：APFS 同卷复制已经用了克隆，跨卷复制受限于读写带宽，元数据操作又受限于文件系统本身。上限大致在 5 到 10 倍，且只出现在大量小文件的同卷复制和删除上。

### 风险与改动范围

并发会改变完成顺序、失败收集顺序和标签同步顺序，`OpReport` 的 `pairs`、`completed` 顺序需要明确保证或改为无序；`KeepBoth` 在同批里有同名源时存在竞态，需要预留名字或加锁；暂停/取消的响应粒度从「每文件」变成「每文件每线程」，要保证取消后不留下半成品（现有失败清理逻辑依赖串行，需要复查）。测试集中在 `src/tests/fs-core/ops.rs`、`src/tests/fs-core/tasks.rs` 和 `app/tests/s5_file_ops.rs`，现有断言对顺序有假设的要一起调整。

## 二、当前目录搜索与快速检索

### 现状

搜索有三条入口。Command+F 当前目录浮层（`app/src/ui/search.rs:210` 的 `spawn_search_request`）调用 `services.search_stream`；主页搜索框（`app/src/ui/home.rs:81`）防抖后调用 `services.search_files`；窗格里的英文快速检索（type-to-search，`app/src/logic/type_search.rs:65`）只是对已经加载到内存的条目名做前缀匹配，没有 IO，不构成瓶颈。

真正的实现在 `src/search/lib.rs` 的 `SqliteSearch`：一个 SQLite 数据库，`search_documents` 表存路径、名称折叠键、拼音首字母键、父路径键、正文和大小、修改时间，另有 `search_fts` 使用 trigram 分词的 FTS5 虚拟表。浮层发起搜索时，`search_stream`（`src/search/lib.rs:1092`）先查一次现有索引推一版快照，再调用 `scan_root`（`src/search/lib.rs:514`）对当前目录做增量扫描，扫描过程中每 120 毫秒再推一次快照。搜索范围固定为当前目录（`app/src/search_ui.rs:28`），上限 500 条。

`scan_root` 的流程是：`collect_files`（`src/search/lib.rs:441`）递归 `read_dir` 并对每个条目 `symlink_metadata`，收集出全部文件后整体排序；然后按 64 个一批处理，每批先对每个文件再调用一次 `stat_file`（`src/search/lib.rs:215`，内部又是 `symlink_metadata`，所以每个文件在收集阶段和统计阶段各 stat 一次），接着对每个文件单独执行一条 `SELECT mtime_ms, size FROM search_documents WHERE path = ?1` 查询；修改时间或大小没变的更新 `scan_id`，变了的进入 `build_row`（`src/search/lib.rs:333`）。`build_row` 调用 `content::extract_text`（`src/search/content.rs:50`）：纯文本和代码文件读取最多 100 万字符，PDF 解析全文，docx/xlsx/pptx 解压读取 XML，图片交给 Vision OCR，每个文件都是同步、串行执行，之后还要算 Unicode 折叠键和拼音首字母键。最后每批把新行写回数据库，`upsert_row`（`src/search/lib.rs:366`）对每个文件执行三条语句（删旧 FTS、写文档表、写 FTS 表）。

数据库连接只有一个 `Mutex<Connection>`，扫描线程和界面查询线程共用；没有设置 `journal_mode`、`synchronous` 等 PRAGMA，按 SQLite 默认是回滚日志模式加完整同步，每个 64 文件的小事务提交都要落盘。增量更新靠 `notify` 在 macOS 上创建的 FSEvents 监听（`src/search/lib.rs:703`），120 毫秒去抖后对变化的路径调用 `apply_fs_changes`（`src/search/lib.rs:788`），但监听只是在后台把变化写进索引，**每次搜索仍然会完整重扫当前目录**。

查询本身在 `query_index`（`src/search/lib.rs:861`）：有 FTS 时用 `search_fts MATCH` 取候选，没有 FTS（词少于 3 个字符或 SQLite 不支持 trigram）时对 `search_documents` 全表 `instr` 匹配；根目录范围用 `instr(d.path, ?) = 1` 过滤，可见性（隐藏文件、点文件、系统文件、Library 目录）在 SQL 取出之后由 Rust 的 `is_visible`（`src/search/query.rs:186`）逐条过滤，排序用 `ORDER BY CASE ... name_key COLLATE BINARY`，所以即使只要 500 条也会把全部候选排序完。`is_visible` 每检查一条都读一次环境变量 `HOME` 并拼接路径。

主页搜索在首次搜索一个目录时通过 `auto_ensure_root`（`src/search/lib.rs:668`）在后台线程启动一次全量扫描；结果为空时界面线程最多重试 4 次、每次等 100 毫秒（`app/src/ui/home.rs:111`）。

### 主要瓶颈

| 位置 | 问题 |
| --- | --- |
| `src/search/lib.rs:514` | 每次搜索都完整重走目录树，即使 FSEvents 已经知道没有变化 |
| `src/search/lib.rs:441` 与 `src/search/lib.rs:215` | 每个文件被 stat 两次 |
| `src/search/lib.rs:579` | 每个文件一条单独的 SQL 查询，未批量、未预编译 |
| `src/search/lib.rs:333` | 正文提取（含 OCR、PDF 解析）同步串行，首次索引慢 |
| `src/search/lib.rs:96` | 没有 WAL 和 `synchronous=NORMAL`，每批提交都落盘 |
| `src/search/lib.rs:861` | 短词无 FTS 时全表扫描；排序在过滤之前，候选多时排序代价大 |
| `src/search/query.rs:113` | `fold` 对非 ASCII 名称逐个走 CoreFoundation 规范化 |

### 可优化方向与预期量级

1. **按 FSEvents 维护目录缓存，跳过无变化重扫**：这是收益最大的一项。FSEvents 已经在监听，可以按目录记录「上次扫描时的目录 mtime 和条目数」，搜索时先查缓存，目录没有变化就不递归、不 stat、不查库，直接用索引结果。对反复搜索同一个不变目录（改查询词、翻结果），扫描阶段从「O(文件数) 系统调用」降到 O(1)，端到端 10 到 100 倍都有可能，取决于目录大小。改动集中在 `src/search/lib.rs`，需要处理首次扫描、监听事件丢失和目录 mtime 变化但事件未到的兜底（例如目录 mtime 变了才重扫该目录）。
2. **合并两次 stat，批量查库**：`collect_files` 时直接保留元数据，去掉 `stat_file` 的第二次 `symlink_metadata`；用一条 `SELECT path, mtime_ms, size FROM search_documents WHERE path IN (...)` 或 `PRAGMA` 临时表代替逐文件查询，并复用预编译语句。即使需要真正重扫，也能快 2 到 4 倍，改动小。
3. **数据库调优**：打开 WAL、`synchronous=NORMAL`、`busy_timeout`，把 `upsert_row` 的三条语句和预编译合在一起，每批事务加大。写路径能快数倍，扫描和查询互不阻塞。改动小，风险低。
4. **并行扫描与提取**：目录遍历和正文提取（尤其是 OCR、PDF、Office 解压）用工作池并行，结果汇总后统一写库（SQLite 仍单写者）。首次全量索引是 CPU 和磁盘读取密集型，预期 3 到 6 倍，受核数和磁盘带宽限制，到不了 100 倍。
5. **查询下推**：把可见性过滤能下推的部分（点文件、系统文件名）写进 SQL，加 `LIMIT` 减少排序量；短词查询加 bigram 或前缀索引，避免全表扫描。候选集很大的查询（例如 `ext:pdf`）可能提升数倍到 10 倍。

### 风险与改动范围

搜索行为对测试有明确契约（`app/tests/s6_search.rs`、`src/tests/search/search.rs`），流式快照、取消、`has_more`、500 条上限都不能变。目录缓存引入后，外部程序改文件若 FSEvents 事件合并或丢失，可能看到旧结果，需要保留「目录 mtime 变化则重扫」的兜底，以及用户手动清空索引的路径。并行提取要控制同时打开的文件数和 OCR 并发，避免内存和 Vision 服务过载。改动主要在 `src/search/`，界面层只需小改。

## 三、文件夹与磁盘统计

### 现状

磁盘容量在 `src/system/lib.rs:219` 的 `list_disks` 里计算：先 `fork` 执行 `/bin/df -kP` 解析出设备、挂载点、总量和可用量，再对每个卷调用 `disk::read_capacity`（`src/system/disk.rs:52`），后者经 `src/system/native/disk.mm:17` 用 `URLResourceValues` 读取总容量、重要用途可用空间和机会性可用空间三个值，口径与系统「储存空间」一致；`diskutil info` 的结果按设备和挂载点缓存。`list_disks` 在界面主循环里每 5 秒触发一次（`app/src/ui/mod.rs:979`），每次还会顺带 `fork` 一次 `pgrep` 探测容器运行时（`app/src/ui/tools.rs:68` 附近），以及检查几个云盘目录是否存在；主页加载、工具页、信息面板的卷信息也会调用它。

文件夹大小没有实现：`app/src/info.rs:129` 的 `size_text` 对目录直接返回「—」，`selection_summary`（`app/src/info.rs:149`）只要选区里有一个目录就把总字节数置空。状态栏的选中统计（`app/src/ui/chrome.rs:1962`）只累加已加载条目的 `size`，不会递归。文件类型统计也没有：类型识别只有 `src/icons/classify.rs` 的 `file_type_key`，在目录列举时逐条调用，用来选图标，没有汇总计数或分类大小的功能。

目录列举本身在 `src/fs-core/listing.rs`：`stream_dir`（`src/fs-core/listing.rs:123`）单线程读取目录项，每批交给 `read_entries`（`src/fs-core/listing.rs:293`），每条走 `read_entry`（`src/fs-core/listing.rs:445`）：一次 `symlink_metadata`，对 8 KB 以下的普通文件还会打开并读 4 字节判断是不是访达替身（`src/fs-core/listing.rs:399`，小文件多时每个文件多一次 open+read），然后调用图标分类器，最后 `compare_names`（`src/fs-core/listing.rs:523`）排序，而它每次比较都会把两个文件名各 `to_lowercase()` 分配一次字符串。`src/tests/fs-core/perf_100k.rs` 里的基准记录 10 万文件约 0.44 到 0.59 秒。

### 可优化方向与预期量级

1. **目录列举：预计算排序键、去掉小文件 open、批量读属性**。排序前为每个名字算一次小写键，避免 O(n log n) 次分配；替身判断可以只在名称或大小特征可疑时做，或者用 `getattrlistbulk` 一次拿到一批条目的名称、类型、大小和时间，把每条一次 stat 变成每批一次系统调用。10 万文件目录预计从约 0.5 秒降到 0.1 秒以内，3 到 5 倍；受目录本身大小和 APFS 限制，到不了 100 倍。
2. **磁盘容量：进程内批量读取**。用 `getfsstat` 或对每个卷直接调用 `URLResourceValues`（现有 `disk.mm` 已经有函数，扩成批量即可），去掉每 5 秒一次的 `df` 和 `pgrep` 进程创建；刷新间隔也可以拉长或改为由磁盘挂载通知触发。单次调用从十几毫秒降到 1 毫秒以内，接近 10 到 100 倍，但它在后台线程，用户感知很小。
3. **文件夹大小与类型统计（新功能）**：目前没有实现，所以谈不上提速，只能决定实现方式。正确做法是后台按需计算：用 `getattrlistbulk` 或 `fts` 一次拿一批属性，并行遍历，结果按目录缓存并配合 FSEvents 失效；第一次统计一个几十万文件的目录仍然受元数据 IOPS 限制（通常几秒），之后命中缓存是 O(1)。相比逐文件 `stat` 的朴素写法能有 3 到 10 倍，100 倍只有在缓存命中时才成立。

### 风险与改动范围

目录列举改动会影响排序稳定性和图标分类，现有测试 `src/tests/fs-core/list_dir.rs`、`src/tests/fs-core/sorting.rs` 和 10 万行滚动基准需要同步验证；替身识别不能漏。磁盘容量改成进程内读取要保留 `df` 的回退路径和现有口径测试（`src/system/disk.rs:82` 的单元测试）。文件夹大小统计是新功能，需要新的契约、后台任务、缓存失效和界面展示，改动范围最大。

## 四、按优先级排序的优化清单

| 优化项 | 预期收益 | 改动范围 |
| --- | --- | --- |
| 搜索按 FSEvents 缓存目录状态，无变化时跳过重扫 | 重复搜索 10 到 100 倍 | `src/search/lib.rs` |
| 复制/移动/删除加入并发文件工作池 | 大量小文件 3 到 6 倍 | `src/fs-core/ops.rs`、`src/fs-core/tasks.rs` |
| 搜索合并两次 stat、批量查库、预编译语句 | 重扫阶段 2 到 4 倍 | `src/search/lib.rs` |
| 搜索数据库开启 WAL 与 `synchronous=NORMAL` | 写入数倍，查询不再被写阻塞 | `src/search/lib.rs` |
| 搜索并行扫描与正文提取 | 首次索引 3 到 6 倍 | `src/search/lib.rs`、`src/search/content.rs` |
| 目录列举预计算排序键、用 `getattrlistbulk` 批量读属性 | 超大目录 3 到 5 倍 | `src/fs-core/listing.rs` |
| 搜索查询下推可见性过滤、短词加索引 | 大候选集查询数倍到 10 倍 | `src/search/lib.rs`、`src/search/query.rs` |
| 磁盘容量改用进程内批量读取，去掉 `df` 与 `pgrep` | 单次调用 10 倍以上，用户感知小 | `src/system/lib.rs`、`src/system/native/disk.mm` |
| 任务进度细化到目录内部文件 | 体验改善，无吞吐收益 | `src/fs-core/ops.rs`、`src/fs-core/tasks.rs` |
| 文件夹大小与类型统计（新功能，带缓存） | 相比朴素遍历 3 到 10 倍，命中缓存近零成本 | 新增契约与 `src/fs-core`、`app/src` |

## 附：建议先补的基准

现有基准只有 `src/tests/fs-core/perf_100k.rs`（10 万文件目录列举，默认忽略）。要验证上面的收益，建议补三条同样默认忽略的基准：同卷复制 1 万个 4 KB 小文件和 100 个大文件；对一个 5 万文件的目录做两次搜索，第二次只改查询词；对 10 万文件目录做一次文件夹大小遍历。这样每一项优化都能用同一把尺子量。

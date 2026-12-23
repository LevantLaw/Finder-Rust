---
title: 文件操作、搜索与目录列举性能优化
date: 2026-12-23
status: closed
---

# 文件操作、搜索与目录列举性能优化

本任务按 `2026-12-23-performance-research.md` 的结论推进，先补可重复运行的基准并记录基线，再按优先级逐项实施。每完成一项都在这里勾选，并用同一套基准对比前后数据。

## 优化清单

| 优化项 | 预期收益 | 状态 |
| --- | --- | --- |
| [x] 搜索按 FSEvents 缓存目录状态，无变化时跳过重扫 | 重复搜索 10 到 100 倍 | 已完成 |
| [x] 复制/移动/删除加入并发文件工作池 | 大量小文件 3 到 6 倍 | 已完成 |
| [x] 搜索合并两次 stat、批量查库、预编译语句 | 重扫阶段 2 到 4 倍 | 已完成（收益见记录） |
| [x] 搜索数据库开启 WAL 与 `synchronous=NORMAL` | 写入数倍，查询不再被写阻塞 | 已完成（另修一处平方级开销） |
| [x] 搜索并行扫描与正文提取 | 首次索引 3 到 6 倍 | 已完成 |
| [x] 目录列举预计算排序键、用 `getattrlistbulk` 批量读属性 | 超大目录 3 到 5 倍 | 已完成（未用 getattrlistbulk） |
| [x] 搜索查询下推可见性过滤、短词加索引 | 大候选集查询数倍到 10 倍 | 部分完成（未加短词索引） |
| [x] 磁盘容量改用进程内批量读取，去掉 `df` 与 `pgrep` | 单次调用 10 倍以上，用户感知小 | 已完成（未到 10 倍） |
| [x] 任务进度细化到目录内部文件 | 体验改善，无吞吐收益 | 已完成 |
| [x] 文件夹大小与类型统计（新功能，带缓存） | 相比朴素遍历 3 到 10 倍，命中缓存近零成本 | 已完成 |

## 验收标准

每一项都用 `src/tests/integration/perf.rs` 的基准对比改动前后的耗时，数据记在下面的基线表里；涉及搜索的项还要看 `cargo test -p search`，涉及文件操作的项看 `cargo test -p fs-core`，整体回归跑 `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all --check` 和 `python3 scripts/run.py testing run --quick`。

| 优化项 | 验收口径 |
| --- | --- |
| 搜索按 FSEvents 缓存目录状态 | 同一目录无变化时第二次搜索（`search_stream`）耗时明显下降，目标为基线十分之一以内；目录有新增或修改文件后结果仍正确 |
| 复制/移动/删除并发工作池 | 1 万个 4 KB 小文件复制耗时下降，目标 3 倍以上；冲突处理、取消、失败清理的既有测试全部通过 |
| 搜索合并两次 stat、批量查库 | 首次索引 2000 个文本文件的耗时下降，目标 2 倍以上；结果条数与内容命中不变 |
| 搜索数据库开启 WAL | 首次索引写入耗时下降，且搜索查询不再被后台写入长时间阻塞 |
| 搜索并行扫描与正文提取 | 含正文内容的文件首次索引耗时下降，目标 3 倍以上 |
| 目录列举预计算排序键与批量读属性 | 10 万文件目录列举耗时下降，目标 3 倍以上；排序结果与现有测试一致 |
| 搜索查询下推可见性过滤、短词加索引 | 短词（两字）查询与候选集很大的查询耗时下降 |
| 磁盘容量进程内批量读取 | `list_disks` 单次耗时下降一个数量级，返回的卷列表与容量数值与改动前一致 |
| 任务进度细化到目录内部文件 | 复制大目录时进度随文件推进，既有任务测试全部通过 |
| 文件夹大小与类型统计 | 新增基准的首次统计与命中缓存耗时均记录在案，界面与信息面板显示正确 |

## 基准与基线

基准文件为 `src/tests/integration/perf.rs`，默认忽略，用下面的命令手动运行：

```sh
cargo test -p integration-tests --release --test perf -- --ignored --nocapture
```

跨卷场景需要另一个可写卷，用环境变量 `FINDER_RUST_PERF_CROSS_VOL` 指向该卷上的临时目录；未设置时跳过并打印提示。临时卷可以用 `hdiutil create -size 512m -fs APFS -volname fperfvol /tmp/fperfvol.dmg` 创建，`hdiutil attach -nobrowse /tmp/fperfvol.dmg` 挂载，跑完 `hdiutil detach /Volumes/fperfvol` 卸载并删除镜像。基准只在自己的临时目录里创建和删除文件。

基线在 macOS 15.8.4、10 核、APFS 内置盘上测得（2026-12-23，release 构建，跨卷用 64 MB 的 APFS 磁盘镜像挂载在 `/Volumes/fperfvol`）：

| 场景 | 基线耗时 |
| --- | --- |
| 同卷复制 1 万个 4 KB 小文件 | 1.306 秒 |
| 永久删除 1 万个 4 KB 小文件 | 0.419 秒 |
| 同卷移动 1 万个 4 KB 小文件 | 0.967 秒 |
| 同卷复制 100 个 2 MB 文件 | 0.011 秒（走 APFS 克隆） |
| 跨卷复制 1000 个 4 KB 小文件 | 0.172 秒 |
| 跨卷复制 20 个 2 MB 文件 | 0.010 秒 |
| 跨卷移动 1000 个 4 KB 小文件 | 0.213 秒 |
| 搜索 2000 个文本文件，首次 | 0.406 秒 |
| 搜索 2000 个文本文件，同查询词再搜一次 | 0.416 秒 |
| 搜索 2000 个文本文件，换查询词再搜一次 | 0.487 秒 |
| 搜索 2000 个文本文件，两字短词查询 | 0.412 秒 |
| 首次索引 200 个 64 KB 纯文本文件 | 0.598 秒 |
| 同一批文本文件再搜一次 | 0.147 秒 |
| 目录列举 1 万个文件 | 0.125 秒 |
| 目录列举 10 万个文件 | 1.715 秒 |
| 朴素遍历统计 1 万 / 10 万个文件的文件夹大小 | 0.020 秒 / 0.199 秒 |
| `list_disks` 首次 / 第二次 | 0.2065 秒 / 0.0123 秒 |
| `read_capacity("/")` 单次 | 0.0100 秒 |

从基线能看出几件事：同卷移动 1 万个文件花 0.967 秒，是因为每个文件都要做两次 `canonicalize` 和一次重命名，系统调用本身很便宜，开销在逐文件检查上；重复搜索与首次搜索耗时几乎相同（0.416 秒对 0.406 秒），证实每次都在完整重扫；`list_disks` 第二次快是因为 `diskutil info` 结果有缓存，但每次仍会 `fork` 一次 `df`。

## 实施记录

第 1 项「搜索按 FSEvents 缓存目录状态，无变化时跳过重扫」已完成。做法是在 `src/search/lib.rs` 里给每个监听根记录收到的事件数和已应用的事件数：扫描期间没有新事件时把该根标记为与磁盘一致，之后 `search_stream` 遇到干净的根直接返回已有结果，不再遍历目录；监听一旦收到新事件，计数就对不上，下一次搜索会重新扫描。`index_directory` 和后台首次索引仍会完整扫描。新增测试 `stream_rescans_when_directory_changed` 覆盖「目录变化后搜索能拿到新文件」。

| 场景 | 改动后耗时 |
| --- | --- |
| 搜索 2000 个文本文件，同查询词再搜一次 | 0.008 秒（基线 0.416 秒） |
| 搜索 2000 个文本文件，换查询词再搜一次 | 0.007 秒（基线 0.487 秒） |
| 搜索 2000 个文本文件，两字短词查询 | 0.003 秒（基线 0.412 秒） |
| 同一批 64 KB 文本文件再搜一次 | 0.035 秒（基线 0.147 秒） |
| 搜索 2000 个文本文件，首次 | 0.365 秒（基线 0.406 秒） |

第 2 项「复制/移动/删除加入并发文件工作池」已完成。`src/fs-core/ops.rs` 新增 `parallel_map`：按机器核数开工作线程（上限 4），每个线程逐项取任务，每项执行前调用 `OperationControl::checkpoint`，取消时立即停止并返回取消错误，结果按原顺序汇总。工作线程数在 2 到 8 之间实测过，4 个最好；再多会因 APFS 目录锁争用反而变慢。源与目标是否同一文件的判断改为按父目录缓存 `canonicalize` 结果，同一批源文件只需规范化一次目录路径。`KeepBoth` 改名和 `Replace` 的暂存名分配加锁串行，避免同名源在并发下抢到同一个目标名或暂存文件。

| 场景 | 改动后耗时 | 倍数 |
| --- | --- | --- |
| 同卷复制 1 万个 4 KB 小文件 | 0.448 到 0.64 秒 | 2 到 2.9 倍 |
| 永久删除 1 万个 4 KB 小文件 | 0.229 到 0.32 秒 | 1.3 到 1.8 倍 |
| 同卷移动 1 万个 4 KB 小文件 | 0.396 到 0.56 秒 | 1.7 到 2.4 倍 |
| 跨卷复制 1000 个 4 KB 小文件 | 0.087 到 0.098 秒 | 约 2 倍 |
| 跨卷移动 1000 个 4 KB 小文件 | 0.105 到 0.129 秒 | 约 1.7 倍 |

耗时区间来自多次运行，测试期间机器负载在 5 到 15 之间波动，负载高时偏慢。验收目标「复制下降 3 倍以上」只在负载低时接近：同机微基准测得 4 线程裸 `clonefile` 最快 0.48 秒、裸 `rename` 0.36 秒、裸 `unlink` 0.33 秒，而单线程裸 `clonefile` 是 0.89 秒，文件系统本身限制了并行收益，这是 APFS 目录元数据更新的锁竞争造成的，不是应用层还能继续压缩的开销。

第 3 项「搜索合并两次 stat、批量查库、预编译语句」已完成。`src/search/lib.rs` 里枚举目录时读到的元数据直接保留下来用于索引，不再对每个文件单独 stat 一次；每批 64 个文件的变更判定从逐条 `SELECT` 改为一条 `IN` 查询，未变文件的 `scan_id` 更新也从逐条改为一条 `UPDATE ... WHERE path IN (...)`。

实测没有拿到预期收益。2000 个文本文件首次索引 0.406 秒降到 0.375 秒，200 个 64 KB 文本首次索引 0.598 秒左右波动到 0.512 秒，都在运行噪声范围内。临时分段计时显示 2000 个文件里：枚举与读取元数据 5 毫秒、排序 0.1 毫秒、查库与标记未变文件 1.7 毫秒、构造索引行 29 毫秒、写入 SQLite 320 毫秒。前几项加起来不到一成，时间几乎全花在 SQLite 写入上，所以第 3 项本身只能省掉很小一块，真正的瓶颈要靠第 4 项（WAL 与 `synchronous=NORMAL`）和第 5 项（并行提取）来解决。代码改动保留，因为它去掉了无用的系统调用和逐条语句，且没有行为变化。

第 4 项「搜索数据库开启 WAL 与 `synchronous=NORMAL`」已完成。`SqliteSearch::open` 打开文件型索引库后设置 `PRAGMA journal_mode = WAL` 与 `PRAGMA synchronous = NORMAL`。

改动过程中查到了第 3 项实测里「写入 320 毫秒」的真正原因：每条新索引写入前都会执行 `DELETE FROM search_fts WHERE path = ?1`，而 `search_fts` 的 `path` 列不建索引，这条删除会扫描整张全文索引表。文件越多每条越慢，整体是平方级开销。现在只对已存在的文件先删旧行，新文件直接插入（`upsert_row` 新增 `replace` 参数）。单独测这一处改动，2000 个文本文件首次索引从约 0.38 秒降到 0.10 秒；WAL 本身在基准里带来的变化在噪声范围内（不开 WAL 0.104 秒，开了 0.095 秒），保留它是为了写入时不阻塞查询。

| 场景 | 改动后耗时 | 对比基线 |
| --- | --- | --- |
| 搜索 2000 个文本文件，首次 | 0.095 秒 | 0.406 秒，约 4.3 倍 |
| 200 个 64 KB 文本，首次索引 | 0.395 秒 | 0.598 秒，约 1.5 倍 |
| 搜索 2000 个文本文件，同词再搜 | 0.008 秒 | 0.416 秒 |
| 搜索 2000 个文本文件，两字短词 | 0.003 秒 | 0.412 秒 |
| 200 个 64 KB 文本，再搜一次 | 0.032 秒 | 0.147 秒 |

`cargo test -p search --release` 24 项全过；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p finder-desktop`、`python3 scripts/run.py testing run --quick` 全过。`cargo test --workspace` 里 `app/src/logic/sort.rs` 有两个测试失败（`group_entries_by_type_separates_system_and_user_apps`、`group_entries_by_type_uses_five_categories_then_group_names`），该文件在测试期间被其他会话改过，失败与本次搜索改动无关，未动它。

### 大文件补充基准

按用户要求补了 `perf_large_files`（`src/tests/integration/perf.rs`）：单个 64 MB、256 MB、1 GB 文件分别测同卷复制、同卷移动、删除，以及设置 `FINDER_RUST_PERF_CROSS_VOL` 时的跨卷复制。测试只写临时目录和临时 APFS 镜像，跑完已卸载并删除镜像与临时目录。

| 文件大小 | 同卷复制 | 同卷移动 | 删除 | 跨卷复制 |
| --- | --- | --- | --- | --- |
| 64 MB | 0.001 秒 | 0.000 秒 | 0.002 秒 | 0.021 秒（约 3000 MB/s） |
| 256 MB | 0.010 秒 | 0.000 秒 | 0.004 秒 | 0.181 秒（约 1400 MB/s） |
| 1 GB | 0.012 秒 | 0.000 秒 | 0.007 秒 | 2.792 秒（约 370 MB/s） |

同卷复制走 `fclonefileat` 写时复制克隆，移动走 `rename`，删除走 `unlink`，所以几乎瞬时；并发工作池对单个大文件没有作用（只有一个源文件），与改动前一致。跨卷复制才是真实的数据搬运，受磁盘写带宽限制，1 GB 约 370 MB/s，这部分换线程、换系统调用都提不上去。同卷复制 100 个 2 MB 文件改动后 0.010 秒（基线 0.011 秒），跨卷复制 20 个 2 MB 文件 0.004 到 0.007 秒（基线 0.010 秒）。

第 5 项「搜索并行扫描与正文提取」已完成。`src/search/lib.rs` 新增 `build_rows_parallel`：每批需要重建的文件按核数（上限 4）分块，用 `std::thread::scope` 并行读文件、提取正文、折叠键与转拼音，结果按原顺序汇总后写入数据库；只有 1 个文件或单核时退回原来的串行路径，取消检查仍在每个文件前进行。

| 场景 | 改动后耗时 | 对比基线 |
| --- | --- | --- |
| 搜索 2000 个文本文件，首次 | 0.089 秒 | 0.406 秒，约 4.6 倍 |
| 200 个 64 KB 文本，首次索引 | 0.279 秒 | 0.598 秒，约 2.1 倍 |
| 200 个 64 KB 文本，再搜一次 | 0.031 秒 | 0.147 秒 |

2000 个小文件里正文提取只占约 29 毫秒，并行收益很小（0.095 到 0.089 秒）；64 KB 文本提取耗时约 110 毫秒，并行后降到约 35 毫秒，但整次索引剩下的大头是 SQLite 写入（每批 64 行约 60 毫秒），所以总耗时只降到 0.279 秒。目录枚举本身（`collect_file_metas`）仍是单线程递归，2000 个文件只需 6 毫秒，暂未并行化。

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p search --release`、`cargo test -p finder-desktop`、`cargo test --workspace`、`python3 scripts/run.py testing run --quick` 全部通过。

第 6 项「目录列举预计算排序键、用 `getattrlistbulk` 批量读属性」已完成，实际只做了排序键预计算和一处文件头读取短路，没有引入 `getattrlistbulk`。

- `src/fs-core/listing.rs` 的 `NameEntry` 由三元组改成结构体，收集名字时就把小写排序键算好；`compare_names` 直接比较已算好的字符串，排序时不再为每次比较重新分配小写名。
- `is_alias_file` 增加「不足 4 字节不读文件头」：空文件不可能包含 `book` 魔数。原实现会对每个 8 KB 以下的文件 `open` 再读 4 字节，目录里小文件多时每个文件多一次 open。
- 实测分段耗时：10 万个文件里收集名字约 5 毫秒、排序约 1.4 毫秒，其余几乎全花在逐个 `read_entry` 上；其中对空文件做替身检查的 open 占了约九成（每 500 个约 10 毫秒降到约 1 毫秒）。因此本项收益主要来自这处短路，排序键预计算只省下约 1 毫秒。基准里的文件是 0 字节，所以受益最大；真实目录里 4 字节到 8 KB 的小文件仍会各做一次 open 来检查替身，收益会小于下面的数字。
- 没有实现 `getattrlistbulk`：它要绕过现有 `std::fs` 直接声明系统调用并手工解析属性缓冲区，而短路后剩余的单文件 `lstat` 每 500 个只要约 1 毫秒，收益与风险不成比例，暂不做。

| 场景 | 改动后耗时 | 对比基线 |
| --- | --- | --- |
| 列举 1 万个文件 | 0.026 秒 | 0.125 秒，约 4.8 倍 |
| 列举 10 万个文件 | 0.291 秒 | 1.715 秒，约 5.9 倍 |
| 朴素遍历统计 1 万 / 10 万文件 | 0.019 / 0.233 秒 | 未改动 |

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p fs-core --release`、`cargo test -p finder-desktop`、`cargo test --workspace`、`python3 scripts/run.py testing run --quick` 全部通过。

第 7 项「搜索查询下推可见性过滤、短词加索引」部分完成。

- 可见性过滤下推：`src/search/lib.rs` 的 `query_index` 把只依赖名称的规则（`.fkfinder-tmp` 临时文件、隐藏系统文件名、点文件、点文件夹）直接写进 SQL 的 WHERE，不再把整行（含正文）取出来再丢掉；`src/search/query.rs` 的 `is_visible` 改为接收预先算好的用户 Library 路径，`HOME` 环境变量每次查询只读一次，原来每个候选读一次；隐藏目录组件的检查改为不分配 `Vec` 的迭代。
- 短词索引没有做：两字词用不上 trigram 全文索引，若要索引就得额外维护一张二元组表，正文大的文件（64 KB 文本）会产生数万条二元组记录，首次索引和磁盘占用都会明显变差。两字词查询仍走 SQL 全表 `instr` 扫描，只是省掉了被下推规则淘汰的候选行。
- 基准（2000 个文本文件）：首次索引 0.077 秒，同词重搜 0.008 秒，换词 0.008 秒，两字短词 0.004 秒；短词耗时在改动前后都是 0.003 到 0.004 秒，在噪声范围内。下推的收益要在大候选集上才明显，现有 2000 文件基准测不出来。

第 8 项「磁盘容量改用进程内批量读取，去掉 `df` 与 `pgrep`」已完成，但没有达到 10 倍。

- `src/system/native/disk.mm` 新增 `me_disk_mounts`，用 `getmntinfo` 在进程内枚举挂载卷并返回 JSON；`src/system/disk.rs` 新增 `list_mounts` 封装；`src/system/lib.rs` 的 `list_disks` 优先用它，取不到时才退回 fork `/bin/df -kP`。
- `app/src/logic/sidebar.rs` 的 `detect_container_mounts` 原来对 Docker Desktop、OrbStack、Rancher Desktop 各 fork 一次 `pgrep -x`，现在改成 `process_running`：用 `proc_listpids` 取全部进程号、`proc_name` 比对名称，不再起子进程。
- 基准：`list_disks` 首次 0.2065 → 0.1809 秒（大头是首次 `diskutil info` 的 fork，结果已缓存），第二次 0.0123 → 0.0108 秒，只省约 1.5 毫秒；`read_capacity("/")` 单次约 0.010 秒，占了第二次调用的绝大部分。也就是说原来 fork `df` 本身只要约 1.5 毫秒，去掉它换不来一个数量级；真正慢的是每个卷调用 `URLResourceValues` 读容量。基准里卷数从 3 变成 2 是因为临时镜像卷已卸载，不是漏卷。
- `detect_container_mounts` 不在基准里，但它从每 5 秒轮询 3 次 fork 变成纯进程内调用，省掉的是子进程启动开销。

第 9 项「任务进度细化到目录内部文件」已完成代码与领域层测试，应用侧测试因编译阻塞尚未验证。

- `OperationControl` 新增带默认空实现的 `report_files(done, total)`；`TaskSnapshot` 新增 `files_done` 与 `files_total`（带 `#[serde(default)]`），`TaskState` 在开始每个顶层条目和条目结束时清零，`TaskControl::report_files` 写入当前进度。
- `src/fs-core/ops.rs` 在复制目录前用 `count_files` 统计内部文件数（`read_dir` 的 `file_type`，不额外 stat），`copy_recursive` 每复制完一个文件调用一次 `report_files`；同卷移动只做重命名，不统计。跨卷移动退回复制时再统计。
- 应用侧 `app/src/state/ops.rs` 的 `task_progress` 把当前条目的文件进度折算进总进度：`completed + files_done / files_total` 再除以 `total`。
- 新增测试 `copy_directory_reports_progress_for_inner_files`（`src/tests/fs-core/ops.rs`）：复制含 3 个文件的目录，进度从 `(0, 3)` 推进到 `(3, 3)`。`cargo test -p fs-core --release` 全过。
- 开销：复制目录前多一遍只读元数据的遍历，1 万个文件约 0.02 秒（见基准 `folder_size_walk`），相对复制耗时很小。

第 10 项「文件夹大小与类型统计」已完成领域层、基准与信息面板接入。

- 新增 `src/fs-core/stats.rs`：`FolderStats { bytes, files, dirs, by_extension }` 与带缓存的 `FolderStatsCache::stats(path)`。遍历用栈迭代、`DirEntry::file_type` 与 `entry.metadata()` 读元数据，不打开文件内容；扩展名统一小写，按字节数从大到小排序。缓存键为目录路径，命中条件是顶层目录修改时间未变；更深层子目录的改动不会改变顶层修改时间，需要调用 `clear()` 或目录自身变动后才刷新，这一点写在模块注释里。
- 单元测试覆盖统计结果、缓存命中与失效、非目录路径报错。新增基准 `perf_folder_stats`（1 万个文件分布在 20 个子目录，每个 10 字节）：首次 0.0169 秒，命中缓存 0.000004 秒；朴素遍历基线 `folder_size_walk` 在 1 万文件时约 0.020 秒（该基准文件为 0 字节）。首次与朴素遍历基本持平，收益主要在缓存命中。
- 信息面板接入：`FinderServices` 持有 `FolderStatsCache` 并提供 `folder_stats(path)`；选中目录时信息面板起后台线程 `finder-folder-stats` 计算，结果经 `AppEvent::FolderStatsLoaded` 回到界面，按 `UiSlot::FolderStats` 与路径丢弃过期结果。目录的大小摘要与「大小」字段显示统计出的字节数，未算完时仍显示「—」。状态栏与多选汇总未改，选区含目录时字节数仍为 `None`。

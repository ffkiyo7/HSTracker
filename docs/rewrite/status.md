# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-07 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 2：Rust 核心骨架与日志引擎（不含 `hs-rules`）**：任务已拆为 T2-01～T2-09，总览与退出标准见 [stage2/README.md](stage2/README.md)；**T2-01 ✅、T2-02 ✅、T2-03 ✅、T2-04 ✅（12-07）**，下一个 T2-05（阶段 0 ✅、阶段 1 ✅）

## 阶段 2 进度
- [x] **T2-01 `core/` workspace 骨架与构建脚本（12-07）**
  - 工具链：GM7 `stable-aarch64-apple-darwin` 实际为 **`rustc 1.100.1 (20ddd0171 2026-11-25)`** / `cargo 1.100.1` / `clippy 0.1.100` / `rustfmt 1.11.0-stable`；`clippy`、`rustfmt` 已用 `rustup component add`（`RUSTUP_HOME=/Volumes/GM7/rust/rustup`）装到 GM7（`rustup/` 现 471 MB、`cargo/` 110 MB）。`core/rust-toolchain.toml` 只写 `channel = "stable"`。
  - workspace：`hs-carddb-data` / `hs-carddb` / `hs-model` / `hs-log` / `hs-engine` / `hs-proto` / `hs-io` / `hs-oracle` / `xtask` 共 9 个 crate（edition 2024、resolver 3），按 T2-01 §3 第 8 条依赖图互链；workspace lint `unsafe_code = "forbid"` + `missing_debug_implementations` / `unreachable_pub` 警告；profile 按 §3 第 6 条。cargo 1.100 的 `unused_dependencies` 会对骨架期没用上的依赖告警，各 crate 用 `use xxx as _;` 占位链接（注释写明后续 task 用上后删）；未被引用的 `serde` 暂不写进 `[workspace.dependencies]`（cargo 同样会告警），需要 derive 时再加。
  - 依赖：`scripts/build-rust.sh fetch`（经代理连 crates.io）锁定并下载到 GM7：`quick-xml 0.42.0`、`unicode-normalization 0.1.26`（带 `tinyvec 1.13.3`）、`memchr 2.8.4`、`serde_json 1.0.154`（带 `serde 1.0.229` 等）；`core/Cargo.lock` 入库，其余命令一律 `--offline --locked`。
  - 构建入口 `scripts/build-rust.sh`：子命令 `build` / `test` / `oracle-diff` / `bench` / `xtask` / `tree` / `cargo <sub>` / `fetch`；挂载检查除了目录存在还要求是独立挂载点（防 `/Volumes/GM7` 残留成内置盘空目录），可用 `HSTRACKER_GM7_ROOT` 覆盖来模拟；另设 `RUSTUP_AUTO_INSTALL=0`、`TMPDIR=/Volumes/GM7/rust/tmp/`。`clippy` / `rustfmt` 没装时透传会打印提示并跳过（降级）。
  - 收口入口 `scripts/test.sh`：前置检查 GM7 与 Oracle 语料（缺失退出 2），再依次跑快档 → `xtask sync-cards --check` → 协议（`proto/schema.def` 不存在时跳过并提示）→ `oracle-diff --stage 2-full`。**目前按设计在第 2 步失败**（`sync-cards` 由 T2-02 实现，`oracle-diff` 由 T2-04 实现），阶段 2 收口前才能全绿。
  - 验收结果（28 项全部符合预期）：`fetch` / `build` / `test`（9 个 crate 的冒烟测试全部运行，共 11 条；二次运行耗时 0.24 s）/ `xtask --help` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo fmt --all --check` 均退出 0；`cargo tree -e normal` 确认 `hs-carddb` / `hs-model` / `hs-log` / `hs-engine` 零 serde；GM7 路径不存在、目录存在但不是挂载点两种模拟均退出 2 并给出可读提示；在 `hs-model` 写 `unsafe {}` 编译失败（`error: usage of an unsafe block`，exit 101）后已还原（sha256 一致）；`~/.cargo` 不存在、`~/.rustup` 仍为 0B 空目录、`find core -name target -maxdepth 2` 无输出；`git status` 只有新增文件和 `.gitignore`。

- [x] **T2-02 卡库：`xtask sync-cards` → `CardDefs.bin` → `hs-carddb-data` + `hs-carddb`（12-07）**
  - `sync-cards` 完全离线：build 取 GM7 `Info.plist`（`37.2.258741` → `258741`）；`CardDefs.xml` 先找本仓库 `downloaded-frameworks/cards/<build>/`，找不到再找主仓库根目录（`git --git-common-dir` 的上级，worktree 内默认没有这个 gitignored 目录）；词条取 GM7 `Strings/zhCN/GLOBAL.txt`（`GLOBAL_CARD_SET_*` / `GLOBAL_CLASS_*` / `GLOBAL_KEYWORD_*` 共 687 条）；枚举由 `HSTracker/Logging/Enums/*.swift` 解析。quick-xml 流式解析逐事件照抄旧版 `CardDefsCompiler`，标签语义逐条照抄 `Database.swift` 的 `load` / `apply(tag:)` / `apply(localized:)` / `finish`（`apply(tag:)` 每个 case 都有字段，或在 `xtask/src/sync_cards/cards.rs` 注明“战棋/佣兵专用，不迁”；FLAVORTEXT 只做展示不迁）。
  - 结果：**23,438 张卡**（XML 23,478 个 Entity，旧版同样丢弃 40 张），可收藏 8,342 张；唯一卡名 zhCN 15,842 / enUS 16,086，全部 NFC（硬门：非 NFC 卡名直接报错退出 1）；**`CardDefs.bin` 5,794,980 字节（5.53 MiB，blueprint 估 6.41 MB）**，sha256 `f693796e…`；**耗时约 0.55 s**（debug 档 xtask）。连跑两次（每次先删 `.bin`）逐字节一致。`--check` 在内存重算后与 lock、`.bin`、生成物逐字节比对，不写文件。`--fetch`（唯一联网路径，只连 github.com，本机代理在线时经代理）已实现但**未实测**。
  - 产物：`.bin`（gitignored）与入库的 `core/hs-carddb-data/carddb.lock.toml`（build、卡数、`.bin` sha256 与大小、`CardDefs.xml` / `GLOBAL.txt` / `Info.plist` / Swift 枚举源的 sha256）、`core/hs-carddb/src/generated/`（`cards.rs` 每张卡一个 `CardIdx` 常量，以 cardId 命名、doc comment 写中英文名；`enums.rs` 生成 `GameTag` / `CardSet` / `CardType` / `CardClass` / `Race` / `Rarity` / `SpellSchool` / `MultiClassGroup`，均带 `Other(u32)`，另有旧版机制名表；子模块 `#[rustfmt::skip]`，`cargo fmt` 不会动它们）。`hs-carddb-data/build.rs` 只校验 `.bin` 存在且 sha 与 lock 一致，否则报错并提示先跑 `sync-cards`（已实测缺失、篡改两种情况都 exit 101 并给出提示）。
  - `hs-carddb`：`CardIdx(u32)` / `DbfId(u32)` / `CardId(&'static str)` 三个新类型；查询语义同旧版 `Cards`（`by_card_id` 同 id 后者覆盖；`by_dbf_id` 文档顺序第一张，另有只取可收藏的 `by_dbf_id_collectible`）；FNV64 排序表（按比例猜位置 + 倍增 + 二分）、dbfId 二分表、collectible 位图；运行期只查头部与段长度，完整校验 `validate()` 只在测试里跑。零依赖（除 `hs-carddb-data`）、零 unsafe、零 serde；`tree -p hs-carddb` / `-p hs-carddb-data` 无 serde、quick-xml、unicode-normalization。
  - 性能与内存（release，只记录）：`by_card_id` **38.8 ns**、`by_dbf_id` **46.1 ns**（打乱顺序全量查 21 轮中位数，代码最终 commit `08509a92` 上的实测；多次运行在 36–52 ns / 46–66 ns 之间抖动）；常驻增量：初始化后 **+0.18 MB**，按 id / dbf 全量查过一遍 +3.9 MB，再读遍全部中英文名与文本 +6.1 MB（即整份 `.bin` 换入；blueprint 估 +1.3 MB）。
  - 测试：`hs-carddb` 集成测试用手写 XML 扫描器 + 直接解析 Swift 源码（含 `apply(tag:)` switch）的独立参照实现，**全部 23,438 张逐卡逐字段一致**（规格要求 500 抽样 + 全部可收藏，这里取全集）；**78 份 Oracle 共 1,525 个不同 card_id**（`CREATED_BY_` 合成 id 展开为 originalCardId），查不到 2 个：`PET_15_4`、`PET_8_4`（系列 1961 不在 Swift `CardSetInt`，旧版同样丢弃），逐个列在 `core/hs-carddb/tests/data/oracle_missing_card_ids.txt`；Oracle 不在时 skip 并打印警告（已实测）。不需要从 Bacon / Lettuce 补卡，白名单为空，未实现读取它们的路径。zhCN 排序基准由 `tests/data/gen_zhcn_names_sorted.swift` 用 swift 一次性生成（15,842 行），`str::cmp` 逐条一致；NFC 硬门测试用当前 cargo 真跑 `xtask sync-cards --xml <副本> --out-dir <临时目录>`，原样副本产出与内嵌卡库逐字节相同，塞入 `e + U+0301` 后退出 1 并点名该卡。快档 `scripts/build-rust.sh test` 全绿，单轮约 **2.2 s**（不含编译，其中 NFC 硬门测试约 1.3 s、XML / Oracle 对照约 0.5 s）；`clippy -D warnings`、`fmt --check` 均退出 0。
  - 结构调整：**xtask 不再链接任何 workspace crate**。`.bin` 不入库，新克隆时 `hs-carddb-data` 编不过，xtask 必须照样能编出来跑 `sync-cards`。因此删掉了 T2-01 smoke 测试里的 crate 列表与 workspace 依赖表中无人引用的 `hs-io` / `hs-oracle`，并离线重写了 `Cargo.lock`。**T2-04 的 `oracle-diff` 要用 `hs-engine`，不能直接给 xtask 加依赖，需另拆 bin 或用 feature 隔开**。另加了 `xtask audit` 空壳（打印“阶段 3 落地”，退出 1）。
  - 审查第 1 轮修复（`08509a92`）：`build.rs` 与 xtask 共用的 `sha256.rs` 原放在 `core/hs-carddb-data/build/`，被仓库 `.gitignore` 的全局 `build/` 规则忽略、没入库，干净克隆会编不过；已改到 `core/hs-carddb-data/build_support/` 并确认入库。NFC 硬门测试的临时文件（约 140 MB 的 XML 副本与 `.bin`）原用 `std::env::temp_dir()`，不经 `build-rust.sh` 时会写到内置盘；改用 `CARGO_TARGET_TMPDIR`（GM7 上的 target 目录），并在 Drop 时清理，断言失败也不留残留。另有 3 项涉及已定规格的问题登记在下方「等你拍板的问题」。

- [x] **T2-03 `hs-model` 领域类型 + `hs-log` 词法器 + deckstring（12-07）**
  - `hs-model`：`EntityId` / `PlayerId`、`LogTime { day_offset, nanos_of_day }`、`SourceFile` / `LineRef`、`ExtraInfo`，重导出 `hs-carddb` 的 `CardIdx` / `DbfId` / `GameTag` / `CardType`；`Zone` / `Step` / `PlayState` / `Mulligan` / `State` / `TagClass` 由 `sync-cards` 从旧版 Swift 枚举生成到 `core/hs-model/src/generated/log_enums.rs`。零逻辑、零 serde。
  - 枚举按日志名解析：`sync-cards` 给 `GameTag` / `CardType` 与上述 6 个枚举生成 `from_log_name`（语义照抄 Swift `init?(rawString:)`：小写后等于 case 名），生成期建开放寻址哈希表。`carddb.lock.toml` 新增 `log_enums_sha256`，`CardDefs.bin` sha256 不变（`f693796e…`），`sync-cards --check` 通过，`xtask` 仍零 workspace 依赖。
  - `hs-log`：`lex_power` / `lex_loading_screen` / `lex_decks` / `lex_game_net` 借用整块输入逐行产出 `Result<Line<事件>, LexError>`，字段全借用；切行、前缀、长度 > 20、行号、跨日、等时 Power 在前的归并逐字照抄 `OracleTimeline`；`tag=` 走 `TagKey::{Known, Unknown}`（`Known` 等价旧版 `GameTag(rawString:)` 非 nil），`tag=` / `value=` 取到下一个空格为止的任意非空串（比旧版正则 `\w+` 宽，`TagValue.raw` 留原文供 T2-05 按需对齐；语料里 108.6 万个 tag/value 对没有非 `\w` 的），`value` 再按旧版 `parseTag` 规则解析成 `i64`；`Decks.log` 的 Finding 块照抄 4 行窗口；deckstring 解码含 sideboard。运行期依赖只有 `hs-model` + `memchr`（`tree -e normal` 零 serde / regex，`Cargo.lock` 无新包）。
  - 性能（release，读入内存后只跑词法，5 次中位数）：28 MB `Power.log`（`Hearthstone_2026_12_03_23_55_37`，229,344 个 `\n`；词法器 `LexStats.raw_lines` 按 `0x0A` 切段、含末尾空段，计 229,345 段；通过过滤 206,854 行）**16.6 ms**（约 1.7 GB/s；多次运行 16.6–17.9 ms），门槛 20 ms。收尾时 bench 外壳改为 `--gate` 传参后，同一词法器实测中位数 **约 18.5–19 ms**；同机换回旧外壳仍是 17.0 ms，逐步对分确认差异来自 bench 二进制的代码布局、与热路径改动无关（词法器代码未变），余量约 1–1.5 ms。
  - 统计（`scripts/build-rust.sh lex-stats`，GM7 11 个会话 + 15 份 fixture）：Power 1,576,409 行，过滤 8.1%；LoadingScreen 8,319 行，过滤 21.0%；Decks 1,304 行，过滤 0.8%；GameNetLogger 1,112 行，过滤 62.1%；事件 75 种；**Unknown 0、UTF-8 错误 0、时钟异常 0、`LogTime` 倒退 0**（单文件内与归并后）。
  - 对账：独立 Python 基准（`core/hs-log/tests/tools/filter_baseline.py`）对 15 份 fixture 与 GM7 全部 11 个会话逐行比对保留行 `(文件, 行号, 天, 秒, 小数)` 与归并顺序，全部一致；两个跨午夜会话全程单调；deckstring（口径见下方「已拍板」）：GM7 全部 78 个 Finding 块都能解码，Oracle 里 `deck_bound` 且非变体的 GM7 局（9 个会话 61 局）按旧版 `gm7Deck` 规则选出的卡组与 Oracle `header.player_deck` 100% 一致；仓库 4 份 fixture `*.deck.json` 与 GM7 没有同一套牌、不做互证，快档只断言它们本身合法（每张卡含 sideboard 都能在卡库查到）。行长度按 Unicode 标量计（旧版按字素），已断言语料里两种口径没有分歧的行。
  - 测试：快档（单测、15 份 fixture 对入库的 Python 摘要、零 Unknown / 单调、fixture 卡组 JSON 合法、fuzz 2,000 次）`scripts/build-rust.sh test` 热缓存墙钟 **0.89 s**；全量档 `scripts/build-rust.sh test -- --ignored`（现跑 Python 基准、GM7 零 Unknown、跨午夜单调、deckstring 对 Oracle、fuzz 10 万次）全部通过，墙钟约 6.4 s。`clippy -D warnings`、`fmt --check` 退出 0。
  - 构建脚本：`scripts/build-rust.sh` 新增 `bench lex-power [Power.log]`（经 `--gate` 传路径并开启 20 ms 门槛；普通 `bench` 里 `lex_power` 只报告不判门槛，位置参数当过滤词）、`lex-stats [路径...]`；`test` / `bench` 参数里点名 `-p` 时只跑指定 crate（原先固定加 `--workspace`）。

- [x] **T2-04 Oracle 对账工具：`hs-oracle` + 独立包 `oracle-diff`（12-07）**
  - 结构：`core/hs-oracle`（`manifest` / `structure` / `driver` / `record` / `project` / `align` / `diff` / `report`）+ 独立 CLI 包 `core/oracle-diff`（`scripts/build-rust.sh oracle-diff` 调用 `cargo run --release -p oracle-diff -- "$@"`），`xtask` 保持零 workspace 依赖；`hs-model` / `hs-log` / `hs-engine` / `hs-carddb` 保持运行期零 `serde`；未新增 crates.io 依赖（复用 `Cargo.lock` 与 GM7 缓存中的 `serde` derive 及 `hs-carddb-data/build_support/sha256.rs`）。
  - 移植与对齐：逐条移植 `GoldenOracleExportTests.swift` 对局切分（`OracleStructure.games`）、`runPass` 生命周期时序（`createIndex` 先 `reset + bind_deck`，首条块外 `BLOCK_START` 前才调合成开局/重连与 `apply_match_info`）、`MatchInfo` 补齐（`preferred_local_name` 始终按 `oracle-inputs.json` 全部 fixture + 全部 GM7 会话统计，不随快档或 `--slugs` 子集变化）、`gm7Deck` 选牌与 `deckMismatch` 两遍重放（`GoldenOracleExportTests.swift:1182-1190` + `:645`：带卡组跑第一遍，局末经 `OracleView::deck_mismatch()` 判定不符时作废第一遍暂存采样与差异，从全新干净引擎去掉卡组重跑第二遍，不再读 `manifest.deck_bound`），以及 `GoldenOracleSerializer.swift` 的 `CREATED_BY_` base64 JSON 规范化。核实到旧版 `Game.reset()` 不清空 `powerGameStateParser.currentBlock`、仅在 `PowerTaskList` `CREATE_GAME` 处归零（`fixture__2026-09-20-bug-t11` 重连段首条 `block_end` 由此触发），已在驱动与块深度追踪器中对齐；Rewind 检查点不设固定上限、按 `(segment, play_line_no)` 回滚，不静默丢检查点；全量档开启 SHA-256 校验时若 manifest 缺少期望哈希直接报错；单局 JSONL 校验/解析失败或切分/索引失配均记为该局结构失配、其余局照跑并落盘 `last.json`，整次运行退出 1（退出 2 仅保留给语料目录或 `manifest.json` 缺失）；源日志按需建一次行偏移索引以 O(1) 附差异原文；`T2-04.md` §3.1/§3.2 已按实际接口同步。
  - 字段覆盖与替身边界：阶段 2 全部 record 结构体与 `RawRecord` 启用 `#[serde(deny_unknown_fields)]`，投影排除清单 7 项（含 `opponent_tracker.related_cards`）均以显式 `IgnoredAny` 字段流式跳过，78 份 Oracle 全量解析通过（机械保证无未建模的阶段 2 字段）；`PHASE2_EXCLUDED` 常量单测强制与 `stage2/README.md` §4.2 表格一致；`opponent_tracker.package_cards` / `package_label` 单独直接断言构筑不变式 `[]` / `""`。**Echo 替身能力边界**：`EchoEngine` 直接回放 Oracle 自身快照与 `header`（且 `deck_mismatch()` 恒返回 `None`、忽略 `bind_deck`，因此 `bug-t11` 等 `deck_bound=false` 对局在 echo 下不受影响、仍为 0 Diff），只验证解析、对齐、比对链路，不验证引擎投影与卡组不符检测（二者由 T2-05 起的真引擎覆盖）。
  - 验证结果（均来自最终 commit 的实测）：
    - 结构自洽（`test -p hs-oracle -- --ignored`）：78 份 Oracle 全部 **15,481 条**记录按顺序出现、**236 个**强制点一一对应，对局切分（局数、`segments`、`truncated`、`game_start_source`）与 `manifest.json` 100% 一致（耗时约 **1.5 s**）；
    - `oracle-diff --engine echo`（release、多线程 LPT 调度、含全量 SHA-256 校验与 `deny_unknown_fields` 严格解析）：**78 份 0 Diff**，热缓存耗时约 **1.1–1.3 s**（≤ 15 s 预算；机读摘要落 `/Volumes/GM7/rust/tmp/oracle-diff/last.json`）；
    - `oracle-diff --engine null`：78 份均按 T2-04 §3.8 格式输出首差异与 `field_path` 汇总表，无 panic；`--slugs fixture__2026-10-05-g7-rewind --all | head -50` 无断管 panic；
    - 默认 `oracle-diff`（不带 `--engine`）：先判引擎再加载 manifest，无论语料是否存在（含 `HSTRACKER_ORACLE_DIR=/nonexistent`）均报「引擎未实现」并退出 1（`scripts/test.sh` 最后一步按设计保持红灯，待 T2-07 转绿）；
    - 语料缺失（`HSTRACKER_ORACLE_DIR=/nonexistent`）：全量档 `oracle-diff --engine echo` 退出 2，全 workspace 快档 `scripts/build-rust.sh test` 打印 `ORACLE SKIPPED` 并通过（`hs-oracle` 24 条单测与仓库 15 份 fixture 驱动自检照跑）；
    - 快档（`scripts/build-rust.sh test` 全 workspace，含 16 份 fixture 结构自洽 + Echo 对账 + Null 冒烟，热缓存、不含编译）：总耗时约 **1.5–1.9 s**（≤ 3 s 预算），其中 `fixture_tier` 集成测试耗时约 **0.5 s**（16 份结构自洽 3,119 条记录 / 48 个强制点约 **0.10 s**，16 份 Echo 对账含全集 `preferred_local_name` 约 **0.25 s**）；`clippy --workspace --all-targets -- -D warnings`、`fmt --all -- --check`、`xtask sync-cards --check` 全部退出 0。

## 阶段 0 验收摘要（✅ 已完成）
- [x] 语料备份（6 会话 / 60 MB）、清理 `uniffi-cli`（634 MB）、核实 `/Volumes/GM7` Spotlight 已关、拍板第 10 节全部 7 项偏好
- [x] 同日 A/B 与探针 `P0–P6 / V1–V3` 锁定 **1B 单透明窗 + 默认 0 全屏 `.mask` + 非对局 `orderOut` + 切回 `orderFrontRegardless()`**
- [x] `dev0923` 落 P0 三包 + 返工 `da77f64b`（空 `maskedRects` 摘 `.mask`、停跑 3 战棋 Watcher、大卡池真 `LazyVGrid` + 分级限流 + 100 MB LRU、卡库升 `258741`、悬停校准 JSONL + 局末防截断归档）
- [x] **Release 实机复测全部通过（12-05）**：
  - **帧率（4 局构筑天梯，1,436 s / 208,872 帧）**：合并 Avg `145.4` / 中位 **`146.1 fps`**（达同日裸跑 `146.4` 的 **`99.3%–99.8%`**，较止血前 `109.6` 升 `+36 fps`）；4 局中位 `1% low` **`25.8`**（去截图单帧 `26.2`，较裸跑 `27.5` 仅 `−1.3~1.7 fps ≤ 3 fps`）；中位 `miss 8.3%`（裸跑 `8.7%`）；`.mask` 占空比 `8.3%–14.2%`；`skylight_hitch = 0`。（另排障闭环：10 月→12 月 `1% low` 从 ~50 降至 ~25 已实测排除 HSTracker / 采样器 / GM7 / `libMTLHud`，属炉石 `37.2` Unity `6000.3.25f1` 在 macOS `27.3 Beta` 自身 ~115 ms CPU 停顿）
  - **内存与磁盘 LRU**：4 局局内 RSS 峰值 `279.6 MB`（`phys_footprint` 222–292 MB，含 ~169 MB Mono）；练习模式翻大衍生池（限流下载 352 张）**峰值 RSS `376.1 MB ≤ 400 MB`**（较 12-02 事故 `3,269 MB` 降 `−88.5%`）、退池回落 `264 MB` / `footprint 336 MB`；卡图缓存 `662 MB → 91 MB ≤ 100 MB`
  - **数据飞轮**：悬停校准 `/Volumes/GM7/hstracker-corpus/hover-calibration/2026-12.jsonl` 落盘 684 行；GM7 归档 `/Volumes/GM7/hstracker-corpus/raw/Hearthstone_2026_12_05_19_45_39/` 4 份核心日志齐全（防截断保住 `41 KB LoadingScreen.log`）

## 阶段 1 退出标准
- [x] 基于 `dev0923` 的 `LogFallbackTests`（纯日志、关闭 Mirror）封装离线 Golden Oracle 导出驱动，支持 15 份既有 fixture（15 局）+ GM7 新归档构筑语料
- [x] 在每个 `BLOCK_END` 完整排空延迟队列（待定玩家动作、16ms 合并器、`main.async`）后，确定性产出标准 JSON 快照（覆盖 `PlayerCardZones` 分区、同名按 `ExtraInfo` 分行/排序/后缀、奥秘、66 种计数器、全局效果、高亮与关联卡，且 `CREATED_BY_` base64 JSON 键序规范化）
- [x] 连续两轮导出逐字节一致（确定性校验通过），Golden 语料包落盘 `/Volumes/GM7/hstracker-corpus/oracle/` 供阶段 2–3 `cargo test` 零差异对账

## 阶段 1 导出结果（✅ 已完成，12-06）
- 驱动：`HSTrackerTests/GoldenOracleExportTests.swift`（环境变量 `HSTRACKER_ORACLE_EXPORT=1` 才跑）+ `GoldenOracleSerializer.swift` + 12 条 `GoldenOracleDriverTests`（含 Rewind 自检 `mismatches == 0` 硬断言与 Rewind 前清理延迟检查队列）；生产侧只加 `#if DEBUG` 的 `OfflineReplay` 门控，Release 二进制 `nm | grep -c OfflineReplay` 为 0。
- 语料：15 份 fixture（15 局）+ 9 个 GM7 会话（61 局，含 1 局重连）+ 2 个不绑套牌变体 = **78 份 JSONL**；写盘快照 **15,405** 条（另去重 12,041 条）；75 份绑定套牌（`bug-t11` 的测试套牌缺 `SC_000`，按设计退回不绑定）；6 次回溯，回溯重放自检全部 0 差异；47 局走真实 LoadingScreen 开局、31 局合成开局；结果 34 胜 42 负，2 份截断 fixture 无局末汇总。
- 确定性：本地时区（Asia/Taipei）与 `TZ=UTC` 各全量导出一次，`diff -r` 逐字节一致。单轮 **约 35 分钟**（2,057 / 2,082 秒），语料 **933 MB**（最大单局 `Hearthstone_2026_12_03_23_55_37__g08` 88.7 MB）。
- 落盘：`/Volumes/GM7/hstracker-corpus/oracle/`（`manifest.json` + `games/*.jsonl`，manifest 列出 `known_deviations`）。
- 阶段 1 拍板定论：接受 `MatchInfo` 从日志 `PlayerID / PlayerName` 补齐（阶段 2 Rust 侧单局建议优先按起手手牌可见 `CardID` 识别我方）；`bug-t11` 维持无卡组导出不重跑全量双导；保留 933 MB 全量 `entities` 对账表以便阶段 2 定界引擎层与规则层差异。
- 基线固化的离线时序（manifest `known_deviations` 共 10 项，任务书原批 2 项，其余 8 项为实现时新增；阶段 2–3 对账白名单须照单收录，Rust 侧按同样时序匹配）：
  - `secrets_avenge_deferred_to_top_block_end` / `secrets_reckoning_deferred_to_top_block_end`：复仇、清算判定（实机后台线程 sleep 50 / 100 ms）改到最外层 `BLOCK_END` 执行（任务书原批）。
  - `turn_queue_deferred_to_top_block_end`：回合开始处理（实机每 100 ms 轮询换牌完成）改到块结束，换牌未完成则顺延到下一次排空。
  - `hero_assignment_deferred_to_top_block_end`：设置双方英雄（实机等玩家实体出现）改到块结束，实体未就绪则顺延。
  - `transformed_secret_removal_deferred_to_top_block_end`：移除被变形的奥秘（实机等 3 秒）改到块结束。
  - `remote_live_secrets_disabled`：竞技场奥秘池不读远程数据。
  - `mulligan_guide_disabled`：换牌指引整段跳过。
  - `per_game_independent_replay`：每局从干净状态独立重放。
  - `synthetic_reconnect_resets`：合成重连前补一次 `reset()`。
  - `match_info_from_log_player_names`：`MatchInfo` 由日志玩家名补。

## 下一步做什么
1. ~~**T2-01**~~ ✅ 12-07 完成（见上方「阶段 2 进度」）。
2. ~~**T2-02**~~ ✅ 12-07 完成（`scripts/test.sh` 第 2 步 `sync-cards --check` 现已通过）。
3. ~~**T2-03**~~ ✅ 12-07 完成。
4. ~~**T2-04**~~ ✅ 12-07 完成（`hs-oracle` + 独立包 `oracle-diff`，78 份结构自洽 + echo 0 Diff）。
5. 按顺序推进 T2-05 / T2-06 `hs-engine` → T2-07 行模型 → T2-08 协议 → T2-09 `hs-io`。依赖图见 [stage2/README.md](stage2/README.md)。
6. 阶段 2 只比实体层与行模型。`secrets` / `counters` / `active_effects` / `highlights` / `related_cards` 归阶段 3，投影清单见 README 第 4.2 节。

## 已拍板
- 联网（12-06）：全体系只有两个联网步骤，都只在你手动执行时联网、下载只落 GM7：`sync-cards`（只连 github.com）和 `scripts/build-rust.sh fetch`（只连 crates.io，仅在新增或升级依赖时跑）。工具链组件不在 `fetch` 里，下载前先报组件与大小，经你同意再装。
- 测试预算（12-07）：拆两档执行——快档 `cargo test` ≤ 3 秒（单测 + 仓库内 15 份样本局 / 16 份对账），全量档 `oracle-diff` ≤ 15 秒（优化编译多线程跑全部 78 局语料）；已同步更新 [blueprint.md](blueprint.md) §8 与 [stage2/README.md](stage2/README.md) 第 5 节。
- 依赖源（12-07）：**选方案 B**（仓库只留 `Cargo.lock` 清单，第三方源码放 GM7 缓存，不做 `cargo vendor` 入库；平时仍 100% 离线，以后想切 A 随时可切）；已同步更新 [blueprint.md](blueprint.md) D-11 / §6.1、[stage2/README.md](stage2/README.md) 第 6 节与 [stage2/T2-01.md](stage2/T2-01.md)。
- `clippy` / `rustfmt` 下载（12-07）：同意直接安装到 GM7（T2-01 开工直接装）；已同步更新 [stage2/T2-01.md](stage2/T2-01.md)。
- 分支（12-07）：**直接在 `dev0923` 上推进**，不另拉重写分支；已同步更新 [blueprint.md](blueprint.md) D-12 与 [stage2/README.md](stage2/README.md) 第 7 节。
- `docs/PLAN.md`（12-07）：**即刻停用**，今后只维护本页 `docs/rewrite/status.md`；已同步更新 [AGENTS.md](../../AGENTS.md) 与 [stage2/README.md](stage2/README.md) 第 7 节。
- Rewind 同毫秒吞行（12-07）：若 T2-05 对账确实撞上旧版按时间区间误吞同毫秒正常行的 bug，**保留新版正确行为 + 登记为有意修复的新偏差**（不复刻旧 bug；出现时仍须给出具体复现行号与影响面，经核实后再写入对账白名单）；已同步更新 [stage2/T2-05.md](stage2/T2-05.md) 与 [stage2/README.md](stage2/README.md) 第 4.4 节。
- 快档 / 全量档重 I/O 划分（12-07）：保持快档 ≤ 3 s（热缓存、不含编译），**把 78 局 Oracle 扫描和端到端真跑两遍 `sync-cards`（NFC 负向）挪到全量档（`scripts/test.sh` / `oracle-diff`）**，快档只留轻量单测和小样本；已同步更新 [stage2/README.md](stage2/README.md)、[stage2/T2-02.md](stage2/T2-02.md) 与代码（`#[ignore]` + `scripts/test.sh` 跑 `--ignored`，快档墙钟由 `2.2 s` 降至 **`0.83 s`**）。
- `sync-cards --fetch` 落盘位置（12-07）：**下载改存 GM7**（`/Volumes/GM7/hstracker-corpus/carddefs/<build>/CardDefs.xml`，严格遵循“下载只落 GM7”原则；离线查找先查 GM7 再回退仓库已有 `downloaded-frameworks/cards/<build>/`）；已同步更新 [stage2/T2-02.md](stage2/T2-02.md) 与 `sync-cards` / 测试查找代码。
- Tag 值类型（12-07）：**`tag value` 统一采用 `i64`**，对齐旧版 Swift `Entity` 的 64 位 `Int`，避免逼近 `i32::MAX` 的日志值溢出（语料里已有 `value=2133051101`）；已同步更新 [stage2/T2-03.md](stage2/T2-03.md)（词法层 `value=`）、[stage2/T2-05.md](stage2/T2-05.md)（实体动态 Tag 表 `Vec<(GameTag, i64)>`）与 [stage2/T2-06.md](stage2/T2-06.md)（实体快照 `tags: Vec<(GameTag, i64)>`）。
- T2-04 `oracle-diff` 承载形态（12-07）：**单独拆成独立包 `core/oracle-diff`**，不挂回 `xtask`，保持 `xtask` 零 workspace 依赖随时可自举 `sync-cards`；`scripts/build-rust.sh oracle-diff` 改调 `oracle-diff` 包；已同步更新 [stage2/README.md](stage2/README.md) 与 [stage2/T2-04.md](stage2/T2-04.md)。
- deckstring 验收口径（12-07）：**接受仓库 4 份 9–10 月 fixture 卡组与 12 月 GM7 会话无重合套牌、无法互证**；deckstring 以 GM7 全部 61 局 `deck_bound` 且非变体局与 Oracle `header.player_deck` 100% 一致 + 单元测试为准（fixture `*.deck.json` 只在快档断言本身合法）；已同步更新 [stage2/T2-03.md](stage2/T2-03.md) 第 5 节。
- `carddb.lock.toml` 新增 `log_enums_sha256` 字段（12-07）：**认可**把 6 个 Swift 日志枚举文件（`Zone` / `Step` / `PlayState` / `Mulligan` / `State` / `TagClass`）的拼接摘要写入 lock，`sync-cards --check` 据此防漏同步；`CardDefs.bin` 字节不受影响。
- T2-04 `oracle-diff` 默认引擎（12-07）：不带 `--engine` 时默认走真引擎 `hs-engine`，T2-04 阶段明确报「引擎未实现」并退出 1；`scripts/test.sh` 不改为跑 `echo`，最后一步保持红灯直到 T2-07 转绿；`echo` / `null` 替身仅在点名 `--engine echo|null` 时启用。
- T2-04 快档预算策略（12-07）：照 T2-04 §3.9 把 16 份 fixture 对账（含结构自洽）放进快档并实测；若全 workspace 快档超过 3 s 须带分项耗时停下汇报，不得自行挪档或放宽预算（实测总耗时约 1.5–1.9 s、`fixture_tier` 约 0.5 s，满足 ≤ 3 s 预算）。
- T2-04 文档与脚本同步（12-07）：将 `docs/rewrite/stage2/T2-04.md`（§3.1 / §3.10 / §4）、`docs/rewrite/blueprint.md`（第 149 行）与 `scripts/build-rust.sh`（第 8 / 74 / 163 行）中残留的 `xtask oracle-diff` 统一改为已拍板的独立包 `core/oracle-diff` 写法。
- 卡组绑定（12-07）：**选 B**，T2-04 驱动逐条移植 `deckMismatch` 两遍重放，`OracleView::deck_mismatch()` 由 T2-05 真引擎实现，替身恒返回无不符。

## 等你拍板的问题
- 暂无。

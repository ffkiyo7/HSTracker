# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-13 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 2：Rust 核心骨架与日志引擎（不含 `hs-rules`）✅ 收口（12-18）**：T2-01～T2-09 全部完成，8 条退出标准逐条核对见下方「阶段 2 退出标准」；总览见 [stage2/README.md](stage2/README.md)（阶段 0 ✅、阶段 1 ✅）
- **阶段 3：停在门口**。任务书草案在 [stage3/README.md](stage3/README.md)，等你过目；`hs-rules` 一行没写（12-17 定的范围）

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

- [x] **T2-05 `hs-engine` 核心实体状态机与对局生命周期（12-09）**
  - `hs-engine`：`state.rs`（`GameState` / `EntityArena` 按 id 直接寻址 / `Entity` 有序 `Vec<(GameTag, i64)>` 标签表 / `EntityInfo` / `PlayerState` / `SessionState { Idle, InQueue, InGame }`）、`block.rs`（区块栈）、`power.rs`（Power 行主分发，逐条照抄 `PowerGameStateParser.handle` 的分支顺序、早 `return` 与尾部排空）、`tag_actions.rs`（创建期标签改为纯值队列 `QueuedTagAction`，照旧版对**每个**创建期标签排队；T2-05 范围内的动作逐个移植，卡牌特例在代码里注明归 T2-06 / T2-07）、`zone_latches.rs`、`lifecycle.rs`（`reset` / LoadingScreen / 合成开局与重连 / MatchInfo / `determinePlayersFromLog` / 延迟检查排空含换牌未完顺延 / 局末）、`rewind.rs`（PLAY 检查点环，容量 16）。全程纯值，零 serde、`#![forbid(unsafe_code)]`，无 `Rc` / `RefCell` / 闭包队列，不读时钟、文件、随机数；`tree -p hs-engine -e normal` 只有 `hs-carddb` / `hs-carddb-data` / `hs-log` / `hs-model` / `memchr`。
  - 对齐旧版时额外照抄的两处行为：`CACHED_TAG_FOR_DORMANT_CHANGE` 行不含 `TAG_CHANGE Entity=`，旧版落到 `CreationTagRegex`，当作当前实体（通常是 0）的创建期标签，会凭空建出实体 0（`bug-t10` L8845 由此对上）；`gametag_3479 = 1`（`bgsConcededChange`）在构筑局也记投降（`Hearthstone_2026_12_05_14_38_36__g01` 由此对上）。旧版正则 `value=(\w+)` 不匹配负数值，整行按普通行处理，也已照抄。
  - Rewind：PLAY `BLOCK_START` 处理前压检查点；命中 `TIME_000tb` 弹回最近检查点并发 `EngineEvent::Rewind`；若该行采样时刚排空过延迟检查，检查点取排空前的状态（旧版重跑时连这次采样一起跳过）。回滚后按块结构跳过 Rewind 触发块尾巴（见下方「已拍板」12-09 条）。快档测试 `core_lifecycle.rs` 在 g7 fixture 上逐字段断言「单遍回滚」与「跳过 `[play_line_no, 尾巴最后一行]` 从头干净重放」的每个顶层块边界状态（共数百个采样点）与终态完全一致，并断言两次 Rewind 为 `(4954, 5959)`、`(11990, 13551)`，尾巴分别止于 L5992、L13584；另有手造行序列的单测覆盖顶层 `POWER` 块只跳自身、尾巴中途 `Reset` / `CREATE_GAME` 清零。
  - `EntityInfo` 字段归属：`discarded` 置 `true`（`Player.handDiscard`）及 `createInDeck` 里的清零、`returned` 写入（`Player.handToDeck` / `boardToDeck`）**归 T2-06**——不在 `2-core` 口径内；T2-05 只照旧版在 `zoneChangeFromOther`（DECK → SETASIDE → HAND）里把 `discarded` 清零，代码注释（`core/hs-engine/src/state.rs`）同样写明。锁存单测覆盖 `was_shuffled_into_deck`（含 Far Sight 排除）、`card_id_on_entering_play`、`was_set_aside_at_setup`（开局进 SETASIDE 置位、进 DECK 清零）。
  - `hs-oracle` 接入：新增 `adapter.rs`（`EngineAdapter` 实现 `ReplayEngine` + `OracleView`，投影 `segment` / `turn` / `step` / `entities` / `game_end_summary` / `header`，`deck_mismatch()` 逐条照抄 `GoldenOracleExportTests.swift:645-668`）；`on_sample_point` 迁到替身专用 `StandInEngine`，驱动经 `EngineRef::{Real, StandIn}` 只对替身发采样钩子；`ReplayEngine` 新增默认 `false` 的 `skips_rewound_tail_line(line)`，驱动对被跳过的尾巴行不采样、不计块外行数；`deck_mismatch` 改在首段 `segment_end` 检查（对齐 Swift `deckChecked`），没有重连时仍在局末；两遍重放抽成驱动内的公共骨架，对账（`drive_and_align`）与只跑引擎的 `replay_deck_check` 共用同一套生命周期时序与两遍判定，单局报告与 `last.json` 新增引擎实测的 `deck_bound` / `deck_mismatch` / `replayed_without_deck`（汇总 `deck_bound_games` / `replayed_without_deck_games`，人读报告多一行「卡组判定」）；删除 `OracleError::EngineNotImplemented`（原断言它的 2 条 T2-04 测试改为「真引擎 + 语料缺失 → `CorpusMissing` / 退出 2」）。
  - 身份硬断言：只对真引擎做；Oracle `header.player_id > 0` 时必比，引擎没推断出来与推断错误同等记为结构失配，只有 Oracle 自身 `player_id <= 0` 才不比；报告与 `last.json` 增加每局 `identity_checked` / `identity_ok` 与汇总 `identity_checked_games` / `identity_ok_games`。
  - 验证结果（耗时数字取自提交前在同一份代码上的一次完整验证；最终 commit 上的复跑另有记录，耗时有正常抖动）：
    - 5 份代表语料 `oracle-diff --stage 2-core`：**5 局 0 Diff，身份核对 5 / 5 一致**；g7 两次 RewindEvent 逐一对上；卡组判定为引擎实测：5 局第一遍都绑定卡组，只有 `bug-t11` 判出 `not in the bound deck: SC_000` 并解绑重跑第二遍（0 Diff），其余 4 局判相符、只跑一遍；
    - 78 份 `--stage 2-core`（参考、不设门）：**78 局 0 Diff，身份 78 / 78**，含 GM7 两局 Rewind（`12_03_23_55_37__g03`、`12_05_20_41_21__g13`）各 1 次 Rewind 对上、无结构失配与幽灵实体；卡组第一遍绑定 76 局，只有 `bug-t11` 判不符重跑（与 Swift 导出的 75 局绑定一致）；
    - 78 份 `--stage 2-full`（参考）：78 局都有差异、0 结构失配；**`oracle-diff` 默认每局只报首个差异，汇总表只反映首差异**：78 局的首个差异都是 `opponent_tracker.counts.deck`（行模型归 T2-07）。这不代表其余字段已对上——适配器尚未投影 `extra_info`、`opponent_hand`、`player_tracker` 等（归 T2-06 / T2-07），完整差异面要用 `--all` 复跑；`scripts/test.sh` 最后一步因此仍是红灯，从「引擎未实现」变成「有差异」；
    - 快档 `scripts/build-rust.sh test`（全 workspace，热缓存，墙钟含 cargo 启动）**1.91 s / 1.86 s**（连跑两次，≤ 3 s），其中 `hs-oracle` `fixture_tier`（3 条）0.71 s（含 4 份 fixture 真引擎 2-core，以及只读仓库 fixture、不依赖 GM7 的真引擎 `deck_mismatch` 正反两方向测试：`bug-t11` 判不符并走第二遍、`standard` 相符只跑一遍）、`hs-oracle` 单测 0.10 s、`hs-engine` `core_lifecycle`（9 条）0.03 s；`HSTRACKER_ORACLE_DIR=/nonexistent` 下打印 `ORACLE SKIPPED` 并通过；全量档 `test -- --ignored` 全部通过（墙钟 8.6 s）；`clippy -D warnings`、`fmt --check`、`sync-cards --check` 退出 0；`tree -p xtask -e normal` 零 workspace 依赖。
  - 性能摸底（release，只记录；`scripts/build-rust.sh cargo run --release -p hs-oracle --example engine_perf`）：28 MB 会话 `Hearthstone_2026_12_03_23_55_37` 最大单局（第 8 局，82,445 行）整局引擎重放**中位数 8.81 ms**（5 次 8.55–9.91 ms）；最坏单批（相邻两次排空之间）**0.172 ms**（5 次里最坏 0.196 ms）；检查点环峰值 **4,163 KiB**（16 个检查点满环；blueprint 估 1–5 MB）。

- [x] **T2-06 `hs-engine` 卡牌特例与 `EntityInfo` 全字段（12-12）**
  - 结果：78 局 `oracle-diff --stage 2-entities` **0 Diff，身份 78 / 78**（`entities` 14 字段 + `opponent_hand` 8 字段 + `header` + `game_end_summary`）；`2-core` 仍 78 局 0 Diff；没有新增白名单。`2-full` 仍有差异（各局首差异都是 `opponent_tracker.counts.deck`，归 T2-07）。
  - **盲测**：3 个新会话（`12_06_19_53_52` 7 局、`12_07_22_50_17` 22 局、`12_09_22_34_48` 11 局）共 **40 局，首跑即 0 Diff，身份 40 / 40**。语料在 `/Volumes/GM7/hstracker-corpus/oracle-holdout-t2-06/`（370 MB，自带 `oracle-inputs.json`）；复跑：`HSTRACKER_ORACLE_DIR=/Volumes/GM7/hstracker-corpus/oracle-holdout-t2-06 scripts/build-rust.sh oracle-diff --stage 2-entities`。78 局门槛与仓库里的清单没动。
  - `hs-engine` 新模块：`card_tables.rs`（固定产物 179 条）、`card_hooks.rs`、`tag_card_hooks.rs`、`player_events.rs`、`turn_hooks.rs`、`choices.rs`、`godfrey.rs`、`views/opponent_hand.rs`；`hs-model` 新增 `EntityCardRef` / `FakeCardSpec` / `CardMark`。`CREATED_BY_` 只在 `hs-oracle/src/project.rs` 渲染。域 crate 仍零 serde、零 unsafe。
  - **对局数据类型已下沉 `hs-model`（方案 C）**：`entity.rs`（`Entity` / `EntityInfo` / `EntityArena` / `StoredCard` / `GuessedCardState`）、`player.rs`（`PlayerState` / `Side` / `PredictedCard` / `GodfreyCard` / `Mode` / `GameResult`）；`GameState`、`ParserState`、`CardHookState`、`SessionState` 等留在 `hs-engine/src/state.rs`，并从那里重导出搬走的类型。拍板时卡牌特例已经写完，所以搬家是本任务**最后一个**代码 commit，不是第一个；搬完 `2-core` / `2-entities` 仍 78 局 0 Diff，性能不变（9.85 ms）。
  - 抽牌来源黑名单：旧版手牌标记依赖远程配置 `config.json` 的 `draw_card_blacklist`（400 张，抽滤这类常规抽牌不标“由某牌抽到”），不喂它 43 局会有差异。名单快照已内置到 `core/hs-carddb/data/draw_source_blacklist.txt`（见「已拍板」），取自本机旧 app 的网络缓存（12-06 01:35 的响应），没有联网。
  - 测试：`legacy_check.rs` 直接解析旧版 Swift 源码，逐条核对 179 条查表、全部具名特例卡、22 条升级映射、11 个神话组、8 张星舰；`hook_tests.rs` 用合成日志行测带逻辑的特例（含移植的 Forge、拼装、高弗雷用例）；`fixture_tier.rs` 升级为 16 份 fixture 全跑 `2-entities`。
  - 耗时：快档 171 项全过，**1.91 s**（热缓存，≤ 3 s）；全量档 8 项全过；`2-entities` 78 局对账 1.60 s（≤ 15 s）；`clippy -D warnings`、`fmt --check`、`sync-cards --check` 通过。
  - 性能（最大单局 82,445 行，只记录）：整局重放中位数 **9.80 ms**（T2-05 为 8.81 ms），最坏单批 0.171 ms，检查点环峰值 5,956 KiB（T2-05 为 4,163 KiB，多在新增的实体字段，略超 blueprint 估的 1–5 MB）。
  - **未经实战验证**（118 局里对应的特例分支从没触发过，只有源码对照或合成日志测试；12-13 按原始日志复核，个别牌出现过但没走到特例，如寒冰克隆、影舞者索尼娅、木偶剧场、潮池学徒）：
    - 查表：179 条里只有 14 条在真实对局里触发过，其余 165 条靠源码对照。
    - `TRIGGER`：加里维克斯、寒冰克隆、莫拉比、影舞者索尼娅、亡者之灵、高效八爪机器人、钥匙专家阿拉巴斯特、驯化的雷象、笔记能手、克苏恩（破碎之劫）、破碎的巨龙之魂、木偶剧场、指挥官西瓦拉、潮池学徒、游侠斥候。
    - `POWER`：各类“复制目标”牌（除真弦术：合、暗影施法者）、盲眼监视者、费林大使、奥尔多真理追寻者、镣铐水鬼、菲兹尔的照片、打包箱、星域戒卫、战争大师黑角、年迈的真理追寻者、“丛林猎人”赫米特、拉特维厄斯、5 张随机产物牌（天空慈母艾维娜、爆炎流星、学术剽窃、旅社谍战、奴役）。
    - 其他：伊辛迪奥斯、纯净圣母、索瑞森大帝、背叛者高弗雷、三角测量、托林的酒杯、无底玩具箱、食魂者之镰、变色龙卡米洛斯、威兹班、美丽远景、高空眼线。（感知宝珠原列在此处有误：`…12_05_14_38_36__g03` 里我方用过，见 T2-07。）
  - 旧版死代码，没移植：`Block.entitiesCreatedInDeck`（只写不读）、`beatrixCopiedCard`（从未赋值）、`createInSecret` 的来源分支（走不到）。对手施法的“以敌方为目标”一列旧版恒空，已照抄。
  - 坑：GM7 上的 target 目录各 worktree 共用，删掉 worktree 后残留的测试程序会带着旧路径报“文件不存在”（这次是 `every_oracle_card_id_resolves`）；`touch` 对应测试文件重编即可。

- [x] **T2-07 构筑行模型（12-13）**
  - 结果：78 局 `oracle-diff --stage 2-full` **0 Diff，身份 78 / 78**（阶段 2 退出口径）；其中 1 局有 1 条你批准的偏差（感知宝珠，正好 338 个采样点，见「已拍板」）。`2-core` / `2-entities` 仍 78 局 0 Diff。`scripts/test.sh` 首次全绿（协议一步待 T2-08）。
  - **盲测**：T2-06 留出的 40 局首跑 `2-full` 即 **40 / 40 0 Diff**，没有新偏差。
  - 新增：`hs-model/src/tracker.rs`（`CardRow` / `CardZoneGroups` / 两侧视图 / `TrackerSettings`）；`hs-engine/src/views/` 的 `rows` / `deck_list` / `player_zones` / `zilliax` / `player_tracker` / `opponent_tracker`；输入事件 `LinkOpponentDeck` 与 `SettingsChanged`（Rewind 不回退它们）；`hs-oracle/src/deviation.rs`（已批准偏差：限定对局、行区间、字段和采样点数，多一个少一个都报结构失配，区间外照常报差异）。
  - 测试：快档 211 项全过，**2.1 s**（≤ 3 s），`fixture_tier` 升级为 16 份 fixture 全跑 `2-full`；`tests/zone_groups.rs` 36 项（T6～T9、2.7、2.9 与语料没覆盖的路径）。`2-full` 对账 1.7 s（≤ 15 s）。`clippy -D warnings`、`fmt --check`、`sync-cards --check`、全量档通过。
  - 补修（12-13，单独一个 PR）：E.T.C. 备牌扣减、链接对手卡组时的高亮、没有卡组时的手牌高亮；对账器支持一局登记多条偏差。78 局与盲测 40 局 `2-full` 仍全部 0 Diff（只放行登记的采样点）。
  - 性能（最大单局，只记录）：整局重放中位数 9.68 ms，最坏单批 0.266 ms，检查点环峰值 5,956 KiB，与 T2-06 持平（不含行模型计算，脚本没有每批算视图）。
  - 与旧版不同、但语料比不出来的两处：同名卡附加信息不同时牌库 / 手牌 / 已打出各自分行（旧版牌库与已打出会合成一行、附加信息随机取一张）；不分区时奇利亚斯按本体记账，抽到后牌库行能正确扣掉。
  - **未经实战验证**（118 局没有，只有手写测试）：链接对手卡组（分区与不分区）、高弗雷行、按附加信息分行、我方拼好的奇利亚斯、有卡组时的不分区列表、排队态、对账配置以外的设置组合、华丽的威兹班。

- [x] **T2-08 协议：`proto/schema.def` + `xtask gen-proto` + `hs-proto` + Swift 往返（12-18）**
  - 结果：`xtask gen-proto --check` 通过；`xtask proto-roundtrip` **Rust → Swift → Rust 11 个用例逐字节一致、Swift → Rust → Swift 16 个用例值与字节一致**，两端 `SCHEMA_HASH = 0x6d4f9597a73d2aff`；`Proto.swift` 在 `swiftc -swift-version 6 -warnings-as-errors` 下零警告（`/usr/bin/swiftc` 直编，零 SwiftPM，产物与 module cache 在 GM7 `rust/tmp/`）。`scripts/test.sh` 首次 **6 步全绿**（协议两步不再跳过），`2-full` 78 局仍 0 Diff。
  - `proto/schema.def`（308 行）：DSL 支持基础类型、`Option` / `Vec`、`struct`、带显式 u8 tag 与关联字段的 `enum`、`panels` 目录。15 个面板占住 `PanelId` 1～15（阶段 2 的 9 个 + 阶段 3 的 6 个）；`InputEvent` 7 个变体、`ColdRequest` / `ColdResponse` / `CardInfo` / `EngineConfig`。字段取舍见文末「待你过目」。
  - 生成器 `core/xtask/src/gen_proto/`：手写递归下降（词法 + 语法约 300 行，另有校验与单测），零 `syn` / proc-macro，xtask 仍零 workspace 依赖。校验未定义类型、重复 tag / 字段 / 面板 id、类型引用成环、`Vec` 元素可能 0 字节（防畸形长度前缀空转）、Rust / Swift 关键字。`SCHEMA_HASH` 是规范化 AST（去注释与空白）的 FNV-1a 64；生成物头部另写一行 schema.def **原文**指纹，所以只改注释也会被 `--check` 拦下（SCHEMA_HASH 不变）。实测：Proto.swift 末尾加 1 个空格、generated.rs 加 1 个换行、schema.def 改一个注释字、改一个字段类型，`--check` 都退出 1；还原后退出 0。
  - `hs-proto`：`codec`（小端读写、基础类型、`ProtoError`；长度前缀按「每元素最少字节」对剩余长度做下界检查，预分配上限 4096）、`frame`（`SnapshotBuilder`：逐面板比字节，不变沿用旧 generation，有变化帧 `version + 1`，全无变化返回同一帧字节；`FrameView`：校验 magic / schema_hash / 目录越界 / 未知或重复面板，`apply_changed` 只解 generation 变了的面板、失败整帧不生效）、`convert`（`hs-model` 视图 → 协议类型）、`card_info` / `handle_cold_request`。`#![forbid(unsafe_code)]`，`tree -p hs-proto -e normal` 只有 `hs-carddb` / `hs-carddb-data` / `hs-model`。测试时 dev-依赖 `hs-engine` / `hs-log`（不成环）。
  - 测试（`test -p hs-proto` 14 项）：Golden 往返、generation 不变量（只改对手手牌时只有它与 `version` +1，无变化帧字节不变，改回旧值 generation 继续涨不回退）、帧头字节布局、畸形输入（任意长度截断、坏 magic、错 hash、offset / len 越界与溢出、未知 / 重复面板、`panel_count` 过大、载荷截短且不部分改写、非法 tag / bool / UTF-8、超大 `Vec`、多余字节）、2 万次确定性字节扰动零 panic；真引擎整链路：仓库 fixture `2026-09-14-standard` 每个块外采样点建帧、解码，内容与引擎视图逐面板相等，内容不变的帧不涨 version。
  - 往返流程：`xtask proto-roundtrip` = `cargo run -p hs-proto --example proto_golden -- write` → `swiftc` 直编 `Proto.swift` + `core/hs-proto/tests/swift/roundtrip.swift` → Swift 驱动解码全部 Rust 用例、断言关键字段（中文串、`i32`/`i64`/`u64` 边界、占位牌、`None`/`Some`、空 `Vec`），按 generation 跳过未变面板（第二帧只解 `opponentHand`）、畸形输入只抛错，复编写 `.swift.bin`，并按同样的值构造 `InputEvent` / `ColdRequest` / `EngineConfig` → `proto_golden verify` 逐字节核对。用例值两边手写，`examples/proto_golden/cases.rs` 与 Swift 驱动要一起改。
  - 设计放置（记「待你过目」）：`OpponentHandCard` 从 `hs-engine` 下沉 `hs-model`（引擎重导出，调用方不变），新增纯数据 `hs_model::SessionView` 与 `hs_engine::views::session()`；`SessionState` 仍是引擎机件。`GameState → SnapshotPanels` 的几行胶水不进 `hs-proto`（它不能依赖引擎），阶段 4 放 `hs-app`，现在写在测试里。

- [x] **T2-09 `hs-io`：会话发现、文件监听、`.hsrec`、连续会话（12-18）**
  - 结果：`hs-io` 测试全绿；连续会话重放 46 局 + 盲测 40 局对独立重放 Oracle **0 Diff**；`.hsrec` 录了再放与直接喂入**逐帧逐字节一致**（仓库 fixture + GM7 全部 16 个原始会话）；`scripts/test.sh` 6 步全绿；没有新偏差。
  - **Q8 spike**：
    - `polling` 3.12.0 没有 `EVFILT_VNODE`（源码 TODO，过滤器 trait 是私有 `unsafe trait`，外部补不上），淘汰。
    - `notify` 8.2.2 默认 FSEvents 后端：文件一直开着写（炉石就是这样）时追加**收不到** `Modify(Data)`，关文件后才报，淘汰。
    - `notify` 8.2.2 的 kqueue 后端（`macos_kqueue`），逐个文件挂监听：GM7 上追加 500 次，0 漏，p50 0.17 ms、p99 0.37 ms、最大 0.78 ms；内置盘 p99 0.38 ms。只监听目录收不到追加。
    - **选用** `notify = { version = "8", default-features = false, features = ["macos_kqueue"] }`，新增锁定：`notify 8.2.2`、`kqueue 1.2.1`、`kqueue-sys 1.1.2`、`mio 1.2.6`、`libc 0.2.191`、`bitflags 2.13.2`、`log 0.4.35`、`notify-types 2.3.1`、`walkdir 2.5.1`、`same-file 1.0.6`（另有只在其他平台编译的锁定条目）。经 `scripts/build-rust.sh fetch` 从 crates.io 下载，只落 GM7。workspace 仍是 `unsafe_code = "forbid"`，没建 `hs-sys`。
  - **`hs-io` 模块**：
    - `tailer.rs` `FileTailer`：只交出完整行，半行留着等下一次；按 inode 变化或文件变短判定替换 / 截断，从头重读；文件不存在返回空批。
    - `session.rs`：会话目录发现（目录名解析成本地时间，不早于炉石启动时间减 5 秒，取最新）；4 个文件按 Power、LoadingScreen、Decks、GameNet 顺序增量词法，k 路归并，同时刻低序号在前，与 `merge_timeline` 一致。
    - `hs-log` 新增 `LexResume`，按块续接时保留行号、跨日计数与上一时刻。
    - `log_config.rs`：照抄旧版 `CoreManager.setup` 的检查，只查 Power / LoadingScreen / Decks 三节，Power 要求 `Verbose=true`；给出改好的建议文本，**不写文件**。
    - `watcher.rs` `LogsWatcher`：kqueue 唤醒，250 ms 兜底轮询；kqueue 初始化失败时退回纯轮询；会话切换时先把旧会话读完，再报 `SessionStarted`。
    - `feed.rs` `SessionFeeder`：把 Decks / LoadingScreen / GameNet 行翻成引擎输入（排队状态、绑卡组、MatchInfo），规则照抄 `GoldenOracleExportTests` 的 `gm7Deck` 与 `matchInfo`。
    - `hsrec.rs` 飞行记录仪：按喂入顺序记下每一行通过过滤的日志原文（文件、原始行号、跨日天数偏移）和每条非日志 `InputEvent` 的 `hs-proto` 编码，尾标带记录数与 CRC32；读的时候先整份校验再交出记录，半截文件、改坏一个字节、schema 不同都报错不 panic。回放按记下的行号与天数偏移逐行重新词法（`hs-log` 新增 `LexResume::pinned`），所以从会话中段开始录的一段也能还原出一模一样的行。原子写盘（先 `.tmp` 再 `rename`）到 `<语料根>/<YYYY-MM>/<game_id>.hsrec`。
  - **连续会话重放**（`hs-oracle/src/continuous.rs`）：一个会话目录从头到尾只用一台引擎，经 `SessionTailer` 读入、经 `SessionFeeder` 喂入，与逐局独立重放的 Oracle 对账。
    - GM7 5 个会话 46 局全部 **0 Diff**、卡组无不符。
    - 盲测 40 局（`oracle-holdout-t2-06`）**40 / 40 0 Diff**。
    - `12_05_19_45_39` 的排队状态序列逐条断言为 `[InQueue, InGame, Idle] × 4`。
  - **连续重放查出的引擎 bug（已修）**：`create_game_count` 局间不清零。第二局起每次 `CREATE_GAME` 都被当成重连，`Hearthstone_2026_12_05_20_41_21__g13` 的 Rewind 检查点因此对不上。改为上一局已结束时从 1 重新计数。独立重放 78 局 `2-full` 仍 0 Diff、身份 78 / 78，**不需要新偏差**。
  - **测试**：
    - `tests/tailer_io.rs`：半行分 3 次写、截断、原子替换 / 删除重建、会话切换（含过期目录、启动时间下限、非法目录名）、log.config 三种诊断、纯轮询 ≤ 300 ms（实测最坏 260 ms）、kqueue p99 ≤ 50 ms（实测 0.2–0.9 ms，含 inode 替换和新建 `Decks.log`）、按块续接与整文件词法逐行一致。
    - 全量档：GM7 全部原始会话 4 个文件按 ≤ 400 KB 分块续接，230 万行与整文件词法完全一致。
    - `tests/hsrec_roundtrip.rs`：仓库练习局 fixture 加手写的 Decks / GameNet 行，按变长块追加、分批续读，每 97 行插一条模拟输入（悬停、设置变更、窗口、进程状态、链接对手卡组、Mirror 旁注轮流），录成 `.hsrec`、原子写盘、读回；两台全新引擎同步推进，1,961 步、48 帧逐字节一致；抽样截断与改字节全部报错。全量档：GM7 全部 16 个原始会话各录两遍（整段、从第二局入口起），共 427 万步、58,491 帧逐字节一致（debug 档约 19 s）。
    - 连续重放两条测试（debug 档约 4.7 s）和上面两条 GM7 测试放在全量档；`scripts/test.sh` 6 步全绿。
  - **耗时**：
    - 快档 256 项全过，**2.75–2.78 s**（≤ 3 s，余量比 T2-07 的 2.1 s 紧；含 T2-08 新增的协议测试）。
    - `bench lex-power` 中位数：第一段 19.4–19.8 ms（负载约 4.4）；收尾复测 18.16 / 18.91 ms（负载约 2.8），门槛 20 ms。改动前后 A/B 同机对比无退化。
    - `.hsrec` 大小：整段会话 2–62 MB，约为保留行原文加每行 13 字节记录头；按局平均约 2 MB（`12_05_20_41_21` 18 局 33.7 MB），与 blueprint 的估计一致。没有压缩。
    - `clippy -D warnings`、`fmt --check` 通过。
  - **连续重放覆盖不到的会话**：`12_01_23_52_12`、`12_03_22_34_54`、`12_03_23_19_51`、`12_03_23_55_37` 共 15 局的 `LoadingScreen.log` 是 0 字节（旧版停读时截断了它，12-05 起归档才保住），这些局在 Oracle 里都是合成开局。连续喂法看不到 `Gameplay.Start`，没有对应物，所以不比；这正是 `per_game_independent_replay` / `synthetic_reconnect_resets` 两项既定偏差的范围（阶段 2 退出标准 6）。这 4 个会话的 `.hsrec` 录放一致性照常测过。
  - **留给阶段 4**：按局切 `.hsrec`（局末写盘）、引擎 panic 时落盘，要看引擎的对局边界，放在 `hs-app`；`hs-io` 只提供录制器、读取器、路径与原子写盘。
  - **没实测**：kqueue 唤醒与会话切换只在临时目录里模拟过，没对着正在运行的炉石客户端跑；实机排队、换模式、重启客户端时的会话切换都没实测；`.hsrec` 没在实机对局里录过。

## 阶段 2 退出标准（12-18 核对，[stage2/README.md](stage2/README.md) §3）
- [x] 1. 快档 `scripts/build-rust.sh test` 全绿、≤ 3 s：256 项，**2.75–2.78 s**（热缓存、不含编译）。余量只剩约 0.2 s，见「待你过目」。
- [x] 2. `oracle-diff --stage 2-full` 78 份 **0 Diff**、≤ 15 s：1.87–2.18 s；只放行 3 条已批偏差的登记采样点（`etc_sideboard_taken` 3,877、`no_deck_hand_highlight` 1,362、`sphere_of_sapience_position` 338）。
- [x] 3. 28 MB `Power.log` 词法 ≤ 20 ms：中位数 **18.16 / 18.91 ms**（两轮，负载约 2.8）。负载约 4.4 时测到过 19.8 ms。
- [x] 4. `player_id` 78 局 100% 一致：`oracle-diff` 身份硬断言 **78 / 78**。
- [x] 5. 协议生成物新鲜度 + Rust↔Swift 双向 Golden 往返：`scripts/test.sh` 第 4、5 步通过（T2-08）。
- [x] 6. `hs-io` 集成测试全绿；连续重放对独立重放 Oracle 0 Diff：5 个会话 46 局 + 盲测 40 局全部 0 Diff。另有 4 个早期会话 15 局 `LoadingScreen.log` 为 0 字节，Oracle 里全是合成开局，连续喂法没有对应物，属于 `per_game_independent_replay` / `synthetic_reconnect_resets` 两项既定偏差的范围，不比（逐项说明见上方 T2-09）。
- [x] 7. 全部 10 个 crate 继承 workspace lint `unsafe_code = "forbid"`（没有 `hs-sys`）；`tree -e normal` 下 `hs-model` / `hs-log` / `hs-engine` / `hs-carddb` 零 `serde`。第三方依赖 `notify` → `kqueue` / `kqueue-sys` / `mio` / `libc` 内部有 `unsafe`（系统调用封装），我们自己的代码里没有，见「待你过目」。
- [x] 8. 记录项（不设门）：整局引擎重放中位数 9.68 ms、单批最坏 0.266 ms、检查点环峰值 5,956 KiB（T2-07 测，见上方）。
- 没实测：文件监听、会话切换、`.hsrec` 录制都没对着正在运行的炉石客户端跑过（只在临时目录与 GM7 归档上模拟）。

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
5. ~~**T2-05**~~ ✅ 12-09 完成（`hs-engine` 核心状态机，5 份代表语料与 78 份 2-core 均 0 Diff）。
6. ~~**T2-06**~~ ✅ 12-12 完成（卡牌特例与 `EntityInfo` 全字段，78 局 `2-entities` 与 40 局盲测均 0 Diff）。
7. ~~**T2-07**~~ ✅ 12-13 完成（行模型，78 局 `2-full` 与 40 局盲测均 0 Diff）。
8. ~~**T2-08**~~ ✅ 12-18 完成（协议与 Rust↔Swift 双向往返，`scripts/test.sh` 6 步全绿）。
9. ~~**T2-09**~~ ✅ 12-18 完成（`hs-io`、`.hsrec`、连续会话；阶段 2 退出标准 8 条全部通过）。
10. **阶段 3 门口**：任务书草案 [stage3/README.md](stage3/README.md) 等你过目（12-17 定的范围：只起草，不动手实现 `hs-rules`）。你点头后从 T3-01 开工。
11. 阶段 2 只比实体层与行模型。`secrets` / `counters` / `active_effects` / `highlights` / `related_cards` 归阶段 3，投影清单见 README 第 4.2 节。

## 已拍板
- 重写的放权（12-17）：**5 条全部同意**，写进 [AGENTS.md](../../AGENTS.md)「重写的放权」：① 设计放置与阶段 3 任务书拆分由 Claude 自定，记本页「待你过目」；② 新增 Oracle 偏差先登记为「待批」照常推进，task 收尾一次性批，未批不得标 ✅；③ T2-09 spike 的 `polling` / `notify` 由 Claude 自己跑 `fetch`；④ 放开 `unsafe` 仍先问；⑤ 每个 task 一个 PR，`scripts/test.sh` 全绿 + Xcode `build` / `test` 通过后由 Claude 合并。已同步 [stage2/README.md](stage2/README.md) §4.4 / §6 / §7。
- 与红龙支线隔离（12-17）：重写工作不改红龙支线的文件（`Packages/RedDragonCore/`、`Packages/RedDragonSim/`、`Mods/RedDragon/`、`docs/red-dragon/`），也不动本页的红龙小节；见 [AGENTS.md](../../AGENTS.md)「重写的放权」。
- 前端（12-17 确认）：阶段 4 新建 `app/` 是**换工程不换界面**——视觉与交互照旧（D-06、硬约束 3），只甩掉与旧逻辑耦合的依赖（Realm、第三方包、手工 `pbxproj`）。蓝图 12-05 起就这么写，但此前没单独拍过板，今天补上。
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
- Rewind 触发块尾巴（12-09）：**选 A**。g7 对账撞上的是 Rewind 行之后同毫秒的触发块收尾，旧版按时间闭区间一并跳过，按行号保留会把已回滚的实体（124、125 / 124、175、176）重新建成幽灵实体，`entities` 逐下标错位（265 个采样点、4.3 万条差异）。处理：回滚后按块结构跳过 `TIME_000tb` 的 `POWER` 块及其直接父块（到这两层各自的 `BLOCK_END` 为止），不靠时间戳、不跳到块深度 0。全语料 4 处 Rewind 边界已核实：g7 `L5959→L5968→L5992`、`L13551→L13560→L13584`；`Hearthstone_2026_12_03_23_55_37__g03` `L37412→L37421→L37432`；`Hearthstone_2026_12_05_20_41_21__g13` `L188440→L188449→L188460`（后两局 1 秒后的最外层 `PLAY` 块收尾 Oracle 未跳过，引擎也不跳）。跳过层数在恢复检查点前按当时块深度取、最多 2 层（`POWER` 块在顶层时只跳它自己）；`Reset` 或尾巴里出现 `CREATE_GAME` 时尾巴作废、该行照常处理（Review 第 1 轮补，均有单测）。不属于误吞正常行，不新增 `known_deviation`；已同步 [stage2/T2-05.md](stage2/T2-05.md) §3.4。
- 身份核对口径（12-09）：只要 Oracle `header.player_id > 0` 而引擎没推断出我方，就算结构失配（与推断错误同等）；只有 Oracle 自身 `player_id <= 0` 才记为不比；替身不做身份核对。
- `ReplayEngine` 接口（12-09，T2-05 实施）：`on_sample_point` 迁到替身专用 `StandInEngine`，新增 `skips_rewound_tail_line(line)`；已同步 [stage2/T2-04.md](stage2/T2-04.md) §3.2。
- 旧版两处写反的条件（12-12）：**修，不照抄**。感知宝珠（Sphere of Sapience，拍板时误写成“智慧之球”）`Game.handleSphereOfSapienceChosen` 的 `!topCard.isInDeck` 改为在牌库时才处理；高空眼线（Eyes in the Sky）`TagChangeActions.swift:366` 的恒假条件改为「源卡已知、目标未知」。旧 Swift 工程不动；感知宝珠的差异到 T2-07 比 `player_tracker.top/bottom` 才会出现，届时先列行号与影响面、经你确认后再登记偏差。已同步 [stage2/T2-06.md](stage2/T2-06.md)。
- 语料没覆盖的卡牌特例（12-12）：**全部移植**，查表条目自动对照 Swift 源码，带逻辑的手写测试，看板列「未经实战验证」清单。
- T2-06 盲测（12-12）：导出 3 个新会话（12-06、12-07、12-09，约 40 局）到单独目录，原 78 局门槛不变。
- 对局数据类型放哪个 crate（12-12）：**选 C**。阶段 2 复盘发现 T2-05 把 `Entity` / `EntityInfo` / `EntityArena` / `PlayerState` 放在 `hs-engine/src/state.rs`，与 blueprint §3.1 不符；阶段 3 `hs-rules` 要读实体、`hs-engine` 又要调规则，留在引擎会循环依赖。处理：对局数据类型下沉 `hs-model`（可带简单读取方法），解析器内部机件与总装的 `GameState` 留在 `hs-engine`，规则状态作为 `GameState` 字段随检查点一起克隆；T2-06 第一个 commit 纯搬家、搬完 `2-core` 仍须 78 局 0 Diff。已同步 [blueprint.md](blueprint.md) §3.1 与 [stage2/T2-06.md](stage2/T2-06.md)。
- 阶段 2 复盘文档修正（12-12）：status 2-full 首差异表述、T2-05 §5 Rewind 断言区间、T2-06 补认领 `returned`、blueprint 卡库实测数字与枚举来源、删去 `hs-oracle` 里已无用的 `use hs_engine as _;` 占位。
- 旧版 `TriggerKeyword` 读错字段（12-12）：**修，不照抄**。`BlockStartRegex`（`PowerGameStateParser.swift:20`）把 `TriggerKeyword` 写成非捕获组，`matches[5]` 实际是 `EffectCardId`，以下判断从不成立，Rust 侧改读真值：高弗雷虚空记新实体（`:329`）、奥秘计入“已触发”（`:1111`）、开局效果揭示（`TagChangeActions.swift:811`）。旧版其余 `DEATHRATTLE` 判断全属战棋，未移植。78 局 + 40 局盲测的 `2-core` / `2-entities` 仍 0 Diff；高弗雷没有真实对局佐证，奥秘触发记录不在当前比较口径里。旧 Swift 工程不动。
- 盲眼监视者 / 费林大使的控制者比较（12-12）：**修，不照抄**。旧版（`PowerGameStateParser.swift:1123-1131`）拿玩家实体 id 当控制者 id 比，改为比控制者：我方打出后牌库顺序作废，对手打出不影响。118 局里没出现过这几张牌，只有合成日志测试。
- 上面两处修正若在 T2-07 行模型对账里出现差异：先列具体行号与影响面，你确认后才登记偏差，不私加白名单。
- 抽牌来源名单（12-12）：**随仓库带一份，手动更新，不联网**。放在 `core/hs-carddb/data/draw_source_blacklist.txt`（400 张，12-06 快照），编译期内置，引擎经 `hs_carddb::is_routine_draw_source` 查询，正式版与对账用同一份；更新后要重跑 `2-entities`。
- 偏好设置迁移（12-13）：**要迁**。旧版的一次性 JSON 导出在卡组、战绩之外加上 `UserDefaults` 偏好设置，新 App 首启一起导入；已同步更新 [blueprint.md](blueprint.md) D-10 / §3.5 / §8 阶段 5 / §9。
- 品牌更换（12-13）：**随重写分阶段换成自己的品牌**。阶段 3 结束前定名，阶段 4 建 `app/` 直接用新品牌，阶段 5 文案跟上，阶段 6 改仓库名与文档；旧 `HSTracker/` 不改名，`LICENSE` 原作者版权声明保留。已写入 [blueprint.md](blueprint.md) D-13 与 §8。
- 感知宝珠的牌库顶 / 底差异（12-13）：**有意偏差，登记**。仅限 `Hearthstone_2026_12_05_14_38_36__g03` 第 0 段 `Power.log` L58990～L91792 的 `player_tracker.top` / `bottom`，固定 338 个采样点；数目变了就报错。其他对局出现同类差异时单独列给你，不自动放行。
- 奇利亚斯豪华版 3000 型换样子（12-13）：**修，不照抄**。旧版换成拼好的样子时整行重建，张数、衍生标记、下场、高亮都丢了；新版只换卡牌、费用、攻击、生命，其余保留。
- T2-07 照抄的 4 处旧版毛病（12-13）：
  - E.T.C. 备牌拿走后不扣：**修**，拿走的显示 0 张。登记偏差 `etc_sideboard_taken`，78 局里 24 局 3,877 个采样点，盲测 11 局 1,585 个，逐局行号见 [stage2/T2-07.md](stage2/T2-07.md) 附录。
  - 不分区又链接了对手卡组时，高亮查的是我方卡组：**修**，改查对手自己的；118 局没有这种情况，只有手写测试。
  - 没有卡组时从不高亮手牌：**修**。旧版 `Player.swift:478` 读的字段从没赋过值。登记偏差 `no_deck_hand_highlight`，3 局 1,362 个采样点（盲测为 0），行区间见 [stage2/README.md](stage2/README.md) §4.4。
  - 对手是华丽的威兹班时牌库区是空的：**先不修**，要搬一张套牌表，118 局没遇到过。

## 等你拍板的问题
- 新品牌的名字、bundle id、数据目录名：阶段 3 结束前定，不影响 T2-07 及之后的阶段 2、3 任务。
- **无人值守门禁（12-18，`chore/agent-env`）留下的 5 个决定**，全貌见 [docs/agent/README.md](../agent/README.md)：
  1. 红龙分支怎么拿到门禁：红龙分支从不合 `dev0923`，所以 hooks、deny、`check.sh` 在红龙分支上的会话里都不生效。推荐把 `origin/dev0923` 单向合进 `red-dragon/stage-b`（只进不出；12-18 用 `git merge-tree` 试过无冲突）。红龙的规矩是「未经用户指令不 commit」，所以等你说。
  2. 主检出放哪条线：现在主检出停在 `red-dragon/stage-b`，还带着红龙未提交的 3 个文档。推荐主检出回到 `dev0923` 只读，红龙搬进自己的 worktree（守护进程按内容哈希认脚本，换目录不算换程序，搬之前再核一遍）。
  3. 共用看板归零：推荐红龙以后只写 `docs/red-dragon/status.md`，本页「独立子任务：红龙」只留一行链接，两条线就没有共用文件了。这是改 AGENTS.md 已定的分工，所以没动。
  4. Stage D 的 `core/hs-red-dragon`：`lanes.json` 现在把 `core/` 整个归重写，红龙进 Stage D 前要你定这个目录归谁、从哪条线合入。
  5. `.agents/skills/delivery-loop/` 退役：它写的是「合并等用户」，与 12-17 自合并规则冲突；`review.sh` 按主检出当前分支算 merge-base，主检出在红龙分支上时会算错。推荐删掉，改用 `scripts/agent/review.sh`。

## 待你过目
（Claude 按「重写的放权」第 ① 条自定的事项：选了什么、为什么、怎么改回。你看过后挪进「已拍板」或打回。）
- 合并门禁里「Xcode `test` 通过」的口径（12-17 定，12-18 收紧）：全套 577 项除 `OfficialBuildTests.testHostAppIsRecognizedAsOfficial`（本机自签名，预期内）外 **0 失败**，不再有「偶发项单独重跑」的特例。12-18 的 PR #28 修掉了偶发项：根因是前一个测试类在主队列留下积压（实测首个 `setUp` 等了 8.4 秒，超过等卡组的 5 秒上限）。ZoneGroups 3 个回放类在 `setUp` / `tearDown` 排空主队列，等卡组上限放宽到 30 秒；`SecretTests.testSingleSecret_OneMinionDied` 同因超时，等待上限也放宽到 30 秒。全套连跑 2 次都只挂 `OfficialBuildTests`。改回：把 `OfficialBuildTests` 也算失败，即要求全套 0 失败（要先解决签名）。
- T2-08 类型放置（12-18）：`OpponentHandCard` 从 `hs-engine/src/views/opponent_hand.rs` 搬到 `hs-model/src/panels.rs`（引擎原路径重导出）；新增纯数据 `hs_model::SessionView` 与 `hs_engine::views::session()`，引擎内部的 `SessionState` 不动（blueprint §3.1 把它定为解析器机件）。理由：`hs-proto` 只能依赖 `hs-model` + `hs-carddb`（T2-01 依赖图），同 12-12 方案 C 的「数据下沉、机件留引擎」。`GameState → SnapshotPanels` 的组装胶水（四行 `views::* → into()`）不放 `hs-proto`，阶段 4 进 `hs-app`。改回：给 `hs-proto` 加 `hs-engine` 依赖、在里面直接转换（要改依赖图）。
- T2-08 面板字段取舍（12-18）：
  - 有数据源的 4 个面板照搬阶段 2 视图：`playerTracker` / `opponentTracker`（行字段全带，外加后端算好的卡名后缀 `suffix`，前端不做规则）、`opponentHand`（8 个字段）、`sessionState`（`Idle` / `InQueue{排队阶段原文, 是否选了卡组}` / `InGame{场景, GameType, FormatType}`）。卡只传 `CardIdx`，中英文名走冷查询 `CardInfo`；占位牌（`CREATED_BY_…`）与卡库里没有的 id（如 `PET_15_4`）也能传。
  - `syncAlerts`：定 5 种告警（log.config 不存在、缺节、节配置不对、缺 `GameNetLogger.log`、找不到会话目录），数据源是 T2-09 的 log.config 诊断。
  - `boardHud`、`turnTimer`、`playerResources`、`opponentResources` 和阶段 3 的 6 个面板：阶段 2 没有数据源，只占 `PanelId` 放空结构体，等阶段 3 / 4 真正要显示时再加字段（加字段会改 `SCHEMA_HASH`，两端一起重新生成即可）。改回：现在就按旧版浮层补字段，但没有数据源只能填默认值。
  - `InputEvent` 7 个变体：悬停（卡 / 实体 / 无）、设置变更、窗口几何（`f32`）、炉石进程状态、手动指定卡组、链接对手卡组（引擎已有这个输入）、Mirror 旁注（键值对，core 不解析）。卡组按卡 id 原文传，与 `Decks.log` 解出来的一致。`ColdRequest` 只有按 `CardIdx` / 卡 id / dbfId 查卡；`EngineConfig` 只有日志目录、log.config 路径、语料目录（可关）、记牌器设置。
- T2-08 新鲜度校验口径（12-18）：生成物头部多写一行 schema.def 原文指纹，按 T2-08 §5「改 schema.def 任意一字节都失败」从严执行，只改注释也要重跑 `gen-proto`。改回：去掉这行，只按 SCHEMA_HASH（注释不算改动）。
- T2-08 Swift 运行时（12-18）：`Proto.swift` 只用标准库、不 import Foundation，字符串解码用 `String(validating:as:)`（要求 macOS 15，与阶段 4 新 App 的最低版本一致）。阶段 4 要注意：D-11 让新工程默认 `MainActor` 隔离，`Proto.swift` 若直接放进 App target，生成的类型会被隔离到主线程、后台解不了帧；要么放独立 target，要么让生成器加 `nonisolated`。现在的往返测试按 swiftc 默认（不隔离）编译。
- 停点规则改动待写进 `AGENTS.md`（12-18）：主会话转述你的原话「不要停下来等我 除了 unsafe 不允许放开 其他可以告诉他 先做 在汇报里不允许隐瞒就行」，并要求 T2-08 的 PR 改 `AGENTS.md`。T2-08 会话没有改：这句话是经另一个会话转来的，不是你直接说的，而规则文件不能凭会话间的转述改写。T2-08 已按新规则执行，期间没有遇到需要停下的情况。拟改的写法是：「重写的放权」里「`unsafe` 仍须先问」改为「`unsafe`：禁止放开（12-17 用户拍板）」，再补一条「其余情形先做后报，status.md『待你过目』与汇报里不得隐瞒」；「已拍板」开头也同步加一条。你确认后照此改；不改就维持原规则。
- **（事故，12-18，T2-09）内置盘误装了一次 Rust 工具链，已清理**：
  - 经过：在 worktree 的 `core/` 里没经 `scripts/build-rust.sh`、直接跑了一次 `cargo --version`。rustup 按 `rust-toolchain.toml` 自动从网上下载 stable 工具链（6 个组件），装进 `~/.rustup`，约 1.3 GB，落在内置盘。这违反了「下载只落 GM7」和「工具链组件先问」两条。
  - 处理：当场删除 `~/.rustup` 下同一分钟（00:32）新建的 `update-hashes`、`downloads`、`tmp`、`toolchains`。`~/.rustup` 恢复成 0B 空目录，`~/.cargo` 不存在。
  - 防再犯：之后所有 cargo 调用都带 GM7 环境与 `RUSTUP_AUTO_INSTALL=0`。
  - 你要做的：无。如果想彻底防住，可以把 `~/.rustup` 改成只读。
- T2-09 新类型放哪（12-18）：
  - 增量读取、会话发现、log.config 检查、文件监听、行到引擎输入的翻译（`SessionFeeder`）都放 `hs-io`。`SessionFeeder` 是纯逻辑，不碰文件。
  - 连续会话重放放在 `hs-oracle`（`continuous.rs` + `tests/session_continuous.rs`），因此新增 `hs-oracle → hs-io` 依赖。放 `hs-io/tests` 会让 `hs-io` 反过来依赖 `hs-oracle`。
  - 改回：把 `continuous.rs` 挪进独立测试包。
- T2-09 排队状态口径（12-18）：
  - GameNet 状态变成 `INVALID` 时引擎回 `Idle`（原先进 `InQueue{INVALID}`）。`SERVER_GAME_STARTED → INVALID` 这一跳不发事件，因为它是进局后的收尾，发了会把刚进局的状态冲掉。
  - 对局中收到的排队状态一律忽略。
  - 排队时带的卡组取最近一次 Finding 块，前提是它晚于上一局 PowerTaskList `STATE=COMPLETE`。
  - 改回：`hs-engine/src/lib.rs` 的 `QueueState` 分支和 `hs-io/src/feed.rs`。
- T2-09 `create_game_count` 语义变更（12-18）：上一局已结束时，`CREATE_GAME` 从 1 重新计数（原先整个进程一直累加）。逐局独立重放看不出区别，所以 78 局对账不受影响。不改的话，连续会话里第二局起都被当成重连。改回：`hs-engine/src/power.rs`。
- T2-09 log.config 只管 3 节（12-18）：照旧版只检查、只建议 Power / LoadingScreen / Decks。GameNet 日志不靠 log.config（炉石默认就写），只检查文件在不在。建议文本保留其他节原样，`hs-io` 不写文件，由阶段 4 的 App 决定写不写。
- T2-09 余量偏紧的三处（12-18，只记录）：
  - 快档 2.75–2.78 s（预算 3 s；T2-08 加的协议测试也在里面）。
  - 纯轮询最坏 260 ms（断言 ≤ 300 ms）。
  - `bench lex-power` 18.2–19.8 ms（门槛 20 ms，同机 A/B 无退化，高的那几次是机器负载约 4.4 时测的）。
  - 哪项先撞线，就先挪档或查负载，不放宽预算。
- 分支名（12-18）：开工时 T2-08 的 worktree 占着分支名 `rewrite/t2-09`（上面是 T2-08 的提交 `37089435`，后来由那边改名 `rewrite/t2-08` 合并），所以 T2-09 用 `rewrite/t2-09-io`。我没动那个分支。
- T2-09 `.hsrec` 格式里 spec 没写到的取舍（12-18，已同步 [stage2/T2-09.md](stage2/T2-09.md) §3.3）：
  - 日志行记录多存一个 `day: u16`（跨日天数偏移）。不存的话，从会话中段开始录的一局回放时不知道已经跨了几天，时间会错。
  - 只记**通过过滤**的行（喂给引擎的那些），不记被过滤掉的原文：跨日计数只看保留行，所以结果一样，文件小得多。改回：多记一种「原始块」记录。
  - 文件头的会话开始时刻是目录名的**本地钟面时间**折成的秒数，不是 spec 写的 UTC：目录名不带时区，`core/` 又不读系统时区。字段名改成 `session_start_local_secs`。
  - 读取是整份读进内存后一次校验完再交出记录（单局约 2 MB），不是边读边交：这样半截文件绝不会被当成短局读进去。CRC32 是手写的查表实现，没加依赖。
  - `carddb_build` 由调用方传入：`hs-io` 按 T2-01 依赖图不依赖 `hs-carddb`。
  - 按局切文件、局末写盘、引擎 panic 时落盘都要看引擎的对局边界，`hs-io` 不依赖引擎，所以留给阶段 4 的 `hs-app`。`hs-io` 只提供录制器、读取器、路径和原子写盘。
  - 测试里「直接喂」和「录了再放」共用的那套喂法（`tests/hsrec_roundtrip.rs` 的 `Live`：日志行 → 引擎 + `SessionFeeder`，悬停 / 窗口 / 进程状态 / Mirror 旁注不进引擎，顶层块结束、会话层动作、非日志输入之后发一帧）是阶段 4 `hs-app` 胶水的测试替身，不是正式实现。
  - `hs-io` 的 dev-依赖加了 `hs-engine`、`hs-carddb`（只测试用，不成环）。
- T2-09 第三方依赖里的 `unsafe`（12-18，如实记录）：我们自己的 10 个 crate 全是 `unsafe_code = "forbid"`，没建 `hs-sys`，没直调 `libc`。但选用的 `notify` 依赖链 `kqueue` / `kqueue-sys` / `mio` / `libc` 内部有 `unsafe`（kqueue 系统调用的 FFI 封装），和标准库一样是第三方实现。如果你的「unsafe 禁止」也要管第三方依赖，就只能退回纯 250 ms 轮询：删掉 `watcher.rs` 的 kqueue 部分、`Cargo.toml` 去掉 `notify`，延迟从 p99 不到 1 ms 变成最坏约 260 ms。
- T2-09 连续重放没覆盖的 4 个会话（12-18）：`12_01_23_52_12`、`12_03_22_34_54`、`12_03_23_19_51`、`12_03_23_55_37` 共 15 局的 `LoadingScreen.log` 是 0 字节，Oracle 里全是合成开局。连续喂法没有对应物，按退出标准 6 归到两项既定偏差，没写测试去断言「哪里不同」。改回：给这 4 个会话写一条测试，断言连续重放在这 15 局里一局都不进入对局（只证明「确实没有对应物」）。
- 阶段 3 任务书草案（12-18）：[stage3/README.md](stage3/README.md)。T3-01～T3-09 按 Oracle 字段切，每个任务摘掉投影清单里的一项，顺序照 blueprint：盘点与骨架 → L1 → 计数器 → 奥秘 → L2 → L3 → EffectSystem → 台账与审计 → 收口。草案第 5 节列了 5 个要你定的点，其中两条最要紧：
  - `related_cards` 横跨 3 个任务，要给对账器加一个按卡过滤的临时口径。
  - 快档已经 2.75 s，建议把 16 份 fixture 的全字段对账挪进全量档。这是改已拍板的预算口径，所以没动。
  - 没写任何 `hs-rules` 代码。改回：整份草案作废重拆即可，没有代码依赖它。
- 无人值守门禁（12-18，分支 `chore/agent-env`，按你「可持续自运行、无人值守、边界验收清晰、主线和支线边界清晰」的要求建）：
  - 路径归属写成 `scripts/agent/lanes.json`，hooks、`check.sh`、`verify.sh`、`merge-gate.sh`、CI 都读这一份。分了 4 条线：重写、红龙、旧 App 维护（`fix/*`）、门禁（`chore/agent-*`）。不属于任何线的旧 App 文件，重写和维护可以改，红龙不能（照 acceptance.md 的旧宿主约束）。`HSTrackerTests/RedDragon*`、`HSTrackerTests/Fixtures/RedDragon/`、`docs/research/red-dragon*` 原本谁都不管，这次归给红龙。
  - 新加的硬规矩（原先没有、或只是写在文档里）：集成分支上不直接改文件；Claude 不能直接 `gh pr merge`，重写 PR 只经 `merge-gate.sh`（要求同一 commit 的 verify 全过证据、独立审查 APPROVE 且 0 Important、CI 全绿）；裸 `cargo` / `rustup` 一律拦（12-18 那次事故）；递归 / 强制 `rm` 只许在临时目录；`swift build/test` 必须带 `--scratch-path`；门禁文件 Claude 改不了。
  - Stop hook 每轮最多拦 3 次（文章的做法），环境缺失只拦 1 次，避免会话在 GM7 没挂时空转。
  - 改回：删掉 `.claude/settings.json` 的 `hooks` 和 `permissions.deny` 两段即全部失效；脚本和文档可以留着手动用。

## 待批偏差
（按第 ② 条先登记、照常推进的新增 Oracle 偏差；task 收尾时一次性批。）
- 暂无。

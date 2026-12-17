# 阶段 2 任务总览：Rust 核心骨架与日志引擎

> 定稿：2026-12-06（Claude ⇄ agy 讨论后定稿）｜ 上游设计：[../blueprint.md](../blueprint.md) ｜ 进度看板：[../status.md](../status.md)

## 1. 目标与边界

阶段 2 只做**不含游戏规则**的那一半后端：卡库、日志词法、确定性实体状态机、行模型、协议与日志 I/O。做完后，`hs-engine` 读完全部 78 份 Golden Oracle 语料，**实体层与行模型对 Oracle 0 Diff**。

**不在阶段 2**（全部归阶段 3 `hs-rules`）：顶层 `secrets`、`counters`、`active_effects`、`highlights`、`related_cards`，以及 `opponent_tracker.related_cards`。`hs-storage` / `hs-app` / `hs-ffi` / `app/` 也不在阶段 2。

## 2. 任务清单与依赖（严格按序；同一行内可并行）

| 编号 | 内容 | 依赖 | 主要验收 |
|---|---|---|---|
| [T2-01](T2-01.md) | `core/` workspace、构建脚本、离线依赖、lint 与 profile | — | `scripts/build-rust.sh test` 绿；内置盘零 Rust 产物 |
| [T2-02](T2-02.md) | `xtask sync-cards` → `CardDefs.bin` → `hs-carddb-data` + `hs-carddb` | T2-01 | 与 Swift `Cards` 全量逐卡一致；卡名 NFC 硬门 |
| [T2-03](T2-03.md) | `hs-model` 领域类型 + `hs-log` 四种日志词法器 + deckstring 解码 | T2-01（`hs-model` 用到 T2-02 的 `CardIdx`） | 28 MB `Power.log` 词法 ≤ 20 ms；`Decks.log` 解码对 `header.player_deck` 100% 一致 |
| [T2-04](T2-04.md) | Oracle 对账工具（新 crate `hs-oracle` + 独立包 `oracle-diff`）：快档 harness + 全量 CLI | T2-01、T2-03 | 对齐器单测全绿；不依赖引擎的结构自洽 78 份通过；echo 替身 78 份 0 Diff |
| [T2-05](T2-05.md) | `hs-engine` 核心实体机 + 对局生命周期 + Rewind 检查点环 | T2-02、T2-03、T2-04 | 代表 fixture（含 rewind、reconnect）`entities` 基础字段 / `turn` / `step` / `game_end_summary` 0 Diff |
| [T2-06](T2-06.md) | `hs-engine` 引擎内卡牌特例 + `EntityInfo` 全字段 | T2-05 | 全部 78 份 `header` + `entities` + `opponent_hand` + `game_end_summary` 0 Diff |
| [T2-07](T2-07.md) | 行模型（`PlayerCardZones`、排序、`ExtraInfo` 分行、sideboards…） | T2-06 | 全部 78 份 `player_tracker` + `opponent_tracker`（按投影清单）0 Diff |
| [T2-08](T2-08.md) | `proto/schema.def` + `xtask gen-proto` + `hs-proto` + Swift 往返 | T2-07（面板定型后） | 生成物新鲜度校验 + Rust↔Swift 双向 Golden 字节往返全绿 |
| [T2-09](T2-09.md) | `hs-io`：会话发现、kqueue/兜底轮询、`.hsrec`、连续会话 | T2-03、T2-07、T2-08（`.hsrec` 存 `hs-proto` 编码的 `InputEvent`） | 追加/截断/轮转集成测试；连续重放对独立重放 Oracle 0 Diff |

T2-08 的 DSL、生成器和编解码骨架可以和 T2-06 / T2-07 并行，但面板定稿要等 T2-07。T2-09 的 Q8 spike 与 `FileTailer` 可以提前做，`.hsrec` 和连续会话验证要等 T2-08。

## 3. 阶段 2 退出标准（全部满足才进阶段 3）

1. `scripts/build-rust.sh test`（快档）全绿，耗时 ≤ 3 s（不含编译）。
2. `scripts/build-rust.sh oracle-diff --stage 2-full`（全量档，release，多线程）对 78 份语料、按第 4 节投影清单 **0 Diff**，耗时 ≤ 15 s（热缓存）。
3. 28 MB `Power.log`（`raw/Hearthstone_2026_12_03_23_55_37/Power.log`）词法解析 ≤ 20 ms（release，热缓存，取 5 次中位数）。
4. 首张可见手牌出现后，按手牌推导出的 `player_id` 与 Oracle `header.player_id` 在 78 局里 100% 一致。
5. `proto` 生成物新鲜度校验 + Rust↔Swift 双向 Golden 字节往返全绿。
6. `hs-io` 集成测试全绿；同一 GM7 会话目录**连续重放**的每局快照对该局**独立重放**的 Oracle 0 Diff（差异只允许落在 `per_game_independent_replay` / `synthetic_reconnect_resets` 两项已登记偏差上，且逐项解释）。
7. 除 T2-09 spike 若选定的 `hs-sys` 外，所有 crate 为 `#![forbid(unsafe_code)]`；`hs-model` / `hs-log` / `hs-engine` / `hs-carddb` 零 `serde` 依赖。
8. `status.md` 写入记录项：整局引擎重放耗时、单批最坏耗时、检查点环内存（只记录，不设门）。

## 4. Oracle 对账口径

### 4.1 对账面板

| 字段 | 阶段 2 处理 |
|---|---|
| `header`（`player_id` / `opponent_id` / `player_deck` / `game_type` / `format_type` / `build_number` / `deck_bound`…） | 0 Diff |
| `segment` / `turn` / `step` | 0 Diff |
| `entities`（全部 14 个字段） | 0 Diff |
| `opponent_hand`（全部 8 个字段） | 0 Diff |
| `player_tracker`（含 `groups` / `cards` / `top` / `bottom` / `sideboards` / `godfrey_cards` / `counts` / `mode`；行字段含 `highlight_in_hand`、`suffix`） | 0 Diff |
| `opponent_tracker`（除 `related_cards`） | 0 Diff |
| `opponent_tracker.package_cards` / `package_label` | 构筑下恒为 `[]` / `""`，直接断言 |
| `game_end_summary`（`result` / `was_conceded` / `turns`） | 0 Diff |
| `rewind` 标记（`segment` / `play_line_no` / `rewind_line_no`） | 引擎发出的 `RewindEvent` 逐字段一致 |

### 4.2 投影清单（阶段 2 不比，阶段 3 逐项摘除）

| 路径 | 理由 | 摘除时机 |
|---|---|---|
| `secrets` | 奥秘推导属 `hs-rules` | 阶段 3「奥秘」批 |
| `counters` | 66 种计数器属 `hs-rules` | 阶段 3「计数器」批 |
| `active_effects` | `EffectSystem` 属 `hs-rules` | 阶段 3「EffectSystem」批 |
| `highlights` | 悬停协同高亮属 L2 谓词 | 阶段 3「L2」批 |
| `related_cards`（顶层） | 关联卡属 L1/L2/L3 | 阶段 3 对应批 |
| `opponent_tracker.related_cards` | 同上 | 阶段 3 对应批 |
| `queued_action_count` | 旧 Swift 实现细节（延迟创建队列长度），新引擎无对应物 | **永久排除** |

投影清单以代码常量形式落在 T2-04 的对账器里，每项带理由字符串；改动清单必须同时改本表。

### 4.3 对齐规则（关键）

旧导出器在每个采样点都算快照，但**非强制采样点只有整份 payload 与上一条已写盘记录不同时才写盘**（`HSTrackerTests/GoldenOracleExportTests.swift:509-531`）。因此 Rust 侧每个采样点的期望值 = Oracle 中按顺序**最近一条已写盘的同 segment 状态记录**，不能按条数一一对应。采样点种类与触发条件照抄导出器：`setup`、`out_of_block`、`block_end`、`segment_end`、`game_end_state`、`eof`（详见 T2-04）。

### 4.4 已登记偏差

照单收录 `manifest.json` 的 10 项 `known_deviations`（见 status.md）。新增偏差一律**先列出具体行号与影响面**；12-17 起不必停工等批：先写入对账器并标「待批」、记进 status.md「待批偏差」，task 收尾时一次性**经用户核实确认**，有未批偏差的 task 不得标 ✅（见 `AGENTS.md`「重写的放权」）。确认后再写入本节（其中 Rewind 同毫秒吞行已于 12-07 拍板原则：若确实撞上旧版吞行 bug，保留新版正确行为并登记为有意修复，不复刻旧 bug，见 T2-05）。

已登记的新增偏差（代码在 `core/hs-oracle/src/deviation.rs`，采样点数必须正好相符，多一个少一个都报结构失配）：

| 名字 | 对局与行区间 | 字段 | 采样点 | 理由 |
|---|---|---|---|---|
| `sphere_of_sapience_position`（12-13 批准） | `Hearthstone_2026_12_05_14_38_36__g03` 第 0 段 L58990～L91792 | `player_tracker.top` / `bottom` | 338 | 旧版感知宝珠的条件写反，选了「留在牌库顶」也不记位置；新版记 |
| `etc_sideboard_taken`（12-13 批准） | 78 局里 24 局、盲测 11 局，逐局行区间见 [T2-07.md](T2-07.md) 附录 | `player_tracker.sideboards[*].cards[*].count` | 3,877 + 1,585 | 旧版扣减条件永远不成立，从 E.T.C. 备牌拿走的牌仍显示 1 张；新版减掉 |
| `no_deck_hand_highlight`（12-13 批准） | `Hearthstone_2026_12_05_19_45_39__g01__nodeck` L1671～L16017（284）；`fixture__2026-09-20-bug-t11` 第 0 段 L1305～L16805（351）、第 1 段 L21664～L42657（329）；`fixture__2026-10-05-g7-rewind__nodeck` L1138～L32184（398） | `player_tracker.cards[*].highlight_in_hand` | 1,362 | 没有卡组时旧版恒不高亮手里的牌；新版高亮 |

## 5. 两档测试（12-07 已拍板）

| 档位 | 命令 | 范围 | 预算 | GM7 未挂载时 |
|---|---|---|---|---|
| 快档 | `scripts/build-rust.sh test`（即 `cargo test`） | 轻量单元测试与小样本 + 仓库内 15 份 fixture 日志的词法/状态机自洽测试 + fixture 档 16 份 Oracle 对账（不含 78 局 Oracle 全量扫描和端到端真跑 `sync-cards`） | ≤ 3 s（热缓存，不含编译） | Oracle 对账用例 skip 并打印醒目警告；其余照跑 |
| 全量档 | `scripts/build-rust.sh oracle-diff --stage 2-full`（release 下的独立包 `oracle-diff`）与 `scripts/test.sh` | 全部 78 份 Oracle 对账 + 78 局卡库 `card_id` 扫描 + 端到端 `sync-cards` NFC 硬门等重 I/O 用例 | `oracle-diff` ≤ 15 s（热缓存） | **硬失败**（非零退出） |

改动 `hs-log` / `hs-engine` 的 commit 提交前必须跑全量档。

## 6. 依赖策略（修订 D-02 / §6.1，用户 12-06 已放开白名单）

- 跨语言协议与热快照路径**不用** JSON / serde（D-02 原意保留）。
- `serde` + `serde_json`：只用于测试、`xtask`、阶段 5 `hs-storage` 的 Realm JSON 导入。
- `quick-xml`：只用于 `xtask sync-cards`。
- `memchr`：`hs-log` 可用。
- `unicode-normalization`：只用于 `xtask sync-cards` 的卡名 NFC 硬门；运行期直接 `str::cmp`。
- 不引 `rayon`（用 `std::thread::scope`）。
- `hs-io` 的文件事件依赖由 T2-09 spike 决定（`polling` / `notify` / 自建 `hs-sys` 三选一）。
- 联网（12-06 用户拍板）：全体系只有两个联网步骤，都只在用户手动执行时联网、下载只落 GM7：`xtask sync-cards --fetch`（只连 github.com）和 `scripts/build-rust.sh fetch`（只连 crates.io，仅在新增或升级依赖时跑）。其余构建与测试一律 `--offline --locked`。例外（12-17 用户拍板）：T2-09 spike 的 `polling`、`notify` 两个候选可由 Claude 自己跑 `fetch`。
- 工具链组件（`clippy` / `rustfmt` 等）不在 `fetch` 里，下载前先报组件与大小，经用户同意再装。
- 依赖源（12-07 已拍板方案 B）：不进仓库 vendor，离线来源为 GM7 缓存 + 入库的 `Cargo.lock`（见 T2-01 第 3 节第 4 条）。

## 7. 通用约定（每个 task 都适用）

- 工具链与 `CARGO_TARGET_DIR` 只在 `/Volumes/GM7/rust/`；一律通过 `scripts/build-rust.sh` 调 cargo，不直接用裸 `cargo`。
- 只新增 `core/`、`proto/`、`scripts/build-rust.sh` 等新目录或新文件；**不动旧 `HSTracker/` 工程与 `project.pbxproj`**（T2-04 若需读旧导出器常量，只读不改）。
- 以 `dev0923` 为基座（12-07 已拍板，不另拉长期重写分支）；每个 task 一个短分支一个 PR，`scripts/test.sh` 全绿、Xcode `build` 与 `test` 通过后由 Claude 合并（12-17 用户拍板）；Conventional Commits，不带 `Co-Authored-By:`；每个 task 收尾只更新 `docs/rewrite/status.md`（12-07 已拍板停用 `docs/PLAN.md`，现行 `AGENTS.md` 已同步更新）。
- 每个 task 文档的验收命令必须能原样复制执行；结果（耗时、0 Diff 份数）写进 status.md。

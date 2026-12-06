# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-06 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 2：Rust 核心重写（`hs-log` / `hs-engine` / `hs-rules`）**（阶段 0 实机复测 ✅、阶段 1 Golden Oracle 离线基线导出器与 78 份跨时区零差异语料包 ✅ 均已验收提交，正式转入 Rust 侧逐快照对账）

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
1. 启动阶段 2：搭建 Rust workspace（`hs-log` / `hs-engine` / `hs-rules`），先基于 `/Volumes/GM7/hstracker-corpus/oracle/` 跑通 `hs-log` 与 `hs-engine` 实体层逐快照 0 Diff 对账。
2. 逐步推进构筑记牌分区（`PlayerCardZones`）、奥秘、66 种构筑计数器、全局效果、高亮与关联卡对账，覆盖全部 78 份 Golden Oracle 语料。

## 等你拍板的问题
- **无**（阶段 1 已全部验收提交，可直接规划并启动阶段 2）。

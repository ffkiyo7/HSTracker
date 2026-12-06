# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-07 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 2：Rust 核心骨架与日志引擎（不含 `hs-rules`）**：任务已拆为 T2-01～T2-09，总览与退出标准见 [stage2/README.md](stage2/README.md)；**T2-01 ✅（12-07）**，下一个 T2-02（阶段 0 ✅、阶段 1 ✅）

## 阶段 2 进度
- [x] **T2-01 `core/` workspace 骨架与构建脚本（12-07）**
  - 工具链：GM7 `stable-aarch64-apple-darwin` 实际为 **`rustc 1.100.1 (20ddd0171 2026-11-25)`** / `cargo 1.100.1` / `clippy 0.1.100` / `rustfmt 1.11.0-stable`；`clippy`、`rustfmt` 已用 `rustup component add`（`RUSTUP_HOME=/Volumes/GM7/rust/rustup`）装到 GM7（`rustup/` 现 471 MB、`cargo/` 110 MB）。`core/rust-toolchain.toml` 只写 `channel = "stable"`。
  - workspace：`hs-carddb-data` / `hs-carddb` / `hs-model` / `hs-log` / `hs-engine` / `hs-proto` / `hs-io` / `hs-oracle` / `xtask` 共 9 个 crate（edition 2024、resolver 3），按 T2-01 §3 第 8 条依赖图互链；workspace lint `unsafe_code = "forbid"` + `missing_debug_implementations` / `unreachable_pub` 警告；profile 按 §3 第 6 条。cargo 1.100 的 `unused_dependencies` 会对骨架期没用上的依赖告警，各 crate 用 `use xxx as _;` 占位链接（注释写明后续 task 用上后删）；未被引用的 `serde` 暂不写进 `[workspace.dependencies]`（cargo 同样会告警），需要 derive 时再加。
  - 依赖：`scripts/build-rust.sh fetch`（经代理连 crates.io）锁定并下载到 GM7：`quick-xml 0.42.0`、`unicode-normalization 0.1.26`（带 `tinyvec 1.13.3`）、`memchr 2.8.4`、`serde_json 1.0.154`（带 `serde 1.0.229` 等）；`core/Cargo.lock` 入库，其余命令一律 `--offline --locked`。
  - 构建入口 `scripts/build-rust.sh`：子命令 `build` / `test` / `oracle-diff` / `bench` / `xtask` / `tree` / `cargo <sub>` / `fetch`；挂载检查除了目录存在还要求是独立挂载点（防 `/Volumes/GM7` 残留成内置盘空目录），可用 `HSTRACKER_GM7_ROOT` 覆盖来模拟；另设 `RUSTUP_AUTO_INSTALL=0`、`TMPDIR=/Volumes/GM7/rust/tmp/`。`clippy` / `rustfmt` 没装时透传会打印提示并跳过（降级）。
  - 收口入口 `scripts/test.sh`：前置检查 GM7 与 Oracle 语料（缺失退出 2），再依次跑快档 → `xtask sync-cards --check` → 协议（`proto/schema.def` 不存在时跳过并提示）→ `oracle-diff --stage 2-full`。**目前按设计在第 2 步失败**（`sync-cards` 由 T2-02 实现，`oracle-diff` 由 T2-04 实现），阶段 2 收口前才能全绿。
  - 验收结果（完整输出见 `.agent-tasks/t2-01/results/verify.log`，28 项全部符合预期）：`fetch` / `build` / `test`（9 个 crate 的冒烟测试全部运行，共 11 条；二次运行耗时 0.24 s）/ `xtask --help` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo fmt --all --check` 均退出 0；`cargo tree -e normal` 确认 `hs-carddb` / `hs-model` / `hs-log` / `hs-engine` 零 serde；GM7 路径不存在、目录存在但不是挂载点两种模拟均退出 2 并给出可读提示；在 `hs-model` 写 `unsafe {}` 编译失败（`error: usage of an unsafe block`，exit 101）后已还原（sha256 一致）；`~/.cargo` 不存在、`~/.rustup` 仍为 0B 空目录、`find core -name target -maxdepth 2` 无输出；`git status` 只有新增文件和 `.gitignore`。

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
2. 按顺序推进 T2-02 卡库 → T2-03 `hs-model` / `hs-log` → T2-04 Oracle 对账工具 → T2-05 / T2-06 `hs-engine` → T2-07 行模型 → T2-08 协议 → T2-09 `hs-io`。依赖图见 [stage2/README.md](stage2/README.md)。
3. 阶段 2 只比实体层与行模型。`secrets` / `counters` / `active_effects` / `highlights` / `related_cards` 归阶段 3，投影清单见 README 第 4.2 节。

## 已拍板
- 联网（12-06）：全体系只有两个联网步骤，都只在你手动执行时联网、下载只落 GM7：`sync-cards`（只连 github.com）和 `scripts/build-rust.sh fetch`（只连 crates.io，仅在新增或升级依赖时跑）。工具链组件不在 `fetch` 里，下载前先报组件与大小，经你同意再装。
- 测试预算（12-07）：拆两档执行——快档 `cargo test` ≤ 3 秒（单测 + 仓库内 15 份样本局 / 16 份对账），全量档 `oracle-diff` ≤ 15 秒（优化编译多线程跑全部 78 局语料）；已同步更新 [blueprint.md](blueprint.md) §8 与 [stage2/README.md](stage2/README.md) 第 5 节。
- 依赖源（12-07）：**选方案 B**（仓库只留 `Cargo.lock` 清单，第三方源码放 GM7 缓存，不做 `cargo vendor` 入库；平时仍 100% 离线，以后想切 A 随时可切）；已同步更新 [blueprint.md](blueprint.md) D-11 / §6.1、[stage2/README.md](stage2/README.md) 第 6 节与 [stage2/T2-01.md](stage2/T2-01.md)。
- `clippy` / `rustfmt` 下载（12-07）：同意直接安装到 GM7（T2-01 开工直接装）；已同步更新 [stage2/T2-01.md](stage2/T2-01.md)。
- 分支（12-07）：**直接在 `dev0923` 上推进**，不另拉重写分支；已同步更新 [blueprint.md](blueprint.md) D-12 与 [stage2/README.md](stage2/README.md) 第 7 节。
- `docs/PLAN.md`（12-07）：**即刻停用**，今后只维护本页 `docs/rewrite/status.md`；已同步更新 [AGENTS.md](../../AGENTS.md) 与 [stage2/README.md](stage2/README.md) 第 7 节。
- Rewind 同毫秒吞行（12-07）：若 T2-05 对账确实撞上旧版按时间区间误吞同毫秒正常行的 bug，**保留新版正确行为 + 登记为有意修复的新偏差**（不复刻旧 bug；出现时仍须给出具体复现行号与影响面，经核实后再写入对账白名单）；已同步更新 [stage2/T2-05.md](stage2/T2-05.md) 与 [stage2/README.md](stage2/README.md) 第 4.4 节。
  <!-- kani #qisw done
  > 刻，还是登记为有意修复的新偏差？出现时再请你定，不预先改。
  @ruru 2026-12-07 00:18: 解释一下 rewind 这条
  @antigravity: 已把正文改写得更直白了。通俗解释一下：
    - 什么是 Rewind：炉石里的“时间回溯”效果（比如半稳定传送门），触发时记牌器要把刚打出的那一步操作全部撤销、退回到打牌前。
    - 旧版为什么可能“吞行”：旧版 Swift 撤销的方法比较粗糙——记住“打牌时刻”到“回溯时刻”的时间段，再把日志重头读一遍，凡是落在这个时间段内的日志行全跳过。但炉石一毫秒内能写几十行日志，如果打牌前一句正常日志或回溯后一句正常日志刚好也在同一毫秒，旧版只看时间不看行号，就会顺手把正常日志也跳掉（吞行 bug）。
    - 新版怎么做：新版 Rust 在每次打牌前直接拍内存存档，触发回溯就精确读档回到打牌前那一行，不会误吞同毫秒的正常日志。
    - 为什么放这儿：用来对账的标准答案（Oracle）是旧版 Swift 导出来的。如果做 T2-05 对账时，那几局含回溯的语料真的撞上了这个差异（其实新版是对的、旧版吞行了），到时候就要请你二选一——是让新版迁就旧版也吞掉，还是保留新版正确逻辑、把这一处记进“有意修复”白名单。现在还没跑、也未必真撞上，所以不用现在定，真遇到了再拿具体日志给你拍板。
  -->

## 等你拍板的问题
- 暂无（阶段 2 开工前待拍板项已全部定论）。

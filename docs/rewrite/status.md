# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-18 ｜ 设计：[blueprint.md](blueprint.md) ｜ 约束：[constraints.md](constraints.md) ｜ 门禁：[../agent/README.md](../agent/README.md)

本页只记总进度、下一步和下一步的实现约束，以及等用户定、等用户过目的事。长期约束写 constraints.md，任务细节写任务书和 PR 描述。
12-18 以前的逐任务记录和旧「已拍板」全文：`git show ec4f6e67:docs/rewrite/status.md`。

## 总进度

- 阶段 0 ✅（12-05）：overlay 止血，Release 实机复测通过。
- 阶段 1 ✅（12-06）：离线 Golden Oracle，78 局基线落 GM7。
- 阶段 2 ✅（12-18）：Rust 核心与日志引擎 T2-01～T2-09，[退出标准](stage2/README.md) 8 条全过；`2-full` 78 局与盲测 40 局 0 Diff，`scripts/test.sh` 6 步全绿。
- 阶段 3（`hs-rules`）未开工：[任务书草案](stage3/README.md) 等你过目。
- 红龙支线不属于重写阶段，进度只记在 `red-dragon/stage-b` 分支的 `docs/red-dragon/status.md`（本机 worktree `.claude/worktrees/red-dragon`）。

## 下一步

1. 你过目阶段 3 草案第 5 节的 5 个点，点头后从 T3-01 开工。
2. T3-01～T3-09 按 Oracle 字段切：每个任务摘掉投影排除清单里的一项（`secrets` / `counters` / `active_effects` / `highlights` / `related_cards`，见 [stage2/README.md](stage2/README.md) §4.2）。

## 下一步的实现约束

- 每个 T3 PR：`2-full` 78 局 0 Diff、身份 78 / 78 不退；摘掉一项投影后，该字段也要 0 Diff 或登记「待批」偏差。
- `related_cards` 横跨 3 个任务，T3-02 / T3-05 要给对账器加按卡过滤的临时口径，T3-06 做完删掉（草案第 5 节第 2 点）。
- 余量很紧：快档 2.75–2.78 s（≤ 3 s）、`bench lex-power` 18.2–19.8 ms（≤ 20 ms）、纯轮询最坏 260 ms（≤ 300 ms）。
  撞线时先查机器负载；真超了带分项耗时停下汇报，不自行挪档或放宽预算。草案建议 T3-01 先把 16 份 fixture 的 `2-full` 对账挪进全量档、快档只留 4 份，等你点头。
- 阶段 4 再做、别提前塞进 `core/`：`.hsrec` 按局切文件和局末 / panic 落盘、`GameState → SnapshotPanels` 胶水都放 `hs-app`。
- 没实测：文件监听、会话切换、`.hsrec` 录制都没对着运行中的炉石跑过；T2-06 / T2-07 的「未经实战验证」卡牌特例清单在 `git show ec4f6e67:docs/rewrite/status.md` 里。

## 等你定

- 新品牌名、bundle id、数据目录名（阶段 3 结束前）。
- 停点规则要不要改成「`unsafe` 禁止放开，其余原本要停下问的先做后报、汇报里不许隐瞒」：这句是 12-17 经另一个会话转述来的，
  AGENTS.md「重写的放权」还是原规则（`unsafe`、新依赖、联网先问）。你直接说一句，再由你或门禁分支改 AGENTS.md。
- 第三方依赖内部的 `unsafe`（`notify` → `kqueue` / `mio` / `libc` 的系统调用封装）算不算在「unsafe 禁止」里。算的话 `hs-io` 退回纯 250 ms 轮询（删 `watcher.rs` 的 kqueue 部分和 `notify` 依赖）。

## 待你过目

（重写线按 AGENTS.md 自定的设计取舍，一行一项；理由和改回方法在对应任务书、PR 描述或上面的旧版本页。看过就删，要改回就写进下一步。）

- T2-08：`OpponentHandCard` 下沉 `hs-model`、新增 `SessionView`；有数据源的 4 个面板照搬阶段 2 视图，`syncAlerts` 5 种告警，其余面板先放空结构体；`InputEvent` 7 个变体；`Proto.swift` 只用标准库（要求 macOS 15）。
- T2-09：读取、发现、监听和 `SessionFeeder` 放 `hs-io`，连续重放放 `hs-oracle`（新增 `hs-oracle → hs-io`）；排队状态口径（`INVALID` 回 `Idle`、局中忽略、卡组取晚于上局 `COMPLETE` 的 Finding）；`create_game_count` 在上局结束后从 1 重计；log.config 只查 3 节、不写文件；`.hsrec` 多存 `day`、只记通过过滤的行、会话开始时刻用本地钟面秒数；4 个 `LoadingScreen.log` 为 0 字节的早期会话不做连续对账。
- 合并门的 Xcode `test` 口径：只许 `OfficialBuildTests` 一项失败（已写进 constraints.md 和门禁）。

## 待批偏差

（按 AGENTS.md 先登记、照常推进的新增 Oracle 偏差；task 收尾时一次性批。）

- 暂无。

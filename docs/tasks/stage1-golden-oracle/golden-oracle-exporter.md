# 阶段 1 任务书：Golden Oracle 基线导出器

> 对应 `docs/rewrite/status.md` 阶段 1 退出标准与 `docs/rewrite/blueprint.md` §5.4、§8。
> 遵循 `AGENTS.md`（受限 `xcodebuild` 环境、不改 `HSTracker/Resources/`、Conventional Commits、不带 `Co-Authored-By:`、禁会话链接）；本任务书**显式授权**按 `AGENTS.md` 规则在 `HSTracker.xcodeproj/project.pbxproj` 手工登记下文列出的新增 `.swift` 文件（每个文件 4 处：`PBXBuildFile`、`PBXFileReference`、`PBXGroup`、`PBXSourcesBuildPhase`）。完成后更新 `docs/rewrite/status.md`（同时将「16 局」更正为「15 局」）与 `docs/PLAN.md`。

---

## 0. 背景与核心设计决策（双 Agent 交叉审定）

阶段 2–3 重写 Rust 后端（`hs-log` / `hs-engine` / `hs-rules`）时，需要一份由现行 `dev0923` 引擎离线回放产出的 **Golden Oracle 标准快照语料包**（落盘 `/Volumes/GM7/hstracker-corpus/oracle/`），作为 `cargo test` 逐快照 0 Diff 对账基线。

### 必须绕开的代码现状陷阱（源码核实）

1. **全局单例强耦合（212 处直连 `coreManager.game`）**：`CoreManager.game` 是 `let`（`CoreManager.swift:58`），不可替换。`PowerGameStateParser`、`TagChangeActions` 及 30+ 个 `RelatedCardsSystem` 文件直接读取 `AppDelegate.instance().coreManager.game` 与 `coreManager.logReaderManager.powerGameStateParser.currentBlock`。现有 `LogFallbackTests` / `ZoneGroupsReplayTests` 各自 `new Game()`，导致全局路径在测试里并未命中当前回放对象。
   - **定论**：导出器直接驱动测试宿主的 `coreManager.game`，自建一个**不启动（不调 `.start()`）**的 `LogReaderManager(logPath: <空临时目录>, coreManager:)` 赋给 `coreManager.logReaderManager`，逐行调用其 `processLine(line:)`（改为 `internal`），使离线导出与实机共用同一条解析与分发管线。
2. **宿主 App 共享用户真实数据（P0 数据安全）**：Debug 与 Release 共用 bundle id `net.hearthsim.hstracker`（`project.pbxproj:9848/9910`），测试宿主默认读写用户真实 `UserDefaults` 与 `hstracker.realm`。若直接回放至局末，可能写战绩、覆盖 `Settings.activeDeck`，甚至触发 `syncStats → LogUploader.upload` 向 HSReplay 上传假对局。
   - **定论**：实施**三层防护**（进程层 `isRunningTests` + `#if DEBUG` 开关层 `OfflineReplay.isActive` + 环境层每局前检查炉石未运行 & 合并写入 volatile `UserDefaults.argumentDomain`），即使进程崩溃也零落盘污染。
3. **墙钟、时区与防抖泄漏**：
   - `LogLine(namespace:line:)` 默认以运行当日 `Date()` 与 `TimeZone.current` 构造时间，跨午夜会话（如 `12_03_23_55_37`、`12_01_23_52_12`）与跨日/跨时区运行会改变日期及 `ignoredTimeRanges` 判定；
   - `Game.gameStart`（`Game.swift:2120`）与 `Game.handleGameReconnect`（`Game.swift:2253–2296`）均含 5 秒墙钟防抖（`handleGameReconnect` 另含 `global().async`、`Thread.sleep(0.5)` 轮询与两路网络加载）。离线一秒跑多局时从第 2 局起 `gameStart` 被跳过，导致 `counterManager.reset()` 等清理漏执行。
   - **定论**：新增无墙钟、UTC 整数算术解析的 `LogLine(namespace:line:baseDateUTC:)`；`OfflineReplay.isActive` 下绕过 `gameStart` / `handleGameReconnect` 防抖（且 `handleGameReconnect` 改为同步执行、跳过轮询与网络）；快照严禁写入任何时间戳或随机 `gameId`（`UUID`）。
4. **联网与多线程非确定性**：
   - `CardLegalityChecker.loadCardsByFormat` 与 `RelatedCardsManager.loadRelatedCardsSummaryKeywords` 在开局/重连时发起异步 HTTP 请求，会导致关联卡合法池与 Outfinder 关键词随网络漂移；
   - `SecretsManager` 中 `handleCardPlayed` 有两处同步阻塞 sleep（`usleep(750ms)`、`Thread.sleep(0.2)`），`handleAvengeAsync` 与 `entityDamage` 有两处 `DispatchQueue.global().async` + `Thread.sleep` 真竞态；
   - Swift `Dictionary` 进程级随机 hash seed 影响 `PlayerCardZones` / `Player`（`.group`）、`SecretsManager`（4 处 `.group`：`:211/307/321/437`）、`RelatedCardsManager.getCardsOpponentMayHave`（`representatives.values`）、`sideboards` 字典、`CREATED_BY_` base64 JSON 键序，以及 `ReflectionHelper` 计数器类 Mach-O 段顺序。
   - **定论**：
     - **零网络输入**（`network_inputs: "none"`）：不发 `CardLegalityChecker` 请求（走确定性本地 `isCardFromFormatFallback`），`relatedCardsSummaryKeywords` 恒为 `nil`，契合蓝图「仅 `sync-cards` 连 github.com」原则与 Rust 后端离线语义；
     - **`SecretsManager` 离线语义**：`handleCardPlayed` 直接跳过 sleep；`handleAvengeAsync` 与 `entityDamage` 的计数/伤害累加照旧同步执行，将最终排除检查注册到 `OfflineReplay.deferredChecks`，在所在顶层块结束且采样之前同步排空（**在 schema 与阶段 2–3 白名单中登记为与实机墙钟 sleep 的有意偏离**）；
     - **序列化层规范排序**：绝不使用 `SWIFT_DETERMINISTIC_HASHING=1` 掩盖问题；平局与无序集合按显式规范次级键排序，所有浮点输出为整数基点或 `num/den`。
5. **局末清空路径与 `T4a/T4b` 拆分**：处理 `TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE` 时，链路 `TagChangeActions → eventHandler.gameEnd() → handleEndGame()` 会同步执行 `activeEffects.reset()`、`counterManager.reset()`（`Game.swift:2644–2645`）、`secretsManager?.reset()`（`Game.swift:2318`）以及传统模式下的 `Player.knownOpponentDeck = nil`（`Game.swift:2607`）。
   - **定论**：局末采样分两步——在喂入 `STATE=COMPLETE` 行**之前**采最后一份完整对局快照（`kind: "game_end_state"`，保住最终计数器、奥秘与全局效果），在 `gameEnd()` 执行**之后**追加轻量结局汇总记录（`kind: "game_end_summary"`，记胜负、投降、回合数）。

---

## 1. 改动范围与文件清单

### 1.1 生产代码改动（1 个 `#if DEBUG` 开关文件 + 5 处零行为变化纯重构）

> **红线**：所有 `OfflineReplay` 引用与分支均由 `#if DEBUG ... #endif` 严格包裹，Release 构建编译不进任何 `OfflineReplay` 符号或行为，实机逻辑与性能零回归。

1. **新增 `HSTracker/Fork/OfflineReplay.swift`**（在 `project.pbxproj` 登记 4 处，仅归 `HSTracker` target）：
   ```swift
   #if DEBUG
   enum OfflineReplay {
       static var isActive = false
       /// 离线 Rewind 同步回调：接收 (playTime, rewindTime)，由导出器同步重放
       static var onRewind: ((LogDate, LogDate) -> Void)?
       /// SecretsManager 延迟检查队列（handleAvengeAsync / entityDamage）
       private static var deferredChecks: [() -> Void] = []
       /// 诊断计数：验证 syncStats / Realm 持久化在离线模式下从未触发
       static var blockedSyncStatsCount = 0
       static var blockedRealmWriteCount = 0

       static func enqueueDeferredCheck(_ check: @escaping () -> Void) {
           deferredChecks.append(check)
       }

       static func drainDeferredChecks() {
           while !deferredChecks.isEmpty {
               let batch = deferredChecks
               deferredChecks.removeAll(keepingCapacity: true)
               for check in batch { check() }
           }
       }

       static func resetRuntime() {
           deferredChecks.removeAll()
           blockedSyncStatsCount = 0
           blockedRealmWriteCount = 0
       }
   }
   #endif
   ```
2. **`#if DEBUG` 闸门接入点（精确清单）**：
   - `HSTracker/HearthMirror/MirrorHelper.swift:51–60`：在 `private static var mirror` 中将 `if simulateFailure` 改为 `if simulateFailure || OfflineReplay.isActive { return nil }`（彻底杜绝 `simulateFailure` 因宿主提前初始化而失效的风险；同时与「每局前校验炉石未运行」构成双保险）。
   - `HSTracker/Logging/Game.swift`：
     - `gameStart(...)`：绕过 `lastGameStart` 5 秒防抖；跳过 `CardLegalityChecker.loadCardsByFormat` 与 `RelatedCardsManager.loadRelatedCardsSummaryKeywords`（并清 `relatedCardsSummaryKeywords = nil`）；
     - `handleGameReconnect(...)`（`:2253–2296`）：同步执行，跳过 5 秒防抖、`global().async`、`Thread.sleep(0.5)` 轮询以及上述两路网络加载器；
     - `handleEndGame()`：跳过 `RealmHelper.addStatistics` / `RealmHelper.set(deck:active:)` / `DeckRecordLabelCache` 刷新（`blockedRealmWriteCount += 1`）以及 `syncStats`；
     - `syncStats(...)`：首行守卫（若被误调则 `blockedSyncStatsCount += 1` 并立即 `return`）；
     - `set(activeDeck:autoDetected:)`：跳过首行写 `Settings.activeDeck`；
     - 换牌指引拉数据入口（`:4946` 附近 `getMulliganGuideData()` / `getConstructedMulliganV2`）：`OfflineReplay.isActive` 时直接 `return`（与 profile 的 `Settings.enable_mulligan_guide = false` 构成双保险）。
   - `HSTracker/Logging/CoreManager.swift`：
     - `handleRewind(playTime:rewindTime:)`：`OfflineReplay.isActive` 时，只做 `guard rewindTime >= playTime`，调用 `OfflineReplay.onRewind?(playTime, rewindTime)` 后直接 `return`（不 `requestStop()`、不 `queue.async`、不 `asyncAfter(1s)` 重建 reader）。
   - `HSTracker/Hearthstone/Secrets/SecretsManager.swift`：
     - `handleCardPlayed(...)`：`OfflineReplay.isActive` 时跳过 `usleep(...)` 与 `Thread.sleep(forTimeInterval: 0.2)`；
     - `handleAvengeAsync(deathRattleCount:)`：`OfflineReplay.isActive` 时同步累加 `_avengeDeathRattleCount`，若尚未登记则在 `OfflineReplay.enqueueDeferredCheck` 登记同逻辑判定与清零（不派发 `DispatchQueue.global().async`、不 sleep）；
     - `entityDamage(dealer:target:damage:)`：`OfflineReplay.isActive` 时同步执行英雄受伤判定与 `entityDamageDealtHistory` 累加，将 `Reckoning` 的存活/区域检查登记到 `OfflineReplay.enqueueDeferredCheck`（不派发 `global().async`、不 sleep）。
3. **5 处零行为变化纯重构（实机行为零变化，各配单测）**：
   - **重构 1 — 抽离 Tracker 行模型纯函数**（`HSTracker/Logging/Game.swift`）：
     - 新增 `struct PlayerTrackerModel` 与 `struct OpponentTrackerModel`（含 `cards`、`top`、`bottom`、`sideboards`、`relatedCards`、`packageCards`、`packageLabel`、`godfreyCards`、`groups`、`deckCount`、`handCount`、`hasCoin`、`gameStarted`）。
     - 将 `Game.updatePlayerTracker`（`:472–500`）与 `Game.updateOpponentTracker`（`:377–428`）闭包内的纯数据计算逻辑抽成 `func computePlayerTrackerModel() -> PlayerTrackerModel` 与 `func computeOpponentTrackerModel() -> OpponentTrackerModel`。
     - 原闭包改为调用上述函数再驱动 `tracker.update(...)` / `tracker.updateCardCounter(...)`；Oracle 在采样点同步调用同一组函数，与生产 100% 同源，不读 UI view model。
   - **重构 2 — `LogLine` 显式日期构造器**（`HSTracker/Logging/LogLine.swift`）：
     - 新增 `init(namespace: LogLineNamespace, line: String, baseDateUTC: Date)`：短行处理（`line.count <= 20` / `linecomponents.count < 3`）沿用既有逻辑（短行时间使用 `LogDate(date: baseDateUTC)` 而非 `Date()`）；正常行从 `HH:mm:ss.fffffff` 直接用整数算术计算偏移加到 `baseDateUTC`（UTC 零点）并解析 `subseconds`，**完全不调用 `Date()`、`DateFormatter`、`TimeZone.current` 或 `LogReaderManager.calendar`**。原 `init(namespace:line:)` 保持不变。
   - **重构 3 — `LogReaderManager.processLine` 访问级别**（`HSTracker/Logging/LogReaderManager.swift`）：
     - `private func processLine(line: LogLine)` 改为 `internal func processLine(line: LogLine)`。
   - **重构 4 — 暴露待定创建标签队列长度**（`TagChangeHandler.swift` → `PowerGameStateParser.swift` → `LogReaderManager.swift`）：
     - 三层只读转发属性：`TagChangeHandler.queuedActionCount`（`creationTagActionQueue.count`）→ `PowerGameStateParser.queuedActionCount` → `LogReaderManager.powerParserQueuedActionCount`，供导出器在每个采样点审计。
   - **重构 5 — 抽离 `LogReaderInfo.matches(content:)`**（`LogReaderInfo.swift` + `LogReader.swift:159`）：
     - 将 `LogReader.swift:159` 的**行内容过滤条件**抽成 `LogReaderInfo.matches(content: String) -> Bool`（`!hasFilters || startsWithFiltersGroup.any({ content.hasPrefix($0) }) || containsFiltersGroup.any({ content.contains($0) })`），**不包含**同行的 `&& logLine.time >= startingPoint` 时间入口过滤（离线导出从文件头全量读入，无需时间入口过滤），实机 `LogReader` 与离线导出器共用同一内容过滤实现。

### 1.2 测试侧新增文件（显式授权登记 `project.pbxproj` 4 处，仅归 `HSTrackerTests` target）

1. `HSTrackerTests/GoldenOracleSerializer.swift`：规范化工具（`CREATED_BY_` base64 JSON 递归键序规范化、平局次级排序键、浮点整数化）+ `Codable` 快照结构体 + `JSONEncoder`（`[.sortedKeys, .withoutEscapingSlashes]`）。
2. `HSTrackerTests/GoldenOracleExportTests.swift`：离线回放驱动（环境前置检查、输入清单读取、volatile `UserDefaults.argumentDomain` 合并注入、跨日单调时间轴、过滤与多文件归并、`Decks.log` 卡组匹配与自动校验、Rewind 同步重放与自检、采样状态机、原子写盘与 manifest 生成）；门控入口 `testExportGoldenOracle()` 未设 `HSTRACKER_ORACLE_EXPORT=1` 时立即 `throw XCTSkip(...)`。
3. `HSTrackerTests/GoldenOracleDriverTests.swift`：日常常驻轻量单元测试（**零 GM7 磁盘依赖**，详见 §5 与 §6）。
4. **测试资源文件**：
   - 从 `RedDragonLiveReplayTests.swift:16–75`（含 E.T.C. 乐队 `band = ["ETC_079", "SCH_352", "LEG_CS3_031"]`）与 `ZoneGroupsReplayTests.swift` 抽离卡组为 `.deck.json` 放于 `HSTrackerTests/Fixtures/`；
   - 从 GM7 截取 1 局极小、经 `LogReaderInfo.matches` 过滤的 `Power + LoadingScreen` 样本放于 `HSTrackerTests/Fixtures/LoadingScreenEquivalence/`，供 `GoldenOracleDriverTests` 离线跑「真实 LoadingScreen vs 合成 `gameStart` 等价校验」（确保日常测试不依赖 GM7 挂载）；
   - 冻结输入清单 `HSTrackerTests/Fixtures/oracle-inputs.json`（显式列出 15 份 fixture 与 9 个 GM7 会话路径及输入文件预期角色；运行导出时记录每个源文件的实测 SHA-256 写入 `manifest.json`，严禁靠遍历 `raw/` 目录自动吸纳未知新会话）。

### 1.3 运行前必做的异步调用点审计清单

编码前执行下述 grep 并逐条归类（仅写 UI vs 写模型），记录在提交说明中确认无遗漏：
```sh
grep -rn "DispatchQueue\.\(main\|global\)\|asyncAfter\|Task\s*{" \
  HSTracker/Logging/ HSTracker/Hearthstone/Secrets/ \
  HSTracker/Hearthstone/CounterSystem/ HSTracker/Hearthstone/EffectSystem/ \
  HSTracker/Hearthstone/RelatedCardsSystem/
```
> 注意：测试宿主内存在真实的 `rootOverlay`，主队列哨兵排空时 `updatePlayerTracker` 等 UI 闭包会照常运行（保持生产零行为变化），可能触发 `TrackerPanelViewModel.migratePlacementIfNeeded()` 等写持久设置的路径；该风险由 §6-2「跑完前后持久化 `UserDefaults` 逐键完全一致」断言兜底（若报错须输出被改动的具体键名并定位处理）。

---

## 2. 语料覆盖、分局、卡组绑定与环境配置

### 2.1 冻结语料范围（76 局基础集 + 2 局无卡组变体 = 78 份 `.jsonl`）

| 来源 | 路径 | 规模 | 特点 |
|---|---|---|---|
| 仓库 RedDragon fixture | `HSTrackerTests/Fixtures/RedDragon/*.log`（12 份） | 12 局 | 含 `2026-10-05-g7-rewind.log`（**2 次** Rewind） |
| 仓库 ZoneReplay fixture | `HSTrackerTests/Fixtures/ZoneReplay/*.log`（3 份） | 3 局 | `2026-09-14-standard` / `bug-t10` 为半局无 `COMPLETE`；`bug-t11` 为 **1 局含 1 次断线重连**（2 次 `CREATE_GAME` + 1 次 `COMPLETE`） |
| GM7 原始语料（9 个冻结会话） | `/Volumes/GM7/hstracker-corpus/raw/Hearthstone_*`（`oracle-inputs.json` 显式列出） | **61 局 + 1 次重连**（按 `DebugPrintGame` 62 次开局：天梯 57 局 / 休闲 2 局 / 练习 `GT_VS_AI` 3 局，其中 `12_05_14_38_36` 15:42:44 为 15:30:45 局 `TURN=24` 断线重连段） | Build `255790` & `258741`；全配 `Decks.log` + `GameNetLogger.log`；含 2 个跨午夜会话、2 局含 Rewind（`TIME_000tb`）、**5 份非空 `LoadingScreen.log`**（`12_03_00_29`、`12_05_14_38`、`12_05_19_45`、`12_05_20_41`、`12_06_01_35`）与 4 份空文件（走合成路径） |
| 无卡组变体（额外 2 份） | `2026-10-05-g7-rewind` + 1 局 GM7 天梯局 | 2 份（后缀 `__nodeck`，`variant: "nodeck"`） | 显式不绑卡组，锁定无卡组回退行模型（加上练习局与自动校验未通过局） |

- 不在导出阶段拆 fast/full 集；在 `manifest.json` 为条目打 `tags`（`core` / `rewind` / `reconnect` / `practice` / `nodeck` / `truncated`），由阶段 2–3 的 Rust `cargo test` 按标签筛选。

### 2.2 行过滤、单调时间轴、多日志归并与开局/重连合成

1. **原始行过滤（GM7 必做）**：
   - 在构建时间轴与归并之前，GM7 的 `Power.log` 与 `LoadingScreen.log` 必须先通过 `LogReaderManager.init` 同款 `LogReaderInfo.matches(content:)` 过滤（Power：`PowerTaskList.DebugPrintPower` / `GameState.` / `PowerProcessor.EndCurrentTaskList` / 观战关键词；LoadingScreen：`LoadingScreen.OnSceneLoaded` / `Gameplay` / `LoadingScreen.OnScenePreUnload` / `MulliganManager.HandleGameStart`）。
   - **行号口径**：每条记录携带过滤前的**原文件 1-based 行号** `line_no`（跨文件归并同时记 `source_file`），确保 Rust 侧直接读原始文件也能逐行对齐。
2. **单调跨日时间轴（按单文件独立推进）**：
   - GM7 会话基准日取目录名中的日期与启动时分秒（`Hearthstone_YYYY_MM_DD_HH_MM_SS`）；若文件首行时间早于目录名启动时间（如 `12_01_23_52_12` 首行 `00:32`），首行基准日即 `+1 day`。fixture 取文件名日期 `YYYY-MM-DD`。
   - `Power.log`、`LoadingScreen.log`、`Decks.log` **各自独立**按行推进基准日（当前行时间较同文件上一行倒退超过 12 小时则 `+1 day`），用 `LogLine(namespace:line:baseDateUTC:)` 构造；全部解析完成后再按 `LogDate` 归并（时间戳相同时 `Power.log` 排在 `LoadingScreen.log` 前，复刻 `LogReaderManager.readers` 顺序）。
3. **实机顺序对齐的合成 `gameStart` / `handleGameReconnect`（无非空 `LoadingScreen.log` 时）**：
   - 核实 GM7 真实序列为：`Gameplay.Start() [→ reset]` → `Power CREATE_GAME + setup 全部 FULL_ENTITY` → `MulliganManager.HandleGameStart()` → `OnSceneLoaded currMode=GAMEPLAY [→ gameStart(at:)]` → `第一条 PowerTaskList BLOCK_START`。
   - 因此合成路径必须严格对齐该顺序：
     1. 在每局首个 `GameState CREATE_GAME` **之前**：合成 `game.reset()`（默认 `updateUI: true`，严格对齐实机 `LoadingScreenHandler` 处理 `Gameplay.Start` 时的调用），并在此处注入卡组（见 §2.3）；
     2. 在首条 `PowerTaskList BLOCK_START` **之前**（`setup` 实体建完后、采 T3 `setup` 之前）：
        - 新局（`segment == 0`）：合成 `game.gameStart(at:)`（从而正确执行 `counterManager.reset()` 等开局初始化）；
        - 重连段（`segment > 0`，对应 `IsPastBeginPhase()=True`）：合成 `game.handleGameReconnect()`（在 `OfflineReplay` 下同步执行）。
   - manifest 记录 `game_start_source: "loading_screen" | "synthetic"`。
4. **分局与重连反证断言**：
   - 遇到 `STATE=COMPLETE` 并在 T4b 落盘 `game_end_summary` 后切分文件（下一局写新 `.jsonl`）；
   - 未遇到 `COMPLETE` 就出现下一个 `GameState CREATE_GAME` 时，检查新 `CREATE_GAME` 紧随的 `GameEntity` 标签：
     - 若 `TURN > 0` 或 `STEP` 已过 `BEGIN_MULLIGAN`：确认为同一局断线重连，不切文件，在同一 `.jsonl` 内递增 `segment`（如 `bug-t11`、`12_05_14_38_36` 15:42:44）；
     - 否则：判定为「上一局日志截断 + 新开一局」，先落盘上一局的 T5 `eof` 并记 `truncated: true`，再切新文件开新局。

### 2.3 卡组（Deck）绑定时机与自动校验

- **注入时机**：在每局首个 `GameState CREATE_GAME` **之前**（合成 `reset()` 或 `Gameplay.Start` 的 `reset()` 之后）调 `game.set(activeDeck: deck, autoDetected: false)` 并用主队列哨兵排空 `currentDeck` 发布，确保第一条 `PowerTaskList` 进入时 `currentDeck` 已就位；**重连段不重新绑定**（保持与实机一致）。
- **GM7 匹配规则（带下界防串局）**：在 `Decks.log` 的跨日时间轴上，查找满足 **`prevGameCompleteTime < deckTime <= currentGameCreateTime`** 条件的**最后一条** `Finding Game With Deck:` 块，以 `DeckSerializer.deserializeDeckString(deckString:)` 构造**纯内存 `Deck`**（含 sideboards，绝不写入 Realm）。无匹配（如部分练习局）则自然走无卡组路径（`deck_bound: false`）。
- **15 份 fixture**：读取配套 `.deck.json` 构造纯内存 `Deck`。
- **自动防错校验**：每局结束后核对本局我方「`originalZone == .deck` 且 `originalController == player.id` 且 `!wasShuffledIntoDeck` 且 `!wasSetAsideAtSetup`」的实体亮出 `cardId` 是否全被绑定 `decklist` 覆盖（`wasSetAsideAtSetup` 备牌实体另与 `sideboards` 核对）。若某局校验失败，记录告警并改以 `deck_bound: false` 重跑该局、在 manifest 写入 `deck_mismatch_reason`，严禁硬绑错卡组。

### 2.4 环境前置检查与确定性 Settings Profile

- **每局开始前硬检查**：导出测试 `setUp` 设 `continueAfterFailure = false`，并在每局开始前以 `guard !CoreManager.isHearthstoneRunning() else { XCTFail("检测到炉石运行，中止导出"); throw ... }` 强制中止并丢弃 `.tmp` 临时目录。
- **跨时区透传校验**：若环境变量指定了 `HSTRACKER_ORACLE_EXPECT_TZ`（如第二轮设 `TEST_RUNNER_HSTRACKER_ORACLE_EXPECT_TZ=UTC`），导出开头硬断言 `TimeZone.current.identifier == expectedTZ`（否则 `XCTFail` 中止，防止 `TEST_RUNNER_TZ` 未透传导致跨时区验证落空）；当前时区只打印到测试日志，**绝不写入 `manifest.json`**。
- **卡库硬断言**：断言宿主已加载卡库语言为 `.zhCN`（中途改 `Settings.hearthstone_language` 无法重载卡库，故 **不把语言键写入 volatile profile**，而是直接断言失败）且卡库 build 与 `cards-version.txt` 一致。
- **持久化基线快照**：`setUp` 记录 `UserDefaults.standard.persistentDomain(forName: "net.hearthsim.hstracker")` 全量字典，以及 `hstracker.realm` 主文件字节数与 SHA-256（**不打开 Realm 数据库**），供 `tearDown` 逐项核对零修改。
- **合并写入 volatile `UserDefaults.argumentDomain`**（先读取现有 `volatileDomain(forName: UserDefaults.argumentDomain)` 合并，不覆盖 XCTest 启动参数），**严格使用 `Settings.*` 真实键常量**：
  - `Settings.hsreplay_auto_synchronize_matches`: `false`
  - `Settings.notify_game_start`: `false`
  - `Settings.show_timer`: `false`
  - `Settings.enable_mulligan_guide`: `false`
  - `Settings.hide_all_trackers_when_not_in_game`: `false`
  - `Settings.hide_all_trackers_when_game_in_background`: `false`
  - `Settings.group_cards_by_zone`: `true`
  - `Settings.show_player_tracker`: `true`
  - `Settings.show_opponent_tracker`: `true`
  - `Settings.show_player_get`: `false`
  - `Settings.show_opponent_created`: `true`
  - `Settings.highlight_discarded`: `true`
  - `Settings.remove_cards_from_deck`: `true`
  - `Settings.highlight_cards_in_hand`: `true`
  - `Settings.outfinder_enabled`: `true`
  - `Settings.outfinder_in_deck`: `true`
  - `Settings.outfinder_in_hand`: `true`
  - `Settings.outfinder_use_percentages`: `true`
  - `Settings.clear_trackers_end`: `false`
  - `Settings.counter_visibility_overrides`: `[:]`
  - `Settings.related_card_visibility_overrides`: `[:]`
  - 注入完成后**立即调用** `CounterVisibilitySettings.instance.invalidate()` 与 `RelatedCardVisibilitySettings.instance.invalidate()` 清除宿主启动期可能残留的内存 `_lookup` 缓存。
  - `manifest.json` 的 `settings_profile` 原样记录上述**真实键名与值**。

---

## 3. 采样触发点、排空顺序与 Rewind 处理

### 3.1 五类采样触发点（顶层块状态每次翻转）

仅对 `PowerTaskList.DebugPrintPower` 行跟踪 `powerGameStateParser.currentBlock` 在行前与行后是否为 `nil`（`GameState.` 与 `LoadingScreen.` 行不触发采样）：

| 编号 | `kind` | 精确触发条件 | 采样时机 |
|---|---|---|---|
| **T1** | `block_end` | 行前 `currentBlock != nil`，行后 `currentBlock == nil`（顶层块关闭） | 该行经 `processLine` 处理完后 |
| **T2** | `out_of_block` | 当前行是 `BLOCK_START`，行前 `currentBlock == nil`，且自上一个采样点以来已处理 ≥ 1 条块外 `PowerTaskList` 行 | 喂入该 `BLOCK_START` 行**之前** |
| **T3** | `setup` | 本局（或重连段）`CREATE_GAME` 之后遇到的第一条 `BLOCK_START`（且已完成 §2.2 的开局/重连事件） | 喂入该 `BLOCK_START` 行**之前** |
| **T4a** | `game_end_state` | 当前行是 `TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE`（前置断言 `currentBlock == nil`） | 喂入该行**之前**（保留最终计数器/奥秘/全局效果） |
| **T4b** | `game_end_summary` | 同上行处理完且 `gameEnd()` 执行完后 | 喂入该行**之后**（仅写轻量结局记录：`result`、`was_conceded`、`turns`） |
| **T5** | `eof` / `segment_end` | 文件结束，或尚未 `COMPLETE` 就遇到下一条 `GameState CREATE_GAME` | 结束前 / 喂下一段 `CREATE_GAME` **之前** |

### 3.2 单次采样固定排空与去重顺序

1. `OfflineReplay.drainDeferredChecks()`（先执行本块内延迟的 `SecretsManager` Avenge / Reckoning 判定，因其触发的 `onChanged` 可能再入队 `main.async`）；
2. **主队列哨兵排空**：在主线程投递 `DispatchQueue.main.async { done = true }`，循环 `RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.001))` 直到 `done == true`，再补一轮哨兵以排空嵌套入队的 `main.async`；
3. 读取 `queued_action_count = logReaderManager.powerParserQueuedActionCount`（`> 0` 时写入快照并输出警告日志）；
4. 同步调用 `game.computePlayerTrackerModel()`、`game.computeOpponentTrackerModel()` 与各规则子系统读取器；
5. **去重规则**：提取去掉 `line_no`、`kind`、`source_file` 后的规范化状态 payload 字节；若与上一条已写入快照的规范化状态 payload 完全一致（`setup` / `game_end_state` / `eof` / `segment_end` 强制保留不跳过），则跳过落盘并递增 `deduped_snapshots` 计数。

### 3.3 离线 Rewind 同步重放与一致性自检（严格对齐实机）

- 命中 `SemiStablePortal_RewindTimelineToken`（`TIME_000tb`）触发 `CoreManager.handleRewind(playTime:rewindTime:)` 时，`OfflineReplay.onRewind` 同步记录 `(playTime, rewindTime)` 并中止本轮读取；支持一局内多次 Rewind（如 `g7-rewind` 有 2 次），`ignoredTimeRanges` 持续累加，每次均独立重放与自检。
- **严格对齐实机 `resetAndReprocess`（绝不做实机没做的额外清理）**：
  - 仅执行：`game.reset(updateUI: false)` → `game.clearPowerLog()` → 重建未启动的 `LogReaderManager` 并传入累加后的 `ignoredTimeRanges`（**不**手动额外清 `counterManager`、**不**重绑 `currentDeck`，计数器清零由重放入口点后的 `gameStart` 自然完成，`reset()` 本身会保留 `currentDeck`）；
  - **重放入口点**对齐实机 `entryPoint()`：取 `max(上一局 COMPLETE 之后, 本局最后一个 Gameplay.Start)`（无 `LoadingScreen.log` 的 fixture 从本局首个 `GameState CREATE_GAME` 前的合成 `reset()` 起重放）。
- **未去重前段一致性自检**：
  - 对所有早于 `playTime` 的采样点，以**未去重**的规范化快照序列逐条比对重放轮与首轮结果：若逐字节不一致（暴露实机 Rewind 残留状态 bug），不靠额外清理掩盖，而是断言记录具体差异并报告（登记为已知偏离供评估）。
- **最终输出语义（已拍板）**：
  - 最终 `.jsonl` 只保留最后一次 Rewind 重放后的最终时间线，并在每个 `playTime` 对应的行号位置插入一条结构化标记：
    `{"kind":"rewind","segment":Int,"play_line_no":Int,"rewind_line_no":Int}`（多次 Rewind 写多条）。

---

## 4. Golden Oracle 落盘目录与 JSON Schema 规范

### 4.1 原子落盘与目录布局（`/Volumes/GM7/hstracker-corpus/oracle/`）

- 导出器先写入 `<out>.tmp/`，若目标目录 `<out>` 或 `<out>.tmp` 已存在则**拒绝运行**；所有对局成功落盘后**最后写入 `manifest.json`**，全部通过后再原子 `rename` 到 `<out>`（防止测试宿主偶发崩溃重启留下半截产物）。

```text
/Volumes/GM7/hstracker-corpus/oracle/
├── manifest.json                         # 最后写入；含输入集 SHA-256、profile、游戏索引与输出 SHA-256
└── games/
    ├── fixture__2026-09-14-standard.jsonl
    ├── fixture__2026-10-05-g7-rewind.jsonl
    ├── fixture__2026-10-05-g7-rewind__nodeck.jsonl
    ├── Hearthstone_2026_12_05_19_45_39__g01.jsonl
    └── ...
```

### 4.2 序列化编码规范（跨语言对齐基准）

- 统一使用 `Codable` + `JSONEncoder`（`outputFormatting = [.sortedKeys, .withoutEscapingSlashes]`），**禁止使用 `JSONSerialization`**（避免 `NSNumber` 的 `Bool`/`Int` 歧义）。
- 编码格式：UTF-8、非 ASCII 中文不转义、每条 JSONL 记录单行紧凑输出以 `\n` 结尾、`manifest.json` 末尾带单个 `\n`。
- 禁止输出任何墙钟时间戳、绝对用户主目录路径、内存地址或 `UUID`。

### 4.3 `manifest.json` 字段

- `schema_version`: `"1.0"`
- `carddb_build`: 实际读取的卡库 build（如 `258741`）
- `hearthstone_language`: `"zhCN"`
- `constructed_counter_count`: 实际导出的 `!isBattlegroundsCounter` 计数器总数（不写死数字）
- `network_inputs`: `"none"`
- `known_deviations`: `["secrets_avenge_deferred_to_top_block_end", "secrets_reckoning_deferred_to_top_block_end"]`
- `settings_profile`: 完整 volatile 键名（真实 `Settings.*` 常量字符串）与值
- `sort_notes`: 注明 `sortCardList` 按 `zhCN` 本地化卡名用 Swift `String <`（Unicode 规范等价）排序，平局由序列化层规范次级键打破
- `inputs`: `oracle-inputs.json` 中每个输入源文件的相对路径与实测 `sha256`
- `games`: 按 `slug` 升序排列的数组，每项含 `slug`、`file`、`sha256`、`source_type`、`source_path`、`game_index`、`game_type`、`format_type`、`build_number`、`game_start_source`、`deck_bound`、`deck_mismatch_reason`、`truncated`、`variant`、`tags`、`segments`、`rewind_count`、`snapshot_count`、`deduped_snapshots`

### 4.4 单局 `.jsonl` 行结构

- **第 1 行 `header`**：`kind: "header"`、`schema_version`、`slug`、`build_number`、`game_type`、`format_type`、`player_id`、`opponent_id`、`deck_bound`、`variant`、`player_deck`（`null` 或按 `card_id` / `owner_card_id` 升序的 `{player_class, cards, sideboards}`）。
- **状态快照行**（`kind` ∈ `setup | block_end | out_of_block | game_end_state | eof | segment_end`）：
  - **定位与健康度**：`line_no`（原文件 1-based 行号）、`source_file`（`"Power.log"`）、`segment`、`turn`（`Int`）、`step`（**枚举名字符串**如 `"MAIN_ACTION"`，非整数）、`queued_action_count`
  - **`entities`（底层区域对账表）**：按 `id` 升序 `[{id, card_id(规范化), latest_card_id, zone(枚举名), zone_pos, controller, original_zone, original_controller, created, was_shuffled_into_deck, was_set_aside_at_setup, hidden, discarded, extra_info}]`
  - **`player_tracker`**：`mode`（`"zone_groups" | "flat"`）、`groups`（`{deck, hand, played}` 或 `null`）、`cards`、`top`（保原序，含 `deck_list_index`）、`bottom`（保原序，含 `deck_list_index`）、`sideboards`（按 `owner_card_id` 升序）、`godfrey_cards`、`counts`（`{deck, hand, has_coin, game_started}`）
  - **`opponent_tracker`**：`cards`、`groups`、`related_cards`（规范键排序）、`godfrey_cards`、`counts`
  - **`opponent_hand`**：按 `(zone_pos, id)` 升序 `[{id, zone_pos, card_id(规范化), card_mark, turn, created, creator_card_id, cost_reduction}]`
  - **`secrets`**：`active`（按 `entity_id` 升序 `[{entity_id, card_class, candidates(按 card_id 升序)}]`）+ `secret_list`（`[CardRow]`，规范化排序）
  - **`counters`**：`player` / `opponent` 各自输出**全部 `!isBattlegroundsCounter` 构筑计数器**（按 `counter_id` 类名升序）：`[{id, visible, has_value, value, sort_value, cards_to_display(升序)}]`
  - **`active_effects`**：`player` / `opponent` 各自按 `(card_id, entity_id)` 升序：`[{card_id, entity_id, duration}]`
  - **`highlights`**：对我方手牌及卡条行中存在 `ICardWithHighlight` 的唯一 `card_id`（升序），计算对当前我方牌库的命中映射 `[{source_card_id, matches: [{card_id, color}]}]`
  - **`related_cards`（与生产调用点一一对应）**：
    - `by_entity`（按 `entity_id` 升序，仅输出非空结果）：
      - 我方手牌实体 → 按 `Game.swift:5449` 调 `getRelatedCards(player: game.player, cardId: effectCardId, inHand: true, handPosition: entity.zonePosition)`；
      - 我方场上/奥秘/任务实体 → 按 `Game.swift:5498` 调 `getRelatedCards(player: game.player, cardId: entity.cardId, objectiveEntity: entity)`；
      - 对手场上/奥秘/任务实体 → 按 `Game.swift:5548` 调 `getRelatedCards(player: game.opponent, cardId: entity.cardId, objectiveEntity: entity)`；
    - `by_tracker_row`（按 `(side, card_id, effect_card_id)` 升序，仅输出非空结果）：按 `TrackerCardHoverHandler.swift:111` 调 `getRelatedCards(player: sidePlayer, cardId: effectCardId)`（`inHand: false, handPosition: nil, objectiveEntity: nil`）。
    - 每条关联卡记录附 `related_card_ids`（保留非空顺序并记规范化列表）及 `pool_stats`（`PoolStatistics` **全部整数化**：`median_cost_x10: Int`、`median_attack_x10: Int?`、`median_health_x10: Int?`、`cost_bars / attack_bars / health_bars: [{label, count, max_count, is_median}]`，零原始 `Double` 输出）。
- **单行 `CardRow` 字段**：`card_id`（经 `stableCardId` 规范化 `CREATED_BY_` base64 JSON 键序）、`count`、`cost`、`is_created`、`zone_status`（`"none"|"graveyard"|"burned"`）、`was_discarded`、`highlight_in_hand`、`jousted`、`extra_info`（`null` | `{kind:"incindius", turn_played, counter}` | `{kind:"assembled", first_half_dbf_id, second_half_dbf_id}`）、`suffix`。
- **平局规范化排序（不修改生产 `sortCardList`）**：
  - 保留生产比较器 `(cost, localizedName, suffix, assembledHalves)` 作为主键；仅在主键平局时追加规范次级键 `(card_id, is_created ? 1 : 0, zone_status.rawValue, was_discarded ? 1 : 0, jousted ? 1 : 0, count)`；
  - `top` / `bottom` 保留牌库位置原序；无序集合全按规范键排序。
- **标记行**：
  - `rewind`：`{"kind":"rewind","segment":Int,"play_line_no":Int,"rewind_line_no":Int}`
  - `game_end_summary`：`{"kind":"game_end_summary","line_no":Int,"segment":Int,"result":String,"was_conceded":Bool,"turns":Int}`

---

## 5. 执行步骤

1. **异步调用点审计**：跑 §1.3 grep，归类全部异步点并确认无遗漏。
2. **生产侧最小改动**：落地 `OfflineReplay.swift`（登记 `project.pbxproj` 4 处）、接入 §1.1 全部 `#if DEBUG` 闸门与 5 处纯重构。
3. **测试侧资源与代码**：抽离 `.deck.json`、截取 1 局极小 `LoadingScreenEquivalence` fixture、写入冻结清单 `oracle-inputs.json`，落地 `GoldenOracleSerializer.swift`、`GoldenOracleExportTests.swift`、`GoldenOracleDriverTests.swift`（登记 `project.pbxproj` 4 处）。
4. **常驻单测与 Release 符号门控**：
   - 运行 `GoldenOracleDriverTests` 全绿、既有 `HSTrackerTests` 无新增失败；
   - 增量构建 Release 并执行 `nm <Release>/HSTracker.app/Contents/MacOS/HSTracker | grep -c OfflineReplay` 确认返回 `0`。
5. **单局试跑量耗时**：先用过滤开关单导 1 局典型长局实测单局耗时与体积，外推全量 78 份耗时预算并记入文档。
6. **跨进程 + 跨时区全量双跑确定性校验**：
   - **第 1 轮**（本机时区）：
     ```sh
     env -u http_proxy -u https_proxy -u all_proxy -u HTTP_PROXY -u HTTPS_PROXY -u ALL_PROXY \
       PATH=/usr/bin:/bin:/usr/sbin:/sbin \
       TEST_RUNNER_HSTRACKER_ORACLE_EXPORT=1 \
       TEST_RUNNER_HSTRACKER_ORACLE_OUT=/Volumes/GM7/hstracker-corpus/oracle-run1 \
       xcodebuild -project HSTracker.xcodeproj -scheme HSTracker \
       -configuration Debug -destination 'platform=macOS' \
       -only-testing:HSTrackerTests/GoldenOracleExportTests test
     ```
   - **第 2 轮**（独立进程 + **`TEST_RUNNER_TZ=UTC`** 透传至测试宿主进程，并断言宿主确为 UTC）：
     ```sh
     env -u http_proxy -u https_proxy -u all_proxy -u HTTP_PROXY -u HTTPS_PROXY -u ALL_PROXY \
       PATH=/usr/bin:/bin:/usr/sbin:/sbin \
       TEST_RUNNER_TZ=UTC \
       TEST_RUNNER_HSTRACKER_ORACLE_EXPECT_TZ=UTC \
       TEST_RUNNER_HSTRACKER_ORACLE_EXPORT=1 \
       TEST_RUNNER_HSTRACKER_ORACLE_OUT=/Volumes/GM7/hstracker-corpus/oracle-run2 \
       xcodebuild -project HSTracker.xcodeproj -scheme HSTracker \
       -configuration Debug -destination 'platform=macOS' \
       -only-testing:HSTrackerTests/GoldenOracleExportTests test
     ```
   - 执行 `diff -ru /Volumes/GM7/hstracker-corpus/oracle-run1 /Volumes/GM7/hstracker-corpus/oracle-run2` 与全量 `shasum -a 256` 校验，确认 **0 字节差异** 后将 `oracle-run1` 落位为 `/Volumes/GM7/hstracker-corpus/oracle/`，将 `oracle-run2` 用 `/usr/bin/trash` 移入废纸篓。
7. **文档收口**：记录导出局数、总快照数、实测耗时与磁盘体积，更新 `docs/rewrite/status.md`（同步更正「16 局 → 15 局」）与 `docs/PLAN.md`。

---

## 6. 验收标准

1. **构建、Release 零残留与无回归**：
   - 受限环境 Debug 与 Release 增量 `build` 均 `** BUILD SUCCEEDED **`，改动文件 0 新增 warning；
   - `nm <Release>/HSTracker.app/Contents/MacOS/HSTracker | grep -c OfflineReplay == 0`；
   - 日常 `xcodebuild test`（不带 `TEST_RUNNER_HSTRACKER_ORACLE_EXPORT`）自动 `XCTSkip` 全量导出，且 `GoldenOracleDriverTests` 全绿（不依赖 GM7 挂载），覆盖：`LogLine` 跨日 + 首行早于会话启动时间 + 双 TZ 相等、`LogReaderInfo.matches`、`playerTrackerModel`/`opponentTrackerModel` 抽离一致性、Rewind 两次离线重放与未去重前段自检、`gameStart` & `handleGameReconnect` 防抖绕过、平局规范化排序、volatile domain 合并写入零落盘、真实 vs 合成 `LoadingScreen` 等价校验、`OfflineReplay` 下 `syncStats` 与 Realm 持久化零触发。
2. **用户数据零污染**：
   - 跑完前后 `UserDefaults.standard.persistentDomain(forName: "net.hearthsim.hstracker")` 逐键完全一致（失败时打印具体变更键）；
   - `hstracker.realm` 主文件大小与 SHA-256 跑完前后完全一致（校验过程不打开 Realm）；
   - 实际网络请求与 HSReplay 上传均为 0 次。
3. **语料与覆盖完整**：
   - 冻结输入清单 `oracle-inputs.json` 中全部 15 份 fixture（15 局）+ 9 个 GM7 会话（61 局 + 1 次重连）+ 2 份 `nodeck` 变体全部导出成功并经原子重命名落盘；
   - 全部 Rewind 局通过未去重前段一致性自检（若暴露实机残留 bug 则明确记录报告，不掩盖）；
   - 快照完整覆盖 `entities`、`player_tracker`、`opponent_tracker`、`opponent_hand`、`secrets`、全部 `!isBattlegroundsCounter` `counters`、`active_effects`、`highlights`、`related_cards`（与生产调用点一致、整数化 `PoolStats`）及 `ExtraInfo`。
4. **跨进程 + 跨时区确定性 100% 通过**：
   - 独立双进程（本机时区 vs `TEST_RUNNER_TZ=UTC`）导出的两个目录 `diff -ru` 零差异，`manifest.json` 及全部 `.jsonl` 的 SHA-256 逐字节一致，正式产物落盘 `/Volumes/GM7/hstracker-corpus/oracle/`。
5. **文档与提交规范**：
   - 同步更新 `docs/rewrite/status.md` 与 `docs/PLAN.md`；提交遵循 Conventional Commits，无 `Co-Authored-By:` 与会话链接。

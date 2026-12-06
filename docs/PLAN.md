# HSTracker 个人分支：记录

最后更新 2026-12-06。只记三样：提交记录、构建 / 测试记录、项目细节。10-14 之前的计划、待办、待定项和排查经过
已整份归档（`docs/archive/plan-2026-10-14.md`、`docs/archive/refork-2026-09.md`、`docs/archive/tasks/`），按「已读、已决定」处理，不再跟进。

`HearthSim/HSTracker` 的个人自用 fork，不回流上游。分支 `dev0923`，基座上游 **3.7.1**（`782c881c`，10-24 合入，分支 `claude/project-thread-y79oo9`；3.7.0 `8d5ff469` 10-15 合入 `b227ef15`；09-23 从 3.6.12 换轨重建）；
旧线 `dev`（基座 3.6.9，`647c310d`）冻结作回滚点；`master` 是上游纯镜像。上游合并见 `docs/upstream-merges.md`。

## 提交记录

| 内容 | 提交 |
|---|---|
| 地基：驱动循环 / 窗口层 / 部署目标 14.0 / 16ms 刷新合并 | Phase 0 T0–T6（旧线）；新线 REFORK S1 `17302764`、S5 `cc0fa753` + `d589ff8a` |
| SwiftUI 记牌器 + 动效 | Phase 1 T1–T8，T8 `2e9713b5`；新线 S4 `8c2a4081` |
| 合上游 3.6.7 / 3.6.8 / 3.6.9 / 3.6.13 / 3.7.0 / 3.7.1 | `eaa55850` / `5835f8a4` / `9da27c8e` / U4 / U5 `b227ef15`（HearthMirror 升 `ec7b1d7e`，shim 已撤；BobsBuddy 1.92.7 / HearthDb 37.0.0） / U6（HearthMirror `a5086993`、BobsBuddy 1.93.29（上游钉 1.93.19）/ HearthDb 37.0.0；entitlements 保留 `disable-library-validation` 给 mod） |
| 换轨到 3.6.12（REFORK S0–S8） | S2 `3883c940`、S3 `687aa134`、S6a `8a86299d`、S6b `a8e59f43` / `2618be4b` / `b12ead8c` / `7312c31c`、S7 `aae3f397`、S8 `54576cce` |
| 牌库 / 手牌 / 已打出分区 | T1 `1c44b212`；Bug T6 `e9a67db6` / T7 `7bd3192b` / T8+T9 `68ccc14e` / T10 `04dae47a` / T11 护栏 `f8fa4c86` |
| 视觉重做与掉帧 | V1 `e3797ba8`；V2a+V2b `1745adfa`；Perf P1+P2 `143db6f3`；2.7 状态图标 `7dbc86b1` |
| 2.9 骷髅只标死亡随从 | `296572ef` |
| 2.10 记牌器滚动 + 段头折叠 | `b35ca384` |
| 简体中文 945 / 945 | Phase 3（旧线）；新线 S2 注入 |
| Dock 打勾 + Toast、菜单栏按 tag 定位 | `35fea72a`（S6a 搬新线） |
| 排队显示牌组、局末小结窗 | Phase 6 / 7；新线 S6a / S6b |
| 包体瘦身（不打包 `HearthDb.xml`，.NET 基础库只嵌本架构） | PR #3 `aecd42bf` |
| 红龙贼 combo 提示器 | T0+T1 `0a921d6b`；T2a `d73f8a6`；T2b `61fbcbd`；T2c `359916c`；T3 跟手 `507d354`；T4 奶 16 + 完整公式 `a3326ac`；T5 引擎核对 `35a783f6`；T6 面板 1.6 倍 `1f6384bf`；T7 跟手延迟 `cf73e238`；T8 破冰 `8f5a1636` + `2a126604` + `d8da0b4b` + `e2a85b3d`；T9 破冰改按下回合手里阿莱张数排序、下回合伤害不算场上随从（口径 15，`docs/research/red-dragon-card-model.md` J3；分支 `claude/project-thread-t36isn`） |
| 食魂者之镰 / 受缚之魂悬浮显示被吞食的随从（解析镰刀开局块亮到 SETASIDE 的随从记到镰刀 `storedCardIds`；新增 `BoundSoul` 关联卡牌类） | 分支 `claude/project-thread-1suo58` |
| 回溯重放卡死：半稳定传送门「回溯时间线」让 `handleRewind` 从开局重读整局，计数器每变一次就往主线程丢一块、每块重算全部计数器可见性，Debug 包主线程连着忙 1~2 分钟（无响应、切出游戏 overlay 还挂着、计数显示滞后）。`BaseCounter.onCounterChanged` 每个计数器最多挂一块、`CounterManager.notifyCountersChanged` 合成一次；构筑局悬浮计数器不再读战棋种族。合并前就有，非 3.7.1 / 合并 / mod 引入 | 分支 `claude/project-thread-y79oo9` |
| 红龙解耦与 mod 化（评估 `docs/research/red-dragon-mod-eval.md`） | M1 引擎包挪到 `Packages/RedDragonCore/`、去掉 `sources:` 点名、pbxproj 删 12 条导航引用；M2 引擎立公开接口（顶层 53 个类型标 `public`，比评估的 30 个多出的是 public 签名连带的；`-enable-testing` 只在 Debug，app 侧改普通 `import`）；M3 拆测试：只碰引擎的 100 条（`RedDragonTests` 54、`RedDragonIceBreakTests` 32、`RedDragonSetupTests` 6、`RedDragonFormulaTests` 8 整个）挪进包的 `RedDragonCoreTests`，`formulas.json` / `sim.py` 跟着挪，HSTrackerTests 留 105 条；M4 合入 ModKit / ModHost，app 适配层 `HSTracker/Mods/`（mod 管理器、对局 / 实体适配、宿主服务和 mod 设置存取、overlay 图层、设置窗「Mod」分组），5 处挂点改调 `ModManager`，红龙胶水改走 ModKit、作为内置 mod 仍编在 app 里，设置键改成 `mod.red-dragon.*`（老 `red_dragon_*` 键启动时抄一次、不删）；M5 红龙胶水 8 个文件挪到 `Mods/RedDragon/`（SwiftPM 动态库 + 入口 `hstracker_mod_entry`，`build.sh` 编 Release、把 ModKit 依赖改指 app 里的 `ModKit.framework`、ad hoc 签名，`--install` 装进 Mods 目录），app 不再含红龙（RedDragonCore 也移出 app target），HSTrackerTests 直接编 mod 源码（除入口文件）、Debug 加 `-DDEBUG`（分支 `claude/project-thread-rdkiom`） |
| 包 0 上游断供后的规则与仓库整理（W4–W6）：`AGENTS.md` 本地化改为新内容词条随功能新增 key（D1），`check_xcstrings.py --allow-new-key` 说明跟着改；补 `BE` 的 zh-Hans「黑暗帝国的统治」；`docs/upstream-merges.md` 加断供交接记录和 §5 新拓展包维护流程 | 分支 `claude/project-thread-mbpeaq` |
| 包 1 卡牌数据跟国服 build：`cards-version.txt` 255130 → 255790（国服客户端 11-17 `Power.log` 的 `BuildNumber`，hsdata 有此 tag） | 分支 `claude/project-thread-hcje7g` |
| 包 2 修 extraInfo 丢失（W3f）：`DynamicEntity` 存下 `extraInfo` 并参与 `==`（`ICardExtraInfo.isEqual(to:)`）/ `hash`（只放类型），带附加信息的同名卡按附加信息分行；`Entity.copy()` 深拷贝 `extraInfo`（原来自己赋给自己）；`sortCardList` 后缀比较 `$0` 对 `$0` 改成 `$0` 对 `$1`；`Card.copy()` 带上 `extraInfo`（分区面板的牌库行和 `annotateCards` 都从副本出行，不带就又丢了）。新增 `CardExtraInfoTests` | 分支 `claude/project-thread-emyo0v` |
| 包 3 HDT 构筑修复移植（W3a–c）：恩佐斯（`NzothDreamsEnd`）改继承 `ResurrectionCard`，悬浮显示我方已死亡的亡语随从、去重（HDT `ff1e3ea`）；克苏恩能力计数器用过能力后只显示已用的能力 token，按 Wrath / Domain / Glare / Servants 排（`ba5eb9e`）；对手锻造时 DECK_ACTION 下 POWER block 揭示的抉择选项标为隐藏，不再泄露 Gloomstone Guardian（`9564545`）。新增 `HdtPortTests` | 分支 `claude/project-thread-ggvweq` |
| 包 4 日志侧兜底 W2b：`GameInfoHandler`（改为外部传入 game）解析 DebugPrintGame 的 `GameType=` / `FormatType=`，存 `Game` 单独字段，HearthMirror 值为 unknown 时才读；战棋、佣兵、菜单里不兜底；在 GameState 的 CREATE_GAME 清空，`reset()` 不清 | `0004b330` |
| 包 4 日志侧兜底 W2c：没有 MatchInfo 时按手牌认双方（带 cardId 的控制者是我方，不带的是对手），只在构筑类对局、非已知观战时判，排队动作执行前判定；MatchInfo 后到时比对，不一致记 warning、以它为准 | `60266030` |
| 包 5 启动侧兜底 W2a：新增 `LogSessionDirResolver`（在 `CoreManager.swift`）：HearthMirror 连续 5 次给空目录，或开读 15 秒没返回，就按 `<hearthstonePath>/Logs` 下目录名选不早于游戏启动（容差 5 秒）的最新会话目录，没有就每秒再看；每次 startTracking 只交出一个路径，兜底后迟到的 HearthMirror 回调丢掉（路径不同记 warning）；`stopTracking` 取消；`launchDate` 拿不到不兜底 | `56f28d7e` |
| 包 5 Debug 开关 W2d：`#if DEBUG` 下 UserDefaults `fork.debug.simulateMirrorFailure` 打开后 `MirrorHelper` 不连游戏、所有读取返回 nil / 空串 / 默认值 | `b25b80f0` |
| 包 6 组装牌悬浮（W3e，按 D3）：新增 `AssembledHalves`（移植 HDT 525e118，卡条不加后缀、不移植 980f635），`EntityInfo.extraInfo` 没有存储值时从 `CRAFTABLE_*_HALF_DBID` 现取（值为 1 是选择阶段，返回 nil；0 是保留自己那一半），`Entity.copy()` 只复制存储值；卡条身份（`TrackerCardRowID` / `RowKey` / `AnimatedCardList`）带两半 dbfId，同名同后缀按两半排序；悬浮在随从卡图描述框上用代码画底板、写两半拼起来的文本（中文不加空格），任一半取不到时退回原图；关联卡网格改用效果那一半。新增 `AssembledHalvesTests` | `78886aa2` / `442b6eb9` / `c5ad04f0` |
| 炉石退出后的浮层和小结窗：`updateRootOverlay` 显示浮层还要求炉石在运行（上游 `c22de622` 起 HSTracker 自己活动也算前台，小结窗一激活就把 hub 的经验条留在了桌面）；小结窗 1 秒后再显示并激活、设 `moveToActiveSpace`，显示 1 秒后记 `Session recap: on screen` 一行（原来在全屏 Space 收起中途弹出，看不见、激活也丢了） | `90a8d2aa` |
| 小结窗看不到（12-03 复现：日志记可见、Dock 菜单勾着，用户看不到；当时接了两块显示器加虚拟屏 MAA-Game）：显示前按 `SizeHelper.hearthstoneWindow.frame` 中心所在的屏幕居中（找不到用 `NSScreen.screens.first`），`on screen` 那行补记 occlusion visible、屏幕名和 frame | `84693a27` |
| 卡组卡条丢失：HearthMirror 能认出选中的卡组但读回 0 张（12-03 晚起所有卡组都是空的，00:31 同一个包、同一炉石 37.2 还正常，原因在闭源库里查不到）。`autoDetectDeckWithMirror` 遇到空卡组时，从本次会话 `Decks.log` 里该卡组 ID 最后一次出现的卡组代码补上卡牌和 sideboard，记 warning「Mirror deck … using its Decks.log deckstring」；之前被存成 0 张的 Realm 卡组由 `checkAndUpdateDeck` 按差异补回 | `42d5868e` |
| Xcode 27.2（11-21 装）编不过 `RedDragonFeedbackTests.swift:373` 的三元表达式（类型检查放弃），拆成 if / else | `2eaa1605` |
| 卡组胜率按模式分开（点名需求，只拆显示、不改存储）：`StatsHelper.getDeckRecord` 加 `format` 过滤（`GameStats.format` 只在天梯 / 休闲有值）；新增 `StatsBucket`（在 `DeckRecordLabelCache.swift`）：对局中用当前局的模式（天梯 / 休闲再分赛制，只读缓存值不调 HearthMirror），菜单里或模式未知时用这套卡组最近一局的，没有对局就是全部；记牌器的战绩条和分区段头都按它算，缓存键带上它；统计窗口模式下拉给天梯 / 休闲各加标准 / 狂野 / 经典 / 幻变四项（标题复用 `DeckType_*`，不加 key）；卡组管理器仍是合计。改卡仍算同一套卡组 | 分支 `claude/project-thread-3pn424` |
| P0 止血包 1（空遮罩摘除全屏 `.mask` + 战棋 Watcher 门控 + 热路径补丁）：`overlay_perf_always_mask` 诊断键（默认 `false`）+ `RootOverlayWindow`/`RootOverlayView` 注入开关；`maskedRects` 为空时不挂全屏 `.mask`，非空时在非翻转 `maskedContainer.layer?.mask` 上按需挂纯几何真减法 `CAShapeLayer`（切口向外像素对齐、同步 `contentsScale`/bounds、零视图身份翻转、记 mask duty cycle debug 日志），`BattlegroundsDiscoveryGuideTriggerView` 拆至顶层 `PassthroughHostingView`（`hitTest` 返 `nil`）与 `RootOverlayUnmaskedView`；离局补停 `playZoneWatcher`，构筑对局不启 3 个战棋专属 Watcher（3 处战棋确认点补启，`cacheGameType()` 加 `!isInMenu` 与 `.gameplay` 门控），`inMenu()` 清理 `_currentGameType`/`_gameTypeDuosCorrectionCheckCompleted`/`_currentGameMode`；`Watcher.watch()` 包 `autoreleasepool` 并打 start/stop debug 日志；`BoardOverlayViewModel` 与 `updateBoardOverlay()` 加同值守卫；AX `reload()` 按 `axReloadStride = 10`（2.5s）分频、`housekeepingInterval` 保持 `0.25s`。新增 13 条单测入 `OverlayCanvasGeometryTests` | `fdc71750` |
| P0 止血包 2（关联卡大卡池真 `LazyVGrid` + `ImageUtils` 分级调度限流 + 100 MB 卡图磁盘 LRU）：`RelatedCardsBrowserPanel` 的 `cardGrid` 改 3 列固定尺寸 `LazyVGrid` 与 `"\(offset)-\(card.imageIdentity)"` 组合键，`RelatedCardsBrowserFullCardView` 首帧同步查内存 LRU（补 `ImageUtils.cachedCardArtBG`）、`.task(id:)` 经 `withTaskCancellationHandler` 走 `.bulk` 通道加载、`.onDisappear` 释放 `@State image`、支持注入 `RelatedCardsBrowserImageLoader`；清理 `RelatedCardsBrowserPanel` / `RelatedCardsTooltipPanel` 过时 10.15/`LazyVGrid` 注释。`ImageUtils` 通过 `extension Settings` 新增 `image_disk_cache_limit_mb`（默认 100、钳制 `max(10, ...)`），拆出可注入 `ImageLoadScheduler`（读盘前按 `type/lang/cardId` 合并、`.interactive` FIFO 严格优先 `.bulk` LIFO 并支持排队提升、磁盘并发 ≤ 6 / 网络并发 ≤ 4、精确取消 token，保留全部既有签名默认走 `.interactive`）与 `DiskCacheTrimmer`（仅管控 `cards`/`cardsBG`/`arts`/`heroes`、排除 `tiles`、85% 低水位、跳过隐藏/临时文件、仅计 `.jpg`/`.png`、与 `clearCache()` 共用 `.utility` 串行队列、累计 ≥ 2 MB 或 ≥ 20 张及启动后后台初始裁剪、磁盘命中 > 1 小时异步 touch mtime）。新增 7 条单测入 `CardTooltipTests` | `583cac97` |
| P0 止血包 3（卡库升至 `258741` + 后台悬停校准日志 + 炉石日志安全增量归档）：`cards-version.txt` 255790 → 258741（新增 26 条、改动 95 条，`CardDefs.bin` 53,106,660 → 53,869,860 字节）；`Settings+Fork.swift` 新增可注入 `HoverCalibrationLogger`，`Game` 暴露只读 `cachedIsSpectator` 并在 `onBigCardChange` 主线程 O(1) 采样构筑非观战的 `enter`/`leave`（附 `prev*`）边界事件，`.utility` 串行队列经 `volumeURLKey` 独立挂载校验后按 UTC 月写 `/Volumes/GM7/hstracker-corpus/hover-calibration/YYYY-MM.jsonl`；`CoreManager.swift` 新增可注入 `HearthstoneLogArchiver`（单一 `.utility` 串行队列、独立挂载门控、清残留 `*.tmp`、只增不减原子替换保留 mtime、变小不覆主文件写固定 `<stem>.post-truncate.log`），接入 `LogReader.init` 删前同步、`LogReader.readFile` 截断前同步、`CoreManager.handleGameEnd` 局末异步、`CoreManager.start` 启动补扫（均含 `!AppDelegate.isRunningTests` 隔离）。新增 `DatabaseTests` 258741 卡库断言 1 条与 `LogReaderTests` 6 条单测 | `fee8b828` |
| P0 三包 review 返工：归档器粘性 `.post-truncate.log`（截断后再长大也不覆盖主归档）、启动补扫按会话链式投递（主线程同步归档最多等一个会话）；`SceneHandler` 进对局时 `from == .bacon || isBattlegroundsMatch()` 补启战棋 Watcher；`always_mask=1` 的 duty cycle 记 `ratio=100.0% (legacy SwiftUI mask)`；`RootOverlayUnmaskedView` 只观察 `battlegroundsDiscoveryGuides`、无 trigger 时隐藏顶层 hosting view；`SizeHelper` 记 frame 刷新时刻，悬停校准 JSONL 加 `windowFrameAgeMs`，step 只读 1 号实体；测试中不触发真实卡图裁剪；补测试（截断后再长大、`replaceItemAt` 后二次跳过、bulk→interactive 提升、合并测试先提交后放行） | `da77f64b` |
| 阶段 1 Golden Oracle 离线基线导出器（任务书 `docs/tasks/stage1-golden-oracle/golden-oracle-exporter.md`）：新增 `#if DEBUG` 开关 `HSTracker/Fork/OfflineReplay.swift` 并在 `MirrorHelper` / `Game` / `CoreManager` / `SecretsManager` / `RemoteArenaSettings` / `TagChangeActions` 接入离线闸门（零 Mirror、零网络、零 Realm/UserDefaults 写入、同步排空延迟检查与 Rewind）；5 处零行为变化纯重构（`computePlayerTrackerModel` / `computeOpponentTrackerModel`、`LogLine(namespace:line:baseDateUTC:)`、`LogReaderManager.processLine` 改 `internal`、三层 `queuedActionCount` 只读转发、`LogReaderInfo.matches(content:)`）及 `StatBar` 补记 `count`/`maxCount`；测试侧新增 `GoldenOracleSerializer.swift`、`GoldenOracleExportTests.swift`（`HSTRACKER_ORACLE_EXPORT=1` 门控）、12 条常驻 `GoldenOracleDriverTests.swift`（含 Rewind 自检 0 差异硬断言）、4 份 `.deck.json`、`LoadingScreenEquivalence/` 样本与冻结输入清单 `oracle-inputs.json`，并在 `project.pbxproj` 完成 4 处登记；78 份语料（15,405 快照 / 933 MB）经本地时区与 `TZ=UTC` 跨进程双跑逐字节一致，落盘 `/Volumes/GM7/hstracker-corpus/oracle/` | `dev0923`（本提交） |

## 构建 / 测试记录

| 日期 | 范围 | 结果 |
|---|---|---|
| 12-06 | 阶段 1 Golden Oracle 导出器（含 review 补修）：Debug / Release 增量 build；`GoldenOracleDriverTests`；全套 `HSTrackerTests`（跳过 `LocalizationFormatTests`）；全量导出双跑 | Debug、Release 增量 build 均通过（改动行 0 新增 warning），Release 二进制 `nm \| grep -c OfflineReplay` = 0；review 补修（`OfflineReplay.clearDeferredChecks()`、收窄 Rewind `playLineNo` 范围、补 `mismatches == 0` 断言）后复验 `GoldenOracleDriverTests` 12/12 通过（91.1 秒）、`GoldenOracleExportTests` 自动跳过、Release 增量 build 通过且符号仍为 0；全套 572 条：5 跳过、2 用例失败（既有自签名 `OfficialBuildTests` + `ZoneGroupsReplayTests.testACardCreatedIntoTheHandShowsUp` 5 秒等套牌超时，与驱动测试联跑 2 轮 21/21 均过），916 秒；全量导出 78 份 / 15,405 条快照 / 933 MB，单轮 2,057 / 2,082 秒，Asia/Taipei 与 `TZ=UTC` 两轮 `diff -r` 逐字节一致，落 `/Volumes/GM7/hstracker-corpus/oracle/`，持久化 UserDefaults 与 `hstracker.realm` 指纹前后不变 |
| 12-05 | P0 三包 review 返工：Debug / Release 增量 build；`OverlayCanvasGeometryTests` + `CardTooltipTests` + `LogReaderTests` + `ZoneGroupsReplayTests` 联跑 3 轮（第 1 轮加 `DatabaseTests`） | Debug、Release 增量 build 均通过，改动行 0 新增 warning，`project.pbxproj` / `HSTracker/Resources/` / `.xcstrings` 无变更；联跑第 1 轮 63/63、第 2 轮 55/55、第 3 轮 55/55，0 失败 0 跳过（各约 10 秒，`ZoneGroupsReplayTests` 9/9 三轮均过，无 `loadDeck` 超时）。上一轮全套里那次 `ZoneGroupsReplayTests` 5 秒主队列超时在此联跑中未复现；全套未重跑 |
| 12-05 | P0 止血包 3 及三包合流收尾（卡库 `258741` + `HoverCalibrationLogger` + `HearthstoneLogArchiver`）：Debug / Release 增量 build；定向 7 类；全套 `HSTrackerTests`（跳过 `LocalizationFormatTests`） | Debug（28 秒）与 Release（116 秒）增量 build 均通过，改动文件 0 新增 warning，`project.pbxproj` / `HSTracker/Resources/` / `.xcstrings` 无变更；`downloaded-frameworks/cards/258741/` 三 XML 齐全（70.6 / 17.3 / 19.6 MB，无 `.partial`），Debug/Release `CardDefs.bin` 一致为 `53,869,860` 字节（SHA-256 `f659fcfb...`，SHA-1 `a910990a...`，旧 255790 为 `53,106,660` 字节 / `c1d9358c...`）；定向 7 类（`DatabaseTests` 8、`BattlegroundsDbTests` 5、`BattlegroundsDbMinionPoolTests` 6、`CardExtraInfoTests` 7、`AssembledHalvesTests` 29、`HdtPortTests` 9、`LogReaderTests` 9）73/73 全过（16 秒）；全套 558 条：552 过 / 4 跳过（按需红龙项）/ 2 用例失败（既有自编译签名 `OfficialBuildTests` + `ZoneGroupsReplayTests.testACardCreatedIntoTheHandShowsUp` 偶发 5s 主队列调度超时，单跑 `ZoneGroupsReplayTests` 9/9 及联跑 `TrackerMetricsTests`+`TrackerPanelLayoutTests`+`ZoneGroupsReplayTests` 102/102 均 0 失败，840 秒）；三包实机 Release 帧率/内存/落盘验收待做 |
| 12-05 | P0 止血包 2（关联卡大卡池 `LazyVGrid` + `ImageUtils` 分级调度限流 + 100 MB 卡图磁盘 LRU）：Debug 增量 build；`CardTooltipTests` | Debug build 通过（23 秒），改动文件 0 新增 warning，`project.pbxproj` / `.xcstrings` / `Settings+Tracker.swift` 无变更；`CardTooltipTests` 17/17 全过（含新增 7 条：磁盘 LRU 裁剪与排除 `tiles`、分级调度并发上限/合并/防队头阻塞/取消、3,500 张卡 `350×480` 窗口真懒加载 `< 50` 次，3.5 秒）；全套测试、Release build 与实机内存/磁盘验收留包 3 后统一跑 |
| 12-05 | P0 止血包 1（空遮罩摘除全屏 `.mask` + 战棋 Watcher 门控 + 热路径补丁）：Debug 增量 build；`OverlayCanvasGeometryTests` + `TrackerMetricsTests` + `RedDragonOverlayTests` | Debug build 通过（49 秒），改动文件 0 新增 warning，`project.pbxproj` 无变更；定向 3 类 127 条执行 / 126 过 / 1 跳过（红龙 `RD_RENDER_DIR` 按需项）/ 0 失败（46 秒，其中 `OverlayCanvasGeometryTests` 19/19 含新增 13 条、`TrackerMetricsTests` 78/78、`RedDragonOverlayTests` 29 过 1 跳过）；全套测试、Release build 与实机 A/B 验收留包 3 后统一跑 |
| 12-04 | 卡组胜率按模式分开（PR #21，head `3314f5fa`）：Debug 增量 build；`StatsTests` | build 通过（约 28 秒）；单跑 9 条全过（新增 3 条）；没跑全套；实机待做（标准天梯打一局看记牌器战绩只算标准天梯、回菜单仍是该模式、统计窗口切赛制项） |
| 12-04 | 小结窗按炉石所在屏居中（`84693a27`，叠在 PR #19 `189a425a` 上编测试包）：Debug / Release 增量 build | 都通过，改动文件无新 warning；没有覆盖窗口位置的单元测试，没跑测试；实机待做（退出炉石后小结在炉石那块屏弹出，看日志 `on screen` 行的 screen / occlusion visible） |
| 12-03 | 卡组卡条丢失（Decks.log 兜底）：Debug 增量 build；`LogFallbackTests` | build 通过；单跑 21 条全过（新增 1 条），217 秒；实机待做（排队看卡组卡条、对局里精英牛头人酋长悬浮） |
| 11-30 | 炉石退出后的浮层和小结窗（`90a8d2aa`）：Debug 增量 build | 通过（46 秒），两个改动文件无新 warning；没有覆盖这两处的单元测试，没跑测试；实机待做（全屏打一局构筑、回 hub 后退出炉石：小结约 1 秒后在当前桌面弹出、桌面无经验条） |
| 11-29 | 包 6 组装牌悬浮（head `7e56705e`）：Debug 增量 build；`AssembledHalvesTests` + `CardExtraInfoTests`；全套 HSTrackerTests | build 通过；单跑 36 条全过（新增 29 条）；全套 522 条 517 过 / 4 跳过 / 1 失败（签名，自编译包预期内），789 秒；实机放第三轮 |
| 11-29 | 包 5 启动侧兜底（W2a / W2d，head `b25b80f0`）：Debug 增量 build；`LogFallbackTests`；全套 HSTrackerTests；Release build | Debug build 通过（29 秒）；单跑 20 条全过（新增 10 条，205 秒）；全套 503 条 498 过 / 4 跳过 / 1 失败（签名，自编译包预期内），794 秒；Release build 通过（225 秒），Release 包里搜不到 `simulateMirrorFailure`，Debug 的 `HSTracker.debug.dylib` 里有；第二轮实机待做 |
| 11-28 | 包 4 日志侧兜底（W2b / W2c）：Debug clean build（DerivedData 被清过）；`LogFallbackTests`；全套 HSTrackerTests | build 通过；单跑 10 条全过（207 秒，其中 15 个 fixture 16 局不预设编号回放：编号全对、setup 排队动作执行前已确定、整局牌区和预设编号回放一致）；全套 493 条 487 过 / 4 跳过 / 2 失败：签名（自编译包预期内）、`LogFallbackTests` 回放比对误报（`CREATED_BY_` 卡号里 base64 JSON 的键序每次运行不同，已改成排序后比较，单跑复验通过），800 秒；实机放包 5 |
| 11-21 | 包 3 HDT 移植（head `9ee86368`）：Debug 增量 build；`HdtPortTests`；全套 HSTrackerTests | build 通过（22 秒）；单跑 9 条全过；全套 483 条 478 过 / 4 跳过 / 1 失败（签名，自编译包预期内），594 秒；三张卡实机未看（放第一轮） |
| 11-21 | 包 2 extraInfo（PR #13，head `e7af7288`）：Debug 增量 build；`CardExtraInfoTests` + `CardZoneGroupsTests`；全套 HSTrackerTests | build 通过（43 秒）；单跑 60 条全过（新增 7 条）；全套 474 条 469 过 / 4 跳过 / 1 失败（签名，自编译包预期内），618 秒；伊辛迪奥斯后缀实机未看（放第一轮） |
| 11-21 | 包 1：Debug 增量 build（`cards-version.txt` 255790）、`DatabaseTests` | build 通过，34 秒；`downloaded-frameworks/cards/255790/` 三个 XML 齐全（70.5 / 15.8 / 19.6 MB），无 `.partial`；CardDefsCompiler 36390 实体，101.1 → 50.6 MB；DatabaseTests 7 条全过；实机抽查留到第一轮 |
| 11-21 | 包 0：`check_xcstrings.py --baseline b0c03707`、Debug 增量 build；本地 `master` 快进到 3.7.1、`gh repo set-default` | 校验通过；build 通过；Debug 包 `zh-Hans.lproj/Localizable.strings` 里 `BE` = 黑暗帝国的统治；`master` = `782c881c`，origin/master 不变；牌组管理器界面未打开看 |
| 10-25 | 回溯重放卡死修复：Debug 增量 build、全套 HSTrackerTests（新增 2 条计数器通知合并测试） | build 通过；467 条 462 过 / 4 跳过 / 1 失败（签名，自编译包预期内），562 秒；游戏内回溯未实测 |
| 10-24 | 合上游 3.7.1：vendor BobsBuddy 1.93.29 / HearthDb 37.0.0、Debug clean build、全套（跳过 `LocalizationFormatTests`）、包 `swift test`、红龙 mod `build.sh --install` 后起 Debug 包 | build 通过；460 条 455 过 / 4 跳过 / 1 失败（签名，自编译包预期内），552 秒；包 ModHost 20 / ModKit 7 / RedDragonCore 102（1 跳过）全过；mod 已加载、已启用 |
| 10-18 | 食魂者之镰关联卡牌：Debug 增量 build、全套 HSTrackerTests | build 通过；455 条 450 过 / 4 跳过 / 1 失败（签名，自编译包预期内），575 秒；游戏内悬浮未实测 |
| 10-16 | T9 破冰口径 15（炉石关着）：包 `swift test`；全套 HSTrackerTests（含新加的两局对法师 fixture）；152 个局面（12 局逐回合当对方挂冰，原血和改 12 血）新旧对比 `8d0458c6`，确定性 + 生产配置、-O | 包 103 条 102 过 1 跳过；全套 455 条 450 过 / 4 跳过（按需开的红龙）/ 1 失败（签名，自编译包预期内），540 秒；结论档不变（可斩 24 / 差一点 6 / 破不了 122），22 行换了路线，下回合手里阿莱没有一行变少，旧版 9 行「0 张阿莱报可斩」都留下 1–4 张；最慢 1.11 s，合计 19.0 → 20.8 s，没撞 CPU 兜底 |
| 10-16 | M5 验收（炉石关着）：包 `swift test`；HSTrackerTests 红龙 7 个类；10 局 fixture 逐回合导出（`describe`，确定性配置）对比 M4 之前的 `ab35b73f`（独立目录、独立 DerivedData）；Debug 包装 mod 启动 | 包 100 条 99 过 1 跳过；红龙 105 条 101 过 4 跳过（按需开的 4 条，基线同样跳过）0 失败，基线同；10 局 71 行逐回合一致（去掉 CPU 秒；整套跑时卡名语言随测试宿主卡库加载先后变，单跑两边逐字节一致）；mod 已加载、已启用，老设置抄到 `mod.red-dragon.*`，正常退出不进安全模式。顺手修：`ModManager.start()` 挪到 logger 建好之后，原来加载日志全丢 |
| 10-16 | M5 红龙搬成 mod：`Mods/RedDragon/build.sh`（导出入口、不带 ModKit）、app Debug 增量 build、`build-for-testing` | 都通过；app 二进制里红龙符号 0 个，测试包里有；105 条红龙测试、回放逐回合比对、Debug 包加载 mod 未跑（在打炉石） |
| 10-16 | M4 适配层 + 红龙改走 ModKit：Debug 增量 build、`build-for-testing`（HSTrackerTests 链接 ModKit，app 里只有一份 ModKit.framework） | 都通过；HSTrackerTests 里的 105 条红龙测试未跑（在打炉石） |
| 10-15 | M3 拆测试：`swift test`（包，不启动 app）、app `build-for-testing` | 包 100 条过（跳过 1 条：生产配置 CPU 只在 -O 下测，和原来一样），125 秒；两边合计 205 条与拆前相同；HSTrackerTests 里的 105 条未跑（在打炉石） |
| 10-15 | M2 引擎立公开接口：包 `swift build` Debug / Release、app Debug 增量 build、`build-for-testing` | 都通过；红龙测试未跑（在打炉石） |
| 10-15 | M1 引擎包挪目录：`swift build` 单独编包、Debug clean build（独立 DerivedData，复用本机包缓存） | 都通过；红龙测试未跑（当时在打炉石，测试会启动 Debug 包） |
| 10-15 | 合上游 3.7.0：Debug clean build、全套（跳过 `LocalizationFormatTests`，负载 4.5）、Release clean build | 549 条挂 4 条：签名、反射断言（上游修好，测试已改）、红龙回放 2 条（CPU 预算抖动，单跑有全过）；Release 3.7.0 通过 |
| 10-14 | 全套，受限环境，跳过 `LocalizationFormatTests`（T8 破冰终版） | 547 条：541 过 / 5 跳过 / 1 失败（签名，自编译包预期内），536 秒 |
| 10-14 | 包体瘦身合入后 Debug 构建 + 启动 | 通过 |
| 10-13 | 全套（T7） | 499 条，只挂签名 1 条 |
| 10-07 | 全套（T5） | 482 条，只挂两条老的；红龙组 153 条 0 失败 |
| 10-06 | 全套（T4，炉石开着、负载 5.6） | 470 条，6157 秒，挂 5 条（签名 + 4 条卡时间）；同日空闲时只挂签名和本地化 |
| 09-29 | 全套（合上游 3.6.13） | 324 条 |
| 09-23 | 基线（3.6.12 原样） | 151 条，只挂签名 |

**本机性能测试**（最近一次 10-09 晚，包内 `PerfLog` 来自没合的 PR #4，数据不在仓库里）：
- 帧时间 A/B，`~/Desktop/dev/HSTracker-perf-builds/frames/`：不开 HSTracker 均 159.7 fps；官方包 137.6；我们的 Release 134.8；Debug 113.5（1% low 49.4 / 57.0 / 55.6 / 46.2）。
- 每局性能日志，`~/Library/Logs/HSTracker/perf/`，10-09 22:58 ～ 10-10 00:38 天梯 8 局：CPU 平均 21–34%、p95 52–68%；内存峰值 303–498 MB；主线程卡顿 p95 10–20 ms、最大 24–178 ms。
- 之后合进 `dev0923` 的：2.9、2.10、红龙 T6 / T7 / T8、包体瘦身（PR #3）、上游 3.7.0。

## 与上游的默认值差异

合并上游时最容易被静默还原（代码注释引用本节）：

| 键 | 上游 | 本 fork | 说明 |
|---|---|---|---|
| `show_mulligan_toast` | true | **false** | 留牌时右下角 HSReplay 引流浮窗 |
| `group_cards_by_zone` | — | true | 分区 |
| `hide_all_trackers_when_not_in_game` | 控件在 | 控件已撤，声明保留给老 defaults | 改走场景门后无读者 |
| `show_constructed_session_recap` | — | true | 局末小结 |
| `keep_power_log` | — | true | `Power.log` 不截断 |
| `tracker_motion`、`tracker_perf_*`、`overlay_perf_always_mask` | — | 诊断键，不进设置页 | — |
| `image_disk_cache_limit_mb` | — | 100（下限钳制 10） | 卡图磁盘 LRU 上限（MB），仅管 `cards`/`cardsBG`/`arts`/`heroes`，不进旧设置页 |
| `mod.red-dragon.assist` / `.revealLevel` / `.quizMode`（老键 `red_dragon_*`） | — | false / 0 / false | 红龙 mod，热切换 |

合并还要保住：`NET_VERSION = net8.0`；`MACOSX_DEPLOYMENT_TARGET = 14.0`；`Card.copy()` 补拷 `enText`；
`RealmHelper.add(mirrorDeck:)` 补存 sideboard（`507d354`，不补则新导入套牌首局 E.T.C. 为空、红龙 overlay 不出）。

## 项目细节

- Golden Oracle 导出：`TEST_RUNNER_HSTRACKER_ORACLE_EXPORT=1 TEST_RUNNER_HSTRACKER_ORACLE_OUT=<不存在的目录>` 加在受限 `xcodebuild … -only-testing:HSTrackerTests/GoldenOracleExportTests test` 前（可选 `TEST_RUNNER_HSTRACKER_ORACLE_ONLY=<逗号分隔的 slug 片段>` 试跑、`TEST_RUNNER_TZ=UTC TEST_RUNNER_HSTRACKER_ORACLE_EXPECT_TZ=UTC` 换时区）；输入清单 `HSTrackerTests/Fixtures/oracle-inputs.json`，GM7 原始日志在 `/Volumes/GM7/hstracker-corpus/raw/`。先写 `<目录>.tmp`，manifest 最后写再改名。离线回放没有 Mirror，`MatchInfo` 由日志 `PlayerID=…, PlayerName=…` 补（不补则对局永远停在第 0 回合）。

- Release 包：`open ~/Library/Developer/Xcode/DerivedData/HSTracker-batppbchpubuefehmmfbulefeevu/Build/Products/Release/HSTracker.app`（10-15 起本机只留这一个包，Debug 包已清；要 Debug 包时增量 build，交测前看 `Contents/MacOS/HSTracker.debug.dylib` 的时间 ≥ HEAD 提交时间）。
- 回旧线：`git checkout dev`（只在本机；origin 上的 `dev` 11-21 已删，没有异地备份）。
- 卡死排查：系统会在 `/Library/Logs/DiagnosticReports/HSTracker_*.cpu_resource.diag` 留 CPU 超限报告（Debug 包带符号，直接看主线程最重的栈）；`hstracker.log` 里 `LogReaderManager.stop` 前面没有 `Stop Tracking` 的，是回溯重放。
- HearthMirror 闭源，只能从 `libs.hearthsim.net/hstracker/<sha>/` 拿，合上游前先 `curl -I` 一下新 pin；Download 阶段失败会先 `rm -rf` 缓存，重跑前别慌。
- 探针 `HSTRACKER_LATENCY_PROBE=1`（Release 包读 `~/Library/Logs/HSTracker/hstracker.log`）；掉帧分析 `docs/tasks/tools/frame_gaps.py`，跨录像对比加 `--busy`。
- 环境：`brew install wget`（两个 build phase 依赖）；`Config.xcconfig` 本地签名（个人 Apple Development 证书，Team `DY725KK25V`）+ `skip-worktree`，换机器重做；SwiftLint 故意不装；git 身份 repo-local。
- SwiftPM 在受限环境拉不到 github.com 时，临时加 `GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=http.https://github.com.proxy GIT_CONFIG_VALUE_0=<原 https_proxy>`。
- 沙箱首次跑测试会因 swiftpm 缓存无权失败，本机权限重跑；`DatabaseTests` 断言英文用 `card.enText`。测试宿主启动偶发崩一次后自动重启，退出码 65 但条数全过，以条数为准。
- Release 包只写 `~/Library/Logs/HSTracker/hstracker.log`；首次从 `Build/Products/Release` 启动被 AppMover 模态框挡住，点 Don't Move。排查渲染前确认包内有 `Contents/Resources/CardDefs.bin`、`Contents/Resources/Managed/`。
- build phase 的 inputs 必须覆盖真正读的东西；`Embed Mono` 整拷 `net8.0` 目录；vendored 安装阶段保留 staging → 校验 → `cp`；代理 `127.0.0.1:7890` 探到才设；`grep -c 新文件.swift project.pbxproj` 应为 3~4。
- `-configuration Release` 下测试 target 编不过（`HSTracker-Test-Bridging-Header.h:13` 找不到 HockeySDK）。
- 红龙引擎测试：`cd Packages/RedDragonCore && swift test`（同样去掉代理环境变量、`PATH=/usr/bin:/bin:/usr/sbin:/sbin`），不启动 app、不读卡库；要 HSTracker 在场的红龙测试仍在 HSTrackerTests。
- mod：app 侧只在 `HSTracker/Mods/` 接 ModKit（上游改宿主类型时只改这层）；`~/Library/Application Support/HSTracker/Mods/` 里的动态库由 ModHost 加载，启动时按住 ⇧ 进安全模式；设置窗「Mod」页的开关下次启动生效；跑测试时不扫 Mods 目录（测试宿主退出不走 `applicationWillTerminate`，会被当成崩溃）。红龙测试的设置用单独的 UserDefaults 域（`RedDragonTestSupport.swift`）。红龙 mod：`Mods/RedDragon/build.sh --install`（受限环境，装到 Mods 目录；Release 3.7.0 不读这个目录），改了 mod 源码要重装再重启 HSTracker。
- 红龙解耦 / mod 化评估（10-15，只评估，没动代码）：`docs/research/red-dragon-mod-eval.md`。结论是让 HSTracker 支持 mod、红龙做成第一个 mod，分三阶段，第一阶段是仓库内解耦。
- 上游私有化后的独立维护 spec（11-21，只规划，没动代码）：`docs/tasks/maintenance-2026-11/spec.md`，拆成 8 个包，放在同目录 `packages/` 下，按 spec 第 4 节的顺序做。
- 上游断供后的本地 git（包 0，不进提交）：删掉 `remote.upstream.gh-resolved`、`gh repo set-default ffkiyo7/HSTracker`，`upstream` remote 保留；本地 `master` 快进到 `3.7.1`（`782c881c`），不推送，origin 上的 `master` 不动。
- 游戏内掉帧复核、重写架构与后端选型评估（12-04，只评估，没动代码）：`docs/research/perf-and-rewrite-eval-2026-12.md`（初版）、`docs/research/perf-and-rewrite-eval-2026-12-v2.md`（事实核对与实测 v2）、`docs/research/perf-and-rewrite-eval-2026-12-review.md`（第 5–6 节架构评审与 Agent 开发前提下的选型建议）。
- 关联卡浏览面板（P0 包 2）改 3 列 `LazyVGrid` 后，卡数不是 3 的倍数时末行左对齐（旧版 `VStack`+`HStack` 末行居中）；与 HDT `WrapPanel` 从左到右流式排列一致，有意保留。
- `ImageUtils.clearCache()`（菜单 Delete cached images）P0 包 2 起改为在 `DiskCacheTrimmer` 的 `.utility` 串行队列上异步清目录，调用立即返回；内存 LRU 仍同步清，清理期间在飞的下载可能把个别文件写回。
- 炉石日志归档（P0 包 3）按「同卷 APFS 时 `FileManager.copyItem` 走 clonefile、几乎瞬时」设计：本机 `hearthstone_log_path` 是 `/Volumes/GM7/Applications/Hearthstone`，与 `/Volumes/GM7/hstracker-corpus/raw/` 同卷。炉石若改装回内置盘，每局局末整份重拷 `Power.log` 会变成跨卷字节拷贝，需改成增量追加。

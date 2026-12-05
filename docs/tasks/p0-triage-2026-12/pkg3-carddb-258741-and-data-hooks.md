# P0 止血包 3：卡库升至 `258741`、后台悬停校准日志与炉石日志安全归档

> 覆盖 `docs/rewrite/blueprint.md` 第九节第三步 P0 项 #5、#6。遵循 `AGENTS.md`（受限 `xcodebuild` 环境、不改 `HSTracker/Resources/`、不改 `project.pbxproj`）；提交采用 Conventional Commits、**不带 `Co-Authored-By:` 署名行**，完成后更新 `docs/rewrite/status.md` 与 `docs/PLAN.md`。

## 做法

### 1. 卡库版本升至国服当前客户端 build `258741`

1. 改版本号前先经本机代理验证上游 tag 存在：`https_proxy=http://127.0.0.1:7890 curl -sfI https://github.com/HearthSim/hsdata/raw/258741/CardDefs.xml`。
2. 修改 `HSTracker/cards-version.txt`：`255790` → `258741`（单行无多余空白）。
3. 在受限环境执行增量 Debug build（Build Phase 自带 `127.0.0.1:7890` 探活代理逻辑，自动下载 `CardDefs.xml` / `CardDefs.Bacon.xml` / `CardDefs.Lettuce.xml` 至 `downloaded-frameworks/cards/258741/` 并编译生成新版 `Contents/Resources/CardDefs.bin`）。
4. 对比 `downloaded-frameworks/cards/255790/CardDefs.xml` 与 `258741/CardDefs.xml` 的差异，选出 ≥ 1 张 258741 新增或字段改动的卡牌，在 `HSTrackerTests/DatabaseTests.swift` 中新增断言验证 `Cards.any(byId:)` 能查到且属性符合 258741；记录新旧 `CardDefs.bin` 的 `shasum` 与字节数变化。
5. 跑 `DatabaseTests`、`BattlegroundsDbTests`、`BattlegroundsDbMinionPoolTests`、`CardExtraInfoTests`、`AssembledHalvesTests`、`HdtPortTests` 确认无卡库变动导致的断言回归；如未触碰 `.xcstrings` 则不改本地化文件，若确需补新系列词条则严格按 `AGENTS.md` 过 `check_xcstrings.py`。

### 2. 后台静默悬停校准日志（为重写阶段 4 几何兜底采集正负样本）

1. **位置与主线程零阻塞设计**：
   - 将 `HoverCalibrationLogger` 实现放在已有 fork 文件 `HSTracker/Fork/Settings+Fork.swift`（或 `HSTracker/Logging/CoreManager.swift` 末尾，不新建 `.swift` 文件、不动 `project.pbxproj`），支持注入 `baseURL` 与 `requireExternalVolume` 开关以便单测。
   - 在 `Game.swift` 暴露只读缓存属性 `var cachedIsSpectator: Bool { _spectator ?? false }`（**严禁在主线程调用会同步触发 Mirror 的 `spectator` getter**）。
   - 在 `Game.swift:onBigCardChange(_ state: BigCardArgs)`（第 5556 行 `DispatchQueue.main.async` 块内）调用记录器：
     - **记录进入/切换与离开边界事件**：仅在 `self.isTraditionalHearthstoneMatch && !self.cachedIsSpectator` 时采样；当 `!state.cardId.isEmpty` 记 `event: "enter"`（更新前一次状态），当 `state.cardId.isEmpty` 且前一次非空时记 `event: "leave"` 并附前一次的 `cardId / side / isHand / zonePosition / zoneSize`（几何拟合依赖边界样本）。
     - **主线程仅做 O(1) 轻量取值**（绝不检查外置盘挂载、绝不遍历 `player.board`、不调用遍历全实体的 `isMulliganDone()`）：读取 `NSEvent.mouseLocation`、`SizeHelper.hearthstoneWindow.frame`、`SizeHelper.hearthstoneWindow.isFullscreen()`、`NSScreen` 的 `frame` 与 `backingScaleFactor`、`isGameInForeground`、`(gameEntity?[.step] ?? 0)`（及派生 `isMulliganDone = step >= Step.main_ready.rawValue`）、`buildNumber`、`gameId`、`state` 字段，以及已发布 VM 的场面槽位计数（`boardOverlay.playerMinions.filter(\.isShown).count` / `opponentMinions...` 或 `state.zoneSize`），立即投递至 `.utility` 后台串行队列。
2. **外置盘安全挂载校验与 JSONL 落盘**：
   - 在 `.utility` 队列内先校验 `/Volumes/GM7` 是真实独立挂载卷（检查 `URL(fileURLWithPath: "/Volumes/GM7").resourceValues(forKeys: [.volumeURLKey]).volumeURL == URL(fileURLWithPath: "/Volumes/GM7")`）且 `/Volumes/GM7/hstracker-corpus` 已存在；未挂载时静默丢弃、绝不在内置盘创建 `/Volumes/GM7` 目录、绝不报错刷屏。
   - 按 **UTC 月份**写入 `/Volumes/GM7/hstracker-corpus/hover-calibration/YYYY-MM.jsonl`（与 `ts` UTC 口径一致）。
   - 单行 JSONL 字段：`schemaVersion`（`1`）、`ts`（ISO8601 UTC）、`event`（`"enter"` / `"leave"`）、`gameId`、`build`、`isFullscreen`、`isGameInForeground`、`isMulliganDone`、`windowFrame`（`{x,y,w,h}`）、`windowFrameSource`（`"ax_cached"`）、`screenFrame`（`{x,y,w,h}`）、`backingScaleFactor`、`cursorScreen`（`{x,y}`）、`normX`、`normY`（`normX = (cursor.x - frame.minX) / frame.width`，`normY = (frame.maxY - cursor.y) / frame.height`）、`cardId`、`side`、`isHand`、`zonePosition`、`zoneSize`、`playerBoardCount`、`opponentBoardCount`（`leave` 事件额外保留 `prevCardId` / `prevSide` / `prevIsHand` / `prevZonePosition` / `prevZoneSize`）。

### 3. 炉石日志安全增量归档钩子（覆盖截断/删除前同步保护 + 局末 + 启动补扫）

1. **归档器实现**（`HearthstoneLogArchiver`，放在 `HSTracker/Logging/CoreManager.swift`，不动 `project.pbxproj`，支持注入 `destinationRoot` 与 `requireExternalVolume` 供单测）：
   - 归档目标：`/Volumes/GM7/hstracker-corpus/raw/<sessionDirName>/`，仅归档蓝图 §3.2 所需的 4 个核心日志：`Power.log`、`Decks.log`、`LoadingScreen.log`、`GameNetLogger.log`。
   - **安全挂载门控**：通过 `URLResourceKey.volumeURLKey` 确认 `/Volumes/GM7` 为真实独立挂载卷且 `/Volumes/GM7/hstracker-corpus` 已存在；否则静默返回，绝不往内置盘建目录。
   - **单一后台串行队列保护**（提供 `archiveSessionSync(logPath:)` 与 `archiveSessionAsync(logPath:)` 两个入口，内部统一经同一串行队列，避免多线程并发写同一目标文件）：
     - 先清理目标会话目录下任何残留的 `*.tmp` 文件；
     - 对上述 4 个文件中已存在的逐一检查：
       - 若目标不存在，或 `srcSize > dstSize`，或 `srcSize == dstSize && srcMtime != dstMtime`：先拷贝到同目录 `.tmp`（在 GM7 同卷 APFS 上 `FileManager.copyItem` 走 clonefile 几乎瞬时完成，且保留源 `contentModificationDate`），再通过 `FileManager.replaceItemAt(..., options: .usingNewMetadataOnly)` 或 `removeItem` + `moveItem` 原子替换目标文件（确保目标保留源文件 mtime）；
       - 若 `srcSize == dstSize && srcMtime == dstMtime`：跳过；
       - 若 `srcSize < dstSize`（说明日志已被截断变小）：**严禁覆盖已归档的更大主文件**；若 `srcSize > 0`，按同样的只增不减规则写入固定命名 **`<stem>.post-truncate.log`**（避免无限生成带时间戳的新文件），并记一行 `logger.debug`。
   - 所有异常仅 `logger.debug` / `logger.warning`，绝不弹窗或中断读取流程。
2. **四个完整触发点（杜绝截断/删除竞态与关机漏收）**：
   - **破坏点 1 — `LogReader.init` 删文件前**（`HSTracker/Logging/LogReader.swift:32-42`）：仅在真正进入 `if fileManager.fileExists(atPath: self.path) && !FileUtils.isFileOpen(byHearthstone: self.path) && removeLogfile` 分支且 `logPath` 非空时，在 `removeItem(atPath: self.path)` 之前**同步调用** `HearthstoneLogArchiver.shared.archiveSessionSync(logPath: logPath)`（虽然在主线程调用，但同 GM7 APFS 卷 clonefile 仅数毫秒且只在需要删旧日志时触发）；
   - **破坏点 2 — `LogReader` 读循环结束截断前**（`HSTracker/Logging/LogReader.swift:173-183`）：在 `truncate(atOffset: 0)` 之前（位于 reader 自身后台线程，绝不阻塞主线程）**同步调用** `HearthstoneLogArchiver.shared.archiveSessionSync(logPath: ...)`；
   - **局末实时落盘**：`CoreManager.handleGameEnd()`（`CoreManager.swift:472`）调用 `archiveSessionAsync(logPath: logReaderManager.logPath)`；
   - **启动补扫**：`CoreManager.start()` 在后台异步扫描 `<Settings.hearthstonePath>/Logs/Hearthstone_*` 下现有会话目录并按同样只增规则归档（补齐 HSTracker 未开启或崩溃期间的会话，顺带保住炉石自身轮换前的 `Decks.log` 与 `GameNetLogger.log`）。

### 4. 单元测试（写入轻量现有测试文件，不改 `project.pbxproj`）

- 卡库 258741 断言写入 `HSTrackerTests/DatabaseTests.swift`；
- 悬停校准与日志归档测试写入轻量类 **`HSTrackerTests/LogReaderTests.swift`**（绝不放进跑 210s 的 `LogFallbackTests`）：
  1. **悬停校准记录器测试**（注入临时目录、`requireExternalVolume: false`）：验证 `enter` 与 `leave` 均产出合法 JSONL，验证 `normX/normY`（左上 `(0,0)`、右下 `(1,1)`）、`leave` 带 `prev*` 字段；验证目标根目录不存在时不创建目录且静默跳过。
  2. **日志归档器测试**（注入临时源/目标目录、`requireExternalVolume: false`）：
     - 首次归档拷贝 4 个核心日志，清理历史 `.tmp`；
     - 相同 size + mtime 第二次归档跳过；
     - 源文件追加变大后更新主文件；
     - 源文件被截断变小后：**主文件保持原大文件内容不被覆盖**，且写入固定名 `<stem>.post-truncate.log`；截断后再次追加仍覆盖同一个 `.post-truncate.log` 而非新建多份文件；
     - 模拟 `LogReader` 同步归档后立即 `truncate` / `removeItem`，验证归档目录完整保留截断/删除前内容。

## 验收标准

1. **卡库升级与构建通过**：
   - `HSTracker/cards-version.txt` 为 `258741`；`downloaded-frameworks/cards/258741/` 三个 XML 齐全且无 `.partial`；
   - 受限环境 Debug 与 Release 增量 `build` 均 `** BUILD SUCCEEDED **`，`project.pbxproj` 无变更；
   - 记录产物 `Contents/Resources/CardDefs.bin` 的 `shasum` 与体积（对比 `255790`），且 `DatabaseTests` 中针对 258741 新增/改动卡的断言通过。
2. **自动化测试通过**：
   - `DatabaseTests`、`BattlegroundsDbTests`、`BattlegroundsDbMinionPoolTests`、`CardExtraInfoTests`、`AssembledHalvesTests`、`HdtPortTests`、`LogReaderTests` 100% 通过；
   - 全套 `HSTrackerTests`（跳过 `LocalizationFormatTests`）除既有自编译签名 1 条外，0 新增失败。
3. **实机验证（Release 包，1 局构筑对局）**：
   - 悬停手牌/随从再移开，`/Volumes/GM7/hstracker-corpus/hover-calibration/YYYY-MM.jsonl` 自动追加合法 `enter` 与 `leave` JSONL 行，`normX/normY` 落在 `[0, 1]` 合理区间；
   - 对局结束及退出炉石后，`/Volumes/GM7/hstracker-corpus/raw/<当前会话目录>/` 自动包含完整 `Power.log`、`Decks.log`、`LoadingScreen.log`、`GameNetLogger.log`，且重启/截断后已归档大文件未被清空或覆盖；
   - 无卡顿、无弹窗；GM7 卸载时静默跳过且不往内置盘写文件。
4. **文档更新**：同步更新 `docs/rewrite/status.md` 与 `docs/PLAN.md` 提交/构建测试记录。

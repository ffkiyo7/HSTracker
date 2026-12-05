# P0 止血包 1：空遮罩摘除全屏 `.mask`、战棋 Watcher 门控与低风险热路径补丁

> 覆盖 `docs/rewrite/blueprint.md` 第九节第三步 P0 项 #2、#3、#4。遵循 `AGENTS.md`（受限 `xcodebuild` 环境、不改 `project.pbxproj`、不改 `HSTracker/Resources/`）；提交采用 Conventional Commits、**不带 `Co-Authored-By:` 署名行**（按 2026-12-05 用户拍板），完成后更新 `docs/rewrite/status.md` 与 `docs/PLAN.md`。

## 做法

### 1. `maskedRects` 为空时不挂载全屏 `.mask`（附 A/B 诊断开关）

1. **新增诊断键**（`HSTracker/Fork/Settings+Tracker.swift`）：
   - 按 `tracker_perf_*` 既有格式新增 `static let overlay_perf_always_mask = "overlay_perf_always_mask"` 与 `@UserDefault(key: Settings.overlay_perf_always_mask, defaultValue: false) static var overlayAlwaysMask: Bool`（不进设置页，注释注明区别于旧 `dev` 线的 `overlay_perf_mode`）。
   - 为支持单测在同一进程内测开/关两档，`RootOverlayWindow` 与 `RootOverlayView` 接受注入参数 `alwaysMask: Bool = Settings.overlayAlwaysMask`（运行期按注入值决定，避免只读全局 `static`）。
2. **写入到显示的 `main.async` 逐跳链路（改前核对）**：
   - `BigCardWatcher` 队列 → `Game.onBigCardChange` 单次 `DispatchQueue.main.async`（`Game.swift:5557`）→ `setCardOpacityMask` `batchUpdate` → `OverlayOpacityMask.createOpacityMask()` → `@Published maskedRects` willSet → `RootOverlayWindow` Combine sink（同步在主线程，**不加 `.receive(on: DispatchQueue.main)`**）→ 更新容器 `layer.mask`。
   - `BaconWatcher` 队列 → `Game.setFriendListOpacityMask` / `setGameMenuOpacityMask` → `onMainOverlay`（非主线程时单次 `main.async`）→ 同上。
   - `DiscoverStateWatcher` / `AssembleStateWatcher` / `MulliganTooltipWatcher`（战棋）→ 各自 `Game` 回调单次 `main.async`（`Arena` 走 `Task { @MainActor }` 去抖）→ 同上。
   - 全链路同一 main block 提交，零 `main.sync`。
3. **视图层级与不翻转 SwiftUI 视图身份**（`HSTracker/UIs/Overlay/Root/RootOverlayView.swift`、`HSTracker/UIs/Overlay/Root/RootOverlayWindow.swift`）：
   - 严禁在 `RootOverlayView` 外层用 `if / else` 切换 `.mask(...)`。
   - **`RootOverlayOpacityMaskDebugView` 留在 `RootOverlayView` 内不搬走**（`debugShowRegions == true` 时 `layer.mask` 本就为 `nil`，描边不会被挖空）。
   - 仅将 `RootOverlayView.swift:650-659` 的 `BattlegroundsDiscoveryGuideTriggerView` 抽到同一文件 `RootOverlayView.swift` 中的 `RootOverlayUnmaskedView`（不新建 `.swift` 文件、不动 `project.pbxproj`）：
     - 完整复刻外层 `GeometryReader`、`RootOverlayView.isUsableCanvas(geometry.size)`、`.coordinateSpace(name: "rootOverlayCanvas")` 与同样的 `frame(width: canvasWidth, height: 1080) / scaleEffect(scale, anchor: .center) / position(...)` 变换；
     - `HoverRegionPreferenceKey` 上报写入 `RootOverlayViewModel` 独立属性 `discoveryGuideHoverRegions`（加同值守卫，避免触动主画布重算），在 `RootOverlayWindow.updateFilterRegionHover` 合并 `viewModel.hoverRegions` 与 `viewModel.discoveryGuideHoverRegions` 查询。
   - `RootOverlayView.swift:639`：仅当注入参数 `alwaysMask == true` 时挂载旧 SwiftUI `.mask(RootOverlayOpacityMaskView(mask: viewModel.opacityMask, size: geometry.size))`（完整复现旧版 `.compositingGroup()` 路径供 A/B 对照）；默认 `alwaysMask == false` 时不挂 SwiftUI `.mask`。
   - `RootOverlayWindow.swift` 窗口内容层级：
     - `window?.contentView` 为透明根容器 `rootContainer: NSView`（自定义子类在 `layout()` 与 `viewDidChangeBackingProperties()` 回调同步遮罩 bounds 与 `contentsScale`）；
     - 底层：`maskedContainer: NSView`（普通非翻转 `NSView`，`wantsLayer = true`，满铺 `rootContainer`，autoresizing `[.width, .height]`），内部满铺 `hostingView`（`RootOverlayView`，设 `hostingView.sizingOptions = []`，autoresizing `[.width, .height]`）；
     - 顶层：`unmaskedHostingView: PassthroughHostingView<RootOverlayUnmaskedView>`（`NSHostingView` 子类，**`override func hitTest(_ point: NSPoint) -> NSView? { nil }`**，防止拦截底层主画布点击/拖动，设 `sizingOptions = []`，满铺 `rootContainer`，autoresizing `[.width, .height]`）。
4. **纯几何真减法 `CAShapeLayer` 按需挂在 `maskedContainer.layer?.mask`**（`HSTracker/UIs/Overlay/Root/OverlayOpacityMask.swift`、`HSTracker/UIs/Overlay/Root/RootOverlayWindow.swift`）：
   - 在 `OverlayOpacityMask` 新增纯函数：
     - `static func subtractRects(canvas: CGRect, cuts: [CGRect], minStrip: CGFloat = 0.5, scale: CGFloat = 1.0) -> [CGRect]`：先过滤非有限值、按 `max(w, 0)` / `max(h, 0)` 规范化并与 `canvas` 求交裁剪、按 `scale` 对齐设备像素（切口**向外**取整：`floor` 起点、`ceil` 终点，避免游戏内容压在半覆盖像素下）；从 `[canvas]` 出发，逐个切口将相交矩形拆分为最多 4 个互不相交子矩形并丢弃 `< minStrip` 细条，输出两两不相交的保留矩形（重叠切口严格真减法，零位图分配；整画布被覆盖时返回空数组，对应整层隐藏）。
     - `static func maskPath(normalizedCuts: [CGRect], bounds: CGRect, scale: CGFloat = 1.0) -> CGPath`：将归一化切口（`0..1`，y 向下）换算至非翻转 `maskedContainer` 坐标 `y = bounds.height - (rect.minY + rect.height) * bounds.height`，调用 `subtractRects` 并合并为单一 `CGPath`。
   - `RootOverlayWindow` 订阅 `viewModel.opacityMask.$maskedRects`（**直接使用 sink 收到的参数 `[CGRect]`，绝不读 `viewModel.opacityMask.maskedRects` 旧值**）及 `rootContainer.layout()` 同步更新 `maskedContainer.layer?.mask`：
     - 若 `alwaysMask == true` 或 `rects.isEmpty` 或 `OverlayOpacityMask.debugShowRegions`：`maskedContainer.layer?.mask = nil`；
     - 否则：在 `CATransaction`（`setDisableActions(true)`）内更新复用的 `CAShapeLayer`（`frame = maskedContainer.bounds`，`contentsScale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0`，`path = OverlayOpacityMask.maskPath(...)`），赋给 `maskedContainer.layer?.mask`。
   - 同步记录遮罩挂载累计时长与对局总时长（在 `layer.mask` 由 `nil ↔ non-nil` 切换时记时间戳），在局末或日志中输出一条 `logger.debug` 便于验收读出 mask duty cycle。

### 2. 战棋专属 Watcher 门控与离局状态清理

1. **离局补停 `playZoneWatcher`**（`HSTracker/Logging/SceneHandler.swift:78-90`）：
   - 在 `from == .gameplay` 分支补上 `Watchers.playZoneWatcher.stop()`。
2. **构筑对局不启动 3 个战棋专属 Watcher**（`HSTracker/Logging/SceneHandler.swift:123-133`、`HSTracker/Logging/Game.swift`）：
   - `SceneHandler.onSceneTransitionComplete` 的 `to == .gameplay` 分支：仅当 `from == .bacon` 时启动 `choicesWatcher`、`specialShopChoicesStateWatcher`、`mulliganTooltipWatcher`；其余入口不启动。
   - 在 `Game.swift` 的三处战棋确认点补调用上述 3 个 watcher 的 `.run()`（`Watcher.run()` 幂等）：`gameStart`（`if isBattlegroundsMatch()`）、`handleGameReconnect`（`if self.isBattlegroundsMatch()`）以及 `cacheGameType()` 读到战棋类型的成功分支（写回前加 `guard !isInMenu`，启动 watcher 前额外加 `SceneHandler.scene == .gameplay` 门控，防止菜单期迟到重试误启）。
   - 在 `Watcher.run()` / `stop()` 状态实际切换时各打一行 `logger.debug("[watcher] \(Self.self) start/stop")` 以便实机日志验证。
3. **`inMenu()` 清理残留对局类型与模式**（`HSTracker/Logging/Game.swift:2289-2309`）：
   - 在 `inMenu()` 内重置 `_currentGameType = .gt_unknown`、`_gameTypeDuosCorrectionCheckCompleted = false`、`_currentGameMode = .none`（与 `reset()` 对齐），并保留/补充 debug 日志。（已知边界：若菜单期仍有极罕见迟到的 `cacheGameType` 异步重试回调，后续可在 `cacheGameType` 写回前补 `guard !isInMenu` 防止回写。）

### 3. 三处零风险热路径小补丁

1. **`Watcher.watch()` 循环体包 `autoreleasepool`**（`HSTracker/HearthWatcher/Watcher.swift:93-102`）：
   - 将 `tick()` 包进 `if autoreleasepool(invoking: { tick() })`，`setup()` / `cleanup()` 保持原位。
2. **菜单路径 15 个 `@Published` 加同值守卫**（`HSTracker/Logging/Game.swift:939-957`、`HSTracker/UIs/Overlay/Board/BoardOverlayViewModel.swift:85-114`）：
   - `Game.updateBoardOverlay()`：仅当 `board.isShown != targetShown` 时赋值；
   - `BoardOverlayViewModel.update(...)`：`isMercenariesMatch`、`isMainAction`、`mercsToNominate`、`handCount` 四个 `@Published` 仅在值变化时赋值；
   - `BoardOverlayViewModel.clearAbilities()`：仅当 `!minion.abilities.isEmpty` 时赋 `[]`。
3. **AX `reload()` 恢复上游 ~2.5s 节奏，不拖慢 `updateBoardOverlay()`**（`HSTracker/Logging/Game.swift:42, 1771-1786`）：
   - 保持 `housekeepingInterval = 0.25`（保障 `updateBoardOverlay()` 与菜单/开局切状态响应不退化）；
   - 新增计数器（如 `housekeepingTick = 0`，`axReloadStride = 10`，即 `0.25s × 10 = 2.5s`）：第 0 拍立即执行 `SizeHelper.hearthstoneWindow.reload()`，之后每满 10 拍执行一次，将同步跨进程 AX 窗口读取恢复至上游 ~2.5s 间隔（减少 90% 同步 IPC）。

### 4. 单元测试（写入现有测试文件，不改 `project.pbxproj`）

- 归入 `HSTrackerTests/OverlayCanvasGeometryTests.swift`（及/或 `TrackerMetricsTests.swift`）：
  1. **几何真减法与坐标方向测试**：覆盖空切口、单切口、两个重叠切口、边相接、包含关系、整画布被覆盖（返回空）、≥ 10 个随机重叠切口；用 `CGPath.contains(_:using: .winding)` 验证切口内（含重叠区）为 `false`、切口外为 `true`、归一化顶部切口（`minY = 0.0`）挖掉非翻转画布的顶部而非底部。
  2. **遮罩生命周期与注入开关测试**：`maskedRects` 空 → `maskedContainer.layer?.mask == nil`；加切口 → `!= nil` 且 `contentsScale` 匹配；清空 → `== nil`；`debugShowRegions = true` → `== nil`；注入 `alwaysMask: true` → `maskedContainer.layer?.mask == nil`（走 SwiftUI 旧路径）。
  3. **视图身份不翻转测试**：在主画布内挂载探针子视图记录 `onAppear` / `@State` 次数，验证切口「空 → 非空 → 空」切换后计数仍为 1。
  4. **点击穿透与顶层 Hover 测试**：验证 `rootContainer.hitTest(交互区内一点)` 命中 `hostingView` 后代而非 `unmaskedHostingView`；验证 `BattlegroundsDiscoveryGuideTriggerView` 上报的 `HoverRegion` 到达 `RootOverlayViewModel` 且坐标落在画布空间内。
  5. **Watcher 门控与 `inMenu()` 测试**：从 `.tournament` 进 `.gameplay` 时 3 个战棋 watcher `isWatching == false`，从 `.bacon` 进时为 `true`，离局后 `playZoneWatcher.isWatching == false`（`tearDown` 调 `Watchers.stop()`）；设 `isInMenu = false` 后调 `inMenu()` 验证 `_currentGameType == .gt_unknown` 且 `_currentGameMode == .none`。
  6. **`BoardOverlayViewModel` 同值守卫测试**：订阅各 `BoardMinionOverlayViewModel.objectWillChange` 验证连续 `clearAbilities()` 0 额外发射；绕过/跨过 50ms 节流后连续相同状态调用 `update()` 验证 0 额外发射。

## 验收标准

1. **编译通过**：受限环境（`AGENTS.md`）Debug 与 Release 增量 `build` 均 `** BUILD SUCCEEDED **`，改动文件 0 新增 warning，`project.pbxproj` 无变更。
2. **自动化测试通过**：新增及所在测试类 100% 通过；全套 `HSTrackerTests`（跳过 `LocalizationFormatTests`）除既有自编译签名 1 条（`OfficialBuildTests`）外，0 新增失败。
3. **实机功能与交互验收（Release 包，4K 165Hz 全屏构筑对局）**：
   - 悬停游戏内大卡、发现选项、打开好友列表/ESC 菜单时对应区域准确挖空（可开一次 `debugShowRegions` 截图核对切口对齐），移开/关闭后遮罩立即摘除；
   - 解锁拖动、卡条交互按钮、对手卡组链接、mod 按钮均可正常点击与拖动，无吞事件；
   - 炉石窗口移动或切全屏后 ≤ 2.5s 浮层归位，进入对局后 board 悬停槽正常；
   - 查看 `~/Library/Logs/HSTracker/hstracker.log`：构筑对局期间 3 个战棋 watcher 0 启动日志；回主菜单/收藏页后出现 `PlayZoneWatcher stop` 及 `inMenu` 日志。
4. **实机性能实测记录（Release 包，同日同环境完整双边牌库天梯构筑）**：
   - 采集「不开记牌器」「新包 `always_mask=0`」「新包 `always_mask=1`」各 ≥ 3 局，用 `scripts/overlay-probe/ca_frametime.py` 汇报 avg fps、1% low 中位数、missed/s 与日志输出的 mask duty cycle（客观记录实测收益，不预写无实测支撑的固定增益假设；若 `always_mask=0` 相对 `always_mask=1` 的 missed/s 未下降或反而劣化，则视为失败排查）；
   - 悬停大卡结束 10 秒后用 `footprint` 采样，验证 `IOSurface` region 数量回落至对局无悬停基线的 `≤ 110%`（无残留膨胀）。
5. **文档更新**：同步更新 `docs/rewrite/status.md` 与 `docs/PLAN.md` 提交/构建测试记录。

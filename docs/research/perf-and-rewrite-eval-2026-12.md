# 评估：游戏内掉帧排查与重写 / 换语言方案（2026-12-04）

> 背景：约一周前将炉石传说客户端移至外置固态硬盘 `/Volumes/GM7` 后，使用本 fork 记牌器（Debug / Release 包均有，Release 平均帧略好）时出现平均帧下滑、1% low 明显恶化，且**在没有对局 Overlay 的收藏页组牌也会卡顿**；单独启动炉石不开记牌器时帧数明显好转。
> 同时上游 HSTracker 自 3.7.2 起闭源，本 fork（分支 `dev0923`，基座上游 3.7.1，head `a287bb0d`）今后独立维护且**只服务构筑模式与红龙贼**（见 `docs/tasks/maintenance-2026-11/spec.md`）。
> **本文记录本机实测证据、工程内全部性能问题清单与换语言 / 重写方案评估，供后续复核与跨 Agent 评审，未改动任何业务代码。**

---

## 一、本机环境与实测证据

### 1. 硬件与软件基线（实测）
- **主机**：`Mac16,10`（Mac mini M4，10 核 CPU，**16 GB 统一内存**，macOS 27.3 `26C5035r`），4K 165Hz 显示环境。
- **外设**：`ATK 8K Dongle Light Version`（高回报率鼠标，USB 2.0 480 Mb/s）。
- **外置盘 `/Volumes/GM7`**：
  - 硬盘盒：ASUS `ROG STRIX Arion`（`Vendor 0x0b05` / `Product 0x1932`，Realtek RTL9210 方案），直插后置口。
  - 传输协议：`IOUSBMassStorageUASDriver`（UASP），协商速率 **10 Gb/s**（`AppleT8132USBXHCI`）。
  - 文件系统：**APFS**（未加密、`noowners`，剩余 897.2 GB / 1.0 TB，SMART `Verified`）。
  - **Spotlight 状态**：`mdutil -s /Volumes/GM7` 返回 **`Indexing enabled.`**；12-04 每日磁盘写入报告里 `mds_stores` 排第 12。
- **炉石客户端**：`/Volumes/GM7/Applications/Hearthstone/Hearthstone.app`，通用二进制以原生 **`arm64`** 运行（非 Rosetta）；12-03 刚更新至 `37.2.258741`（同期闭源 `HearthMirror` 读回卡组变为 0 张）。炉石自身 `cpu_resource.diag` 显示内存 ~2.78 GB，3 分钟 `Pageins` 仅 20–53 页。
- **HSTracker 当前关键配置**（`defaults read net.hearthsim.hstracker`）：
  - `hearthstone_log_path = "/Volumes/GM7/Applications/Hearthstone"`（已正确更新）
  - `show_board_entry_order = 1`、`show_timer = 1`、`tracker_opacity = 50`、`tracker_perf_flatten_rows = 1`
  - `use_swiftui_tracker = 1`、`card_size = 2`、`mod.red-dragon.assist = 1`
  - `hsreplay_auto_synchronize_matches = 0`（OAuth token 已过期，持续报 400/401）
  - `log.config` 开启 6 个区（`Power` 带 `Verbose=true`、`Rachelle`、`Arena`、`LoadingScreen`、`Decks`、`FullScreenFX`），`client.config` 无大小上限，fork 默认 `keep_power_log = true`；12-03 晚单次会话 `Power.log` 涨到 **27 MB**（`Decks.log` 7.3 KB、`Hearthstone.log` 848 KB）。

### 2. 系统级掉帧与运行日志证据
1. **WindowServer（SkyLight）直接点名 `HSTracker`**：
   - `/Library/Logs/DiagnosticReports/DiagnosticRequest_com.apple.skylight_hitch_*.diag` 中，近一周游戏时段触发的 **4 次**显示交换卡顿（`Glitch at swap`）有 **3 次**直接标注 `"longPoleProcessName": "HSTracker"`：
     - `2026-11-30 00:15`（UTC `11-29T16:15:33Z`）— `HSTracker`
     - `2026-11-30 22:35`（UTC `11-30T14:35:39Z`）— `HSTracker`
     - `2026-12-02 00:14`（UTC `12-01T16:14:43Z`）— `Hearthstone`
     - `2026-12-04 00:49`（UTC `12-03T16:49:02Z`）— `HSTracker`
   - 注：同目录的 `HSTracker_*.cpu_resource.diag` 与 `HSTracker_2026-12-03-235447_*.spin` 核对调用栈均为 `XCTest` 测试宿主，非对局触发。
2. **内存持续攀升与无谓调用**（`~/Library/Logs/HSTracker/hstracker.log`）：
   - 12-04 凌晨连续对局约 1 小时内，`Memory Used by App` 从 `406.00 MB` → `469.28 MB` → `495.10 MB` → **`566.99 MB`**。
   - 构筑天梯对局中反复出现 `Game.availableRaces(): Battlegrounds available races: [] - from mirror []`。
   - 进出收藏页会触发 `CollectionHelper.updateCollection()`（单次 ~95–108 ms）并伴随 HSReplay `401` 报错。
3. **时间线背景**：上次本机帧数基准是 **10-09**（不开 HSTracker 159.7 fps / Release 134.8 / Debug 113.5），在那之后才合入上游 **3.7.0（10-15）**、**3.7.1（10-24）** 的全屏单画布 `RootOverlayWindow` 架构与新 watcher，且规划好的 **Perf P3 / P4 / P5**（`docs/archive/tasks/perf-p3~p5*.md`）至今未实施。

---

## 二、GM7 外置盘影响判断

- **不是对局掉帧和 1% low 崩坏的主因**：APFS + 10 Gb/s UASP + 原生 arm64 + 低缺页 + 「关记牌器帧数明显好转」+ SkyLight 点名 `HSTracker`，均指向记牌器本身是主因。
- **是收藏页组牌卡顿与偶发毛刺的真实叠加因素**：
  1. **Spotlight 索引干扰**：`/Volumes/GM7` 开启索引，游戏持续写 `Power.log`（27 MB）/ `Decks.log` 与 HSTracker 4 线程 80 次/秒轮询日志叠加，引发 `mds_stores` 争抢。
  2. **顺序 1000 MB/s ≠ 4K 随机读与唤醒延迟**：Unity 收藏页翻页/搜卡/拖牌按需加载大量小块卡图、音效、Shader AssetBundle，受 USB 桥接（RTL9210）4K QD1 延迟（约为内置 NVMe 3–5 倍）及 RTL9210 节能休眠（APST）唤醒延迟影响。
  3. **客户端变更叠加**：炉石 12-03 更新至 37.2.258741。
- **建议的 1 分钟对照实验**：
  1. 在「系统设置 → 聚焦 → 搜索隐私」排除 `/Volumes/GM7`（或仅排除 `/Volumes/GM7/Applications/Hearthstone`）。
  2. **完全退出 HSTracker** 进收藏页组牌：若立刻流畅则收藏页卡顿亦主因在记牌器；若仍卡顿则可分离出外置盘 / 37.2 客户端的基线问题。

---

## 三、当前 fork 工程内全部性能问题评估

### P0：极高影响（收藏页与对局均触发，直接破坏 1% low 与 WindowServer 合成）

#### 1. 收藏页也常驻全屏透明 `RootOverlayWindow` + 常驻全画布离屏 `.mask`（Perf P4 未落地）
- **位置**：`HSTracker/Logging/Game.swift:666-699`、`HSTracker/UIs/Overlay/Root/RootOverlayView.swift:639`、`HSTracker/UIs/Overlay/Root/OverlayOpacityMask.swift:159-177`
- **成因**：
  - `updateRootOverlay()` 只要 `isRunning && isGameInForeground` 就把全屏透明窗口置顶在炉石上方（`normalWindow + 1`），**收藏页零可见组件时也盖着整个游戏**，阻止 macOS 走全屏 Direct-to-Display 直出，迫使炉石每帧经过 WindowServer 合成。
  - 整棵 `RootOverlayView` 外永久套着 `.mask(RootOverlayOpacityMaskView)`（`.compositingGroup()` + `.blendMode(.destinationOut)`）。即使 `maskedRects` 为空，任何子视图重绘都会触发整块 4K 离屏合成（约 29 MB/次），与炉石争抢 M4 统一 GPU/内存带宽。
- **归属**：上游 3.7.0 引入；Perf P4 未落地。

#### 2. 全局 `mouseMoved` 无节流监听 + 8K 鼠标 → 收藏页动鼠标即触发 `@Published` 重绘风暴
- **位置**：`HSTracker/UIs/Overlay/Root/RootOverlayWindow.swift:72-82, 132-172`、`HSTracker/UIs/Overlay/Board/BoardMouseOverDetection.swift:47-50, 122-128`、`HSTracker/UIs/Overlay/FlavorTextView.swift:38-40`
- **成因**：
  - `RootOverlayWindow` 注册了无节流的全局 `mouseMoved` 监听（另加 150ms `fallbackTimer`），全场景（含收藏页）运行 `updateMouseThrough()`。
  - 在收藏页/菜单/留牌时 `boardHoverTargets` 为空，`boardMouseOver.update()` 必走 `clear()` → `viewModel.flavorText.hide()`。
  - `FlavorTextViewModel.hide()` **无同值守卫**，每次直接写 `@Published var isShown = false`，在 **ATK 8K** 高回报率鼠标移动时以极高频率触发 `objectWillChange`，驱动全屏带 `.mask` 的 `RootOverlayWindow` 持续向 WindowServer 提交重绘事务。
  - 同时 `updateMouseThrough()` 每次移动都会执行 8 套命中检测（分配 `Set`、两次读鼠标坐标、遍历 `CardHoverRegistry` 做 `NSView.convert` + `convertToScreen`）。
- **归属**：上游 3.7.0 引入，被高回报率鼠标急剧放大。

#### 3. 250ms housekeeping 循环：4 次跨进程同步 AX IPC + 15 个无条件 `@Published`（收藏页照跑）
- **位置**：`HSTracker/Logging/Game.swift:42, 939-957, 1771-1786`、`HSTracker/Core/SizeHelper.swift:44-158`、`HSTracker/UIs/Overlay/Board/BoardOverlayViewModel.swift:85-114`
- **成因**：
  - **fork 将 `housekeepingInterval` 从上游约 2s 缩短至 0.25s**（4 次/秒，全场景执行）。
  - 每次 tick 调用 `SizeHelper.hearthstoneWindow.reload()`，发起 `CGWindowListCopyWindowInfo` + **4 次跨进程同步 `AXUIElementCopyAttributeValue` IPC** 打入炉石主线程（165Hz 单帧仅 6ms，同步抢占游戏主线程直接伤 1% low）。
  - 每次 tick 还调用 `updateBoardOverlay()`：
    - 菜单/收藏页分支无条件写 `@Published board.isShown = false` + `board.clearAbilities()`（遍历 **14 个** `BoardMinionOverlayViewModel` 无条件写 `@Published minion.abilities = []`）→ **收藏页静止不动也每 250ms 发 15 次 `@Published`**。
    - 对局分支无条件写 `board.isShown = true` + 4 个 `@Published` 属性（Perf P5 第 3 项未落地）。
- **归属**：0.25s 周期为 fork 改动；`BoardOverlayViewModel` 无守卫发布为上游 3.7.0 引入。

#### 4. 对局内 60Hz 刷新放大：`TrackerPanelViewModel` 每帧 ~50 次无条件 `@Published` + `RootOverlayViewModel` 整树重算
- **位置**：`HSTracker/Fork/OverlayRefreshScheduler.swift:15`、`HSTracker/Logging/Game.swift:291-527`、`HSTracker/UIs/Overlay/Trackers/TrackerPanelViewModel.swift:83-161, 242-254`、`HSTracker/UIs/Overlay/Root/RootOverlayView.swift:133-144`、`HSTracker/UIs/Overlay/Root/RootOverlayViewModel.swift:191-246`、`HSTracker/Logging/Parsers/PowerGameStateParser.swift:330, 332, 711, 713, 734, 736, 774, 776`
- **成因**：
  - **fork 将刷新合并缩短至 16ms（最高 62.5Hz，上游为 500ms 轮询）**，放大了上游 3.7.0 的所有无守卫写入：
    - 每次刷新双侧 `TrackerPanelViewModel` 各自无条件写 ~25 个 `@Published`（含分区模式下未渲染的平铺列表、`contentVersion`、计数、概率、`reloadSettings()` 全部位置/缩放/透明度属性与 `isShown`），即使卡牌零变化。
    - `updateAllTrackers()` 单次派发 **17 个独立 `main.async`**，且 `turnTimer`/`secretsPanel`/`activeEffects`/`counters`/`boardAttack`/`experienceCounter` 多处无同值判断。
    - `RootOverlayViewModel` 中只供 AppKit 读取的 `interactiveRegions`、`trackerRows`、`boardHoverTargets` 仍标 `@Published` 且 `.onPreferenceChange` 无判重直接赋值（Perf P5 第 2 项未落地），导致每次刷新与 T8 行动画帧都触发整个 40+ 子视图的 `RootOverlayView.body` 重算。
    - `PowerGameStateParser.swift` 有 8 处直接调 `updatePlayerTracker()`/`updateOpponentTracker()` 绕过了 16ms 合并器。
- **归属**：fork 16ms 调度放大上游 3.7.0 缺陷。

---

### P1：高影响（跨进程内存轮询泄漏、争抢与内存持续膨胀）

#### 5. `PlayZoneWatcher` 退出对局永不停止（收藏页仍在 62.5Hz 读炉石内存）
- **位置**：`HSTracker/Logging/SceneHandler.swift:78-90, 132`、`HSTracker/HearthWatcher/PlayZoneWatcher.swift:57-97`、`HSTracker/Logging/Game.swift:2289-2309`
- **成因**：进 `.gameplay` 启动 16ms 的 `playZoneWatcher`，离开 `.gameplay` **漏调用 `playZoneWatcher.stop()`**；用户开启了 `show_board_entry_order = 1`，且 `Game.inMenu()` 不清 `_currentGameType`，打完首局后 `isTraditionalHearthstoneMatch` 保持 `true`，导致收藏页/大厅持续 62.5 次/秒调用 `MirrorHelper.getBoardState(includeFriendly: true)`。

#### 6. 6 个 16ms `HearthMirror` Watcher 并发争抢 + `Watcher` 缺 `autoreleasepool` 导致内存泄漏
- **位置**：`HSTracker/HearthWatcher/Watcher.swift:89-103`、`HSTracker/Logging/SceneHandler.swift:125-132`、`HSTracker/UIs/Battlegrounds/Session/BattlegroundsSessionViewModel.swift:317`
- **成因**：
  - 对局内同时跑 6 个 16ms + 3 个 200ms + 1 个 1s Watcher（约 385+ 次/秒串行抢占 `MirrorHelper.accessQueue` 跨进程 `mach_vm_read`）。构筑完全用不到的 `mulliganTooltipWatcher`（16ms）和 `specialShopChoicesStateWatcher`（200ms）照跑（Perf P5 第 1 项未落地）。
  - `Watcher.watch()` 死循环未包 `autoreleasepool`，每次返回 ObjC `Mirror*` 临时对象堆在线程自动释放池中无法回收（对比 `LogReader.swift:101` 有专门补丁），实测内存 1 小时从 406 MB 涨到 567 MB。
  - `BattlegroundsSessionViewModel` 在构筑中反复穿透读 `game.availableRaces`（恒返回空数组导致不缓存）。

#### 7. 启动常驻 .NET 8 / Mono 运行时（Perf P3 未落地）+ Debug 构建悬崖
- **位置**：`HSTracker/AppDelegate.swift:504-515`
- **成因**：不玩战棋仍无条件加载 Mono 8.0 + `BobsBuddy.dll` / `HearthDb.dll`（推高 16 GB 统一内存压力，系统报告显示内存压力 43–44%）。日常使用 Debug 包（`-Onone` + `HSTRACKER_LATENCY_PROBE=1` + `VERBOSE` 落盘 + 启动冒烟模拟）叠加了 Swift Debug 的 10–50× CPU 劣势；Release 仅缓解 CPU，但对 P0 WindowServer/遮罩/AX/Watcher 无效，所以 Release 最低帧依然差。

---

### P2：中等 / 局部影响

8. **`Cards.collectible()` 每次线性扫描 36,350 张卡**（`HSTracker/Database/Cards.swift:130-136`，全库 ~240 处调用，Perf P5 第 4 项未落地）+ **`RelatedCardsManager.getCardsOpponentMayHave()` 每次对手刷新全表过滤**（`HSTracker/Logging/Game.swift:378`、`RelatedCardsManager.swift:195-218`）。
9. **红龙 Mod 搜索转圈动画触发 165Hz 全屏重合成**：`Mods/RedDragon/Sources/RedDragonMod/RedDragonOverlayView.swift:606-624` 的 `RDSpinner`（`.repeatForever`）位于带 `.mask` 的 `RootOverlayView` 内；另 `LogReaderManager.swift:180` 空批也每 50ms 构造 `ModGameAdapter` 派发一次。
10. **其余常驻小开销**：
    - 4 个 `LogReader` 线程每 50ms（合计 80 次/秒）在 GM7 上 `seek + readToEnd + fileExists`（`LogReader.swift:96-166`），且 `keep_power_log = true` 使 `Power.log` 单会话涨至 27 MB；
    - `RelatedCardsRightClickMonitor.swift:36-71` 悬停过一次大池卡后永久在主线程跑 16ms `Timer`；
    - `TurnTimer` 每秒驱动全屏带 `.mask` 的 `RootOverlayView` 重绘一次；`TrackerHeaderView` / `TrackerSectionView` 仍余 4 层阴影 + 3 层组透明；
    - 过期 HSReplay OAuth 每次进出收藏页触发 401 报错日志；
    - 12-03 新增的 `fillFromDecksLog`（`CoreManager.swift:949-985`）目前仅读 7.3 KB `Decks.log`，不是瓶颈。

---

## 四、仓库代码构成（用于评估重写 / 换语言工作量）

统计 `HSTracker/` 下全部 `.swift / .m / .h / .mm`：**2,011 文件 / 142,691 行**（未计 `Packages/`、`Mods/` 与测试）：

| 分组 | 代表目录 | 规模 | 占比 | 说明 |
|---|---|---:|---:|---|
| **构筑领域核心**（高价值、难重写） | `Hearthstone/RelatedCardsSystem`（1,180 文件 / 26.4k 行）、`Logging/` + `Parsers/` + `CardIds/` + `Enums/`（~23.6k 行）、`CounterSystem` + `EffectSystem` + `Secrets`（~13.4k 行） | **~62,000 行** | **~43%** | 多年 `Power.log` 边界坑、1,180 张单卡规则，和开源 HDT（C#）结构一一对应 |
| **自研 / 私有资产**（已有 520+ 测试） | `Fork/`、`Mods/`、`Packages/RedDragonCore`、`ModKit`、`ModHost`、`UIs/Trackers/SwiftUI`、`UIs/SessionRecap`、`UIs/DeckManager`、`UIs/StatsManager` | **~22,000+ 行**（含 `Packages/`、`Mods/`） | — | 个人定制核心，已高度打磨 |
| **无用上游遗产**（构筑用户完全不用） | `UIs/Battlegrounds`（17.4k）、`Mono` + `BobsBuddy`（6.8k + .NET 8）、`Arena` 相关（5.4k）、`HSReplay` + 留牌导流（7.6k）、佣兵代码 | **~38,000+ 行** | **~27%+** | 过去为跟上游不敢删；上游闭源后可整块物理移除 |
| **性能灾区外壳层**（体量很小） | `RootOverlayWindow` / `RootOverlayView` / `OverlayOpacityMask` / `BoardMouseOverDetection` / `FlavorTextView` / `TrackerPanelViewModel` / `SceneHandler` / `Watcher` / `SizeHelper` | **~3,000–5,000 行** | **~3%** | 几乎全部 P0/P1 掉帧都集中在这里 |

---

## 五、改造与换语言方案评估矩阵

> 核心前提：**决定 macOS 游戏浮层帧数上限的是 WindowServer 合成策略（窗口面积、半透明、离屏遮罩、重绘频率）与跨进程 IPC 频率，而非 Swift 语言本身**。Swift 在本项目的真实短板是 **SwiftUI 黑盒重绘 + Debug（`-Onone`）性能悬崖 + ObjC `autoreleasepool` 陷阱 + Xcode/`pbxproj` 工程负担**，而不是 Release（`-O`）计算性能（`RedDragonCore` 纯 Swift `-O` 152 局面平均 ~136 ms）。

| 方案 | 能否直接解决当前掉帧 | 工作量 | 长期维护 & HDT 移植 | 主要利弊与风险 |
|---|---|---|---|---|
| **方案 1：原地修 P0/P1 补丁** | **能**（直击全部实测瓶颈） | **很小**（~8–10 文件，200–400 行） | 一般（仍背着 4 万行死代码与笨重 `RootOverlayView`） | 止血最快，验证成本最低；可作为任何大改造前的第一步 |
| **方案 2：保留 Swift 构筑内核（逐步 SwiftPM `-O` 化）+ 物理删除 4 万行死代码 + 重写轻量 Swift/AppKit Overlay 壳** | **能，且接近理论上限** | **中等**（删 4 万行，只重写 ~2–3k 行 Overlay 壳） | **最好**：100% 复用 6.2 万行规则与 520 条测试；继续 1:1 抄开源 HDT 修复；原生直调 AppKit/Metal/`HearthMirror` | 兼顾「彻底摆脱上游遗产 + 热路径去 SwiftUI 化（纯 AppKit/`CALayer` 或零空转小窗口）+ 无 FFI 折腾」；核心拆进 SwiftPM 后同样告别 `pbxproj` 且 Debug 下 `-O` |
| **方案 3：Swift（AppKit/`CALayer`）前端 + Rust 后端（UniFFI / C ABI）** | **单换后端不能**（瓶颈在前端 WindowServer，必须同步重写 Swift 前端壳） | **很大**（~6.2 万行构筑核心 + `RedDragonCore` 全部在后端，重写成本接近全量重写） | 较差（若保留全量功能）：HDT C# 继承体系转 Rust 摩擦大；`HearthMirror` 仍卡在 Swift 侧形成 Swift→Rust→Swift 夹心层 | **优势**：编译期严格并发安全、极低内存、无 ARC/Realm 包袱、`cargo test` 秒跑、具备跨平台潜力。<br>**仅推荐前提**：顺势**大幅砍功能**（不搬 1,180 张关联卡，改数据驱动极简构筑记牌 + 红龙），或有跨平台/Rust 练手诉求 |
| **方案 4：全量换 Rust / C++** | 同上（取决于 macOS 浮层渲染写法） | **极大** | 差（Rust 调 Cocoa/AppKit/AX/多 Space 浮层很别扭；C++ 写设置/统计 UI 效率低） | 渲染端与纯 Swift+AppKit/Metal 跑出的 WindowServer 行为几乎无差，重写收益不抵成本 |
| **方案 5：C#（.NET / Avalonia）或 Web（Electron / Tauri）** | **更差** | 很大 | C# 可复用 HDT 逻辑，但引入 .NET GC/内存；Web 额外浏览器渲染管线严重拖垮 16 GB Mac mini 的 1% low | 在 macOS 游戏帧数敏感场景下不推荐 |

---

## 六、供其他 Agent 交叉评审时重点追问的问题

如果把本文交给另一个 Agent 继续做方案评估，建议重点挑战以下 5 个决策点：

1. **功能边界是否真的必须「完全不变」？**
   - 如果放弃 1,180 个 `RelatedCardsSystem` 类、全量 `CounterSystem`/`EffectSystem` 和 `HearthMirror` 依赖，只保留「纯 `Power.log` + `Decks.log` 的分区记牌器 + 战绩 + 红龙引擎」，**方案 3（Swift 薄前端 + Rust 后端）** 的工作量会从「数月」骤降到「数周」，结论会反转。
2. **`HearthMirror.framework` 的长期寿命**：
   - 37.2 已出现 `getDecks()` 读回 0 张卡；未来某次炉石 Unity 升级可能导致 `HearthMirror` 彻底不可用（上游已闭源不会再发新版二进制）。是否应现在就按「纯日志为唯一一等公民、`HearthMirror` 仅做可随时剥离的可选插件」来设计架构？
3. **macOS Overlay 窗口形态选择**：
   - 放弃上游的 4K 单画布 `RootOverlayWindow`（含全画布 `.mask`），改为**多个紧贴内容的独立小 `NSWindow`（纯 AppKit + `CALayer`/CoreGraphics，收藏页/无内容时全部 `orderOut`）**，在 macOS 27 / M4 / 165Hz WindowServer 下是否比单画布更稳？代价是悬停大卡遮罩如何处理。
4. **SwiftPM 内核化 vs Rust 后端的边际差距**：
   - 将构筑解析、状态机、SQLite 持久化、红龙引擎全部放进无 UI 依赖的 SwiftPM package（`-O` 编译、输出不可变 `OverlaySnapshot`）后，相比 Rust 后端，到底还差多少真实性能/内存/工程体验，是否值得为这部分差距承担跨语言重写与 FFI 成本？
5. **实施节奏**：
   - 无论最终是否重写或换语言，是否应先花极低成本落地「**P0 止血补丁 + 关闭 GM7 Spotlight**」，用实机帧数数据确认 1% low 能恢复到什么水平，再决定是否启动大重构/换语言？

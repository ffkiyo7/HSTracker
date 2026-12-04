# 评估 v2：游戏内掉帧复核、本机实测资源账与重写架构对照（2026-12-04）

> **说明**：本文为独立新文档，依据原评估 [perf-and-rewrite-eval-2026-12.md](perf-and-rewrite-eval-2026-12.md)（原文件保留不动）、四轮交叉核对结论以及本机实测数据重写，供后续自行评估后端选型与决策使用。**本文只摆数据与取舍，不对后端语言下结论。**
> **证据标记**：全文所有数据均标注【实测】（本机直接运行命令/程序量得）、【核实】（直接核对源码/日志/git 记录）、【推断】（由已核实事实推演，未直接测量）或【未测】。

---

## 0. 摘要

### 相比原报告改动了什么
1. **更正了 17 处事实与口径误差**（A 类 4 条影响结论，B 类 13 条涉及数字与归属），包括 10-09 基线时间线、10-09 当时 1% low 未下滑、漏掉 macOS 27.3 Beta 等 4 个混杂因素、日志解析的实际影响口径，以及 3,269 MB 内存尖峰的真正源头。
2. **补齐了本机实测数据**：新增 `.NET 8 Mono` 开关 A/B、卡库 `Card` class / 紧凑 `struct` / `mmap` 懒读五组物理内存实测、`CardDefs.bin` 裁剪体积、`Power.log` 28 MB 词法解析对比、主二进制 46.9 MB 的段/符号拆解，以及 Swift ↔ Rust（手写 C 接口 / UniFFI 0.33）跨语言开销（B4）与工具链编译实测（B5）。
3. **重整了评估框架**：把「语言差异」「与语言无关的架构问题」「不重写就能先修的项」「一次性重写骨架」与「后端语言对照」拆开，不再混为一谈。

### 核心结论
- **语言本身对游戏内体验没有可感知的差别。** 实测中，纯 Swift `-O` 与 Rust/LLVM 在卡库常驻内存（净 `+1.30 MB`）、28 MB 日志词法解析（`17.2 ms` 对 `10.0 ms`）、跨语言快照交接（手写 C 接口比纯 Swift 每份多 `0.5 µs`，62.5 Hz 满载多占 `0.003%` 单核）、静态链接二进制增量（strip 后 `+268 KB`）上均无体感差异。唯一涉及高频局内计算、可能拉开算力差距的红龙引擎优先级排后，但自身已基本确定用 Rust 实现（作为独立计算模块/插件），不倒逼主后端语言选型、本次未测。
- **架构对用户感知有明显影响，且与语言无关。** 追日志耗时、显示一致性（并发竞态/区域错位）、常驻内存压力、后台轮询以及 `HearthMirror` 硬依赖，全部由架构决定，而非编程语言。
- **最影响当前体感的在前端与图片缓存【推断】。** 即 4K 全屏透明画布叠加常驻 `.mask`（对局帧率影响待实机 A/B 实测），以及关联卡面板非懒加载打出的 `3.27 GB` 内存尖峰与 `662 MB` 无上限卡图缓存。
- **选语言看工程偏好与迁移成本；定架构看用户可感知指标**（追日志等待时间、显示一致性、内存占用、游戏更新后是否仍可用）。此外，多项高收益修复**不必等一次性重写**就能先独立落地。

### 用户已定下的前提
1. **关联卡全部保留**（约 1,160 个规则：约 500 个固定卡表可转数据表、约 460 个带对局状态判断须写成代码，其中含 215 个 `ICardWithHighlight`、26 个 `ICardGenerator`）。
2. **计数器**：本次暂未表态，文中按保留估算迁移工作量，标为「待用户确认」。
3. **红龙优先级靠后，但引擎选型基本确定为 Rust**：涉及高频局内局面搜索与计算，Rust 处于舒适区间；因只服务单一卡组且近期较少游玩，仍作为独立可选模块/插件靠后处理，不倒逼主后端语言选型，暂不设延迟目标。
4. **`HearthMirror` 降权为可选插件（已确认）**：闭源能力降级为 macOS 侧可选增强，纯日志为一等公民，Mirror 失效不影响核心记牌。
5. **主后端选型暂不下结论**：纯 SwiftPM 后端与 Swift 前端 + Rust 后端平等对照，由用户后续自行评估（若选 Rust，接口层在 C 接口与 UniFFI 之间给出对比建议，见第 6.3 节）。

---

## 1. 原报告的事实更正

### A. 影响结论的 4 条

| 编号 | 原报告说法 | 核实后的事实与证据 |
|---|---|---|
| **A1. 时间线** | 10-09 帧率基准之后才合入 3.7.0 全屏单画布架构 | **【核实】原说法错误。** `git cat-file -e 296572ef:<path>` 与 `git show 296572ef:HSTracker/Logging/Game.swift` 显示：全屏画布、`OverlayOpacityMask`、全局 `mouseMoved`、`FlavorTextView`、`BoardMouseOverDetection`、`PlayZoneWatcher`、`housekeepingInterval = 0.25`、`OverlayRefreshScheduler`（16 ms）在 10-09 基线 `296572ef` 里**已全部存在**（09-23 换轨重建时带入）。此后热路径新加的 watcher 只有 `AssembleStateWatcher`（另有 2.10 的滚轮监听、`loadingScreenPhase` 与 `ModManager` 挂点）。 |
| **A2. 1% low 归因** | 上述老机制直接导致 1% low 崩坏 | **【核实】不能由老机制单独解释。** `docs/PLAN.md:79` 记录 10-09 数据：1% low 不开 `49.4` / 官方 `57.0` / Release `55.6` / Debug `46.2`（平均帧 `159.7` → Release `134.8` / Debug `113.5`）。老机制只对应平均帧下滑，近期新出现的 1% low 恶化与收藏页卡顿属新症状。 |
| **A3. 4 个混杂因素** | 仅聚焦搬盘与 3.7.0 | **【核实】** `/Library/Receipts/InstallHistory.plist` 与文件时间戳核对：10-09 基准测于 **macOS 26.6**；**11-15 09:50** 升级 **macOS 27.3 Beta**（Xcode 27.2 为 11-21）；**10-15 / 10-24** 合入上游 3.7.0 / 3.7.1；**11-30 09:40** 创建 `/Volumes/GM7/Applications`（搬盘）；**12-03 00:29** 炉石更新至 37.2。 |
| **A4. 卡顿早于搬盘** | 未区分搬盘前后 | **【核实】** 点名 `HSTracker` 的 `DiagnosticRequest_com.apple.skylight_hitch_2026-11-30-001538` 发生于搬盘前约 9.5 小时，证明该类 SkyLight 交换卡顿不是搬盘带来的。 |

### B. 数字与归属的 13 条

| 编号 | 原报告说法 | 核实后的事实与证据 |
|---|---|---|
| **B1. 卡顿报告数量与场景** | 近一周游戏时段 4 份中 3 份点名 HSTracker | **【核实】** 近一周共 12 份抽样上报：HSTracker 3、豆包输入法 2、Chrome 2，Hearthstone / Folio / Claude / Finder 各 1、空 1；属系统抽样，次数不代表频率。12-04 00:49 那次在排位对局中（00:48:26 开局），不在收藏页；对应 tailspin 已被清理。 |
| **B2. 内存走势与峰值** | 内存单调上涨至 567 MB | **【核实】** 12-04 实际序列为波动回落（`562.83 → 510.27 → 566.99 → 514.75 → 556.05 MB`），且漏掉 12-02 00:51:50 的 **`3,269.39 MB`** 峰值（根因见第 2.2 节）。 |
| **B3. 上游轮询间隔** | 上游 housekeeping 约 2 秒 | **【核实】** `782c881c:HSTracker/Logging/Game.swift` 的 `internalUpdateCheck` 为 `0.5 s` 一拍：AX `reload()` 每 5 拍（**2.5 s**）一次，`updateBoardOverlay()` 每拍（**0.5 s**）一次。fork 改为 `0.25 s` 每拍都跑，实际把 AX 提高 **10×**、看板提高 **2×**。 |
| **B4. `.onPreferenceChange`** | 无判重直接赋值 | **【核实】** SwiftUI 对 `Equatable` preference 值会先判重，静止时不回调。问题在值真变化时写入 `@Published` 会触发 `RootOverlayView.body` 重算，实际开销【未测】。 |
| **B5. 绕过合并器** | 8 处绕过 16 ms 合并器 | **【核实】** `PowerGameStateParser.swift:325-334, 706-715, 733-737, 769-778` 为 4 对 if/else，且仅在戈德弗雷地图集附魔分支触发，可忽略。 |
| **B6. 刷新频率** | 对局内 60 Hz 刷新 | **【核实】** 16 ms 合并器是事件驱动、上限 62.5 Hz，无日志事件和收藏页不会触发。 |
| **B7. `FlavorTextViewModel.hide()`** | 驱动整画布持续提交重绘事务 | **【核实】** `FlavorTextView` 仅观察自身 ViewModel，不会带动 `RootOverlayView.body` 重算；AppKit 默认会合并 `mouseMoved`；输出均为 `Color.clear` 时是否真提交离屏重绘事务【未测】。 |
| **B8. `availableRaces`** | 高频穿透读 | **【核实】** 12-04 约 80 分钟会话共 89 次（每分钟 1~3 次），仅属冗余调用与日志噪音。 |
| **B9. 延迟探针** | Debug 日常开着 `HSTRACKER_LATENCY_PROBE=1` | **【核实】** 仅在 Xcode Run scheme 中配置；12-03 23:55 打牌启动未开探针，仅 23:50 与 08:57 两次开了。 |
| **B10. `keep_power_log`** | 使 `Power.log` 涨到 27 MB | **【核实】** `LogReaderManager.swift:103, 200` 只控制停读时是否删文件，不影响单会话写入体积；记牌器自身按偏移量增量读。 |
| **B11. Spotlight 与硬盘盒** | 记牌器读触发索引 + 4K 慢 3–5 倍 + APST 休眠 | **【核实】** `mdfind` 证实外置盘日志被全文索引，但触发索引的是炉石写入而非记牌器读取，且原内置盘 `/Applications` 大概率也在索引内，非搬盘新问题；4K 随机读倍率与硬盘盒休眠唤醒均为【推断】，【未测】。 |
| **B12. 测试数量** | 520+ 自研测试 | **【核实】** `HSTrackerTests` 共 541 条，其中上游 3.7.1（`782c881c`）已含 203 条（fork 新增 338 条）；三个 SwiftPM 包另有 168 条。 |
| **B13. 「实测瓶颈」措辞** | 方案 1 直击全部实测瓶颈 | **【核实】** `docs/archive/tasks/perf-p3~p5*.md` 均写明「没量过」，不能称「实测瓶颈」。 |

> **核实无误、最站得住的 4 个现有代码问题**（全部【核实】）：
> 1. 离开 `.gameplay` 未停 `playZoneWatcher`（上游 3.7.1 也漏了），且 `Game.inMenu()` 不清 `_currentGameType`；开启入场顺序时，菜单与收藏页仍以最高 62.5 次/秒跨进程读炉石内存。
> 2. `Watcher.watch()` 在单个 GCD block 死循环中运行且无 `autoreleasepool`；永不停止的 `playZoneWatcher` 与 `sceneWatcher` 的自动释放池在整个进程生命期内永不排空。
> 3. 收藏页中全屏透明 `RootOverlayWindow` 依然 order in，全画布 `.mask` 依然常驻。
> 4. 菜单中每 250 ms 无条件发出 15 次无同值守卫的 `@Published`（`board.isShown` 1 次 + 14 个 `minion.abilities`）。

---

## 2. 本机实测资源账

### 2.1 本机基线状态【实测】
- **主机**：Mac mini M4（`Mac16,10`，10 核 CPU，**16 GB 统一内存**，macOS 27.3 Beta `26C5035r`）。
- **内存压力**：未开炉石空闲时，系统 swap 已用 **`1.27 / 2 GB`**【实测】。
- **磁盘空间**：
  - 内置盘 `/System/Volumes/Data`：总 `228 GiB`，已用 `160 GiB`，**剩余 `23 GiB`**（88%）【实测】；其中 HSTracker `DerivedData` 占 **`5.7 GB`**【实测】。
  - 外置盘 `/Volumes/GM7`（APFS，ROG STRIX Arion USB 3.2 10 Gb/s UASP）：总 `954 GiB`，剩余 **`834 GiB`**【实测】（安装并跑完 Rust B4/B5 后的数值）。
  - `~/Library/Application Support/HSTracker` 共 **`746 MB`**【实测】，其中 `cards/` **`662 MB`**（4,287 张 jpg）、`tiles/` **`77 MB`**、`hstracker.realm` **`1.0 MB`**。

### 2.2 3.27 GB 内存尖峰与 662 MB 卡图缓存的根因【实测 + 核实】
- `hstracker.log:L3033–L6520` 核实：12-02 `00:50:25–00:50:29` 这 **5 秒内并发触发 3,475 次 `downloading cardArt`**（每秒分别为 535 / 1,008 / 962 / 720 / 250 次），紧接着 `00:51:50` 进程内存读数冲至 **`3,269.39 MB`**【实测】。
- 根因在 `HSTracker/UIs/Tooltips/RelatedCardsBrowserPanel.swift:470-480`（及 `RelatedCardsTooltipPanel.swift:179-198`）：上游为兼容 macOS 10.15 未使用 `LazyVGrid`，在 `ScrollView` 内以非懒加载 `VStack` + `ForEach` 一次性实例化大卡池全部视图，`.onAppear` 同时发起数千次网络下载与图像解码。注意：「10.15 基线」只是这两个文件里的注释（`RelatedCardsTooltipPanel.swift:176, 255`），工程实际部署目标是 `MACOSX_DEPLOYMENT_TARGET = 14.0`【核实】，这个限制已不存在，修复时可直接用 `LazyVGrid`。
- 该缺陷既直接制造了 3.27 GB 内存尖峰，也是 `cards/` 缓存膨胀到 **662 MB** 的源头【核实】。

### 2.3 `.NET 8 Mono` 开关 A/B【实测】
- **测量条件**：同一 Debug 包经 APFS 克隆，实验组移除 `Contents/Resources/Managed/arm64` 使 `MonoHelper.load()` 走 guard 返回 `false`；炉石未开，空闲 75 秒后运行 `footprint`。
  - **带 .NET 8 Mono（含 Debug 启动冒烟模拟）**：**`265 MB`**（`Untagged` `149 MB`、`Malloc Small` `68–73 MB`）【实测】。
  - **去掉 .NET 8 Mono**：**`96 MB`**（`Malloc Small` `55 MB`、`IOSurface` `4.4 MB`、`Untagged` 基本消失）【实测】。
  - **净差**：**内存 `−169 MB`**【实测】；Release 包无冒烟模拟，实省会略少【推断，未测】。
- **磁盘占用**：Release 包 195 MB 中，.NET 相关约 **`67 MB`**（`HearthDb.dll` 35.9 MB + `Resources/Managed` 21 MB + `libcoreclr.dylib` 8.2 MB + `BobsBuddy.dll` 1.5 MB）【实测】。

### 2.4 全量卡库内存与 `CardDefs.bin` 磁盘体积【实测】
- **测量条件**：以仓库内国服 build `255790` 的真实 `downloaded-frameworks/cards/255790/CardDefs*.xml` 与 `HSTracker/Database/CardDefsBinary.swift` 编译测试二进制；各方案在独立 Swift `-O` 进程内用内核 `task_vm_info.phys_footprint`（与 `footprint` 同口径）实测。复现脚本位于会话 scratch 目录 `/Users/wadorudi/.gemini/antigravity-cli/brain/f8569ec0-44e0-4a3d-9eac-20816584acc1/scratch/`（`bench_carddb.swift`、`bench_carddb2.swift`，未入库）。

| 方案（独立 Swift `-O` 进程） | 实体数（可收藏） | 加载耗时 | `phys_footprint` | 相对空进程净增 | 241× `collectible()` |
|---|---:|---:|---:|---:|---:|
| B0. 空进程基线 | — | — | `1.56 MB` | `0 MB` | — |
| B1. 现 `Card` class（496 B/obj，全 3 XML） | 36,390 (8,328) | `22.5 ms` | **`32.91 MB`** | `+31.35 MB` | **`94.7 ms`** |
| B2. 紧凑 `struct`（88 B）+ UTF-8 arena，全 3 XML | 36,390 (8,328) | `41.9 ms` | `13.36 MB` | `+11.80 MB` | `0.000 ms` |
| B3. 紧凑 `struct` + arena，仅 `CardDefs.xml` | 23,452 (8,328) | `18.7 ms` | `8.84 MB` | `+7.28 MB` | `0.000 ms` |
| B4. `mmap` 懒读文本 + 32 B 热表 + `[String: Int]` | 23,452 (8,328) | `2.7 ms` | `5.09 MB` | `+3.53 MB` | `0.000 ms` |
| B5. `mmap` 懒读文本 + 32 B 热表 + 排序 FNV64 索引（零 String key） | 23,452 (8,328) | **`2.4 ms`** | **`2.86 MB`** | **`+1.30 MB`** | `0.000 ms` |

- 注：若加载期建临时去重字典后再 `removeAll()`，macOS `libmalloc` 不会立刻还页，B2 的 `phys_footprint` 会停在 `33.84 MB`【实测】；B5 直接利用 `CardDefs.bin` 磁盘已去重的 UTF-8 blob 做 `mmap` 懒读，可避开该问题。
- **`CardDefs.bin` 磁盘体积【实测】**：
  - 全 3 XML / 14 语种（现状）：**`50.65 MB`**
  - 仅 `CardDefs.xml`（去战棋 15 MB + 佣兵 19 MB）/ 14 语种：`35.63 MB`
  - 仅 `CardDefs.xml` / **仅 `zhCN + enUS`**：**`6.41 MB`**（core `2.66 MB` + `enUS` `1.82 MB` + `zhCN` `1.93 MB`，**−44.2 MB / −87%**）
  - 仅 `CardDefs.xml` / 仅 `zhCN`：**`4.59 MB`**

### 2.5 `Power.log` 词法解析与整局日志留存【实测 + 核实】
- **测量条件**：以仓库内 15 份真实构筑 fixture 拼出精确 **`28.00 MB` / `231,084` 行**语料，**仅测词法解析环节**（`LogLine.init` + 13 条 `NSRegularExpression` 匹配 vs 手写 UTF-8 字节切片提取行类型/时间戳/关键字段，**不含 `TagChangeActions` 与游戏状态机**）。复现脚本位于同 scratch 目录（`bench_powerlog.swift`、`bench_powerlog.c`、`power_28mb.log`）。

| 词法解析器 | 28.00 MB 耗时 | 吞吐 | 说明 |
|---|---:|---:|---|
| 现 HSTracker `LogLine` + 正则链（Swift `-O`） | **`12,371 ms`**（次 run `12,375 ms`） | `2.26 MB/s` | `LogLine.init`（`DateFormatter` + `Calendar` + `components`）独占 **`8,975 ms`（73%）**；正则链占 `3,396 ms`（27%） |
| Swift `-O` 手写 UTF-8 字节切片解析器 | **`17.20 ms`**（5 次中位数） | `1,628 MB/s` | 零正则、零 `DateFormatter` |
| C `clang -O3` 同算法字节切片（LLVM 后端代理） | **`10.04 ms`**（5 次中位数） | `2,788 MB/s` | 与 Swift `-O` 整场会话绝对差 `7.2 ms` |

- **影响口径**：28 MB 对应约 80 分钟会话，正常对局平均仅 ~6 KB/s，按 2.26 MB/s 算仅占约 **0.3% 单核**，不影响常驻帧率。真正受影响的是**一次性读完整份日志**的场景（炉石开着后中途启动记牌器、断线重连、回溯重放、`resetAndReprocess`），`-O` 要 12.4 秒，Debug 下还会慢数倍【推断】。
- **整局日志常驻内存【核实】**：`LogReaderManager.swift:247` 的 `game.add(powerLog: line)` 把每条 `GameState.` 行（同时持 `line` 与 `content` 两份 `String`）整局存在内存，仅服务于 HSReplay 上传。

### 2.6 主二进制、关联卡与计数器的静态/运行开销【实测 + 核实】
- **Release 主二进制 `46.9 MB` 拆解【实测】**：
  - `__LINKEDIT` 占 **`26.2 MB`**（本地 Release 构建未 strip）。
  - `__text` 共 **`12.82 MB`**，按符号名粗分：**Realm 约 `4.14 MB`（32%）**，**关联卡规则 `0.41 MB`（3.2%）**，**计数器 `0.19 MB`（1.5%）**。
- **启动反射扫描【实测】**：`ReflectionHelper` 扫描 1,935 个类，最近 8 次启动日志耗时 **`8–81 ms`**。
- **关联卡与计数器对局热路径【核实 / 未测】**：
  - `getCardsOpponentMayHave`（`Game.swift:378`）在对手记牌条每次刷新时都在主线程遍历全部规则；166 个 `shouldShowForOpponent` 中约 111 个直接 `return false`【核实】。
  - 每次 tag 变化，`CounterManager.handleTagChange`（`CounterManager.swift:68`）都分发给 85 种计数器的我方与对手两份实例【核实】。
  - 以上两项实际耗时【未测】，【推断】在毫秒以下。
- **对局中 4K 165 Hz `IOSurface` 后备缓冲**：【未测】（空闲 1080p 下为 `4.4 MB`【实测】；对局中需按第 8 节采集）。

### 2.7 B4：Swift ↔ Rust 跨语言调用开销【实测】
- **测量条件**：`rustc 1.100.1 --release`（`opt-level = 3`, `lto = "thin"`, arm64 `staticlib`）+ `swiftc -O`（arm64 静态链接，不碰 Xcode）。日志语料为 `HSTrackerTests/Fixtures/ZoneReplay/2026-09-20-bug-t11.log`（`4.87 MB`、`43,591` 行、`78` 个 64 KB 块）；接收端做 O(1) 首尾字节校验和以隔离纯交接成本。快照为我方 40 行 + 对手 40 行 + 10 个计数器 + 15 个标量（扁平 `COverlaySnapshot` 为 `4,272 B`）。计时遍不插桩（低于 41.67 ns 时钟步长的项用 100 次分批折算）；堆分配遍通过 `DYLD_INSERT_LIBRARIES` 统计 Swift 与 Rust 两侧全部 `malloc/calloc/realloc/posix_memalign` 与 `malloc_type_*`。源码位于 `/Volumes/GM7/rust/bench/`。

**方向一：Swift → Rust 送日志（对比纯 Swift 进程内调用）【实测】**

| 方案与粒度 | 单次中位数 | 单次 p99 | 整份 4.87 MB | 每次堆分配 | 每次分配字节 |
|---|---:|---:|---:|---:|---:|
| 纯 Swift 逐行（43,591 行） | `3.33 ns` | `6.67 ns` | `0.46 ms` | `0` 次 | `0 B` |
| C 接口 逐行（`const uint8_t*, size_t`） | `4.59 ns` | `6.67 ns` | `0.48 ms` | `0` 次 | `0 B` |
| UniFFI 0.33 逐行（`String` → `RustBuffer`） | `83 ns` | `250 ns` | `4.44 ms` | `2.04` 次 | `274.4 B` |
| 纯 Swift 按块 64 KB（78 块） | `3.34 ns` | `3.75 ns` | `0.001 ms` | `0` 次 | `0 B` |
| C 接口 按块 64 KB（零拷贝指针） | `3.75 ns` | `5.00 ns` | `0.001 ms` | `0` 次 | `0 B` |
| UniFFI 0.33 按块 64 KB（`Data` → `RustBuffer` → `Vec<u8>`） | `30.33 µs` | `35.96 µs` | `2.380 ms` | `4.00` 次 | `196,517 B`（~3× 块大小） |

**方向二：返回一份 UI 快照（40 + 40 行 + 10 计数器 + 15 标量）【实测】**

> **口径说明**：快照打包与交接在纯 Swift 下同样存在开销，并非 Rust 独有；下表同时标出跨语言相对纯 Swift 重建快照**多出的开销**。

| 方案（10,000 次计时 / 2,000 次分配） | 单次中位数 | 相对纯 Swift 重建多出 | 单次 p99 | 每次堆分配 | 每次分配字节 | 62.5 Hz 单核 CPU（中位 / p99） |
|---|---:|---:|---:|---:|---:|---:|
| 纯 Swift（COW 返回已缓存不可变快照） | `< 42 ns`（均 `19 ns`） | — | `42 ns` | `0.00` 次 | `0 B` | `0.000%` / `0.0003%` |
| 纯 Swift（重建一份新快照） | **`0.46 µs`** | 基准 | `0.58 µs` | `3.00` 次 | `3,616 B` | `0.0029%` / `0.0036%` |
| C 接口（仅写入复用 `COverlaySnapshot` 缓冲） | `0.08 µs` | — | `0.12 µs` | `0.00` 次 | `0 B` | `0.0005%` / `0.0008%` |
| C 接口（写入 + 转为同款原生 Swift 结构） | **`0.96 µs`** | **`+0.50 µs`** | `1.17 µs` | `3.00` 次 | `3,616 B` | `0.0060%` / `0.0073%` |
| UniFFI 0.33（`RustBuffer` 序列化 + 反序列化） | **`110.58 µs`** | **`+110.12 µs`** | `123.38 µs` | `197.00` 次 | `20,293 B` | `0.6911%` / `0.7711%` |

- UniFFI 197 次分配拆解【核实】：Rust 返回 owned record 须构造/clone 3 个 `Vec` + 90 个 `String`（~93 次），`RustBuffer` 序列化（~10 次），Swift `FfiConverterString` 调 `readBytes` 为 90 个 `card_id` 各 `malloc` 临时 `[UInt8]` + 3 个 `Array`（~94 次）。C 接口转 Swift 仅分配 3 个 `Array`，90 个 ASCII `≤ 15 B` 卡号走 Swift Small String 优化，零堆分配。

**静态链接进 Swift `-O` 可执行文件的体积增量（`size -m`）【实测】**

| arm64 可执行文件 | 未 strip | strip 后（相对基准增量） | `__TEXT` | `__DATA_CONST + __DATA` | `__LINKEDIT`（strip 后） |
|---|---:|---:|---:|---:|---:|
| 基准 `size_swift` | `50.7 KB` | `49.6 KB` | `16 KB` | `32 KB` | `16 KB` |
| `size_cabi`（+ `libbench_cabi.a`） | `435.6 KB` | `317.7 KB`（**`+268.1 KB`**） | `262 KB` | `32 KB` | `32 KB` |
| `size_uniffi`（+ `libbench_uniffi.a` + 40 KB 绑定） | `724.6 KB` | `483.4 KB`（**`+433.8 KB`**） | `410 KB` | `32 KB` | `64 KB` |

### 2.8 B5：Rust 工具链与编译的实际成本【实测】
- **安装**（`rustup-init -y --profile minimal --no-modify-path`，全部在 `/Volumes/GM7/rust/`）：
  - 下载量：`rustup-init` `11.41 MB` + `cargo` `8.91 MB` + `rust-std` `30.48 MB` + `rustc` `51.40 MB` = **`102.20 MB`**；
  - 安装耗时：**`15.56 s`**；
  - 装完占用：`rustup/` `451 MB` + `cargo/` `11 MB` = **`462 MB`**。
- **两个测试 crate 的编译与磁盘（均约 150–200 行测试代码，不可直接等价于完整业务规模）**：

| 指标 | C 接口 crate（0 依赖） | UniFFI 0.33 crate（纯库） | `uniffi-bindgen` CLI（独立目录） |
|---|---:|---:|---:|
| `cargo fetch` | `0 s` | `5.425 s` | — |
| `cargo/registry` 缓存 | `0 MB` | `91 MB`（`cache` 11M / `src` 75M） | 合计 **`95 MB`** |
| 冷编译 Debug | `0.315 s` | `6.635 s` | `22.940 s` |
| 冷编译 Release（`lto = "thin"`） | `1.326 s` | `7.199 s` | — |
| 改 1 行增量 Debug | `0.093 s` | `0.220 s` | 生成 Swift 绑定 `1.594 s` |
| 改 1 行增量 Release | `1.317 s` | `1.571 s` | — |
| `target/` 占用（Debug / Release / 合计） | `37 MB` / `12 MB` / **`49 MB`** | `202 MB` / `165 MB` / **`367 MB`** | **`635 MB`**（Debug） |

- **内置盘验证与外置盘现状【实测】**：
  - 装前与跑完后 `df -h /System/Volumes/Data` 均为 `160 GiB / 228 GiB`，**剩余 `23 GiB` 不变**；`~/.rustup` 与 `~/.cargo` 均不存在，未改 shell 配置。
  - `/Volumes/GM7/rust/` 当前总计 **`1.6 GB`**（其中 `target/uniffi-cli` 占 **`635 MB`**，可随时删除）。
  - 该目录对 HSTracker 运行时无任何影响；但 GM7 为开启 Spotlight 索引的 USB APFS 盘，建议在 Spotlight 搜索隐私里排除 `/Volumes/GM7/rust` 或给目录加 `.noindex` 后缀。若未来接进 Xcode 构建：因未改 `PATH`，构建脚本须显式设置 `RUSTUP_HOME`、`CARGO_HOME` 与 `PATH`（GM7 未挂载时无法编译；不过在本机 256 GB、内置盘仅剩 `23 GiB` 的前提下，即便纯 Xcode/Swift 路线，其工具链或 `DerivedData` 等构建产物后期也大概率放外置盘、仅 app 本体放内置盘运行，外置盘依赖并非 Rust 独有）。

---

## 3. 用户可感知的问题 → 根因 → 修法

### 3.1 后端架构问题（与语言无关）

| 后端架构问题 | 用户感知 | 证据 |
|---|---|---|
| 逐行 DateFormatter + 正则链 | 中途启动、断线重连、回溯重放时追日志要等很久：28 MB 要 12.4 s，改写后约 20 ms | 实测（只测了词法环节） |
| 每次变化单独往主线程丢一块 | 回溯重放时主线程卡死 1–2 分钟（已修） | 发生过 |
| 多线程直接共享状态、没有快照 | 线程竞争闪退；区域显示错（待确认） | 前者发生过，后者推断 |
| .NET、全量卡库、整局日志常驻内存 | 少占 170 MB 以上；本机空闲时 swap 已用 1.27 / 2 GB | 内存实测，对帧数的影响【未测】 |
| 到处轮询（250 ms AX、16 ms 读内存，收藏页也读） | 持续占 CPU | 代码核实，对帧数的影响【未测】 |
| HearthMirror 是硬依赖 | 游戏更新后可能整个失效 | 架构事实 |

### 3.2 前端与图片问题（最直接影响体感）

| 前端问题 | 用户感知 | 证据与修法方向 |
|---|---|---|
| 全屏透明 `RootOverlayWindow` + 常驻全画布 `.mask`（收藏页也 order in） | 疑似拉低平均帧 / 1% low、破坏全屏直出、增大显存/WindowServer 合成开销 | 代码【核实】，对帧数与 `IOSurface` 的真实影响【未测】（待第 8 节采集）；修法：按需 `orderOut` 或拆紧贴内容小窗 |
| 关联卡浏览面板非懒加载 `VStack` + 无上限磁盘缓存 | 右键/浏览大卡池瞬间冲上 `3.27 GB` 内存、卡顿或触发重度 swap；`cards/` 膨胀至 `662 MB` | **【实测 + 核实】**（12-02 5 秒内 3,475 次下载）；修法：改真懒加载 + 并发限流 + 磁盘 LRU 上限（如 100 MB） |

### 3.3 用户反馈的「记牌条偶尔显示错区域」专项分析
- **现象**：例如起手换牌换走的牌，偶尔仍留在手牌区。
- **机制线索【核实】**：`updatePlayerTracker`（`HSTracker/Logging/Game.swift:451`）在主线程直接读取当前可变游戏状态，日志线程同时在修改同一批实体，中间没有不可变快照；换牌处理 `playerMulligan`（`HSTracker/Logging/Game.swift:3707`）会调用 `updateTrackers()` 申请刷新。
- **区分根因的观察标准**（回家打牌时可对照记录）：

| 表现 | 更可能的原因 |
|---|---|
| 一秒内自己恢复 | 时机问题（多线程无快照并发读到半态，或刷新时序错位） |
| 一直错到下一个操作 | 漏了刷新，或逻辑 bug |
| 回放同一局也错 | 逻辑 bug |

---

## 4. 不重写也能先修的（独立止血项）

以下 7 项均可直接在现有代码库小步独立修复，**不依赖一次性重写**：

| 改造项 | 位置 | 预期收益 | 证据级别 |
|---|---|---|---|
| 1. 替换 `LogLine` 时间戳解析 | `HSTracker/Logging/LogLine.swift:76` | 去掉逐行 `DateFormatter` + `Calendar`，仅此一处可砍掉 28 MB 词法解析中 `73%`（`8.98 s`）耗时，明显缩短中途启动/重连/回溯追日志等待 | 【实测】（词法环节） |
| 2. 关联卡浏览面板改懒加载 + 卡图磁盘设上限 | `HSTracker/UIs/Tooltips/RelatedCardsBrowserPanel.swift:470`、`ImageUtils.swift` | 消除大卡池瞬间 `3.27 GB` 内存尖峰与 5 秒 3,475 次并发下载；将 `cards/` 从 `662 MB` 压到可控上限（如 100 MB） | 根因【实测】，改后收益【推断】 |
| 3. 离局停 `playZoneWatcher`，`inMenu()` 清 `_currentGameType` | `HSTracker/Logging/SceneHandler.swift:78-90`、`Game.swift:2289-2309` | 消除回菜单/收藏页后仍以最高 62.5 次/秒跨进程读炉石内存的空转 | 行为【核实】，对帧数收益【未测/推断】 |
| 4. `Watcher.watch()` 循环体包 `autoreleasepool` | `HSTracker/HearthWatcher/Watcher.swift:89-103` | 防止常驻 watcher 的 ObjC `Mirror*` 临时对象整个进程期无法排空 | 机制【核实】，具体节省 MB【未测/推断】 |
| 5. 菜单 15 个 `@Published` 加同值守卫 | `HSTracker/Logging/Game.swift:939-957`、`BoardOverlayViewModel.swift:85-114` | 消除菜单/收藏页每 250 ms 无条件发射 15 次 SwiftUI 状态变更通知 | 写入次数【核实】，CPU/帧数收益【未测/推断】 |
| 6. housekeeping 恢复上游 AX 节奏 | `HSTracker/Logging/Game.swift:42, 1771-1786` | 将跨进程同步 AX 窗口读取从每 0.25 s 降回上游每 2.5 s（减少 90% 同步打入炉石主线程的 IPC） | 频率【核实】，对 1% low 收益【未测/推断】 |
| 7. 收藏页等无可见浮层场景不 order in 画布 | `HSTracker/Logging/Game.swift:666-699` | 收藏页零可见组件时不再用 4K 透明窗口盖住炉石（需验证 `Game.swift:653-663` 提到的 Space 切换表现） | 行为【核实】，对收藏页流畅度收益【未测/推断】 |

---

## 5. 一次性重写的目标架构骨架（与语言无关）

如果决定趁上游闭源彻底重构为构筑专用记牌器，目标骨架与后端语言解耦，核心由 6 块组成：

1. **事件驱动输入层**：
   - `Power.log` / `LoadingScreen.log` / `Decks.log` 用 `DispatchSource` / `kqueue` 增量读 64 KB 字节块 + UTF-8 字节切片词法解析；不再把整局 `GameState.` 原文双份留在内存。
   - 炉石窗口几何与前后台切换改用 `AXObserver` + `NSWorkspace` 通知，取消 250 ms 轮询。
2. **单写者确定性状态机 + 不可变快照 / 差量**：
   - 单一串行队列持有全部对局可变状态；每次事件批处理结束后，向外输出带单调递增版本号的不可变 `OverlaySnapshot`（或差量），UI 线程只读快照、绝不碰状态机内部对象。
   - **从架构根除「逻辑层读到改了一半的状态」**（这是编译器无法靠类型系统自动拦下的问题）。
3. **前端窗口形态（先保留 SwiftUI 记牌条，按实测决定是否下沉）**：
   - 取消 4K 全屏透明画布与常驻全画布 `.mask`，改为紧贴我方/对手记牌条、计时器、奥秘等内容的独立小 `NSWindow`，无内容时全部 `orderOut`。
   - **不提前定死「零 SwiftUI / 纯 CALayer」**：fork 在记牌条视觉、T8 动效、分区、折叠滚动上的投入都在 SwiftUI；先做原型对照（同一套 SwiftUI 记牌条放全屏透明窗 vs 紧贴小窗），仅当小窗内 SwiftUI 仍有可测开销时才考虑局部下沉 `CALayer`。
4. **构筑精简卡库 + 懒加载有界图片缓存**：
   - 卡库只编构筑 `CardDefs.xml` 且只留 `zhCN + enUS`（`6.41 MB` 磁盘【实测】），运行时 `mmap` 懒读文本 + 32 B 热表（净 `+1.30 MB` 内存【实测】）+ 预建 `collectible` 等只读索引。
   - 卡图浏览使用真正的懒加载网格 + 并发上限 + 磁盘 LRU 封顶（如 100 MB）。
5. **关联卡全保留迁移方案 & 计数器（待定）**：
   - **关联卡（已定全部保留）**：1,160 个规则拆两条路径迁移——
     - **约 500 个固定卡表规则**：自动化抽取为静态声明式数据表（JSON / 编译期二进制表），零手写类、零反射扫描；
     - **约 460 个带对局状态判断的规则**（含 `215` 个 `ICardWithHighlight` 牌库高亮规则与 `26` 个 `ICardGenerator`）：按逻辑写为纯函数/规则模块，直接注册到静态路由表（取代 `ReflectionHelper` 运行时扫类），并把 `getCardsOpponentMayHave` 等过滤挪出主线程、只在状态变更时于后端算好塞进快照。
   - **计数器（待用户确认，暂按保留估量）**：85 种计数器按事件类型建立精确订阅索引（避免每次 tag 变化广播给全部 85×2 实例），计算结果随快照下发。
   - **红龙**：作为独立可选模块/插件靠后处理，但**引擎本身基本确定用 Rust 实现**（涉及高频局内局面搜索与计算，Rust 处于舒适区间；现有 `Packages/RedDragonCore` 独立 `-O` 包正是为了绕开 Debug 约 11× 的搜索性能衰减【核实】）。若主后端选 SwiftPM，红龙仍可以独立 Rust 静态库 + 极简 C ABI 接入；若主后端选 Rust，则可直接共享工具链与部分卡库/局面模型，不倒逼主架构选型。
6. **去 `.NET`、换 SQLite、`HearthMirror` 可插拔降级**：
   - 物理移除 `.NET 8 Mono` / `BobsBuddy` / `HearthDb`（省 `~169 MB` 内存与 `67 MB` 磁盘【实测】）。
   - 持久化由 Realm 换 SQLite（减少 Realm 在 `__text` 中占用的 `4.14 MB` / 32%【实测】及第三方重依赖）。
   - `HearthMirror` 降级为 macOS 侧可选插件（**已确认**；仅提供选卡组提示、入场顺序等非必需增强），纯日志为一等公民，即使客户端升级导致 Mirror 彻底失效，主功能仍可运行。

---

## 6. 后端选型对照（不下结论）

以下平等对照两种后端方案：**纯 SwiftPM 后端** 与 **Swift 前端 + Rust 后端**（后者再分 **手写 C 接口** 与 **UniFFI**）。前端均留在 Swift（AppKit / SwiftUI）。

### 6.1 实测性能与体积对照

| 维度 | 纯 SwiftPM `-O` 后端 | Swift + Rust（手写 C 接口） | Swift + Rust（UniFFI 0.33） |
|---|---|---|---|
| **卡库净内存（23,452 张，`mmap` 懒读）** | **`+1.30 MB`**【实测】 | ~`1.0–1.5 MB`【推断】 | ~`1.0–1.5 MB`【推断】 |
| **28 MB 日志词法解析** | **`17.20 ms`**【实测】 | **`10.04 ms`**（C `-O3` LLVM 代理【实测】） | 同左 + 跨边界复制开销 |
| **送 64 KB 日志块（跨边界）** | `3.34 ns` / `0 alloc`【实测】 | `3.75 ns` / `0 alloc`【实测】 | `30.33 µs` / `4 alloc` / `196 KB`【实测】 |
| **返回 40+40+10 UI 快照（含转原生 Swift）** | `0.46 µs` / `3 alloc`（COW 缓存 `19 ns` / `0 alloc`）【实测】 | `0.96 µs` / `3 alloc`（**比纯 Swift 多 `+0.50 µs`**）【实测】 | `110.58 µs` / `197 alloc`（**比纯 Swift 多 `+110.1 µs`**）【实测】 |
| **62.5 Hz 满载快照单核 CPU** | `0.0029%`【实测】 | `0.0060%`【实测】 | `0.6911%`【实测】 |
| **静态链接进 Swift `-O` 体积增量（strip 后）** | `0 KB`（基准） | **`+268.1 KB`**【实测】 | **`+433.8 KB`**【实测】 |
| **工具链 + 测试 crate `target/` 磁盘** | 复用 Xcode/Swift（0 新增工具链；产物同样可放 GM7） | 工具链 `462 MB` + `target` `49 MB`（GM7）【实测】 | 工具链 `462 MB` + `registry` `95 MB` + `target` `367 MB`（+ `uniffi-cli` `635 MB`）【实测】 |
| **同等完整业务规模下的增量编译 / 测试速度** | **【未测】** | **【未测】**（B5 的 `0.09 s` 仅是 196 行小 crate，与全量 HSTracker Xcode 构建 `28–46 s` 规模不对等，不能直接外推） | **【未测】**（同左；B5 的 `0.22 s` 仅为 196 行小 crate） |

### 6.2 并发安全对照（编译期 vs 架构）
- **编译期并发安全不是 Rust 独有。** Swift 6 语言模式的严格并发检查同样可以在编译期拦截绝大多数数据竞争。当前 HSTracker 未开启该模式（`project.pbxproj` 为 `SWIFT_VERSION = 5.0`，`ModHost` / `ModKit` 显式写 `.v5`【核实】）。
- **两者的真实差异**：Swift 6 严格并发较新，和 AppKit、GCD 交互时常需用 `@unchecked Sendable` 等手段局部关闭；Rust 的所有权与 `Send`/`Sync` 模型更成熟、约束更严格。
  - **升级 / 启用 Swift 6 严格并发的成本拆解**（需区分「旧工程就地升级」与「新建 SwiftPM 后端包直接启用」）：
    1. **现有 HSTracker 工程就地升级 Swift 6：成本极高、不划算【核实 + 推断】**。当前主工程共 `2,006` 个 `.swift` 文件停在 `SWIFT_VERSION = 5.0`，全仓库仅 `1` 处 `Sendable`（即 `1` 处 `@unchecked Sendable`），而 `DispatchQueue` 达 `245` 处（仅 `Game.swift` 占 `94` 处）、`AppDelegate.instance()` 全局单例在 `Logging`（`48` 处）与 `RelatedCardsSystem`（`35` 处）合计引用 `83` 处、`Realm(` 25 处【核实】；核心域模型 `Game` / `Player` / `Entity` / `Card` 全是非 `Sendable` 可变 `class`。就地强开会产生海量隔离报错，短期内极易演变成到处贴 `@unchecked Sendable` / `nonisolated(unsafe)` 压警告，迁移工作量大且把编译期保障架空。
    2. **在新写的纯 SwiftPM 后端包中直接启用 Swift 6 语言模式：成本显著更低，但仍有 4 项真实开销**：
       - **外部边界摩擦**：纯值类型（`struct` / `enum`）的核心逻辑容易满足 `Sendable`，主要成本在跨入 AppKit、GCD、`HearthMirror`（ObjC 框架）与 C/SQLite 回调的边界——这些 API 缺完整并发注解，常需补 `@MainActor`、`@preconcurrency import` 或受控的 `@unchecked Sendable` 封装。
       - **`actor` 重入心智成本**：若用 Swift `actor` 承载状态机，必须防范每个 `await` 挂起点的**重入（reentrancy）**导致中间态被后续消息打断，因此批处理必须保持同步非挂起，或改用单串行队列/锁 + `Sendable` 快照（Rust 单线程状态机天然无此陷阱）。
       - **逃生舱纪律成本**：Swift 6 提供的 `@unchecked Sendable`、`nonisolated(unsafe)` 较易为了省事随手贴上，一旦放松纪律就会绕过检查；Rust 的 `unsafe impl Send/Sync` 边界更硬、更易审计。
       - **规则与诊断演进摩擦**：Swift 6 严格并发的默认规则与编译器报错仍在演进中（如 6.0 → 6.2 对默认隔离与闭包捕获的调整），复杂泛型/协议组合下的诊断信息有时不够直观。
    - **实操结论**：若选纯 SwiftPM 路线，合理做法是**只在全新重写的核心 SwiftPM 包里启用 Swift 6 严格并发**，外层 AppKit/SwiftUI 壳保留按模块渐进适配，而不去硬升现有 2,006 个文件的旧主工程。
- **两类并发问题必须区分**：
  - **内存层面的数据竞争**（如上游 3.7.1 修过的两起闪退：`b094bede` 中 `BigCardWatcher` 队列写 `hoveredCard` 而主线程同时读到半写字符串触发 `HSTRACKER-35B`；`db64cb38` 中战棋最近对局列表并发读写越界触发 `HSTRACKER-2QR`【核实】）：Swift 6 严格并发与 Rust 编译器都能拦下。
  - **逻辑层面的「读到改了一半的状态」**（如换牌或区域变更中途被 UI 读取导致显示错区域）：任何语言的编译器都拦不住，只能靠第 5 节的「单写者 + 不可变快照」架构解决。

### 6.3 工程利弊与迁移成本对照

| 维度 | 纯 SwiftPM 后端 | Swift 前端 + Rust 后端（C 接口） | Swift 前端 + Rust 后端（UniFFI） |
|---|---|---|---|
| **摆脱 `project.pbxproj` 手工登记** | **能**（核心代码进 SwiftPM package，无需手工改 4 处 `pbxproj`） | **能**（核心在 Cargo workspace） | **能**（核心在 Cargo workspace） |
| **FFI 胶水与维护** | 无 FFI；`HearthMirror` 数据直接同进程传递 | 需手写并维护 `#[repr(C)]` 结构、C 头文件与 Swift 转换层；`HearthMirror` 数据需过桥 | 生成 Swift 绑定省手写样板，但需维护 bindgen 流程与 `uniffi` 依赖；`HearthMirror` 仍需过桥 |
| **既有代码迁移成本** | 低～中：可分模块提炼/复用 `Logging`（2.36 万行含 `TagChangeActions` 边界坑）、460 个带逻辑关联卡、85 种计数器（若保留）及现有回放测试 | 高：上述全部逻辑（`Logging` 2.36 万行 + 460 个带逻辑关联卡 + 计数器 + SQLite 层）须全量用 Rust 重写并逐条过回放验证 | 同左，另加 UniFFI 类型边界适配 |
| **日后从开源 HDT（C#）移植构筑修复（低权重）** | C# → Swift 1:1 翻译，语义与现有代码一致 | C# → Rust 多一层范式转换（面向对象继承体系转 trait/enum） | 同左 |
| **构建与磁盘运维** | **Xcode 单工具链**；受内置 256 GB 容量限制（仅剩 `23 GiB`【实测】），`DerivedData` 等构建产物与工具链后期同样大概率放 GM7（app 本体留内置盘运行） | **Xcode + Rust/Cargo 双工具链**；工具链与 `target/` 同放 GM7（随 `rusqlite` 等依赖引入会增至数 GB【推断】），额外增加 `RUSTUP_HOME`/`CARGO_HOME`/`PATH` 与跨构建系统脚本维护 | 同左，且依赖树与 `target/` 显著更大（空壳已达 `~1.0 GB`【实测】） |
| **语言与生态体感** | 统一语言，调试器/Instruments 一体化；需注意 ARC/COW 语义与 Swift 6 并发适配 | 无 ARC 心智负担，所有权与并发模型严格，适合作为独立确定的纯计算核心 | 同左，但多一层序列化与代码生成复杂度 |

> **权重校准（HDT 移植降权）**：开源 HDT 的构筑修复多针对长尾卡牌或特定卡组边界 bug；个人自用覆盖卡组面小（未玩到即无体感），无需高频紧跟上游，定期 cherry-pick 一批高价值修复即可。因此在整体选型成本权衡中，该行按**低权重**处理，不作为主要扣分项。

#### 展开：重写的主要困难点与期望的结构收益
1. **主要困难点**（第 ①–③ 项是纯 Swift 重构与 Rust 重写共同面对的硬骨头，第 ④ 项是选 Rust 时的额外门槛）：
   - **① 炉石 `Power.log` 的无文档协议暗知识（最核心难点）**：`HSTracker/Logging/` 虽总计 `23,639` 行，但剔除可脚本生成的 `CardIds`（`6,358` 行）与 `Enums`（`2,141` 行）后，核心解析与状态代码约 `15,100` 行【核实】。真正棘手的是 `PowerGameStateParser.swift`（`1,904` 行）与 `TagChangeActions.swift`（`1,639` 行）里多年沉淀的隐式规则：嵌套 `BLOCK_START` / `SUB_SPELL` 上下文、`HIDE_ENTITY` / `SHOW_ENTITY` / `CHANGE_ENTITY` 实体身份切换、衍生物归属（`CREATOR` / `CREATOR_DBID`）、`PREDICTED_ENTITY`、`RewoundEntityCreationFilter` 回溯去重，以及起手换牌/洗回牌库边界。细微转移偏差都会导致特定对局记牌错乱。
   - **② `Game` 上帝对象与全局单例的高密度耦合**：`Game.swift` 单文件 `5,952` 行，混杂了 `241` 处 `MirrorHelper` / `windowManager` / `DispatchQueue.main` / `Realm(` 调用；`Logging`（`48` 处）与 `RelatedCardsSystem`（`35` 处、涉及 `28` 个文件）直接抓取 `AppDelegate.instance()` 全局单例【核实】。把纯对局状态机从 UI 刷新、线程调度与持久化里剥离出来，本身就是拆解难点。
   - **③ 长尾规则的隐性耦合与验证覆盖不足**：`RelatedCardsSystem` 共 `26,412` 行，除 ~460 个带对局状态判断的规则外，还有 `11` 个关联卡文件直接读取 `CounterManager` 计数器（通过 `RelativeCostPoolCard.getCounter`【核实】）；此外还有 `SecretsManager`（`940` 行）与 `EffectSystem`（`5,414` 行）。现有仓内实盘回放 fixture 仅 `15` 份【核实】，远不足以覆盖全部规则分支，重写阶段必须依赖「旧实现 vs 新实现」同日志双跑对比（shadow diff）或补录对局样本来兜底正确性。
   - **④ 选 Rust 时的额外门槛**：上述 ~15,100 行核心日志逻辑 + ~460 个动态关联卡 + 奥秘/计数器无法「原样渐进迁移、先跑通再清理」，必须跨语言一次性重录并逐条过回放对齐，同时补齐前后端 FFI 契约与 `HearthMirror` 桥接。
2. **期望带来的结构收益**（区分「架构重写本身」与「选 Rust 额外带来」）：
   - **架构重写本身的收益（SwiftPM 与 Rust 共有）**：
     - **纯状态机与极速可测性**：核心完全脱离 `AppDelegate` / AppKit / Realm / `HearthMirror`，收敛为 `输入事件（日志块 / 可选 Mirror 信号）→ 不可变 OverlaySnapshot`；单局回放测试可在无 UI 宿主下秒级/毫秒级跑完（类似现有 `RedDragonCore` 的 `swift test`）。
     - **结构性消除并发竞态与半态显示**：单写者串行推进 + 不可变快照输出，彻底终结多线程共享可变 `Entity`/`Player` 带来的闪退和区域瞬时错位。
     - **甩掉历史包袱与隐形热路径开销**：清掉战棋/佣兵/HSReplay 死代码与 `Game.swift` 上帝对象；用静态数据表 + 静态路由替代启动期 `ReflectionHelper` 扫 `1,935` 个类；用按事件精准订阅替代 85×2 计数器广播；脱离 `project.pbxproj` 手工登记 4 处。
     - **数据层轻量化**：构筑专用 `mmap` 卡库（`+1.30 MB` 净内存）+ SQLite，彻底移除 `.NET 8 Mono`（`−169 MB`）与 Realm（`__text` 占 32%）。
   - **若选 Rust，额外带来的结构收益**：
     - **物理强制的前后端隔离**：Rust 后端在编译层面无法触碰 AppKit、`NSWindow` 或 `AppDelegate` 单例，从根源杜绝日后迭代中「图省事在逻辑层顺手调 UI / 主线程」导致的架构退化。
     - **更硬的所有权与并发不变量**：无 ARC 心智负担，也没有 `@unchecked Sendable` 宽松逃生舱，状态机边界更稳固。
     - **与红龙引擎天然合流**：红龙高频计算引擎已基本确定选 Rust，主后端若同选 Rust，则两者可直接共享工具链、卡库模型与局面实体定义，免去「Swift 后端 → 跨语言二次建模 → Rust 红龙」的重复表达。

#### 补充评估：若选 Rust，接口层选 C 接口还是 UniFFI？
- **结论倾向**：在本项目场景下，**更推荐「极简 C 接口（配合 `cbindgen` 自动生成 `.h`）」而非 UniFFI**。
- **核心理由**：
  1. **前后端边界天然窄且粗粒度**：记牌器并非几十上百个复杂对象互相回调的 SDK，主通道只有极少数粗粒度入口——Swift → Rust 送 64 KB 日志字节块与可选 `HearthMirror` 信号；Rust → Swift 按版本号取一份扁平 `OverlaySnapshot`（实测 40+40 行 + 10 计数器 + 15 标量仅 `4,272 B`）。
  2. **实测性能、分配与工程成本全面占优【实测】**：送 64 KB 日志块 C 接口 `3.75 ns / 0 alloc` vs UniFFI `30.33 µs / 4 alloc / 196 KB`；取快照（含转原生 Swift）C 接口 `0.96 µs / 3 alloc`（62.5 Hz 满载 `0.006%` 单核）vs UniFFI `110.58 µs / 197 alloc / 20 KB`（`0.691%` 单核，慢 ~115×、多 65× 分配；虽 `0.69%` 实战未必掉帧，但属完全可避免的序列化开销）；工具链与构建侧，C 接口 0 重依赖、冷编译 `0.32 s`、`target/` `49 MB`、strip 增量 `+268 KB`，而 UniFFI 冷编译 `6.64 s` + `uniffi-bindgen` `22.94 s`、`target/ + registry` 超 `1.0 GB`、strip 增量 `+434 KB`，还带来 bindgen/proc-macro 版本升级耦合。
  3. **用「热/冷分层」避开 C 接口手写样板的短板**：
     - **高频热路径**（日志块输入、对局快照输出）：固定扁平 `#[repr(C)]` 结构 + 复用缓冲，`cbindgen` 自动产出头文件，防止手写对齐漂移；
     - **低频多变查询路径**（关联卡浏览筛选、设置项、卡组/战绩读取）：走同一个极简 C 入口收发 UTF-8 JSON（或紧凑二进制）字节切片，Rust 用 `serde`、Swift 用 `Codable`，无需为每个查询手写 C 结构体与释放函数，也不用拖入 UniFFI 重依赖；
     - **与红龙模块一致**：红龙本身只需极少数纯计算入口，用 C 接口最轻巧，两者可共用同一套最简构建与头文件链路。
  4. **何时反选 UniFFI**：仅当你明确计划暴露数十个高频演进、带深层嵌套枚举与结构化错误（`throws`）的细粒度 Swift ↔ Rust 方法，且完全不愿维护 `UnsafeBufferPointer` 生命周期与 `Codable` 桥接时，UniFFI 的自动绑定价值才超过其编译、磁盘与序列化开销。

### 6.4 尚未测量的项
1. **对局中 4K 165 Hz 帧时间 A/B 与 `IOSurface` 内存**（见第 8 节，回家后实测）。
2. **同等业务规模下的 SwiftPM 包 vs Rust crate 增量编译与测试耗时**【未测】。
3. **前端小窗口原型对照**：同一套 SwiftUI 记牌条在「全屏透明窗」vs「紧贴内容小窗」下的 macOS 27.3 Beta 实机帧率差【未测】。

---

## 7. 已决定 / 待定清单

### 已决定
- **服务范围**：只服务构筑模式，上游闭源后独立维护；不再投入战棋、竞技场、佣兵、HSReplay。
- **关联卡**：**全部保留**（约 1,160 个规则：~500 固定卡表转数据表 + ~460 带状态判断写代码，含 215 `ICardWithHighlight`、26 `ICardGenerator`）。
- **红龙**：优先级靠后、作为独立可选模块/插件处理，但**引擎自身选型基本确定为 Rust**（高频局内计算场景）；不倒逼主后端语言选型，暂不设延迟目标。
- **`HearthMirror` 降权**：闭源 `HearthMirror` 降级为 macOS 侧可选增强插件，主流程以纯日志为一等公民，Mirror 失效不影响核心记牌。
- **开源 HDT 修复同步策略**：个人自用卡组切面小，不高频跟进 HDT 构筑修复，按需定期 cherry-pick 一批即可；后端选型成本评估中对该项降权。
- **Rust 工具链位置**：装于 `/Volumes/GM7/rust/`（已完成最小安装，内置盘零写入）。
- **文档边界**：原报告 `perf-and-rewrite-eval-2026-12.md` 保持原样不改不删；本次仅新增 `v2` 文档，不改代码与 `PLAN.md`。

### 待定（由用户评估拍板）
1. **后端选型**：纯 SwiftPM `-O` 后端，还是 Swift 前端 + Rust 后端（若选 Rust，综合实测与窄边界特征，**更倾向极简 C 接口 + `cbindgen`**，高频走扁平 struct、低频多变查询走 UTF-8 JSON 字节切片，详见第 6.3 节补充评估）。
2. **计数器去留**：85 种构筑计数器是全部保留、精简子集还是移除（注：已核实有 `11` 个关联卡文件通过 `RelativeCostPoolCard.getCounter` 读取计数器状态，若移除或精简计数器需同步评估这 11 张关联卡的依赖）。
3. **实施节奏**：是否先落第 4 节中低成本的「不重写也能先修」止血项，还是等回家跑完第 8 节帧率/内存采集后再统一决定。
4. **外置盘清理与索引**：是否删除 `/Volumes/GM7/rust/target/uniffi-cli`（可回收 `635 MB`），以及是否在 Spotlight 隐私里排除 `/Volumes/GM7/rust`（或改名 `.noindex`）。

---

## 8. 回家后需要配合的事（实机采集步骤）

本节用于补齐目前缺失的两项关键实测数据：**① 收藏页卡顿的归因拆解**，**② 对局中 4K 165 Hz 的帧率（对比 10-09 基线）与 `IOSurface`/内存实测**。

### 工具与基础命令说明
- **帧时间录制工具**：`~/Desktop/dev/HSTracker-perf-builds/frametime.py`（通过 Metal 性能 HUD 记录炉石每一帧，无需管理员权限；数据写入同目录 `frames/` 下，10-09 基线数据仍在那里）。
  - ⚠️ **不要使用**旧的 `overlay-perf-ab.sh`：它依赖的 `overlay_perf_mode` 开关在当前代码里已经移除。
- **Debug 包启动命令**：
  ```bash
  open ~/Library/Developer/Xcode/DerivedData/HSTracker-batppbchpubuefehmmfbulefeevu/Build/Products/Debug/HSTracker.app
  ```
- **内存快照命令**（5 秒延迟，执行后立刻切回炉石窗口，自动把 `footprint` 与 `vmmap --summary` 存盘并打印路径）：
  ```bash
  sleep 5; f=~/Desktop/dev/HSTracker-perf-builds/footprint-$(date +%m%d-%H%M%S).txt; PID=$(pgrep -x HSTracker); { footprint -p "$PID"; vmmap --summary "$PID"; } > "$f"; echo "$f"
  ```

---

### 步骤 0：准备（执行一次）
```bash
python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py hud on
```
随后按 **Cmd-Q 完全退出战网和炉石**，再重新打开战网、从战网启动炉石（`hud on` 只对之后启动的程序生效，炉石由战网拉起，所以战网也必须重开）。

---

### 步骤 1：收藏页 A/B（约 5 分钟，区分 HSTracker 与 Spotlight 的影响）

> 注：macOS 27.3 Beta 与搬盘到 GM7 两个因素目前无法在家拆开（内置盘仅剩 23 GiB，放不下炉石）。

- **1a. 开着 Debug HSTracker 进收藏页**：
  1. 启动 Debug HSTracker，进炉石收藏页；
  2. 终端执行：
     ```bash
     python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py record coll-tracker
     ```
  3. 切回炉石正常翻页、组牌 **1 分钟**；期间另开终端跑一次上方的**内存快照命令**（执行后 5 秒内切回炉石）；
  4. 1 分钟后回到录制终端按 **Ctrl-C**，记下主观是否卡顿。
- **1b. 退出 HSTracker 再测**：
  1. 按 **Cmd-Q 完全退出 HSTracker**；
  2. 终端执行：
     ```bash
     python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py record coll-none
     ```
  3. 切回炉石做同样组牌操作 **1 分钟**，按 **Ctrl-C**，记下主观是否卡顿。
- **1c. 排除 GM7 的 Spotlight 索引后再测**：
  1. 打开「系统设置 → 聚焦（Spotlight）→ 搜索隐私」，添加 `/Volumes/GM7`；
  2. 终端执行：
     ```bash
     python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py record coll-none-nospot
     ```
  3. 切回炉石做同样组牌操作 **1 分钟**，按 **Ctrl-C**，记下主观是否卡顿。

---

### 步骤 2：对局帧率 A/B（对照 10-09 基线，各打一局天梯）

- **2a. 不开 HSTracker**：
  ```bash
  python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py record none
  ```
  打完一局后 Ctrl-C。
- **2b. 开 Debug HSTracker**：
  1. 用上方命令启动 Debug 包，终端执行：
     ```bash
     python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py record debug
     ```
  2. **本局期间跑两次内存快照**（均使用上方 5 秒延迟命令，执行后切回炉石）：
     - 第一次：正常对局画面时；
     - 第二次：把鼠标悬停在卡牌上、游戏弹出大卡预览（触发遮罩）时。
  3. 打完一局后 Ctrl-C。
- **2c.（可选）开 Release HSTracker**：
  1. 启动 Release 包：
     ```bash
     open ~/Library/Developer/Xcode/DerivedData/HSTracker-batppbchpubuefehmmfbulefeevu/Build/Products/Release/HSTracker.app
     ```
     （因不在 `/Applications`，首次启动会弹「移到应用程序文件夹」提示，选不移动；注：最新弹窗的具体按钮文字未实机核实，历史记录为 `Don't Move`。）
  2. 终端执行：
     ```bash
     python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py record release
     ```
     打完一局后 Ctrl-C。

- **汇总并对照 10-09 基线**：
  ```bash
  python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py summary ~/Desktop/dev/HSTracker-perf-builds/frames/<本次各次生成的目录>...
  ```

  10-09 基线对照表（`docs/PLAN.md:79`）：

  | 条件 | 平均帧 | 1% low |
  |---|---:|---:|
  | 不开 HSTracker | `159.7` | `49.4` |
  | 官方包 | `137.6` | `57.0` |
  | Release | `134.8` | `55.6` |
  | Debug | `113.5` | `46.2` |

  **判读方式**：
  - 若「不开」的 1% low 也比 `49.4` 明显下滑 → 主因在系统/环境变化（macOS 27.3 Beta、GM7、炉石 37.2）；
  - 若「不开」与 10-09 接近，而开着 HSTracker 比 10-09 明显下滑 → 主因在 10-09 之后 HSTracker 自身的改动或与新系统的交互。

---

### 步骤 3：收尾
```bash
python3 ~/Desktop/dev/HSTracker-perf-builds/frametime.py hud off
```
（重启系统同样会清掉 HUD 设置。Spotlight 对 `/Volumes/GM7` 的排除项可保留，也可按需移除。）

---

### 步骤 4：平时打牌顺手留意
若再遇到**记牌条区域显示错**（例如换走的牌仍留在手牌区），顺手记下：
1. 发生的大致时间（精确到分钟即可）；
2. 属于「一秒内自己恢复」还是「一直错到下一个操作」。
后续可直接用该局的 `Power.log` 回放定位是并发时机问题还是逻辑 bug。

---

### 步骤 5：请交回的内容
1. `~/Desktop/dev/HSTracker-perf-builds/frames/` 下新生成的各次目录名；
2. `frametime.py summary` 的完整输出；
3. 生成的几份 `footprint-*.txt` 文件路径（或内容）；
4. 收藏页 1a / 1b / 1c 与对局 2a / 2b / (2c) 每一步的主观流畅度感受。

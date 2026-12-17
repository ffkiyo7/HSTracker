# HSTracker 重写蓝图与架构定论（Rust 后端 + Swift 前端）

> **定位**：个人自维护、专精炉石传说传统构筑模式的 macOS 记牌器重写唯一权威设计文档。
> **决策前提**：技术栈已锁定为 **Rust 统一后端 + Swift 原生前端**；历史仓库规则与记录文档在重写启动后统一归档，不再构成约束。本项目所有边界与不变量均由业务需求与本文架构设计直接推导。
> **证据口径**：全文性能与源码事实区分【实测】（本机运行测量）、【核实】（源码/日志/配置直接核对）、【推断】（基于已核实事实推演）与【待测】（需补实机数据）。

---

## 0. 摘要、业务硬约束与核心决策总表

### 0.1 业务硬约束（不可妥协）

1. **游戏内无卡顿**：先在现行基线上实测归因并止血前端热路径，重构后在 4K 165Hz 全屏下做到无明显掉帧、无内存尖峰、无 WindowServer 合成拖累。
2. **构筑与 App 功能基本不做减法**：完整保留构筑记牌、奥秘、计数器、全局效果、回合计时器、对手手牌标记、入场顺序、场攻、坟场详情、DeckLens、对手卡组链接、Outfinder、大卡池右键浏览、排队显示牌组、卡组管理与导入、按模式/赛制分桶的战绩统计、局末小结、设置窗、简体中文全覆盖与 Dock 菜单/Toast。
3. **自研卡条与自定义 Overlay 视觉/交互保持一致**：无论底层实现如何调整，视觉呈现与交互体验必须与现有版本保持一致——包括分区卡条（牌库/手牌/已打出、段头折叠、滚轮滚动）、卡条关联协同高亮、悬浮备牌（E.T.C.）、组装牌两半悬浮拼合与按两半分行、伊辛迪奥斯计数后缀、食魂者之镰/受缚之魂悬浮、状态图标、骷髅仅标死亡随从、现有的卡条增删与数量变化动效（`TrackerMotion`）及平铺行栅格化外观。
4. **现有关联卡牌逻辑不做让步**：`RelatedCardsSystem/Cards/` 下全部约 1,180 个关联卡规则文件（含固定卡池、动态条件、牌库协同高亮 `ICardWithHighlight`、随机生成池 `ICardGenerator`、发掘、组装牌效果半边解析、`extraInfo`、以及依赖计数器的相对费用池）完整迁移并对齐。
5. **彻底清除非构筑模块与依赖**：战棋、佣兵、竞技场、HSReplay、.NET 8 Mono / BobsBuddy / HearthDb.dll 及全部无关第三方依赖物理删除。
6. **闭源库永不作为强依赖**：`HearthMirror` 等闭源上游库永远不得成为核心路径的强依赖；纯日志体系是唯一一等公民，闭源库彻底失效时核心记牌、卡组识别、排队显示、关联卡与卡条悬停均完整可用。
7. **面向游戏更新的工程便利与防错机制**：稳定跟随国服客户端 build 更新新卡、新系列、新机制与新规则；通过单一同步管线、强类型、构建期/测试期机器护栏，从源头杜绝 ID/数值笔误、卡池污染、漏注册静默失效与文本标记残留。
8. **红龙与 Mod 体系先拆除、后原生接入**：不再维护现有 Swift 版红龙与 `ModKit`/`ModHost` 动态库插件接口，直接拆除；新架构在 Rust Workspace 内预留独立线程接入位，后续有空直接用 Rust 重写红龙并原生并入后端。

### 0.2 核心技术决策总表

| 编号 | 议题 | 最终定论 |
|---|---|---|
| **D-01** | 前后端语言与职责 | **Rust 后端**（日志 I/O、词法解析、确定性状态机、全部游戏规则、卡库、SQLite 存储）+ **Swift 前端**（AppKit 窗口、SwiftUI 视图、鼠标/窗口几何与可选信号适配）；Swift 侧零游戏规则 |
| **D-02** | 跨语言协议与 FFI | 单一声明式 Schema 文件 `proto/schema.def` → `xtask gen-proto` 同时生成 Rust 编码器与 Swift 解码器（生成物入库 + 字节新鲜度校验 + 跨语言 Golden 往返测试 + 运行期 `SCHEMA_HASH` 握手）；冷热统一走紧凑二进制，仅 ~8 个稳定 C ABI 函数，手写 ~20 行 `.h`；跨语言协议与热快照路径不引入 UniFFI / serde / postcard / cbindgen / JSON（12-06 修订：`serde` / `serde_json` 允许用于测试、`xtask` 的 Oracle 对账与阶段 5 Realm JSON 导入，`hs-model` / `hs-log` / `hs-engine` / `hs-carddb` 保持零 serde，见 `stage2/README.md` 第 6 节） |
| **D-03** | 快照交付与增量刷新 | 三缓冲 + 原子 seqlock + `on_update` 合并信号；快照带顶层 `version` 与逐面板 `generation: u64`，Swift 侧凭 `generation` O(1) 跳过未变面板；卡牌引用统一用 `CardIdx(u32)` + Swift 侧缓存元数据，热路径零中文字符串堆分配 |
| **D-04** | 状态回溯与飞行记录 | 紧凑 `GameState: Clone` 值语义，每逢 `BLOCK_START BlockType=PLAY` 保留最近 8–16 步内存检查点环（约 1–5 MB【推断】）取代重读磁盘（12-06 核实：旧版 `RewoundEntityCreationFilter` 只服务 HSReplay 上传日志、不进状态机，新引擎不实现）；每局结束将日志切片与非日志事件流写入 `/Volumes/GM7/hstracker-corpus/` 的 `.hsrec`，兼作离线排障与回归语料 |
| **D-05** | 前端窗口拓扑 | **【实测】已锁定方案 1B（单透明窗，默认 0 全屏 `.mask`）**：2026-12-05 独立探针真可见实测 `P3` (`164.6 fps`) 与 `P2` (`164.9 fps`) 仅差 `0.18%`（静态面积不敏感），且 `V1/V2/V3` 全通过（关键：必须用 `orderFrontRegardless()`，仅 `orderFront(nil)` 在全屏炉石下会隐身）；同时 `P5` (`155.7 fps` / `9.3 missed/s`) vs `P6` (`163.8 fps` / `1.2 missed/s`) 证实「4K 全屏 `.mask(.compositingGroup())` + 高频提交」才是真凶（几乎 1 次提交必掉 1 帧）。因此：默认 0 全屏 `.mask`，相交卡条按需挂局部 `CAShapeLayer` even-odd 遮罩（`P4b = 164.5 fps`），小组件相交即隐藏，高频跳动组件（如回合计时器）隔离开/避免刷全屏根视图，非对局允许 `orderOut`（入局 `orderFrontRegardless()`）；且 `P2b` 6 紧贴小窗跑出满分 `165.0 / 0.0%`，必要时可将高频元件拆独立小窗 |
| **D-06** | 前端渲染与悬停 | 保留 SwiftUI + 现有单行位图栅格化（`TrackerRowRaster`），升级为 macOS 14+ `@Observable` 分面板模型；设三项量化阈值决定是否仅将卡条列表下沉 `CALayer`；因点击穿透窗收不到 `NSTrackingArea`，保留全局 `mouseMoved` 监听，改「预计算屏幕矩形索引 + 变化检测」（不做 16ms 节流），悬停变化作为 `InputEvent::Hover` 送入 Rust |
| **D-07** | `HearthMirror` 边界 | `core/` 零感知 Mirror；纯日志已覆盖日志目录、模式/赛制、双方身份、卡组与备牌（`Decks.log`）、排队状态（`GameNetLogger.log`）、入场序号（`ZONE_POSITION`）。Swift 定义 `InGameHoverSource` 端口：内置几何兜底（手牌 + 场面 + 奥秘 + 发现/组装，趁 Mirror 仍可用在后台采集校准数据），可选外挂单目录 `OptionalMirrorHints`（`#if canImport(HearthMirror)`、场景与光标门控将读频从 ~385 次/秒降至平时约 5 次/秒、悬停手牌峰值约 60 次/秒【推断】、专用线程 + 200ms 看门狗熔断、退出不在主线程调 `destroy`）。**已拍板采用方案 A，若到阶段 4 时 Mirror 仍坏则直接跳过、等效切入方案 B** |
| **D-08** | 卡库封装与同步 | 仅保留构筑 `CardDefs.xml` 与 `zhCN + enUS` 文本（磁盘 `6.41 MB`【实测】）；构建期预烘焙 `CardDefs.bin` 并通过独立叶子 crate `hs-carddb-data` 以 `include_bytes!` 嵌入只读常量段 `__TEXT,__const`（内核按需分页，零 `unsafe`，零文件错配，且改查询代码不触发大文件重编）；游戏内词条（系列/关键词/职业）从客户端 `Strings/zhCN/GLOBAL.txt` 直接生成进卡库，移出 `.xcstrings` |
| **D-09** | 规则分层与两级护栏 | `RelatedCardsSystem/Cards/` 下约 1,180 个规则文件拆为 L1 静态数据表 + L2 声明式谓词 `CardFilterExpr`（构建期算池与运行期算高亮共用同一求值器）+ L3 强类型 Rust Hook（具体划分比例在阶段 3 盘点确定），静态 `match` 注册彻底淘汰运行时反射。防错按触发源分两级：**代码/规则错硬阻断编译与测试**，**新游戏数据漂移与待处置新卡走审计门 + 运行期醒目提示**，绝不在补丁日卡死日常构建 |
| **D-10** | 持久化与迁移 | 移除 Realm（占现主二进制 `__text` 32% / `4.14 MB`【实测】），改用 Rust `hs-storage` + 非 bundled `rusqlite`（通过 `SDKROOT` 链接系统 `libsqlite3.tbd`）；在旧版加一次性 JSON 导出（Realm 里的卡组与战绩 + `UserDefaults` 里的偏好设置）供新 App 首启导入 |
| **D-11** | 工程与工具链 | 最低系统版本 **`macOS 15.0`**；新 `app/` 开 Swift 6 + `SWIFT_DEFAULT_ACTOR_ISOLATION = MainActor`；Xcode 原生同步文件夹（`PBXFileSystemSynchronizedRootGroup`）彻底淘汰手工登记 `pbxproj`；Swift 第三方包（现 `Package.resolved` 共 14 条：8 个直接依赖 + 1 个传递依赖 `realm-core` + 5 个残留锁条目）**全部归零**；Rust 工具链与 `CARGO_TARGET_DIR` 固定位于 `/Volumes/GM7/rust/`，离线 `--locked` 构建（12-07 已拍板方案 B：仓库只留 `Cargo.lock`，第三方依赖源码缓存在 GM7，不做 `cargo vendor` 入库）；Debug 包亦链接优化态 Rust 核心（`opt-level = 2` + `line-tables-only`） |
| **D-12** | 仓库演进与正确性验收 | 同仓库直接在 `dev0923` 上推进（12-07 已拍板，不另拉重写分支），新增顶层 `core/` 与 `app/`，保留旧 `HSTracker/` 直至切换完成；以旧引擎离线回放导出器构建 **Golden Oracle**，新后端每批规则对齐输出最终行模型 **0 Diff** 后推进下一批 |
| **D-13** | 品牌更换（12-13 已拍板） | 全部换成自己的品牌，随重写分阶段进行：阶段 3 结束前定名，阶段 4 起 `app/` 直接用新品牌，阶段 6 改仓库名与文档。旧 `HSTracker/` 不改名（它是 Oracle 基准，阶段 6 整块删除），`core/` 的 `hs-*` crate 不动；时间表见 §8 |

---

## 1. 现状诊断、实测资源账与高优先级前端根因

### 1.1 本机硬件与运行基线【实测】

- **设备**：Mac mini M4（`Mac16,10`，10 核 CPU，**16 GB 统一内存**，物理 `2560×1440` 165Hz 面板 `Q24G2` + BetterDisplay `1920×1080 HiDPI`——GPU/WindowServer 帧缓冲与离屏合成均为真 4K `3840×2160 @ 165.00Hz`，另挂在线虚拟屏 `MAA-Game`；全屏窗口化 `FullScreenWindow`，macOS 27.3 Beta `26C5035r`）。
- **存储与内存压力**：
  - 长期未重启（19 天）空闲未开炉石时 swap 曾占 `1.27 / 2 GB`；12-05 重启后干净基线 swap 为 `0.00 MB`，`/Volumes/GM7` Spotlight 索引已确认关闭（`Indexing and searching disabled`）；
  - 内置盘 `/System/Volumes/Data` 仅余 **`23 GiB / 228 GiB`**（其中 Xcode `DerivedData` 占 `5.7 GB`）；
  - 外置盘 `/Volumes/GM7`（APFS，USB 3.2 10 Gb/s UASP）余 **`834 GiB / 954 GiB`**，存放炉石客户端（当前版本 `37.2.258741`，universal 二进制 `x86_64 + arm64`，本机以原生 arm64 运行【核实】）与 `/Volumes/GM7/rust/`（原 `1.6 GB`，其中 `target/uniffi-cli` 634 MB 已于 12-05 移入废纸篓）；
  - `~/Library/Application Support/HSTracker` 占 **`746 MB`**，其中无上限卡图缓存 `cards/` 独占 **`662 MB`**（4,287 张 jpg）、`tiles/` `77 MB`、`hstracker.realm` 仅 `1.0 MB`。

### 1.2 已核实的性能账与真正痛点

| 维度 | 现状实测 / 核实数据 | 真实影响与根因 |
|---|---|---|
| **帧率与提交开销** | **12-05 重启后同日 4K 165Hz 实战复测**（CoreAnimation `DrawableLifetime` 24 MHz 硬件时间戳，因 macOS 27.3 Beta 10-31 版 `libMTLHud.dylib` 在 `MTL_HUD_HIDDEN=1` 下不再吐 `com.apple.metal.hud` signpost）：① **对局 A/B**：不开记牌器 `146.4 fps`（`1% low 27.5`，`missed 8.7% / 12.7/s`，862.6s）；缺我方牌库 Debug `136.1 fps`（`missed 16.3%`）；完整双边牌库 Debug **`112.3 fps`**（−34.1，`1% low 21.4`，`missed 36.6% / 41.1/s`，845.2s，后期跌至 `99.7–104 fps`）；完整双边牌库 **Release `109.6 fps`**（−36.8，`1% low 23.6`，`missed 39.3% / 43.1/s`，576.3s，后期跌至 `94.8–105 fps`）【实测】。② **收藏页 A/B**（GM7 已关索引）：有 Debug 记牌器 `144.4 fps`（`>100ms 69 次/114.5s`，`phys_footprint 320 MB`）vs 无记牌器 `132.5 fps`（`>100ms 54 次/79s`）【实测】。近期 `skylight_hitch` 曾 3 次点名 `HSTracker`【核实】 | **12-05 探针 `P0–P6` 彻底破案（证伪「Debug `-Onone` 是主因」的旧推断）**：Release（`109.6`）与 Debug（`112.3`）掉帧完全同级！真凶是 **「4K 全屏 `.mask(.compositingGroup())` + 高频提交」的乘数效应**——探针 `P5` 实测仅 10 Hz 改一行字即撞掉 `9.3 帧/秒`（几乎 1:1 每次提交必掉 1 帧，`165.0 → 155.7 fps`），而双窄窗无 mask `P6` 仅掉 `1.2 帧/秒`（降 8 倍，`163.8 fps`）。收藏页翻页 ~0.6–0.7 次/秒的 `>100ms` 卡顿在无记牌器且关索引时照常出现，属炉石自身翻页加载资产问题 |
| **全屏 `.mask` 离屏合成** | `RootOverlayView` 在绝大多数时间（`maskedRects` 为空时），无条件对外层 4K 根视图挂载带 `.compositingGroup()` 的全屏 `.mask`【核实】；12-05 内存实测：局内常规 Release `phys_footprint 304 MB`、`IOSurface 11.2 MB (92 个)`，悬停放大触发遮罩瞬间 `IOSurface` 暴增至 **`19.3 MB (212 个)`**【实测】 | 静态时 `P4` 几乎不掉帧（`164.2 fps`），但**一旦叠加上任何高频提交（`P5` 仅 10 Hz 改字），全屏 `.mask` 立刻迫使 WindowServer 每提交重算整张 4K 离屏遮罩，每秒撞掉 9.3 帧**【实测】；必须在无遮罩时彻底移除全屏 `.mask` |
| **3.27 GB 内存尖峰** | 12-02 曾在 5 秒内并发触发 **3,475 次** `downloading cardArt`，进程物理内存飙升至 **`3,269.39 MB`**【实测】 | 关联卡浏览面板（`RelatedCardsBrowserPanel` / `RelatedCardsTooltipPanel`）沿用兼容 macOS 10.15 的非懒加载 `VStack + ForEach` 一次性实例化大卡池全部视图，且无下载并发限流与磁盘 LRU 封顶 |
| **`.NET 8 Mono` 常驻开销** | 同 Debug 包开关 A/B（空闲 75s `footprint`）：带 Mono `265 MB` vs 去 Mono `96 MB`，**净差 `−169 MB`**【实测】；Release 包体多占 **`67 MB`** 磁盘【实测】 | 仅服务战棋 BobsBuddy，对构筑用户 100% 负收益，加剧 16 GB 统一内存 swap 压力 |
| **卡库与二进制膨胀** | 全量 3 XML `Card` class 常驻净增 **`+31.35 MB`**、`241× collectible()` 线性扫描耗时 `94.7 ms`、`CardDefs.bin` 占 `50.65 MB`【实测】；主二进制 `__text` 中 Realm 占 **`4.14 MB`（32%）**【实测】 | 裁剪为构筑 `CardDefs.xml` + `zhCN/enUS` + 只读预烘焙紧凑结构后，内存降至 **`+1.30 MB`**、加载 `2.4 ms`、磁盘 **`6.41 MB`（−87%）**、`collectible()` `0.000 ms`【实测】 |
| **跨进程轮询浪费** | 构筑对局同时跑 6 个 16ms + 2 个 200ms `HearthMirror` watcher（~385 次/秒跨进程内存读取），其中 `choices` / `mulliganTooltip` / `specialShopChoices` 仅对战棋有效，**每秒白读 ~130 次**【核实】；离局未停 `playZoneWatcher` 且 `inMenu()` 不清 `_currentGameType`，导致收藏页仍以 62.5 Hz 读内存【核实】；`Watcher.watch()` 死循环缺 `autoreleasepool`【核实】 | 持续消耗 CPU 与 IPC；收藏页菜单循环每 0.25 s 无条件发出 15 次无同值守卫 `@Published`（`board.isShown` + 14 个 `minion.abilities`），并以每 0.25 s 一次（每秒 4 次，每次 4 个属性）同步 AX 读取炉石窗口（相对上游每 2.5 s 一次放大 10×）【核实】 |
| **日志追赶与双份留存** | 28 MB `Power.log`（231,084 行）词法解析：现状 `DateFormatter` + 13 正则链耗时 **`12,371 ms`**（`DateFormatter` 占 73%）；手写 UTF-8 字节切片仅 **`10.04 ms`**（LLVM `-O3`）~ `17.20 ms`（Swift `-O`）【实测】。每条 `GameState.` 行还双份驻留内存仅用于 HSReplay 上传【核实】 | 正常对局流式解析占比低，但中途启动记牌器、断线重连、回溯重放时产生十秒级阻塞 |
| **闭源库老化与卡库漂移** | 炉石 37.2 已出现 `HearthMirror.getDecks()` 返回 0 张卡（现靠 `Decks.log` 兜底）【核实】；客户端已更新至 `37.2.258741`，`cards-version.txt` 仍滞留在 `255790`（落后 2 个 build，hsdata 已有 `258741` tag）【核实】；炉石仅保留最近 ~5 个日志会话目录【观察】且停止读取会截断 `LoadingScreen.log`【核实】 | 上游自 3.7.2 起闭源，本 fork 再也拿不到新版 `HearthMirror`（版本永远停在当前钉住的 SHA），属持续衰减资产；缺机器校验导致卡库漂移无感发生；真实对局语料正在自然流失 |
| **并发与半态错区** | 主线程直接读日志线程正在修改的可变实体（无快照隔离）【核实】，起手换牌等操作中途可能产生瞬时区域错位【推断】，历史上亦多次引发跨线程内存竞争闪退【核实】 | 必须靠架构层的单写者状态机 + 不可变快照根治，而非零散 `main.async` 补丁 |

---

## 2. 目标架构总览：数据流、线程模型与核心不变量

### 2.1 系统端到端数据流

```mermaid
flowchart LR
    subgraph OS["macOS / Hearthstone"]
        LOGS["Power.log / Decks.log<br/>LoadingScreen.log / GameNetLogger.log"]
        WS["NSWorkspace / AXObserver<br/>NSEvent mouseMoved"]
        HM["OptionalMirrorHints<br/>(可拔插 / 场景门控 / 熔断)"]
    end

    subgraph SWIFT["Swift 前端 (app/, Swift 6, MainActor 默认隔离)"]
        ADAPT["输入适配器<br/>几何悬停 + 窗口/进程事件"]
        STORE["分面板 @Observable ViewModels<br/>按 generation 增量解码"]
        WIN["Overlay 窗口群 (1A 或 1B)<br/>+ 栅格化卡条 + 悬浮 NSPanel"]
        APPUI["卡组管理 / 战绩统计 / 局末小结 / 设置"]
    end

    subgraph RUST["Rust 后端 (core/, 业务 crate 禁用 unsafe)"]
        FFI["hs-ffi (唯一 unsafe 壳)<br/>~8 C ABI 函数 + 三缓冲 seqlock"]
        IO["hs-io<br/>kqueue + 250ms 兜底 + .hsrec 录制"]
        ENG["hs-engine + hs-rules<br/>单写者纯函数状态机 + Checkpoint 环"]
        DB["hs-carddb (include_bytes!)<br/>+ hs-storage (SQLite)"]
        RD["未来: hs-red-dragon<br/>独立搜索线程 (读 cloned GameState)"]
    end

    LOGS --> IO
    WS --> ADAPT
    HM -.->|"可选 MirrorHint"| ADAPT
    ADAPT -->|"hs_push_event(bytes)"| FFI
    FFI --> IO
    IO -->|"统一有序 InputEvent 流"| ENG
    DB <--> ENG
    ENG -.->|"clone() + 可取消"| RD
    ENG -->|"批次完成: 编码快照写三缓冲"| FFI
    FFI -->|"on_update 合并唤醒"| STORE
    STORE --> WIN
    APPUI <-->|"hs_request(bytes)"| FFI
    FFI <--> DB
```

### 2.2 线程模型（全进程仅 4 类明确职责线程）

| 线程 | 归属 | 职责与约束 |
|---|---|---|
| **Main Thread (`@MainActor`)** | Swift 前端 | 全部 AppKit 窗口操作、SwiftUI 视图更新、全局 `mouseMoved` 坐标命中测试；**永不阻塞于文件 I/O、SQLite、Mirror 或规则计算**；通过 `hs_read_snapshot` 无锁复制三缓冲字节并按面板 `generation` 选择性解码 |
| **Backend Engine Thread** | Rust `hs-app` | **唯一对局状态写者**。单线程事件循环消费 `hs-io` 的日志行与前端送入的 `InputEvent`；每批事件执行纯函数状态转移、运行规则与快照编码，写入三缓冲并通过 C 回调唤醒主线程。每批外层包裹 `catch_unwind` |
| **Async Utility Pools** | Swift / Rust | ① 图片下载与 ImageIO 后台解码队列（有界并发上限如 4 路 + 磁盘 LRU 上限）；② 若启用 `OptionalMirrorHints`，专用独立单线程执行同步 Mirror 调用，配合 200ms 看门狗熔断；③ 未来 `hs-red-dragon` 独立计算线程，每批只读 `GameState::clone()` 并支持即时取消 |
| **Storage / Cold Query** | Rust `hs-storage` | 局末结算写 SQLite、纯存储查询（卡组管理/战绩统计），由独立存储线程执行，绝不阻塞主线程；需要读取实时 `GameState` 的冷请求（如大卡池筛选/关联卡浏览）投递至 Backend Engine Thread 队列串行处理，严格保住单写者不变量 |

### 2.3 必须死守的 8 条架构不变量

1. **单写者不变量**：对局可变状态 `GameState` 只能由 Backend Engine Thread 独占修改；任何其他线程只能读取已发布的不可变快照字节或显式克隆体。
2. **确定性纯函数不变量**：`hs-engine` 严格为 `(GameState, InputEvent) -> GameState` 纯状态机——禁止读系统时钟、文件系统、随机数或全局可变状态；时间全部取自事件/日志行时间戳，设置变更亦编码为 `InputEvent`。任意 `.hsrec` 录制文件离线重放结果逐比特一致。
3. **完整批次发布不变量**：仅在一批事件处理完毕后发布一次快照，绝不发布跨动作中间半态；若某子面板输出内容未变化，其 `generation` 严禁递增。
4. **完整值语义不变量**：`GameState: Clone` 必须完整覆盖全部运行态（含 `extraInfo`、`storedCardIds`、区域锁存、计数器、奥秘候选），禁止藏匿 `Rc`/`RefCell` 或未随克隆同步的侧挂缓存；检查点回退等价于直接恢复克隆体。
5. **物理与安全隔离不变量**：Rust 域 crate 一律开启 `#![forbid(unsafe_code)]` 且禁止触碰 OS/UI API；仅 `hs-ffi` 允许 `unsafe`，仅 `hs-io` / `hs-storage` 触碰文件系统与系统库。Swift 侧禁止编写任何游戏规则或实体推导逻辑，仅持纯 UI 态（折叠、滚动、拖拽坐标、图片缓存）。
6. **Panic 隔离与零闪退不变量**：每个 C ABI 入口禁止 unwind 跨界；Engine Thread 每批事件外层均做 `catch_unwind`，捕获异常后立即将当前 `.hsrec` 落盘，本局切入降级横幅（「本局记牌已暂停，可一键导出记录」），下一局 `CREATE_GAME` 自动恢复。
7. **协议强握手不变量**：前后端冷热路径均由同一 `proto/schema.def` 生成；启动时校验 `hs_schema_hash()`，Debug 构建不一致立即断言崩溃，Release 构建停用记牌并明确告警。
8. **前台窗口稳定与无遮罩默认态不变量**：炉石对局前台期间，常驻浮层窗不做「隐藏 → 可见」切换（Space 切换强制重合成除外）；**`V3` 实测已通过**，非对局允许 `orderOut` 彻底撤窗，入局重新显示时**必须调用 `orderFrontRegardless()`**（实测仅调 `orderFront(nil)` 在非激活态下会被压在全屏炉石后隐身）；常规无遮罩状态保持 0 全屏离屏 `.mask` 缓冲。

---

## 3. Rust 后端详细设计

### 3.1 Cargo Workspace 分层（严格无环 DAG）

```text
core/
├── hs-carddb-data   # 叶子 crate：仅 include_bytes! 嵌入 CardDefs.bin（避免改查询逻辑触发约 5.5 MB 重编）
├── hs-carddb        # 只读卡库查询：排序 FNV64 cardId 索引、DbfId 二分表、collectible 位图、zhCN/enUS 文本、游戏词条
├── hs-model         # 领域类型（对局数据，可带简单读取方法）：CardIdx(u32)、DbfId(u32)、CardId、Entity、EntityInfo、EntityArena、PlayerState、Zone、ExtraInfo
├── hs-log           # 零拷贝 UTF-8 字节切片词法器：Power / LoadingScreen / Decks / GameNetLogger
├── hs-rules         # 关联卡 (L1/L2/L3)、66 种构筑计数器、奥秘推导、EffectSystem（仅依赖 hs-model + hs-carddb）
├── hs-engine        # 确定性状态机：GameState: Clone 总装（实体 + 规则状态 + 解析器内部机件）、TagChangeActions、区块栈、区域锁存、PLAY Checkpoint 环、行模型组装（依赖 log+model+rules）
├── hs-proto         # 由 xtask gen-proto 生成的统一二进制编解码器 + SCHEMA_HASH
├── hs-io            # 会话目录发现、多日志 kqueue + 250ms 兜底轮询、半行缓冲、截断重置、.hsrec 飞行录制
├── hs-storage       # SQLite 持久化（rusqlite 非 bundled，链接系统 libsqlite3.tbd）：卡组、备牌、对局战绩、分桶统计、局末小结
├── hs-app           # 运行时编排：单写者事件循环、三缓冲发布、catch_unwind 降级、冷查询分发
├── hs-ffi           # 唯一允许 unsafe 的薄壳：~8 个 extern "C" 函数 + seqlock 读取
├── xtask            # 开发工程工具：sync-cards / gen-proto / audit / hdt-diff（零 workspace 依赖）
├── hs-oracle        # Golden Oracle 对账库（仅测试与 oracle-diff 用）
├── oracle-diff      # Golden Oracle 全量对账独立 CLI 包
└── (未来扩展) hs-red-dragon  # 仅依赖 hs-model + hs-carddb，跑在独立可取消搜索线程，绝不阻塞 hs-engine
```

- **数据与机件分层（12-12 拍板方案 C）**：对局数据类型放 `hs-model`，`hs-rules` 只读这些类型；区块栈、创建期标签队列、延迟检查、`SessionState` 等解析器内部机件与总装的 `GameState` 留在 `hs-engine`，规则状态作为 `GameState` 的字段随检查点一起克隆。T2-05 曾把实体类型放在 `hs-engine/src/state.rs`，由 T2-06 第一个 commit 迁回。
- **构建优化**：App 的 Debug 构建默认链接 `opt-level = 2` + `debug = "line-tables-only"` 的 Rust 静态库，消除 Swift Debug `-Onone` 下的性能悬崖，确保日常打牌与测试下后端始终满速。
- **卡库内嵌策略**：`CardDefs.bin` 仅编构筑 `CardDefs.xml`（去掉战棋 `Bacon` 与佣兵 `Lettuce`）及 `zhCN + enUS`（约 `6.41 MB`【实测】），编译期以 `include_bytes!` 放进 `hs-carddb-data` 的只读常量段 `__TEXT,__const`【核实】，由内核按需分页，运行时净物理内存仅约 `+1.3 MB`【推断】，且彻底消除外部文件缺失或版本错配可能。（T2-02 实测：`CardDefs.bin` `5.53 MiB`；初始化后常驻 `+0.18 MB`，按 id / dbf 全量查一遍 `+3.9 MB`，读遍全部中英文名与文本即整份换入 `+6.1 MB`，见 `status.md`。）

### 3.2 输入层与飞行记录仪（`hs-io` + `hs-log`）

- **多日志汇聚**：
  - 监听炉石 `Logs/` 父目录发现最新 `Hearthstone_*` 会话目录（完全不依赖 Mirror）；
  - 同步跟踪 4 个日志文件：`Power.log`、`LoadingScreen.log`、`Decks.log`、`GameNetLogger.log`；
  - 采用 `kqueue`（`NOTE_WRITE | NOTE_EXTEND | NOTE_DELETE | NOTE_RENAME`）为主，辅以 **250 ms 低开销兜底检查**防事件丢漏或原子替换；严格按 `\n` 切行、残余半行留缓冲、文件长度缩小时自动归零偏移；
  - 启动时强制校验 `~/Library/Preferences/Blizzard/Hearthstone/log.config` 包含 `[Power]`（`Verbose=true`）、`[LoadingScreen]`、`[Decks]`；对 `GameNetLogger.log` 仅检查文件存在（客户端默认自动写入，无需往 `log.config` 塞冗余节；若未来版本不再默认输出再由提示引导补齐）。
- **纯日志关键能力闭环**：
  - 排队选牌与卡组/备牌：`Decks.log` 的 `Finding Game With Deck:` 4 行块（卡组名、`# Deck ID:`、deckstring）+ `GameNetLogger.log` 的 `GameMgr.ChangeFindGameState()` 状态机；
  - 模式/赛制：`Power.log` 的 `GameType=` / `FormatType=`；
  - 双方身份：开局手牌带 `cardId` 的控制者为我方，在排队动作排空前确定；
  - 玩家名与观战：`PlayerID=..., PlayerName=...`、`Begin Spectating` / `End Spectator`；
  - 场上入场序号：进场单调计数 `boardOrderCounter` + `ZONE_POSITION`。
- **飞行记录仪兼语料库（`.hsrec`）**：
  - Swift 侧传入的非日志事件（进程启停、窗口几何、悬停、设置变更、可选 Mirror 提示）与日志行一起按单调序号归并进同一 `InputEvent` 流；
  - 每局结束将本局日志切片 + 非日志事件流打包写入 `/Volumes/GM7/hstracker-corpus/<YYYY-MM>/<game_id>.hsrec`（单局约 2 MB，年增约 7 GB【推断】，GM7 空间充裕）。同时作为 bug 一键离线复现包与长期回归测试语料。

### 3.3 单写者状态机、Checkpoint 回溯与 `ExtraInfo`（`hs-model` + `hs-engine`）

- **紧凑实体存储**：`EntityArena` 连续存储实体及动态 Tag 表，保留区域锁存（`ZoneLatches`：`created`/`shuffledIntoDeck` 等）、`storedCardIds`（供食魂者之镰 / 受缚之魂关联卡读取）以及强类型 `ExtraInfo`：
  ```rust
  pub enum ExtraInfo {
      None,
      Incindius { turn_played: i32, counter: u16 },
      Assembled { first_half_dbf_id: DbfId, second_half_dbf_id: DbfId }, // 0 = 自身那一半（12-06 按 Oracle 结构改正）
  }
  ```
  `ExtraInfo` 作为值类型直接内嵌于实体与输出行模型，`Clone` 与 `Eq`/`Hash` 由编译器自动派生，从结构上杜绝历史上的复制丢失与分组键遗漏。
- **`PLAY` 块级 Checkpoint 环**：单局 300–500 个实体含完整 Tag 表约占 100–300 KB【推断】，因此在每逢 `BLOCK_START BlockType=PLAY` 时向内存环形缓冲克隆一份 `GameState`，**保留最近 8–16 步（约 1–5 MB【推断】）**。触发半稳定传送门等 Rewind 机制时直接 O(1) 滚回对应检查点（不需要 `RewoundEntityCreationFilter`，旧版它只用于 HSReplay 上传日志），彻底消灭几十 MB `Power.log` 从头重读与 `ignoredTimeRanges` 同毫秒吞行风险。
- **后端完成全部视图数据归并**：分区卡表（牌库/手牌/已打出 + 顶/底牌 + 备牌 + 关联卡）、同名卡按 `ExtraInfo` 分行与排序、奥秘候选过滤、66 种计数器按事件类型精准订阅更新、全局效果、对手可能持牌、悬停卡协同高亮与关联卡网格计算**全部在后端完成并直接写入快照**，主线程零规则计算。

### 3.4 统一生成式二进制协议与极简 C ABI（`proto/schema.def` + `hs-proto` + `hs-ffi`）

- **单一 Schema 源**：使用一份独立声明式纯文本 Schema 文件 `proto/schema.def`（定义全部 `struct` / `enum` / 热快照面板与冷请求响应），由 `cargo xtask gen-proto`（零 proc-macro、零 `syn`）同步生成：
  1. `core/hs-proto/src/generated.rs`（Rust 类型 + 编解码器）
  2. `app/Sources/Generated/Proto.swift`（Swift `Sendable` 值类型 + 解码器）
  3. 两端一致的 64-bit `SCHEMA_HASH` 常量。
  生成物全部入库。
- **编码与快照布局**：
  - 位置式定长小端二进制（u8 enum tag + 小端整型 + u32 长度前缀 UTF-8/数组），冷热路径统一，零 JSON/Codable 双写漂移；
  - 热快照帧结构：`[magic, schema_hash, version, panel_count, (panel_id, generation, offset, len) × N, payload_0, ..., payload_{N-1}]`；
  - 子面板按功能独立赋予 `generation: u64`：`playerTracker`、`opponentTracker`、`secrets`、`playerCounters`、`opponentCounters`、`playerEffects`、`opponentEffects`、`playerResources`、`opponentResources`、`turnTimer`、`boardHud`、`opponentHand`、`hoverTooltip`、`sessionState`、`syncAlerts`。Swift 仅解码 `generation` 发生变化的面板；
  - 静态卡牌信息通过 `CardIdx(u32)` 引用（与 `DbfId(u32)` 统一宽型，无上限隐患，单快照仅多 ~160 字节），Swift 侧按需调 `hs_card_info(idx)` 并本地缓存，避免热路径反复传递/分配中文字符串。
- **极简 C ABI（~8 个函数，手写 ~20 行 `hs_core.h`）**：
  - `hs_create(config_bytes)` / `hs_destroy(handle)`
  - `hs_set_callback(handle, ctx, on_update_fn)`
  - `hs_push_event(handle, ptr, len)`
  - `hs_read_snapshot(handle, out_buf, cap) -> needed_or_written`
  - `hs_request(handle, req_ptr, req_len, out_buf, cap) -> needed_or_written`（冷路径：卡组 CRUD、战绩分桶查询、局末小结、大卡池筛选、设置读写；**严禁在主线程调用**——Swift 侧统一在后台 `Task` 中调用后切回 `MainActor`；后端自动分派：需要读取对局状态的请求投递到 Engine Thread 队列串行处理以保单写者不变量，纯存储请求交由 Storage 线程执行）
  - `hs_card_info(card_idx, out_buf, cap)`
  - `hs_schema_hash() -> u64`
- **零锁交付机制**：后端写入三缓冲 + 原子 seqlock；`on_update(ctx, version)` 回调内仅做一次原子 CAS（若未标记待拉取则置位并派发一次 `DispatchQueue.main.async`），天然合并突发事件，主线程无锁拷出最新完整快照。

### 3.5 SQLite 存储与 Realm 一次性迁移（`hs-storage`）

- 采用非 bundled `rusqlite`（构建脚本通过 `xcrun --show-sdk-path` 显式传 `SDKROOT` 链接 macOS SDK 的 `libsqlite3.tbd`），`hs-storage` 保持 `#![forbid(unsafe_code)]`。
- 表结构覆盖：卡组表（含版本、赛制、卡表、E.T.C. 备牌关联表）、对局记录表（按现有 Realm `GameStats` 共 28 个持久化字段【核实】逐字段映射：构筑相关的全部字段如 `game_type`/`format_type`/`opponent_class`/`result`/`coin`/`turns`/`note`/双方玩家名/`wasConceded`/`hearthstoneBuild`/`hsDeckId`/`cardback`/`season`/时间戳/持续时长/套牌版本/可选段位与星级全部保留，竞技场/战棋/佣兵专属字段丢弃）、用户偏好表。支持按「对局模式 + 赛制（标准/狂野/经典/幻变）」实时分桶聚合战绩与局末小结查询。
- **数据迁移**：在旧版 `dev0923` 增设一次性「导出全部卡组、历史战绩与偏好设置为 JSON」入口（因 Rust 无法直接读取 `.realm`），新 App 首次启动自动导入并校验记录条数与逐字段抽样一致。
- **偏好设置迁移**（12-13 已拍板）：旧设置存在 `UserDefaults`（域 `net.hearthsim.hstracker`，键定义在 `HSTracker/Core/Settings.swift` 与 `Fork/Settings+Fork.swift`），随同一份 JSON 导出，导入「用户偏好表」。阶段 5 先列旧键 → 新键对照表：新 App 仍有的功能（含浮层位置与缩放）逐项迁移；已砍功能的键，以及 HSReplay / 试用登录凭据不迁，在表里注明原因。旧版没写过的键用旧版默认值；导入时遇到对照表外的键要列出来，不静默丢弃。

---

## 4. Swift 前端详细设计（无卡顿 + 视觉/交互 100% 保真）

### 4.1 窗口形态：独立探针实测结果与最终定论（已锁定 **1B 无默认全屏 `.mask`**）

2026-12-05 已使用独立 AppKit 探针（`scripts/overlay-probe/OverlayProbe.swift` + `scripts/overlay-probe/run_probe_suite.sh`）在练习模式静止棋盘（4K 165Hz 固定、非 VRR，并拍下 `CGWindowList` 确认 `#1 OverlayProbe layer=1` 稳压 `#3 Hearthstone layer=0`）完成全部实测（45 秒/档，每档约 7,400 帧）【实测】：

| 探针 | 窗口配置 | Avg FPS | 1% Low | 0.1% Low | Med / P99 (ms) | Miss% (次/s) | 结论 |
|---|---|---:|---:|---:|---:|---:|---|
| **P0** | 不开探针（38.6 s） | `164.0` | `100.9` | `35.4` | `6.06 / 6.06` | `0.4% (0.6/s)` | 当日静止棋盘裸跑基线 |
| **P1** | 1 个 `1×1 pt` 透明置顶窗 | **`165.0`** | `162.8` | `144.3` | `6.06 / 6.06` | **`0.0% (0.0/s)`** | 存在叠加窗本身零固定代价 |
| **P2** | 左右 2 个 `171×1080 pt` 静态窗 | **`164.9`** | `154.5` | `96.2` | `6.06 / 6.06` | `0.1% (0.1/s)` | 双窄窗基准满帧 |
| **P2b** | **6 个**紧贴内容静态小窗 | **`165.0`** | **`165.0`** | **`165.0`** | `6.06 / 6.06` | **`0.0% (0.0/s)`** | 窗口数增至 6+ 在 M4 上真·零成本 |
| **P3** | 1 个 `1920×1080 pt`（4K 全屏）静态无 mask | **`164.6`** | `135.7` | `72.2` | `6.06 / 6.06` | `0.2% (0.3/s)` | 与 `P2` 仅差 `0.18%`，静态面积不敏感 |
| **P4** | P3 + 静态全屏 `.mask(.compositingGroup())` | `164.2` | `110.0` | `77.0` | `6.06 / 6.06` | `0.5% (0.8/s)` | 静止时全屏 mask 仅微增抖动 |
| **P4b** | P2 + 局部 `CAShapeLayer` even-odd mask | **`164.5`** | `127.2` | `82.5` | `6.06 / 6.06` | `0.3% (0.5/s)` | 局部窄窗 `CAShapeLayer` 挖洞几乎零代价 |
| **P5** | **P4（全屏 + 全屏 `.mask`）+ 10 Hz 改 1 行字** | **`155.7`** | **`82.5`** | `82.5` | `6.06 / 12.12` | **`6.0% (9.3/s)`** | **每提交 1 次几乎必撞掉 1 帧 165Hz vsync** |
| **P6** | **P2（双窄窗、无 mask）+ 10 Hz 改 1 行字** | **`163.8`** | `96.4` | `82.5` | `6.06 / 6.06` | **`0.7% (1.2/s)`** | 去掉全屏 mask + 窄窗，丢帧狂降 **8 倍** |
| **V1 / V2 / V3** | 炉石前台全屏下：① `V1` resize/move；② `V2` 浮窗 `orderOut ↔ orderFrontRegardless`；③ `V3` 全屏主浮层 `orderOut → orderFrontRegardless` | — | — | — | — | — | **三项全通过 ✅**；实测证实后台非激活 App **必须用 `orderFrontRegardless()`**，仅调 `orderFront(nil)` 会压在炉石后面隐身 |

**最终定论（已锁定）**：
1. **`P3` (`164.6`) 与 `P2` (`164.9`) 差仅 `0.18% ≤ 2%` → 采用方案 1B（单透明窗）**，且因 `V3` 通过，**非对局期间 `orderOut` 彻底撤窗，入局时调用 `orderFrontRegardless()` 显现**。
2. **铁律：严禁默认挂载 4K 全屏 `.mask(.compositingGroup())`**（`P5` 证实 10 Hz 提交即掉 `9.3 帧/秒`）。无遮挡时全系统 0 离屏遮罩；真实相交时，小组件隐藏，卡条槽按需挂局部 `CAShapeLayer` even-odd 遮罩（`P4b = 164.5 fps`）。
3. **高频动态隔离**：利用 `P2b`（6 紧贴小窗 `165.0 / 0.0%` 零成本）与 `P6`（窄窗 10 Hz 丢帧仅为全屏+mask 的 1/8）结论，回合计时器等周期性刷新组件严格与全屏根视图隔离（必要时放独立小窗），确保全屏单窗仅在真实游戏事件导致对应面板 `generation` 变化时才提交重绘。

### 4.2 构筑浮层组件空间归属表（逻辑分辨率 1920×1080 pt）

| 组件 | 默认坐标（pt） | 当前本机设置 | 可拖 | 1A-7 合并归属 |
|---|---|---|---|---|
| 对手卡条（含坟场详情、对手卡组链接、DeckLens） | 左缘 | `{0,0},{171,945}` | 是（含缩放） | **W1 左槽窗** |
| 我方卡条（含坟场详情、DeckLens） | 右缘 | `{1749,0},{171,1080}` | 是 | **W2 右槽窗** |
| 奥秘面板 | `x≈288, y≈54`，高 ~432 | 默认 | 设置项 | **W1 右扩至 `x 0–500`**（或按 P2b 单开） |
| 双方计数器 ×2 | `x≈1215`；我方顶 `y≈739`，对手底 `y≈317` | 默认 | 是 | **W3 英雄列窗**（中间偏右 ~180×1080，若面积敏感拆上/中/下三段） |
| 双方全局效果 ×2 | 我方 `x≈1205, y≈808`；对手 `x≈1193, y≈283` | 我方已自定义 | 是 | **W3** |
| 双方最大资源 ×2 | 我方 `x≈1323, y≈1032`；对手 `x≈1291, y≈47` | 对手已自定义 | 是 | **W3** |
| 回合计时器 ×3 | `x≈1277, y≈481`，间距 42/48 pt | 默认 | 是 | **W3** |
| 双方场攻图标 ×2 | `x≈607`；我方 `y≈730`，对手 `y≈242` | 默认 | 是 | **W4 左侧英雄列窗** |
| 对手手牌标记 | 顶部对手手牌上方 | 默认 | 否 | **W5 顶部窄条窗** |
| 入场序号徽标与场面悬停槽 | 双方随从各一行 | 默认 | 否 | **W6 棋盘双细条窗** |
| 大卡预览、组装牌拼合图、备牌悬浮、关联卡网格、大卡池浏览、Toast | 跟随悬停/触发位置 | 默认 | — | **W7 独立 `NSPanel`**（沿用现行模式；趣闻浮窗已拍板默认砍掉） |

### 4.3 遮罩策略、渲染引擎与鼠标/几何跟踪

- **零默认离屏遮罩**：
  - 绝大多数时间（无游戏大卡/发现/弹窗遮挡时【推断】），**全系统 0 离屏遮罩层**；
  - 发生遮罩矩形相交时：小组件（场攻、入场序号、手牌标记、计数器、效果、计时器）直接将相交子视图 `opacity = 0`；左右卡条窗仅在真实相交的几百毫秒内挂载局部 `CAShapeLayer`（even-odd 路径）或按 P4b 结果做轻度透明退避，绝不把整条记牌器设为 `alphaValue = 0` 引起整栏闪烁。
- **卡条渲染与视觉 100% 一致**：
  - 沿用现有自研 SwiftUI 分区卡条、现有的卡条增删与数量变化动效（`TrackerMotion`）及单行位图栅格化（`TrackerRowRaster`，按外观键缓存单张位图，折平阴影/渐变/裁剪层）；
  - 全部 ViewModel 改为 macOS 14+ `@Observable`，**每个面板一个独立模型**，只有对应面板 `generation` 变化才写入属性；卡片行使用含 `ExtraInfo` 的稳定身份键，未变行零重绘；
  - **下沉 `CALayer` 的量化触发条件**（Release 包 + 新后端回放模式 10× 速喂 `Power.log` 压测）：① 单快照主线程应用耗时 p99 > 1 ms；或 ② CA 提交次数 > 快照次数；或 ③ 探针 `P6` 相对 `P2` 掉帧 > 2%。仅在满足任一条时，单独将**卡条列表视图**下沉至 `CALayer`，其余面板不动。
- **高回报率鼠标与悬停**：
  - 因浮层窗设置 `ignoresMouseEvents = true`，点击穿透窗收不到 `NSTrackingArea` 事件，故保留全局 `mouseMoved` 监听；
  - 回调内**禁止直接触碰 SwiftUI 状态**：仅读 `NSEvent.mouseLocation` → 在预计算的屏幕坐标命中索引（≤ 200 矩形，~100 ns）线性扫描 → **仅当命中目标发生变化时**发出 `InputEvent::Hover` 给 Rust（不用 16ms 节流以免引入延迟）；
  - 窗口几何采用 `NSWorkspace`（前后台/进程）+ `AXObserver`（移动/缩放），仅当 AX 返回错误时按需调用 `CGWindowListCopyWindowInfo(.optionIncludingWindow, cachedWindowId)`（单窗查询），彻底取消定时全桌面窗口枚举。
- **图片加载与缓存**：
  - 关联卡浏览与悬浮网格全部使用 `LazyVGrid`，后台下载队列设硬并发上限（如 4 路）+ 内存 LRU（256 项）+ 磁盘 LRU 体积上限（默认 100 MB，用户可调）+ 404 负缓存，根除 3.27 GB 内存尖峰与 662 MB 缓存膨胀。

### 4.4 `InGameHoverSource` 端口与可选 `OptionalMirrorHints` 模块

- **架构硬隔离**：Rust 后端不认 Mirror；Swift 前端定义统一输入协议 `InGameHoverSource`，将游戏内悬停与模态状态转为 `InputEvent`。
- **双实现并存、默认可无 Mirror 编译**：
  1. **内置几何兜底源（零闭源依赖）**：覆盖**卡条自身悬停**（精确）、**发现 / 组装选项**（居中固定版式，高准确度）、**场面随从**（复用现有 `BoardMouseOverDetection` 几何检测），以及**手牌扇形与奥秘/任务区**（趁 `HearthMirror` 仍存活时在 `dev0923` 后台静默记录校准样本拟合参数，并输出客观一致率；若近似低于阈值则在设置页明确提示）。
  2. **可选 `OptionalMirrorHints` 模块**（独立单目录，全量包裹 `#if canImport(HearthMirror)`，无 framework 时项目照常编过）：
     - **严格场景门控**：发现/组装仅在 `Power.log` 存在未决 `ENTITY_CHOICES`/组装态时读取；`BigCard` 仅在几何初筛判定光标位于手牌、场面、奥秘/任务区时读取；好友列表/ESC 菜单仅 200 ms 读这两个布尔字段；段位每局仅读一次；首页经验条仅在主界面每 1 s 读一次。将对局跨进程读频从 ~385 次/秒压至**平时约 5 次/秒、悬停手牌峰值约 60 次/秒**【推断】；
     - **防卡死熔断**：闭源同步调用无法做真硬超时，因此全部 Mirror 读取运行在专用单线程上，看门狗监测单次调用超过 **200 ms** 或连续失败 N 次即标记熔断，**此后永不再派发新调用**、自动退回几何兜底源；主线程与 Engine 线程永不等待 Mirror；**应用退出时严禁在主线程调用 `MirrorHelper.destroy()`**——从架构上根治开局时同步读 Mirror 卡住与退出时 `destroy()` 无超时卡住这两类问题。

---

## 5. 新卡与新词条维护管线与防错工程机制

### 5.1 单一同步命令 `cargo xtask sync-cards`

每次国服客户端更新后，执行一条命令即可完成全量数据同步与变更审计（**12-06 用户拍板：全体系只有两个联网步骤，都只在用户手动执行时联网、下载只落 GM7——① `sync-cards`，仅访问 `github.com` 拉取 hsdata / HearthDb 并走本机代理；② `scripts/build-rust.sh fetch`，仅在新增或升级 Rust 依赖时跑，经本机代理拉 crates.io。工具链组件（如 `clippy` / `rustfmt`）不在 `fetch` 内，下载前须先报组件与大小、经用户同意。其余全部构建与测试步骤 100% 离线**）：

1. **数据源定位**：
   - 编译期读取 `/Volumes/GM7/Applications/Hearthstone/Hearthstone.app/Contents/Info.plist` 的 `CFBundleVersion` 获取本机客户端 build；运行期比对 `Power.log` 的 `BuildNumber=`；
   - 拉取 `HearthSim/hsdata` 对应 build tag 的单一 `CardDefs.xml`（不拉战棋 `Bacon` / 佣兵 `Lettuce`）；`GameTag` / `CardSet` 等枚举由仓库 `HSTracker/Logging/Enums/*.swift` 解析生成（T2-02 实施），开源 `HearthDb` 的 `Enums.cs` 只在可选的 `--fetch` 路径拉取；
   - 读取国服客户端 `/Volumes/GM7/Applications/Hearthstone/Strings/zhCN/GLOBAL.txt` 提取官方中文游戏词条（`GLOBAL_CARD_SET_*`、关键词、职业名等）直接写入卡库，**彻底告别 `.xcstrings` 手动加词条 key 与 `--allow-new-key` 流程**。
2. **自动代码与数据产物**：
   - 生成预烘焙 `CardDefs.bin`（排序 FNV64 索引、DbfId 表、`collectible` 位图、zhCN/enUS 文本、游戏词条、L1 静态卡池、L2 预编译谓词字节码）；
   - 生成强类型常量与枚举：`cards::<CARD_ID>`（**以永不改动的 `cardId` 命名**，英文/中文名写进 doc comment，防止暴雪改英文卡名制造无意义编译错误）、`CardSet`、`GameTag`、`DbfId(u32)`、`CardIdx(u32)`（编译期杜绝 `dbfId`/`cardId`/`idx` 混用）；
   - 自动向 `rules/ledger.toml` 追加本 build 新增可收藏卡条目，标记 `status = "pending"` 并按卡面关键词（发现/随机/你的牌库/本局对战中/发掘/灌注/组装等）标注高/低风险优先级；
   - 自动输出 **更新差异审计报告**：新增系列、新增/变号 `GameTag`、费用/种族/法术派系/文本发生变更且已绑定规则的旧卡清单、以及与开源 HDT `RelatedCardsSystem`/`CounterSystem` 的 **规则覆盖差集清单**（白捡的外部覆盖率预言机）。

### 5.2 关联卡三层实现与零静默失效

`RelatedCardsSystem/Cards/` 下共约 **1,180 个规则文件**（含固定卡表、动态条件规则、牌库高亮与随机生成池）。三层划分的具体比例在阶段 3 全量盘点后确定，下表为当前架构估计：

| 层级 | 估算规模 | 载体 | 注册与执行机制 |
|---|---|---|---|
| **L1 静态卡池表** | 约半数（固定卡表） | `rules/static_pools.toml` | 声明源 `CardId` 与目标 `CardId` 列表，构建期烘焙进 `CardDefs.bin` |
| **L2 声明式谓词** | 约三成（含大部分 `ICardWithHighlight` 与条件池） | `rules/predicates.toml`（`CardFilterExpr` AST） | 表达区域/类型/费用比较/派系/种族/关键词/计数器联动；**构建期算静态池与运行期算高亮共用同一套求值器** |
| **L3 自定义 Hook** | < 100 条（苔丝、星空投影球、镰刀、组装牌等） | `core/hs-rules/src/hooks/*.rs` | 静态路由表编译为单一 `match card_id { ... }` 分派函数 + `#![deny(unreachable_patterns)]`，**重复注册即编译报错，彻底消灭运行时反射** |

### 5.3 按触发源划分的两级机器护栏（既防错、又绝不在补丁日卡死构建）

| 级别 | 触发源 | 机器检查内容 | 失败行为 |
|---|---|---|---|
| **第一级：硬阻断门**（`cargo build` / `cargo test`） | **我们自己的代码或规则改动** | ① 规则引用不存在的 `CardId`/`DbfId`；② 同一 `CardId` 重复注册；③ 自有领域枚举（`Zone`/`Step`/`InputEvent`/协议枚举）漏 match 分支；④ `proto/schema.def` 与入库生成物不一致或跨语言 Golden 字节往返失败；⑤ `ExtraInfo` 新增字段未进入卡条分组键（属性测试）；⑥ 构筑卡池混入非可收藏/非构筑卡（未显式白名单）；⑦ **上一个 build 已有卡牌**的文本格式化残留 `&`/`$`/`#`/`[x]`/`{0}`/`@` | **直接阻断编译或测试失败**，零静默漏网 |
| **第二级：审计门**（`cargo xtask audit --strict` + 运行期提示） | **上游新游戏数据变动** | ① `carddb` build 落后于本地客户端 `Info.plist` / `Power.log`；② `CardSet`/`GameTag` 新增枚举项（生成枚举自带 `Other(u32)` 兜底，绝不因新数据打断编译）；③ 新 build 卡牌文本出现未识别的新标记语法或缺失 zhCN 回退 enUS；④ 新系列归属赛制待确认；⑤ `rules/ledger.toml` 存在 `pending` 新卡或与 HDT 存在未处置差集 | 日常编译**不阻断**（允许补丁日立刻更新卡库先打牌），同时输出醒目告警并在 **Dock 菜单与设置页常驻提示「卡库落后 / N 张新卡待处置」**；新拓展包规则收尾时跑 `audit --strict` 强制清零 |

### 5.4 Golden Oracle 自动化对账与语料体系

- **导出器**：基于现有 `dev0923` 的 `LogFallbackTests`（纯日志、关闭 Mirror，已有 15 份 fixture / 15 局）封装离线导出驱动，在每个 `BLOCK_END` **完全排空旧引擎延迟队列**（待定玩家动作、16ms 合并器、`main.async`）后，导出**最终渲染层行模型**（含 `PlayerCardZones` 分区、同名按 `ExtraInfo` 分行、排序、后缀、奥秘、66 种计数器、高亮、关联卡，并对 `CREATED_BY_` base64 JSON 按键规范化排序）。
- **验证口径**：新后端每迁完一块逻辑即在秒级 `cargo test` 中跑完全部语料，对照 Oracle 要求 **0 Diff**（经确认有意修复的历史 bug 单独登记白名单）。新拓展包未出现在旧语料中的机制，由 `.hsrec` 实战录制文件截取场景测试补齐。

---

## 6. 工程结构、构建体系与极简新规则建议

### 6.1 目录结构与构建约束

```text
HSTracker/
├── proto/schema.def         # 唯一跨语言协议 Schema
├── rules/                   # L1 静态池、L2 谓词、ledger.toml 新卡处置台账
├── core/                    # Rust Cargo Workspace（GM7 缓存 + Cargo.lock 离线锁定，12-07 已拍板方案 B）
├── app/                     # 新 Swift 6 Xcode 工程（同步文件夹，macOS 15.0+）
│   ├── Sources/             # PBXFileSystemSynchronizedRootGroup（含 Generated/Proto.swift）
│   └── OptionalMirror/      # 仅方案 A 存在，全量 #if canImport(HearthMirror)
├── scripts/
│   ├── build-rust.sh        # 显式指定 GM7 RUSTUP_HOME/CARGO_HOME/CARGO_TARGET_DIR + SDKROOT + --offline --locked
│   ├── build.sh             # 统一受限环境构建入口（Debug/Release）
│   └── test.sh              # cargo test + xtask 协议/规则校验 + Swift 测试
├── docs/rewrite/blueprint.md
└── HSTracker/               # 旧代码保留至阶段 6 切换完成（供 Oracle 导出），切换后整块删除
```

- **彻底告别手工改 `project.pbxproj`**：`app/` 全面使用 Xcode 原生 `PBXFileSystemSynchronizedRootGroup`，增删 `.swift` 文件自动入组，无需 XcodeGen，也不受纯 SwiftPM 难打完整 `.app` 包束缚。
- **Swift 第三方包归零**：删除 `Package.resolved` 中全部 14 条依赖（8 个直接依赖：Realm、Sentry、Mixpanel、Sparkle、AppMover、OAuthSwift、SwiftyBeaver、swift-atomics；1 个传递依赖：`realm-core`；5 个历史残留锁条目：`erik`、`kanna`、`filekit`、`brightfutures`、`swifter`）；日志改原生 `os.Logger` + 极简滚动文件 sink，原子同步改 macOS 15 原生 `Synchronization`。
- **Rust 依赖白名单**（12-06 用户放开：工程上怎么方便怎么来，清单见 `stage2/README.md` 第 6 节）：运行期依赖保持精简（`rusqlite` 非 bundled、`memchr` 等），`serde` / `serde_json` / `quick-xml` 限测试与 `xtask`；构建一律离线 `--locked`（12-07 已拍板方案 B：第三方源码放 GM7 缓存，仓库只留 `Cargo.lock`），所有 Rust 工具链与 `target/` 严格留在 `/Volumes/GM7/rust/`，不向仅余 23 GiB 的内置盘写构建产物。

### 6.2 旧规则下沉对照（能用机器强迫的绝不写进文档）

| 历史文档规则 | 新项目承载方式（替代文档约束） |
|---|---|
| 新增 `.swift` 必须在 `project.pbxproj` 手工登记 4 处 | **作废** — Xcode `PBXFileSystemSynchronizedRootGroup` 原生同步 |
| 关联卡/计数器依赖运行时反射，漏登记静默失效 | **编译器 + `xtask`** — 静态 `match` + `#![deny(unreachable_patterns)]` + `rules/ledger.toml` 审计门 |
| Watcher 回调必须 `main.async`、同 block 提交、禁 `main.sync` | **编译器 + 架构** — 单写者快照 + Swift 6 `SWIFT_DEFAULT_ACTOR_ISOLATION = MainActor` |
| `QueueEvents.isInQueue` 不得出现在对局路径 | **类型系统** — 排队态与对局态为 `hs-engine` 互斥枚举变体 |
| 严禁业务层误写跨语言字段漂移 / `ExtraInfo` 丢失 | **生成器 + 属性测试** — `xtask gen-proto` 字节校验 + 跨语言 Golden + `ExtraInfo` 分组键属性测试 |
| 长串无代理/极简 PATH `xcodebuild` 命令 | **封装脚本** — 统一调用 `scripts/build.sh` / `scripts/test.sh` |
| 游戏新词条手改 `.xcstrings` + `--allow-new-key` | **自动生成** — 游戏词条由 `sync-cards` 从 `GLOBAL.txt` 直出进卡库；仅剩余极少量 App UI 词条在测试阶段自动跑校验 |
| `BobsBuddy` / `HearthDb` / `NET_VERSION` / 上游合并规则 | **彻底删除** — 随 .NET 8 与上游断供永久归档 |

### 6.3 新 `AGENTS.md` 定稿草案（≤ 11 条，仅留机器管不到的硬边界与已确认习惯）

```markdown
# AGENTS.md

个人自维护 macOS 炉石构筑记牌器：Rust 后端 (`core/`) + Swift 6 前端 (`app/`, macOS 15.0+)。

## 架构硬边界
1. Swift 前端严禁包含任何游戏规则、实体推导或状态机逻辑；所有对局状态只能由 `core/hs-engine` 单写者推进并经快照单向交付。
2. `core/` 业务 crate 禁止移除 `#![forbid(unsafe_code)]`，`unsafe` 仅允许存在于 `core/hs-ffi`。
3. 严禁让任何闭源库（含 `HearthMirror`）成为核心或编译强依赖；可选适配代码必须隔离在 `app/OptionalMirror/` 且在无 framework 时可完整编译。
4. 跨语言数据结构只改 `proto/schema.def` 并运行 `cargo xtask gen-proto`，禁止手改生成物。
5. 炉石对局前台期间禁止对常驻浮层窗做「隐藏 → 可见」切换（Space 切换强制重合成除外）；非对局 `orderOut` 切回时必须用 `orderFrontRegardless()`；默认状态禁止挂载 4K 全屏离屏 `.mask`。

## 构建与更新流程
6. 构建与测试统一走 `scripts/build.sh` 与 `scripts/test.sh`（离线受限环境，Rust 工具链与 `CARGO_TARGET_DIR` 严格位于 `/Volumes/GM7/rust/`，不向内置盘写 Rust 产物）。
7. 跟随游戏更新只走 `cargo xtask sync-cards`（联网仅连 github.com）；新增或升级 Rust 依赖只走 `scripts/build-rust.sh fetch`（联网仅连 crates.io）；除这两个手动步骤外一律离线，规则收尾必须通过 `cargo xtask audit --strict`；迁移或修改核心规则必须通过 Oracle 回归测试零差异。

## 协作与仓库习惯（2026-12-05 已拍板）
8. Conventional Commits 前缀；commit 不带任何 `Co-Authored-By:` 署名行；commit / PR / 评论中严禁出现会话链接、项目线程链接或 `Generated with/by` 字样。
9. `docs/` 使用中文；不再维护流水账式 `PLAN.md`，只维护一页不超过一屏的 `docs/rewrite/status.md`（当前阶段、退出标准进度、下一步、待拍板问题），**每次收工必须更新它**。
10. 未经用户确认，不自动下载大型运行时或向内置盘引入百 MB 级外部工具链。
```

---

## 7. 功能全景对照（保留 / 差异）与物理删除清单

### 7.1 保留功能与现行版本差异一览

| 功能域 | 保留内容（全部构筑能力无减法） | 与现行 `dev0923` 的差异 |
|---|---|---|
| **自研卡条与 Overlay** | 分区卡条（牌库/手牌/已打出 + 段头折叠 + 滚轮滚动）、单行位图栅格化（`TrackerRowRaster`）、现有的卡条增删与数量变化动效（`TrackerMotion`）、关联协同高亮、状态图标、骷髅仅标死亡随从、顶/底牌 `DeckLens`、坟场详情浮窗、对手卡组链接面板、Overlay 解锁拖动与缩放 | 视觉与交互保持一致；底层改由 Rust 快照驱动 + `@Observable` 按面板 `generation` 刷新；默认取消全屏离屏 `.mask`，高回报率鼠标下零重绘风暴 |
| **关联卡牌与 `ExtraInfo`** | `RelatedCardsSystem/Cards/` 下全部约 1,180 个规则文件（含牌库高亮、随机生成池、发掘、组装牌效果半边、依赖计数器的相对费用池）、Outfinder 开关与统计、右键大卡池浏览面板、悬浮备牌（E.T.C.）、组装牌两半拼合卡图与按两半分行、伊辛迪奥斯计数后缀、食魂者之镰/受缚之魂 | 大卡池浏览改为真 `LazyVGrid` + 并发限流 + 磁盘 LRU 封顶（根治 3.27 GB 内存尖峰）；全部规则在后端算好随快照下发，不再在主线程全表遍历；彻底淘汰启动期反射扫描 |
| **局内辅助组件** | 66 种构筑计数器（按事件精准订阅）、构筑 `EffectSystem` 全局效果、奥秘面板与触发排除、回合计时器、对手手牌标记、场上攻击力总和、场上入场序号、Toast 提示 | 入场序号改由纯日志 `boardOrderCounter + ZONE_POSITION` 驱动（动画/拖拽瞬间有极短微差，省去 62.5 Hz 跨进程读内存）；计数器不再每条 tag 广播给 83×2 实例 |
| **游戏内悬停与模态联动** | ① 悬停记牌器卡条 → 协同高亮、备牌、组装牌、关联卡网格（100% 原生无差异）；② 悬停游戏内手牌/随从/奥秘/发现/组装 → 协同高亮与 Outfinder 浮窗 | **已拍板方案 A（条件降级）**：通过场景门控 `OptionalMirrorHints` 保留精确悬停联动、好友遮罩、首页经验条与段位自动记录；**若到阶段 4 时 Mirror 仍失效则直接跳过该模块、等效切入方案 B**（几何兜底） |
| **趣闻浮窗（`FlavorTextView`）** | **默认砍掉**（暂不迁移） | 实现极便宜，后续需要随时可低成本加回 |
| **卡组、排队与战绩** | 排队即时显示当前卡组与备牌、卡组管理器（新建/编辑/法力曲线/剪贴板与文件 deckstring 导入）、按模式与赛制（标准/狂野/经典/幻变）分桶的卡条战绩与统计窗口（含 `LadderTab`）、局末小结窗（多屏按炉石所在屏居中 + 延迟 1s 弹出 + `moveToActiveSpace`） | 排队与卡组识别完全走 `Decks.log + GameNetLogger.log`（比 37.2 已失灵的 Mirror 更稳）；存储由 Realm 换 SQLite（首启按构筑字段无损迁移历史数据）；方案 B 下战绩不含段位/星级字段，**`LadderTab` 照常可用**（用户可手动选段位/星级，仅不再根据历史自动预选当前段位） |
| **系统与本地化** | 简体中文全覆盖、构筑设置窗（外观/布局/卡条/计数器/关联卡/Outfinder/通用）、Dock 菜单状态与 Toast | 游戏内词条随卡库自动从国服 `GLOBAL.txt` 生成；Dock 菜单新增「卡库版本落后 / N 张新卡待处置」提醒；不再弹出 AppMover 移动模态框与 HSReplay 过期 401 报错 |
| **红龙贼助手** | 暂从 App 拆除，研究规格（`docs/research/red-dragon-*.md`）完整保留 | 拆除 Swift 版 `RedDragonCore` / `Mods/RedDragon` / `ModKit` / `ModHost`；后续直接作为 `core/hs-red-dragon` 原生编译进后端，跑独立可取消线程，无需动态库 `dlopen` 与 `disable-library-validation` entitlement |

### 7.2 可物理删除的代码、依赖与脚本清单

- **业务源码目录（合计约 5.5 万行 / 54,810 行 Swift 代码【核实】）**：
  - 战棋 / 佣兵 / 竞技场 / HSReplay：`HSTracker/BobsBuddy/`（9 个 `.swift`）、`HSTracker/Mono/`（49）、`HSTracker/HSReplay/`（43 个 `.swift`，目录共 45 文件）、`HSTracker/UIs/Battlegrounds/`（83）、`HSTracker/UIs/Arena/`（14）、`HSTracker/UIs/Overlay/Mercenaries/`（6）、`HSTracker/UIs/Constructed/Mulligan/`（26，HSReplay 留牌导流）、`HSTracker/Hearthstone/Arena/`（1）、`HSTracker/Hearthstone/CounterSystem/BgCounters/`（17）、战棋/佣兵/竞技场/地下城对应 `HearthWatcher` 及设置页、`BoardOverlayView` 里的佣兵技能绘制。
  - 红龙与 Mod 体系（先拆除）：`HSTracker/Mods/`（5 个 `.swift`）、`Mods/RedDragon/`（10）、`Packages/ModKit/`（9）、`Packages/ModHost/`（9）、`Packages/RedDragonCore/`（16）。
  - 若用户选方案 B（Day-1 零 Mirror）：追加删除全部 `HSTracker/HearthWatcher/`、`HSTracker/HearthMirror/` 与 `downloaded-frameworks/HearthMirror`。
- **外部与闭源二进制依赖**：
  - `Vendor/Managed/` 与 `downloaded-frameworks/mono/`（.NET 8 Mono / `BobsBuddy.dll` / `HearthDb.dll` — **省 ~169 MB 常驻内存、67 MB 包体**【实测】）；
  - `Package.resolved` 中全部 14 条 SwiftPM 依赖：8 个直接依赖（`realm-cocoa`、`sentry-cocoa`、`mixpanel-swift`、`sparkle`、`appmover`、`oauthswift`、`swiftybeaver`、`swift-atomics`）+ 1 个传递依赖（`realm-core`，与 `realm-cocoa` 合计**省 4.14 MB `__text`**【实测】）+ 5 个残留锁条目（`erik`/`kanna`/`filekit`/`brightfutures`/`swifter`）；
  - `CardDefs` 战棋与佣兵 XML + 非 `zhCN/enUS` 12 语种（**省 44.2 MB 磁盘**【实测】）；
  - 无用脚本与残留：`scripts/update-managed-deps.sh`、`scripts/cards_download.sh`（已无任何代码引用的死脚本）、`/Volumes/GM7/rust/target/uniffi-cli`（可回收 **635 MB**【实测】）。

---

## 8. 简要开发顺序与验收红线

| 阶段 | 核心工作 | 退出 / 验收标准 |
|---|---|---|
| **阶段 0：实测、归档与前端止血（1–2 天）** | ① 立刻开始自动归档 `Logs/Hearthstone_*` 到 GM7；② `dev0923` 升卡库至 `258741`；③ 跑通独立探针（P0–P6/P2b/P4b/V1–V3）与当前帧率/内存 A/B；④ 落 `dev0923` P0 前端止血项并埋后台悬停校准日志（不阻塞后续阶段） | 探针锁定 1A/1B 窗口拓扑与非对局显隐策略；收藏页与大卡池内存尖峰消除；语料归档运转 |
| **阶段 1：Golden Oracle 基线** | 在 `dev0923` 上基于 `LogFallbackTests`（15 份 fixture / 15 局 + 新归档局）构建离线最终行模型导出器 | 稳定产出每个 `BLOCK_END` 的标准 JSON 快照，覆盖分区、`ExtraInfo`、奥秘、计数器、高亮与关联卡 |
| **阶段 2：Rust 核心骨架与日志引擎** | 建 `core/` workspace：`proto/schema.def` + `xtask gen-proto` + `xtask sync-cards` + `hs-carddb(-data)` + `hs-model` + `hs-log` + `hs-engine`（区域/锁存/排队/Rewind 检查点环）+ `hs-io` | 协议跨语言 Golden 往返全绿；`hs-engine` 跑完全部语料**区域与行模型对 Oracle 0 Diff**；28 MB 日志词法解析 ≤ 20 ms（12-06 拆为 T2-01～T2-09，完整退出标准与投影清单见 `stage2/README.md`） |
| **阶段 3：全量规则迁入（分批对账）** | 盘点确定 L1/L2/L3 比例并依次迁入 `hs-rules`：L1 静态卡池 → 66 种计数器 → 奥秘 → L2 `CardFilterExpr` → L3 特例 Hook → `EffectSystem`；接入 `rules/ledger.toml` 与 HDT 差集脚本 | 每批均实现 Oracle **0 Diff**；第一级硬护栏与 `xtask audit --strict` 全绿；两档测试（12-07 已拍板）：快档 `cargo test`（仓库 fixture 档）**≤ 3 秒**，全量档 `oracle-diff`（全部语料，release 多线程）**≤ 15 秒** |
| **阶段 4：新 Swift 6 前端（回放优先）** | 建 `app/`（同步文件夹、macOS 15、零第三方包），工程名、bundle id、数据目录、日志标识、图标直接用新品牌；先做**离线回放驱动模式**（不开炉石即可 10× 速驱动 UI 压测与视觉比对），再接窗口拓扑（1A/1B）、栅格化卡条、悬停端口与可选 `OptionalMirrorHints` | 视觉逐项对齐现行自研卡条与浮层；10× 速回放满足主线程 p99 ≤ 1 ms 阈值（否则仅卡条列表下沉 `CALayer`） |
| **阶段 5：存储、外围窗口与迁移** | 实现 `hs-storage`（SQLite）、`dev0923` 一次性 JSON 导出器（卡组、战绩、偏好设置）与新 App 首启导入；迁移卡组管理、统计窗口（模式/赛制分桶）、局末小结、设置窗、Dock 菜单；设置窗、关于页和文案用新名字 | 历史卡组与战绩 100% 无损迁入，偏好设置按对照表逐项核对一致，UI 全链路可用 |
| **阶段 6：双跑切换与清场** | 新旧 App 交替实机验证数日，复测 4K 165Hz 帧率与内存验收红线；通过后移除旧 `HSTracker/` 与历史依赖，归档旧文档，启用新 `AGENTS.md`；GitHub 仓库名、README 改成新品牌 | 全部验收指标达标，仓库清场完成 |

**品牌更换（12-13 已拍板）**：
- 阶段 3 结束前定好新名字、bundle id、数据目录名，这是阶段 4 的开工前提；图标和主色可以晚些，阶段 4 内完成。
- 名字不含 HSTracker / HearthSim / HSReplay，避开暴雪商标。
- 新 App 的 bundle id 和数据目录从第一天起与旧版分开，阶段 6 才能新旧并存实测；定下后不再改，否则系统权限要重新授权、数据要再迁一次。
- `LICENSE` 里原作者（HearthSim、Benjamin Michotte）的版权声明保留，关于页致谢里也带上。

### 「无卡顿」量化验收红线（已拍板：**Release 包**，同日同系统 4K 165Hz 全屏对比「不开记牌器」）

- **适用构建**：日常打牌使用 **Release 包**（Debug 仅开发用），以下验收红线只需在 **Release** 下达标；
- **平均帧**：≥ 不开记牌器基线的 **97%**；
- **1% low**：取**至少 3 局中位数**，下降 **≤ 3 fps**；
- **常驻物理内存**：对局中 `phys_footprint` **≤ 150 MB**；
- **大卡池峰值内存**：右键浏览大卡池时 `phys_footprint` 峰值 **≤ 400 MB**；
- **系统卡顿报告**：macOS 系统卡顿报告（`skylight_hitch` 等）**不再点名 `HSTracker`**。

---

## 9. 留给你的 TODO（按先后顺序执行）

### 第一步：今天立刻做（防止语料继续流失 + 清理盘空间）

> **进度（12-05）**：✅ **全部完成**（语料备份 60 MB、`uniffi-cli` 634 MB 移入废纸篓、`mdutil -s /Volumes/GM7` 已核实 `Indexing and searching disabled`）。

1. ✅ **备份本机现有炉石日志目录**（炉石仅保留最近 ~5 个会话目录，且 HSTracker 会截断 `LoadingScreen.log`）——12-05 已拷 6 个会话目录（`Hearthstone_2026_12_01_23_52_12` ~ `Hearthstone_2026_12_03_23_55_37`，共 60 MB）到 `/Volumes/GM7/hstracker-corpus/raw/`，`diff -rq` 逐文件一致：
   ```bash
   mkdir -p /Volumes/GM7/hstracker-corpus/raw
   cp -Rn /Volumes/GM7/Applications/Hearthstone/Logs/Hearthstone_* /Volumes/GM7/hstracker-corpus/raw/
   ```
2. ✅ **清理外置盘无用残留并排除 Spotlight 索引**：
   - ✅ `mdutil -s /Volumes/GM7` 已核实整个 `/Volumes/GM7` 的 Spotlight 索引已关闭；
   - ✅ `/usr/bin/trash /Volumes/GM7/rust/target/uniffi-cli` 已移入废纸篓（实测 634 MB）。

### 第二步：实机帧率/内存 A/B 与独立探针采集

> **进度（12-05）**：✅ **全部完成**（Mac mini 重启后干净起跑线，已由 CoreAnimation `DrawableLifetime` 24 MHz 硬件时间戳完整录完 `1a / 1b / 2a / 2b / 2b-full / 2c / probe2-P0..P6 / V1–V3` 及全部内存快照，Metal HUD 已关闭）。原始数据保存在 `~/Desktop/dev/HSTracker-perf-builds/`，探针与录制工具在 `scripts/overlay-probe/`。关键结论已回填第 1.2 节与第 4.1 节：锁定 **方案 1B（单透明窗 + 默认 0 全屏 `.mask` + 非对局 `orderOut` + 切回 `orderFrontRegardless()`）**。

### 第三步：授权执行 `dev0923` 止血与准备项（由 Agent 改代码，你做一轮实机验收）

在重写推进期间保障日常打牌体验并为重写喂数据，优先在 `dev0923` 落以下 **P0 项**：
1. 关联卡浏览与悬浮面板改真 `LazyVGrid` + 并发限流 + 卡图磁盘缓存设上限（根治 3.27 GB 尖峰）；
2. `maskedRects` 为空时不挂载全屏 `.mask`（附调试开关便于对照）；
3. 构筑对局停跑 `choices` / `mulliganTooltip` / `specialShopChoices`（立砍 ~130 次/秒无用跨进程读），离局正确停掉 `playZoneWatcher` 并清 `_currentGameType`；
4. 零风险小补丁：`Watcher.watch()` 循环体补 `autoreleasepool`、菜单分支 15 个 `@Published` 加同值守卫、恢复 AX `housekeepingInterval` 至 2.5s；
5. `cards-version.txt` 从 `255790` 升至国服当前 `258741`；
6. 增加后台静默悬停校准日志与局末日志自动归档钩子（为几何兜底与 Golden Oracle 持续攒数据）。

> 注：`LogLine` 时间戳解析加速（涉及跨午夜与 `ignoredTimeRanges` 校验）归入 **P1**，视你平时中途启动追日志的痛感决定是否在旧版顺手修，或直接等 Rust `hs-log` 替换。

### 第四步：平时打牌顺手留心

- 若在止血前再遇**记牌条区域显示错位**，记下大致时间（到分钟）以及「1 秒内自愈」还是「一直错到下次操作」，便于用归档的 `Power.log` 校验新状态机。
- 进入阶段 5 切换前，在旧版点一次「导出卡组、战绩与偏好设置 JSON」，供新 App 首启导入。

---

## 10. 个人偏好拍板结果（2026-12-05 已全部定论 ✅）

1. **`HearthMirror` 可选模块**：✅ **选方案 A**（架构零强依赖 + 可选隔离目录 `OptionalMirrorHints`）；**若推进到阶段 4 时 Mirror 仍处于损坏状态，则直接跳过，等效切入方案 B**。
2. **趣闻浮窗（`FlavorTextView`）**：✅ **默认砍掉**（后续想加回成本极低）。
3. **日常打牌构建类型**：✅ **日常打牌用 Release 包**，Debug 仅开发用；性能验收红线只需在 **Release** 下达标。
4. **卡图本地磁盘 LRU 缓存上限**：✅ **`100 MB`**（设置页可调）。
5. **「无卡顿」量化验收红线（Release）**：✅ 全部同意，细化并新增一条：平均帧 ≥ 裸跑 **97%**；`1% low` 取**至少 3 局中位数**降幅 **≤ 3 fps**；对局内存 **≤ 150 MB**；大卡池峰值 **≤ 400 MB**；**系统卡顿报告（`skylight_hitch` 等）不再点名 `HSTracker`**。
6. **新 `AGENTS.md` 个人协作习惯**：✅
   - commit **不带任何 `Co-Authored-By:` 署名行**；
   - 不再维护 `PLAN.md` 流水账，改为维护一页不超过一屏的 [status.md](status.md)（当前阶段、退出标准进度、下一步、待拍板问题），并在 `AGENTS.md` 明确加入 **「每次收工更新它」**；
   - 其余沿用项（Conventional Commits、禁会话链接与 `Generated with` 行、`docs/` 用中文、不擅自下载大运行时/工具链、Rust 产物只放 GM7）原样保留。
7. **上游提案 `HearthSim/HSTracker#1458`**：✅ 上游已闭源无法关闭，不管即可。

# 重写架构设计与后端选型评审（基于 v2 评估报告，2026-12-04）

> **评审对象**：[perf-and-rewrite-eval-2026-12-v2.md](perf-and-rewrite-eval-2026-12-v2.md)（重点评估第 5 节「一次性重写的目标架构骨架」与第 6 节「后端选型对照」）
> **决策前提校准**：代码实际工程量与跨语言迁移难度大幅降权，开发全流程由 AI Agent 执行；人类仅负责**架构边界、验收标准与业务需求**的制定。红龙引擎基本确定使用 Rust；服务范围聚焦构筑模式与红龙贼；`HearthMirror` 降级为可选增强插件。

---

## 一、原文档结论是否正确？

### 1. 完全正确、证据链扎实的 4 条结论
1. **「Release 态下，编程语言本身对常规构筑记牌无体感差异；架构与前端才是决定因素」——正确。**
   文档用本机 `phys_footprint`、28 MB 词法解析与 B4 跨界微基准，准确排除了原报告 [perf-and-rewrite-eval-2026-12.md](perf-and-rewrite-eval-2026-12.md) 的归因误差，抓住了真正的性能大头：`3.27 GB` 非懒加载关联卡图片风暴、`.NET 8 Mono` 常驻 `-169 MB`、4K 全屏透明画布与 `.mask`、逐行 `DateFormatter` 以及离局未停的 `playZoneWatcher`。
2. **「必须区分『内存数据竞争』与『逻辑层读到改了一半的状态』」——非常准确。**
   前者可由 Rust `Send`/`Sync` 或 Swift 6 严格并发在编译期拦截；后者（如换牌中途 UI 读到半态导致区域瞬时错位）任何类型系统都拦不住，只能靠第 5.2 节的「单写者状态机 + 不可变快照」从架构上根除。
3. **「若选 Rust，窄边界场景下极简 C 接口全面优于 UniFFI 0.33」——正确。**
   记牌器前后端是典型的「粗粒度窄管道」，UniFFI 每份快照 197 次堆分配、`110 µs` 序列化开销和 `~1 GB` 编译产物纯属负收益。
4. **「旧主工程 2,006 个文件就地升 Swift 6 不划算，仅应在新建独立包开启」——正确。**

### 2. 文档存在的 4 处盲区与「前提漂移」
1. **漏算了「日常跑 Debug 包打牌」的 `-Onone` 差距**：
   文档所有对比均基于 `swiftc -O` 对 `rustc --release`。但核对 [PLAN.md](../PLAN.md) 与文档第 8 节可知，日常实测和打牌大量直接运行 **Debug 包**。
   - 纯 Swift 核心若在 Debug 下走默认 `-Onone`，字节解析、460 条动态规则和状态机吞吐会退化 **5–15×**；
   - 若效仿 [Packages/RedDragonCore/Package.swift](../../Packages/RedDragonCore/Package.swift) 强塞 `.unsafeFlags(["-O"])`，则会让核心包在 Xcode Debug 下丧失局部变量 `po` 检视和精确逐行断点能力——直接把纯 Swift 路线最大的「一体化调试」优势打折。
2. **第 5.3 节「拆为独立小 `NSWindow`」低估了 macOS 窗口合成的 3 个真实暗坑**：
   核对源码可见上游 3.7.0 放弃多小窗、合并为 [RootOverlayWindow.swift](../../HSTracker/UIs/Overlay/Root/RootOverlayWindow.swift) 的真实原因：
   - **全屏 Space 切换隐身 Bug**：[Game.swift](../../HSTracker/Logging/Game.swift)（`L653–L695`）注释明确记录，炉石处于全屏 Space 时，中途把隐藏（`orderOut`）的小窗动态 `orderFront`，macOS WindowServer 经常不将其合成上屏（直到切一次焦点才显现）。若把计时器、奥秘、资源窗拆成七八个随时 `orderOut`/`orderFront` 的零散小窗，这个顽疾会高频复发。
   - **跨窗挖洞遮罩（OpacityMask）坐标撕裂**：[OverlayOpacityMask.swift](../../HSTracker/UIs/Overlay/Root/OverlayOpacityMask.swift) 负责在游戏放大预览卡牌、三选一发现、打开好友列表时给浮层「挖洞」。拆成多窗后没有统一画布，每个小窗都得独立做屏幕坐标求交与裁剪。
   - **漏看了一个立竿见影的源码级根因**：核对 [RootOverlayView.swift](../../HSTracker/UIs/Overlay/Root/RootOverlayView.swift)（`L639`）与 [OverlayOpacityMask.swift](../../HSTracker/UIs/Overlay/Root/OverlayOpacityMask.swift)（`L159–L177`）——即便对局中 95% 时间 `maskedRects` 为空，代码依然**无条件**给 4K 根视图套着带 `.compositingGroup()` 的全屏黑色 `.mask(...)`，逼迫 Metal/CoreAnimation 常驻维护两张 4K 离屏纹理并做全屏混合。
3. **第 5.1 节「取消轮询全改 `AXObserver`」有 TCC 权限静默脱钩风险**：
   核对 [SizeHelper.swift](../../HSTracker/Core/SizeHelper.swift)（`L46–L118`）可知，本地 Debug 包重编重签后，macOS 辅助功能（Accessibility）TCC 信任经常静默失效返回 `AXError.apiDisabled`。现状靠 `CGWindowListCopyWindowInfo` 兜底窗口坐标（只是写成了 `.excludeDesktopElements` 每次遍历全桌面所有窗口，开销偏大）。若彻底删掉 `CGWindowList` 兜底只用 `AXObserver`，一旦 TCC 脱钩，所有浮层会直接卡死在 `(0,0)` 消失。
4. **第 6.3 节的权重体系在「Agent 全权开发、人力大幅降权」下发生倒置**：
   文档对 Rust 最大的扣分项是「1.51 万行核心日志 + 460 个动态关联卡需跨语言重写 + 手写 C ABI 样板」。当人力编码成本大幅降权、人类只负责**边界、验收标准与业务需求**后，「复用旧 Swift 代码省打字时间」不再是核心优势；相反，**物理级防越界腐化能力、离线测试闭环速度（`0.5s` vs `500s+`）、以及与已定选 Rust 的红龙引擎能否合并同类项**，上升为真正的决定性因素。

---

## 二、对第五节「重构架构设计」的评估与 7 个新想法

第 5 节提出的六大模块（事件驱动输入、单写者确定性状态机 + 不可变快照、卡库 `mmap` 精简、关联卡动静分离、去 `.NET` 换 SQLite、`HearthMirror` 降级为可选插件）**整体方向非常优秀**。结合上述源码暗坑与「人类定契约 + Agent 写实现」的工作流，建议对第 5 节做以下 **7 项架构升级**：

### 1. 前端窗口形态：用「左右双锚定窄带窗 + 局部条件遮罩」替代「零碎多小窗」
- 不要拆成七八个频繁 `orderOut` 的独立小窗去踩 macOS 全屏 Space 隐身坑。
- 构筑浮层在空间上天然聚为左右两列：改为**左锚定槽窗口**（对手记牌条 + 奥秘面板 + 对手计数器）与**右锚定槽窗口**（我方记牌条 + 回合计时器 + 我方计数器 + 红龙面板），外加**单一共用悬浮预览 `NSPanel`**（卡牌大图与关联卡网格）。
- 左右两窗对局内常驻不切换 `orderOut`，宽度仅 ~280 pt，总像素面积不到 4K 全屏画布的 **12%**，游戏中央 75% 棋盘区域完全无透明窗覆盖；同时只在 `maskedRects` 与该窄带窗**实际相交（`intersects`）**时才动态挂 `.mask`，平时 **0 离屏遮罩缓冲**。

### 2. 状态机内置「`PLAY` 块级内存快照环（Checkpoint Ring）」：微秒级回溯 + 时间旅行排障
- **痛点**：[LogReaderManager.swift](../../HSTracker/Logging/LogReaderManager.swift)（`L59–L80`）处理「半稳定传送门（回溯时间线）」时，因旧状态机就地可变，只能停掉读取器、把几十 MB 的 `Power.log` 从第 1 行重读并用 `ignoredTimeRanges` 跳过时间段，既慢又出过同毫秒吞掉 `BLOCK_END` 的 bug。
- **新机制**：新状态机用紧凑连续数组存储实体（`EntityArena`：单局 ~300 个实体 × 64 B + 玩家/计数器标量 ≈ **20–30 KB**）。每逢 `BLOCK_START BlockType=PLAY` 与回合切换，直接在内存环形队列里保存一份快照（存 128 步也才 **~3 MB**）：
  - **对局内遇到 Rewind**：直接 O(1) 回退到对应 `PLAY` 前的内存快照（`< 5 µs`），**零磁盘重读、彻底废除 `ignoredTimeRanges`**；
  - **Debug 排障**：游戏内一旦肉眼看到记牌异常，一键把最近 30 步快照环与输入事件导出成单文件丢给 Agent，直接做动作级「时间旅行定位」。

### 3. 输入层补齐：「多流确定性事件归并 + 飞行记录仪」与「双层窗口几何探测」
- **消除多日志竞态**：现有 [LogReader.swift](../../HSTracker/Logging/LogReader.swift) 用多个线程分别 `sleep(50ms)` 读 `Power.log`、`LoadingScreen.log`、`Decks.log`，导致实盘时序不可复现。新输入层应在 `kqueue` 读取（严格按 `\n` 切分、残余半行留缓冲）后，汇聚为单一带单调序号的代数事件流 `enum InputEvent`（含日志行、可选 `HearthMirror` 信号、窗口事件），并在内存常驻保留最近 2 局事件流（~1–2 MB）。任何实盘偶发怪象都能离线 100% 比特级重放。
- **窗口几何探测双保险**：`NSWorkspace`（前后台 / Space 切换）+ `AXObserver`（窗口拖拽缩放）为主；当检测到 `AXError.apiDisabled`（TCC 权限脱钩）时，自动回退为按指定 `cachedWindowId` 调用 `CGWindowListCopyWindowInfo(.optionIncludingWindow, windowId)`（只向 WindowServer 查询炉石 1 个窗口而非全系统上百个窗口，开销降 99%）。

### 4. 专为「人类只管验收」设计的杀手锏：「旧引擎黄金预言机双跑差分（Golden Oracle Shadow-Diff）」
- 文档第 6.3 节担心 `TagChangeActions` 的无文档暗知识与 1,600 个规则迁移出错，且现有 fixture 仅 15 份。
- **实施方法**：动手重写前，先让 Agent 给当前 `dev0923` 写一个极薄的离线导出驱动，输入任意本机历史 `Power.log`（可攒 50–100 局真实对局），在每个 `BLOCK_END` 导出标准 JSON（双方各区域牌表、`extraInfo`、奥秘候选集、计数器值、高亮与关联卡）。
- **给 Agent 的验收标准只需一句话**：「新后端跑完全部语料，每个节点的标准快照与旧引擎 Oracle **零 Diff**（已明确登记修掉的历史 bug 除外）」。把人工逐条审阅几万行卡牌逻辑，变成 100% 自动化的机器对账。

### 5. 关联卡二次降维：用声明式谓词树 `CardFilterExpr` 吃掉 75% 的动态代码规则
- 文档将 1,160 个关联卡拆为「~500 固定卡表 + ~460 代码逻辑」。但细看那 460 个动态规则（尤其 215 个 `ICardWithHighlight`），绝大多数只是对「区域 + 卡牌类型 + 费用比较 + 法术派系/种族/关键词 Tag」做布尔组合（如「坟场里的亡语随从」「牌库里 ≤3 费的暗影法术」）。
- 定义一套可序列化的轻量谓词组合子 `CardFilterExpr` 后，460 个代码规则中至少 **300–350 个可直接退化为单行声明式配置**，真正需要手写自定义状态机钩子的特例（如苔丝、星空投影球、镰刀吞食、组装牌）可压缩到 **100 个以内**。

### 6. 跨界快照协议改进：细粒度子面板世代号 + 单缓冲紧凑编码承接多态元数据
- **细粒度短路**：在 `OverlaySnapshot.version` 之下，给 `playerTracker`、`opponentTracker`、`counters`、`secrets`、`turnTimer` 各自配独立的 `generation: UInt64`。90% 日志事件只变动 1 个子块，UI 侧凭世代号 O(1) 跳过未变面板的一切转换与 SwiftUI diff。
- **解决 C ABI 难表达多态 `extraInfo` 的盲点**：文档 B4 测试的 `COverlaySnapshot` 假设每行只有定长标量和短卡号，但真实构筑记牌条（见 [PLAN.md](../PLAN.md) 包 2、包 6）包含组装牌两半 `dbfId` 与拼合文本、伊辛迪奥斯计数、镰刀吞食列表等变长多态 `extraInfo`。若选 C ABI，不要为每种 `extraInfo` 硬写嵌套指针 `#[repr(C)]` 结构——直接让后端把整份快照写入**单块复用连续字节缓冲**（如 Rust `postcard` 或带末尾 Arena 池的扁平表），C 接口只暴露**唯一一个函数 `poll_snapshot(ctx, buf_ptr, buf_cap) -> usize`**。开销仅 **~3–5 µs、0 次堆分配**，却能优雅表达任意深度的代数枚举，且彻底消灭跨界悬垂指针。

### 7. 构建期全预烘焙 `CardDefs.bin`：零启动建表、主后端与红龙物理页共享
- 既然已有构建期工具生成 [CardDefsBinary.swift](../../HSTracker/Database/CardDefsBinary.swift) 的 `.bin`，可直接在构建期把 **排序 FNV64 `cardId` 索引、`dbfId` 二分表、`collectible` 位图、以及 ~500 个固定关联卡表 + ~350 个谓词字节码** 一并编进同一个只读 `.bin` 文件。运行时启动 `mmap` 即用：**0 ms 建索引、0 堆分配**，且主记牌引擎与红龙引擎可直接 `mmap` 同一份文件共享内核物理页。

---

## 三、后端选型深度评估（人力估算降权、Agent 开发前提）

在前端固定为 **Swift（AppKit 窗口管理 + SwiftUI 视图层）** 的前提下，以下对文档第 6 节的三种后端选型——**方案 A（纯 SwiftPM 后端，开启 Swift 6 严格并发）**、**方案 B（Swift + Rust 后端，极简 C ABI + 单缓冲协议）**、**方案 C（Swift + Rust 后端，UniFFI 0.33）**——按 5 个核心维度展开深度对比。

### 全景对比速览

| 评估维度 | 方案 A：纯 SwiftPM 后端（Swift 6） | 方案 B：Swift + Rust（极简 C ABI） | 方案 C：Swift + Rust（UniFFI 0.33） |
|---|---|---|---|
| **1. 游戏内实际体验** | Release 极佳；**Debug 包有 `-Onone` 变慢或 `-O` 丢调试的两难** | **Release 与 Debug 包核心均满速运行**；无任何停顿感 | Release 流畅，但每次快照平白多 197 次堆分配噪音 |
| **2. 各项性能指标** | 内存/吞吐与 Rust 同级；依赖 ARC 与 Swift String 优化边界 | **内存确定性最高、零 ARC、增量体积最小（`+268 KB`）** | 跨界慢 ~115×、日志块 3× 拷贝、编译盘多占 `>1 GB` |
| **3. 工程架构设计** | 逻辑清晰，但**软边界易被 Agent 贴 `@unchecked Sendable` 腐蚀**；与红龙 Rust 形成双后端分裂 | **物理级编译隔离（Agent 绝无可能偷碰 UI）**；**与红龙 Rust 引擎彻底合一** | 物理隔离同左，但引入重度代码生成与序列化耦合层 |
| **4. 日常维护与排障** | **单语言 LLDB / Instruments 一栈到底最强**；但 `xcodebuild test` 慢 | **`cargo test` 毫秒/秒级闭环极利好 Agent 自检**；跨 FFI 需防 `panic` 断层 | 同左，且多一层生成的 40KB+ 胶水栈干扰排障 |
| **5. 新特性开发** | **跨前后端 UI 联动改字段最顺滑**（改一处 `public struct` 全栈生效） | 纯后端/规则/红龙特性极快；跨界新字段需同步协议定义 | 自动生成绑定省手写，但 Agent 时代该收益趋近于零 |

---

### 1. 实际游戏内使用体验

- **方案 A：纯 SwiftPM 后端**
  - **最大优势区间**：在 **Release 构建**且完成第 5 节窗口与缓存改造后，对局帧率、1% low、中途启动追日志（28 MB `~17 ms`）、关联卡浏览与客户端更新抗脆弱性（纯日志主路径）均处于天花板水平，与 Rust **零肉眼差距**。
  - **最大劣势区间**：**日常直接跑 Debug 包打牌的场景**。Xcode Debug 下主包与本地 SwiftPM 包默认 `-Onone`，中途启动追大日志、复杂回合结算或密集规则匹配会出现可感知的数倍衰减；若像现 `RedDragonCore` 一样给核心包硬加 `.unsafeFlags(["-O"])` 保流畅度，则会牺牲 Debug 断点体验。此外，若后续装载独立 Rust 红龙插件，进程内实际同时跑着 Swift 运行时与 Rust 模块两套模型。

- **方案 B：Swift + Rust（极简 C ABI）**
  - **最大优势区间**：**「全天候无感确定性体验」**——Xcode Debug 包可以让外层 Swift UI 保持 `-Onone`，同时链接 `--release`（或 `opt-level = 2`）编译的 Rust 静态库，使日常 Debug 打牌时，追 28 MB 日志（`~10 ms`）、85 个计数器、460 条关联卡以及未来的红龙高频斩杀搜索**永远处于满血帧率**，且完全没有 GC/ARC 集中释放毛刺。
  - **最大劣势区间**：若 Agent 在 `extern "C"` 入口漏写 `std::panic::catch_unwind`（例如某张新拓展包畸形卡牌触发数组越界 `panic!`），跨 C ABI 未捕获的 unwind 会直接导致整个记牌器进程 `SIGABRT` 闪退（但这一条极易通过「全局唯一 C 入口包装 `catch_unwind` 转错误码」在架构边界上 100% 封死）。

- **方案 C：Swift + Rust（UniFFI 0.33）**
  - **最大优势区间**：与方案 B 类似，对局核心计算在 Rust Release 下同样稳定，常规 16 ms 节流刷新下（单核占 `0.69%`）玩家主观不会觉得卡。
  - **最大劣势区间**：在回溯重放、中途追大日志（64 KB 块产生 `3×` 内存拷贝）或高频状态突发时，每秒上万次无意义的 `malloc/free`（每次快照 197 次分配）会污染进程堆分配器，没有任何正面体感增益。

---

### 2. 各项性能指标（CPU / 内存 / I/O / 磁盘体积）

- **方案 A：纯 SwiftPM 后端**
  - **最大优势区间**：**零跨界拷贝上限最高**——当某帧状态未变或走不可变值类型 COW 共享时，主线程读取已缓存快照仅 `19 ns / 0 alloc`；二进制体积增量为 `0 KB`。
  - **最大劣势区间**：
    1. **隐式 ARC 与 Small String 边界陷阱**：Swift `String` 一旦超过 15 字节（如中文卡名、组装牌动态拼接描述、`CREATED_BY_` 长 ID）就会退化为堆对象并触发跨线程原子引用计数（atomic retain/release）；
    2. **内存归还惰性**：如文档 2.4 节实测，Swift 容器扩容与临时字典释放后，`libmalloc` 容易滞留脏页，需要非常克制地写 Arena / `UnsafeRawBufferPointer` 代码（而写这类底层指针代码时，Swift 的人体工学反而不如 Rust 安全直观）。

- **方案 B：Swift + Rust（极简 C ABI）**
  - **最大优势区间**：**全指标均衡最优且上下限极窄（可预测性最强）**。
    1. **内存占用与碎片控制极佳**：无 ARC 引用计数头（Swift 每个 class 对象自带 16B header + 引用计数原子操作），Rust `Vec` / Arena 生命周期确定，物理内存净增可稳压在 `CardDefs.bin` 的 `+1.3 MB` 加上单局状态机的几百 KB 以内；
    2. **CPU 与跨界损耗可忽略**：64 KB 日志块零拷贝指针直传（`3.75 ns / 0 alloc`），快照在 62.5 Hz 满载下仅占 `0.006%` 单核；
    3. **二进制与编译产物极轻**：strip 后主程序仅增 `+268 KB`；直接链接 macOS 系统自带 `/usr/lib/libsqlite3.dylib` 时，零重型 C 依赖编译，`target/` 仅数十到百余 MB。
  - **最大劣势区间**：快照从 Rust 交到 SwiftUI 时，必须做一次 `COverlaySnapshot` / 紧凑字节缓冲 → 原生 Swift `struct` 的拷贝转换（实测 `+0.50 µs`～`3 µs`），理论上比纯 Swift 的 `19 ns` COW 引用多一次微秒级转换（在 16,000 µs 的帧预算里占比 `< 0.02%`）。

- **方案 C：Swift + Rust（UniFFI 0.33）**
  - **最大优势区间**：仅在冷路径低频调用（每秒 <1 次的配置读写）下开销不敏感。
  - **最大劣势区间**：**全性能指标垫底**——送日志多 3 倍临时内存分配，取快照慢 `~115×`（`110.6 µs` vs `0.96 µs`）、多 `65×` 堆分配（197 次 vs 3 次），空壳 `target/ + registry + uniffi-cli` 即吃掉外置盘 **`> 1.0 GB`**，主二进制多 `+434 KB`。

---

### 3. 工程架构设计（在「人类控边界、Agent 写实现」下的核心决胜场）

- **方案 A：纯 SwiftPM 后端**
  - **最大优势区间**：类型系统从底到顶完全同构，`HSTrackerCore` 导出的 `public struct` 和 `enum` 可被 SwiftUI ViewModel 直接消费，不需要任何 IDL、C 头文件或编解码桥接层；`HearthMirror`（ObjC 框架）作为可选插件接入时，可在 Swift 层自然封装成协议注入。
  - **最大劣势区间**：
    1. **针对多轮 Agent 开发的「软边界腐蚀」风险**：Swift 6 提供了太顺手的逃生舱（`@unchecked Sendable`、`nonisolated(unsafe)`）。当 Agent 在后续几十次需求迭代中遇到复杂的并发隔离报错时，极易为了「快速编过」随手贴上逃生注解，或顺手引入 `Foundation` / 全局状态，人类如果不逐行 Code Review 很难在边界上察觉；
    2. **「红龙用 Rust」带来的双核分裂（最致命架构硬伤）**：既然已定下红龙引擎用 Rust，若主后端选 SwiftPM，整套工程就会变成 **「Swift UI → SwiftPM 状态机与卡库 → C ABI / ModKit → Rust 红龙状态机与卡库」**。不仅双工具链运维一点没少，还得把卡牌标签、实体状态、套牌与坟场在 Swift 和 Rust 两边重复建模并实时跨界同步。

- **方案 B：Swift + Rust（极简 C ABI）**
  - **最大优势区间**：
    1. **物理级不可逾越的防腐墙（完美契合「人只管边界」）**：Rust `staticlib` 在编译器物理层面不可能 `import AppKit`、不可能触碰 `NSWindow` 或主线程 RunLoop。人类架构师**只需要管控 1 个协议文件（输入事件定义 + 输出快照 Schema）**——只要 Agent 没改这个文件，后端再怎么重构都绝对不会污染前端线程模型；
    2. **与红龙引擎彻底合流为单一 Cargo Workspace**：`hs-carddb`（`mmap` 卡库）、`hs-engine`（日志解析与局面状态机）、`hs-rules`（关联卡与计数器）、`hs-red-dragon`（红龙高频搜索）全部在同一个 Rust workspace 下直接共享 `&WorldState` 与实体定义，**零重复建模、零二次序列化**；
    3. **所有权模型无妥协**：没有 `@unchecked Sendable` 式软逃生口（可直接在业务 crate 设 `unsafe_code = "forbid"` 彻底禁用 `unsafe`，仅留一个百行级的 `hs-ffi` 薄壳 crate 允许 `unsafe`，人类只需审计这 100 行文件）。
  - **最大劣势区间**：必须在 `hs-ffi` 层设计好「热路径扁平/单缓冲快照 + 冷路径 JSON/二进制查询」这套窄管道契约（好在记牌器的边界天然极窄，总共不超过 5–8 个 C 导出函数）。

- **方案 C：Swift + Rust（UniFFI 0.33）**
  - **最大优势区间**：具备与方案 B 相同的 Rust 侧物理隔离能力，且能用 `#[uniffi::export]` 直接导出带关联值的枚举和错误类型。
  - **最大劣势区间**：为了省掉那 5–8 个 C 导出函数的薄包装，引入了 `uniffi` proc-macro、序列化协议以及 `uniffi-bindgen` CLI 版本严格锁定的复杂构建链；且因为 UniFFI 要求返回 owned 类型（`Vec`/`String`），反而倒逼后端每次快照做深拷贝，破坏了零拷贝/复用缓冲的架构设计。

---

### 4. 日常维护与 Debug 排障

- **方案 A：纯 SwiftPM 后端**
  - **最大优势区间**：**交互式现场调试天花板**。Xcode 按下暂停或触发断点时，主线程 SwiftUI 视图与后台状态机在同一个 LLDB 会话、同一套符号表与 Instruments（Time Profiler / Allocations / Leaks / SwiftUI 轨）里无缝串联，不存在跨语言栈帧断层；且天然契合 [AGENTS.md](../../AGENTS.md) 现有的离线受限 `PATH=/usr/bin:/bin:/usr/sbin:/sbin xcodebuild` 命令。
  - **最大劣势区间**：
    1. **Agent 自动化测试反馈环偏慢**：核对 [PLAN.md](../PLAN.md)（`L52–L60`），全套 Xcode 测试要跑 **530–800 秒**且偶发测试宿主崩溃重启（退出码 65）；即便纯 `swift test`，在面对上千条规则表或复杂表达式时也踩过 Xcode 27.2 Swift 类型检查器放弃编译的坑（`PLAN.md:L41`）；
    2. Debug 包一旦不开 `-O` 跑不动重逻辑，开了 `-O` 又同样会被编译器优化掉局部变量，削弱 LLDB `po` 优势。

- **方案 B：Swift + Rust（极简 C ABI）**
  - **最大优势区间**：**Agent 自主排障与回归闭环速度碾压级占优**。
    1. 核心状态机、1,160 条关联卡、85 个计数器与红龙全部在纯命令行 `cargo test` 下运行：**无需启动 AppKit 宿主、无需签名、不碰 WindowServer，上千条回放测试 0.5–2 秒跑完**，且 `rustc` 报错信息极其精准结构化，非常适合 Agent 高频自测自修；
    2. 配合前述「Checkpoint 快照环 + 飞行记录仪」，95% 的记牌逻辑 bug 根本不需要挂 Xcode LLDB 现场单步——直接把当局限时事件流喂给 `cargo test` 离线复现，Agent 几秒钟就能修完并补上回归用例。
  - **最大劣势区间**：
    1. **双工具链与受限构建环境摩擦**：[AGENTS.md](../../AGENTS.md) 规定 `xcodebuild` 在清空代理与极简 `PATH` 下运行，因此接入 Xcode Build Phase 时，必须配置 `cargo --offline`（提前 `cargo vendor` 锁定极少量依赖，SQLite 直接链系统 `libsqlite3`）并显式指定 `/Volumes/GM7/rust/` 路径；GM7 未挂载时无法重编 Rust 核心（可做产物缓存兜底：源码未变时直接复用已编译 `.a`）；
    2. 极少数真正跨 C ABI 边界的内存/生命周期 bug，排查难度高于纯 Swift（通过「业务 crate `forbid(unsafe_code)` + 单缓冲单入口 FFI」可将该表面积压到百行以内）。

- **方案 C：Swift + Rust（UniFFI 0.33）**
  - **最大优势区间**：消除手写 `unsafe` C 指针转换 bug（但被其自身宏生成的数千行胶水抵消）。
  - **最大劣势区间**：除继承方案 B 全部双工具链运维成本外，每次升级 Rust 或 UniFFI 都要同步重编 `uniffi-bindgen`（占 635 MB），离线 `cargo vendor` 依赖包多达数十个，排障时调用栈里夹杂大量 `FfiConverter*` 序列化胶水。

---

### 5. 新功能特性的开发（新拓展包跟进 / 新 UI 交互 / Agent 并行开发）

- **方案 A：纯 SwiftPM 后端**
  - **最大优势区间**：**「纵向穿透型新特性」开发最丝滑**。例如包 6「组装牌悬浮拼合两半卡图文本」或 PR #21「胜率按赛制分桶展示」这类从日志解析一路透传新字段到 SwiftUI 卡条的需求，Agent 在单一语言里改完模型和视图，编译器一次性做端到端类型校验，零胶水同步成本。
  - **最大劣势区间**：纯 Swift 对大型模式匹配表与代数数据类型的编译速度随文件增长变慢；且未来给红龙或新计算型卡组助手加特性时，仍要跨语言写一遍桥接。

- **方案 B：Swift + Rust（极简 C ABI）**
  - **最大优势区间**：
    1. **「横向规则扩展与复杂状态推演」最舒适**：炉石每 4 个月一个新拓展包（新关键词、新计数器、几十张关联卡、特殊结算机制），Rust 的代数 `enum` + 穷尽 `match`（漏处理一个新 Zone 或新 Tag 全工程直接编译报错，绝不静默漏网）+ 声明式宏 `macro_rules!`（无需引入慢速 proc-macro 就能一行声明一张关联卡规则并静态注册，彻底告别 `ReflectionHelper` 反射漏登记静默失效）是表达游戏规则引擎的最佳载体；
    2. **天然支持双 Agent 零冲突并行开发**：后端 Agent 在 `crates/` 改规则跑 `cargo test`，前端 Agent 在 `HSTracker/UIs/` 调 SwiftUI 动效跑预览，两边按中间的快照 Schema 契约解耦，互不锁死构建。
  - **最大劣势区间**：每当新 UI 特性需要后端在 `OverlaySnapshot` 中新增字段时，需同步更新协议 Schema 与两侧转换代码（若采用第 二.6 节建议的「单缓冲 `serde` + 对偶 `Codable` 结构」，对 Agent 而言只是多改 1 个对偶结构体文件，耗时以秒计）。

- **方案 C：Swift + Rust（UniFFI 0.33）**
  - **最大优势区间**：人工手写代码时，跨界新增复杂结构体方法可省去转换样板。
  - **最大劣势区间**：**在「Agent 全权开发」前提下彻底失去存在价值**——Agent 写一个对偶结构体或 `cbindgen` 包装只需几秒钟，而 UniFFI 带来的 bindgen 构建步骤和运行期拷贝税却要长期背负。

---

## 四、最终选型判断建议与落地抓手

### 1. 明确选型结论

在**「代码工程量大幅降权（全由 Agent 完成） + 人只负责边界/验收/业务需求 + 红龙引擎已定用 Rust + 只做构筑模式」**这组前提下，推荐排序如下：

> **首选推荐：方案 B —— Swift 薄壳前端（AppKit 窄带窗口 + SwiftUI 视图） + Rust 统一后端（极简 C ABI + `cbindgen` + 单缓冲紧凑协议，业务 crate 开启 `#[forbid(unsafe_code)]`）**

**拍板的核心逻辑**：
1. **消除双后端分裂**：既然红龙引擎已经确定上 Rust，选纯 SwiftPM 并不能省掉 `/Volumes/GM7/rust/` 工具链和跨语言 FFI，反而会造成「Swift 一套卡库/局面 + Rust 红龙另一套卡库/局面」的重复建设；直接让主后端与红龙统一在同一个 Cargo workspace，架构最干净。
2. **用编译器物理隔离替人「守边界」**：人只管边界与验收时，最怕 Agent 在几十轮迭代里为了过编译偷偷越界耦合。Rust 静态库天然摸不到 AppKit/主线程，再配合业务 crate 禁用 `unsafe`、只留百行级 `hs-ffi` 单入口（内置 `catch_unwind`），人类只需要审 **1 个边界协议文件 + 验收测试结果**，管理半径最小、确定性最高。
3. **Agent 自检吞吐与日常 Debug 体感双赢**：`cargo test` 秒级跑完百局日志回放，让 Agent 自主对齐 1,600 条长尾规则的效率远高于跑 10 分钟一轮的 Xcode 宿主测试；同时日常跑 Debug 包打牌核心也是满血 Release 速度。

- **何时改选方案 A（纯 SwiftPM 后端）？**
  **唯独一种情况**：如果愿意修改前提 3——**连红龙引擎也放弃迁 Rust、继续留在纯 SwiftPM**（注：核对 [PLAN.md](../PLAN.md) `L62`，当前 `RedDragonCore` 在 Swift `-O` 下 152 个破冰局面最慢 `1.11 s`，其实并未撞 `3 s` CPU 兜底）。若决定全仓彻底不碰 Rust、拔掉外置盘工具链依赖、追求 100% 单一 Xcode/LLDB 栈，那**纯 SwiftPM（仅新包开 Swift 6）**就是自洽的最优解。**切忌走成「主后端新写一套 SwiftPM + 红龙再写一套 Rust」的夹心方案。**
- **方案 C（UniFFI）：明确排除**，在 Agent 开发模式下性价比全面劣于方案 B。

### 2. 人类架构师的 4 个落地抓手
1. **先做「实机归因 + 低成本止血」再动大手术**：先按 v2 文档第 8 节采完收藏页与对局 4K 165Hz 帧率基线，并让 Agent 顺手把第 4 节止血项 + 「`maskedRects` 为空时不挂载全屏 `.mask`」落下去验证前端掉帧真凶——这同时也是在为新架构的「左右双窄带窗口」做实机原型探路。
2. **立下「Golden Oracle 零 Diff」硬验收红线**：新后端写第一行代码前，先让 Agent 把现有 `dev0923` 封成一个离线快照导出器，收集本机所有构筑 `Power.log` 作为黄金题库。后续无需人工审阅任何日志解析或关联卡代码，只看「题库回放是否 0 Diff」。
3. **锁死两份契约文件（唯一人工审批面）**：
   - 输入契约：`InputEvent`（日志块 / 场景事件 / 可选 `HearthMirror` 增强信号）；
   - 输出契约：`OverlaySnapshot`（带子面板 `generation` 世代号的不可变 UI 快照 Schema）+ SQLite 表结构。
4. **离线化锁死构建边界**：在 `Cargo.toml` 中遵循最小依赖原则（SQLite 直接链接系统 `/usr/lib/libsqlite3.dylib`，只引 `serde` / `postcard` 等极少数纯 Rust 零系统依赖库并 `cargo vendor` 入库），使新后端 100% 满足 [AGENTS.md](../../AGENTS.md) 的断网受限 `xcodebuild` 约束。

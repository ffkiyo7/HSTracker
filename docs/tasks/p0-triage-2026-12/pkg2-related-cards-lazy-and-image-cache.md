# P0 止血包 2：关联卡大卡池真懒加载、分级调度限流与 100 MB 卡图磁盘 LRU

> 覆盖 `docs/rewrite/blueprint.md` 第九节第三步 P0 项 #1。遵循 `AGENTS.md`（受限 `xcodebuild` 环境、不改 `project.pbxproj`、不改 `HSTracker/Resources/`、不改 `.xcstrings`）；提交采用 Conventional Commits、**不带 `Co-Authored-By:` 署名行**，完成后更新 `docs/rewrite/status.md` 与 `docs/PLAN.md`。
> 边界说明：本包为 `dev0923` 止血版，不改旧 AppKit 设置窗 XIB 与 `.xcstrings`，缓存上限通过 `Settings.image_disk_cache_limit_mb`（默认 `100`）配置；可视化设置页控件按蓝图阶段 5 落在新 SwiftUI 设置窗。

## 做法

### 1. 关联卡大卡池浏览面板改真 `LazyVGrid` 与视口外释放（`HSTracker/UIs/Tooltips/RelatedCardsBrowserPanel.swift`）

1. **`cardGrid`（第 470-491 行）改用 `LazyVGrid`**（本仓库 `MACOSX_DEPLOYMENT_TARGET = 14.0`）：
   - 替换手写 `VStack { ForEach(0..<rows) { HStack ... } }` 为 3 列固定尺寸 `LazyVGrid(columns: Array(repeating: GridItem(.fixed(RelatedCardsBrowserFullCardView.cardWidth + 4), spacing: 0), count: 3), spacing: 0)`；
   - 统一用 `ForEach(Array(cards.enumerated()), id: \.offset)` 配合稳定组合键 `let itemKey = "\(offset)-\(card.imageIdentity)"` 传给 `.id(itemKey)`（静态确定唯一 ID，避免同卡池重复项导致 `ForEach` 未定义行为，且过滤/换来源卡时准确触发刷新）。
   - 保持每张卡 `108×152` + `.padding(.horizontal, 2)` / `.padding(.vertical, 3)` 与居中布局和原版逐像素一致。
2. **基于 `.task(id:)` 的可取消加载 + 视口外释放状态**：
   - `RelatedCardsBrowserFullCardView` 不再在 `.onAppear` 闭包里做无效的 struct 副本比较，改为在 `init`（初始化 `@State`）或主线程首渲染前同步查一次内存 LRU（`ImageUtils.cachedCardArt` / `ImageUtils.cachedCardArtBG`）以消除首帧占位图闪烁，并用 `.task(id: card.imageIdentity)` 承接未命中时的异步加载：
     - 若首帧尚未命中内存 LRU，先二次检查缓存，仍未命中则 `await` 一个基于 `withTaskCancellationHandler` 包装的异步加载（走 `ImageUtils` 的 `.bulk` 通道并绑定取消 token），视图滑出视口或换卡时 SwiftUI 自动取消任务；
   - 在 `.onDisappear` 中将 `@State private var image = nil` 释放（内存 LRU 256 仍持有缓存，滚回秒出，防止 `LazyVGrid` 长期保留已实现单元格图像导致长距离滚动内存单调上涨）。
   - 支持注入自定义加载闭包（默认调用 `ImageUtils`），便于单测计数。
3. **清理过时注释与明确已知边界**：
   - 删除 `RelatedCardsBrowserPanel.swift:389, 504`、`RelatedCardsTooltipPanel.swift:176` 等“baseline 10.15 / LazyVGrid needs macOS 11”过时注释；
   - `RelatedCardsTooltipPanel` 仅在 `!hasLargePool`（≤ 20 张）时渲染网格，保留其自适应行列缩放算法不动；
   - `RelatedCardsBrowserTileListView`（`outfinder_use_card_tiles` 默认 `false`）仍为 O(N) 视图，登记为旧版已知限制，依赖下方 `ImageUtils` 分级调度兜底。

### 2. `ImageUtils` 复用既有内存 LRU/负缓存 + 分级调度器 + 100 MB 卡图磁盘 LRU（`HSTracker/UIs/ImageUtils.swift`）

1. **配置键与作用域**：
   - 在 `ImageUtils.swift` 内通过 `extension Settings` 新增 `static let image_disk_cache_limit_mb = "image_disk_cache_limit_mb"` 与 `@UserDefault(key: Settings.image_disk_cache_limit_mb, defaultValue: 100) static var imageDiskCacheLimitMB: Int`（下限钳制 `max(10, ...)`）。
   - **磁盘 100 MB LRU 仅管控卡图目录**：`Paths.cards`、`Paths.cardsBG`、`Paths.arts`、`Paths.heroes`（当前膨胀主因 `cards/ 662 MB`）；**不包含 `Paths.tiles`**（记牌器卡条每行必需小图，目前仅 77 MB，避免首次裁剪按旧下载时间误删常用卡组 tile）。
2. **拆出可注入内部组件 `ImageLoadScheduler`（放在 `ImageUtils.swift` 内，不动 `project.pbxproj`）**：
   - 保留现有全部公共方法签名与主线程 `completeOnMain` 语义，复用既有的 5 个 256 项 `SynchronizedLRUCache` 与 404 `missing` 负缓存（`ImageUtils.swift:41-51`）；新增带优先级（`.interactive` / `.bulk`）与可取消 token 的重载给大卡池使用（全部既有 32 处调用默认走 `.interactive`）。
   - **整条 `loadImage` 流水线统一经过调度器**（解决磁盘命中无界并发冲入 `DispatchQueue.global()` 问题；注：3.27 GB 尖峰主因是非懒加载瞬间实例化数千视图与图像，调度限流为防冷/热并发冲击与队头阻塞的协同防线）：
     - **合并（Coalescing）发生在读盘之前**：合并键包含 `type` + `lang`（对 `.cardArt`/`.cardArtBG`）+ `cardId`（含 `_triple`），与 `missingKey` 口径一致；同 key 已在飞/排队时仅追加 `(token, completion)`；若原本是 `.bulk` 排队而新来了 `.interactive` 请求，将其优先级提升为 `.interactive`。
     - **双优先级队列防队头阻塞**：`.interactive`（FIFO）严格优先于 `.bulk`（LIFO，优先加载用户当前停留视口，且设合理等待上限/支持取消）。
     - **分段有界并发**：本地磁盘读取与 `NSImage(contentsOf:)` 解码并发上限 **`6`**（可注入配置）；网络下载 `URLSessionDataTask` 并发上限 **`4`**（可注入配置）。
     - **精确取消**：调用 `cancel(token)` 移除对应回调；若该 key 剩余回调为空且尚未开始执行，直接移出等待队列；若已开始磁盘/网络任务则按需取消 `URLSessionDataTask`。
3. **拆出可注入内部组件 `DiskCacheTrimmer`（放在 `ImageUtils.swift` 内，不动 `project.pbxproj`）**：
   - **LRU 依据**：本地磁盘命中读取图片时，若距文件上次修改时间 `> 1 小时`，在 `.utility` 串行队列异步刷新 `.modificationDate = Date()`（减少 APFS 无谓元数据写）。
   - **裁剪触发与串行化**：
     - 同一 `.utility` 串行队列承接全部裁剪与 `clearCache()` 目录清理，杜绝并发竞态；
     - 线程安全累计新写入字节数/张数：累计新写 `≥ 2 MB` 或 `≥ 20 张` 触发一次异步裁剪，并在 App 启动后后台执行一次初始裁剪；
     - 仅扫描 4 个卡图目录下的常规图片文件（`.jpg` / `.png`），跳过隐藏文件与 `.atomic` 临时文件；
     - 当总大小 `> limitBytes`（默认 `100 MB`）时，按 `.contentModificationDateKey` 从旧到新删除，直至降至 **85%** 低水位（85 MB），全部 I/O 错误仅记日志，绝不阻塞主线程。

### 3. 单元测试（写入现有测试文件，不改 `project.pbxproj`）

- 归入 `HSTrackerTests/CardTooltipTests.swift`：
  1. **磁盘 LRU 裁剪测试**（注入临时目录，绝不碰用户真实 `Application Support/HSTracker`）：写入总计超过上限的多批 `.jpg`/`.png` 文件（递增 mtime，附带隐藏文件确认跳过），裁剪后验证总大小 `≤ 85%`、最新文件保留、最旧文件删除；未超限时零删除；验证 `tiles` 目录不在默认裁剪列表内。
  2. **分级调度、磁盘/网络并发上限与同 Key 合并测试**（注入 stub 磁盘读取与下载闭包，不连真网）：
     - 并发提交 50 个不同 key + 10 个相同 key：验证磁盘在飞 `≤ 6`、网络在飞 `≤ 4`、相同 key 读盘与下载均只发生 1 次且 10 个回调全收到结果；
     - **防队头阻塞测试**：先塞入 30 个慢速 `.bulk` 任务，再提交 `.interactive` 任务，验证 `.interactive` 抢在排队中的 `.bulk` 之前完成；
     - 取消未开始的 `.bulk` 任务后验证其不触发真实读盘/下载。
  3. **大卡池 `RelatedCardsBrowserPanel` 真懒加载测试**：构造 **`3,500`** 张测试卡，使用注入计数 loader 托管在 **`350×480`** `NSWindow` 内并驱动 RunLoop 完成布局，断言实际触发的加载次数 **`< 50`**（而非 3,500）。

## 验收标准

1. **编译通过**：受限环境 Debug 与 Release 增量 `build` 均 `** BUILD SUCCEEDED **`，改动文件 0 新增 warning，`project.pbxproj` 与 `.xcstrings` 无变更。
2. **自动化测试通过**：`CardTooltipTests` 及新增用例 100% 通过；全套 `HSTrackerTests`（跳过 `LocalizationFormatTests`）除既有自编译签名 1 条外，0 新增失败。
3. **实机内存、响应与磁盘验收（Release 包）**：
   - 指定明确的大卡池卡牌（如 3,000+ 张候选池的狂野/标准随机生成卡，记录具体卡名与池大小）：
     - **冷缓存**（先备份/清空 `cards/`）与 **热缓存**各测一次：记录打开浏览面板前 `phys_footprint` 基线，以及打开并上下快速滚动期间每 0.5s 采样的 `phys_footprint` 最大值与增量（新开进程实测峰值 **`≤ 400 MB`**，对比 2026-12-02 历史尖峰 `3,269.39 MB`）；
     - 冷缓存打开大卡池加载期间，悬停手牌/卡条触发大卡预览 **≤ 1s 出图**（无队头阻塞）；
     - 开启 verbose 日志（或在 Debug 复核）统计 5 秒窗口内 `downloading cardArt` 条数，不再出现数千次瞬间刷屏。
   - 触发一次磁盘缓存裁剪后，实测 `du -sh ~/Library/Application\ Support/HSTracker/{cards,cardsBG,arts,heroes}` 合计 **`≤ 100 MB`**（对比现状 `cards/ 662 MB`），且 `tiles/` 未被误删。
   - 视觉排版（3 列 `108×152`、过滤抽屉、悬停大图 tooltip、切换卡条视图）与原版一致，快速滚动无错图/串图。
4. **文档更新**：同步更新 `docs/rewrite/status.md` 与 `docs/PLAN.md` 提交/构建测试记录。

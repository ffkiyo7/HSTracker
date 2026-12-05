# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-05 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 1：Golden Oracle 基线导出器**（阶段 0 已全部收口验收 ✅：P0 止血三包 `fdc71750` / `583cac97` / `fee8b828` + 返工 `da77f64b` 经 4 局天梯 + 练习模式大卡池实机复测全部达标，转入离线最终行模型基线导出）

## 阶段 0 验收摘要（✅ 已完成）
- [x] 语料备份（6 会话 / 60 MB）、清理 `uniffi-cli`（634 MB）、核实 `/Volumes/GM7` Spotlight 已关、拍板第 10 节全部 7 项偏好
- [x] 同日 A/B 与探针 `P0–P6 / V1–V3` 锁定 **1B 单透明窗 + 默认 0 全屏 `.mask` + 非对局 `orderOut` + 切回 `orderFrontRegardless()`**
- [x] `dev0923` 落 P0 三包 + 返工 `da77f64b`（空 `maskedRects` 摘 `.mask`、停跑 3 战棋 Watcher、大卡池真 `LazyVGrid` + 分级限流 + 100 MB LRU、卡库升 `258741`、悬停校准 JSONL + 局末防截断归档）
- [x] **Release 实机复测全部通过（12-05）**：
  - **帧率（4 局构筑天梯，1,436 s / 208,872 帧）**：合并 Avg `145.4` / 中位 **`146.1 fps`**（达同日裸跑 `146.4` 的 **`99.3%–99.8%`**，较止血前 `109.6` 升 `+36 fps`）；4 局中位 `1% low` **`25.8`**（去截图单帧 `26.2`，较裸跑 `27.5` 仅 `−1.3~1.7 fps ≤ 3 fps`）；中位 `miss 8.3%`（裸跑 `8.7%`）；`.mask` 占空比 `8.3%–14.2%`；`skylight_hitch = 0`。（另排障闭环：10 月→12 月 `1% low` 从 ~50 降至 ~25 已实测排除 HSTracker / 采样器 / GM7 / `libMTLHud`，属炉石 `37.2` Unity `6000.3.25f1` 在 macOS `27.3 Beta` 自身 ~115 ms CPU 停顿）
  - **内存与磁盘 LRU**：4 局局内 RSS 峰值 `279.6 MB`（`phys_footprint` 222–292 MB，含 ~169 MB Mono）；练习模式翻大衍生池（限流下载 352 张）**峰值 RSS `376.1 MB ≤ 400 MB`**（较 12-02 事故 `3,269 MB` 降 `−88.5%`）、退池回落 `264 MB` / `footprint 336 MB`；卡图缓存 `662 MB → 91 MB ≤ 100 MB`
  - **数据飞轮**：悬停校准 `/Volumes/GM7/hstracker-corpus/hover-calibration/2026-12.jsonl` 落盘 684 行；GM7 归档 `/Volumes/GM7/hstracker-corpus/raw/Hearthstone_2026_12_05_19_45_39/` 4 份核心日志齐全（防截断保住 `41 KB LoadingScreen.log`）

## 阶段 1 退出标准
- [ ] 基于 `dev0923` 的 `LogFallbackTests`（纯日志、关闭 Mirror）封装离线 Golden Oracle 导出驱动，支持 15 份既有 fixture（16 局）+ GM7 新归档构筑语料
- [ ] 在每个 `BLOCK_END` 完整排空延迟队列（待定玩家动作、16ms 合并器、`main.async`）后，确定性产出标准 JSON 快照（覆盖 `PlayerCardZones` 分区、同名按 `ExtraInfo` 分行/排序/后缀、奥秘、66 种计数器、全局效果、高亮与关联卡，且 `CREATED_BY_` base64 JSON 键序规范化）
- [ ] 连续两轮导出逐字节一致（确定性校验通过），Golden 语料包落盘 `/Volumes/GM7/hstracker-corpus/oracle/` 供阶段 2–3 `cargo test` 零差异对账

## 下一步做什么
1. 盘点 `LogFallbackTests`、15 份 fixture 与 GM7 新归档局，设计 Golden Oracle JSON schema 与 `BLOCK_END` 排空点。
2. 在 `dev0923` 落地离线导出驱动并跑通全量语料导出与双跑确定性校验。

## 等你拍板的问题
- **无**（可直接开工设计并实现阶段 1 Golden Oracle 导出器）。

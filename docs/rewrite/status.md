# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-05 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 0：实测、归档与 `dev0923` 前端止血**（第一步、第二步及全部架构/偏好拍板已完成；第三步 P0 止血包 1 `fdc71750`、包 2 `583cac97`、包 3 `fee8b828` 已全部落地并通过 Debug/Release 增量构建与定向单测，全套回归除既有签名外有 1 条偶发超时（见下），review 返工在工作区待审，待用新 Release 包做实机复测验收）

## 本阶段退出标准
- [x] 备份现有炉石日志到 `/Volumes/GM7/hstracker-corpus/raw/`（6 会话 / 60 MB）并清理 `uniffi-cli`（634 MB）
- [x] 核实 `/Volumes/GM7` Spotlight 索引已关闭
- [x] 跑完重启后同日 A/B（`1a/1b/2a/2b/2b-full/2c`）与真可见独立探针 `P0–P6 / V1–V3`，锁定 **1B 单透明窗 + 默认 0 全屏 `.mask` + 非对局 `orderOut` + 切回 `orderFrontRegardless()`**
- [x] 拍板 7 项个人偏好（Mirror 方案 A 到阶段 4 仍坏即退 B、砍趣闻浮窗、打牌用 Release、卡图缓存 100 MB、1% low 至少 3 局中位数 + 禁 `skylight_hitch` 点名、无署名行 + 维护本页、#1458 不管）
- [x] `dev0923` 落 P0 前端止血项（包 1 `fdc71750` 已完成：空 `maskedRects` 摘全屏 `.mask` + 停跑 3 个战棋 Watcher & 离局清状态 + 小补丁；包 2 `583cac97` 已完成：大卡池真 `LazyVGrid` + `ImageLoadScheduler` 分级限流/合并/取消 + 100 MB 卡图 `DiskCacheTrimmer` LRU）
- [x] `dev0923` 卡库升至 `258741` + 后台悬停校准日志与局末自动归档钩子运转（包 3 已完成；全套 `HSTrackerTests`（跳过 `LocalizationFormatTests`）558 条：552 过 / 4 跳过 / 2 失败——既有自编译签名 `OfficialBuildTests` 1 条 + `ZoneGroupsReplayTests.testACardCreatedIntoTheHandShowsUp` 偶发 `loadDeck` 5 秒主队列超时 1 条；后者单跑 9/9、与前序类联跑 102/102；review 返工后与新增三类联跑 3 轮 63/63、55/55、55/55 均 0 失败，未复现）
- [ ] 止血后复测 Release 帧率与内存验收，消除大卡池尖峰与全屏 `.mask` 掉帧，并实机抽查悬停校准 JSONL 与 GM7 日志归档

## 下一步做什么
1. 使用新编译的 Release 包实机跑 ≥ 3 局构筑天梯：做 `always_mask=0` vs `always_mask=1` 同条件帧率复测、验收大卡池冷/热内存峰值与卡图磁盘 LRU 裁剪幅度，并检查 `/Volumes/GM7/hstracker-corpus/hover-calibration/YYYY-MM.jsonl` 与 `raw/<会话目录>/` 4 份核心日志落盘。
2. 实机验收通过后勾选最后一项退出标准，转入 **阶段 1：Golden Oracle 基线导出器**。

## 等你拍板的问题
- **无**（第 10 节 7 项已全部拍板；确认即可动工第三步）。

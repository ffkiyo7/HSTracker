# HSTracker 重写状态（单页看板）

> **更新日期**：2026-12-05 ｜ 权威设计：[blueprint.md](blueprint.md)

## 当前阶段
- **阶段 0：实测、归档与 `dev0923` 前端止血**（第一步、第二步及全部架构/偏好拍板已完成；第三步 P0 止血包 1 与包 2 已落地并通过 Debug 构建与定向单测，待落包 3 后做全套测试与 Release 复测）

## 本阶段退出标准
- [x] 备份现有炉石日志到 `/Volumes/GM7/hstracker-corpus/raw/`（6 会话 / 60 MB）并清理 `uniffi-cli`（634 MB）
- [x] 核实 `/Volumes/GM7` Spotlight 索引已关闭
- [x] 跑完重启后同日 A/B（`1a/1b/2a/2b/2b-full/2c`）与真可见独立探针 `P0–P6 / V1–V3`，锁定 **1B 单透明窗 + 默认 0 全屏 `.mask` + 非对局 `orderOut` + 切回 `orderFrontRegardless()`**
- [x] 拍板 7 项个人偏好（Mirror 方案 A 到阶段 4 仍坏即退 B、砍趣闻浮窗、打牌用 Release、卡图缓存 100 MB、1% low 至少 3 局中位数 + 禁 `skylight_hitch` 点名、无署名行 + 维护本页、#1458 不管）
- [x] `dev0923` 落 P0 前端止血项（包 1 `fdc71750` 已完成：空 `maskedRects` 摘全屏 `.mask` + 停跑 3 个战棋 Watcher & 离局清状态 + 小补丁；包 2 已完成：大卡池真 `LazyVGrid` + `ImageLoadScheduler` 分级限流/合并/取消 + 100 MB 卡图 `DiskCacheTrimmer` LRU）
- [ ] `dev0923` 卡库升至 `258741` + 后台悬停校准日志与局末自动归档钩子运转（包 3）
- [ ] 止血后复测 Release 帧率与内存验收，消除大卡池尖峰与全屏 `.mask` 掉帧

## 下一步做什么
1. 继续在 `dev0923` 落地 **P0 止血包 3**（卡库升至 `258741` + 后台悬停校准日志 + 局末自动归档钩子）。
2. 包 3 完成后统一跑全套 `HSTrackerTests` 与 Release build，编新 Release 跑 ≥ 3 局天梯做 `always_mask=0` vs `always_mask=1` 同条件复测，并验收大卡池冷/热内存峰值与卡图磁盘 LRU 裁剪幅度，随后转入 **阶段 1：Golden Oracle 基线导出器**。

## 等你拍板的问题
- **无**（第 10 节 7 项已全部拍板；确认即可动工第三步）。

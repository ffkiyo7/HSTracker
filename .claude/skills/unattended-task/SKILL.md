---
name: unattended-task
description: 无人值守地把 HSTracker 的一个任务（重写阶段 3 的 T3-xx、红龙支线的一步、旧 App 的一个修补）从开工做到 PR / 汇报。用户说「去做 T3-01」「接着跑红龙」「做完自己合」或计划任务触发时使用。
---

# 无人值守做一个任务

两条线的边界、验收阶梯和必须停下的事在 `docs/agent/README.md`，路径归属在 `scripts/agent/lanes.json`。这里只写步骤。

## 1. 开工

- 一个任务一个分支一个 worktree，一个分支只属于一条线：`scripts/agent/new-worktree.sh <rewrite|red-dragon|maint> <名字>`。
  app 自己建的 worktree（`claude/*` 分支）先 `scripts/agent/new-worktree.sh --prep .`，再 `python3 scripts/agent/lane.py declare <线>`。
- 写任务卡 `$(git rev-parse --git-dir)/agent/task.md`（不入库），四段：
  - **要做什么**：任务书原文位置（如 `docs/rewrite/stage3/README.md` 的 T3-01 行）或用户原话，逐字照抄。
  - **为什么**。
  - **不做什么**：本线以外的路径（`lane.py info` 会列）、任务书写明不在范围的。
  - **做完的标准**：具体命令和期望输出。重写一律含 `scripts/agent/verify.sh` 全过 + 任务书 §5 的验收命令；红龙一律含 `acceptance.md` 对应条目。

## 2. 先写验收

- 重写：先把任务书的验收口径落成测试或对账口径（比如 `oracle-diff --stage` 新口径），跑一遍，记下现在哪些红、为什么红。
- 红龙：先确认 `acceptance.md` 里本步的门槛和对应命令。
- 已有的测试和 Oracle 语料不改；要改先登记偏差（重写）或等用户拍板（红龙）。

## 3. 做

- 每轮结束 Stop hook 自动跑 `scripts/agent/check.sh`，没过会把失败交回来，修好再结束。同一项修 3 轮还不过就停下说明原因。
- 设计放置、任务书没写到的取舍：重写线自定，记 status.md「待你过目」（选了什么、为什么、怎么改回），不停工。
- 新 Oracle 偏差：列行号与影响面，登记进 `deviation.rs` 标「待批」，记进 status.md「待批偏差」，照常推进。

## 4. 收尾

1. commit（Conventional Commits，不带 `Co-Authored-By`、会话链接、「Generated with」行）。红龙支线未经用户指令不 commit。
2. 后台跑 `scripts/agent/verify.sh`，全过再往下。
3. `scripts/agent/review.sh`：Important 修掉后重新 commit → verify → review；最多 3 轮，第 3 轮还有 Important 就停下交用户。Nit 不返工。
4. 按线：
   - **重写**：`git push -u origin <分支>` → `gh pr create`（标题和正文不写会话链接与「Generated with」）→ 等 CI → `scripts/agent/merge-gate.sh <PR号>`。合并只走这个脚本。
   - **旧 App 维护 / 门禁**：push + 开 PR，停下，由用户合。
   - **红龙**：不 push。续跑批次、换 rdsim、`--reset-fails`、改数据配比或门槛都等用户拍板；只汇报。
5. 更新看板：重写和维护改 `docs/rewrite/status.md` 本线的小节；红龙改 `docs/red-dragon/status.md`（和 `docs/rewrite/status.md` 里「独立子任务：红龙」那一小节）。

## 5. 必须停下的事

`unsafe`；品牌名；白名单外联网或新依赖（重写线按「重写的放权」先做后报的除外，汇报里不许隐瞒）；下载模拟器运行时或工具链组件；改门禁文件；跨线改动；红龙守护进程的启停与续跑；任何检查环境缺失（退出 3）。停下时说清楚：卡在哪、试过什么、需要用户做什么。

## 6. 汇报

中文，先给结论。必含：做完的标准逐条对应的证据（verify 汇总行 + 证据路径）、手动试过的命令和输出、改了哪些文件（按线）、「待你过目」「待批偏差」新增了什么、没验证到的地方。

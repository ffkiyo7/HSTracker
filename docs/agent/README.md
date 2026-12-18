# 开发门禁：两条线、验收和你管的事

> 规则正文在 [AGENTS.md](../../AGENTS.md)，路径归属和受保护文档在 [`scripts/agent/lanes.json`](../../scripts/agent/lanes.json)。
> 本页只讲这套东西怎么运转。设计原则：规则写一处、脚本任何助手都能跑、唯一拦得住的边界是 CI + 你合 PR。

## 两条线

| | 主线：整体重写 | 支线：红龙贼模型训练 |
|---|---|---|
| 分支 | `rewrite/<任务>`，从 `origin/dev0923` 开 | `red-dragon/<步骤>`，从 `red-dragon/stage-b` 开，只在本地 |
| 只改 | `core/` `proto/` `app/` `docs/rewrite/` 和不属于任何线的旧 App 文件 | `Packages/RedDragon*/` `Mods/RedDragon/` `docs/red-dragon/` 等（见 lanes.json） |
| 看板 | `docs/rewrite/status.md` | `docs/red-dragon/status.md` |
| 合入 | 验收全过经 `merge-gate.sh` 自合 | 不进 `dev0923`；commit / push 等你指令 |

辅助线：`fix/*` 旧 App 维护（你合）、`chore/agent-*` 门禁（你开、你合）。

## 验收阶梯

| 层 | 谁跑 | 内容 | 不过会怎样 |
|---|---|---|---|
| 快检 | 助手每轮改完跑 `check.sh` | 越线、看板行数、pbxproj 4 处、`.xcstrings`；本线快测 | 接着修；退出 3 = 环境缺失，停下 |
| 交付 | 助手 commit 后跑 `verify.sh` | 本线全套（重写含 `test.sh` + clippy + Xcode build/test），证据绑 commit，打印可贴进 PR 的证据段 | 不算交付 |
| CI | GitHub「lanes」 | 用 `dev0923` 上的脚本：一个 PR 一条线、红龙不进 `dev0923`、pbxproj、`.xcstrings`；标出受保护文档 | PR 合不了（设了分支保护后） |
| 合并 | `merge-gate.sh` | 只合 `rewrite/*`：同 commit 证据全过、CI 绿、没动受保护文档、PR「偏离」一节为「无」 | 交你合 |
| 你 | — | 受保护文档的改动、声明了偏离的 PR、看板「等你定 / 待你过目 / 待批偏差」、需要开炉石实测的项 | — |

## 你怎么掌控

- **只看两处**：看板（≤ 80 行，5 节）和 PR 描述（4 节：做了什么 / 验收 / 偏离 spec / 约束 / 要你定）。
- **规矩不会被悄悄改**：spec、blueprint、constraints、阶段任务书、AGENTS.md、lanes.json 改动 → CI 标出 + 只由你合；
  实现偏离它们 → PR 必须写在「偏离」一节，同样只由你合。
- **两线不互踩**：一个 PR 只能碰一条线的路径，CI 用 `dev0923` 上的规则判，PR 改不了。

## 共用资源（两条线都要注意）

- **GM7**：语料（`oracle/`、`oracle-holdout-t2-06/`、`raw/`、`hover-calibration/`）和红龙 `champion/`、`runs*/`、`used-seeds.txt` 不可再生，不改不删；删东西用 `/usr/bin/trash`。
- **CPU**：红龙守护进程在跑时，重写的计时门只作参考，停机后复测（脚本自动降优先级）。Xcode test 同一时间只跑一份（`verify.sh` 有锁）。
- **内置盘**：Rust 只经 `scripts/build-rust.sh`；不下载模拟器运行时。

## 需要你做的一次性设置

给 `dev0923` 设分支保护：要求 PR、要求检查「lanes」通过、禁止强推。「lanes」在这套门禁合进 `dev0923` 后的第一个 PR 上才会出现。

## 已知限制

- 本地脚本不是安全边界，助手能改它们；真正的边界是 CI「lanes」+ 分支保护 + 门禁线只由你合。
- `.claude/settings.json` 的 deny 只对 Claude Code 生效，是额外的防灾项（强推、`reset --hard`、裸 `cargo`、下载运行时），不是规则本身。
- 红龙分支没有这套文件（它不合 `dev0923`），那边的规矩靠 `docs/red-dragon/` 和 AGENTS.md。
- 叠在未合并分支上开工时，`git config branch.<分支>.agentBase <下层分支>` 改本地检查起点；verify / CI / merge-gate 仍按 `origin/dev0923`。

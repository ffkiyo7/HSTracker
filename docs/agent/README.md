# 无人值守开发环境：两条线的边界与验收

> 2026-12-18 建立。路径归属以 [`scripts/agent/lanes.json`](../../scripts/agent/lanes.json) 为准，审查规则见 [`REVIEW.md`](../../REVIEW.md)，做任务的步骤见 `.claude/skills/unattended-task/`。
> 思路：凡是「错一次就收不回来」或「被检查的会话不该自己改」的规矩，不靠提示词，交给 hook、deny 规则、脚本和 CI 执行；AGENTS.md 只留一句话和理由。

## 1. 两条线

| | 主线：整体重写 | 支线：红龙贼模型训练 |
|---|---|---|
| 目标 | 阶段 3：全量规则迁入 `hs-rules`（[stage3/README.md](../rewrite/stage3/README.md)，草案待过目） | Stage B 正式准出（[docs/red-dragon/](../red-dragon/)，在红龙分支上） |
| 分支 | `rewrite/<任务>`，从 `origin/dev0923` 开 | `red-dragon/<步骤>`，从 `red-dragon/stage-b` 开；只在本地，不 push |
| 只改 | `core/` `proto/` `app/` `docs/rewrite/` `scripts/build-rust.sh` `scripts/test.sh`，以及不属于任何线的旧 App 文件 | `Packages/RedDragonCore/` `Packages/RedDragonSim/` `Mods/RedDragon/` `docs/red-dragon/` `docs/research/red-dragon*` `HSTrackerTests/RedDragon*` `HSTrackerTests/Fixtures/RedDragon/` |
| 不改 | 红龙的全部路径；门禁文件 | 其余一切，包括旧宿主 `HSTracker/`、`pbxproj`、`Resources/`、`.xcstrings`（acceptance.md 工程约束） |
| 合入 | 每任务一个 PR，门禁全过后 Claude 经 `merge-gate.sh` 自合进 `dev0923` | 不合入 `dev0923`；Stage D 的 `core/hs-red-dragon/` 已归红龙，怎么合进 `dev0923` 到时由用户定 |
| 无人值守的执行者 | 本机 worktree 里的 Claude 会话 | `stage_b_daemon.py`（自己守门、自己停机）；Claude 只看结果、写日志、修 bug |

另有两条辅助线：**旧 App 维护**（`fix/*`，只改不属于任何线的文件，PR 由用户合）和**门禁**（`chore/agent-*`，只由用户开、用户合）。

分支名前缀定线；app 自动起名的 `claude/*` 分支先 `python3 scripts/agent/lane.py declare <线>`，一个分支只属于一条线、声明后不能换。`dev0923` / `master` / `dev` 上不直接改文件。

## 2. 两条线共用的东西

- **看板**：两条线各写各的。`docs/rewrite/status.md` 和 `docs/rewrite/constraints.md` 只由重写和门禁两条线写（status.md 维护线也能写），红龙只写 `docs/red-dragon/status.md`。红龙分支拿到这套门禁之前，它那份 `docs/rewrite/status.md` 已退回与 `dev0923` 的合并基点一致，单向合入不会冲突。
- **GM7**：重写的工具链、target、Oracle 语料，红龙的全部产物都在这。语料（`oracle/`、`oracle-holdout-t2-06/`、`raw/`、`hover-calibration/`）和红龙的 `champion/`、`runs/`、`runs-stage-b/`、`used-seeds.txt` 不可再生，Claude 不能编辑、不能删。删东西一律 `/usr/bin/trash <绝对路径>`。
- **CPU**：守护进程常驻 8 个进程时，重写的计时门（快档 ≤ 3 s、lex ≤ 20 ms）测出来的数字只作参考，要在停机后复测；检查脚本自动降优先级。Xcode test 同一时间只跑一份（`verify.sh` 里有锁）。
- **守护进程用的 rdsim**：`red-dragon-sim/tmp/swift-build-stage-b/release/rdsim`。往这里重新构建会让下一次续跑判定「换程序」、作废进行中的一代；检查一律用 `tmp/swift-build-agent-check-*`。
- **内置盘**（约 19 GB 空闲）：Rust 只经 `scripts/build-rust.sh`（12-18 一次裸 `cargo --version` 往 `~/.rustup` 装了 1.3 GB）；不下载模拟器运行时。

## 3. 验收阶梯

| 层 | 谁触发 | 内容 | 不过会怎样 |
|---|---|---|---|
| L0 每次改文件 | PreToolUse hook | 改的文件是不是本线的；危险命令（见第 5 节） | 当场拦下，理由交回 Claude |
| L1 每轮结束 | Stop hook → `scripts/agent/check.sh` | 越线检查、pbxproj 4 处登记、`.xcstrings` 规则；重写：Rust 快档 + rustfmt + 协议新鲜度；红龙：Python 单测 + 改过的包编译；门禁：脚本单测 | 日志尾巴交回 Claude 接着修，每个用户回合最多 3 次；环境缺失只拦 1 次 |
| L2 交付 | Claude 在 commit 后跑 `scripts/agent/verify.sh` | 重写：`scripts/test.sh` 全量 + clippy + Xcode build + Xcode test（只许挂 `OfficialBuildTests.testHostAppIsRecognizedAsOfficial`）；红龙：两个包 `swift test` + Python 单测 + `rdsim fixtures` + 旧宿主零改动；维护：Xcode build/test | 写证据 `.git/agent/evidence/<sha>.json`，`ok: false` |
| L3 合并 | `review.sh` + CI + `merge-gate.sh` | 新会话独立审查（按集成分支上的 REVIEW.md）；CI `agent-lanes`；合并门核对同一 commit 的证据、审查 APPROVE 且 0 Important、CI 全绿 | 不合；审查最多 3 轮，之后交用户 |
| L4 用户 | 你 | 任务书 / 验收口径、「待你过目」「待批偏差」、红龙的批次拍板、需要开炉石实测的项 | — |

各线的「做完」：
- **重写任务**：任务书 §5 的验收命令照跑 + L2 全过 + L3 合入；有未批偏差的任务不标 ✅。
- **红龙步骤**：`acceptance.md` 对应门槛（Stage B 正式准出是 `--accept` 六项全过）；代码改动 L2 全过；commit 等用户指令。
- **旧 App 维护**：L2 全过 + PR，用户合；动了界面要 Debug 版截图，需要对局复现的写明没实测。

## 4. 自动做 / 先做后报 / 必须停

| | 主线：重写 | 支线：红龙 |
|---|---|---|
| 自动做 | 类型放置、任务书没写到的取舍、阶段 3 任务书拆分（记「待你过目」）；新 Oracle 偏差登记「待批」后照常推进；门禁全过自合并 | 守护进程按已批命令跑完一批后自己停（`--max-hours`、`fails ≥ 4`、incident）；Claude 读 `SUMMARY.md`、写 `stage-b-log.md`、修脚本 bug 并补单测 |
| 先做后报 | 以 AGENTS.md「重写的放权」为准。那条转述来的放宽（「除 `unsafe` 外先做后报」）在 status.md「等你定」，没写进 AGENTS.md | — |
| 必须停 | `unsafe`；新增或升级依赖、工具链组件、新的联网步骤；品牌名；改门禁文件；跨线改动 | 续跑下一批；换 rdsim；`--reset-fails`；改数据配比、锚点、门槛；跑 `--accept`；任何 commit / push |
| 两边都停 | 检查环境缺失（GM7、CardDefs.bin、签名）；同一项修 3 轮不过；审查 3 轮仍有 Important；下载模拟器运行时 | |

停下时说清楚：卡在哪、试过什么、需要你做什么。

## 5. 硬门禁清单

**deny 规则**（`.claude/settings.json`，从 worktree 根目录启动会话才生效）：强推、`reset --hard`、`checkout --`、`restore`、`clean`、`stash drop/clear`、`branch -D`、`worktree remove --force`、直接 `gh pr merge` / `gh api …merge…`、`gh release`、`gh repo delete`、推 upstream；裸 `cargo` / `rustc` / `rustup`；`xcodebuild -download*`、`simctl runtime add`；读 `.env`；编辑门禁文件；编辑 GM7 上的语料和红龙产物。

**PreToolUse hook**（`lane.py guard` / `bash-guard`，按文件所在 worktree 的分支判线；组合命令逐段看，跟随 `cd X &&` 和 `git -C X`，heredoc 正文不当命令）：越线改文件；集成分支上直接改；手改验证证据、审查结果和 Stop 记录（`.git/agent/`）；递归 / 强制 `rm`（临时目录除外）；重写分支合并 red-dragon；直推 `dev0923`；红龙分支 push；`--reset-fails`；`swift build/test` 不带 `--scratch-path`；往守护进程的 scratch 构建 release rdsim。

**CI**（PR 到 `dev0923` 时跑，不要密钥）：
- `agent-lanes.yml`，检查名「lanes」：一个 PR 只属于一条线、红龙文件不进 `dev0923`、共用看板分节、pbxproj 登记（Xcode 同步组目录里的文件不用登记，自动跳过）、`.xcstrings`。用 `pull_request_target`，workflow 和检查脚本都取 `dev0923` 上的那份，PR 里的代码只当数据读、不执行，所以 PR 改不了 CI 的判定。引入它的这个 PR 自己不会触发它（`dev0923` 上还没有）。
- `agent-gate-tests.yml`，检查名「gate-tests」：门禁脚本单测，要执行 PR 里的代码，所以用 `pull_request`，只作参考。

**本地脚本也跑集成分支那份**：`verify.sh`、`review.sh`、`merge-gate.sh` 启动时先从 `origin/dev0923` 取出 `scripts/agent/` 再执行那一份；`merge-gate.sh` 还要求 PR 上有「lanes」且成功，CI 没跑就不合。

**`.xcstrings` 新词条放行**：新游戏词条的 key 写进 `docs/tasks/xcstrings-allow-new-keys.txt`（一行一个，`#` 起注释），本地 `check.sh` 和 CI 都读它，等于 `--allow-new-key`。

门禁文件：`.claude/settings.json`、`.claude/hooks/`、`scripts/agent/`、`REVIEW.md`、`.github/workflows/`。Claude 改不了它们（deny），改规矩由你本人动手，或在 `chore/agent-*` worktree 里临时去掉那几条 deny 让 Claude 改、你合。

## 6. 需要你在本机或 GitHub 上做的事

1. **给 `dev0923` 设分支保护**（仓库是公开的，免费）：Settings → Branches → `dev0923`：要求 PR、要求检查「lanes」通过、禁止强推。一个人用不用要求代码审查。没设之前 CI 只报不拦，`merge-gate.sh` 仍会在本地再跑一遍 CI 口径的检查。「lanes」要等这套门禁合进 `dev0923` 之后的第一个 PR 才会出现，出现后再把它设成必过。
2. **auto 模式的信任环境**（已配好，12-18）：`~/.claude/settings.json` 的 `autoMode.environment` 里有保护条目（`dev0923` / `master` / `dev` 只经 PR、GM7 语料不可再生、upstream 只读、大下载先问），也有你在本仓库跑 `/auto-mode-setup` 写入的信任仓库（本仓库，`origin` 为公开的 `ffkiyo7/HSTracker`，`upstream` 只读）；`soft_deny` 另加了 `git push origin dev0923:*`。那次是追加写入，旧的「Trusted repo」（指向桌面目录、没有远端）和泛指的「Source control」两条还留着，和新条目重复或矛盾，删掉旧的两条即可。改信任范围只由你本人动手。
3. **sandbox 暂不开**：xcodebuild 要写 `~/Library/Developer`、构建要读写 GM7、github.com 走本机代理，开了大概率要放一串例外；先靠上面的 deny + hook。

## 7. 怎么无人值守地跑

- **本机会话**（能用 GM7 和 Xcode，hooks 生效）：`scripts/agent/new-worktree.sh rewrite t3-01`，然后 `cd .claude/worktrees/t3-01 && claude --permission-mode auto`，告诉它「按 unattended-task skill 做 T3-01」。
- **无头**：同一目录里 `claude -p --permission-mode auto "按 unattended-task skill 做 T3-01，做完按 skill 汇报"`。
- **定时**：桌面 app 的计划任务跑在本机，适合「每天早上读红龙 `SUMMARY.md` 和守护进程退出码，写进 stage-b-log 并汇报，不续跑」这类只读巡检。
- **云端线程 / 云端计划任务**：拿不到 GM7、Xcode 和本机签名，L2 一项也过不了；只适合写文档、拆任务书，PR 照样过 CI 的越线检查。

## 8. 已知限制

- hook 和 deny 只在本机、并且会话从带这些文件的 worktree 启动时生效。红龙分支还没有这套文件（它从不合 `dev0923`），在红龙分支上开的会话目前只有 CI 管不到的「靠自觉」。
- deny 只看命令文本，`sh -c '…'`、`/usr/bin/git` 这类写法看不穿；hook 能看穿组合命令，但也不是安全边界。
  Bash 仍然改得动门禁文件（比如 `sed -i`）。本地脚本跑 `dev0923` 那份只防「跑偏」：会话能改的东西（hooks、settings.json、调用的命令）都在它自己手里，本地没有真正的安全边界。
  真正的边界只有一条：GitHub 分支保护要求「lanes」通过，而「lanes」用的是 `dev0923` 上的 workflow 和脚本；再加上门禁文件的改动（infra 线）只由你合。重写 PR 碰了门禁文件，「lanes」就过不了。
- Stop hook 每回合最多拦 3 次，放行后代码可能仍是红的；`merge-gate.sh` 只认同一 commit 的全过证据，所以红的进不了 `dev0923`。
- 证据和审查结果放在 `.git/agent/` 里，不入库；换机器要重跑。
- 叠在另一个还没合的分支上开工时，越线检查默认从本线基座（`origin/dev0923`）算起，会把下层分支的改动也算进来。
  用 `git config branch.<分支>.agentBase <下层分支>` 改本地检查的起点；CI 和 `merge-gate.sh` 仍按 `origin/dev0923` 算，不受影响。

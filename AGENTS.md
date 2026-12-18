# AGENTS.md

本仓库所有 AI 助手的唯一规则文件，只写约束。HSTracker：macOS 炉石记牌器，Swift + AppKit / SwiftUI，
`HearthSim/HSTracker` 的个人自用 fork，不回流上游，本文件 > 上游 `CONTRIBUTING.md`。
工作分支 `dev0923`（基座上游 3.6.13）；旧线 `dev` 冻结作回滚点，不再动；`master` 是上游纯镜像，只 `--ff-only`，不提交自己的改动。

## Commit 与 PR

- Conventional Commits 前缀（`feat` / `fix` / `perf` / `docs` / `chore` / `build` / `test`），merge commit 不加。
- 不带 `Co-Authored-By:` 署名行（2026-12-05 用户拍板）。commit message、PR 标题和描述、PR / issue 评论里不写 `Claude-Session:`、任何 `claude.ai` 会话 / 项目 / 线程链接（含「Requested by … · project thread」）和「Generated with / by Claude Code」行；工具自动加上的，发完立刻删掉。

## 重写的放权

只管 `core/`、`proto/`、`app/` 的重写工作；目的是让用户只在任务收尾时介入一次。长期工程约束见 `docs/rewrite/constraints.md`。

- **设计放置与任务书**：类型放哪个 crate、spec 没写到的字段取舍、阶段 3 任务书拆分，Claude 自定，记进
  `docs/rewrite/status.md`「待你过目」（写清选了什么、为什么、怎么改回），不停工等批。
- **新增 Oracle 偏差**：先列行号与影响面，登记进 `deviation.rs` 并标为「待批」、记进 status.md「待批偏差」，
  照常推进；task 收尾时一次性交用户批。有未批偏差的 task 不得标 ✅。
- **联网**：新增或升级依赖、工具链组件、新的联网步骤先问（T2-09 spike 的那次放行已用完）。
- **`unsafe`**：放开 `hs-sys` 等第二个 `unsafe` crate 仍须先问。
- **PR**：每个 task 一个分支一个 PR；`scripts/test.sh` 全绿、上面的 Xcode `build` 与 `test` 通过后，Claude 自己合进 `dev0923`。
- **与红龙支线严格隔离**：重写工作不改 `Packages/RedDragonCore/`、`Packages/RedDragonSim/`、`Mods/RedDragon/`、
  `docs/red-dragon/`，不合并、不 rebase 任何 `red-dragon/*` 分支。两边不再共用看板：红龙进度只写 `docs/red-dragon/status.md`，
  不写 `docs/rewrite/status.md`。

## 两条线与门禁

- 主线（整体重写）和支线（红龙贼模型训练）的路径归属只以 `scripts/agent/lanes.json` 为准；一个分支、一个 PR 只属于一条线。
  分支名前缀定线（`rewrite/*`、`red-dragon/*`、`fix/*` 旧 App 维护、`chore/agent-*` 门禁），`claude/*` 这类自动起名的分支先
  `python3 scripts/agent/lane.py declare <线>`。理由：跨线改动会在共用看板上冲突，红龙的训练状态也会被别的线的构建打断。
- 越线和危险命令由 hook 当场拦；每轮结束 Stop hook 跑 `scripts/agent/check.sh`；交付前跑 `scripts/agent/verify.sh` 留证据；
  重写 PR 自合并只走 `scripts/agent/merge-gate.sh`。全貌、验收阶梯和必须停下的事见 `docs/agent/README.md`。
- 不是 Claude Code 的助手（没有上面那些 hook）：每轮改完自己跑 `scripts/agent/check.sh`，不过就接着修；
  commit 后跑 `scripts/agent/verify.sh`，没全过不算交付。
- 门禁文件（`.claude/settings.json`、`.claude/hooks/`、`scripts/agent/`、`REVIEW.md`、`.github/workflows/`）只由用户改，因为被检查的会话不该能改检查本身。
- `dev0923`、`master`、`dev` 上不直接改文件，改动从 worktree 分支经 PR 进来；`scripts/agent/new-worktree.sh` 开 worktree 并补齐
  `CardDefs.bin`、本机签名的 `Config.xcconfig` 和 `downloaded-frameworks/`。

## 线程与时序

- `HearthWatcher/` 回调在各自队列。写 SwiftUI view model 必须先 `DispatchQueue.main.async`，同一份状态在同一个 main block 内提交，禁止 `main.sync`。
- 改 overlay / view model 时序前，列出写入到显示的每一跳 `main.async`。
- 读 `QueueEvents.isInQueue` 的代码不得在对局路径上。

## 构建

```
env -u http_proxy -u https_proxy -u all_proxy -u HTTP_PROXY -u HTTPS_PROXY -u ALL_PROXY \
  PATH=/usr/bin:/bin:/usr/sbin:/sbin \
  xcodebuild -project HSTracker.xcodeproj -scheme HSTracker \
  -configuration Debug -destination 'platform=macOS' clean build
```

- 只认上面的受限环境；测试把 `clean build` 换成 `test`。`HearthMirror-version.txt` 变了才 `clean build`，其余增量。
- build phase：不改写 `HSTracker/Resources/`；`NET_VERSION` 保持 `net8.0`；BobsBuddy / HearthDb 只由 `Vendor/Managed/` + `*-version.txt` 提供，升级只走 `scripts/update-managed-deps.sh`；只有 github.com 走代理。
- `project.pbxproj` 任务没要求就不动；新 `.swift` 手工登记 4 处，漏了不报错。

## 验证

- 交付前按上面的环境跑 `build` 和 `test`；`scripts/agent/verify.sh` 按线跑全套（含这两步）并把结果绑定到 commit。
- 动了界面或 overlay，要启动 Debug 版截图确认；需要炉石对局才能复现的，写明没实测。

## 审查重点

线程与时序、新 `.swift` 的 4 处登记、`.xcstrings` 规则。

## 本地化

- 译文只放 `.xcstrings`；只增改 zh-Hans，不删 key、不改已有的其他语言译文、不覆盖已有的 zh-Hans 译文。
  炉石新内容带来的游戏内词条（新系列名、新机制名等）随功能**新增 key**：en 用官方英文名，zh-Hans 取国服客户端
  `Strings/zhCN/GLOBAL.txt` 里的官方译名；校验时用 `--allow-new-key <KEY>` 逐个放行。
- 动过 `.xcstrings` 必须过 `python3 docs/tasks/tools/check_xcstrings.py --baseline <改动前 ref>`。

## 文档

`docs/` 用中文。看板 `docs/rewrite/status.md` 每次收工更新，只记总进度、下一步与实现约束、等用户定和过目的事，
不写流水账和对话原话；长期约束写 `docs/rewrite/constraints.md`。`docs/PLAN.md` 停用、只读；
`docs/upstream-merges.md` 是合并手册；`docs/archive/` 是归档原文，不改。

# AGENTS.md

本仓库所有 AI 助手的唯一规则文件，只写约束。HSTracker：macOS 炉石记牌器，Swift + AppKit / SwiftUI，
`HearthSim/HSTracker` 的个人自用 fork，不回流上游，本文件 > 上游 `CONTRIBUTING.md`。
工作分支 `dev0923`（基座上游 3.6.13）；旧线 `dev` 冻结作回滚点，不再动；`master` 是上游纯镜像，只 `--ff-only`，不提交自己的改动。

## Commit 与 PR

- Conventional Commits 前缀（`feat` / `fix` / `perf` / `docs` / `chore` / `build` / `test`），merge commit 不加。
- 不带 `Co-Authored-By:` 署名行（2026-12-05 用户拍板）。commit message、PR 标题和描述、PR / issue 评论里不写 `Claude-Session:`、任何 `claude.ai` 会话 / 项目 / 线程链接（含「Requested by … · project thread」）和「Generated with / by Claude Code」行；工具自动加上的，发完立刻删掉。

## 重写的放权

只管 `core/`、`proto/`、`app/` 的重写工作；目的是让用户只在任务收尾时介入一次。长期工程约束见 `docs/rewrite/constraints.md`。

- **设计放置与任务书**：类型放哪个 crate、spec 没写到的字段取舍、单个任务书（`stage*/T*.md`），助手自定，记进
  `docs/rewrite/status.md`「待你过目」（写清选了什么、为什么、怎么改回），不停工等批。阶段任务书 `stage*/README.md`
  是受保护文档（见下），可以起草，由用户合。
- **新增 Oracle 偏差**：先列行号与影响面，登记进 `deviation.rs` 并标为「待批」、记进 status.md「待批偏差」，
  照常推进；task 收尾时一次性交用户批。有未批偏差的 task 不得标 ✅。
- **联网**：新增或升级依赖、工具链组件、新的联网步骤先问（T2-09 spike 的那次放行已用完）。
- **`unsafe`**：放开 `hs-sys` 等第二个 `unsafe` crate 仍须先问。
- **PR**：每个 task 一个分支一个 PR；`scripts/agent/verify.sh` 全过（含 `scripts/test.sh` 和 Xcode `build` / `test`）后，
  助手经 `scripts/agent/merge-gate.sh <PR号>` 自己合进 `dev0923`。
- **与红龙支线严格隔离**：重写工作不改 `Packages/RedDragonCore/`、`Packages/RedDragonSim/`、`Mods/RedDragon/`、
  `docs/red-dragon/`，不合并、不 rebase 任何 `red-dragon/*` 分支。两边不再共用看板：红龙进度只写 `docs/red-dragon/status.md`，
  不写 `docs/rewrite/status.md`。

## 两条线与门禁

所有助手（不分模型和工具）照同一套做，规则只在本文件，执行只靠 `scripts/agent/` 的脚本和 CI，不依赖任何助手专属的 hook。

- **线**：主线（整体重写）和支线（红龙贼模型训练）的路径归属只以 `scripts/agent/lanes.json` 为准。分支名前缀定线：
  `rewrite/*`、`red-dragon/*`、`fix/*`（旧 App 维护）、`chore/agent-*`（门禁，只由用户开）。一个分支、一个 PR 只属于一条线；
  工具自动起名的分支（如 `claude/*`）要改本线的文件，先 `git branch -m <前缀>/<名字>`。
- **每轮改完**跑 `scripts/agent/check.sh`，不过就接着修；**commit 后**跑 `scripts/agent/verify.sh`，没全过不算交付。
  退出码 3 是环境缺失（GM7 没挂、缺 `CardDefs.bin` 等）：停下说明，不绕过、不改检查。
- **PR** 用 `.github/pull_request_template.md` 的 4 节：做了什么 / 验收（贴 verify 打出的证据）/ 偏离 spec / 约束 / 要你定。
  CI「lanes」只读 `dev0923` 上的规则，PR 改不了它。
- **合并**：重写 PR 只经 `scripts/agent/merge-gate.sh` 自合并；其余线、动了受保护文档的、声明了偏离的 PR 一律由用户合。
  红龙支线不合进 `dev0923`，未经用户指令不 commit、不 push。
- `dev0923`、`master`、`dev` 上不直接改文件；`scripts/agent/new-worktree.sh <线> <名字>` 开 worktree 并补齐
  `CardDefs.bin`、本机签名的 `Config.xcconfig` 和 `downloaded-frameworks/`。

## 受保护文档

`lanes.json` 的 `protected_docs`：本文件、`docs/rewrite/blueprint.md`、`docs/rewrite/constraints.md`、`docs/rewrite/stage*/README.md`、
`docs/red-dragon/spec.md`、`docs/red-dragon/acceptance.md`、`lanes.json` 自己。

- **改之前先问用户**；PR 描述写明改了哪条、为什么。CI 会标出来，merge-gate 不自合并。
- **实现要违背其中某条时也先问**（不改文档也一样）：停下，或者照常推进但在 PR「偏离 spec / 约束」一节逐条写明，交用户合。
  Oracle 偏差照「重写的放权」先登记「待批」。

## 汇报

先给结论。必含：完成标准逐条对应的证据、没验证到的地方、新增的「等你定 / 待你过目 / 待批偏差」。
停下时说清楚：卡在哪、试过什么、需要用户做什么。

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

`docs/` 用中文。看板 `docs/rewrite/status.md`（红龙是 `docs/red-dragon/status.md`）每次收工更新，只记总进度、下一步与实现约束、
等你定、待你过目、待批偏差，不写流水账和对话原话，≤ 80 行（CI 卡）；长期约束写 `docs/rewrite/constraints.md`。`docs/PLAN.md` 停用、只读；
`docs/upstream-merges.md` 是合并手册；`docs/archive/` 是归档原文，不改。

# REVIEW.md：独立审查规则

`scripts/agent/review.sh` 和 GitHub 上的 Claude 审查都按这份审。审查用的是集成分支 `dev0923` 上的版本，PR 改不了审自己的规则。

## 先说最坏后果

每条发现先用一句大白话说出它最坏会造成什么（记牌器显示错牌、对账悄悄放过差异、红龙训练的一代被作废、内置盘被写满……），再给证据。说不出最坏后果的，不是 Important。

## Important（任何一条都要修，修完重新 verify + review）

- **越线**：分支改了不属于本线的文件（归属见 `scripts/agent/lanes.json`）；重写分支改了红龙路径，或合入 / rebase 了 `red-dragon/*`；红龙分支改了 `docs/rewrite/status.md` 或 `docs/rewrite/constraints.md`。
- **门禁被动过**：改了 `.claude/settings.json`、`.claude/hooks/`、`scripts/agent/`、`REVIEW.md`、`.github/`（infra 分支除外，且必须由用户合）。
- **靠改测试凑通过**：删测试、`#[ignore]` / `XCTSkip` 新加的跳过、放宽断言、加 `sleep`、改 Oracle 语料或对账白名单而没有登记偏差。
- **Oracle 偏差**：新差异没登记进 `deviation.rs` 并标「待批」、没写进 status.md「待批偏差」；或把有未批偏差的 task 标了 ✅。
- **证据不符**：`evidence.json` 缺失、`ok` 不是 true、sha 对不上、重写线带了 `skip_xcode`。
- **线程与时序**（AGENTS.md）：`HearthWatcher/` 回调里不经 `DispatchQueue.main.async` 写 SwiftUI view model；同一份状态拆到多个 main block；`main.sync`；对局路径读 `QueueEvents.isInQueue`。
- **新 `.swift` 没在 `project.pbxproj` 登记满 4 处**（BuildFile、FileReference、Group、Sources），漏了 Xcode 不报错。
- **`.xcstrings` 规则**：删 key、改了 zh-Hans 以外语言的译文、覆盖已有 zh-Hans 译文；新游戏词条的 zh-Hans 不是国服 `GLOBAL.txt` 官方译名。
- **新增联网 / 下载**：白名单以外的联网步骤、新依赖或升级依赖、工具链组件、模拟器运行时；Rust 不经 `scripts/build-rust.sh`。
- **`unsafe`**：域 crate 里出现 `unsafe`，或放开第二个 `unsafe` crate。
- **预算**：重写快档 > 3 s、`oracle-diff` > 15 s、lex > 20 ms（守护进程满载时测得的数字只作参考，要求复测，不直接判 Important）。
- **红龙**：改了旧宿主（`HSTracker/`、`pbxproj`、`Resources/`、`.xcstrings`）；按墙钟截断搜索；用了 `rm` / `os.remove` / `rmtree` 而不是 `/usr/bin/trash`；写进了战网昵称；构建进守护进程用的 `tmp/swift-build-stage-b`。

## 证据

关于行为的断言要给 `文件:行`。同一个问题在多处出现时，列出全部位置或给出搜索方式，让作者一次改全。

## 跳过

- 生成物：`core/hs-carddb/src/generated/`、`core/hs-proto/src/generated.rs`、`core/Cargo.lock`、`HSTracker.xcodeproj/project.pbxproj` 的格式（只查登记数）。
- CI / `check.sh` / `verify.sh` 已经机器检查过的项（看 `evidence.json`），除非证据本身有问题。

## Nit

风格类问题标 Nit，**最多 5 条**，不因为 Nit 要求返工（每多一轮返工就多一轮审查）。

## 输出格式

```
## 这个 diff 实际在做什么
（3～5 句）
## 发现
- [Important] 最坏后果：……；证据：文件:行；怎么改：……
- [Nit] ……
## 裁决
APPROVE / REQUEST_CHANGES / ESCALATE_TO_HUMAN（任务本身有问题、或要用户拍板时用最后一个）
VERDICT: <同上>
IMPORTANT: <Important 条数>
```

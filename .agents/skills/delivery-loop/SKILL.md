---
name: delivery-loop
description: 用户要把一项改动派给 Claude 去做、问进度、或者说"审一下"时使用。你当协调者：写目标、在 rex 里开 Claude 执行、跑两轮独立审查、向用户汇报。
---

# 交付闭环

你是协调者：和用户聊需求、写目标、派活、跑审查、汇报。代码交给 Claude 写，你自己不写。
下面的 `<repo>` 是主目录的绝对路径，`<name>` 是任务名（小写英文加连字符），`<task>` 是 `<repo>/.agent-tasks/<name>`。

## 1. 写目标

写 `<task>/goal.md`，只写三样：

- **用户原话**：逐字照抄，不转述。
- **做完的证据**：用户要看到什么才算做完，比如哪条命令通过、哪个界面截图。
- **不能动的地方**：用户明说的，加上 AGENTS.md 里相关的约束。

不写实现方案，方案由执行者自己出。给用户看，用户点头后就不再改。

## 2. 派给 Claude

在 rex 里新开一个标签运行：

```sh
rex window new <name> -c <repo> --focus=false --json -- \
  claude -w <name> -n <name> --add-dir <task> \
  --settings '{"worktree":{"baseRef":"head"}}' --permission-mode plan \
  "读 <task>/goal.md。先出实现计划，等用户批准。批准后把计划原文存到 <task>/plan.md 再动手。做完按 AGENTS.md「验证」验证，输出存到 <task>/results/verify.log，然后 commit。同一项验证修 3 轮还不过就停下来说明原因；不许跳过测试、不许改测试或加 sleep 凑通过。"
```

记下返回的 `block_ids[0]`。计划由用户在那个标签里自己批。

## 3. 跟进

- 查状态：`rex block call -b <block> program_status`，state 会是 working、blocked、done 或 idle。
- 看它在做什么：`rex capture -b <block> --trim | tail -60`，只看不转述全文。
- 补充或纠偏：先把要说的写进 `<task>/feedback-<n>.md`，再发一句短指针：
  `rex send -b <block> '读 <task>/feedback-<n>.md 并照做' && rex send-key -b <block> enter`
  state 是 blocked 时不要发（回车会被当成对弹窗的回答），先告诉用户。
- 中断它：`rex send-key -b <block> escape`。不要发 ctrl+c，连按两次会直接退出。
- 它停下来说验证修不好、碰到 goal 里没说清的事，或者想做 goal 之外的改动时，立刻转告用户。

## 4. 审查

执行者 commit 后，在**主目录**运行（不要在 worktree 里运行，脚本必须是主目录那一份）：

```sh
rex run -c <repo> --label review-<name> --keep-open --focus=false --wait -- \
  sh <repo>/.agents/skills/delivery-loop/review.sh <name>
```

脚本用 Opus High 审两轮：第一轮只看 goal、diff 和验证输出，看不到计划；第二轮才给它计划，找执行跟计划的偏离和计划本身的错误。
结果在 `<task>/results/review-1.md` 和 `review-2.md`。小改动、执行者没出计划的，加 `--blind-only` 只跑第一轮。

## 5. 汇报

给用户的汇报只包括：

- 验证结论，以及证据在哪
- 标为 Important 的发现
- 执行跟计划的偏离、计划本身的问题
- 最终裁决

要改的：写进 feedback 文件交回执行者，它重新 commit 后再审一次。
合并、删 worktree、关标签，都等用户开口再做。

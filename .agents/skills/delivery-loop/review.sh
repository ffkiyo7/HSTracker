#!/bin/sh
# 两轮独立审查。在主目录运行：sh .agents/skills/delivery-loop/review.sh <任务名> [--blind-only]
# 第一轮只看 goal、diff 和验证输出，读不到计划；第二轮接着同一会话，再给它看计划。
set -eu

name="${1:?用法：review.sh <任务名> [--blind-only]}"
blind_only="${2:-}"
model="${REVIEW_MODEL:-opus}"
effort="${REVIEW_EFFORT:-high}"

repo=$(git rev-parse --show-toplevel)
task="$repo/.agent-tasks/$name"
wt="$repo/.claude/worktrees/$name"

[ -f "$task/goal.md" ] || { echo "缺 $task/goal.md（要在主目录运行）"; exit 1; }
[ -d "$wt" ] || { echo "找不到 worktree：$wt"; exit 1; }
[ -z "$(git -C "$wt" status --porcelain)" ] || { echo "worktree 里还有未提交的改动，先让执行者 commit"; exit 1; }
if [ "$blind_only" != "--blind-only" ] && [ ! -f "$task/plan.md" ]; then
  echo "缺 $task/plan.md；小改动没有计划的话，加 --blind-only"; exit 1
fi

branch=$(git -C "$repo" rev-parse --abbrev-ref HEAD)
sha=$(git -C "$wt" rev-parse HEAD)
base=$(git -C "$wt" merge-base HEAD "$branch")
[ "$sha" != "$base" ] || { echo "worktree 相对 $branch 没有新 commit"; exit 1; }

# 第一轮唯一能读的目录（另外只能读 worktree 本身）
in="$task/review-input"
rm -rf "$in"; mkdir -p "$in" "$task/results"
cp "$task/goal.md" "$in/"
git -C "$wt" diff "$base" "$sha" > "$in/diff.patch"
[ -f "$task/results/verify.log" ] && cp "$task/results/verify.log" "$in/"

sid=$(uuidgen | tr 'A-Z' 'a-z')
cd "$wt"

echo "第一轮（盲审）：${base}..${sha}"
claude -p --model "$model" --effort "$effort" --tools "Read,Grep,Glob" \
  --permission-prompts none --add-dir "$in" --session-id "$sid" "你是独立审查者，只读。当前目录是待审代码的 worktree，commit ${sha}。
审查材料在 ${in}：goal.md 是用户原话和验收要求；diff.patch 是 ${base}..${sha} 的改动；verify.log 是执行者的验证输出，可能没有。
实现计划故意不给你。

按 AGENTS.md 的约束审这个 diff：bug、边界情况、线程和时序、是否超出 goal 的范围、是否真的满足 goal、有没有靠跳过或改测试来通过。
以下情况都算 Important：verify.log 缺失、对不上这个 commit、或者没覆盖 goal 要求的证据；diff 改了 AGENTS.md 或 .agents/ 下的文件。

按下面的格式输出：
## 这个 diff 实际在做什么
（3 到 5 句）
## 发现
（每条标 Important / Nit / Pre-existing，并给出 文件:行）
## 裁决
APPROVE / REQUEST_CHANGES / ESCALATE_TO_HUMAN（goal 本身有问题时用最后一个）" \
  > "$task/results/review-1.md"
echo "→ $task/results/review-1.md"

[ "$blind_only" = "--blind-only" ] && exit 0

echo "第二轮（对照计划）"
claude -p --model "$model" --effort "$effort" --tools "Read,Grep,Glob" \
  --permission-prompts none --add-dir "$in" --resume "$sid" "下面是执行者的实现计划原文。你上一轮的发现已经锁定，不撤回、不修改。现在只补两类：
## 偏离计划
（实际改动和计划不一致的地方，包括计划里写了但没做的）
## 计划本身的问题
（错误的前提、漏掉的情况，可以用上一轮的发现佐证）
## 最终裁决
APPROVE / REQUEST_CHANGES / ESCALATE_TO_HUMAN

计划原文：
$(cat "$task/plan.md")" \
  > "$task/results/review-2.md"
echo "→ $task/results/review-2.md"

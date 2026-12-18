#!/bin/bash
# 独立审查：另起一个只读的 claude -p（看不到作者会话），按 REVIEW.md 审本分支相对基座的 diff。
# 审查规则取自集成分支上的 REVIEW.md / AGENTS.md，PR 改不了审自己的规则。
#
# 用法：scripts/agent/review.sh [--lane <线>]
# 结果：$(git rev-parse --git-common-dir)/agent/reviews/<sha>.md，末两行是
#       VERDICT: APPROVE|REQUEST_CHANGES|ESCALATE_TO_HUMAN 和 IMPORTANT: <条数>
# 同一分支最多审 3 轮（防止为 Nit 一轮轮返工），第 4 轮直接退出 4，交用户。
# 退出码：0 APPROVE；1 REQUEST_CHANGES；4 ESCALATE 或超轮数；64 用法错误。

set -uo pipefail

ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || exit 64
cd "$ROOT"
# ---- 改用集成分支上的那份门禁脚本跑自己：PR 分支改了 scripts/agent/ 也不影响判定。
# 这只防「跑偏」，不是安全边界（真正的边界是 CI + 分支保护，见 docs/agent/README.md 第 8 节）。
if [ "${HSTRACKER_GATE_FROM_BASE:-0}" != 1 ]; then
    _me=$(basename "${BASH_SOURCE[0]}")
    _common=$(cd "$(git rev-parse --git-common-dir 2>/dev/null)" 2>/dev/null && pwd) || exit 64
    _bsha=$(git rev-parse --verify --quiet 'origin/dev0923^{commit}' || true)
    _gdir="$_common/agent/gate-rules/$_bsha"
    if [ -n "$_bsha" ] && [ ! -f "$_gdir/scripts/agent/$_me" ] && git cat-file -e "$_bsha:scripts/agent/$_me" 2>/dev/null; then
        mkdir -p "$_gdir.part" && git archive "$_bsha" scripts/agent | tar -x -C "$_gdir.part" && mv "$_gdir.part" "$_gdir"
    fi
    if [ -n "$_bsha" ] && [ -f "$_gdir/scripts/agent/$_me" ]; then
        HSTRACKER_GATE_FROM_BASE=1 exec /bin/bash "$_gdir/scripts/agent/$_me" "$@"
    fi
    echo "（origin/dev0923 上还没有 scripts/agent/$_me，用本分支的；只有引入门禁的那个分支会这样）" >&2
fi
AGENT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PY="python3 -B"
LANE=""
while [ $# -gt 0 ]; do
    case "$1" in
        --lane) LANE="$2"; shift 2 ;;
        *) echo "review.sh：不认识的参数 $1" >&2; exit 64 ;;
    esac
done
[ -n "$LANE" ] || LANE=$($PY "$AGENT/lane.py" which --quiet)
[ -z "$(git status --porcelain)" ] || { echo "review.sh：先 commit 再审" >&2; exit 64; }

MODEL="${REVIEW_MODEL:-opus}"
EFFORT="${REVIEW_EFFORT:-high}"
MAX_ROUNDS="${REVIEW_MAX_ROUNDS:-3}"

json_get() { $PY -c "import json,sys;m=json.load(open('$AGENT/lanes.json'));print(eval(sys.argv[1]) or '')" "$1"; }
# 审查一律对本线默认基座（重写 = origin/dev0923）的 merge-base 做 diff，不认 agentBase：
# 合并门核对的就是这个基座，叠加分支也得把下层一起审
BASE=$($PY "$AGENT/lane.py" base --lane "$LANE" --default)
SHA=$(git rev-parse HEAD)
BRANCH=$(git symbolic-ref --quiet --short HEAD || echo detached)
MB=$(git merge-base "$BASE" HEAD)
[ "$SHA" != "$MB" ] || { echo "review.sh：相对 $BASE 没有新 commit" >&2; exit 64; }

COMMON=$(cd "$(git rev-parse --git-common-dir)" && pwd)
RDIR="$COMMON/agent/reviews"
mkdir -p "$RDIR"
ROUNDS_FILE="$RDIR/rounds-${BRANCH//\//_}"
rounds=$(cat "$ROUNDS_FILE" 2>/dev/null || echo 0)
if [ "$rounds" -ge "$MAX_ROUNDS" ]; then
    echo "review.sh：$BRANCH 已审 $rounds 轮，不再自动审。把最后一轮的发现交给用户决定。" >&2
    exit 4
fi
IN="$RDIR/$SHA.input"
mkdir -p "$IN"
git show "$BASE:REVIEW.md" > "$IN/REVIEW.md" 2>/dev/null || cp REVIEW.md "$IN/REVIEW.md"
git show "$BASE:AGENTS.md" > "$IN/AGENTS.md" 2>/dev/null || cp AGENTS.md "$IN/AGENTS.md"
git diff "$MB" "$SHA" -- . \
    ':(exclude)core/hs-carddb/src/generated/**' ':(exclude)core/hs-proto/src/generated.rs' \
    ':(exclude)core/Cargo.lock' > "$IN/diff.patch"
git log --format='%h %s' "$MB..$SHA" > "$IN/commits.txt"
EV="$COMMON/agent/evidence/$SHA.json"
if [ -f "$EV" ]; then cp "$EV" "$IN/evidence.json"; else echo '{"missing": true}' > "$IN/evidence.json"; fi

OUT="$RDIR/$SHA.md"
echo "review.sh：第 $((rounds + 1)) 轮，线 $LANE，${MB:0:10}..${SHA:0:10}，模型 $MODEL/$EFFORT"
# 提示词从 stdin 传：--add-dir 收多个目录，提示词放在它后面会被当成第二个目录
PROMPT="你是独立审查者，只读，看不到作者的会话。当前目录是待审代码的 worktree，commit ${SHA}，分支 ${BRANCH}，属于「${LANE}」线。
材料在 ${IN}：REVIEW.md（审查规则，以它为准）、AGENTS.md（仓库约束）、diff.patch（${MB}..${SHA}，已排除生成物）、commits.txt、evidence.json（scripts/agent/verify.sh 留的验证证据；missing 表示没跑）。
需要上下文时读 worktree 里的源码。按 REVIEW.md 审，输出格式照 REVIEW.md 末尾。最后两行必须单独成行：
VERDICT: APPROVE 或 REQUEST_CHANGES 或 ESCALATE_TO_HUMAN
IMPORTANT: <Important 条数>"
printf '%s' "$PROMPT" | HSTRACKER_AGENT_HOOKS=off claude -p --model "$MODEL" --effort "$EFFORT" \
    --tools "Read,Grep,Glob" --permission-prompts none --add-dir "$IN" > "$OUT.tmp"
rc=$?
[ $rc -eq 0 ] || { echo "review.sh：claude -p 退出码 $rc（不算轮数，输出在 $OUT.tmp）" >&2; exit 4; }
grep -Eq '^VERDICT: *[A-Z_]+' "$OUT.tmp" || { echo "review.sh：输出里没有 VERDICT 行（不算轮数，见 $OUT.tmp）" >&2; exit 4; }
printf '\nBASE: %s\n' "$MB" >> "$OUT.tmp" && mv -f "$OUT.tmp" "$OUT"
echo $((rounds + 1)) > "$ROUNDS_FILE"

verdict=$(grep -Eo '^VERDICT: *[A-Z_]+' "$OUT" | tail -1 | sed 's/VERDICT: *//')
important=$(grep -Eo '^IMPORTANT: *[0-9]+' "$OUT" | tail -1 | sed 's/IMPORTANT: *//')
echo "结果：$OUT（VERDICT ${verdict:-缺失}，Important ${important:-?}）"
case "$verdict" in
    APPROVE) [ "${important:-1}" = 0 ] && exit 0; exit 1 ;;
    REQUEST_CHANGES) exit 1 ;;
    *) exit 4 ;;
esac

#!/bin/bash
# Stop：本轮有改动就跑 scripts/agent/check.sh。
#   通过 → exit 0，Claude 可以结束；
#   没过 → 日志尾巴写 stderr，exit 2，Claude 接着修（每个用户回合最多 3 次，之后放行并提醒）；
#   环境缺失（check.sh 退出 3）→ 只拦 1 次，让 Claude 停下说明，不许绕过。
# 注意：exit 1 会被当成 hook 坏了而直接放行，所以失败一律转成 exit 2。
[ "${HSTRACKER_AGENT_HOOKS:-on}" = off ] && exit 0
input=$(cat)
cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null || exit 0
cwd=$(printf '%s' "$input" | python3 -B -c 'import json,sys; print(json.load(sys.stdin).get("cwd",""))' 2>/dev/null)
[ -n "$cwd" ] && [ -d "$cwd" ] && cd "$cwd"
ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || exit 0
cd "$ROOT" || exit 0
[ -x scripts/agent/check.sh ] || exit 0

STATE="$(git rev-parse --git-dir)/agent"
mkdir -p "$STATE"
fp=$( { git rev-parse HEAD; git status --porcelain=v1 -uall; git diff HEAD --binary | shasum
        git ls-files -o --exclude-standard -z | xargs -0 shasum 2>/dev/null; } 2>/dev/null | shasum | cut -c1-40)
[ "$(cat "$STATE/stop-ok" 2>/dev/null)" = "$fp" ] && exit 0

lane=$(python3 -B scripts/agent/lane.py which --quiet 2>/dev/null) || exit 0
base=$(python3 -B scripts/agent/lane.py base --lane "$lane" 2>/dev/null)
mb=$(git merge-base "$base" HEAD 2>/dev/null) || mb=""   # 找不到基座：照常跑 check.sh，由它报「环境缺失」
if [ -n "$mb" ] && [ -z "$(git diff --name-only "$mb")" ] && [ -z "$(git ls-files --others --exclude-standard)" ]; then
    echo "$fp" > "$STATE/stop-ok"
    exit 0
fi

log="$STATE/check.log"
TO=$(command -v timeout || command -v gtimeout || true)
${TO:+$TO 540} scripts/agent/check.sh > "$log" 2>&1
rc=$?
if [ $rc -eq 0 ]; then
    echo "$fp" > "$STATE/stop-ok"
    : > "$STATE/stop-tries"
    echo "check.sh 通过（线 $lane）"
    exit 0
fi

tries=$(( $(cat "$STATE/stop-tries" 2>/dev/null || echo 0) + 1 ))
echo "$tries" > "$STATE/stop-tries"
cap=3
[ $rc -eq 3 ] && cap=1
if [ "$tries" -gt "$cap" ]; then
    python3 -B -c 'import json,sys; print(json.dumps({"systemMessage": sys.argv[1]}, ensure_ascii=False))' \
        "check.sh 本回合已连续 $((tries - 1)) 次没过（线 $lane，退出码 $rc），已放行结束；合并前必须重跑通过。日志：$log"
    exit 0
fi
{
    tail -n 80 "$log" | tail -c 8000
    echo
    if [ $rc -eq 3 ]; then
        echo "（scripts/agent/check.sh：环境缺失）不要绕过、不要改检查：停下，在回复里说清楚缺什么、需要用户做什么。"
    else
        echo "（scripts/agent/check.sh 没过，第 $tries/$cap 次）修好再结束。检查本身有错、或这件事属于另一条线时不要绕过：停下，在回复里说清楚卡在哪。"
    fi
} >&2
exit 2

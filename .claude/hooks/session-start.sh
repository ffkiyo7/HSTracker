#!/bin/bash
# SessionStart：把本分支属于哪条线、能改什么、门禁怎么走、环境缺什么，告诉 Claude（stdout 进上下文）。
[ "${HSTRACKER_AGENT_HOOKS:-on}" = off ] && exit 0
cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null || exit 0
[ -f scripts/agent/lane.py ] || exit 0
state="$(git rev-parse --git-dir 2>/dev/null)/agent"
mkdir -p "$state" 2>/dev/null && : > "$state/stop-tries"
python3 -B scripts/agent/lane.py info --session-start 2>/dev/null
exit 0

#!/bin/bash
# PreToolUse（Edit / Write / NotebookEdit）：按文件所在 worktree 的分支判线，越线就拦（exit 2，理由给 Claude）。
# lane.py 自身出错时退出 1 = 不拦（宁可放过也不把会话卡死；CI 和 merge-gate 还会再查）。
dir="${CLAUDE_PROJECT_DIR:-.}"
[ -f "$dir/scripts/agent/lane.py" ] || exit 0
exec python3 -B "$dir/scripts/agent/lane.py" guard --stdin

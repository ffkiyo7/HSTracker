#!/bin/bash
# PreToolUse（Bash）：拦裸 cargo / rustup、下载模拟器运行时、递归删除、跨线合并、直推 dev0923、
# 红龙支线 push、直接 gh pr merge、--reset-fails、不带 --scratch-path 的 swift build。
dir="${CLAUDE_PROJECT_DIR:-.}"
[ -f "$dir/scripts/agent/lane.py" ] || exit 0
exec python3 -B "$dir/scripts/agent/lane.py" bash-guard

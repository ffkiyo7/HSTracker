#!/bin/bash
# UserPromptSubmit：用户每说一句话，Stop hook 的重试计数清零（上限按「每个用户回合 3 次」算）。
[ "${HSTRACKER_AGENT_HOOKS:-on}" = off ] && exit 0
cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null || exit 0
state="$(git rev-parse --git-dir 2>/dev/null)/agent"
[ -d "$state" ] && : > "$state/stop-tries"
exit 0

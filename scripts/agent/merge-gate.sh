#!/bin/bash
# 重写 PR 的自合并门（AGENTS.md「重写的放权」：验收全过的重写 PR 由助手自己合）。直接 `gh pr merge` 不许用，只走这里。
#
# 用法：scripts/agent/merge-gate.sh <PR 号> [--dry-run]
# 核对（任何一条不满足就不合，交用户）：
#   1. PR 开着、不是草稿、目标 dev0923、分支是 rewrite/*；
#   2. 本地分支 = PR head，同一 commit 有 verify.sh 全过的证据（含 Xcode）；
#   3. CI「lanes」成功，其余检查没有失败或进行中；
#   4. 没动受保护文档（lanes.json 的 protected_docs）；
#   5. PR 描述有模板的 4 节，且「偏离 spec / 约束」一节写的是「无」。
# 合并时锁住 head commit（核对之后有人再推，合并直接失败）。
# 退出码：0 已合（或 --dry-run 全过）；1 有项不满足；64 用法错误。

set -uo pipefail

PR="${1:-}"
DRY=0
[ "${2:-}" = "--dry-run" ] && DRY=1
[[ "$PR" =~ ^[0-9]+$ ]] || { echo "用法：merge-gate.sh <PR 号> [--dry-run]" >&2; exit 64; }

ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || exit 64
cd "$ROOT"
AGENT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PY="python3 -B"
COMMON=$(cd "$(git rev-parse --git-common-dir)" && pwd)

git fetch --quiet origin dev0923 || { echo "merge-gate：git fetch origin dev0923 失败" >&2; exit 1; }
INFO=$(gh pr view "$PR" --json number,state,isDraft,baseRefName,headRefName,headRefOid,statusCheckRollup,body) \
    || { echo "merge-gate：读不到 PR #$PR" >&2; exit 1; }

$PY - "$INFO" "$AGENT" "$COMMON" <<'EOF' || exit 1
import json, os, sys
info, agent, common = json.loads(sys.argv[1]), sys.argv[2], sys.argv[3]
sys.path.insert(0, agent)
import lane as L
m = L.load_manifest()

probs = []
sha, head = info["headRefOid"], info["headRefName"]
if info["state"] != "OPEN": probs.append(f"PR 状态是 {info['state']}")
if info["isDraft"]: probs.append("PR 还是草稿")
if info["baseRefName"] != m["integration_branch"]: probs.append(f"目标分支是 {info['baseRefName']}")
lane = L.lane_of_branch(m, head)
if lane not in m["lanes"] or not m["lanes"][lane]["self_merge"]:
    probs.append(f"分支 {head} 属于「{lane}」线，这条线的 PR 由用户合")

# 2. 证据
local = L.git(["rev-parse", "--verify", "--quiet", f"refs/heads/{head}"], check=False).strip()
if local != sha:
    probs.append(f"本地 {head}（{local[:10] or '不存在'}）≠ PR head {sha[:10]}")
mb = L.git(["merge-base", m["base_ref"], sha], check=False).strip()
ev_path = os.path.join(common, "agent", "evidence", f"{sha}.json")
if not os.path.exists(ev_path):
    probs.append(f"没有 {sha[:10]} 的 verify 证据：先跑 scripts/agent/verify.sh")
else:
    ev = json.load(open(ev_path, encoding="utf-8"))
    if not ev.get("ok"): probs.append("verify 没全过：" + "、".join(s["name"] for s in ev["steps"] if s["rc"] != 0))
    if ev.get("skip_xcode"): probs.append("verify 带了 --skip-xcode，重写 PR 必须含 Xcode build 与 test")
    if ev.get("merge_base") != mb: probs.append("证据的基座和当前 merge-base 不一致：重跑 verify.sh")

# 3. CI
checks = info.get("statusCheckRollup") or []
for want in m["required_ci_checks"]:
    hit = [c for c in checks if (c.get("name") or c.get("context")) == want]
    if not any((c.get("conclusion") or c.get("state") or "").upper() == "SUCCESS" for c in hit):
        probs.append(f"CI「{want}」没有成功（或没跑）")
for c in checks:
    status = (c.get("status") or "").upper()
    concl = (c.get("conclusion") or c.get("state") or "").upper()
    if status and status != "COMPLETED":
        probs.append(f"CI「{c.get('name') or c.get('context')}」还没跑完")
    elif concl not in ("SUCCESS", "NEUTRAL", "SKIPPED", ""):
        probs.append(f"CI「{c.get('name') or c.get('context')}」结果 {concl}")

# 4. 受保护文档
prot = [f for f in L.changed_files(mb, sha, committed=True) if L.is_protected_doc(m, f)] if mb else []
if prot:
    probs.append("动了受保护文档，只由用户合：" + "、".join(prot))

# 5. PR 描述
probs += L.pr_body_problems(info.get("body") or "")

if probs:
    print(f"merge-gate：PR #{info['number']} 不能自合并：")
    for p in dict.fromkeys(probs): print(f"  - {p}")
    sys.exit(1)
print(f"merge-gate：PR #{info['number']}（{head} @ {sha[:10]}）各项核对通过")
EOF

HEAD_SHA=$(printf '%s' "$INFO" | $PY -c 'import json,sys;print(json.load(sys.stdin)["headRefOid"])')
HEAD_REF=$(printf '%s' "$INFO" | $PY -c 'import json,sys;print(json.load(sys.stdin)["headRefName"])')
$PY "$AGENT/lane.py" check --ci --base origin/dev0923 --head "$HEAD_SHA" --branch "$HEAD_REF" || exit 1

if [ $DRY = 1 ]; then echo "merge-gate：--dry-run，不合并"; exit 0; fi
gh pr merge "$PR" --merge --match-head-commit "$HEAD_SHA" \
    || { echo "merge-gate：gh pr merge 失败（head 变了也会失败：重新 verify）" >&2; exit 1; }
echo "merge-gate：PR #$PR 已合入 dev0923。记得更新 docs/rewrite/status.md。"

#!/bin/bash
# 重写 PR 的自合并门（AGENTS.md「重写的放权」：test.sh + Xcode build/test 过了 Claude 自己合）。
# Claude 直接跑 `gh pr merge` 被 deny 规则和 hook 拦着，只能走这里；这里逐条核对，全过才合。
#
# 用法：scripts/agent/merge-gate.sh <PR 号> [--dry-run]
# 核对：PR 开着、不是草稿、目标 dev0923、分支属于可自合并的线（rewrite）；
#       本地分支 = PR head；同一 commit 有 verify.sh 全过的证据（含 Xcode，不认 --skip-xcode）；
#       同一 commit 有 review.sh 的 APPROVE 且 Important 为 0；CI 口径 lane check 通过；
#       GitHub 上的检查没有失败或进行中的。
# 规则一律取 origin/dev0923 上的 lane.py / lanes.json（PR 改不了审自己的规则）；
# 合并时锁住 head commit（核对之后有人再推，合并直接失败）。
# 退出码：0 已合（或 --dry-run 全过）；1 有项不满足；64 用法错误。

set -uo pipefail

PR="${1:-}"
DRY=0
[ "${2:-}" = "--dry-run" ] && DRY=1
[[ "$PR" =~ ^[0-9]+$ ]] || { echo "用法：merge-gate.sh <PR 号> [--dry-run]" >&2; exit 64; }

ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || exit 64
cd "$ROOT"
PY="python3 -B"
COMMON=$(cd "$(git rev-parse --git-common-dir)" && pwd)

git fetch --quiet origin dev0923 || { echo "merge-gate：git fetch origin dev0923 失败" >&2; exit 1; }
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
    echo "merge-gate：origin/dev0923 上还没有 scripts/agent/$_me，门禁没上线前不自合并" >&2; exit 1
fi
AGENT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

INFO=$(gh pr view "$PR" --json number,state,isDraft,baseRefName,headRefName,headRefOid,statusCheckRollup,url) \
    || { echo "merge-gate：读不到 PR #$PR" >&2; exit 1; }

$PY - "$INFO" "$AGENT/lanes.json" "$COMMON" "$ROOT" "$AGENT" <<'EOF'
import json, os, subprocess, sys
info = json.loads(sys.argv[1]); m = json.load(open(sys.argv[2], encoding="utf-8"))
common, root, agent = sys.argv[3], sys.argv[4], sys.argv[5]
sys.path.insert(0, agent)
import lane as L

probs = []
sha, head, base = info["headRefOid"], info["headRefName"], info["baseRefName"]
if info["state"] != "OPEN": probs.append(f"PR 状态是 {info['state']}")
if info["isDraft"]: probs.append("PR 还是草稿")
if base != m["integration_branch"]: probs.append(f"目标分支是 {base}，不是 {m['integration_branch']}")

lane, src = L.resolve_lane(m, head, cwd=root)
if lane not in m["lanes"] or not m["lanes"][lane].get("self_merge"):
    probs.append(f"分支 {head} 属于「{lane}」（{src}），这条线的 PR 由用户合，不自合并")

local = subprocess.run(["git", "rev-parse", "--verify", "--quiet", f"refs/heads/{head}"], cwd=root,
                       capture_output=True, text=True).stdout.strip()
if local != sha:
    probs.append(f"本地 {head}（{local[:10] or '不存在'}）≠ PR head {sha[:10]}：先把本地分支对齐再验证")
mb = subprocess.run(["git", "merge-base", "origin/dev0923", sha], cwd=root, capture_output=True, text=True).stdout.strip()

ev_path = os.path.join(common, "agent", "evidence", f"{sha}.json")
if not os.path.exists(ev_path):
    probs.append(f"没有 {sha[:10]} 的 verify 证据：先跑 scripts/agent/verify.sh")
else:
    ev = json.load(open(ev_path, encoding="utf-8"))
    if not ev.get("ok"): probs.append("verify 证据不是全过：" + "、".join(s["name"] for s in ev["steps"] if s["rc"] != 0))
    if ev.get("skip_xcode"): probs.append("verify 证据带了 --skip-xcode，重写 PR 必须含 Xcode build 与 test")
    if ev.get("lane") != lane: probs.append(f"证据的线 {ev.get('lane')} 与分支的线 {lane} 不一致")
    if ev.get("merge_base") != mb: probs.append(f"证据的基座 {str(ev.get('merge_base'))[:10]} ≠ 当前 merge-base {mb[:10]}：重跑 verify.sh")
    if ev.get("daemon_running"): print("提示：验证时红龙守护进程在跑，计时类结果只作参考（不拦合并）")

rv_path = os.path.join(common, "agent", "reviews", f"{sha}.md")
if not os.path.exists(rv_path):
    probs.append(f"没有 {sha[:10]} 的独立审查：先跑 scripts/agent/review.sh")
else:
    txt = open(rv_path, encoding="utf-8").read().splitlines()
    verdict = next((l.split(":", 1)[1].strip() for l in reversed(txt) if l.startswith("VERDICT:")), "")
    imp = next((l.split(":", 1)[1].strip() for l in reversed(txt) if l.startswith("IMPORTANT:")), "?")
    rbase = next((l.split(":", 1)[1].strip() for l in reversed(txt) if l.startswith("BASE:")), "")
    if verdict != "APPROVE" or imp != "0":
        probs.append(f"独立审查是 {verdict or '缺失'}、Important {imp}：先修，再 verify + review")
    if rbase != mb:
        probs.append(f"审查的基座 {rbase[:10] or '缺失'} ≠ 当前 merge-base {mb[:10]}：审查没覆盖全部改动，重跑 review.sh")

checks = info.get("statusCheckRollup") or []
required = m.get("required_ci_checks", ["lanes"])
for want in required:
    hit = [c for c in checks if (c.get("name") or c.get("context")) == want]
    if not hit:
        probs.append(f"PR 上没有 CI 检查「{want}」的结果：CI 没跑就不合")
    elif not any((c.get("conclusion") or c.get("state") or "").upper() == "SUCCESS" for c in hit):
        probs.append(f"CI 检查「{want}」没有成功")
for c in checks:
    name = c.get("name") or c.get("context") or "?"
    concl = (c.get("conclusion") or c.get("state") or "").upper()
    status = (c.get("status") or "").upper()
    if status and status != "COMPLETED":
        probs.append(f"CI「{name}」还没跑完（{status}）")
    elif concl not in ("SUCCESS", "NEUTRAL", "SKIPPED", ""):
        probs.append(f"CI「{name}」结果 {concl}")

if probs:
    print(f"merge-gate：PR #{info['number']} 不能合：")
    for p in probs: print(f"  - {p}")
    sys.exit(1)
print(f"merge-gate：PR #{info['number']}（{head} @ {sha[:10]}，线 {lane}）各项核对通过")
EOF
rc=$?
[ $rc -eq 0 ] || exit 1

# CI 口径 lane check 在本地再跑一次（PR 上没配 CI 时这是唯一的越线检查）
HEAD_REF=$(printf '%s' "$INFO" | $PY -c 'import json,sys;print(json.load(sys.stdin)["headRefName"])')
HEAD_SHA=$(printf '%s' "$INFO" | $PY -c 'import json,sys;print(json.load(sys.stdin)["headRefOid"])')
$PY "$AGENT/lane.py" --manifest "$AGENT/lanes.json" check --ci --base origin/dev0923 --head "$HEAD_SHA" \
    --branch "$HEAD_REF" || exit 1

if [ $DRY = 1 ]; then echo "merge-gate：--dry-run，不合并"; exit 0; fi
gh pr merge "$PR" --merge --match-head-commit "$HEAD_SHA" \
    || { echo "merge-gate：gh pr merge 失败（head 变了也会失败：重新 verify + review）" >&2; exit 1; }
mkdir -p "$COMMON/agent"
printf '%s\tPR #%s\t%s\n' "$(date '+%F %T')" "$PR" "$HEAD_REF" >> "$COMMON/agent/merges.log"
echo "merge-gate：PR #$PR 已合入 dev0923。记得更新 docs/rewrite/status.md。"

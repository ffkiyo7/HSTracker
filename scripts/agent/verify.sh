#!/bin/bash
# 交付验证：本线的全套检查，结果绑定到当前 commit，写成证据给 merge-gate.sh 和汇报用。
# 工作区必须干净（证据只认已提交的 commit）。耗时：重写约 20 分钟（Xcode test 约 15 分钟），
# 请在后台跑，跑完读最后的汇总。
#
# 用法：scripts/agent/verify.sh [--lane <线>] [--skip-xcode]
#   --skip-xcode  只给 infra / 文档改动用；重写线带这个参数的证据 merge-gate 不认
#
# 证据：$(git rev-parse --git-common-dir)/agent/evidence/<sha>.json，日志在同名目录。
# 退出码：0 全过；1 有项没过；3 环境缺失；64 用法错误或工作区不干净。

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
SKIP_XCODE=0
while [ $# -gt 0 ]; do
    case "$1" in
        --lane) LANE="$2"; shift 2 ;;
        --skip-xcode) SKIP_XCODE=1; shift ;;
        *) echo "verify.sh：不认识的参数 $1" >&2; exit 64 ;;
    esac
done
[ -n "$LANE" ] || LANE=$($PY "$AGENT/lane.py" which --quiet)

if [ -n "$(git status --porcelain)" ]; then
    echo "verify.sh：工作区有未提交的改动，先 commit（证据只认 commit）" >&2
    git status --short | head -20 >&2
    exit 64
fi

SHA=$(git rev-parse HEAD)
BRANCH=$(git symbolic-ref --quiet --short HEAD || echo detached)
COMMON=$(cd "$(git rev-parse --git-common-dir)" && pwd)
EVDIR="$COMMON/agent/evidence"
LOGDIR="$EVDIR/$SHA"
mkdir -p "$LOGDIR"
STEPS_JSON="$LOGDIR/steps.jsonl"
: > "$STEPS_JSON"

json_get() { $PY -c "import json,sys;m=json.load(open('$AGENT/lanes.json'));print(eval(sys.argv[1]) or '')" "$1"; }
# 证据是给合并门看的：基座不认 agentBase，按本线默认基座（重写 = origin/dev0923）
BASE=$($PY "$AGENT/lane.py" base --lane "$LANE" --default)
MB=$(git merge-base "$BASE" HEAD)

NICE=""
DAEMON=0
if pgrep -f 'stage_[ab]_daemon.py' >/dev/null 2>&1; then
    NICE="nice -n 10"; DAEMON=1
fi

overall=0
envmiss=0
step() {
    local name="$1"; shift
    local log="$LOGDIR/$(printf '%02d' $(( $(wc -l < "$STEPS_JSON") + 1 )))-${name//[^A-Za-z0-9._-]/_}.log"
    local t0=$SECONDS rc=0
    echo "==> $name"
    "$@" > "$log" 2>&1 || rc=$?
    local dt=$((SECONDS - t0))
    $PY - "$STEPS_JSON" "$name" "$rc" "$dt" "$log" <<'EOF'
import json, sys
p, name, rc, dt, log = sys.argv[1:]
with open(p, "a", encoding="utf-8") as f:
    f.write(json.dumps({"name": name, "rc": int(rc), "seconds": int(dt), "log": log}, ensure_ascii=False) + "\n")
EOF
    if [ $rc -eq 0 ]; then
        echo "    通过（${dt} s）"
    else
        echo "    没过（退出码 $rc，${dt} s，日志 $log）"
        tail -n 15 "$log" | sed 's/^/    | /'
        if [ $rc -eq 3 ]; then envmiss=1; else overall=1; fi
    fi
    return 0
}

XCODE_ENV=(env -u http_proxy -u https_proxy -u all_proxy -u HTTP_PROXY -u HTTPS_PROXY -u ALL_PROXY
           PATH=/usr/bin:/bin:/usr/sbin:/sbin)
XCODE_ARGS=(-project HSTracker.xcodeproj -scheme HSTracker -configuration Debug -destination 'platform=macOS')

# Xcode 同一时间只跑一份（多个 worktree 同时跑 test 会互相拖慢、超时）。
# 锁目录里放一个以持有者 PID 命名的空目录；持有者已经不在（会话被杀、TaskStop）就当陈旧锁收回。
# 只用 mkdir / rmdir，不删文件。
XLOCK="$COMMON/agent/xcode.lock"
HOLDING=0
xcode_lock() {
    local waited=0 empty_for=0 pid
    until mkdir "$XLOCK" 2>/dev/null; do
        pid=$(ls "$XLOCK" 2>/dev/null | head -1)
        if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
            # 只有自己删掉了这个 PID 目录才删锁目录：两个等待者同时判陈旧时，后一个删不掉，不会误删新锁
            if rmdir "$XLOCK/$pid" 2>/dev/null; then
                echo "收回陈旧的 Xcode 锁（PID $pid 已不在）"
                rmdir "$XLOCK" 2>/dev/null || true
            fi
            continue
        fi
        # 建锁到放 PID 只隔一瞬；连续 2 分钟都是空锁，说明持有者在那一瞬里死了
        if [ -z "$pid" ]; then empty_for=$((empty_for + 30)); else empty_for=0; fi
        if [ $empty_for -ge 150 ]; then
            echo "Xcode 锁连续 2 分钟没有 PID 记录，按陈旧锁收回"; rmdir "$XLOCK" 2>/dev/null || true; empty_for=0; continue
        fi
        if [ $waited -ge 3600 ]; then echo "等 Xcode 锁超过 1 小时（持有者 PID ${pid:-?}）：$XLOCK"; return 3; fi
        sleep 30; waited=$((waited + 30))
    done
    mkdir "$XLOCK/$$"
    HOLDING=1
}
xcode_unlock() {
    [ $HOLDING = 1 ] || return 0
    rmdir "$XLOCK/$$" "$XLOCK" 2>/dev/null || true
    HOLDING=0
}
trap xcode_unlock EXIT
trap 'xcode_unlock; exit 130' INT TERM HUP

xcode_build() {
    local action=build
    if ! git diff --quiet "$MB" HEAD -- HearthMirror-version.txt 2>/dev/null; then action="clean build"; fi
    xcode_lock || return 3
    # shellcheck disable=SC2086
    $NICE "${XCODE_ENV[@]}" xcodebuild "${XCODE_ARGS[@]}" $action; local rc=$?
    xcode_unlock; return $rc
}
xcode_test() {
    xcode_lock || return 3
    $NICE "${XCODE_ENV[@]}" xcodebuild "${XCODE_ARGS[@]}" test; local rc=$?
    xcode_unlock
    return $rc
}
xcode_test_judged() {
    # Xcode test 的退出码在有「允许失败」项时也非 0，按日志判
    local log="$LOGDIR/xcode-test-raw.log"
    xcode_test > "$log" 2>&1; local rc=$?
    [ $rc -eq 3 ] && return 3
    $PY "$AGENT/xcode_judge.py" "$log" "$AGENT/lanes.json"
}

gm7_ok() { [ -d /Volumes/GM7 ] && [ "$(stat -f %d /Volumes/GM7)" != "$(stat -f %d /Volumes)" ]; }
need_gm7() { gm7_ok || { echo "GM7 未挂载"; return 3; }; }

echo "verify.sh：线 $LANE，分支 $BRANCH，commit ${SHA:0:12}，基座 ${MB:0:12}"
[ $DAEMON = 1 ] && echo "（红龙守护进程在跑：计时类结果只作参考）"

step "check.sh（快检）" "$AGENT/check.sh" --lane "$LANE" --default-base
step "lane check（只看已提交）" $PY "$AGENT/lane.py" check --lane "$LANE" --committed
step "lane check（CI 口径）" $PY "$AGENT/lane.py" check --ci --branch "$BRANCH" --base "$(json_get "m['base_ref']")"

case "$LANE" in
    rewrite)
        t_test() { need_gm7 || return 3; $NICE scripts/test.sh; }
        t_clippy() { need_gm7 || return 3; $NICE scripts/build-rust.sh cargo clippy --workspace --all-targets -- -D warnings; }
        step "scripts/test.sh（快档 + 全量档 + 协议 + Oracle 对账）" t_test
        step "clippy -D warnings" t_clippy
        if [ $SKIP_XCODE = 0 ]; then
            step "Xcode build" xcode_build
            step "Xcode test（只许挂 lanes.json 里的允许项）" xcode_test_judged
        fi
        ;;
    maint)
        if [ $SKIP_XCODE = 0 ]; then
            step "Xcode build" xcode_build
            step "Xcode test（只许挂 lanes.json 里的允许项）" xcode_test_judged
        fi
        ;;
    red-dragon)
        RD_SCRATCH=$(json_get "m['red_dragon_check_scratch']")
        RD_TMP=/Volumes/GM7/hstracker-corpus/red-dragon-sim/tmp
        VENV_PY=/Volumes/GM7/ruru-ml/.venv/bin/python
        rd_test() {
            need_gm7 || return 3
            TMPDIR="$RD_TMP" $NICE swift test -j 4 --package-path "Packages/$1" --scratch-path "$RD_SCRATCH-$1"
        }
        rd_py() {
            need_gm7 || return 3
            env PYTHONDONTWRITEBYTECODE=1 TMPDIR="$RD_TMP" $NICE "$VENV_PY" -B -m unittest discover \
                -s Packages/RedDragonSim/tools/tests -v
        }
        rd_fixtures() {
            need_gm7 || return 3
            TMPDIR="$RD_TMP" $NICE swift build -j 4 --package-path Packages/RedDragonSim \
                --scratch-path "$RD_SCRATCH-RedDragonSim" -c release -Xswiftc -enable-testing --product rdsim || return 1
            "$RD_SCRATCH-RedDragonSim/release/rdsim" fixtures
        }
        rd_host_untouched() {
            # Stage A～C 不改旧宿主（acceptance.md 工程约束）
            local bad
            bad=$(git diff --name-only "$MB" HEAD -- HSTracker HSTracker.xcodeproj '*.xcstrings')
            [ -z "$bad" ] || { echo "改了旧宿主：$bad"; return 1; }
        }
        step "旧宿主零改动" rd_host_untouched
        step "RedDragonCore swift test" rd_test RedDragonCore
        [ -d Packages/RedDragonSim ] && step "RedDragonSim swift test" rd_test RedDragonSim
        [ -d Packages/RedDragonSim/tools/tests ] && step "红龙 Python 单测" rd_py
        [ -d Packages/RedDragonSim ] && step "rdsim fixtures（检查用 scratch，不碰守护进程的 rdsim）" rd_fixtures
        ;;
    infra)
        step "门禁脚本单测" $PY -m unittest discover -s scripts/agent/tests -v
        ;;
    *)
        echo "线 $LANE 没有交付验证（先归线）"; overall=1 ;;
esac

ok=true
[ $overall -eq 0 ] && [ $envmiss -eq 0 ] || ok=false
$PY - "$EVDIR/$SHA.json" "$STEPS_JSON" "$SHA" "$BRANCH" "$LANE" "$MB" "$ok" "$SKIP_XCODE" "$DAEMON" <<'EOF'
import json, sys, datetime
out, steps, sha, branch, lane, mb, ok, skip_xcode, daemon = sys.argv[1:]
with open(steps, encoding="utf-8") as f:
    st = [json.loads(l) for l in f if l.strip()]
json.dump({
    "sha": sha, "branch": branch, "lane": lane, "merge_base": mb,
    "ok": ok == "true", "skip_xcode": skip_xcode == "1", "daemon_running": daemon == "1",
    "finished_at": datetime.datetime.now().astimezone().isoformat(timespec="seconds"),
    "steps": st,
}, open(out, "w", encoding="utf-8"), ensure_ascii=False, indent=2)
EOF

echo
echo "证据：$EVDIR/$SHA.json"
if [ $overall -ne 0 ]; then echo "verify.sh 没过。"; exit 1; fi
if [ $envmiss -ne 0 ]; then echo "verify.sh 环境缺失，不要绕过，停下说明。"; exit 3; fi
echo "verify.sh 全过（线 $LANE，commit ${SHA:0:12}）。"

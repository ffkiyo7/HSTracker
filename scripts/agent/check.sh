#!/bin/bash
# 快检：每轮改完就跑（任何助手都一样），只跑和本分支改动有关的项，热缓存目标 ≤ 2 分钟。
# 慢的（scripts/test.sh 全量档、Xcode build/test、swift test）在 scripts/agent/verify.sh。
#
# 用法：scripts/agent/check.sh [--base <ref>]
#   --base  不认 git config agentBase，按给定基座算（verify.sh 传 origin/dev0923）
# 退出码：0 通过；1 有检查没过；3 环境缺失（GM7 没挂、缺 CardDefs.bin 等）——遇到 3 不要绕过，停下说明。

set -uo pipefail

ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || { echo "check.sh：不在 git 仓库里" >&2; exit 3; }
cd "$ROOT"
AGENT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PY="python3 -B"

BASE=""
[ "${1:-}" = "--base" ] && BASE="${2:?--base 要给 ref}"
LANE=$($PY "$AGENT/lane.py" which --quiet)
[ -n "$BASE" ] || BASE=$($PY "$AGENT/lane.py" base)
MB=$(git merge-base "$BASE" HEAD 2>/dev/null) || { echo "check.sh：找不到基座 $BASE（先 git fetch origin）" >&2; exit 3; }
CHANGED=$( { git diff --name-only --no-renames "$MB"; git ls-files --others --exclude-standard; } | sort -u)
changed() { printf '%s\n' "$CHANGED" | grep -Eq "$1"; }

NICE=""
pgrep -f 'stage_[ab]_daemon.py' >/dev/null 2>&1 && { NICE="nice -n 10"; echo "（红龙守护进程在跑：重的检查降优先级，计时只作参考）"; }

failed=(); envmiss=()
LOGDIR="$(git rev-parse --git-dir)/agent/check"
mkdir -p "$LOGDIR"
step() {
    local name="$1"; shift
    local t0=$SECONDS rc=0 log="$LOGDIR/${name//[^A-Za-z0-9._-]/_}.log"
    "$@" > "$log" 2>&1 || rc=$?
    case $rc in
        0) echo "通过：$name（$((SECONDS - t0)) s）" ;;
        3) echo "环境缺失：$name"; tail -n 8 "$log" | sed 's/^/    | /'; envmiss+=("$name") ;;
        *) echo "没过：$name（退出码 $rc，全文 $log）"; tail -n 25 "$log" | sed 's/^/    | /'; failed+=("$name") ;;
    esac
}

gm7_ok() { [ -d /Volumes/GM7 ] && [ "$(stat -f %d /Volumes/GM7)" != "$(stat -f %d /Volumes)" ]; }
need_gm7() { gm7_ok || { echo "GM7 未挂载"; return 3; }; }
need_carddb() {
    need_gm7 || return 3
    [ -f core/hs-carddb-data/data/CardDefs.bin ] || { echo "缺 CardDefs.bin：scripts/agent/new-worktree.sh --prep ."; return 3; }
}

# ---- 所有线
step "越线 / 看板行数" $PY "$AGENT/lane.py" check --base "$BASE"
step "pbxproj 登记（新 .swift 4 处）" $PY "$AGENT/lane.py" pbxproj-check --base "$MB"
if changed '\.xcstrings$'; then
    allow=()
    if [ -f docs/tasks/xcstrings-allow-new-keys.txt ]; then
        while IFS= read -r k; do
            k="${k%%#*}"; k="$(echo "$k" | xargs)"
            [ -n "$k" ] && allow+=(--allow-new-key "$k")
        done < docs/tasks/xcstrings-allow-new-keys.txt
    fi
    step "xcstrings 规则" $PY docs/tasks/tools/check_xcstrings.py --baseline "$MB" "${allow[@]+"${allow[@]}"}"
fi

# ---- 按线
case "$LANE" in
    rewrite)
        if changed '^(core/|proto/|scripts/build-rust\.sh|scripts/test\.sh)'; then
            rust_fast() { need_carddb || return 3; $NICE scripts/build-rust.sh test; }
            rust_fmt() { need_gm7 || return 3; scripts/build-rust.sh cargo fmt --all -- --check; }
            step "Rust 快档" rust_fast
            step "rustfmt --check" rust_fmt
        fi
        if changed '^(proto/|core/xtask/src/gen_proto/)'; then
            proto_check() { need_gm7 || return 3; $NICE scripts/build-rust.sh xtask gen-proto --check; }
            step "协议生成物新鲜度" proto_check
        fi
        ;;
    red-dragon)
        SCRATCH=$($PY -c "import json;print(json.load(open('$AGENT/lanes.json'))['red_dragon_check_scratch'])")
        RD_TMP=/Volumes/GM7/hstracker-corpus/red-dragon-sim/tmp
        VENV_PY=/Volumes/GM7/ruru-ml/.venv/bin/python
        if changed '^Packages/RedDragonSim/tools/'; then
            rd_py() {
                need_gm7 || return 3
                [ -x "$VENV_PY" ] || { echo "缺 $VENV_PY"; return 3; }
                env PYTHONDONTWRITEBYTECODE=1 TMPDIR="$RD_TMP" $NICE "$VENV_PY" -B -m unittest discover -s Packages/RedDragonSim/tools/tests
            }
            step "红龙 Python 单测" rd_py
        fi
        for pkg in RedDragonCore RedDragonSim; do
            if changed "^Packages/$pkg/(Sources|Tests|Package\.swift)"; then
                rd_build() {
                    need_gm7 || return 3
                    TMPDIR="$RD_TMP" $NICE swift build -j 4 --build-tests --package-path "Packages/$1" --scratch-path "$SCRATCH-$1"
                }
                step "$pkg 编译（含测试 target）" rd_build "$pkg"
            fi
        done
        ;;
    infra)
        step "门禁脚本单测" $PY -m unittest discover -s scripts/agent/tests -q
        infra_syntax() {
            local rc=0 f
            for f in scripts/agent/*.sh; do bash -n "$f" || rc=1; done
            for f in scripts/agent/lanes.json .claude/settings.json; do
                [ -f "$f" ] && { $PY -m json.tool "$f" >/dev/null || { echo "$f 不是合法 JSON"; rc=1; }; }
            done
            return $rc
        }
        step "脚本语法 / JSON" infra_syntax
        ;;
esac

echo
if [ ${#failed[@]} -gt 0 ]; then
    echo "check.sh 没过（线 $LANE）：${failed[*]}${envmiss[*]:+；另有环境缺失：${envmiss[*]}}"
    exit 1
fi
if [ ${#envmiss[@]} -gt 0 ]; then
    echo "check.sh 环境缺失（线 $LANE）：${envmiss[*]}。不要绕过，停下说明缺什么。"
    exit 3
fi
echo "check.sh 通过（线 $LANE）"

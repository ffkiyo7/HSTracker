#!/bin/bash
# 本线快检：Stop hook 每轮结束自动跑，人也可以手动跑。只跑和本分支改动有关的项，热缓存目标 ≤ 2 分钟。
# 慢的（scripts/test.sh 全量档、Xcode build/test、swift test）放在 scripts/agent/verify.sh。
#
# 用法：scripts/agent/check.sh [--lane <线>] [--default-base]
#   --default-base  不认 git config agentBase（verify.sh 用，和证据的基座一致）
# 退出码：0 通过；1 有检查没过；3 环境缺失（GM7 没挂、缺 CardDefs.bin 等）——遇到 3 不要绕过，停下说明。

set -uo pipefail

ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || { echo "check.sh：不在 git 仓库里" >&2; exit 3; }
cd "$ROOT"
AGENT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"   # verify.sh 会从集成分支那份调来
PY="python3 -B"

LANE=""
BASE_OPT=""
while [ $# -gt 0 ]; do
    case "$1" in
        --lane) LANE="$2"; shift 2 ;;
        --default-base) BASE_OPT="--default"; shift ;;
        *) echo "check.sh：不认识的参数 $1" >&2; exit 64 ;;
    esac
done
[ -n "$LANE" ] || LANE=$($PY "$AGENT/lane.py" which --quiet)

json_get() { $PY -c "import json,sys;m=json.load(open('$AGENT/lanes.json'));print(eval(sys.argv[1]) or '')" "$1"; }
BASE=$($PY "$AGENT/lane.py" base --lane "$LANE" $BASE_OPT)
MB=$(git merge-base "$BASE" HEAD 2>/dev/null) || { echo "check.sh：找不到基座 $BASE（先 git fetch origin）" >&2; exit 3; }
CHANGED=$( { git diff --name-only --no-renames "$MB"; git ls-files --others --exclude-standard; } | sort -u)

changed() { printf '%s\n' "$CHANGED" | grep -Eq "$1"; }

NICE=""
if pgrep -f 'stage_[ab]_daemon.py' >/dev/null 2>&1; then
    NICE="nice -n 10"
    echo "（红龙守护进程在跑：重的检查降优先级执行）"
fi

failed=()
envmiss=()
STEP_LOG_DIR="$(git rev-parse --git-dir)/agent/check-steps"
mkdir -p "$STEP_LOG_DIR"
# 每步输出进单独日志；通过只打一行，没过才打日志尾巴（Stop hook 只回传最后 80 行，别让 cargo 的刷屏把失败原因挤掉）
step() {
    local name="$1"; shift
    local t0=$SECONDS rc=0
    local log="$STEP_LOG_DIR/$(( ${#failed[@]} + ${#envmiss[@]} ))-${name//[^A-Za-z0-9._-]/_}.log"
    "$@" > "$log" 2>&1 || rc=$?
    if [ $rc -eq 0 ]; then
        echo "通过：$name（$((SECONDS - t0)) s）"
    elif [ $rc -eq 3 ]; then
        echo "环境缺失：$name（$((SECONDS - t0)) s）"
        tail -n 8 "$log" | sed 's/^/    | /'
        envmiss+=("$name")
    else
        echo "没过：$name（退出码 $rc，$((SECONDS - t0)) s，全文 $log）"
        # 先挑出像错误的行，再补日志尾巴；两段重叠的行只打一次
        { grep -nE 'error(\[|:)|FAILED|failed|panicked|不通过|拦下|Diff|^  - ' "$log" | head -n 25
          awk -v n="$(wc -l < "$log")" 'NR > n - 12 { print NR ":" $0 }' "$log"
        } | awk -F: '!seen[$1]++' | sort -t: -k1,1n -s | cut -d: -f2- | sed 's/^/    | /'
        failed+=("$name")
    fi
}

gm7_ok() {
    [ -d /Volumes/GM7 ] && [ "$(stat -f %d /Volumes/GM7)" != "$(stat -f %d /Volumes)" ]
}
need_gm7() { gm7_ok || { echo "    GM7 未挂载"; return 3; }; }
need_carddb() {
    need_gm7 || return 3
    [ -f core/hs-carddb-data/data/CardDefs.bin ] || { echo "    缺 CardDefs.bin：scripts/agent/new-worktree.sh --prep ."; return 3; }
}

# ---- 所有线都跑
step "lane check（越线检查）" $PY "$AGENT/lane.py" check --lane "$LANE"
step "pbxproj 登记（新 .swift 4 处）" $PY "$AGENT/lane.py" pbxproj-check --base "$MB"
if changed '\.xcstrings$'; then
    # 新游戏词条的放行清单：入库的 docs/tasks/xcstrings-allow-new-keys.txt（CI 也读它），一行一个 key，# 起注释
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
            step "Rust 快档（scripts/build-rust.sh test）" rust_fast
            step "rustfmt --check" rust_fmt
        fi
        if changed '^(proto/|core/xtask/src/gen_proto/)'; then
            proto_check() { need_gm7 || return 3; $NICE scripts/build-rust.sh xtask gen-proto --check; }
            step "协议生成物新鲜度" proto_check
        fi
        ;;
    red-dragon)
        RD_SCRATCH=$(json_get "m['red_dragon_check_scratch']")
        RD_TMP=/Volumes/GM7/hstracker-corpus/red-dragon-sim/tmp
        VENV_PY=/Volumes/GM7/ruru-ml/.venv/bin/python
        if changed '^Packages/RedDragonSim/tools/'; then
            rd_py() {
                need_gm7 || return 3
                [ -x "$VENV_PY" ] || { echo "    缺 $VENV_PY"; return 3; }
                env PYTHONDONTWRITEBYTECODE=1 TMPDIR="$RD_TMP" $NICE "$VENV_PY" -B -m unittest discover \
                    -s Packages/RedDragonSim/tools/tests
            }
            step "红龙 Python 单测" rd_py
        fi
        for pkg in RedDragonCore RedDragonSim; do
            if changed "^Packages/$pkg/(Sources|Tests|Package\.swift)"; then
                rd_build() {
                    need_gm7 || return 3
                    TMPDIR="$RD_TMP" $NICE swift build -j 4 --build-tests --package-path "Packages/$1" \
                        --scratch-path "$RD_SCRATCH-$1"
                }
                step "$pkg 编译（含测试 target）" rd_build "$pkg"
            fi
        done
        ;;
    infra)
        infra_tests() { $PY -m unittest discover -s scripts/agent/tests -q; }
        infra_syntax() {
            local rc=0 f
            for f in scripts/agent/*.sh .claude/hooks/*.sh; do
                [ -f "$f" ] && { bash -n "$f" || rc=1; }
            done
            for f in scripts/agent/lanes.json .claude/settings.json; do
                [ -f "$f" ] && { $PY -m json.tool "$f" >/dev/null || { echo "    $f 不是合法 JSON"; rc=1; }; }
            done
            return $rc
        }
        step "门禁脚本单测" infra_tests
        step "门禁脚本语法 / JSON" infra_syntax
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

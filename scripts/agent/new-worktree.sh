#!/bin/bash
# 给某条线开 worktree，并补齐新 worktree 缺的三样本机物件（不然构建 / 签名直接失败）：
#   core/hs-carddb-data/data/CardDefs.bin（gitignored，按 carddb.lock.toml 的 sha 从主检出复制）
#   Config.xcconfig（主检出是本机签名版，复制并标 skip-worktree）
#   downloaded-frameworks/（972 MB，gitignored，用 APFS 克隆 cp -c，不占盘）
#
# 用法：
#   scripts/agent/new-worktree.sh <rewrite|red-dragon|maint> <名字>   新建分支 + worktree + 补齐
#   scripts/agent/new-worktree.sh --prep <worktree 路径>              只补齐（比如 app 自己建的 worktree；
#                                                                     分支名再改成本线前缀：git branch -m rewrite/<名字>）
#
# 分支名：rewrite/<名字>、red-dragon/<名字>、fix/<名字>；worktree 在 .claude/worktrees/<名字>。
# infra 线（chore/agent-*）由用户自己开。

set -euo pipefail

AGENT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PY="python3 -B"
MAIN=$(cd "$(git -C "$AGENT" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)   # 主检出

prep() {
    local wt="$1"
    wt=$(cd "$wt" && pwd)
    [ "$wt" != "$MAIN" ] || { echo "主检出不用补齐"; return 0; }
    echo "补齐 $wt"

    local lock="core/hs-carddb-data/carddb.lock.toml" bin="core/hs-carddb-data/data/CardDefs.bin"
    if [ -f "$wt/$lock" ] && [ ! -f "$wt/$bin" ]; then
        local want have
        want=$(sed -n 's/^bin_sha256 *= *"\(.*\)"/\1/p' "$wt/$lock" | head -1)
        if [ -f "$MAIN/$bin" ]; then
            have=$(shasum -a 256 "$MAIN/$bin" | cut -d' ' -f1)
            if [ -z "$want" ] || [ "$want" = "$have" ]; then
                mkdir -p "$wt/$(dirname "$bin")"
                cp -c "$MAIN/$bin" "$wt/$bin" 2>/dev/null || cp "$MAIN/$bin" "$wt/$bin"
                echo "  CardDefs.bin：已从主检出复制"
            else
                echo "  CardDefs.bin：主检出那份 sha 与本 worktree 的 lock 不符，需要在 worktree 里跑 scripts/build-rust.sh xtask sync-cards"
            fi
        else
            echo "  CardDefs.bin：主检出也没有，需要跑 scripts/build-rust.sh xtask sync-cards"
        fi
    fi

    if [ "$(git -C "$MAIN" ls-files -v Config.xcconfig | cut -c1)" = "S" ] &&
       [ "$(git -C "$wt" ls-files -v Config.xcconfig | cut -c1)" != "S" ]; then
        cp "$MAIN/Config.xcconfig" "$wt/Config.xcconfig"
        git -C "$wt" update-index --skip-worktree Config.xcconfig
        echo "  Config.xcconfig：已换成本机签名版并标 skip-worktree"
    fi

    if [ -d "$MAIN/downloaded-frameworks" ] && [ ! -e "$wt/downloaded-frameworks" ]; then
        cp -cR "$MAIN/downloaded-frameworks" "$wt/downloaded-frameworks"
        echo "  downloaded-frameworks：已 APFS 克隆"
    fi
    echo "补齐完成"
}

if [ "${1:-}" = "--prep" ]; then
    prep "${2:?用法：new-worktree.sh --prep <worktree 路径>}"
    exit 0
fi

LANE="${1:?用法：new-worktree.sh <rewrite|red-dragon|maint> <名字>}"
NAME="${2:?缺名字}"
[[ "$NAME" =~ ^[a-z0-9][a-z0-9._-]*$ ]] || { echo "名字只用小写字母、数字、. _ -" >&2; exit 64; }
case "$LANE" in
    rewrite) BR="rewrite/$NAME" ;;
    red-dragon) BR="red-dragon/$NAME" ;;
    maint) BR="fix/$NAME" ;;
    *) echo "只开 rewrite / red-dragon / maint；infra 线由用户自己开" >&2; exit 64 ;;
esac
FROM=$($PY -c "import json;m=json.load(open('$AGENT/lanes.json'));print(m['lanes']['$LANE']['branch_from'])")
if [[ "$FROM" == origin/* ]]; then git -C "$MAIN" fetch --quiet origin "${FROM#origin/}"; fi
WT="$MAIN/.claude/worktrees/$NAME"
[ ! -e "$WT" ] || { echo "$WT 已存在" >&2; exit 64; }
git -C "$MAIN" worktree add -b "$BR" "$WT" "$FROM"
[ "$LANE" = red-dragon ] || prep "$WT"
echo
echo "worktree：$WT（分支 $BR，线 $LANE，起点 $FROM）"
echo "在里面开工：cd '$WT'（规则见 AGENTS.md）"

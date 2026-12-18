#!/bin/bash
# 阶段 2 收口总入口（blueprint §6.1，规格见 docs/rewrite/stage2/T2-01.md 第 3 节第 3 条）。
#
# 依次执行，任何一步失败即非零退出：
#   1. 快档            scripts/build-rust.sh test
#   2. 卡库新鲜度      scripts/build-rust.sh xtask sync-cards --check
#   3. 全量档重 I/O    scripts/build-rust.sh test -- --ignored
#   4. 协议            scripts/build-rust.sh xtask gen-proto --check 与 xtask proto-roundtrip
#                      （T2-08 落地 proto/schema.def 之前跳过并打印提示）
#   5. 全量档          scripts/build-rust.sh oracle-diff --stage 2-full
#   6. 关联卡 L1       scripts/build-rust.sh oracle-diff --stage 2-full --related-layer L1
#                      （T3-02：只比源卡在盘点 L1 层的关联卡条目；留下 0 条即失败；T3-06 删除）
#
# GM7 或 Oracle 语料缺失时硬失败（退出 2），不做降级。
#
# 环境变量：
#   HSTRACKER_GM7_ROOT    GM7 挂载点，默认 /Volumes/GM7
#   HSTRACKER_ORACLE_DIR  Oracle 语料根目录，默认 $HSTRACKER_GM7_ROOT/hstracker-corpus/oracle

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BUILD_RUST="$SCRIPT_DIR/build-rust.sh"
GM7_ROOT="${HSTRACKER_GM7_ROOT:-/Volumes/GM7}"
ORACLE_DIR="${HSTRACKER_ORACLE_DIR:-$GM7_ROOT/hstracker-corpus/oracle}"

die() {
    local code="$1"
    shift
    echo "test.sh: $*" >&2
    exit "$code"
}

# 前置检查：GM7 必须是独立挂载点，Oracle 语料必须齐。
if [ ! -d "$GM7_ROOT" ] || [ "$(stat -f %d "$GM7_ROOT")" = "$(stat -f %d "$(dirname "$GM7_ROOT")")" ]; then
    die 2 "GM7 未挂载（${GM7_ROOT}）。阶段 2 收口测试要求 GM7 在线，硬失败。"
fi
if [ ! -f "$ORACLE_DIR/manifest.json" ] || [ ! -d "$ORACLE_DIR/games" ]; then
    die 2 "Oracle 语料缺失：$ORACLE_DIR 下找不到 manifest.json 或 games/。阶段 2 收口测试要求全量语料，硬失败。"
fi

export HSTRACKER_GM7_ROOT="$GM7_ROOT"
export HSTRACKER_ORACLE_DIR="$ORACLE_DIR"

step=0
run_step() {
    step=$((step + 1))
    local name="$1"
    shift
    echo "==> [${step}] ${name}：$*"
    local start end rc=0
    start=$(date +%s)
    "$@" || rc=$?
    end=$(date +%s)
    if [ "$rc" -ne 0 ]; then
        die "$rc" "第 ${step} 步「${name}」失败（退出码 ${rc}，耗时 $((end - start)) s）。"
    fi
    echo "==> [$step] $name 通过（$((end - start)) s）"
}

run_step "快档" "$BUILD_RUST" test
run_step "卡库新鲜度" "$BUILD_RUST" xtask sync-cards --check
run_step "全量档重 I/O 测试（ignored）" "$BUILD_RUST" test -- --ignored
if [ -f "$REPO_ROOT/proto/schema.def" ]; then
    run_step "协议生成物新鲜度" "$BUILD_RUST" xtask gen-proto --check
    run_step "协议双向往返" "$BUILD_RUST" xtask proto-roundtrip
else
    step=$((step + 1))
    echo "==> [$step] 协议：跳过（proto/schema.def 尚不存在，T2-08 落地后自动启用）"
fi
run_step "全量档 Oracle 对账" "$BUILD_RUST" oracle-diff --stage 2-full
run_step "关联卡 L1 静态卡池对账" "$BUILD_RUST" oracle-diff --stage 2-full --related-layer L1

echo "test.sh: 全部 $step 步通过。"

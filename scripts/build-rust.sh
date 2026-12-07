#!/bin/bash
# HSTracker Rust 核心（core/）唯一构建入口。规格见 docs/rewrite/stage2/T2-01.md。
#
# 用法：scripts/build-rust.sh <子命令> [参数]
#   build              cargo build --workspace --all-targets
#   test [参数]        cargo test --workspace（快档）；参数里有 -p/--package 时只测指定 crate；
#                      全量档另加 `-- --ignored`
#   oracle-diff ...    cargo run --release -p xtask -- oracle-diff ...（全量档，T2-04）
#   bench ...          cargo bench --workspace（参数里有 -p/--package 时只跑指定 crate）；
#                      其中 lex_power 只量 GM7 默认文件并报告，不做门槛判定
#   bench lex-power [Power.log]
#                      hs-log 词法基准验收（经 --gate 传路径）：内存中 5 次取中位数，> 20 ms 退出 1、
#                      读不到文件退出 2；不给路径用 GM7 上 28 MB 那份
#   lex-stats [会话目录 | Power.log ...]
#                      hs-log 词法统计（release）：事件分类、过滤占比、Unknown、时间倒退；
#                      不给参数扫 GM7 raw/ 全部会话 + 仓库 15 份 fixture
#   xtask ...          cargo run -p xtask -- ...
#   tree ...           cargo tree ...
#   cargo <sub> ...    任意 cargo 子命令透传（同样带环境与离线参数）
#   fetch              唯一联网的子命令：cargo fetch，只连 crates.io，下载只落 GM7 的 CARGO_HOME
#
# 约束：
#   - 工具链、cargo 缓存、target 全部在 GM7；GM7 没挂载直接退出 2。
#   - 除 fetch 外一律 --offline --locked，并清掉全部代理变量。
#   - fetch 不装任何工具链组件；RUSTUP_AUTO_INSTALL=0 防止 rustup 偷偷下载。
#
# 环境变量：
#   HSTRACKER_GM7_ROOT    GM7 挂载点，默认 /Volumes/GM7（可指向不存在的路径来模拟未挂载）
#   HSTRACKER_ORACLE_DIR  Oracle 语料根目录，默认 $HSTRACKER_GM7_ROOT/hstracker-corpus/oracle

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
CORE_DIR="$REPO_ROOT/core"
GM7_ROOT="${HSTRACKER_GM7_ROOT:-/Volumes/GM7}"
RUST_ROOT="$GM7_ROOT/rust"

die() {
    local code="$1"
    shift
    echo "build-rust.sh: $*" >&2
    exit "$code"
}

usage() {
    # 打印文件头注释块（第 2 行起到第一行非注释为止）
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
}

# 挂载检查：目录存在、确实是独立挂载点（与上级目录不同设备，防止 /Volumes/GM7 残留成内置盘上的空目录）、
# 并且 GM7 上的 rust 工具链就位。
check_gm7() {
    if [ ! -d "$GM7_ROOT" ]; then
        die 2 "GM7 未挂载：找不到 ${GM7_ROOT}。Rust 工具链、cargo 缓存和 target 只放在 GM7 上，请先接上并挂载 GM7 再重试。"
    fi
    local dev_self dev_parent
    dev_self="$(stat -f %d "$GM7_ROOT")"
    dev_parent="$(stat -f %d "$(dirname "$GM7_ROOT")")"
    if [ "$dev_self" = "$dev_parent" ]; then
        die 2 "GM7 未挂载：$GM7_ROOT 存在但不是独立挂载点（与上级目录同一设备，可能是内置盘上的残留目录）。为避免往内置盘写 Rust 产物，拒绝继续。"
    fi
    if [ ! -d "$RUST_ROOT/rustup/toolchains" ] || [ ! -x "$RUST_ROOT/cargo/bin/cargo" ]; then
        die 2 "GM7 已挂载，但 $RUST_ROOT 下缺 rustup 工具链或 cargo（期望 $RUST_ROOT/rustup/toolchains 与 $RUST_ROOT/cargo/bin/cargo）。"
    fi
}

setup_env() {
    export RUSTUP_HOME="$RUST_ROOT/rustup"
    export CARGO_HOME="$RUST_ROOT/cargo"
    export CARGO_TARGET_DIR="$RUST_ROOT/target/hstracker-core"
    export PATH="$RUST_ROOT/cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    export RUSTUP_AUTO_INSTALL=0
    # Oracle 语料根目录（T2-04 起由 xtask / 快档 harness 读取），可外部覆盖。
    export HSTRACKER_ORACLE_DIR="${HSTRACKER_ORACLE_DIR:-$GM7_ROOT/hstracker-corpus/oracle}"
    export TMPDIR="$RUST_ROOT/tmp/"
    mkdir -p "$TMPDIR"
}

unset_proxies() {
    unset http_proxy https_proxy all_proxy no_proxy ftp_proxy \
        HTTP_PROXY HTTPS_PROXY ALL_PROXY NO_PROXY FTP_PROXY
}

go_offline() {
    unset_proxies
    export CARGO_NET_OFFLINE=true
}

# 包范围：参数里（`--` 之前）点名了 -p / --package 就不再加 --workspace。
scope() {
    local a
    for a in "$@"; do
        case "$a" in
            --) break ;;
            -p|--package|-p*|--package=*) return 0 ;;
        esac
    done
    echo "--workspace"
}

# 组件（clippy / rustfmt）没装时降级：打印醒目提示并跳过，不联网安装。
# 先把列表存进变量再匹配：直接 `| grep -q` 在 pipefail 下会因 rustup 收到 EPIPE 而误判未安装。
has_component() {
    local installed
    installed="$(rustup component list --installed 2>/dev/null)" || return 1
    case "$installed" in
        "$1-"*|*$'\n'"$1-"*) return 0 ;;
        *) return 1 ;;
    esac
}

skip_missing_component() {
    local comp="$1"
    echo "build-rust.sh: ⚠️  未安装 $comp 组件，跳过本次检查（降级）。如需启用，在 RUSTUP_HOME=$RUSTUP_HOME 下手动执行：rustup component add $comp" >&2
    exit 0
}

if [ $# -eq 0 ]; then
    usage >&2
    exit 2
fi

cmd="$1"
shift

case "$cmd" in
    -h|--help|help)
        usage
        exit 0
        ;;
esac

check_gm7
setup_env
cd "$CORE_DIR"

case "$cmd" in
    build)
        go_offline
        exec cargo build --offline --locked --workspace --all-targets "$@"
        ;;
    test)
        go_offline
        exec cargo test --offline --locked $(scope "$@") "$@"
        ;;
    bench)
        go_offline
        if [ "${1:-}" = "lex-power" ]; then
            shift
            [ $# -le 1 ] || die 2 "bench lex-power 只接受一个 Power.log 路径，收到 $# 个参数。"
            power="${1:-$GM7_ROOT/hstracker-corpus/raw/Hearthstone_2026_12_03_23_55_37/Power.log}"
            exec cargo bench --offline --locked -p hs-log --bench lex_power -- --gate "$power"
        fi
        exec cargo bench --offline --locked $(scope "$@") "$@"
        ;;
    lex-stats)
        go_offline
        exec cargo run --offline --locked --release -p hs-log --example lex_stats -- "$@"
        ;;
    oracle-diff)
        go_offline
        exec cargo run --offline --locked --release -p xtask -- oracle-diff "$@"
        ;;
    xtask)
        go_offline
        exec cargo run --offline --locked -p xtask -- "$@"
        ;;
    tree)
        go_offline
        exec cargo tree --offline --locked "$@"
        ;;
    cargo)
        [ $# -ge 1 ] || die 2 "cargo 透传需要子命令，例如：scripts/build-rust.sh cargo clippy --workspace"
        go_offline
        sub="$1"
        shift
        case "$sub" in
            fetch)
                die 2 "联网请用 scripts/build-rust.sh fetch，不经 cargo 透传。"
                ;;
            clippy)
                has_component clippy || skip_missing_component clippy
                exec cargo clippy --offline --locked "$@"
                ;;
            fmt)
                # cargo fmt 不认 --offline / --locked，也不联网。
                has_component rustfmt || skip_missing_component rustfmt
                exec cargo fmt "$@"
                ;;
            *)
                exec cargo "$sub" --offline --locked "$@"
                ;;
        esac
        ;;
    fetch)
        # 唯一联网的子命令：保留代理变量，只拉 crates.io 依赖进 GM7 的 CARGO_HOME。
        export CARGO_NET_OFFLINE=false
        exec cargo fetch "$@"
        ;;
    *)
        echo "build-rust.sh: 未知子命令：$cmd" >&2
        usage >&2
        exit 2
        ;;
esac

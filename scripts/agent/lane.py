#!/usr/bin/env python3
"""两条线的边界检查（唯一实现；hooks、check.sh、merge-gate.sh、CI 都调它）。

子命令：
  which [--branch B]                 打印当前分支属于哪条线
  declare <lane>                     给自动起名的分支（如 claude/*）声明线
  info [--session-start]             打印本线规则摘要（SessionStart hook 用）
  guard <path>...                    判断 Claude 能否改这些文件（PreToolUse Edit/Write 用，exit 2 = 拦）
  bash-guard                         从 stdin 读 hook JSON，拦危险 Bash（PreToolUse Bash 用）
  check [--base REF] [--committed] [--ci] [--branch B] [--lane L]
                                     检查本分支相对基座的全部改动有没有越线
  pbxproj-check [--base REF] [--committed]
                                     新增 .swift 是否在 project.pbxproj 登记满 4 处

只用标准库，兼容 macOS 自带 Python 3.9。
"""
from __future__ import annotations

import argparse
import fnmatch
import json
import os
import re
import shlex
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MANIFEST_PATH = HERE / "lanes.json"

UNASSIGNED = "unassigned"
PROTECTED = "protected"


# ---------------------------------------------------------------- 基础

def load_manifest(path: Path | None = None) -> dict:
    with open(path or MANIFEST_PATH, encoding="utf-8") as f:
        return json.load(f)


def git(args: list[str], cwd: str | Path | None = None, check: bool = True) -> str:
    r = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} 失败：{r.stderr.strip()}")
    return r.stdout


def repo_root(cwd: str | Path | None = None) -> Path | None:
    r = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=cwd,
                       capture_output=True, text=True)
    if r.returncode != 0:
        return None
    return Path(r.stdout.strip())


def current_branch(cwd: str | Path | None = None) -> str | None:
    r = subprocess.run(["git", "symbolic-ref", "--quiet", "--short", "HEAD"], cwd=cwd,
                       capture_output=True, text=True)
    if r.stdout.strip():
        return r.stdout.strip()
    # rebase / am 中途 HEAD 是 detached：取回正在处理的分支名，免得被当成「未归线」
    for name in ("rebase-merge/head-name", "rebase-apply/head-name"):
        g = subprocess.run(["git", "rev-parse", "--path-format=absolute", "--git-path", name], cwd=cwd,
                           capture_output=True, text=True).stdout.strip()
        if g and os.path.isfile(g):
            with open(g, encoding="utf-8") as f:
                ref = f.read().strip()
            if ref.startswith("refs/heads/"):
                return ref[len("refs/heads/"):]
    return None


def declared_lane(branch: str, cwd: str | Path | None = None) -> str | None:
    r = subprocess.run(["git", "config", "--get", f"branch.{branch}.agentLane"], cwd=cwd,
                       capture_output=True, text=True)
    return r.stdout.strip() or None


def lane_base(m: dict, lane: str, branch: str | None, cwd: str | Path | None = None,
              use_override: bool = True) -> str:
    """检查用的基座：分支上 git config branch.<b>.agentBase（叠在未合并分支上的任务用）优先，其次本线默认。
    审查、证据和合并门一律不认 agentBase（use_override=False），按本线默认基座算。"""
    if branch and use_override:
        r = subprocess.run(["git", "config", "--get", f"branch.{branch}.agentBase"], cwd=cwd,
                           capture_output=True, text=True)
        if r.stdout.strip():
            return r.stdout.strip()
    return m["lanes"].get(lane, {}).get("base") or m["base_ref"]


def lane_from_branch_name(m: dict, branch: str | None) -> str | None:
    if not branch:
        return None
    if branch in m.get("protected_branches", []):
        return PROTECTED
    for name, lane in m["lanes"].items():
        for pat in lane.get("branches", []):
            if fnmatch.fnmatchcase(branch, pat):
                return name
    return None


def resolve_lane(m: dict, branch: str | None, cwd: str | Path | None = None,
                 use_config: bool = True) -> tuple[str, str]:
    """返回 (lane, 来源)。分支名前缀优先，其次 git config 声明。"""
    by_name = lane_from_branch_name(m, branch)
    if by_name:
        return by_name, "分支名"
    if branch and use_config:
        d = declared_lane(branch, cwd)
        if d and d in m["lanes"]:
            return d, "git config 声明"
    return UNASSIGNED, "未归线"


def _match(path: str, pattern: str) -> bool:
    if pattern.endswith("/"):
        return path.startswith(pattern)
    if any(c in pattern for c in "*?["):
        return fnmatch.fnmatchcase(path, pattern) or fnmatch.fnmatchcase(path, pattern + "/*")
    return path == pattern


def owner_of(m: dict, rel: str) -> str:
    """文件归属：某条线名 / 'shared' / 'neutral'。最长匹配优先。"""
    if rel.startswith("./"):
        rel = rel[2:]
    if rel in m.get("shared_files", {}):
        return "shared"
    best, best_len = "neutral", -1
    for name, lane in m["lanes"].items():
        for pat in lane.get("owns", []):
            if _match(rel, pat) and len(pat) > best_len:
                best, best_len = name, len(pat)
    return best


def lane_may_edit(m: dict, lane: str, rel: str) -> tuple[bool, str]:
    own = owner_of(m, rel)
    if lane == PROTECTED:
        return False, "集成 / 镜像分支上不直接改文件"
    if own == "shared":
        spec = m["shared_files"].get(rel, {})
        allowed = set(spec.get("default_owner_lanes") or []) | set(spec.get("owner_regions", {}))
        if lane in allowed or lane == UNASSIGNED:
            return True, "共用文件（分节规则由 check 在收尾时核对）"
        return False, f"`{rel}` 不归「{lane}」线写（可写的线：{'、'.join(sorted(allowed))}）"
    if lane == UNASSIGNED:
        if own == "neutral":
            return True, "不属于任何线的文件"
        return False, f"`{rel}` 属于「{own}」线，当前分支还没归线"
    if own == lane:
        return True, "本线文件"
    if own == "neutral":
        if m["lanes"][lane].get("may_touch_neutral"):
            return True, "公共文件"
        return False, f"「{lane}」线只改本线文件，`{rel}` 不属于本线"
    return False, f"`{rel}` 属于「{own}」线，不是本分支的「{lane}」线"


# ---------------------------------------------------------------- 共用文件分节

def split_regions(text: str, spec: dict) -> tuple[str, str]:
    """把共用文件拆成 (指定线拥有的部分, 其余部分)。"""
    sections = spec.get("sections", [])
    prefixes = spec.get("line_prefixes", [])
    owned, rest = [], []
    in_owned = False
    for line in text.splitlines(keepends=True):
        if line.startswith("## "):
            in_owned = any(line.startswith(s) for s in sections)
        if in_owned or any(line.startswith(p) for p in prefixes):
            owned.append(line)
        else:
            rest.append(line)
    return "".join(owned), "".join(rest)


def check_shared_file(m: dict, rel: str, lane: str, before: str, after: str) -> list[str]:
    spec = m["shared_files"][rel]
    problems = []
    for region_lane, region in spec.get("owner_regions", {}).items():
        b_own, b_rest = split_regions(before, region)
        a_own, a_rest = split_regions(after, region)
        if lane == region_lane:
            if b_rest != a_rest:
                problems.append(f"{rel}：「{lane}」线只能改自己的小节（{', '.join(region.get('sections', []))}）"
                                f"和{'、'.join(region.get('line_prefixes', []))}行，其余部分被改了")
        else:
            if b_own != a_own:
                problems.append(f"{rel}：{', '.join(region.get('sections', []))} 小节和"
                                f"{'、'.join(region.get('line_prefixes', []))}行归「{region_lane}」线，"
                                f"本分支（{lane}）不能改")
    allowed = spec.get("default_owner_lanes")
    owners = set(spec.get("owner_regions", {}))
    if allowed is not None and lane not in allowed and lane not in owners and before != after:
        problems.append(f"{rel}：「{lane}」线不改这个文件")
    return problems


# ---------------------------------------------------------------- 改动集合

def merge_base(base: str, head: str = "HEAD", cwd=None) -> str:
    return git(["merge-base", base, head], cwd=cwd).strip()


def changed_files(mb: str, committed: bool, head: str = "HEAD", cwd=None) -> list[str]:
    if committed:
        out = git(["diff", "--name-only", "--no-renames", mb, head], cwd=cwd)
        files = set(out.split("\n"))
    else:
        out = git(["diff", "--name-only", "--no-renames", mb], cwd=cwd)
        files = set(out.split("\n"))
        files |= set(git(["ls-files", "--others", "--exclude-standard"], cwd=cwd).split("\n"))
    return sorted(f for f in files if f)


def added_files(mb: str, committed: bool, head: str = "HEAD", cwd=None) -> list[str]:
    if committed:
        out = git(["diff", "--name-only", "--no-renames", "--diff-filter=A", mb, head], cwd=cwd)
        files = set(out.split("\n"))
    else:
        out = git(["diff", "--name-only", "--no-renames", "--diff-filter=A", mb], cwd=cwd)
        files = set(out.split("\n"))
        files |= set(git(["ls-files", "--others", "--exclude-standard"], cwd=cwd).split("\n"))
    return sorted(f for f in files if f)


def file_at(rev: str | None, rel: str, cwd=None) -> str:
    if rev is None:
        p = Path(cwd or ".") / rel
        return p.read_text(encoding="utf-8") if p.exists() else ""
    r = subprocess.run(["git", "show", f"{rev}:{rel}"], cwd=cwd, capture_output=True, text=True)
    return r.stdout if r.returncode == 0 else ""


# ---------------------------------------------------------------- 子命令

def cmd_which(m, a) -> int:
    branch = a.branch or current_branch()
    lane, src = resolve_lane(m, branch)
    print(lane if a.quiet else f"{branch or '(detached)'} → {lane}（{src}）")
    return 0


def cmd_base(m, a) -> int:
    branch = a.branch or current_branch()
    lane = a.lane or resolve_lane(m, branch)[0]
    print(lane_base(m, lane, branch, use_override=not a.default))
    return 0


def cmd_declare(m, a) -> int:
    branch = current_branch()
    if not branch:
        print("detached HEAD 不能声明线", file=sys.stderr)
        return 1
    if a.lane not in m["lanes"]:
        print(f"没有「{a.lane}」线；可选：{', '.join(m['lanes'])}", file=sys.stderr)
        return 1
    if a.lane == "infra":
        print("infra 线只由用户开：分支名用 chore/agent-*，Claude 不自己声明", file=sys.stderr)
        return 1
    by_name = lane_from_branch_name(m, branch)
    if by_name and by_name != a.lane:
        print(f"分支名 {branch} 已经定线为「{by_name}」，不能改成「{a.lane}」", file=sys.stderr)
        return 1
    old = declared_lane(branch)
    if old and old != a.lane:
        print(f"{branch} 已声明为「{old}」。一个分支只属于一条线；换线请新开分支。", file=sys.stderr)
        return 1
    # 已经改过别的线的文件就不让声明
    try:
        mb = merge_base(lane_base(m, a.lane, branch))
        bad = [f for f in changed_files(mb, committed=False)
               if not lane_may_edit(m, a.lane, f)[0]]
    except RuntimeError:
        bad = []
    if bad:
        print("本分支已经改了不属于「%s」线的文件，不能声明：\n  %s" % (a.lane, "\n  ".join(bad[:20])),
              file=sys.stderr)
        return 1
    git(["config", f"branch.{branch}.agentLane", a.lane])
    print(f"{branch} → {a.lane}")
    return 0


def _daemon_running(m) -> list[str]:
    hits = []
    for pat in m.get("red_dragon_daemon_patterns", []):
        r = subprocess.run(["pgrep", "-fl", pat], capture_output=True, text=True)
        hits += [l for l in r.stdout.splitlines() if l.strip()]
    return hits


def _prereq_warnings(root: Path, lane: str) -> list[str]:
    w = []
    gm7 = Path("/Volumes/GM7")
    if not gm7.is_dir() or os.stat(gm7).st_dev == os.stat(gm7.parent).st_dev:
        w.append("GM7 未挂载：重写的 Rust 构建、Oracle 对账、红龙训练都跑不了，遇到就停下说明，不要绕过。")
    if lane in ("rewrite", "maint", UNASSIGNED):
        if not (root / "core/hs-carddb-data/data/CardDefs.bin").exists():
            w.append("缺 core/hs-carddb-data/data/CardDefs.bin：先跑 scripts/agent/new-worktree.sh --prep .")
        if not (root / "downloaded-frameworks").exists():
            w.append("缺 downloaded-frameworks/：Xcode 构建会失败，先跑 scripts/agent/new-worktree.sh --prep .")
        r = subprocess.run(["git", "ls-files", "-v", "Config.xcconfig"], cwd=root,
                           capture_output=True, text=True)
        if r.stdout[:1] not in ("S", "s"):
            w.append("Config.xcconfig 不是本机签名版（没标 skip-worktree）：Xcode 签名会失败，"
                     "先跑 scripts/agent/new-worktree.sh --prep .")
    return w


def cmd_info(m, a) -> int:
    root = repo_root() or Path.cwd()
    branch = current_branch()
    lane, src = resolve_lane(m, branch)
    out = []
    out.append(f"[两条线门禁] 分支 {branch or '(detached)'} → {lane}（{src}）。规则全文：docs/agent/README.md，"
               f"路径归属：scripts/agent/lanes.json。")
    if lane == PROTECTED:
        out.append("这是集成 / 镜像分支：不直接改文件。要动手先开 worktree："
                   "scripts/agent/new-worktree.sh <rewrite|red-dragon|maint> <名字>。")
    elif lane == UNASSIGNED:
        out.append("本分支还没归线：只能改公共文件。要改某条线的文件，先运行 "
                   "`python3 scripts/agent/lane.py declare rewrite|red-dragon|maint`（一个分支只属于一条线）。")
    else:
        L = m["lanes"][lane]
        out.append(f"本线：{L['title']}；只改：{'、'.join(L['owns']) or '公共文件'}"
                   + ("，以及公共文件" if L.get("may_touch_neutral") and L['owns'] else "") + "。")
        others = [n for n in m["lanes"] if n != lane]
        out.append(f"不改：{'、'.join(others)} 线的文件；共用的 docs/rewrite/status.md 只改本线的小节。")
        out.append("每轮结束 Stop hook 自动跑 scripts/agent/check.sh；交付前跑 scripts/agent/verify.sh（写证据）。")
        if lane == "rewrite":
            out.append("合并只走 scripts/agent/merge-gate.sh <PR号>（要求同一 commit 的 verify 证据 + 独立审查 + CI）。")
        if lane == "red-dragon":
            out.append("红龙：未经用户指令不 commit / push；续跑批次、换 rdsim、--reset-fails、改门槛都等用户拍板；"
                       "不要往 tmp/swift-build-stage-b（守护进程用的 rdsim）里重新构建。")
    daemons = _daemon_running(m)
    if daemons:
        out.append(f"注意：红龙守护进程正在跑（{len(daemons)} 个进程）。CPU 被占满时，重写的计时门（快档 ≤3 s、"
                   f"lex ≤20 ms）结果只作参考，要在停机后复测；不要 kill 它。")
    out += [f"警告：{w}" for w in _prereq_warnings(root, lane)]
    print("\n".join(out))
    return 0


def _resolve_file(p: str) -> tuple[Path | None, str | None]:
    """给一个（可能还不存在的）文件，找它所在仓库的根和相对路径。"""
    path = Path(p)
    if not path.is_absolute():
        path = Path.cwd() / path
    probe = path.parent
    while not probe.exists() and probe != probe.parent:
        probe = probe.parent
    root = repo_root(probe)
    if root is None:
        return None, None
    try:
        rel = os.path.relpath(os.path.realpath(path), os.path.realpath(root))
    except ValueError:
        return None, None
    if rel.startswith(".."):
        return None, None
    return root, rel.replace(os.sep, "/")


_GATE_STATE = re.compile(r"/\.git/(?:worktrees/[^/]+/)?agent/(?:evidence|reviews|stop-ok|stop-tries|xcode\.lock|gate-rules)|/hstracker-gate\.[^/]+/")


def guard_paths(m, paths: list[str]) -> list[str]:
    problems = []
    for p in paths:
        if _GATE_STATE.search(os.path.realpath(os.path.abspath(p))):
            problems.append(f"拦下：{p} 是门禁状态（验证证据、审查结果、Stop 记录），只由脚本写")
            continue
        root, rel = _resolve_file(p)
        if root is None:
            continue  # 仓库外（scratchpad、记忆目录等）不管
        if rel.startswith(".git/") or rel.startswith(".claude/worktrees/"):
            continue
        branch = current_branch(root)
        lane, _ = resolve_lane(m, branch, cwd=root)
        ok, why = lane_may_edit(m, lane, rel)
        if not ok:
            hint = ""
            if lane == UNASSIGNED:
                hint = "；先 `python3 scripts/agent/lane.py declare <线>`，或在对应线的 worktree 里改"
            elif lane == PROTECTED:
                hint = "；先开 worktree：scripts/agent/new-worktree.sh <线> <名字>"
            else:
                hint = "；这件事属于另一条线，停下来在汇报里说明，不要绕过"
            problems.append(f"拦下：{why}（分支 {branch or 'detached'}，线 {lane}）{hint}")
    return problems


def cmd_guard(m, a) -> int:
    paths = list(a.paths)
    if a.stdin:
        data = json.load(sys.stdin)
        ti = data.get("tool_input", {}) or {}
        for k in ("file_path", "notebook_path", "path"):
            if ti.get(k):
                paths.append(ti[k])
    problems = guard_paths(m, paths)
    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 2
    return 0


# ---------------------------------------------------------------- Bash 守卫

_SEG_SPLIT = re.compile(r"&&|\|\||;|\||\n")
_OPERATORS = {"&&", "||", ";", "|", "&", ";;", "|&", "(", ")", "{", "}"}
_WRAPPERS = {"env", "nice", "nohup", "time", "command", "exec", "caffeinate", "sudo"}


_HEREDOC = re.compile(r"(?<![<\\])<<(-?)[ \t]*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\2")


def _strip_heredocs(cmd: str) -> str:
    """去掉 heredoc 正文（commit message、python 脚本之类不是要执行的 shell 命令）。"""
    out, pending = [], []
    for line in cmd.split("\n"):
        if pending:
            strip_tabs, delim = pending[0]
            if (line.lstrip("\t") if strip_tabs else line) == delim:
                pending.pop(0)
            continue
        out.append(line)
        for mt in _HEREDOC.finditer(line):
            pending.append((mt.group(1) == "-", mt.group(3)))
    return "\n".join(out)


def _unquoted_newlines_to_semicolons(cmd: str) -> str:
    cmd = _strip_heredocs(cmd)
    out, q = [], None
    for ch in cmd:
        if q:
            if ch == q:
                q = None
        elif ch in ("'", '"'):
            q = ch
        elif ch == "\n":
            ch = ";"
        out.append(ch)
    return "".join(out)


def _raw_segments(cmd: str) -> list[list[str]]:
    """按 && || ; | 切成若干段，引号里的符号不切。引号不配对时退回粗切。"""
    try:
        lex = shlex.shlex(_unquoted_newlines_to_semicolons(cmd), posix=True, punctuation_chars=True)
        lex.whitespace_split = True
        lex.commenters = ""
        toks = list(lex)
    except ValueError:
        segs = []
        for raw in _SEG_SPLIT.split(cmd):
            raw = raw.strip().lstrip("({").strip()
            if raw:
                segs.append(raw.split())
        return segs
    segs, cur = [], []
    for t in toks:
        if t in _OPERATORS:
            if cur:
                segs.append(cur)
            cur = []
        else:
            cur.append(t)
    if cur:
        segs.append(cur)
    return segs


def _segments(cmd: str) -> list[list[str]]:
    segs = []
    for toks in _raw_segments(cmd):
        # 去掉 VAR=value 前缀和 env / nice / timeout 之类外壳
        i = 0
        while i < len(toks):
            t = toks[i]
            if re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", t):
                i += 1
                continue
            base = os.path.basename(t)
            if base == "command" and i + 1 < len(toks) and toks[i + 1] in ("-v", "-V"):
                i = len(toks)  # command -v X 只是查路径
                break
            if base in _WRAPPERS:
                i += 1
                while i < len(toks) and (toks[i].startswith("-") or
                                         re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", toks[i])):
                    i += 1 + (1 if toks[i] in ("-u", "-n") else 0)
                continue
            if base in ("timeout", "gtimeout"):
                i += 2
                continue
            break
        if i < len(toks):
            segs.append(toks[i:])
    return segs


_TEMP_PREFIXES = ("/tmp/", "/private/tmp/", "/private/var/folders/", "/var/folders/")


_EVIDENCE_READERS = {"cat", "ls", "head", "tail", "grep", "rg", "jq", "less", "wc", "shasum", "stat", "diff",
                     "file", "python3", "python"}


def bash_problems(m, cmd: str, lane: str, cwd: str | None = None, lane_of=None) -> list[str]:
    """lane_of(cwd) -> 线；给了就跟随 `cd X` 和 `git -C X`，按命令实际所在的 worktree 判线。"""
    probs = []
    for toks in _segments(cmd):
        exe = os.path.basename(toks[0])
        args = toks[1:]
        joined = " ".join(toks)
        if lane_of is not None and exe == "cd" and args and cwd:
            target = os.path.expanduser(args[-1]) if args[-1] != "-" else cwd
            cwd = os.path.normpath(os.path.join(cwd, target))
            lane = lane_of(cwd)
            continue
        seg_lane = lane
        if lane_of is not None and exe == "git" and "-C" in args[:-1]:
            j = args.index("-C")
            seg_lane = lane_of(os.path.normpath(os.path.join(cwd or os.getcwd(), os.path.expanduser(args[j + 1]))))
            args = args[:j] + args[j + 2:]
        gate_state = any(k in joined for k in ("agent/evidence", "agent/reviews", "agent/stop-ok", "agent/stop-tries", "agent/gate-rules", "hstracker-gate."))
        redirect = any(t in (">", ">>", ">|", "&>", "&>>") or t.startswith((">", "1>", "2>")) for t in toks[1:])
        if gate_state and (exe not in _EVIDENCE_READERS or redirect) \
                and not exe.endswith(("verify.sh", "review.sh", "merge-gate.sh")):
            probs.append("验证证据和审查结果只由 verify.sh / review.sh 写，Claude 不手改、不删。")
        if gate_state and exe in ("python", "python3") \
                and any(w in joined for w in ("open(", "write", "dump", "unlink", "remove", "rename")):
            probs.append("验证证据和审查结果只由 verify.sh / review.sh 写，Claude 不手改、不删。")
        if exe in ("cargo", "rustc", "rustup", "rustfmt", "cargo-clippy"):
            probs.append("裸 cargo / rustc / rustup 一律不跑：Rust 只经 scripts/build-rust.sh（工具链在 GM7；"
                         "12-18 裸 `cargo --version` 往 ~/.rustup 装了 1.3 GB）。")
        if exe == "xcodebuild" and any(x in args for x in ("-downloadPlatform", "-downloadAllPlatforms",
                                                            "-downloadComponent")):
            probs.append("不下载 Xcode 平台 / 模拟器运行时（一个约 8 GB，要先问用户）。")
        if exe == "xcrun" and args[:3] == ["simctl", "runtime", "add"]:
            probs.append("不装模拟器运行时（要先问用户）。")
        if exe == "rm":
            flags = "".join(t[1:] for t in args if t.startswith("-") and not t.startswith("--"))
            recursive = "r" in flags or "R" in flags or "--recursive" in args
            force = "f" in flags or "--force" in args
            targets = [t for t in args if not t.startswith("-")]
            if recursive or force:
                bad = [t for t in targets if not t.startswith(_TEMP_PREFIXES)]
                if bad:
                    probs.append("递归 / 强制删除只许在临时目录；其余一律 `/usr/bin/trash <绝对路径>`"
                                 f"（本机安全删除红线）：{' '.join(bad[:3])}")
            if any("/Volumes/GM7" in t for t in targets):
                probs.append("GM7 上的文件不用 rm，用 /usr/bin/trash；语料、冠军、runs 目录一律不删。")
        if exe == "git" and args:
            sub = args[0]
            rest = args[1:]
            if sub in ("merge", "rebase", "cherry-pick", "pull") and seg_lane != "red-dragon":
                if any("red-dragon" in t for t in rest):
                    probs.append("重写 / 维护分支不合并、不 rebase、不 cherry-pick 任何 red-dragon/* 分支。")
            if sub == "push":
                if seg_lane == "red-dragon":
                    probs.append("红龙支线未经用户指令不 push（acceptance.md 版本控制纪律）；要推请用户本人执行。")
                if any(t in ("upstream",) for t in rest):
                    probs.append("不往 upstream（HearthSim）推任何东西。")
                for t in rest:
                    dst = t.split(":")[-1].lstrip("+")
                    if dst in m.get("protected_branches", []) or dst.endswith(tuple("/" + b for b in m.get("protected_branches", []))):
                        probs.append(f"不直接 push 到 {dst}：dev0923 只经 PR 合入（重写 PR 走 merge-gate.sh）。")
                        break
                if any(t in ("-f", "--force", "--force-with-lease", "--mirror", "--delete", "-d")
                       or t.startswith("--force") or (t.startswith("+") and len(t) > 1) for t in rest):
                    probs.append("不强推、不删远端分支。")
        if exe == "gh" and len(args) >= 2 and args[0] == "pr" and args[1] == "merge":
            probs.append("不直接 gh pr merge：重写 PR 只经 scripts/agent/merge-gate.sh 合并，其它线的 PR 由用户合。")
        if exe in ("python", "python3") or exe.endswith("/python") or "daemon.py" in joined:
            if any(p in joined for p in m.get("red_dragon_daemon_patterns", [])) and "--reset-fails" in toks:
                probs.append("--reset-fails 是用户拍板的动作（stage-b-log 12-16），Claude 不自己加。")
        if exe == "swift" and args[:1] and args[0] in ("build", "test", "run"):
            if "--scratch-path" not in args and not any(t.startswith("--scratch-path=") for t in args):
                probs.append("swift build / test / run 必须带 --scratch-path 指到 GM7（仓库里不留 .build/）。")
            scratch = m.get("red_dragon_daemon_scratch", "")
            if scratch and any(t.rstrip("/") == scratch.rstrip("/") for t in args) and "release" in args:
                probs.append("不往守护进程用的 tmp/swift-build-stage-b 重新构建 release rdsim（换程序会作废进行中的一代）；"
                             f"检查用 {m.get('red_dragon_check_scratch')}。")
    # 去重
    seen, uniq = set(), []
    for p in probs:
        if p not in seen:
            uniq.append(p)
            seen.add(p)
    return uniq


def cmd_bash_guard(m, a) -> int:
    data = json.load(sys.stdin)
    cmd = (data.get("tool_input") or {}).get("command", "")
    cwd = data.get("cwd") or os.getcwd()

    def lane_of(d: str) -> str:
        root = repo_root(d) if os.path.isdir(d) else None
        if root is None:
            return UNASSIGNED
        return resolve_lane(m, current_branch(root), cwd=root)[0]

    probs = bash_problems(m, cmd, lane_of(cwd), cwd=cwd, lane_of=lane_of)
    if probs:
        print("拦下这条命令：\n- " + "\n- ".join(probs), file=sys.stderr)
        return 2
    return 0


# ---------------------------------------------------------------- check

def cmd_check(m, a) -> int:
    branch = a.branch or current_branch()
    if a.lane:
        lane, src = a.lane, "参数"
    else:
        lane, src = resolve_lane(m, branch, use_config=not a.ci)
    base = a.base or (m["base_ref"] if a.ci else lane_base(m, lane, branch))
    try:
        mb = merge_base(base, a.head)
    except RuntimeError as e:
        print(f"lane check：找不到基座 {base}（{e}）", file=sys.stderr)
        return 3
    files = changed_files(mb, committed=a.committed or a.ci, head=a.head)
    problems: list[str] = []

    touched_lanes = sorted({owner_of(m, f) for f in files} & set(m["lanes"]))
    if a.ci:
        # CI 没有本机 git config：未归线分支按改动推断；一个 PR 只属于一条线
        if lane == UNASSIGNED and len(touched_lanes) == 1 and touched_lanes[0] != "infra":
            # 门禁线只认分支名 chore/agent-*，不按改动推断
            lane, src = touched_lanes[0], "按改动推断"
        elif lane == UNASSIGNED and not touched_lanes:
            lane, src = "maint", "只改公共文件，按旧 App 维护算"
        if len(touched_lanes) > 1:
            problems.append(f"一个 PR 只属于一条线，这个 PR 同时改了：{'、'.join(touched_lanes)}")
        rd = [f for f in files if owner_of(m, f) == "red-dragon"]
        if rd:
            problems.append(f"红龙支线的文件不合入 {m['integration_branch']}（{len(rd)} 个，如 {rd[0]}）；"
                            f"要合须用户先改 lanes.json")

    for f in files:
        if f in m.get("shared_files", {}):
            before = file_at(mb, f)
            after = file_at(a.head if (a.committed or a.ci) else None, f, cwd=repo_root())
            problems += check_shared_file(m, f, lane, before, after)
            continue
        ok, why = lane_may_edit(m, lane, f)
        if not ok and not (a.ci and lane == UNASSIGNED and owner_of(m, f) == "neutral"):
            problems.append(why)

    # 去重保序
    seen, uniq = set(), []
    for p in problems:
        if p not in seen:
            uniq.append(p)
            seen.add(p)
    head_desc = a.head if (a.committed or a.ci) else "工作区"
    if uniq:
        print(f"lane check 不通过（分支 {branch or 'detached'} → {lane}，{src}；{mb[:8]}..{head_desc}，"
              f"{len(files)} 个文件）：")
        for p in uniq[:50]:
            print(f"  - {p}")
        if len(uniq) > 50:
            print(f"  …另有 {len(uniq) - 50} 条")
        return 1
    print(f"lane check 通过（分支 {branch or 'detached'} → {lane}，{src}；{mb[:8]}..{head_desc}，{len(files)} 个文件）")
    return 0


# ---------------------------------------------------------------- pbxproj

def cmd_pbxproj_check(m, a) -> int:
    base = a.base or m["base_ref"]
    try:
        mb = merge_base(base, a.head)
    except RuntimeError as e:
        print(f"pbxproj check：找不到基座 {base}（{e}）", file=sys.stderr)
        return 3
    root = repo_root() or Path.cwd()
    new_swift = [f for f in added_files(mb, committed=a.committed, head=a.head)
                 if f.endswith(".swift") and (f.startswith("HSTracker/") or f.startswith("HSTrackerTests/"))]
    if not new_swift:
        print("pbxproj check：没有新增的 HSTracker / HSTrackerTests .swift")
        return 0
    if a.committed:
        pbx = file_at(a.head, "HSTracker.xcodeproj/project.pbxproj")
    else:
        pbx = (root / "HSTracker.xcodeproj/project.pbxproj").read_text(encoding="utf-8")
    sync_names = set(re.findall(r"isa = PBXFileSystemSynchronizedRootGroup;.*?path = \"?([^;\"]+)\"?;", pbx))
    bad, synced = [], []
    for f in new_swift:
        if _in_synchronized_group(f, sync_names, pbx, mb, root):
            synced.append(f)
            continue
        missing = [label for label, pat in _pbx_patterns(os.path.basename(f)) if not re.search(pat, pbx, re.M)]
        if missing:
            bad.append(f"{f}：project.pbxproj 缺 {'、'.join(missing)}（要 4 处：BuildFile、FileReference、Group、Sources）")
    note = f"；{len(synced)} 个在 Xcode 同步组目录里，不用登记" if synced else ""
    if bad:
        print("pbxproj check 不通过：\n  " + "\n  ".join(bad))
        return 1
    print(f"pbxproj check 通过（{len(new_swift) - len(synced)} 个新 .swift 均登记 4 处{note}）")
    return 0


def _pbx_patterns(name: str) -> list[tuple[str, str]]:
    n = re.escape(name)
    return [
        ("BuildFile", rf"/\* {n} in Sources \*/ = {{isa = PBXBuildFile;"),
        ("FileReference", rf"/\* {n} \*/ = {{isa = PBXFileReference;"),
        ("Group", rf"^\s+[0-9A-F]{{24}} /\* {n} \*/,$"),
        ("Sources", rf"^\s+[0-9A-F]{{24}} /\* {n} in Sources \*/,$"),
    ]


def _in_synchronized_group(f: str, sync_names: set[str], pbx: str, mb: str, root: Path) -> bool:
    """f 的某级父目录名是同步组的 path，且那个目录里已有的 .swift 都没在 pbxproj 里单独登记 → 同步组。"""
    parts = f.split("/")[:-1]
    for k in range(len(parts), 0, -1):
        if parts[k - 1] not in sync_names:
            continue
        d = "/".join(parts[:k]) + "/"
        existing = [x for x in git(["ls-tree", "-r", "--name-only", mb, "--", d], cwd=root, check=False).split("\n")
                    if x.endswith(".swift")]
        if existing and not any(f"/* {os.path.basename(x)} */ = {{isa = PBXFileReference;" in pbx for x in existing):
            return True
    return False


# ---------------------------------------------------------------- 入口

def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--manifest", type=Path, default=None)
    sp = ap.add_subparsers(dest="cmd", required=True)

    p = sp.add_parser("which")
    p.add_argument("--branch")
    p.add_argument("--quiet", action="store_true")
    p = sp.add_parser("base")
    p.add_argument("--branch")
    p.add_argument("--lane")
    p.add_argument("--default", action="store_true", help="不认 git config agentBase")
    p = sp.add_parser("declare")
    p.add_argument("lane")
    p = sp.add_parser("info")
    p.add_argument("--session-start", action="store_true")
    p = sp.add_parser("guard")
    p.add_argument("paths", nargs="*")
    p.add_argument("--stdin", action="store_true", help="从 stdin 读 PreToolUse hook JSON")
    sp.add_parser("bash-guard")
    p = sp.add_parser("check")
    p.add_argument("--base")
    p.add_argument("--head", default="HEAD")
    p.add_argument("--committed", action="store_true", help="只看已提交的改动")
    p.add_argument("--ci", action="store_true", help="CI 口径：不读 git config，按改动推断线，红龙路径一律不进集成分支")
    p.add_argument("--branch")
    p.add_argument("--lane")
    p = sp.add_parser("pbxproj-check")
    p.add_argument("--base")
    p.add_argument("--head", default="HEAD")
    p.add_argument("--committed", action="store_true")

    a = ap.parse_args(argv)
    m = load_manifest(a.manifest)
    return {
        "which": cmd_which, "base": cmd_base, "declare": cmd_declare, "info": cmd_info, "guard": cmd_guard,
        "bash-guard": cmd_bash_guard, "check": cmd_check, "pbxproj-check": cmd_pbxproj_check,
    }[a.cmd](m, a)


if __name__ == "__main__":
    sys.exit(main())

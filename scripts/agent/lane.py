#!/usr/bin/env python3
"""两条线的边界检查。check.sh、verify.sh、merge-gate.sh、CI 都调它，任何助手都能直接跑。

子命令：
  which [--branch B] [--quiet]        当前分支属于哪条线（看分支名前缀）
  base [--branch B]                   本地检查用的基座（git config branch.<B>.agentBase 优先，其次 origin/dev0923）
  check [--base REF] [--head REV] [--committed] [--ci] [--branch B]
                                      越线检查 + 看板行数；顺带列出动了哪些受保护文档
  protected [--base REF] [--head REV] 列出动了的受保护文档；有就退出 1（merge-gate 用：这类 PR 只由用户合）
  pbxproj-check [--base REF] [--head REV] [--committed]
                                      新增 .swift 是否在 project.pbxproj 登记满 4 处

退出码：0 通过；1 不通过；3 环境缺失（找不到基座）。只用标准库，兼容 macOS 自带 Python 3.9。
"""
from __future__ import annotations

import argparse
import fnmatch
import json
import os
import re
import subprocess
import sys
from pathlib import Path

MANIFEST_PATH = Path(__file__).resolve().parent / "lanes.json"
UNASSIGNED = "unassigned"
PROTECTED = "protected"


def load_manifest(path: Path | None = None) -> dict:
    with open(path or MANIFEST_PATH, encoding="utf-8") as f:
        return json.load(f)


def git(args: list[str], cwd=None, check: bool = True) -> str:
    r = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} 失败：{r.stderr.strip()}")
    return r.stdout


def current_branch(cwd=None) -> str | None:
    return git(["symbolic-ref", "--quiet", "--short", "HEAD"], cwd=cwd, check=False).strip() or None


def lane_of_branch(m: dict, branch: str | None) -> str:
    if not branch:
        return UNASSIGNED
    if branch in m["protected_branches"]:
        return PROTECTED
    for name, lane in m["lanes"].items():
        if any(fnmatch.fnmatchcase(branch, p) for p in lane["branches"]):
            return name
    return UNASSIGNED


def _match(path: str, pattern: str) -> bool:
    if pattern.endswith("/"):
        return path.startswith(pattern)
    return fnmatch.fnmatchcase(path, pattern)


def owner_of(m: dict, rel: str) -> str:
    """文件归属：某条线名 / 'shared' / 'neutral'。最长匹配优先。"""
    if rel in m["shared_files"]:
        return "shared"
    best, best_len = "neutral", -1
    for name, lane in m["lanes"].items():
        for pat in lane["owns"]:
            if _match(rel, pat) and len(pat) > best_len:
                best, best_len = name, len(pat)
    return best


DOC_EXEMPT_EXCLUDE = ("docs/archive/",)


def doc_exempt(m: dict, rel: str) -> bool:
    """AGENTS.md「文档豁免」：集成分支工作区里直接改的文档放行。
    `docs/`（`docs/archive/` 除外）和 .md 受保护文档（AGENTS.md 等）都算，用户自己改的受保护文档也不拦；
    助手只许改其中非受保护的，这条靠规则，脚本只把受保护文档标出来。"""
    if rel.startswith("docs/") and not rel.startswith(DOC_EXEMPT_EXCLUDE):
        return True
    return rel.endswith(".md") and is_protected_doc(m, rel)


def may_edit(m: dict, lane: str, rel: str, branch: str | None = None) -> tuple[bool, str]:
    own = owner_of(m, rel)
    if lane == PROTECTED:
        if branch == m["integration_branch"] and doc_exempt(m, rel):
            return True, ""
        return False, "集成 / 镜像分支上不直接改文件，开 worktree 分支走 PR（只改 docs/ 文档的走文档豁免）"
    if own == "shared":
        allowed = m["shared_files"][rel]
        if lane in allowed:
            return True, ""
        return False, f"`{rel}` 只由 {'、'.join(allowed)} 线写，不归「{lane}」线"
    if own == "neutral":
        if lane == UNASSIGNED or m["lanes"][lane]["may_touch_neutral"]:
            return True, ""
        return False, f"「{lane}」线只改本线文件，`{rel}` 不属于本线"
    if own == lane:
        return True, ""
    hint = "；分支改名成对应前缀（如 git branch -m rewrite/<名字>）" if lane == UNASSIGNED else ""
    return False, f"`{rel}` 属于「{own}」线，本分支是「{lane}」{hint}"


def is_protected_doc(m: dict, rel: str) -> bool:
    return any(_match(rel, p) for p in m["protected_docs"])


PR_SECTIONS = ("做了什么", "验收", "偏离 spec / 约束", "要你定")
DEVIATION = "偏离 spec / 约束"


def pr_body_problems(body: str) -> list[str]:
    """PR 描述要有模板的 4 节；「偏离」一节不是「无」就不自合并。"""
    body = re.sub(r"<!--.*?-->", "", body or "", flags=re.S)
    secs = {}
    for part in re.split(r"^## +", body, flags=re.M)[1:]:
        title, _, text = part.partition("\n")
        secs[title.strip()] = text.strip()
    probs = [f"PR 描述缺「## {s}」一节（模板见 .github/pull_request_template.md）" for s in PR_SECTIONS if s not in secs]
    if DEVIATION in secs and secs[DEVIATION].strip("-* ").strip() != "无":
        probs.append("PR 声明了偏离 spec / 约束，只由用户合")
    return probs


def changed_files(mb: str, head: str, committed: bool, cwd=None, added_only: bool = False) -> list[str]:
    flt = ["--diff-filter=A"] if added_only else []
    if committed:
        files = set(git(["diff", "--name-only", "--no-renames", *flt, mb, head], cwd=cwd).split("\n"))
    else:
        files = set(git(["diff", "--name-only", "--no-renames", *flt, mb], cwd=cwd).split("\n"))
        files |= set(git(["ls-files", "--others", "--exclude-standard"], cwd=cwd).split("\n"))
    return sorted(f for f in files if f)


def file_at(rev: str | None, rel: str) -> str:
    if rev is None:
        p = Path(rel)
        return p.read_text(encoding="utf-8") if p.exists() else ""
    r = subprocess.run(["git", "show", f"{rev}:{rel}"], capture_output=True, text=True)
    return r.stdout if r.returncode == 0 else ""


def local_base(m: dict, branch: str | None) -> str:
    if branch:
        o = git(["config", "--get", f"branch.{branch}.agentBase"], check=False).strip()
        if o:
            return o
    return m["base_ref"]


def _merge_base(base: str, head: str) -> str | None:
    try:
        return git(["merge-base", base, head]).strip()
    except RuntimeError:
        return None


# ---------------------------------------------------------------- 子命令

def cmd_which(m, a) -> int:
    branch = a.branch or current_branch()
    lane = lane_of_branch(m, branch)
    print(lane if a.quiet else f"{branch or '(detached)'} → {lane}")
    return 0


def cmd_base(m, a) -> int:
    print(local_base(m, a.branch or current_branch()))
    return 0


def cmd_check(m, a) -> int:
    branch = a.branch or current_branch()
    lane = lane_of_branch(m, branch)
    committed = a.committed or a.ci
    base = a.base or (m["base_ref"] if a.ci else local_base(m, branch))
    mb = _merge_base(base, a.head)
    if mb is None:
        print(f"lane check：找不到基座 {base}（先 git fetch origin）", file=sys.stderr)
        return 3
    files = changed_files(mb, a.head, committed)
    problems: list[str] = []

    touched = sorted({owner_of(m, f) for f in files} & set(m["lanes"]))
    if a.ci:
        # CI 口径：一个 PR 只属于一条线；红龙文件不进集成分支；未归线的分支按改动推断（门禁线只认分支名）
        if len(touched) > 1:
            problems.append(f"一个 PR 只属于一条线，这个 PR 同时改了：{'、'.join(touched)}")
        if "red-dragon" in touched:
            problems.append(f"红龙支线的文件不合入 {m['integration_branch']}")
        if lane == UNASSIGNED:
            lane = touched[0] if len(touched) == 1 and touched[0] != "infra" else ("maint" if not touched else lane)

    exempt_branch = lane == PROTECTED and branch == m["integration_branch"] and not a.ci
    for f in files:
        ok, why = may_edit(m, lane, f, branch)
        if not ok:
            problems.append(why)

    warnings: list[str] = []
    for board, limit in m.get("status_boards", {}).items():
        if board in files:
            n = len(file_at(a.head if committed else None, board).splitlines())
            if n > limit:
                msg = f"{board} 有 {n} 行，超过 {limit} 行上限：只留总进度、下一步、等你定、待你过目、待批偏差，细节挪进任务书或 PR"
                # 集成分支上直接改的文档不走 PR / CI，行数只提醒不拦（用户自己改的也不拦）
                (warnings if exempt_branch else problems).append(msg)

    uniq = list(dict.fromkeys(problems))
    desc = f"分支 {branch or 'detached'} → {lane}；{mb[:8]}..{a.head if committed else '工作区'}，{len(files)} 个文件"
    prot = [f for f in files if is_protected_doc(m, f)]
    if uniq:
        print(f"lane check 不通过（{desc}）：")
        for p in uniq[:50]:
            print(f"  - {p}")
    else:
        print(f"lane check 通过（{desc}）")
        if exempt_branch and files:
            print(f"  文档豁免：{len(files)} 个文档在 {branch} 上直接改，不开 worktree、不提 PR")
    for w in warnings:
        print(f"  提醒：{w}")
    if prot:
        who = "助手改之前要先问用户；用户自己改的不受限" if exempt_branch else "这个 PR 只由用户合，PR 描述要写明为什么改"
        print(f"动了受保护文档（{who}）：{'、'.join(prot)}")
    return 1 if uniq else 0


def cmd_protected(m, a) -> int:
    base = a.base or m["base_ref"]
    mb = _merge_base(base, a.head)
    if mb is None:
        print(f"protected：找不到基座 {base}", file=sys.stderr)
        return 3
    prot = [f for f in changed_files(mb, a.head, committed=True) if is_protected_doc(m, f)]
    if prot:
        print("动了受保护文档：" + "、".join(prot))
        return 1
    print("没动受保护文档")
    return 0


def cmd_pbxproj_check(m, a) -> int:
    base = a.base or m["base_ref"]
    mb = _merge_base(base, a.head)
    if mb is None:
        print(f"pbxproj check：找不到基座 {base}", file=sys.stderr)
        return 3
    new_swift = [f for f in changed_files(mb, a.head, a.committed, added_only=True)
                 if f.endswith(".swift") and f.startswith(("HSTracker/", "HSTrackerTests/"))]
    if not new_swift:
        print("pbxproj check：没有新增的 HSTracker / HSTrackerTests .swift")
        return 0
    pbx = file_at(a.head if a.committed else None, "HSTracker.xcodeproj/project.pbxproj")
    sync_names = set(re.findall(r"isa = PBXFileSystemSynchronizedRootGroup;.*?path = \"?([^;\"]+)\"?;", pbx))
    bad, synced = [], 0
    for f in new_swift:
        if _in_synchronized_group(f, sync_names, pbx, mb):
            synced += 1
            continue
        missing = [label for label, pat in _pbx_patterns(os.path.basename(f)) if not re.search(pat, pbx, re.M)]
        if missing:
            bad.append(f"{f}：project.pbxproj 缺 {'、'.join(missing)}（要 4 处：BuildFile、FileReference、Group、Sources）")
    if bad:
        print("pbxproj check 不通过：\n  " + "\n  ".join(bad))
        return 1
    note = f"；{synced} 个在 Xcode 同步组目录里，不用登记" if synced else ""
    print(f"pbxproj check 通过（{len(new_swift) - synced} 个新 .swift 均登记 4 处{note}）")
    return 0


def _pbx_patterns(name: str) -> list[tuple[str, str]]:
    n = re.escape(name)
    return [
        ("BuildFile", rf"/\* {n} in Sources \*/ = {{isa = PBXBuildFile;"),
        ("FileReference", rf"/\* {n} \*/ = {{isa = PBXFileReference;"),
        ("Group", rf"^\s+[0-9A-F]{{24}} /\* {n} \*/,$"),
        ("Sources", rf"^\s+[0-9A-F]{{24}} /\* {n} in Sources \*/,$"),
    ]


def _in_synchronized_group(f: str, sync_names: set[str], pbx: str, mb: str) -> bool:
    """f 的某级父目录名是同步组的 path，且那个目录里已有的 .swift 都没在 pbxproj 里单独登记 → 同步组。"""
    parts = f.split("/")[:-1]
    for k in range(len(parts), 0, -1):
        if parts[k - 1] not in sync_names:
            continue
        d = "/".join(parts[:k]) + "/"
        existing = [x for x in git(["ls-tree", "-r", "--name-only", mb, "--", d], check=False).split("\n")
                    if x.endswith(".swift")]
        if existing and not any(f"/* {os.path.basename(x)} */ = {{isa = PBXFileReference;" in pbx for x in existing):
            return True
    return False


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--manifest", type=Path, default=None)
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("which")
    p.add_argument("--branch")
    p.add_argument("--quiet", action="store_true")
    p = sp.add_parser("base")
    p.add_argument("--branch")
    p = sp.add_parser("check")
    p.add_argument("--base")
    p.add_argument("--head", default="HEAD")
    p.add_argument("--committed", action="store_true", help="只看已提交的改动")
    p.add_argument("--ci", action="store_true", help="CI 口径：一个 PR 一条线，红龙文件不进集成分支")
    p.add_argument("--branch")
    p = sp.add_parser("protected")
    p.add_argument("--base")
    p.add_argument("--head", default="HEAD")
    p = sp.add_parser("pbxproj-check")
    p.add_argument("--base")
    p.add_argument("--head", default="HEAD")
    p.add_argument("--committed", action="store_true")
    a = ap.parse_args(argv)
    m = load_manifest(a.manifest)
    return {"which": cmd_which, "base": cmd_base, "check": cmd_check, "protected": cmd_protected,
            "pbxproj-check": cmd_pbxproj_check}[a.cmd](m, a)


if __name__ == "__main__":
    sys.exit(main())

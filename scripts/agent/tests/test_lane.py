"""门禁脚本单测：python3 -m unittest discover -s scripts/agent/tests"""
from __future__ import annotations

import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout, redirect_stderr
from pathlib import Path

AGENT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(AGENT))
import lane as L  # noqa: E402
import xcode_judge as XJ  # noqa: E402

M = L.load_manifest()


def sh(cwd, *args):
    subprocess.run(args, cwd=cwd, check=True, capture_output=True, text=True)


class Repo:
    """临时仓库：origin/dev0923 用远端引用模拟。"""

    def __init__(self):
        self.dir = Path(tempfile.mkdtemp(prefix="lane-test-"))
        sh(self.dir, "git", "init", "-q", "-b", "dev0923")
        sh(self.dir, "git", "config", "user.email", "t@example.invalid")
        sh(self.dir, "git", "config", "user.name", "t")
        self.write("docs/rewrite/status.md", "# 看板\n")
        self.write("docs/rewrite/blueprint.md", "# 蓝图\n")
        self.write("core/a.rs", "fn a() {}\n")
        self.write("HSTracker/App.swift", "// app\n")
        self.write("Packages/RedDragonCore/x.swift", "// rd\n")
        self.commit("base")
        sh(self.dir, "git", "update-ref", "refs/remotes/origin/dev0923", "HEAD")

    def write(self, rel, text):
        p = self.dir / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")

    def commit(self, msg):
        sh(self.dir, "git", "add", "-A")
        sh(self.dir, "git", "commit", "-q", "-m", msg)

    def branch(self, name):
        sh(self.dir, "git", "checkout", "-q", "-b", name)

    def run(self, *argv):
        cwd = os.getcwd()
        os.chdir(self.dir)
        try:
            out, err = io.StringIO(), io.StringIO()
            with redirect_stdout(out), redirect_stderr(err):
                rc = L.main(list(argv))
            return rc, out.getvalue() + err.getvalue()
        finally:
            os.chdir(cwd)

    def close(self):
        shutil.rmtree(self.dir, ignore_errors=True)


class OwnershipTests(unittest.TestCase):
    def test_owner(self):
        self.assertEqual(L.owner_of(M, "core/hs-engine/src/lib.rs"), "rewrite")
        self.assertEqual(L.owner_of(M, "core/hs-red-dragon/src/lib.rs"), "red-dragon")
        self.assertEqual(L.owner_of(M, "Packages/RedDragonSim/tools/stage_b_daemon.py"), "red-dragon")
        self.assertEqual(L.owner_of(M, "HSTrackerTests/RedDragonFeedbackTests.swift"), "red-dragon")
        self.assertEqual(L.owner_of(M, "docs/research/red-dragon-training-plan.md"), "red-dragon")
        self.assertEqual(L.owner_of(M, "docs/rewrite/status.md"), "shared")
        self.assertEqual(L.owner_of(M, "docs/rewrite/blueprint.md"), "rewrite")
        self.assertEqual(L.owner_of(M, "scripts/agent/lane.py"), "infra")
        self.assertEqual(L.owner_of(M, ".github/pull_request_template.md"), "infra")
        self.assertEqual(L.owner_of(M, "HSTracker/Logging/Game.swift"), "neutral")

    def test_branch_lanes(self):
        self.assertEqual(L.lane_of_branch(M, "rewrite/t3-01"), "rewrite")
        self.assertEqual(L.lane_of_branch(M, "red-dragon/stage-b"), "red-dragon")
        self.assertEqual(L.lane_of_branch(M, "fix/flake"), "maint")
        self.assertEqual(L.lane_of_branch(M, "chore/agent-slim"), "infra")
        self.assertEqual(L.lane_of_branch(M, "dev0923"), L.PROTECTED)
        self.assertEqual(L.lane_of_branch(M, "claude/foo-123"), L.UNASSIGNED)

    def test_matrix(self):
        ok = lambda lane, f: L.may_edit(M, lane, f)[0]
        self.assertTrue(ok("rewrite", "core/x.rs"))
        self.assertTrue(ok("rewrite", "HSTracker/Game.swift"))
        self.assertFalse(ok("rewrite", "Packages/RedDragonCore/a.swift"))
        self.assertFalse(ok("rewrite", "scripts/agent/lane.py"))
        self.assertFalse(ok("rewrite", "AGENTS.md"))
        self.assertTrue(ok("red-dragon", "docs/red-dragon/status.md"))
        self.assertFalse(ok("red-dragon", "core/x.rs"))
        self.assertFalse(ok("red-dragon", "HSTracker/Game.swift"))
        self.assertFalse(ok("red-dragon", "docs/rewrite/status.md"))
        self.assertFalse(ok(L.PROTECTED, "HSTracker/Game.swift"))
        self.assertTrue(ok(L.UNASSIGNED, "HSTracker/Game.swift"))
        self.assertFalse(ok(L.UNASSIGNED, "core/x.rs"))
        self.assertFalse(ok("maint", "core/x.rs"))
        for lane in ("rewrite", "maint", "infra"):
            self.assertTrue(ok(lane, "docs/rewrite/status.md"))
        self.assertFalse(ok("maint", "docs/rewrite/constraints.md"))

    def test_protected_docs(self):
        for f in ("AGENTS.md", "docs/rewrite/blueprint.md", "docs/rewrite/constraints.md",
                  "docs/rewrite/stage3/README.md", "docs/red-dragon/acceptance.md", "scripts/agent/lanes.json"):
            self.assertTrue(L.is_protected_doc(M, f), f)
        for f in ("docs/rewrite/status.md", "docs/rewrite/stage3/T3-01.md", "core/a.rs"):
            self.assertFalse(L.is_protected_doc(M, f), f)


class CheckCommandTests(unittest.TestCase):
    def setUp(self):
        self.r = Repo()

    def tearDown(self):
        self.r.close()

    def test_rewrite_branch_ok_and_cross_lane_fails(self):
        self.r.branch("rewrite/t3-01")
        self.r.write("core/b.rs", "fn b() {}\n")
        rc, out = self.r.run("check")
        self.assertEqual(rc, 0, out)
        self.r.write("Packages/RedDragonCore/x.swift", "// changed\n")
        rc, out = self.r.run("check")
        self.assertEqual(rc, 1, out)
        self.assertIn("red-dragon", out)

    def test_ci_red_dragon_never_enters_integration(self):
        self.r.branch("red-dragon/stage-c")
        self.r.write("Packages/RedDragonCore/x.swift", "// changed\n")
        self.r.commit("rd")
        self.assertEqual(self.r.run("check", "--committed")[0], 0)
        rc, out = self.r.run("check", "--ci", "--branch", "red-dragon/stage-c")
        self.assertEqual(rc, 1, out)
        self.assertIn("不合入", out)

    def test_ci_one_lane_per_pr(self):
        self.r.branch("claude/thing-1")
        self.r.write("core/b.rs", "x\n")
        self.r.commit("c")
        self.assertEqual(self.r.run("check", "--ci", "--branch", "claude/thing-1")[0], 0)
        self.r.write("Packages/RedDragonCore/x.swift", "// changed\n")
        self.r.commit("c2")
        rc, out = self.r.run("check", "--ci", "--branch", "claude/thing-1")
        self.assertEqual(rc, 1, out)
        self.assertIn("只属于一条线", out)

    def test_ci_unassigned_neutral_is_maint(self):
        self.r.branch("claude/fix-flake")
        self.r.write("HSTracker/App.swift", "// fixed\n")
        self.r.write("docs/rewrite/status.md", "# 看板\n- b\n")
        self.r.commit("c")
        rc, out = self.r.run("check", "--ci", "--branch", "claude/fix-flake")
        self.assertEqual(rc, 0, out)

    def test_status_board_line_cap(self):
        self.r.branch("rewrite/t3-02")
        self.r.write("docs/rewrite/status.md", "# 看板\n" + "- x\n" * 80)
        rc, out = self.r.run("check")
        self.assertEqual(rc, 1, out)
        self.assertIn("行上限", out)

    def test_protected_docs_are_reported(self):
        self.r.branch("rewrite/t3-03")
        self.r.write("docs/rewrite/blueprint.md", "# 蓝图\n- 改了\n")
        self.r.commit("bp")
        rc, out = self.r.run("check")
        self.assertEqual(rc, 0, out)            # 不算越线
        self.assertIn("受保护文档", out)          # 但要标出来
        rc, out = self.r.run("protected")
        self.assertEqual(rc, 1, out)
        self.assertIn("docs/rewrite/blueprint.md", out)

    def test_doc_exempt_on_integration_branch(self):
        # 停在 dev0923：docs/ 文档（含用户自己改的受保护文档和 AGENTS.md）放行
        self.r.write("docs/rewrite/status.md", "# 看板\n- 改了\n")
        self.r.write("docs/rewrite/blueprint.md", "# 蓝图\n- 用户改的\n")
        self.r.write("docs/rewrite/stage3/T3-01.md", "# 新任务书\n")
        self.r.write("AGENTS.md", "# 规则\n")
        rc, out = self.r.run("check")
        self.assertEqual(rc, 0, out)
        self.assertIn("文档豁免", out)
        self.assertIn("受保护文档", out)
        # 看板超行只提醒
        self.r.write("docs/rewrite/status.md", "# 看板\n" + "- x\n" * 80)
        rc, out = self.r.run("check")
        self.assertEqual(rc, 0, out)
        self.assertIn("提醒", out)
        # 非文档、docs/archive/ 照拦
        self.r.write("docs/archive/old.md", "x\n")
        rc, out = self.r.run("check")
        self.assertEqual(rc, 1, out)
        self.r.close()
        self.r = Repo()
        self.r.write("core/a.rs", "fn a2() {}\n")
        rc, out = self.r.run("check")
        self.assertEqual(rc, 1, out)

    def test_doc_exempt_only_on_integration_branch(self):
        ok = lambda branch, f: L.may_edit(M, L.PROTECTED, f, branch)[0]
        self.assertTrue(ok("dev0923", "docs/rewrite/status.md"))
        self.assertTrue(ok("dev0923", "AGENTS.md"))
        self.assertFalse(ok("dev0923", "scripts/agent/lanes.json"))
        self.assertFalse(ok("dev0923", "docs/archive/x.md"))
        self.assertFalse(ok("dev0923", "HSTracker/Game.swift"))
        self.assertFalse(ok("master", "docs/rewrite/status.md"))
        self.assertFalse(ok("dev", "docs/rewrite/status.md"))

    def test_protected_clean(self):
        self.r.branch("rewrite/t3-04")
        self.r.write("core/b.rs", "x\n")
        self.r.commit("c")
        self.assertEqual(self.r.run("protected")[0], 0)


class PrBodyTests(unittest.TestCase):
    TEMPLATE = (AGENT.parents[1] / ".github" / "pull_request_template.md").read_text(encoding="utf-8")

    def test_template_itself_passes(self):
        self.assertEqual(L.pr_body_problems(self.TEMPLATE), [])

    def test_missing_section(self):
        probs = L.pr_body_problems("## 做了什么\nx\n## 验收\ny\n")
        self.assertTrue(any("偏离" in p for p in probs))
        self.assertTrue(any("要你定" in p for p in probs))

    def test_declared_deviation_blocks_self_merge(self):
        body = self.TEMPLATE.replace("## 偏离 spec / 约束", "## 偏离 spec / 约束\n- 快档预算放宽到 3.2 s", 1)
        self.assertTrue(any("只由用户合" in p for p in L.pr_body_problems(body)))
        self.assertEqual(L.pr_body_problems(self.TEMPLATE.replace("\n无\n", "\n- 无\n", 1)), [])


class XcodeJudgeTests(unittest.TestCase):
    OK_LOG = """Test Case '-[HSTrackerTests.OfficialBuildTests testHostAppIsRecognizedAsOfficial]' failed (0.010 seconds).
Executed 577 tests, with 1 failure (0 unexpected) in 916.3 (916.5) seconds
** TEST FAILED **
"""

    def judge(self, log, allowed=None):
        with redirect_stdout(io.StringIO()):
            return XJ.judge(log, set(M["xcode_test_allowed_failures"]) if allowed is None else allowed)

    def test_allowed_failure_passes(self):
        self.assertTrue(self.judge(self.OK_LOG)[0])

    def test_other_failure_fails(self):
        ok, reasons = self.judge(self.OK_LOG + "Test Case '-[HSTrackerTests.ZoneGroupsReplayTests testX]' failed (1.0 seconds).\n")
        self.assertFalse(ok)
        self.assertIn("ZoneGroupsReplayTests.testX", " ".join(reasons))

    def test_build_failure_or_no_summary_fails(self):
        self.assertFalse(self.judge("** BUILD FAILED **\n", set())[0])
        self.assertFalse(self.judge("nothing ran\n", set())[0])
        self.assertFalse(self.judge("Executed 577 tests, with 2 failures (0 unexpected) in 900 (900) seconds\n")[0])
        self.assertTrue(self.judge("Executed 3 tests, with 0 failures (0 unexpected) in 1 (1) seconds\n", set())[0])


class PbxprojTests(unittest.TestCase):
    PBX = """
\t\tAAAAAAAAAAAAAAAAAAAAAAA1 /* Good.swift in Sources */ = {isa = PBXBuildFile; fileRef = BBBBBBBBBBBBBBBBBBBBBBB1 /* Good.swift */; };
\t\tAAAAAAAAAAAAAAAAAAAAAAA2 /* NoPhase.swift in Sources */ = {isa = PBXBuildFile; fileRef = BBBBBBBBBBBBBBBBBBBBBBB2 /* NoPhase.swift */; };
\t\tBBBBBBBBBBBBBBBBBBBBBBB1 /* Good.swift */ = {isa = PBXFileReference; path = Good.swift; sourceTree = "<group>"; };
\t\tBBBBBBBBBBBBBBBBBBBBBBB2 /* NoPhase.swift */ = {isa = PBXFileReference; path = NoPhase.swift; sourceTree = "<group>"; };
\t\tBBBBBBBBBBBBBBBBBBBBBBB3 /* Old.swift */ = {isa = PBXFileReference; path = Old.swift; sourceTree = "<group>"; };
\t\t\t\tBBBBBBBBBBBBBBBBBBBBBBB1 /* Good.swift */,
\t\t\t\tBBBBBBBBBBBBBBBBBBBBBBB2 /* NoPhase.swift */,
\t\t\t\tAAAAAAAAAAAAAAAAAAAAAAA1 /* Good.swift in Sources */,
"""

    def test_each_line_kind_is_checked(self):
        import re
        miss = lambda n: [k for k, p in L._pbx_patterns(n) if not re.search(p, self.PBX, re.M)]
        self.assertEqual(miss("Good.swift"), [])
        self.assertEqual(miss("NoPhase.swift"), ["Sources"])

    def test_synchronized_group_is_skipped(self):
        r = Repo()
        cwd = os.getcwd()
        try:
            r.write("HSTracker/Cards/Pools/A.swift", "// a\n")
            r.write("HSTracker/Legacy/Old.swift", "// registered\n")
            r.commit("pools")
            os.chdir(r.dir)
            mb = L.git(["rev-parse", "HEAD"]).strip()
            self.assertTrue(L._in_synchronized_group("HSTracker/Cards/Pools/B.swift", {"Pools"}, self.PBX, mb))
            self.assertFalse(L._in_synchronized_group("HSTracker/Legacy/New.swift", {"Pools"}, self.PBX, mb))
        finally:
            os.chdir(cwd)
            r.close()


class ManifestTests(unittest.TestCase):
    def test_settings_json_only_denies(self):
        s = json.loads((AGENT.parents[1] / ".claude" / "settings.json").read_text(encoding="utf-8"))
        self.assertNotIn("hooks", s, "门禁不靠 Claude 专属 hook")
        self.assertNotIn("allow", s.get("permissions", {}), "项目级只加 deny，不放开任何命令")
        deny = s["permissions"]["deny"]
        for rule in ("Bash(gh pr merge*)", "Bash(cargo *)", "Bash(git push --force*)", "Bash(git reset --hard*)"):
            self.assertIn(rule, deny)

    def test_manifest_consistent(self):
        for name, lane in M["lanes"].items():
            for k in ("branches", "owns", "may_touch_neutral", "self_merge", "branch_from"):
                self.assertIn(k, lane, f"{name}.{k}")
        self.assertEqual([n for n, l in M["lanes"].items() if l["self_merge"]], ["rewrite"])
        for f, lanes in M["shared_files"].items():
            self.assertTrue(set(lanes) <= set(M["lanes"]), f)


if __name__ == "__main__":
    unittest.main()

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

STATUS_BASE = """# 看板

> **更新日期**：2026-12-13 ｜ x

## 当前阶段
- 阶段 2

## 已拍板
- a

## 等你拍板的问题
- 品牌
"""

RD_SECTION = """## 独立子任务：红龙专精模型（不属于重写阶段）
- 状态 1

"""


def sh(cwd, *args):
    subprocess.run(args, cwd=cwd, check=True, capture_output=True, text=True)


class Repo:
    """临时仓库：origin/dev0923 用本地分支 + 远端引用模拟。"""

    def __init__(self):
        self.dir = Path(tempfile.mkdtemp(prefix="lane-test-"))
        sh(self.dir, "git", "init", "-q", "-b", "dev0923")
        sh(self.dir, "git", "config", "user.email", "t@example.invalid")
        sh(self.dir, "git", "config", "user.name", "t")
        self.write("docs/rewrite/status.md", STATUS_BASE)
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

    def check(self, *extra):
        cwd = os.getcwd()
        os.chdir(self.dir)
        try:
            out, err = io.StringIO(), io.StringIO()
            with redirect_stdout(out), redirect_stderr(err):
                rc = L.main(["check", *extra])
            return rc, out.getvalue() + err.getvalue()
        finally:
            os.chdir(cwd)

    def close(self):
        shutil.rmtree(self.dir, ignore_errors=True)


class OwnershipTests(unittest.TestCase):
    def test_owner(self):
        self.assertEqual(L.owner_of(M, "core/hs-engine/src/lib.rs"), "rewrite")
        self.assertEqual(L.owner_of(M, "core/hs-red-dragon/src/lib.rs"), "red-dragon")
        self.assertEqual(L.owner_of(M, ".agents/skills/delivery-loop/SKILL.md"), "infra")
        self.assertEqual(L.owner_of(M, "Packages/RedDragonSim/tools/stage_b_daemon.py"), "red-dragon")
        self.assertEqual(L.owner_of(M, "HSTrackerTests/RedDragonFeedbackTests.swift"), "red-dragon")
        self.assertEqual(L.owner_of(M, "HSTrackerTests/Fixtures/RedDragon/a.log"), "red-dragon")
        self.assertEqual(L.owner_of(M, "docs/research/red-dragon-training-plan.md"), "red-dragon")
        self.assertEqual(L.owner_of(M, "docs/rewrite/status.md"), "shared")
        self.assertEqual(L.owner_of(M, "docs/rewrite/blueprint.md"), "rewrite")
        self.assertEqual(L.owner_of(M, "scripts/agent/lane.py"), "infra")
        self.assertEqual(L.owner_of(M, "HSTracker/Logging/Game.swift"), "neutral")
        self.assertEqual(L.owner_of(M, "./core/x"), "rewrite")

    def test_branch_lanes(self):
        self.assertEqual(L.lane_from_branch_name(M, "rewrite/t3-01"), "rewrite")
        self.assertEqual(L.lane_from_branch_name(M, "red-dragon/stage-b"), "red-dragon")
        self.assertEqual(L.lane_from_branch_name(M, "dev0923"), L.PROTECTED)
        self.assertEqual(L.lane_from_branch_name(M, "chore/agent-env"), "infra")
        self.assertIsNone(L.lane_from_branch_name(M, "claude/foo-123"))

    def test_matrix(self):
        self.assertTrue(L.lane_may_edit(M, "rewrite", "core/x.rs")[0])
        self.assertTrue(L.lane_may_edit(M, "rewrite", "HSTracker/Game.swift")[0])
        self.assertFalse(L.lane_may_edit(M, "rewrite", "Packages/RedDragonCore/a.swift")[0])
        self.assertFalse(L.lane_may_edit(M, "rewrite", "scripts/agent/lane.py")[0])
        self.assertTrue(L.lane_may_edit(M, "red-dragon", "docs/red-dragon/status.md")[0])
        self.assertFalse(L.lane_may_edit(M, "red-dragon", "core/x.rs")[0])
        self.assertFalse(L.lane_may_edit(M, "red-dragon", "HSTracker/Game.swift")[0])
        self.assertFalse(L.lane_may_edit(M, "red-dragon", "docs/rewrite/status.md")[0])
        self.assertFalse(L.lane_may_edit(M, L.PROTECTED, "HSTracker/Game.swift")[0])
        self.assertTrue(L.lane_may_edit(M, L.UNASSIGNED, "HSTracker/Game.swift")[0])
        self.assertFalse(L.lane_may_edit(M, L.UNASSIGNED, "core/x.rs")[0])
        self.assertFalse(L.lane_may_edit(M, "maint", "core/x.rs")[0])


class SharedFileTests(unittest.TestCase):
    F = "docs/rewrite/status.md"

    def test_red_dragon_does_not_write_the_board(self):
        # 12-18 拍板：红龙只写 docs/red-dragon/，共用看板归重写 / 维护 / 门禁
        after = STATUS_BASE.replace("## 等你拍板的问题", RD_SECTION + "## 等你拍板的问题")
        self.assertTrue(L.check_shared_file(M, self.F, "red-dragon", STATUS_BASE, after))
        self.assertFalse(L.lane_may_edit(M, "red-dragon", self.F)[0])

    def test_rewrite_maint_infra_may_edit_anything(self):
        for lane in ("rewrite", "maint", "infra"):
            self.assertEqual(L.check_shared_file(M, self.F, lane, STATUS_BASE,
                                                 STATUS_BASE.replace("12-13", "12-18")), [])
            self.assertTrue(L.lane_may_edit(M, lane, self.F)[0])

    def test_unassigned_may_not_touch(self):
        self.assertTrue(L.check_shared_file(M, self.F, L.UNASSIGNED, STATUS_BASE, STATUS_BASE + "- x\n"))

    def test_constraints_only_rewrite_and_infra(self):
        c = "docs/rewrite/constraints.md"
        self.assertEqual(L.owner_of(M, c), "shared")
        for lane in ("rewrite", "infra"):
            self.assertTrue(L.lane_may_edit(M, lane, c)[0])
        for lane in ("maint", "red-dragon"):
            self.assertFalse(L.lane_may_edit(M, lane, c)[0])


class CheckCommandTests(unittest.TestCase):
    def setUp(self):
        self.r = Repo()

    def tearDown(self):
        self.r.close()

    def test_rewrite_branch_ok_and_cross_lane_fails(self):
        self.r.branch("rewrite/t3-01")
        self.r.write("core/b.rs", "fn b() {}\n")
        rc, out = self.r.check()
        self.assertEqual(rc, 0, out)
        self.r.write("Packages/RedDragonCore/x.swift", "// changed\n")
        rc, out = self.r.check()
        self.assertEqual(rc, 1, out)
        self.assertIn("red-dragon", out)

    def test_committed_and_ci_view(self):
        self.r.branch("red-dragon/stage-c")
        self.r.write("Packages/RedDragonCore/x.swift", "// changed\n")
        self.r.commit("rd")
        rc, out = self.r.check("--committed")
        self.assertEqual(rc, 0, out)
        rc, out = self.r.check("--ci", "--branch", "red-dragon/stage-c")
        self.assertEqual(rc, 1, out)
        self.assertIn("不合入", out)

    def test_ci_infers_lane_for_unassigned_branch(self):
        self.r.branch("claude/thing-1")
        self.r.write("core/b.rs", "x\n")
        self.r.commit("c")
        rc, out = self.r.check("--ci", "--branch", "claude/thing-1")
        self.assertEqual(rc, 0, out)
        self.r.write("Packages/RedDragonCore/x.swift", "// changed\n")
        self.r.commit("c2")
        rc, out = self.r.check("--ci", "--branch", "claude/thing-1")
        self.assertEqual(rc, 1, out)
        self.assertIn("只属于一条线", out)

    def test_ci_unassigned_neutral_is_maint(self):
        self.r.branch("claude/fix-flake")
        self.r.write("HSTracker/App.swift", "// fixed\n")
        self.r.write("docs/rewrite/status.md", STATUS_BASE.replace("- a", "- a\n- b"))
        self.r.commit("c")
        rc, out = self.r.check("--ci", "--branch", "claude/fix-flake")
        self.assertEqual(rc, 0, out)

    def test_declare(self):
        self.r.branch("claude/t3-02")
        cwd = os.getcwd()
        os.chdir(self.r.dir)
        try:
            with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
                self.assertEqual(L.main(["declare", "infra"]), 1)
                self.assertEqual(L.main(["declare", "rewrite"]), 0)
                self.assertEqual(L.main(["declare", "red-dragon"]), 1)
            self.assertEqual(L.resolve_lane(M, "claude/t3-02")[0], "rewrite")
        finally:
            os.chdir(cwd)

    def test_guard_uses_file_worktree_branch(self):
        self.r.branch("red-dragon/x")
        probs = L.guard_paths(M, [str(self.r.dir / "core/new.rs")])
        self.assertTrue(probs)
        self.assertEqual(L.guard_paths(M, [str(self.r.dir / "docs/red-dragon/new.md")]), [])
        self.assertEqual(L.guard_paths(M, ["/private/tmp/somewhere/else.txt"]), [])


class BashGuardTests(unittest.TestCase):
    def blocked(self, cmd, lane="rewrite"):
        return L.bash_problems(M, cmd, lane)

    def test_rust(self):
        self.assertTrue(self.blocked("cargo --version"))
        self.assertTrue(self.blocked("cd core && cargo test"))
        self.assertTrue(self.blocked("env RUSTUP_HOME=/x rustup show"))
        self.assertFalse(self.blocked("scripts/build-rust.sh test"))
        self.assertFalse(self.blocked("git commit -m 'run cargo test; rm -rf x'"))

    def test_rm(self):
        self.assertTrue(self.blocked("rm -rf build"))
        self.assertTrue(self.blocked("rm -rf /Volumes/GM7/hstracker-corpus/oracle"))
        self.assertFalse(self.blocked("rm -rf /private/tmp/claude-501/x"))
        self.assertFalse(self.blocked("rm notes.txt"))
        self.assertTrue(self.blocked("ls\nrm -fr core/target"))

    def test_git(self):
        self.assertTrue(self.blocked("git merge red-dragon/stage-b"))
        self.assertFalse(self.blocked("git merge origin/dev0923", lane="red-dragon"))
        self.assertTrue(self.blocked("git push origin dev0923"))
        self.assertTrue(self.blocked("git push origin HEAD:dev0923"))
        self.assertTrue(self.blocked("git push --force origin rewrite/x"))
        self.assertTrue(self.blocked("git push upstream master"))
        self.assertFalse(self.blocked("git push -u origin rewrite/t3-01"))
        self.assertTrue(self.blocked("git push -u origin red-dragon/x", lane="red-dragon"))

    def test_gh_and_daemon(self):
        self.assertTrue(self.blocked("gh pr merge 30 --merge"))
        self.assertFalse(self.blocked("scripts/agent/merge-gate.sh 30"))
        self.assertTrue(self.blocked(
            "env PYTHONDONTWRITEBYTECODE=1 /Volumes/GM7/ruru-ml/.venv/bin/python -B "
            "Packages/RedDragonSim/tools/stage_b_daemon.py --root /x --reset-fails", lane="red-dragon"))

    def test_heredoc_and_lookups(self):
        self.assertFalse(self.blocked("git commit -F- <<'EOF'\nfix: cargo\nrm -rf core\nEOF\n"))
        self.assertTrue(self.blocked("cat <<EOF > x\nhi\nEOF\ncargo build"))
        self.assertFalse(self.blocked("command -v cargo"))
        self.assertTrue(self.blocked("command cargo build"))

    def test_gate_state(self):
        self.assertTrue(self.blocked("echo x > .git/agent/stop-ok"))
        self.assertTrue(self.blocked("cat a > .git/agent/evidence/x.json"))
        self.assertFalse(self.blocked("cat .git/agent/evidence/x.json"))
        self.assertFalse(self.blocked("scripts/agent/verify.sh"))
        self.assertTrue(L.guard_paths(M, ["/Users/x/repo/.git/agent/evidence/abc.json"]))
        self.assertTrue(L.guard_paths(M, ["/Users/x/repo/.git/worktrees/w/agent/stop-ok"]))

    def test_follows_cd_and_git_C(self):
        lane_of = lambda d: "red-dragon" if d.startswith("/rd") else "rewrite"
        self.assertTrue(L.bash_problems(M, "cd /rd && git push origin x", "rewrite", cwd="/rw", lane_of=lane_of))
        self.assertTrue(L.bash_problems(M, "git -C /rd push origin x", "rewrite", cwd="/rw", lane_of=lane_of))
        self.assertFalse(L.bash_problems(M, "cd /rw && git push -u origin rewrite/x", "red-dragon", cwd="/rd",
                                         lane_of=lane_of))
        self.assertTrue(L.bash_problems(M, "cd ../rw && git merge red-dragon/b", "red-dragon", cwd="/rd",
                                        lane_of=lane_of))

    def test_swift_and_xcode(self):
        self.assertTrue(self.blocked("swift test --package-path Packages/RedDragonSim", lane="red-dragon"))
        self.assertFalse(self.blocked("TMPDIR=/x swift test -j 4 --package-path P --scratch-path /Volumes/GM7/s"))
        self.assertTrue(self.blocked(
            "swift build --package-path Packages/RedDragonSim --scratch-path "
            "/Volumes/GM7/hstracker-corpus/red-dragon-sim/tmp/swift-build-stage-b -c release", lane="red-dragon"))
        self.assertTrue(self.blocked("xcodebuild -downloadPlatform iOS"))
        self.assertFalse(self.blocked("xcodebuild -project HSTracker.xcodeproj -scheme HSTracker test"))


class XcodeJudgeTests(unittest.TestCase):
    OK_LOG = """Test Case '-[HSTrackerTests.OfficialBuildTests testHostAppIsRecognizedAsOfficial]' failed (0.010 seconds).
Executed 577 tests, with 1 failure (0 unexpected) in 916.3 (916.5) seconds
** TEST FAILED **
"""

    def test_allowed_failure_passes(self):
        with redirect_stdout(io.StringIO()):
            ok, _ = XJ.judge(self.OK_LOG, set(M["xcode_test_allowed_failures"]))
        self.assertTrue(ok)

    def test_other_failure_fails(self):
        log = self.OK_LOG + "Test Case '-[HSTrackerTests.ZoneGroupsReplayTests testX]' failed (1.0 seconds).\n"
        with redirect_stdout(io.StringIO()):
            ok, reasons = XJ.judge(log, set(M["xcode_test_allowed_failures"]))
        self.assertFalse(ok)
        self.assertIn("ZoneGroupsReplayTests.testX", " ".join(reasons))

    def test_build_failure_or_no_summary_fails(self):
        with redirect_stdout(io.StringIO()):
            self.assertFalse(XJ.judge("** BUILD FAILED **\n", set())[0])
            self.assertFalse(XJ.judge("nothing ran\n", set())[0])

    def test_unrecognized_failures_fail(self):
        log = "Executed 577 tests, with 2 failures (0 unexpected) in 900 (900) seconds\n"
        with redirect_stdout(io.StringIO()):
            self.assertFalse(XJ.judge(log, set(M["xcode_test_allowed_failures"]))[0])
            self.assertTrue(XJ.judge("Executed 3 tests, with 0 failures (0 unexpected) in 1 (1) seconds\n", set())[0])


class PbxprojTests(unittest.TestCase):
    PBX = """
/* Begin PBXBuildFile section */
\t\tAAAAAAAAAAAAAAAAAAAAAAA1 /* Good.swift in Sources */ = {isa = PBXBuildFile; fileRef = BBBBBBBBBBBBBBBBBBBBBBB1 /* Good.swift */; };
\t\tAAAAAAAAAAAAAAAAAAAAAAA2 /* NoPhase.swift in Sources */ = {isa = PBXBuildFile; fileRef = BBBBBBBBBBBBBBBBBBBBBBB2 /* NoPhase.swift */; };
\t\tBBBBBBBBBBBBBBBBBBBBBBB1 /* Good.swift */ = {isa = PBXFileReference; path = Good.swift; sourceTree = "<group>"; };
\t\tBBBBBBBBBBBBBBBBBBBBBBB2 /* NoPhase.swift */ = {isa = PBXFileReference; path = NoPhase.swift; sourceTree = "<group>"; };
\t\tBBBBBBBBBBBBBBBBBBBBBBB3 /* Old.swift */ = {isa = PBXFileReference; path = Old.swift; sourceTree = "<group>"; };
\t\tCCCCCCCCCCCCCCCCCCCCCCC1 /* Pools */ = {isa = PBXFileSystemSynchronizedRootGroup; explicitFileTypes = {}; explicitFolders = (); path = Pools; sourceTree = "<group>"; };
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
        try:
            r.write("HSTracker/Cards/Pools/A.swift", "// a\n")
            r.write("HSTracker/Legacy/Old.swift", "// registered\n")
            r.commit("pools")
            mb = L.merge_base("HEAD", cwd=r.dir)
            sync = {"Pools"}
            self.assertTrue(L._in_synchronized_group("HSTracker/Cards/Pools/B.swift", sync, self.PBX, mb, r.dir))
            self.assertFalse(L._in_synchronized_group("HSTracker/Legacy/New.swift", sync, self.PBX, mb, r.dir))
        finally:
            r.close()


class RebaseBranchTests(unittest.TestCase):
    def test_branch_name_survives_rebase(self):
        r = Repo()
        try:
            r.branch("rewrite/t3-09")
            r.write("core/a.rs", "fn a() { 1 }\n")
            r.commit("one")
            sh(r.dir, "git", "checkout", "-q", "dev0923")
            r.write("core/a.rs", "fn a() { 2 }\n")
            r.commit("conflict")
            sh(r.dir, "git", "checkout", "-q", "rewrite/t3-09")
            subprocess.run(["git", "rebase", "dev0923"], cwd=r.dir, capture_output=True)
            self.assertEqual(L.current_branch(r.dir), "rewrite/t3-09")
            subprocess.run(["git", "rebase", "--abort"], cwd=r.dir, capture_output=True)
        finally:
            r.close()


class ManifestTests(unittest.TestCase):
    def test_settings_json_is_valid_and_has_hooks(self):
        p = AGENT.parents[1] / ".claude" / "settings.json"
        if not p.exists():
            self.skipTest("settings.json 还没写")
        s = json.loads(p.read_text(encoding="utf-8"))
        for ev in ("SessionStart", "UserPromptSubmit", "PreToolUse", "Stop"):
            self.assertIn(ev, s["hooks"])
        stop = s["hooks"]["Stop"][0]["hooks"][0]
        self.assertGreaterEqual(stop.get("timeout", 0), 600, "Stop hook 内部给 check.sh 540 s，hook 超时要更长")
        matchers = {h.get("matcher") for h in s["hooks"]["PreToolUse"]}
        self.assertIn("Bash", matchers)
        self.assertIn("Edit|Write|NotebookEdit", matchers)
        for entry in [h for evs in s["hooks"].values() for g in evs for h in g["hooks"]]:
            script = entry["command"].split("/.claude/hooks/")[-1]
            self.assertTrue((AGENT.parents[1] / ".claude" / "hooks" / script).exists(), script)
        deny = s["permissions"]["deny"]
        for rule in ("Bash(gh pr merge*)", "Edit(/scripts/agent/**)", "Edit(/.claude/settings.json)",
                     "Edit(/.claude/hooks/**)", "Bash(cargo *)"):
            self.assertIn(rule, deny)
        self.assertNotIn("allow", s.get("permissions", {}), "门禁只加 deny，不在项目级放开任何命令")


if __name__ == "__main__":
    unittest.main()

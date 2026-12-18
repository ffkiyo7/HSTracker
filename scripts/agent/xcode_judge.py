#!/usr/bin/env python3
"""按日志判 Xcode test：只许挂 lanes.json 里 xcode_test_allowed_failures 列的项。

用法：xcode_judge.py <xcodebuild test 日志> <lanes.json>
退出码：0 通过；1 不通过（打印原因）。
"""
from __future__ import annotations

import json
import re
import sys

XCTEST_FAIL = re.compile(r"Test Case '-\[(?:[\w.]+\.)?(\w+) (\w+)\]' failed")
EXECUTED = re.compile(r"Executed (\d+) tests?, with (\d+) failures? \((\d+) unexpected\)")
SWIFT_TESTING_FAIL = re.compile(r"✘ Test (.+?) (?:failed|recorded an issue)")
BAD_MARKERS = [
    "** BUILD FAILED **",
    "** TEST BUILD FAILED **",
    "Restarting after unexpected exit, crash, or test timeout",
    "The test runner exited with code",
    "Early unexpected exit",
]


def judge(text: str, allowed: set[str]) -> tuple[bool, list[str]]:
    reasons = []
    for mk in BAD_MARKERS:
        if mk in text:
            reasons.append(f"日志里有「{mk}」")
    executed = [tuple(map(int, g)) for g in EXECUTED.findall(text)]
    if not executed:
        reasons.append("日志里没有「Executed N tests」汇总（测试没跑完或没跑起来）")
    failing = sorted({f"{c}.{m}" for c, m in XCTEST_FAIL.findall(text)})
    unexpected = [f for f in failing if f not in allowed]
    if unexpected:
        reasons.append("不在允许清单里的失败：" + "、".join(unexpected[:20]))
    st = sorted(set(SWIFT_TESTING_FAIL.findall(text)))
    if st:
        reasons.append("Swift Testing 失败：" + "、".join(st[:10]))
    total = max((e[0] for e in executed), default=0)
    if executed:
        # 最大的那条汇总是整次运行。汇总里的失败数按断言计（一项测试可以挂好几条），没法和失败测试数逐一对上；
        # 但汇总说有失败、却一条「Test Case … failed」都没认出来，说明日志格式变了，按不通过算
        failures_total = max(executed, key=lambda e: e[0])[1]
        if failures_total > 0 and not failing:
            reasons.append(f"汇总里有 {failures_total} 处失败，但没认出是哪些测试：日志格式可能变了，按不通过算")
    print(f"Xcode test：执行 {total} 项；失败 {len(failing)} 项"
          + (f"（{'、'.join(failing)}）" if failing else "")
          + f"；允许清单 {sorted(allowed)}")
    return (not reasons), reasons


def main() -> int:
    log, manifest = sys.argv[1], sys.argv[2]
    with open(log, encoding="utf-8", errors="replace") as f:
        text = f.read()
    allowed = set(json.load(open(manifest, encoding="utf-8")).get("xcode_test_allowed_failures", []))
    ok, reasons = judge(text, allowed)
    for r in reasons:
        print(f"  - {r}")
    print("Xcode test 判定：" + ("通过" if ok else "不通过"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())

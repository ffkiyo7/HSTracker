#!/usr/bin/env python3
"""hs-log 行过滤与时间轴的独立 Python 基准（T2-03 验收第 3、5 条）。

不读任何 Rust 代码，只按旧版 Swift 规则重新实现一遍：
  - 切行与时间轴：HSTrackerTests/GoldenOracleExportTests.swift:60-108（OracleTimeline.read / merge）；
  - 时钟：HSTracker/Logging/LogLine.swift 的 offlineTime；
  - 过滤：HSTracker/Logging/LogReaderManager.swift:99-109 与 LogReaderInfo.matches。

输出：每条保留行一行，制表符分隔 `文件名 行号 天数 秒 小数`。
  - 会话目录：先输出 Power.log 与 LoadingScreen.log 的归并结果（等时 Power 在前），再输出
    Decks.log（前缀 `I `，不过滤）、GameNetLogger.log（前缀 `I `，只认 GameMgr.ChangeFindGameState()，
    新版自定规则）。
  - fixture：只有 Power.log 一个文件（无会话开始时刻）。

用法：
  filter_baseline.py session <会话目录>
  filter_baseline.py fixture <Power.log 路径>
  filter_baseline.py digest <仓库根>      # 15 份 fixture 的摘要：名字 行数 sha256（入库到 tests/data/）
"""

import hashlib
import json
import os
import re
import sys

POWER_STARTS = ("PowerTaskList.DebugPrintPower", "GameState.", "PowerProcessor.EndCurrentTaskList")
POWER_CONTAINS = ("Begin Spectating", "Start Spectator", "End Spectator")
LOADING_STARTS = (
    "LoadingScreen.OnSceneLoaded",
    "Gameplay",
    "LoadingScreen.OnScenePreUnload",
    "MulliganManager.HandleGameStart",
)
GAME_NET_STARTS = ("GameMgr.ChangeFindGameState()",)

SWIFT_INT = re.compile(r"[+-]?[0-9]+\Z", re.ASCII)


def swift_int(s):
    """Swift `Int(String)`：可选正负号 + ASCII 数字，整串匹配，64 位范围。"""
    if not SWIFT_INT.match(s):
        return None
    v = int(s)
    if v < -(2 ** 63) or v > 2 ** 63 - 1:
        return None
    return v


def offline_time(text):
    """返回 (秒, 小数)；时钟不合法返回 (0, 0)（旧版回退到 base date）。"""
    tc = text.split(".")
    fields = tc[0].split(":")
    if len(fields) != 3 or any(len(f) != 2 for f in fields):
        return 0, 0
    vals = [swift_int(f) for f in fields]
    if any(v is None for v in vals):
        return 0, 0
    h, m, s = vals
    if not (0 <= h < 24 and 0 <= m < 60 and 0 <= s < 60):
        return 0, 0
    frac = 0
    if len(tc) > 1:
        v = swift_int(tc[1])
        if v is not None:
            frac = v
    return h * 3600 + m * 60 + s, frac


def read(path, name, prefix, keep, session_start):
    """OracleTimeline.read：返回 [(文件名, 行号, 天数, 秒, 小数)]。"""
    with open(path, "rb") as f:
        data = f.read()
    out = []
    day = 0
    previous = None
    for line_no, raw in enumerate(data.split(b"\n"), start=1):
        if raw.endswith(b"\r"):
            raw = raw[:-1]
        text = raw.decode("utf-8", errors="replace")
        if not text or not text.startswith(prefix) or len(text) <= 20:
            continue
        comps = text.split(" ")
        if len(comps) < 3:
            content, secs, frac = "", 0, 0
        else:
            content = " ".join(comps[2:])
            secs, frac = offline_time(comps[1])
        if keep is not None and not keep(content):
            continue
        if previous is not None:
            if secs < previous - 12 * 3600:
                day += 1
        elif session_start is not None and secs < session_start:
            day += 1
        previous = secs
        out.append((name, line_no, day, secs, frac))
    return out


def keep_power(c):
    return c.startswith(POWER_STARTS) or any(x in c for x in POWER_CONTAINS)


def keep_loading(c):
    return c.startswith(LOADING_STARTS)


def keep_game_net(c):
    return c.startswith(GAME_NET_STARTS)


def merge(power, loading):
    """OracleTimeline.merge：各自保持原序，`!(loading.time < power.time)` 时取 Power。"""
    out = []
    i = j = 0
    while i < len(power) or j < len(loading):
        if j >= len(loading) or (i < len(power) and not (loading[j][2:] < power[i][2:])):
            out.append(power[i])
            i += 1
        else:
            out.append(loading[j])
            j += 1
    return out


def session_start(dir_name):
    parts = [swift_int(p) for p in dir_name.split("_")]
    parts = [p for p in parts if p is not None]
    if len(parts) != 6:
        return None
    return parts[3] * 3600 + parts[4] * 60 + parts[5]


def session_lines(directory):
    start = session_start(os.path.basename(os.path.normpath(directory)))

    def file(name, prefix, keep):
        path = os.path.join(directory, name)
        if not os.path.isfile(path):
            return []
        return read(path, name, prefix, keep, start)

    power = file("Power.log", "D ", keep_power)
    loading = file("LoadingScreen.log", "D ", keep_loading)
    decks = file("Decks.log", "I ", None)
    game_net = file("GameNetLogger.log", "I ", keep_game_net)
    return merge(power, loading) + decks + game_net


def fixture_lines(path):
    return read(path, "Power.log", "D ", keep_power, None)


def fmt(rows):
    return "".join("%s\t%d\t%d\t%d\t%d\n" % r for r in rows)


def digest(repo):
    with open(os.path.join(repo, "HSTrackerTests/Fixtures/oracle-inputs.json"), encoding="utf-8") as f:
        inputs = json.load(f)
    out = []
    for fx in inputs["fixtures"]:
        rows = fixture_lines(os.path.join(repo, fx["power"]))
        sha = hashlib.sha256(fmt(rows).encode("ascii")).hexdigest()
        out.append("%s\t%d\t%s\n" % (fx["name"], len(rows), sha))
    return "".join(out)


def main(argv):
    if len(argv) != 3 or argv[1] not in ("session", "fixture", "digest"):
        sys.stderr.write(__doc__)
        return 2
    mode, arg = argv[1], argv[2]
    if mode == "session":
        sys.stdout.write(fmt(session_lines(arg)))
    elif mode == "fixture":
        sys.stdout.write(fmt(fixture_lines(arg)))
    else:
        sys.stdout.write(digest(arg))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

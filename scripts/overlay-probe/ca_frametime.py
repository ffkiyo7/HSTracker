#!/usr/bin/env python3
"""Record Hearthstone frame times via macOS CoreAnimation DrawableLifetime signposts.

Works natively on macOS 27.3 Beta (where MTL_HUD_HIDDEN=1 no longer emits
com.apple.metal.hud DrawablePresent signposts), with zero HUD overhead and
Apple Silicon 24 MHz (41.67 ns) mach_absolute_time precision.

Usage:
  python3 ca_frametime.py record <label> [--duration <seconds>]
  python3 ca_frametime.py summary <dir> [<dir> ...]
"""
import json
import os
import re
import signal
import statistics
import subprocess
import sys
import time
from datetime import datetime

FRAMES_BASE = os.path.expanduser("~/Desktop/dev/HSTracker-perf-builds/frames")
PROCESS = os.environ.get("FRAMETIME_PROCESS", "Hearthstone")
PAUSE_MS = 2000.0
# Apple Silicon mach_timebase_info is 125/3 ns per tick (24 MHz).
TICK_TO_MS = 125.0 / 3.0 / 1e6

RE_END_TIME = re.compile(r"end_time#_##_#(\d+)##__##")
RE_BEGIN_TIME = re.compile(r"begin_time#_##_#(\d+)##__##")
RE_PRESENT = re.compile(r"timePresentCalled=(\d+)")


def parse_drawable_lifetime(path):
    """Return sorted list of (wall_epoch, end_tick) from DrawableLifetime signposts."""
    queues = {}
    with open(path, errors="replace") as f:
        for raw in f:
            if not raw.startswith("{"):
                continue
            try:
                entry = json.loads(raw)
            except ValueError:
                continue
            if entry.get("signpostName") != "DrawableLifetime":
                continue
            msg = entry.get("eventMessage", "")
            m = RE_END_TIME.search(msg)
            if not m:
                continue
            end_tick = int(m.group(1))
            ts = datetime.strptime(entry["timestamp"], "%Y-%m-%d %H:%M:%S.%f%z").timestamp()
            spid = entry.get("signpostID", 0)
            queues.setdefault(spid, {})[end_tick] = ts
    if not queues:
        return []
    main_q = max(queues.values(), key=len)
    ordered = sorted(main_q.items())  # [(end_tick, ts), ...]
    return [(b_ts, (b_tick - a_tick) * TICK_TO_MS)
            for (a_tick, _), (b_tick, b_ts) in zip(ordered, ordered[1:])
            if b_tick > a_tick]


def low(intervals, share):
    worst = sorted(intervals, reverse=True)[: max(1, int(len(intervals) * share))]
    return 1000.0 / statistics.mean(worst)


def stats(intervals):
    total = sum(intervals)
    budget = statistics.median(intervals)
    missed = sum(i > 1.5 * budget for i in intervals)
    s = sorted(intervals)
    return {
        "missed_refresh_pct": round(missed / len(intervals) * 100, 1),
        "missed_per_s": round(missed / total * 1000, 1),
        "frames": len(intervals),
        "seconds": round(total / 1000, 1),
        "avg_fps": round(len(intervals) / total * 1000, 1),
        "low_1pct_fps": round(low(intervals, 0.01), 1),
        "low_0_1pct_fps": round(low(intervals, 0.001), 1),
        "median_ms": round(budget, 2),
        "p99_ms": round(s[int(len(s) * 0.99) - 1], 2),
        "over_50ms": sum(i > 50 for i in intervals),
        "over_100ms": sum(i > 100 for i in intervals),
        "over_200ms": sum(i > 200 for i in intervals),
    }


def summary(dirs):
    rows = []
    for d in dirs:
        ca_log = os.path.join(d, "ca-drawable.ndjson")
        if not os.path.exists(ca_log):
            print(f"{d}: no ca-drawable.ndjson found")
            continue
        frames = parse_drawable_lifetime(ca_log)
        intervals, minutes, pauses = [], {}, 0
        for stamp, ms in frames:
            if ms > PAUSE_MS:
                pauses += 1
                continue
            intervals.append(ms)
            minutes.setdefault(datetime.fromtimestamp(stamp).strftime("%H:%M"), []).append(ms)
        if len(intervals) < 100:
            print(f"{d}: only {len(intervals)} frame intervals, nothing to summarise")
            continue
        result = {
            "source": "com.apple.coreanimation:CAMetalLayer.Stalls/DrawableLifetime",
            "overall": stats(intervals),
            "pauses_over_2s": pauses,
            "per_minute": {m: stats(v) for m, v in minutes.items() if len(v) >= 100},
        }
        with open(os.path.join(d, "summary.json"), "w") as f:
            json.dump(result, f, indent=1)
        o = result["overall"]
        rows.append((os.path.basename(d), o))
        print(f"\n{os.path.basename(d)}: {o['seconds']} s ({o['frames']} frames)")
        print(f"  avg {o['avg_fps']} fps | 1% low {o['low_1pct_fps']} | 0.1% low {o['low_0_1pct_fps']} "
              f"| median {o['median_ms']} ms | p99 {o['p99_ms']} ms | >50ms {o['over_50ms']} | >100ms {o['over_100ms']} | >200ms {o['over_200ms']}")
        print(f"  missed refresh {o['missed_refresh_pct']}% of frames, {o['missed_per_s']}/s")
    if len(rows) > 1:
        print("\n=== COMPARISON ===")
        print(f"{'Run':34s} {'Sec':>5s} {'Avg':>6s} {'1%Low':>6s} {'0.1%L':>6s} {'Med':>6s} {'P99':>6s} {'>50':>4s} {'>100':>4s} {'Miss%':>6s}")
        for name, o in rows:
            print(f"{name:34s} {o['seconds']:5.1f} {o['avg_fps']:6.1f} {o['low_1pct_fps']:6.1f} "
                  f"{o['low_0_1pct_fps']:6.1f} {o['median_ms']:6.2f} {o['p99_ms']:6.2f} "
                  f"{o['over_50ms']:4d} {o['over_100ms']:4d} {o['missed_refresh_pct']:5.1f}%")


def record(label, duration=None):
    outdir = os.path.join(FRAMES_BASE, f"{label}-{datetime.now():%Y%m%d-%H%M%S}")
    os.makedirs(outdir, exist_ok=True)
    signal.signal(signal.SIGINT, signal.default_int_handler)
    path = os.path.join(outdir, "ca-drawable.ndjson")
    predicate = f'process == "{PROCESS}" AND subsystem == "com.apple.coreanimation" AND category == "CAMetalLayer.Stalls"'
    outf = open(path, "w")
    proc = subprocess.Popen(
        ["/usr/bin/log", "stream", "--signpost", "--style", "ndjson", "--predicate", predicate],
        stdout=outf,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    print(f"Recording into {outdir}", flush=True)
    if duration:
        print(f"Auto-stop in {duration:.0f}s (or Ctrl-C early)...", flush=True)
    else:
        print("Play/test in Hearthstone, then press Ctrl-C here once done.", flush=True)

    start = time.monotonic()
    checked = False
    try:
        while True:
            time.sleep(1.0)
            elapsed = time.monotonic() - start
            if not checked and elapsed >= 15.0:
                checked = True
                outf.flush()
                try:
                    lines = sum(1 for line in open(path, errors="replace") if "DrawableLifetime" in line)
                except OSError:
                    lines = 0
                print(f"  check (15s): {lines} DrawableLifetime frames from {PROCESS}", flush=True)
            if duration and elapsed >= duration:
                break
    except KeyboardInterrupt:
        pass
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    outf.close()
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    summary([outdir])


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    cmd = sys.argv[1]
    if cmd == "record":
        label = sys.argv[2]
        dur = None
        if len(sys.argv) >= 5 and sys.argv[3] in ("--duration", "-d"):
            dur = float(sys.argv[4])
        record(label, dur)
    elif cmd == "summary":
        summary(sys.argv[2:])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()

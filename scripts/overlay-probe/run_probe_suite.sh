#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROBE="$SCRIPT_DIR/build/OverlayProbe.app/Contents/MacOS/OverlayProbe"
REC="$SCRIPT_DIR/ca_frametime.py"
FRAMES_DIR="$HOME/Desktop/dev/HSTracker-perf-builds/frames"
DURATION="${1:-60}"
STAMP="$(date +%Y%m%d-%H%M%S)"
LIST_FILE="$FRAMES_DIR/probe-suite-$STAMP.txt"

MODES=(P0 P1 P2 P2b P3 P4 P4b P5 P6)
DIRS=()

echo "=== Starting OverlayProbe Suite ($DURATION s per mode) ==="
echo "Make sure Hearthstone is frontmost on a static Practice board."
echo "Waiting 5s before P0..."
sleep 5

for mode in "${MODES[@]}"; do
    echo ""
    echo ">>> [$mode] starting..."
    PROBE_PID=""
    if [ "$mode" != "P0" ]; then
        "$PROBE" --mode "$mode" &
        PROBE_PID=$!
        sleep 2
        if ! kill -0 "$PROBE_PID" 2>/dev/null; then
            echo "ERROR: OverlayProbe failed to start for $mode" >&2
            exit 1
        fi
    fi

    BEFORE="$(ls -1 "$FRAMES_DIR" | sort)"
    if [ "$mode" = "P3" ]; then
        /usr/bin/swift -e 'import CoreGraphics; import Foundation; print("--- ZORDER P3 ---"); for (i,w) in ((CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String:Any]]) ?? []).enumerated() { let o = w[kCGWindowOwnerName as String] as? String ?? ""; if o == "Hearthstone" || o == "OverlayProbe" { print("#\(i)", o, "layer=", w[kCGWindowLayer as String] ?? "?") } }' || true
    fi
    python3 "$REC" record "probe2-$mode" --duration "$DURATION"

    if [ -n "$PROBE_PID" ]; then
        kill -INT "$PROBE_PID" 2>/dev/null || true
        wait "$PROBE_PID" 2>/dev/null || true
        sleep 1
    fi

    NEW_DIR="$(comm -13 <(printf "%s\n" "$BEFORE") <(ls -1 "$FRAMES_DIR" | sort) | grep "^probe2-$mode-" | tail -n 1 || true)"
    if [ -n "$NEW_DIR" ]; then
        DIRS+=("$FRAMES_DIR/$NEW_DIR")
        echo "$FRAMES_DIR/$NEW_DIR" >> "$LIST_FILE"
    fi
done

echo ""
echo "=== SUITE COMPLETE: SUMMARY ==="
python3 "$REC" summary "${DIRS[@]}"
afplay /System/Library/Sounds/Glass.aiff 2>/dev/null || true
echo "Suite list saved to: $LIST_FILE"

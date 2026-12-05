#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROBE="$SCRIPT_DIR/build/OverlayProbe.app/Contents/MacOS/OverlayProbe"

check_zorder() {
    local tag="$1"
    /usr/bin/swift -e "import CoreGraphics; import Foundation; print(\"--- ZORDER $tag ---\"); for (i,w) in ((CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String:Any]]) ?? []).enumerated() { let o = w[kCGWindowOwnerName as String] as? String ?? \"\"; if o == \"Hearthstone\" || o == \"OverlayProbe\" { print(\"#\(i)\", o, \"layer=\", w[kCGWindowLayer as String] ?? \"?\", \"bounds=\", w[kCGWindowBounds as String] ?? \"?\") } }"
}

echo "=== V1 / V2 / V3 Visibility Suite ==="
echo "Waiting 8s for you to switch to Hearthstone (frontmost)..."
sleep 8

echo ">>> [V1] 12s: ORANGE box resizing/moving every 2s (never orderOut)"
"$PROBE" --mode V1 --duration 12 &
PID=$!
sleep 3
check_zorder "V1"
wait $PID || true
afplay /System/Library/Sounds/Pop.aiff 2>/dev/null || true
sleep 2

echo ">>> [V2] 12s: CYAN box toggling orderOut <-> orderFrontRegardless every 2s"
"$PROBE" --mode V2 --duration 12
afplay /System/Library/Sounds/Pop.aiff 2>/dev/null || true
sleep 2

echo ">>> [V3] 22s: starts HIDDEN 5s, then GREEN banner + strips orderFrontRegardless 5s (x2)"
"$PROBE" --mode V3 --duration 22 &
PID=$!
sleep 7
check_zorder "V3-SHOWN"
wait $PID || true
afplay /System/Library/Sounds/Glass.aiff 2>/dev/null || true
echo "=== V1 / V2 / V3 DONE ==="

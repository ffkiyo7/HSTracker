#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
BUILD_DIR="$SCRIPT_DIR/build"
APP_DIR="$BUILD_DIR/OverlayProbe.app"
BIN_PATH="$APP_DIR/Contents/MacOS/OverlayProbe"

mkdir -p "$APP_DIR/Contents/MacOS"

cat > "$APP_DIR/Contents/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>OverlayProbe</string>
    <key>CFBundleIdentifier</key>
    <string>local.hstracker.overlayprobe</string>
    <key>CFBundleName</key>
    <string>OverlayProbe</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

MODULE_CACHE="$BUILD_DIR/module-cache"
mkdir -p "$MODULE_CACHE"

env -u http_proxy -u https_proxy -u all_proxy -u HTTP_PROXY -u HTTPS_PROXY -u ALL_PROXY \
    TMPDIR="$BUILD_DIR" \
    PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    xcrun swiftc -O -parse-as-library -target arm64-apple-macosx15.0 \
    -module-cache-path "$MODULE_CACHE" \
    -framework AppKit -framework SwiftUI -framework QuartzCore -framework CoreGraphics \
    "$SCRIPT_DIR/OverlayProbe.swift" -o "$BIN_PATH"

echo "Built: $BIN_PATH"

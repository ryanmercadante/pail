#!/bin/sh
# Wraps the debug build in target/debug/Pail.app, so it can be opened from Finder (or `open`).
# Finder starts apps with launchd's PATH (/usr/bin:/bin:/usr/sbin:/sbin), not your shell's, which
# `cargo run` from a terminal doesn't show. Step 15 replaces this with a real package.
set -eu
cd "$(dirname "$0")/.."

cargo build
app=target/debug/Pail.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/debug/pail "$app/Contents/MacOS/Pail"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>Pail</string>
    <key>CFBundleIdentifier</key><string>dev.pail.Pail.debug</string>
    <key>CFBundleName</key><string>Pail</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.0.1</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
echo "Built $app. Open it from Finder, or: open $app"

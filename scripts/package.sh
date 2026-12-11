#!/bin/sh
# Builds Pail.app.
#   scripts/package.sh          the release app, and a zip of it to share, in target/release
#   scripts/package.sh --debug  the debug app in target/debug, for trying changes from Finder
#
# Finder starts apps with launchd's PATH (/usr/bin:/bin:/usr/sbin:/sbin), not your shell's, which
# `cargo run` from a terminal doesn't show, so check changes from the app.
#
# The app is signed ad hoc, not with a Developer ID, and isn't notarized: on another Mac, macOS
# blocks it the first time until it's allowed in System Settings > Privacy & Security.
#
# The release app carries Contents/Resources/THIRD_PARTY_NOTICES.txt, which the licenses of the
# crates and fonts compiled into it ask for. It's made with cargo-about:
#   cargo install --locked --features cli cargo-about@0.9.3
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
    "") profile=release; id=dev.pail.Pail ;;
    --debug) profile=debug; id=dev.pail.Pail.debug ;;
    *) echo "usage: $0 [--debug]" >&2; exit 2 ;;
esac

if [ "$profile" = release ] && ! command -v cargo-about > /dev/null; then
    echo "The release app's notices need cargo-about: cargo install --locked --features cli cargo-about@0.9.3" >&2
    exit 1
fi
if [ "$profile" = release ]; then cargo build --release; else cargo build; fi

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
bin=target/$profile/pail
# The oldest macOS the binary says it runs on, and what it's built for.
minos=$(otool -l "$bin" | awk '/LC_BUILD_VERSION/ { found = 1 } found && $1 == "minos" { print $2; exit }')
arch=$(lipo -archs "$bin" | tr ' ' '-')

app=target/$profile/Pail.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/Pail"
# .txt, so macOS knows what opens them from Help.
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
if [ "$profile" = release ]; then
    notices=$app/Contents/Resources/THIRD_PARTY_NOTICES.txt
    cargo about generate --locked -c scripts/notices/about.toml scripts/notices/about.hbs -o "$notices"
    # Rune's crates don't carry its LICENSE, so cargo-about only finds the MIT template for them.
    # Add the real one, and Rune's notices for what it bundles: the Inter font, cursors and more.
    rune=$(cargo metadata --locked --format-version 1 | grep -o '"manifest_path":"[^"]*/crates/rune/Cargo.toml"' | head -n 1)
    rune=${rune#'"manifest_path":"'}
    rune=${rune%/crates/rune/Cargo.toml\"}
    {
        printf '\n%s\nRune (https://github.com/anomalyco/rune)\n\n' "$(printf '=%.0s' $(seq 80))"
        cat "$rune/LICENSE"
        printf '\n'
        cat "$rune/THIRD_PARTY_NOTICES.md"
        printf '\n\nThe Inter font, which Pail draws its text in:\n\n'
        cat "$rune/crates/rune/assets/Inter-LICENSE.txt"
    } >> "$notices"
fi
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>Pail</string>
    <key>CFBundleExecutable</key><string>Pail</string>
    <key>CFBundleIdentifier</key><string>$id</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>Pail</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>LSMinimumSystemVersion</key><string>$minos</string>
    <key>NSHumanReadableCopyright</key><string>Copyright © 2026 Ryan Mercadante. MIT License.</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
# Seals the bundle, Info.plist included, so macOS sees one signed app.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

if [ "$profile" = release ]; then
    zip=Pail-$version-macos-$arch.zip
    rm -f "target/release/$zip"
    # ditto keeps the bundle's signature and permissions, which a plain zip can lose.
    (cd target/release && ditto -c -k --keepParent Pail.app "$zip")
    echo "Built $app (macOS $minos or later, $arch) and target/release/$zip"
else
    echo "Built $app. Open it from Finder, or: open $app"
fi

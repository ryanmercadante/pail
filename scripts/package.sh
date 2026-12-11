#!/bin/sh
# Builds Pail.app.
#   scripts/package.sh          the release app, and a zip of it to share, in target/release
#   scripts/package.sh --debug  the debug app in target/debug, for trying changes from Finder
#
# The release app is universal, built for Apple silicon and Intel; rust-toolchain.toml installs
# both targets. The debug app is built only for this Mac, which is quicker.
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
#
# The icon is compiled from assets/Pail.icon with Xcode's actool, so both apps need Xcode 26 or
# later, not just the Command Line Tools. scripts/icon/draw.py draws its pail.
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
    "") profile=release; id=dev.ryanmerc.Pail ;;
    --debug) profile=debug; id=dev.ryanmerc.Pail.debug ;;
    *) echo "usage: $0 [--debug]" >&2; exit 2 ;;
esac

if [ "$profile" = release ] && ! command -v cargo-about > /dev/null; then
    echo "The release app's notices need cargo-about: cargo install --locked --features cli cargo-about@0.9.3" >&2
    exit 1
fi
if ! xcrun --find actool > /dev/null 2>&1; then
    echo "The app icon needs Xcode's actool: install Xcode, then sudo xcode-select -s /Applications/Xcode.app" >&2
    exit 1
fi
if [ "$profile" = release ]; then
    # Rust's Intel default is macOS 10.12, Apple silicon's 11.0. Build both for 11.0, the first
    # macOS on Apple silicon, so the two halves of the app agree.
    MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --target aarch64-apple-darwin --target x86_64-apple-darwin
    bin=target/universal-apple-darwin/release/pail
    mkdir -p "$(dirname "$bin")"
    lipo -create -output "$bin" target/aarch64-apple-darwin/release/pail target/x86_64-apple-darwin/release/pail
    # This lipo checks one architecture at a time.
    lipo "$bin" -verify_arch arm64
    lipo "$bin" -verify_arch x86_64
    arch=universal
else
    cargo build
    bin=target/debug/pail
    arch=$(lipo -archs "$bin" | tr ' ' '-')
fi

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
# The oldest macOS the binary runs on: the newest of what each architecture in it says, in
# LC_BUILD_VERSION or, for targets before 10.14, LC_VERSION_MIN_MACOSX.
minos=
for a in $(lipo -archs "$bin"); do
    m=$(otool -arch "$a" -l "$bin" | awk '/LC_BUILD_VERSION|LC_VERSION_MIN_MACOSX/ { found = 1 }
        found && ($1 == "minos" || $1 == "version") { print $2; exit }')
    if [ -z "$m" ]; then
        echo "The $a part of $bin doesn't say which macOS it needs." >&2
        exit 1
    fi
    minos=$(printf '%s\n%s\n' "$minos" "$m" | sort -t . -k 1,1n -k 2,2n -k 3,3n | tail -n 1)
done

app=target/$profile/Pail.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/Pail"
# .txt, so macOS knows what opens them from Help.
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
# Assets.car holds the icon's light, dark and tinted looks for macOS 26 and later; Pail.icns is a
# flat copy for older macOS. actool can exit 0 having written neither, so check for both, and
# show what it said either way.
icon_log=$(xcrun actool assets/Pail.icon --compile "$app/Contents/Resources" --app-icon Pail \
    --platform macosx --target-device mac --minimum-deployment-target "$minos" \
    --output-partial-info-plist "target/$profile/Pail-icon.plist" \
    --output-format human-readable-text --errors --warnings 2>&1) || true
if [ ! -f "$app/Contents/Resources/Assets.car" ] || [ ! -f "$app/Contents/Resources/Pail.icns" ]; then
    printf 'actool made no icon from assets/Pail.icon:\n%s\n' "$icon_log" >&2
    exit 1
fi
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
    <key>CFBundleIconFile</key><string>Pail</string>
    <key>CFBundleIconName</key><string>Pail</string>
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
    # For the Homebrew cask, Casks/pail.rb in github.com/ryanmercadante/homebrew-tap.
    echo "sha256 $(shasum -a 256 "target/release/$zip" | cut -d ' ' -f 1)"
else
    echo "Built $app. Open it from Finder, or: open $app"
fi

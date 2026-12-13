#!/bin/sh
# This file is installed only on the test child's PATH. Every Git remote is on disk.
set -eu
case "$(basename "$0")" in
    git)
        if [ "$1" = clone ]; then
            case "$6" in
                https://github.com/ryanmercadante/pail.git) remote="$FIXTURE/origin.git" ;;
                https://github.com/ryanmercadante/homebrew-tap.git) remote="$FIXTURE/tap.git" ;;
                *) exit 12 ;;
            esac
            exec "$REAL_GIT" clone -q -b main "$remote" "$7"
        fi
        exec "$REAL_GIT" "$@" ;;
    cargo)
        if [ "$1" = about ]; then exit 0; fi
        exec "$REAL_CARGO" "$@" ;;
    rustup) printf '%s\n' aarch64-apple-darwin x86_64-apple-darwin ;;
    package.sh)
        if [ "$#" -gt 0 ]; then test "$1" = --check; exit; fi
        echo build >> "$FIXTURE/builds"
        mkdir -p target/release
        echo signed >target/release/Pail-0.3.0-macos-universal.zip ;;
    gh)
        case "$1 $2" in
            'api '*) echo true ;;
            'run list')
                sha=$(git rev-parse HEAD)
                test "${10}" = "$sha"
                printf '[{"databaseId":42,"headSha":"%s","status":"completed","conclusion":"%s","url":"CI"}]\n' "$sha" "$(cat "$FIXTURE/ci")" ;;
            'release list')
                if [ -f "$FIXTURE/notes" ]; then echo v0.3.0; fi ;;
            'release create')
                test ! -e "$FIXTURE/notes"
                cat >"$FIXTURE/notes"
                grep -q 'Include me' "$FIXTURE/notes"
                if grep -q 'Keep this local' "$FIXTURE/notes"; then exit 1; fi ;;
            'release view')
                draft=true
                if [ -f "$FIXTURE/published" ]; then draft=false; fi
                assets=''
                if [ -f "$FIXTURE/asset" ]; then
                    sha=$(shasum -a 256 "$FIXTURE/asset" | cut -d ' ' -f1)
                    assets=$(printf '{"name":"Pail-0.3.0-macos-universal.zip","digest":"sha256:%s"}' "$sha")
                fi
                printf '{"isDraft":%s,"isPrerelease":false,"body":"%s","assets":[%s]}\n' \
                    "$draft" "$(grep -Eo '[a-f0-9]{64}' "$FIXTURE/notes")" "$assets" ;;
            'release upload')
                test ! -f "$FIXTURE/interrupt" && test ! -f "$FIXTURE/asset" || exit 1
                cp "$4" "$FIXTURE/asset" ;;
            'release edit')
                test "$4" = --draft=false
                test ! -f "$FIXTURE/published"
                touch "$FIXTURE/published" ;;
            *) exit 2 ;;
        esac ;;
    curl)
        test -f "$FIXTURE/published"
        if [ -f "$FIXTURE/corrupt" ]; then echo corrupt >"$5"; else cp "$FIXTURE/asset" "$5"; fi ;;
    plutil)
        if [ "$2" = CFBundleVersion ]; then echo "${TEST_BUILD_VERSION:-0.3.0}"; else echo 0.3.0; fi ;;
    xcrun) if [ "$1" != stapler ]; then exec /usr/bin/xcrun "$@"; fi ;;
    ditto)
        resources="$3/Pail.app/Contents/Resources"
        mkdir -p "$resources"
        notices="$resources/THIRD_PARTY_NOTICES.txt"
        cat >"$notices" <<'NOTICES'
Used by:
  rune 0.0.1
  rune-kit 0.0.1
  serde 1.0.0
Rune (https://github.com/anomalyco/rune)

MIT License
# Third-Party Notices
NOTICES
        if [ ! -f "$FIXTURE/missing-font" ]; then echo "The Inter Project Authors" >>"$notices"; fi
        ;;
    codesign|spctl|lipo) echo "$0 $*" >>"$FIXTURE/verified" ;;
    *) exit 3 ;;
esac

#!/bin/sh
# Publishes the version in Cargo.toml, after `cargo release <level> --execute` has tagged and
# pushed it (see release.toml):
#   1. builds the release app and its zip with package.sh
#   2. creates the GitHub Release vX.Y.Z with the zip, and checks GitHub serves the same bytes
#   3. points the Homebrew cask at it, and commits and pushes the tap
#
# The tap is a checkout of github.com/ryanmercadante/homebrew-tap, by default beside this repo;
# PAIL_TAP=path uses another. Needs gh, signed in, as well as what package.sh needs.
set -eu
cd "$(dirname "$0")/.."

fail() {
    echo "$*" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
tag=v$version
zip=Pail-$version-macos-universal.zip
tap=${PAIL_TAP:-../homebrew-tap}
cask=$tap/Casks/pail.rb

command -v gh > /dev/null || fail "Publishing needs gh: brew install gh, then gh auth login"

# The release has to be what's tagged and on GitHub, so the zip matches the source.
[ "$(git symbolic-ref --short HEAD 2> /dev/null)" = main ] || fail "Release from main."
[ -z "$(git status --porcelain --untracked-files=no)" ] || fail "Commit or stash your changes first."
git rev-parse -q --verify "refs/tags/$tag" > /dev/null \
    || fail "There's no tag $tag. Run cargo release <level> --execute first."
[ "$(git rev-parse "$tag^{commit}")" = "$(git rev-parse HEAD)" ] \
    || fail "$tag isn't this commit. Check out $tag's commit, or tag a new version."
remote() {
    git ls-remote origin "$1" | cut -f 1
}
[ "$(remote refs/heads/main)" = "$(git rev-parse HEAD)" ] || fail "GitHub's main isn't this commit. Push it: git push origin main"
[ "$(remote "refs/tags/$tag")" = "$(git rev-parse "refs/tags/$tag")" ] \
    || fail "GitHub doesn't have this $tag. Push it: git push origin $tag"
if gh release view "$tag" > /dev/null 2>&1; then
    fail "GitHub already has a release $tag. If only the cask wasn't updated, set version and sha256 in $cask by hand."
fi

[ -f "$cask" ] || fail "No cask at $cask. Clone the tap: gh repo clone ryanmercadante/homebrew-tap $tap"
[ -z "$(git -C "$tap" status --porcelain)" ] || fail "The tap at $tap has changes. Commit or stash them first."
git -C "$tap" pull -q --ff-only || fail "Couldn't update the tap at $tap."

scripts/package.sh
sha=$(shasum -a 256 "target/release/$zip" | cut -d ' ' -f 1)

# What changed: each commit's first line since the last release.
if previous=$(git describe --tags --abbrev=0 "$tag^" 2> /dev/null); then
    changes=$(git log --reverse --format='- %s' "$previous..$tag^")
else
    changes=$(git log --reverse --format='- %s' "$tag^")
fi
gh release create "$tag" "target/release/$zip" --verify-tag --title "Pail $version" --notes-file - <<NOTES
Install with Homebrew, which installs \`sbx\` too:

\`\`\`sh
brew install --cask ryanmercadante/tap/pail
\`\`\`

or unzip \`$zip\` and move \`Pail.app\` to Applications. It runs on macOS 11 or later, on Apple silicon and Intel.

Pail isn't notarized yet, so macOS blocks it the first time it opens. Open **System Settings → Privacy & Security** and choose **Open Anyway**.

## Changes

$changes

sha256 of the zip: \`$sha\`
NOTES

url=https://github.com/ryanmercadante/pail/releases/download/$tag/$zip
served=$(curl -sSfL "$url" | shasum -a 256 | cut -d ' ' -f 1)
[ "$served" = "$sha" ] || fail "GitHub serves different bytes at $url ($served, not $sha). The cask is unchanged."

sed -i '' -e "s/^  version \".*\"$/  version \"$version\"/" -e "s/^  sha256 \".*\"$/  sha256 \"$sha\"/" "$cask"
grep -q "^  version \"$version\"$" "$cask" && grep -q "^  sha256 \"$sha\"$" "$cask" \
    || fail "Couldn't set the version and sha256 in $cask."
git -C "$tap" commit -q -m "pail $version" -- Casks/pail.rb
git -C "$tap" push -q origin HEAD

echo "Released Pail $version: https://github.com/ryanmercadante/pail/releases/tag/$tag"
echo "brew upgrade --cask pail picks it up after brew update."

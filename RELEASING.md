# Releasing Pail

## Release with Rust xtask

Run [scripts/ship.sh](scripts/ship.sh) from the repository root on the signing
Mac. It runs the [Rust release tool](xtask/Cargo.toml). The
[manual procedure](#manual-release) records how we shipped v0.2.0.

**The release source is GitHub's `main`.** The launcher runs locally, but builds
the app from a fresh clone. Unpushed commits and working tree edits stay local.
Check which commits would go to GitHub before pushing anything.

```sh
git fetch origin --tags
git status -sb
git log --oneline origin/main..main
```

If every commit listed should ship, push with `git push origin main`. Skip that
push if the remote already contains exactly the work you want to release.

Choose a bump. From `0.2.0`, `patch` gives `0.2.1`, `minor` gives `0.3.0`, and
`major` gives `1.0.0`. Preview the chosen bump first.

```sh
./scripts/ship.sh --dry-run minor
```

The dry run checks credentials and runs formatting, Clippy and the cargo-release
test hook across both workspace crates. It skips pushing, signing, submitting
to Apple and publishing. The checks run even when there are no new commits.
A real release stops in that case.
See the [README](README.md#releasing) and [packaging script](scripts/package.sh)
for prerequisites.

When ready, run the same command without `--dry-run`.

```sh
./scripts/ship.sh minor
```

1. Review the version, source commit, and included and excluded work again.
   GitHub's `main` may have changed since the dry run.
2. The script clones Pail and the tap in temporary directories. It uses the origin
   of `PAIL_TAP` or a sibling `homebrew-tap` checkout if available. Otherwise it
   clones the tap directly from GitHub. It checks the Mac and repository
   permissions before asking for confirmation.
3. Answer `y` to continue. The script runs the checks and prepares a version
   commit for `pail`. Only `workspace.package.version` in the root `Cargo.toml`
   and the `pail` entry in `Cargo.lock` may change. The internal `pail-core` and `pail-server`
   crates have no release version. The script pushes the commit and `v<version>` tag
   together and waits up to 35 minutes for CI on that exact commit.
   Avoid pushing other changes to main during a release.
4. Approve the macOS Keychain prompt for `codesign` if it appears. The script
   waits for notarization, verifies the signed ZIP, checks GitHub's draft asset
   digest, publishes the release, and checks the public download before updating
   the cask. It verifies the tap push and removes the temporary checkouts.
5. The ZIP stays in `target/ship/build/release/`. Run `git fetch origin --tags`
   in your original checkout. On a clean `main` with no unpublished commits,
   run `git merge --ff-only origin/main` to pick up the version commit.
   If you held commits back, inspect `git log --left-right --oneline main...origin/main`
   before integrating the release.

### If interrupted

Before the version push, rerun the original command unless the script says to
resume. Once it saves `target/ship/pending.json`, use the same checkout and run

```sh
./scripts/ship.sh --resume
```

Keep the cache and checkpoint intact. Avoid `cargo clean` while a release is pending.

- **CI failed or timed out.** Resolve or rerun CI on the same release commit.
  Resume checks the latest push run for that commit.
- **Signing or notarization failed.** Fix Keychain or Apple access. Resume
  rebuilds and signs again if a verified ZIP was never recorded.
- **The upload or tap push failed.** Resume reuses the verified ZIP or matching
  GitHub asset, checks the public download and updates the tap only if needed.
- **The source, tag or checksum changed.** Inspect the saved state and compare it
  with GitHub before continuing. The script stops on a mismatch.

### Test the release tooling

The launcher uses the pinned Rust toolchain to run a standalone crate in
`xtask/`. To test the automation independently of the app, run

```sh
cargo test --locked --manifest-path xtask/Cargo.toml
```

The integration tests use Git and cargo-release with disposable local remotes.
They simulate GitHub, signing, notarization and downloads. They never publish a release.

CI also packages a universal app on each push to `main` and each pull request.
To run the same check locally with ad hoc signing, use

```sh
scripts/package.sh --local
cargo test --locked --manifest-path xtask/Cargo.toml --bin pail-xtask -- --include-ignored
```

The bundle test needs the app from the first command, so Cargo skips it by
default. It checks both version fields against `workspace.package.version`,
verifies the signature and both CPU architectures, compares the bundled
license with `LICENSE`, and checks the third-party notices for dependency,
Rune and Inter license entries. The release tool also checks the version,
signature, architectures and notices in the signed ZIP and public download.

---

## Manual release

These steps record the original procedure for v0.2.0. On checkouts with the
Rust launcher, use [the automated workflow](#release-with-rust-xtask) instead.
If you already created and pushed a version commit and tag manually,
`scripts/release.sh` accepts that tagged release. Do not bump the version twice.

This guide follows [v0.2.0](https://github.com/ryanmercadante/pail/releases/tag/v0.2.0).
We shipped 27 commits after v0.1.1 through `a2486a4`, the last commit before Harbor.
The redesign was committed locally as `83d464d` and stayed out of the release.

### 1. Choose the last commit to ship

Start in the Pail repo on `main`. Use the same shell throughout so the paths and
commit IDs below stay available.

```sh
repo=$(git rev-parse --show-toplevel)
cd "$repo"
git fetch origin --tags
git status -sb
git log --oneline --left-right origin/main...main
gh release list --limit 5
previous=$(git describe --tags --abbrev=0 origin/main)
git log --reverse --oneline "$previous..origin/main"
```

For a normal release, use the current checkout if it's clean and every commit on
`main` should ship. Set `base=$(git rev-parse HEAD)` and skip to step 3.

For v0.2.0, GitHub's `main` already ended at the desired commit. Pushing local
`main` would have included Harbor. We used the separate checkout below.

### 2. Only when holding back local commits, clone the release source

Check that the first excluded commit's parent **is** `origin/main`. For v0.2.0
there was exactly one local commit to hold back. Stop if either comparison fails.

```sh
local_tip=$(git rev-parse HEAD)
base=$(git rev-parse "$local_tip^")
test "$base" = "$(git rev-parse origin/main)"
git log --reverse --oneline "$previous..$base"

release_dir=$(mktemp -d /tmp/pail-release.XXXXXX)
git clone --branch main "$(git remote get-url origin)" "$release_dir/pail"
cd "$release_dir/pail"
test "$(git rev-parse HEAD)" = "$base"
git status -sb
```

Both [release.toml](release.toml) and the publishing script require a branch
named `main`. The temporary clone gives the release its own `main` and leaves the
original checkout and its local commits alone.

### 3. Check the Mac and the Homebrew tap

Use Xcode 26 or later, the [pinned Rust toolchain](rust-toolchain.toml), and
GitHub access to push both Pail and `ryanmercadante/homebrew-tap`. We used
`cargo-release` 1.1.7 and `cargo-about` 0.9.3. See the
[packaging script](scripts/package.sh) for certificate and Keychain setup.

```sh
export PAIL_TAP="$repo/../homebrew-tap"
git -C "$PAIL_TAP" status -sb
git -C "$PAIL_TAP" remote get-url origin
gh auth status
cargo release --version
cargo about --version
rustup target list --installed
xcrun --find actool
security find-identity -v -p codesigning
xcrun notarytool history --keychain-profile "${PAIL_NOTARY_PROFILE:-pail-notary}" >/dev/null
```

The tap should be clean and on `main`. Setting `PAIL_TAP` explicitly lets the
temporary clone use the existing tap. Check for both `aarch64-apple-darwin` and
`x86_64-apple-darwin`. If several Developer ID Application certificates are valid,
set `PAIL_SIGN_IDENTITY` to the full name of the one to use.

### 4. Run the checks and preview the version

We chose a minor bump from 0.1.1 to 0.2.0 for the new agents, shell sessions,
sandbox options, ports, and blocked-host controls. Choose the bump for the next
release before continuing.

```sh
bump=minor
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo release "$bump" --no-confirm
```

Without `--execute`, this is a dry run. Check the proposed version and tag, the
test result, and the destination branch. The configured hook runs `cargo test --quiet`.
All 205 tests passed for v0.2.0.

### 5. Push the release commit and tag

**This step publishes Git history.** Confirm the checkout is clean, `HEAD` still
equals `base`, and the proposed tag is unused. The example uses the exact release
command we ran after reviewing the dry run.

```sh
git status -sb
git ls-remote origin refs/heads/main 'refs/tags/v*'
test "$(git rev-parse HEAD)" = "$base" && cargo release "$bump" --execute --no-confirm
```

The command reruns the tests, updates `Cargo.toml` and `Cargo.lock`, commits,
tags, and pushes. Verify the result before packaging.

```sh
tag=$(git describe --tags --exact-match HEAD)
test "$(git rev-parse HEAD^)" = "$base"
git diff "$base" HEAD -- Cargo.toml Cargo.lock
git diff --exit-code "$base" HEAD -- . ':!Cargo.toml' ':!Cargo.lock'
git ls-remote origin refs/heads/main "refs/tags/$tag" "refs/tags/$tag^{}"
```

For v0.2.0, the release commit was `a0866b9`. Its parent was `a2486a4`, and only
the two version lines changed. The [GitHub CI run](https://github.com/ryanmercadante/pail/actions/runs/49008515165)
also passed.

### 6. Sign, notarize, and publish

Stay in the release checkout. Keep the Mac available for a Keychain prompt.

```sh
scripts/release.sh
```

1. The script checks the local and remote tag and branch, checks for an existing
   GitHub release, and fast-forwards the clean tap.
2. `scripts/package.sh` compiles both architectures for macOS 11 or later, combines
   them with `lipo`, and bundles the icon, license, and third-party notices.
3. `codesign` signs the app with Developer ID. If it pauses, approve the macOS
   Keychain prompt for the signing key. Enter the password only in that dialog.
4. Apple notarizes the app. The script staples and validates the ticket, checks
   Gatekeeper, and creates the universal ZIP.
5. The script creates the GitHub release with notes from the commit history,
   downloads the published ZIP, and compares its SHA-256 with the local ZIP.
6. Once the hashes match, it updates the version and SHA-256 in `Casks/pail.rb`,
   commits the cask, and pushes the tap.

### 7. Verify the shipped app and cask

```sh
version=${tag#v}
zip="target/release/Pail-$version-macos-universal.zip"
gh release view "$tag" --json tagName,url,isDraft,isPrerelease,assets
shasum -a 256 "$zip"
head -3 "$PAIL_TAP/Casks/pail.rb"
git -C "$PAIL_TAP" log -1 --oneline
git -C "$PAIL_TAP" ls-remote origin refs/heads/main

verify_dir=$(mktemp -d /tmp/pail-verify.XXXXXX)
ditto -xk "$zip" "$verify_dir"
app="$verify_dir/Pail.app"
codesign --verify --strict "$app"
xcrun stapler validate "$app"
spctl --assess --type execute -vv "$app"
plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist"
lipo -archs "$app/Contents/MacOS/Pail"
```

Check that the release is public, the cask commit reached the remote, and the
local ZIP, GitHub asset, and cask have the same digest. Gatekeeper should report
`Notarized Developer ID`. Check the app version and both architectures.

| v0.2.0 record | Verified value |
| --- | --- |
| Download | [Pail-0.2.0-macos-universal.zip](https://github.com/ryanmercadante/pail/releases/download/v0.2.0/Pail-0.2.0-macos-universal.zip) |
| SHA-256 | `20e5c31457876e160dd43f20173f3a8b06f33425ce650b13b2bfca6a0b8a14fb` |
| Tap commit | [8583236](https://github.com/ryanmercadante/homebrew-tap/commit/8583236) |

Users can upgrade with `brew update && brew upgrade --cask pail`.

### 8. Return to the original checkout

If you used step 2, fetch the release and verify the original checkout is still
clean and unchanged. The release and the local work sharing a parent is expected.

```sh
cd "$repo"
git fetch origin main tag "$tag"
git status -sb
git log --left-right --oneline main...origin/main
test "$(git rev-parse HEAD)" = "$local_tip"
test "$(git rev-parse origin/main)" = "$(git rev-parse "$tag^{commit}")"
```

We rebased Harbor as a separate follow-up. Only do this when ready to rewrite
the **unpublished** local commits and after the checks above pass.

```sh
git rebase origin/main
git range-diff "$base..$local_tip" "$tag..HEAD"
git status -sb
```

Harbor changed from `83d464d` to `3f2dd98`. The `=` in the range diff confirmed
the patch was identical. Local `main` was one commit ahead. We left Harbor unpushed.
After verification, remove only the temporary directories created for this run.

### Manual recovery for the original v0.2.0 scripts

- **The tag is already on GitHub.** Keep the existing version. Check `gh release view "$tag"`
  and confirm the remote branch and tag still match the release checkout. If the
  release is absent and the issue is fixed, resume at step 6.
- **The GitHub release exists but the tap is stale.** Download the published ZIP,
  verify its SHA-256 against the signed build, and inspect the tap's status and
  last commit. Update only `Casks/pail.rb` if needed. If the commit already exists
  locally, push that commit. The release script refuses to recreate an existing release.
- **The hashes differ.** Stop before updating Homebrew. Resolve the mismatch
  between the signed build and the public download first.

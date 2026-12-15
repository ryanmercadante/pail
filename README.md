# Pail

[![CI](https://github.com/ryanmercadante/pail/actions/workflows/ci.yml/badge.svg)](https://github.com/ryanmercadante/pail/actions/workflows/ci.yml)

A native macOS app for [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (the `sbx` CLI).
Pick a repo, start a coding agent in a sandbox, and come back tomorrow to reopen the same sandbox
in two clicks.

Pail runs `sbx` for you; your sandboxes, and the agents' sign-ins, stay with `sbx`. API keys go
to `sbx` directly, and Pail never stores them.

### Docker Cloud preview

Turn on **Settings → Docker Cloud → Show cloud sandboxes** to see **This Mac**
and **Docker Cloud** together in the sidebar. The setting is off by default.
Search across both sources, choose a source under **All Sandboxes**, or filter
by running or stopped status. The detail view identifies the source even when
two sandboxes have the same name.

Pail runs `sbx --cloud ls --json` when you enable the preview, launch Pail,
return to the window or refresh. Use **⌘R** for both lists or the refresh
button beside one source. The local polling timer never queries Docker Cloud.
If Docker Cloud becomes unavailable, the last known rows are marked stale and
excluded from live counts. Turning the preview off clears the cloud inventory.

Cloud details are read-only. Choose **This Mac** in **New Sandbox** to create
a local sandbox. Terminal, port, policy, stop and remove actions apply only to
local sandboxes.

If access fails, check the [Docker Cloud prerequisites](https://docs.docker.com/ai/sandboxes/cloud/)
and try `sbx --cloud ls --json` in Terminal. A cloud failure leaves the local list usable.

## Install

With [Homebrew](https://brew.sh), which installs `sbx` too:

```sh
brew install --cask ryanmercadante/tap/pail
```

Or download `Pail-<version>-macos-universal.zip` from
[Releases](https://github.com/ryanmercadante/pail/releases), unzip it, and move `Pail.app` to
Applications.

Pail needs macOS 11 or later, on Apple silicon or Intel. It's signed and notarized by Apple.

## Build from source

Pail is written in Rust with [Rune](https://github.com/anomalyco/rune). You need:

- Xcode 26 or later, which compiles the icon
- [cargo-about](https://github.com/EmbarkStudios/cargo-about) for the release app's third-party
  notices: `cargo install --locked --features cli cargo-about@0.9.3`

The Cargo workspace has two crates. [pail-core](crates/pail-core) handles sandboxes,
agents, network policies, environment files and local commands. [pail](crates/pail)
owns the desktop app, including its state, background tasks and Rune views.
CI checks the full dependency tree of `pail-core` for Rune, including test and
build dependencies across all targets and features.

Run these commands from the repository root.

```sh
cargo test --locked -p pail-core  # test the core without building Rune
cargo test --workspace --locked   # test both crates
cargo run --locked                # launch the desktop app
scripts/package.sh --local  # the universal release app, signed ad hoc for this Mac, in target/release
scripts/package.sh --debug  # a debug app in target/debug, for trying changes
```

`scripts/package.sh` with no option builds the app to share: signed with a Developer ID,
notarized, and zipped. The top of the script says what that needs.

rustup installs the pinned toolchain and both macOS targets from `rust-toolchain.toml`.

## Releasing

Use [scripts/ship.sh](scripts/ship.sh) on the signing Mac. It ships **GitHub's
`main`** from a temporary clone. Push the changes you want included first.
The preview lists included commits and any commits staying local. See the
[release guide](RELEASING.md) for the full procedure and recovery steps.

```sh
scripts/ship.sh --dry-run minor  # preflight, formatting, Clippy and tests
scripts/ship.sh minor            # or patch or major. Review the preview and confirm once.
scripts/ship.sh --resume         # continue after a failed push, CI, packaging or publishing
```

In addition to the build requirements, install [cargo-release](https://github.com/crate-ci/cargo-release)
and [gh](https://cli.github.com). Git and gh need push access to Pail and the Homebrew tap.
See [scripts/package.sh](scripts/package.sh) for Developer ID and notarization setup.

After confirmation, the script runs the checks, pushes the version commit and tag
together, waits for CI on that commit, and signs and notarizes the universal app.
Approve the macOS Keychain prompt if it appears. The script verifies the draft ZIP
before publishing, then downloads and verifies the public app before updating the tap.
Both working directories stay untouched. Fetch the new release when you're ready.

Builds are cached in `target/ship/build`. Keep `target/ship` intact while a release
is pending. After fixing a failure, use `--resume` in the same checkout. It checks
the saved commit, tag, and archive digest before continuing. If GitHub's main or
tag changed, inspect the remote history before proceeding.

The launcher runs a standalone [Rust crate](xtask/Cargo.toml) with its own lockfile.
Its dependencies stay out of the Pail app. Run `cargo test --locked --manifest-path xtask/Cargo.toml`
to exercise the release flow with real Git and cargo-release, disposable local
remotes, and simulated GitHub and signing services.

## License

MIT. See [LICENSE](LICENSE). The release app carries the licenses of everything compiled into it
in `Contents/Resources/THIRD_PARTY_NOTICES.txt`; Help → Third-Party Notices opens it.

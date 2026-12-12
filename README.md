# Pail

[![CI](https://github.com/ryanmercadante/pail/actions/workflows/ci.yml/badge.svg)](https://github.com/ryanmercadante/pail/actions/workflows/ci.yml)

A native macOS app for [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (the `sbx` CLI).
Pick a repo, start a coding agent in a sandbox, and come back tomorrow to reopen the same sandbox
in two clicks.

Pail runs `sbx` for you; your sandboxes, and the agents' sign-ins, stay with `sbx`. API keys go
to `sbx` directly, and Pail never stores them.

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

Then:

```sh
cargo test
scripts/package.sh --local  # the universal release app, signed ad hoc for this Mac, in target/release
scripts/package.sh --debug  # a debug app in target/debug, for trying changes
```

`scripts/package.sh` with no option builds the app to share: signed with a Developer ID,
notarized, and zipped. The top of the script says what that needs.

rustup installs the pinned toolchain and both macOS targets from `rust-toolchain.toml`.

## Releasing

With [cargo-release](https://github.com/crate-ci/cargo-release) and [gh](https://cli.github.com):

```sh
cargo release patch --execute   # or minor, major: tests, bumps, commits, tags and pushes
scripts/release.sh              # builds, publishes the GitHub Release, updates the Homebrew cask
```

`release.toml` and the top of `scripts/release.sh` say what each step does and checks.

## License

MIT. See [LICENSE](LICENSE). The release app carries the licenses of everything compiled into it
in `Contents/Resources/THIRD_PARTY_NOTICES.txt`; Help → Third-Party Notices opens it.

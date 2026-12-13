#!/bin/sh
set -eu
case "${PAIL_TAP:-}" in
    ""|/*) ;;
    *) export PAIL_TAP="$PWD/$PAIL_TAP" ;;
esac
cd "$(dirname "$0")/.."
exec cargo run --quiet --locked --manifest-path xtask/Cargo.toml -- "$@"

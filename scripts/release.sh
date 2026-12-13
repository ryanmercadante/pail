#!/bin/sh
# For an existing tag pushed by cargo-release. New releases use scripts/ship.sh.
set -eu
exec "$(dirname "$0")/ship.sh" --tagged

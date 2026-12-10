#!/bin/sh
# The debug build as target/debug/Pail.app, to open from Finder. See package.sh.
exec sh "$(dirname "$0")/package.sh" --debug

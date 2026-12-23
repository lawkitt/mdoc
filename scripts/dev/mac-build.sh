#!/usr/bin/env bash
# Usage: scripts/dev/mac-build.sh cargo build --locked -p mdoc
# Also used by just. Don't hand the lock to a compiler or simulator daemon
# that could keep it after the build, or try to take it again in nested jobs.
if [[ $OSTYPE != darwin* || ${MDOC_MAC_BUILD_LOCKED:-} == 1 ]]; then
  exec "$@"
fi
cwd=$PWD
source "$(dirname "$0")/../lib.sh"
cd "$cwd"
mac_build_lock wait
export MDOC_MAC_BUILD_LOCKED=1
"$@" 9>&-

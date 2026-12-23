#!/usr/bin/env bash
# Usage: scripts/ci/ci-mac-ios.sh unit | ui | all
# The queue's iOS parts, serially on the Mac. MDOC_XCODE=builds replays
# Nightly (all, timing on). No status writes here. Exit 75 leaves the
# decision to hosted CI when this Mac cannot run the requested tests.
if [[ $OSTYPE == darwin* && ${MDOC_MAC_BUILD_LOCKED:-} != 1 ]]; then
  exec "$(dirname "$0")/../dev/mac-build.sh" bash "$0" "$@"
fi
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

case "${1:-}" in
  unit | ui | all) ;;
  *) die "usage: scripts/ci/ci-mac-ios.sh unit | ui | all" ;;
esac
unset TEST_RUNNER_MDOC_TIMING_TESTS
case "${MDOC_XCODE:-}" in
  '') ;; # Mac compiler, queue runtime
  builds) export TEST_RUNNER_MDOC_TIMING_TESTS=1 ;;
  *) die "leave MDOC_XCODE unset for the queue or use builds for Nightly" ;;
esac
load_tools

unavailable() {
  echo "mac-ios: $*" >&2
  exit 75
}

# A cold ios-core can fetch pinned dependencies. The simulator runs on
# fixtures. Never let toolchain setup install a runtime or choose a device.
developer=$(scripts/ios/ios-toolchain.sh --no-simulator) || unavailable "need Xcode $XCODE_VERSION"
export DEVELOPER_DIR=${developer#DEVELOPER_DIR=}
runtime=$(ios_sim_runtime) || unavailable "cannot list Simulator runtimes"
[ -n "$runtime" ] || unavailable "need installed iOS $IOS_SIM_RUNTIME ($IOS_SIM_RUNTIME_BUILD)"
skip=$(bash scripts/ci/quarantine.sh ios)
if ! scripts/ios/build-ios-core.sh --fetch; then
  echo "mac-ios: retrying dependency fetch"
  scripts/ios/build-ios-core.sh --fetch || unavailable "could not fetch the pinned dependencies"
fi
CARGO_NET_OFFLINE=true just ios-core
scripts/ios/ios-core-cache.sh check
just --no-deps ios-app

# Same first-test deadline as ios-test-part.sh. Only watch this run's
# bundle and direct child. The queue runner owns the entire process group.
started() {
  grep -qs "^Test Case '.*' started" "$1"/run.xcresult/Staging/*/Diagnostics/*/*/StandardOutputAndStandardError*.txt
}

watch_start() {
  local start=$SECONDS
  while ! started "$2"; do
    if [ $((SECONDS - start)) -ge "${MDOC_IOS_FIRST_TEST_LIMIT:-300}" ]; then
      : >"$2/hung"
      kill -TERM "$1" 2>/dev/null || return 0
      sleep 10
      kill -KILL "$1" 2>/dev/null || true
      return
    fi
    sleep 1
  done
}

# Each part owns one disposable device. Passing its UDID also prevents a
# same-named personal device from matching the destination. Keep its result
# outside DerivedData so a previous checkout can never satisfy the gate.
part() (
  local target=$1 dir id='' created pid watcher='' rc=0
  shift
  dir=$(mktemp -d "${TMPDIR:-/tmp}/mdoc-ios.XXXXXXXX") || unavailable "no temporary directory"
  # shellcheck disable=SC2317,SC2329 # called by the EXIT trap
  cleanup() {
    if [ -n "$id" ]; then
      xcrun simctl shutdown "$id" >/dev/null 2>&1 || true
      if xcrun simctl delete "$id"; then
        [ -z "${MDOC_CI_DEVICE_FILE:-}" ] || rm -f "$MDOC_CI_DEVICE_FILE"
      else
        echo "mac-ios: failed to remove Simulator $id" >&2
      fi
    fi
    rm -rf "${dir:?}"
  }
  trap cleanup EXIT
  trap 'exit 75' HUP INT TERM
  created=$(xcrun simctl create "mdoc-ci-${dir##*/}" com.apple.CoreSimulator.SimDeviceType.iPhone-17 "${runtime%% *}") ||
    unavailable "cannot create iPhone 17"
  [[ $created =~ ^[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}$ ]] || unavailable "no Simulator UDID"
  id=$created
  if [ -n "${MDOC_CI_DEVICE_FILE:-}" ]; then
    printf '%s %s\n' "$id" "mdoc-ci-${dir##*/}" >"$MDOC_CI_DEVICE_FILE"
  fi
  perl -e 'alarm 300; exec @ARGV or exit 127' xcrun simctl bootstatus "$id" -b >/dev/null || unavailable "cannot boot $id"

  echo "mac-ios: $target on $id, iOS $IOS_SIM_RUNTIME"
  # The validated quarantine list contains one -skip-testing:... per line.
  # shellcheck disable=SC2086
  xcodebuild -project apps/ios/mdoc.xcodeproj -scheme mdoc -quiet \
    -derivedDataPath target/ios/DerivedData -destination "platform=iOS Simulator,id=$id" \
    -parallel-testing-enabled NO -resultBundlePath "$dir/run.xcresult" \
    test-without-building "-only-testing:$target" $skip "$@" &
  pid=$!
  if [ "$target" = mdocUITests ]; then
    watch_start "$pid" "$dir" &
    watcher=$!
  fi
  wait "$pid" || rc=$?
  if [ -n "$watcher" ]; then
    kill "$watcher" 2>/dev/null || true
    wait "$watcher" 2>/dev/null || true
  fi
  if [ "$rc" -ne 0 ]; then
    if [ "$target" = mdocUITests ] &&
      { { [ -f "$dir/hung" ] && ! started "$dir"; } || python3 scripts/ios/ios-failed-tests.py runner "$dir"; }; then
      [ "${retried:-no}" = no ] || unavailable "UI test runner failed to start twice"
      echo "mac-ios: retrying UI startup on a fresh simulator"
      cleanup
      trap - EXIT
      retried=yes part "$target" "$@"
      exit 0
    fi
    python3 scripts/ios/ios-failed-tests.py part "$target" failure "$dir"
    die "$target failed"
  fi
  xcrun xcresulttool get test-results summary --path "$dir/run.xcresult" |
    python3 -c '
import json, sys
r = json.load(sys.stdin)
d, = r["devicesAndConfigurations"]
device = d["device"]
if (device["deviceId"] != sys.argv[1] or device["osBuildNumber"] != sys.argv[2]
        or r["result"] != "Passed" or r["failedTests"] != 0 or r["passedTests"] < 1):
    sys.exit("expected passing tests on the requested Simulator")
print("mac-ios: %d passed, %d skipped" % (r["passedTests"], r["skippedTests"]))
' "$id" "$IOS_SIM_RUNTIME_BUILD" || unavailable "could not confirm $target results"
  if [ "$target" = mdocUITests ]; then
    python3 scripts/ios/ios-failed-tests.py part ui success "$dir"
  fi
)

# Hosted unit owns the unsigned Release build too.
if [ "$1" != ui ]; then
  part mdocTests
  just --no-deps ios-release
fi
if [ "$1" != unit ]; then
  part mdocUITests -retry-tests-on-failure -test-iterations 2
fi

#!/usr/bin/env bash
# Usage: scripts/dev/test.sh [--tier unit|app|renders|recognition|rust|scripts|quarantined]
# (`just test`, `just test-tier <tier>`)
#
# The workspace tests through cargo-nextest (.config/nextest.toml), then
# doctests, which nextest does not run. mdoc-detect's lib tests
# run in one process instead, from the binary nextest built, so its rule pack
# is built once and not in each test's process. The script suites (release,
# CI cache cleanup, the area table, the quarantine list, the merge gate, the merge-queue runner) need no build and mostly wait on fakes and timers, so they run beside
# the Rust tests instead of after them: about a minute off a Windows run
# (#240). Each suite's output is printed after the Rust tests, in order; any
# failure fails the run.
#
# With --tier, one test tier, which CI runs as its own job:
#   unit         the crates outside the app package, without the recognition
#                fixtures (mdoc-detect's lib tests in one process), and the
#                doctests
#   app          the app package's tests without the render test
#   renders      the render test
#   recognition  the recognition fixtures on their snapshots
#   rust         unit, app, renders and recognition in one nextest run (but
#                mdoc-detect's lib tests, after it in one process), then
#                the doctests: the PC's ci/windows, which leaves
#                the script suites to hosted Linux and macOS
#   scripts      the script suites and the quarantine list's expiry check
#   quarantined  only the quarantined tests (.config/quarantine.txt); reports
#                and never fails
# Without it, every tier but quarantined. Quarantined tests are left out of
# every other tier. Bash 3.2 compatible (macOS /bin/bash).
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

tier=all
case "${1:-}" in
  '') ;;
  --tier)
    tier=${2:-}
    case "$tier" in
      unit | app | renders | recognition | rust | scripts | quarantined) ;;
      *) die "unknown tier '${tier}': unit, app, renders, recognition, rust, scripts or quarantined" ;;
    esac
    ;;
  *) die "usage: scripts/dev/test.sh [--tier unit|app|renders|recognition|rust|scripts|quarantined]" ;;
esac

# Each tier's nextest filterset; `all` is their union.
renders_filter='binary_id(mdoc::headless_renders)'
recognition_filter='binary_id(mdoc-detect::recognition)'
app_filter="package(mdoc) - $renders_filter"
# mdoc-detect's lib tests: not in nextest's runs but in detect_lib's.
detect_lib_filter='binary_id(mdoc-detect)'
unit_filter="!package(mdoc) - $recognition_filter - $detect_lib_filter"
rust_filter="all() - $detect_lib_filter"

quarantined=$(bash scripts/ci/quarantine.sh filter) || die "scripts/ci/quarantine.sh: .config/quarantine.txt does not parse"

# Runs nextest over $1, without the quarantined tests; the rest are cargo's
# target options, such as --test NAME to build only that test.
nextest() {
  local filter=$1
  shift
  [ -z "$quarantined" ] || filter="($filter) - ($quarantined)"
  cargo nextest run --workspace --features headless-renders --no-tests=pass "$@" -E "$filter"
}

# mdoc-detect's lib tests in one process, so the rule pack is built once and
# not in each test's process. It runs the test binary nextest
# built: `cargo test -p mdoc-detect` would resolve other features and rebuild
# about 90 crates. Each quarantined test is skipped by its exact path, as
# nextest lists it for the quarantine filter. No per-test timeout: the job's
# is the only limit. A failure is printed as nextest prints one (`FAIL [...]
# mdoc-detect <path>`), the line the queue runner names failing tests by.
detect_lib() {
  local json bin listed path out rc=0 args=(--exact)
  json=$(cargo nextest list --workspace --features headless-renders --list-type binaries-only --message-format json) || return
  bin=$(printf '%s\n' "$json" | sed -nE 's/.*"binary-id":"mdoc-detect",[^}]*"binary-path":"([^"]*)".*/\1/p')
  if [ -z "$bin" ]; then
    echo "error: nextest lists no mdoc-detect lib test binary" >&2
    return 1
  fi
  # The JSON doubles each backslash of a Windows path.
  bin=$(printf '%b' "$bin")
  if [ -n "$quarantined" ]; then
    # Without colour: CARGO_TERM_COLOR=always would put escapes in the names.
    listed=$(cargo nextest list --workspace --features headless-renders --color never --message-format oneline \
      -E "$detect_lib_filter & ($quarantined)") || return
    while read -r _ path; do
      [ -z "$path" ] || args+=(--skip "$path")
    done <<<"$listed"
  fi
  out=$(mktemp)
  (cd crates/mdoc-detect && "$bin" "${args[@]}") 2>&1 | tee "$out" || rc=$?
  [ "$rc" -eq 0 ] || sed -nE 's/^test (.+) \.\.\. FAILED$/        FAIL [libtest] mdoc-detect \1/p' "$out"
  rm -f "$out"
  return "$rc"
}

doctests() { cargo test --doc --workspace --features headless-renders; }

suites=(release/test-release.sh ci/test-ci-cache-cleanup.sh ci/test-ci-areas.sh ci/test-quarantine.sh dev/test-tiers.sh ci/test-merge-gate.sh ci/test-queue-runner.sh ios/test-ios-build-info.sh ios/test-ios-release.sh ios/test-ios-failed-tests.sh)

# Runs one tier's commands and exits with their status; nothing else runs.
only() {
  local rc=0
  "$@" || rc=$?
  exit "$rc"
}

# shellcheck disable=SC2317,SC2329 # run through only
unit() {
  nextest "$unit_filter" && detect_lib && doctests
}

# shellcheck disable=SC2317,SC2329 # run through only
rust() {
  nextest "$rust_filter" && detect_lib && doctests
}

case "$tier" in
  unit) only unit ;;
  app) only nextest "$app_filter" ;;
  # Only the render test is built: the hosted Windows renders job builds
  # nothing else (#1243). The workspace's features stay those of every tier.
  renders) only nextest "$renders_filter" --test headless_renders ;;
  recognition) only nextest "$recognition_filter" ;;
  rust) only rust ;;
  quarantined)
    if [ -z "$quarantined" ]; then
      echo "quarantine: no tests listed"
      exit 0
    fi
    cargo nextest run --workspace --features headless-renders --no-tests=pass --no-fail-fast -E "$quarantined" ||
      echo "quarantine: some quarantined tests still fail (not a failure; see .config/quarantine.txt)"
    exit 0
    ;;
esac

# The script suites: alone for --tier scripts, beside the Rust tests for all.
tmp=$(mktemp -d)
pids=()
# shellcheck disable=SC2317,SC2329 # runs from the trap
cleanup() {
  [ "${#pids[@]}" -eq 0 ] || kill "${pids[@]}" 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT
# Suites added on their own line (snapshots fetch) merge without touching the list above.
suites+=(ci/test-snapshots-fetch.sh)
suites+=(ci/test-nightly.sh)
suites+=(release/test-rerun-no-runner.sh)
suites+=(ci/test-ci-stats.sh)
suites+=(release/test-update-check.sh)
suites+=(dev/test-fixed-delays.sh)
suites+=(dev/test-docs-lint.sh)
suites+=(dev/test-module-map.sh)
suites+=(ios/test-ios-ui-shards.sh)
suites+=(ios/test-ios-test-part.sh)
suites+=(ci/test-render-sheet.sh)
for suite in "${suites[@]}"; do
  bash "scripts/$suite" </dev/null >"$tmp/${suite//\//-}.log" 2>&1 &
  pids+=($!)
done

rc=0
bash scripts/ci/quarantine.sh check || rc=1
if [ "$tier" = all ]; then
  nextest "$rust_filter" || rc=1
  [ "$rc" -ne 0 ] || detect_lib || rc=$?
  [ "$rc" -ne 0 ] || doctests || rc=$?
fi

for i in "${!suites[@]}"; do
  echo "scripts/${suites[$i]}"
  suite_rc=0
  wait "${pids[$i]}" || suite_rc=$?
  cat "$tmp/${suites[$i]//\//-}.log"
  if [ "$suite_rc" -ne 0 ]; then
    echo "error: scripts/${suites[$i]} failed (exit $suite_rc)" >&2
    rc=1
  fi
done
pids=()
exit "$rc"

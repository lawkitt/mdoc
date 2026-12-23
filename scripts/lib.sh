# Shared helpers for the scripts under scripts/. Sourced, never executed.
# shellcheck shell=bash

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

die() {
  echo "error: $*" >&2
  exit 1
}

# Eligibility is measured per unclaimed hosted job, not from enqueue time.
# shellcheck disable=SC2034 # shared by the runner and merge gate
mac_fallback_delay=120

# A checkout-local target directory doesn't isolate CPU contention. Local
# builds share this user's lock. The fallback needs the whole Mac, and must
# return to its queue poll if busy. Keep the descriptor open in the caller:
# flock survives the Python helper and closes on exit, even after a crash.
mac_build_lock() { # try (runner) | wait (developer)
  local dir=$HOME/.cache/mdoc
  [[ $OSTYPE == darwin* && ${MDOC_MAC_BUILD_LOCKED:-} != 1 ]] || return 0
  # A build started outside just might already be using the machine.
  if [ "$1" = try ] && pgrep -u "$UID" -x 'cargo|rustc|cargo-nextest|xcodebuild' >/dev/null; then
    return 1
  fi
  mkdir -p "$dir" && exec 9>>"$dir/mac-build.lock" || return 1
  if ! python3 - "$1" <<'PYLOCK'
import fcntl, sys
runner = sys.argv[1] == "try"
mode = fcntl.LOCK_EX if runner else fcntl.LOCK_SH
try:
    fcntl.flock(9, mode | fcntl.LOCK_NB)
except BlockingIOError:
    if runner:
        sys.exit(1)
    print("mdoc: waiting for the Mac CI job to finish", file=sys.stderr)
    fcntl.flock(9, mode)
PYLOCK
  then
    exec 9>&-
    return 1
  fi
}

# The [workspace.package] version in Cargo.toml — the single source of truth.
version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]") }
    in_pkg && /^version = / { gsub(/"/, "", $3); print $3; exit }
  ' Cargo.toml
}

is_semver() {
  [[ $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$ ]]
}

# Shipped targets: macos-arm64 and windows-x64; anything else is
# reported as-is so callers can refuse it.
platform() {
  local os arch
  os=$(uname -s)
  arch=$(uname -m)
  case "$os/$arch" in
    Darwin/arm64) echo macos-arm64 ;;
    MINGW*/x86_64 | MSYS*/x86_64 | CYGWIN*/x86_64) echo windows-x64 ;;
    *) echo "$os-$arch" ;;
  esac
}

require_shipped_target() {
  case "$(platform)" in
    macos-arm64 | windows-x64) ;;
    *) die "$1 runs only on Apple Silicon macOS or Windows x64 (this is $(platform))" ;;
  esac
}

# y/N prompt; true only for y/Y. Strips the carriage return a Windows console
# appends, which would otherwise make every answer "no".
confirm() {
  local answer
  read -r -p "$1 [y/N] " answer || return 1
  answer=${answer%$'\r'}
  [[ $answer =~ ^[Yy]$ ]]
}

# Where the Android toolchain lives: ~/Library/Android on
# the Mac, ~/Android on Linux; on Windows the E: Dev Drive's E:\Android when
# there is one, else %LOCALAPPDATA%\Android. MDOC_ANDROID_HOME overrides them.
android_home() {
  if [ -n "${MDOC_ANDROID_HOME:-}" ]; then
    echo "$MDOC_ANDROID_HOME"
  elif [ "$(platform)" = macos-arm64 ]; then
    echo "$HOME/Library/Android"
  elif [ "$(platform)" = Linux-x86_64 ]; then
    echo "$HOME/Android"
  elif [ -d /e ]; then
    echo /e/Android
  else
    echo "$(cygpath -u "$LOCALAPPDATA")/Android"
  fi
}

# The pinned SDK under android_home (scripts/android/install-android-sdk.sh): Sdk on
# Windows, mdoc-sdk on macOS and Linux, where Android Studio's own SDK is
# ~/Library/Android/sdk (the same folder as Sdk on a case-insensitive disk)
# or ~/Android/Sdk.
android_sdk() {
  if [ "$(platform)" = windows-x64 ]; then
    echo "$(android_home)/Sdk"
  else
    echo "$(android_home)/mdoc-sdk"
  fi
}

# The pinned JDK under android_home (scripts/android/install-android-sdk.sh): a macOS
# JDK keeps its home inside the bundle.
android_jdk() {
  if [ "$(platform)" = macos-arm64 ]; then
    echo "$(android_home)/jdk-21/Contents/Home"
  else
    echo "$(android_home)/jdk-21"
  fi
}

# The ABI an Android emulator on this computer runs: arm64-v8a on Apple
# Silicon, whose emulator runs no x86_64 image,
# x86_64 elsewhere.
android_emulator_abi() {
  if [ "$(platform)" = macos-arm64 ]; then echo arm64-v8a; else echo x86_64; fi
}

# A path native Windows programs (cargo, clang, Gradle) read: E:/Android/...
# on Windows, unchanged elsewhere.
native_path() {
  if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi
}

# sha <1|256> <file>: the file's SHA-1 or SHA-256 in hex.
sha() {
  if command -v "sha$1sum" >/dev/null; then
    "sha$1sum" "$2" | awk '{ print $1 }'
  else
    shasum -a "$1" "$2" | awk '{ print $1 }'
  fi
}

# curl flags for large pinned downloads: a stalled transfer (under 10 KB/s for
# a minute) is dropped and retried rather than waited on forever.
CURL_PATIENT=(--fail --silent --show-error --location --connect-timeout 30
  --speed-limit 10240 --speed-time 60 --retry 5 --retry-all-errors)

# fetch_pinned <url> <size> <sha1> <file>: downloads unless a verified copy is
# there, and checks the size and SHA-1 Google publishes for its Android
# archives (it publishes no SHA-256).
fetch_pinned() {
  if [ -f "$4" ] && [ "$(wc -c <"$4" | tr -d ' ')" = "$2" ] && [ "$(sha 1 "$4")" = "$3" ]; then
    return
  fi
  echo "downloading $(basename "$1") ($(($2 / 1048576)) MiB)" >&2
  curl "${CURL_PATIENT[@]}" --output "$4.part" "$1"
  [ "$(wc -c <"$4.part" | tr -d ' ')" = "$2" ] || die "$1: size mismatch"
  [ "$(sha 1 "$4.part")" = "$3" ] || die "$1: checksum mismatch"
  mv -f "$4.part" "$4"
}

# fetch_sha256 <url> <sha256> <file>: downloads unless a verified copy is there.
fetch_sha256() {
  if [ -f "$3" ] && [ "$(sha 256 "$3")" = "$2" ]; then
    return
  fi
  curl "${CURL_PATIENT[@]}" --output "$3.part" "$1"
  [ "$(sha 256 "$3.part")" = "$2" ] || die "$1 failed its checksum"
  mv -f "$3.part" "$3"
}

# Loads scripts/tools.env into the environment, with XCODE_VERSION,
# IOS_SIM_RUNTIME and IOS_SIM_RUNTIME_BUILD the Xcode pin MDOC_XCODE names
# (ADR 0124): `tests` (hosted macos-26), `builds` (hosted xcode-27), or
# unset, a Mac's: the builds' Xcode on the tests' runtime.
load_tools() {
  set -a
  # shellcheck source=tools.env
  source scripts/tools.env
  # shellcheck disable=SC2034 # exported (set -a) for the iOS scripts
  case "${MDOC_XCODE:-}" in
    tests) ;;
    builds)
      XCODE_VERSION=$XCODE_BUILDS_VERSION
      IOS_SIM_RUNTIME=$IOS_SIM_BUILDS_RUNTIME
      IOS_SIM_RUNTIME_BUILD=$IOS_SIM_BUILDS_RUNTIME_BUILD
      ;;
    '') XCODE_VERSION=$XCODE_BUILDS_VERSION ;;
    *) die "MDOC_XCODE is tests, builds or unset, not $MDOC_XCODE" ;;
  esac
  set +a
}

# The iOS Simulator runtime the iOS job tests on, as `<identifier> <version>`:
# the available one whose build is IOS_SIM_RUNTIME_BUILD and whose
# major.minor is IOS_SIM_RUNTIME (scripts/tools.env), or nothing. The same
# build on CI and on a Mac (#654).
ios_sim_runtime() {
  xcrun simctl list runtimes -j | python3 -c '
import json, sys
build, want = sys.argv[1], sys.argv[2].split(".")[:2]
for r in json.load(sys.stdin)["runtimes"]:
    if (r.get("platform") == "iOS" and r.get("isAvailable")
            and r.get("buildversion") == build
            and r["version"].split(".")[:2] == want):
        print(r["identifier"], r["version"])
        break
' "$IOS_SIM_RUNTIME_BUILD" "$IOS_SIM_RUNTIME"
}

# --- areas ---------------------------------------------------------

# A GitHub filter glob as an anchored extended regex: ** crosses directories,
# * and ? do not.
glob_regex() {
  local glob_re
  set_glob_re "$1"
  printf '%s' "$glob_re"
}

# The same, into the caller's glob_re, without a subshell: on Windows each
# one is a process, and changed_areas reading the table's 60-odd lines that
# way took 5 s a call on an idle PC and over 20 s beside nextest, which is
# where the script suites' time went there.
set_glob_re() {
  local glob=$1 re='' c i=0
  while [ "$i" -lt "${#glob}" ]; do
    c=${glob:i:1}
    if [ "${glob:i:3}" = '**/' ]; then
      re+='(.*/)?'
      i=$((i + 3))
      continue
    elif [ "${glob:i:2}" = '**' ]; then
      re+='.*'
      i=$((i + 2))
      continue
    fi
    case "$c" in
      '*') re+='[^/]*' ;;
      '?') re+='[^/]' ;;
      . | \\ | + | '(' | ')' | '|' | ^ | '$' | '{' | '}' | '[' | ']') re+="\\$c" ;;
      *) re+=$c ;;
    esac
    i=$((i + 1))
  done
  glob_re="^$re\$"
}

# The areas the files on stdin touch, NUL-separated as `git diff -z` prints
# them (newline-separated output quotes unusual names, which would then match
# no line), by the area table given as text (scripts/ci/ci-areas.txt): each
# file takes the areas of the table's first line that matches it, desktop
# when none does. A table with CRLF line endings reads the same. Prints them on one line in
# the order core, desktop, recognition, ios, android, ci; core brings in every
# area. Nothing
# (an empty line) when every file is in no area (docs only); every area for
# an empty list of files.
#
# An area name this reader does not know (a newer table, read by an older
# gate or PC runner) makes its line core, so the file runs every job rather
# than none.
changed_areas() { # table-text
  local areas glob f i match seen=' ' a out='' glob_re
  local -a line_areas=() line_res=()
  while read -r areas glob _; do
    case "$areas" in '' | '#'*) continue ;; esac
    [ -n "$glob" ] || die "area table: no glob after '$areas'"
    for a in ${areas//,/ }; do
      case "$a" in none | core | desktop | recognition | ios | android | ci) ;; *) areas=core ;; esac
    done
    line_areas+=("$areas")
    set_glob_re "$glob"
    line_res+=("$glob_re")
  done <<<"${1//$'\r'/}"
  while IFS= read -r -d '' f; do
    [ -n "$f" ] || continue
    match=desktop
    for i in "${!line_res[@]}"; do
      if [[ $f =~ ${line_res[i]} ]]; then
        match=${line_areas[i]}
        break
      fi
    done
    seen+="${match//,/ } "
  done
  [ "$seen" != ' ' ] || seen=' core '
  [[ $seen != *' core '* ]] || seen=' core desktop recognition ios android ci '
  for a in core desktop recognition ios android ci; do
    [[ $seen != *" $a "* ]] || out+="${out:+ }$a"
  done
  echo "$out"
}

# True when the areas list ($2, from changed_areas) runs area $1's job.
affects() { [[ " $2 " == *" $1 "* ]]; }

# The jobs a queue commit needs, from its areas: macos, windows, ios,
# detection, scripts. Android is paused (#1610): an android-area change
# needs no job, and merge-gate.sh names it paused. merge-gate.sh waits for
# these and queue.yml (scripts/ci/ci-areas.sh --queue) starts them, so the two
# agree. The fixtures alone need only the detection gate; it decides itself
# whether recognition changed. App-only desktop changes skip detection.
# The CI machinery needs only the script suites
# (ci/scripts), which ci/macos runs too, so a desktop change does not add it.
needed_jobs() { # areas
  local a=$1 out=''
  if affects desktop "$a"; then out+=' macos windows'; fi
  if affects ios "$a"; then out+=' ios'; fi
  if affects recognition "$a"; then out+=' detection'; fi
  if affects ci "$a" && ! affects desktop "$a"; then out+=' scripts'; fi
  echo "${out# }"
}

# The areas between two commits, by this checkout's table.
# Whether the files on stdin (NUL-separated) are a docs-only change by the
# area table given as text: 1 to 299 of them (GitHub's compare and commit
# file lists stop at 300) and none in an area. A merge-queue commit whose own
# change, against its one parent (the entry ahead, or main), is docs only
# needs no job (scripts/ci/README.md, "Docs-only changes"): the entry ahead
# passes on its own commit before either merges (the ruleset's ALLGREEN).
# ci-areas.sh --queue, merge-gate.sh and queue-runner.sh read it alike.
docs_only() { # table-text
  local files n
  files=$(tr '\0' '\n')
  n=$(grep -c . <<<"$files") || n=0
  [ "$n" -gt 0 ] && [ "$n" -lt 300 ] || return 1
  [ -z "$(grep . <<<"$files" | tr '\n' '\0' | changed_areas "$1")" ]
}

diff_areas() { # from to
  local table
  table=$(cat scripts/ci/ci-areas.txt)
  git diff --no-renames --name-only -z "$1" "$2" | changed_areas "$table"
}

# Whether one of the files on stdin (NUL-separated, as changed_areas reads
# them) takes area $1 from its own line of the table given as text. Core
# lists every area, so a core change alone has none of its own.
own_area() { # area table-text
  local areas
  # Without core's lines a core file is desktop; an empty list is still core.
  areas=$(changed_areas "$(tr -d '\r' <<<"$2" | awk '$1 !~ /(^|,)core(,|$)/')")
  affects "$1" "$areas" && ! affects core "$areas"
}

# Whether a PR head runs the detection gate: true when one of the files on
# stdin is on the table's recognition lines, the fixtures', recognition
# code's, resources' or gate machinery's. A core change alone runs it only
# in the queue; app-only desktop changes skip it.
# ci.yml's areas job (scripts/ci/ci-areas.sh --github) starts the head run and
# merge-gate.sh waits for it.
head_detection() { own_area recognition "$1"; } # table-text

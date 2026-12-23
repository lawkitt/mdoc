#!/usr/bin/env bash
# Usage: scripts/ci/test-queue-runner.sh
#
# The merge-queue runner (scripts/queue-runner.sh) against a local origin
# with queue branches, a fake gh that lists them from that origin and keeps
# commit statuses in a file, and a fake just; no network, builds or real
# statuses. Bash 3.2 compatible (macOS /bin/bash runs it).
# Checks given to eval expand when they run; the subshells test functions
# with their own settings.
# shellcheck disable=SC2016,SC2030,SC2031
# shellcheck source=../lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
# A real runner's job runs this too: start from no runner settings.
unset "${!QUEUE_CI_@}" "${!LOCAL_CI_@}"
# The thread caps the Windows job's test step sets itself, and Gradle's home.
export MDOC_MAC_BUILD_LOCKED=1 # fakes must never compete for real build slots
unset CARGO_BUILD_JOBS NEXTEST_TEST_THREADS RUST_TEST_THREADS GRADLE_USER_HOME
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failures=0 skipped=0
# How long a fake runner, or an output it is waited for, may take before it
# counts as hung: every wait ends as soon as its condition holds, so this
# only bounds a hang. A loaded PC (two runners beside a full `just test`)
# took a runner past the 5 minutes once allowed (#661).
wait_s=${QUEUE_TEST_WAIT_S:-900}
# Set while the runner the next checks read has missed its limit: they are
# skipped, not failed, so one hang reads as one failure.
skip_why=''

check() { # description command...
  local what=$1
  shift
  if [ -n "$skip_why" ]; then
    echo "skip: $what ($skip_why)"
    skipped=$((skipped + 1))
  elif "$@"; then
    echo "ok: $what"
  else
    echo "FAIL: $what" >&2
    failures=$((failures + 1))
  fi
}

not() { ! "$@"; }

# Waits until the command holds, for at most wait_s. False if it never did.
wait_for() { # command...
  local end=$(($(date +%s) + wait_s))
  until "$@"; do
    [ "$(date +%s)" -lt "$end" ] || return 1
    sleep 0.5
  done
}

exited() { ! kill -0 "$1" 2>/dev/null; }

# Stops a runner that missed its limit; a stopped one ignores TERM.
stop_runner() { # pid
  kill -TERM "$1" 2>/dev/null || true
  kill -CONT "$1" 2>/dev/null || true
  for _ in $(seq 1 30); do
    exited "$1" && break
    sleep 0.5
  done
  kill -KILL "$1" 2>/dev/null || true
  wait "$1" 2>/dev/null || true
}

# One failure for a runner that missed its limit, with its log's last
# lines; the checks after it skip until the next runner starts.
missed() { # runner what-it-did-not-do log
  {
    echo "FAIL: $1 did not $2 within ${wait_s}s (QUEUE_TEST_WAIT_S); the last 40 lines of its log:"
    tail -n 40 "$3" | sed 's/^/    /'
  } >&2
  failures=$((failures + 1))
  skip_why="$1 missed its limit"
}

# A time $1 days ago, as touch -t takes it.
days_ago() { date -v-"$1"d +%Y%m%d%H%M 2>/dev/null || date -d "$1 days ago" +%Y%m%d%H%M; }
# A time $1 minutes ago, as touch -t takes it.
mins_ago() { date -v-"$1"M +%Y%m%d%H%M 2>/dev/null || date -d "$1 minutes ago" +%Y%m%d%H%M; }

# --- functions ------------------------------------------------------------------

(
  # Its own count, which the parent adds.
  failures=0
  export QUEUE_RUNNER_SOURCED=1
  # shellcheck source=../queue-runner.sh
  source scripts/queue-runner.sh
  check "the steps read as their commands" [ "$(label setup), $(label lint), $(label test), $(label android)" = "scripts/setup.sh, just lint, just test-tier rust, just android" ]
  check "durations read as minutes and seconds" [ "$(duration 1805)" = 30m05s ]
  for j in windows android macos; do
    (
      # Not /e/ci: on the PC that is the installed runners' home, whose
      # runner.env config() reads.
      export QUEUE_CI_JOB=$j LOCAL_CI_HOME=/nonexistent/ci LOCAL_CI_URL=https://pc.example/ci
      config
      case "$j" in
        windows) want="ci/windows desktop setup lint test 1800" ;;
        macos) want="ci/macos (Mac) desktop setup lint scripts ffi test 3600" ;;
        *) want="ci/android android setup android 2400" ;;
      esac
      check "the $j job's context, area, steps and limit" [ "$context $area $steps $limit_s" = "$want" ]
      check "its own home, output and link" \
        [ "$home $out $url" = "/nonexistent/ci/queue-$j /nonexistent/ci/out/queue-$j https://pc.example/ci/queue-$j" ]
      check "a 4-minute heartbeat, 40 GB floor, 60 GB target/, 20 GB of output" \
        [ "$heartbeat_s $min_free_gb $target_max_gb $out_max_kb" = "240 40 60 $((20 * 1048576))" ]
    )
  done
  check "no job is refused" eval '! (QUEUE_CI_JOB=linux config) 2>/dev/null'

  # nextest's failing tests, once each, without colours, retry counts or its
  # progress counter, which it pads with spaces ("( 958/1944)").
  esc=$(printf '\033')
  {
    echo "        PASS [   0.010s] mdoc-core tests::fine"
    echo "        FAIL [   0.010s] mdoc-core tests::broken"
    echo "${esc}[31;1m        FAIL${esc}[0m [   0.020s] (1/2) mdoc workspace::tests::flaky"
    echo "     TIMEOUT [ 120.000s] ( 958/1944) mdoc workspace::tests::slow"
    echo "        FAIL [   0.010s] mdoc-core tests::broken"
  } >"$tmp/nextest.log"
  check "the failing tests are named once each" \
    [ "$(failed_tests "$tmp/nextest.log" | LC_ALL=C sort | tr '\n' ,)" = "mdoc workspace::tests::flaky,mdoc workspace::tests::slow,mdoc-core tests::broken," ]

  # Gradle's JUnit XML: <testcase> as `/>`, ` />` and `>`, a failure and an
  # error inside the last kind, passing JVM tests elsewhere.
  mkdir -p "$tmp/gradle/connected" "$tmp/gradle/unit"
  cat >"$tmp/gradle/connected/TEST-mdoc-ci(AVD) - 16-_app-.xml" <<'XML'
<?xml version='1.0' encoding='UTF-8' ?>
<testsuite name="io.github.lawkitt.mdoc.IdentitiesTest" tests="4" failures="1" errors="1">
  <testcase name="aTapOpensAnIdentity" classname="io.github.lawkitt.mdoc.IdentitiesTest" time="1.2"/>
  <testcase name="aLongPressKeepsAllOfAnIdentity" classname="io.github.lawkitt.mdoc.IdentitiesTest" time="10.1">
    <failure>androidx.compose.ui.test.ComposeTimeoutException: Condition still not satisfied after 10000 ms</failure>
  </testcase>
  <testcase name="aSwipeKeeps" classname="io.github.lawkitt.mdoc.IdentitiesTest" time="0.3" />
  <testcase name="pasteFillsTheText" classname="io.github.lawkitt.mdoc.PasteSheetTest" time="0.4">
    <error message="null">java.lang.NullPointerException</error>
  </testcase>
</testsuite>
XML
  printf '%s\n' '<testsuite tests="1" failures="0">' '  <testcase name="parity" classname="io.github.lawkitt.mdoc.CoreParityTest" time="0.1"/>' '</testsuite>' \
    >"$tmp/gradle/unit/TEST-io.github.lawkitt.mdoc.CoreParityTest.xml"
  check "Gradle's failing tests are named from its XML" \
    [ "$(gradle_failed_tests "$tmp/gradle/connected" "$tmp/gradle/unit" "$tmp/gradle/none" | tr '\n' ,)" = \
    "android:io.github.lawkitt.mdoc.IdentitiesTest#aLongPressKeepsAllOfAnIdentity,android:io.github.lawkitt.mdoc.PasteSheetTest#pasteFillsTheText," ]
  check "and none from folders Gradle did not write" [ -z "$(gradle_failed_tests "$tmp/gradle/none")" ]

  # A failed job's summary ends with its log's last 60 lines, plain.
  mkdir -p "$tmp/excerpt"
  {
    seq 1 100
    echo "${esc}[31mFAILURE${esc}[0m: Build failed with an exception.$(printf '\r')"
  } >"$tmp/excerpt/log.txt"
  log_excerpt "$tmp/excerpt" >"$tmp/excerpt.txt"
  check "the log excerpt is its last 60 lines" \
    eval '[ "$(wc -l <"$tmp/excerpt.txt" | tr -d " ")" = 61 ] && [ "$(sed -n 2p "$tmp/excerpt.txt")" = 42 ]'
  check "without colours or carriage returns" [ "$(tail -n 1 "$tmp/excerpt.txt")" = "FAILURE: Build failed with an exception." ]

  # Output: older than 7 days goes, then the oldest while over the size.
  # shellcheck disable=SC2034 # read by prune_out
  out=$tmp/prune keep_days=7 out_max_kb=700
  for d in old a b c; do
    mkdir -p "$out/$d"
    head -c 307200 /dev/zero >"$out/$d/log.txt"
  done
  echo heartbeat >"$out/status.txt"
  touch -t "$(days_ago 8)" "$out/old"
  touch -t "$(days_ago 3)" "$out/a"
  touch -t "$(days_ago 2)" "$out/b"
  touch -t "$(days_ago 1)" "$out/c"
  prune_out >"$tmp/prune.log"
  check "output older than 7 days is deleted" [ ! -e "$out/old" ]
  check "then the oldest folder while the output is over its size" [ ! -e "$out/a" ]
  check "and no more" eval '[ -d "$out/b" ] && [ -d "$out/c" ] && [ -f "$out/status.txt" ]'
  check "each deletion is logged" [ "$(grep -c '^.* deleting ' "$tmp/prune.log")" = 2 ]

  # The done list: read once (a CRLF file reads the same), asked from
  # memory, cut to its last 500 past 1000.
  # shellcheck disable=SC2034 # read by read_done and mark_done
  state=$tmp/done-state
  mkdir -p "$state"
  seq 1 999 | sed 's/$/\r/' >"$state/done"
  read_done
  check "a commit in the done file is done" is_done 999
  check "part of one is not" not is_done 00
  check "nor one not in it" not is_done abc
  mark_done abc
  check "a commit marked done is, in memory and in the file" eval 'is_done abc && [ "$(tail -n 1 "$state/done")" = abc ]'
  mark_done def
  check "past 1000 commits the list keeps its last 500" \
    eval '[ "$(wc -l <"$state/done" | tr -d " ")" = 500 ] && is_done def && is_done abc && is_done 502 && ! is_done 501'
  # Without date where bash has the time itself (5.0 on).
  # The hour before or after the line, should it be written as one ends.
  # shellcheck disable=SC2034 # read in the eval
  hour=$(date -u +%Y-%m-%dT%H) line=$(log said) hour_after=$(date -u +%Y-%m-%dT%H)
  check "a log line starts with the time in UTC" \
    eval '[[ $line =~ ^20[0-9]{2}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\ said$ ]] &&
    { [ "${line:0:13}" = "$hour" ] || [ "${line:0:13}" = "$hour_after" ]; }'

  # status.txt while the queue cannot be read, then once it can.
  # shellcheck disable=SC2034 # read by write_status
  out=$tmp/status context=ci/windows run_pid='' queued='' waiting='' update_failed='' unsettled='' checkout_failed=''
  # Not checked yet: the tailnet checks are below.
  # shellcheck disable=SC2034
  tailnet="" tailnet_at=$(date +%s) tailnet_s=600
  mkdir -p "$out"
  # shellcheck disable=SC2034
  offline_since=1 offline_at=2026-11-04T02:29:00Z offline_why="could not list the queue on GitHub"
  write_status
  check "an unreadable queue is not shown as empty" grep -q "^queue: unknown (nothing known)" "$out/status.txt"
  check "status.txt says since when GitHub cannot be read" \
    grep -q "^offline: could not list the queue on GitHub since 2026-11-04T02:29:00Z; no status can be posted" "$out/status.txt"
  offline_since=''
  write_status
  check "and stops once it can" eval 'grep -q "^queue: empty" "$out/status.txt" && ! grep -q "^offline:" "$out/status.txt"'
  # A status.txt that cannot be replaced (on the PC, the results server held
  # it open: #1554) is written in place; one that cannot be written either
  # is skipped with a warning. Never fatal.
  # shellcheck disable=SC2034 # read by publish_status
  tick_s=5 offline_since=1
  # The output, captured whole: grep -q in a pipe ends it early (pipefail).
  # shellcheck disable=SC2329 # mv, called by publish_status
  said=$( (
    mv() { return 1; }
    write_status
    echo "went on"
  ) 2>&1)
  check "a status.txt that cannot be replaced is written in place" \
    eval '[ "$said" = "went on" ] && grep -q "^offline:" "$out/status.txt" && [ ! -e "$out/.status.txt" ]'
  # shellcheck disable=SC2034 # read by write_status
  offline_since=''
  mv "$out/status.txt" "$tmp/status.kept"
  mkdir -p "$out/status.txt/held"
  # shellcheck disable=SC2329,SC2034 # mv, called by publish_status; said, in the eval
  said=$( (
    mv() { return 1; }
    write_status
    echo "went on"
  ) 2>&1)
  check "one that cannot be written either does not end the runner, and says so" \
    eval '[[ $said == *"warning: could not write status.txt"* ]] && [ "${said##*$'"'\\n'"'}" = "went on" ]'
  rm -rf "$out/status.txt"
  mv "$tmp/status.kept" "$out/status.txt"

  # The tailnet page: a fake tailscale whose serve config has /ci (beside
  # another app's path), or not.
  # shellcheck disable=SC2034 # read by check_tailnet
  tailnet='' tailnet_at=0 tailnet_s=600 net_s=5 tailscale_cmd=$tmp/fake-tailscale
  cat >"$tailscale_cmd" <<EOF
#!/usr/bin/env bash
echo "\$*" >>"$tmp/tailscale.log"
[ ! -e "$tmp/serve-off" ] || { echo '{}'; exit 0; }
echo '{"Web":{"pc.example.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"},"/ci":{"Proxy":"http://127.0.0.1:8787"}}}}}'
EOF
  chmod +x "$tailscale_cmd"
  touch "$tmp/serve-off"
  write_status
  check "status.txt says when the tailnet does not serve /ci" grep -qx "tailnet: /ci not served" "$out/status.txt"
  rm -f "$tmp/serve-off"
  write_status
  check "and checks again at most every 10 minutes" \
    eval 'grep -qx "tailnet: /ci not served" "$out/status.txt" && [ "$(wc -l <"$tmp/tailscale.log" | tr -d " ")" = 1 ]'
  tailnet_at=$(($(date +%s) - 600))
  write_status
  check "then sees /ci served again" eval '! grep -q "^tailnet:" "$out/status.txt" && [ "$(sort -u "$tmp/tailscale.log")" = "serve status --json" ]'
  tailscale_cmd=$tmp/no-tailscale tailnet_at=0
  write_status
  check "with no tailscale (macOS and Linux) it says nothing" not grep -q "^tailnet:" "$out/status.txt"

  # A .git/index.lock over 10 minutes old is removed, logged; a younger one
  # stays (#1245).
  # A stand-in for the PC's process list: a job's git checkout that started
  # at the time in $tmp/procs-git, if it has one.
  cat >"$tmp/procs" <<EOF
#!/usr/bin/env bash
[ "\$1" = git ] && [ -s "$tmp/procs-git" ] || exit 0
echo "77 \$(cat "$tmp/procs-git") C:/Git/mingw64/bin/git.exe checkout --quiet --force --detach abc"
EOF
  chmod +x "$tmp/procs"
  # shellcheck disable=SC2034 # read by stale_index_lock
  checkout=$tmp/locked stale_lock_s=600 procs_cmd=$tmp/procs
  mkdir -p "$checkout/.git" "$tmp/lockjob"
  : >"$checkout/.git/index.lock"
  touch -t "$(mins_ago 15)" "$checkout/.git/index.lock"
  echo $(($(date +%s) - 1200)) >"$tmp/procs-git"
  stale_index_lock "$tmp/lockjob" >"$tmp/lockjob/log.txt"
  check "an old lock is left while a job's git checkout older than it runs" \
    eval '[ -e "$checkout/.git/index.lock" ] && [ ! -e "$tmp/lockjob/summary.txt" ] && grep -q "older than it still runs; left" "$tmp/lockjob/log.txt"'
  # A git checkout that started after the lock is not its owner.
  echo $(($(date +%s) - 60)) >"$tmp/procs-git"
  : >"$checkout/.git/index.lock"
  touch -t "$(mins_ago 15)" "$checkout/.git/index.lock"
  stale_index_lock "$tmp/lockjob" >"$tmp/lockjob/log.txt"
  check "a stale index.lock is removed" [ ! -e "$checkout/.git/index.lock" ]
  check "saying so in the summary and the log" eval 'grep -qx "upkeep: removed a stale index.lock (age 1[56] min)" "$tmp/lockjob/summary.txt" &&
    grep -q "upkeep: removed a stale index.lock (age 1[56] min)" "$tmp/lockjob/log.txt"'
  rm -f "$tmp/lockjob/summary.txt"
  : >"$checkout/.git/index.lock"
  touch -t "$(mins_ago 5)" "$checkout/.git/index.lock"
  stale_index_lock "$tmp/lockjob" >/dev/null
  check "a younger one is left, and nothing said" eval '[ -e "$checkout/.git/index.lock" ] && [ ! -e "$tmp/lockjob/summary.txt" ]'

  # A failed checkout's status names git's first error.
  mkdir -p "$tmp/why"
  printf '%s\n' "warning: failed to remove a.lock: Invalid argument" \
    "fatal: Unable to create 'E:/ci/queue-windows/mdoc/.git/index.lock': File exists." >"$tmp/why/.checkout-err"
  check "a failed checkout names git's first error" \
    [ "$(checkout_reason "$tmp/why")" = ": fatal: Unable to create '.git/index.lock': File exists." ]
  echo "upkeep: removed a stale index.lock (age 600 min)" >"$tmp/why/summary.txt"
  check "and says when a stale lock was removed before it" \
    [ "$(checkout_reason "$tmp/why")" = " (stale lock removed, still failing: fatal: Unable to create '.git/index.lock': File exists.)" ]
  rm -f "$tmp/why/summary.txt"
  echo "warning: failed to remove apps/android/.gradle/9.8.2/fileHashes/fileHashes.lock: Invalid argument" >"$tmp/why/.checkout-err"
  check "or its first line when it has no error" \
    [ "$(checkout_reason "$tmp/why")" = ": warning: failed to remove apps/android/.gradle/9.8.2/fileHashes/fileHashes.lock: Invalid argument" ]
  echo "fatal: Unable to create '/private/var/folders/x/ci/queue-fresh/mdoc/.git/index.lock': File exists." >"$tmp/why/.checkout-err"
  check "a path in .git/ reads from the checkout" \
    [ "$(checkout_reason "$tmp/why")" = ": fatal: Unable to create '.git/index.lock': File exists." ]
  rm -f "$tmp/why/.checkout-err"
  check "and nothing without one" [ -z "$(checkout_reason "$tmp/why")" ]
  # GitHub takes 140 characters: a longer one keeps its start and its end.
  long="Runner error: could not check out the commit: warning: failed to remove apps/android/app/build/intermediates/compile_r_class_jar/minified/generateMinifiedRFile/R.jar: Invalid argument"
  # shellcheck disable=SC2034 # read in the eval
  fitted=$(fit_description "$long")
  check "a long status is cut to 140 characters in the middle" \
    eval '[ "${#fitted}" = 140 ] && [[ $fitted == "Runner error: could not check out the commit: warning: failed to r"*"generateMinifiedRFile/R.jar: Invalid argument" ]]'
  check "a short one is left" [ "$(fit_description "Passed in 9m00s")" = "Passed in 9m00s" ]

  # The Windows job's test step keeps to fewer threads only while the
  # Android runner's fresh status.txt says it runs its Android step (#1163).
  # shellcheck disable=SC2034 # read by android_running
  android_status=$tmp/astatus/status.txt
  check "no Android runner: full width" not android_running
  mkdir -p "$tmp/astatus"
  printf '%s\n' "ci/android queue runner on pc" "running: abc1234 gh-readonly-queue/main/pr-1-abc, just android for 3m00s https://pc.example/ci/queue-android/abc1234/" \
    >"$android_status"
  check "its Android step: fewer threads" android_running
  sed -i.bak 's/just android/scripts\/setup.sh/' "$android_status"
  check "its setup: full width" not android_running
  printf '%s\n' "running: nothing" >"$android_status"
  check "nothing running: full width" not android_running
  printf '%s\n' "running: abc1234 gh-readonly-queue/main/pr-1-abc, just android for 3m00s" >"$android_status"
  touch -t "$(mins_ago 5)" "$android_status"
  check "a stopped runner's stale status: full width" not android_running

  # The Mac's fallback (#1940): what the hosted jobs' rows say, and what
  # keeps the Mac from starting a job.
  # shellcheck disable=SC2329 # called by hosted_need
  hosted_parts() { printf '%s\n' "$rows"; }
  # shellcheck disable=SC2034 # read by hosted_need
  hosted_wait_s=$mac_fallback_delay
  now=$(date +%s)
  need() { # want row...
    local want=$1
    shift
    rows=$(printf '%s\n' "$@")
    check "hosted jobs $(sed "s/ $((now - 400))/ 400s/g; s/ $now/ 0s/g" <<<"$*"): $want" [ "$(hosted_need abc)" = "$want" ]
  }
  need wait ""
  need wait "queued - none $((now - 60)) macos"
  need due "queued - none $((now - 121)) macos"
  need wait "queued - none 0 ios"
  check "only the UI worker needs the Mac" [ "$(hosted_need abc ios "queued - none 0 ios-ui")" = due ]
  need wait "queued - none $now" "queued - none $now"
  need due "queued - none $((now - 400))" "in_progress - runner $((now - 400))"
  need due "completed cancelled none $now" "completed success runner $now"
  need wait "completed cancelled runner $now" "in_progress - runner $((now - 400))"
  need wait "completed success runner $now" "queued - none $now"
  need passed "completed success runner $now" "completed success runner $now"
  need failed "completed failure runner $now" "queued - none $((now - 400))"
  # shellcheck disable=SC2034 # read by mac_blocked
  state=$tmp/mac-state home=$tmp min_free_gb=0 max_load=20 power="'AC Power'" busy=3
  mkdir -p "$state"
  # shellcheck disable=SC2329 # called by mac_blocked
  pmset() { echo "Now drawing from $power"; }
  # shellcheck disable=SC2329 # called by mac_blocked
  sysctl() { echo "{ $busy.50 1.00 1.00 }"; }
  check "on power and idle the Mac starts a job" [ -z "$(mac_blocked)" ]
  check "not at a high load" [ "$(busy=20 && mac_blocked)" = "load 20; a job starts below 20" ]
  check "not on battery" [ "$(power="'Battery Power'" && mac_blocked)" = "not on AC power" ]
  # shellcheck disable=SC2016 # expands in the eval
  check "not below the disk floor" eval '[[ $(min_free_gb=100000000 && mac_blocked) == *"a job starts at 100000000 GB" ]]'
  # shellcheck disable=SC2034 # read by mac_wait
  heartbeat_s=240 mac_kind=ios
  # shellcheck disable=SC2329,SC2034 # called by mac_wait
  post() {
    echo "$*" >>"$state/posted"
    post_ok=true
  }
  mac_wait abc "disk 35 GB free; a job starts at 40 GB"
  mac_wait abc "disk 34 GB free; a job starts at 40 GB"
  check "disk fluctuations do not repeat a status" [ "$(cat "$state/posted")" = "abc pending Waiting for Mac: disk 35 GB free; a job starts at 40 GB" ]
  mac_wait abc "local build in progress"
  check "a new reason updates the status" grep -q 'Waiting for Mac: local build in progress' "$state/posted"
  # shellcheck disable=SC2034 # read by is_listed
  listed="main/1 abc"
  mac_kind=macos
  mac_wait abc "paused"
  close_mac_waits
  check "both blocked areas survive a poll" test -f "$state/wait-abc-ios"
  check "desktop also waiting" test -f "$state/wait-abc-macos"
  # shellcheck disable=SC2329 # called by close_mac_waits
  g() { [ "$3" = abc ]; }
  listed=''
  mac_wait def "paused"
  close_mac_waits
  check "both waits close on merge" [ "$(grep -c '^abc success Hosted' "$state/posted")" = 2 ]
  check "the dropped wait closes" grep -q '^def error Left the queue' "$state/posted"
  check "no stale waits" test ! -f "$state/wait-abc-ios"
  : >"$state/paused"
  check "not while paused" [ "$(mac_blocked)" = paused ]
  exit "$failures"
) || failures=$((failures + $?))

# --- fakes ------------------------------------------------------------------------

mkdir -p "$tmp/bin"
export FAKE="$tmp/fake" FAKE_ORIGIN="$tmp/origin.git" RUNNER_UNDER_TEST=$PWD/scripts/queue-runner.sh
mkdir -p "$FAKE"
: >"$FAKE/statuses.tsv"
: >"$FAKE/just.log"

# The queue branches come from the origin repository; PRs from prs.tsv
# (number, author type, cross-repository); statuses go to statuses.tsv (sha,
# context, state, description, target url).
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
set -eu
[ "$1" = api ] || { echo "fake gh: unexpected $*" >&2; exit 9; }
# Each call, so a check can wait for a runner's polls.
echo "$*" >>"$FAKE/gh.log"
shift
[ "$1" != --paginate ] || shift
if [ "$1" = -X ]; then
  sha=${3##*/}
  shift 3
  state= desc= url= context=
  while [ $# -gt 0 ]; do
    case "$2" in
      state=*) state=${2#state=} ;;
      description=*) desc=${2#description=} ;;
      target_url=*) url=${2#target_url=} ;;
      context=*) context=${2#context=} ;;
    esac
    shift 2
  done
  printf '%s\t%s\t%s\t%s\t%s\n' "$sha" "$context" "$state" "$desc" "$url" >>"$FAKE/statuses.tsv"
  exit 0
fi
case "$1" in
  */git/matching-refs/heads/*)
    # GitHub stops answering once, mid-job.
    if [ -e "$FAKE/stall" ]; then
      rm -f "$FAKE/stall"
      exec sleep 30
    fi
    p=${1#*/git/matching-refs/heads/}
    git --git-dir="$FAKE_ORIGIN" for-each-ref --format='%(refname:lstrip=2) %(objectname)' "refs/heads/${p%/}"
    ;;
  # The Queue run of a commit is named by the commit; its desktop jobs' rows.
  */actions/workflows/queue.yml/runs*)
    h=${1#*head_sha=}
    echo "${h%%&*}"
    ;;
  */actions/runs/*/jobs*)
    h=${1#*/actions/runs/}
    cat "$FAKE/hosted-${h%%/*}" 2>/dev/null || true
    ;;
  */pulls/*)
    # GitHub cannot be reached for this PR the first $(cat pr-down-N) reads.
    down=$FAKE/pr-down-${1##*/}
    if [ -s "$down" ] && [ "$(cat "$down")" -gt 0 ]; then
      echo $(($(cat "$down") - 1)) >"$down"
      echo "error connecting to api.github.com" >&2
      exit 1
    fi
    awk -v n="${1##*/}" '$1 == n { print $2, $3; found = 1 } END { exit !found }' "$FAKE/prs.tsv" ||
      { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    ;;
  *) echo "fake gh: unexpected $1" >&2; exit 9 ;;
esac
EOF

# Each queue commit's behavior is its ci-behavior file: under apps/android/
# for an Android change, else at the root (a desktop file).
cat >"$tmp/bin/just" <<'EOF'
#!/usr/bin/env bash
set -eu
behavior=$({ cat apps/android/ci-behavior ci-behavior 2>/dev/null || true; } | head -n 1)
target=gone
[ ! -e target/kept ] || target=kept
# One word for the command (test-tier rust reads test-tier-rust).
cmd="$*"
cmd=${cmd// /-}
echo "${behavior:-none} $cmd renders=${MDOC_HEADLESS_ARTIFACTS:-} job=${MDOC_ANDROID_JOB:-} target=$target" \
  "threads=${CARGO_BUILD_JOBS:-}/${NEXTEST_TEST_THREADS:-}/${RUST_TEST_THREADS:-}" \
  "token=${GH_TOKEN:+set} gh=${GH_CONFIG_DIR:-} profile=${MDOC_DEV_PROFILE:-}" >>"$FAKE/just.log"
[ -z "${CARGO_TARGET_DIR:-}" ] || exit 8
drop_branch() {
  local r
  for r in $(git --git-dir="$FAKE_ORIGIN" for-each-ref --points-at "$(git rev-parse HEAD)" --format='%(refname)' refs/heads/gh-readonly-queue refs/heads/ci-shadow); do
    git --git-dir="$FAKE_ORIGIN" update-ref -d "$r"
  done
}
# Before a step fails: a failed job keeps its renders.
case "$cmd" in
  test-tier-rust) mkdir -p "$MDOC_HEADLESS_ARTIFACTS" && echo '{}' >"$MDOC_HEADLESS_ARTIFACTS/summary.json" ;;
  android) mkdir -p apps/android/app/build/reports && echo report >apps/android/app/build/reports/index.html ;;
esac
case "$behavior $cmd" in
  "fail test-tier-rust")
    echo "        FAIL [   0.010s] mdoc-core tests::broken"
    echo "        FAIL [   0.020s] mdoc workspace::tests::flaky"
    exit 100
    ;;
  # Runs until the runner has refreshed its pending status once (or 50 s,
  # under the 60 s limit): a fixed sleep raced the runner's polls, which
  # take seconds each on Windows beside nextest (#532, #585).
  "beat test-tier-rust")
    sha=$(git rev-parse HEAD)
    for _ in $(seq 1 50); do
      [ "$(awk -F'\t' -v h="$sha" '$1 == h && index($4, "Running just test-tier rust (") == 1' "$FAKE/statuses.tsv" | wc -l)" -lt 2 ] || break
      sleep 1
    done
    ;;
  "vanish lint")
    drop_branch
    sleep 120
    ;;
  "merged lint")
    git --git-dir="$FAKE_ORIGIN" update-ref refs/heads/main "$(git rev-parse HEAD)"
    drop_branch
    sleep 120
    ;;
  # The Mac sleeps, or is paused, while this job runs.
  "sleeper lint")
    echo $(($(date +%s) + 5)) >"$FAKE/woke"
    sleep 50
    ;;
  "pausing lint")
    QUEUE_CI_JOB=macos bash "$RUNNER_UNDER_TEST" pause
    sleep 50
    ;;
  # A new runner reaches main while this job runs.
  "bump lint") git --git-dir="$FAKE_ORIGIN" update-ref refs/heads/main "$(cat "$FAKE/next-main")" ;;
  # CI's emulator does not answer (android-check.sh exit 75).
  "devicefail android")
    echo "error: CI's emulator stopped answering"
    exit 75
    ;;
  # An emulator test fails: Gradle's log names no test, its XML does.
  "gradlefail android")
    r=apps/android/app/build/outputs/androidTest-results/connected/debug
    u=apps/android/app/build/test-results/testDebugUnitTest
    mkdir -p "$r" "$u"
    printf '%s\n' '<testsuite>' '  <testcase name="aLongPressKeepsAllOfAnIdentity" classname="io.github.lawkitt.mdoc.IdentitiesTest" time="10">' \
      '    <failure>ComposeTimeoutException</failure>' '  </testcase>' '</testsuite>' >"$r/TEST-mdoc-ci.xml"
    printf '%s\n' '<testsuite>' '  <testcase name="parity" classname="io.github.lawkitt.mdoc.CoreParityTest" time="0.1"/>' '</testsuite>' >"$u/TEST-parity.xml"
    echo "> Task :app:connectedDebugAndroidTest FAILED"
    printf '\033[31mFAILURE\033[0m: Build failed with an exception.\n'
    echo "> There were failing tests. See the report at: file:///ci/index.html"
    exit 1
    ;;
esac
EOF
# tailscale serve's config: /ci served unless $FAKE/serve-off exists.
cat >"$tmp/bin/tailscale" <<'EOF'
#!/usr/bin/env bash
[ "$*" = "serve status --json" ] || { echo "fake tailscale: unexpected $*" >&2; exit 9; }
[ ! -e "$FAKE/serve-off" ] || { echo '{}'; exit 0; }
echo '{"Web":{"pc.example.ts.net:443":{"Handlers":{"/ci":{"Proxy":"http://127.0.0.1:8787"}}}}}'
EOF
# The results page from the tailnet: the run's own output folder, unless
# $FAKE/page-down exists (the web server stopped).
cat >"$tmp/bin/curl" <<'EOF'
#!/usr/bin/env bash
[ ! -e "$FAKE/page-down" ] || { echo "curl: (7) Failed to connect" >&2; exit 7; }
for u; do :; done
case "$u" in
  https://ci.example/ci/*) cat "$LOCAL_CI_HOME/out/${u#https://ci.example/ci/}" ;;
  *) exit 6 ;;
esac
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/just" "$tmp/bin/tailscale" "$tmp/bin/curl"
# macOS checks a new executable on its first run, which took 0.1-0.5 s on an
# idle M4; under load that passed the runner's bound on tailscale (3 s then), whose
# "not served" then stood for 10 minutes (#658). A first run here keeps it
# out of the runner's calls.
"$tmp/bin/tailscale" serve status --json >/dev/null
"$tmp/bin/curl" >/dev/null 2>&1 || true
"$tmp/bin/gh" >/dev/null 2>&1 || true

# --- origin with queue branches -------------------------------------------------

git_() { git -C "$tmp/work" -c user.name=ci -c user.email=ci@example.com "$@"; }
git init --quiet --bare -b main "$FAKE_ORIGIN"
git init --quiet -b main "$tmp/work"
mkdir -p "$tmp/work/src" "$tmp/work/docs" "$tmp/work/scripts/ci" "$tmp/work/apps/android" "$tmp/work/.github/workflows"
tr -d '\r' <scripts/ci/ci-areas.txt >"$tmp/work/scripts/ci/ci-areas.txt"
# main's runner scripts, which an installed copy updates itself from.
cp scripts/queue-runner.sh scripts/lib.sh "$tmp/work/scripts/"
echo '[toolchain]' >"$tmp/work/rust-toolchain.toml"
echo base >"$tmp/work/src/lib.rs"
echo base >"$tmp/work/apps/android/App.kt"
echo readme >"$tmp/work/README.md"
echo doc >"$tmp/work/docs/a.md"
cat >"$tmp/work/scripts/setup.sh" <<'EOF'
#!/usr/bin/env bash
# Setup must never wait on a prompt: the runner closes its stdin.
! read -r -t 1 _ || exit 5
behavior=$({ cat apps/android/ci-behavior ci-behavior 2>/dev/null || true; } | head -n 1)
echo "${behavior:-none} setup" >>"$FAKE/just.log"
# Over the time limit from its first step, so only the checkout comes before
# it; GitHub stops answering once, mid-job.
if [ "$behavior" = slow ]; then
  touch "$FAKE/stall"
  sleep 120
fi
[ "$behavior" != badsetup ] || exit 1
# A download that fails once.
if [ "$behavior" = setupflake ] && [ ! -e "$FAKE/setup-flaked" ]; then
  touch "$FAKE/setup-flaked"
  exit 1
fi
EOF
mkdir -p "$tmp/work/apps/ios"
echo base >"$tmp/work/apps/ios/ci-behavior"
cat >"$tmp/work/scripts/ci/ci-mac-ios.sh" <<'EOF'
#!/usr/bin/env bash
echo "$1" >>"$FAKE/ios"
case "$(cat apps/ios/ci-behavior 2>/dev/null)" in
  ired)
    echo "03000000-1111-2222-3333-000000000001 mdoc-ci-mdoc-ios.test" >"$MDOC_CI_DEVICE_FILE"
    exit 1
    ;;
  inoruntime)
    echo "03000000-1111-2222-3333-000000000002 mdoc-ci-mdoc-ios.test" >"$MDOC_CI_DEVICE_FILE"
    exit 75
    ;;
esac
EOF
git_ add -A
GIT_COMMITTER_DATE="1767225600 +0000" git_ commit --quiet -m base
git_ push --quiet "$FAKE_ORIGIN" main
base=$(git_ rev-parse HEAD)

# A queue commit on main, made $1 * 10 s after main, on a branch under
# $prefix (default gh-readonly-queue/main/); its subject names PR #$1. The
# behavior goes in $at (default the root, a desktop file). Prints the commit.
qc() { # pr behavior [file...]
  local n=$1 behavior=$2 f head
  shift 2
  git_ checkout --quiet -B queue "${from:-$base}"
  [ "$behavior" = docs ] || echo "$behavior" >"$tmp/work/${at:-ci-behavior}"
  for f in "$@"; do echo "pr $n" >>"$tmp/work/$f"; done
  git_ add -A
  GIT_COMMITTER_DATE="$((1767225600 + n * 10)) +0000" git_ commit --quiet -m "$behavior (#$n)"
  head=$(git_ rev-parse HEAD)
  git_ push --quiet "$FAKE_ORIGIN" "HEAD:refs/heads/${prefix:-gh-readonly-queue/main/}pr-$n-$head"
  echo "$head"
}

# Made out of order: the runner takes them by commit time.
fail=$(qc 7 fail src/lib.rs)
pass=$(qc 1 pass src/lib.rs)
docs=$(qc 2 docs README.md docs/b.md)
# Docs on top of a code entry: its own change is docs only, so no build,
# though what it brings onto main is code.
stacked=$(from=$pass qc 16 docs docs/c.md)
kotlin=$(at=apps/android/ci-behavior qc 3 kotlin apps/android/App.kt)
fork=$(qc 4 fork src/lib.rs)
bot=$(qc 5 bot src/lib.rs)
unknown=$(qc 6 unknown src/lib.rs)
beat=$(prefix=ci-shadow/main/ qc 8 beat src/lib.rs)
vanish=$(qc 10 vanish src/lib.rs)
toolchain=$(qc 11 toolchain rust-toolchain.toml src/lib.rs)
merged=$(qc 12 merged src/lib.rs)
flake=$(qc 14 setupflake src/lib.rs)
# Its PR cannot be read at first: GitHub is unreachable for two reads.
unread=$(qc 15 unread src/lib.rs)
echo 2 >"$FAKE/pr-down-15"
gradlefail=$(at=apps/android/ci-behavior qc 19 gradlefail apps/android/App.kt)
devicefail=$(at=apps/android/ci-behavior qc 30 devicefail apps/android/App.kt)
# The CI machinery alone: ci/scripts runs it, hosted.
gate=$(at=scripts/ci/merge-gate.sh qc 20 gate .github/workflows/ci.yml)
{
  for n in 1 2 3 7 8 9 10 11 12 14 15 19 20 30; do echo "$n User false"; done
  echo "4 User true"
  echo "5 Bot false"
} >"$FAKE/prs.tsv"

# --- the Windows job --------------------------------------------------------------

export LOCAL_CI_HOME="$tmp/ci" LOCAL_CI_URL=https://ci.example/ci QUEUE_CI_REPO=example/mdoc
# A 60 s job limit, for the whole job: on the PC beside nextest (scripts/dev/test.sh)
# the heartbeat job's checkout, setup and lint took 16 s and its refreshed
# status came 12 s after the first (c066ec0, #585), so 30 s left too little.
# The dropped and merged ones sleep 120 s, past it; the slow one, too, on a
# pass of its own below.
export QUEUE_CI_POLL=1 QUEUE_CI_TICK=1 QUEUE_CI_HEARTBEAT=1 QUEUE_CI_TIMEOUT=60 QUEUE_CI_MIN_FREE_GB=0
# A stalled gh call ends after 20 s (the fake stalls for 30). Not 3: on the
# PC beside a test build that ended three to five of the first poll's
# fetches too (debc761, 66fe1fe). Their commits were settled a poll later,
# out of order and while the first job ran, and the loop, held up by them,
# found that job past its 60 s limit without a heartbeat.
export QUEUE_CI_NET_TIMEOUT=20
export CARGO_TARGET_DIR="$tmp/shared-target"
# As in hosted CI: only the runner's test step may name the renders folder.
export MDOC_HEADLESS_ARTIFACTS="$tmp/outer-renders"
export PATH="$tmp/bin:$PATH"
# No real Gradle daemon is ever looked at (stop_gradle_daemons).
export GRADLE_USER_HOME="$tmp/gradle-home"
# By its path too: a developer Mac has a real one (#658).
export QUEUE_CI_TAILSCALE=$tmp/bin/tailscale

W=ci/windows A=ci/android
wout=$LOCAL_CI_HOME/out/queue-windows
git clone --quiet "$FAKE_ORIGIN" "$LOCAL_CI_HOME/queue-windows/mdoc"
# The build cache, kept unless the toolchain changes; a stray file is not.
mkdir -p "$LOCAL_CI_HOME/queue-windows/mdoc/target/debug"
echo cache >"$LOCAL_CI_HOME/queue-windows/mdoc/target/kept"
echo stray >"$LOCAL_CI_HOME/queue-windows/mdoc/stray.txt"
# Output from earlier runs: one a week old, one recent.
mkdir -p "$wout/0ld0000" "$wout/recent0"
touch -t "$(days_ago 8)" "$wout/0ld0000"

# Runs a runner until the queue is empty. The checks after it read what it
# did, so they skip if it misses its limit.
run_once() { # job log [script]
  QUEUE_CI_JOB=$1 bash "${3:-scripts/queue-runner.sh}" once >"$2" 2>&1 &
  local runner=$! rc=0
  skip_why=''
  if ! wait_for exited "$runner"; then
    stop_runner "$runner"
    missed "the $1 runner ($(basename "$2"))" finish "$2"
    return 0
  fi
  wait "$runner" || rc=$?
  check "the $1 runner exits once nothing is queued" [ "$rc" -eq 0 ]
}
run_once windows "$tmp/windows.log"

# The last status posted on a commit for a context: "state<TAB>description<TAB>url".
last() { awk -F'\t' -v h="$1" -v c="$2" -v OFS='\t' '$1 == h && $2 == c { s = $3; d = $4; u = $5 } END { print s, d, u }' "$FAKE/statuses.tsv"; }
# shellcheck disable=SC2053 # $3 is a glob
has() { [[ $(last "$1" "$2") == $3 ]]; }
# The runner setup (queue-runner-setup.ps1) copies the runner from $source,
# which must be the repository root: as many `Split-Path -Parent` as the
# script sits folders deep. A re-run replaces runner.env's header line,
# whichever path wrote it.
setup=scripts/ci/queue-runner-setup.ps1
parents=$(grep -m1 '^\$source = ' "$setup" | grep -o 'Split-Path -Parent' | wc -l | tr -d ' ')
depth=$(dirname "$setup" | tr '/' '\n' | wc -l | tr -d ' ')
check "the runner setup's source is the repository root" [ "$parents" = "$depth" ]
for f in $(sed -n "s/.*foreach (\$file in \(.*\)) {.*/\1/p" "$setup" | tr -d "',"); do
  check "the runner setup copies scripts/$f, which exists" [ -f "scripts/$f" ]
done
check "a re-run drops runner.env's old and new header line" \
  grep -qF "'^(# Written by scripts/(ci/)?queue-runner-setup|" "$setup"

posts() { awk -F'\t' -v h="$1" -v c="$2" '$1 == h && $2 == c' "$FAKE/statuses.tsv"; }
ran() { grep "^$1 " "$FAKE/just.log" | cut -d' ' -f2 | tr '\n' ' '; }
first() { grep -n "^$1 " "$FAKE/just.log" | head -1 | cut -d: -f1; }

check "a passing commit gets success with its time and log folder" \
  has "$pass" "$W" "success	Passed in *	https://ci.example/ci/queue-windows/${pass:0:7}/"
check "it was pending from the start" grep -q "^$pass	$W	pending	Running checkout (0m00s)	https://ci.example/ci/queue-windows/${pass:0:7}/" "$FAKE/statuses.tsv"
check "setup, lint, then the Rust tests, not the script suites" [ "$(ran pass)" = "setup lint test-tier-rust " ]
check "lint gets no renders" grep -q "^pass lint renders= job=" "$FAKE/just.log"
check "test writes its renders in the run folder" grep -q "^pass test-tier-rust renders=$wout/${pass:0:7}/renders job=" "$FAKE/just.log"
check "at full width with no Android job beside it" grep -q "^pass test-tier-rust .* threads=// " "$FAKE/just.log"
check "which a passing job deletes" [ ! -e "$wout/${pass:0:7}/renders" ]
check "saying so in the summary" grep -q "^upkeep: deleted renders/ (the job passed)" "$wout/${pass:0:7}/summary.txt"
check "the log and summary are kept" eval '[ -s "$wout/${pass:0:7}/log.txt" ] && grep -q "^result: success" "$wout/${pass:0:7}/summary.txt"'
check "a passing job's summary has no log excerpt" not grep -q "^--- log.txt" "$wout/${pass:0:7}/summary.txt"
check "a docs-only commit passes without a build" has "$docs" "$W" "success	Docs only	"
check "and is never pending" not eval 'posts "$docs" "$W" | grep -q pending'
check "so does docs on top of a code entry" has "$stacked" "$W" "success	Docs only	"
check "an Android-only commit leaves ci/windows not affected" has "$kotlin" "$W" "success	Not affected: no core or desktop change	"
check "without a build" [ -z "$(ran kotlin)" ]
check "a CI-only commit leaves ci/windows not affected" has "$gate" "$W" "success	Not affected: no core or desktop change	"
check "without a build either" [ -z "$(ran gate)" ]
for c in "$fork" "$bot" "$unknown"; do
  check "a group with a fork, bot or unknown PR gets no status (${c:0:7})" not grep -q "^$c" "$FAKE/statuses.tsv"
done
check "nor a build" [ -z "$(ran fork)$(ran bot)$(ran unknown)" ]
check "and is logged" [ "$(grep -c 'third-party code' "$tmp/windows.log")" = 3 ]
check "a PR GitHub cannot be read for is retried at the next poll" \
  grep -q "${unread:0:7} .*could not read #15: error connecting to api.github.com; retrying at the next poll" "$tmp/windows.log"
check "not taken for third-party code" not grep -q "${unread:0:7} .*third-party code" "$tmp/windows.log"
check "and is built once it can be read" has "$unread" "$W" "success	Passed in *"
check "a failing test fails, naming the step and the tests" \
  has "$fail" "$W" "failure	Failed in just test-tier rust: mdoc* and 1 more	https://ci.example/ci/queue-windows/${fail:0:7}/"
check "which are listed in the run folder" [ "$(wc -l <"$wout/${fail:0:7}/failed-tests.txt" | tr -d ' ')" = 2 ]
check "a failed job keeps its renders" [ -f "$wout/${fail:0:7}/renders/summary.json" ]
check "its summary ends with the log's last lines, after the result" \
  eval 'sed -n "/^result: failure/,\$p" "$wout/${fail:0:7}/summary.txt" | sed -n 2p | grep -q "^--- log.txt, last 60 lines" &&
  grep -q "FAIL \[   0.010s\] mdoc-core tests::broken" "$wout/${fail:0:7}/summary.txt"'
check "status.txt has no tailnet line while /ci is served" not grep -q "^tailnet:" "$wout/status.txt"
check "a job refreshes its pending status while it runs (the heartbeat)" \
  [ "$(posts "$beat" "$W" | grep -c "pending	Running just test-tier rust (")" -ge 2 ]
check "a ci-shadow/main/ commit is tested too" has "$beat" "$W" "success	Passed in *"
check "a setup that fails once is retried, logged" eval '[ "$(ran setupflake)" = "setup setup lint test-tier-rust " ] &&
  grep -q "^scripts/setup.sh: failed once; retried" "$wout/${flake:0:7}/summary.txt"'
check "and the job passes" has "$flake" "$W" "success	Passed in *"
check "a commit the queue dropped stops its job" has "$vanish" "$W" "error	Stopped: the queue dropped this commit	*"
check "before its next step (ran: $(ran vanish))" [ "$(ran vanish)" = "setup lint " ]
check "a commit merged on another result stops too" has "$merged" "$W" "error	Stopped: merged before this job finished	*"
check "oldest commit first" eval '[ "$(first pass)" -lt "$(first fail)" ] && [ "$(first fail)" -lt "$(first beat)" ] &&
  [ "$(first beat)" -lt "$(first vanish)" ] &&
  [ "$(first vanish)" -lt "$(first toolchain)" ] && [ "$(first toolchain)" -lt "$(first merged)" ]'
check "a job keeps target/" grep -q "^pass lint .* target=kept" "$FAKE/just.log"
check "a changed rust-toolchain.toml deletes it first" grep -q "^toolchain lint .* target=gone" "$FAKE/just.log"
check "and says so in the summary" grep -q "^upkeep: deleted target/ (rust-toolchain.toml changed)" "$wout/${toolchain:0:7}/summary.txt"
check "a job removes other untracked files" [ ! -e "$LOCAL_CI_HOME/queue-windows/mdoc/stray.txt" ]
check "output older than 7 days is deleted" [ ! -e "$wout/0ld0000" ]
check "newer output is kept" [ -d "$wout/recent0" ]
check "status.txt has the heartbeat" grep -q "^heartbeat: 20" "$wout/status.txt"
check "and nothing running or queued" eval 'grep -q "^running: nothing" "$wout/status.txt" && grep -q "^queue: empty" "$wout/status.txt"'
check "the lock is released" [ ! -e "$LOCAL_CI_HOME/queue-windows/state/lock" ]
check "status shows the runner's heartbeat" \
  grep -q "^heartbeat: " <<<"$(QUEUE_CI_JOB=windows QUEUE_CI_POLL=60 bash scripts/queue-runner.sh status)"
check "and that /ci is served and the page answers" \
  grep -qx "tailnet: /ci served, and https://ci.example/ci/queue-windows/status.txt answers" <<<"$(QUEUE_CI_JOB=windows QUEUE_CI_POLL=60 bash scripts/queue-runner.sh status)"
touch "$FAKE/page-down"
check "status fails when /ci is served but the page does not answer" \
  eval '! QUEUE_CI_JOB=windows QUEUE_CI_POLL=60 bash scripts/queue-runner.sh status >"$tmp/status.out" &&
  grep -q "^unhealthy: tailscale serves /ci, but https://ci.example/ci/queue-windows/status.txt does not answer" "$tmp/status.out"'
rm -f "$FAKE/page-down"
mkdir -p "$LOCAL_CI_HOME/out/other" && echo "ci/android queue runner on pc" >"$LOCAL_CI_HOME/out/other/status.txt"
check "or answers with another runner's status" \
  eval '! QUEUE_CI_JOB=windows QUEUE_CI_POLL=60 QUEUE_CI_URL=https://ci.example/ci/other bash scripts/queue-runner.sh status >"$tmp/status.out" &&
  grep -q "^unhealthy: tailscale serves /ci, but" "$tmp/status.out"'
touch "$FAKE/serve-off"
check "status fails while the tailnet does not serve /ci" \
  eval '! QUEUE_CI_JOB=windows QUEUE_CI_POLL=60 bash scripts/queue-runner.sh status >"$tmp/status.out" &&
  grep -q "^unhealthy: tailscale serve does not list /ci" "$tmp/status.out"'
check "and passes where there is no tailscale, saying so" \
  eval 'QUEUE_CI_JOB=windows QUEUE_CI_POLL=60 QUEUE_CI_TAILSCALE=$tmp/no-tailscale bash scripts/queue-runner.sh status >"$tmp/status.out" &&
  grep -q "^tailnet: no .*no-tailscale here; /ci not checked" "$tmp/status.out"'
rm -f "$FAKE/serve-off"
check "the job's refs are cleaned up" [ -z "$(git -C "$LOCAL_CI_HOME/queue-windows/mdoc" for-each-ref refs/queue-ci/c/)" ]

# --- a job over its limit ---------------------------------------------------------

# A pass of its own, with its own limit: in the pass above, this job waited
# out the 60 s the heartbeat job needs, most of the suite's time. It stalls in
# setup, so only its checkout has to fit in 20 s.
slow=$(qc 9 slow src/lib.rs)
QUEUE_CI_TIMEOUT=20 run_once windows "$tmp/slow.log"
check "a job over its limit is killed and times out" has "$slow" "$W" "failure	Timed out in scripts/setup.sh after 0m20s	*"
check "its summary ends with the log's last lines too" grep -q "^--- log.txt, last 60 lines" "$wout/${slow:0:7}/summary.txt"
check "a stalled gh call during it is ended, and the next poll goes on" \
  grep -q "warning: could not list the queue" "$tmp/slow.log"
check "the next poll that reads GitHub says it is back" grep -q "GitHub reachable again after " "$tmp/slow.log"

# --- the Android job, beside it ----------------------------------------------------

aout=$LOCAL_CI_HOME/out/queue-android
: >"$FAKE/just.log"
# None if the Windows runner hung before its first post: grep -c then fails.
wposts=$(grep -c "	$W	" "$FAKE/statuses.tsv" || true)
git clone --quiet "$FAKE_ORIGIN" "$LOCAL_CI_HOME/queue-android/mdoc"
mkdir -p "$LOCAL_CI_HOME/queue-android/mdoc/target"
echo cache >"$LOCAL_CI_HOME/queue-android/mdoc/target/kept"
QUEUE_CI_TARGET_MAX_GB=0 run_once android "$tmp/android.log"
check "an Android commit runs the Android job" [ "$(ran kotlin)" = "setup android " ]
check "which the runner asks for" grep -q "^kotlin android renders= job=always" "$FAKE/just.log"
check "and posts as ci/android in its own folder" \
  has "$kotlin" "$A" "success	Passed in *	https://ci.example/ci/queue-android/${kotlin:0:7}/"
check "with the Gradle reports" [ -f "$aout/${kotlin:0:7}/android-reports/index.html" ]
check "a failing emulator test is named from Gradle's XML" \
  has "$gradlefail" "$A" "failure	Failed in just android: android:io.github.lawkitt.mdoc.IdentitiesTest#aLongPressKeepsAllOfAnIdentity	*"
check "and listed in failed-tests.txt" \
  [ "$(cat "$aout/${gradlefail:0:7}/failed-tests.txt")" = "android:io.github.lawkitt.mdoc.IdentitiesTest#aLongPressKeepsAllOfAnIdentity" ]
check "with Gradle's XML copied to the job's folder" eval '[ -f "$aout/${gradlefail:0:7}/androidTest-results/connected/debug/TEST-mdoc-ci.xml" ] &&
  [ -f "$aout/${gradlefail:0:7}/test-results/testDebugUnitTest/TEST-parity.xml" ]'
check "and Gradle's last lines, plain, in the summary" \
  grep -qx "FAILURE: Build failed with an exception." "$aout/${gradlefail:0:7}/summary.txt"
check "CI's emulator failing is a runner error, so the job runs hosted" \
  has "$devicefail" "$A" "error	Runner error: CI's emulator did not boot or answer; see the log	*"
check "and the summary says so" grep -q "^just android: CI's emulator failed (exit 75) after " "$aout/${devicefail:0:7}/summary.txt"
check "a target/ over its size is deleted before a job" grep -q "^kotlin android .* target=gone" "$FAKE/just.log"
check "a desktop-only commit leaves ci/android not affected" has "$pass" "$A" "success	Not affected: no core or android change	"
check "a docs-only one passes it" has "$docs" "$A" "success	Docs only	"
check "as does a CI-only one" has "$gate" "$A" "success	Not affected: no core or android change	"
check "a core change runs it" has "$toolchain" "$A" "success	Passed in *"
check "the Android runner posts no ci/windows status" [ "$(grep -c "	$W	" "$FAKE/statuses.tsv")" = "$wposts" ]
check "nor builds the desktop commits" [ -z "$(ran pass)$(ran fail)" ]

# --- the Mac, a fallback for hosted ci/macos (#1940) ----------------------------

: >"$FAKE/just.log"
M='ci/macos (Mac)'
cat >"$tmp/bin/pmset" <<'EOF'
#!/usr/bin/env bash
echo "Now drawing from 'AC Power'"
EOF
cat >"$tmp/bin/sysctl" <<'EOF'
#!/usr/bin/env bash
case "$2" in
  vm.loadavg) echo "{ 1.00 1.00 1.00 }" ;;
  hw.ncpu) echo 10 ;;
  kern.waketime) echo "{ sec = $(cat "$FAKE/woke" 2>/dev/null || echo 0), usec = 1 } Thu Jan  1 00:00:00 2026" ;;
esac
EOF
cat >"$tmp/bin/xcrun" <<'EOF'
#!/usr/bin/env bash
case "$*" in
  'simctl list devices -j')
    echo '{"devices":{"runtime":[{"udid":"03000000-1111-2222-3333-000000000001","name":"mdoc-ci-mdoc-ios.test"},{"udid":"03000000-1111-2222-3333-000000000002","name":"Other"}]}}'
    ;;
  'simctl delete '*) echo "$3" >>"$FAKE/deleted" ;;
esac
EOF
chmod +x "$tmp/bin/pmset" "$tmp/bin/sysctl" "$tmp/bin/xcrun"
# One whose hosted job was dropped without a runner, one hosted CI passed,
# one the Mac sleeps through, one no desktop job needs, a fork's.
mhome=$LOCAL_CI_HOME/queue-macos
lost=$(prefix=mac/main/ qc 41 lost src/lib.rs)
hosted=$(prefix=mac/main/ qc 42 hosted src/lib.rs)
sleeper=$(prefix=mac/main/ qc 56 sleeper src/lib.rs)
badsetup=$(prefix=mac/main/ qc 40 badsetup Cargo.lock)
mdocs=$(prefix=mac/main/ qc 44 docs docs/a.md)
mfork=$(prefix=mac/main/ qc 45 mfork src/lib.rs)
for n in 40 41 42 56 44; do echo "$n User false"; done >>"$FAKE/prs.tsv"
echo "45 User true" >>"$FAKE/prs.tsv"
printf '%s\n' "completed success runner 0" "completed cancelled none 0" | tee "$FAKE/hosted-$lost" "$FAKE/hosted-$sleeper" "$FAKE/hosted-$badsetup" >"$FAKE/hosted-$mfork"
printf '%s\n' "completed success runner 0" "completed success runner 0" >"$FAKE/hosted-$hosted"
imix=$(prefix=mac/main/ qc 46 imix Cargo.lock)
ired=$(at=apps/ios/ci-behavior prefix=mac/main/ qc 47 ired)
inoruntime=$(at=apps/ios/ci-behavior prefix=mac/main/ qc 48 inoruntime)
ipass=$(at=apps/ios/ci-behavior prefix=mac/main/ qc 49 ipass)
onlyui=$(at=apps/ios/ci-behavior prefix=mac/main/ qc 54 onlyui)
onlyunit=$(at=apps/ios/ci-behavior prefix=mac/main/ qc 55 onlyunit)
printf '%s\n' "completed success runner 0 ios-unit 100" "queued - none 0 ios-ui 101" >"$FAKE/hosted-$onlyui"
printf '%s\n' "completed success runner 0 ios-ui 200" "queued - none 0 ios-unit 201" >"$FAKE/hosted-$onlyunit"
for n in 46 47 48 49 54 55; do echo "$n User false"; done >>"$FAKE/prs.tsv"
for h in "$imix" "$ired" "$inoruntime" "$ipass"; do
  echo "completed cancelled none 0 ios" >"$FAKE/hosted-$h"
done
echo "queued - none 0 macos" >>"$FAKE/hosted-$imix"
echo "queued - none 0 ios" >>"$FAKE/hosted-$badsetup"
git clone --quiet "$FAKE_ORIGIN" "$mhome/mdoc"
GH_TOKEN=secret QUEUE_CI_PREFIXES=mac/main/ run_once macos "$tmp/mac.log"
I='ci/ios (Mac)'
check "iOS setup failure is no result" has "$badsetup" "$I" "error	Runner error*"
check "core change gets two independent results" has "$imix" "$M" "success	Passed in *"
check "core change runs the iOS unit part" has "$imix" "$I" "success	Passed in *"
check "iOS failure cannot turn green" has "$ired" "$I" "failure	Failed in iOS simulator (all)*"
check "missing runtime is no result" has "$inoruntime" "$I" "error	Runner error*"
check "iOS changes run both parts" has "$ipass" "$I" "success	Passed in *"
check "only the recorded matching simulator is removed" [ "$(cat "$FAKE/deleted")" = 03000000-1111-2222-3333-000000000001 ]
check "UI paired with hosted unit" has "$onlyui" "$I" "success	Passed in * with hosted unit 100*"
check "unit paired with hosted UI" has "$onlyunit" "$I" "success	Passed in * with hosted ui 200*"
check "exactly the queue's parts" [ "$(tr '\n' ' ' <"$FAKE/ios")" = "unit all all all ui unit " ]
check "the Mac tests a commit hosted CI had no runner for" has "$lost" "$M" "success	Passed in *"
check "with what hosted ci/macos runs" [ "$(ran lost)" = "setup lint test-tier-scripts mobile---ffi test-tier-rust " ]
check "on half the cores" grep -q "^lost test-tier-rust .* threads=5/5/5 " "$FAKE/just.log"
check "without this user's GitHub login, on an empty profile" \
  grep -q "^lost test-tier-rust .* token= gh=$mhome/no-login profile=$mhome/empty-profile$" "$FAKE/just.log"
check "a setup that fails is no result" has "$badsetup" "$M" "error	Runner error (exit 5); see the log	*"
check "a sleep ends a job without a result" has "$sleeper" "$M" "error	Stopped: this Mac slept	*"
for c in "$hosted" "$mdocs" "$mfork"; do
  check "nothing is posted or built for one hosted CI decides (${c:0:7})" not grep -q "^$c" "$FAKE/statuses.tsv"
done
check "nor built" [ -z "$(ran hosted)$(ran docs)$(ran mfork)" ]
# Do not let the simulated future wake spill into the remaining cases.
rm -f "${FAKE:?}/woke"
# The stack's latest change alone is core. Its predecessor changed iOS.
# Hosted core has not finished, so there is no UI worker to give it away.
stack=$(from=$ipass prefix=stack/ qc 53 stacked-ios Cargo.lock)
git_ push --quiet "$FAKE_ORIGIN" "$stack:refs/heads/gh-readonly-queue/main/pr-53-$ipass"
echo "53 User false" >>"$FAKE/prs.tsv"
echo "completed cancelled none 0 ios" >"$FAKE/hosted-$stack"
printf '%s\n' "completed success runner 0 macos" "completed success runner 0 macos" >>"$FAKE/hosted-$stack"
QUEUE_CI_PREFIXES=gh-readonly-queue/main/pr-53-$ipass run_once macos "$tmp/mac-stack.log"
check "stack includes its predecessor's UI change" has "$stack" "$I" "success	Passed in *"
check "stack covers UI" [ "$(tail -1 "$FAKE/ios")" = all ]
# Paused mid-job: it stops, without a result.
pausing=$(prefix=mac/main/ qc 51 pausing src/lib.rs)
echo "51 User false" >>"$FAKE/prs.tsv"
cp "$FAKE/hosted-$lost" "$FAKE/hosted-$pausing"
QUEUE_CI_PREFIXES=mac/main/ run_once macos "$tmp/pause.log"
check "a pause ends the running job without a result" has "$pausing" "$M" "error	Stopped: this Mac's runner is paused	*"
check "and status.txt says paused" grep -q "^paused: " "$LOCAL_CI_HOME/out/queue-macos/status.txt"
QUEUE_CI_JOB=macos bash scripts/queue-runner.sh resume >/dev/null
check "resume lifts it" [ ! -e "$mhome/state/paused" ]
rm -f "$tmp/bin/pmset" "$tmp/bin/sysctl"

# --- files a stopped job still holds ----------------------------------------------

# The checkout cannot clean at first (on Windows, a killed Gradle's open
# files; a git that fails `clean` once stands in): the job waits, retries
# once, and runs.
: >"$FAKE/just.log"
held=$(prefix=held/main/ qc 17 held src/lib.rs)
echo "17 User false" >>"$FAKE/prs.tsv"
hhome=$LOCAL_CI_HOME/queue-held
git clone --quiet "$FAKE_ORIGIN" "$hhome/mdoc"
mkdir -p "$hhome/mdoc/held" "$tmp/heldbin"
echo lock >"$hhome/mdoc/held/file.lock"
touch "$FAKE/held"
cat >"$tmp/heldbin/git" <<GIT
#!/usr/bin/env bash
if [ "\${1:-}" = clean ] && [ -e "$FAKE/held" ]; then
  rm -f "$FAKE/held"
  echo "warning: failed to remove held/file.lock: Invalid argument" >&2
  exit 1
fi
exec "$(command -v git)" "\$@"
GIT
chmod +x "$tmp/heldbin/git"
PATH="$tmp/heldbin:$PATH" QUEUE_CI_HOME=$hhome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-held QUEUE_CI_PREFIXES=held/main/ \
  QUEUE_CI_CLEAN_WAIT=1 run_once windows "$tmp/held.log"
check "a checkout that cannot clean at first is retried once, logged" \
  grep -q "^checkout: failed once; retried" "$LOCAL_CI_HOME/out/queue-held/${held:0:7}/summary.txt"
check "and the job runs" has "$held" "$W" "success	Passed in *"
check "with the folder gone" [ ! -e "$hhome/mdoc/held" ]

# --- a stale index.lock, beside an Android job -------------------------------------

# A git killed mid-checkout left .git/index.lock 15 minutes ago: the job
# removes it and runs (#1245). The Android runner's status.txt says it runs
# its Android step, so the Rust tests keep to 12 threads (#1163).
: >"$FAKE/just.log"
stale=$(prefix=stale/main/ qc 21 stale src/lib.rs)
echo "21 User false" >>"$FAKE/prs.tsv"
shome=$LOCAL_CI_HOME/queue-stale
git clone --quiet "$FAKE_ORIGIN" "$shome/mdoc"
: >"$shome/mdoc/.git/index.lock"
touch -t "$(mins_ago 15)" "$shome/mdoc/.git/index.lock"
mkdir -p "$tmp/beside"
printf '%s\n' "ci/android queue runner on pc" "running: abc1234 gh-readonly-queue/main/pr-1-abc, just android for 3m00s" >"$tmp/beside/status.txt"
QUEUE_CI_HOME=$shome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-stale QUEUE_CI_PREFIXES=stale/main/ \
  QUEUE_CI_ANDROID_STATUS=$tmp/beside/status.txt run_once windows "$tmp/stale.log"
check "a stale index.lock is removed and the job runs" eval 'has "$stale" "$W" "success	Passed in *" && [ ! -e "$shome/mdoc/.git/index.lock" ]'
check "saying so in the summary and the log, with its age" \
  eval 'grep -qx "upkeep: removed a stale index.lock (age 1[56] min)" "$LOCAL_CI_HOME/out/queue-stale/${stale:0:7}/summary.txt" &&
  grep -q "upkeep: removed a stale index.lock (age 1[56] min)" "$LOCAL_CI_HOME/out/queue-stale/${stale:0:7}/log.txt"'
check "with no retry" not grep -q "^checkout: failed once" "$LOCAL_CI_HOME/out/queue-stale/${stale:0:7}/summary.txt"
check "beside an Android step the Rust tests keep to 12 threads" grep -q "^stale test-tier-rust .* threads=12/12/12 " "$FAKE/just.log"
check "and lint is not capped" grep -q "^stale lint .* threads=// " "$FAKE/just.log"
check "which the summary says" grep -qx "test: 12 threads, beside ci/android's Android step" "$LOCAL_CI_HOME/out/queue-stale/${stale:0:7}/summary.txt"

# --- a fresh index.lock --------------------------------------------------------------

# A lock under 10 minutes old may be a live git's: it stays, the checkout
# retries once and fails, and the status quotes git.
: >"$FAKE/just.log"
fresh=$(prefix=fresh/main/ qc 22 fresh src/lib.rs)
echo "22 User false" >>"$FAKE/prs.tsv"
fhome=$LOCAL_CI_HOME/queue-fresh
git clone --quiet "$FAKE_ORIGIN" "$fhome/mdoc"
: >"$fhome/mdoc/.git/index.lock"
QUEUE_CI_HOME=$fhome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-fresh QUEUE_CI_PREFIXES=fresh/main/ QUEUE_CI_CLEAN_WAIT=1 \
  run_once windows "$tmp/fresh.log"
check "a fresh index.lock stays" [ -e "$fhome/mdoc/.git/index.lock" ]
check "the checkout is retried once" grep -q "^checkout: failed once; retried" "$LOCAL_CI_HOME/out/queue-fresh/${fresh:0:7}/summary.txt"
# The status is cut at 140 characters (the PC's path fits); the summary is not.
check "then the status is an error quoting git, the lock's path in the checkout" \
  has "$fresh" "$W" "error	Runner error: could not check out the commit: fatal: Unable to create '.git/index.lock': File exists.	*"
check "as does the summary" \
  grep -qx "result: error, Runner error: could not check out the commit: fatal: Unable to create '.git/index.lock': File exists." \
  "$LOCAL_CI_HOME/out/queue-fresh/${fresh:0:7}/summary.txt"
check "and status.txt, after the job" \
  grep -q "^checkout: failed on ${fresh:0:7} at 20.*: fatal: Unable to create '.git/index.lock': File exists. https://ci.example/ci/queue-windows/${fresh:0:7}/" \
  "$LOCAL_CI_HOME/out/queue-fresh/status.txt"
check "with no upkeep line and no build" \
  eval '! grep -q "^upkeep: removed" "$LOCAL_CI_HOME/out/queue-fresh/${fresh:0:7}/summary.txt" && [ -z "$(ran fresh)" ]'

# --- a Gradle daemon a stopped Android job left ---------------------------------------

# Its daemon holds apps/android/.gradle/ files, so git clean fails while it
# lives (a fake git); a stand-in process list (QUEUE_CI_PROCS) and a fake
# taskkill stand in for Windows'. The job ends that daemon, by its log's
# last build folder, and no other: one whose last build was a lane's, one no
# longer running, one with no log, one whose pid an older daemon's log
# names (a reused pid), and a java that is no Gradle daemon. A daemon
# taskkill cannot end is logged as such.
: >"$FAKE/just.log"
daemon=$(prefix=daemon/main/ at=apps/android/ci-behavior qc 23 daemon apps/android/App.kt)
echo "23 User false" >>"$FAKE/prs.tsv"
ghome=$LOCAL_CI_HOME/queue-daemon
git clone --quiet "$FAKE_ORIGIN" "$ghome/mdoc"
mkdir -p "$GRADLE_USER_HOME/daemon/9.8.2" "$tmp/daemonbin"
ours=$(native_path "$ghome/mdoc/apps/android" | tr / '\134')
lane='E:\t3\worktrees\mdoc\android-lane\apps\android'
dlog() { # pid folder...
  local d
  for d in "${@:2}"; do echo "[INFO] Received command: Build{id=1, currentDir=$d}."; done >"$GRADLE_USER_HOME/daemon/9.8.2/daemon-$1.out.log"
}
dlog 4242 "$lane" "$ours"
dlog 4343 "$ours" "$lane"
dlog 4444 "$ours"
dlog 4646 "$ours"
touch -t "$(mins_ago 10)" "$GRADLE_USER_HOME/daemon/9.8.2/daemon-4646.out.log"
dlog 4747 "$ours"
dlog 4848 "$ours"
# Live java processes: pid, start, kind. All started a minute ago.
started=$(($(date +%s) - 60))
{
  for p in 4242 4343 4545 4646 4747; do echo "$p $started GradleDaemon"; done
  echo "4848 $started GradleWrapperMain"
} >"$FAKE/java-procs"
cat >"$tmp/daemonbin/procs" <<'EOF'
#!/usr/bin/env bash
[ "$1" = java ] || exit 0
while read -r p s kind; do
  case "$kind" in
    GradleDaemon) echo "$p $s C:/jdk/bin/java.exe -cp gradle-daemon-main-9.8.2.jar org.gradle.launcher.daemon.bootstrap.GradleDaemon 9.8.2" ;;
    *) echo "$p $s C:/jdk/bin/java.exe -jar gradle-wrapper.jar org.gradle.wrapper.GradleWrapperMain assembleDebug" ;;
  esac
done <"$FAKE/java-procs"
EOF
cat >"$tmp/daemonbin/taskkill" <<'EOF'
#!/usr/bin/env bash
echo "$*" >>"$FAKE/taskkill.log"
for p; do :; done
if [ "$p" = 4747 ]; then
  echo "ERROR: The process with PID 4747 could not be terminated."
  exit 1
fi
awk -v p="$p" '$1 != p' "$FAKE/java-procs" >"$FAKE/java-procs.new"
mv -f "$FAKE/java-procs.new" "$FAKE/java-procs"
EOF
cat >"$tmp/daemonbin/git" <<GIT
#!/usr/bin/env bash
if [ "\${1:-}" = clean ] && grep -q '^4242 ' "$FAKE/java-procs"; then
  echo "warning: failed to remove apps/android/.gradle/9.8.2/fileHashes/fileHashes.lock: Invalid argument" >&2
  exit 1
fi
exec "$(command -v git)" "\$@"
GIT
chmod +x "$tmp/daemonbin/procs" "$tmp/daemonbin/taskkill" "$tmp/daemonbin/git"
PATH="$tmp/daemonbin:$PATH" QUEUE_CI_HOME=$ghome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-daemon QUEUE_CI_PREFIXES=daemon/main/ \
  QUEUE_CI_CLEAN_WAIT=1 QUEUE_CI_PROCS=$tmp/daemonbin/procs run_once android "$tmp/daemon.log"
dsum=$LOCAL_CI_HOME/out/queue-daemon/${daemon:0:7}/summary.txt
check "an earlier job's Gradle daemon is ended before the clean, and only it" \
  [ "$(sort "$FAKE/taskkill.log" 2>/dev/null | tr '\n' ,)" = "//F //T //PID 4242,//F //T //PID 4747," ]
check "so the checkout cleans at once and the job runs" eval 'has "$daemon" "$A" "success	Passed in *" &&
  ! grep -q "^checkout: failed once" "$dsum"'
check "saying so in the summary" grep -qx "upkeep: stopped a Gradle daemon an earlier job left (pid 4242)" "$dsum"
check "and one taskkill could not end as not stopped" \
  eval 'grep -qx "upkeep: could not stop a Gradle daemon an earlier job left (pid 4747): ERROR: The process with PID 4747 could not be terminated." "$dsum" &&
  ! grep -q "^upkeep: stopped .*(pid 4747)" "$dsum"'

# --- the disk floor ----------------------------------------------------------------

# Its own prefix and commit, as the lone, held and update blocks have: a
# fresh runner that settled every commit above first took minutes on hosted
# Windows, past this block's wait (#614).
: >"$FAKE/just.log"
disk=$(prefix=disk/main/ qc 18 disk src/lib.rs)
echo "18 User false" >>"$FAKE/prs.tsv"
dhome=$LOCAL_CI_HOME/queue-disk
git clone --quiet "$FAKE_ORIGIN" "$dhome/mdoc"
QUEUE_CI_JOB=windows QUEUE_CI_HOME=$dhome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-disk QUEUE_CI_MIN_FREE_GB=100000000 \
  QUEUE_CI_PREFIXES=disk/main/ QUEUE_CI_FOREGROUND=1 bash scripts/queue-runner.sh run >"$tmp/disk.log" 2>&1 &
runner=$!
skip_why=''
disk_polls() { grep -c "matching-refs/heads/disk/main/" "$FAKE/gh.log" 2>/dev/null || true; }
# The status, then three more polls: it is posted once, not refreshed.
if ! wait_for eval 'grep -q "Waiting for disk space" "$FAKE/statuses.tsv" || exited "$runner"'; then
  missed "the disk-floor runner (disk.log)" "post that it waits for disk space" "$tmp/disk.log"
else
  # shellcheck disable=SC2034 # read in the eval
  polls=$(disk_polls)
  wait_for eval '[ "$(disk_polls)" -ge $((polls + 3)) ] || exited "$runner"' ||
    missed "the disk-floor runner (disk.log)" "poll three more times" "$tmp/disk.log"
fi
# queue-runner.sh stop ends it (queue-runner-setup.ps1 -Stop).
QUEUE_CI_JOB=windows QUEUE_CI_HOME=$dhome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-disk bash scripts/queue-runner.sh stop >"$tmp/disk-stop.log" 2>&1 || true
check "stop ends the runner" wait_for exited "$runner"
check "and says so" grep -qx "ci/windows runner: stopped" "$tmp/disk-stop.log"
stop_runner "$runner"
check "below the disk floor no job starts" [ ! -s "$FAKE/just.log" ]
check "and the oldest commit's status says so, once" \
  [ "$(grep -c "^$disk	$W	pending	Waiting for disk space: [0-9]* GB free; a job starts at 100000000 GB	https://ci.example/ci/queue-windows/status.txt" "$FAKE/statuses.tsv")" = 1 ]
check "as does status.txt" grep -q "^waiting: .* GB free; a job starts at 100000000 GB" "$LOCAL_CI_HOME/out/queue-disk/status.txt"
check "a stopped runner releases its lock" [ ! -e "$dhome/state/lock" ]

# --- a lone commit whose PR cannot be read at first ------------------------------

# Nothing else keeps the runner polling: `once` must not take the queue for
# empty while the commit waits to be settled again.
: >"$FAKE/just.log"
lone=$(prefix=lone/main/ qc 16 lone src/lib.rs)
echo "16 User false" >>"$FAKE/prs.tsv"
echo 2 >"$FAKE/pr-down-16"
lhome=$LOCAL_CI_HOME/queue-lone
git clone --quiet "$FAKE_ORIGIN" "$lhome/mdoc"
QUEUE_CI_HOME=$lhome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-lone QUEUE_CI_PREFIXES=lone/main/ \
  run_once windows "$tmp/lone.log"
check "a lone commit whose PR read fails is built once it can be read" has "$lone" "$W" "success	Passed in *"
check "after the runner said it was retrying" grep -q "${lone:0:7} .*could not read #16" "$tmp/lone.log"

# --- self-update --------------------------------------------------------------------

# A newer copy of the runner reaches main while a job runs: the installed
# copy finishes the job, then updates itself and restarts.
uhome=$LOCAL_CI_HOME/queue-update
git clone --quiet "$FAKE_ORIGIN" "$uhome/mdoc"
mkdir -p "$uhome/runner/scripts"
cp scripts/queue-runner.sh scripts/lib.sh "$uhome/runner/scripts/"
git_ fetch --quiet "$FAKE_ORIGIN" main
git_ checkout --quiet -B next-main FETCH_HEAD
echo '# a newer copy' >>"$tmp/work/scripts/queue-runner.sh"
git_ commit --quiet -am "a newer runner"
git_ rev-parse HEAD >"$FAKE/next-main"
git_ push --quiet "$FAKE_ORIGIN" HEAD:refs/heads/hold/next-main
bump=$(prefix=upd/main/ qc 13 bump src/lib.rs)
echo "13 User false" >>"$FAKE/prs.tsv"
# Its own 2-minute limit: on hosted Windows, Git Bash took 16 s for the
# checkout and lint alone (#525's first main run timed out there).
QUEUE_CI_HOME=$uhome QUEUE_CI_OUT=$LOCAL_CI_HOME/out/queue-update QUEUE_CI_PREFIXES=upd/main/ QUEUE_CI_TIMEOUT=120 \
  run_once windows "$tmp/update.log" "$uhome/runner/scripts/queue-runner.sh"
line_of() { grep -n "$1" "$tmp/update.log" | head -1 | cut -d: -f1; }
check "the job that brought it finishes" has "$bump" "$W" "success	Passed in *"
check "then the idle runner updates itself" grep -q "updated this runner's queue-runner.sh from main@" "$tmp/update.log"
check "after the result" [ "$(line_of "success $W on ${bump:0:7}")" -lt "$(line_of "updated this runner")" ]
check "to main's copy" cmp -s "$uhome/runner/scripts/queue-runner.sh" <(git_ show next-main:scripts/queue-runner.sh)
check "and restarts as it" [ "$(grep -c "runner started" "$tmp/update.log")" = 2 ]
check "which does not run the job again" [ "$(grep -c "^bump lint" "$FAKE/just.log")" = 1 ]
# Line endings aside, a copy that matches main's stays. No runner: these
# run whatever the update runner did.
skip_why=''
(
  # Its own count, which the parent adds: it once exited with the parent's,
  # which was then counted twice.
  failures=0
  export QUEUE_RUNNER_SOURCED=1
  # shellcheck source=../queue-runner.sh
  source scripts/queue-runner.sh
  # shellcheck disable=SC2034 # read by outdated_files
  checkout=$uhome/mdoc runner_dir=$tmp/crlf
  mkdir -p "$runner_dir"
  git -C "$checkout" fetch --quiet origin "+refs/heads/main:refs/queue-ci/main"
  git -C "$checkout" show refs/queue-ci/main:scripts/queue-runner.sh | sed 's/$/\r/' >"$runner_dir/queue-runner.sh"
  git -C "$checkout" show refs/queue-ci/main:scripts/lib.sh >"$runner_dir/lib.sh"
  check "a copy with CRLF line endings is not outdated" [ -z "$(outdated_files)" ]
  echo '# changed' >>"$runner_dir/lib.sh"
  check "a changed lib.sh is" [ "$(outdated_files)" = lib.sh ]
  exit "$failures"
) || failures=$((failures + $?))

if [ "$failures" -gt 0 ]; then
  for f in windows android mac pause disk lone held stale fresh daemon update; do
    echo "--- $f runner log" >&2
    cat "$tmp/$f.log" >&2 2>/dev/null || true
  done
  echo "--- statuses" >&2
  cat "$FAKE/statuses.tsv" >&2
  echo "--- just" >&2
  cat "$FAKE/just.log" >&2
  [ "$skipped" -eq 0 ] || echo "($skipped check(s) skipped after a runner missed its limit)" >&2
  die "$failures queue runner check(s) failed"
fi
echo "queue runner: all checks passed"

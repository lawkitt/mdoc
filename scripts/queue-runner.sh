#!/usr/bin/env bash
# Usage: QUEUE_CI_JOB=windows|android|macos scripts/queue-runner.sh [run|once|status|stop|pause|resume]
#
# The PC's runner for merge-queue commits. One job per instance:
# QUEUE_CI_JOB=windows posts ci/windows (scripts/setup.sh, just lint, just
# test-tier rust: the Rust tests and doctests, not the script suites, which
# hosted Linux and macOS run), QUEUE_CI_JOB=android posts
# ci/android (scripts/setup.sh, just android). Android is paused (#1610):
# the PC runs only the windows job and merge-gate waits for no ci/android;
# the android job stays for its revival. Each job has its own home
# ($LOCAL_CI_HOME/queue-<job>, E:\ci\queue-<job>) with its own CI checkout,
# target/ and state. It tests only queue commits, the branches under
# gh-readonly-queue/main/ and ci-shadow/main/ (the shadow trial), never PR
# heads or main: polled every 30 s with this machine's gh login, oldest
# first, one at a time.
#
# QUEUE_CI_JOB=macos is the maintainer's Mac, a fallback for desktop and iOS
# and posts a separate status for each. It takes work only once a hosted
# Mac job has waited two minutes for a runner, or was dropped without one.
# It runs at low priority on half the cores, with its own tools and without
# this user's GitHub login (mac_env), and starts no job on battery, under the
# disk floor, at a load of 20 or more, or while paused (`pause`, which also
# stops a running job; `resume`). A job the Mac slept through is an error, not
# a result. It posts nothing for a commit it does not test: hosted CI does.
#
# scripts/ci/merge-gate.sh reads its statuses (its header, pc_job and mac_job):
#   - a commit outside the job's area: success "Not affected: no core or
#     <area> change", or "Docs only", from the diff, without a build;
#   - a group holding a fork or bot PR: nothing; merge-gate runs it hosted
#     (a PR that cannot be read is retried at the next poll, never taken
#     for third-party);
#   - a build: pending "Running <step> (<elapsed>)" at the start, at each
#     step and at least every 4 minutes (the heartbeat: 10 minutes without
#     one sends the job to hosted CI), then success "Passed in <time>",
#     failure "Failed in <step>" or "Timed out in <step>", or error for a
#     runner error or a commit the queue dropped while it ran. Each links its
#     log folder. A failure names the failing tests: nextest's from the log,
#     Gradle's from its JUnit XML (android:<class>#<method>); a checkout
#     error names git's first error.
# Whole-job limits: 30 minutes (windows), 40 (android), and a job stopped for
# one, or by `stop`, ends with all it started (on Windows, its job object:
# box_job), CI's emulator included; gh calls and fetches
# end after a minute, so a stalled one cannot hold the limit or the heartbeat
# up; setup and the checkout retry once, tests never. Upkeep: a job starts
# only with 40 GB free (a pending status says so once, so the heartbeat goes
# stale and merge-gate falls back), deletes target/ first when it is over
# 60 GB or rust-toolchain.toml changed, removes a .git/index.lock over 10
# minutes old and (Android) ends a Gradle daemon an earlier job left in the
# checkout, keeps headless renders only from a failed job, and output older
# than 7 days or past 20 GB goes, oldest first. While ci/android runs its
# Android step on the same machine, ci/windows runs the Rust tests on half
# its threads (12), as the PC's lanes build (#1163).
# Results are under $LOCAL_CI_HOME/out/queue-<job>/<sha>/ (log.txt;
# summary.txt with each step, the failing tests and, on a failure, the log's
# last 60 lines), which the local CI web task serves at
# $LOCAL_CI_URL/queue-<job>/; status.txt there has the runner's heartbeat, job
# and queue, an "offline:" line while it cannot read GitHub or origin (status
# then fails), a "checkout: failed on" line from a failed checkout until a
# job checks out again, and a "tailnet: /ci not served" line while
# `tailscale serve` does not list /ci. status checks that at once, and that
# status.txt answers at its tailnet URL, and fails when either does not.
#
#   run     the runner loop (what the scheduled task runs)
#   once    the loop until nothing is queued or running, then exit
#   status  the runner's status file and recent log
#   stop    stop the runner, its job and everything under them
#   pause   (macos) start no job and stop the running one, until resume
#
# Installed by scripts/ci/queue-runner-setup.ps1 (the Mac:
# scripts/ci/queue-runner-mac.sh) as a copy in
# $QUEUE_CI_HOME/runner/scripts/, which replaces itself with main's
# queue-runner.sh and lib.sh when idle and they differ. Settings are the
# QUEUE_CI_* variables in config(), also read from $QUEUE_CI_HOME/runner.env.
# Bash 3.2 compatible; scripts/ci/test-queue-runner.sh checks it against fakes.
# The folder this copy runs from, before lib.sh moves to the repository root.
runner_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
# shellcheck source=lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

every_area='core desktop recognition ios android ci'

config() {
  job=${QUEUE_CI_JOB:-}
  case "$job" in
    windows | android | macos) ;;
    *) die "set QUEUE_CI_JOB to windows, android or macos" ;;
  esac
  if [ -z "${LOCAL_CI_HOME:-}" ]; then
    if [ "$(platform)" = windows-x64 ]; then LOCAL_CI_HOME=/e/ci; else LOCAL_CI_HOME=$HOME/ci; fi
  fi
  home=${QUEUE_CI_HOME:-$LOCAL_CI_HOME/queue-$job}
  if [ -f "$home/runner.env" ]; then
    set -a
    # shellcheck source=/dev/null
    source "$home/runner.env"
    set +a
  fi
  context=ci/$job
  [ "$job" != macos ] || context='ci/macos (Mac)'
  repo=${QUEUE_CI_REPO:-lawkitt/mdoc}
  prefixes=${QUEUE_CI_PREFIXES:-gh-readonly-queue/main/ ci-shadow/main/}
  checkout=$home/mdoc
  state=$home/state
  out=${QUEUE_CI_OUT:-$LOCAL_CI_HOME/out/queue-$job}
  url=${QUEUE_CI_URL:-}
  [ -n "$url" ] || [ -z "${LOCAL_CI_URL:-}" ] || url=$LOCAL_CI_URL/queue-$job
  poll_s=${QUEUE_CI_POLL:-30}
  tick_s=${QUEUE_CI_TICK:-5}
  # merge-gate takes a pending status 10 minutes old for a PC that is off.
  heartbeat_s=${QUEUE_CI_HEARTBEAT:-240}
  # The longest a gh call or fetch may take.
  net_s=${QUEUE_CI_NET_TIMEOUT:-60}
  # How long a failed checkout waits before its one retry.
  clean_wait_s=${QUEUE_CI_CLEAN_WAIT:-30}
  # A .git/index.lock this old is no live git's (stale_index_lock).
  stale_lock_s=${QUEUE_CI_STALE_LOCK:-600}
  # Where Gradle keeps its daemons' logs (stop_gradle_daemons).
  gradle_home=${GRADLE_USER_HOME:-$HOME/.gradle}
  [ -z "${GRADLE_USER_HOME:-}" ] || ! command -v cygpath >/dev/null || gradle_home=$(cygpath -u "$gradle_home")
  # The Android runner's status.txt, which the Windows job's test step reads
  # (android_running), and the threads that step keeps to while it runs.
  android_status=${QUEUE_CI_ANDROID_STATUS:-$LOCAL_CI_HOME/out/queue-android/status.txt}
  share_threads=${QUEUE_CI_SHARE_THREADS:-12}
  procs_cmd=${QUEUE_CI_PROCS:-}
  # The job's area (scripts/ci/ci-areas.txt), steps and whole-job limit.
  case "$job" in
    windows) area=desktop steps='setup lint test' limit_s=${QUEUE_CI_TIMEOUT:-1800} ;;
    android) area=android steps='setup android' limit_s=${QUEUE_CI_TIMEOUT:-2400} ;;
    # What hosted ci/macos runs (ci-desktop.yml). An hour: half the cores,
    # and the first build is cold.
    macos) area=desktop steps='setup lint scripts ffi test' limit_s=${QUEUE_CI_TIMEOUT:-3600} ;;
  esac
  # How long a hosted Mac job may wait for a runner before the Mac takes
  # the commit, and the load at which the Mac starts none.
  hosted_wait_s=${QUEUE_CI_HOSTED_WAIT:-$mac_fallback_delay}
  max_load=${QUEUE_CI_MAX_LOAD:-20}
  # A stopped job's processes found by command line, not by parent: CI's
  # emulator (scripts/android/android-emulator.sh ci), started in the
  # background, outlives its parent and a stopped job (#1554).
  kill_also=''
  [ "$job" != android ] || kill_also='-avd mdoc-ci '
  # The job in a Windows job object (box_job); QUEUE_CI_BOX=no runs it
  # without one.
  boxed=false
  if [ "$(platform)" = windows-x64 ] && [ "${QUEUE_CI_BOX:-yes}" != no ] && command -v powershell.exe >/dev/null; then
    boxed=true
  fi
  min_free_gb=${QUEUE_CI_MIN_FREE_GB:-40}
  target_max_gb=${QUEUE_CI_TARGET_MAX_GB:-60}
  out_max_kb=$((${QUEUE_CI_OUT_MAX_GB:-20} * 1048576))
  keep_days=${QUEUE_CI_KEEP_DAYS:-7}
  # The tailnet page: `tailscale serve` must list /ci (the web task of
  # scripts/ci/queue-runner-setup.ps1 sets it); status.txt checks every 10 min.
  tailscale_cmd=${QUEUE_CI_TAILSCALE:-tailscale}
  # The Mac's results stay on the Mac.
  [ "$job" != macos ] || tailscale_cmd=''
  tailnet_s=600
}

# Git Bash starts a process in about 0.1 s on the idle PC and several times
# that beside a build, and a command substitution is one too, so what the
# loop does every tick or for every listed commit asks bash itself: the time
# from EPOCHSECONDS and printf (bash 5; macOS /bin/bash 3.2 runs date), a
# commit's short name by expansion, the done list from memory.

# Sets utc to the time now, as logs and status.txt write it.
utc_now() {
  if [ -n "${EPOCHSECONDS:-}" ]; then
    TZ=UTC0 printf -v utc '%(%Y-%m-%dT%H:%M:%SZ)T' -1
  else
    utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  fi
}

log() {
  local utc
  utc_now
  printf '%s %s\n' "$utc" "$*"
}

duration() { printf '%dm%02ds' $(($1 / 60)) $(($1 % 60)); }

# How a step reads in logs and statuses.
label() {
  case "$1" in
    checkout) echo checkout ;;
    ios) echo "iOS simulator ($ios_parts)" ;;
    setup) echo scripts/setup.sh ;;
    test) echo "just test-tier rust" ;;
    scripts) echo "just test-tier scripts" ;;
    ffi) echo "just mobile --ffi" ;;
    *) echo "just $1" ;;
  esac
}

g() { git -C "$checkout" "$@"; }

# Runs a network command, ended after net_s: a stalled gh or git fetch would
# otherwise stop the heartbeat and the job's time limit with it.
bounded() { # command...
  local pid watch rc=0
  "$@" 9>&- &
  pid=$!
  # A leftover sleep must not retain the output pipe or the Mac build lock.
  (sleep "$net_s" && kill -TERM "$pid" 2>/dev/null) >/dev/null 2>&1 9>&- &
  watch=$!
  wait "$pid" || rc=$?
  kill "$watch" 2>/dev/null || true
  wait "$watch" 2>/dev/null || true
  return "$rc"
}

# A fetch from origin, bounded.
fetch() { bounded git -C "$checkout" fetch --quiet --no-tags --force origin "$@"; }

# --- GitHub -----------------------------------------------------------------

# The queue commits: `<branch> <sha>` lines. False when GitHub cannot be read.
list_queue() {
  local p
  for p in $prefixes; do
    bounded gh api --paginate "repos/$repo/git/matching-refs/heads/$p" \
      --jq '.[] | "\(.ref | sub("^refs/heads/"; "")) \(.object.sha)"' || return 1
  done
}

# `<author type> <cross-repository>` of PR $1. False when it cannot be read;
# its error is in $state/gh.err (a 404 when GitHub has no such PR).
pr_kind() {
  bounded gh api "repos/$repo/pulls/$1" --jq '"\(.user.type) \(.head.repo.full_name != .base.repo.full_name)"' 2>"$state/gh.err"
}

# Sets post_ok to whether GitHub took it.
post() { # sha state description [target url]
  local args=(api -X POST "repos/$repo/statuses/$1" -f "state=$2" -f "context=$context"
    -f "description=$(fit_description "$3")")
  [ -z "${4:-}" ] || args+=(-f "target_url=$4")
  local try
  post_ok=true
  for try in 1 2 3; do
    if bounded gh "${args[@]}" >/dev/null; then
      log "$2 $context on ${1:0:7}: $3"
      return 0
    fi
    [ "$try" -eq 3 ] || sleep "$tick_s"
  done
  post_ok=false
  log "warning: could not post $2 $context on ${1:0:7}: $3"
}

# --- settling new commits -----------------------------------------------------

# Sets done_list to the commits of $state/done, one per line: every poll
# asks is_done about every listed commit.
read_done() {
  done_list=''
  [ ! -f "$state/done" ] || done_list=$(tr -d '\r' <"$state/done")
  done_count=0
  [ -z "$done_list" ] || done_count=$(($(wc -l <<<"$done_list")))
}

is_done() { [[ $'\n'$done_list$'\n' == *$'\n'"$1"$'\n'* ]]; }

# A commit with a final status (or none to post) is never looked at again.
mark_done() {
  echo "$1" >>"$state/done"
  done_list+="${done_list:+$'\n'}$1"
  done_count=$((done_count + 1))
  if [ "$done_count" -gt 1000 ]; then
    tail -n 500 "$state/done" >"$state/done.new" && mv -f "$state/done.new" "$state/done"
    read_done
  fi
}

# The areas a queue commit brings onto main: merge-base(main, sha)..sha, by
# the commit's own area table (every area when it has none); none when its
# own change, against its one parent, is docs only (docs_only in lib.sh).
commit_areas() { # sha merge-base
  local table
  if ! table=$(g show "$1:scripts/ci/ci-areas.txt" 2>/dev/null); then
    echo "$every_area"
    return 0
  fi
  if [ "$2" != "$1" ] && [ "$(g rev-list --parents -n 1 "$1" | wc -w)" -eq 2 ] &&
    g diff --no-renames --name-only -z "$1^1" "$1" | docs_only "$table"; then
    return 0
  fi
  g diff --no-renames --name-only -z "$2" "$1" | changed_areas "$table"
}

# PR numbers from the commit subjects between $1 and $2: squash merges end
# "(#N)", merge commits say "Merge pull request #N" (as merge-gate reads them).
group_prs() { # merge-base sha
  g log --format=%s "$1..$2" | sed -nE 's/.*\(#([0-9]+)\)$/\1/p; s/^Merge pull request #([0-9]+).*/\1/p' | sort -u
}

# True when the group holds third-party code: a PR from a fork or by a bot,
# one GitHub does not know (404), or no PR number at all. Sets third_why.
# Exit 2 when a PR could not be read (GitHub down, a network or login
# error): undecided, so the commit is settled again at the next poll rather
# than left to hosted CI for good.
third_party() { # merge-base sha
  local prs pr line kind cross
  prs=$(group_prs "$1" "$2") || prs=''
  if [ -z "$prs" ]; then
    third_why="no PR number in its commit subjects"
    return 0
  fi
  for pr in $prs; do
    if ! line=$(pr_kind "$pr" | tr -d '\r'); then
      if ! grep -q 'HTTP 404' "$state/gh.err" 2>/dev/null; then
        third_why="could not read #$pr: $(tr -d '\r' <"$state/gh.err" 2>/dev/null | head -n 1)"
        return 2
      fi
      line='unknown true'
    fi
    read -r kind cross <<<"$line"
    if [ "$kind" != User ] || [ "$cross" != false ]; then
      third_why="#$pr (author ${kind:-unknown}, from a fork: ${cross:-unknown})"
      return 0
    fi
  done
  return 1
}

# Decides a new queue commit: a status from its diff, nothing for third-party
# code, or a place in the build queue.
settle() { # branch sha
  local branch=$1 sha=$2 mb areas text=''
  if ! mb=$(g merge-base refs/queue-ci/main "$sha"); then
    log "warning: ${sha:0:7} shares no history with main; building it"
    mb=$sha
  fi
  if ! areas=$(commit_areas "$sha" "$mb"); then
    log "warning: ${sha:0:7}: could not read its areas; building it"
    areas=$every_area
  fi
  if [ -z "$areas" ]; then
    text="Docs only"
  elif [ "$job" = macos ] && affects ios "$areas"; then
    : # The Mac also covers iOS-only changes.
  elif ! affects "$area" "$areas"; then
    text="Not affected: no core or $area change"
  fi
  if [ -n "$text" ]; then
    if [ "$job" = macos ]; then
      mark_done "$sha"
      return 0
    fi
    post "$sha" success "$text"
    ! $post_ok || mark_done "$sha"
    return 0
  fi
  local rc=0
  third_party "$mb" "$sha" || rc=$?
  case "$rc" in
    0)
      log "${sha:0:7} $branch: third-party code ($third_why); left to hosted CI"
      mark_done "$sha"
      return 0
      ;;
    2)
      log "warning: ${sha:0:7} $branch: $third_why; retrying at the next poll"
      unsettled+="${unsettled:+, }${sha:0:7} ($third_why)"
      return 0
      ;;
  esac
  local targets=''
  if [ "$job" = macos ]; then
    if affects desktop "$areas" && ! is_done "$sha/macos"; then targets=macos; fi
    if affects ios "$areas" && ! is_done "$sha/ios"; then
      targets="${targets:+$targets }ios"
      # Keep this decision across desktop work, restarts and advances of main.
      if ! is_done "$sha/ios-unit" && ! is_done "$sha/ios-full"; then
        if needs_ios_ui "$branch" "$sha" "$mb"; then mark_done "$sha/ios-full"; else mark_done "$sha/ios-unit"; fi
      fi
    fi
    if [ -z "$targets" ]; then
      mark_done "$sha"
      return 0
    fi
  fi
  log "${sha:0:7} $branch: queued ($areas)"
  queued+="$(g log -1 --format=%ct "$sha") $(g rev-list --count "$sha") $sha $branch${targets:+ $targets}"$'\n'
}

# Sets listed to the queue's `<branch> <sha>` lines, settles new commits,
# and stops a job whose commit left the queue. False when GitHub or origin
# cannot be read.
poll() {
  local listing branch sha ref kept='' ct n
  if ! listing=$(list_queue | tr -d '\r'); then
    log "warning: could not list the queue; retrying at the next poll"
    unreachable "could not list the queue on GitHub"
    return 1
  fi
  if ! fetch "+refs/heads/main:refs/queue-ci/main"; then
    log "warning: could not fetch main; retrying at the next poll"
    unreachable "could not fetch main from origin"
    return 1
  fi
  [ -z "$offline_since" ] || log "GitHub reachable again after $(duration $((${EPOCHSECONDS:-$(date +%s)} - offline_since)))"
  offline_since='' offline_why='' unsettled=''
  listed=$listing
  polled=true
  [ -z "$run_pid" ] || is_listed "$run_sha" || stop_dropped
  if [ "$job" = macos ] && [ -n "$run_pid" ]; then
    case "$(hosted_need "$run_sha" "$mac_kind")" in
      passed) stop_mac "hosted CI finished first" success ;;
      failed) stop_mac "hosted CI failed" ;;
    esac
  fi
  if [ "$job" = macos ]; then close_mac_waits; fi
  # Commits that left the queue leave the build queue.
  while read -r ct n sha branch; do
    [ -z "$sha" ] || ! is_listed "$sha" || kept+="$ct $n $sha $branch"$'\n'
  done <<<"$queued"
  queued=$kept
  while read -r branch sha; do
    if [ -z "$sha" ] || [ "$sha" = "$run_sha" ]; then continue; fi
    ! is_done "$sha" || continue
    [[ $queued != *" $sha "* ]] || continue
    if ! fetch "+refs/heads/$branch:refs/queue-ci/c/$sha" ||
      [ "$(g rev-parse "refs/queue-ci/c/$sha")" != "$sha" ]; then
      log "warning: could not fetch $branch at ${sha:0:7}"
      unsettled+="${unsettled:+, }${sha:0:7} (could not fetch it)"
      continue
    fi
    settle "$branch" "$sha"
  done <<<"$listing"
  # The refs of commits done or gone from the queue.
  for ref in $(g for-each-ref --format='%(refname)' refs/queue-ci/c/); do
    sha=${ref##*/}
    [ "$sha" = "$run_sha" ] || [[ $queued == *" $sha "* ]] || g update-ref -d "$ref" || true
  done
}

is_listed() { [[ $'\n'$listed$'\n' == *" $1"$'\n'* ]]; }

# A poll that could not read the queue: status.txt says so from the first
# failure on, so a fresh heartbeat with "queue: empty" never hides a runner
# that cannot see GitHub (the PC lost its route to GitHub for hours on
# 2026-11-04 while its status page looked idle).
unreachable() { # why
  if [ -z "$offline_since" ]; then
    local utc
    utc_now
    offline_since=${EPOCHSECONDS:-$(date +%s)} offline_at=$utc
  fi
  offline_why=$1
}

# --- the Mac, a fallback for desktop and iOS (#1940) ----------------------------

# One request for both sets. The iOS summary can fail merely because a
# worker never started, so use the actual parts to detect runner starvation.
hosted_parts() { # sha
  local run
  run=$(bounded gh api "repos/$repo/actions/workflows/queue.yml/runs?head_sha=$1&per_page=1" --jq '.workflow_runs[0].id // empty') || return 1
  [ -n "$run" ] || return 0
  # shellcheck disable=SC2016 # jq variables
  bounded gh api "repos/$repo/actions/runs/$run/jobs?filter=latest&per_page=100" --jq '.jobs[]
    | (.name | split(" / ") | last) as $name
    | (if ($name == "ci/macos (checks)" or $name == "ci/macos (tests)") then "macos"
       elif ($name == "ci/ios (core)" or $name == "ci/ios (unit)" or $name == "ci/ios (ui)") then ("ios-" + ($name | capture("[(](?<part>[^)]+)").part))
       elif $name == "ci/ios" and .conclusion == "success" then "ios-pass"
       else empty end) as $kind
    | "\(.status) \(.conclusion // "-") \(if (.runner_name // "") == "" then "none" else "runner" end) \(.created_at | fromdateiso8601) \($kind) \(.id)"'
}

hosted_need() { # sha [macos|ios] [already fetched rows]
  local parts
  if [ "$#" -ge 3 ]; then parts=$3; else parts=$(hosted_parts "$1") || parts=''; fi
  awk -v k="${2:-macos}" -v t="${EPOCHSECONDS:-$(date +%s)}" -v w="$hosted_wait_s" '
    k == "ios" && $5 == "ios-pass" { finished = 1 }
    $5 ~ /^ios-(unit|core|ui)$/ { $5 = "ios" }
    NF == 0 || ($5 ? $5 : "macos") != k { next }
    { n++ }
    $2 == "success" { ok++ }
    $2 == "failure" || $2 == "timed_out" { bad = 1 }
    $3 == "none" && ($2 == "cancelled" || ($1 != "completed" && t - $4 >= w)) { due = 1 }
    END { if (bad) print "failed"; else if (finished || (k == "macos" && n > 1 && ok == n)) print "passed"; else if (due) print "due"; else print "wait" }' <<<"$parts"
}

# Why this Mac starts no job now, or nothing.
mac_blocked() {
  local load free
  if [ -e "$state/paused" ]; then
    echo "paused"
    return 0
  fi
  if [[ $(pmset -g batt 2>/dev/null) != *"'AC Power'"* ]]; then
    echo "not on AC power"
    return 0
  fi
  # "{ 2.25 1.92 1.83 }"; a comma in some locales.
  load=$(sysctl -n vm.loadavg 2>/dev/null | awk '{ print int($2) }')
  if [ "${load:-0}" -ge "$max_load" ]; then
    echo "load $load; a job starts below $max_load"
    return 0
  fi
  free=$(disk_free_gb)
  [ "${free:-0}" -ge "$min_free_gb" ] || echo "disk ${free:-?} GB free; a job starts at $min_free_gb GB"
}

# When this Mac last woke, in epoch seconds.
mac_woke() { sysctl -n kern.waketime 2>/dev/null | sed -nE 's/^\{ sec = ([0-9]+).*/\1/p'; }

# What the job's steps run with: the runner's own Rust and tools, so a
# commit's setup.sh never replaces this user's; no GitHub login, by token,
# gh's config, git's credential helper or the SSH agent; an empty mdoc
# profile; half the cores. A guard against accidents, not a sandbox.
mac_env() {
  # The supervising runner holds the lease, never a compiler or daemon.
  exec 9>&-
  export MDOC_MAC_BUILD_LOCKED=1
  local cores
  cores=$(sysctl -n hw.ncpu 2>/dev/null) || cores=8
  unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN SSH_AUTH_SOCK
  export GH_CONFIG_DIR=$home/no-login GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0
  export CARGO_HOME=$home/cargo RUSTUP_HOME=$home/rustup MDOC_ANDROID_HOME=$home/android PATH=$home/cargo/bin:$PATH
  export MDOC_DEV_PROFILE=$home/empty-profile
  export CARGO_BUILD_JOBS=$((cores / 2)) NEXTEST_TEST_THREADS=$((cores / 2)) RUST_TEST_THREADS=$((cores / 2))
  rm -rf "${home:?}/no-login" "${home:?}/empty-profile"
  mkdir -p "$GH_CONFIG_DIR" "$MDOC_DEV_PROFILE"
}

# A killed xcodebuild can outlast the job shell's EXIT trap. Only remove
# the recorded device when CoreSimulator confirms both its ID and name.
cleanup_mac_device() {
  local id name actual
  [ "$job" = macos ] && [ -s "$state/ios-device" ] || return 0
  read -r id name <"$state/ios-device" || return 0
  [[ $name == mdoc-ci-mdoc-ios.* && $id =~ ^[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}$ ]] || return 0
  actual=$(bounded xcrun simctl list devices -j |
    jq -r --arg id "$id" '.devices[][] | select(.udid == $id) | .name') || return 0
  if [ "$name" = "$actual" ]; then
    bounded xcrun simctl shutdown "$id" >/dev/null 2>&1 || true
    bounded xcrun simctl delete "$id" || return 0
  fi
  rm -f "$state/ios-device"
}

# Ends the running job without a result: merge-gate goes by hosted CI.
stop_mac() { # why
  log "${run_sha:0:7}: stopping its job: $1"
  echo "queue-runner: stopped: $1" >>"$run_dir/log.txt"
  kill_job "$run_pid"
  if [ "${2:-}" = success ]; then
    finish success "Hosted tests passed first. Local run stopped."
  else
    finish error "Stopped: $1"
  fi
}

# The queue branch can name the previous entry in a stack. Only narrow
# to unit when both bases agree and the whole diff rules out iOS changes.
needs_ios_ui() { # branch sha merge-base
  local table
  if [[ $1 == gh-readonly-queue/main/* && ${1##*-} != "$3" ]]; then return 0; fi
  if [ -n "$3" ] && [ "$3" != "$2" ] &&
    table=$(g show "$2:scripts/ci/ci-areas.txt") && [ -n "$table" ] &&
    g diff --no-renames --name-only -z "$3" "$2" >"$state/ios-paths" &&
    [ -s "$state/ios-paths" ] && ! own_area ios "$table" <"$state/ios-paths"; then
    return 1
  fi
  return 0
}

# Only reuse a completed sibling from the current Queue run. Carry its
# check ID to the gate as the oldest acceptable success for that part.
ios_sibling() { # hosted rows
  awk '
    $5 == "ios-unit" || $5 == "ios-ui" {
      if ($1 == "completed" && $2 == "success" && $6 ~ /^[1-9][0-9]*$/) { n++; part=substr($5,5); id=$6 }
    }
    END { if (n == 1) print part, id }' <<<"$1"
}

# Only publish a change of reason or a heartbeat. Keep fluctuating load
# readings from triggering a workflow every poll.
mac_wait() { # sha reason
  local now=${EPOCHSECONDS:-$(date +%s)} key=${2%% *} last='' at=0 file="$state/wait-$1-$mac_kind"
  if [ -f "$file" ]; then read -r last at <"$file" || last=''; fi
  if [ "$last" != "$key" ] || [ $((now - at)) -ge "$heartbeat_s" ]; then
    post "$1" pending "Waiting for Mac: $2"
    if $post_ok; then echo "$key $now" >"$file"; fi
  fi
}

# A blocked commit can leave the queue while this Mac is still busy.
# Each area has its own pending status, even across runner restarts.
close_mac_waits() {
  local file key sha context
  for file in "$state"/wait-*-*; do
    [ -f "$file" ] || continue
    key=${file##*/wait-}
    sha=${key%-*}
    is_listed "$sha" && continue
    context="ci/${key##*-} (Mac)"
    if g merge-base --is-ancestor "$sha" refs/queue-ci/main 2>/dev/null; then
      post "$sha" success "Hosted checks cleared the gate before the Mac started."
    else
      post "$sha" error "Left the queue before the Mac started."
    fi
    if $post_ok; then rm -f "$file"; fi
  done
}

# Starts the oldest queued commit hosted CI has no runner for. One hosted CI
# has decided is done with.
start_next_mac() {
  local ct n sha branch targets parts why need
  waiting=''
  while read -r ct n sha branch targets; do
    [ -n "$sha" ] || continue
    parts=$(hosted_parts "$sha") || continue
    for mac_kind in $targets; do
      is_done "$sha/$mac_kind" && continue
      context="ci/$mac_kind (Mac)"
      need=$(hosted_need "$sha" "$mac_kind" "$parts")
      case "$need" in
        passed | failed)
          if [ -f "$state/wait-$sha-$mac_kind" ]; then
            if [ "$need" = passed ]; then
              post "$sha" success "Hosted tests passed before the Mac started."
            else
              post "$sha" error "Hosted tests failed before the Mac started."
            fi
            $post_ok || continue
            rm -f "$state/wait-$sha-$mac_kind"
          fi
          mark_done "$sha/$mac_kind"
          ;;
        wait) continue ;;
        due)
          why=$(mac_blocked)
          if [ -z "$why" ] && ! mac_build_lock try; then why="local build in progress"; fi
          if [ -n "$why" ]; then
            waiting="${sha:0:7} has no hosted runner, but this Mac starts no job: $why"
            mac_wait "$sha" "$why"
            continue
          fi
          rm -f "$state/wait-$sha-$mac_kind"
          sibling=''
          if [ "$mac_kind" = ios ]; then
            ios_parts=all
            if is_done "$sha/ios-unit" && [[ $parts != *" ios-ui"* ]]; then
              ios_parts=unit
            else
              sibling=$(ios_sibling "$parts")
              case "$sibling" in
                "unit "*) ios_parts=ui ;;
                "ui "*) ios_parts=unit ;;
              esac
            fi
            steps='setup ios'
          else
            steps='setup lint scripts ffi test'
          fi
          unqueue "$sha"
          start_job "$branch" "$sha"
          return 0
          ;;
      esac
    done
    [ -z "$waiting" ] || return 1
    # Keep a mixed commit live until both results have owners.
    if { ! affects macos "$targets" || is_done "$sha/macos"; } &&
      { ! affects ios "$targets" || is_done "$sha/ios"; }; then
      mark_done "$sha"
      unqueue "$sha"
    fi
  done <<<"$(queue_sorted)"
  return 1
}

# --- the job ----------------------------------------------------------------

dir_kb() { du -sk "$1" 2>/dev/null | awk '{ print $1 }'; }

disk_free_gb() { df -Pk "$home" | awk 'NR == 2 { print int($4 / 1048576) }'; }

# Output folders older than keep_days, then the oldest while the output is
# over out_max_kb. Never while a job runs.
prune_out() {
  [ -d "$out" ] || return 0
  local d
  while IFS= read -r d; do
    d=${d##*/}
    log "deleting $out/$d: older than $keep_days days"
    rm -rf "${out:?}/${d:?}"
  done < <(find "$out" -mindepth 1 -maxdepth 1 -type d -mtime +$((keep_days - 1)))
  while [ "$(dir_kb "$out")" -gt "$out_max_kb" ]; do
    # shellcheck disable=SC2012 # the folders are short commit hashes
    d=$(cd "$out" && ls -1dtr -- */ 2>/dev/null | head -n 1)
    d=${d%/}
    [ -n "$d" ] || break
    log "deleting $out/$d: the output is over $((out_max_kb / 1048576)) GB"
    rm -rf "${out:?}/${d:?}"
  done
}

# Why a job deletes target/ first: the commit's rust-toolchain.toml differs
# from the last job's. Remembers this one's.
toolchain_reason() { # sha
  local now was
  now=$(g rev-parse --verify --quiet "$1:rust-toolchain.toml") || now=none
  was=$(cat "$state/toolchain" 2>/dev/null || true)
  echo "$now" >"$state/toolchain"
  [ -z "$was" ] || [ "$was" = "$now" ] || echo "rust-toolchain.toml changed"
}

# Standard input without colours, cursor moves or carriage returns at line ends.
plain() { sed -e "s/$(printf '\033')\[[0-9;?]*[A-Za-z]//g" -e "s/$(printf '\r')\$//"; }

# The failing tests nextest named in a log, one per line, without its retry
# count or padded progress counter ("( 958/1944)", as on the PC).
failed_tests() { # log
  plain <"$1" |
    sed -nE 's/^ *(FAIL|TIMEOUT|SIG[A-Z]+) +\[[^]]*\] +(\( *[0-9]+\/[0-9]+\) +)?//p' | sort -u
}

# The failing tests in Gradle's JUnit XML under the folders, as
# android:<class>#<method> (the form of .config/quarantine.txt). Gradle's log
# names none for emulator tests, only "There were failing tests" (#614). It
# writes <testcase> as `/>`, ` />` or `>`; only the last holds a <failure>.
gradle_failed_tests() { # folder...
  # A folder Gradle did not write is no error (pipefail would make it one).
  { find "$@" -type f -name 'TEST-*.xml' -exec sed -nE '/<testcase /{s/.*<testcase name="([^"]*)" classname="([^"]*)".*/android:\2#\1/;h;}
    /<(failure|error)[ >]/{x;p;}' {} + 2>/dev/null || true; } | sort -u
}

# The Android job's Gradle reports and JUnit XML, into the job's folder.
copy_android_outputs() { # dir
  local build=apps/android/app/build
  [ ! -d "$build/reports" ] || cp -R "$build/reports" "$1/android-reports" || true
  [ ! -d "$build/outputs/androidTest-results" ] || cp -R "$build/outputs/androidTest-results" "$1/androidTest-results" || true
  [ ! -d "$build/test-results" ] || cp -R "$build/test-results" "$1/test-results" || true
}

# The last lines of a failed job's log, for summary.txt.
log_excerpt() { # dir
  echo "--- log.txt, last 60 lines"
  { tail -n 60 "$1/log.txt" 2>/dev/null || true; } | plain
}

# Live processes named $1 (git, java) as "<pid> <start epoch> <command
# line>" rows: Windows' own list on the PC (Git Bash's ps shows neither
# native git.exe nor java.exe with its arguments), ps elsewhere.
# QUEUE_CI_PROCS names a stand-in command (scripts/ci/test-queue-runner.sh).
proc_rows() { # name
  if [ -n "$procs_cmd" ]; then
    "$procs_cmd" "$1" || true
  elif [ "$(platform)" = windows-x64 ]; then
    powershell.exe -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process -Filter \"Name='$1.exe'\" |
      ForEach-Object { '{0} {1} {2}' -f \$_.ProcessId, ([DateTimeOffset]\$_.CreationDate).ToUnixTimeSeconds(), \$_.CommandLine }" \
      2>/dev/null | tr -d '\r' || true
  else
    # etime is [[dd-]hh:]mm:ss.
    ps -A -o pid= -o etime= -o args= 2>/dev/null | awk -v now="${EPOCHSECONDS:-$(date +%s)}" -v name="$1" '{
      e = $2; d = 0
      if (index(e, "-")) { split(e, a, "-"); d = a[1]; e = a[2] }
      n = split(e, t, ":")
      s = (n == 3 ? t[1] * 3600 + t[2] * 60 + t[3] : t[1] * 60 + t[2]) + d * 86400
      c = $3; sub(/.*\//, "", c)
      if (c != name) next
      $2 = now - s; print
    }' || true
  fi
}

# A git killed mid-command leaves .git/index.lock, and every checkout then
# fails until it goes: from 04:38Z to 14:30Z on 2026-11-25 (E: was near full),
# each job a runner error, each commit tested on hosted CI instead (#1245).
# The runner is this checkout's only user. At the checkout its job runs no
# other git, and its loop runs none that takes the index (fetch, update-ref,
# merge-base, show, log, diff between commits). So a lock older than
# stale_lock_s is removed, unless a job's `git checkout` that started before
# the lock still runs: an earlier job's, stalled after its shell was killed.
# A younger lock is left: the checkout's retry finds it again.
stale_index_lock() { # dir
  local f=$checkout/.git/index.lock at age
  [ -f "$f" ] || return 0
  at=$(file_epoch "$f")
  age=$((${EPOCHSECONDS:-$(date +%s)} - at))
  [ "$age" -ge "$stale_lock_s" ] || return 0
  # Its owner created it, so started first (2 s for the clocks' rounding).
  if proc_rows git | awk -v t=$((at + 2)) '$2 <= t && / checkout --quiet --force --detach /' | grep -q .; then
    echo "queue-runner: an index.lock $((age / 60)) min old, but a git checkout older than it still runs; left"
    return 0
  fi
  rm -f "$f" || return 0
  echo "queue-runner: upkeep: removed a stale index.lock (age $((age / 60)) min)"
  echo "upkeep: removed a stale index.lock (age $((age / 60)) min)" >>"$1/summary.txt"
}

# A Gradle daemon can outlive a stopped Android job: the single-use daemon
# that --no-daemon forks for org.gradle.jvmargs, with its Kotlin daemon
# under it. On Windows it keeps files in apps/android/.gradle/ and build/
# open, so git clean cannot remove them, after the 30 s retry too: 55ae9d4
# (18 minutes after a stopped job), 227221a and 8b13c92 (#1245). Before the
# clean, the Android job ends each live Gradle daemon whose last build, by
# its log in $gradle_home/daemon/, was in this checkout. The runner is the
# checkout's only user and its job has not started Gradle yet, so that
# daemon is a stopped job's. A lane's daemon builds elsewhere and stays;
# `gradlew --stop` would stop every daemon of that Gradle version on the PC,
# a lane's build too. Excluding apps/android/.gradle/ from the clean would
# not do: two of the three also held files under app/build/. Windows only
# (taskkill): elsewhere an open file can be deleted.
stop_gradle_daemons() { # dir
  command -v taskkill >/dev/null 2>&1 || return 0
  local want pid start f last out stopped=false
  want="currentDir=$(native_path "$checkout/apps/android")"
  while read -r pid start _; do
    [ -n "$pid" ] || continue
    for f in "$gradle_home"/daemon/*/daemon-"$pid".out.log; do
      [ -f "$f" ] || continue
      # Written by this process, not by a daemon that had its pid before:
      # a daemon writes its log from its start on.
      [ "$(file_epoch "$f")" -ge $((start - 2)) ] || continue
      # Gradle writes the folder with backslashes; native_path with slashes.
      last=$(grep -o 'currentDir=[^}]*' "$f" 2>/dev/null | tail -n 1 | tr '\134' /)
      [ "$last" = "$want" ] || continue
      if out=$(taskkill //F //T //PID "$pid" 2>&1); then
        echo "queue-runner: upkeep: stopped Gradle daemon $pid, which an earlier job left"
        echo "upkeep: stopped a Gradle daemon an earlier job left (pid $pid)" >>"$1/summary.txt"
        stopped=true
      else
        out=$(head -n 1 <<<"$out" | tr -d '\r')
        echo "queue-runner: could not stop Gradle daemon $pid, which an earlier job left: $out"
        echo "upkeep: could not stop a Gradle daemon an earlier job left (pid $pid): $out" >>"$1/summary.txt"
      fi
    done
  done < <(proc_rows java | grep ' org\.gradle\.launcher\.daemon\.bootstrap\.GradleDaemon ' || true)
  # Windows closes a killed process's files a moment after taskkill returns.
  ! $stopped || sleep 2
}

# The commit checked out with no untracked files but target/. Git's errors
# also go to $2/.checkout-err, which a failed job's status quotes.
checkout_clean() { # sha dir
  local rc=0
  stale_index_lock "$2"
  [ "$job" != android ] || stop_gradle_daemons "$2"
  # Keep the build cache. Git Bash rewrites a native program's argument that
  # starts with / as a Windows path, so /target/ would match nothing.
  { git checkout --quiet --force --detach "$1" && MSYS_NO_PATHCONV=1 git clean -ffdxq -e /target/; } \
    2>"$2/.checkout-err" || rc=$?
  cat "$2/.checkout-err" >&2
  return "$rc"
}

# Why the checkout failed, for its status: git's first error (else its first
# line), a path in .git/ relative to the checkout, after a removed stale
# lock if there was one.
checkout_reason() { # dir
  local line
  line=$(grep -m 1 -E '^(fatal|error):' "$1/.checkout-err" 2>/dev/null) ||
    line=$(head -n 1 "$1/.checkout-err" 2>/dev/null) || line=''
  # 'E:/ci/queue-windows/mdoc/.git/index.lock' reads '.git/index.lock'.
  line=$(tr -d '\r' <<<"$line" | sed "s#'[^']*/\.git/#'.git/#g")
  if grep -q '^upkeep: removed a stale index.lock' "$1/summary.txt" 2>/dev/null; then
    echo " (stale lock removed, still failing: ${line:-no git error})"
  elif [ -n "$line" ]; then
    echo ": $line"
  fi
}

# A status description in GitHub's 140 characters: a longer one keeps its
# start and its end (the file and git's error), cut in the middle.
fit_description() {
  if [ "${#1}" -le 140 ]; then
    printf '%s' "$1"
  else
    printf '%s...%s' "${1:0:68}" "${1:$((${#1} - 69))}"
  fi
}

# True while the Android runner beside this one runs its Android step (the
# Gradle builds and the emulator): its status.txt, written every few seconds,
# is fresh and says so. A stopped runner's stale file says nothing.
android_running() {
  local age
  [ -f "$android_status" ] || return 1
  age=$((${EPOCHSECONDS:-$(date +%s)} - $(file_epoch "$android_status")))
  [ "$age" -le 120 ] && grep -q '^running: .*, just android for ' "$android_status"
}

# On Windows the job runs in a Windows job object that ends every process in
# it when the job's holder ends: a PowerShell beside the runner, which holds
# the job object's only handle and waits for the job's shell. kill_job ends
# the holder, so the whole job goes, whatever started it and however: a walk
# by parent ids misses what Git Bash orphans when one bash runs another
# (android-check.sh, gradlew and three java.exe outlived a taskkill /T on the
# runner, #1554), and CI's emulator, started in the background, has no parent
# left once it has booted. A job that ends by itself takes what it left with
# it too (a Gradle or Kotlin daemon, an emulator its trap did not stop). The
# job waits until it is inside (job, .boxed), so nothing it starts escapes.
box_ps1() {
  cat <<'PS1'
param([int] $Target, [string] $Ready)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class QueueJobBox {
  [StructLayout(LayoutKind.Sequential)] struct Basic { public long A, B; public uint LimitFlags; public UIntPtr C, D; public uint E; public UIntPtr F; public uint G, H; }
  [StructLayout(LayoutKind.Sequential)] struct Io { public ulong A, B, C, D, E, F; }
  [StructLayout(LayoutKind.Sequential)] struct Extended { public Basic Basic; public Io Io; public UIntPtr P, J, PP, PJ; }
  [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr CreateJobObject(IntPtr a, string n);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetInformationJobObject(IntPtr j, int c, ref Extended i, uint l);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr j, IntPtr p);
  [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint a, bool i, int pid);
  public static IntPtr Hold(int pid) {
    IntPtr job = CreateJobObject(IntPtr.Zero, null);
    if (job == IntPtr.Zero) throw new Exception("CreateJobObject: " + Marshal.GetLastWin32Error());
    Extended info = new Extended();
    info.Basic.LimitFlags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if (!SetInformationJobObject(job, 9, ref info, (uint)Marshal.SizeOf(typeof(Extended))))
      throw new Exception("SetInformationJobObject: " + Marshal.GetLastWin32Error());
    IntPtr p = OpenProcess(0x0101, false, pid); // PROCESS_TERMINATE | PROCESS_SET_QUOTA
    if (p == IntPtr.Zero || !AssignProcessToJobObject(job, p))
      throw new Exception("AssignProcessToJobObject: " + Marshal.GetLastWin32Error());
    return job;
  }
}
'@
# The ready file only once the job is inside: never for a job left outside.
try { $job = [QueueJobBox]::Hold($Target) } catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }
[IO.File]::WriteAllText($Ready, "$PID")
try { (Get-Process -Id $Target -ErrorAction Stop).WaitForExit() } catch {}
PS1
}

# Puts the job (its shell's pid) in its box and lets it start; the holder's
# Windows pid goes to $state/job.box. False, the job still waiting, when the
# job is not inside in 60 s: start_job then stops it as a runner error, so the
# commit runs hosted rather than as a job a stop could not end whole.
box_job() { # pid dir
  local w holder=''
  w=$(ps | awk -v p="$1" 'NR > 1 { if ($1 !~ /^[0-9]+$/) $1 = ""; $0 = $0; if ($1 == p) print $4 }')
  box_ps1 >"$state/box.ps1"
  if [ -n "$w" ]; then
    powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$(native_path "$state/box.ps1")" \
      -Target "$w" -Ready "$(native_path "$2/.box")" </dev/null >"$state/box.log" 2>&1 &
    for _ in $(seq 1 300); do
      [ ! -s "$2/.box" ] || break
      sleep 0.2
    done
    holder=$(tr -dc 0-9 <"$2/.box" 2>/dev/null || true)
  fi
  [ -n "$holder" ] || return 1
  echo "$holder" >"$state/job.box"
  : >"$2/.boxed"
}

# Ends the job's box, if it has one: the holder, then Windows every process
# in the job object.
unbox_job() {
  local holder
  holder=$(cat "$state/job.box" 2>/dev/null || true)
  rm -f "$state/job.box"
  [ -n "$holder" ] || return 0
  # Still the holder, not a pid reused since.
  tasklist //FI "PID eq $holder" //FO CSV //NH 2>/dev/null | grep -qi '^"powershell.exe"' || return 0
  taskkill //F //PID "$holder" >/dev/null 2>&1 || true
}

# Runs in the background in its own process group; output goes to log.txt.
# Exit 0 passed, 1 a step failed (named in .step), 3 the checkout failed, 4
# the Android step's device failed (android-check.sh exit 75: CI's emulator
# did not boot or stopped answering), the runner's own trouble, 5 the Mac's
# setup failed.
job() { # sha dir clean-reason
  set +m
  local sha=$1 dir=$2 why=$3 step start rc kb
  if $boxed; then
    # start_job stops it if it is not boxed in 60 s.
    until [ -e "$dir/.boxed" ]; do sleep 0.2; done
    rm -f "$dir/.boxed" "$dir/.box"
  fi
  cd "$checkout" || exit 3
  unset CARGO_TARGET_DIR RUSTFLAGS MDOC_HEADLESS_ARTIFACTS
  [ "$job" != macos ] || mac_env
  printf 'checkout %s\n' "${EPOCHSECONDS:-$(date +%s)}" >"$dir/.step"
  if [ -z "$why" ] && [ -d target ]; then
    kb=$(dir_kb target)
    [ "${kb:-0}" -le $((target_max_gb * 1048576)) ] || why="target/ is $((kb / 1048576)) GB, over $target_max_gb GB"
  fi
  if [ -n "$why" ]; then
    echo "queue-runner: deleting target/: $why"
    echo "upkeep: deleted target/ ($why)" >>"$dir/summary.txt"
    rm -rf "${checkout:?}/target" || exit 3
  fi
  echo "queue-runner: checkout $sha"
  if ! checkout_clean "$sha" "$dir"; then
    # A stopped job's processes (Gradle, its test run) can hold files for a
    # while after they are killed; on Windows git then cannot remove them
    # (2026-11-04, the job after a stopped Android job). Infrastructure: one
    # retry, logged.
    echo "queue-runner: checkout failed; retrying once in ${clean_wait_s}s"
    echo "checkout: failed once; retried" >>"$dir/summary.txt"
    sleep "$clean_wait_s"
    checkout_clean "$sha" "$dir" || exit 3
  fi
  rm -f "$dir/.checkout-err"
  for step in $steps; do
    start=${EPOCHSECONDS:-$(date +%s)}
    printf '%s %s\n' "$step" "$start" >"$dir/.step"
    echo "queue-runner: $(label "$step")"
    rc=0
    case "$step" in
      # Not through just: setup may replace the just binary. Its downloads
      # are infrastructure: one retry, logged; tests never retry.
      setup)
        if ! bash scripts/setup.sh </dev/null; then
          echo "queue-runner: scripts/setup.sh failed; retrying once"
          echo "scripts/setup.sh: failed once; retried" >>"$dir/summary.txt"
          bash scripts/setup.sh </dev/null || rc=$?
        fi
        ;;
      test)
        # The PC's ci/android emulator slowed by about half beside this
        # step at full width, 2026-11-19 to 11-25 (#1163): its run's
        # median 1.8 min alone, 2.6 beside it. Half the threads then, the
        # lanes' cap; decided when the step starts.
        if android_running; then
          echo "queue-runner: ci/android runs its Android step; the Rust tests keep to $share_threads threads"
          echo "test: $share_threads threads, beside ci/android's Android step" >>"$dir/summary.txt"
          CARGO_BUILD_JOBS=$share_threads NEXTEST_TEST_THREADS=$share_threads RUST_TEST_THREADS=$share_threads \
            MDOC_HEADLESS_ARTIFACTS=$dir/renders just test-tier rust || rc=$?
        else
          MDOC_HEADLESS_ARTIFACTS=$dir/renders just test-tier rust || rc=$?
        fi
        ;;
      ios)
        [ -f scripts/ci/ci-mac-ios.sh ] || exit 5
        MDOC_CI_DEVICE_FILE="$state/ios-device" MDOC_XCODE="" bash scripts/ci/ci-mac-ios.sh "$ios_parts" || rc=$?
        [ "$rc" != 75 ] || exit 5
        ;;
      android) MDOC_ANDROID_JOB=always just android || rc=$? ;;
      # Under Apple's bash 3.2, as hosted.
      scripts) PATH=/bin:$PATH just test-tier scripts || rc=$? ;;
      ffi) just mobile --ffi || rc=$? ;;
      *) just "$step" || rc=$? ;;
    esac
    # The Android job's Gradle reports and test results, passed or failed.
    [ "$step" != android ] || copy_android_outputs "$dir"
    if [ "$step" = android ] && [ "$rc" -eq 75 ]; then
      echo "$(label "$step"): CI's emulator failed (exit 75) after $(duration $((${EPOCHSECONDS:-$(date +%s)} - start)))" >>"$dir/summary.txt"
      exit 4
    fi
    if [ "$rc" -eq 0 ]; then
      echo "$(label "$step"): passed in $(duration $((${EPOCHSECONDS:-$(date +%s)} - start)))" >>"$dir/summary.txt"
    else
      echo "$(label "$step"): failed (exit $rc) after $(duration $((${EPOCHSECONDS:-$(date +%s)} - start)))" >>"$dir/summary.txt"
      # The Mac's own tools or network, not the commit: hosted CI decides.
      [ "$job $step" != "macos setup" ] || exit 5
      exit 1
    fi
  done
  # Headless renders are about 1.1 GB a Windows run: kept only from a failed
  # one, so the output's 20 GB keep about 7 days of logs (#614).
  if [ -d "$dir/renders" ]; then
    rm -rf "${dir:?}/renders"
    echo "upkeep: deleted renders/ (the job passed)" >>"$dir/summary.txt"
  fi
  exit 0
}

start_job() { # branch sha
  local branch=$1 sha=$2 name why
  name=${sha:0:7}
  [ "${mac_kind:-}" != ios ] || name+=-ios
  why=$(toolchain_reason "$sha")
  rm -rf "${out:?}/${name:?}"
  mkdir -p "$out/$name"
  run_sha=$sha run_branch=$branch run_dir=$out/$name run_start=${EPOCHSECONDS:-$(date +%s)} run_step=checkout run_beat=0
  run_url=''
  [ -z "$url" ] || run_url=$url/$name/
  cat >"$run_dir/summary.txt" <<EOF
$context: https://github.com/$repo/commit/$sha
branch: $branch
started: $(date -u +%Y-%m-%dT%H:%M:%SZ)
steps: $steps
EOF
  post "$sha" pending "Running $(label checkout) (0m00s)" "$run_url"
  ! $post_ok || run_beat=$run_start
  set -m
  job "$sha" "$run_dir" "$why" </dev/null >"$run_dir/log.txt" 2>&1 &
  run_pid=$!
  set +m
  [ "$job" != macos ] || renice -n 10 -p "$run_pid" >/dev/null 2>&1 || true
  echo "$run_pid" >"$state/job.pid"
  if $boxed && ! box_job "$run_pid" "$run_dir"; then
    log "${sha:0:7}: could not put its job in a Windows job object: $(head -n 1 "$state/box.log" 2>/dev/null | tr -d '\r')"
    echo "queue-runner: could not put the job in a Windows job object; see $state/box.log" >>"$run_dir/log.txt"
    kill_job "$run_pid"
    finish error "Runner error: could not contain the job; see the log"
    return 0
  fi
  log "started ${sha:0:7} $branch (pid $run_pid)"
}

# Ends Windows processes and all their descendants, and every process whose
# command line holds one of the patterns, with its descendants, all found in
# one snapshot taken before any of them dies. A descendant is a child by
# Windows' parent id or by Git Bash's (ps): when one bash runs another, the
# Windows process between them exits, so a walk by Windows' parent ids alone
# (taskkill /T) stops there. android-check.sh, gradlew and three java.exe
# outlived a taskkill /T on the runner's bash that way (#1554). The emulator
# android-emulator.sh starts in the background has no parent left at all
# once it has booted: a pattern finds it. A live parent's child must have
# started after it, so a reused id adopts nothing; never this shell or its
# callers, whose command line may hold a pattern. Prints how many it ended.
win_kill_tree() { # winpid... [-- pattern...]
  local ids=0 pats='' edges='' p q="'"
  while [ $# -gt 0 ] && [ "$1" != -- ]; do
    ids+=",$1"
    shift
  done
  [ $# -eq 0 ] || shift
  for p in "$@"; do pats+="${pats:+,}$q${p//$q/$q$q}$q"; done
  # Git Bash's parent links as Windows ids: "<parent>:<child>,...".
  edges=$(ps | awk 'NR > 1 { if ($1 !~ /^[0-9]+$/) $1 = ""; $0 = $0; win[$1] = $4; parent[$1] = $2 }
    END { for (c in parent) if (parent[c] in win) printf "%s:%s,", win[parent[c]], win[c] }')
  powershell.exe -NoProfile -NonInteractive -Command "
\$all = @(Get-CimInstance Win32_Process)
\$by = @{}; \$kids = @{}
function Add-Kid([int] \$parent, [int] \$child) {
  if (-not \$kids.ContainsKey(\$parent)) { \$kids[\$parent] = New-Object System.Collections.ArrayList }
  [void]\$kids[\$parent].Add(\$child)
}
foreach (\$p in \$all) { \$by[[int]\$p.ProcessId] = \$p }
foreach (\$p in \$all) {
  \$k = [int]\$p.ParentProcessId
  if (\$by.ContainsKey(\$k) -and \$p.CreationDate -lt \$by[\$k].CreationDate) { continue }
  Add-Kid \$k \$p.ProcessId
}
foreach (\$e in '$edges'.Split(',')) { if (\$e) { \$a, \$b = \$e.Split(':'); Add-Kid \$a \$b } }
\$mine = New-Object System.Collections.ArrayList
for (\$id = \$PID; \$by.ContainsKey(\$id) -and -not \$mine.Contains(\$id); \$id = [int]\$by[\$id].ParentProcessId) { [void]\$mine.Add(\$id) }
\$todo = New-Object System.Collections.Queue
foreach (\$r in @($ids)) { if (\$r -ne 0) { \$todo.Enqueue([int]\$r) } }
foreach (\$p in \$all) {
  if (\$mine.Contains([int]\$p.ProcessId) -or -not \$p.CommandLine) { continue }
  foreach (\$s in @($pats)) { if (\$p.CommandLine.Contains(\$s)) { \$todo.Enqueue([int]\$p.ProcessId) } }
}
\$seen = New-Object System.Collections.ArrayList
while (\$todo.Count) {
  \$id = \$todo.Dequeue()
  if (\$seen.Contains(\$id) -or \$mine.Contains(\$id)) { continue }
  [void]\$seen.Add(\$id)
  if (\$kids.ContainsKey(\$id)) { foreach (\$c in \$kids[\$id]) { \$todo.Enqueue([int]\$c) } }
}
\$n = 0
foreach (\$id in \$seen) {
  if (\$by.ContainsKey(\$id)) { try { Stop-Process -Id \$id -Force -ErrorAction Stop; \$n++ } catch {} }
}
\$n" 2>/dev/null | tr -d '\r' || true
}

# Stops the job's whole process group (cargo, rustc, test binaries) and, on
# Windows, its box and every process under it, with the CI emulator
# (kill_also).
kill_job() {
  local pid=$1 members n
  if [ "$(platform)" = windows-x64 ] && command -v powershell.exe >/dev/null; then
    # Git Bash: native children (cargo.exe, rustc.exe) are not in the MSYS
    # process group, so end each group member's Windows process tree. The
    # job's own shell goes first: a step whose child dies can return 0, and
    # the job would start its next step before its turn came.
    members=$(ps | awk -v g="$pid" 'NR > 1 { if ($1 !~ /^[0-9]+$/) $1 = ""; $0 = $0; if ($3 == g) print $4 }')
    kill -KILL "$pid" 2>/dev/null || true
    unbox_job
    # shellcheck disable=SC2086 # one id a word
    n=$(win_kill_tree $members -- ${kill_also:+"$kill_also"})
    log "stopped job $pid: ${n:-no} Windows processes ended"
  fi
  kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    kill -0 -- "-$pid" 2>/dev/null || break
    sleep 1
  done
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  cleanup_mac_device
}

finish() { # state description
  post "$run_sha" "$1" "$2" "$run_url"
  echo "result: $1, $2" >>"$run_dir/summary.txt"
  # A failed or timed-out step: where it ended, without opening log.txt.
  [ "$1" != failure ] || log_excerpt "$run_dir" >>"$run_dir/summary.txt"
  rm -f "$state/job.pid" "$state/job.box" "$run_dir/.step" "$run_dir/.checkout-err"
  # Never run again, even when GitHub did not take the result: the heartbeat
  # stops, so merge-gate runs it hosted.
  if [ "$job" = macos ]; then
    cleanup_mac_device
    exec 9>&-
    mark_done "$run_sha/$mac_kind"
  else
    mark_done "$run_sha"
  fi
  run_pid='' run_sha='' run_branch='' run_step=''
  prune_out
  next_poll=0
}

check_job() {
  local step now rc=0 elapsed tests first more woke
  now=${EPOCHSECONDS:-$(date +%s)}
  elapsed=$((now - run_start))
  if [ "$job" = macos ]; then
    if [ -e "$state/paused" ]; then
      stop_mac "this Mac's runner is paused"
      return 0
    fi
    # Its tests time out over a sleep, which says nothing of the commit.
    woke=$(mac_woke)
    if [ "${woke:-0}" -gt "$run_start" ]; then
      stop_mac "this Mac slept"
      return 0
    fi
  fi
  if kill -0 "$run_pid" 2>/dev/null; then
    read -r step _ 2>/dev/null <"$run_dir/.step" || step=$run_step
    if [ "$elapsed" -gt "$limit_s" ]; then
      log "${run_sha:0:7}: the job passed its $((limit_s / 60)) min limit in $(label "$step")"
      echo "queue-runner: timed out after $(duration "$limit_s") in $(label "$step")" >>"$run_dir/log.txt"
      kill_job "$run_pid"
      finish failure "Timed out in $(label "$step") after $(duration "$limit_s")"
      return 0
    fi
    [ "$step" = checkout ] || checkout_failed=''
    if [ "$step" != "$run_step" ] || [ $((now - run_beat)) -ge "$heartbeat_s" ]; then
      run_step=$step
      post "$run_sha" pending "Running $(label "$step") ($(duration "$elapsed"))" "$run_url"
      ! $post_ok || run_beat=$now
    fi
    return 0
  fi
  wait "$run_pid" || rc=$?
  # Ended past the limit while this loop was held up: it still timed out.
  if [ "$elapsed" -gt "$limit_s" ]; then
    read -r step _ 2>/dev/null <"$run_dir/.step" || step=$run_step
    echo "queue-runner: ended after $(duration "$elapsed"), past its $(duration "$limit_s") limit" >>"$run_dir/log.txt"
    finish failure "Timed out in $(label "$step") after $(duration "$limit_s")"
    return 0
  fi
  # The job got past its checkout.
  case "$rc" in 0 | 1) checkout_failed='' ;; esac
  case "$rc" in
    0)
      # The gate checks the hosted part on every evaluation. A transient
      # API failure here must not discard the completed local work.
      finish success "Passed in $(duration "$elapsed")${sibling:+ with hosted $sibling}"
      ;;
    1)
      read -r step _ 2>/dev/null <"$run_dir/.step" || step='?'
      if [ "$step" = android ]; then
        tests=$(gradle_failed_tests "$run_dir/androidTest-results" "$run_dir/test-results")
      else
        tests=$(failed_tests "$run_dir/log.txt")
      fi
      if [ -n "$tests" ]; then
        printf '%s\n' "$tests" >"$run_dir/failed-tests.txt"
        printf 'failed: %s\n' "$tests" >>"$run_dir/summary.txt"
        first=$(head -n 1 <<<"$tests")
        more=$(($(wc -l <<<"$tests") - 1))
        [ "$more" -eq 0 ] || first+=" and $more more"
        finish failure "Failed in $(label "$step"): $first"
      else
        finish failure "Failed in $(label "$step")"
      fi
      ;;
    3)
      local utc reason
      utc_now
      reason=$(checkout_reason "$run_dir")
      # status.txt shows it until a job checks out again (#1245).
      checkout_failed="${run_sha:0:7} at $utc${reason} ${run_url:-$run_dir}"
      finish error "Runner error: could not check out the commit$reason"
      ;;
    # Not the commit's: an error, so merge-gate runs the job hosted (#1554).
    4) finish error "Runner error: CI's emulator did not boot or answer; see the log" ;;
    *) finish error "Runner error (exit $rc); see the log" ;;
  esac
}

# The queue dropped the running commit's group, or merged it on hosted CI's
# result first: either way this job's result no longer counts.
stop_dropped() {
  local why="the queue dropped this commit"
  ! g merge-base --is-ancestor "$run_sha" refs/queue-ci/main 2>/dev/null || why="merged before this job finished"
  log "${run_sha:0:7} $run_branch: left the queue ($why); stopping its job"
  echo "queue-runner: stopped: $why" >>"$run_dir/log.txt"
  kill_job "$run_pid"
  if [ "$job" = macos ] && [ "$why" = "merged before this job finished" ]; then
    finish success "Hosted checks cleared the gate. Local run stopped."
  else
    finish error "Stopped: $why"
  fi
}

# The build queue, oldest commit first: by commit time, then by history
# length, since a queue entry's commit builds on the one before it.
queue_sorted() { awk 'NF' <<<"$queued" | sort -n -k1,1 -k2,2; }

unqueue() { # sha
  queued=$(grep -vF " $1 " <<<"$queued" || true)
  [ -z "$queued" ] || queued+=$'\n'
}

# Starts the oldest queued commit. Below the disk floor it says so once per
# commit: a pending status that is not refreshed, so after 10 minutes
# merge-gate counts the PC as off and runs the job hosted.
start_next() {
  [ -n "$queued" ] || return 1
  if [ "$job" = macos ]; then
    start_next_mac
    return
  fi
  local ct n sha branch free
  read -r ct n sha branch <<<"$(queue_sorted | head -n 1)"
  free=$(disk_free_gb)
  if [ "${free:-0}" -lt "$min_free_gb" ]; then
    waiting="${free:-?} GB free; a job starts at $min_free_gb GB"
    if [ "$disk_noted" != "$sha" ]; then
      log "waiting: $waiting"
      post "$sha" pending "Waiting for disk space: $waiting" "${url:+$url/status.txt}"
      disk_noted=$sha
    fi
    return 1
  fi
  waiting=''
  unqueue "$sha"
  start_job "$branch" "$sha"
}

# --- self-update ----------------------------------------------------------------

# The files of this copy that differ from main's, line endings aside.
outdated_files() {
  local f list=''
  for f in queue-runner.sh lib.sh; do
    g cat-file -e "refs/queue-ci/main:scripts/$f" 2>/dev/null || continue
    cmp -s <(g show "refs/queue-ci/main:scripts/$f" | tr -d '\r') \
      <(tr -d '\r' <"$runner_dir/$f" 2>/dev/null) || list+="${list:+ }$f"
  done
  echo "$list"
}

# The installed copy, idle, takes main's scripts and restarts as the new
# copy. A copy run from elsewhere (a checkout) never rewrites itself.
self_update() { # mode
  local installed files f main
  installed=$(cd "$home/runner/scripts" 2>/dev/null && pwd -P) || return 0
  [ "$runner_dir" = "$installed" ] || return 0
  files=$(outdated_files)
  [ -n "$files" ] || return 0
  main=$(g rev-parse refs/queue-ci/main)
  [ "$main" != "${update_failed:-}" ] || return 0
  for f in queue-runner.sh lib.sh; do
    g cat-file -e "refs/queue-ci/main:scripts/$f" 2>/dev/null || continue
    # A failed write leaves the copy outdated, which the check below logs.
    if g show "refs/queue-ci/main:scripts/$f" >"$runner_dir/$f.new"; then
      mv -f "$runner_dir/$f.new" "$runner_dir/$f" || true
    fi
  done
  if [ -n "$(outdated_files)" ]; then
    log "warning: could not update this runner's $files from main@${main:0:7}"
    update_failed=$main
    return 0
  fi
  log "updated this runner's $files from main@${main:0:7}; restarting"
  # The lock stays: exec keeps the pid, which lock takes as this runner's,
  # so `stop` never finds the runner unlocked in between (#1571).
  trap - EXIT
  exec bash "$runner_dir/queue-runner.sh" "$1"
}

# --- the loop -------------------------------------------------------------------

# Whether `tailscale serve` lists /ci, the way to the results from the
# tailnet: 0 yes, 1 no (or it cannot say), 2 no tailscale here (macOS and
# Linux test runs). /ci went once while status.txt stayed fresh (#614).
ci_served() {
  command -v "$tailscale_cmd" >/dev/null 2>&1 || return 2
  # Its JSON names each served path, as "/ci": {...}.
  bounded "$tailscale_cmd" serve status --json 2>/dev/null | grep -q '"/ci/\{0,1\}" *:'
}

# True when this runner's status.txt answers at its URL on the tailnet.
page_answers() {
  { bounded curl -fsS --max-time "$net_s" "$url/status.txt" 2>/dev/null || true; } |
    tr -d '\r' | grep -q "^$context queue runner on "
}

# Sets tailnet to the status.txt line about /ci, checked at most every
# tailnet_s seconds.
check_tailnet() {
  local now rc=0
  now=${EPOCHSECONDS:-$(date +%s)}
  [ $((now - tailnet_at)) -ge "$tailnet_s" ] || return 0
  tailnet_at=$now
  ci_served || rc=$?
  tailnet=''
  [ "$rc" -ne 1 ] || tailnet="tailnet: /ci not served"
}

write_status() {
  local next=$out/.status.txt q='' utc
  [ -z "$queued" ] || q=$(queue_sorted | awk '{ printf "%s%s %s", (NR > 1 ? ", " : ""), substr($3, 1, 7), $4 }')
  check_tailnet
  : "${host:=$(hostname)}"
  utc_now
  {
    echo "$context queue runner on $host"
    echo "heartbeat: $utc"
    if [ -n "$run_pid" ]; then
      echo "running: ${run_sha:0:7} $run_branch, $(label "$run_step") for $(duration $((${EPOCHSECONDS:-$(date +%s)} - run_start))) ${run_url:-$run_dir}"
    else
      echo "running: nothing"
    fi
    if [ -n "$offline_since" ]; then
      echo "queue: unknown (${q:-nothing known})"
      echo "offline: $offline_why since $offline_at; no status can be posted"
    else
      echo "queue: ${q:-empty}"
    fi
    [ ! -e "$state/paused" ] || echo "paused: no job starts until queue-runner.sh resume"
    [ -z "$waiting" ] || echo "waiting: $waiting"
    [ -z "$unsettled" ] || echo "retrying: $unsettled"
    [ -z "${update_failed:-}" ] || echo "outdated: could not update from main@${update_failed:0:7}"
    [ -z "$checkout_failed" ] || echo "checkout: failed on $checkout_failed"
    [ -z "$tailnet" ] || echo "$tailnet"
  } >"$next" || return 0
  publish_status "$next"
}

# status.txt is replaced whole, so no reader sees half of one. On Windows a
# reader that holds it open without delete sharing (the results server's
# Python, serving it to the tailnet) makes the rename fail: "Device or
# resource busy" ended the ci/windows runner (set -e) on 2026-11-27 at 06:24Z,
# and the merge gate ran its jobs hosted for six days (#1554). So a few
# tries, then written in place; never fatal.
publish_status() { # file
  local _
  for _ in 1 2 3 4 5; do
    mv -f "$1" "$out/status.txt" 2>/dev/null && return 0
    sleep 0.2
  done
  { cat "$1" >"$out/status.txt"; } 2>/dev/null || log "warning: could not write status.txt; trying again in ${tick_s}s"
  rm -f "$1" 2>/dev/null || true
}

# True when $1 is a live runner or job, not a pid reused after a restart.
is_runner() {
  if [ -z "$1" ] || ! kill -0 "$1" 2>/dev/null; then return 1; fi
  if [ "$(platform)" = windows-x64 ]; then
    ps -p "$1" 2>/dev/null | grep -q '/bash'
  else
    ps -p "$1" -o args= 2>/dev/null | grep -q 'queue-runner\.sh'
  fi
}

lock() {
  local pid
  if ! mkdir "$state/lock" 2>/dev/null; then
    pid=$(cat "$state/lock/pid" 2>/dev/null || true)
    # This runner's own, held across its self-update's exec.
    [ "$pid" != $$ ] || return 0
    ! is_runner "$pid" || die "a $context runner is already running (pid $pid)"
    rm -rf "$state/lock"
    mkdir "$state/lock"
  fi
  echo $$ >"$state/lock/pid"
}

# A job left by a runner that died would build beside the new one.
kill_stale_job() {
  local pid
  pid=$(cat "$state/job.pid" 2>/dev/null || true)
  if is_runner "$pid"; then
    log "stopping job $pid left by the previous runner"
    kill_job "$pid"
  fi
  rm -f "$state/job.pid"
}

# shellcheck disable=SC2317,SC2329 # the EXIT trap
on_exit() {
  if [ -n "${run_pid:-}" ]; then
    log "stopping; ${run_sha:0:7} runs again when the runner starts"
    kill_job "$run_pid"
    rm -f "$state/job.pid"
  fi
  rm -rf "$state/lock"
}

cmd_run() { # run|once
  local mode=$1 now
  [ -d "$checkout/.git" ] || die "no CI checkout at $checkout; install with scripts/ci/queue-runner-setup.ps1 (the Mac: queue-runner-mac.sh)"
  mkdir -p "$out" "$state"
  lock
  if [ "$mode" = run ] && [ -z "${QUEUE_CI_FOREGROUND:-}" ]; then
    echo "$context queue runner: logging to $state/runner.log"
    exec >>"$state/runner.log" 2>&1
  fi
  trap on_exit EXIT
  trap 'exit 0' TERM INT HUP
  log "runner started: $context for $repo ($prefixes), checkout $checkout, copy in $runner_dir"
  read_done
  kill_stale_job
  cleanup_mac_device
  queued='' listed='' polled=false run_pid='' run_sha='' run_branch='' run_step='' run_dir='' run_url=''
  waiting='' disk_noted='' next_poll=0 post_ok=true update_failed='' offline_since='' offline_at='' offline_why='' unsettled=''
  tailnet='' tailnet_at=0 checkout_failed=''
  prune_out
  while :; do
    [ -z "$run_pid" ] || check_job
    now=${EPOCHSECONDS:-$(date +%s)}
    if [ "$now" -ge "$next_poll" ]; then
      next_poll=$((now + poll_s))
      if poll && [ -z "$run_pid" ]; then
        self_update "$mode"
        start_next || true
      fi
    fi
    write_status
    # Not while a commit waits to be settled again or GitHub cannot be read:
    # the queue is not known to be empty.
    if [ "$mode" = once ] && $polled && [ -z "$run_pid" ] && [ "$next_poll" != 0 ] && [ -z "$queued" ] &&
      [ -z "$unsettled" ] && [ -z "$offline_since" ]; then
      log "queue empty"
      return 0
    fi
    sleep "$tick_s"
  done
}

file_epoch() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1"; }

# Stops this job's runner and everything under it (queue-runner-setup.ps1
# -Stop runs this). TERM lets the runner stop its job itself (on_exit,
# kill_job); a runner that has not ended in 90 s (a gh call holds it for at
# most net_s) is ended with its whole tree, then a job a dead runner left
# and, on Windows, CI's emulator. Stopping the scheduled task alone ends
# only its conhost: the runner went on and took the next queue commit
# (2026-12-03, #1554).
cmd_stop() {
  local pid w n
  pid=$(cat "$state/lock/pid" 2>/dev/null || true)
  if is_runner "$pid"; then
    echo "$context runner: stopping pid $pid"
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 90); do
      is_runner "$pid" || break
      sleep 1
    done
    if is_runner "$pid"; then
      echo "$context runner: pid $pid did not end in 90 s; ending its tree"
      w=$(ps | awk -v p="$pid" 'NR > 1 { if ($1 !~ /^[0-9]+$/) $1 = ""; $0 = $0; if ($1 == p) print $4 }')
      kill -KILL "$pid" 2>/dev/null || true
      [ -z "$w" ] || ! command -v powershell.exe >/dev/null || win_kill_tree "$w" >/dev/null
    fi
  fi
  pid=$(cat "$state/job.pid" 2>/dev/null || true)
  if is_runner "$pid"; then
    echo "$context runner: stopping job $pid"
    kill_job "$pid"
  fi
  rm -f "$state/job.pid"
  rm -rf "$state/lock"
  if [ -n "$kill_also" ] && [ "$(platform)" = windows-x64 ] && command -v powershell.exe >/dev/null; then
    n=$(win_kill_tree -- "$kill_also")
    [ "${n:-0}" = 0 ] || echo "$context runner: ended $n processes of CI's emulator"
  fi
  echo "$context runner: stopped"
}

cmd_pause() { # pause|resume
  [ "$job" = macos ] || die "only the macos job pauses"
  mkdir -p "$state"
  if [ "$1" = pause ]; then
    : >"$state/paused"
    echo "$context runner: paused; a running job stops within seconds"
  else
    rm -f "$state/paused"
    echo "$context runner: resumed"
  fi
}

cmd_status() {
  local age served=0 rc=0
  if [ "$(platform)" = windows-x64 ] && command -v schtasks >/dev/null; then
    echo "mdoc queue CI $job: $(schtasks //query //tn "mdoc queue CI $job" //fo list 2>/dev/null |
      sed -n 's/^Status: *//p' | grep . || echo "not registered")"
  fi
  if [ ! -f "$out/status.txt" ]; then
    echo "no status file at $out/status.txt: the runner has not run"
    return 1
  fi
  # Read now, not from status.txt's 10-minute check.
  grep -v '^tailnet: ' "$out/status.txt"
  [ -z "$url" ] || echo "results: $url/"
  ci_served || served=$?
  case "$served" in
    0)
      # The page itself: served is not enough if the web server
      # is down or serves another folder.
      if [ -z "$url" ]; then
        echo "tailnet: /ci served; no results URL (QUEUE_CI_URL) to fetch"
      elif page_answers; then
        echo "tailnet: /ci served, and $url/status.txt answers"
      else
        echo "unhealthy: tailscale serves /ci, but $url/status.txt does not answer with this runner's status;" \
          "check the 'mdoc queue CI web' task"
        rc=1
      fi
      ;;
    2) [ "$job" = macos ] || echo "tailnet: no $tailscale_cmd here; /ci not checked" ;;
    *)
      echo "unhealthy: tailscale serve does not list /ci, so the results are not on the tailnet;" \
        "restart the 'mdoc queue CI web' task, or run: tailscale serve --bg --set-path /ci http://127.0.0.1:8787"
      rc=1
      ;;
  esac
  if grep -q '^offline: ' "$out/status.txt"; then
    echo "unhealthy: the runner cannot read GitHub"
    return 1
  fi
  age=$((${EPOCHSECONDS:-$(date +%s)} - $(file_epoch "$out/status.txt")))
  if [ "$age" -gt $((poll_s * 3)) ]; then
    echo "stale: last heartbeat ${age}s ago; the runner is not running"
    return 1
  fi
  if [ -f "$state/runner.log" ]; then
    echo "--- $state/runner.log"
    tail -n 10 "$state/runner.log"
  fi
  return "$rc"
}

main() {
  config
  case "${1:-run}" in
    run | once) cmd_run "${1:-run}" ;;
    status) cmd_status ;;
    stop) cmd_stop ;;
    pause | resume) cmd_pause "$1" ;;
    *) die "unknown command '$1' (run, once, status, stop, pause, resume)" ;;
  esac
}

# The loop never returns to read more of this file, so replacing it while
# it runs is safe; exit before bash reads past this line anyway.
# scripts/ci/test-queue-runner.sh sources the functions with QUEUE_RUNNER_SOURCED=1.
if [ -z "${QUEUE_RUNNER_SOURCED:-}" ]; then
  main "$@"
  exit
fi

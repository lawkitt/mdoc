#!/usr/bin/env bash
# Usage: scripts/release/rerun-no-runner.sh <run-id>
# Follows a release run and reruns its jobs that never got a runner (#1469):
# it waits for the run to finish, waits 10 minutes for capacity, reruns the
# failed jobs, and repeats up to the run's 16th rerun, hand-made ones counted.
# An agent may run it without asking (#1492, decision 12).
#
# It reruns only when every unsuccessful job ended without a runner or a step
# and carries GitHub's annotation that no runner acquired it. Anything else (a
# job that ran and failed, timed out or was cancelled, or a cancelled wait) is
# a real failure: it stops, naming the job. The one exception is the `ci/ios`
# summary, which runs and fails whenever one of its parts, `ci/ios (...)`,
# got no runner; it is rerun with that part.
#
# Exit: 0 the run passed, 1 a real failure or GitHub unreachable, 75 still no
# runner after the last rerun. It can take hours: run it in the background.
# Needs gh, signed in with actions: write. RERUN_POLL (60), RERUN_WAIT (600)
# and RERUN_RETRY (30) are its waits in seconds. Bash 3.2 compatible.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

[[ $# -eq 1 && $1 =~ ^[0-9]+$ ]] || die "usage: scripts/release/rerun-no-runner.sh <run-id>"
run="repos/{owner}/{repo}/actions/runs/$1"
max=16
poll=${RERUN_POLL:-60} wait=${RERUN_WAIT:-600} retry=${RERUN_RETRY:-30}

say() { echo "$(date -u +%H:%MZ) $*"; }

# Reads GitHub into $reply, riding out network errors; gh prints an error's
# body to stdout, so a failed call's output is dropped.
get() { # gh-api-arguments...
  local try
  for try in 1 2 3 4 5; do
    [ "$try" = 1 ] || sleep "$retry"
    if reply=$(gh api "$@"); then return; fi
  done
  die "GitHub did not answer $try times: gh api $*"
}

read_run() {
  get "$run" --jq '"\(.run_attempt) \(.status) \(.conclusion)"'
  read -r attempt status conclusion <<<"$reply"
}

# Puts the attempt's jobs that no runner took in $starved and stops at any
# other unsuccessful one. While the run goes on, a job without a runner
# is left for later: its annotation may not be there yet.
judge_jobs() {
  local jobs summaries id ended runner steps name
  starved=
  summaries=
  # shellcheck disable=SC2016 # jq's
  get --paginate "$run/attempts/$attempt/jobs?per_page=100" --jq '.jobs[]
    | select(.status == "completed")
    | select(.conclusion | IN("success", "skipped", "neutral") | not)
    | "\(.id)|\(.conclusion)|\(.runner_id // 0)|\(.steps // [] | length)|\(.name)"'
  jobs=$reply
  while IFS='|' read -r id ended runner steps name; do
    [ -n "$id" ] || continue
    if [ "$runner" != 0 ] || [ "$steps" != 0 ]; then
      if [ "$ended" = failure ] && [[ " $name" == *" ci/ios" ]]; then
        summaries+="$name"$'\n'
        continue
      fi
      die "attempt $attempt: $name ran and ended in $ended; not rerun"
    fi
    [ "$status" = completed ] || continue
    get "repos/{owner}/{repo}/check-runs/$id/annotations" --jq '.[].message'
    [[ $reply == *"not acquired by Runner"* ]] ||
      die "attempt $attempt: $name ended in $ended, not for want of a runner; not rerun"
    starved+="${starved:+, }$name"
  done <<<"$jobs"
  [ "$status" = completed ] || return 0
  while IFS= read -r name; do
    [ -z "$name" ] || [[ ", $starved" == *", $name ("* ]] ||
      die "attempt $attempt: $name ran and ended in failure; not rerun"
  done <<<"$summaries"
}

# Asks for the rerun until the run's attempt moves on: a lost answer may hide
# a rerun that started, and a second one must not follow it.
rerun_failed() {
  local was=$attempt try
  for try in 1 2 3 4 5; do
    gh api -X POST "$run/rerun-failed-jobs" >/dev/null || say "the rerun request failed (try $try)"
    for _ in 1 2 3; do
      sleep "$retry"
      read_run
      [ "$attempt" = "$was" ] || return 0
    done
  done
  die "attempt $was did not rerun after $try requests"
}

while true; do
  read_run
  judge_jobs
  if [ "$status" != completed ]; then
    sleep "$poll"
    continue
  fi
  if [ "$conclusion" = success ]; then
    say "attempt $attempt passed"
    exit 0
  fi
  [ -n "$starved" ] || die "attempt $attempt ended in $conclusion with no unsuccessful job; not rerun"
  if [ "$attempt" -gt "$max" ]; then
    say "attempt $attempt: no runner for $starved; $max reruns used"
    exit 75
  fi
  say "attempt $attempt: no runner for $starved; rerun $attempt of $max in $wait seconds"
  sleep "$wait"
  # Someone may have rerun it meanwhile: then follow theirs.
  judged=$attempt
  read_run
  if [ "$attempt" = "$judged" ]; then rerun_failed; fi
done

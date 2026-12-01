#!/usr/bin/env bash
# Usage: scripts/release/test-rerun-no-runner.sh
# scripts/release/rerun-no-runner.sh against a fake gh: no network, no waits.
# The fake runs the script's own --jq filters. Needs jq. Bash 3.2 compatible.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failures=0
cases=0
mkdir "$tmp/bin"
export RERUN_POLL=0 RERUN_WAIT=0 RERUN_RETRY=0

# gh, over the case's folder $FAKE:
#   log          every call
#   attempts     a line per rerun so far
#   run.<n>      attempt n's "status conclusion" lines, one a read, the last
#                staying; "jump" is a rerun made by someone else
#   jobs.<n>     its jobs, one JSON object a line ("any" for every attempt)
#   note.<id>    a job's annotation
#   outages      how many calls fail first
#   refuse, lost a rerun request fails: not made, or made but unanswered
cat >"$tmp/bin/gh" <<'FAKE'
#!/usr/bin/env bash
set -eu
echo "$*" >>"$FAKE/log"
[ "$1" = api ] && shift
filter='' url='' post=''
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) filter=$2 && shift ;;
    -X) post=$2 && shift ;;
    --paginate) ;;
    *) url=$1 ;;
  esac
  shift
done
lines() { wc -l <"$1" | tr -d ' '; }
of() { if [ -e "$FAKE/$1.$2" ]; then echo "$FAKE/$1.$2"; else echo "$FAKE/$1.any"; fi; }
out() { jq -r "$filter" | tr -d '\r'; }
if [ "$(lines "$FAKE/log")" -le "$(cat "$FAKE/outages")" ]; then
  echo '{"message": "Server Error"}'
  echo "HTTP 503" >&2
  exit 1
fi
n=$(($(lines "$FAKE/attempts") + 1))
case "$url" in
  'repos/{owner}/{repo}/actions/runs/7/rerun-failed-jobs')
    [ "$post" = POST ] || exit 90
    [ ! -e "$FAKE/refuse" ] || exit 1
    echo rerun >>"$FAKE/attempts"
    [ ! -e "$FAKE/lost" ] || exit 1
    ;;
  'repos/{owner}/{repo}/check-runs/'*/annotations)
    id=${url%/annotations} && id=${id##*/}
    if [ -e "$FAKE/note.$id" ]; then jq -Rs '[{message: .}]' "$FAKE/note.$id" | out; fi
    ;;
  'repos/{owner}/{repo}/actions/runs/7/attempts/'*'/jobs?per_page=100')
    n=${url%/jobs*} && n=${n##*/}
    jq -s '{jobs: .}' "$(of jobs "$n")" | out
    ;;
  'repos/{owner}/{repo}/actions/runs/7')
    echo x >>"$FAKE/reads.$n"
    i=$(lines "$FAKE/reads.$n") last=$(lines "$(of run "$n")")
    [ "$i" -le "$last" ] || i=$last
    line=$(sed -n "${i}p" "$(of run "$n")")
    if [ "$line" = jump ]; then
      echo hand >>"$FAKE/attempts"
      n=$((n + 1))
      line=$(sed -n 1p "$(of run "$n")")
    fi
    read -r status conclusion <<<"$line"
    jq -n --argjson n "$n" --arg s "$status" --arg c "$conclusion" \
      '{run_attempt: $n, status: $s, conclusion: (if $c == "" then null else $c end)}' | out
    ;;
  *) exit 91 ;;
esac
FAKE
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH"

start() {
  cases=$((cases + 1))
  export FAKE="$tmp/case-$cases"
  mkdir "$FAKE"
  touch "$FAKE/log" "$FAKE/attempts" "$FAKE/jobs.any"
  echo 0 >"$FAKE/outages"
}
attempt() { # n status-lines...
  printf '%s\n' "${@:2}" >"$FAKE/run.$1"
}
job() { # n id conclusion runner steps name
  local status=completed end="\"$3\"" steps='[]'
  if [ "$3" = none ]; then status=queued end=null; fi
  [ "$5" = 0 ] || steps='[{}, {}]'
  printf '{"id": %s, "status": "%s", "conclusion": %s, "runner_id": %s, "steps": %s, "name": "%s"}\n' \
    "$2" "$status" "$end" "$4" "$steps" "$6" >>"$FAKE/jobs.$1"
}
starve() { # n id name
  job "$1" "$2" cancelled 0 0 "$3"
  echo "The job was not acquired by Runner of type hosted even after multiple attempts" >"$FAKE/note.$2"
}
run() { # description exit rerun-requests pattern
  local rc=0 posts
  bash scripts/release/rerun-no-runner.sh 7 >"$FAKE/out" 2>&1 || rc=$?
  posts=$(grep -c 'POST .*/rerun-failed-jobs' "$FAKE/log") || posts=0
  if [ "$rc" = "$2" ] && [ "$posts" = "$3" ] && grep -qF -- "$4" "$FAKE/out"; then
    echo "ok: $1"
  else
    echo "FAIL: $1 (exit $rc, $posts rerun requests)" >&2
    cat "$FAKE/out" >&2
    failures=$((failures + 1))
  fi
}

start
attempt 1 "completed success"
job 1 10 success 5 2 version
job 1 11 skipped null 0 detection-head
run "a passed run is left alone" 0 0 'attempt 1 passed'

start
attempt 1 in_progress "completed cancelled"
job 1 10 success 5 2 version
starve 1 11 "package (macos-26)"
starve 1 12 "clippy | macos-26"
job 1 13 skipped null 0 release
attempt 2 queued "completed success"
job 2 14 success 6 2 "package (macos-26)"
run "jobs no runner took are rerun" 0 1 'no runner for package (macos-26), clippy | macos-26; rerun 1 of 16'

start
attempt 1 "completed failure"
starve 1 11 "package (macos-26)"
job 1 12 failure 5 2 "test (windows-latest)"
run "a job that ran and failed stops it, beside one no runner took" 1 0 'test (windows-latest) ran and ended in failure'

start
attempt 1 "completed cancelled"
starve 1 11 "package (macos-26)"
attempt 2 "completed failure"
job 2 12 failure 5 2 "package (macos-26)"
run "a rerun's real failure stops it" 1 1 'attempt 2: package (macos-26) ran and ended in failure'

start
attempt 1 in_progress
job 1 11 none 0 0 "package (macos-26)"
job 1 12 failure 5 2 "test (windows-latest)"
run "a real failure stops it before the run ends" 1 0 'ran and ended in failure'

start
attempt 1 "completed cancelled"
job 1 12 cancelled 5 2 "test (windows-latest)"
run "a job that timed out stops it" 1 0 'ran and ended in cancelled'

start
attempt 1 "completed cancelled"
job 1 11 cancelled 0 0 "package (macos-26)"
echo "The operation was canceled." >"$FAKE/note.11"
run "a wait someone cancelled stops it" 1 0 'not for want of a runner'

start
attempt 1 "completed cancelled"
job 1 11 cancelled 0 0 "package (macos-26)"
run "a job without the annotation stops it" 1 0 'not for want of a runner'

start
attempt 1 in_progress "completed failure"
job 1 13 failure 5 2 "tests / ci/ios"
starve 1 11 "tests / ci/ios (ui 1)"
attempt 2 "completed success"
run "the ci/ios summary is rerun with its part no runner took" 0 1 'no runner for tests / ci/ios (ui 1); rerun'

start
attempt 1 "completed failure"
starve 1 11 "tests / ci/ios (ui 1)"
job 1 12 failure 5 2 "tests / ci/ios (unit)"
job 1 13 failure 5 2 "tests / ci/ios"
run "a part that ran and failed stops it" 1 0 'tests / ci/ios (unit) ran and ended in failure'

start
attempt 1 "completed failure"
starve 1 11 "package (macos-26)"
job 1 13 failure 5 2 "tests / ci/ios"
run "a summary with no part no runner took stops it" 1 0 'tests / ci/ios ran and ended in failure'

start
attempt 1 "completed startup_failure"
run "a run that failed with no job stops it" 1 0 'startup_failure with no unsuccessful job'

start
attempt any "completed cancelled"
starve any 11 "package (macos-26)"
run "it gives up after 16 reruns" 75 16 '16 reruns used'

start
attempt 1 "completed cancelled"
starve 1 11 "package (macos-26)"
attempt 2 "completed success"
touch "$FAKE/lost"
run "a rerun whose answer was lost is not asked for again" 0 1 'attempt 2 passed'

start
attempt 1 "completed cancelled" jump
starve 1 11 "package (macos-26)"
attempt 2 in_progress "completed success"
run "someone else's rerun is followed, not doubled" 0 0 'attempt 2 passed'

start
attempt 1 "completed cancelled"
starve 1 11 "package (macos-26)"
touch "$FAKE/refuse"
run "a rerun GitHub keeps refusing is an error" 1 5 'did not rerun after 5 requests'

start
attempt 1 "completed success"
echo 2 >"$FAKE/outages"
run "a short outage is ridden out" 0 0 'attempt 1 passed'

start
attempt 1 "completed success"
echo 9 >"$FAKE/outages"
run "a long one is an error" 1 0 'did not answer 5 times'

for bad in "" abc "7 8"; do
  # shellcheck disable=SC2086 # no argument, or two
  if bash scripts/release/rerun-no-runner.sh $bad >/dev/null 2>&1; then
    echo "FAIL: '$bad' is not a run id" >&2
    failures=$((failures + 1))
  fi
done

[ "$failures" -eq 0 ] || die "$failures failed"

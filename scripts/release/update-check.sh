#!/usr/bin/env bash
# Usage: scripts/release/update-check.sh pick <to-tag> [<from-tag>]
#        scripts/release/update-check.sh run <to-tag> <from-tag>...
#        scripts/release/update-check.sh report <to-tag> <from-tag>...
#
# The in-app update check on a published desktop release (#1492,
# update-check.yml).
#
#   pick    prints from=, to= and skip= lines for $GITHUB_OUTPUT: the newest
#           published desktop release with a .dmg older than <to-tag>, or
#           <from-tag> when given. A stable release is also updated from the
#           previous stable one, whose update check reads releases/latest; a
#           pre-release only from a pre-release, because a stable build is
#           never offered one. A tag that is not a desktop release (iOS,
#           Android, deps-) prints skip=true.
#   run     downloads each <from-tag>'s .dmg and updates it with
#           smoke-update.sh, which must end on <to-tag>: up to 3 attempts, 2
#           minutes apart, after waiting for GitHub's rate limit to reset.
#           Hosted runners only, never a maintainer's Mac.
#           When GitHub failed, not the update (no download, no rate limit
#           left, a newer release published meanwhile), it fails with
#           notrun=true in $GITHUB_OUTPUT: not run, and no bug.
#   report  opens the bug a failed check files, or comments on the open one.
#           DRY_RUN=true prints it and writes nothing. RUN_URL links the run.
#
# GH_REPO and GH_TOKEN reach GitHub; report needs issues: write. Bash 3.2
# compatible.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

usage="usage: scripts/release/update-check.sh pick <to> [<from>] | run <to> <from>... | report <to> <from>..."

desktop_tag() { [[ $1 == v* ]] && is_semver "${1#v}"; }

# Published desktop releases with a .dmg, every page, as a JSON array of tags.
# jq orders numbers before strings and a prefix before the longer array, as
# SemVer orders pre-release identifiers; `key` relies on it.
# shellcheck disable=SC2016 # jq's variables
jq_key='def key: ltrimstr("v") | (split("-")[0] | split(".") | map(tonumber)) as $core
  | (if contains("-") then [0, (sub("^[^-]*-"; "") | split(".")
      | map(if test("^[0-9]+$") then tonumber else . end))]
    else [1, []] end) as $pre
  | [$core, $pre];
def pre: contains("-");'

published() {
  local releases
  releases=$(gh api --paginate "repos/$GH_REPO/releases?per_page=100") || die "could not list the releases"
  jq -cs 'add // [] | [ .[]
    | select(.draft | not)
    | select(.tag_name | test("^v[0-9]+\\.[0-9]+\\.[0-9]+(-[0-9A-Za-z]+(\\.[0-9A-Za-z]+)*)?$"))
    | . as $r
    | select(any(.assets[]; .name == "mdoc_\($r.tag_name | ltrimstr("v"))_arm64.dmg"))
    | .tag_name ]' <<<"$releases" | tr -d '\r'
}

pick() { # to [from]
  local to=$1 from=${2:-} tags
  if ! desktop_tag "$to"; then
    [ -z "$from" ] || die "$to is not a desktop release tag"
    echo "update-check: $to is not a desktop release" >&2
    echo "skip=true"
    return
  fi
  if [ -n "$from" ]; then
    desktop_tag "$from" || die "$from is not a desktop release tag"
  else
    tags=$(published) || exit 1
    from=$(jq -r --arg to "$to" "$jq_key"'
      [ .[] | select(key < ($to | key)) ] as $older
      | if $to | pre then [$older | map(select(pre))]
        else [$older, ($older | map(select(pre | not)))] end
      | map(max_by(key) | values)
      | reduce .[] as $t ([]; if index([$t]) then . else . + [$t] end)
      | join(" ")' <<<"$tags" | tr -d '\r') || die "could not read the releases"
    [ -n "$from" ] || die "no published desktop release older than $to has a .dmg"
  fi
  printf 'skip=false\nfrom=%s\nto=%s\n' "$from" "$to"
}

# A release newer than <to> that <from> is offered instead.
superseded() { # to from
  local tags
  tags=$(published) || return 1
  jq -e --arg to "$1" --arg from "$2" "$jq_key"'
    any(.[]; key > ($to | key) and (($from | pre) or (pre | not)))' <<<"$tags" >/dev/null
}

# The app reads the API without a token, on the runner's shared address, so
# other people's jobs use up its hourly limit. Prints the requests left and
# the seconds to the reset.
rate_limit() {
  curl -fsS --max-time 20 https://api.github.com/rate_limit |
    jq -r '.resources.core | "\(.remaining) \(.reset - (now | floor) | if . < 0 then 0 else . end)"' | tr -d '\r'
}

rate_limited() {
  local limit
  limit=$(rate_limit) || return 0
  [ "${limit% *}" = 0 ]
}

# Waits for the limit's reset, up to about an hour in all, the longest one reset
# takes: a publish is rare, so holding a Mac is cheaper than a check that
# mostly cannot run (2 of the first 4 hosted runs found the limit used up).
waited=0
await_rate_limit() {
  local limit wait
  limit=$(rate_limit) || return 0
  [ "${limit% *}" = 0 ] || return 0
  wait=$((${limit#* } + 5))
  waited=$((waited + wait))
  [ "$waited" -le 3700 ] || not_run "GitHub rate-limits this runner for $wait s; rerun the job for another"
  echo "GitHub rate-limits this runner; waiting $wait s for the reset"
  sleep "$wait"
}

not_run() {
  echo "notrun=true" >>"${GITHUB_OUTPUT:-/dev/null}"
  die "not run: $*"
}

update() { # to from dir
  local to=$1 from=$2 dmg attempt
  dmg="$3/mdoc_${from#v}_arm64.dmg"
  for attempt in 1 2 3; do
    [ "$attempt" = 1 ] || sleep "${UPDATE_CHECK_WAIT:-120}"
    if [ ! -f "$dmg" ]; then
      gh release download "$from" --pattern "$(basename "$dmg")" --dir "$3" || continue
    fi
    await_rate_limit
    if bash scripts/desktop/smoke-update.sh "$dmg" "${to#v}"; then
      return 0
    fi
    echo "::warning::$from to $to: attempt $attempt of 3 failed"
  done
  [ -f "$dmg" ] || not_run "could not download $from's .dmg"
  if superseded "$to" "$from"; then not_run "a release newer than $to is published"; fi
  if rate_limited; then not_run "GitHub is unreachable or rate-limits this runner"; fi
  die "$from did not update to $to"
}

run() { # to from...
  local to=$1 from dir
  shift
  for from in "$to" "$@"; do
    desktop_tag "$from" || die "$usage"
  done
  [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] ||
    die "update-check runs a signed mdoc, so it runs on hosted runners only"
  dir=$(mktemp -d)
  for from in "$@"; do
    update "$to" "$from" "$dir"
  done
}

report() { # to from...
  local to=$1 title body issue blocks=''
  shift
  local from="$*"
  title="In-app update to $to fails"
  case "$to" in
    *-*) blocks="

This blocks the stable tag: fix it, then cut another RC (docs/specs/release.md)." ;;
  esac
  body="Updating a published .dmg ($from) in the app to $to failed on a hosted Mac: ${RUN_URL:-unknown run}

The job's log names the release and the step. If the runner or the network was the cause, rerun the failed job and close this once it passes.$blocks"
  if [ "${DRY_RUN:-}" = true ]; then
    printf 'dry run, would open (label bug):\n%s\n\n%s\n' "$title" "$body"
    return
  fi
  issue=$(gh issue list --state open --search "\"$title\" in:title" --json number,title \
    --jq ".[] | select(.title == \"$title\") | .number" | head -1)
  if [ -n "$issue" ]; then
    gh issue comment "$issue" --body "$body"
  else
    gh issue create --title "$title" --label bug --body "$body"
  fi
}

cmd=${1:-}
[ $# -lt 1 ] || shift
case "$cmd $#" in
  'pick 1' | 'pick 2') pick "$@" ;;
  'run 0' | 'run 1' | 'report 0' | 'report 1') die "$usage" ;;
  run\ *) run "$@" ;;
  report\ *) report "$@" ;;
  *) die "$usage" ;;
esac

#!/usr/bin/env bash
# Usage: scripts/release/update-check.sh pick <to-tag> [<from-tag>]
#        scripts/release/update-check.sh run <from-tag> <to-tag>
#        scripts/release/update-check.sh report <from-tag> <to-tag>
#
# The in-app update check on a published desktop release (#1492,
# update-check.yml).
#
#   pick    prints from=, to= and skip= lines for $GITHUB_OUTPUT: the newest
#           published desktop release with a .dmg older than <to-tag>, or
#           <from-tag> when given. For a pre-release only pre-releases count,
#           because a stable build is never offered one. A tag that is not a
#           desktop release (iOS, Android, deps-) prints skip=true.
#   run     downloads <from-tag>'s .dmg and updates it with smoke-update.sh,
#           which must end on <to-tag>. Up to 3 attempts, 2 minutes apart,
#           so a network or GitHub rate-limit error is no bug. Never on a
#           maintainer's Mac: hosted runners only.
#   report  opens the bug a failed check files, or comments on the open one.
#           DRY_RUN=true prints it and writes nothing. RUN_URL links the run.
#
# GH_REPO and GH_TOKEN reach GitHub; report needs issues: write. Bash 3.2
# compatible.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

usage="usage: scripts/release/update-check.sh pick <to> [<from>] | run <from> <to> | report <from> <to>"

desktop_tag() { [[ $1 == v* ]] && is_semver "${1#v}"; }

pick() { # to [from]
  local to=$1 from=${2:-}
  if ! desktop_tag "$to"; then
    [ -z "$from" ] || die "$to is not a desktop release tag"
    echo "update-check: $to is not a desktop release" >&2
    echo "skip=true"
    return
  fi
  if [ -n "$from" ]; then
    desktop_tag "$from" || die "$from is not a desktop release tag"
  else
    local releases
    releases=$(gh api "repos/$GH_REPO/releases?per_page=100") || die "could not list the releases"
    # jq orders numbers before strings and a prefix before the longer array,
    # as SemVer orders pre-release identifiers.
    from=$(jq -r --arg to "$to" '
      def key: ltrimstr("v") | (split("-")[0] | split(".") | map(tonumber)) as $core
        | (if contains("-") then [0, (sub("^[^-]*-"; "") | split(".")
            | map(if test("^[0-9]+$") then tonumber else . end))]
          else [1, []] end) as $pre
        | [$core, $pre];
      [ .[]
        | select(.draft | not)
        | select(.tag_name | test("^v[0-9]+\\.[0-9]+\\.[0-9]+(-[0-9A-Za-z]+(\\.[0-9A-Za-z]+)*)?$"))
        | . as $r
        | select(any(.assets[]; .name == "mdoc_\($r.tag_name | ltrimstr("v"))_arm64.dmg"))
        | .tag_name
        | select(($to | contains("-") | not) or contains("-"))
        | select(key < ($to | key)) ]
      | max_by(key) // ""' <<<"$releases" | tr -d '\r') || die "could not read the releases"
    [ -n "$from" ] || die "no published desktop release older than $to has a .dmg"
  fi
  printf 'skip=false\nfrom=%s\nto=%s\n' "$from" "$to"
}

run() { # from to
  if ! desktop_tag "$1" || ! desktop_tag "$2"; then die "$usage"; fi
  [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] ||
    die "update-check runs a signed mdoc, so it runs on hosted runners only"
  local dir dmg attempt
  dir=$(mktemp -d)
  dmg="$dir/mdoc_${1#v}_arm64.dmg"
  for attempt in 1 2 3; do
    if { [ -f "$dmg" ] || gh release download "$1" --pattern "$(basename "$dmg")" --dir "$dir"; } &&
      bash scripts/desktop/smoke-update.sh "$dmg" "${2#v}"; then
      return 0
    fi
    echo "::warning::update-check attempt $attempt of 3 failed"
    [ "$attempt" = 3 ] || sleep "${UPDATE_CHECK_WAIT:-120}"
  done
  die "$1 did not update to $2"
}

report() { # from to
  local from=${1:-unknown} to=$2 title body issue blocks=''
  title="In-app update to $to fails"
  case "$to" in
    *-*) blocks="

This blocks the stable tag: fix it, then cut another RC (docs/specs/release.md)." ;;
  esac
  body="Updating the published $from .dmg in the app to $to failed on a hosted Mac: ${RUN_URL:-unknown run}

The job's log names the step. If GitHub or the network was the cause, rerun the failed job and close this once it passes.$blocks"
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

case "${1:-} $#" in
  'pick 2' | 'pick 3') pick "$2" "${3:-}" ;;
  'run 3') run "$2" "$3" ;;
  'report 3') report "$2" "$3" ;;
  *) die "$usage" ;;
esac

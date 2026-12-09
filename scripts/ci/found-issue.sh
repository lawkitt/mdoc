#!/usr/bin/env bash
# Usage: scripts/ci/found-issue.sh wrong-names
#
# A nightly long run found a sequence of steps that breaks a rule, in FOUND:
# wrong-names, the window-level run for wrong names (#1493). One open `bug`
# issue per run, opened, or commented on while it is open, with the seed,
# the failure and the shortest sequence. The night stays green: new seeds
# find old bugs, and a red night stops every merge. DRY_RUN=1 prints the
# issue instead. RUN_URL links the run; GH_REPO and GH_TOKEN (issues: write)
# reach GitHub. Bash 3.2 compatible.
source "$(dirname "$0")/../lib.sh"

case "${1:-}" in
  wrong-names)
    title="Nightly: a sequence of steps gives a wrong name"
    pin="Pin the sequence in \`apps/desktop/src/workspace/tests/wrong_names/sequences.txt\`, marked \`open\`, or unmarked with its fix."
    ;;
  *) die "usage: scripts/ci/found-issue.sh wrong-names" ;;
esac
[ -n "${FOUND:-}" ] || die "found-issue.sh: FOUND is empty"

body="\`\`\`
${FOUND}
\`\`\`

Run: ${RUN_URL:-unknown}. ${pin}"
if [ -n "${DRY_RUN:-}" ]; then
  printf 'would open or comment on "%s" (label bug):\n%s\n' "$title" "$body"
  exit 0
fi
issue=$(gh issue list --state open --search "\"$title\" in:title" --json number,title \
  --jq ".[] | select(.title == \"$title\") | .number" | head -1)
if [ -n "$issue" ]; then
  gh issue comment "$issue" --body "$body"
  echo "$1: commented on #$issue"
else
  gh issue create --title "$title" --label bug --body "$body"
  echo "$1: opened an issue"
fi

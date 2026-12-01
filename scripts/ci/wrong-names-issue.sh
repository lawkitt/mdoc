#!/usr/bin/env bash
# Usage: scripts/ci/wrong-names-issue.sh
#
# The nightly's long run for wrong names (#1493) found a sequence of steps
# that breaks a rule, in FOUND: one open `bug` issue, "Nightly: a sequence of
# steps gives a wrong name", opened, or commented on while it is open, with
# the seed, the failure and the shortest sequence. The night stays green: new
# seeds find old bugs, and a red night stops every merge. RUN_URL links the
# run; GH_REPO and GH_TOKEN (issues: write) reach GitHub. Bash 3.2 compatible.
source "$(dirname "$0")/../lib.sh"

title="Nightly: a sequence of steps gives a wrong name"
[ -n "${FOUND:-}" ] || die "wrong-names-issue.sh: FOUND is empty"

body="\`\`\`
${FOUND}
\`\`\`

Run: ${RUN_URL:-unknown}. Pin the sequence in \`OPEN\` of \`apps/desktop/src/workspace/tests/wrong_names.rs\`, or in \`FOUND\` with its fix."
issue=$(gh issue list --state open --search "\"$title\" in:title" --json number,title \
  --jq ".[] | select(.title == \"$title\") | .number" | head -1)
if [ -n "$issue" ]; then
  gh issue comment "$issue" --body "$body"
  echo "wrong names: commented on #$issue"
else
  gh issue create --title "$title" --label bug --body "$body"
  echo "wrong names: opened an issue"
fi

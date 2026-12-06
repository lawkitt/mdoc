#!/usr/bin/env bash
# Usage: scripts/ci/found-issue.sh <wrong-names|names-model>
#
# A nightly long run found a sequence of steps that breaks a rule, in FOUND:
# wrong-names, the window-level run for wrong names (#1493); names-model, the
# names model's run or the Vault core's against it (#1635). One open `bug`
# issue per run, opened, or commented on while it is open, with the seed,
# the failure and the shortest sequence. The night stays green: new seeds
# find old bugs, and a red night stops every merge. DRY_RUN=1 prints the
# issue instead. RUN_URL links the run; GH_REPO and GH_TOKEN (issues: write)
# reach GitHub. Bash 3.2 compatible.
source "$(dirname "$0")/../lib.sh"

case "${1:-}" in
  wrong-names)
    title="Nightly: a sequence of steps gives a wrong name"
    pin="Pin the sequence in \`OPEN\` of \`apps/desktop/src/workspace/tests/wrong_names.rs\`, or in \`FOUND\` with its fix."
    ;;
  names-model)
    title="Nightly: a sequence of steps breaks a rule of names"
    pin="A sequence with its rule (the Vault core's run) goes in \`OPEN\` of \`crates/mdoc-vault/tests/names_model.rs\`; one without (the model's run) in \`FOUND\` of \`crates/mdoc-names-model/tests/random_sequences.rs\` with its fix."
    ;;
  *) die "usage: scripts/ci/found-issue.sh <wrong-names|names-model>" ;;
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

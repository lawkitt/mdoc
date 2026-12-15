#!/usr/bin/env bash
# Usage: scripts/ci/test-nightly.sh
# scripts/ci/nightly-issue.sh, found-issue.sh and deny-ci.sh against a fake gh and just
# and a scratch repository: no network. Bash 3.2 compatible.
# Checks given to eval expand when they run.
# shellcheck disable=SC2016
source "$(dirname "$0")/../lib.sh"
root=$(pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failures=0

check() { # description command...
  local what=$1
  shift
  if "$@"; then
    echo "ok: $what"
  else
    echo "FAIL: $what" >&2
    failures=$((failures + 1))
  fi
}

mkdir -p "$tmp/bin"
# gh: `issue list` prints the open issue's number from $tmp/open (empty: none);
# every call is logged.
cat >"$tmp/bin/gh" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >>"$tmp/gh.log"
case "\$1 \$2" in
  "issue list") [ ! -s "$tmp/open" ] || cat "$tmp/open" ;;
  "issue close") : >"$tmp/open" ;;
  "issue create") echo 42 >"$tmp/open" ;;
esac
EOF
cat >"$tmp/bin/just" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$1" >>"$tmp/just.log"
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/just"
export PATH="$tmp/bin:$PATH" RUN_URL=https://run

report() {
  : >"$tmp/gh.log"
  bash scripts/ci/nightly-issue.sh "$@" >/dev/null
}
calls() { grep -c "^issue $1" "$tmp/gh.log"; }

: >"$tmp/open"
report macos=success ios=success
check "a green night with no issue writes nothing" [ "$(wc -l <"$tmp/gh.log" | tr -d ' ')" = 1 ]
report macos=success ios=failure detection=skipped
check "a red night opens the issue" [ "$(calls create)" = 1 ]
check "naming each failed job and its result" grep -q 'Failed: ios (failure) detection (skipped)\. Passed: macos\. Run: https://run' "$tmp/gh.log"
report macos=failure
check "the next red night comments on it instead" eval '[ "$(calls comment)" = 1 ] && [ "$(calls create)" = 0 ] && grep -q "^issue comment 42 " "$tmp/gh.log"'
report macos=success ios=success
check "a green night closes it" grep -q '^issue close 42 --comment Green again: https://run (macos ios)\.' "$tmp/gh.log"

: >"$tmp/gh.log"
: >"$tmp/open"
FOUND='seed 7: PERSON_1' bash scripts/ci/found-issue.sh wrong-names >/dev/null
check "a wrong name opens a bug issue" grep -q '^issue create --title Nightly: a sequence of steps gives a wrong name --label bug' "$tmp/gh.log"
check "with the sequence" grep -q 'seed 7: PERSON_1' "$tmp/gh.log"
FOUND='seed 8: PERSON_1' bash scripts/ci/found-issue.sh wrong-names >/dev/null
check "the next one comments on it" eval '[ "$(calls comment)" = 1 ] && [ "$(calls create)" = 1 ]'
check "no sequence is an error" eval '! FOUND= bash scripts/ci/found-issue.sh wrong-names >/dev/null 2>&1'
check "no run named is an error" eval '! FOUND=x bash scripts/ci/found-issue.sh >/dev/null 2>&1'
: >"$tmp/gh.log"
out=$(DRY_RUN=1 FOUND='seed 9: PERSON_1' bash scripts/ci/found-issue.sh wrong-names)
check "a dry run calls no gh" [ ! -s "$tmp/gh.log" ]
check "and prints the issue" eval 'grep -q "^would open or comment on \"Nightly: a sequence of steps gives a wrong name\"" <<<"$out" && grep -q "seed 9: PERSON_1" <<<"$out"'
out=$(DRY_RUN=1 FOUND=$(printf 'seed 8: PERSON_1\n\n(8, &[])\n\nseed 9: %070000d\n\n(9, &[])\n' 0) bash scripts/ci/found-issue.sh wrong-names)
check "a report longer than an issue holds ends before the find that does not fit, and names it" eval '[ "${#out}" -lt 65536 ] && grep -q "^(8, &\[\])$" <<<"$out" && ! grep -q "^seed 9:" <<<"$out" && grep -q "^(cut here: the run.s log has the rest, seed 9)$" <<<"$out"'
: >"$tmp/open"

check "no arguments is an error" eval '! bash scripts/ci/nightly-issue.sh >/dev/null 2>&1'

# deny-ci.sh in a repository whose last commit changes either the lock or not.
repo=$tmp/repo
mkdir -p "$repo/scripts/ci"
cp scripts/lib.sh "$repo/scripts/"
cp scripts/ci/deny-ci.sh "$repo/scripts/ci/"
(
  cd "$repo" || exit 1
  g() { git -c user.name=t -c user.email=t@t -c commit.gpgsign=false "$@" >/dev/null; }
  g init -q
  echo a >Cargo.lock && echo a >src.rs && g add -A && g commit -qm base
  base=$(git rev-parse HEAD)
  echo b >src.rs && g commit -qam code
  code=$(git rev-parse HEAD)
  echo b >Cargo.lock && g commit -qam lock
  lock=$(git rev-parse HEAD)
  run() {
    : >"$tmp/just.log"
    EVENT=$1 BASE=$2 RELEASE_CALL=${3:-false} bash scripts/ci/deny-ci.sh >/dev/null
    tr '\n' ' ' <"$tmp/just.log"
  }
  check "a PR without a lock change checks the policy only" [ "$(git checkout -q "$code" && run pull_request "$base")" = "deny-policy " ]
  check "a lock change checks the advisories too" [ "$(git checkout -q "$lock" && run pull_request "$code")" = "deny-policy deny-advisories " ]
  check "so does a queue commit's" [ "$(run merge_group "$code")" = "deny-policy deny-advisories " ]
  # On a commit with no lock change, so only the flag can add the advisories.
  check "a release call checks both" [ "$(git checkout -q "$code" && run push "$base" true)" = "deny-policy deny-advisories " ]
  check "a manual run checks both" [ "$(run workflow_dispatch "")" = "deny-policy deny-advisories " ]
  check "an unknown base checks both" [ "$(run push 0000000000000000000000000000000000000000)" = "deny-policy deny-advisories " ]
  exit "$failures"
) || failures=$((failures + $?))

cd "$root" || exit 1

if [ "$failures" -gt 0 ]; then
  echo "error: $failures nightly check(s) failed" >&2
  exit 1
fi
echo "nightly: all checks passed"

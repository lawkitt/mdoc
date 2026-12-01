# Shared by the checks of the installed macOS app; sourced after ../lib.sh,
# never executed. Bash 3.2 compatible.
# shellcheck shell=bash
# shellcheck disable=SC2034,SC2329 # used by the scripts that source it, or through poll

# The signed build uses the real profile and Keychain, and these checks
# delete both: hosted runners only (#1492, decisions 2 and 4).
if [ "${GITHUB_ACTIONS:-}" != true ] || [ "${RUNNER_ENVIRONMENT:-}" != github-hosted ] || [ "${RUNNER_OS:-}" != macOS ]; then
  die "the installed-app checks run only on a GitHub-hosted macOS runner"
fi

service=io.github.lawkitt.mdoc
profile="$HOME/Library/Application Support/mdoc"
evidence=$PWD/installed-macos-evidence
mkdir -p "$evidence"

# Nothing may hang the job: a system prompt blocks `open`, `osascript` and
# `security` until someone answers it.
within() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }

ax_bin=$RUNNER_TEMP/mdoc-ax
[ -x "$ax_bin" ] || xcrun swiftc -O scripts/desktop/ax.swift -o "$ax_bin"
ax() { within 60 "$ax_bin" "$@"; }
ax trusted || die "this process may not use Accessibility or post events"

pid() { pgrep -x mdoc | head -1 || true; }

# mdoc's and macOS's prompt windows only, never the desktop, and nothing while
# a recovery key may be on show.
private=
save_evidence() { # name
  [ -z "$private" ] || return 0
  local list="$evidence/$1-windows.txt" wid owner _
  { ax windows mdoc && ax prompts; } >"$list" 2>/dev/null || true
  while IFS=$'\t' read -r wid owner _; do
    within 20 screencapture -x -o -l "$wid" "$evidence/$1-$owner-$wid.png" </dev/null || true
  done <"$list"
  [ -z "$(pid)" ] || ax tree "$(pid)" >"$evidence/$1-tree.txt" || true
}

# Waits up to $1 seconds for a command to succeed.
poll() { # seconds command...
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    [ $SECONDS -lt $end ] || return 1
    sleep 0.5
  done
}

# On a hosted runner's display mdoc sometimes draws its next frame, and so its
# tree, only once captured: a person's pointer or keys would make it draw.
draw() {
  local wid
  wid=$(ax windows "$(pid)" | awk -F'\t' '$3 == 0 { print $1; exit }')
  [ -z "$wid" ] || within 20 screencapture -x -o -l "$wid" "$RUNNER_TEMP/mdoc-frame.png" || true
}

# Waits for an element whose text matches.
see() { # text seconds [role]
  local end=$((SECONDS + $2))
  until ax wait "$(pid)" "$1" 2 ${3:+"$3"} >/dev/null 2>&1; do
    [ $SECONDS -lt $end ] || return 1
    draw
  done
}

has_window() { [ -n "$(pid)" ] && [ -n "$(ax windows "$(pid)" | awk -F'\t' '$3 == 0')" ]; }

# Starts the app; `open` waits for Gatekeeper's answer, so it runs apart.
launch() { # open-arguments...
  within 120 open "$@" >/dev/null 2>&1 &
}

quit_mdoc() {
  within 30 osascript -e "tell application id \"$service\" to quit" || die "the quit event was refused"
  gone() { [ -z "$(pid)" ]; }
  poll 15 gone || die "mdoc did not quit within 15 seconds"
}

# Whether one of macOS's prompts is up; "can't tell" is a failure. Call it in
# the main shell, so its die ends the check.
prompt_up() { # [owner]
  local shown rc=0
  shown=$(ax prompts) || rc=$?
  [ $rc -le 1 ] || die "macOS's prompt windows are unreadable ($rc)"
  [ $rc = 0 ] && [[ $shown == *"${1:-}"* ]]
}

# What ax asked saw; an unreadable window is a failure too.
assert_nothing_asked() { # when [locked]
  local asked rc=0
  draw
  sleep 1
  asked=$(ax asked "$(pid)" ${2:+"$2"} 2>&1) || rc=$?
  [ $rc = 0 ] || die "$1: $asked"
}

# One login-keychain item's attributes, with its dates, never its secret.
login_item() { # account
  within 20 security find-generic-password -s "$service" -a "$1" 2>/dev/null |
    grep -E '"(svce|acct|cdat|mdat)"' || true
}

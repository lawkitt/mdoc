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
app=/Applications/mdoc.app
documents=$RUNNER_TEMP/mdoc-documents
# Fictional: the whole first document, so Select All selects the name alone.
name='Avery Novak'
title='First document'
profile="$HOME/Library/Application Support/mdoc"
vault=$profile/vault-2
evidence=$PWD/installed-macos-evidence
mkdir -p "$evidence"

# Nothing may hang the job: a system prompt blocks `open`, `osascript` and
# `security` until someone answers it.
within() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }

ax_bin=$RUNNER_TEMP/mdoc-ax
[ -x "$ax_bin" ] || xcrun swiftc -O scripts/desktop/ax.swift -o "$ax_bin"
ax() { within 60 "$ax_bin" "$@"; }
ax trusted || die "this process may not use Accessibility or post events"

step() { printf '\n== %s [%s]\n' "$*" "$(date -u +%T)"; }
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

gone() { [ -z "$(pid)" ]; }
quit_mdoc() {
  within 30 osascript -e "tell application id \"$service\" to quit" || die "the quit event was refused"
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
assert_nothing_asked() { # when
  local asked rc=0
  draw
  sleep 1
  asked=$(ax asked "$(pid)" 2>&1) || rc=$?
  [ $rc = 0 ] || die "$1: $asked"
}

# One login-keychain item's attributes, with its dates, never its secret.
login_item() { # account
  within 20 security find-generic-password -s "$service" -a "$1" 2>/dev/null |
    grep -E '"(svce|acct|cdat|mdat)"' || true
}

# With the provisioning profile the key must be in the data protection
# keychain, under mdoc's own group and nowhere else; only names and dates are
# read, never the sealed values.
protected_key() {
  sqlite3 -readonly "$(echo "$HOME"/Library/Keychains/*/keychain-2.db)" \
    "select hex(acct), cdat, mdat from genp where agrp = 'F33DLM8K53.$service' order by 1"
}
key_dates() {
  if [ -n "$with_profile" ]; then protected_key; else login_item case-key; fi
}
assert_installed() {
  local runs
  runs=$(ps -o comm= -p "$(pid)")
  [ "$runs" = "$app/Contents/MacOS/mdoc" ] || die "another mdoc runs: $runs"
}

start() { # open-arguments...
  launch "${@:-$app}"
  poll 60 has_window || die "mdoc showed no window"
  see '^(Continue|Settings)$' 30 AXButton || die "mdoc's window is unreadable"
  if see '^Continue$' 0 AXButton; then die "mdoc shows the first-run pages again"; fi
  assert_installed
}

# The first-run pages show once, on a profile that hasn't been through them
# and has an empty Vault.
start_first_run() { # open-arguments...
  launch "${@:-$app}"
  poll 60 has_window || die "mdoc showed no window"
  see '^Continue$' 30 AXButton || die "no first-run page"
  assert_installed
}
# What mdoc does, then the model, which stays out.
finish_first_run() {
  ax press "$(pid)" '^Continue$' AXButton || die "no Continue"
  see '^Continue without downloading$' 15 AXButton || die "no second first-run page"
  ax press "$(pid)" '^Continue without downloading$' AXButton
  see '^Settings$' 30 AXButton || die "the first-run pages did not end"
}

# Settings has its categories where the documents were.
open_settings() { # menu-item category
  ax menu "$(pid)" mdoc "$1"
  see "^$2\$" 15 AXRadioButton || die "$1 did not open"
  ax press "$(pid)" "^$2\$" AXRadioButton
}
close_settings() {
  settings_closed() { ! see '^About$' 0 AXRadioButton; }
  ax front "$(pid)" && ax key 53
  poll 15 settings_closed || die "Settings did not close"
}

# A document's row in the sidebar: its title, then its kind and states.
row() { printf '^(Active document: )?%s\\n' "$1"; } # title

wait_document() { # title when
  see "$(row "$1")" 60 AXRow || die "no document \"$1\" $2"
}

# The open document's text as it is stored: the window shows the real names,
# and the editor's text is not in the tree.
copied() {
  # A copy that does nothing must not pass on earlier text.
  printf 'mdoc check: nothing copied' | pbcopy
  ax menu "$(pid)" File "Copy text" || return 1
  sleep 1
  LANG=en_US.UTF-8 pbpaste
}
text_is() { [ "$(copied)" = "$1" ]; }
first_line_is() { [ "$(copied | head -1)" = "$1" ]; }
assert_text() { # text when
  poll 30 text_is "$1" || die "the text is not \"$1\" $2"
}

# Proposes the name's replacement: with no model set up, the review starts
# empty and the name, the whole text, is marked by hand.
propose_name() {
  ax press "$(pid)" '^Find names$' AXButton || die "no Find names"
  assert_text "$name" "before replacing"
  mark_name() {
    ax front "$(pid)" && ax page "$(pid)" && ax key 0 cmd &&
      ax key 35 cmd,alt && see '^Replace 1 name$' 5 AXButton
  }
  poll 45 mark_name || die "no proposed replacement"
}

# The alias's number follows the sample's: there is one series for the whole
# Vault.
alias_back() {
  name_alias=$(copied)
  [[ $name_alias =~ ^PERSON_[0-9]+$ ]]
}
assert_names_back() { # when
  wait_document "$title" "$1"
  ax press "$(pid)" "$(row "$title")" AXRow || die "can't open \"$title\" $1"
  see "^$title — mdoc\$" 15 AXWindow || die "\"$title\" did not open $1"
  poll 30 alias_back || die "the text is not an alias $1"
  see '^(Show|Hide) Review, Replies and Notes$' 15 AXButton || die "no side panel button $1"
  if see '^Show Review, Replies and Notes$' 0 AXButton; then
    ax press "$(pid)" '^Show Review, Replies and Notes$' AXButton
  fi
  see "^$name to $name_alias, 1 mentions, 1 applied" 30 || die "no $name $1"
}

# Signed by the team and notarized, with Gatekeeper on.
assert_signed() {
  local signature assessed
  codesign --verify --deep --strict "$app" || die "the signature does not verify"
  signature=$(codesign -dvv "$app" 2>&1)
  [[ $signature == *"Authority=Developer ID Application"*"TeamIdentifier=F33DLM8K53"* ]] || die "not signed with the Developer ID: $signature"
  spctl --status | grep -q 'assessments enabled' || die "Gatekeeper is off"
  assessed=$(spctl -a -vv "$app" 2>&1) || die "Gatekeeper refuses the app: $assessed"
  [[ $assessed == *"source=Notarized Developer ID"* ]] || die "not notarized: $assessed"
}

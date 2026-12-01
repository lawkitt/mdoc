#!/usr/bin/env bash
# Usage: scripts/desktop/installed-macos/spike.sh <mdoc.dmg> <evidence folder>
# Spike #1456: what a GitHub-hosted Mac holds for the published signed build,
# driven from outside. Every row is tried whatever came before it; RESULT
# lines say what was seen. Refuses to run anywhere but a hosted runner: the
# signed build uses the real profile and Keychain.
set -uo pipefail
if [ "${GITHUB_ACTIONS:-}" != true ] || [ "${RUNNER_ENVIRONMENT:-}" != github-hosted ] || [ "${RUNNER_OS:-}" != macOS ]; then
  echo "refusing: this runs only on a GitHub-hosted macOS runner" >&2
  exit 1
fi
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
dmg=$1 out=$2
mkdir -p "$out"
app=/Applications/mdoc.app id=io.github.lawkitt.mdoc
profile="$HOME/Library/Application Support/mdoc"
started=$(date '+%Y-%m-%d %H:%M:%S')
exec > >(tee "$out/spike.log") 2>&1

# Nothing may hang the run: a prompt blocks `open` and Apple Events for good.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
osascript() { within 45 /usr/bin/osascript "$@"; }
ax() { within 60 "$axbin" "$@"; }
launch() { within 90 open "$@" & }
say() { printf '\n== %s [%s]\n' "$*" "$(date +%T)"; }
result() { printf 'RESULT %s: %s\n' "$1" "$2" | tee -a "$out/results.txt"; }
pid() { pgrep -x mdoc | head -1; }
shots=0
# Captures mdoc's and the system prompts' windows only, never the desktop.
shot() {
  shots=$((shots + 1))
  local n
  n=$(printf '%02d-%s' "$shots" "$1")
  { ax windows mdoc; ax dialogs; } | while IFS=$'\t' read -r wid owner layer _; do
    within 20 screencapture -x -o -l "$wid" "$out/$n-$owner-$layer-$wid.png" || echo "capture failed: $wid"
  done
  { ax windows mdoc; ax dialogs; } >"$out/$n-windows.txt"
}
tree() { ax tree "$(pid)" "${2:-10}" >"$out/tree-$1.txt"; local r=$?; echo "tree $1: $(wc -l <"$out/tree-$1.txt") lines, rc $r"; return $r; }
key_rows() {
  # Names and groups only; never the sealed values.
  local db
  for db in "$HOME"/Library/Keychains/*/keychain-2.db; do
    sqlite3 -readonly "$db" "select agrp, count(*), datetime(min(cdat)+978307200,'unixepoch') from genp where agrp like '%lawkitt%' group by agrp" 2>&1
  done
}
login_key() { security find-generic-password -s "$id" -a case-key 2>&1 | grep -E '"svce"|"acct"|could not be found' ; }
profile_list() { (cd "$profile" 2>/dev/null && find . -type f -exec stat -f '%Sm %z %N' {} + | sort -k4 | head -60); }

say "environment"
sw_vers; csrutil status; spctl --status; uname -m; whoami; launchctl managername
system_profiler SPDisplaysDataType | grep -E 'Resolution|Chipset|Metal' 
axbin=$RUNNER_TEMP/ax
xcrun swiftc -O "$here/ax.swift" -o "$axbin" || exit 1
ax trusted && result ax-trusted yes || result ax-trusted "no (compiled helper)"
ax windows >"$out/windows-start.txt"
ax dialogs

say "Gatekeeper on"
if spctl --status 2>&1 | grep -q disabled; then
  sudo spctl --global-enable; spctl --status
fi
result gatekeeper-status "$(spctl --status 2>&1)"

say "install with the quarantine mark"
# Marked as Safari marks a download the user has not opened yet.
xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)" "$dmg"
spctl --assess --type open --context context:primary-signature -vv "$dmg"
xcrun stapler validate "$dmg"
mount=$RUNNER_TEMP/mnt; mkdir -p "$mount"
hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$dmg" >/dev/null; mount | grep "$mount"
# Finder's copy, as a drag to Applications makes it.
osascript -e "tell application \"Finder\" to duplicate (POSIX file \"$mount/mdoc.app\" as alias) to (POSIX file \"/Applications\" as alias)" ||
  { echo "Finder copy failed; ditto"; ditto "$mount/mdoc.app" "$app"; }
xattr -p com.apple.quarantine "$app" && result quarantine-from-copy yes || {
  result quarantine-from-copy no
  xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)" "$app"
}
hdiutil detach -quiet "$mount"
codesign --verify --deep --strict -vv "$app"
spctl -a -vv "$app" 2>&1 | tee "$out/spctl-app.txt"; xcrun stapler validate "$app"
codesign -d --entitlements - --xml "$app" 2>/dev/null | plutil -p - ; ls "$app/Contents"
result install "$(tr '\n' ' ' <"$out/spctl-app.txt")"

say "key before first launch"
key_rows; login_key; ls -la "$profile" 2>&1

say "first launch"
launch "$app"
gate=no
for _ in $(seq 20); do
  sleep 1
  ax dialogs | grep -q . && gate=yes && break
  [ -n "$(pid)" ] && ax windows mdoc | grep -q . && break
done
ax windows >"$out/windows-launch.txt"; shot first-launch
ui=$(pgrep -x CoreServicesUIAgent | head -1)
if [ "$gate" = yes ] && [ -n "$ui" ]; then
  result gatekeeper-dialog shown
  ax tree "$ui" 3 | tee "$out/tree-gatekeeper.txt"
  ax press "$ui" Open AXButton && result gatekeeper-open "AXPress worked" || result gatekeeper-open "AXPress failed"
else
  result gatekeeper-dialog "not shown"
fi
for _ in $(seq 30); do [ -n "$(pid)" ] && ax windows mdoc | grep -q . && break; sleep 1; done
if ! ax windows mdoc | grep -q .; then
  ax windows >"$out/windows-no-launch.txt"; shot no-launch; ps aux | grep -i -E 'mdoc|CoreServicesUI|syspolicy' | grep -v grep
  # The later rows still need the app: they then run without the mark.
  result fallback "no window after the quarantined launch; mark removed for the rows below"
  xattr -dr com.apple.quarantine "$app"; pkill -x mdoc; killall open; sleep 2; launch "$app"
  for _ in $(seq 30); do [ -n "$(pid)" ] && ax windows mdoc | grep -q . && break; sleep 1; done
fi
xattr -p com.apple.quarantine "$app"
[ -n "$(pid)" ] && result launch "pid $(pid)" || result launch "no process"
sleep 3
tree home 20 && result ax-tree yes || result ax-tree "too few elements"
cat "$out/tree-home.txt"
shot home; ax dialogs

say "press through Accessibility: About"
ax menu "$(pid)" mdoc "About mdoc"; sleep 3
tree about 5; shot about; grep -n "0\.4\.0" "$out/tree-about.txt" && result version "0.4.0 read in the tree" || result version "not in the tree"
ax key 53; sleep 1

say "open a file through the OS"
docs=$HOME/Documents/mdoc-check; mkdir -p "$docs"
cp "$root/docs/product-media/Settlement agreement.docx" "$docs/first.docx"
cp "$root/tests/fixtures/welcome.md" "$docs/second.md" 2>/dev/null || cp "$root/fixtures/welcome.md" "$docs/second.md"
cp "$root/docs/product-media/Settlement agreement.md" "$docs/dragged.md"
launch -a "$app" "$docs/first.docx"
ax wait "$(pid)" "Maya Bennett" 60 && result open-file "text in the tree" || result open-file "text not in the tree"
sleep 2; tree doc 10; cat "$out/tree-doc.txt"; shot doc
ax dialogs | grep . && result prompt-first-document shown || result prompt-first-document none
key_rows; login_key; profile_list
ax windows >"$out/windows-doc.txt"

say "menus"
osascript -e 'tell application "System Events" to tell process "mdoc" to get name of every menu item of every menu of every menu bar item of menu bar 1' | tee "$out/menus.txt"

say "Copy for AI through the menu"
printf 'nothing yet' | pbcopy
ax menu "$(pid)" File "Copy for AI"; sleep 3
tree copy 5; shot copy; echo "clipboard: $(pbpaste | head -c 300)"
ax key 53; sleep 1

say "Pseudonymize"
ax menu "$(pid)" Edit Pseudonymize || ax press "$(pid)" "Find names"; sleep 5
tree scan 5; cat "$out/tree-scan.txt"; shot scan

say "typed text"
osascript -e "tell application id \"$id\" to activate"; sleep 1

say "shelf"
ax extras "$(pid)"; ax windows mdoc
ax pressextra "$(pid)" && sleep 5
ax windows mdoc; tree shelf 8; cat "$out/tree-shelf.txt"; shot shelf
ax key 53; sleep 2

say "a real drag from Finder"
osascript <<OSA
tell application "Finder"
  activate
  open (POSIX file "$docs" as alias)
  delay 2
  set w to front Finder window
  set current view of w to icon view
  set bounds of w to {40, 60, 440, 400}
  delay 2
end tell
OSA
osascript -e 'tell application "System Events" to tell process "mdoc" to set position of window 1 to {480, 60}'
osascript -e 'tell application "System Events" to tell process "mdoc" to get {position, size} of window 1'
sleep 2
finder=$(pgrep -x Finder | head -1)
ax tree "$finder" 3 >"$out/tree-finder.txt"; head -60 "$out/tree-finder.txt"
ax windows >"$out/windows-drag.txt"; grep -E 'Finder|mdoc' "$out/windows-drag.txt"
from=$(ax at "$finder" dragged.md) && echo "from $from"
to=$(osascript -e 'tell application "System Events" to tell process "mdoc" to get {position, size} of window 1' | tr -d ' ' | awk -F, '{print int($1+$3/2), int($2+$4/2)}')
echo "to $to"
# shellcheck disable=SC2086
[ -n "$from" ] && ax drag $from $to
sleep 5; tree drag 8; shot drag
grep -q 'dragged' "$out/tree-drag.txt" && result drag "dragged.md is in the window" || result drag "not seen"

say "quit by event, relaunch"
before=$(key_rows)
osascript -e "tell application id \"$id\" to quit"; echo "quit rc $?"
for _ in $(seq 20); do [ -z "$(pid)" ] && break; sleep 1; done
[ -z "$(pid)" ] && result quit "process gone" || { result quit "still running"; shot quit; }
profile_list
launch "$app"
for _ in $(seq 30); do [ -n "$(pid)" ] && ax windows mdoc | grep -q . && break; sleep 1; done
sleep 4; tree relaunch 20; cat "$out/tree-relaunch.txt"; shot relaunch
ax dialogs | grep . && result prompt-relaunch shown || result prompt-relaunch none
ax wait "$(pid)" "Maya Bennett" 15 && result relaunch-text yes || result relaunch-text no
[ "$before" = "$(key_rows)" ] && result key-unchanged "$before" || result key-unchanged "changed: $(key_rows)"

say "logs"
within 120 log show --start "$started" --style compact --predicate '(process == "mdoc") OR (process == "securityd" AND eventMessage CONTAINS "lawkitt") OR (process == "secd" AND eventMessage CONTAINS "lawkitt") OR (process == "syspolicyd" AND eventMessage CONTAINS "mdoc")' 2>/dev/null | tail -2000 >"$out/oslog.txt"
wc -l "$out/oslog.txt"
ls ~/Library/Logs/DiagnosticReports 2>/dev/null | grep -i mdoc
cat "$out/results.txt"

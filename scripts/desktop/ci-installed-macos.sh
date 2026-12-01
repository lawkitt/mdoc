#!/usr/bin/env bash
# Usage: MDOC_VERSION=<version> scripts/desktop/ci-installed-macos.sh [--lose-vault]
# Installs the one signed .dmg in dist/ and drives the app from outside
# (Accessibility, keys, Apple Events, `open`), so a release build needs no
# test hooks (#1492, decision 4). Hosted runners only. The evidence is in
# installed-macos-evidence/; what can't be read is a failure.
#   --lose-vault  the broken twin: the Vault disappears between the two
#                 launches, so the document can't come back and the run must
#                 fail there. It skips Gatekeeper and the Keychain check.
# Where the Vault key must be follows the build: with a provisioning profile
# the data protection keychain, else the login keychain (#1511).
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"
# shellcheck source=installed-macos-lib.sh
source scripts/desktop/installed-macos-lib.sh

lose_vault=
case "${1:-}" in
  "") ;;
  --lose-vault) lose_vault=1 evidence=$evidence/lost-vault ;;
  *) die "usage: scripts/desktop/ci-installed-macos.sh [--lose-vault]" ;;
esac
mkdir -p "$evidence"
exec > >(tee "$evidence/check.log") 2>&1

version=${MDOC_VERSION:?the version being released, with or without "v"}
version=${version#v}
dmgs=(dist/*.dmg)
dmg=dist/mdoc_${version}_arm64.dmg
[ ${#dmgs[@]} = 1 ] && [ -f "$dmg" ] || die "expected $dmg alone in dist, not ${dmgs[*]}"
app=/Applications/mdoc.app
documents=$RUNNER_TEMP/mdoc-documents
earlier=$RUNNER_TEMP/mdoc-earlier-profile
mount=$RUNNER_TEMP/mdoc-mount
old_case=tests/fixtures/old-cases/0123456789abcdef0123456789abcdef.case
# Fictional: the whole first document, so Select All selects the name alone.
name='Avery Novak'
title='First document'
second='Opened from Finder'
shared='Shared document'
shared_heading='# Garden lease'
vault=$profile/vault
claude="$HOME/Library/Application Support/Claude"
claude_made=

step() { printf '\n== %s [%s]\n' "$*" "$(date -u +%T)"; }
[ ! -e "$app" ] || die "$app already exists"
[ ! -e "$profile" ] || die "fresh runner profile required: $profile already exists"
[ -z "$(login_item case-key)" ] || die "a Vault key already exists"
[ -z "$(pid)" ] || die "mdoc is already running"

finish() {
  local rc=$?
  trap - EXIT
  set +e
  if [ $rc != 0 ]; then
    save_evidence failure
    # Owners and places only: what may cover mdoc or take its keys.
    { lsappinfo info -only name "$(lsappinfo front)" && ax windows; } >"$evidence/failure-screen.txt" 2>&1
  fi
  # Forced termination is cleanup only; it can never make the check pass.
  pkill -x mdoc
  hdiutil detach -quiet -force "$mount" 2>/dev/null
  rm -rf "$app" "$profile" "$earlier" "$documents" "$RUNNER_TEMP/mdoc-unmarked" "$RUNNER_TEMP"/mdoc-{qr,frame}.png
  [ -z "$claude_made" ] || rm -rf "$claude"
  security delete-generic-password -s "$service" -a case-key >/dev/null 2>&1
  security delete-generic-password -s "$service" -a vault-key >/dev/null 2>&1
  echo "Ran for $SECONDS seconds, exit $rc."
  exit $rc
}
trap finish EXIT
# die, and keep why: the twin's step reads it.
die() {
  echo "error: $*" >&2
  echo "$*" >"$evidence/failure.txt"
  exit 1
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
  see '^Settings$' 30 AXButton || die "mdoc's window is unreadable"
  assert_installed
}

wait_document() { # title when
  see "^$1\$" 60 AXRow || die "no document \"$1\" $2"
}

# The open document's Markdown: the editor's text is not in the tree.
copied() {
  # A copy that does nothing must not pass on earlier text.
  printf 'mdoc check: nothing copied' | pbcopy
  ax menu "$(pid)" File "Copy Markdown" || return 1
  sleep 1
  LANG=en_US.UTF-8 pbpaste
}
text_is() { [ "$(copied)" = "$1" ]; }
first_line_is() { [ "$(copied | head -1)" = "$1" ]; }
assert_text() { # text when
  poll 30 text_is "$1" || die "the text is not \"$1\" $2"
}

# Proposes the name's replacement: with no model set up, the review starts
# empty and the name is marked by hand. The keys select it.
propose_name() { # whole-text [select-key modifiers]
  local select=${2:-0} modifiers=${3:-cmd}
  ax press "$(pid)" '^Pseudonymize$' AXButton || die "no Pseudonymize"
  assert_text "$1" "before replacing"
  mark_name() {
    ax front "$(pid)" && ax page "$(pid)" && ax key 125 cmd && ax key "$select" "$modifiers" &&
      ax key 35 cmd,alt && see '^Apply 1$' 5 AXButton
  }
  poll 45 mark_name || die "no proposed replacement"
}

# One call by a test MCP client, through the shim Settings gave the AI app;
# the client fails on any word of the name in any answer.
call_connector() { # tool [arguments]
  within 150 python3 scripts/desktop/connector-client.py --shim "$connector" --never "$name" \
    --transcript "$evidence/connector.txt" "$@" || die "the test MCP client failed in $1"
}
# The whole answer: a document's text beside a refusal must not pass.
assert_said() { # answer is-error text call
  jq -e --argjson error "$2" --arg text "$3" '. == {text: $text, isError: $error}' <<<"$1" >/dev/null ||
    die "$4 answered: $1"
}

assert_names_back() { # when
  wait_document "$title" "$1"
  ax press "$(pid)" "^$title\$" AXRow || die "can't open \"$title\" $1"
  see "^$title — mdoc\$" 15 AXWindow || die "\"$title\" did not open $1"
  assert_text PERSON_1 "$1"
  see '^(Show|Hide) replacements$' 15 AXButton || die "no names panel button $1"
  if see '^Show replacements$' 0 AXButton; then
    ax press "$(pid)" '^Show replacements$' AXButton
  fi
  see "^$name to PERSON_1, 1 mentions, 1 applied" 30 || die "no $name $1"
}

# What an earlier build kept: names, contents, sizes and times.
old_profile() {
  (cd "$profile" && find recents.json cases -print | LC_ALL=C sort | while IFS= read -r f; do
    stat -f '%N %z %m %B' "$f"
    [ -d "$f" ] || shasum -a 256 "$f"
  done)
}
assert_old_profile() { # when
  diff <(echo "$before") <(old_profile) || die "the saved-cases folder changed $1"
}

step "install with the quarantine mark"
# Marked as a browser marks a download nobody has opened.
mark() { echo "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)"; }
xattr -d com.apple.quarantine "$dmg" 2>/dev/null || true
[ -n "$lose_vault" ] || xattr -w com.apple.quarantine "$(mark)" "$dmg"
mkdir -p "$mount"
hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$dmg" >/dev/null
if [ -n "$lose_vault" ]; then
  ditto "$mount/mdoc.app" "$app"
else
  ditto "$mount/mdoc.app" "$RUNNER_TEMP/mdoc-unmarked/mdoc.app"
  xattr -dr com.apple.quarantine "$RUNNER_TEMP/mdoc-unmarked/mdoc.app"
  # Finder's copy, as a drag to Applications makes it.
  within 120 osascript -e "tell application \"Finder\" to duplicate (POSIX file \"$mount/mdoc.app\" as alias) to (POSIX file \"/Applications\" as alias)" >/dev/null ||
    die "Finder did not copy the app"
  [[ $(xattr -p com.apple.quarantine "$app") == 0083\;* ]] || die "the installed app carries no quarantine mark"
  # A drag by hand adds 0x0100, "moved by the user"; an Apple Event doesn't,
  # and macOS would then run the app from a translocated copy.
  moved=$(xattr -p com.apple.quarantine "$app")
  xattr -w com.apple.quarantine "0183;${moved#*;}" "$app"
fi
hdiutil detach -quiet "$mount"
codesign --verify --deep --strict "$app" || die "the signature does not verify"
signature=$(codesign -dvv "$app" 2>&1)
[[ $signature == *"Authority=Developer ID Application"*"TeamIdentifier=F33DLM8K53"* ]] || die "not signed with the Developer ID: $signature"
spctl --status | grep -q 'assessments enabled' || die "Gatekeeper is off"
assessed=$(spctl -a -vv "$app" 2>&1) || die "Gatekeeper refuses the app: $assessed"
[[ $assessed == *"source=Notarized Developer ID"* ]] || die "not notarized: $assessed"
[ -x "$app/Contents/MacOS/mdoc-mcp" ] || die "no Contents/MacOS/mdoc-mcp"
[ "$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist")" = "$version" ] || die "Info.plist is not version $version"
# The update check's User-Agent holds the version About shows.
grep -qa "mdoc/$version (" "$app/Contents/MacOS/mdoc" || die "the binary was not built as version $version"
with_profile=
[ ! -f "$app/Contents/embedded.provisionprofile" ] || with_profile=1
where=login
label=Release # as About names the build
[ -z "$with_profile" ] || where="data protection" label=Protected
echo "mdoc $version; the Vault key goes to the $where keychain"

if [ -z "$lose_vault" ]; then
  step "another build's key: no dialog, documents locked"
  scripts/desktop/keychain-launch-check.sh "$RUNNER_TEMP/mdoc-unmarked/mdoc.app" || die "the Keychain launch check failed"
  rm -rf "$RUNNER_TEMP/mdoc-unmarked"

  step "Gatekeeper and a clean first launch"
  launch "$app"
  gatekeeper() { prompt_up CoreServicesUIAgent; }
  poll 60 gatekeeper || die "Gatekeeper asked nothing about a marked download"
  save_evidence gatekeeper
  agent=$(pgrep -x CoreServicesUIAgent | head -1)
  for words in 'is an app downloaded from the Internet' 'Apple checked it for malicious software and none was detected'; do
    ax wait "$agent" "$words" 10 >/dev/null || die "Gatekeeper does not say \"$words\""
  done
  ax press "$agent" '^Open$' AXButton || die "can't answer Gatekeeper"
  poll 60 has_window || die "mdoc showed no window after Gatekeeper"
  assert_installed
else
  start
fi

see '^Open files…$' 30 AXButton || die "no Home at the first launch"
sleep 3
save_evidence first-launch
assert_nothing_asked "at the first launch"
# Settings is a dialog, so it proves that asked sees one.
ax menu "$(pid)" mdoc "About mdoc"
see '^Close Settings$' 15 AXButton || die "About did not open"
save_evidence about
# Vision may read punctuation its own way.
plain() { tr -cd '[:alnum:]\n'; }
about_version() {
  draw
  ax ocr "$RUNNER_TEMP/mdoc-frame.png" 2>/dev/null | plain | grep -qx "$(plain <<<"Version $version $label")"
}
poll 30 about_version || die "About does not show version $version · $label"
rc=0
ax asked "$(pid)" >/dev/null || rc=$?
[ $rc = 1 ] || die "an open dialog went unseen ($rc)"
ax press "$(pid)" '^Close Settings$' AXButton

step "a first document asks nothing"
mkdir -p "$documents"
printf %s "$name" >"$documents/$title.md"
launch -a "$app" "$documents/$title.md"
wait_document "$title" "opened through the OS"
has_key() { [ -n "$(key_dates)" ]; }
poll 30 has_key || die "no Vault key where this build keeps it"
[ -z "$with_profile" ] || [ -z "$(login_item case-key)" ] || die "the key is in the login keychain too"
[ -d "$vault" ] || die "the first document made no Vault"
sleep 2
assert_nothing_asked "with the first document"
first_key=$(key_dates)
echo "$first_key" | tee "$evidence/key.txt"

propose_name "$name"
save_evidence first-document
# Replacing it is the last edit: the quit event follows at once.
ax press "$(pid)" '^Apply 1$' AXButton
quit_mdoc

step "quit and relaunch: the document and its names are back"
if [ -n "$lose_vault" ]; then mv "$vault" "$RUNNER_TEMP/mdoc-lost-vault"; fi
start
save_evidence relaunch
assert_names_back "after a relaunch"
assert_nothing_asked "after a relaunch"
[ "$(key_dates)" = "$first_key" ] || die "the key changed over a relaunch"

# The QR of this throwaway profile's recovery key is read as a phone reads it.
# Neither its capture nor the key goes to the evidence.
ax menu "$(pid)" mdoc "Settings…"
ax press "$(pid)" '^Vault$' AXRadioButton || die "no Vault in Settings"
private=1
ax press "$(pid)" '^Show Recovery Key$' AXButton || die "no Show Recovery Key"
see '^QR code of the recovery key$' 15 || die "no recovery key shown"
within 20 screencapture -x -o -l "$(ax windows "$(pid)" | awk -F'\t' '$3 == 0 { print $1; exit }')" "$RUNNER_TEMP/mdoc-qr.png"
# The key is the one line of its form.
codes=$(ax qr "$RUNNER_TEMP/mdoc-qr.png" 2>/dev/null || true)
rm "$RUNNER_TEMP/mdoc-qr.png"
ax press "$(pid)" '^Close Settings$' AXButton
settings_closed() { ! see '^Close Settings$' 0 AXButton; }
poll 15 settings_closed || die "Settings did not close"
private=
recovery_key=$(grep -xE '([A-Z2-7]{4} ){12}[A-Z2-7]{4}' <<<"$codes") ||
  die "the QR code is not a recovery key (read $(wc -c <<<"$codes" | tr -d ' ') characters)"
quit_mdoc

step "an old profile: its saved cases and key stay as they were"
mv "$profile" "$earlier"
mkdir -p "$profile/cases/archive/2025"
cp "$old_case" "$profile/cases/"
echo "An earlier build's sealed lists (stand-in)." >"$profile/cases/user.lists"
echo "Kept by an earlier build." >"$profile/cases/archive/2025/notes.txt"
echo '{"files":[{"path":"/old/Lease.md","opened":1735776000,"pseudonymized":true}]}' >"$profile/recents.json"
find "$profile/recents.json" "$profile/cases" -exec touch -t 202501020000 {} +
before=$(old_profile)
cp 'docs/product-media/Settlement agreement.docx' "$documents/$second.docx"
# A file opened through the OS starts mdoc.
start -a "$app" "$documents/$second.docx"
wait_document "$second" "opened through the OS"
poll 30 first_line_is '# Settlement agreement' || die "no text opened through the OS"
[ "$(pgrep -x mdoc | wc -l | tr -d ' ')" = 1 ] || die "opening a file left a second mdoc running"
assert_nothing_asked "in an old profile"
save_evidence old-profile
quit_mdoc
[ -d "$vault" ] || die "the old profile got no Vault"
[ "$(key_dates)" = "$first_key" ] || die "the key changed in an old profile"
[ -z "$(login_item vault-key)" ] || die "vault-key was written with no recovery key"
assert_old_profile "after its first Vault"

step "the recovery key, then a silent relaunch"
if [ -n "$with_profile" ]; then
  # Only mdoc can remove its key from the data protection keychain (#1511).
  echo "NOT RUN: the recovery key with a provisioning profile" | tee "$evidence/not-run.txt"
  echo "::warning::Installed macOS check: the recovery key was not run on a build with a provisioning profile"
else
  # A computer whose key is lost, with the first profile's Vault copied to it.
  within 30 security delete-generic-password -s "$service" -a case-key >/dev/null || die "the key could not be removed"
  rm -rf "$vault" "$profile/session.json"
  cp -R "$earlier/vault" "$vault"
  start
  see '^Recovery key$' 30 AXTextField || die "no recovery key field"
  save_evidence recovery
  private=1
  ax front "$(pid)"
  ax click "$(pid)" '^Recovery key$' AXTextField
  printf %s "$recovery_key" | pbcopy
  ax key 9 cmd
  ax key 36
  printf '' | pbcopy
  kept() { [ -n "$(login_item vault-key)" ]; }
  poll 30 kept || die "the recovery key was not kept"
  assert_names_back "opened by the recovery key"
  if see '^Recovery key$' 0 AXTextField; then die "the recovery key opened the Vault and is still asked for"; fi
  private=
  recovered_key=$(login_item vault-key)
  quit_mdoc
  start
  assert_names_back "after the recovery key and a relaunch"
  assert_nothing_asked "after the recovery key and a relaunch"
  [ "$(login_item vault-key)" = "$recovered_key" ] || die "the kept key changed over a relaunch"
  save_evidence recovered
  quit_mdoc
  assert_old_profile "after the recovery key"
fi

step "the AI connector"
# Off until Settings turns it on, which adds the installed shim to Claude
# Desktop; its folder stands for the app.
[ ! -e "$claude" ] || die "$claude already exists"
mkdir "$claude"
claude_made=1
start
ax menu "$(pid)" mdoc "Settings…"
ax press "$(pid)" '^AI connector$' AXRadioButton || die "no AI connector in Settings"
ax press "$(pid)" '^AI connector \(preview\)$' || die "no switch for the AI connector"
see '^Add to Claude Desktop$' 15 AXButton || die "no Add to Claude Desktop"
ax press "$(pid)" '^Add to Claude Desktop$' AXButton
see '^Cancel$' 15 AXButton || die "no consent card"
save_evidence connector-consent
[ -z "$(ls -A "$claude")" ] || die "Claude Desktop was changed before the consent card was answered"
ax press "$(pid)" '^Add to Claude Desktop$' AXButton
see '^Remove from Claude Desktop$' 15 AXButton || die "Claude Desktop was not added"
ax press "$(pid)" '^Close Settings$' AXButton
entry=$(jq -c .mcpServers.mdoc "$claude/claude_desktop_config.json")
connector=$(jq -r .command <<<"$entry")
refused='No Project is shared with AI apps. Ask the user to share one in mdoc.'
note='Note: names and other identifying details in this document were replaced with aliases such as PERSON_1. Keep every alias exactly as written, with the same capitals, underscore and number. Do not invent new aliases or guess the real values; they are restored locally after your reply.'
jq -e --arg shim "$app/Contents/MacOS/mdoc-mcp" '. == {command: $shim, args: []}' <<<"$entry" >/dev/null ||
  die "Claude Desktop's entry is not the installed shim alone: $entry"

# AI apps read a shared Project's documents, never Unfiled. Its name is
# replaced there: with no model, a move leaves nothing Ready.
printf '%s\n\n%s' "$shared_heading" "$name" >"$documents/$shared.md"
launch -a "$app" "$documents/$shared.md"
wait_document "$shared" "opened through the OS"
see "^$shared — mdoc\$" 15 AXWindow || die "\"$shared\" did not open"
ax menu "$(pid)" Project "Move to New Project" || die "no Move to New Project"
see '^Undo$' 15 AXButton || die "\"$shared\" did not move to a new Project"
# The new Project's name field.
ax front "$(pid)" || die "mdoc is not in front"
ax key 53
# The last line, back from the text's end.
propose_name "$shared_heading"$'\n\n'"$name" 123 cmd,shift
ax press "$(pid)" '^Apply 1$' AXButton
assert_text "$shared_heading"$'\n\nPERSON_1' "after replacing in a Project"
save_evidence connector-project
quit_mdoc

# The shim starts mdoc. Nothing is shared, so it reads nothing.
answer=$(call_connector list_documents)
assert_said "$answer" true "$refused" "list_documents, nothing shared"
poll 60 has_window || die "the connector started no mdoc"
assert_installed
[[ $(ps -o args= -p "$(pid)") == *--mdoc-connector-launch* ]] || die "the connector started mdoc as: $(ps -o args= -p "$(pid)")"
answer=$(call_connector get_document '{"doc_id": "any"}')
assert_said "$answer" true "$refused" "get_document, nothing shared"
see '^mdoc test client asked for documents$' 15 || die "no share prompt"
save_evidence connector-share
ax press "$(pid)" '^Share$' AXButton '^mdoc test client asked for documents$' || die "no Share in the prompt"
see '^Stop sharing$' 15 AXButton || die "the Project was not shared"

# Aliases only.
listed=$(call_connector list_documents)
doc_id=$(jq -er --arg label "${shared_heading#\# }" '
  select(.isError == false) | .text | fromjson | .documents[0].doc_id as $id
  | select(. == {documents: [{doc_id: $id, label: $label, chars: 24, words: 4, state: "ready"}]}) | $id' <<<"$listed") ||
  die "list_documents listed: $listed"
read_call=$(jq -cn --arg id "$doc_id" '{doc_id: $id}')
answer=$(call_connector get_document "$read_call")
assert_said "$answer" false "$note"$'\n\n---\n\n'"$shared_heading"$'\n\nPERSON_1' get_document
reply=$(jq -cn --arg id "$doc_id" '{kind: "reply", markdown: "PERSON_1 signs on Monday.", read: [$id]}')
answer=$(call_connector deliver_reply "$reply")
assert_said "$answer" false 'Delivered to mdoc as a reply. mdoc restored 1 value.' deliver_reply

# mdoc shows the reply with the name back.
see '^1 new from AI apps, open the newest$' 15 || die "no badge for the reply"
ax press "$(pid)" '^1 new from AI apps, open the newest$'
see '^Copy reply$' 15 AXButton || die "no Reply page"
save_evidence connector-reply
reply_copied() {
  printf 'mdoc check: nothing copied' | pbcopy
  ax press "$(pid)" '^Copy reply$' AXButton && sleep 1 &&
    [ "$(LANG=en_US.UTF-8 pbpaste)" = "$name signs on Monday." ]
}
poll 20 reply_copied || die "the reply's name was not restored: $(pbpaste | head -c 200)"
# Not shared any more, the same read is refused.
ax press "$(pid)" '^Stop sharing$' AXButton
sharing_stopped() { ! see '^Stop sharing$' 0 AXButton; }
poll 15 sharing_stopped || die "Stop sharing is still there"
answer=$(call_connector get_document "$read_call")
assert_said "$answer" true "$refused" "get_document, sharing stopped"
quit_mdoc
assert_old_profile "after the connector"
! ls "$HOME"/Library/Logs/DiagnosticReports/mdoc* >/dev/null 2>&1 || die "mdoc left a crash report"
echo "PASS: the installed app, mdoc $version"

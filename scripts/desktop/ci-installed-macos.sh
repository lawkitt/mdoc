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
earlier=$RUNNER_TEMP/mdoc-earlier-profile
mount=$RUNNER_TEMP/mdoc-mount
second='Opened from Finder'
# The app's own sample (workspace/sample.rs), fictional too. Its PERSON_1 is
# $sample_name.
sample_heading='# Settlement agreement'
sample_name='Ms Maya Bennett'
never=()
for sent in "$name" 'Maya Bennett' 'Daniel Bennett' 'Priya Shah' 'Harrow' 'Larch Road'; do never+=(--never "$sent"); done
claude="$HOME/Library/Application Support/Claude"
claude_made=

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

# One call by a test MCP client, through the shim Settings gave the AI app;
# the client fails on any word of the name in any answer.
call_connector() { # tool [arguments]
  within 150 python3 scripts/desktop/connector-client.py --shim "$connector" "${never[@]}" \
    --transcript "$evidence/connector.txt" "$@" || die "the test MCP client failed in $1"
}
# The whole answer: a document's text beside a refusal must not pass.
assert_said() { # answer is-error text call
  jq -e --argjson error "$2" --arg text "$3" '. == {text: $text, isError: $error}' <<<"$1" >/dev/null ||
    die "$4 answered: $1"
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
assert_signed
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
  step "another build's key: no dialog before Continue"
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
  start_first_run
fi

see '^Continue$' 30 AXButton || die "no first-run page at the first launch"
sleep 3
save_evidence first-launch
assert_nothing_asked "at the first launch"
finish_first_run
save_evidence home
assert_nothing_asked "after the first-run pages"
# The keyboard shortcuts are a dialog, so they prove that asked sees one.
ax menu "$(pid)" Help "Keyboard Shortcuts"
rc=0
dialog_seen() {
  draw
  rc=0
  ax asked "$(pid)" >/dev/null || rc=$?
  [ $rc = 1 ]
}
poll 15 dialog_seen || die "an open dialog went unseen ($rc)"
ax front "$(pid)" && ax key 53
open_settings "About mdoc" About
save_evidence about
# Vision may read punctuation its own way.
plain() { tr -cd '[:alnum:]\n'; }
about_version() {
  draw
  ax ocr "$RUNNER_TEMP/mdoc-frame.png" 2>/dev/null | plain | grep -qx "$(plain <<<"Version $version $label")"
}
poll 30 about_version || die "About does not show version $version · $label"
close_settings

step "a first document asks nothing"
mkdir -p "$documents"
printf %s "$name" >"$documents/$title.md"
launch -a "$app" "$documents/$title.md"
wait_document "$title" "opened through the OS"
has_key() { [ -n "$(key_dates)" ]; }
poll 30 has_key || die "no Vault key where this build keeps it"
[ -z "$with_profile" ] || [ -z "$(login_item case-key)" ] || die "the key is in the login keychain too"
[ -d "$vault" ] || die "the first run made no Vault"
sleep 2
assert_nothing_asked "with the first document"
first_key=$(key_dates)
echo "$first_key" | tee "$evidence/key.txt"

propose_name
save_evidence first-document
# Replacing it is the last edit: the quit event follows at once.
ax press "$(pid)" '^Replace 1 name$' AXButton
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
open_settings "Settings…" Vault
private=1
ax press "$(pid)" '^Show recovery key$' AXButton || die "no Show recovery key"
see '^QR code of the recovery key$' 15 || die "no recovery key shown"
within 20 screencapture -x -o -l "$(ax windows "$(pid)" | awk -F'\t' '$3 == 0 { print $1; exit }')" "$RUNNER_TEMP/mdoc-qr.png"
# The key is the one line of its form.
codes=$(ax qr "$RUNNER_TEMP/mdoc-qr.png" 2>/dev/null || true)
rm "$RUNNER_TEMP/mdoc-qr.png"
close_settings
private=
recovery_key=$(grep -xE '([A-Z2-7]{4} ){12}[A-Z2-7]{4}' <<<"$codes") ||
  die "the QR code is not a recovery key (read $(wc -c <<<"$codes" | tr -d ' ') characters)"
quit_mdoc

step "an old profile: its saved cases and key stay as they were"
mv "$profile" "$earlier"
mkdir -p "$profile/cases/archive/2025"
echo "An earlier build's sealed lists (stand-in)." >"$profile/cases/user.lists"
echo "Kept by an earlier build." >"$profile/cases/archive/2025/notes.txt"
echo '{"files":[{"path":"/old/Lease.md","opened":1735776000,"pseudonymized":true}]}' >"$profile/recents.json"
find "$profile/recents.json" "$profile/cases" -exec touch -t 202501020000 {} +
before=$(old_profile)
cp 'docs/product-media/Settlement agreement.docx' "$documents/$second.docx"
# A file opened through the OS starts mdoc. This profile never saw the
# first-run pages, so they show, and the file waits for their end.
start_first_run -a "$app" "$documents/$second.docx"
finish_first_run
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
  cp -R "$earlier/vault-2" "$vault"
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
open_settings "Settings…" "AI connector"
ax press "$(pid)" '^AI connector \(preview\)$' || die "no switch for the AI connector"
see '^Add to Claude Desktop$' 15 AXButton || die "no Add to Claude Desktop"
ax press "$(pid)" '^Add to Claude Desktop$' AXButton
see '^Cancel$' 15 AXButton || die "no consent card"
save_evidence connector-consent
[ -z "$(ls -A "$claude")" ] || die "Claude Desktop was changed before the consent card was answered"
ax press "$(pid)" '^Add to Claude Desktop$' AXButton
see '^Remove from Claude Desktop$' 15 AXButton || die "Claude Desktop was not added"
close_settings
entry=$(jq -c .mcpServers.mdoc "$claude/claude_desktop_config.json")
connector=$(jq -r .command <<<"$entry")
refused='No Project is shared with AI apps. Ask the user to share one in mdoc.'
jq -e --arg shim "$app/Contents/MacOS/mdoc-mcp" '. == {command: $shim, args: []}' <<<"$entry" >/dev/null ||
  die "Claude Desktop's entry is not the installed shim alone: $entry"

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
# The sidebar's control names the Project too.
see '^Stop sharing\b' 15 AXButton || die "the Project was not shared"

# With no model only the sample is Ready: a name marked by hand counts as no
# review (#1821). Aliases only: the client fails on any word of a name.
listed=$(call_connector list_documents)
doc_id=$(jq -er --arg label "${sample_heading#\# }" '
  select(.isError == false) | .text | fromjson | .documents[0].doc_id as $id
  | select(.documents | map({label, state}) == [{label: $label, state: "ready"}]) | $id' <<<"$listed") ||
  die "list_documents listed: $listed"
read_call=$(jq -cn --arg id "$doc_id" '{doc_id: $id}')
answer=$(call_connector get_document "$read_call")
jq -e --arg heading "$sample_heading" '.isError == false and (.text | startswith("Note: names")
  and contains("\n---\n\n" + $heading + "\n") and test("\\bPERSON_1\\b"))' <<<"$answer" >/dev/null ||
  die "get_document answered: $answer"
reply=$(jq -cn --arg id "$doc_id" '{kind: "reply", markdown: "PERSON_1 signs on Monday.", read: [$id]}')
answer=$(call_connector deliver_reply "$reply")
assert_said "$answer" false 'Delivered to mdoc as a reply. mdoc restored 1 value.' deliver_reply

# mdoc shows the reply with the name back.
see '\b1 new from AI apps, open the newest$' 15 || die "no badge for the reply"
ax press "$(pid)" '\b1 new from AI apps, open the newest$'
see '^Copy reply$' 15 AXButton || die "no Reply page"
save_evidence connector-reply
reply_copied() {
  printf 'mdoc check: nothing copied' | pbcopy
  ax press "$(pid)" '^Copy reply$' AXButton && sleep 1 &&
    [ "$(LANG=en_US.UTF-8 pbpaste)" = "$sample_name signs on Monday." ]
}
poll 20 reply_copied || die "the reply's name was not restored: $(pbpaste | head -c 200)"
# Not shared any more, the same read is refused.
ax press "$(pid)" '^Stop sharing\b' AXButton
sharing_stopped() { ! see '^Stop sharing\b' 0 AXButton; }
poll 15 sharing_stopped || die "Stop sharing is still there"
answer=$(call_connector get_document "$read_call")
assert_said "$answer" true "$refused" "get_document, sharing stopped"
quit_mdoc
assert_old_profile "after the connector"
! ls "$HOME"/Library/Logs/DiagnosticReports/mdoc* >/dev/null 2>&1 || die "mdoc left a crash report"
echo "PASS: the installed app, mdoc $version"

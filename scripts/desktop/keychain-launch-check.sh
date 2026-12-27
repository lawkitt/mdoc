#!/usr/bin/env bash
# Usage: scripts/desktop/keychain-launch-check.sh <path/to/mdoc.app>
# Release check: launching mdoc never shows the macOS Keychain password
# dialog, nor mdoc's own explainer, even when a Vault key exists that this
# build cannot read silently. Runs on a hosted runner only, on a fresh
# profile; what it can't read is a failure.
#
# It seeds a login-keychain Vault key with `security add-generic-password`,
# whose access list trusts only /usr/bin/security, exactly like a key made by
# another build. Then it launches the app. Expected: the first-run page, which
# says that macOS may ask, and no dialog until its Continue. The key keeps the
# names an earlier build gave it for saved cases (`case-key`, `cases`).
# First it makes macOS ask for another item, to prove it can see the dialog.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"
# shellcheck source=installed-macos-lib.sh
source scripts/desktop/installed-macos-lib.sh

app=${1:?usage: scripts/desktop/keychain-launch-check.sh <path/to/mdoc.app>}
[ -d "$app" ] || die "$app not found"
[ -z "$(pid)" ] || die "mdoc is already running"
[ -z "$(login_item case-key)" ] || die "a Vault key already exists"
[ ! -e "$profile" ] || die "$profile already exists"

control=mdoc-dialog-control
cleanup() {
  pkill -x mdoc || true
  sudo pkill -x SecurityAgent || true
  security delete-generic-password -s "$control" >/dev/null 2>&1 || true
  security delete-generic-password -s "$service" -a case-key >/dev/null 2>&1 || true
  rm -rf "$profile"
}
trap 'rc=$?; [ $rc = 0 ] || save_evidence keychain-failure; cleanup' EXIT

security add-generic-password -s "$control" -a control -w control -T ""
within 60 security find-generic-password -s "$control" -w >/dev/null 2>&1 &
reader=$!
keychain_dialog() { prompt_up SecurityAgent; }
poll 20 keychain_dialog || die "a Keychain dialog was up and this check did not see it"
save_evidence keychain-control
no_dialog() { ! keychain_dialog; }
# Escape denies it; its process is another user's.
deny() {
  ax key 53
  if ! poll 5 no_dialog; then
    sudo pkill -x SecurityAgent || true
    poll 20 no_dialog || die "the $1 dialog stayed up"
  fi
}
deny control
wait "$reader" || true

security add-generic-password -s "$service" -a case-key -X "$(openssl rand -hex 32)"
mkdir -p "$profile/cases"
launch "$app"
poll 60 has_window || die "mdoc showed no window"
# The dialog may come late: watch the whole time.
for _ in $(seq 15); do
  sleep 1
  if prompt_up; then die "the launch showed a system dialog"; fi
done
see '^Continue$' 30 AXButton || die "no first-run page"
save_evidence keychain-first-run
assert_nothing_asked "a launch with another build's key"
# Reading the key holds mdoc until the dialog is answered: only the dialog
# says whether the press worked.
ax press "$(pid)" '^Continue$' AXButton || true
poll 20 keychain_dialog || die "Continue did not ask for the key"
deny "key's"
echo "PASS: no Keychain dialog at launch, only after Continue"

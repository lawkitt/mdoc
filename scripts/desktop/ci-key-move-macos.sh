#!/usr/bin/env bash
# Usage: MDOC_VERSION=<version> scripts/desktop/ci-key-move-macos.sh <earlier.dmg> [--unreadable-key]
# An update from a published build without a provisioning profile, which keeps
# the Vault key in the login keychain, to the signed .dmg in dist/ (#1511):
# the document opens, nothing is asked, and the key is where this build keeps
# it. With a profile it has moved to the data protection keychain and the
# login keychain's item is gone; without one it is unchanged. Hosted runners
# only; the evidence is in installed-macos-evidence/.
#   --unreadable-key  the broken twin: the key is replaced by one this build
#                     can't read silently, so the documents stay locked and
#                     the run must fail there. It moves nothing, so the real
#                     run may follow; after that only mdoc can remove the key.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"
# shellcheck source=installed-macos-lib.sh
source scripts/desktop/installed-macos-lib.sh

earlier=${1:?usage: scripts/desktop/ci-key-move-macos.sh <earlier.dmg> [--unreadable-key]}
unreadable_key=
evidence=$evidence/key-move
case "${2:-}" in
  "") ;;
  --unreadable-key) unreadable_key=1 evidence=$evidence-unreadable ;;
  *) die "usage: scripts/desktop/ci-key-move-macos.sh <earlier.dmg> [--unreadable-key]" ;;
esac
mkdir -p "$evidence"
exec > >(tee "$evidence/check.log") 2>&1

version=${MDOC_VERSION:?the version being released, with or without "v"}
version=${version#v}
dmg=dist/mdoc_${version}_arm64.dmg
mount=$RUNNER_TEMP/mdoc-mount
[ -f "$earlier" ] || die "$earlier not found"
[ -f "$dmg" ] || die "$dmg not found"
[ ! -e "$app" ] || die "$app already exists"
[ ! -e "$profile" ] || die "fresh runner profile required: $profile already exists"
[ -z "$(login_item case-key)" ] || die "a Vault key already exists"
[ -z "$(pid)" ] || die "mdoc is already running"
held=$(protected_key) || die "the data protection keychain is unreadable"
[ -z "$held" ] || die "a Vault key is already in the data protection keychain"

finish() {
  local rc=$?
  trap - EXIT
  set +e
  [ $rc = 0 ] || save_evidence failure
  # Forced termination is cleanup only; it can never make the check pass.
  # The real run follows the twin, so mdoc must be gone before its profile is.
  pkill -x mdoc
  gone() { [ -z "$(pid)" ]; }
  poll 10 gone || { pkill -9 -x mdoc && poll 10 gone; }
  hdiutil detach -quiet -force "$mount" 2>/dev/null
  rm -rf "$app" "$profile" "$documents" "$RUNNER_TEMP/mdoc-frame.png"
  security delete-generic-password -s "$service" -a case-key >/dev/null 2>&1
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

install() { # dmg
  rm -rf "$app"
  mkdir -p "$mount"
  hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$1" >/dev/null
  ditto "$mount/mdoc.app" "$app"
  hdiutil detach -quiet "$mount"
  assert_signed
}

step "the earlier build keeps its key in the login keychain"
install "$earlier"
[ ! -f "$app/Contents/embedded.provisionprofile" ] || die "the earlier build has a provisioning profile"
start
mkdir -p "$documents"
printf %s "$name" >"$documents/$title.md"
launch -a "$app" "$documents/$title.md"
wait_document "$title" "in the earlier build"
propose_name "$name"
ax press "$(pid)" '^Apply 1$' AXButton
assert_text PERSON_1 "in the earlier build"
save_evidence earlier
quit_mdoc
earlier_key=$(login_item case-key)
[ -n "$earlier_key" ] || die "the earlier build left no login keychain key"
echo "$earlier_key" | tee "$evidence/earlier-key.txt"

if [ -n "$unreadable_key" ]; then
  # As keychain-launch-check.sh seeds another build's key.
  security delete-generic-password -s "$service" -a case-key >/dev/null
  security add-generic-password -s "$service" -a case-key -X "$(openssl rand -hex 32)"
fi

step "the update"
install "$dmg"
[ "$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist")" = "$version" ] || die "Info.plist is not version $version"
with_profile=
[ ! -f "$app/Contents/embedded.provisionprofile" ] || with_profile=1
echo "mdoc $version, $([ -n "$with_profile" ] && echo with || echo without) a provisioning profile"

assert_opens() { # when
  see "^($title|Unlock…|Recovery key)\$" 60 || die "no documents $1"
  if see '^Unlock…$' 0 AXButton; then die "the documents are locked $1"; fi
  if see '^Recovery key$' 0 AXTextField; then die "the recovery key is asked for $1"; fi
  assert_names_back "$1"
  assert_nothing_asked "$1"
}
assert_key() { # when
  local held left
  held=$(protected_key) || die "the data protection keychain is unreadable $1"
  left=$(login_item case-key)
  printf '%s\ndata protection keychain:\n%s\nlogin keychain:\n%s\n' "$1" "$held" "$left" >>"$evidence/key.txt"
  if [ -z "$with_profile" ]; then
    [ -z "$held" ] || die "the key is in the data protection keychain $1"
    [ "$left" = "$earlier_key" ] || die "the login keychain's key changed $1"
    return
  fi
  [ -n "$held" ] || die "no key in the data protection keychain $1"
  [ "$(wc -l <<<"$held" | tr -d ' ')" = 1 ] || die "more than one key in the data protection keychain $1"
  [ -z "$left" ] || die "the moved key is still in the login keychain $1"
}

start
assert_opens "after the update"
save_evidence updated
quit_mdoc
assert_key "after the update"
moved_key=$(key_dates)

# The key in the data protection keychain is the Vault's own: nothing else
# is left to open it.
step "relaunch"
start
assert_opens "after a relaunch"
save_evidence relaunch
quit_mdoc
assert_key "after a relaunch"
[ "$(key_dates)" = "$moved_key" ] || die "the key changed over a relaunch"
echo "PASS: the Vault key over an update to mdoc $version"

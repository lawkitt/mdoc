#!/usr/bin/env bash
# Usage: scripts/release/test-update-check.sh
# scripts/release/update-check.sh's pick and report, and run's not-run cases,
# against a fake gh and curl: no network, and mdoc never starts. A real update
# needs a hosted Mac and a published release. Bash 3.2 compatible.
# Checks given to eval expand when they run.
# shellcheck disable=SC2016
source "$(dirname "$0")/../lib.sh"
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

release() { # tag draft asset
  printf '{"tag_name":"%s","draft":%s,"assets":[{"name":"SHA256SUMS"},{"name":"%s"}]}' "$1" "$2" "$3"
}
desktop() { release "$1" "${2:-false}" "mdoc_${1#v}_arm64.dmg"; }

mkdir -p "$tmp/bin"
# Two pages, in GitHub's order: by creation, not by version.
page() {
  local IFS=,
  printf '[%s]\n' "$*"
}
{
  page "$(desktop v0.3.1)" "$(desktop v0.5.0 true)" "$(desktop v0.4.0)" \
    "$(desktop v0.4.0-rc.9)" \
    "$(release deps-onnxruntime-ios-1.27.0 false pod.zip)" \
    "$(release android-v0.4.5 false mdoc.apk)" \
    "$(release v0.3.9 false mdoc_0.3.9_x64-setup.exe)"
  page "$(desktop v0.4.0-rc.10)" "$(desktop v0.4.0-beta.11)" \
    "$(desktop v0.3.0)" "$(desktop v0.3.0-rc.1)"
} >"$tmp/releases"
cat >"$tmp/bin/gh" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >>"$tmp/gh.log"
case "\$1 \$2" in
  "api "*) cat "$tmp/releases" ;;
  "release download")
    [ -f "$tmp/dmg" ] || exit 1
    while [ "\$1" != --dir ]; do shift; done
    : >"\$2/mdoc_0.4.0-rc.9_arm64.dmg"
    ;;
  "issue list") [ ! -s "$tmp/open" ] || cat "$tmp/open" ;;
  "issue create") echo 42 >"$tmp/open" ;;
esac
EOF
cat >"$tmp/bin/curl" <<EOF
#!/usr/bin/env bash
printf '{"resources":{"core":{"remaining":%s,"reset":%s}}}' \$(cat "$tmp/left")
EOF
chmod +x "$tmp/bin/gh" "$tmp/bin/curl"
export PATH="$tmp/bin:$PATH" RUN_URL=https://run GH_REPO=o/r

sut() { bash scripts/release/update-check.sh "$@"; }
picked() { # to expected
  [ "$(sut pick "$1" 2>/dev/null | tr '\n' ' ')" = "skip=false from=$2 to=$1 " ]
}
check "a stable release is updated from its last RC, on a later page, and the last stable" picked v0.4.0 "v0.4.0-rc.10 v0.3.1"
check "an RC from the one before, in number order" picked v0.4.0-rc.11 v0.4.0-rc.10
check "a first RC skips stable builds, drafts and other releases" picked v0.5.0-rc.1 v0.4.0-rc.10
check "a first RC can follow a beta" picked v0.4.0-rc.1 v0.4.0-beta.11
check "a patch from the stable before it" picked v0.4.1 v0.4.0
check "a release with no .dmg is passed over" picked v0.3.10 v0.3.1
check "nothing older is an error" eval '! sut pick v0.1.0 >/dev/null 2>&1'
for tag in ios-v0.4.0-rc.1 android-v0.4.5 deps-onnxruntime-ios-1.27.0; do
  check "$tag is skipped" eval '[ "$(sut pick "$tag" 2>/dev/null)" = skip=true ]'
done
check "a from tag given by hand is kept" eval '[[ $(sut pick v0.4.0 v0.3.0) == *from=v0.3.0* ]]'
check "a malformed from tag is an error" eval '! sut pick v0.4.0 "v0.3.0;x" >/dev/null 2>&1'
check "run refuses a machine that is not a hosted runner" eval \
  '[[ $(RUNNER_ENVIRONMENT= sut run v0.4.0 v0.3.0 2>&1) == *"hosted runners only"* ]]'

# The fake .dmg is an empty file, so smoke-update.sh fails before any app.
ran() { # to: run's error, or "ran"
  : >"$tmp/output"
  RUNNER_ENVIRONMENT=github-hosted UPDATE_CHECK_WAIT=0 GITHUB_OUTPUT=$tmp/output \
    sut run "$1" v0.4.0-rc.9 2>&1 | tail -1 || true
}
notrun() { grep -qx notrun=true "$tmp/output"; }
echo "50 0" >"$tmp/left"
check "no download is not run" eval '[[ $(ran v0.4.0) == *"not run: could not download"* ]] && notrun'
: >"$tmp/dmg"
check "a failed update is a failure" eval '[[ $(ran v0.4.0) == *"v0.4.0-rc.9 did not update to v0.4.0" ]] && ! notrun'
check "a newer release is not run" eval '[[ $(ran v0.4.0-rc.10) == *"not run: a release newer"* ]] && notrun'
echo "0 9999999999" >"$tmp/left"
check "a rate limit that resets too late is not run" eval '[[ $(ran v0.4.0) == *"not run: GitHub rate-limits"* ]] && notrun'
: >"$tmp/left"
check "an unreachable GitHub is not run" eval '[[ $(ran v0.4.0) == *"not run: GitHub is unreachable"* ]] && notrun'

calls() { grep -c "^issue $1" "$tmp/gh.log"; }
: >"$tmp/gh.log"
: >"$tmp/open"
check "a dry run prints the bug" eval '[[ $(DRY_RUN=true sut report v0.4.0 v0.3.0) == *"In-app update to v0.4.0 fails"* ]]'
check "and writes nothing" [ ! -s "$tmp/gh.log" ]
sut report v0.4.0-rc.10 v0.4.0-rc.9
check "a failure opens a bug" eval '[ "$(calls create)" = 1 ] && grep -q -- "--label bug" "$tmp/gh.log"'
check "which on an RC blocks the stable tag" grep -q "blocks the stable tag" "$tmp/gh.log"
check "and links the run" grep -q "https://run" "$tmp/gh.log"
: >"$tmp/gh.log"
sut report v0.4.0-rc.10 v0.4.0-rc.9
check "the next failure comments on it" eval '[ "$(calls comment)" = 1 ] && [ "$(calls create)" = 0 ]'
check "a stable release's bug blocks no tag" eval '[[ $(DRY_RUN=true sut report v0.4.0 v0.3.0) != *"blocks the stable"* ]]'
check "bad arguments are an error" eval '! sut pick >/dev/null 2>&1'

[ "$failures" = 0 ] || die "$failures check(s) failed"

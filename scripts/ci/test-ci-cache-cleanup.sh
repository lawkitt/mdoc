#!/usr/bin/env bash
# Usage: scripts/ci/test-ci-cache-cleanup.sh
# Runs scripts/ci/ci-cache-cleanup.sh against a fake gh; deletes nothing real.
source "$(dirname "$0")/../lib.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GH_LOG="$tmp/gh.log" GH_ENTRIES="$tmp/entries" GH_CORE="$tmp/core" GH_GONE="$tmp/gone" GH_LEFT="$tmp/left"
: >"$GH_GONE"
: >"$GH_LEFT"
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'FAKE'
#!/usr/bin/env bash
set -eu
case "$*" in
  'cache list --ref refs/heads/main --key v0-rust- --sort created_at --order desc --limit 100 --json id,key --jq '*)
    cat "$GH_ENTRIES" ;;
  'cache list --ref refs/heads/main --key ios-core- --sort created_at --order desc --limit 100 --json id,key --jq '*)
    cat "$GH_CORE" ;;
  'cache list --ref refs/heads/main --key '*) cat "$GH_LEFT" ;;
  'cache delete '*)
    if grep -qx "$3" "$GH_GONE"; then echo "Could not find a cache matching $3" >&2 && exit 1; fi
    echo "$3" >>"$GH_LOG" ;;
  *) echo "unexpected gh $*" >&2 && exit 90 ;;
esac
FAKE
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# Newest first, as gh lists them: every older entry of the same job and OS
# goes, whether its lock hash or its env hash differs; other jobs stay.
cat >"$GH_ENTRIES" <<'LIST'
6 v0-rust-test-Darwin-arm64-de33f1f6-57c00e6c
5 v0-rust-test-Windows_NT-x64-c34c4943-d4d77f7a
4 v0-rust-test-Darwin-arm64-14cbc3c1-57c00e6c
3 v0-rust-test-Darwin-arm64-de33f1f6-ce98b0bd
2 v0-rust-test-Windows_NT-x64-c34c4943-6c34bede
1 v0-rust-test-Darwin-arm64-14cbc3c1-796622c3
0 v0-rust-clippy-Darwin-arm64-14cbc3c1-ce98b0bd
LIST
# The built iOS core: the newest key of each Xcode stays (ADR 0124's two
# pins); every older one of that Xcode goes, a new cache version's included.
cat >"$GH_CORE" <<'LIST'
12 ios-core-xcode27.2-v2-77aa
11 ios-core-xcode26.2-v2-5f0c
10 ios-core-xcode26.2-v1-a7d1
9 ios-core-xcode27.2-v2-03be
8 ios-core-xcode26.2-v2-03be
LIST
: >"$GH_LOG"
scripts/ci/ci-cache-cleanup.sh >"$tmp/out" || fail "cleanup exited non-zero"
[ "$(cat "$GH_LOG")" = $'4\n3\n2\n1\n10\n9\n8' ] || fail "deleted: $(tr '\n' ' ' <"$GH_LOG")"
grep -qx 'deleted 7 older cache generation(s)' "$tmp/out" || fail "summary: $(cat "$tmp/out")"

# ci.yml's and main-caches-desktop.yml's cleanups run after one push: a
# cache the other deleted first is passed over; one that is still listed
# fails the cleanup.
printf '3\n9\n' >"$GH_GONE"
: >"$GH_LOG"
scripts/ci/ci-cache-cleanup.sh >"$tmp/out" 2>/dev/null || fail "a cache deleted by the other run failed the cleanup"
[ "$(cat "$GH_LOG")" = $'4\n2\n1\n10\n8' ] || fail "deleted beside the other run: $(tr '\n' ' ' <"$GH_LOG")"
grep -qx 'deleted 5 older cache generation(s)' "$tmp/out" || fail "summary: $(cat "$tmp/out")"
echo 3 v0-rust-test-Darwin-arm64-de33f1f6-ce98b0bd >"$GH_LEFT"
if scripts/ci/ci-cache-cleanup.sh >"$tmp/out" 2>&1; then fail "a failed delete ignored"; fi
: >"$GH_GONE"
: >"$GH_LEFT"

# No caches, or one generation per key: nothing to delete.
: >"$GH_ENTRIES"
: >"$GH_CORE"
: >"$GH_LOG"
scripts/ci/ci-cache-cleanup.sh >"$tmp/out" || fail "empty list exited non-zero"
[ ! -s "$GH_LOG" ] || fail "deleted from an empty list"
echo 6 v0-rust-test-Darwin-arm64-de33f1f6-57c00e6c >"$GH_ENTRIES"
scripts/ci/ci-cache-cleanup.sh >"$tmp/out" || fail "single entry exited non-zero"
[ ! -s "$GH_LOG" ] || fail "deleted the only generation"
echo 9 ios-core-v1-a7d1 >"$GH_CORE"
scripts/ci/ci-cache-cleanup.sh >"$tmp/out" || fail "single core entry exited non-zero"
[ ! -s "$GH_LOG" ] || fail "deleted the only core generation"

# A failed listing, of either prefix, fails the cleanup instead of deleting
# nothing quietly.
rm "$GH_CORE"
if scripts/ci/ci-cache-cleanup.sh >"$tmp/out" 2>&1; then fail "core listing failure ignored"; fi
[ ! -s "$GH_LOG" ] || fail "deleted after a core listing failure"
echo 9 ios-core-v1-a7d1 >"$GH_CORE"
rm "$GH_ENTRIES"
if scripts/ci/ci-cache-cleanup.sh >"$tmp/out" 2>&1; then fail "listing failure ignored"; fi
[ ! -s "$GH_LOG" ] || fail "deleted after a listing failure"
echo "ci-cache-cleanup tests passed"

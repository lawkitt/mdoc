#!/usr/bin/env bash
# Usage: scripts/ci/ci-cache-cleanup.sh
# Run by ci.yml and main-caches-desktop.yml on main after the jobs that
# save cargo caches:
# keeps the newest cache of each job and deletes its older generations.
# Swatinem/rust-cache keys are `v0-rust-<job>-<os>-<arch>-<env hash>-<lock
# hash>`; a generation differs in its lock hash (Cargo files) or env hash
# (toolchain, CARGO* variables, the runner image's installed Rust versions).
# While a new runner image rolls out, two env hashes alternate and a run on
# the other image restores nothing; main runs have no time target, and the
# alternative is a second full cache set for every toolchain change, over
# the 10 GB repository limit. The built iOS core's keys
# (scripts/ios/ios-core-cache.sh) are `ios-core-xcode<version>-<cache
# version>-<input hash>`, one job per Xcode: main keeps the newest core of
# each pin (ADR 0124), the queue's from main-caches.yml and the archive's
# from the nightly. Needs GH_TOKEN with actions: write and GH_REPO.
source "$(dirname "$0")/../lib.sh"

# list <key prefix>: main's caches under it, newest first.
list() {
  gh cache list --ref refs/heads/main --key "$1" --sort created_at \
    --order desc --limit 100 --json id,key --jq '.[] | "\(.id) \(.key)"'
}
rust=$(list v0-rust-)
core=$(list ios-core-)
entries=$(printf '%s\n%s\n' "$rust" "$core")
# Newest first, so every entry after the first of its job's key is older.
older=$(awk 'NF {
  job = $2
  sub(/-[^-]*-[^-]*$/, "", job)
  if (job in newest) print $1, $2, newest[job]
  else newest[job] = $2
}' <<<"$entries")

deleted=0
while read -r id key newer; do
  [ -n "$id" ] || continue
  echo "deleting $key (newer: $newer)"
  if ! gh cache delete "$id"; then
    # ci.yml and main-caches-desktop.yml both clean up after one push: the
    # other run deleted it first, unless it is still listed.
    left=$(list "$key")
    ! grep -q "^$id " <<<"$left" || die "could not delete $key"
    continue
  fi
  deleted=$((deleted + 1))
done <<<"$older"
echo "deleted $deleted older cache generation(s)"

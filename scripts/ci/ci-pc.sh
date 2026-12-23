#!/usr/bin/env bash
# Usage on the Mac: scripts/ci/ci-pc.sh lint | check-bin | rust | scripts
# Run only an explicitly pushed, trusted HEAD. No file sync or status writes.
source "$(dirname "$0")/../lib.sh"
[ "$#" = 1 ] || die "choose lint, check-bin, rust or scripts"
case "$1" in
  lint | check-bin | rust | scripts) ;;
  *) die "unknown PC check: $1" ;;
esac
branch=$(git symbolic-ref --short HEAD) || die "use a pushed branch"
[[ $branch = mac/* || $branch = main ]] || die "use a trusted mac/ branch or main"
[ -z "$(git status --porcelain)" ] || die "commit your changes before testing HEAD"
sha=$(git rev-parse HEAD)
echo "Windows $1 on $branch at $sha"
# The PC owns one warm checkout per repository, separate from builders and
# queue workers. Refuse an active build or any local edits. No implicit push.
# shellcheck disable=SC2016 # Expanded by Git Bash on the PC.
fleet run --timeout 3600 windows -- 'C:\Program Files\Git\bin\bash.exe' -c '
  set -euo pipefail
  base=/e/Developer/lawkitt/mdoc
  dir=/e/t3/worktrees/mdoc/pc-checks
  mkdir -p "${dir%/*}"
  mkdir "$dir.lock" || { echo "PC checks busy" >&2; exit 1; }
  trap "rmdir \"$dir.lock\"" EXIT
  need=40
  if [ -d "$dir/target/debug/deps" ]; then need=15; fi
  free=$(df -Pk "$base" | awk "NR == 2 {print int(\$4 / 1048576)}")
  [ "$free" -ge "$need" ] || { echo "E: $free GiB free, need $need" >&2; exit 1; }
  if grep -Eq "^running: [a-f0-9]{7}" /e/ci/out/queue-windows/status.txt; then
    echo "Windows CI busy, try after the queue job" >&2
    exit 1
  fi
  git -C "$base" fetch --quiet --no-tags --no-write-fetch-head origin "+refs/heads/$1:refs/mdoc-pc/verified"
  [ "$(git -C "$base" rev-parse refs/mdoc-pc/verified)" = "$2" ] || { echo "Push HEAD to origin first" >&2; exit 1; }
  if [ ! -e "$dir" ]; then
    git -C "$base" worktree add --quiet --detach "$dir" "$2"
  fi
  cd "$dir"
  [ -f .git ] && ! git symbolic-ref -q HEAD || exit 1
  [ "$(git rev-parse --path-format=absolute --git-common-dir)" = "$(git -C "$base" rev-parse --absolute-git-dir)" ] || exit 1
  [ -z "$(git status --porcelain)" ] || { echo "PC checkout has edits" >&2; exit 1; }
  git checkout --quiet --detach "$2"
  git log -1 --format="Windows checkout %H"
  unset CARGO_TARGET_DIR
  case "$3" in
    rust | scripts) just test-tier "$3" ;;
    *) just "$3" ;;
  esac
' pc-checks "$branch" "$sha" "$1"

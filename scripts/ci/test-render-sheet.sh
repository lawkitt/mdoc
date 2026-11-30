#!/usr/bin/env bash
# Usage: scripts/ci/test-render-sheet.sh
# scripts/ci/render-sheet.py in a scratch clone with a fake gh, whose artifact
# list and sets are files here: which set it compares with, and the sheet of
# one changed screen, none, and no set. Skipped on Windows: the script runs
# only on the sheet job's Linux runner (ci-desktop.yml), and Python there
# cannot run the fake gh. Bash 3.2 compatible.
source "$(dirname "$0")/../lib.sh"
if [ "$(platform)" = windows-x64 ]; then
  echo "skip: render-sheet.py runs only on Linux and macOS"
  exit 0
fi
script=$PWD/scripts/ci/render-sheet.py
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# png <file> <grey> [compression level]: a 2x100 picture of one grey.
png() {
  mkdir -p "$(dirname "$1")"
  python3 -I - "$@" <<'PNG'
import struct, sys, zlib

def chunk(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

grey, level = int(sys.argv[2]), int((sys.argv + ["6"])[3])
rows = zlib.compress(bytes([0, grey, grey]) * 100, level)
with open(sys.argv[1], "wb") as f:
    f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 100, 8, 0, 0, 0, 0)))
    f.write(chunk(b"IDAT", rows) + chunk(b"IEND", b""))
PNG
}

# set_of <folder>: a whole set of two screens, one with a Tab step.
set_of() {
  for theme in light dark; do
    png "$1/$theme/home.png" 10
    png "$1/$theme/shelf.png" 20
    png "$1/$theme/home/tab-001.png" 30
  done
  echo '{}' >"$1/summary.json"
}

mkdir "$tmp/bin" "$tmp/sets"
cat >"$tmp/bin/gh" <<'FAKE'
#!/usr/bin/env bash
case "$*" in
  *actions/artifacts*) cat "$FAKE/artifacts" ;;
  *actions/runs/*) cat "$FAKE/path-${2##*/}" ;;
  "run download "*) cp -R "$FAKE/sets/$3" "${!#}" ;;
  *) exit 9 ;;
esac
FAKE
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH" FAKE=$tmp GITHUB_REPOSITORY=o/r GITHUB_SERVER_URL=https://h
unset GITHUB_STEP_SUMMARY

git init -q -b main "$tmp/repo"
cd "$tmp/repo"
git config user.email x@example.com
git config user.name x
commit() {
  git commit -q --allow-empty -m "$1"
  git rev-parse HEAD
}
old=$(commit old)
near=$(commit near)
git checkout -q -b topic
head=$(commit topic)
git checkout -q main
later=$(commit later)
latest=$(commit latest)
git update-ref refs/remotes/origin/main main
git checkout -q topic

# artifact <time> <commit> <run> <branch>
artifact() { printf '%s\t%s\t%s\t%s\n' "$@" >>"$tmp/artifacts"; }
sheet() { # renders
  rm -rf "$tmp/out"
  python3 -I "$script" "$tmp/$1" "$tmp/out" >"$tmp/log" || fail "exited $?: $(cat "$tmp/log")"
}
says() { grep -qF -- "$1" "$tmp/out/sheet.md" || fail "no '$1' in: $(cat "$tmp/out/sheet.md")"; }
files() { (cd "$tmp/out" && find . -type f | sort | tr '\n' ' '); }

set_of "$tmp/new"
for run in 1 2 3 4 5; do set_of "$tmp/sets/$run"; done

# No set at all is a line, not a failure.
: >"$tmp/artifacts"
sheet new
says "Nothing compared: main has no macOS render set left"
[ "$(files)" = "./sheet.md " ] || fail "files: $(files)"

# The nearest ancestor's set, not main's newest, an older one, the commit's
# own, or another branch's.
artifact 2026-01-01 "$old" 1 gh-readonly-queue/main/pr-1-x
artifact 2026-01-02 "$near" 2 gh-readonly-queue/main/pr-2-x
artifact 2026-01-03 "$later" 3 gh-readonly-queue/main/pr-3-x
artifact 2026-01-04 "$head" 4 gh-readonly-queue/main/pr-4-x
artifact 2026-01-05 "$near" 5 topic
png "$tmp/sets/3/light/home.png" 99
sheet new
says "No screen changed: all 2 match main's set of ${near:0:8} (https://h/o/r/actions/runs/2)."
[ "$(files)" = "./sheet.md " ] || fail "files: $(files)"

# The same pixels packed differently, and a Tab step, are no change.
png "$tmp/sets/2/light/home.png" 10 0
png "$tmp/sets/2/dark/home/tab-001.png" 31
sheet new
says "No screen changed"

# One screen changed in one theme: it, before and after, in both, and no other.
png "$tmp/sets/2/dark/shelf.png" 21
sheet new
says "1 of 2 screens changed against main's set of ${near:0:8}"
says "| shelf | same | changed |"
[ "$(files)" = "./after/dark/shelf.png ./after/light/shelf.png ./before/dark/shelf.png ./before/light/shelf.png ./sheet.html ./sheet.md " ] ||
  fail "files: $(files)"
cmp -s "$tmp/out/before/dark/shelf.png" "$tmp/sets/2/dark/shelf.png" || fail "before is not main's"
cmp -s "$tmp/out/after/dark/shelf.png" "$tmp/new/dark/shelf.png" || fail "after is not this run's"
[ "$(grep -c '<img' "$tmp/out/sheet.html")" = 4 ] || fail "sheet.html: $(cat "$tmp/out/sheet.html")"

# A new screen and a removed one.
rm "$tmp/sets/2/dark/shelf.png" "$tmp/sets/2/light/shelf.png"
png "$tmp/sets/2/light/gone.png" 1
sheet new
says "| gone | removed | none |"
says "| shelf | new | new |"

# An incomplete set (a failed run's) is passed over for the next.
rm "$tmp/sets/2/summary.json"
sheet new
says "main's set of ${old:0:8} (https://h/o/r/actions/runs/1)."

# No ancestor's set left: main's newest, and the sheet says what that means.
grep "$later" "$tmp/artifacts" >"$tmp/a" && mv "$tmp/a" "$tmp/artifacts"
sheet new
says "1 of 2 screens changed against main's set of ${later:0:8}"
says "main's own changes since then show too"

# Newest by commit, not by when its run last drew it.
artifact 2026-01-01 "$latest" 4 gh-readonly-queue/main/pr-4-y
sheet new
says "No screen changed: all 2 match main's set of ${latest:0:8}"

# On main itself only the nightly's runs count.
: >"$tmp/artifacts"
artifact 2026-01-06 "$near" 1 main
echo .github/workflows/ci-desktop.yml >"$tmp/path-1"
sheet new
says "Nothing compared: main has no macOS render set left"
echo .github/workflows/nightly.yml >"$tmp/path-1"
sheet new
says "No screen changed: all 2 match main's set of ${near:0:8}"

# This run's own set is incomplete.
rm "$tmp/new/summary.json"
sheet new
says "Nothing compared: this run's render set is incomplete."

echo "render-sheet: ok"

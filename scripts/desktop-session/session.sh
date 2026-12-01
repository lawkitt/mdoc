#!/usr/bin/env bash
# Usage: scripts/desktop-session/session.sh build | open [<file>] | remove
#
# The build and scratch profile of a desktop session (README.md here), on
# macOS and Windows:
#   build   a debug mdoc of this checkout, and a new scratch folder in the
#           temp folder: a dev profile holding the Project "Lease dispute"
#           with a Ready "Lease" (no model is downloaded), and copies of the
#           public fixtures
#   open    start it, or hand it <file>, a name in the fixtures folder or a
#           full path
#   remove  delete what build made, once mdoc is closed
#
# macOS: ~/Applications/mdoc-session.app, whose Info.plist carries
# MDOC_DEV_PROFILE (LSEnvironment) and mdoc's document types, so every launch
# through the OS, Open With included, gets the scratch profile. A probe in
# the same bundle proves that before mdoc goes in: a debug mdoc without the
# variable opens the real profile.
#
# Windows: mdoc-session.exe in the scratch folder's bin, started here with
# the variable set. No file association changes, so Explorer never starts it
# with a document; never double-click it.
#
# Needs: cargo; on macOS Xcode's cc, for the probe.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"
require_shipped_target "a desktop session"

usage="usage: scripts/desktop-session/session.sh build | open [<file>] | remove"
os=$(platform)
app=$HOME/Applications/mdoc-session.app
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
buddy=/usr/libexec/PlistBuddy
# Names the scratch folder of this checkout's last build.
state=target/desktop-session
# Set only for the seed, by `open` and by the bundle.
unset MDOC_DEV_PROFILE

running() {
  case "$os" in
    macos-arm64) pgrep -f "^$app/Contents/MacOS/mdoc" >/dev/null ;;
    windows-x64) tasklist //FI "IMAGENAME eq mdoc-session.exe" | grep -qi mdoc-session ;;
  esac
}

# The path as mdoc reads it.
native() {
  case "$os" in
    macos-arm64) echo "$1" ;;
    windows-x64) cygpath -wa "$1" ;;
  esac
}

# The last build's scratch folder; only ever one that build made.
scratch() {
  local dir
  [ -f "$state" ] || return 1
  dir=$(cat "$state")
  [[ $dir == /tmp/mdoc-s.* && -d $dir ]] || return 1
  echo "$dir"
}

# The profile the wrapper app carries; empty without one.
carried() {
  "$buddy" -c 'Print :LSEnvironment:MDOC_DEV_PROFILE' "$app/Contents/Info.plist" 2>/dev/null || true
}

remove_app() {
  "$lsregister" -u "$app" || true
  rm -rf "$app"
}

remove() {
  local dir
  if running; then die "quit the session's mdoc first"; fi
  if dir=$(scratch); then
    # Only this checkout's app: another may have built its own since.
    if [ "$os" = macos-arm64 ] && [ "$(carried)" = "$dir/profile" ]; then remove_app; fi
    rm -rf "$dir"
  fi
  rm -f "$state"
}

sign_and_register() {
  codesign --force --sign - "$app" 2>/dev/null
  "$lsregister" -f "$app"
}

# The wrapper app around $2 (mdoc), on the scratch folder $1.
wrap() {
  local dir=$1 mdoc=$2 plist=$app/Contents/Info.plist exe=$app/Contents/MacOS/mdoc i=0
  if [ -d "$app" ]; then remove_app; fi
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp apps/desktop/resources/icons/icon.icns "$app/Contents/Resources/"
  cp apps/desktop/resources/Info.plist "$plist"
  "$buddy" -c "Set :CFBundleIdentifier io.github.lawkitt.mdoc.session" \
    -c "Set :CFBundleName mdoc session" \
    -c "Set :CFBundleDisplayName mdoc session" \
    -c "Add :LSEnvironment dict" \
    -c "Add :LSEnvironment:MDOC_DEV_PROFILE string $dir/profile" "$plist"
  # Listed under Open With, never the default app.
  while "$buddy" -c "Print :CFBundleDocumentTypes:$i" "$plist" >/dev/null 2>&1; do
    "$buddy" -c "Add :CFBundleDocumentTypes:$i:LSHandlerRank string Alternate" "$plist"
    i=$((i + 1))
  done
  [ "$i" -gt 0 ] || die "no document types in apps/desktop/resources/Info.plist"

  # Compiled: macOS refuses to launch a shell script as a bundle's executable.
  cc -x c -o "$exe" -DOUT="\"$dir/probe\"" - <<'EOF'
#include <stdio.h>
#include <stdlib.h>
int main(void) {
  const char *profile = getenv("MDOC_DEV_PROFILE");
  FILE *out = fopen(OUT, "w");
  return out && fputs(profile ? profile : "", out) >= 0 && fclose(out) == 0 ? 0 : 1;
}
EOF
  sign_and_register
  # With a document, as Open With launches it.
  open -g -W -a "$app" "$dir/fixtures/reference.pdf" || true
  if [ "$(cat "$dir/probe" 2>/dev/null)" != "$dir/profile" ]; then
    remove_app
    die "macOS did not pass on the wrapper's LSEnvironment: removed it, mdoc was not started"
  fi
  rm "$dir/probe" "$exe"
  cp "$mdoc" "$exe"
  sign_and_register
}

build() {
  local dir target bin profile ext=
  if [ "$os" = windows-x64 ]; then ext=.exe; fi
  remove
  echo "Building mdoc…"
  cargo build --locked -p mdoc --bin mdoc
  # Where cargo put it, even with a target folder set elsewhere.
  target=$(cargo metadata --locked --no-deps --format-version 1 |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p' | tr -s "\\\\" /)
  [ -n "$target" ] || die "cargo named no target folder"
  bin=$target/debug
  [ -x "$bin/mdoc$ext" ] || die "no $bin/mdoc$ext after the build"
  # Short: the connector's socket path has at most 104 bytes on macOS.
  dir=$(mktemp -d /tmp/mdoc-s.XXXXXX)
  mkdir -p target "$dir/profile" "$dir/bin" "$dir/fixtures"
  echo "$dir" >"$state"
  cp "$bin/mdoc$ext" "$dir/bin/mdoc-session$ext"

  echo "Seeding the scratch profile…"
  cargo build --locked -p mdoc-connector --example real_model
  profile=$(native "$dir/profile")
  [ -n "$profile" ] || die "no native path for $dir/profile"
  MDOC_DEV_PROFILE=$profile "$bin/examples/real_model$ext" seed >/dev/null
  # It turned the AI connector's preview on, which replaces the shelf.
  rm "$dir/profile/data/mdoc/settings.json"
  cp "docs/product-media/Settlement agreement.docx" \
    "docs/product-media/Settlement agreement.md" \
    "docs/product-media/Соглашение об урегулировании.md" \
    tests/fixtures/reference.pdf tests/fixtures/images/gps-rotated.jpg "$dir/fixtures/"

  if [ "$os" = macos-arm64 ]; then
    wrap "$dir" "$dir/bin/mdoc-session"
    # Bare, it would open the real profile.
    rm "$dir/bin/mdoc-session"
    echo "App:      $app"
  else
    echo "App:      $(native "$dir/bin/mdoc-session.exe")"
  fi
  touch "$dir/built"
  echo "Commit:   $(git rev-parse HEAD)$(git diff --quiet HEAD || echo ' with local changes')"
  echo "Profile:  $profile"
  echo "Fixtures: $(native "$dir/fixtures")"
}

open_session() {
  local dir profile file=
  dir=$(scratch) && [ -f "$dir/built" ] || die "nothing built here: run build first"
  profile=$(native "$dir/profile")
  # Checked before mdoc starts: an empty variable is the real profile.
  [ -n "$profile" ] || die "no native path for $dir/profile"
  if [ $# -gt 0 ]; then
    file=$1
    [ -f "$file" ] || file=$dir/fixtures/$1
    [ -f "$file" ] || die "no file $1"
  fi
  case "$os" in
    macos-arm64)
      [ "$(carried)" = "$profile" ] ||
        die "$app is missing or another checkout's: run build again"
      if [ -n "$file" ]; then open -a "$app" "$file"; else open "$app"; fi
      ;;
    windows-x64)
      if [ -n "$file" ]; then set -- "$(native "$file")"; fi
      MDOC_DEV_PROFILE=$profile nohup "$dir/bin/mdoc-session.exe" "$@" \
        </dev/null >>"$dir/mdoc.log" 2>&1 &
      ;;
  esac
}

case "${1:-}" in
  build | remove)
    [ $# -eq 1 ] || die "$usage"
    "$1"
    ;;
  open)
    shift
    [ $# -le 1 ] || die "$usage"
    open_session "$@"
    ;;
  *) die "$usage" ;;
esac

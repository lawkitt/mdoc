#!/usr/bin/env bash
# Usage: scripts/dev/ui-literals.sh
# Fails when desktop code outside the kit (apps/desktop/src/ui.rs and
# apps/desktop/src/ui/) writes a colour or a text size of its own
# (#1357 decision 25): a call to `rgb(`, `rgba(` or `hsla(`, an `Hsla {`
# with its own hue, or `text_size(px(` with a number. Take a token from
# ui/tokens.rs or a colour from the theme's palette instead. A palette
# colour at another alpha (`Hsla { a: 0.2, ..colour }`) derives from a
# token, so it passes.
#
# Exempt: test code (tests.rs, *_tests.rs, tests/ folders), the headless
# renders' harness, and files that draw something not mdoc's own, each
# named below with its reason.
# Comments and string literals are not code. Bash 3.2 compatible (macOS
# /bin/bash); BWK awk, mawk and gawk.
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

root=apps/desktop/src
[ -d "$root" ] || exit 0

# Files that copy another look on purpose.
exempt="
$root/workspace/vault/keychain_preview.rs
$root/ai/companion/probe.rs
$root/ai/companion/probe_windows.rs
"
# keychain_preview.rs: a drawing of the macOS password dialog, in its colours.
# probe*.rs: debug-only windows that check the companion window natively.

files=$(find "$root" -type f -name '*.rs' |
  grep -v -e "^$root/ui\.rs\$" -e "^$root/ui/" -e '/tests\.rs$' -e '_tests\.rs$' \
    -e '/tests/' -e '/headless_renders\.rs$' -e '/headless_renders/' |
  grep -v -x -F "$exempt" | LC_ALL=C sort)
[ -n "$files" ] || exit 0

# shellcheck disable=SC2016 # awk fields, not shell ones
echo "$files" | tr '\n' '\0' | xargs -0 awk '
  FNR == 1 { block = 0 }
  {
    line = $0
    sub(/\r$/, "", line)
    # The code on the line: without string literals, then without comments
    # (a block comment may run over several lines).
    code = line
    gsub(/"([^"\\]|\\.)*"/, "\"\"", code)
    kept = ""
    while (code != "") {
      if (block) {
        cl = index(code, "*/")
        if (cl == 0) break
        code = substr(code, cl + 2)
        block = 0
        continue
      }
      op = index(code, "/*")
      sl = index(code, "//")
      if (sl > 0 && (op == 0 || sl < op)) { kept = kept substr(code, 1, sl - 1); break }
      if (op == 0) { kept = kept code; break }
      kept = kept substr(code, 1, op - 1) " "
      code = substr(code, op + 2)
      block = 1
    }
    code = kept
    if (code ~ /(^|[^A-Za-z0-9_])(rgba?|hsla)[ \t]*\(/ ||
      code ~ /Hsla[ \t]*\{[ \t]*h[ \t]*:/ ||
      code ~ /text_size[ \t]*\([ \t]*px[ \t]*\([ \t]*[0-9]/) {
      trimmed = line
      sub(/^[ \t]+/, "", trimmed)
      printf "%s:%d: %s\n", FILENAME, FNR, trimmed
      bad = 1
    }
  }
  END { exit bad }
' || {
  echo "error: a colour or text size outside the kit: use a token from ui/tokens.rs or a palette colour (#1357 decision 25)" >&2
  exit 1
}

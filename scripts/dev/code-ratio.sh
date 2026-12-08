#!/usr/bin/env bash
# Usage: scripts/dev/code-ratio.sh [--detail]
#
# The test-to-code ratio of docs/development.md's Before users section:
# non-blank lines of test code over non-blank lines of product code. The
# target is 0.5 or less.
#
# Test code:
# - Rust files under a crate's or app's `tests/`, `benches/` or `examples/`
#   folder (integration tests, benches, probes);
# - Rust files a `#[cfg(test)]` module declaration pulls in (`mod tests;`,
#   `#[path = "x_tests.rs"] mod tests;`), with every file under that
#   module's folder;
# - inline `#[cfg(test)]` items in product files, attributes to closing brace;
# - test-only crates: none now (a crate whose every user is a dev-dependency
#   goes in TEST_CRATES below);
# - the desktop's headless render driver (`headless_renders.rs` and its
#   folder), which only `--features headless-renders` builds;
# - Swift under `apps/ios/mdocTests/` and `apps/ios/mdocUITests/`.
#
# Product code: every other `.rs` file under `crates/` and `apps/desktop/`,
# and every other `.swift` file under `apps/ios/`. Not counted: `vendor/`
# (forks), Android (frozen, #1610), fixtures and other data, build scripts'
# output, docs and shell scripts.
#
# --detail prints the lines per area as well. Bash 3.2 compatible.
source "$(dirname "$0")/../lib.sh"

TEST_CRATES=""
detail=0
[ "${1:-}" = "--detail" ] && detail=1

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

git ls-files 'crates/*.rs' 'apps/desktop/*.rs' >"$tmp/rust"
git ls-files 'apps/ios/*.swift' >"$tmp/swift"

# Files and folders `#[cfg(test)] mod …;` declarations name, one per line.
while IFS= read -r file; do
  awk -v file="$file" '
    function dir_of(path) { sub(/\/[^\/]*$/, "", path); return path }
    BEGIN {
      base = file; sub(/^.*\//, "", base)
      # A module file `foo.rs` owns `foo/`; `mod.rs`, `lib.rs` and `main.rs`
      # own their own folder.
      if (base == "mod.rs" || base == "lib.rs" || base == "main.rs") owner = dir_of(file)
      else { owner = file; sub(/\.rs$/, "", owner) }
    }
    /^[[:space:]]*#\[cfg\(test\)\]/ { pending = 1; path = ""; next }
    pending && /^[[:space:]]*#\[path[[:space:]]*=/ {
      path = $0; sub(/^[^"]*"/, "", path); sub(/".*$/, "", path); next
    }
    pending && /^[[:space:]]*#\[/ { next }
    pending {
      pending = 0
      if ($0 ~ /^[[:space:]]*(pub(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+[A-Za-z0-9_]+[[:space:]]*;/) {
        name = $0; sub(/^.*mod[[:space:]]+/, "", name); sub(/[[:space:]]*;.*$/, "", name)
        if (path != "") {
          print dir_of(file) "/" path
          p = dir_of(file) "/" path; sub(/\.rs$/, "", p); print p "/"
        } else {
          print owner "/" name ".rs"
          print owner "/" name "/"
        }
      }
    }
  ' "$file"
done <"$tmp/rust" >"$tmp/declared"

# Is the Rust file $1 test code as a whole?
whole_test() {
  case "$1" in
    crates/*/tests/* | crates/*/benches/* | crates/*/examples/* | \
      apps/desktop/tests/* | apps/desktop/benches/* | apps/desktop/examples/* | \
      apps/desktop/src/workspace/headless_renders.rs | apps/desktop/src/workspace/headless_renders/*)
      return 0
      ;;
  esac
  for crate in $TEST_CRATES; do
    case "$1" in "crates/$crate/"*) return 0 ;; esac
  done
  while IFS= read -r declared; do
    case "$declared" in
      */) case "$1" in "$declared"*) return 0 ;; esac ;;
      *) [ "$1" = "$declared" ] && return 0 ;;
    esac
  done <"$tmp/declared"
  return 1
}

# Non-blank lines of $1, and of its inline #[cfg(test)] items, tab-separated.
split_lines() {
  awk '
    function braces(line,   o, c, s) {
      s = line; gsub(/"([^"\\]|\\.)*"/, "", s); sub(/\/\/.*$/, "", s)
      o = gsub(/\{/, "{", s); c = gsub(/\}/, "}", s)
      return o - c
    }
    /^[[:space:]]*$/ { next }
    { total++ }
    depth > 0 { test++; depth += braces($0); next }
    /^[[:space:]]*#\[cfg\(test\)\]/ { pending = 1; test++; next }
    pending && /^[[:space:]]*#\[/ { test++; next }
    pending {
      pending = 0; test++
      d = braces($0)
      if (d > 0) depth = d
    }
    END { printf "%d\t%d\n", total, test }
  ' "$1"
}

nonblank() { awk 'NF { n++ } END { print n + 0 }' "$1"; }

: >"$tmp/counts"
while IFS= read -r file; do
  rest=${file#*/}
  area=${file%%/*}/${rest%%/*}
  if whole_test "$file"; then
    printf '%s\ttest\t%s\n' "$area" "$(nonblank "$file")" >>"$tmp/counts"
  else
    split=$(split_lines "$file")
    total=${split%%$'\t'*}
    test=${split##*$'\t'}
    printf '%s\ttest\t%s\n%s\tproduct\t%s\n' "$area" "$test" "$area" "$((total - test))" >>"$tmp/counts"
  fi
done <"$tmp/rust"
while IFS= read -r file; do
  case "$file" in
    apps/ios/mdocTests/* | apps/ios/mdocUITests/*) kind="test" ;;
    *) kind="product" ;;
  esac
  printf 'apps/ios\t%s\t%s\n' "$kind" "$(nonblank "$file")" >>"$tmp/counts"
done <"$tmp/swift"

awk -F'\t' -v detail="$detail" '
  { lines[$1, $2] += $3; areas[$1] = 1; all[$2] += $3 }
  END {
    if (detail) {
      n = 0; for (a in areas) list[++n] = a
      for (i = 2; i <= n; i++) for (j = i; j > 1 && list[j] < list[j-1]; j--) { t = list[j]; list[j] = list[j-1]; list[j-1] = t }
      printf "%-28s %9s %9s %6s\n", "area", "test", "product", "ratio"
      for (i = 1; i <= n; i++) {
        a = list[i]; p = lines[a, "product"]; t = lines[a, "test"]
        printf "%-28s %9d %9d %6s\n", a, t, p, p ? sprintf("%.2f", t / p) : "-"
      }
    }
    printf "test %d / product %d = %.2fx\n", all["test"], all["product"], all["test"] / all["product"]
  }
' "$tmp/counts"

#!/usr/bin/env bash
# Usage: scripts/desktop/gpui-upstream.sh   (`just gpui-upstream`)
#
# Read-only report for GPUI upkeep (#1774, #1780). It changes no pin or
# file and decides nothing. Sections:
#   1. The locked family, read from Cargo.toml and Cargo.lock: its packages,
#      whether every desktop consumer is on that one family, and any exact
#      Git revision with the reason its Cargo.toml comment gives.
#   2. Candidates: official `gpui` releases on crates.io (and the locked
#      family's newest, if that family is not the official one), each with
#      the date it clears the publish-age rule.
#   3. Upstream changes: tags, commits on the default branch since the
#      latest tag that name a patched crate, and RELEASE_NOTES.md lines for
#      the desktop platforms, [patched] where they touch a vendored crate.
#   4. The local patches in vendor/: each file that differs from the
#      published crate it was copied from, where that file lives in the
#      candidate family and whether upstream changed it, and the patch
#      note's removal condition.
#   5. The checks an upgrade must pass.
#
# Workflow: weekly, read sections 3 and 4 for a fix or a patch to retire.
# Monthly, or for a relevant fix, decide on the newest candidate: an upgrade
# is its own PR through the checks in section 5, never automatic. Use
# releases; an exact Git revision only for a named fix, with its reason and
# removal condition as a comment beside it in Cargo.toml.
#
# Needs: network, curl, jq, tar, diff, and gh (signed in) for section 3.
# MDOC_GPUI_MIN_AGE_DAYS: the publish-age rule in days (14, as deny.toml's).
# shellcheck source=../lib.sh
source "$(dirname "$0")/../lib.sh"

official=gpui
official_platform=gpui_platform
min_age=${MDOC_GPUI_MIN_AGE_DAYS:-14}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

for tool in curl jq tar diff; do
  command -v "$tool" >/dev/null || die "$tool is required"
done

crates_io() {
  curl -fsS -A "mdoc gpui-upstream (https://github.com/lawkitt/mdoc)" "https://crates.io/api/v1/crates/$1"
}

# Unpacks a published crate into $work/<name>-<version>; prints that path.
fetch_crate() {
  local dir="$work/$1-$2"
  if [ ! -d "$dir" ]; then
    curl -fsSL "https://static.crates.io/crates/$1/$1-$2.crate" | tar -xzf - -C "$work"
  fi
  echo "$dir"
}

# Cargo.lock as "name version source" lines; source is "-" for local paths.
lock_packages() {
  awk '/^\[\[package\]\]/ { if (n) print n, v, (s ? s : "-"); n = v = s = "" }
    /^name = / { n = $3 } /^version = / { v = $3 } /^source = / { s = $3 }
    END { if (n) print n, v, (s ? s : "-") }' Cargo.lock | tr -d '"'
}

# The package name the workspace's `gpui` dependency resolves to.
root=$(awk '/^\[workspace.dependencies\]/ { on = 1; next } /^\[/ { on = 0 }
  on && /^gpui = / { if (match($0, /package = "[^"]+"/)) print substr($0, RSTART + 11, RLENGTH - 12); else print "gpui"; exit }' Cargo.toml)
[ -n "$root" ] || die "no gpui in [workspace.dependencies]"

vendored=$(for toml in vendor/*/Cargo.toml; do
  awk '/^\[package\]/ { on = 1; next } /^\[/ { on = 0 } on && /^name = / { gsub(/"/, "", $3); print $3; exit }' "$toml"
done)
packages=$(lock_packages)
# The family: the root and the registry, Git or vendored packages named
# after it; workspace crates such as gpui-pdf have no source and aren't vendored.
in_family() {
  local name version source
  while read -r name version source; do
    case "$name" in
      "$root" | "$root"-* | "$root"_* | gpui_* | gpui-*) ;;
      *) continue ;;
    esac
    if [ "$source" = - ] && ! grep -qx "$name" <<<"$vendored"; then continue; fi
    echo "$name $version $source"
  done
}
family=$(in_family <<<"$packages")
root_version=$(awk -v r="$root" '$1 == r { print $2 }' <<<"$family")

echo "== 1. Locked family: $root $root_version"
[ "$(awk -v r="$root" '$1 == r' <<<"$family" | wc -l)" -eq 1 ] || echo "!! more than one $root in Cargo.lock"
awk -v v="$root_version" '{ s = ($3 == "-") ? "vendored" : ($3 ~ /^git/) ? "git" : "registry"
  printf "  %-34s %-10s %s%s\n", $1, $2, s, ($2 == v ? "" : "  !! not " v) }' <<<"$family"
if [ "$root" != "$official" ] && awk -v o="$official" '$1 == o { f = 1 } END { exit !f }' <<<"$packages"; then
  echo "!! two GPUI families in Cargo.lock: $root and $official"
fi
consumers=$(awk -v r="$root" '/^\[\[package\]\]/ { n = ""; s = 0 } /^name = / { n = $3 } /^source = / { s = 1 }
  /^ "/ && !s && ($1 == "\"" r "\"," || $1 == "\"" r) { print n }' Cargo.lock | tr -d '"' | sort -u | grep -vx -f <(echo "$vendored") || true)
echo "  consumers on $root: $(echo "$consumers" | tr '\n' ' ')"
grep -B3 -n 'git = "[^"]*gpui' Cargo.toml | sed 's/^/  exact revision: /' || true

echo
echo "== 2. Candidates (publish-age rule: $min_age days)"
candidates() {
  crates_io "$1" | jq -r --argjson age "$min_age" '.versions[] | select(.yanked | not)
    | select(.num | test("-") | not) | "\(.num) \(.created_at[:10]) \((.created_at[:19] + "Z" | fromdate) + $age * 86400 | todate[:10])"' | head -n "$2"
}
newest=$(candidates "$official" 1)
[ -n "$newest" ] || die "crates.io lists no $official release"
candidate=${newest%% *}
echo "  official $official (newest first; published, clears the rule):"
candidates "$official" 3 | sed 's/^/    /'
if [ "$root" != "$official" ]; then
  echo "  locked family $root, newest (a fallback only):"
  candidates "$root" 1 | sed 's/^/    /'
fi
repo=$(crates_io "$official" | jq -r '.crate.repository' | sed -E 's#^https://github.com/##; s#\.git$##; s#/$##')

# The candidate family: gpui-named crates reachable from its platform crate.
seen=""
queue="$official_platform"
while [ -n "$queue" ]; do
  name=${queue%% *}
  queue=$(echo "${queue#"$name"}" | xargs)
  ! grep -qx "$name" <<<"$seen" || continue
  seen=$(printf '%s\n%s' "$seen" "$name" | sed '/^$/d')
  fetch_crate "$name" "$candidate" >/dev/null
  queue="$queue $(crates_io "$name/$candidate/dependencies" |
    jq -r '.dependencies[] | select(.kind == "normal") | .crate_id | select(test("^gpui[-_]|^gpui$"))' | xargs)"
  queue=$(echo "$queue" | xargs)
done
[ "$root $root_version" != "$official $candidate" ] || echo "  the newest release is the locked one: section 4 compares against it"
echo "  candidate family $official $candidate: $(sort <<<"$seen" | xargs)"

# Section 4 first, so section 3 can mark the crates the patches live in.
toml_value() { # file section key
  awk -v sec="[$2]" -v key="$3" '$0 == sec { on = 1; next } /^\[/ { on = 0 }
    on && $1 == key { gsub(/"/, "", $3); print $3; exit }' "$1"
}
lib_of() { # crate dir
  local path
  path=$(toml_value "$1/Cargo.toml" lib path)
  echo "${path:-src/lib.rs}"
}
patch_report=""
touched=""
for dir in vendor/*/; do
  dir=${dir%/}
  name=$(toml_value "$dir/Cargo.toml" package name)
  version=$(toml_value "$dir/Cargo.toml" package version)
  base=$(fetch_crate "$name" "$version")
  # The candidate crate that shares most source paths with the vendored one.
  best=$(for crate in $seen; do
    printf '%s %s\n' "$(cd "$base" && find src -name '*.rs' | while read -r f; do
      if [ -f "$work/$crate-$candidate/$f" ]; then echo; fi
    done | wc -l | tr -d ' ')" "$crate"
  done | sort -rn | awk 'NR == 1 { print $2 }')
  touched=$(printf '%s\n%s' "$touched" "$best")
  if awk -v n="$name" -v v="$version" '$1 == n && $2 == v && $3 == "-" { f = 1 } END { exit !f }' <<<"$packages"; then
    state="patched in"
  else
    state="!! not in Cargo.lock"
  fi
  patch_report+="  $dir: $name $version ($state); nearest in $official $candidate: $best"$'\n'
  while read -r line; do
    case "$line" in
      "Only in $dir"*)
        file=${line#Only in "$dir"}
        file="${file/: //}"
        file="${file#/}"
        ;;
      Files*)
        file=${line#Files "$base"/}
        file=${file%% and *}
        ;;
      *) continue ;;
    esac
    if [ ! -f "$base/$file" ]; then
      patch_report+="    $file: mdoc's own file"$'\n'
      continue
    fi
    where="" there=$file
    if [ "$file" = "$(lib_of "$base")" ]; then
      where=$best there=$(lib_of "$work/$best-$candidate")
    else
      for crate in "$best" $seen; do
        if [ -f "$work/$crate-$candidate/$file" ]; then
          where=$crate
          break
        fi
      done
    fi
    if [ -z "$where" ]; then
      patch_report+="    $file: patched; gone from the candidate"$'\n'
      continue
    fi
    touched=$(printf '%s\n%s' "$touched" "$where")
    if diff -q "$base/$file" "$work/$where-$candidate/$there" >/dev/null; then
      patch_report+="    $file: patched; $where/$there is unchanged upstream: re-apply as is"$'\n'
    else
      patch_report+="    $file: patched; $where/$there differs from the base: re-port, or retire if upstream has the change"$'\n'
    fi
  done < <(diff -rq -x 'Cargo.*' -x '*.md' -x '.cargo*' "$base" "$dir" || true)
  for note in "$dir"/*.md; do
    drop=$(awk '/^\*{0,2}(Drop|Remove)/ { on = 1 } on && /^$/ { exit } on { print "    " $0 }' "$note")
    [ -z "$drop" ] || patch_report+="$drop"$'\n'
  done
done
touched=$(sort -u <<<"$touched" | sed '/^$/d' | paste -sd '|' -)

echo
echo "== 3. Upstream changes ($repo; [patched] names a crate a local patch lives in)"
if command -v gh >/dev/null && gh auth status >/dev/null 2>&1; then
  tag=$(gh api "repos/$repo/tags" --jq '.[0].name')
  echo "  latest tag $tag; default branch $(gh api "repos/$repo/compare/$tag...HEAD" --jq '.ahead_by') commits ahead; desktop platform commits:"
  gh api "repos/$repo/compare/$tag...HEAD" --jq '.commits[] | .sha[:9] + " " + (.commit.message | split("\n")[0])' |
    grep -E ' gpui_(platform_(macos|apple|windows|linux)|renderer_(d3d11|wgpu))[,:]' |
    sed -E "s/ (($touched)[,:])/ [patched] \1/; s/^/    /" || true
  echo "  RELEASE_NOTES.md, Unreleased$([ "$root" != "$official" ] || echo " and releases after $root_version"): breaking changes, and other desktop platform entries:"
  gh api "repos/$repo/contents/RELEASE_NOTES.md" -H "Accept: application/vnd.github.raw" |
    awk -v locked="$([ "$root" != "$official" ] || echo "$root_version")" '
      /^## / { v = $2; if (v == locked) stop = 1; on = !stop && (v == "Unreleased" || locked != ""); next }
      /^### / { breaking = ($2 == "Breaking"); next }
      on && /^- / && (breaking || /^- gpui_(platform_(macos|apple|windows|linux)|renderer_(d3d11|wgpu))[,:]/) { print "    " substr($0, 1, 160) }' |
    sed -E "s/^    - ([^:]*($touched)[^:]*):/    - [patched] \1:/" || true
else
  echo "  skipped: gh is not signed in"
fi

echo
echo "== 4. Local patches (vendor/), against the published crate each copies"
printf '%s' "$patch_report"

echo
echo "== 5. Checks before an upgrade (its own PR)"
cat <<'EOF'
  - One family for the app, editor, PDF and BiDi crates (section 1 after the bump).
  - just lint; cargo nextest run -p gpui-bidi -p gpui-pdf -p mdoc-editor -p mdoc --features mdoc/headless-renders
  - just headless-renders <new dir> on macOS and Windows, diffed against main's run.
  - Native rows on both desktops (development.md, Native checks; docs/specs/desktop.md).
  - just perf on an idle machine against main.
EOF

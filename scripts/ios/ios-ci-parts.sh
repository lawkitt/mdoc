#!/usr/bin/env bash
# Usage: scripts/ios/ios-ci-parts.sh all | touched | <part>[,<part>...]
# The parts of ci-ios.yml a run tests, as its matrix's JSON list
# (`["unit","ui"]`), in order. `all`: both, as the queue and the nightly run
# them. `touched`, a branch dispatch's default: what HEAD changed since its
# merge base with origin/main (MDOC_MAIN_REF replaces it): `ui` when the
# change is under apps/ios/mdocUITests, and `unit` when it is under
# apps/ios/mdocTests or not under mdocUITests. A list (`unit,ui`) names the
# parts. One line only. Bash 3.2 compatible.
source "$(dirname "$0")/../lib.sh"

usage="usage: scripts/ios/ios-ci-parts.sh all | touched | <part>[,<part>...]"
if [ "$#" -ne 1 ] || [ -z "$1" ]; then die "$usage"; fi
case "$1" in *$'\n'* | *$'\r'*) die "parts is one line, not: $1" ;; esac

unit='' ui=''
case "$1" in
  all) unit=1 ui=1 ;;
  touched)
    main=${MDOC_MAIN_REF:-origin/main}
    base=$(git merge-base "$main" HEAD) || die "no merge base of HEAD and $main"
    # No rename detection, so git reads no file contents (CI's clone has none).
    changed=$(git diff --name-only --no-renames "$base" HEAD)
    # Not grep -q: its early exit fails the pipe (pipefail).
    if printf '%s\n' "$changed" | grep '^apps/ios/mdocUITests/' >/dev/null; then ui=1; fi
    if [ -z "$ui" ] || printf '%s\n' "$changed" | grep '^apps/ios/mdocTests/' >/dev/null; then unit=1; fi
    ;;
  *)
    IFS=, read -ra asked <<<"$1"
    for part in "${asked[@]}"; do
      case "$(tr -d ' ' <<<"$part")" in
        unit) unit=1 ;;
        ui) ui=1 ;;
        *) die "no part '$part': the parts are unit and ui, or all or touched" ;;
      esac
    done
    ;;
esac

{
  [ -z "$unit" ] || echo unit
  [ -z "$ui" ] || echo ui
} | awk 'BEGIN { ORS = "" } { printf "%s\"%s\"", (NR > 1 ? "," : "["), $0 } END { print (NR ? "]" : "[]") "\n" }'

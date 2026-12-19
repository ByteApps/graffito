#!/bin/sh
# The native-UI contract change log is one file per change in
# docs/plans/native-ui-contracts.d/, named YYYY-MM-DD-NN-<slug>.md (NN keeps
# same-day entries in order). Nothing is gathered into the doc, so two pull
# requests that each add a file never conflict.
#
#   scripts/gather-contract-changelog.sh          print the whole log, in name order
#   scripts/gather-contract-changelog.sh --check  fail if a file is misnamed, empty,
#                                                 multi-line, or its date prefix
#                                                 disagrees with its name
set -eu
cd "$(dirname "$0")/.."
dir=docs/plans/native-ui-contracts.d
[ -d "$dir" ] || { echo "missing $dir" >&2; exit 2; }

case "${1:-}" in
  "")
    for f in "$dir"/*.md; do printf -- '- %s\n' "$(cat "$f")"; done ;;
  --check)
    bad=0
    for f in "$dir"/*; do
      b=${f##*/}
      case "$b" in
        [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9]-*.md) ;;
        *) echo "bad name (want YYYY-MM-DD-NN-<slug>.md): $b" >&2; bad=1; continue ;;
      esac
      [ "$(wc -l < "$f" | tr -d ' ')" = 1 ] || { echo "$b: must be exactly one line" >&2; bad=1; }
      d=$(printf '%s' "$b" | cut -c1-10)
      case "$(cat "$f")" in
        "$d"*) ;;
        *) echo "$b: entry text must start with its date $d" >&2; bad=1 ;;
      esac
    done
    [ "$bad" = 0 ] || exit 1
    echo "contract changelog: $(ls "$dir" | wc -l | tr -d ' ') entries ok" ;;
  *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

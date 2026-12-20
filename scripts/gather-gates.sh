#!/bin/sh
# The "every failure tightens a gate" list (docs/REVIEW.md section 6) is one file per entry in
# docs/gates.d/, named YYYY-MM-DD-NN-<slug>.md (NN keeps same-day entries in order; higher is newer).
# Nothing is gathered into the doc, so two pull requests that each add a file never conflict.
#
#   scripts/gather-gates.sh              print every entry, newest first, as a bullet list
#   scripts/gather-gates.sh --check      fail if a file is misnamed, empty, or shares its date-NN prefix
#   scripts/gather-gates.sh --self-test  prove --check fails on each of those
# GATES_DIR overrides the directory (the self-test uses it on scratch dirs). No git is run here.
set -eu
cd "$(dirname "$0")/.."
dir=${GATES_DIR:-docs/gates.d}

check() {
  [ -d "$dir" ] || { echo "missing $dir" >&2; return 2; }
  bad=0; prev=
  for f in "$dir"/*; do
    [ -e "$f" ] || continue
    b=${f##*/}
    case "$b" in
      [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9]-*.md) ;;
      *) echo "bad name (want YYYY-MM-DD-NN-<slug>.md): $b" >&2; bad=1; continue ;;
    esac
    [ -s "$f" ] && [ -n "$(tr -d ' \t\r\n' < "$f")" ] || { echo "$b: empty" >&2; bad=1; }
    p=$(printf '%s' "$b" | cut -c1-13)
    [ "$p" != "$prev" ] || { echo "$b: shares its date-NN prefix $p with another file" >&2; bad=1; }
    prev=$p
  done
  [ "$bad" = 0 ] || return 1
  echo "gates: $(ls "$dir" | wc -l | tr -d ' ') entries ok"
}

selftest() {
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
  me=$0
  run() { GATES_DIR=$1 sh "$me" --check >/dev/null 2>&1; }
  mk() { rm -rf "$t/d"; mkdir "$t/d"; }
  mk; echo "one" > "$t/d/2026-12-01-01-a.md"; echo "two" > "$t/d/2026-12-01-02-b.md"
  run "$t/d" || { echo "self-test: good dir rejected" >&2; exit 1; }
  [ "$(GATES_DIR=$t/d sh "$me" | head -1)" = "- two" ] || { echo "self-test: not newest first" >&2; exit 1; }
  mk; echo x > "$t/d/notes.md"
  ! run "$t/d" || { echo "self-test: bad name passed" >&2; exit 1; }
  mk; : > "$t/d/2026-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: empty file passed" >&2; exit 1; }
  mk; echo x > "$t/d/2026-12-01-01-a.md"; echo y > "$t/d/2026-12-01-01-b.md"
  ! run "$t/d" || { echo "self-test: duplicate prefix passed" >&2; exit 1; }
  echo "gather-gates self-test ok"
}

case "${1:-}" in
  "")
    for f in $(ls -r "$dir"/*.md); do printf -- '- %s\n' "$(cat "$f")"; done ;;
  --check) check ;;
  --self-test) selftest ;;
  *) echo "usage: $0 [--check|--self-test]" >&2; exit 2 ;;
esac

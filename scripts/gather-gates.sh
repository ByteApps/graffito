#!/bin/sh
# The "every failure tightens a gate" list (docs/REVIEW.md section 6) is one file per entry in
# docs/gates.d/, named YYYY-MM-DD-NN-<slug>.md. Entries sort by the full file name (date, NN, slug), so a
# shared NN is harmless. Nothing is gathered into the doc, so two pull requests that each add a file never
# conflict.
#
#   scripts/gather-gates.sh              print every entry, newest first, as a bullet list
#   scripts/gather-gates.sh --check      fail if a file is misnamed (slug is [a-z0-9-]), empty, or not one line
#   scripts/gather-gates.sh --self-test  prove --check fails on each of those
# GATES_DIR overrides the directory (the self-test uses it on scratch dirs). No git is run here.
set -eu
me=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
cd "$(dirname "$me")/.."
dir=${GATES_DIR:-docs/gates.d}
case "$dir" in /*) ;; *) dir=$PWD/$dir ;; esac

check() {
  [ -d "$dir" ] || { echo "missing $dir" >&2; return 2; }
  bad=0; n=0
  for f in "$dir"/*; do
    [ -e "$f" ] || continue
    n=$((n + 1)); b=${f##*/}
    case "$b" in
      [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9]-*.md) ;;
      *) echo "bad name (want YYYY-MM-DD-NN-<slug>.md): $b" >&2; bad=1; continue ;;
    esac
    slug=${b#????-??-??-??-}; slug=${slug%.md}
    case "$slug" in
      ""|*[!a-z0-9-]*) echo "$b: slug must be [a-z0-9-]" >&2; bad=1 ;;
    esac
    [ -n "$(tr -d ' \t\r\n' < "$f")" ] || { echo "$b: empty" >&2; bad=1; continue; }
    [ "$(wc -l < "$f" | tr -d ' ')" = 1 ] || { echo "$b: must be exactly one line" >&2; bad=1; }
  done
  [ "$bad" = 0 ] || return 1
  echo "gates: $n entries ok"
}

selftest() {
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
  run() { GATES_DIR=$1 sh "$me" --check >/dev/null 2>&1; }
  mk() { rm -rf "$t/d"; mkdir "$t/d"; }
  mk; echo "one" > "$t/d/2026-12-01-01-a.md"; echo "two" > "$t/d/2026-12-01-02-b.md"
  run "$t/d" || { echo "self-test: good dir rejected" >&2; exit 1; }
  [ "$(GATES_DIR=$t/d sh "$me" | head -1)" = "- two" ] || { echo "self-test: not newest first" >&2; exit 1; }
  mk; echo x > "$t/d/2026-12-01-01-a.md"; echo y > "$t/d/2026-12-01-01-b.md"
  run "$t/d" || { echo "self-test: a shared NN was rejected" >&2; exit 1; }
  mk; run "$t/d" || { echo "self-test: empty dir rejected" >&2; exit 1; }
  [ -z "$(GATES_DIR=$t/d sh "$me")" ] || { echo "self-test: empty dir printed output" >&2; exit 1; }
  mk; echo x > "$t/d/notes.md"
  ! run "$t/d" || { echo "self-test: bad name passed" >&2; exit 1; }
  mk; echo x > "$t/d/2026-12-01-01-Bad_Slug.md"
  ! run "$t/d" || { echo "self-test: bad slug passed" >&2; exit 1; }
  mk; : > "$t/d/2026-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: empty file passed" >&2; exit 1; }
  mk; printf 'x\ny\n' > "$t/d/2026-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: two-line file passed" >&2; exit 1; }
  echo "gather-gates self-test ok"
}

case "${1:-}" in
  "")
    set -- "$dir"/*.md
    [ -e "$1" ] || exit 0
    # reverse order without word-splitting: walk the glob and prepend
    list=; for f in "$@"; do list="$f
$list"; done
    printf '%s\n' "$list" | while IFS= read -r f; do [ -n "$f" ] && printf -- '- %s\n' "$(cat "$f")"; done ;;
  --check) check ;;
  --self-test) selftest ;;
  *) echo "usage: $0 [--check|--self-test]" >&2; exit 2 ;;
esac

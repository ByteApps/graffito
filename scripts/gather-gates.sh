#!/bin/sh
# The "every failure tightens a gate" list (docs/REVIEW.md section 6) is one file per entry in
# docs/gates.d/, named YYYY-MM-DD-NN-<slug>.md. Entries sort by the full file name (date, NN, slug), so a
# shared NN is harmless. Nothing is gathered into the doc, so two pull requests that each add a file never
# conflict.
#
#   scripts/gather-gates.sh              print every entry, newest first, as a bullet list
#   scripts/gather-gates.sh --check      fail if a file is misnamed (slug is [a-z0-9-]), empty, or not one line
#   scripts/gather-gates.sh --self-test  prove --check fails on each of those
# GATES_DIR overrides the directory (absolute, or relative to where you run it; the self-test uses it). No git is run here.
set -eu
unset CDPATH
# GATES_DIR is absolute or relative to the caller's directory; resolve it before the cd.
dir=${GATES_DIR:-}
case "$dir" in ""|/*) ;; *) dir=$PWD/$dir ;; esac
me=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
cd "$(dirname "$me")/.."
[ -n "$dir" ] || dir=$PWD/docs/gates.d

# validdate YYYY MM DD: a real calendar date, year 2000 or later.
validdate() {
  case "$1$2$3" in *[!0-9]*) return 1 ;; esac
  y=$((1$1 - 10000)); m=$((1$2 - 100)); d=$((1$3 - 100))
  [ "$y" -ge 2000 ] && [ "$m" -ge 1 ] && [ "$m" -le 12 ] && [ "$d" -ge 1 ] || return 1
  case $m in
    1|3|5|7|8|10|12) max=31 ;;
    4|6|9|11) max=30 ;;
    2) if [ $((y % 4)) -eq 0 ] && { [ $((y % 100)) -ne 0 ] || [ $((y % 400)) -eq 0 ]; }; then max=29; else max=28; fi ;;
  esac
  [ "$d" -le "$max" ]
}

check() {
  [ -d "$dir" ] || { echo "missing $dir" >&2; return 2; }
  bad=0; n=0
  for f in "$dir"/*; do
    [ -e "$f" ] || [ -L "$f" ] || continue
    b=${f##*/}
    if [ -L "$f" ] || [ ! -f "$f" ]; then echo "$b: not a regular file" >&2; bad=1; continue; fi
    [ -f "$f" ] || { echo "$b: not a regular file" >&2; bad=1; continue; }
    n=$((n + 1))
    case "$b" in
      [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9]-*.md) ;;
      *) echo "bad name (want YYYY-MM-DD-NN-<slug>.md): $b" >&2; bad=1; continue ;;
    esac
    mo=${b#????-}; mo=${mo%%-*}; dd=${b#????-??-}; dd=${dd%%-*}
    yy=${b%%-*}
    validdate "$yy" "$mo" "$dd" || { echo "$b: not a real date from 2000 on" >&2; bad=1; }
    slug=${b#????-??-??-??-}; slug=${slug%.md}
    case "$slug" in
      ""|*[!a-z0-9-]*) echo "$b: slug must be [a-z0-9-]" >&2; bad=1 ;;
    esac
    [ -n "$(tr -d ' \t\r\n' < "$f")" ] || { echo "$b: empty" >&2; bad=1; continue; }
    [ "$(awk 'END{print NR}' "$f")" = 1 ] || { echo "$b: must be exactly one line" >&2; bad=1; }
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
  mk; printf 'no newline' > "$t/d/2026-12-01-01-a.md"
  run "$t/d" || { echo "self-test: no trailing newline rejected" >&2; exit 1; }
  mk; echo x > "$t/d/2026-02-31-01-a.md"
  ! run "$t/d" || { echo "self-test: 2026-02-31 passed" >&2; exit 1; }
  mk; echo x > "$t/d/2026-04-31-01-a.md"
  ! run "$t/d" || { echo "self-test: 2026-04-31 passed" >&2; exit 1; }
  mk; echo x > "$t/d/2025-02-29-01-a.md"
  ! run "$t/d" || { echo "self-test: 2025-02-29 passed" >&2; exit 1; }
  mk; echo x > "$t/d/2024-02-29-01-a.md"
  run "$t/d" || { echo "self-test: leap day 2024-02-29 rejected" >&2; exit 1; }
  mk; echo x > "$t/d/1999-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: year 1999 passed" >&2; exit 1; }
  mk; echo ok > "$t/d/2026-12-01-01-a.md"; echo "# readme" > "$t/d/README.md"
  [ "$(GATES_DIR=$t/d sh "$me")" = "- ok" ] || { echo "self-test: print showed README.md" >&2; exit 1; }
  mk; echo x > "$t/real"; ln -s ../real "$t/d/2026-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: symlink passed" >&2; exit 1; }
  mk; ln -s ../nowhere "$t/d/2026-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: dangling symlink passed" >&2; exit 1; }
  ! GATES_DIR=$t/absent sh "$me" >/dev/null 2>&1 || { echo "self-test: print of a missing dir passed" >&2; exit 1; }
  mk; echo x > "$t/d/2026-12-01-01-a.md"
  (cd scripts 2>/dev/null || cd "$(dirname "$me")"; CDPATH=. GATES_DIR=$t/d sh "$me" --check >/dev/null 2>&1) || { echo "self-test: CDPATH broke it" >&2; exit 1; }
  mk; echo x > "$t/d/2026-13-01-01-a.md"
  ! run "$t/d" || { echo "self-test: month 13 passed" >&2; exit 1; }
  mk; echo x > "$t/d/2026-12-32-01-a.md"
  ! run "$t/d" || { echo "self-test: day 32 passed" >&2; exit 1; }
  mk; echo ok > "$t/d/2026-12-01-01-a.md"; mkdir "$t/d/2026-12-01-02-dir.md"
  ! run "$t/d" || { echo "self-test: a directory entry passed" >&2; exit 1; }
  [ "$(GATES_DIR=$t/d sh "$me")" = "- ok" ] || { echo "self-test: print did not skip the directory" >&2; exit 1; }
  mk; (cd "$t" && echo x > d/2026-12-01-01-a.md && GATES_DIR=d sh "$me" --check >/dev/null 2>&1) || { echo "self-test: relative GATES_DIR failed" >&2; exit 1; }
  mk; printf 'x\ny\n' > "$t/d/2026-12-01-01-a.md"
  ! run "$t/d" || { echo "self-test: two-line file passed" >&2; exit 1; }
  echo "gather-gates self-test ok"
}

case "${1:-}" in
  "")
    [ -d "$dir" ] || { echo "missing $dir" >&2; exit 2; }
    set -- "$dir"/*.md
    [ -e "$1" ] || [ -L "$1" ] || exit 0
    # reverse order without word-splitting: walk the glob and prepend
    list=; for f in "$@"; do
      case "${f##*/}" in [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9]-*.md) ;; *) continue ;; esac
      [ -f "$f" ] && [ ! -L "$f" ] && list="$f
$list"
    done
    printf '%s\n' "$list" | while IFS= read -r f; do [ -n "$f" ] && printf -- '- %s\n' "$(cat "$f")"; done; true ;;
  --check) check ;;
  --self-test) selftest ;;
  *) echo "usage: $0 [--check|--self-test]" >&2; exit 2 ;;
esac

#!/usr/bin/env bash
# Gate: an Android instrumentation test file that forces the soft keyboard up (`SHOW_FORCED`, or
# `.show(WindowInsetsCompat.Type.ime())`) must also hide it (`hideSoftInputFromWindow`) in that file.
# A forced keyboard outlives the activity and takes the next test's first system back: on #151 it made
# NativeScreensTest.termsReviewSystemBackSendsTheShellsBack fail whenever KeyboardInsetsTest ran first in its shard.
# `--self-test` proves the check flags a file that forces without hiding and accepts one that hides.
set -u
cd "$(dirname "$0")/.."

scan() { # scan <dir>: print files that force the keyboard up and never hide it
  grep -rlE --include='*.kt' 'SHOW_FORCED|\.show\([[:space:]]*WindowInsetsCompat\.Type\.ime\(\)' "$1" 2>/dev/null \
    | while IFS= read -r f; do grep -q 'hideSoftInputFromWindow' "$f" || echo "$f"; done
}

if [ "${1:-}" = "--self-test" ]; then
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
  echo 'imm.showSoftInput(v, InputMethodManager.SHOW_FORCED)' > "$t/Forced.kt"
  [ -n "$(scan "$t")" ] || { echo "check-forced-ime: self-test FAIL (SHOW_FORCED without hide not flagged)"; exit 1; }
  rm "$t/Forced.kt"
  echo 'c.show(WindowInsetsCompat.Type.ime())' > "$t/Show.kt"
  [ -n "$(scan "$t")" ] || { echo "check-forced-ime: self-test FAIL (insets show without hide not flagged)"; exit 1; }
  printf 'c.show(WindowInsetsCompat.Type.ime())\nimm.hideSoftInputFromWindow(t, 0)\n' > "$t/Show.kt"
  [ -z "$(scan "$t")" ] || { echo "check-forced-ime: self-test FAIL (a file that hides was flagged)"; exit 1; }
  echo "check-forced-ime: self-test OK"; exit 0
fi

bad=$(scan android/native/app/src/androidTest)
if [ -n "$bad" ]; then
  echo "check-forced-ime: these tests force the soft keyboard up and never hide it (hide it in @After and wait):"
  echo "$bad"; exit 1
fi
echo "check-forced-ime: OK"

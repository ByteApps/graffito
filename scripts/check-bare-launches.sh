#!/usr/bin/env bash
# Gate: no bare `ActivityScenario.launch<MainActivity>` in the Android instrumentation tests.
# The emulator's System UI can die under a launch (#138: "No compose hierarchies found in the app"); tests that
# launch a fixture and wait for a tag go through launchMainAwaiting (LaunchRetry.kt), which relaunches on a miss.
# A launch that cannot use it (waits on model.ready, or a real-mode data dir a relaunch would change) opts out on
# the same line with:  // bare-launch-ok: <reason>
# `--self-test` proves the check flags a bare launch and accepts the helper and an annotated one.
set -u
cd "$(dirname "$0")/.."

scan() { # scan <dir>: print offending lines
  grep -rn --include='*.kt' 'ActivityScenario\.launch<MainActivity>' "$1" \
    | grep -v '/LaunchRetry\.kt:' | grep -v 'bare-launch-ok:' || true
}

if [ "${1:-}" = "--self-test" ]; then
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
  echo 'x = ActivityScenario.launch<MainActivity>(i)' > "$t/Bare.kt"
  [ -n "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (bare launch not flagged)"; exit 1; }
  echo 'x = ActivityScenario.launch<MainActivity>(i) // bare-launch-ok: why' > "$t/Ok.kt"
  echo 'x = launchMainAwaiting(rule, i, tag, "f")' > "$t/Helper.kt"
  rm "$t/Bare.kt"
  [ -z "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (annotated or helper flagged)"; exit 1; }
  echo "check-bare-launches: self-test ok"
  exit 0
fi

dir=android/native/app/src/androidTest
[ -d "$dir" ] || { echo "check-bare-launches: $dir missing"; exit 2; }
hits=$(scan "$dir")
if [ -n "$hits" ]; then
  echo "check-bare-launches: bare ActivityScenario.launch<MainActivity> found (use launchMainAwaiting, or add '// bare-launch-ok: <reason>'):"
  echo "$hits"
  exit 1
fi
echo "check-bare-launches: ok"

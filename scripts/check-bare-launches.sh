#!/usr/bin/env bash
# Gate: no bare `ActivityScenario.launch<...>(` or `ActivityScenario.launch(` (any argument, e.g. ComponentActivity), `launchActivity<`, `launchActivityForResult(`, or `createAndroidComposeRule<` in the Android instrumentation tests.
# The emulator's System UI can die under a launch (#138: "No compose hierarchies found in the app"); tests that
# launch a fixture and wait for a tag go through launchMainAwaiting, and a bare ComponentActivity with composed content
# through launchComposeAwaiting (both in LaunchRetry.kt), which relaunch on a miss.
# A launch that cannot use it (waits on model.ready, or a real-mode data dir a relaunch would change) opts out on
# the same line with:  // bare-launch-ok: <reason>
# `--self-test` proves the check flags a bare launch and accepts the helper and an annotated one.
set -u
cd "$(dirname "$0")/.."

# Flagged: ActivityScenario.launch / launchActivity<> / launchActivityForResult( , createAndroidComposeRule<> (the rule
# launches the activity itself, with no retry), and a call split as `ActivityScenario` + newline + `.launch(`.
scan() { # scan <dir>: print offending lines
  { grep -rnE --include='*.kt' 'ActivityScenario\.(launch|launchActivityForResult)[[:space:]]*(<[^>]*>)?[[:space:]]*\(|launchActivity<|createAndroidComposeRule[<(]|ActivityScenarioRule|activityScenarioRule<|import androidx\.test\.core\.app\.ActivityScenario\.launch' "$1"
    # split call: the line ends in `ActivityScenario` and the next one starts with `.launch(`; report the first line.
    # `bare-launch-ok:` on either line opts out; `prev` resets per file so lines never pair across files.
    find "$1" -name '*.kt' -exec awk 'FNR==1 { prev = "" } prev ~ /ActivityScenario[[:space:]]*$/ && $0 ~ /^[[:space:]]*\.launch/ && prev !~ /bare-launch-ok:/ && $0 !~ /bare-launch-ok:/ { print FILENAME ":" FNR-1 ": " prev } { prev = $0 }' {} + ; } \
    | grep -v '/LaunchRetry\.kt:' | grep -v 'bare-launch-ok:' || true
}

if [ "${1:-}" = "--self-test" ]; then
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
  echo 'x = ActivityScenario.launch<MainActivity>(i)' > "$t/Bare.kt"
  [ -n "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (bare launch not flagged)"; exit 1; }
  echo 'x = ActivityScenario.launch<MainActivity>(i) // bare-launch-ok: why' > "$t/Ok.kt"
  echo 'x = launchMainAwaiting(rule, i, tag, "f")' > "$t/Helper.kt"
  echo 'x = ActivityScenario.launch(ComponentActivity::class.java)' > "$t/BareCA.kt"
  [ -n "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (bare ComponentActivity launch not flagged)"; exit 1; }
  echo 'x = ActivityScenario.launch(ComponentActivity::class.java)  // bare-launch-ok: why' > "$t/OkCA.kt"
  echo 'x = launchComposeAwaiting(rule, "f", content = {}, ready = { true })' > "$t/HelperCA.kt"
  rm "$t/Bare.kt" "$t/BareCA.kt"
  # each extra pattern is flagged on its own, and an annotated one is not
  i=0
  while IFS= read -r line; do
    i=$((i+1)); printf '%s\n' "$line" > "$t/Extra$i.kt"
    [ -n "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (not flagged: $line)"; exit 1; }
    rm "$t/Extra$i.kt"
  done <<'EOT'
x = launchActivity<MainActivity>(i)
x = ActivityScenario.launchActivityForResult(i)
@get:Rule val rule = createAndroidComposeRule<ComponentActivity>()
@get:Rule val rule = createAndroidComposeRule(ComponentActivity::class.java)
@get:Rule val r = ActivityScenarioRule(MainActivity::class.java)
@get:Rule val r = activityScenarioRule<MainActivity>()
x = ActivityScenario.launch (i)
x = ActivityScenario.launch<MainActivity> (i)
import androidx.test.core.app.ActivityScenario.launch
EOT
  printf 'x = ActivityScenario\n    .launch<MainActivity>(i)\n' > "$t/Split.kt"
  [ -n "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (split launch not flagged)"; exit 1; }
  rm "$t/Split.kt"
  # split call annotated on either line is accepted
  printf 'x = ActivityScenario // bare-launch-ok: why\n    .launch<MainActivity>(i)\n' > "$t/SplitOk1.kt"
  printf 'x = ActivityScenario\n    .launch<MainActivity>(i) // bare-launch-ok: why\n' > "$t/SplitOk2.kt"
  [ -z "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (annotated split flagged)"; exit 1; }
  rm "$t/SplitOk1.kt" "$t/SplitOk2.kt"
  # a trailing `ActivityScenario` in one file must not pair with a leading `.launch(` in the next
  printf 'x = ActivityScenario\n' > "$t/A.kt"; printf '.launch(i)\n' > "$t/B.kt"
  [ -z "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (paired across files)"; exit 1; }
  rm "$t/A.kt" "$t/B.kt"
  echo 'val rule = createAndroidComposeRule<ComponentActivity>()  // bare-launch-ok: why' > "$t/OkRule.kt"
  [ -z "$(scan "$t")" ] || { echo "check-bare-launches: self-test FAIL (annotated or helper flagged)"; exit 1; }
  echo "check-bare-launches: self-test ok"
  exit 0
fi

dir=android/native/app/src/androidTest
[ -d "$dir" ] || { echo "check-bare-launches: $dir missing"; exit 2; }
hits=$(scan "$dir")
if [ -n "$hits" ]; then
  echo "check-bare-launches: bare ActivityScenario.launch found (use launchMainAwaiting or launchComposeAwaiting, or add '// bare-launch-ok: <reason>'):"
  echo "$hits"
  exit 1
fi
echo "check-bare-launches: ok"

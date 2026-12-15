#!/usr/bin/env bash
# Gate: no bare `.performClick()` in the Android instrumentation tests.
# A click right after typing can land while the keyboard moves the target; tests click through
# settledClick(rule) (SettledClick.kt). SettledClick.kt and ComposeFlowDriver.kt (own settle) are exempt.
# Opt out on the same line with:  // bare-click-ok: <reason>
set -u
cd "$(dirname "$0")/.."
dir=android/native/app/src/androidTest
[ -d "$dir" ] || { echo "check-bare-clicks: $dir missing"; exit 2; }
hits=$(grep -rn --include='*.kt' '\.performClick()' "$dir" \
  | grep -v '/SettledClick\.kt:' | grep -v '/ComposeFlowDriver\.kt:' \
  | grep -v 'bare-click-ok:' || true)
if [ -n "$hits" ]; then
  echo "check-bare-clicks: bare .performClick() found (use .settledClick(rule), or add '// bare-click-ok: <reason>'):"
  echo "$hits"
  exit 1
fi
echo "check-bare-clicks: ok"

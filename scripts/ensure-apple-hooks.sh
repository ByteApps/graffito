#!/usr/bin/env bash
# Make sure the Apple xcframework is the hooks-on (test-hooks) build the test
# hosts need; rebuilds it when the mode stamp says otherwise. Debug/test only.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAMP="$ROOT/apple/GraffitoKit/.graffito-ffi-mode"
if [ -d "$ROOT/apple/GraffitoKit/GraffitoFFI.xcframework" ] && [ "$(cat "$STAMP" 2>/dev/null)" = test-hooks ]; then
  echo "apple bridge already built with test-hooks"
else
  "$ROOT/scripts/build-bridge.sh" --apple --test-hooks
fi

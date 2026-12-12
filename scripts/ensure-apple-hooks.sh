#!/usr/bin/env bash
# Make sure the hooks-on (test-hooks) Apple xcframework the test hosts need
# exists in apple/GraffitoKit/test-hooks and is stamped test-hooks; builds it
# when missing or stale. Never touches the default (store) xcframework.
# Debug/test only; callers pass GRAFFITO_FFI_DIR (printed by --print-dir) to
# xcodebuild so the app links that folder.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="$ROOT/apple/GraffitoKit/test-hooks"
if [ "${1:-}" = "--print-dir" ]; then echo "$DIR"; exit 0; fi
if [ -d "$DIR/GraffitoFFI.xcframework" ] && [ "$(cat "$DIR/.graffito-ffi-mode" 2>/dev/null)" = test-hooks ]; then
  echo "apple test-hooks bridge already built"
else
  "$ROOT/scripts/build-bridge.sh" --apple --test-hooks
fi

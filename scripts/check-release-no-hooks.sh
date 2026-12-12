#!/usr/bin/env bash
# Xcode build phase: a Release configuration must not link a bridge library
# built with the `test-hooks` feature (it would honour GRAFFITO_KEYCHAIN_MEMORY
# and other test switches in a shipped app). Scans every slice of the
# xcframework for the hooks marker. Only configurations named Debug* are
# skipped; every other name, including an empty one, is scanned.
# Usage: check-release-no-hooks.sh <configuration> <xcframework-dir>
set -u
CONFIG="${1:-}"; XCF="${2:-}"
MARKER="graffito-ffi:test-hooks=on"
case "$CONFIG" in
  Debug*) echo "check-release-no-hooks: $CONFIG: not checked"; exit 0 ;;
esac
[ -d "$XCF" ] || { echo "error: check-release-no-hooks: no xcframework at $XCF" >&2; exit 1; }
n=0
for lib in "$XCF"/*/libgraffito_ffi.a; do
  [ -f "$lib" ] || continue
  n=$((n + 1))
  if grep -aqF "$MARKER" "$lib"; then
    echo "error: Release build refused: $lib carries the test-hooks marker. Rebuild with scripts/build-bridge.sh --apple (no --test-hooks)." >&2
    exit 1
  fi
done
[ "$n" -gt 0 ] || { echo "error: check-release-no-hooks: no libgraffito_ffi.a under $XCF" >&2; exit 1; }
echo "check-release-no-hooks: $n slice(s) hooks-free"

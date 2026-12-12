#!/usr/bin/env bash
# A second run must not remove the first run's port lock. bash 3.2 safe.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/port-locks-test.XXXXXX")"
trap 'kill "${holder:-0}" 2>/dev/null || true; rm -rf "$scratch"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
export TMPDIR="$scratch"
# run 1: a live process (this sleep) owns port 5590
sleep 60 & holder=$!
mkdir -p "$scratch/graffito-emulator-ports/5590"; echo "$holder" > "$scratch/graffito-emulator-ports/5590/pid"
# run 2: separate shell sources the lib and tries the same port
(
  . "$here/../port-locks.sh"
  if reserve_port 5590; then exit 3; fi
  # mirrors step_android: release only after a successful reserve
  if reserve_port 5590; then release_port 5590; fi
  reserve_port 5592 || exit 4
  [ -d "$PORT_LOCKS/5592" ] || exit 5
  release_port 5592
  [ ! -d "$PORT_LOCKS/5592" ] || exit 6
) || fail "run 2 subshell rc=$?"
[ -d "$scratch/graffito-emulator-ports/5590" ] || fail "run 1 lock was removed"
[ "$(cat "$scratch/graffito-emulator-ports/5590/pid")" = "$holder" ] || fail "run 1 pid changed"
grep -q 'if reserve_port "\$p"; then' "$here/../native-verify.sh" || fail "native-verify loop not guarded"
echo "PASS: port-locks"

#!/usr/bin/env bash
# Tests scripts/dir-lock.sh: exclusion, bounded wait with a clear message,
# stale-owner takeover, and release only by the owner. No builds.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
T="$(mktemp -d "${TMPDIR:-/tmp}/graffito-lock-test.XXXXXX")"
trap 'kill $HP 2>/dev/null; rm -rf "$T"' EXIT
HP=""
fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: got '$2', want '$3'"; fail=1; fi; }
L="$T/locks/x"

# 1. a live holder blocks a second taker until the timeout, with a message
sleep 30 & HP=$!
mkdir -p "$L"; echo "$HP" > "$L/pid"
out="$(bash -c '. "$1"; acquire_dir_lock "$2" demo 2' _ "$ROOT/scripts/dir-lock.sh" "$L" 2>&1)"; rc=$?
check "live owner: timeout rc" "$rc" "1"
case "$out" in *"timed out after 2s waiting for demo build lock held by pid $HP"*) echo "ok   timeout message";; *) echo "FAIL message: $out"; fail=1;; esac
check "live owner keeps the lock" "$(cat "$L/pid")" "$HP"

# 2. releasing a lock owned by someone else does nothing
bash -c '. "$1"; release_dir_lock "$2"' _ "$ROOT/scripts/dir-lock.sh" "$L"
[ -d "$L" ] && echo "ok   non-owner release is a no-op" || { echo "FAIL non-owner removed the lock"; fail=1; }

# 3. a dead owner is taken over; the new owner can release
kill $HP; wait $HP 2>/dev/null; HP=""
out="$(bash -c '. "$1"; acquire_dir_lock "$2" demo 5 && cat "$2/pid" && echo "$$" && release_dir_lock "$2"; [ -d "$2" ] && echo held' _ "$ROOT/scripts/dir-lock.sh" "$L" 2>&1)"
set -- $out
check "takeover: pid recorded is the taker's" "$1" "$2"
case "$out" in *held*) echo "FAIL lock not released"; fail=1;; *) echo "ok   owner release removes the lock";; esac

# 4. two contenders never overlap
rm -rf "$T/locks"; : > "$T/log"
worker() { bash -c '. "$1"; acquire_dir_lock "$2" w 30 || exit 1; echo "in $$" >> "$3"; sleep 1; echo "out $$" >> "$3"; release_dir_lock "$2"' _ "$ROOT/scripts/dir-lock.sh" "$L" "$T/log"; }
worker & w1=$!; worker & w2=$!; wait $w1; r1=$?; wait $w2; r2=$?
check "contenders both finish" "$r1$r2" "00"
check "no overlap" "$(awk '{print $1}' "$T/log" | tr '\n' ' ')" "in out in out "
[ ! -d "$L" ] && echo "ok   lock gone at the end" || { echo "FAIL lock left behind"; fail=1; }

[ $fail = 0 ] && echo "PASS" || echo "FAILED"
exit $fail

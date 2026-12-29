#!/usr/bin/env bash
# The full host check: every test and lint that runs without an emulator or a
# simulator. Run it before every push (scripts/hooks/pre-push does, once
# `git config core.hooksPath scripts/hooks` is set).
#
# Why it exists: pushes that skipped part of this set failed CI twice
# (the modal-fixture gate in graffito-shell's integration tests, and stale
# fixture snapshots), and a hand-typed loop over these commands once "ran"
# nothing at all (zsh does not split "$cmd", so every command was "not found")
# and looked green. So the list lives here, each step's exit status is
# checked, and the Rust test count must reach PASS_FLOOR: a run that tested
# nothing fails. Raise PASS_FLOOR as the suite grows.
#
# Usage: scripts/host-check.sh            # everything
#        LOG=path scripts/host-check.sh   # keep the full log there
# Needs no sandbox: build-bridge.sh --check uses mktemp.
set -uo pipefail
# Run from the pre-push hook, git exports GIT_DIR, GIT_INDEX_FILE and the
# like. A step that builds a scratch repository would then write into this
# one; every step works from the checkout it is in, so drop them.
while IFS= read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z0-9_]*\)=.*/\1/p' | grep -v -e '^GIT_SSH' -e '^GIT_ASKPASS$')
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"
# Apple's /usr/bin/git shim exports SDKROOT (the CommandLineTools macOS SDK),
# CPATH and LIBRARY_PATH to hooks; an iOS-simulator link under them pulls in
# macOS frameworks and fails (seen on the first hooked push, once the bridge
# build was not cached). Each target picks its own SDK through xcrun.
unset SDKROOT CPATH LIBRARY_PATH
PASS_FLOOR=2700
LOG="${LOG:-$(mktemp -t graffito-host-check.XXXXXX)}"
: > "$LOG"

# Each run gets its own empty TMPDIR, removed on exit (macOS mktemp without a path template ignores it): tests name temp folders by process id and never delete
# them, so a reused id failed a push and 340,000 folders piled up. The LOG above stays outside it.
tmp_base="${TMPDIR:-/tmp}"
run_tmp() { mktemp -d "${tmp_base%/}/hc.XXXXXX"; }
# A full disk fails this first: let the gate below free space, then try once more.
RUN_TMP="$(run_tmp)" || { scripts/ensure-disk-space.sh; RUN_TMP="$(run_tmp)"; } || { echo "host check: FAIL (temp dir)"; exit 1; }
# Only the folder made here; an EXIT trap that does not call exit keeps the script's exit code.
trap 'chmod -R u+w "${RUN_TMP:?}" 2>/dev/null; rm -rf "${RUN_TMP:?}"' EXIT
export TMPDIR="$RUN_TMP"

# Gate: enough free disk before building anything. A cold build in a fresh
# worktree filled the disk on 2026-12-19 and the push failed with no command
# able to run; this reclaims merged worktrees' target/ and fails early instead.
if ! scripts/ensure-disk-space.sh; then echo "host check: FAIL (disk)"; exit 1; fi

# Two lanes at once, each in order: the cargo steps, which share one build lock,
# and the scripts, which use one core. In one row a warm check took 354 s on a
# busy Mac, over the limit of the pre-push hook (2026-12-27).
cargo_steps=(
  "cargo test -p notes-core -p graffito-core"
  "cargo test -p app-core --lib"
  "cargo test -p graffito-platform -p graffito-shell -p graffito-ffi"
  "cargo test -p graffito-platform --features block-store"
  "cargo test -p graffito-shell --features app --lib"
  "cargo test -p graffito --lib --test qr_roundtrip --test type_scale_contract"
  "cargo test -p graffito-flows"
  "cargo clippy --locked -p app-core --all-targets -- -D warnings"
  "scripts/build-bridge.sh --android --apple --contract --check"
)
script_steps=(
  "python3 scripts/check-android-ids.py"
  "python3 scripts/check-key-review.py --self-test && python3 scripts/check-key-review.py --lint"
  "scripts/check-bare-clicks.sh"
  "python3 scripts/check-design-defects.py --self-test"
  "python3 scripts/check-design-defects.py"
  "scripts/check-bare-launches.sh --self-test && scripts/check-bare-launches.sh"
  "scripts/check-forced-ime.sh --self-test && scripts/check-forced-ime.sh"
  "scripts/emulator-settle.sh --self-test"
  "scripts/gather-contract-changelog.sh --check"
  "scripts/gather-gates.sh --check"
  "scripts/gather-gates.sh --self-test"
  "scripts/gradle-build-retry.sh --self-test"
  "scripts/check-selftest-git-env.sh"
  "scripts/check-host-tmpdir.sh"
  "scripts/check-pre-push-stamp.sh --self-test"
  "scripts/pr-merge-check.sh --self-test"
  "scripts/ci-watch.sh --self-test"
  "scripts/companion-tests.sh"
)

# lane <log> <step>...: runs every step, also after a failure; 1 if one failed.
lane() {
  local log="$1" rc=0 step start s
  shift
  for step in "$@"; do
    echo "### $step" >> "$log"
    start=$SECONDS
    bash -c "$step" >> "$log" 2>&1
    s=$?
    printf '%-4s %4ss  %s\n' "$([ $s -eq 0 ] && echo ok || echo FAIL)" "$((SECONDS - start))" "$step"
    [ $s -eq 0 ] || rc=1
  done
  return $rc
}

rc=0
: > "$LOG.scripts"
lane "$LOG.scripts" "${script_steps[@]}" &
scripts_lane=$!
lane "$LOG" "${cargo_steps[@]}" || rc=1
wait "$scripts_lane" || rc=1
cat "$LOG.scripts" >> "$LOG" && rm -f "$LOG.scripts"

read -r passed failed < <(grep -E '^test result:' "$LOG" | awk '{p += $4; f += $6} END {print p + 0, f + 0}')
echo "rust tests: $passed passed, $failed failed (floor $PASS_FLOOR)"
if [ "$failed" -ne 0 ]; then
  grep -E '^test .* FAILED$|panicked at' "$LOG" | head -20
  rc=1
fi
if [ "$passed" -lt "$PASS_FLOOR" ]; then
  echo "FAIL: $passed passed is below the floor of $PASS_FLOOR (did the tests run?)"
  rc=1
fi
echo "log: $LOG"
[ $rc -eq 0 ] && echo "host check: PASS" || echo "host check: FAIL"
exit $rc

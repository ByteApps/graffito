#!/usr/bin/env bash
# The local verification loop for the native-UI migration (M0 skeleton form).
#
#   scripts/native-verify.sh [--run-id ID] [--only step[,step...]]
#                            [--skip step[,step...]] [--out DIR] [--keep]
#   scripts/native-verify.sh --contracts [--run-id ID] [--out DIR]
#
# --contracts: the fast contract-only mode (no node, simulators, emulator or
# app builds; about a minute warm). One step, "contracts": shell tests
# (default features, then uniffi), the ffi contract test, fixture and
# identifier snapshots (both run inside the shell tests), flow-spec
# validation and the headless F14 tour (graffito-flows), the toolkit-free
# dependency check, and scripts/build-bridge.sh --check --contract (golden
# interface dump). Prints PASS/FAIL and the wall time.
#
# Steps, in order: preflight rust node bridge ios android macos slint sheets.
# Each step logs to <run dir>/logs/<step>.log and is recorded as PASS, FAIL or
# SKIP with its seconds in <run dir>/summary.txt; a table is printed at the
# end and the exit status is non-zero if any step failed.
#
# Run dir: --out, else ${TMPDIR:-/tmp}/graffito-verify/<run id>. The run id
# defaults to a timestamp plus the PID. Runs with different ids can overlap:
# each has its own node, emulator port, derived data and sockets.
# --keep leaves the node and emulator running and prints how to stop them.
#
# Env overrides: NATIVE_VERIFY_IOS_DEVICE (default "iPhone 18 Pro"),
# NATIVE_VERIFY_AVD (default Pixel_6_API_36), NATIVE_VERIFY_BOOT_TIMEOUT
# (seconds, default 300), BITCOIND / BITCOIN_CLI, ANDROID_HOME, ANDROID_NDK_HOME,
# NATIVE_VERIFY_ANDROID_TESTS (comma-separated test classes for the android
# step, e.g. "ReadPathScreensTest,com.byteapps.graffito.StorageTest"; simple
# names get the com.byteapps.graffito package; unset runs the full suite; the
# summary then reads "android PASS 1360s (134 tests, 0 failed)", plus
# "(subset: N classes)" for a subset; a FULL run fails below 120 tests).
# NATIVE_VERIFY_BLOCK_STORE=1: the android step builds with the cloud backup, which
# is off everywhere else, for BlockStoreBridgeTest.
# The android step first runs the JVM unit tests (app/src/test), subset or not,
# before the emulator starts; they get their own summary line after android's,
# "unit-tests PASS 20s (24 tests, 0 failed)", and a failure ends the step.
#
# Gates: every android/ios/macos screenshot dir is checked by
# scripts/check-shots.sh and a near-uniform (black/blank) image fails the step,
# its name in the summary line.
#
# Safety: never reads signing material or store credentials, never calls an
# upload or sign-with-identity step. Preflight refuses to run when credential
# variables are set and greps this script and the scripts it calls.
# bash 3.2 compatible (no mapfile, no associative arrays).
set -uo pipefail

CALLER_DIR="$(pwd)"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

ALL_STEPS="preflight rust node bridge ios android macos slint sheets"
# selfcheck-allow: the deny-lists themselves
DENY_VARS='^(ANDROID_UPLOAD_.*|APP_STORE_CONNECT_.*|ASC_.*|FASTLANE_.*|MATCH_.*|GH_TOKEN|GITHUB_TOKEN)$' # selfcheck-allow
DENY_WORDS='signing\.env|\.\./private|appstore/|fastlane|archive-upload|play-release|testflight|ANDROID_UPLOAD|APP_STORE_CONNECT' # selfcheck-allow
CALLED_SCRIPTS="scripts/native-verify.sh scripts/port-locks.sh scripts/dir-lock.sh scripts/regtest-node.sh scripts/build-bridge.sh scripts/gather-contract-changelog.sh scripts/check-release-no-hooks.sh scripts/ensure-apple-hooks.sh scripts/render-all.sh scripts/tests/mac-driver-test.sh scripts/mac_driver.py scripts/check-shots.sh scripts/junit-totals.py scripts/ensure-git-hooks.sh scripts/ensure-disk-space.sh"

# Runs before any step, whatever --only/--skip say; names only, never values.
deny_vars_check() {
  local bad="" v
  for v in $(env | sed -n 's/^\([A-Za-z0-9_]*\)=.*/\1/p'); do
    if echo "$v" | grep -Eq "$DENY_VARS"; then bad="$bad $v"; fi
  done
  if [ -n "$bad" ]; then
    echo "REFUSING to run: credential variables are set in the environment (names only):" >&2
    for v in $bad; do echo "  $v" >&2; done
    echo "Unset them (or run from a clean environment) and retry." >&2
    return 1
  fi
}

RUN_ID="" ONLY="" SKIP="" OUT="" KEEP=0 CONTRACTS=0
usage() { sed -n '2,/^set -uo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; }
while [ $# -gt 0 ]; do
  case "$1" in
    --run-id) RUN_ID="${2:?--run-id needs a value}"; shift 2 ;;
    --only) ONLY="${2:?--only needs a value}"; shift 2 ;;
    --skip) SKIP="${2:?--skip needs a value}"; shift 2 ;;
    --out) OUT="${2:?--out needs a value}"; shift 2 ;;
    --keep) KEEP=1; shift ;;
    --contracts) CONTRACTS=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done
[ "$CONTRACTS" = 1 ] && ALL_STEPS="contracts"
[ -n "$RUN_ID" ] || RUN_ID="$(date +%Y%m%d-%H%M%S)-$$"
case "$RUN_ID" in *[!A-Za-z0-9._-]*) echo "run id may only contain A-Za-z0-9._-" >&2; exit 2 ;; esac
ONLY="$(echo "$ONLY" | tr ',' ' ')"; SKIP="$(echo "$SKIP" | tr ',' ' ')"
for s in $ONLY $SKIP; do
  case " $ALL_STEPS " in *" $s "*) ;; *) echo "unknown step: $s (steps: $ALL_STEPS)" >&2; exit 2 ;; esac
done

[ -n "$OUT" ] || OUT="${TMPDIR:-/tmp}/graffito-verify/$RUN_ID"
# A relative --out is relative to where the caller ran this, not the repo root.
case "$OUT" in /*) ;; *) OUT="$CALLER_DIR/$OUT" ;; esac
case "$OUT" in "$ROOT"|"$ROOT"/*) echo "run dir must be outside the repo" >&2; exit 2 ;; esac
deny_vars_check || exit 2
mkdir -p "$OUT/logs" "$OUT/shots" || exit 1
OUT="$(cd "$OUT" && pwd)"
SUMMARY="$OUT/summary.txt"; : > "$SUMMARY"

# ---- state owned by this run (cleanup stops exactly these) -----------------
NODE_ENV_FILE=""
NODE_PORT=""
FAILED=0

# ---- one run at a time on this machine ---------------------------------------
# Parallel runs (two emulators, two Gradle builds) pushed load to ~100 and
# caused emulator timeouts, and a pgrep-then-start check in each caller races
# (two workers both saw an idle machine and started together, 2026-12-14). So
# the script itself holds a machine-wide lock: a later run waits for it.
# mkdir is atomic; the pid inside lets a lock left by a dead run be reclaimed.
LOCK_DIR="${NATIVE_VERIFY_LOCK:-/tmp/graffito-native-verify.lock}"
# Liveness is a heartbeat file the holder touches every LOCK_BEAT_S seconds, never `kill -0`/`ps` on its pid: a
# sandboxed caller cannot see other processes, so `kill -0` called a live run's lock dead (2026-12-14: a sandboxed
# worker tried to reclaim the lock of a full-suite run 18 minutes in; only the sandbox's write block stopped it).
LOCK_BEAT_S="${NATIVE_VERIFY_LOCK_BEAT_S:-30}"
LOCK_STALE_S="${NATIVE_VERIFY_LOCK_STALE_S:-180}"
HAVE_LOCK=0
BEAT_PID=""
lock_age() { # seconds since the holder's last heartbeat (or since the lock was made, before the first beat)
  local f="$LOCK_DIR/heartbeat"; [ -e "$f" ] || f="$LOCK_DIR"
  local m; m="$(stat -f %m "$f" 2>/dev/null || stat -c %Y "$f" 2>/dev/null)" || { echo 0; return; }
  echo $(( $(date +%s) - m ))
}
acquire_lock() {
  local waited=0 age
  while ! mkdir "$LOCK_DIR" 2>/dev/null; do
    age="$(lock_age)"
    # No heartbeat file: a run of the script from before the heartbeat (another worktree on an older branch).
    # It never beats, so its age says nothing; wait for it (2026-12-14: treating its age as staleness broke
    # into a live Wave 4 run 66 minutes in).
    if [ ! -e "$LOCK_DIR/heartbeat" ]; then
      age=0
      [ $((waited % 300)) = 0 ] && echo "native-verify: the holder is an older script without a heartbeat; if that run is gone, remove $LOCK_DIR by hand"
    fi
    if [ "$age" -gt "$LOCK_STALE_S" ]; then
      echo "native-verify: reclaiming a stale lock (no heartbeat for ${age}s; holder $(cat "$LOCK_DIR/run" 2>/dev/null || echo ?))"
      rm -rf "$LOCK_DIR" || { echo "native-verify: cannot remove $LOCK_DIR (sandboxed?); waiting"; sleep 5; waited=$((waited + 5)); }
      continue
    fi
    [ $((waited % 60)) = 0 ] && echo "native-verify: waiting for the run holding $LOCK_DIR (pid $(cat "$LOCK_DIR/pid" 2>/dev/null || echo ?), $(cat "$LOCK_DIR/run" 2>/dev/null || echo ?), heartbeat ${age}s ago), ${waited}s so far"
    sleep 5; waited=$((waited + 5))
  done
  echo $$ > "$LOCK_DIR/pid"; echo "${RUN_ID:-?} $ROOT" > "$LOCK_DIR/run"; touch "$LOCK_DIR/heartbeat"
  HAVE_LOCK=1
  ( while sleep "$LOCK_BEAT_S"; do [ -d "$LOCK_DIR" ] || exit 0; touch "$LOCK_DIR/heartbeat" 2>/dev/null || exit 0; done ) &
  BEAT_PID=$!
  disown "$BEAT_PID" 2>/dev/null || true   # no "Terminated" line in the log when release_lock stops it
}
release_lock() {
  [ -n "$BEAT_PID" ] && kill "$BEAT_PID" 2>/dev/null; BEAT_PID=""
  [ "$HAVE_LOCK" = 1 ] && [ "$(cat "$LOCK_DIR/pid" 2>/dev/null)" = "$$" ] && rm -rf "$LOCK_DIR"; HAVE_LOCK=0
}

cleanup() {
  if [ "$KEEP" = 1 ]; then
    [ -n "$NODE_ENV_FILE" ] && echo "kept node: scripts/regtest-node.sh stop $NODE_ENV_FILE"
    [ -s "$OUT/emulator.pid" ] && echo "kept emulator (pid serial): $(cat "$OUT/emulator.pid"); stop with: adb -s <serial> emu kill"
    release_lock
    return
  fi
  stop_emulator
  [ -n "$NODE_ENV_FILE" ] && "$ROOT/scripts/regtest-node.sh" stop "$NODE_ENV_FILE" >>"$OUT/logs/node.log" 2>&1
  # The throwaway node the android step started for itself (the step runs in a subshell, so it left the path in a file).
  if [ -s "$OUT/android.node-env" ]; then
    "$ROOT/scripts/regtest-node.sh" stop "$(cat "$OUT/android.node-env")" >>"$OUT/logs/node.log" 2>&1 || true
    rm -f "$OUT/android.node-env"
  fi
  rm -rf "$OUT/dd-ios" "$OUT/macos-scratch/derived" 2>/dev/null
  # Last: the next run may start only once this run's emulator is gone.
  release_lock
}
trap cleanup EXIT
trap 'exit 130' INT TERM
acquire_lock

wanted() { # step
  local s="$1"
  if [ -n "$ONLY" ]; then case " $ONLY " in *" $s "*) ;; *) return 1 ;; esac; fi
  case " $SKIP " in *" $s "*) return 1 ;; esac
  return 0
}

# Gate: no black/blank screenshots. Runs scripts/check-shots.sh over a step's shots dir,
# records the offending file names for the summary line. Returns 1 if any.
gate_shots() { # step
  local step="$1" out rc=0
  rm -f "$OUT/$step.uniform"
  out="$(scripts/check-shots.sh "$OUT/shots/$step" 2>&1)" || rc=$?
  echo "$out"
  if [ $rc != 0 ]; then
    echo "$out" | sed -n 's/^\(UNIFORM\|UNREADABLE\) SHOT.*: //p' | xargs -n1 basename 2>/dev/null | tr '\n' ' ' > "$OUT/$step.uniform"
    echo "FAIL: $step produced black/blank screenshots (see above)"
  fi
  return $rc
}

# Android instrumentation test floor: a FULL run must execute at least this many
# tests (same number as the CI job in .github/workflows/ci.yml). Raise it as the
# suite grows; it exists so an empty or partial run cannot pass.
ANDROID_TEST_FLOOR=120
# The same for the JVM unit tests (also the number in ci.yml).
ANDROID_UNIT_TEST_FLOOR=20

run_step() { # name  (runs function step_<name> with output to its log)
  local name="$1" t0 rc status
  if ! wanted "$name"; then
    printf '%-10s %-5s %5s\n' "$name" SKIP - >> "$SUMMARY"; return
  fi
  echo ">> $name"
  t0=$(date +%s)
  if [ "$name" = node ]; then
    step_node >"$OUT/logs/$name.log" 2>&1; rc=$?   # main shell: exports node vars
  else
    ( set -e; "step_$name" ) >"$OUT/logs/$name.log" 2>&1; rc=$?
  fi
  [ "$name" = android ] && [ "$KEEP" = 0 ] && stop_emulator
  status=PASS; [ $rc = 0 ] || { status=FAIL; FAILED=1; }
  local note=""
  if [ "$name" = android ] && [ -s "$OUT/android.subset" ]; then note=" (subset: $(cat "$OUT/android.subset") classes)"; fi
  if [ "$name" = android ] && [ -s "$OUT/android.totals" ]; then note=" ($(cat "$OUT/android.totals"))$note"; fi
  if [ -s "$OUT/$name.uniform" ]; then note="$note [uniform shots: $(cat "$OUT/$name.uniform")]"; fi
  printf '%-10s %-5s %5ss%s\n' "$name" "$status" "$(( $(date +%s) - t0 ))" "$note" >> "$SUMMARY"
  if [ "$name" = android ] && [ -s "$OUT/android.unit-line" ]; then cat "$OUT/android.unit-line" >> "$SUMMARY"; fi
  [ $rc = 0 ] || { echo "   FAIL (log: $OUT/logs/$name.log)"; tail -5 "$OUT/logs/$name.log" | sed 's/^/   | /'; }
}

# Per-port lock dirs shared by all runs (reserve_port/release_port).
# shellcheck source=scripts/port-locks.sh
. "$ROOT/scripts/port-locks.sh"
port_free() { ! (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }

# ---- 1 preflight -----------------------------------------------------------
step_preflight() {
  local n rc=0
  echo "no credential variables set (checked before every run)"
  # The pre-push host check (scripts/hooks): turned on here if a clone lacks it,
  # reported either way, warned about when core.hooksPath points elsewhere.
  "$ROOT/scripts/ensure-git-hooks.sh" --report || true
  local sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
  for n in cargo xcodebuild xcodegen python3 bitcoind adb magick java; do
    if command -v "$n" >/dev/null 2>&1; then
      printf '%-10s %s\n' "$n" "$(command -v "$n")"
    else echo "MISSING $n"; rc=1; fi
  done
  if [ -x "$sdk/emulator/emulator" ]; then echo "emulator   $sdk/emulator/emulator"
  elif command -v emulator >/dev/null 2>&1; then echo "emulator   $(command -v emulator)"
  else echo "MISSING emulator"; rc=1; fi
  { cargo --version; rustc --version; xcodebuild -version | head -2; xcodegen --version
    python3 --version; bitcoind --version | head -1; adb version | head -1
    magick -version | head -1; java -version 2>&1 | head -1; } 2>&1 | sed 's/^/  /'
  # Gate: enough free disk (reclaims merged worktrees' target/ first). Shared with host-check and wt add.
  "$ROOT/scripts/ensure-disk-space.sh" || rc=1
  # Self-check: signing/upload words must not appear outside comments.
  local f hits
  for f in $CALLED_SCRIPTS; do
    hits="$(grep -nE "$DENY_WORDS" "$ROOT/$f" | grep -vE '^[0-9]+:[[:space:]]*#' | grep -v 'selfcheck-allow' || true)"
    if [ -n "$hits" ]; then echo "SELF-CHECK FAIL in $f:"; echo "$hits"; rc=1; fi
  done
  [ $rc = 0 ] && echo "self-check: no signing/upload references in the scripts this loop calls"
  return $rc
}

# ---- 2 rust ----------------------------------------------------------------
step_rust() {
  cargo test --locked -p notes-core -p graffito-core -p graffito-ffi -p graffito-flows
  # graffito-shell three times: its UniFFI wire tests (bridge.rs) exist only
  # with the `uniffi` feature, which no other test run enables for this crate,
  # and its State tests only with `app`.
  cargo test --locked -p graffito-shell
  cargo test --locked -p graffito-shell --features uniffi
  # The shell's State, handlers and their tests (onboarding, key lost, read
  # path, ...) are behind `app`, as in .github/workflows/ci.yml: without it
  # only the view/fixture tests run.
  cargo test --locked -p graffito-shell --features app
  # Mirrors .github/workflows/ci.yml: every app-core test file except the two
  # node suites (core_rpc_conformance runs in the node step).
  local args=() f n
  for f in app-core/tests/*.rs; do
    n=$(basename "$f" .rs)
    case "$n" in
      core_rpc_conformance|electrum_conformance) ;;
      *) args+=(--test "$n") ;;
    esac
  done
  cargo test --locked -p app-core --lib --bins "${args[@]}"
  # The Slint app's tests, as CI's Mac job runs them: without SLINT_EMIT_DEBUG_INFO the UI harness tests
  # (tests/ui_harness_*.rs) skip themselves, and a stale label there passed locally and failed CI (#107).
  SLINT_EMIT_DEBUG_INFO=1 cargo test --locked -p graffito
}

# ---- contracts (fast mode: --contracts) -----------------------------------
step_contracts() {
  cargo test --locked -p graffito-shell
  cargo test --locked -p graffito-shell --features uniffi
  # The shell's State, handlers and their tests (onboarding, key lost, read
  # path, ...) are behind `app`, as in .github/workflows/ci.yml: without it
  # only the view/fixture tests run.
  cargo test --locked -p graffito-shell --features app
  cargo test --locked -p graffito-ffi
  cargo test --locked -p graffito-flows
  local n; n="$(cargo tree --locked -p graffito-shell --prefix none --format '{p}' | grep -ciE '^(slint|uniffi)' || true)"
  echo "graffito-shell default tree: $n slint/uniffi lines"
  [ "$n" = 0 ]
  scripts/gather-contract-changelog.sh --check
  scripts/build-bridge.sh --check --contract
}

# ---- 3 node ----------------------------------------------------------------
step_node() {
  NODE_ENV_FILE="$("$ROOT/scripts/regtest-node.sh" start --run-id "$RUN_ID")" || { NODE_ENV_FILE=""; return 1; }
  # shellcheck disable=SC1090
  . "$NODE_ENV_FILE" || return 1
  NODE_PORT="$CN_NODE_PORT"
  echo "node up on 127.0.0.1:$NODE_PORT (env file $NODE_ENV_FILE)"
  cargo test --locked -p app-core --test core_rpc_conformance -- --test-threads=1 || return 1
  # Without --ignored it would only be listed as skipped.
  CN_WATCH_WALLET="$CN_WATCH_WALLET-notebook" cargo test --locked -p app-core --test notebook_node -- --ignored
}

# ---- 4 bridge --------------------------------------------------------------
# Whole directories, so a new generated file (a third component, a header) is
# covered without editing this list. The C headers and modulemap exist only
# inside the gitignored xcframework and are produced from the same metadata.
BRIDGE_PATHS="apple/GraffitoKit/Sources android/native/app/src/main/java/uniffi graffito-ffi/contract"
step_bridge() {
  # Regenerate, then require the committed bindings to match. The regenerated
  # files are left in place so the developer can commit them.
  # Default mode first: build-bridge.sh fails if the .so carries the
  # test-hooks marker, which is the store-build guarantee.
  scripts/build-bridge.sh --android
  scripts/build-bridge.sh --apple
  if [ "$(cat apple/GraffitoKit/.graffito-ffi-mode)" != default ]; then
    echo "FAIL: default Apple build not stamped default"; return 1
  fi
  # Release guard accepts the default xcframework. An empty or unknown
  # configuration name is scanned too (fails closed).
  scripts/check-release-no-hooks.sh Release apple/GraffitoKit/GraffitoFFI.xcframework
  if [ "$(cat android/native/app/src/main/jniLibs/.graffito-ffi-mode)" != default ]; then
    echo "FAIL: default Android build not stamped default"; return 1
  fi
  # --test-hooks: the Android instrumented tests need storage_probe etc.
  # (build-bridge.sh requires the marker to be present in this mode). The
  # Apple libs get it too: the macOS/iOS test hosts need the in-memory
  # keychain switch honoured, and the ios/macos steps use this build. It goes
  # to apple/GraffitoKit/test-hooks (and target/test-hooks); the default
  # xcframework stays hooks-off.
  scripts/build-bridge.sh --test-hooks
  # The Android hooks-on .so lives in src/debug/jniLibs (debug and androidTest
  # builds only); the main one, which release builds package, stays hooks-off.
  if [ "$(cat android/native/app/src/debug/jniLibs/.graffito-ffi-mode)" != test-hooks ] \
    || ! grep -aqF "graffito-ffi:test-hooks=on" android/native/app/src/debug/jniLibs/arm64-v8a/libgraffito_ffi.so; then
    echo "FAIL: hooks Android build missing or not stamped test-hooks"; return 1
  fi
  if [ "$(cat android/native/app/src/main/jniLibs/.graffito-ffi-mode)" != default ] \
    || grep -aqF "graffito-ffi:test-hooks=on" android/native/app/src/main/jniLibs/arm64-v8a/libgraffito_ffi.so; then
    echo "FAIL: hooks build changed the default Android .so"; return 1
  fi
  if [ "$(cat apple/GraffitoKit/test-hooks/.graffito-ffi-mode)" != test-hooks ]; then
    echo "FAIL: hooks Apple build not stamped test-hooks"; return 1
  fi
  if [ "$(cat apple/GraffitoKit/.graffito-ffi-mode)" != default ]; then
    echo "FAIL: hooks build changed the default Apple stamp"; return 1
  fi
  scripts/check-release-no-hooks.sh Release apple/GraffitoKit/GraffitoFFI.xcframework
  # ...and the Release guard must refuse the hooks-on one, while Debug and
  # a missing configuration name behave as documented.
  if scripts/check-release-no-hooks.sh Release apple/GraffitoKit/test-hooks/GraffitoFFI.xcframework; then
    echo "FAIL: Release guard accepted a hooks-on xcframework"; return 1
  fi
  if scripts/check-release-no-hooks.sh "" apple/GraffitoKit/test-hooks/GraffitoFFI.xcframework; then
    echo "FAIL: guard accepted a hooks-on xcframework with an empty configuration"; return 1
  fi
  scripts/check-release-no-hooks.sh Debug apple/GraffitoKit/test-hooks/GraffitoFFI.xcframework
  scripts/build-bridge.sh --check --test-hooks
  # shellcheck disable=SC2086
  if ! git diff --exit-code --stat HEAD -- $BRIDGE_PATHS; then
    echo "FAIL: committed bindings differ from freshly generated ones."
    echo "Run scripts/build-bridge.sh and commit the regenerated files."
    return 1
  fi
  # shellcheck disable=SC2086
  if [ -n "$(git ls-files --others --exclude-standard -- $BRIDGE_PATHS)" ]; then
    echo "FAIL: generated bridge files are not committed:"
    # shellcheck disable=SC2086
    git ls-files --others --exclude-standard -- $BRIDGE_PATHS
    return 1
  fi
}

# ---- 5 ios -----------------------------------------------------------------
step_ios() {
  scripts/ensure-apple-hooks.sh
  local hooks_dir; hooks_dir="$(scripts/ensure-apple-hooks.sh --print-dir)"
  local dev="${NATIVE_VERIFY_IOS_DEVICE:-iPhone 18 Pro}"
  ( cd apple && xcodegen generate )
  rm -rf "$OUT/ios.xcresult" "$OUT/shots/ios"; mkdir -p "$OUT/shots/ios"
  local rc=0
  xcodebuild test -scheme Graffito -project apple/Graffito.xcodeproj \
    -destination "platform=iOS Simulator,name=$dev" \
    -resultBundlePath "$OUT/ios.xcresult" CODE_SIGNING_ALLOWED=NO \
    GRAFFITO_FFI_DIR="$hooks_dir" \
    -derivedDataPath "$OUT/dd-ios" || rc=$?
  [ -d "$OUT/ios.xcresult" ] && xcrun xcresulttool export attachments \
    --path "$OUT/ios.xcresult" --output-path "$OUT/shots/ios" || true
  gate_shots ios || rc=1
  return $rc
}

# ---- 6 android -------------------------------------------------------------
stop_emulator() {
  # Only the emulator this run started, recorded in $OUT/emulator.pid.
  if [ ! -s "$OUT/emulator.pid" ]; then
    [ -s "$OUT/emulator.port" ] && release_port "$(cat "$OUT/emulator.port")"
    rm -f "$OUT/emulator.port"
    return 0
  fi
  local pid serial i
  read -r pid serial < "$OUT/emulator.pid"
  adb -s "$serial" emu kill >/dev/null 2>&1 || true
  for i in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
  kill -0 "$pid" 2>/dev/null && kill "$pid" 2>/dev/null
  rm -f "$OUT/emulator.pid"
  [ -s "$OUT/emulator.port" ] && release_port "$(cat "$OUT/emulator.port")"
  rm -f "$OUT/emulator.port"
  return 0
}

# "N tests, M failed[, K skipped]" from the line scripts/junit-totals.py printed into a file.
junit_note() { # file
  python3 - "$1" <<'PY'
import re, sys
m = re.search(r": (\d+) tests, (\d+) failures, (\d+) errors, (\d+) skipped", open(sys.argv[1]).read())
if m:
    t, f, e, s = map(int, m.groups())
    print(f"{t} tests, {f + e} failed" + (f", {s} skipped" if s else ""), end="")
PY
}

# The JVM unit tests (android/native/app/src/test); no emulator. Writes their summary line for run_step.
android_unit_tests() {
  local dir=android/native/app/build/test-results/testDebugUnitTest rc=0 status=PASS t0
  t0=$(date +%s)
  # Results of an earlier run must not count. With them gone Gradle also cannot skip the task as up to date.
  rm -rf "$dir" "$OUT/android.unit-line" "$OUT/android.unit-totals" || return 1
  ( cd android/native && ./gradlew --console=plain :app:testDebugUnitTest ) || rc=1
  scripts/junit-totals.py "$dir" --floor "$ANDROID_UNIT_TEST_FLOOR" --label "Android unit tests" > "$OUT/android.unit-totals" || rc=1
  cat "$OUT/android.unit-totals"
  [ $rc = 0 ] || status=FAIL
  printf '%-10s %-5s %5ss (%s)\n' unit-tests "$status" "$(( $(date +%s) - t0 ))" "$(junit_note "$OUT/android.unit-totals")" > "$OUT/android.unit-line"
  return $rc
}

step_android() {
  rm -f "$OUT/android.totals" "$OUT/android.subset"   # an earlier run in the same --out dir
  android_unit_tests || { echo "android: the unit tests failed; the emulator tests did not run"; return 1; }
  local sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
  local emu="$sdk/emulator/emulator" avd="${NATIVE_VERIFY_AVD:-Pixel_6_API_36}"
  [ -x "$emu" ] || emu="$(command -v emulator)"
  echo "attached devices not started by this run (left alone):"
  adb devices | sed -n '2,$p' | grep . | sed 's/^/  /' || true
  local p=5580 port=""
  while [ $p -le 5680 ]; do
    # Release only a lock THIS run took; a failed reserve_port means another
    # live run owns it and its lock must stay.
    if reserve_port "$p"; then
      if port_free "$p" && port_free "$((p + 1))"; then port=$p; break; fi
      release_port "$p"
    fi
    p=$((p + 2))
  done
  [ -n "$port" ] || { echo "no free emulator port in 5580-5680"; return 1; }
  echo "$port" > "$OUT/emulator.port"
  local serial="emulator-$port"
  "$emu" -avd "$avd" -no-window -no-audio -no-boot-anim -no-snapshot -read-only -wipe-data -port "$port" \
    >"$OUT/logs/emulator.log" 2>&1 &
  EMU_PID=$!
  echo "emulator $avd pid $EMU_PID serial $serial"
  # The step runs in a subshell; the parent's cleanup reads this file.
  printf '%s %s\n' "$EMU_PID" "$serial" > "$OUT/emulator.pid"
  local t=0 max="${NATIVE_VERIFY_BOOT_TIMEOUT:-300}"
  sleep 2
  kill -0 "$EMU_PID" 2>/dev/null || { echo "emulator exited early"; tail -5 "$OUT/logs/emulator.log"; return 1; }
  until [ "$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do
    kill -0 "$EMU_PID" 2>/dev/null || { echo "emulator exited early"; tail -5 "$OUT/logs/emulator.log"; return 1; }
    [ $t -lt "$max" ] || { echo "boot timeout after ${max}s"; return 1; }
    sleep 3; t=$((t + 3))
  done
  echo "booted after ${t}s"
  # The write-path gate (WaveFourRealModeTest) broadcasts to a real regtest node. A run that did not take the
  # `node` step starts its own throwaway node here (loopback only, random RPC password, stopped by cleanup) and
  # hands the test its port and credentials as instrumentation arguments. They are never printed.
  local node_args=()
  if [ -z "$NODE_PORT" ] && [ "${NATIVE_VERIFY_ANDROID_NODE:-1}" != 0 ]; then
    local nenv
    nenv="$("$ROOT/scripts/regtest-node.sh" start --run-id "$RUN_ID-android")" || { echo "android: regtest node failed to start"; return 1; }
    echo "$nenv" > "$OUT/android.node-env"
    # shellcheck disable=SC1090
    . "$nenv" || return 1
    NODE_PORT="$CN_NODE_PORT"
    echo "android: throwaway regtest node on 127.0.0.1:$NODE_PORT"
  fi
  if [ -n "$NODE_PORT" ]; then
    adb -s "$serial" reverse "tcp:$NODE_PORT" "tcp:$NODE_PORT"
    node_args=("-Pandroid.testInstrumentationRunnerArguments.node_port=$NODE_PORT"
      "-Pandroid.testInstrumentationRunnerArguments.node_user=${CORE_RPC_USER:-}"
      "-Pandroid.testInstrumentationRunnerArguments.node_pass=${CORE_RPC_PASS:-}"
      "-Pandroid.testInstrumentationRunnerArguments.require_node=1")
  fi
  # A stale screenshot baked into the AVD image makes the test's open() fail with EEXIST.
  adb -s "$serial" shell rm -rf /sdcard/Android/media/com.byteapps.graffito.dev || true
  # The instrumented tests need the hooks-on .so (src/debug/jniLibs). Always
  # rebuild it (cargo is incremental, a no-op when nothing changed) so it
  # cannot be stale after a Rust change. The main .so is untouched.
  scripts/check-bare-clicks.sh || return 1
  scripts/check-bare-launches.sh --self-test && scripts/check-bare-launches.sh || return 1
  python3 scripts/check-android-ids.py --self-test || return 1
  python3 scripts/check-android-ids.py || return 1
  # The cloud backup is off in every build; its test turns both halves of it on.
  local block_lib=() block_app=()
  if [ "${NATIVE_VERIFY_BLOCK_STORE:-0}" = 1 ]; then block_lib=(--block-store); block_app=(-Pgraffito.blockStore=true); fi
  scripts/build-bridge.sh --android --test-hooks ${block_lib[@]+"${block_lib[@]}"} || return 1
  rm -f "$OUT/android.subset"
  local rc=0 cls="" c sub=()
  if [ -n "${NATIVE_VERIFY_ANDROID_TESTS:-}" ]; then
    local IFS=','
    for c in $NATIVE_VERIFY_ANDROID_TESTS; do
      c="$(echo "$c" | tr -d ' ')"; [ -n "$c" ] || continue
      case "$c" in *.*) ;; *) c="com.byteapps.graffito.$c" ;; esac
      cls="${cls:+$cls,}$c"
    done
    unset IFS
    if [ -n "$cls" ]; then
      sub=("-Pandroid.testInstrumentationRunnerArguments.class=$cls")
      echo "android test SUBSET ($(echo "$cls" | tr ',' '\n' | wc -l | tr -d ' ') classes): $cls"
      echo "$cls" | tr ',' '\n' | wc -l | tr -d ' ' > "$OUT/android.subset"
    fi
  else
    echo "android tests: FULL suite"
  fi
  # The device log for the whole run (the core's lines reach it as tag GraffitoCore through RealEnv), kept in
  # logs/: a failed real-mode test otherwise leaves no record of what the shell said (Wave 5A's first run).
  # Our own emulator only (its serial); the reader stops with the run.
  adb -s "$serial" logcat -c 2>/dev/null || true
  adb -s "$serial" logcat -v threadtime > "$OUT/logs/device-logcat.txt" 2>&1 &
  local logcat_pid=$!
  ( cd android/native && ANDROID_SERIAL="$serial" ./gradlew --console=plain ${block_app[@]+"${block_app[@]}"} ${sub[@]+"${sub[@]}"} ${node_args[@]+"${node_args[@]}"} :app:connectedDebugAndroidTest ) || rc=$?
  kill "$logcat_pid" 2>/dev/null || true
  echo "device log: $OUT/logs/device-logcat.txt ($(grep -c GraffitoCore "$OUT/logs/device-logcat.txt" 2>/dev/null || true) core lines)"
  rm -rf "$OUT/shots/android"; mkdir -p "$OUT/shots/android"
  # Gate self-test images (GateSelfTest's deliberately broken screens) go to their own folder, so nobody
  # reviewing the product shots reads a negative control as a regression.
  find android/native/app/build/outputs/connected_android_test_additional_output -name '*.png' ! -path '*/gates/*' \
    -newer "$OUT/emulator.pid" -exec cp {} "$OUT/shots/android/" \; 2>/dev/null || true
  mkdir -p "$OUT/shots/android-gates"
  find android/native/app/build/outputs/connected_android_test_additional_output -name '*.png' -path '*/gates/*' \
    -newer "$OUT/emulator.pid" -exec cp {} "$OUT/shots/android-gates/" \; 2>/dev/null || true
  gate_shots android || rc=1
  # Totals from this run's JUnit XML; a FULL run must also reach the floor. A subset must have run at least one
  # test: Gradle has ended well with none when the emulator went offline.
  local floor=1; [ -s "$OUT/android.subset" ] || floor=$ANDROID_TEST_FLOOR
  rm -f "$OUT/android.totals"
  scripts/junit-totals.py android/native/app/build/outputs/androidTest-results --newer-than "$OUT/emulator.pid" --floor "$floor" \
    > "$OUT/android.totals.full" || rc=1
  cat "$OUT/android.totals.full"
  junit_note "$OUT/android.totals.full" > "$OUT/android.totals"
  return $rc
}

# ---- 7 macos ---------------------------------------------------------------
step_macos() {
  rm -rf "$OUT/shots/macos"; mkdir -p "$OUT/shots/macos"
  SCRATCH="$OUT/macos-scratch" RUN_ID="$RUN_ID" SHOTS_DIR="$OUT/shots/macos" \
    scripts/tests/mac-driver-test.sh || return $?
  gate_shots macos
}

# ---- 8 slint ---------------------------------------------------------------
step_slint() { scripts/render-all.sh "$OUT/shots/slint"; }

# ---- 9 sheets --------------------------------------------------------------
step_sheets() {
  local S="$OUT/sheets" f i=0 page=0 d n
  local spike=() args=() files=() slint=()
  rm -rf "$S"; mkdir -p "$S"
  local html="$S/index.html"
  {
    echo '<!DOCTYPE html><html><head><meta charset="utf-8"><title>Graffito verify '"$RUN_ID"'</title>'
    echo '<style>body{font:14px sans-serif;margin:16px}img{max-width:100%;border:1px solid #ccc;margin:4px 0}</style></head><body>'
    echo "<h1>Run $RUN_ID</h1>"
  } > "$html"
  # Slint: pages of 8
  for f in "$OUT"/shots/slint/screen-*.png; do [ -f "$f" ] && slint+=("$f"); done
  if [ ${#slint[@]} -gt 0 ]; then
    echo "<h2>Slint screens (${#slint[@]})</h2>" >> "$html"
    i=0
    while [ $i -lt ${#slint[@]} ]; do
      page=$((page + 1))
      files=("${slint[@]:$i:8}")
      magick montage -label '%t' "${files[@]}" -tile 4x2 -geometry 320x+8+8 \
        "$S/slint-$page.png" 2>"$OUT/logs/montage.err" || [ -f "$S/slint-$page.png" ]
      echo "<img src=\"slint-$page.png\" alt=\"slint page $page\"><br>" >> "$html"
      i=$((i + 8))
    done
  fi
  # Spike: iOS, macOS, Android side by side
  spike=()
  for d in ios macos android; do
    f="$(ls -1 "$OUT"/shots/$d/*.png "$OUT"/shots/$d/*.jpg 2>/dev/null | head -1 || true)"
    if [ -n "$f" ]; then spike+=("$f"); fi
  done
  if [ ${#spike[@]} -gt 0 ]; then
    for f in "${spike[@]}"; do
      d="$(basename "$(dirname "$f")")"
      args+=(-label "$d" "$f")
    done
    magick montage "${args[@]}" -tile ${#spike[@]}x1 -geometry x640+12+12 \
      "$S/spike.png" 2>>"$OUT/logs/montage.err" || [ -f "$S/spike.png" ]
    { echo "<h2>Spike screenshots (iOS, macOS, Android)</h2><img src=\"spike.png\" alt=\"spike\"><br>"
      echo "<h2>Per-platform files</h2><ul>"; } >> "$html"
    for d in ios macos android slint; do
      n=$( (ls -1 "$OUT"/shots/$d/*.png 2>/dev/null || true) | wc -l | tr -d ' ')
      echo "<li>$d: $n image(s) under ../shots/$d/</li>" >> "$html"
    done
    echo "</ul>" >> "$html"
  fi
  echo "</body></html>" >> "$html"
  ls "$S"
  [ -f "$html" ] && ls "$S"/*.png >/dev/null 2>&1
}

# ---- main ------------------------------------------------------------------
echo "run id $RUN_ID, run dir $OUT"
for s in $ALL_STEPS; do
  run_step "$s"
  # a failed preflight stops everything: do not continue in an unsafe environment
  if [ "$s" = preflight ] && grep -q '^preflight .*FAIL' "$SUMMARY"; then
    for r in $ALL_STEPS; do [ "$r" = preflight ] || printf '%-10s %-5s %5s\n' "$r" SKIP - >> "$SUMMARY"; done
    break
  fi
done
echo; echo "== summary ($SUMMARY) =="; cat "$SUMMARY"
exit $FAILED

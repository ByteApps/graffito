#!/usr/bin/env bash
# Builds the macOS Debug app, runs two instances under the in-process driver
# and checks them. Never touches the real pointer, keyboard or focus; asserts
# that Graffito did not become the frontmost application.
# Env: SCRATCH (default: a fresh temp dir), KEEP=1 to keep it, RUN_ID (prefixes
# the instances' run ids), SHOTS_DIR (copy the screenshots there),
# DERIVED_DATA (default $SCRATCH/derived).
# The app must report hooks enabled (a test-hooks bridge, so that
# GRAFFITO_KEYCHAIN_MEMORY=1 is honoured); the test refuses to go on otherwise.
# Screenshots are only written under GRAFFITO_DRIVER_SHOTS ($SCRATCH/shots),
# or, when unset, the dedicated <socket>.shots directory (never the socket's
# parent); paths outside it are asserted to be refused.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DRV="$ROOT/scripts/mac_driver.py"
SCRATCH="${SCRATCH:-$(mktemp -d "${TMPDIR:-/tmp}/graffito-macdriver.XXXXXX")}"
mkdir -p "$SCRATCH"
DD="${DERIVED_DATA:-$SCRATCH/derived}"
RP="${RUN_ID:+$RUN_ID-}"
# Short socket dir: sun_path is limited to ~104 bytes.
SOCKDIR="$(mktemp -d /tmp/gmd.XXXXXX)"
PIDS=()
fail=0
check() { # name actual expected
  if [ "$2" = "$3" ]; then echo "ok   $1 ($2)"; else echo "FAIL $1: got '$2', want '$3'"; fail=1; fi
}
cleanup() {
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill -0 "$p" 2>/dev/null && kill "$p" 2>/dev/null; done
  rm -rf "$SOCKDIR"
}
trap cleanup EXIT

front() { lsappinfo front 2>/dev/null | head -1; }
front_name() { lsappinfo info -only name "$(front)" 2>/dev/null | head -1; }
# PID of the frontmost app, so the check can tell an instance this test
# started from an unrelated app that happens to share the name.
front_pid() { local a; a="$(front)"; lsappinfo info "${a%:}" 2>/dev/null | sed -n 's/^ *pid = \([0-9][0-9]*\).*/\1/p' | head -1; }
mouse() { python3 - <<'PY'
import ctypes, ctypes.util
cg = ctypes.CDLL(ctypes.util.find_library("CoreGraphics"))
class P(ctypes.Structure): _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double)]
cg.CGEventCreate.restype = ctypes.c_void_p
cg.CGEventCreate.argtypes = [ctypes.c_void_p]
cg.CGEventGetLocation.restype = P
cg.CGEventGetLocation.argtypes = [ctypes.c_void_p]
p = cg.CGEventGetLocation(cg.CGEventCreate(None))
print("%.0f,%.0f" % (p.x, p.y))
PY
}

echo "== bridge (test-hooks) =="
"$ROOT/scripts/ensure-apple-hooks.sh" >"$SCRATCH/bridge.log" 2>&1 &&
  HOOKS_DIR="$("$ROOT/scripts/ensure-apple-hooks.sh" --print-dir)" || { echo "FAIL bridge (see $SCRATCH/bridge.log)"; exit 1; }
echo "== build (Debug, ad hoc) =="
( cd "$ROOT/apple" && xcodegen generate >"$SCRATCH/xcodegen.log" 2>&1 &&
  xcodebuild build -scheme Graffito -destination 'platform=macOS' -configuration Debug \
    -derivedDataPath "$DD" GRAFFITO_FFI_DIR="$HOOKS_DIR" CODE_SIGN_IDENTITY=- CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM= \
    >"$SCRATCH/build.log" 2>&1 ) || { echo "FAIL build (see $SCRATCH/build.log)"; exit 1; }
BIN="$DD/Build/Products/Debug/Graffito.app/Contents/MacOS/Graffito"
[ -x "$BIN" ] || { echo "FAIL no binary at $BIN"; exit 1; }

FRONT_BEFORE="$(front)"; FRONT_BEFORE_NAME="$(front_name)"; MOUSE_BEFORE="$(mouse)"

launch() { # n [extra env...]
  local n=$1; shift
  mkdir -p "$SCRATCH/data$n"
  env GRAFFITO_DRIVER_SHOTS="$SCRATCH/shots" GRAFFITO_DRIVER_SOCKET="$SOCKDIR/$n.sock" GRAFFITO_RUN_ID="${RP}run$n" \
    GRAFFITO_KEYCHAIN_MEMORY=1 APP_DATA_DIR="$SCRATCH/data$n" "$@" \
    "$BIN" >"$SCRATCH/app$n.log" 2>&1 &
  PIDS[$n]=$!
}
# Instance 1: fixture mode on info (tour, info, terms review). Instance 2:
# fixture terms in first-run accept mode.
launch 1 GRAFFITO_FIXTURE=info
launch 2 GRAFFITO_FIXTURE=terms-accept
for n in 1 2; do
  ok=0
  for _ in $(seq 1 100); do
    python3 "$DRV" "$SOCKDIR/$n.sock" ping >/dev/null 2>&1 && { ok=1; break; }
    sleep 0.2
  done
  [ $ok = 1 ] || { echo "FAIL instance $n never answered ping"; tail -5 "$SCRATCH/app$n.log"; exit 1; }
done
# wait until the window and its elements exist
for n in 1 2; do
  for _ in $(seq 1 50); do
    python3 "$DRV" "$SOCKDIR/$n.sock" route >/dev/null 2>&1 && break
    sleep 0.2
  done
done

d() { python3 "$DRV" "$SOCKDIR/$1.sock" "${@:2}"; }
jget() { python3 -c 'import json,sys; print(json.loads(sys.stdin.read()).get(sys.argv[1],""))' "$1"; }

# The in-memory keychain switch must not be silently ignored.
for n in 1 2; do
  if [ "$(d $n ping | jget hooks)" != "True" ]; then
    echo "FAIL instance $n reports test hooks disabled; GRAFFITO_KEYCHAIN_MEMORY would be ignored. Refusing to proceed."
    exit 1
  fi
done
echo "ok   instances report test hooks enabled"
check "run ids differ" "$(d 1 ping | jget run_id)/$(d 2 ping | jget run_id)" "${RP}run1/${RP}run2"
d 1 tree | head -c 600; echo
echo "== native UI tests (info, terms, F14 tour) =="
python3 "$ROOT/scripts/tests/mac_native_ui_test.py" "$SOCKDIR/1.sock" "$SOCKDIR/2.sock" "$SCRATCH/shots" || fail=1
# Fixture switching is not available in a normal (non-fixture) launch: covered by unit tests (LaunchConfig).
echo "== Wave 1 (onboarding): seven fixture screens, then real-mode flows =="
python3 "$ROOT/scripts/tests/mac_w1_test.py" "$SOCKDIR/1.sock" "$BIN" "$SOCKDIR" "$SCRATCH" "$SCRATCH/shots" || fail=1

d 1 screenshot path=shot1.png >/dev/null; d 2 screenshot path="$SCRATCH/shots/shot2.png" >/dev/null
SCRATCH_REAL="$(cd "$SCRATCH" && pwd -P)"
for n in 1 2; do
  [ "$(wc -c <"$SCRATCH/shots/shot$n.png" 2>/dev/null || echo 0)" -gt 2000 ] && echo "ok   screenshot $n $SCRATCH/shots/shot$n.png" \
    || { echo "FAIL screenshot $n"; fail=1; }
done
# Paths outside the shots directory must be refused and write nothing.
ln -s "$SCRATCH_REAL" "$SCRATCH/shots/escape" 2>/dev/null || true
for bad in "$SCRATCH/outside.png" "/tmp/graffito-outside-$$.png" "../up.png" "sub/../../up.png" "escape/viaLink.png" ""; do
  r="$(d 1 screenshot "path=$bad" 2>/dev/null | jget ok)"
  check "refused: '$bad'" "$r" "False"
done
for f in "$SCRATCH/outside.png" "/tmp/graffito-outside-$$.png" "$SCRATCH/up.png" "$SCRATCH/viaLink.png" "$SCRATCH/shots/up.png"; do
  [ ! -e "$f" ] && echo "ok   not written: $f" || { echo "FAIL written: $f"; fail=1; rm -f "$f"; }
done
# A non-socket at GRAFFITO_DRIVER_SOCKET must survive startup (the app refuses).
echo keep > "$SOCKDIR/notasocket"
mkdir -p "$SCRATCH/data3"
GRAFFITO_DRIVER_SHOTS="$SCRATCH/shots" GRAFFITO_DRIVER_SOCKET="$SOCKDIR/notasocket" APP_DATA_DIR="$SCRATCH/data3" "$BIN" >"$SCRATCH/app3.log" 2>&1 &
P3=$!; PIDS[3]=$P3
for _ in $(seq 1 50); do kill -0 "$P3" 2>/dev/null || break; sleep 0.2; done
if kill -0 "$P3" 2>/dev/null; then echo "FAIL instance 3 kept running against a non-socket path"; kill "$P3"; fail=1
else echo "ok   instance 3 refused to start on a non-socket path"; fi
check "non-socket file untouched" "$(cat "$SOCKDIR/notasocket" 2>/dev/null)" "keep"

# Without GRAFFITO_DRIVER_SHOTS the directory is <socket>.shots (0700), not the
# socket's parent: a screenshot next to the socket must be refused.
mkdir -p "$SCRATCH/data4"
GRAFFITO_DRIVER_SOCKET="$SOCKDIR/4.sock" GRAFFITO_RUN_ID="${RP}run4" GRAFFITO_KEYCHAIN_MEMORY=1 \
  APP_DATA_DIR="$SCRATCH/data4" "$BIN" >"$SCRATCH/app4.log" 2>&1 &
PIDS[4]=$!
ok=0; for _ in $(seq 1 100); do python3 "$DRV" "$SOCKDIR/4.sock" ping >/dev/null 2>&1 && { ok=1; break; }; sleep 0.2; done
if [ $ok = 1 ]; then
  SOCKDIR_REAL="$(cd "$SOCKDIR" && pwd -P)"
  check "default shots dir" "$(d 4 ping | jget shots_dir)" "$SOCKDIR_REAL/4.sock.shots"
  check "default shots dir mode" "$(stat -f %Lp "$SOCKDIR/4.sock.shots" 2>/dev/null)" "700"
  check "default dir: in-dir screenshot" "$(d 4 screenshot path=in.png 2>/dev/null | jget ok)" "True"
  check "default dir: sibling of socket refused" "$(d 4 screenshot "path=$SOCKDIR/sibling.png" 2>/dev/null | jget ok)" "False"
  [ ! -e "$SOCKDIR/sibling.png" ] && echo "ok   not written: $SOCKDIR/sibling.png" || { echo "FAIL written: $SOCKDIR/sibling.png"; fail=1; }
  d 4 quit >/dev/null 2>&1
  for _ in $(seq 1 25); do kill -0 "${PIDS[4]}" 2>/dev/null || break; sleep 0.2; done
  kill -0 "${PIDS[4]}" 2>/dev/null && kill "${PIDS[4]}"
else
  echo "FAIL instance 4 never answered ping"; fail=1; kill "${PIDS[4]}" 2>/dev/null
fi

if [ -n "${SHOTS_DIR:-}" ]; then
  mkdir -p "$SHOTS_DIR" && cp "$SCRATCH/shots"/*.png "$SHOTS_DIR/"
fi
FRONT_AFTER="$(front)"; FRONT_AFTER_NAME="$(front_name)"; FRONT_AFTER_PID="$(front_pid)"; MOUSE_AFTER="$(mouse)"
for n in 1 2; do
  [ "$(d $n ping | jget active)" = "False" ] && echo "ok   instance $n not active" || { echo "FAIL instance $n is active"; fail=1; }
done

for n in 1 2; do
  d $n quit >/dev/null 2>&1
  for _ in $(seq 1 25); do kill -0 "${PIDS[$n]}" 2>/dev/null || break; sleep 0.2; done
  if kill -0 "${PIDS[$n]}" 2>/dev/null; then echo "note: instance $n ignored quit, killing PID ${PIDS[$n]}"; kill "${PIDS[$n]}"; fi
done
rm -f "$SOCKDIR"/*.sock

echo "frontmost before: $FRONT_BEFORE_NAME ($FRONT_BEFORE)"
echo "frontmost after:  $FRONT_AFTER_NAME ($FRONT_AFTER)"
echo "mouse before: $MOUSE_BEFORE  after: $MOUSE_AFTER (informational)"
ours=0
for p in "${PIDS[@]:-}"; do [ -n "$p" ] && [ "$p" = "$FRONT_AFTER_PID" ] && ours=1; done
if [ $ours = 1 ]; then echo "FAIL a test instance (pid $FRONT_AFTER_PID) became frontmost"; fail=1
elif [ -z "$FRONT_AFTER_PID" ]; then echo "FAIL could not read the frontmost app's pid"; fail=1
else echo "ok   frontmost app is not a test instance"; fi
for p in "${PIDS[@]:-}"; do kill -0 "$p" 2>/dev/null && { echo "FAIL pid $p still running"; fail=1; }; done
[ $fail = 0 ] && echo "PASS" || echo "FAILED"
echo "scratch: $SCRATCH"
exit $fail

#!/usr/bin/env bash
# Builds the macOS Debug app, runs two instances under the in-process driver
# and checks them. Never touches the real pointer, keyboard or focus; asserts
# that Graffito did not become the frontmost application.
# Env: SCRATCH (default: a fresh temp dir), KEEP=1 to keep it, RUN_ID (prefixes
# the instances' run ids), SHOTS_DIR (copy the screenshots there),
# DERIVED_DATA (default $SCRATCH/derived).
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

echo "== build (Debug, ad hoc) =="
( cd "$ROOT/apple" && xcodegen generate >"$SCRATCH/xcodegen.log" 2>&1 &&
  xcodebuild build -scheme Graffito -destination 'platform=macOS' -configuration Debug \
    -derivedDataPath "$DD" CODE_SIGN_IDENTITY=- CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM= \
    >"$SCRATCH/build.log" 2>&1 ) || { echo "FAIL build (see $SCRATCH/build.log)"; exit 1; }
BIN="$DD/Build/Products/Debug/Graffito.app/Contents/MacOS/Graffito"
[ -x "$BIN" ] || { echo "FAIL no binary at $BIN"; exit 1; }

FRONT_BEFORE="$(front)"; FRONT_BEFORE_NAME="$(front_name)"; MOUSE_BEFORE="$(mouse)"

launch() { # n
  local n=$1
  mkdir -p "$SCRATCH/data$n"
  GRAFFITO_DRIVER_SOCKET="$SOCKDIR/$n.sock" GRAFFITO_RUN_ID="${RP}run$n" \
    GRAFFITO_KEYCHAIN_MEMORY=1 APP_DATA_DIR="$SCRATCH/data$n" \
    "$BIN" >"$SCRATCH/app$n.log" 2>&1 &
  PIDS[$n]=$!
}
launch 1; launch 2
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
    python3 "$DRV" "$SOCKDIR/$n.sock" value id=incrementButton >/dev/null 2>&1 && break
    sleep 0.2
  done
done

d() { python3 "$DRV" "$SOCKDIR/$1.sock" "${@:2}"; }
jget() { python3 -c 'import json,sys; print(json.loads(sys.stdin.read()).get(sys.argv[1],""))' "$1"; }

check "run ids differ" "$(d 1 ping | jget run_id)/$(d 2 ping | jget run_id)" "${RP}run1/${RP}run2"
d 1 tree | head -c 1500; echo
NTAP1=3; NTAP2=5
for _ in $(seq 1 $NTAP1); do d 1 tap id=incrementButton >/dev/null; done
for _ in $(seq 1 $NTAP2); do d 2 tap id=incrementButton >/dev/null; done
MN="abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
d 1 '{"cmd":"type","id":"importField","text":"'"$MN"'"}' >/dev/null
sleep 0.5
check "counter 1" "$(d 1 value id=counterLabel | jget value)" "$NTAP1"
check "counter 2" "$(d 2 value id=counterLabel | jget value)" "$NTAP2"
F1="$(d 1 value id=formatLabel | jget value)"
F2="$(d 2 value id=formatLabel | jget value)"
echo "format 1: $F1"; echo "format 2: $F2"
case "$F1" in *[Mm]nemonic*) echo "ok   format label 1 reports a mnemonic";; *) echo "FAIL format label 1: '$F1'"; fail=1;; esac
case "$F2" in *[Mm]nemonic*) echo "FAIL instance 2 saw the mnemonic"; fail=1;; *) echo "ok   instance 2 unaffected";; esac
check "field 1 text" "$(d 1 value id=importField | jget value)" "$MN"

d 1 screenshot path="$SCRATCH/shot1.png" >/dev/null; d 2 screenshot path="$SCRATCH/shot2.png" >/dev/null
for n in 1 2; do
  [ "$(wc -c <"$SCRATCH/shot$n.png" 2>/dev/null || echo 0)" -gt 2000 ] && echo "ok   screenshot $n $SCRATCH/shot$n.png" \
    || { echo "FAIL screenshot $n"; fail=1; }
done

if [ -n "${SHOTS_DIR:-}" ]; then
  mkdir -p "$SHOTS_DIR" && cp "$SCRATCH/shot1.png" "$SCRATCH/shot2.png" "$SHOTS_DIR/"
fi
FRONT_AFTER="$(front)"; FRONT_AFTER_NAME="$(front_name)"; MOUSE_AFTER="$(mouse)"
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
case "$FRONT_AFTER_NAME" in *Graffito*) echo "FAIL Graffito became frontmost"; fail=1;; *) echo "ok   frontmost app is not Graffito";; esac
for p in "${PIDS[@]:-}"; do kill -0 "$p" 2>/dev/null && { echo "FAIL pid $p still running"; fail=1; }; done
[ $fail = 0 ] && echo "PASS" || echo "FAILED"
echo "scratch: $SCRATCH"
exit $fail

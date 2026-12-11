#!/usr/bin/env bash
# Exercises scripts/regtest-node.sh: two concurrent nodes, run's exit status
# and cleanup, and that nothing started here survives. bash 3.2 safe.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
node="$here/../regtest-node.sh"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/regtest-node-test.XXXXXX")"
env1=""; env2=""
fail() { echo "FAIL: $*" >&2; exit 1; }
cleanup() {
  [ -z "$env1" ] || "$node" stop "$env1" > /dev/null 2>&1 || true
  [ -z "$env2" ] || "$node" stop "$env2" > /dev/null 2>&1 || true
  rm -rf "$scratch"
}
trap cleanup EXIT
getvar() { sed -n "s/^export $2=\(.*\)\$/\1/p" "$1" | tr -d "'"; }

"$node" start --run-id t1 > "$scratch/o1" 2> "$scratch/e1" &
p1=$!
"$node" start --run-id t2 > "$scratch/o2" 2> "$scratch/e2" &
p2=$!
wait "$p1" || { cat "$scratch/e1" >&2; fail "node 1 start"; }
wait "$p2" || { cat "$scratch/e2" >&2; fail "node 2 start"; }
env1="$(cat "$scratch/o1")"; env2="$(cat "$scratch/o2")"
[ "$(wc -l < "$scratch/o1")" -le 1 ] || fail "start printed more than one stdout line"
[ -f "$env1" ] && [ -f "$env2" ] || fail "env files missing"
[ "$(stat -f %Lp "$env1" 2> /dev/null || stat -c %a "$env1")" = 600 ] || fail "env file mode not 0600"
grep -q "$(getvar "$env1" CORE_RPC_PASS)" "$scratch/e1" "$scratch/o1" && fail "password leaked"

d1="$(getvar "$env1" REGTEST_NODE_DATADIR)"; d2="$(getvar "$env2" REGTEST_NODE_DATADIR)"
pid1="$(getvar "$env1" REGTEST_NODE_PID)"; pid2="$(getvar "$env2" REGTEST_NODE_PID)"
port1="$(getvar "$env1" CN_NODE_PORT)"; port2="$(getvar "$env2" CN_NODE_PORT)"
[ "$port1" != "$port2" ] || fail "ports equal ($port1)"
[ "$d1" != "$d2" ] || fail "datadirs equal"
[ "$(getvar "$env1" CN_WATCH_WALLET)" != "$(getvar "$env2" CN_WATCH_WALLET)" ] || fail "watch wallets equal"
for e in "$env1" "$env2"; do
  h="$("$node" cli "$e" getblockcount)"
  [ "$h" = 200 ] || fail "height $h != 200 for $e"
  bal="$("$node" cli "$e" -rpcwallet=testwallet getbalance)"
  awk -v b="$bal" 'BEGIN { exit !(b + 0 > 0) }' || fail "balance not positive: $bal"
  echo "ok: $(basename "$(dirname "$e")") height=$h balance=$bal"
done
echo "ok: ports differ ($port1 vs $port2), pids $pid1 $pid2"

# run: exit status passes through, node and datadir are gone afterwards.
rc=0
"$node" run -- sh -c 'echo "$REGTEST_NODE_DATADIR" > "$1"; echo "$REGTEST_NODE_PID" >> "$1"; exit 7' sh "$scratch/run.info" 2> "$scratch/run.err" || rc=$?
[ "$rc" = 7 ] || fail "run returned $rc, expected 7"
rd="$(sed -n 1p "$scratch/run.info")"; rp="$(sed -n 2p "$scratch/run.info")"
[ ! -e "$rd" ] || fail "run left datadir $rd"
! kill -0 "$rp" 2> /dev/null || fail "run left pid $rp"
echo "ok: run returned 7, pid $rp and datadir removed"

"$node" stop "$env1" 2> /dev/null; "$node" stop "$env2" 2> /dev/null
"$node" stop "$env1" 2> /dev/null   # idempotent
for p in "$pid1" "$pid2"; do ! kill -0 "$p" 2> /dev/null || fail "pid $p still running"; done
[ ! -e "$d1" ] && [ ! -e "$d2" ] || fail "datadirs remain"
env1=""; env2=""
echo "ok: both nodes stopped, no pids or datadirs remain"
# stop must not signal a PID that is not this datadir's bitcoind.
sleep 300 &
sp=$!
fd="$(mktemp -d "${TMPDIR:-/tmp}/regtest-node.XXXXXX")"
{ echo "export REGTEST_NODE_DATADIR='$fd'"; echo "export REGTEST_NODE_PID=$sp"; } > "$fd/node.env"
"$node" stop "$fd/node.env" 2> /dev/null || { kill "$sp" 2> /dev/null; fail "stop on fake env failed"; }
if kill -0 "$sp" 2> /dev/null; then kill "$sp"; echo "ok: stop left an unrelated pid $sp alone"
else fail "stop killed unrelated pid $sp"; fi
[ ! -e "$fd" ] || fail "fake datadir not removed"
echo PASS

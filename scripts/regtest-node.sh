#!/usr/bin/env bash
# Throwaway local Bitcoin Core regtest node, mirroring the "Start a regtest
# Bitcoin Core node" step in .github/workflows/ci.yml (txindex, fallbackfee,
# wallet "testwallet", 200 blocks mined to a bech32m address, CN_* variables).
#
#   regtest-node.sh start [--run-id ID]      print the path of node.env (only)
#   regtest-node.sh stop <env-file>          stop that node, remove its datadir
#   regtest-node.sh run [--run-id ID] -- CMD start, run CMD, always stop
#   regtest-node.sh cli <env-file> ARGS...   bitcoin-cli against that node
#
# stdout is data (the env-file path); diagnostics go to stderr. Override the
# binaries with BITCOIND / BITCOIN_CLI. Loopback regtest only. bash 3.2 safe.
set -euo pipefail

log() { echo "regtest-node: $*" >&2; }
die() { log "error: $*"; exit 1; }

find_bins() {
  BITCOIND="${BITCOIND:-$(command -v bitcoind || true)}"
  BITCOIN_CLI="${BITCOIN_CLI:-$(command -v bitcoin-cli || true)}"
  [ -n "$BITCOIND" ] && [ -x "$BITCOIND" ] || die "bitcoind not found (put it on PATH or set BITCOIND)"
  [ -n "$BITCOIN_CLI" ] && [ -x "$BITCOIN_CLI" ] || die "bitcoin-cli not found (put it on PATH or set BITCOIN_CLI)"
}

port_free() { ! (exec 3<>"/dev/tcp/127.0.0.1/$1") 2> /dev/null; }

pick_port() {
  local p i
  for i in $(seq 200); do
    p=$((20000 + (RANDOM * 32768 + RANDOM) % 30000))
    if port_free "$p"; then echo "$p"; return 0; fi
  done
  return 1
}

START_DATADIR=""
start_abort() {
  local d="$START_DATADIR" p=""
  [ -n "$d" ] || return 0
  START_DATADIR=""
  [ -f "$d/regtest/bitcoind.pid" ] && p="$(cat "$d/regtest/bitcoind.pid" 2> /dev/null || true)"
  if [ -n "$p" ] && owns_pid "$p" "$d"; then
    kill "$p" 2> /dev/null || true
    local i; for i in $(seq 20); do pid_alive "$p" || break; sleep 0.5; done
    pid_alive "$p" && kill -9 "$p" 2> /dev/null || true
  fi
  rm -rf "$d"
}

# True only if $1 is a live bitcoind running with datadir $2 and matching the
# datadir's own pid file (when present).
owns_pid() {
  local pid="$1" d="$2" f="$2/regtest/bitcoind.pid" cmd
  if [ -f "$f" ] && [ "$(cat "$f" 2> /dev/null)" != "$pid" ]; then return 1; fi
  cmd="$(ps -p "$pid" -o command= 2> /dev/null || true)"
  case "$cmd" in *bitcoind*) ;; *) return 1 ;; esac
  case "$cmd" in *"$d"*) ;; *) return 1 ;; esac
  return 0
}

pid_alive() { kill -0 "$1" 2> /dev/null; }

cmd_start() {
  local run_id=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --run-id) [ $# -ge 2 ] || die "--run-id needs a value"; run_id="$2"; shift 2 ;;
      *) die "start: unknown argument $1" ;;
    esac
  done
  find_bins
  [ -n "$run_id" ] || run_id="$(date +%s)-$$-$RANDOM"
  case "$run_id" in *[!A-Za-z0-9._-]*) die "run id may only contain A-Za-z0-9._-" ;; esac
  log "using $("$BITCOIND" --version | head -1)"

  local datadir pass port attempt pid="" ok=0
  datadir="$(mktemp -d "${TMPDIR:-/tmp}/regtest-node.XXXXXX")"
  chmod 700 "$datadir"
  # Until node.env is printed, an interrupt or failure must not leave a
  # daemonised bitcoind behind that nothing can stop.
  START_DATADIR="$datadir"
  trap 'start_abort' EXIT
  trap 'start_abort; exit 130' INT
  trap 'start_abort; exit 143' TERM
  pass="$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
  for attempt in 1 2 3 4 5; do
    port="$(pick_port)" || { rm -rf "$datadir"; die "no free loopback port"; }
    # Credentials live in a 0600 conf file, not on the command line.
    ( umask 077
      {
        echo "regtest=1"
        echo "[regtest]"
        echo "rpcuser=cn"
        echo "rpcpassword=$pass"
        echo "rpcport=$port"
        echo "rpcbind=127.0.0.1"
        echo "rpcallowip=127.0.0.1"
        echo "txindex=1"
        echo "fallbackfee=0.0002"
        echo "listen=0"
        echo "dnsseed=0"
      } > "$datadir/bitcoin.conf" )
    if "$BITCOIND" -regtest -datadir="$datadir" -daemon > "$datadir/start.log" 2>&1 \
       && "$BITCOIN_CLI" -regtest -datadir="$datadir" -rpcwait -rpcwaittimeout=60 getblockcount > /dev/null 2>&1; then
      ok=1; break
    fi
    log "attempt $attempt failed to start on port $port; retrying"
    [ -f "$datadir/regtest/bitcoind.pid" ] && kill "$(cat "$datadir/regtest/bitcoind.pid")" 2> /dev/null || true
    sleep 1
  done
  if [ "$ok" != 1 ]; then
    tail -5 "$datadir/start.log" >&2 || true
    rm -rf "$datadir"; die "bitcoind failed to start"
  fi
  pid="$(cat "$datadir/regtest/bitcoind.pid")"

  local cli=("$BITCOIN_CLI" -regtest -datadir="$datadir" -rpcwait -rpcwaittimeout=60)
  local addr i
  if ! { "${cli[@]}" createwallet testwallet > /dev/null \
      && addr="$("${cli[@]}" -rpcwallet=testwallet getnewaddress "" bech32m)" \
      && "${cli[@]}" generatetoaddress 200 "$addr" > /dev/null; }; then
    kill "$pid" 2> /dev/null || true; sleep 1; rm -rf "$datadir"
    die "node setup (wallet/mining) failed"
  fi
  for i in $(seq 60); do
    "${cli[@]}" getindexinfo txindex 2> /dev/null | grep -q '"synced": true' && break
    sleep 1
  done
  log "height $("${cli[@]}" getblockcount), testwallet $("${cli[@]}" -rpcwallet=testwallet getbalance) BTC, rpc port $port"

  ( umask 077
    {
      echo "export CN_NETWORK=regtest"
      echo "export CN_NODE_HOST=127.0.0.1"
      echo "export CN_NODE_PORT=$port"
      echo "export CORE_RPC_USER=cn"
      echo "export CORE_RPC_PASS=$pass"
      echo "export CN_WATCH_WALLET=cn-watch-$run_id"
      echo "export REGTEST_NODE_DATADIR='$datadir'"
      echo "export REGTEST_NODE_PID=$pid"
    } > "$datadir/node.env" )
  chmod 600 "$datadir/node.env"
  trap - EXIT INT TERM
  START_DATADIR=""
  echo "$datadir/node.env"
}

cmd_stop() {
  [ $# -eq 1 ] || die "usage: stop <env-file>"
  local envf="$1" datadir pid i
  if [ ! -f "$envf" ]; then log "no $envf; nothing to stop"; return 0; fi
  datadir="$(sed -n "s/^export REGTEST_NODE_DATADIR='\(.*\)'\$/\1/p" "$envf")"
  pid="$(sed -n 's/^export REGTEST_NODE_PID=\([0-9][0-9]*\)$/\1/p' "$envf")"
  [ -n "$datadir" ] && [ -n "$pid" ] || die "$envf is not a regtest-node env file"
  case "$(basename "$datadir")" in regtest-node.*) ;; *) die "refusing to remove $datadir" ;; esac
  if pid_alive "$pid" && ! owns_pid "$pid" "$datadir"; then
    log "pid $pid is not the bitcoind of $datadir; not signalling it"
  elif pid_alive "$pid"; then
    find_bins
    "$BITCOIN_CLI" -regtest -datadir="$datadir" -rpcwaittimeout=5 stop > /dev/null 2>&1 || true
    for i in $(seq 60); do pid_alive "$pid" || break; sleep 0.5; done
    if pid_alive "$pid"; then
      log "pid $pid ignored stop; killing it"
      kill "$pid" 2> /dev/null || true
      for i in $(seq 20); do pid_alive "$pid" || break; sleep 0.5; done
      pid_alive "$pid" && { kill -9 "$pid" 2> /dev/null || true; sleep 1; }
    fi
  fi
  rm -rf "$datadir"
  log "stopped pid $pid, removed $datadir"
}

cmd_cli() {
  [ $# -ge 2 ] || die "usage: cli <env-file> <bitcoin-cli args...>"
  local envf="$1" datadir; shift
  [ -f "$envf" ] || die "no such env file: $envf"
  datadir="$(sed -n "s/^export REGTEST_NODE_DATADIR='\(.*\)'\$/\1/p" "$envf")"
  [ -n "$datadir" ] || die "$envf is not a regtest-node env file"
  find_bins
  exec "$BITCOIN_CLI" -regtest -datadir="$datadir" "$@"
}

RUN_ENV=""
run_cleanup() { [ -z "$RUN_ENV" ] || cmd_stop "$RUN_ENV" || true; RUN_ENV=""; }

cmd_run() {
  local args=()
  while [ $# -gt 0 ] && [ "$1" != "--" ]; do args+=("$1"); shift; done
  [ $# -ge 2 ] || die "usage: run [--run-id ID] -- <command...>"
  shift
  trap run_cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  RUN_ENV="$(cmd_start ${args[@]+"${args[@]}"})"
  # shellcheck disable=SC1090
  . "$RUN_ENV"
  local rc=0
  "$@" || rc=$?
  exit "$rc"
}

[ $# -ge 1 ] || die "usage: $0 start|stop|run|cli ..."
sub="$1"; shift
case "$sub" in
  start) cmd_start "$@" ;;
  stop) cmd_stop "$@" ;;
  cli) cmd_cli "$@" ;;
  run) cmd_run "$@" ;;
  *) die "unknown subcommand $sub" ;;
esac

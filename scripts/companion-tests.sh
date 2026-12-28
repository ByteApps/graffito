#!/usr/bin/env bash
# Runs every node test of the web viewer (docs/companion/tests/*.js) and prints
# each file's result. Fails without node, without a test file, or if one fails.
# The .py tests there are left out: they need server.py, a bitcoind node and a
# browser.
set -uo pipefail
cd "$(dirname "$0")/.."
command -v node >/dev/null || { echo "FAIL: node is not installed"; exit 1; }
rc=0 ran=0
for f in docs/companion/tests/*.js; do
  [ -f "$f" ] || continue
  ran=$((ran + 1))
  if out="$(node "$f" 2>&1)"; then
    echo "ok   $f"
  else
    echo "FAIL $f"
    echo "$out" | tail -20
    rc=1
  fi
done
[ "$ran" -gt 0 ] || { echo "FAIL: no test file found"; exit 1; }
exit $rc

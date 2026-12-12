#!/usr/bin/env bash
# Sourced by native-verify.sh: per-port lock dirs shared by all runs; the
# owner PID lives inside. bash 3.2 safe.
PORT_LOCKS="${TMPDIR:-/tmp}/graffito-emulator-ports"
reserve_port() {
  local d="$PORT_LOCKS/$1" owner
  mkdir -p "$PORT_LOCKS" 2>/dev/null
  if mkdir "$d" 2>/dev/null; then echo "$$" > "$d/pid"; return 0; fi
  owner="$(cat "$d/pid" 2>/dev/null || true)"
  if [ -z "$owner" ] || kill -0 "$owner" 2>/dev/null; then return 1; fi
  # stale: owner is dead; take it over atomically via rename-away then mkdir
  rm -rf "$d.stale.$$" && mv "$d" "$d.stale.$$" 2>/dev/null && rm -rf "$d.stale.$$"
  if mkdir "$d" 2>/dev/null; then echo "$$" > "$d/pid"; return 0; fi
  return 1
}
release_port() { rm -rf "$PORT_LOCKS/$1" 2>/dev/null; return 0; }


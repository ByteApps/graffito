#!/usr/bin/env bash
# Sourced: mkdir-based lock with the owner PID inside (same scheme as
# port-locks.sh), for serialising builds that write shared outputs.
#   acquire_dir_lock <lock-dir> <label> [timeout-seconds]
#       waits (default $BUILD_LOCK_TIMEOUT or 1800 s), takes over a lock whose
#       owner process is dead, returns 1 with a message on timeout.
#   release_dir_lock <lock-dir>     only releases a lock this process owns.
# bash 3.2 safe.
acquire_dir_lock() {
  local d="$1" label="$2" timeout="${3:-${BUILD_LOCK_TIMEOUT:-1800}}"
  local waited=0 owner moved told=0
  mkdir -p "$(dirname "$d")" 2>/dev/null
  while :; do
    if mkdir "$d" 2>/dev/null; then echo "$$" > "$d/pid"; return 0; fi
    owner="$(cat "$d/pid" 2>/dev/null || true)"
    if [ -n "$owner" ] && ! kill -0 "$owner" 2>/dev/null; then
      # Stale: owner is dead. Rename the dir away (one taker wins), then
      # claim it. If what we moved belongs to someone else (a taker beat us
      # to it), put it back.
      moved="$d.stale.$$"
      rm -rf "$moved"
      if mv "$d" "$moved" 2>/dev/null; then
        if [ "$(cat "$moved/pid" 2>/dev/null || true)" = "$owner" ]; then
          rm -rf "$moved"
        else
          mv "$moved" "$d" 2>/dev/null || rm -rf "$moved"
        fi
      fi
      continue
    fi
    if [ "$told" = 0 ]; then
      echo "waiting for $label build lock held by pid ${owner:-?} ($d), up to ${timeout}s" >&2
      told=1
    fi
    if [ "$waited" -ge "$timeout" ]; then
      echo "FAIL: timed out after ${timeout}s waiting for $label build lock held by pid ${owner:-?} ($d)" >&2
      return 1
    fi
    sleep 1; waited=$((waited + 1))
  done
}
release_dir_lock() {
  local d="$1"
  [ "$(cat "$d/pid" 2>/dev/null || true)" = "$$" ] && rm -rf "$d"
  return 0
}

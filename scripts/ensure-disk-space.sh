#!/usr/bin/env bash
# Gate: enough free disk before anything builds. A full disk surfaces as
# "No space left on device" deep inside cargo or the emulator, long after a
# run started; on 2026-12-19 a pre-push host check in a fresh worktree filled
# the disk completely, the push failed, and no command could run at all.
#
# Below the floor it first reclaims what is safe to delete: the target/ of
# sibling worktrees whose HEAD is already merged into origin/native-ui and
# that have no uncommitted changes (rebuildable build output). Never this
# worktree, never the one a running native-verify holds the lock for. If that
# is not enough it fails and names the biggest target dirs.
#
# Called by scripts/host-check.sh (so by the pre-push hook),
# scripts/native-verify.sh's preflight and .worktree-setup.
#
# Usage: scripts/ensure-disk-space.sh            # check, reclaim, fail below the floor
#        scripts/ensure-disk-space.sh --dry-run  # list what would be reclaimed
#        scripts/ensure-disk-space.sh --reclaim  # reclaim merged worktrees' target/ even above the floor
# Env:   GRAFFITO_MIN_FREE_GIB (default 20; NATIVE_VERIFY_MIN_FREE_GIB still read)
#        GRAFFITO_RECLAIM=0 turns reclaiming off (NATIVE_VERIFY_RECLAIM still read)
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MIN_GIB="${GRAFFITO_MIN_FREE_GIB:-${NATIVE_VERIFY_MIN_FREE_GIB:-20}}"
RECLAIM="${GRAFFITO_RECLAIM:-${NATIVE_VERIFY_RECLAIM:-1}}"
DRY=0 ALWAYS=0
[ "${1:-}" = "--dry-run" ] && DRY=1
[ "${1:-}" = "--reclaim" ] && ALWAYS=1
[ "${NATIVE_VERIFY_RECLAIM_DRY:-0}" = 1 ] && DRY=1
LOCK_DIR="${NATIVE_VERIFY_LOCK:-/tmp/graffito-native-verify.lock}"

free_gib() { df -Pk "$ROOT" | awk 'NR==2{printf "%d", $4/1048576}'; }

reclaim_merged_targets() {
  local wt branch head held
  held="$(awk '{print $2}' "$LOCK_DIR/run" 2>/dev/null || true)"
  git -C "$ROOT" fetch -q origin native-ui 2>/dev/null || true
  for wt in "$ROOT"/../graffito*/; do
    wt="$(cd "$wt" && pwd)"
    [ "$wt" = "$ROOT" ] && continue
    [ -d "$wt/target" ] || continue
    [ -n "$held" ] && [ "$wt" = "$held" ] && continue
    head="$(git -C "$wt" rev-parse -q --verify HEAD 2>/dev/null)" || continue
    [ -z "$(git -C "$wt" status --porcelain --untracked-files=no 2>/dev/null)" ] || continue
    git -C "$ROOT" merge-base --is-ancestor "$head" origin/native-ui 2>/dev/null || continue
    branch="$(git -C "$wt" rev-parse --abbrev-ref HEAD 2>/dev/null)"
    echo "reclaim: $(du -sk "$wt/target" | awk '{printf "%.1f GiB", $1/1048576}') in $wt/target ($branch, merged)"
    [ "$DRY" = 1 ] || rm -rf "$wt/target"
  done
}

free="$(free_gib)"
echo "free disk  ${free} GiB on the volume of $ROOT (need >= ${MIN_GIB})"
if [ "$DRY" = 1 ]; then reclaim_merged_targets; exit 0; fi
if { [ "$free" -lt "$MIN_GIB" ] || [ "$ALWAYS" = 1 ]; } && [ "$RECLAIM" = 1 ]; then
  reclaim_merged_targets
  free="$(free_gib)"
  echo "free disk  ${free} GiB after reclaiming"
fi
if [ "$free" -lt "$MIN_GIB" ]; then
  echo "FAIL: only ${free} GiB free, need ${MIN_GIB} GiB (override: GRAFFITO_MIN_FREE_GIB)."
  echo "Biggest target dirs:"
  du -sk "$ROOT"/../graffito*/target 2>/dev/null | sort -rn | head -8 \
    | awk '{printf "  %6.1f GiB  %s\n", $1/1048576, $2}'
  echo "Delete the target/ of worktrees you are not using (wt ls; rm -rf ../<worktree>/target)."
  exit 1
fi
exit 0

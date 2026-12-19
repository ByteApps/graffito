#!/usr/bin/env bash
# Turn on the repo's git hooks (scripts/hooks: pre-push runs
# scripts/host-check.sh) for this clone, so a fresh clone gets the push gate
# without anyone remembering a setup step. git never installs hooks on clone,
# so the scripts everyone already runs call this: build-bridge.sh (every
# native build), native-verify.sh preflight, and .worktree-setup (every
# `wt add`). The setting lives in the clone's shared config, so it covers
# every worktree.
#
#   scripts/ensure-git-hooks.sh          # set it when unset; quiet when set
#   scripts/ensure-git-hooks.sh --report # also print the current state
#
# It never overrides a different core.hooksPath someone chose; it warns.
# In CI (CI=true) it does nothing: nothing pushes from there.
set -uo pipefail
[ "${CI:-}" = true ] && exit 0
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1 || exit 0
want=scripts/hooks
cur="$(git -C "$ROOT" config --get core.hooksPath || true)"
if [ -z "$cur" ]; then
  if git -C "$ROOT" config core.hooksPath "$want"; then
    echo "git hooks: enabled $want for this clone (pre-push runs scripts/host-check.sh)"
  else
    echo "WARNING: could not set core.hooksPath; run: git config core.hooksPath $want" >&2
  fi
elif [ "$cur" = "$want" ]; then
  [ "${1:-}" = --report ] && echo "git hooks: $want (pre-push runs scripts/host-check.sh)"
else
  echo "WARNING: core.hooksPath is '$cur', not '$want': the pre-push host check is OFF for this clone." >&2
  echo "         To turn it on: git config core.hooksPath $want" >&2
fi
exit 0

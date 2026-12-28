#!/usr/bin/env bash
# Proves self-tests that build scratch git repos ignore a hook's GIT_DIR: each one runs with GIT_DIR set to a
# decoy repository, and the decoy's config must come out byte-identical. A git hook exports GIT_DIR pointing at
# the real repository, and twice (2026-12-19, 2026-12-20) a self-test under it rewrote the real repo's config.
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
d="$(mktemp -d)"; trap 'rm -rf "${d:?}"' EXIT
env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE git init -q "$d/decoy" || { echo "check-selftest-git-env: cannot make the decoy"; exit 1; }
snap() { cat "$d/decoy/.git/config"; cat "$d/decoy/.git/HEAD"; find "$d/decoy/.git/refs" "$d/decoy/.git/objects" -type f 2>/dev/null | sort; }
before="$(snap)"
bad=0
for t in "scripts/pr-merge-check.sh --self-test" "scripts/sdlc-metrics.py --self-test" "scripts/check-key-review.py --self-test" \
         "scripts/check-pre-push-stamp.sh --self-test"; do
  # shellcheck disable=SC2086
  # It must also run and pass: a self-test that dies before its first git command leaves the decoy alone too.
  case "$t" in *.py*) interp=python3 ;; *) interp=bash ;; esac
  if ! out="$(GIT_DIR="$d/decoy/.git" GIT_INDEX_FILE="$d/decoy/.git/index" "$interp" "$root/"$t 2>&1)" \
     || ! grep -q "self-test ok" <<<"$out"; then
    echo "check-selftest-git-env: $t did not run to 'self-test ok' under a hook's GIT_DIR"; bad=1
  fi
  if [ "$(snap)" != "$before" ]; then
    echo "check-selftest-git-env: $t changed the repository GIT_DIR points at"; bad=1
    rm -rf "$d/decoy"; env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE git init -q "$d/decoy"; before="$(snap)"
  fi
done
[ "$bad" -eq 0 ] && echo "check-selftest-git-env: ok"
exit "$bad"

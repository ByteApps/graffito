#!/usr/bin/env bash
# Proves host-check.sh gives each run its own TMPDIR and removes it: tests name temp folders by process id and
# never delete them, so a reused id failed a push and 340,000 folders piled up. Runs the real host-check.sh from a
# scratch tree whose disk gate is a stub that leaves a folder behind and fails, so no step runs.
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
d="$(mktemp -d)"; trap 'chmod -R u+w "${d:?}"; rm -rf "${d:?}"' EXIT
mkdir -p "$d/tree/scripts" "$d/caller/keep"
cp "$root/scripts/host-check.sh" "$d/tree/scripts/"
cat > "$d/tree/scripts/ensure-disk-space.sh" <<'STUB'
#!/usr/bin/env bash
echo "$TMPDIR" > "$SEEN"
mkdir "$TMPDIR/left-by-a-test-$$" && touch "$TMPDIR/left-by-a-test-$$/file" && chmod a-w "$TMPDIR/left-by-a-test-$$"
exit 1
STUB
chmod +x "$d/tree/scripts/"*.sh
SEEN="$d/seen" TMPDIR="$d/caller" LOG="$d/log" "$d/tree/scripts/host-check.sh" > /dev/null 2>&1
rc=$?
used="$(cat "$d/seen" 2>/dev/null)"
bad=0
fail() { echo "check-host-tmpdir: $1"; bad=1; }
case "$used" in "$d/caller"/?*) ;; *) fail "the run did not get its own folder under the caller's TMPDIR: '$used'" ;; esac
[ "$used" != "$d/caller" ] && [ -e "$used" ] && fail "the run's folder was left behind: $used"
[ "$rc" -eq 1 ] || fail "the exit code was not kept: $rc, want 1"
[ -f "$d/log" ] || fail "the log was removed"
# Where mktemp follows TMPDIR (Linux), a default log made after the export would be removed with the folder.
line() { grep -n "^$1" "$root/scripts/host-check.sh" | head -1 | cut -d: -f1; }
[ "$(line 'LOG=')" -lt "$(line 'export TMPDIR=')" ] || fail "the default log would be inside the folder that is removed"
[ -d "$d/caller/keep" ] || fail "something the run did not create was removed"
# A full disk: the folder cannot be made until the disk gate has freed space.
mkdir "$d/full" && chmod a-w "$d/full"
printf '#!/usr/bin/env bash\nchmod u+w "$FULL"\nexit 1\n' > "$d/tree/scripts/ensure-disk-space.sh"
out="$(FULL="$d/full" TMPDIR="$d/full" LOG="$d/log" "$d/tree/scripts/host-check.sh" 2>/dev/null)"
case "$out" in *"FAIL (disk)"*) ;; *) fail "with a full disk the disk gate did not run before giving up: '$out'" ;; esac
[ "$bad" -eq 0 ] && echo "check-host-tmpdir: ok"
exit "$bad"

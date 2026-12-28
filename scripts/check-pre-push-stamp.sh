#!/usr/bin/env bash
# Proves when scripts/hooks/pre-push may skip the host check: only for exactly the tree, hook, host-check.sh and
# toolchain that passed less than 60 minutes ago. Real `git push`es from a scratch repository to a scratch remote,
# with a fake host-check.sh that counts its runs and a fake rustc and cargo.
#
# Usage: scripts/check-pre-push-stamp.sh [--self-test]     (the same)
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# Run from a git hook, GIT_DIR and friends point at the real repository.
while IFS= read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z0-9_]*\)=.*/\1/p')
unset PRE_PUSH_DRY_RUN PRE_PUSH_MAX_SECONDS
d="$(mktemp -d)"; trap 'rm -rf "${d:?}"' EXIT
export HOME="$d/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
export RUNS="$d/runs" TOOLCHAIN=1.0 CHECK_RC=0 CHECK_DOES=:
mkdir -p "$HOME/.cargo/bin" "$d/r/scripts/hooks"; : > "$RUNS"
for t in rustc cargo; do printf '#!/bin/sh\n[ "$TOOLCHAIN" = none ] && exit 1\necho "%s $TOOLCHAIN"\n' $t > "$HOME/.cargo/bin/$t"; done
cp "$root/scripts/hooks/pre-push" "$d/r/scripts/hooks/"
printf '#!/usr/bin/env bash\necho run >> "$RUNS"\neval "$CHECK_DOES"\nexit "$CHECK_RC"\n' > "$d/r/scripts/host-check.sh"
chmod +x "$HOME/.cargo/bin/"* "$d/r/scripts/host-check.sh" "$d/r/scripts/hooks/pre-push"
cd "$d/r" || exit 1
git init -q . && git init -q --bare "$d/remote" && git remote add origin "$d/remote" || exit 1
git config user.name t; git config user.email t@t; git config commit.gpgsign false; git config core.hooksPath scripts/hooks
echo ignored.txt > .gitignore; echo 1 > code.rs
git add . && git commit -qm one || exit 1
stamp="$d/r/.git/host-check-passed"
bad=0 n=0
# try <name> <ran|skipped> <ok|refused> [refspec]: one real push to a new remote branch
try() {
  local before after out rc=0 ran got
  n=$((n + 1)); before="$(wc -l < "$RUNS")"
  out="$(git push origin "${4:-HEAD}:refs/heads/b$n" 2>&1)" || rc=$?
  after="$(wc -l < "$RUNS")"
  if [ "$((after - before))" -eq 0 ]; then ran=skipped; else ran=ran; fi
  if [ $rc -eq 0 ]; then got=ok; else got=refused; fi
  # A skip must say so, and a run must not claim one.
  case "$ran $out" in skipped*"host check skipped: it passed"*) ;; skipped*) got="$got, silent" ;; *"host check skipped"*) got="$got, says skipped" ;; esac
  if [ "$ran $got" = "$2 $3" ]; then echo "  ok   $1"; else echo "  FAIL $1: want $2 $3, got $ran $got"; printf '%s\n' "$out" | sed 's/^/       /'; bad=1; fi
}
fresh() { rm -rf "$stamp"; try "($1: a new pass)" ran ok; }
no_stamp() { if [ -e "$stamp" ]; then echo "  FAIL $1: a stamp was left"; bad=1; else echo "  ok   $1"; fi; }
stamp_time() { sed -i.bak "s/^time .*/time $1/" "$stamp" && rm -f "$stamp.bak"; }

try "first push runs the check" ran ok
try "the same tree again is skipped" skipped ok
[ -z "$(git status --porcelain)" ] || { echo "  FAIL the stamp is in the work tree"; bad=1; }
rm -f "$stamp"
PRE_PUSH_MAX_SECONDS=-1 try "a slow pass is refused" ran refused
PRE_PUSH_MAX_SECONDS=-1 try "and the next push goes through without a check" skipped ok

echo 2 > code.rs; git commit -qam two; try "another tree" ran ok
git commit -q --allow-empty -m same; try "another commit with the same tree" skipped ok
echo 3 > code.rs; try "a changed file" ran ok; no_stamp "a dirty run leaves no stamp"
git checkout -q code.rs; try "clean again, but only the dirty run passed" ran ok
echo x > new.rs; try "an untracked file" ran ok; rm new.rs
fresh "ignored file"; echo x > ignored.txt; try "an ignored file does not count" skipped ok
fresh "staged"; echo 4 > code.rs; git add code.rs; try "a staged change" ran ok; git reset -q --hard
fresh "assume-unchanged"; git update-index --assume-unchanged code.rs; echo 5 > code.rs
try "a change hidden by assume-unchanged" ran ok; git update-index --no-assume-unchanged code.rs; git checkout -q code.rs
fresh "old commit"; try "a pushed commit that is not HEAD" ran ok HEAD~2; no_stamp "and it leaves no stamp"

CHECK_DOES='echo 6 > code.rs' try "a file changed during the check" ran ok; no_stamp "no stamp when dirty after the run"
git checkout -q code.rs
CHECK_DOES='echo 7 > code.rs; git commit -qam during' try "a commit made during the check" ran ok; no_stamp "no stamp when HEAD moved"

fresh "toolchain"; TOOLCHAIN=1.1 try "another toolchain" ran ok
TOOLCHAIN=none try "no toolchain version" ran ok; no_stamp "and it leaves no stamp"
fresh "59 minutes"; stamp_time "$(($(date +%s) - 3540))"; try "a stamp of 59 minutes" skipped ok
stamp_time "$(($(date +%s) - 3600))"; try "a stamp of 60 minutes" ran ok
stamp_time "$(($(date +%s) + 600))"; try "a stamp from the future" ran ok
for t in "" abc 08 "1 1" 99999999999999999999; do stamp_time "$t"; try "a stamp with the time '$t'" ran ok; done
: > "$stamp"; try "an empty stamp" ran ok
sed -i.bak 1d "$stamp"; rm -f "$stamp.bak"; try "a stamp with a line missing" ran ok
echo more >> "$stamp"; try "a stamp with a line too many" ran ok
rm -f "$stamp"; mkdir "$stamp"; try "a stamp that cannot be read" ran ok; rm -rf "$stamp"
for l in hook check; do fresh "$l"; sed -i.bak "s/^$l .*/$l 0000/" "$stamp"; rm -f "$stamp.bak"; try "another $l hash" ran ok; done
fresh "hook edited"; echo '# x' >> scripts/hooks/pre-push; git commit -qam hook; try "an edited hook" ran ok

# A failure: the old stamp (here one that is too old to skip) must not survive it.
stamp_time 1; CHECK_RC=1 try "a failed check refuses the push" ran refused; no_stamp "a failed check removes the stamp"
try "after a failure the check runs again" ran ok
[ "$bad" -eq 0 ] && echo "check-pre-push-stamp: self-test ok"
exit "$bad"

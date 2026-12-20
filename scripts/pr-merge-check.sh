#!/usr/bin/env bash
# Run before `gh pr merge N`: a PR that changes a workflow file must already contain its base branch's tip.
#
# GitHub's merge refuses to write `.github/workflows/*` with a token that lacks the `workflow` scope ("refusing to
# allow an OAuth App to create or update workflow"). When the PR branch already contains the base tip, the merge
# commit's workflow files equal the PR head's and the merge goes through; when the base moved on, GitHub has to
# compute new workflow contents and refuses (#141, #142 on 2026-12-19). So merge the base into the branch, push,
# and let CI run green before merging.
#
# Usage: scripts/pr-merge-check.sh <pr-number> [repo]      exit 0 = ready, 1 = update the branch first, 2 = could not check
#        A PR GitHub sees as conflicting (mergeStateStatus DIRTY) is refused with exit 1: GitHub runs no CI on it.
#        scripts/pr-merge-check.sh --self-test              the parsing and exit-code paths that need no network
set -euo pipefail
# A failure inside `< <(...)` is invisible to set -e and would exit 1 ("update the branch") with no message.
fail() { echo "pr-merge-check: $*" >&2; exit 2; }

# origin_names_repo <repo>: does origin's URL name github.com[:/]<repo>(.git)?
origin_names_repo() {
  local url
  url="$(git remote get-url origin 2>/dev/null)" || return 1
  # Literal, case-insensitive comparison of the path after an anchored github.com host (GitHub ignores case).
  local path
  case "$url" in
    git@github.com:*) path="${url#git@github.com:}" ;;
    https://github.com/*) path="${url#https://github.com/}" ;;
    https://*@github.com/*) u="${url#https://}"; case "${u%%@*}" in */*) return 1 ;; esac; path="${url#https://*@github.com/}" ;;
    ssh://git@github.com/*) path="${url#ssh://git@github.com/}" ;;
    ssh://git@github.com:[0-9]*/*) path="${url#ssh://git@github.com:}"; path="${path#*/}" ;;
    *) return 1 ;;
  esac
  path="${path%/}"; path="${path%.git}"
  [ "$(printf '%s' "$path" | tr '[:upper:]' '[:lower:]')" = "$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')" ]
}
# has_workflow_file <newline-separated file list>
has_workflow_file() { case $'\n'"$1" in *$'\n.github/workflows/'*) return 0 ;; *) return 1 ;; esac; }

if [ "${1:-}" = "--self-test" ]; then
  # A git hook exports GIT_DIR (and friends) pointing at the REAL repository; under it, `git init` and
  # `git -C <scratch> remote set-url` below would rewrite the real repo's config (core.bare and origin, on
  # 2026-12-20). Scratch repos are built with every GIT_* variable cleared.
  while IFS= read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z_]*\)=.*/\1/p')
  me="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
  t="$(mktemp -d)"; trap 'rm -rf "${t:?}"' EXIT
  bad=0
  expect() { # expect <name> <want-rc> <got-rc>
    if [ "$2" = "$3" ]; then echo "  ok   $1"; else echo "  FAIL $1: want rc $2, got $3"; bad=$((bad + 1)); fi
  }
  rc=0; (cd "$t" && "$me" >/dev/null 2>&1) || rc=$?;                  expect "no argument exits 2" 2 "$rc"
  rc=0; (cd "$t" && "$me" "" >/dev/null 2>&1) || rc=$?;               expect "empty argument exits 2" 2 "$rc"
  git init -q "$t/r" && git -C "$t/r" remote add origin git@github.com:someone/else.git
  rc=0; (cd "$t/r" && "$me" 1 >/dev/null 2>&1) || rc=$?;              expect "wrong origin exits 2" 2 "$rc"
  git -C "$t/r" remote set-url origin https://github.com/ByteApps/graffito-evil.git
  rc=0; (cd "$t/r" && "$me" 1 >/dev/null 2>&1) || rc=$?;              expect "prefix-only origin exits 2" 2 "$rc"
  rc=0; (cd "$t" && "$me" 1 >/dev/null 2>&1) || rc=$?;                expect "no git repo exits 2" 2 "$rc"
  for u in git@github.com:ByteApps/graffito.git https://github.com/ByteApps/graffito.git https://github.com/ByteApps/graffito; do
    git -C "$t/r" remote set-url origin "$u"
    rc=0; (cd "$t/r" && origin_names_repo ByteApps/graffito) || rc=$?;  expect "origin $u accepted" 0 "$rc"
  done
  for u in git@github.com:byteapps/graffito.git ssh://git@github.com/ByteApps/graffito.git ssh://git@github.com:22/ByteApps/graffito.git \
           https://x-access-token@github.com/ByteApps/graffito.git https://github.com/ByteApps/graffito/; do
    git -C "$t/r" remote set-url origin "$u"
    rc=0; (cd "$t/r" && origin_names_repo ByteApps/graffito) || rc=$?;  expect "origin $u accepted" 0 "$rc"
  done
  for u in https://evilgithub.com/ByteApps/graffito.git git@github.com:ByteAppsXgraffito.git https://evil.example/a@github.com/ByteApps/graffito.git; do
    git -C "$t/r" remote set-url origin "$u"
    rc=0; (cd "$t/r" && origin_names_repo ByteApps/graffito) || rc=$?;  expect "origin $u rejected" 1 "$rc"
  done
  rc=0; has_workflow_file $'a.txt\n.github/workflows/ci.yml' || rc=$?;  expect "workflow file found" 0 "$rc"
  rc=0; has_workflow_file $'a.txt\n.github/workflows' || rc=$?;         expect "bare dir name is not a workflow" 1 "$rc"
  rc=0; has_workflow_file $'x/.github/workflows/ci.yml' || rc=$?;        expect "nested path is not a workflow" 1 "$rc"
  # A stubbed gh: DIRTY must be refused (exit 1, naming the base), CLEAN must reach "ready".
  mkdir "$t/bin"
  command -v jq >/dev/null || { echo "pr-merge-check: self-test needs jq"; exit 2; }
  # Fake gh: raw API JSON, filtered through the real jq when --jq is given (as gh does).
  cat >"$t/bin/gh" <<'STUB'
#!/usr/bin/env bash
args="$*"; jq=""; prev=""
for a in "$@"; do [ "$prev" = "--jq" ] && jq="$a"; prev="$a"; done
emit() { if [ -n "$jq" ]; then printf '%s' "$1" | jq -r "$jq"; else printf '%s\n' "$1"; fi; }
n=0; [ -f "$STATEDIR/n" ] && n="$(cat "$STATEDIR/n")"
case "$args" in
  *mergeStateStatus*)
    n=$((n + 1)); echo "$n" >"$STATEDIR/n"
    st="$FAKE_STATE"; mg="$FAKE_MERGEABLE"
    if [ "$n" -le "${FAKE_UNKNOWN_FOR:-0}" ]; then st=UNKNOWN; mg=UNKNOWN; fi
    emit "{\"mergeStateStatus\":\"$st\",\"mergeable\":\"$mg\",\"baseRefName\":\"release-x\"}" ;;
  *baseRefName*) emit '{"baseRefName":"native-ui","headRefName":"some-branch","isCrossRepository":false}' ;;
  "api"*) emit '[{"filename":"README.md"}]' ;;
esac
STUB
  chmod +x "$t/bin/gh"
  git -C "$t/r" remote set-url origin git@github.com:ByteApps/graffito.git
  out="$t/out"; export STATEDIR="$t/state"; mkdir "$STATEDIR"; export PR_MERGE_CHECK_SLEEP=0
  reset() { rm -f "$STATEDIR/n"; }
  rc=0; (cd "$t/r" && PATH="$t/bin:$PATH" FAKE_STATE=DIRTY FAKE_MERGEABLE=MERGEABLE "$me" 7 >"$out" 2>&1) || rc=$?
  expect "DIRTY exits 1" 1 "$rc"
  rc=0; [ "$(grep -ci 'merge release-x into' "$out" || true)" -ge 1 ] || rc=1;  expect "DIRTY message names the real base" 0 "$rc"
  rc=0; (cd "$t/r" && PATH="$t/bin:$PATH" FAKE_STATE=CLEAN FAKE_MERGEABLE=MERGEABLE "$me" 7 >"$out" 2>&1) || rc=$?
  expect "CLEAN with no workflow change is ready" 0 "$rc"
  reset; rc=0; (cd "$t/r" && PATH="$t/bin:$PATH" FAKE_STATE=CLEAN FAKE_MERGEABLE=MERGEABLE FAKE_UNKNOWN_FOR=2 "$me" 7 >"$out" 2>&1) || rc=$?
  expect "UNKNOWN twice, then CLEAN, is ready" 0 "$rc"
  reset; rc=0; (cd "$t/r" && PATH="$t/bin:$PATH" FAKE_STATE=CLEAN FAKE_MERGEABLE=MERGEABLE FAKE_UNKNOWN_FOR=99 "$me" 7 >"$out" 2>&1) || rc=$?
  expect "UNKNOWN for good exits 2, never ready" 2 "$rc"
  rc=0; [ "$(grep -c 'could not check yet' "$out" || true)" -ge 1 ] || rc=1;  expect "UNKNOWN message says could not check yet" 0 "$rc"
  reset; rc=0; (cd "$t/r" && PATH="$t/bin:$PATH" FAKE_STATE=DIRTY FAKE_MERGEABLE=UNKNOWN FAKE_UNKNOWN_FOR=0 "$me" 7 >"$out" 2>&1) || rc=$?
  expect "DIRTY with mergeable UNKNOWN is refused at once" 1 "$rc"
  rc=0; (cd "$t/r" && PATH="$t/bin:$PATH" FAKE_STATE=UNKNOWN FAKE_MERGEABLE=CONFLICTING "$me" 7 >"$out" 2>&1) || rc=$?
  expect "mergeable CONFLICTING exits 1" 1 "$rc"
  [ "$bad" -eq 0 ] || { echo "pr-merge-check: self-test FAIL ($bad)"; exit 1; }
  echo "pr-merge-check: self-test ok"; exit 0
fi

pr="${1:-}"; repo="${2:-ByteApps/graffito}"
# Pathspecs below are relative to the current directory; from a subfolder `-- .github/workflows` matches nothing.
top="$(git rev-parse --show-toplevel 2>/dev/null)" && cd "$top"
[ -n "$pr" ] || fail "usage: scripts/pr-merge-check.sh <pr-number> [repo] | --self-test"
origin_names_repo "$repo" || fail "origin ($(git remote get-url origin 2>/dev/null || echo 'none')) does not name $repo; run this from a clone of $repo"
# GitHub runs no CI on a conflicting PR and its merge would fail, so "ready" would be false.
# Right after a push GitHub computes mergeability lazily: UNKNOWN means "not yet", never "ready". Re-poll 5 times.
tries=0
while :; do
  ms="$(gh pr view "$pr" -R "$repo" --json mergeStateStatus,mergeable,baseRefName --jq '.mergeStateStatus+" "+.mergeable+" "+.baseRefName')" \
    || fail "could not read the merge state of #$pr in $repo"
  read -r mstate mmerge mbase <<<"$ms"
  if [ "$mstate" = "DIRTY" ] || [ "${mmerge:-}" = "CONFLICTING" ]; then
    echo "pr-merge-check: #$pr conflicts with its base (GitHub: $mstate $mmerge). Merge ${mbase:-the base branch} into the branch, push, and wait for CI; GitHub runs no CI on a conflicting PR." >&2
    exit 1
  fi
  case " $mstate $mmerge " in *" UNKNOWN "*|*"  "*) ;; *) break ;; esac
  tries=$((tries + 1))
  [ "$tries" -lt 5 ] || fail "#$pr: GitHub has not computed the merge state yet ($mstate $mmerge); could not check yet, try again in a minute"
  sleep "${PR_MERGE_CHECK_SLEEP:-5}"
done
# A fork's head branch is not on origin, and a same-named origin branch would be compared instead.
refs="$(gh pr view "$pr" -R "$repo" --json baseRefName,headRefName,isCrossRepository --jq '.baseRefName+" "+.headRefName+" "+(.isCrossRepository|tostring)')" \
  || fail "could not read #$pr in $repo (number, auth or network)"
read -r base head cross <<<"$refs"
[ "${cross:-}" = "false" ] || fail "#$pr comes from a fork; merge-check it by hand (its head is not on origin)"
[ -n "${base:-}" ] && [ -n "${head:-}" ] || fail "#$pr in $repo has no base or head branch"
# Paginate: `gh pr view --json files` stops at 100 files. Read into a variable, not `| grep -q`: under pipefail a
# grep that exits at the first match SIGPIPEs the producer and the pipeline reads as a failure.
# A rename out of .github/workflows/ shows only the new name as `filename`; previous_filename names the old path.
files="$(gh api --paginate "repos/$repo/pulls/$pr/files" --jq '.[] | .filename, (.previous_filename // empty)')" \
  || fail "could not list the files of #$pr"
if ! has_workflow_file "$files"; then
  echo "pr-merge-check: #$pr changes no workflow file; ready"
  exit 0
fi
git fetch -q origin "$base" "$head" || fail "could not fetch $base and $head from origin (network, auth, or a fork's branch)"
git rev-parse -q --verify "origin/$head^{commit}" >/dev/null || fail "origin/$head does not exist"
# is-ancestor: 0 = yes, 1 = no, anything else = git failed
rc=0; git merge-base --is-ancestor "origin/$base" "origin/$head" || rc=$?
case "$rc" in
  0) echo "pr-merge-check: #$pr changes a workflow and contains origin/$base; ready"; exit 0 ;;
  1) ;;
  *) fail "git merge-base --is-ancestor failed (rc $rc)" ;;
esac
# Behind, but GitHub only has to write new workflow contents if the base changed a workflow file too (#143 merged
# while behind a docs-only commit).
mb="$(git merge-base "origin/$base" "origin/$head")" || fail "no merge base between origin/$base and origin/$head"
moved="$(git diff --name-only "$mb" "origin/$base" -- ':/.github/workflows')" || fail "git diff of origin/$base failed"
if [ -z "$moved" ]; then
  echo "pr-merge-check: #$pr is behind origin/$base, but origin/$base changed no workflow file since; ready"
  exit 0
fi
echo "pr-merge-check: #$pr changes a workflow, and origin/$base changed $(echo "$moved" | tr '\n' ' ')since $head split off. Merge origin/$base into $head, push, wait for green CI, then merge." >&2
exit 1

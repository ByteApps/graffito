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
set -euo pipefail
pr="$1"; repo="${2:-ByteApps/graffito}"
# A failure inside `< <(...)` is invisible to set -e and would exit 1 ("update the branch") with no message.
fail() { echo "pr-merge-check: $*" >&2; exit 2; }
refs="$(gh pr view "$pr" -R "$repo" --json baseRefName,headRefName --jq '.baseRefName+" "+.headRefName')" \
  || fail "could not read #$pr in $repo (number, auth or network)"
read -r base head <<<"$refs"
[ -n "${base:-}" ] && [ -n "${head:-}" ] || fail "#$pr in $repo has no base or head branch"
# Paginate: `gh pr view --json files` stops at 100 files. Read into a variable, not `| grep -q`: under pipefail a
# grep that exits at the first match SIGPIPEs the producer and the pipeline reads as a failure.
files="$(gh api --paginate "repos/$repo/pulls/$pr/files" --jq '.[].filename')" \
  || fail "could not list the files of #$pr"
case $'\n'"$files" in
  *$'\n.github/workflows/'*) ;;
  *)
    echo "pr-merge-check: #$pr changes no workflow file; ready"
    exit 0
    ;;
esac
git fetch -q origin "$base" "$head" || fail "could not fetch $base and $head from origin (network, auth, or a fork's branch)"
git rev-parse -q --verify "origin/$head^{commit}" >/dev/null || fail "origin/$head does not exist"
if git merge-base --is-ancestor "origin/$base" "origin/$head"; then
  echo "pr-merge-check: #$pr changes a workflow and contains origin/$base; ready"
  exit 0
fi
# Behind, but GitHub only has to write new workflow contents if the base changed a workflow file too (#143 merged
# while behind a docs-only commit).
mb="$(git merge-base "origin/$base" "origin/$head")" || fail "no merge base between origin/$base and origin/$head"
moved="$(git diff --name-only "$mb" "origin/$base" -- .github/workflows)"
if [ -z "$moved" ]; then
  echo "pr-merge-check: #$pr is behind origin/$base, but origin/$base changed no workflow file since; ready"
  exit 0
fi
echo "pr-merge-check: #$pr changes a workflow, and origin/$base changed $(echo "$moved" | tr '\n' ' ')since $head split off. Merge origin/$base into $head, push, wait for green CI, then merge." >&2
exit 1

#!/usr/bin/env bash
# Watch the CI run of a PR to its end and print a result an agent can act on.
#
# Usage: scripts/ci-watch.sh <pr-number> [repo]
#        scripts/ci-watch.sh --self-test      every outcome against a stubbed `gh`
# Exit:  0 CI green | 1 CI failed (failed jobs, key lines and log tails are printed) | 2 usage or `gh` error
#        3 the PR conflicts with its base (GitHub runs no CI on it) | 4 no CI run for the head sha within 10 min
#        5 infrastructure (cancelled run, runner shortage): rerun with `gh run rerun <id> --failed`
# Tunables for the self-test: CI_WATCH_POLL (seconds between polls, 60), CI_WATCH_WAIT (seconds to wait for a run, 600).
set -euo pipefail

KEY_RE='FAIL|error:|error\[|panicked at|assertion|key-review:|host check:|FAILED|Test.*failed'

die() { echo "ci-watch: $*" >&2; exit 2; }

# is_infra <log text>: did the job die from a runner shortage rather than from code?
is_infra() { case "$1" in *"not acquired by Runner"*|*"lost communication with the server"*) return 0 ;; *) return 1 ;; esac; }

watch() {
  local pr="${1:-}" repo="${2:-ByteApps/graffito}"
  [ -n "$pr" ] || die "usage: scripts/ci-watch.sh <pr-number> [repo] | --self-test"
  local poll="${CI_WATCH_POLL:-60}" wait_max="${CI_WATCH_WAIT:-600}"
  local info sha branch state
  info="$(gh pr view "$pr" -R "$repo" --json headRefOid,headRefName,mergeStateStatus \
    --jq '.headRefOid+" "+.headRefName+" "+.mergeStateStatus')" || die "could not read #$pr in $repo (number, auth or network)"
  read -r sha branch state <<<"$info"
  [ -n "${sha:-}" ] && [ -n "${branch:-}" ] || die "#$pr in $repo has no head sha or branch"
  local s7="${sha:0:7}"
  conflict() {
    echo "ci-watch: #$pr CONFLICTING: merge native-ui into the branch; GitHub runs no CI on a conflicting PR"
    exit 3
  }
  [ "$state" != "DIRTY" ] || conflict

  # Wait for a CI run on exactly this sha.
  local waited=0 run="" status="" conclusion="" line
  while :; do
    line="$(gh run list -R "$repo" --branch "$branch" --json databaseId,headSha,workflowName,status,conclusion \
      --jq ".[] | select(.workflowName==\"CI\" and .headSha==\"$sha\") | \"\\(.databaseId) \\(.status) \\(.conclusion)\"" | head -n 1)" \
      || die "could not list runs of $branch"
    if [ -n "$line" ]; then read -r run status conclusion <<<"$line"; break; fi
    [ "$waited" -lt "$wait_max" ] || {
      echo "ci-watch: #$pr $s7 no CI run for this sha after ${wait_max}s on branch $branch (is the push done? is the PR conflicting?)"; exit 4; }
    sleep "$poll"; waited=$((waited + poll))
    state="$(gh pr view "$pr" -R "$repo" --json mergeStateStatus --jq '.mergeStateStatus')" || die "could not re-read #$pr"
    [ "$state" != "DIRTY" ] || conflict
  done

  # Poll until the run completes.
  while [ "$status" != "completed" ]; do
    sleep "$poll"
    line="$(gh run view "$run" -R "$repo" --json status,conclusion --jq '.status+" "+.conclusion')" || die "could not read run $run"
    read -r status conclusion <<<"$line"
  done
  echo "ci-watch: #$pr $s7 run=$run $conclusion"
  case "$conclusion" in
    success) exit 0 ;;
    cancelled) echo "ci-watch: run $run was cancelled: infrastructure, rerun with \`gh run rerun $run --failed\`"; exit 5 ;;
  esac

  # Failed: report each job that is neither success nor skipped.
  local jobs jid jconc jname log steps keys infra=0 code=0
  jobs="$(gh run view "$run" -R "$repo" --json jobs \
    --jq '.jobs[] | select(.conclusion!="success" and .conclusion!="skipped") | "\(.databaseId)\t\(.conclusion)\t\(.name)"')" \
    || die "could not read the jobs of run $run"
  while IFS=$'\t' read -r jid jconc jname; do
    [ -n "$jid" ] || continue
    echo "== job: $jname ($jconc, id $jid)"
    steps="$(gh run view "$run" -R "$repo" --json jobs \
      --jq ".jobs[] | select(.databaseId==$jid) | .steps[] | select(.conclusion==\"failure\") | .name" || true)"
    echo "failed steps: ${steps:-none recorded}" | tr '\n' ' '; echo
    log="$(gh run view "$run" -R "$repo" --log-failed --job "$jid" 2>&1 || true)"
    if [ "$jconc" = "cancelled" ] || is_infra "$log"; then
      echo "infrastructure: runner shortage or lost runner, not a code failure"; infra=$((infra + 1)); continue
    fi
    code=$((code + 1))
    keys="$(grep -E "$KEY_RE" <<<"$log" | head -n 40 || true)"
    echo "-- key lines:"; printf '%s\n' "${keys:-(none matched)}"
    echo "-- last 60 lines of the failed-step log:"; printf '%s\n' "$log" | tail -n 60
  done <<<"$jobs"
  if [ "$code" -eq 0 ] && [ "$infra" -gt 0 ]; then
    echo "ci-watch: #$pr run $run failed from infrastructure only: rerun with \`gh run rerun $run --failed\`"; exit 5
  fi
  echo "ci-watch: #$pr run $run failed in $code job(s); reproduce locally (scripts/host-check.sh, scripts/native-verify.sh), fix, push, rerun ci-watch"
  exit 1
}

selftest() {
  # A git hook exports GIT_DIR (and friends); clear them all, as pr-merge-check.sh does.
  while IFS= read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z_]*\)=.*/\1/p')
  local me t bad=0
  me="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
  t="$(mktemp -d)"; trap 'rm -rf "${t:?}"' EXIT
  mkdir "$t/bin"
  # Fake gh: the case is chosen by $FAKE; it answers the --jq output forms ci-watch asks for.
  cat >"$t/bin/gh" <<'STUB'
#!/usr/bin/env bash
args="$*"
SHA=0123456789abcdef0123456789abcdef01234567
case "$args" in
  "pr view"*"headRefOid"*)
    if [ "$FAKE" = conflict ]; then echo "$SHA agent/x DIRTY"; else echo "$SHA agent/x CLEAN"; fi ;;
  "pr view"*"mergeStateStatus"*) echo CLEAN ;;
  "run list"*)
    case "$FAKE" in
      norun) ;;
      *) echo "777 completed $CONC" ;;
    esac ;;
  "run view"*"--log-failed"*)
    case "$FAKE" in
      code) printf 'compiling\nrunning tests\ntest foo ... FAILED\nhost check: FAIL (core tests)\nkey-review: graffito-core/src/x.rs needs a Key-Review commit\n' ;;
      infra) echo "The job was not acquired by Runner of type hosted" ;;
    esac ;;
  "run view"*"--json jobs"*"steps"*) echo "Core tests" ;;
  "run view"*"--json jobs"*)
    case "$FAKE" in
      code) printf '11\tfailure\tCore crates (Linux)\n' ;;
      infra) printf '12\tfailure\tMac app\n' ;;
    esac ;;
  "run view"*"--json status"*) echo "completed $CONC" ;;
esac
STUB
  chmod +x "$t/bin/gh"
  run() { # run <name> <FAKE> <CONC> <want-rc> [want-text]
    local out rc=0
    out="$(PATH="$t/bin:$PATH" FAKE="$2" CONC="$3" CI_WATCH_POLL=0 CI_WATCH_WAIT=0 bash "$me" 5 2>&1)" || rc=$?
    if [ "$rc" != "$4" ]; then echo "  FAIL $1: want rc $4, got $rc"; bad=$((bad + 1)); return; fi
    if [ -n "${5:-}" ] && [ "$(grep -cF -- "$5" <<<"$out" || true)" -eq 0 ]; then
      echo "  FAIL $1: output lacks '$5'"; bad=$((bad + 1)); return; fi
    echo "  ok   $1"
  }
  run "success exits 0" ok success 0 "ci-watch: #5 0123456 run=777 success"
  run "code failure exits 1 with key lines" code failure 1 "host check: FAIL (core tests)"
  run "code failure names the job" code failure 1 "Core crates (Linux)"
  run "code failure prints the key-review line" code failure 1 "key-review: graffito-core/src/x.rs"
  run "code failure prints the failed step" code failure 1 "failed steps: Core tests"
  run "conflict exits 3" conflict none 3 "CONFLICTING: merge native-ui into the branch"
  run "no run exits 4" norun none 4 "no CI run for this sha"
  run "runner shortage exits 5" infra failure 5 "gh run rerun 777 --failed"
  run "cancelled run exits 5" ok cancelled 5 "was cancelled"
  [ "$bad" -eq 0 ] || { echo "ci-watch: self-test FAIL ($bad)"; exit 1; }
  echo "ci-watch: self-test ok"; exit 0
}

case "${1:-}" in
  --self-test) selftest ;;
  *) watch "$@" ;;
esac

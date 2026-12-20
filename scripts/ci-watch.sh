#!/usr/bin/env bash
# Watch the CI run of a PR to its end and print a result an agent can act on.
#
# Usage: scripts/ci-watch.sh <pr-number> [repo]
#        scripts/ci-watch.sh --self-test      every outcome against a stubbed `gh`
# Exit:  0 CI green (or neutral/skipped, with a note)
#        1 CI failed: failed jobs, steps, key lines and log tails are printed (a job past timeout-minutes counts)
#        2 usage or `gh` error
#        3 the PR conflicts with its base (GitHub runs no CI on it)
#        4 no CI run for the head sha within 10 minutes
#        5 infrastructure or workflow level, not code: a cancelled run or job, a runner shortage, startup_failure,
#          a run still queued past CI_WATCH_RUN_MAX. Rerun with `gh run rerun <id> --failed` where it says so.
#        6 the run is still in progress after CI_WATCH_RUN_MAX minutes: check again later
#        7 the run needs a person to approve it (action_required)
# Tunables: CI_WATCH_RUN_MAX (minutes to wait for a run to finish, default 150: the longest job is 100 min plus queue
#           time), CI_WATCH_POLL (seconds between polls, default 60), CI_WATCH_WAIT (seconds to wait for a run to
#           appear, default 600).
#
# Runner shortage evidence: GitHub reports it as a JOB ANNOTATION ("The job was not acquired by Runner of type hosted
# even after multiple attempts"), on a job with conclusion cancelled and no steps at all, while the RUN's conclusion is
# failure. Captured from a real run: scripts/tests/fixtures/ci-watch/shortage-annotations.json (run 49660886497, job
# 152958860321). "lost communication with the server" and "exceeded the maximum execution time" are GitHub's documented
# annotation texts, NOT captured here (unverified). A job superseded by a newer run of the same concurrency group
# carries "Canceling since a higher priority waiting request" (superseded-annotations.json, run 50636451826).
set -euo pipefail

KEY_RE='FAIL|error:|error\[|panicked at|assertion|key-review:|host check:|FAILED|Test.*failed'

die() { echo "ci-watch: $*" >&2; exit 2; }

# classify_job <annotations text> <job conclusion>  ->  timeout | shortage | superseded | cancelled | code
classify_job() {
  case "$1" in *"exceeded the maximum execution time"*) echo timeout; return ;; esac
  case "$1" in *"not acquired by Runner"*|*"lost communication with the server"*) echo shortage; return ;; esac
  case "$1" in *"higher priority waiting request"*) echo superseded; return ;; esac
  if [ "$2" = "cancelled" ]; then echo cancelled; else echo code; fi
}

watch() {
  local pr="${1:-}" repo="${2:-ByteApps/graffito}"
  [ -n "$pr" ] || die "usage: scripts/ci-watch.sh <pr-number> [repo] | --self-test"
  local poll="${CI_WATCH_POLL:-60}" wait_max="${CI_WATCH_WAIT:-600}" run_max=$(( ${CI_WATCH_RUN_MAX:-150} * 60 ))
  local sha="" branch="" state="" mergeable="" base="" s7 info
  read_pr() {
    info="$(gh pr view "$pr" -R "$repo" --json headRefOid,headRefName,mergeStateStatus,mergeable,baseRefName \
      --jq '[.headRefOid,.headRefName,.mergeStateStatus,.mergeable,.baseRefName]|join(" ")')" \
      || die "could not read #$pr in $repo (number, auth or network)"
    read -r sha branch state mergeable base <<<"$info"
    [ -n "${sha:-}" ] && [ -n "${branch:-}" ] || die "#$pr in $repo has no head sha or branch"
    base="${base:-native-ui}"; s7="${sha:0:7}"
  }
  check_conflict() {
    if [ "$state" = "DIRTY" ] || [ "${mergeable:-}" = "CONFLICTING" ]; then
      echo "ci-watch: #$pr CONFLICTING: merge $base into the branch; GitHub runs no CI on a conflicting PR"
      exit 3
    fi
  }
  read_pr

  while :; do   # one pass per head sha; a cancelled run replaced by a newer push loops back with the new sha
    check_conflict
    # Wait for a CI run on exactly this sha.
    local start=$SECONDS run="" status="" conclusion="" lines line
    while :; do
      lines="$(gh run list -R "$repo" --branch "$branch" --json databaseId,headSha,workflowName,status,conclusion \
        --jq ".[] | select(.workflowName==\"CI\" and .headSha==\"$sha\") | \"\\(.databaseId) \\(.status) \\(.conclusion // \"\")\"")" \
        || die "could not list runs of $branch"
      line="${lines%%$'\n'*}"
      if [ -n "$line" ]; then read -r run status conclusion <<<"$line"; break; fi
      [ $((SECONDS - start)) -lt "$wait_max" ] || {
        echo "ci-watch: #$pr $s7 no CI run for this sha after ${wait_max}s on branch $branch (is the push done? is the PR conflicting?)"; exit 4; }
      sleep "$poll"
      local old="$sha"; read_pr
      if [ "$sha" != "$old" ]; then echo "ci-watch: #$pr head moved to $s7 while waiting"; continue 2; fi
      check_conflict
    done

    # Poll until the run completes, within CI_WATCH_RUN_MAX.
    start=$SECONDS
    while [ "$status" != "completed" ]; do
      if [ $((SECONDS - start)) -ge "$run_max" ]; then
        case "$status" in
          queued|waiting|pending|requested)
            echo "ci-watch: #$pr $s7 run=$run still $status after $((run_max / 60)) min: no runner picked it up (infrastructure); rerun with \`gh run rerun $run\` or check again later"; exit 5 ;;
          *) echo "ci-watch: #$pr $s7 run=$run still running ($status) after $((run_max / 60)) min; check again later with scripts/ci-watch.sh $pr"; exit 6 ;;
        esac
      fi
      sleep "$poll"
      line="$(gh run view "$run" -R "$repo" --json status,conclusion --jq '.status+" "+(.conclusion // "")')" || die "could not read run $run"
      read -r status conclusion <<<"$line"
    done
    echo "ci-watch: #$pr $s7 run=$run $conclusion"
    case "$conclusion" in
      success) exit 0 ;;
      neutral|skipped) echo "ci-watch: run $run ended $conclusion: no check failed, nothing ran to completion; treating as passed"; exit 0 ;;
      startup_failure) echo "ci-watch: run $run did not start (startup_failure): the workflow file is invalid or GitHub failed; check the run page and .github/workflows, rerun with \`gh run rerun $run\`"; exit 5 ;;
      action_required) echo "ci-watch: run $run needs a person to approve it (action_required); nothing to fix in code"; exit 7 ;;
      cancelled)
        local was="$sha"; read_pr
        if [ "$sha" != "$was" ]; then
          echo "ci-watch: #$pr a newer push replaced this run (head ${was:0:7} -> $s7); watching the new head"
          continue
        fi
        echo "ci-watch: run $run was cancelled and the head did not change: infrastructure or a manual cancel, rerun with \`gh run rerun $run --failed\`"; exit 5 ;;
      timed_out) echo "ci-watch: run $run timed out (timed_out)" ;;
      failure) ;;
      *) echo "ci-watch: run $run ended with unrecognized conclusion '$conclusion'; see the run page"; exit 5 ;;
    esac

    # Failed: report each job that is neither success nor skipped.
    local jobs jid jconc jname log steps keys ann kind code=0 infra=0
    jobs="$(gh run view "$run" -R "$repo" --json jobs \
      --jq '.jobs[] | select(.conclusion!="success" and .conclusion!="skipped") | "\(.databaseId)\t\(.conclusion)\t\(.name)"')" \
      || die "could not read the jobs of run $run"
    while IFS=$'\t' read -r jid jconc jname; do
      [ -n "$jid" ] || continue
      echo "== job: $jname ($jconc, id $jid)"
      # A job that never got a runner has no step log; GitHub puts the reason in the job's annotations.
      ann="$(gh api "repos/$repo/check-runs/$jid/annotations" 2>/dev/null || true)"
      kind="$(classify_job "$ann" "$jconc")"
      steps="$(gh run view "$run" -R "$repo" --json jobs \
        --jq ".jobs[] | select(.databaseId==$jid) | .steps[] | select(.conclusion==\"failure\" or .conclusion==\"cancelled\") | .name" || true)"
      case "$kind" in
        shortage|superseded|cancelled)
          case "$kind" in
            shortage) echo "infrastructure: no runner (runner shortage or lost runner), not a code failure" ;;
            superseded) echo "infrastructure: superseded by a newer run of the same concurrency group" ;;
            *) echo "infrastructure: the job was cancelled" ;;
          esac
          grep -o '"message":"[^"]*"' <<<"$ann" | grep -v 'Node.js 20' | head -n 3 || true
          infra=$((infra + 1)); continue ;;
        timeout)
          echo "TIMEOUT: the job exceeded its timeout-minutes; failed step: ${steps:-none recorded}"
          echo "the step hung or is too slow: find what blocked it, do not rerun blindly" ;;
        *) echo "failed steps: ${steps:-none recorded}" | tr '\n' ' '; echo ;;
      esac
      code=$((code + 1))
      log="$(gh run view "$run" -R "$repo" --log-failed --job "$jid" 2>&1 || true)"
      keys="$(grep -E "$KEY_RE" <<<"$log" | head -n 40 || true)"
      echo "-- key lines:"; printf '%s\n' "${keys:-(none matched)}"
      echo "-- last 60 lines of the failed-step log:"; printf '%s\n' "$log" | tail -n 60
    done <<<"$jobs"
    if [ "$code" -gt 0 ]; then
      echo "ci-watch: #$pr run $run failed in $code job(s); reproduce locally (scripts/host-check.sh, scripts/native-verify.sh), fix, push, rerun ci-watch"
      exit 1
    elif [ "$infra" -gt 0 ]; then
      echo "ci-watch: #$pr run $run failed from infrastructure only: rerun with \`gh run rerun $run --failed\`"; exit 5
    fi
    echo "ci-watch: #$pr run $run is $conclusion but no job failed (a workflow-level problem); see the run page, rerun with \`gh run rerun $run\`"
    exit 5
  done
}

selftest() {
  # A git hook exports GIT_DIR (and friends); clear them all, as pr-merge-check.sh does.
  while IFS= read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z_]*\)=.*/\1/p')
  local me here t bad=0
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  me="$here/$(basename "${BASH_SOURCE[0]}")"
  t="$(mktemp -d)"; trap 'rm -rf "${t:?}"' EXIT
  mkdir "$t/bin" "$t/state"
  cp "$here/tests/fixtures/ci-watch/"*.json "$t/"
  # Annotation text for the timeout job is GitHub's documented wording, NOT captured from a real run (unverified).
  printf '[{"annotation_level":"failure","message":"The job running on runner GitHub Actions 7 has exceeded the maximum execution time of 100 minutes."}]' >"$t/timeout-annotations.json"
  printf '[{"annotation_level":"failure","message":"The runner has received a shutdown signal; lost communication with the server."}]' >"$t/lost-annotations.json"
  # Fake gh. $FAKE picks the case; $STATE holds call counters. Answers the --jq output forms ci-watch asks for.
  cat >"$t/bin/gh" <<'STUB'
#!/usr/bin/env bash
args="$*"
A=0123456789abcdef0123456789abcdef01234567
B=fedcba9876543210fedcba9876543210fedcba98
bump() { local n=0; [ -f "$STATE/$1" ] && n="$(cat "$STATE/$1")"; n=$((n + 1)); echo "$n" >"$STATE/$1"; echo "$n"; }
case "$args" in
  "pr view"*"headRefOid"*)
    n="$(bump prview)"; head=$A
    [ "$FAKE" = replaced ] && [ "$n" -ge 2 ] && head=$B
    st=CLEAN; mg=MERGEABLE; base=native-ui
    [ "$FAKE" = conflict ] && st=DIRTY && base=release-x
    [ "$FAKE" = conflict2 ] && st=UNKNOWN && mg=CONFLICTING
    echo "$head agent/x $st $mg $base" ;;
  "run list"*)
    n="$(bump runlist)"
    case "$FAKE" in
      norun) ;;
      late) if [ "$n" -ge 2 ]; then echo "777 completed success"; fi ;;
      queued) echo "777 queued " ;;
      stuck) echo "777 in_progress " ;;
      pollonce) echo "777 in_progress " ;;
      replaced) case "$args" in *"$B"*) echo "888 completed success" ;; *) echo "777 completed cancelled" ;; esac ;;
      *) echo "777 completed $CONC" ;;
    esac ;;
  "run view"*"--log-failed"*)
    case "$FAKE" in
      code) printf 'compiling\nrunning tests\ntest foo ... FAILED\nhost check: FAIL (core tests)\nkey-review: graffito-core/src/x.rs needs a Key-Review commit\n' ;;
      timeout) echo "step output so far" ;;
    esac ;;
  "run view"*'select(.databaseId=='*)
    case "$FAKE" in
      code) echo "Core tests" ;;
      timeout) echo "Run emulator tests" ;;
    esac ;;
  "run view"*"--json jobs"*)
    case "$FAKE" in
      code) printf '11\tfailure\tCore crates (Linux)\n' ;;
      infra) printf '12\tcancelled\tiOS app (build)\n' ;;
      lost) printf '15\tfailure\tMac app (build + tests)\n' ;;
      superseded) printf '13\tcancelled\tNative Android tests (shard 2 of 4)\n' ;;
      timeout) printf '14\tcancelled\tNative Android tests (shard 1 of 4)\n' ;;
      nojobs) ;;
    esac ;;
  "run view"*"--json status"*)
    case "$FAKE" in
      pollonce) n="$(bump poll)"; if [ "$n" -ge 2 ]; then echo "completed success"; else echo "in_progress "; fi ;;
      *) echo "in_progress " ;;
    esac ;;
  "api"*"check-runs/12/annotations"*) cat "$FIXTURES/shortage-annotations.json" ;;
  "api"*"check-runs/13/annotations"*) cat "$FIXTURES/superseded-annotations.json" ;;
  "api"*"check-runs/15/annotations"*) cat "$FIXTURES/lost-annotations.json" ;;
  "api"*"check-runs/14/annotations"*) cat "$FIXTURES/timeout-annotations.json" ;;
esac
STUB
  chmod +x "$t/bin/gh"
  run() { # run <name> <FAKE> <CONC> <want-rc> <want-text> [extra env...]; also fails if the output holds the text of arg 7 ("!text")
    local name="$1" fake="$2" conc="$3" want="$4" text="$5" out rc=0 no=""
    shift 5
    case "${1:-}" in '!'*) no="${1#!}"; shift ;; esac
    rm -rf "$t/state"; mkdir "$t/state"
    out="$(env PATH="$t/bin:$PATH" FAKE="$fake" CONC="$conc" STATE="$t/state" FIXTURES="$t" \
      CI_WATCH_POLL=0 CI_WATCH_WAIT=0 "$@" bash "$me" 5 2>&1)" || rc=$?
    if [ "$rc" != "$want" ]; then echo "  FAIL $name: want rc $want, got $rc"; bad=$((bad + 1)); return; fi
    if [ -n "$text" ] && [ "$(grep -cF -- "$text" <<<"$out" || true)" -eq 0 ]; then
      echo "  FAIL $name: output lacks '$text'"; bad=$((bad + 1)); return; fi
    if [ -n "$no" ] && [ "$(grep -cF -- "$no" <<<"$out" || true)" -ne 0 ]; then
      echo "  FAIL $name: output has '$no'"; bad=$((bad + 1)); return; fi
    echo "  ok   $name"
  }
  run "success exits 0" ok success 0 "ci-watch: #5 0123456 run=777 success"
  run "code failure exits 1 with key lines" code failure 1 "host check: FAIL (core tests)"
  run "code failure names the job" code failure 1 "Core crates (Linux)"
  run "code failure prints the key-review line" code failure 1 "key-review: graffito-core/src/x.rs"
  run "code failure prints the failed step" code failure 1 "failed steps: Core tests"
  run "conflict (DIRTY) exits 3, naming the real base" conflict none 3 "merge release-x into the branch"
  run "conflict (mergeable CONFLICTING) exits 3" conflict2 none 3 "CONFLICTING: merge native-ui"
  run "no run exits 4" norun none 4 "no CI run for this sha"
  run "run that appears on the second poll" late none 0 "run=777 success" CI_WATCH_WAIT=5
  run "run in progress once, then done" pollonce none 0 "run=777 success"
  run "runner shortage (real annotation) exits 5" infra failure 5 "gh run rerun 777 --failed"
  run "runner shortage names the annotation" infra failure 5 "not acquired by Runner"
  run "lost runner annotation exits 5" lost failure 5 "no runner"
  run "superseded job exits 5" superseded failure 5 "superseded by a newer run"
  run "cancelled run, same head, exits 5" ok cancelled 5 "head did not change"
  run "cancelled run replaced by a newer push watches the new head" replaced cancelled 0 "a newer push replaced this run" '!gh run rerun'
  run "startup_failure exits 5" ok startup_failure 5 "did not start (startup_failure)"
  run "neutral exits 0 with a note" ok neutral 0 "treating as passed"
  run "skipped exits 0 with a note" ok skipped 0 "treating as passed"
  run "action_required exits 7" ok action_required 7 "needs a person to approve"
  run "timed_out run with a timed-out job exits 1" timeout timed_out 1 "run 777 timed out"
  run "job past timeout-minutes exits 1 with the step" timeout failure 1 "failed step: Run emulator tests"
  run "failure with no failing job never exits 1" nojobs failure 5 "no job failed"
  run "still queued past the cap exits 5" queued none 5 "no runner picked it up" CI_WATCH_RUN_MAX=0
  run "still in progress past the cap exits 6" stuck none 6 "check again later" CI_WATCH_RUN_MAX=0
  [ "$bad" -eq 0 ] || { echo "ci-watch: self-test FAIL ($bad)"; exit 1; }
  echo "ci-watch: self-test ok"; exit 0
}

case "${1:-}" in
  --self-test) selftest ;;
  *) watch "$@" ;;
esac

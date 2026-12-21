#!/usr/bin/env bash
# Watch the CI run of a PR to its end and print a result an agent can act on.
#
# Usage: scripts/ci-watch.sh <pr-number> [repo]
#        scripts/ci-watch.sh --self-test      every outcome against a stubbed `gh` (needs jq)
# Exit:  0 CI green (or neutral/skipped, with a note)
#        1 CI failed: failed jobs, steps, key lines and log tails are printed (a job past timeout-minutes counts, and
#          so does a job cancelled after a sibling failed)
#        2 usage error, a fork PR, or `gh` could not read something (a job whose annotations cannot be read is
#          reported as unknown, never as infrastructure)
#        3 the PR conflicts with its base (GitHub runs no CI on it)
#        4 no CI run for the head sha within 10 minutes
#        5 infrastructure or workflow level, not code: a runner shortage or lost runner, a job superseded by a newer
#          run, startup_failure, a run still queued past CI_WATCH_RUN_MAX, a run that failed with no failing job
#        6 the run is still in progress after CI_WATCH_RUN_MAX minutes: check again later
#        7 the run needs a person to approve it (action_required)
# Tunables (integers; CI_WATCH_POLL at least 10 outside the self-test): CI_WATCH_RUN_MAX (minutes to wait for a run to finish, default 150: the longest job is 100 min
#           plus queue time), CI_WATCH_POLL (seconds between polls, default 60), CI_WATCH_WAIT (seconds to wait for a
#           run to appear, default 600).
#
# The verdict is the `pull_request` CI run of the PR's head commit (actions/runs?head_sha=...&event=pull_request). A
# workflow_dispatch run (the automatic Apple-only re-run after a shortage) is only mentioned, never the verdict.
# The head is re-read while polling and before every exit 0; a push that moves it switches to the new commit.
#
# Where the annotation wording comes from (job annotations are how GitHub reports these; such a job has no step log):
#  - "The job was not acquired by Runner of type hosted even after multiple attempts": CAPTURED from a real run,
#    job conclusion cancelled, 0 steps (fixtures/ci-watch/shortage-annotations.json, run 49660886497, job 152958860321).
#  - "The job has exceeded the maximum execution time of 1h0m0s": CAPTURED from a real run, job cancelled in its
#    last step (fixtures/ci-watch/timeout-annotations.json, run 50535359604, job 155930893766). Matched without the
#    duration, so it also covers the 100-minute shards.
#  - "Canceling since a higher priority waiting request ... exists": CAPTURED, a job superseded by a newer run of the
#    same concurrency group (fixtures/ci-watch/superseded-annotations.json, run 50636451826, job 156246909652).
#  - "The runner has received a shutdown signal. ...": the runner's own text, actions/runner src/Runner.Worker/
#    JobRunner.cs line 133 (commit 55f52e57985ab40b2bce0e5747564787525abaae). Not captured from a run.
#  KNOWN GAP: GitHub's "lost communication with the server" annotation is not matched. It is not in the actions/runner
#  source (the service writes it) and no run in this repo's last 150 failures carried it; add the pattern, with a
#  captured fixture, when one is seen. Until then such a job falls to its conclusion (failure: a code failure to read).
# A job cancelled mid-step (a timeout) prints NOTHING for `gh run view --log-failed` (checked against job 155930893766),
# so those jobs read the full job log (`gh api repos/<repo>/actions/jobs/<id>/logs`) and tail what came before
# GitHub's "##[error]The operation was canceled." line (fixtures/ci-watch/timeout-job-log.txt).
set -eEuo pipefail
trap 'exit 2' ERR

KEY_RE='FAIL|error:|error\[|panicked at|assertion|host check:|FAILED|Test.*failed'

# ERRF holds the stderr of the last failed attempt of `retry`; die prints it so a failure says why.
ERRF=""
die() {
  echo "ci-watch: $*" >&2
  if [ -n "$ERRF" ] && [ -s "$ERRF" ]; then echo "ci-watch: last gh error: $(tail -n 3 "$ERRF" | tr '\n' ' ')" >&2; fi
  exit 2
}

# classify_job <annotation messages> <job conclusion>  ->  timeout | shortage | superseded | cancelled | code
classify_job() {
  case "$1" in *"exceeded the maximum execution time"*) echo timeout; return ;; esac
  case "$1" in *"not acquired by Runner"*|*"The runner has received a shutdown signal"*) echo shortage; return ;; esac
  case "$1" in *"higher priority waiting request"*) echo superseded; return ;; esac
  if [ "$2" = "cancelled" ]; then echo cancelled; else echo code; fi
}

# retry <cmd...>: run a gh call up to 3 times, backing off CI_WATCH_RETRY_SLEEP (default 5 s) x attempt, so one network
# blip does not end a watch. Prints the output of the first success; returns 1 when all three fail.
retry() {
  local n=0 out
  while :; do
    if out="$("$@" 2>"${ERRF:-/dev/null}")"; then printf '%s\n' "$out"; return 0; fi
    n=$((n + 1)); [ "$n" -lt 3 ] || return 1
    sleep $((n * ${CI_WATCH_RETRY_SLEEP:-5}))
  done
}

# int_or_die <name> <value>
int_or_die() { case "$2" in ''|*[!0-9]*) die "$1 must be a whole number, got '$2'" ;; esac; }

watch() {
  local pr="${1:-}" repo="${2:-ByteApps/graffito}"
  [ -n "$pr" ] || die "usage: scripts/ci-watch.sh <pr-number> [repo] | --self-test"
  ERRF="$(mktemp)"; trap 'rm -f "$ERRF"' EXIT
  int_or_die CI_WATCH_RUN_MAX "${CI_WATCH_RUN_MAX:-150}"; int_or_die CI_WATCH_POLL "${CI_WATCH_POLL:-60}"
  int_or_die CI_WATCH_WAIT "${CI_WATCH_WAIT:-600}"; int_or_die "PR number" "$pr"
  if [ "${CI_WATCH_SELF_TEST:-}" != 1 ] && [ "${CI_WATCH_POLL:-60}" -lt 10 ]; then die "CI_WATCH_POLL must be at least 10 seconds (GitHub rate limits)"; fi
  local poll="${CI_WATCH_POLL:-60}" wait_max="${CI_WATCH_WAIT:-600}" run_max=$(( ${CI_WATCH_RUN_MAX:-150} * 60 ))
  local sha="" branch="" state="" mergeable="" base="" cross="" s7 info
  read_pr() {
    info="$(retry gh pr view "$pr" -R "$repo" --json headRefOid,headRefName,mergeStateStatus,mergeable,baseRefName,isCrossRepository \
      --jq '[.headRefOid,.headRefName,.mergeStateStatus,.mergeable,.baseRefName,(.isCrossRepository|tostring)]|join(" ")')" \
      || die "could not read #$pr in $repo (number, auth or network)"
    read -r sha branch state mergeable base cross <<<"$info"
    [ -n "${sha:-}" ] && [ -n "${branch:-}" ] || die "#$pr in $repo has no head sha or branch"
    [ "${cross:-}" = "false" ] || die "#$pr comes from a fork; ci-watch cannot look up its run by commit"
    base="${base:-native-ui}"; s7="${sha:0:7}"
  }
  # head_moved: re-read the PR; true when the head sha differs from before (sha is then the new head)
  head_moved() { local old="$sha"; read_pr; [ "$sha" != "$old" ]; }
  # list_runs <event>: "<id> <status> <conclusion>" lines, newest first, of the CI workflow on this commit. A run
  # that names pull requests must name this one; GitHub leaves the list empty for some runs, then the sha decides.
  list_runs() {
    retry gh api --paginate "repos/$repo/actions/runs?head_sha=$sha&event=$1" \
      --jq ".workflow_runs[] | select(.path | startswith(\".github/workflows/ci.yml\")) | select((.pull_requests | length == 0) or any(.pull_requests[]; .number == $pr)) | \"\\(.id) \\(.status) \\(.conclusion // \"\")\""
  }
  check_conflict() {
    if [ "$state" = "DIRTY" ] || [ "${mergeable:-}" = "CONFLICTING" ]; then
      echo "ci-watch: #$pr CONFLICTING: merge $base into the branch; GitHub runs no CI on a conflicting PR"
      exit 3
    fi
  }
  # job_log_excerpt <job id>: the full job log, escape codes stripped, cut at GitHub's cancel line so the tail is the
  # step that was running when the timeout hit.
  job_log_excerpt() {
    local full
    full="$(retry gh api --allow-escape-sequences "repos/$repo/actions/jobs/$1/logs")" || return 1
    printf '%s\n' "$full" | LC_ALL=C sed $'s/\033\\[[0-9;]*[A-Za-z]//g' | awk '!done{print} /##\[error\]The operation was canceled/{done=1}'
  }
  read_pr

  while :; do   # one pass per head sha; a push that moves the head loops back with the new sha
    check_conflict
    # Wait for the pull_request CI run on exactly this commit.
    local start=$SECONDS run="" status="" conclusion="" lines line old newest
    while :; do
      lines="$(list_runs pull_request)" || die "could not list the runs of $sha"
      line="${lines%%$'\n'*}"
      if [ -n "$line" ]; then read -r run status conclusion <<<"$line"; break; fi
      [ $((SECONDS - start)) -lt "$wait_max" ] || {
        echo "ci-watch: #$pr $s7 no CI run for this sha after ${wait_max}s on branch $branch (is the push done? is the PR conflicting?)"; exit 4; }
      sleep "$poll"
      old="$sha"; read_pr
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
      old="$sha"; read_pr
      if [ "$sha" != "$old" ]; then echo "ci-watch: #$pr head moved to $s7 while run $run was in progress; watching the new head"; continue 2; fi
      check_conflict
      line="$(retry gh run view "$run" -R "$repo" --json status,conclusion --jq '.status+" "+(.conclusion // "")')" || die "could not read run $run"
      read -r status conclusion <<<"$line"
    done
    echo "ci-watch: #$pr $s7 run=$run $conclusion"
    old="$sha"
    if head_moved; then
      if [ "$conclusion" = "cancelled" ]; then
        echo "ci-watch: #$pr a newer push replaced this run (head ${old:0:7} -> $s7); watching the new head"
      else
        echo "ci-watch: #$pr the head moved after this run finished (${old:0:7} -> $s7); watching the new head"
      fi
      continue
    fi
    case "$conclusion" in
      success) check_conflict; exit 0 ;;
      neutral|skipped) check_conflict; echo "ci-watch: run $run ended $conclusion: no check failed, nothing ran to completion; treating as passed"; exit 0 ;;
    esac
    # Apple-only re-runs (workflow_dispatch) of this commit are information, never the verdict.
    local extra
    extra="$(list_runs workflow_dispatch || true)"
    if [ -n "$extra" ]; then
      echo "ci-watch: note: workflow_dispatch re-run(s) of this commit exist (the Apple-only re-run after a shortage); newest: ${extra%%$'\n'*}. Not the verdict."
    fi
    case "$conclusion" in
      startup_failure) echo "ci-watch: run $run did not start (startup_failure): the workflow file is invalid or GitHub failed; check the run page and .github/workflows, rerun with \`gh run rerun $run\`"; exit 5 ;;
      action_required) echo "ci-watch: run $run needs a person to approve it (action_required); nothing to fix in code"; exit 7 ;;
      cancelled)
        newest="$(list_runs pull_request || true)"; newest="${newest%%$'\n'*}"
        if [ -n "$newest" ] && [ "${newest%% *}" != "$run" ]; then
          echo "ci-watch: #$pr run $run was cancelled by a newer run on the same head (${newest%% *}); watching that run"
          continue
        fi
        echo "ci-watch: run $run was cancelled and the head did not change; reading its jobs to tell a timeout or failure from infrastructure" ;;
      timed_out) echo "ci-watch: run $run timed out (timed_out)" ;;
      failure) ;;
      *) echo "ci-watch: run $run ended with unrecognized conclusion '$conclusion'; see the run page"; exit 5 ;;
    esac

    # Report each job that is not success, skipped or neutral.
    local jobs jid jconc jname log steps keys ann kind code=0 infra=0 unknown=0 cancelled_names=""
    jobs="$(retry gh run view "$run" -R "$repo" --json jobs \
      --jq '.jobs[] | select(.conclusion!="success" and .conclusion!="skipped" and .conclusion!="neutral") | "\(.databaseId)\t\(.conclusion)\t\(.name)"')" \
      || die "could not read the jobs of run $run"
    while IFS=$'\t' read -r jid jconc jname; do
      [ -n "$jid" ] || continue
      # A job that never got a runner has no step log; GitHub puts the reason in the job's annotations.
      if ! ann="$(retry gh api --paginate "repos/$repo/check-runs/$jid/annotations" --jq '.[].message')"; then
        echo "== job: $jname ($jconc, id $jid)"
        echo "UNKNOWN: could not read this job's annotations, so it cannot be told from infrastructure; try again"
        unknown=$((unknown + 1)); continue
      fi
      kind="$(classify_job "$ann" "$jconc")"
      if [ "$kind" = "cancelled" ]; then cancelled_names="$cancelled_names$jname ($jconc, id $jid)"$'\n'; continue; fi
      echo "== job: $jname ($jconc, id $jid)"
      steps="$(retry gh run view "$run" -R "$repo" --json jobs \
        --jq ".jobs[] | select(.databaseId==$jid) | .steps[] | select(.conclusion==\"failure\" or .conclusion==\"cancelled\") | .name" || true)"
      case "$kind" in
        shortage|superseded)
          if [ "$kind" = "shortage" ]; then echo "infrastructure: no runner (runner shortage or lost runner), not a code failure"
          else echo "infrastructure: superseded by a newer run of the same concurrency group"; fi
          printf '%s\n' "$ann" | grep -v 'Node.js 20' | head -n 3 || true
          infra=$((infra + 1)); continue ;;
        timeout)
          echo "TIMEOUT: the job exceeded its timeout-minutes; failed step: ${steps:-none recorded}"
          echo "the step hung or is too slow: find what blocked it, do not rerun blindly" ;;
        *) echo "failed steps: ${steps:-none recorded}" | tr '\n' ' '; echo ;;
      esac
      code=$((code + 1))
      log="$(retry gh run view "$run" -R "$repo" --log-failed --job "$jid" || true)"
      # --log-failed prints nothing for a step that was cancelled (a timeout): read the whole job log instead.
      if [ "$kind" = "timeout" ] || [ -z "${log//[[:space:]]/}" ]; then
        log="$(job_log_excerpt "$jid")" || log="(the job log could not be read: gh api repos/$repo/actions/jobs/$jid/logs)"
      fi
      keys="$(grep -E "$KEY_RE" <<<"$log" | head -n 40 || true)"
      echo "-- key lines:"; printf '%s\n' "${keys:-(none matched)}"
      echo "-- last 60 lines of the failed-step log:"; printf '%s\n' "$log" | tail -n 60
    done <<<"$jobs"
    # A cancelled job with no known cause: fail-fast when a sibling failed, otherwise unknown infrastructure.
    if [ -n "$cancelled_names" ]; then
      while IFS= read -r jname; do
        [ -n "$jname" ] || continue
        if [ "$code" -gt 0 ]; then echo "== job: $jname: cancelled after a sibling failed (fail-fast); counts with the failure above"
        else echo "== job: $jname: cancelled, no cause recorded (infrastructure or a manual cancel)"; infra=$((infra + 1)); fi
      done <<<"$cancelled_names"
    fi
    if [ "$code" -gt 0 ]; then
      [ "$unknown" -eq 0 ] || echo "ci-watch: note: $unknown job(s) could not be read; rerun ci-watch after fixing"
      echo "ci-watch: #$pr run $run failed in $code job(s); reproduce locally (scripts/host-check.sh, scripts/native-verify.sh), fix, push, rerun ci-watch"
      exit 1
    elif [ "$unknown" -gt 0 ]; then
      echo "ci-watch: #$pr run $run: $unknown job(s) unknown (annotations unreadable); run ci-watch again"; exit 2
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
  command -v jq >/dev/null || { echo "ci-watch: self-test needs jq"; exit 2; }
  local me here t bad=0
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  me="$here/$(basename "${BASH_SOURCE[0]}")"
  t="$(mktemp -d)"; trap 'rm -rf "${t:?}"' EXIT
  mkdir "$t/bin" "$t/state"
  cp "$here/tests/fixtures/ci-watch/"* "$t/"
  # The runner's own text, actions/runner src/Runner.Worker/JobRunner.cs line 133.
  printf '[{"annotation_level":"failure","message":"The runner has received a shutdown signal. This can happen when the runner service is stopped, or a manually started runner is canceled."}]' >"$t/shutdown-annotations.json"
  printf '[{"annotation_level":"failure","message":"Process completed with exit code 1."}]' >"$t/plain-annotations.json"
  # Fake gh: answers with raw API JSON and honours --jq through the real jq, so every filter in ci-watch is exercised.
  cat >"$t/bin/gh" <<'STUB'
#!/usr/bin/env bash
args="$*"
A=0123456789abcdef0123456789abcdef01234567
B=fedcba9876543210fedcba9876543210fedcba98
bump() { local n=0; [ -f "$STATE/$1" ] && n="$(cat "$STATE/$1")"; n=$((n + 1)); echo "$n" >"$STATE/$1"; echo "$n"; }
JQ_EXPR=""; prev=""
for a in "$@"; do [ "$prev" = "--jq" ] && JQ_EXPR="$a"; prev="$a"; done
emit() { # emit <json>: through --jq when one was given
  if [ -n "$JQ_EXPR" ]; then printf '%s' "$1" | jq -r "$JQ_EXPR"; else printf '%s\n' "$1"; fi
}
runs() { # runs <id> <status> <conclusion|"">
  local c="null" prs='[{"number":5}]'; [ -n "$3" ] && c="\"$3\""
  [ "$FAKE" = otherpr ] && prs='[{"number":9}]'; [ "$FAKE" = emptyprs ] && prs='[]'
  echo "{\"workflow_runs\":[{\"id\":$1,\"name\":\"CI\",\"path\":\".github/workflows/ci.yml\",\"event\":\"pull_request\",\"status\":\"$2\",\"conclusion\":$c,\"pull_requests\":$prs}]}"
}
job() { # job <id> <name> <conclusion> <steps-json>
  echo "{\"databaseId\":$1,\"name\":\"$2\",\"conclusion\":\"$3\",\"steps\":$4}"
}
ok_jobs() { echo "$(job 99 'Changed paths' success '[]'),$(job 98 'Optional lint' neutral '[]')"; }
case "$FAKE" in
  flaky) [ "$(bump flake)" -le 2 ] && { echo "stub: transient failure" >&2; exit 1; } ;;
  down) echo "stub: network down" >&2; exit 1 ;;
esac
case "$args" in "api"*) case "$args" in *"/jobs/"*"/logs"*) ;; *--paginate*) ;; *) echo "stub: gh api without --paginate" >&2; exit 1 ;; esac ;; esac
case "$args" in
  "pr view"*)
    n="$(bump prview)"; head=$A
    case "$FAKE" in replaced|movedsuccess|pollmove) [ "$n" -ge 2 ] && head=$B ;; esac
    st=CLEAN; mg=MERGEABLE; base=native-ui; cross=false
    [ "$FAKE" = conflict ] && st=DIRTY && base=release-x
    [ "$FAKE" = conflict2 ] && st=UNKNOWN && mg=CONFLICTING
    [ "$FAKE" = conflictlate ] && [ "$n" -ge 2 ] && st=DIRTY
    [ "$FAKE" = fork ] && cross=true
    emit "{\"headRefOid\":\"$head\",\"headRefName\":\"agent/x\",\"mergeStateStatus\":\"$st\",\"mergeable\":\"$mg\",\"baseRefName\":\"$base\",\"isCrossRepository\":$cross}" ;;
  "api"*"event=workflow_dispatch"*)
    [ "$FAKE" = dispatch ] && emit "$(runs 999 completed success)"
    true ;;
  "api"*"event=pull_request"*)
    n="$(bump runlist)"
    case "$args" in *"head_sha=$B"*) emit "$(runs 888 completed success)"; exit 0 ;; esac
    case "$FAKE" in
      norun) emit '{"workflow_runs":[]}' ;;
      late) if [ "$n" -ge 2 ]; then emit "$(runs 777 completed success)"; else emit '{"workflow_runs":[]}'; fi ;;
      queued) emit "$(runs 777 queued '')" ;;
      newerrun) if [ "$n" -ge 2 ]; then emit "$(runs 888 completed success)"; else emit "$(runs 777 completed cancelled)"; fi ;;
      stuck|pollonce|pollmove) emit "$(runs 777 in_progress '')" ;;
      dispatch) emit "$(runs 777 completed failure)" ;;
      *) emit "$(runs 777 completed "$CONC")" ;;
    esac ;;
  "api"*"check-runs/"*"/annotations"*)
    j="${args#*check-runs/}"; j="${j%%/*}"
    [ "$FAKE" = annfail ] && exit 1
    if [ "$FAKE" = flakyann ] && [ "$(bump annflake)" -le 2 ]; then echo "stub: annotations blip" >&2; exit 1; fi
    case "$j" in
      12) cat "$FIXTURES/shortage-annotations.json" | { [ -n "$JQ_EXPR" ] && jq -r "$JQ_EXPR" || cat; } ;;
      13) cat "$FIXTURES/superseded-annotations.json" | { [ -n "$JQ_EXPR" ] && jq -r "$JQ_EXPR" || cat; } ;;
      14) cat "$FIXTURES/timeout-annotations.json" | { [ -n "$JQ_EXPR" ] && jq -r "$JQ_EXPR" || cat; } ;;
      16) cat "$FIXTURES/shutdown-annotations.json" | { [ -n "$JQ_EXPR" ] && jq -r "$JQ_EXPR" || cat; } ;;
      *) cat "$FIXTURES/plain-annotations.json" | { [ -n "$JQ_EXPR" ] && jq -r "$JQ_EXPR" || cat; } ;;
    esac ;;
  "api"*"/actions/jobs/"*"/logs"*)
    cat "$FIXTURES/timeout-job-log.txt"
    # more than a pipe buffer after the cancel line: a producer that is still writing when awk quits would be SIGPIPEd
    if [ "$FAKE" = biglog ]; then head -c 400000 /dev/zero | tr '\0' 'x' | fold -w 100; fi ;;
  "run view"*"--log-failed"*)
    # Real gh prints NOTHING for a job whose step was cancelled (checked against job 155930893766).
    case "$FAKE" in
      code|dispatch|failfast|cancelledcode|annfail) printf 'compiling\nrunning tests\ntest foo ... FAILED\nhost check: FAIL (core tests)\n' ;;
    esac ;;
  "run view"*"--json jobs"*)
    code_job="$(job 11 'Core crates (Linux)' failure '[{"name":"Set up job","conclusion":"success"},{"name":"Core tests","conclusion":"failure"}]')"
    to_job="$(job 14 'Native Android tests (shard 1 of 4)' cancelled '[{"name":"Instrumentation tests (API 36, x86_64, Google APIs)","conclusion":"cancelled"}]')"
    case "$FAKE" in
      code|dispatch|annfail) j="$code_job" ;;
      infra|flakyann) j="$(job 12 'iOS app (build)' cancelled '[]')" ;;
      shutdown) j="$(job 16 'Mac app (build + tests)' failure '[]')" ;;
      superseded) j="$(job 13 'Native Android tests (shard 2 of 4)' cancelled '[]')" ;;
      timeout|cancelledtimeout|biglog) j="$to_job" ;;
      failfast) j="$code_job,$(job 17 'Android app (build)' cancelled '[]')" ;;
      cancelledcode) j="$code_job" ;;
      cancelledunknown) j="$(job 17 'Android app (build)' cancelled '[]')" ;;
      nojobs) j="" ;;
      *) j="" ;;
    esac
    all="$(ok_jobs)"; [ -n "$j" ] && all="$all,$j"
    emit "{\"jobs\":[$all]}" ;;
  "run view"*"--json status"*)
    case "$FAKE" in
      pollonce) n="$(bump poll)"; if [ "$n" -ge 2 ]; then emit '{"status":"completed","conclusion":"success"}'; else emit '{"status":"in_progress","conclusion":null}'; fi ;;
      *) emit '{"status":"in_progress","conclusion":null}' ;;
    esac ;;
esac
STUB
  chmod +x "$t/bin/gh"
  run() { # run <name> <FAKE> <CONC> <want-rc> <want-text> [!unwanted-text] [ENV=val ...]
    local name="$1" fake="$2" conc="$3" want="$4" text="$5" out rc=0 no=""
    shift 5
    case "${1:-}" in '!'*) no="${1#!}"; shift ;; esac
    rm -rf "$t/state"; mkdir "$t/state"
    out="$(env PATH="$t/bin:$PATH" FAKE="$fake" CONC="$conc" STATE="$t/state" FIXTURES="$t" \
      CI_WATCH_SELF_TEST=1 CI_WATCH_RUN_MAX=150 CI_WATCH_RETRY_SLEEP=0 CI_WATCH_POLL=0 CI_WATCH_WAIT=0 "$@" bash "$me" 5 2>&1)" || rc=$?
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
  run "code failure prints the failed step" code failure 1 "failed steps: Core tests"
  run "neutral and success jobs are not reported" code failure 1 "failed in 1 job(s)" '!Optional lint'
  run "a newer green workflow_dispatch run does not hide a red pull_request run" dispatch failure 1 "Not the verdict"
  run "fork PR exits 2" fork none 2 "comes from a fork"
  run "conflict (DIRTY) exits 3, naming the real base" conflict none 3 "merge release-x into the branch"
  run "conflict (mergeable CONFLICTING) exits 3" conflict2 none 3 "CONFLICTING: merge native-ui"
  run "no run exits 4" norun none 4 "no CI run for this sha"
  run "run that appears on the second poll" late none 0 "run=777 success" CI_WATCH_WAIT=5
  run "run in progress once, then done" pollonce none 0 "run=777 success"
  run "head moved while polling switches to the new sha" pollmove none 0 "head moved to fedcba9 while run 777 was in progress" CI_WATCH_RUN_MAX=1
  run "head moved after a green run follows the new head" movedsuccess success 0 "the head moved after this run finished" 
  run "runner shortage (real annotation) exits 5" infra failure 5 "gh run rerun 777 --failed"
  run "runner shortage names the annotation" infra failure 5 "not acquired by Runner"
  run "runner shutdown signal exits 5" shutdown failure 5 "no runner"
  run "superseded job exits 5" superseded failure 5 "superseded by a newer run"
  run "unreadable annotations are unknown, exit 2, never infrastructure" annfail failure 2 "UNKNOWN: could not read" '!infrastructure:' 
  run "cancelled run, same head, only unknown cancelled job exits 5" cancelledunknown cancelled 5 "no cause recorded"
  run "cancelled run, same head, with a failed job exits 1" cancelledcode cancelled 1 "failed steps: Core tests"
  run "cancelled run, same head, with a timed-out job exits 1" cancelledtimeout cancelled 1 "failed step: Instrumentation tests"
  run "job cancelled after a sibling failed counts with the failure" failfast failure 1 "cancelled after a sibling failed" '!infrastructure only'
  run "cancelled run replaced by a newer push watches the new head" replaced cancelled 0 "a newer push replaced this run" '!gh run rerun'
  run "startup_failure exits 5" ok startup_failure 5 "did not start (startup_failure)"
  run "neutral exits 0 with a note" ok neutral 0 "treating as passed"
  run "skipped exits 0 with a note" ok skipped 0 "treating as passed"
  run "action_required exits 7" ok action_required 7 "needs a person to approve"
  run "timed_out run with a timed-out job exits 1" timeout timed_out 1 "run 777 timed out"
  run "job past timeout-minutes (real annotation) exits 1 with the step" timeout failure 1 "failed step: Instrumentation tests"
  run "timed-out job prints the tail of the full job log (--log-failed is empty)" timeout failure 1 "Terminate Emulator" '!step output so far'
  run "a job log bigger than a pipe buffer still yields the excerpt" biglog failure 1 "Terminate Emulator" '!could not be read'
  run "run cancelled by a newer run on the same head watches that run" newerrun cancelled 0 "cancelled by a newer run on the same head (888)" '!gh run rerun'
  run "a conflict that appears before the green exit is refused" conflictlate success 3 "CONFLICTING: merge native-ui"
  run "a run of another PR on the same sha is not the verdict" otherpr success 4 "no CI run for this sha"
  run "a run with no pull_requests is chosen by sha" emptyprs success 0 "run=777 success"
  run "transient gh failures are retried" flaky success 0 "run=777 success"
  run "gh down for good exits 2 and says why" down success 2 "last gh error: stub: network down"
  run "a blip reading annotations is retried, not reported as unknown" flakyann failure 5 "not acquired by Runner" '!UNKNOWN'
  run "poll under 10 s is refused outside the self-test" ok success 2 "at least 10" CI_WATCH_SELF_TEST=0 CI_WATCH_POLL=3
  run "failure with no failing job never exits 1" nojobs failure 5 "no job failed"
  run "still queued past the cap exits 5" queued none 5 "no runner picked it up" CI_WATCH_RUN_MAX=0
  run "still in progress past the cap exits 6" stuck none 6 "check again later" CI_WATCH_RUN_MAX=0
  run "non-integer tunable exits 2" ok success 2 "must be a whole number" CI_WATCH_POLL=abc
  [ "$bad" -eq 0 ] || { echo "ci-watch: self-test FAIL ($bad)"; exit 1; }
  echo "ci-watch: self-test ok"; exit 0
}

case "${1:-}" in
  --self-test) trap - ERR; selftest ;;
  *) watch "$@" ;;
esac

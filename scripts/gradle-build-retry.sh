#!/usr/bin/env bash
# Build the Android app and test APKs, retrying only a download failure (called by the native-android-deps
# and native-android-shard jobs in .github/workflows/ci.yml, from android/native). Maven/Gradle repositories failed on 2026-12-14 ("could not
# resolve plugin artifact", "Could not find kotlin-stdlib") and on #141 answered HTTP 429; each time the required
# check failed with zero tests run. A compile error is not retried: it fails at once with its own message.
#
# Three attempts by default, waiting 60 s then 120 s (native-android-deps, the one job that downloads everything, sets
# more). A retry stops the Gradle daemon first and runs with
# --refresh-dependencies --info: Gradle caches a failed resolution, and without the flag a retry replayed the
# cached miss in 3 s (#135); #139's retries still failed in 3 s until the daemon was stopped. A failure is retried
# only when Gradle's own "What went wrong" block names a download: --info logs repository probing ("Could not
# find" in one repository before another serves it), so the whole log would also match a compile error.
#
# Usage: scripts/gradle-build-retry.sh [--self-test]
# Env: GRADLE_RETRY_ATTEMPTS (default 3), GRADLE_RETRY_WAIT (seconds, default 60: attempt N is followed by N times this),
#      GRADLE_RETRY_EXTRA_ARGS (more Gradle arguments, split on spaces; default none).
# Env (tests override): GRADLE_BIN (default ./gradlew), RETRY_SLEEP (default sleep), RETRY_LOG.
set -uo pipefail

# find/resolve only with dependency wording: Gradle also says "Could not find method foo()" for a build-script error.
DOWNLOAD_RE='Could not (GET|HEAD|download) |Could not resolve all (files|dependencies|artifacts)|Could not (find|resolve) [^ ]+:[^ ]+|Could not resolve plugin artifact|was not found in any of the following sources|Read timed out|Connection reset|Connection refused|Connection timed out|ConnectException|SocketTimeoutException|UnknownHostException|Could not connect|Failed to connect|Temporary failure in name resolution|status code (429|5[0-9][0-9])|HTTP/[0-9.]+ 429'
# Gradle's default level prints "Received status code 429 from server: Too Many Requests"; --info prints the
# HTTP/1.1 status line; a redirected plugin download logs "Failed to get resource: GET. [HTTP 429: https://..."
# (captured from run 50594783096, #148).
RATE_LIMIT_RE='status code 429|HTTP/[0-9.]+ 429|\[HTTP 429:'

# classify <log>: exit 0 = a download failure (retryable), 1 = anything else.
classify() {
  local summary
  summary="$(sed -n '/^\* What went wrong:/,/^\* Try:/p' "$1")"
  [ -n "$summary" ] || summary="$(tail -n 60 "$1")"
  # a here-string, not `| grep -q`: under pipefail a SIGPIPE'd producer reads as "no match"
  grep -qE "$DOWNLOAD_RE" <<<"$summary"
}
# rate_limited <log>: exit 0 when the log shows an HTTP 429.
rate_limited() { grep -qE "$RATE_LIMIT_RE" "$1"; }

run_build() {
  local gradle="${GRADLE_BIN:-./gradlew}" sleeper="${RETRY_SLEEP:-sleep}"
  local log="${RETRY_LOG:-${RUNNER_TEMP:-${TMPDIR:-/tmp}}/gradle-build.log}"
  local attempts="${GRADLE_RETRY_ATTEMPTS:-3}" base_wait="${GRADLE_RETRY_WAIT:-60}" extra="${GRADLE_RETRY_EXTRA_ARGS:-}"
  local refresh="" attempt wait_s why
  if ! [[ "$attempts" =~ ^[1-9][0-9]?$ && "$base_wait" =~ ^[1-9][0-9]{0,3}$ ]]; then
    echo "::error::GRADLE_RETRY_ATTEMPTS (1-99) and GRADLE_RETRY_WAIT (1-9999 seconds) must be whole numbers; got '$attempts' and '$base_wait'."
    return 2
  fi
  for ((attempt = 1; attempt <= attempts; attempt++)); do
    # $refresh and $extra are deliberately unquoted: each is several arguments, or nothing
    # shellcheck disable=SC2086
    if "$gradle" --console=plain $refresh -Pgraffito.abis=x86_64 :app:assembleDebug :app:assembleDebugAndroidTest $extra 2>&1 | tee "$log"; then
      return 0
    fi
    if ! classify "$log"; then
      echo "::error::Gradle build failed (not a download failure); not retrying."
      return 1
    fi
    why=
    if rate_limited "$log"; then
      why=" (an HTTP 429 was seen: a repository may be rate limiting this runner)"
    fi
    wait_s=$((base_wait * attempt))
    [ "$attempt" -ge "$attempts" ] || echo "::warning::Gradle dependency download failed$why (attempt $attempt of $attempts); retrying in ${wait_s}s."
    if [ -n "$refresh" ]; then
      echo "::group::retry $attempt: repository lines for the failed resolution"
      grep -E 'gradle\.plugin|Received status code|HTTP 429|Could not (GET|HEAD|resolve)|Connect|timed out|Resource missing' "$log" | head -40 || true
      echo "::endgroup::"
    fi
    [ "$attempt" -lt "$attempts" ] || break
    "$sleeper" "$wait_s"
    "$gradle" --stop >/dev/null 2>&1 || true
    # Every retry refreshes, a 429 included (#135: a retry without the flag replayed the cached miss in 3 s).
    refresh="--refresh-dependencies --info"
  done
  echo "::error::Gradle dependency download failed $attempt times$why."
  return 1
}

self_test() {
  local here fx t fails=0 k=0 rc out run
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  fx="$here/tests/fixtures/gradle"
  t="$(mktemp -d)" || return 1
  trap 'rm -rf "${t:?}"' RETURN
  check() { # check <name> <expected> <actual>
    if [ "$2" = "$3" ]; then echo "  ok   $1"; else echo "  FAIL $1: expected '$2', got '$3'"; fails=$((fails + 1)); fi
  }
  verdict() { if classify "$1"; then echo retry; else echo fatal; fi; }
  note429() { if rate_limited "$1"; then echo 429; else echo none; fi; }

  echo "classifier (captured/constructed logs):"
  check "download-429 retryable"  retry "$(verdict "$fx/download-429.log")"
  check "download-429 noted 429"  429   "$(note429 "$fx/download-429.log")"
  check "compile-error fatal"     fatal "$(verdict "$fx/compile-error.log")"
  check "failing unit test fatal" fatal "$(verdict "$fx/unit-test-failure.log")"
  check "cache-miss retryable"    retry "$(verdict "$fx/cache-miss.log")"
  check "cache-miss no 429"       none  "$(note429 "$fx/cache-miss.log")"
  # no "What went wrong" block: falls back to the last 60 lines
  printf 'line\nCould not resolve com.example:lib:1.0.\n' > "$t/nowrong.log"
  check "no-block fallback retry" retry "$(verdict "$t/nowrong.log")"

  echo "attempt schedule (fake gradlew, stubbed sleep):"
  cat > "$t/gradlew" <<'FAKE'
#!/usr/bin/env bash
# fake gradlew: FAKE_FAIL_UNTIL = number of failing builds; FAKE_LOG = log to print on failure
if [ "${1:-}" = "--stop" ]; then echo stop >> "$FAKE_DIR/stops"; exit 0; fi
echo "$*" >> "$FAKE_DIR/args"
n=$(wc -l < "$FAKE_DIR/args" | tr -d ' ')
if [ "$n" -le "$FAKE_FAIL_UNTIL" ]; then cat "$FAKE_LOG"; exit 1; fi
echo "BUILD SUCCESSFUL"; exit 0
FAKE
  printf '#!/usr/bin/env bash\necho "$1" >> "$FAKE_DIR/sleeps"\n' > "$t/sleep"
  chmod +x "$t/gradlew" "$t/sleep"
  # attempts/base_wait/extra stay empty (the defaults) unless a scenario sets them, whatever the caller's env says.
  local attempts="" base_wait="" extra=""
  scenario() { # scenario <fail_until> <fixture>: sets rc, out, run
    k=$((k + 1)); run="$t/run$k"; mkdir "$run"; : > "$run/args"; : > "$run/sleeps"; : > "$run/stops"
    out="$(FAKE_DIR="$run" FAKE_FAIL_UNTIL="$1" FAKE_LOG="$fx/$2" GRADLE_BIN="$t/gradlew" RETRY_SLEEP="$t/sleep" \
      GRADLE_RETRY_ATTEMPTS="$attempts" GRADLE_RETRY_WAIT="$base_wait" GRADLE_RETRY_EXTRA_ARGS="$extra" \
      RETRY_LOG="$run/build.log" run_build 2>&1)"
    rc=$?
  }
  count() { wc -l < "$run/$1" | tr -d ' '; }
  sleeps() { tr '\n' ' ' < "$run/sleeps" | sed 's/ $//'; }
  has() { if grep -qE -e "$1" <<<"$out"; then echo yes; else echo no; fi; }
  scenario 2 download-429.log
  check "2 failures then ok: exit 0"         0 "$rc"
  check "2 failures then ok: 3 builds"       3 "$(count args)"
  check "2 failures then ok: sleeps 60,120"  "60 120" "$(sleeps)"
  check "2 failures then ok: 2 daemon stops" 2 "$(count stops)"
  check "attempt 1 has no refresh"           0 "$(sed -n 1p "$run/args" | grep -c -e '--refresh-dependencies')"
  check "attempts 2,3 refresh + --info"      2 "$(sed -n '2,3p' "$run/args" | grep -c -e '--refresh-dependencies --info')"
  scenario 99 download-429.log
  check "always down: exit 1"                1 "$rc"
  check "always down: 3 builds"              3 "$(count args)"
  check "always down: only two waits"        "60 120" "$(sleeps)"
  check "always down: group for last try"    yes "$(has '^::group::retry 3:')"
  check "always down: 429 in warning"        yes "$(has 'warning::.*HTTP 429')"
  scenario 99 compile-error.log
  check "compile error: exit 1"              1 "$rc"
  check "compile error: one build"           1 "$(count args)"
  check "compile error: no sleep"            0 "$(count sleeps)"
  scenario 0 download-429.log
  check "green first try: one build"         1 "$(count args)"
  check "defaults: the shard's command line" "--console=plain -Pgraffito.abis=x86_64 :app:assembleDebug :app:assembleDebugAndroidTest" "$(cat "$run/args")"

  echo "longer schedule (native-android-deps):"
  attempts=5 base_wait=120 extra="-I some.gradle :app:more"
  scenario 4 download-429.log
  check "4 failures then ok: exit 0"         0 "$rc"
  check "4 failures then ok: 5 builds"       5 "$(count args)"
  check "4 failures then ok: sleeps"         "120 240 360 480" "$(sleeps)"
  check "extra arguments on every attempt"   5 "$(grep -c -e ' :app:assembleDebugAndroidTest -I some.gradle :app:more$' "$run/args")"
  check "warning names the attempt count"    yes "$(has 'attempt 4 of 5\); retrying in 480s')"
  scenario 99 download-429.log
  check "always down: exit 1"                1 "$rc"
  check "always down: 5 builds"              5 "$(count args)"
  check "always down: only four waits"       "120 240 360 480" "$(sleeps)"
  check "always down: says 5 times"          yes "$(has '::error::.*failed 5 times')"
  scenario 99 compile-error.log
  check "compile error: one build"           1 "$(count args)"
  for attempts in 0 -1 many 3x; do
    scenario 0 download-429.log
    check "attempts '$attempts': exit 2, no build" "2 0" "$rc $(count args)"
  done
  attempts=3 base_wait=1m
  scenario 0 download-429.log
  check "wait '1m': exit 2, no build"        "2 0" "$rc $(count args)"

  if [ "$fails" -ne 0 ]; then echo "gradle-build-retry: self-test FAIL ($fails)"; return 1; fi
  echo "gradle-build-retry: self-test ok"
}

if [ "${1:-}" = "--self-test" ]; then self_test; exit $?; fi
run_build

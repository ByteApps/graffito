#!/usr/bin/env bash
# Wait until a freshly booted emulator has settled, so tests do not run into Android's own start-up.
#
# sys.boot_completed and the package service are not enough. On #173 (run 51017711005) two of four shards failed
# within 40 s of "Boot completed": one ran no test (the phone process was killed, then the system process crashed
# during the install), and in the other SystemUI hung and was killed during the first test, which stopped the app's window.
# Measured on a 2-core API 36 emulator on a Mac (2026-12-22): the CPU was 96-99% busy for 52 s after boot, under 50%
# from 78 s and 8% at 98 s.
#
# Settled = SAMPLES samples in a row, INTERVAL seconds apart, in which the CPU was under BUSY_MAX percent busy since
# the last sample and system_server, SystemUI and the phone process kept their process ids. After SETTLE_MAX seconds
# it warns and exits 0: a slow device is not a test failure, and the tests decide.
#
# Usage: scripts/emulator-settle.sh [--self-test]
# Env: ADB (default adb; ANDROID_SERIAL picks the device), BUSY_MAX (50), SAMPLES (3), INTERVAL (5), SETTLE_MAX (180).
set -uo pipefail

# sample: "<total jiffies> <idle jiffies> <pid> <pid> <pid>", or nothing when the device does not answer in full.
sample() {
  # A hung adb must not outlive the cap: 15 s per call where `timeout` exists (Linux; not stock macOS).
  local limit=(); command -v timeout >/dev/null 2>&1 && limit=(timeout 15)
  ${limit[@]+"${limit[@]}"} "${ADB:-adb}" shell 'head -n 1 /proc/stat; pidof system_server; pidof com.android.systemui; pidof com.android.phone' 2>/dev/null </dev/null \
    | tr -d '\r' | awk 'NR==1 && $1=="cpu" {t=0; for(i=2;i<=8;i++) t+=$i; idle=$5+$6; ok=1} NR>1 && $1 ~ /^[0-9]+$/ {p=p" "$1; n++}
                        END {if (ok && n==3) print t, idle p}'
}

settle() {
  local max="${BUSY_MAX:-50}" need="${SAMPLES:-3}" every="${INTERVAL:-5}" cap="${SETTLE_MAX:-180}"
  local start=$SECONDS quiet=0 last="" now busy why="no sample"
  while [ $((SECONDS - start)) -lt "$cap" ]; do
    now="$(sample)"
    if [ -z "$now" ]; then quiet=0; why="system processes not all up"
    elif [ -n "$last" ]; then
      busy="$(awk -v a="$last" -v b="$now" 'BEGIN {split(a,x," "); split(b,y," "); d=y[1]-x[1]; print (d>0) ? int(100-100*(y[2]-x[2])/d) : 100}')"
      if [ "$(cut -d' ' -f3- <<<"$last")" != "$(cut -d' ' -f3- <<<"$now")" ]; then quiet=0; why="a system process restarted"
      elif [ "$busy" -ge "$max" ]; then quiet=0; why="CPU ${busy}% busy"
      else quiet=$((quiet + 1)); why="CPU ${busy}% busy"; fi
      if [ "$quiet" -ge "$need" ]; then echo "emulator settled after $((SECONDS - start)) s ($why)"; return 0; fi
    fi
    last="$now"
    sleep "$every"
  done
  echo "::warning::emulator not settled after ${cap} s ($why); running the tests anyway"
}

self_test() {
  local t rc=0; t="$(mktemp -d)"; trap "rm -rf '$t'" EXIT # expanded now: \$t is local
  # A fake adb: call N prints line N of $t/script ("<busy jiffies added> <idle added> <pids>"), then repeats the last.
  cat > "$t/adb" <<'FAKE'
#!/usr/bin/env bash
d="$(dirname "$0")"; n=$(($(cat "$d/n") + 1)); echo "$n" > "$d/n"
line="$(sed -n "${n}p" "$d/script")"; [ -n "$line" ] || line="$(tail -n 1 "$d/script")"
[ "$line" = down ] && exit 1
read -r b i pids <<<"$line"; read -r B I < "$d/sum"; B=$((B + b)); I=$((I + i)); echo "$B $I" > "$d/sum"
printf 'cpu  %s 0 0 %s 0 0 0 0 0 0\r\n' "$B" "$I"; for p in $pids; do printf '%s\r\n' "$p"; done
FAKE
  chmod +x "$t/adb"
  check() { # check <name> <pattern> <calls> <script lines...>
    local name="$1" want="$2" calls="$3" out st cap=2; shift 3
    [ "$calls" = any ] || cap=30 # a case that settles returns early; the slack is for a loaded runner
    printf '%s\n' "$@" > "$t/script"; echo 0 > "$t/n"; echo "100 100" > "$t/sum"
    out="$(ADB="$t/adb" INTERVAL=0.05 SETTLE_MAX="$cap" BUSY_MAX=50 SAMPLES=3 settle)"; st=$?
    if [ "$st" = 0 ] && grep -q "$want" <<<"$out" && { [ "$calls" = any ] || [ "$(cat "$t/n")" = "$calls" ]; }; then echo "ok   $name"
    else echo "FAIL $name: $(cat "$t/n") calls, exit $st: $out"; rc=1; fi
  }
  check "a quiet device settles after 3 quiet samples" "settled after" 4 "10 90 1 2 3"
  check "a busy start is waited out" "settled after" 6 "97 3 1 2 3" "97 3 1 2 3" "97 3 1 2 3" "10 90 1 2 3"
  check "one busy sample starts the count again" "settled after" 7 "10 90 1 2 3" "10 90 1 2 3" "10 90 1 2 3" "90 10 1 2 3" "10 90 1 2 3"
  check "a restarted process starts the count again" "settled after" 6 "10 90 1 2 3" "10 90 1 2 3" "10 90 1 9 3"
  check "a missing process is not settled" "::warning::.*not all up" any "10 90 1 2"
  check "a device that does not answer is not settled" "::warning::.*not all up" any down
  check "a device that stays busy warns and goes on" "::warning::.*97% busy" any "97 3 1 2 3"
  [ "$rc" = 0 ] && echo "emulator-settle: self-test ok"
  return "$rc"
}

if [ "${1:-}" = "--self-test" ]; then self_test; else settle; fi

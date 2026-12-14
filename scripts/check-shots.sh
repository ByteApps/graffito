#!/usr/bin/env bash
# Gate: no black or blank screenshots. Fails (exit 1) and names every image in
# DIR that is near-uniform: the standard deviation of luminance over a 64x64
# downsample is below THRESHOLD (default 0.01 on a 0..1 scale). A real screen
# has text/chrome and sits far above that; a FLAG_SECURE capture, a blank
# window or a white-screen failure sits at ~0.
# Usage: check-shots.sh DIR [THRESHOLD]   (also: --self-test)
set -u
THRESHOLD="${2:-0.01}"

stddev_of() { # file -> normalized luminance stddev, or "ERR"
  magick "$1" -alpha off -resize 64x64! -colorspace Gray -format '%[fx:standard_deviation]' info: 2>/dev/null || echo ERR
}

check_dir() { # dir threshold -> prints offenders, returns 1 if any
  local dir="$1" th="$2" f sd bad=0 n=0
  command -v magick >/dev/null || { echo "check-shots: ImageMagick (magick) not found"; return 1; }
  while IFS= read -r f; do
    n=$((n+1))
    sd="$(stddev_of "$f")"
    if [ "$sd" = ERR ]; then echo "UNREADABLE SHOT: $f"; bad=$((bad+1)); continue; fi
    if awk -v s="$sd" -v t="$th" 'BEGIN{exit !(s<t)}'; then
      echo "UNIFORM SHOT (stddev $sd < $th): $f"; bad=$((bad+1))
    fi
  done < <(find "$dir" -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' \) | sort)
  echo "check-shots: $n image(s) in $dir, $bad bad"
  [ "$bad" = 0 ]
}

if [ "${1:-}" = --self-test ]; then
  d="$(mktemp -d)"; trap 'rm -rf "$d"' EXIT
  magick -size 1080x2400 xc:black "$d/black.png"
  magick -size 1080x2400 xc:white "$d/white.png"
  magick -size 1080x2400 gradient:'#223344-#ccddee' -fill white -draw 'rectangle 100,300 900,500' -fill black -draw 'rectangle 150,350 600,450' "$d/real.png"
  out="$(check_dir "$d" "$THRESHOLD")"; rc=$?
  echo "$out"
  [ $rc = 1 ] && echo "$out" | grep -q 'black.png' && echo "$out" | grep -q 'white.png' && ! echo "$out" | grep -q 'real.png' \
    && { echo "self-test OK: black and white flagged, real passes"; exit 0; }
  echo "self-test FAILED"; exit 1
fi

[ -n "${1:-}" ] || { echo "usage: check-shots.sh DIR [THRESHOLD] | --self-test"; exit 2; }
check_dir "$1" "$THRESHOLD"

#!/usr/bin/env bash
# Build the UniFFI bridge (graffito-ffi) for the native apps.
#
#   scripts/build-bridge.sh [--apple] [--android] [--check] [--test-hooks]
#
# --apple    static libs for ios-sim / ios / macOS (arm64), Swift bindings into
#            apple/GraffitoKit/Sources, apple/GraffitoKit/GraffitoFFI.xcframework
# --android  cargo-ndk arm64-v8a libgraffito_ffi.so (16 KB pages) into
#            android/native/app/src/main/jniLibs, Kotlin bindings into
#            android/native/app/src/main/java
# --check    regenerate the bindings into a temp dir and fail if they differ
#            from the committed ones (builds the libs, writes nothing in-tree)
# --test-hooks  build with graffito-ffi's `test-hooks` feature (Android: the
#            instrumented tests need storage_probe; Apple: the test host
#            needs GRAFFITO_KEYCHAIN_MEMORY=1 honoured, because the libs are
#            always release builds). Off by default: a plain build, which a
#            store build would use, has the hooks compiled out
#            (test_hooks_enabled() == false). After the build the .so / the
#            Apple static libs are scanned for the hooks marker string and
#            the script fails if its presence does not match the requested
#            mode; jniLibs/.graffito-ffi-mode and
#            apple/GraffitoKit/.graffito-ffi-mode record the mode.
#            scripts/check-release-no-hooks.sh (an Xcode build phase) fails
#            a Release configuration that would link a hooks-on library.
# default    both platforms.
#
# No code signing happens here. Bash 3.2 compatible.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

DO_APPLE=0; DO_ANDROID=0; CHECK=0; HOOKS=0
for a in "$@"; do
  case "$a" in
    --apple) DO_APPLE=1 ;;
    --android) DO_ANDROID=1 ;;
    --check) CHECK=1 ;;
    --test-hooks) HOOKS=1 ;;
    -h|--help) sed -n 2,22p "$0"; exit 0 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done
if [ $DO_APPLE = 0 ] && [ $DO_ANDROID = 0 ]; then DO_APPLE=1; DO_ANDROID=1; fi

CRATE=graffito-ffi
LIB=libgraffito_ffi
KIT="$ROOT/apple/GraffitoKit"
SWIFT_SRC="$KIT/Sources"
JNI="$ROOT/android/native/app/src/main/jniLibs"
KOTLIN_SRC="$ROOT/android/native/app/src/main/java"
BINDGEN="cargo run --locked -q -p $CRATE --bin uniffi-bindgen --"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

compare() { # generated-dir committed-dir label
  if ! diff -r "$1" "$2" >/dev/null 2>&1; then
    echo "FAIL: generated $3 differs from committed ($2)" >&2
    diff -r "$1" "$2" | head -20 >&2 || true
    exit 1
  fi
  echo "ok: $3 bindings match committed"
}

if [ $DO_APPLE = 1 ]; then
  TARGETS="aarch64-apple-ios-sim aarch64-apple-ios aarch64-apple-darwin"
  AFEAT=""; [ $HOOKS = 1 ] && AFEAT="--features test-hooks"
  for t in $TARGETS; do
    # shellcheck disable=SC2086
    cargo build --locked --release -p $CRATE --target "$t" $AFEAT
  done
  # The built libs must match the requested mode (marker as for Android).
  for t in $TARGETS; do
    if grep -aqF "graffito-ffi:test-hooks=on" "target/$t/release/$LIB.a"; then HAS=1; else HAS=0; fi
    if [ "$HAS" != "$HOOKS" ]; then
      echo "FAIL: target/$t/release/$LIB.a test-hooks marker present=$HAS but --test-hooks=$HOOKS requested" >&2
      rm -f "target/$t/release/$LIB.a"
      exit 1
    fi
  done
  echo "ok: Apple libs marker matches mode (hooks=$HOOKS)"

  # Library mode reads the UniFFI metadata embedded in the static lib.
  GEN="$TMP/swift"; mkdir -p "$GEN/sources" "$GEN/headers"
  $BINDGEN generate --library "target/aarch64-apple-darwin/release/$LIB.a" \
    --language swift --out-dir "$GEN/all"
  cp "$GEN/all/graffito_ffi.swift" "$GEN/sources/"
  cp "$GEN/all/graffito_ffiFFI.h" "$GEN/headers/"
  cp "$GEN/all/graffito_ffiFFI.modulemap" "$GEN/headers/module.modulemap"

  if [ $CHECK = 1 ]; then
    compare "$GEN/sources" "$SWIFT_SRC" "Swift"
  else
    mkdir -p "$SWIFT_SRC"
    cp "$GEN/sources/graffito_ffi.swift" "$SWIFT_SRC/"
    rm -rf "$KIT/GraffitoFFI.xcframework"
    ARGS=""
    for t in $TARGETS; do
      ARGS="$ARGS -library target/$t/release/$LIB.a -headers $GEN/headers"
    done
    # shellcheck disable=SC2086
    xcodebuild -create-xcframework $ARGS -output "$KIT/GraffitoFFI.xcframework" >/dev/null
    # Gitignored stamp next to the xcframework: which mode it was built in.
    if [ $HOOKS = 1 ]; then echo test-hooks > "$KIT/.graffito-ffi-mode"; else echo default > "$KIT/.graffito-ffi-mode"; fi
    echo "built $KIT/GraffitoFFI.xcframework"
  fi
fi

if [ $DO_ANDROID = 1 ]; then
  export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
  if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort | tail -1)"
    export ANDROID_NDK_HOME
  fi
  # 16 KB page size (Android 15+ devices; required by Play for new targets).
  # Target-specific so host build scripts (macOS ld) do not see the flag.
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
  OUT="$JNI"; [ $CHECK = 1 ] && OUT="$TMP/jni"
  # Hooks only on explicit opt-in (--test-hooks); never by default.
  FEAT=""; [ $HOOKS = 1 ] && FEAT="--features test-hooks"
  # shellcheck disable=SC2086
  cargo ndk -t arm64-v8a -o "$OUT" build --locked --release -p $CRATE $FEAT
  SO="$OUT/arm64-v8a/libgraffito_ffi.so"
  # The built artifact must match the requested mode. The marker string is
  # compiled in only with `test-hooks` and survives strip (see
  # graffito-ffi/src/lib.rs), so its presence in the .so is the truth.
  MARKER="graffito-ffi:test-hooks=on"
  if grep -aqF "$MARKER" "$SO"; then HAS=1; else HAS=0; fi
  if [ "$HAS" != "$HOOKS" ]; then
    echo "FAIL: $SO test-hooks marker present=$HAS but --test-hooks=$HOOKS requested" >&2
    rm -f "$SO"
    exit 1
  fi
  if [ $CHECK = 0 ]; then
    # Gitignored stamp (jniLibs is) recording which mode this .so was built in.
    if [ $HOOKS = 1 ]; then MODE=test-hooks; else MODE=default; fi
    echo "$MODE" > "$JNI/.graffito-ffi-mode"
  fi
  # The shipped .so is stripped (profile.release), which drops the UniFFI
  # metadata. The metadata is target-independent, so bindgen reads the host
  # static lib instead.
  cargo build --locked --release -p $CRATE
  META="target/release/$LIB.a"

  GEN="$TMP/kotlin"
  $BINDGEN generate --library "$META" --language kotlin --no-format --out-dir "$GEN"
  if [ $CHECK = 1 ]; then
    compare "$GEN/uniffi" "$KOTLIN_SRC/uniffi" "Kotlin"
  else
    mkdir -p "$KOTLIN_SRC"
    cp -R "$GEN"/. "$KOTLIN_SRC"/
    echo "built $SO"
  fi
fi

#!/usr/bin/env bash
# Build the UniFFI bridge (graffito-ffi) for the native apps.
#
#   scripts/build-bridge.sh [--apple] [--android] [--contract] [--check] [--test-hooks] [--block-store]
#
# --apple    static libs for ios-sim / ios / macOS (arm64), Swift bindings into
#            apple/GraffitoKit/Sources, apple/GraffitoKit/GraffitoFFI.xcframework.
#            With --test-hooks everything goes to separate places so the two
#            modes never overwrite each other: cargo --target-dir
#            target/test-hooks and apple/GraffitoKit/test-hooks/
#            GraffitoFFI.xcframework (Swift sources are shared, not rewritten)
# --android  cargo-ndk arm64-v8a libgraffito_ffi.so (16 KB pages) into
#            android/native/app/src/main/jniLibs, Kotlin bindings into
#            android/native/app/src/main/java. With --test-hooks the hooks-on
#            .so goes to its own cargo --target-dir target/test-hooks and to
#            android/native/app/src/debug/jniLibs (the debug source set:
#            used by debug/androidTest builds only, never by release); the
#            main jniLibs and the committed Kotlin bindings are not touched
# --contract regenerate the golden interface dump graffito-ffi/contract/
#            interface.txt (every exported type, field, variant, function and
#            method, from the library's UniFFI metadata). Alone it touches
#            nothing else. Do this deliberately, in its own pull request:
#            docs/plans/native-ui-contracts.md
# --check    regenerate the bindings into a temp dir and fail if they differ
#            from the committed ones (builds the libs, writes nothing in-tree).
#            Also fails if the golden interface dump differs.
#            The bridge has two UniFFI components (graffito_shell: the shell
#            types; graffito_ffi: the app object), so there are two Swift
#            files, two C headers (one modulemap with both modules) and two
#            Kotlin packages.
# --test-hooks  build with graffito-ffi's `test-hooks` feature (Android: the
#            instrumented tests need storage_probe; Apple: the test host
#            needs GRAFFITO_KEYCHAIN_MEMORY=1 honoured, because the libs are
#            always release builds). Off by default: a plain build, which a
#            store build would use, has the hooks compiled out
#            (test_hooks_enabled() == false). After the build the .so / the
#            Apple static libs are scanned for the hooks marker string and
#            the script fails if its presence does not match the requested
#            mode; jniLibs/.graffito-ffi-mode,
#            apple/GraffitoKit/.graffito-ffi-mode and
#            apple/GraffitoKit/test-hooks/.graffito-ffi-mode record the mode.
#            scripts/check-release-no-hooks.sh (an Xcode build phase) fails
#            a Release configuration that would link a hooks-on library.
#            Android keeps the modes apart the same way: main/jniLibs
#            (default) vs debug/jniLibs (hooks), each with its own stamp.
# --block-store  Android only: build with graffito-ffi's `block-store` feature (the
#            cloud backup of the key), which no app has yet. So only with
#            --check, which leaves no library behind, or --test-hooks, for
#            BlockStoreBridgeTest (Gradle needs -Pgraffito.blockStore=true too).
#            The .so is scanned for it either way.
# Each build is serialised by a lock under target/.locks (scripts/dir-lock.sh;
# BUILD_LOCK_TIMEOUT seconds, default 1800).
# default    both platforms.
#
# No code signing happens here. Bash 3.2 compatible.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# Every native build passes through here, so this is where a fresh clone gets
# the pre-push host check turned on (no-op once set, and in CI).
scripts/ensure-git-hooks.sh || true
export PATH="$HOME/.cargo/bin:$PATH"

DO_APPLE=0; DO_ANDROID=0; CHECK=0; HOOKS=0; CONTRACT=0; BLOCK=0
for a in "$@"; do
  case "$a" in
    --apple) DO_APPLE=1 ;;
    --android) DO_ANDROID=1 ;;
    --check) CHECK=1 ;;
    --contract) CONTRACT=1 ;;
    --test-hooks) HOOKS=1 ;;
    --block-store) BLOCK=1 ;;
    -h|--help) sed -n 2,47p "$0"; exit 0 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done
if [ $BLOCK = 1 ] && { [ $DO_ANDROID = 0 ] || [ $DO_APPLE = 1 ] || [ "$CHECK$HOOKS" = 00 ]; }; then
  echo "--block-store needs --android alone, with --check or --test-hooks" >&2
  exit 2
fi
if [ $DO_APPLE = 0 ] && [ $DO_ANDROID = 0 ] && [ $CONTRACT = 0 ]; then DO_APPLE=1; DO_ANDROID=1; fi

CRATE=graffito-ffi
LIB=libgraffito_ffi
KIT="$ROOT/apple/GraffitoKit"
SWIFT_SRC="$KIT/Sources"
JNI="$ROOT/android/native/app/src/main/jniLibs"
JNI_HOOKS="$ROOT/android/native/app/src/debug/jniLibs"
KOTLIN_SRC="$ROOT/android/native/app/src/main/java"
BINDGEN="cargo run --locked -q -p $CRATE --bin uniffi-bindgen --"

# shellcheck source=dir-lock.sh
. "$ROOT/scripts/dir-lock.sh"
LOCKS="$ROOT/target/.locks"
HELD=""
take_lock() { # name
  acquire_dir_lock "$LOCKS/$1" "$1" || exit 1
  HELD="$HELD $LOCKS/$1"
}

TMP="$(mktemp -d)"
cleanup() {
  rm -rf "$TMP"
  for l in $HELD; do release_dir_lock "$l"; done
}
trap cleanup EXIT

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
  # The hooks-on build has its own cargo target dir and xcframework folder.
  if [ $HOOKS = 1 ]; then
    take_lock apple-test-hooks
    AFEAT="--features test-hooks"; TD="target/test-hooks"; KOUT="$KIT/test-hooks"; AMODE=test-hooks
  else
    take_lock apple-default
    AFEAT=""; TD="target"; KOUT="$KIT"; AMODE=default
  fi
  for t in $TARGETS; do
    # shellcheck disable=SC2086
    cargo build --locked --release -p $CRATE --target "$t" --target-dir "$TD" $AFEAT
  done
  # The built libs must match the requested mode (marker as for Android).
  for t in $TARGETS; do
    if grep -aqF "graffito-ffi:test-hooks=on" "$TD/$t/release/$LIB.a"; then HAS=1; else HAS=0; fi
    if [ "$HAS" != "$HOOKS" ]; then
      echo "FAIL: $TD/$t/release/$LIB.a test-hooks marker present=$HAS but --test-hooks=$HOOKS requested" >&2
      rm -f "$TD/$t/release/$LIB.a"
      exit 1
    fi
  done
  echo "ok: Apple libs marker matches mode (hooks=$HOOKS)"

  # Library mode reads the UniFFI metadata embedded in the static lib.
  GEN="$TMP/swift"; mkdir -p "$GEN/sources" "$GEN/headers"
  $BINDGEN generate --library "$TD/aarch64-apple-darwin/release/$LIB.a" \
    --language swift --out-dir "$GEN/all"
  cp "$GEN/all/graffito_ffi.swift" "$GEN/all/graffito_shell.swift" "$GEN/sources/"
  cp "$GEN/all/graffito_ffiFFI.h" "$GEN/all/graffito_shellFFI.h" "$GEN/headers/"
  cat "$GEN/all/graffito_ffiFFI.modulemap" "$GEN/all/graffito_shellFFI.modulemap" > "$GEN/headers/module.modulemap"

  if [ $CHECK = 1 ]; then
    compare "$GEN/sources" "$SWIFT_SRC" "Swift"
  else
    # The Swift bindings are identical in both modes and committed: only the
    # default build writes them.
    if [ $HOOKS = 0 ]; then
      mkdir -p "$SWIFT_SRC"
      cp "$GEN/sources/graffito_ffi.swift" "$GEN/sources/graffito_shell.swift" "$SWIFT_SRC/"
    fi
    mkdir -p "$KOUT"
    rm -rf "$KOUT/GraffitoFFI.xcframework"
    ARGS=""
    for t in $TARGETS; do
      ARGS="$ARGS -library $TD/$t/release/$LIB.a -headers $GEN/headers"
    done
    # shellcheck disable=SC2086
    xcodebuild -create-xcframework $ARGS -output "$KOUT/GraffitoFFI.xcframework" >/dev/null
    # Gitignored stamp next to the xcframework: which mode it was built in.
    echo "$AMODE" > "$KOUT/.graffito-ffi-mode"
    echo "built $KOUT/GraffitoFFI.xcframework"
  fi
fi

if [ $DO_ANDROID = 1 ]; then
  if [ $HOOKS = 1 ]; then take_lock android-test-hooks; else take_lock android-default; fi
  export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
  if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort | tail -1)"
    export ANDROID_NDK_HOME
  fi
  # 16 KB page size (Android 15+ devices; required by Play for new targets).
  # Target-specific so host build scripts (macOS ld) do not see the flag.
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
  OUT="$JNI"; [ $HOOKS = 1 ] && OUT="$JNI_HOOKS"; [ $CHECK = 1 ] && OUT="$TMP/jni"
  # Hooks only on explicit opt-in (--test-hooks); never by default. The
  # hooks-on build has its own cargo target dir, like the Apple one.
  FEAT=""; ATD="target"
  if [ $HOOKS = 1 ]; then FEAT="--features test-hooks"; ATD="target/test-hooks"; fi
  if [ $BLOCK = 1 ]; then FEAT="$FEAT --features block-store"; fi
  # --platform 34: the native app's minSdk (Android 14, Sal 2026-12-18), so
  # the .so links against the API-34 sysroot; keep in step with
  # android/native/app/build.gradle.kts.
  # shellcheck disable=SC2086
  cargo ndk -t arm64-v8a --platform 34 -o "$OUT" build --locked --release -p $CRATE --target-dir "$ATD" $FEAT
  SO="$OUT/arm64-v8a/libgraffito_ffi.so"
  # The built artifact must match the requested mode. The marker string is
  # compiled in only with `test-hooks` and survives strip (see
  # graffito-ffi/src/lib.rs), so its presence in the .so is the truth.
  MARKER="graffito-ffi:test-hooks=on"
  if grep -aqF "$MARKER" "$SO"; then HAS=1; else HAS=0; fi
  if [ "$HAS" != "$HOOKS" ]; then
    echo "FAIL: $SO test-hooks marker present=$HAS but --test-hooks=$HOOKS requested" >&2
    # Remove the stamp too, so a deleted .so is never left looking built.
    rm -f "$SO"; [ $CHECK = 0 ] && rm -f "$OUT/.graffito-ffi-mode"
    exit 1
  fi
  # The same for the cloud backup, told by the name of its Kotlin class.
  if grep -aqF "com/byteapps/graffito/platform/BlockStoreBridge" "$SO"; then HAS=1; else HAS=0; fi
  if [ "$HAS" != "$BLOCK" ]; then
    echo "FAIL: $SO has the Block Store code=$HAS but --block-store=$BLOCK requested" >&2
    rm -f "$SO"; [ $CHECK = 0 ] && rm -f "$OUT/.graffito-ffi-mode"
    exit 1
  fi
  if [ $CHECK = 0 ]; then
    # Gitignored stamp (jniLibs is) recording which mode this .so was built in.
    if [ $HOOKS = 1 ]; then MODE=test-hooks; else MODE=default; fi
    echo "$MODE" > "$OUT/.graffito-ffi-mode"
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
    # The Kotlin bindings are identical in both modes and committed: only
    # the default build writes them.
    if [ $HOOKS = 0 ]; then
      mkdir -p "$KOTLIN_SRC"
      cp -R "$GEN"/. "$KOTLIN_SRC"/
    fi
    echo "built $SO"
  fi
fi

# Golden interface dump (host library; the metadata is target-independent and
# identical with or without --test-hooks).
if [ $CONTRACT = 1 ] || [ $CHECK = 1 ]; then
  cargo build --locked --release -p $CRATE
  cargo build --locked --release -p $CRATE --bin contract-dump
  GOLDEN="$ROOT/$CRATE/contract/interface.txt"
  mkdir -p "$TMP/contract"
  "$ROOT/target/release/contract-dump" "$ROOT/target/release/$LIB.a" > "$TMP/contract/interface.txt"
  if [ $CHECK = 1 ]; then
    if ! diff "$TMP/contract/interface.txt" "$GOLDEN" >/dev/null 2>&1; then
      echo "FAIL: the bridge interface differs from the golden dump ($CRATE/contract/interface.txt)" >&2
      diff "$TMP/contract/interface.txt" "$GOLDEN" | head -20 >&2 || true
      echo "An intended change must be additive or bump CONTRACT_VERSION, as its own PR; regenerate with: scripts/build-bridge.sh --contract" >&2
      exit 1
    fi
    echo "ok: interface dump matches committed"
  else
    mkdir -p "$(dirname "$GOLDEN")"
    cp "$TMP/contract/interface.txt" "$GOLDEN"
    echo "wrote $CRATE/contract/interface.txt"
  fi
fi

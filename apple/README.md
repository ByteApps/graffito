# Graffito for Apple platforms (native SwiftUI)

One SwiftUI multiplatform app (iOS 26 + macOS 26) on top of the Rust core,
bridged with UniFFI. This is the M0 spike: it proves the bridge end to end.
See `docs/plans/native-ui-migration.md`. The root `project.yml` belongs to the
Slint app and is unrelated.

```
apple/
  project.yml            xcodegen spec (target Graffito, GraffitoUITests)
  Graffito/              SwiftUI app + @Observable model implementing AppListener
  GraffitoUITests/       XCUITest: tap, type a mnemonic, assert the bridge answers
  GraffitoKit/
    Sources/             generated Swift bindings (committed)
    GraffitoFFI.xcframework/   generated static libs + headers (git-ignored)
```

## Build and test

```sh
scripts/build-bridge.sh --apple        # once, and after any graffito-ffi change
cd apple && xcodegen generate          # the .xcodeproj is not committed
xcodebuild test -scheme Graffito \
  -destination 'platform=iOS Simulator,name=iPhone 18 Pro' CODE_SIGNING_ALLOWED=NO
xcodebuild build -scheme Graffito -destination 'platform=macOS'
```

The project links the hooks-off xcframework in `apple/GraffitoKit` unless
the build setting `GRAFFITO_FFI_DIR` points elsewhere. Test runs use the
hooks-on one: `scripts/build-bridge.sh --apple --test-hooks`, then add
`GRAFFITO_FFI_DIR=$PWD/apple/GraffitoKit/test-hooks` to the `xcodebuild`
command (`native-verify.sh` and `mac-driver-test.sh` do). The two builds
live in separate folders and never overwrite each other.

Nothing here is signed with a real identity: simulator builds are unsigned and
the macOS build uses ad-hoc "Sign to Run Locally". Do not run the XCUITest on
macOS unattended, since it drives the real pointer and keyboard.

## Driving the Mac app without the pointer or keyboard

macOS Debug builds contain an in-process test host
(`Graffito/DriverServer.swift`, `#if os(macOS) && DEBUG`). It is active only
when `GRAFFITO_DRIVER_SOCKET=<path>` is set: the app then becomes an
accessory app (never activated, so it cannot take focus), parks its window in
the bottom-right corner, and listens on that Unix socket (mode 0600) for
line-delimited JSON. Commands: `ping`, `tree`, `tap` (`id`), `type` (`id`,
`text`), `value` (`id`), `screenshot` (`path`), `axdump`, `quit`. `ping` also reports `hooks` (whether the bridge was built with `test-hooks`, see `docs/native-verify.md`). Taps are
synthesised `NSEvent`s handed to the app's own `NSWindow.sendEvent`; typing
makes the field editor first responder inside the window and inserts text;
screenshots are `cacheDisplay` of the window's own views. Nothing is posted to
the system event stream, so the real pointer, keyboard and focus are untouched.

Files: `screenshot` writes only inside one directory fixed at launch
(`GRAFFITO_DRIVER_SHOTS`, else a dedicated `<socket path>.shots` directory created mode 0700, never the socket's parent). A relative
`path` is taken inside it; an absolute one must resolve inside it; any `..`
component, an empty path, or a symlink that leaves it is refused; the file is written through a descriptor opened relative to the checked directory with `O_NOFOLLOW`, so a path swapped for a symlink after the check cannot redirect the write. At startup
a stale socket at `GRAFFITO_DRIVER_SOCKET` is removed only if `lstat` says it
is a socket; anything else makes the app exit and is left alone.

Elements are found by `.driverID("id")` (in `DriverID.swift`), which sets the
accessibility identifier and records the view's frame for the driver. SwiftUI
does not expose its accessibility tree in-process without an assistive client
(`axdump` shows only the hosting view), so the registry is the lookup path.
Use `.driverID(id, value: ...)` on labels so `value` can read them.

```sh
python3 scripts/mac_driver.py /tmp/g1.sock tap id=incrementButton
bash scripts/tests/mac-driver-test.sh   # builds, runs two instances, asserts
```

Debug macOS builds turn the app sandbox off so the socket can live anywhere;
Release stays sandboxed and contains none of this code. Build Release with
`ARCHS=arm64` (the XCFramework is arm64-only). The UI under test must use
`.driverID`; tests must set a temporary data dir and in-memory keychain.

## The bridge build

`scripts/build-bridge.sh [--apple] [--android] [--check]` (default: both).

- `--apple` builds release static libs of `graffito-ffi` for
  `aarch64-apple-ios-sim`, `aarch64-apple-ios` and `aarch64-apple-darwin`,
  generates the Swift bindings in UniFFI library mode, and assembles
  `GraffitoKit/GraffitoFFI.xcframework`.
- `--android` builds `arm64-v8a` `libgraffito_ffi.so` with `cargo ndk`
  (16 KB page alignment) into `android/native/app/src/main/jniLibs/`, and
  generates Kotlin bindings into `android/native/app/src/main/java/`.
- `--check` regenerates the bindings in a temp dir and fails if they differ
  from the committed ones. Run it in CI after any change to `graffito-ffi`.

Generated and committed: `GraffitoKit/Sources/graffito_ffi.swift` and the
Kotlin bindings. Generated and ignored: the XCFramework and the `.so`.
Tools are found through `PATH`, `ANDROID_HOME` (default
`~/Library/Android/sdk`) and `ANDROID_NDK_HOME` (default: newest NDK there).

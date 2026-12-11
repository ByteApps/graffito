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

Nothing here is signed with a real identity: simulator builds are unsigned and
the macOS build uses ad-hoc "Sign to Run Locally". Do not run the XCUITest on
macOS unattended, since it drives the real pointer and keyboard.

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

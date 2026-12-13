# Graffito for Apple platforms (native SwiftUI)

One SwiftUI multiplatform app (iOS 26 + macOS 26) on top of the Rust core,
bridged with UniFFI. This is Wave 0 ("Skeleton") of the native-UI migration
(`docs/plans/native-ui-migration.md`): the bridge, navigation, screenshot and
test pipeline end to end, with two real screens (`info`, `terms`). The root
`project.yml` belongs to the Slint app and is unrelated.

```
apple/
  project.yml            xcodegen spec (targets Graffito, GraffitoTests, GraffitoUITests)
  Graffito/
    GraffitoApp.swift    @main; WindowGroup (+ Settings scene on macOS)
    AppModel.swift       @Observable model: one GraffitoApp, AppListener, LaunchConfig
    Navigation.swift     Route -> slug / screen id / section (tab) mapping
    RootView_iOS.swift   tab bar + NavigationStack per tab, terms cover
    RootView_macOS.swift NavigationSplitView, terms sheet, Settings scene
    Theme.swift          Bitcoin orange, primary (glass prominent) button
    DriverID.swift       the one way to set an accessibility id
    Screens/             InfoScreen, TermsScreen, PlaceholderScreen, RoutedScreen
    DriverServer.swift   macOS Debug test host (socket)
  GraffitoTests/         unit tests on the bridge, model, ids, flow specs
  GraffitoUITests/       iOS XCUITest: F14 tour, info, terms, screenshots
  GraffitoKit/
    Sources/             generated Swift bindings (committed, never edited)
    GraffitoFFI.xcframework/   generated static libs + headers (git-ignored)
```

## How the skeleton works

- **Model.** `AppModel` (main actor, `@Observable`) owns one `GraffitoApp`
  and subscribes with an `AppListener`. Rust calls it from its own thread;
  `changed(sections)` hops to the main actor and re-pulls only the named
  sections (Wave 0 reads `ui`, `info`, `terms`). Screens read value-type
  views from the model and send `model.dispatch(Action)`. The contract
  version is asserted at start-up.
- **Navigation is the shell's.** The one current screen is `model.route`.
  The containers derive everything from it and keep no stack of their own:
  iOS puts the route in one of three tabs (Notes, Wallet, Settings; the
  six setup routes use a tab-less full-screen flow), shows the section root,
  and pushes the route when it is not a root (path = `[route]` or `[]`). A
  user pop (back button or swipe) is translated into `.ui(.navBack)`. If the
  shell's route is still the same shortly after (the route reaches the model
  asynchronously), `AppModel.userPopped(from:)` bumps `navResync`, which the
  stack reads and is keyed on, so it is rebuilt from the route. That logic is
  unit-tested (`testUserPopResyncsOnlyWhenTheShellStaysPut`); the swipe
  gesture itself and the visual snap-back are not driven by any test. Tab taps send
  `ui.select-tab` (`.ui(.selectTab(.notes | .wallet | .settings))`). macOS: sidebar
  selection is derived from the route, the Notebooks and Coins rows send
  `ui.select-tab` and the others their open-actions, the detail column renders
  the route; Settings (Cmd+,) is a `Settings` scene with an About tab.
- **Placement.** info: pushed from Settings (iOS), detail column and the
  Settings About tab (macOS). terms: full-screen cover in first-run accept
  mode (`UiView.termsAcceptMode`) and pushed when re-viewed (iOS); sheet
  (macOS).
- **Look.** iOS/macOS 26 SDK (Xcode 27.2): `Tab`, `tabBarMinimizeBehavior`,
  `.buttonStyle(.glassProminent)` (the iOS primary action, `#F7931A` fill, black
  label; macOS uses a custom filled-capsule style because glass does not draw in the driver's render), a 44 pt `glassEffect` back circle and
  the system glass bars compile and are used with no availability gate (the
  deployment target is 26.0). `glassEffect` is not used: nothing in Wave 0 is
  a custom floating control. Light and dark follow the system; text uses
  Dynamic Type styles; targets are at least 44 pt.
- **Identifiers.** Set only through `.driverID("<id>")` (`DriverID.swift`),
  screen roots through `.screenRoot(route)` (`screen.<route>`). A unit test
  (`NativeSkeletonTests`) scans the app sources and fails on any literal not
  in `accessibilityIds()` or any non-literal use outside `DriverID.swift`.
- **Secrets.** Screen code never names the raw wire types (existing test).

## Running a fixture

With a test-hooks bridge (`GRAFFITO_FFI_DIR=apple/GraffitoKit/test-hooks`,
built by `scripts/ensure-apple-hooks.sh`) the app serves a fixture instead of
a real identity:

```sh
GRAFFITO_FIXTURE=info  GRAFFITO_KEYCHAIN_MEMORY=1 .../Graffito   # or -GRAFFITO_FIXTURE info
GRAFFITO_FIXTURE=terms-accept ...                                 # first-run accept mode
```

A normal launch (hooks-off bridge) ignores the fixture variable. In fixture mode
the screen root's accessibility value reads
`route=<slug>;dispatched=<action>|...`, which the iOS UI tests use; on macOS
the driver has `route`, `dispatched`, `load_fixture` (`name`), `appearance`
(`light|dark|system`) and `texts` commands (all require hooks; `load_fixture`
also needs fixture mode). SwiftUI previews may call
`GraffitoApp.newFixture(name:)` directly.

## Wave 1: onboarding and real mode

Real mode (`GraffitoApp.newReal`) is what a normal launch runs; fixture mode is
unchanged and is chosen by `GRAFFITO_FIXTURE` on a test-hooks bridge.
`LaunchConfig.mode` decides, and a test-hooks bridge runs the real app only in a
hermetic environment (`GRAFFITO_KEYCHAIN_MEMORY=1` and an explicit
`APP_DATA_DIR`, optionally `APP_NETWORK`), otherwise it shows a fixture, so a
test build started by hand can never open the real store or keychain. The data
directory is `$HOME/Library/Application Support/Graffito`, the folder the Slint
app uses (graffito-shell `boot.rs`); `$HOME` is the app container on iOS and in
the sandboxed Mac app.

- `PlatformHost.swift`: `ApplePlatformHost` (clipboard, file pickers and savers
  as content through `FileBroker` and the SwiftUI `fileImporter`/`fileExporter`,
  open URL, version, word columns, `authenticate` through LocalAuthentication,
  `setSecureScreen`). The pieces sit behind small protocols so unit tests fake them.
- `AppModel`: subscribes, re-pulls the sections named in `changed`, shows an
  error state on `ViewSection.failed` or a dead app, `shutdown()` on teardown
  (only signals; never called from a host call). Text fields go through
  `edit(_:_:)`, which sends the matching `ViewInput` and remembers it; on
  `changed` for the field's section (and on every route change) the field takes
  the shell's value unless it is exactly the value it last sent (Contract 5).
- Screens (`Screens/`): onboarding, entropy source, dice, backup words, quiz,
  import key, account picker, and the camera scan sheet (`QRScanner.swift`).
  Native controls throughout (`Form`, `TextField`, `TextEditor`, `Menu`,
  `Toggle`, `DisclosureGroup`, `confirmationDialog`, `fileImporter`); custom
  views only for the recovery-word grid (`WordGrid`).
- Secure screen: the backup-words screen (and private keys, later) is
  secure. macOS sets `NSWindow.sharingType = .none` on every window; iOS has no
  public API for capture blocking (the Slint app documents the same), so it only
  covers the window while the app is inactive (app-switcher snapshot).

## What is placeholder

Every route except `info` and `terms` renders `PlaceholderScreen`: the route
name, the `screen.<route>` id and nothing else. The Mac sidebar has no notes
list column yet, Compose is pushed rather than a sheet, the iOS tab bar has
no ids (there are none in the generated list), and the Mac Settings scene's
General tab is a stub.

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
`text`), `value` (`id`), `screenshot` (`path`), `axdump`, `route`, `dispatched`, `load_fixture`, `appearance`, `texts`, `windows` (frames, sheet or not, attached or not), `place` (re-run the start-up parking), `quit`. A screenshot targets the terms sheet while it is up; window parking always moves the parent window, never the sheet. The id and text registries behind `tree`, `value`, `tap` and `texts` only hold what is on screen (views remove themselves when they disappear). `ping` also reports `hooks` (whether the bridge was built with `test-hooks`, see `docs/native-verify.md`). Taps are
synthesised `NSEvent`s handed to the app's own `NSWindow.sendEvent`; typing
makes the field editor first responder inside the window and inserts text;
screenshots are `cacheDisplay` of the window's own views (the sidebar column, which AppKit draws only in the compositor, is rendered separately and composited; the title bar and traffic lights look inactive, since the window is never key). Nothing is posted to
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
python3 scripts/mac_driver.py /tmp/g1.sock tap id=ui.nav-back
bash scripts/tests/mac-driver-test.sh   # builds, runs two instances, F14 tour + info + terms, safety checks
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

## Real-mode data

Outside fixture mode the bridge has no fixture behind it, so the view data the
screens read (for example the About title, body and version) is empty until
the real-mode bridge lands. The app does not hard-code any of that text for a
normal launch; only fixtures (and so the tests) show it.

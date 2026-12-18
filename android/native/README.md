# Graffito native Android

Jetpack Compose app over the UniFFI bridge (`graffito-ffi`). It mirrors the
SwiftUI app in `apple/`. `../play` is the shipping Slint packaging and is
untouched. Plan: `docs/plans/native-ui-migration.md`; this is Wave 0
("Skeleton"): the shell wiring, navigation, test pipeline, and the two real
screens `info` and `terms`.

Application id `com.byteapps.graffito.dev`; namespace `com.byteapps.graffito`.
ABI: arm64-v8a only. Build tools: AGP 9.5.3, Gradle 9.9.4, Kotlin 2.5.0,
Compose BOM 2026.12.00 (Material 3 1.5.0, Compose UI/Foundation 1.13.1),
`material-icons-core` from the BOM (versions in `gradle/libs.versions.toml`).
No Navigation library: the shell owns navigation (below).

## How it is organised

`app/src/main/java/com/byteapps/graffito/`

| File | Role |
|---|---|
| `GraffitoApplication`, `NativeBridge` | Load the library, `nativeInit` (storage), assert the contract version. Unchanged from the spike. |
| `AppViewModel` | Owns the one `GraffitoApp`. An `AppListener`: `changed(sections)` runs on a Rust worker thread, re-pulls only those sections (`ui`, `modals`, `info`, `terms` so far) into `StateFlow`s under one monitor. `dispatch(action)` forwards to the shell. |
| `MainActivity` | Edge to edge; hosts `GraffitoRoot`. Reads the `fixture` intent extra (below). |
| `Ids` | The test tags, as typed helpers/constants. Every one is from `accessibilityIds()`. |
| `ui/GraffitoRoot` | `GraffitoRoot(model)` collects the flows; `GraffitoContent(views, dispatch)` is stateless (tests and previews drive it). Renders `ui.screen`; system back becomes the shell's `NavBack`. |
| `ui/Navigation` | Three-item navigation bar (`ShortNavigationBar`): Notes, Wallet, Settings. |
| `ui/ScreenScaffold` | Large flexible top app bar + back control + the `screen.<route>` root tag. |
| `ui/Theme` | `MaterialExpressiveTheme`; dynamic colour (every supported release: minSdk 34, Android 14), otherwise hand-tuned light/dark schemes around `#F7931A`. |
| `ui/screens/InfoScreen`, `TermsScreen` | The two real screens. |
| `ui/screens/NotebooksScreen`, `HomeScreen`, `NoteScreen`, `ActivityScreen`, `PublicKeysScreen` | Wave 2 (read path): `ListItem` lists, `PullToRefreshBox`, overflow `DropdownMenu`s, the "Show notes from" and Receive `ModalBottomSheet`s. `NoteDetail` splits the shell's detail text into body and header facts. |
| `ui/screens/WaveTwoDialogs` | Rename notebook, Speed up (fee bump) and QR zoom dialogs. |
| `ui/QrCode` | The one custom drawing: a QR code from the shell's module matrix. |
| `ui/screens/SettingsScreen`, `ContactsScreen` | Wave 3: the sectioned Settings list (key and account, notes policy, connection incl. Bitcoin Core with credentials and Electrum, general) and the recipient picker with rename/remove dialogs. Key-revealing rows are navigation only (Wave 6). |
| `ui/screens/PlaceholderScreen` | The one generic stand-in for every route not built yet: route name plus the `screen.<route>` tag (the Coins placeholder also offers Transactions). |

Navigation: there is no Android-side back stack. `GraffitoContent` switches on
the shell's current route (`ui.screen`) and a `BackHandler` sends
`Action.Ui(UiAction.NavBack)`; the shell's `back_step` decides what back does.
Back is left to the system (exit) only where the shell refuses it: the
notebook list, onboarding and the first-run terms gate, with no modal open.

Not built yet (placeholder): compose, coins and the other Wave 3+ routes;
predictive-back animations (the back callback is registered, no in-app
transition is drawn).

`InfoView.infoShowSlint` is read but deliberately not rendered: it gates the
Slint app's `AboutSlint` attribution widget, and the native apps link no
Slint, so there is nothing to attribute (decision recorded for Wave 0). Web
addresses in the About text are tappable links in the primary colour. System
bar icons follow the app's own light/dark theme, not the system setting at
launch. The Wallet tab icon is a small vector in `ui/WalletIcon.kt` (no
`material-icons-extended`).

## Run a fixture

Fixture mode starts the activity on `GraffitoApp.newFixture(name)`; it is
honoured only when the library was built with test hooks and ignored
otherwise (the debug build carries the hooks `.so`, a release build never):

    adb -s <serial> shell am start -n com.byteapps.graffito.dev/com.byteapps.graffito.MainActivity --es fixture info

Names: `fixtureNames()` (the 28 routes and the `modal-*` ones). Compose
previews are not provided: the arm64 library cannot load in the layout
renderer; `GraffitoContent` takes plain views, so a preview can construct them
by hand.

## Build the bridge

From the repository root:

    scripts/build-bridge.sh --android                # main/jniLibs: hooks OFF (release uses this)
    scripts/build-bridge.sh --android --test-hooks   # debug/jniLibs: hooks ON (debug + androidTest only)
    scripts/build-bridge.sh --check                  # bindings in git match the Rust source

After any Rust change, a debug build needs the hooks-on library rebuilt:
`scripts/build-bridge.sh --android --test-hooks` (the verify script's android
step does this itself on every run). Gradle never rebuilds the `.so`.

Both `.so` folders are gitignored; the generated bindings
(`app/src/main/java/uniffi/`) are committed and never edited. Details and the
release guard: `docs/native-verify.md`, "Test hooks".

## Build and test

    cd android/native
    ./gradlew :app:assembleDebug :app:assembleDebugAndroidTest
    ANDROID_SERIAL=<serial> ./gradlew :app:connectedDebugAndroidTest
    ./gradlew :app:assembleRelease    # unsigned; no signing config exists here

Normally `scripts/native-verify.sh --only preflight,bridge,android` does it
all, starting its own emulator. Instrumented tests (`app/src/androidTest`):

- `NativeFlowTest`: flow F14 (all 28 screens) through the real activity via
  `ComposeFlowDriver`, the `AppDriver` over Compose UI test.
- `NativeScreensTest`: info and terms: tags, key texts, every action control
  dispatches the expected `Action`, system back sends `NavBack`, the
  navigation bar.
- `TermsAcceptModeTest`: the first-run accept mode (the `terms-accept` fixture).
- `IdentifiersTest`: no tag/identifier literal in the app sources outside
  `accessibilityIds()`.
- `WaveTwoScreensTest`, `WaveTwoPendingNoteTest`, `WaveTwoReviewRoundTest`, `WaveTwoScreenshotsTest`: the five Wave 2 screens and their sheets and dialogs. Note states the fixtures lack (own pending, own confirmed, received unconfirmed, sent, locked) are built by hand only into views the shell can produce. `TestEnv.HideErrorDialogs` also closes a system "isn't responding" dialog already on screen: on a loaded host the launcher's one keeps window focus and swallows system back.
- `ScreenshotsTest`: info and terms in light, dark, largest font scale
  (system night mode and font scale, restored to their previous values
  afterwards, as is `hide_error_dialogs`); PNGs go to the additional test
  output (`app/build/outputs/connected_android_test_additional_output/`).
- `FlowSpecTest`, `ShellContractSmokeTest`, `SecretRedactionTest`,
  `StorageTest`: bridge contract tests, no UI.

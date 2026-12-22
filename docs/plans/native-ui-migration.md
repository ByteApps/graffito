# Native UI migration: SwiftUI on iOS and macOS, Jetpack Compose on Android

Status: DESIGNED (2026-12-11; UX rethink section added the same day). Plan
only; no code has changed. Written against
`origin/main` at `323afc2`. The local checkout this file was written into was
still at `20ecade` (21 commits behind, 0 ahead); fast-forward it before
starting.

## Intent

Replace the Slint UI with a native UI per platform, and keep one shared Rust
core behind a generated bridge:

- **iOS and macOS:** SwiftUI, Liquid Glass, built with this Mac's Xcode 27.2
  SDKs.
- **Android:** Kotlin and Jetpack Compose, Material 3 Expressive.
- **Shared:** `notes-core`, `graffito-core`, `app-core` unchanged, plus the
  presentation logic that lives in the app crate today, exposed through
  UniFFI.

The Slint app keeps shipping from `main` until one cutover pull request
switches delivery to the native apps.

## What exists today (measured on `origin/main`)

| Thing | Size | Note |
|---|---|---|
| Slint UI (`ui/`) | 8,396 lines, 28 screens, 15 modals, 30 shared components | `ui/globals.slint` is the UI contract: 26 globals, 334 properties, 188 callbacks |
| App shell (`src/`, tests excluded) | 24,843 lines | Presentation logic and Slint calls mixed: 1,307 `global::<…>` accesses, 1,170 setters, 185 getters, 203 `on_…` handlers, 31 `thread::spawn`, 366 `cb:` log lines |
| `app-core` | 23,112 lines (16,044 + 7,068 in `chain/`) | No Slint dependency |
| `notes-core` + `graffito-core` | 9,339 lines | No Slint dependency |
| Shell tests | 28 files in `src/tests/`, 6 in `tests/` | Drive `State` and `AppWindow` in-process |
| Screenshot baseline | `scripts/render-all.sh` | 28 PNGs at 480×900 from `preview_mock`, byte-identical between runs |

Counts are from `wc -l` and `grep -c` over the tree; the three largest shell
files are `screens/compose.rs` (4,428), `lib.rs` (3,745) and `pending.rs`
(2,941).

The consequence that shapes this plan: **the bridge cannot simply wrap
`app-core`.** About 25k lines of presentation logic (fee and funding policy,
pending broadcasts, navigation, every formatted label) sit in the app crate
and call Slint directly. Rewriting that in Swift and again in Kotlin would
duplicate security-sensitive policy in two more languages. It has to be
separated from Slint first and shared.

## Toolchain on this Mac (checked 2026-12-10)

| Tool | Found | Use |
|---|---|---|
| Xcode | 27.2 (27B52), Swift 6.4.2, iOS/macOS SDK 27.2 | Build and XCUITest |
| iOS simulators | iOS 27.2 runtime; iPhone 18 Pro, 18 Pro Max, 17, 17e, Air | Primary: iPhone 18 Pro |
| macOS | 27.0.1, arm64, 8 cores, 24 GB | Host and macOS test target |
| Android SDK | platforms 34/35/36, build-tools 36.1.0, NDK 28.2, emulator 36.5.11 | `compileSdk` 36 |
| AVDs | `Pixel_6_API_36`, `Pixel_6_API_37_16k` (37.2 beta 3, 16 KB pages), `Pixel_6_API_34` | Primary: API 36; second pass: 37 16 KB |
| JDK | OpenJDK 21.0.10 (Android Studio's) | Gradle |
| Rust | 1.96.1; targets `aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `aarch64-linux-android`; cargo-ndk 4.1.2 | Bridge builds |
| Bitcoin Core | 31.1.0 (Homebrew); nothing listening on 18443 | Local regtest node |
| Other | xcodegen, ImageMagick (`magick`, `compare`), `xcresulttool export attachments` | Project generation, contact sheets, screenshot export |

Missing or to settle in M0:

- Developer mode was disabled on 2026-12-10; Sal enabled it and
  `DevToolsSecurity -status` reports **enabled** as of 2026-12-11, so
  XCUITest runs no longer prompt for a password.
- `x86_64-linux-android` Rust target (only needed for CI's x86_64 emulator).
- `sdkmanager --list` offers `platforms;android-37.x`; only API 36 is
  installed. Start on 36 and decide in M0 whether 37 is stable enough to
  compile against.

Library versions current on the public registries the same day: UniFFI 0.33.0,
Compose Material 3 1.5.0 (1.6.0-alpha02 is the newest alpha), Compose BOM
2026.12.00, AGP 9.5.3, Kotlin 2.5.0, Navigation 3 1.2.2, CameraX 1.7.0,
`androidx.biometric` 1.4.0, JNA 5.19.1. The repo pins Slint 1.17.1; 1.19.1 is
current.

Liquid Glass in this SDK, confirmed by reading the SwiftUI and SwiftUICore
`.swiftinterface` files: `glassEffect`, `GlassEffectContainer`,
`glassEffectID`, `glassEffectUnion`, `glassEffectTransition`,
`GlassButtonStyle`, `GlassProminentButtonStyle`. 138 declarations carry an
iOS 27 availability mark, among them `ToolbarOverflowMenu`,
`toolbarTitleAlignment`, `reorderable`, `swipeActionsContainer`,
`dismissalConfirmationDialog`, `CrossFadeNavigationTransition` and
`TabsPickerStyle`. I read names only, not signatures; each one is checked
against the interface file when it is first used.

## Decisions

1. **Bridge: UniFFI 0.33**, proc-macro mode (no UDL file), library-mode
   binding generation. It generates Swift and Kotlin from one Rust
   definition, supports records, enums with payloads, objects and foreign
   callback interfaces, and replaces hand-written JNI (the Android keystore
   alone is 550 lines of it today). Considered and not chosen: Crux (the same
   architecture, but it would force the shell into its capability model on
   top of the extraction), swift-bridge plus hand JNI (two bridges to
   maintain).
2. **Share the presentation logic, not just the domain core.** A new crate
   holds `State`, view state and actions with no UI toolkit in it. Slint
   becomes one front end of it during the migration; SwiftUI and Compose are
   the others.
3. **Minimum OS: iOS 26 and macOS 26** (today iOS 16 and macOS 12), with
   iOS 27 and macOS 27 APIs behind `#available`. Liquid Glass does not exist
   before 26, and supporting older systems means a second visual design and a
   second screenshot matrix. This drops iOS 16–18 and macOS 12–15 users
   (accepted, Sal, 2026-12-11). **Android: `minSdk` 34, Android 14** (Sal,
   2026-12-18, "yes, set the minimum to Android 14"; it was 26). Google
   stopped patching Android 13 in spring 2026, so 14 and later are the
   releases still getting security fixes, and every one of them has
   `setRecentsScreenshotEnabled`, so the Recents thumbnail is always blank
   and "Block screenshots" means the same on every supported device (see
   decision 10). The Slint Android build (`android/play`, cargo-apk) keeps
   26 until the cutover replaces it.
4. **One SwiftUI code base for iOS and macOS**, one multiplatform target,
   with platform-specific navigation containers and shared screen bodies.
5. **Rust keeps the secrets, the network and the storage.** Key storage,
   file formats and paths do not change, so an update over the Slint build
   opens the same identity. The native side takes over what it does better:
   text input, camera preview, system dialogs, biometrics prompts, clipboard,
   file pickers.
6. **iPhone-only and portrait stay as they are for the first native release.**
   iPad comes nearly free from the macOS split view later.
7. **English only**, as today. Screen chrome strings move to a String Catalog
   and `strings.xml`; strings Rust formats (status lines, balances, badges)
   stay in Rust.
8. **Android follows the wallpaper** (Sal, 2026-12-11): dynamic colour on
   every supported release (Android 12+; `minSdk` is 34), the default
   Material scheme when dynamic colour is off (no orange: see decision 9). Tests pin a fixed scheme so screenshots are comparable.
9. **System accent, no orange** (Sal, 2026-12-13): every platform uses its
   own accent colour for primary actions, as the approved mockup shows.
10. **Capture protection is wider than the Slint app's** (Sal, 2026-12-13):
    besides the recovery-phrase and private-key screens, the native apps
    block screenshots and recording on the import screen, the backup quiz
    and private note detail. The dice screen and the own-randomness prompt
    are protected too, since they show material the key is made from.
    **Amended (Sal, 2026-12-18): capture protection is an app-wide
    setting, "Block screenshots", OFF by default** ("all the screens that
    have block screenshot wrap it up and add an optional setting for this,
    default to off, for all the app"). With it off no screen blocks
    capture; with it on, exactly the screens and dialogs above do.
    The Recents thumbnail is always blank, whatever the setting (Sal,
    2026-12-18, "yes, always blank the recent-apps preview"):
    `setRecentsScreenshotEnabled(false)` in `onCreate`, unconditionally,
    since the API (33) exists on every supported release (`minSdk` 34, see
    decision 3). No stop-time wipe of revealed secrets is needed or done.
11. **"From file…" stays on the import screen** (Sal, 2026-12-13), although
    the mockup does not show it.
12. **One platform at a time, Android first** (Sal, 2026-12-13). The Apple
    onboarding rebuild in progress finishes; further Apple waves wait until
    the Android waves, and the shared-core changes they need, are done.
9. **Mac UI tests never touch the real pointer or keyboard** (Sal,
   2026-12-11). They go through a simulated-input driver, so several agents
   and Sal can use the Mac at the same time. See "Simulated input on the
   Mac" below.
10. **Approved screenshots stay out of git** (Sal, 2026-12-11): CI artifacts
    plus a local directory outside the repo.

## Architecture

```
notes-core ─┐
graffito-core ─┼─ app-core ── graffito-shell ──┬─ src/ + ui/        Slint front end (until cutover)
               │              (new: State,     └─ graffito-ffi      UniFFI: staticlib + cdylib
               │               views, actions)        ├─ apple/     SwiftUI app, iOS + macOS
               │                                      └─ android/   Compose app
```

### `graffito-shell`: the extraction

The Slint globals already are a view-model contract. The extraction makes
that contract plain Rust:

- Each Slint global becomes a `…View` struct (`HomeView`, `ComposeView`, …)
  holding what its properties hold, and an `…Action` enum with one variant
  per callback. 26 globals give 26 view structs and 188 action variants.
- A setter call such as `w.global::<Home>().set_balance_line(x)` becomes
  `view.home.balance_line = x`. The 185 getters, which read text back out of
  Slint, become fields kept current by actions (`ComposeAction::TextChanged`).
- The 203 `on_…` closures become one `dispatch(Action)` with a `match`.
- `State` stops being `Rc<RefCell<…>>` on the UI thread and becomes
  `Send`, owned behind a mutex. The 31 worker threads post results back
  through a channel the shell drains itself, and the Slint timers (compose
  cost debounce, auto-refresh) become a shell-owned timer thread.
- Navigation becomes an explicit stack in Rust. Today it is a flat `screen`
  enum plus `return-screen`, `compose-return` and `funding-return`, with 110
  lines of back logic written in `ui/app.slint`. A stack is what
  `NavigationStack`, predictive back and Navigation 3 bind to, and it puts
  that logic under test.
- The 15 modals become one `modal: Option<Modal>` value.
- `preview_mock` moves here as a fixture, so all four front ends can show the
  same mock content for the same screen.
- The `cb:` log lines stay in the shell, so the prime workspace's log-based
  assertions keep working.

The Slint front end shrinks to one function that copies view state into the
Slint properties and one that turns Slint callbacks into actions.

**How each step is proven safe:** the repo already has the tool for this.
`scripts/render-all.sh` must stay byte-identical for all 28 screens and
`cargo test -p graffito` must stay green after every converted global. That is
the same check `PLAN-graffito-app-arch.md` used for its refactors. The
`ui_flow_*` tests then move to the shell and run headless, without Slint, on
Linux. Today the app crate only compiles for Apple and Android.

### `graffito-ffi`: the bridge surface

Small and coarse on purpose:

```rust
#[uniffi::export]
impl GraffitoApp {
    #[uniffi::constructor]
    fn new(config: AppConfig, host: Arc<dyn PlatformHost>) -> Arc<Self>;
    fn dispatch(&self, action: Action);            // never blocks; work goes to shell threads
    fn subscribe(&self, listener: Arc<dyn AppListener>);
    fn nav_stack(&self) -> Vec<Route>;
    fn modal(&self) -> Option<Modal>;
    fn home(&self) -> HomeView;                    // one snapshot getter per screen
    fn compose(&self) -> ComposeView;
    // …
}

#[uniffi::export(with_foreign)]
trait AppListener: Send + Sync { fn changed(&self, sections: Vec<Section>); }

#[uniffi::export(with_foreign)]
trait PlatformHost: Send + Sync {                  // implemented in Swift and Kotlin
    fn authenticate(&self, reason: String) -> bool;
    fn set_secure_screen(&self, on: bool);
    fn copy_to_clipboard(&self, text: String, sensitive: bool);
    fn open_url(&self, url: String);
    // file pick/save, share
}
```

- The UI pulls a snapshot when told a section changed. Records are value
  types, so SwiftUI (`@Observable` model) and Compose (`StateFlow`) diff them
  for free. The notes list keeps its existing 200-row window, so snapshots
  stay small.
- No async runtime is added: `dispatch` returns at once and results arrive
  through `changed`.
- QR codes cross the bridge as a module matrix and are drawn natively, sharp
  at any size. Animated UR frames cross as a list.
- Native text fields replace `EditField`, `EditArea`, `EditOps`,
  `src/editops.rs`, the vendored `i-slint-backend-android-activity` and the
  patched `winit` fork.

Platform services:

| Service | Today | Native apps |
|---|---|---|
| Key storage (Apple) | Rust, Security framework | Unchanged |
| Key storage (Android) | Rust JNI to the Keystore, blob file | Unchanged code and file format; `ndk-context` is initialised from a small JNI `init(context)` because there is no `NativeActivity` any more |
| Auth prompt | Rust (LocalAuthentication; dex-loaded `BiometricBridge.java`) | `PlatformHost.authenticate`: LocalAuthentication in Swift, `BiometricPrompt` in Kotlin |
| QR scan | Rust captures frames and decodes with `rqrr` | Native live preview. Apple decodes with Vision. Android sends CameraX luma frames to `rqrr` over the bridge, so no ML Kit or Play Services dependency |
| Capture-proof screens | Rust platform code | `PlatformHost.set_secure_screen`: `FLAG_SECURE` on Android, the existing technique reimplemented in Swift; only while the opt-in "Block screenshots" setting is on (decision 10) |
| Clipboard, files, URLs | `src/platform.rs` (1,184 lines) | `PlatformHost` |
| iCloud backup | `src/icloud.rs` | Unchanged at first; revisit after cutover |
| Networking | Rust `reqwest` + rustls | Unchanged, so ATS and Android cleartext policy do not apply to node connections |

Test hooks stay behind `test_hooks_enabled()` (debug builds or the
`ui-test-hooks` feature; release builds ignore them): the existing `APP_KEY`,
`APP_DATA_DIR`, `APP_NETWORK`, `GRAFFITO_KEYCHAIN_MEMORY`, plus new ones for
the node URL and RPC credentials, the fixture screen, an injected scan result
and a stubbed auth answer.

### Repository layout

```
graffito-shell/        new crate
graffito-ffi/          new crate, plus the uniffi-bindgen binary
apple/                 project.yml (xcodegen), GraffitoKit (generated Swift + XCFramework),
                       Graffito (iOS + macOS), GraffitoUITests
android/native/        Gradle project: app (Compose), androidTest
scripts/build-bridge.sh        staticlibs, XCFramework, jniLibs, generated bindings
scripts/regtest-node.sh        one recipe for starting the throwaway node, shared with CI
scripts/native-verify.sh       the verification loop below
src/, ui/, android/play/       Slint app; deleted at cutover
```

Bundle identifier and application id stay `com.byteapps.graffito`.

## Design

I design each platform myself, to that platform's current guidelines, and
judge the result from screenshots (see the review step of the loop). No
mock-ups come first: the first build of each wave is the mock-up, and it is
revised until the review passes.

**Approved mockup (2026-12-12).** The owner approved a clickable mockup
with iPhone, iPad, Mac and Android boards as the design to build to. Where it
differs from the text below, the mockup wins. Its main decisions:

- iPhone and Android: a disclaimer, then a Welcome screen with "Create my
  key", "I already have a key", a "More options" disclosure (12 or 18
  words, roll dice) and a "Use it" row when a saved key is found; three tabs
  (Notes, Wallet, Settings).
- Mac and iPad: a sidebar (Notebooks; Wallet with Coins, Transactions and
  External wallets), a notes list and a reading pane. Settings is a tabbed
  settings window; Write and Review are sheets.
- Note detail has no row of pill buttons. The bar carries Reply and a "more"
  menu (Copy text, Share, and Rebroadcast only while pending). Speed up is a
  small text button at the end of the pending status line and goes away once
  the note confirms. A mail-style header (round initial, sender in bold, time
  on the right, "To: My notebook" with a lock and "Private") sits above the
  body, with hairline dividers above and below it. Android has the same
  structure in Material 3 with an overflow menu.
- Write shows To, the note, one cost line that expands (network fee, dust
  added to the fee, amount kept), and a single Options row; Review states
  the action in one sentence with transaction details collapsed.

Onboarding and later mockup decisions (updated 2026-12-12, contract
additions in `docs/plans/native-ui-contracts.md`, "Contract additions
(onboarding mockup)"). Where they differ from the Welcome bullet above, these
win:

- "Create a new key" goes straight to 24 words from device randomness (no
  entropy-source screen). 12 words, 18 words, dice rolls and "Add your own
  randomness" (a text, then "Create key") sit under a "More options" menu.
  The recovery words screen has no Copy action and its button stays pinned
  at the bottom.
- The quiz has three separate fields ("Word 3", "Word 7", "Word 11"); errors
  name the wrong positions ("Word 7 doesn't match. Check your paper copy.").
  Verify and Import stay disabled until filled and show errors inline.
- When a saved key is found ("A saved key was found on this iPhone."),
  "Continue with saved key" is the primary action.
- The account picker is a scrolling list with a "Show more accounts" row that
  appends the next page, not Previous / Next paging.
- Overflow wording is "Send again" (not Rebroadcast).
- Notes sender filter: on iPhone a filter button beside search opens a
  sender menu with a "Showing notes from … · Show all" line; on Android one
  "From" chip opens a bottom sheet with search.
- Android Settings is a sectioned list (Key and account, Notes, Connection,
  General) with an Account row, Quantum protection as a switch, and
  "Use a different key…" in red with a confirmation.

Shared across the three:

- **Native controls first.** Many of the Slint app's widgets (its text
  fields, edit bubble, dropdowns, toggles, sheets, toasts) are custom only
  because Slint had no native ones. They are not recreated. Each screen uses
  the control the platform already provides (SwiftUI `TextField`, `Picker`,
  `Toggle`, sheets, alerts, the system file pickers; the Material 3
  equivalents on Android). A custom view is written only where no native
  control exists, such as the QR code drawn from its module matrix, the dice
  grid and the recovery-word grid. Review rejects a hand-built control that
  the platform provides.

- The platform's own accent colour is the tint (decision 9); Bitcoin orange
  is not used for controls. Light and dark both supported; today's app is
  dark only.
- Addresses, txids, keys and PSBTs are monospaced and middle-truncated.
- Every control has a stable identifier named after its action
  (`home.compose`, `compose.text`), taken from one table generated out of the
  shell's action enums. XCUITest and the Compose tests find elements by
  them; VoiceOver and TalkBack get proper labels alongside.
- Dynamic Type and Android font scale to the largest sizes; minimum targets
  of 44 pt and 48 dp.
- Destructive and irreversible actions (broadcast, reset, reveal a key) keep
  an explicit confirmation step.

**iOS (Liquid Glass).** Glass belongs to the navigation and control layer
(bars, floating buttons, sheets) and never to content. A tab bar with Notes,
Wallet and Settings (per the UX review; Activity lives in Wallet as
Transactions) that minimises on scroll; Notes is a `NavigationStack`
from notebooks to notes to a note, with large titles. Compose is a
`.glassProminent` button in the bottom toolbar and opens as a full-height
sheet with a native `TextEditor`. Pickers (recipient, pay from, change, fee)
are sheets with detents. Rename and confirm modals become alerts and
confirmation dialogs. The "Copied" toast becomes inline feedback with a
haptic. iOS 27 additions (toolbar overflow menu, swipe actions container,
reorderable notebooks) are used where present.

**macOS.** A three-column `NavigationSplitView`: sidebar (a Notebooks
section and a Wallet section with Coins, Transactions and External wallets), notes list, note detail. A resizable
window replaces today's fixed 480×780 phone shape. Settings moves to a
standard `Settings` scene (⌘,) with tabs. Menu commands and shortcuts for new
note, sync and find. Compose is a sheet on the main window. Unified toolbar
with glass controls.

**Android (Material 3 Expressive).** A three-item navigation bar (Notes,
Wallet, Settings). `MaterialExpressiveTheme` with the
expressive motion scheme; dynamic colour (Android 12+, so every supported
release: `minSdk` 34), the default Material scheme when it is off. Edge to edge, predictive back, Navigation
3 bound to the shell's stack. Large flexible top app bars, a floating toolbar
with the Compose FAB on the notes list, a FAB menu for New notebook and
Restore, a button group for the fee choice, the morphing loading indicator
and wavy progress for sync and scans, modal bottom sheets for pickers,
snackbars for "Copied". Which expressive APIs are stable in Material 3 1.5.0
and which still need the experimental opt-in is checked in M0; I have not
verified it.

### Where the 28 screens go

This is the like-for-like mapping, the fallback if the UX rethink below is
not adopted. Where the two differ, the agreed review document wins.

| Slint screen | iOS | macOS | Android |
|---|---|---|---|
| onboarding, entropy-source | Full-screen flow | Window-sized flow | Full-screen flow |
| dice, backup-words, quiz, import-key, account-picker | Pushed steps | Pushed steps | Pushed steps |
| terms | Full-screen cover (first run), pushed (re-view) | Sheet, Settings tab | Full screen, pushed |
| notebooks | Notes tab root | Sidebar | Start destination |
| home | Pushed list | Content column | Pushed list |
| note | Pushed detail | Detail column | Pushed detail |
| compose | Sheet | Sheet | Full-screen destination |
| contacts | Sheet (picker), Settings row (manage) | Sidebar item, sheet (picker) | Bottom sheet, destination |
| pay-from, change | Pushed inside the compose sheet | Same | Pushed |
| confirm | Pushed inside the compose sheet | Same | Pushed |
| activity | Tab | Sidebar item | Destination from the toolbar |
| settings | Tab | `Settings` scene | Destination |
| coins, sweep, funding-wallets, funding-wallet, export-psbt, import-signed-psbt | Pushed from Settings | Sidebar and Settings | Pushed |
| public-keys, private-keys, quantum-keys | Pushed from Settings | Settings tab | Pushed |
| info | Pushed from Settings | Settings tab, About window | Pushed |

Parity is checked mechanically, not by eye: every one of the 188 action
variants must be dispatched from at least one call site in the Swift sources
and one in the Kotlin sources, and every view field must be read. A script
greps for both and fails on any gap that is not listed in a short,
reviewed exceptions file (for example the Slint-only keyboard-dismiss
callbacks).

## UX rethink

Added 2026-12-11 at Sal's request: the rewrite is the cheapest moment to make
the app feel simple, natural and intuitive, so the screens are free to change.
The features are not. This section sets the direction; the full review is its
own document, `docs/plans/native-ui-ux.md`, written and agreed before any
screen is built (step M0.5 below).

### What is wrong today

Read from the 28 Slint screens and their history, not from user testing:

- **The app is organised by mechanism, not by what a person wants to do.**
  Someone who wants to write a note meets notebooks, pay-from, change,
  coins, funding wallets, sweep, consolidate, PSBTs and quantum keys at the
  same level as "write" and "read".
- **Settings is the junk drawer.** One scroll holds identity, iCloud backup,
  network, node, explorer, note size, compose defaults, locktime, coins,
  sweep, the spending wallet, three key screens and the danger area (36
  properties and 28 callbacks, the second-largest screen).
- **Onboarding asks expert questions first.** Before seeing the app a new
  user chooses between restore, import, and 24, 12 or 18 words, then between
  device randomness and dice.
- **Vocabulary is the wallet developer's.** Sweep, consolidate, coins,
  funding wallet, pay from, change, PSBT, ML-KEM.
- **Some flows are split across screens for layout reasons that no longer
  apply**, such as export-PSBT and import-signed-PSBT, pay-from and change,
  and the contact picker that sits in front of compose.

### Principles

1. **Three jobs first: read notes, write a note, keep the key safe.**
   Everything else is reachable but out of the way.
2. **No decision without a default.** The common path needs no choices; the
   Compose defaults work already moved in this direction.
3. **One primary action per screen**, in the platform's standard place.
4. **Plain words first, the technical term second.** "Move all funds out"
   with "Sweep" as the caption, not the other way round.
5. **Advanced is a place, not a mode.** Coin control, external signers and
   custom nodes stay complete, one level down, and never block the simple
   path.
6. **Say what will happen before it happens**, in a sentence, with the
   technical detail one tap away.
7. **Each platform's own conventions** decide where things live. The three
   apps share flows and words, not layouts.

### Proposed changes

These are starting proposals for the review to confirm, change or drop. None
is ruled out in advance (Sal, 2026-12-11).

| Area | Today | Proposed |
|---|---|---|
| First run | Terms gate, then five doors, then an entropy-source screen | One welcome with two choices: "Create a new key" (24 words, this device) and "I already have a key". A saved key found on the device is offered at the top. Word count and dice rolls sit under "More options". Terms are accepted on the welcome page |
| Landing | Always the notebook list | One notebook: open straight into its notes. Several: the list. The notebook switcher is always one tap away |
| Receiving | Address and QR on the home card | The notes list leads. "My address" opens a sheet with the QR, copy and share |
| Senders filter | A collapsible checklist under the compose button | Standard search and filter in the list's own bar |
| Compose | Recipient picker screen, then To + Note, pills, gear card, separate sheets | One screen: a To field with contact suggestions (empty means a note to self), the note, and one line saying what it costs. A single "Options" entry holds visibility, fee speed, gift, payment source, passphrase and quantum protection, and shows a dot when anything differs from the defaults |
| Pay from, Change | Two screens | One "Pay with" sheet; change destination is its last section |
| Confirm | Input and output rows | A sentence first ("Public note to Alice, readable by anyone forever. Fee 480 sats."), then the Broadcast button, with the rows under "Details" |
| Pending notes | Status in Activity | Status and "Speed up" on the note itself. Activity remains as the money view of every transaction |
| Wallet | Coins, sweep, consolidate, spending wallet and funding wallets scattered through Settings | One Wallet area: balance, coins, "Combine coins", "Move all funds out", "Other wallets" |
| External signing | Export screen, then a separate import screen | One three-step flow: show or save the transaction, sign it on the other device, scan or load it back; it ends on the normal confirm screen |
| Keys | Public keys, private keys, quantum keys, iCloud backup and recovery words in separate places | One "Keys and backup" area: back up the recovery phrase, iCloud backup, share public keys, post-quantum key, and export private keys behind authentication at the bottom |
| Settings | Everything | Network and node, compose defaults, help and about, reset |
| Help | Four long text pages | The same content, searchable, plus a short explainer at each place a technical term first appears |
| Empty and error states | Captions and a status line | A first-note prompt on an empty notebook; every error says what happened and offers one way forward |

Wording proposals (the `cb:` log names and the Rust identifiers do not
change): Sweep → "Move all funds out"; Consolidate → "Combine coins"; Pay
from → "Pay with"; Funding wallet → "Other wallet"; Quantum keys →
"Post-quantum key"; Note size limit and Transaction locktime move under an
Advanced heading with a one-line explanation each.

The review (`native-ui-ux.md`, decided 2026-12-11) accepted most of this,
changed some and rejected a few; where it differs from the table above, it
wins. It ends at 27 full screens against 28 today, so an earlier estimate
here of "roughly 18" was wrong: the gain is in structure and wording, not in
screen count.

### How each flow should feel

| Flow | iPhone | Mac | Android |
|---|---|---|---|
| First run | Full-screen pages, one decision each, a single glass button at the bottom | One centred window, the same steps, Return advances | Full-screen pages with one filled button; predictive back steps backwards |
| Reading | Large-title list, swipe a note for copy and reply, pull to refresh | Sidebar, list, detail; arrow keys move, Space opens, ⌘F searches | Large top bar that collapses, swipe actions, pull to refresh with the expressive indicator |
| Writing | A sheet that rises from the list; keyboard up at once; Send in the top bar; drag down to dismiss with a keep-or-discard question | A sheet on the window; ⌘N opens, ⌘Return sends, Esc asks before discarding | Full-screen from the FAB with a container transform; Send in the top bar; back asks before discarding |
| Confirming | A push inside the sheet; a prominent Broadcast button; a success haptic, then back on the list with the note marked pending | Same sheet; default button is Broadcast | A push; filled Broadcast button; snackbar on return |
| Backing up | Words in a grid, screen capture blocked, Face ID on reveal, a short check afterwards | Same, Touch ID or password | Same, `FLAG_SECURE`, system biometric prompt |
| Wallet tasks | Rows in a grouped list; destructive ones in red with a confirmation dialog | A sidebar section; toolbar buttons for the two actions | A list with supporting text; confirmation dialogs |
| External signing | A stepper inside one sheet; the camera opens in place | A sheet with file open and save beside the QR | A stepper; the camera opens in place |

### What does not change

- **Every feature stays.** Nothing is cut without Sal agreeing to that
  specific cut in the review document; the table above merges and moves,
  and removes no capability.
- **Security steps stay**: the backup check, authentication before
  revealing keys, the explicit broadcast confirmation, capture-proof secret
  screens (opt-in since 2026-12-18, decision 10).
- **Nothing in the three core crates and nothing on chain changes.**
- **The `cb:` log contract stays**, so the prime workspace's suites keep
  their assertions.

### What it changes in this plan

- **The shell.** View state stays per feature, but routes and some actions
  change (merged flows, no separate picker screen). The navigation stack is
  therefore designed from the agreed flows, not ported from `nav-back()`.
  The Slint front end keeps its current flow on the same shell until
  cutover.
- **Verification.** Tests F1–F14 are written against tasks and identifiers,
  not screens, so they hold. The action-parity script still proves every
  capability is reachable. The Slint comparison becomes a feature check
  ("everything this Slint screen offered is somewhere in the native app")
  instead of a screen-for-screen match, and the "Where the 28 screens go"
  table is replaced by the mapping in the review document.
- **Two review criteria are added to the rubric:** the number of taps and
  decisions for the six commonest tasks (first note from a fresh install,
  note to a contact, read a received note, back up the phrase, see the
  balance, move funds out), counted in the Slint app during the review and
  again in each native build; and a plain-language pass over every visible
  string.

### How it is validated

I can check structure and consistency: task walk-throughs, tap and decision
counts, the rubric, screenshots at every text size. I cannot tell whether
real people find it intuitive. Before cutover Sal, and ideally two or three
TestFlight and Play testers who have not seen the app, run the six tasks
unprompted; where they hesitate is the finding.

## Migration order

Each wave ends with its screens working on all three platforms, its
functional tests green on regtest, and its screenshots reviewed. The whole
shell extraction lands in M2, before the first wave.

**M0. Spikes and tooling.** A one-function bridge called from a SwiftUI app
on the simulator, a macOS app and a Compose app on the emulator.
`regtest-node.sh`, `build-bridge.sh` and the skeleton of
`native-verify.sh`. The preview fixture extended so every screen has
content (8 of today's 28 renders are empty or nearly so), then baseline
Slint renders saved. A first cut of the Mac
simulated-input driver: tap one button by identifier in a background
window and read back a screenshot. Checks: the Android data
directory and keystore blob path match what `NativeActivity` used;
`ndk-context` initialises without it; the expressive API status; an
upgrade-in-place test (install the last Slint build, create an identity,
install the native build over it, the identity opens).

**M0 findings (2026-12-11, measured on this Mac).**

- The bridge works end to end: a UniFFI 0.33 crate calling `app-core`,
  driven from SwiftUI on the iPhone 18 Pro simulator (XCUITest), from a
  macOS build, and from Compose on the `Pixel_6_API_36` emulator
  (instrumented test), with callbacks arriving from a Rust-owned thread.
- SwiftUI does **not** expose its accessibility tree in-process. The Mac
  driver therefore finds elements through a `.driverID("…")` modifier that
  sets the accessibility identifier and records the view's frame in a
  Debug-only registry. Every control a Mac test touches needs that modifier.
- The macOS Debug build runs unsandboxed so the driver can bind its socket;
  Release stays sandboxed and contains none of the driver.
- Compose BOM 2026.12.00 will not build against API 36: `compileSdk` is
  37.1 (installed with sdkmanager), `targetSdk` stays 36.
  `MaterialExpressiveTheme` exists in material3 1.5.0 but is still behind
  `@ExperimentalMaterial3ExpressiveApi`.
- `[profile.release] strip = true` removes the UniFFI metadata from the
  Android `.so`, so Kotlin bindings are generated from the host static
  library.
- The XCFramework is arm64-only, so a macOS Release build needs
  `ARCHS=arm64` until an x86_64 slice is added or dropped on purpose.
- The throwaway regtest node passes `core_rpc_conformance` on Bitcoin Core
  31.1 (CI pins 29.0).
- Still open from M0: the Android data directory and keystore path without
  `NativeActivity`, `ndk-context` initialisation, and the upgrade-in-place
  test. They need real storage code behind the bridge and move to M1.

**M0.5. UX review. Done 2026-12-11:** `docs/plans/native-ui-ux.md` holds the
verdict on every proposed merge, move and rename (decided by Claude at Sal's
direction), the three-area structure, and the resulting screen list. Sal can
overturn any line of it; nothing is built yet.

**M1. Shell extraction, first slice.** Crate scaffolding, threading model,
navigation stack, the `Ui`, `Info`, `Terms` and `Modals` globals.

M1 findings (platform storage):

- `graffito-platform` now holds the keychain/Keystore code (moved out of the
  Slint crate, unchanged) and the Android `HostHandles { activity, data_dir }`
  registered through `android::set_host`. The Slint app and `graffito-ffi`
  share it, so paths and aliases cannot drift.
- The native app registers the host from JNI:
  `Java_com_byteapps_graffito_NativeBridge_nativeInit` (called from
  `GraffitoApplication.onCreate`) initialises `ndk_context` and registers
  `getFilesDir()` with no Activity. Biometric and secure-window paths stay
  unavailable until the native UI registers an Activity.
- `storage_probe` / `storage_round_trip` exist only with the `test-hooks`
  feature, opted into with `scripts/build-bridge.sh --test-hooks`; the default
  build is hook-free, asserted by a unit test and by the instrumented test.
  See `docs/native-verify.md`, "Test hooks".
- The upgrade-in-place test (native build installed over the Slint one) was
  dropped by the owner on 2026-12-22: the app has not been released to the
  public. It is not a cutover condition. It was never run, so whether the
  Slint beta installs (Play testing) keep their key is untested; see
  `docs/plans/native-ui-android-storage.md`.

**M2. Contracts first** (Sal, 2026-12-11). Before any screen wave, the three
things every platform builds against are written for all 28 screens, tested
and frozen, so separate agents can build iOS, Mac and Android screens at the
same time without touching each other's ground. This moves the remaining
shell extraction ahead of the waves instead of spreading it across them.

| Contract | What is frozen | Contract tests | Done-command |
|---|---|---|---|
| Shell views and actions | Every `…View` struct and `…Action` enum in `graffito-shell`, the route and modal enums, and the generated Swift and Kotlin bindings | A golden dump of the UniFFI interface checked in and diffed; one Rust test per action against the fixture asserting the resulting view and the `cb:` line; Slint still renders byte-identical through the shell | `cargo test -p graffito-shell -p graffito-ffi` and `scripts/render-all.sh` compare |
| Fixture | One named fixture state per screen and per modal with realistic content (regtest-shaped, invented data only, never real transactions), loadable from every front end by name | Each state serialised to a checked-in snapshot; a test that all 28 screens and 15 modals have a state and none is empty; Swift and Kotlin smoke tests load every state through the bridge | `cargo test -p graffito-shell fixture`, plus the two binding smoke tests |
| Flow specs | F1–F14 as data: ordered steps naming accessibility identifiers, actions and expected `cb:` lines, plus the `AppDriver` protocol they run on. The identifier list is generated from the shell, not typed per platform | Every spec runs green against a headless driver that drives the shell directly on regtest; a lint fails on an identifier the shell does not export | `scripts/native-verify.sh --contracts` |

Changing a frozen contract: only additive changes (a new field with a
default, a new action, a new fixture state) go in during the waves, each as
its own pull request that touches the contract, its snapshot and all three
bindings together, with a one-line entry in `docs/plans/native-ui-contracts.md`.
Renames, removals and changed meanings wait for a gap between waves, and
the agents building screens are told before it merges. A platform agent
never edits `graffito-shell`, the fixture or a flow spec in a screen pull
request; CI rejects a screen change that also changes a contract snapshot.
A contract version constant is checked by each app at start-up so a stale
binding fails loudly.

With the contracts frozen, a wave is three independent units (iOS, Mac
adaptations, Android), each with its own done-command, and Slint keeps
running on the same shell as the reference.

**Waves** (28 screens):

| Wave | Screens | Count | Gate |
|---|---|---|---|
| 0 Skeleton | info, terms | 2 | Bridge, navigation, screenshot and test pipeline proven end to end |
| 1 Onboarding | onboarding, entropy-source, dice, backup-words, quiz, import-key, account-picker | 7 | Create and import an identity (mnemonic, xprv, WIF, hex, dice) |
| 2 Read path | notebooks, home, note, activity (read-only), public-keys | 5 | A funded notebook syncs from the regtest node and shows a confirmed note |
| 3 Settings | settings, contacts | 2 | Switch network, configure a Core RPC node with credentials, node health OK |
| 4 Write path | compose, confirm, pay-from, change | 4 | Public, private and multi-recipient notes broadcast and confirm |
| 5 Wallet | coins, sweep, funding-wallets, funding-wallet, export-psbt, import-signed-psbt, activity actions | 6 | Speed-up, consolidate, sweep, and a PSBT signed by the regtest wallet and imported |
| 6 Keys | private-keys, quantum-keys | 2 | Reveal behind auth, capture-proof flag set, ML-KEM generate and export |

Wave 4 is the heavy one: `Compose` alone is 61 properties and 26 callbacks,
and `screens/compose.rs` is 4,428 lines. Settings is next (36 and 28).

**Cutover.** One pull request: `deliver.yml` builds the native apps, the
Slint front end and its dependencies are deleted, store metadata and
`THIRD-PARTY.md` drop the Slint attribution (the `AboutSlint` requirement
ends with the dependency).

## Verification loop

`scripts/native-verify.sh [--wave N] [--run-id ID]` runs unattended on this
Mac. I run it after every change set and read its output and screenshots
myself. It writes everything to `target/native-verify/<timestamp>/`, with
build and test logs in files and only verdict lines on the terminal.

1. **Preflight.** Tool versions; refuse to run if any `ANDROID_UPLOAD_*`,
   App Store Connect or `GH_`/`GITHUB_TOKEN` variable is set; never sources
   `signing.env` or `android-signing.env`; never reads `../private/`.
2. **Rust.** `cargo test --locked` for `notes-core`, `graffito-core`,
   `app-core` (without the two node suites) and `graffito-shell`.
3. **Regtest node.** `scripts/regtest-node.sh start`, the recipe from
   `ci.yml`: a new temporary data directory, a random RPC password, a free
   loopback port, `-txindex=1 -fallbackfee=0.0002 -rpcbind=127.0.0.1
   -rpcallowip=127.0.0.1`, `createwallet testwallet`, 200 blocks mined. An
   exit trap stops that node by the PID it started and removes the data
   directory. Then `core_rpc_conformance` runs against it with the same
   `CN_*`, `CORE_RPC_*` and per-run `CN_WATCH_WALLET` variables CI sets.
4. **Bridge.** `build-bridge.sh`: static libraries for
   `aarch64-apple-ios-sim` and `aarch64-apple-darwin`, the XCFramework, the
   `arm64-v8a` shared library, generated Swift and Kotlin. Fails if the
   generated files differ from the committed ones.
5. **iOS.** `xcodebuild test` on the iPhone 18 Pro simulator (iOS 27.2),
   headless, with a result bundle. The simulator shares the Mac's loopback,
   so the app reaches the node directly. The test target funds addresses and
   mines blocks itself by calling the node's JSON-RPC.
6. **Android.** Start `Pixel_6_API_36` with `-no-window`, wait for boot,
   `adb reverse` the node port, `./gradlew connectedDebugAndroidTest`. Stop
   only the emulator the script started. A second pass on
   `Pixel_6_API_37_16k` checks the 16 KB page size build.
7. **macOS.** The same flows run through the simulated-input driver
   described below. The app instance stays in the background, the real
   pointer and keyboard are never used, and screenshots are rendered from
   the app's own window.
8. **Screenshots.** A "tour" test on each platform opens every one of the 28
   screens in fixture mode, in light and dark, plus the largest text size for
   a subset, and attaches a named screenshot. iOS and macOS images come out
   of the result bundle with `xcresulttool export attachments`; Android's
   through AGP's additional test output. `render-all.sh` produces the Slint
   set from the same fixture.
9. **Contact sheet.** ImageMagick builds one image per screen, Slint, iOS,
   macOS, Android side by side, and an `index.html` over all 28.
10. **Review.** I run the `design-reviewer` subagent
    (a user-level agent, which reads this repo's `docs/DESIGN-REVIEW.md`) on the run directory and save its
    review as `review.md` there, one entry per screen and platform, against
    this rubric: content parity with the Slint screen (every value and
    control present or listed as moved); hierarchy and one clear primary
    action; nothing clipped, truncated or overlapping, including at the
    largest text size; contrast in light and dark; target sizes; safe areas
    and edge to edge; platform idiom (glass only on the control layer;
    expressive components used as intended); empty, loading and error
    states; ergonomics (thumb reach, placement next to what a control acts
    on, keyboard and input, primary action reachable without scrolling);
    ease of use (tap and decision counts for the six common tasks against
    the UX review's targets, defaults, confirmation and undo, feedback); and
    intuitiveness (a first-time user knows what each screen is for and what
    to do next, discoverability, predictable navigation, plain language). I
    read the sheets myself as well and add anything it missed. A finding is
    a blocker, a fix or a note. Blockers and fixes go back into the code and
    the loop runs again. A wave is done at zero blockers and zero open
    fixes. No UI change set is reported done before its review passes.
11. **Regression.** Once a screen passes review its screenshots are the
    approved set for that platform. Later runs compare against them with
    `magick compare` and a small tolerance, and list every changed screen for
    review. Comparing pixels across toolkits is meaningless; that comparison
    is the rubric's job.

Functional UI tests (XCUITest on the iOS simulator, the simulated-input
driver on macOS, Compose UI tests on the emulator), all on regtest, all
finding elements by identifier:

| # | Flow |
|---|---|
| F1 | Create a 12-word seed, back up, pass the quiz, accept terms, land on notebooks |
| F2 | Import matrix: mnemonic, xprv, WIF, hex, dice (mirrors `ui_flow_matrix_s1`–`s6`) |
| F3 | Settings: regtest, Core RPC node with credentials, health check |
| F4 | Fund the notebook from the test wallet, sync, balance and block height shown |
| F5 | Public note: compose, confirm, broadcast, mine, note shows confirmed with the same text |
| F6 | Private self-note with a passphrase; relaunch; unlock |
| F7 | Note to a contact; multi-recipient note; reply all |
| F8 | Activity: pending, speed up (RBF), mine, confirmed |
| F9 | Coins: consolidate; sweep to an address |
| F10 | Funding wallet from the test wallet's descriptor; export PSBT; sign with `walletprocesspsbt`; import; broadcast |
| F11 | Private keys behind auth (stubbed), one format at a time; quantum key generate and export |
| F12 | Notebooks: new, rename, switch account |
| F13 | Relaunch keeps state; reset wipes it |
| F14 | The 28-screen screenshot tour |

The simulator and emulator have no usable camera, so scans use the injected
scan result; real camera scanning is checked by hand on a device before
cutover.

### Simulated input on the Mac

Goal (Sal, 2026-12-11): drive the Mac app with simulated pointer and
keyboard input so that several agents, and Sal, can work on this Mac at the
same time. XCUITest cannot do that on macOS: it posts real HID events and
needs the app frontmost. `src/inject.rs` solved the same problem for the
Slint app; this is its native successor.

- **Test host inside the app.** A small module in the Mac target, compiled
  only into debug and `ui-test-hooks` builds (the same gate as `inject.rs`;
  release builds do not contain it). When `GRAFFITO_DRIVER_SOCKET` is set it
  listens on that Unix socket, and the app launches without activating, so
  it never takes focus from whatever is frontmost.
- **Commands by identifier:** `tap`, `type`, `key`, `scroll`, `wait`,
  `tree`, `screenshot`. The host finds the element by its accessibility
  identifier in the app's own accessibility tree, then synthesises
  `NSEvent`s and hands them to its own window with `sendEvent`. Nothing is
  posted to the system event stream, so the real cursor does not move and
  the real keyboard is not read. Clicks still go through normal hit testing.
- **Screenshots** are rendered from the window's own views into a bitmap,
  which works while the window is covered or off-screen and needs no Screen
  Recording permission.
- **One flow source for two platforms.** F1–F14 are written once in Swift
  against a small `AppDriver` protocol (tap, type, wait, screenshot, by
  identifier). The iOS implementation wraps XCUITest; the Mac one talks to
  the socket from an ordinary test bundle.
- **Parallel by construction.** Each run has a run id and its own app
  process, socket, temporary data directory and in-memory keychain, so any
  number of instances coexist with each other and with Sal's own use of the
  Mac.

Limits, stated up front: system-owned UI is out of reach (open and save
panels, the Touch ID sheet, the menu bar's own tracking), so those go through
the existing test hooks; hover and drag gestures are not covered. Before
cutover one real XCUITest pass on the Mac, started by hand when the machine
is free, covers what simulation cannot.

To settle in M0: whether SwiftUI builds its accessibility tree in-process
when no assistive client is attached. If it does not, the fallback is the
out-of-process accessibility API addressed to the app's process id (press
and set-value actions, which also leave the pointer alone); that needs the
Accessibility permission granted once to the driver.

### Parallel runs

Measured on this Mac (2026-12-13): two full loops plus a third worker's
builds at once pushed the load average to about 100, and emulator tests
then failed on timeouts that pass alone. Run one loop that uses a simulator
or emulator at a time; the isolation below prevents collisions, not
overload.

The whole loop takes `--run-id`, and everything a run owns is derived from
it, so agents do not collide:

| Resource | Per run |
|---|---|
| Regtest node | Own data directory and port |
| iOS | Own simulator, cloned from a prepared base with `simctl clone`, deleted afterwards |
| Android | Own emulator instance of the AVD started read-only on its own port pair, with its own `adb reverse` |
| Mac | Own app process and driver socket |
| Outputs | `target/native-verify/<run-id>/` |
| Cargo and Gradle | Own target and build directories per worktree, as `wt` worktrees already give |

Each run stops only the node, simulator and emulator it started. How many
full runs fit at once on 8 cores and 24 GB is not measured; my guess is two
or three, and the script takes a lock-file count so it refuses to start one
too many.

What this loop does about signing: it never uses a certificate, a
provisioning profile, a keystore from `../private/`, or any upload step.
Two local, secret-free mechanisms are unavoidable and are not what the
instruction is about, but Sal should know they happen: Apple Silicon only
runs binaries with at least an ad-hoc signature (identity `-`, no
certificate), and Gradle signs debug APKs with the auto-generated
`~/.android/debug.keystore`.

Mac UI tests always run with `GRAFFITO_KEYCHAIN_MEMORY` and a temporary
`APP_DATA_DIR`. This is a safety rule, not a convenience: an import driven
through the real UI writes the production keychain account and its two-phase
write purges whatever identity was there. The script refuses to start the
Mac leg without both set. Real keychain behaviour is checked on a properly
signed build by Sal; the simulator and emulator have their own keychains.

## Rules the native apps inherit

These are existing invariants from the repo's `CLAUDE.md` that a rewrite of
the shell's edges could break. Each gets a test or a check in the wave that
touches it.

- **Launch path:** no keychain call and nothing network-bound before the
  first frame. `GraffitoApp::new` therefore does no keychain or network work;
  the probe and the auto-unlock stay on shell worker threads. Confirmed on a
  device by tapping the icon, since Xcode relaxes the watchdog.
- **Never block a UI thread on a person.** `PlatformHost.authenticate` is
  only called from a shell worker thread, on both platforms.
- **One way to disk for stores** (`save_store_file`), the two-phase keychain
  write, both macOS keychain domains, secret versus plain clipboard: all stay
  in Rust and are not reimplemented.
- **`cb:` log lines keep their text and field order**; the prime workspace's
  suites grep them.
- **`scripts/check-private-apis.sh`** runs on the native Apple binaries too,
  and `PrivacyInfo.xcprivacy` is re-derived from `nm -u` once Slint and winit
  are gone.
- **Hardened Runtime** stays on for the Mac target, with no relaxations.
- **Frozen derivations and the PNTE envelope** are untouched: nothing in
  `notes-core`, `graffito-core` or `app-core` changes for this migration.

## CI changes

`ci.yml`, added during the migration (existing four jobs untouched):

- **Core crates job** also tests `graffito-shell`, and its node step calls
  `scripts/regtest-node.sh` so CI and the local loop share one recipe
  (pinned 29.0 tarball and signature checks stay as they are; locally the
  script uses Homebrew's 31.1 unless told to fetch the pinned one).
- **Bridge job:** build `graffito-ffi`, regenerate bindings, fail on drift.
- **Apple native job** (macOS runner): build both targets, run the iOS
  simulator tests against a regtest node on the runner (macOS arm64 tarball,
  same verification), upload screenshots and the result bundle as artifacts.
  Needs a runner image with Xcode 27; which hosted label provides it is
  checked when the job is written.
- **Android native job** (Linux runner with KVM): x86_64 emulator, so the
  bridge is also built for `x86_64-linux-android`; `connectedDebugAndroidTest`
  against the regtest node; screenshots as artifacts.
- The Mac flows run in CI through the same simulated-input driver, as an
  ordinary test bundle; not a required check until it has proven stable.

No new job signs, uploads or reads a secret, and `permissions: contents:
read` stays. The ruleset on `main` requires four checks by name; adding the
new jobs as required checks is a repository setting only Sal changes. At
cutover the native jobs take over the names `Mac app (build + tests)`,
`iOS app (build)` and `Android app (build)`, so the ruleset needs no edit
then.

`deliver.yml` changes only in the cutover pull request: the Android job runs
cargo-ndk into `jniLibs` and then the same `bundleRelease`; the iOS and Mac
jobs archive the SwiftUI targets instead of wrapping a cargo-built binary.
The signing scripts under `scripts/ci/` keep their inputs. I cannot run or
test that workflow (it needs the `release` environment's secrets), so the
cutover pull request adds a `workflow_dispatch` input that builds everything
unsigned and stops before signing, and Sal runs the first real delivery.

## Effort

Rough, and a guess throughout: no part of this has been built or timed. The
unit is a working week for one engineer who knows the code base; the shell
figures lean on the measured sizes above.

| Part | Guess |
|---|---|
| M0 spikes, scripts, baseline | 1 week |
| UX review document and its revisions | 1 week |
| Simulated-input driver for the Mac, shared `AppDriver`, parallel runs | 1 week |
| Shell extraction (24.8k lines, 26 globals, test move), now all in M2 | 3–4 weeks |
| Contract tests, snapshots, headless flow driver, change rule | 1 week |
| Bridge crate, packaging, CI jobs | 1 week |
| Design systems and app skeletons, three platforms | 1 week |
| 28 screens in SwiftUI (iOS, with macOS adaptations) | 3–4 weeks |
| 28 screens in Compose | 3 weeks |
| Platform services (scan, auth, files, clipboard, secure screens) | 1.5 weeks |
| Functional tests F1–F14 on three platforms, review rounds | 2 weeks |
| Cutover, Slint removal, docs | 0.5 week |
| **Total** | **19–21 weeks** |

That total is effort, not calendar time. Contracts first adds about a week
of effort and makes M2 a longer serial stretch, but after it the screen work
(about 8 of the weeks above) splits three ways per wave, and waves that
share no screens can overlap. How much calendar time that saves depends on
how many agents run and how much review they need; I have not measured it.
The serial spine is M0, M1, M2 and cutover.

## Risks

- **The extraction ships to testers as it lands.** Every merge to `main`
  goes to Play open testing and TestFlight. The byte-identical render check
  and the flow tests are the guard; a behaviour change they do not cover
  reaches users.
- **Upgrade continuity.** If the native Android app resolves a different
  data directory or keystore alias than `NativeActivity` did, existing users
  appear to lose their identity. The paths were checked in M0; the
  upgrade-in-place test was dropped by the owner (2026-12-22, no public
  release yet), so the upgrade itself is untested.
- **Secrets cross the bridge as strings.** Swift and Kotlin strings cannot be
  zeroized. Recovery words and passphrases are passed once, on submit or on
  reveal, and Rust wipes its own copies; the foreign copies live until the
  runtime frees them. Slint's `SharedString` has the same property today.
- **Dropping iOS 16–18 and macOS 12–15** (decision 3).
- **The simulated-input driver is new work and less faithful than a real
  pointer.** Whether SwiftUI exposes its accessibility tree in-process
  without an assistive client attached is unverified; M0 settles it, with
  the fallback named in that section. Hover, drags and system-owned UI are
  outside its reach.
- **Flaky emulator and simulator tests** on hosted runners. Fix, never skip,
  as `ci-pull-requests.md` already says.
- **`PLAN-one-regtest-node.md`** (2026-08-02) removed every local throwaway
  `bitcoind` from the workspace in favour of the Pi's shared node. CI
  brought a throwaway node back in #60, and this loop follows CI as asked: a
  fresh chain on loopback with its own data directory and port, mined from
  genesis, which never touches the Pi's node or its faucet. If the
  one-node rule should still hold locally, the loop can instead take the
  node from `node-env.sh` and fund from the faucet; that needs the tunnel
  and credentials from `private/`, which the loop otherwise avoids.
- **The prime workspace's coordinate-based suites** (`ui-automation/`,
  `uitests/TapServer.swift`, `src/inject.rs`) stop working at cutover. Their
  `cb:` log assertions survive; their taps need rewriting on identifiers.
  Not in this plan's scope.
- **New API surface I have not used:** iOS 27 SwiftUI additions, Material 3
  1.5 expressive components, UniFFI 0.33, AGP 9.5. Each is read from the SDK
  or documentation at first use, and M0 exists to find surprises early.
- **Binary size and start-up time** will change in ways not yet measured;
  both are measured at wave 0 and at cutover.

## Open questions for Sal

None open.

Answered 2026-12-11 and folded into the plan: minimum iOS 26 and macOS 26
(yes); developer mode (enabled); Android colour (wallpaper); Mac UI tests
(simulated input, no real pointer); approved screenshots (outside git).
None of the UX section's proposed merges or renames is off the table (Sal,
2026-12-11); each one is accepted or rejected in the UX review document.

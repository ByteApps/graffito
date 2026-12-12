# Native UI contracts

What the three platforms build against, where it lives, how to change it.
Design and rationale: `docs/plans/native-ui-migration.md`, "M2. Contracts
first". This file is the living record: the frozen list, the rules and the
change log.

## Contract 1: shell views and actions (frozen from contract version 1)

Frozen:

- Every `…View` struct (30, one per Slint global; they are aggregated in
  `Views`), every item struct (`NoteItem`, `ContactItem`, `SpendCoin`, ...),
  `Route`, and every per-global `…Action` enum plus the top-level `Action`,
  all in `graffito-shell`, with their field names, field types, variant names
  and variant order. Open modals are the `Modal` enum (one variant per
  modal `ui/app.slint` draws); the fixture that opens one is
  `modal-<kebab-case variant>` (`Modal::fixture_name()`).
- The wire types of the values with private fields: `Secret` (crosses as
  `SecretText`), `SecretList` (`SecretTextList`), `SecretQrMatrix`
  (`SecretQrData`) and `QrMatrix` (`QrMatrixData`). A front end can tell a
  secret from a plain field by TYPE: Swift and Kotlin both see `Secret`,
  never `String`, for a recovery phrase. On the foreign side that type is a
  hand-written redacting wrapper, see "Secrets across the bridge".
- The app object in `graffito-ffi`: `contract_version()`, `fixture_names()`,
  `GraffitoApp` (`new_fixture`, `load_fixture`, `route`, `open_modals`,
  `dispatch`, `dispatched`, `subscribe`, one snapshot getter per view),
  `AppListener.changed(sections)` and the `ViewSection` enum (one variant per
  view). Fixture mode only: the real `State` still lives in the Slint app
  crate; `dispatch` (for apps built with `new_fixture` only; the log keeps the
  newest 256 and `clear_dispatched()` empties it) records the action and applies only `back_step`'s pure
  assignments for `Ui(NavBack)`.

Where each snapshot lives:

| Snapshot | File | Checked by |
|---|---|---|
| Interface dump (types, fields, variants, functions, methods) | `graffito-ffi/contract/interface.txt` | `cargo test -p graffito-ffi` (`tests/contract.rs`) and `scripts/build-bridge.sh --check` |
| Generated Swift | `apple/GraffitoKit/Sources/graffito_ffi.swift`, `graffito_shell.swift` | `scripts/build-bridge.sh --check --apple` |
| Generated Kotlin | `android/native/app/src/main/java/uniffi/graffito_ffi/`, `uniffi/graffito_shell/` | `scripts/build-bridge.sh --check --android` |
| Fixture views (`Debug` dumps, one per fixture) | `graffito-shell/tests/snapshots/fixture/` | `cargo test -p graffito-shell` |
| Wire round-trips (`graffito-shell/src/bridge.rs`) | in-crate tests, feature `uniffi` only | `cargo test --locked -p graffito-shell --features uniffi` (NOT covered by the default-feature run; `scripts/native-verify.sh` runs both) |

`scripts/native-verify.sh`'s bridge step ends with `git diff --exit-code HEAD`
over `apple/GraffitoKit/Sources`, `android/native/app/src/main/java/uniffi`
and `graffito-ffi/contract` (whole directories, plus a check for untracked
generated files), so stale committed bindings of either component fail it.
The C headers and modulemap are not checked in (they live inside the
gitignored xcframework).

The interface dump is text, one block per exported item, sorted by kind and
name; fields, variants and parameters in declaration order. It is generated
from the UniFFI metadata embedded in the built library by the
`contract-dump` binary, so it cannot drift from what the bindings are made
from. Its first line is `contract_version N`.

Regenerate (only as its own pull request, see the rules below):

    scripts/build-bridge.sh --contract      # the interface dump
    scripts/build-bridge.sh --apple         # Swift, xcframework
    scripts/build-bridge.sh --android       # Kotlin, .so
    # fixture snapshots: see graffito-shell/tests/fixture_snapshots.rs

`scripts/build-bridge.sh --check` fails when the dump or the generated
bindings differ from the committed ones.

Two UniFFI components. `graffito-shell` (feature `uniffi`) derives the
UniFFI traits on the shell types themselves, so there is one definition of
each type and no hand-written mirror; that makes it its own UniFFI component
(`graffito_shell`), next to the app object's (`graffito_ffi`). The result is
two Swift files, two C headers (one modulemap listing both modules) and two
Kotlin packages (`uniffi.graffito_shell`, `uniffi.graffito_ffi`) loading the
same native library. `graffito-shell` without the feature has no UniFFI and
no toolkit dependency.

Forced type changes: none to the shell types' fields (all of them are
`String`, `bool`, `i32`, `f32`, `Vec<..>` or other shell types, which UniFFI
carries as they are). Tuple variants of the action enums cross as UniFFI
tuple variants: Swift positional associated values, Kotlin `v1`, `v2`.
`QrMatrix` (private `width`, `modules`) and the three secret types cross as
custom types over the wire records named above; a QR whose module count is
not `width * width` is refused when lifted rather than silently emptied.

### Secrets across the bridge

`Secret`, `SecretList` and `SecretQrMatrix` cross because the UI has to show
a recovery phrase or a private-key QR. What Rust wipes: the `Secret` values
in the views on drop (as before), and, when a front end sends a `Secret`
(an action payload), the received string is moved straight into the
zeroizing `Secret`. What Rust cannot wipe: the temporary `String` each
lowered secret needs for the wire record, the serialised buffer handed to
Swift/Kotlin, the `RustBuffer` a lifted argument arrives in, and every
Swift `String` / Kotlin `String` and `List` built from it, which live until
the foreign runtime collects them. The fixture action log (`dispatched()`)
holds clones of what was dispatched, wiped on drop like any `Secret`; only
apps built with `new_fixture` record, it keeps the newest 256 actions and
`clear_dispatched()` drops them. `GraffitoApp::new()` never records.
Fixtures contain invented data only.

Foreign-side redaction. The generated wire records (`SecretText`,
`SecretTextList`, `SecretQrData`) print their contents (Kotlin data-class
`toString`, Swift default description). `graffito-shell/uniffi.toml` therefore
maps the three custom types onto hand-written wrappers, so every view field
that holds a secret is a `RedactedSecret` / `RedactedSecretList` /
`RedactedSecretQr` (still spelled `Secret`, `SecretList`, `SecretQrMatrix` in
view types through the generated typealiases):

- Swift: `apple/Graffito/RedactedSecret.swift`; Kotlin:
  `android/native/app/src/main/java/com/byteapps/graffito/RedactedSecret.kt`.
  They sit outside the generated directories so `build-bridge.sh --check`
  stays exact.
- Protected: `"\(x)"`, `String(describing:)`, `String(reflecting:)`, `dump`
  and `toString()` of a secret, and of any generated view struct / data class
  that contains one, print `<redacted>`.
- Not protected: the plain `String`, `[String]` or `[Bool]` that `reveal()`
  returns and whatever a screen does with it (a text view, the pasteboard,
  a log line); the Swift/Kotlin copies described above; action payloads,
  which are plain `String`s (a passphrase typed into a field is a `String`
  until it is sent).
- Rule: screen code never names `SecretText`, `SecretTextList` or
  `SecretQrData`, and calls `reveal()` only where the value is shown.
  Enforced by `ShellContractTests.testAppSourcesNeverNameTheRawWireTypes`
  (iOS/macOS) and `SecretRedactionTest.appSourcesNeverNameTheRawWireTypes`
  (Android; the build copies the app sources into the test APK's assets).
  The redaction itself: `testSecretsPrintRedacted`,
  `testViewsContainingSecretsPrintRedacted` and the Kotlin
  `secretsPrintRedacted`, `viewsContainingSecretsPrintRedacted`.

## Contract 3: accessibility identifiers

The one list every platform sets on its elements and every flow names. It is
generated, never typed per platform: `graffito-shell/src/ids.rs`.

- `screen.<route>`: one per `Route` (28), kebab-case fixture name.
- `modal.<name>`: one per `Modal` (16), kebab-case without `modal-`.
- `<global>.<action>`: one per variant of every `…Action` enum in
  `action.rs`, both kebab-case (`onboarding.door-create`,
  `funding-wallet-screen.funding-use`). The enum source is parsed through
  `include_str!`, so a new action is a new identifier by itself. A control
  that carries a payload (`dice-roll`, `set-network`) uses the action's id;
  a flow passes the payload as the tap step's `args`.
- `EXTRA_IDS` in `ids.rs`: the explicit table of elements that are not
  actions but that flows read or type into (fields, labels such as
  `home.balance`, list rows). `<n>` is a row index and `<key>` a stable key:
  `home.note-row.<n>.text`, `funding-wallets.row.<key>`.

Exposed as `accessibility_ids()` on the bridge (additive: a new function, no
frozen type changed). Snapshot: `graffito-shell/tests/snapshots/ids.txt`
(sorted, one per line), checked by `cargo test -p graffito-shell --test
ids_snapshot`; regenerate with `UPDATE_SNAPSHOTS=1`. A platform sets the id
on the element that performs or shows it; a flow naming an id the list does
not contain fails `graffito-flows` validation, and the Swift and Kotlin
tests assert the bridge's list equals the checked-in one.

## Contract 4: flow specs and the AppDriver

F1 to F14 (`docs/plans/native-ui-migration.md`) as data:
`graffito-shell/flows/F01-….json` to `F14-….json`. The source of truth is
Rust, `graffito-flows/src/defs.rs`; the JSON is generated from it
(`UPDATE_SNAPSHOTS=1 cargo test -p graffito-flows`) and a test fails on
drift. The format, step kinds and fields are documented in
`graffito-flows/src/model.rs`: `tap`, `type`, `key`, `wait_for`,
`expect_text`, `expect_cb`, `expect_route`, `expect_modal`, `screenshot`,
`hook`, `repeat` (data tables for the import matrix F2, the dice rolls and
the 28-screen tour F14), plus `todo` on a step whose detail the source does
not settle. Hooks (`graffito-flows/src/validate.rs`, `HOOKS`) are the test
seams: injected scan, stubbed auth, node configuration, mine, fund from the
test wallet, relaunch, generated test key material.

`graffito-flows` validates every flow: ids against the generated list,
routes and modals against the enums, `expect_cb` patterns against the
`"cb: …"` strings in `src/` (a pattern is a glob over the text after `cb: `;
`new_in_native: true` with a `reason` exempts a line the native app will add),
hooks, placeholders and required fields.

The `AppDriver` trait (Rust, `graffito-flows/src/runner.rs`), protocol
(Swift, `apple/GraffitoTests/FlowSpec.swift`) and interface (Kotlin,
`android/native/app/src/androidTest/.../FlowSpec.kt`) have the same methods:
tap, type_text, key, wait_for, text_of, route, open_modals, cb_lines,
screenshot, hook, plus `prepare` for preconditions. A runner executes a spec
against any driver and stops at the first failing step. A driver answers
`unsupported` for what it cannot do and every later step that reads state is
then `unsupported` too; nothing is faked as a pass. A driver that cannot
deliver a step's `args` answers `unsupported` rather than dropping them.
`cb_lines` is cumulative across relaunches (a relaunch appends to the log);
runners also reset their mark to 0 if the log comes back shorter. Drivers today: the
headless `FixtureDriver` (Rust) and its Swift/Kotlin twins over the bridge's
fixture mode run F14 fully green; `MacSocketDriver` (Swift) speaks the Mac
host's socket commands (tap, type, value, screenshot). The per-flow counts
of unsupported steps in fixture mode are checked in as
`graffito-shell/tests/snapshots/flows-summary.txt`, so progress is visible
when the real state machine lands.

Fast check of contracts 1 to 4: `scripts/native-verify.sh --contracts`
(docs/native-verify.md).

## Contract version

`CONTRACT_VERSION` (`graffito-shell/src/lib.rs`), exposed as
`contract_version()`. It starts at 1. Bump it on any change that is not
additive (a rename, a removal, a changed type or meaning, a reordered
variant). An additive change (a new field with a default, a new variant at
the end, a new action, a new fixture) keeps it. Each app compares the
library's value with the one it was written against at start-up and fails
fast when they differ: `assertContractVersion()` in
`apple/Graffito/AppModel.swift`, and `GraffitoApplication.onCreate` in
`android/native`. The version appears in the dump's first line, so a bump
shows in the golden file.

## Rules for changing a contract

- Only additive changes go in while screen waves are running.
- Every contract change is its own pull request, touching the Rust change,
  `interface.txt`, the fixture snapshots if affected and both generated
  bindings together (`scripts/build-bridge.sh --check` is the proof), plus
  one line in the log below.
- A screen pull request never edits `graffito-shell`, a fixture or a
  snapshot.
- Renames, removals and changed meanings wait for a gap between waves; bump
  `CONTRACT_VERSION` and tell the agents building screens before it merges.

### Tab selection and back (`UiAction::SelectTab`)

`SelectTab(Notes | Wallet | Settings)` is the one way a tab bar or sidebar
changes section. Each tab first runs the leave-screen cleanup (wipe a revealed
private key, hide an imported quantum private key, close the quantum dialogs),
then lands on the section root through the same handlers as the open actions:

- Notes: `on_open_notebooks` (notebook list).
- Wallet: `on_open_coins`, then `ui.return_screen = Coins`. Slint never leaves
  `Coins` in `return_screen`, so `back_step` reads it as "Coins entered as a
  tab root": back goes to the notebook list, not to a Settings that was never
  opened. Coins opened from Settings (`SettingsAction::OpenCoins`) still goes
  back to Settings.
- Settings: the normal entry (fields loaded, `cb: settings-open`), then
  `return_screen = Notebooks` whichever tab it came from, so back is the
  notebook list.

The model: the notebook list is the only back-less root (`Reject`); Coins and
Settings entered by tab go back to it. Native UIs agree: Apple lists `coins`
and `settings` as section roots (no back control, tab bar), Android keeps its
`BackHandler` enabled on them and the shell sends them to the notebook list.
`back_step` also closes the quantum backup / export-private dialogs ahead of
the screen rules, staying on `QuantumKeys`.

The native-only open-confirm actions (`OpenResetConfirm`,
`OpenPqExportPrivateConfirm`, `OpenDiceClearConfirm`, `OpenPqBackupConfirm`)
set the view flag Slint assigns directly; `DiceClear` also closes its dialog.

### Hermetic stub state

`State::stub` calls `graffito_platform::force_memory_keychain()`, which makes
the Apple keychain backend use its in-memory store for the whole process,
whatever `GRAFFITO_KEYCHAIN_MEMORY` says (every entry point: identity,
RPC credentials, `is_synced`, gated and reveal reads). `real_keychain_calls()`
counts real-backend paths; the contract test
`a_stub_state_never_reaches_the_real_keychain` asserts it stays 0.

## Log

One line per contract change, newest last: date, what, the version after it.

- 2026-12-11: contract version 1: all 30 views, 13 item structs, `Route`, 28 per-global action enums and `Action` cross the bridge; `GraffitoApp` fixture mode, `Section`/`AppListener`, golden interface dump (version 1).
- 2026-12-11: before the freeze (version stays 1, nothing merged): `Section` renamed `ViewSection` (it shadowed SwiftUI's `Section`); `open_modals()` returns `Vec<Modal>` (new `Modal` enum) instead of `Vec<String>`; `dispatched()` log is bounded (256) and fixture-only, plus `clear_dispatched()`; secrets are `RedactedSecret*` wrappers on the foreign side.
- 2026-12-12: additive (version stays 1): accessibility identifier list (`graffito_shell::ids`, `accessibility_ids()` on the bridge, `ids.txt` snapshot) and the flow specs F1 to F14 with the AppDriver (`graffito-shell/flows/*.json`, new crate `graffito-flows`, `flows-summary.txt`); Swift and Kotlin bindings and the golden dump regenerated for the new function.
- 2026-12-12: additive (version stays 1): fixture `terms-accept` (the first-run Terms gate; 45 fixtures, listed after the modals), `ShellTab { Notes, Wallet, Settings }` and `UiAction::SelectTab(ShellTab)` (id `ui.select-tab`; runs the notebook-list, coins and settings open handlers, so it adds no `cb:` line of its own), `UiAction::OpenResetConfirm` (`ui.open-reset-confirm`) and `UiAction::OpenPqExportPrivateConfirm` (`ui.open-pq-export-private-confirm`), native-only (no Slint callback behind them: Slint assigns `show-reset-confirm` / `pq-show-export-private-confirm` directly), `UiAction::OpenDiceClearConfirm` (`ui.open-dice-clear-confirm`) and `UiAction::OpenPqBackupConfirm` (`ui.open-pq-backup-confirm`) likewise, three flow steps de-`todo`d; Swift and Kotlin bindings, `ids.txt`, flow JSON, fixture snapshot and the golden dump regenerated.
- 2026-12-12 (review fixes, version stays 1): `back_step` closes the quantum backup / export-private dialogs before the screen rules; `DiceClear` closes its confirmation; `SelectTab` has its own handlers (leave-screen cleanup, Wallet as a back-to-notebooks tab root, Settings with `return_screen = Notebooks`); `on_set_node_preset` records `node_index`; F11 opens the backup dialog (validator now checks modal-only controls); `State::stub` is hermetic (`force_memory_keychain`).

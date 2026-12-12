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

## Log

One line per contract change, newest last: date, what, the version after it.

- 2026-12-11: contract version 1: all 30 views, 13 item structs, `Route`, 28 per-global action enums and `Action` cross the bridge; `GraffitoApp` fixture mode, `Section`/`AppListener`, golden interface dump (version 1).
- 2026-12-11: before the freeze (version stays 1, nothing merged): `Section` renamed `ViewSection` (it shadowed SwiftUI's `Section`); `open_modals()` returns `Vec<Modal>` (new `Modal` enum) instead of `Vec<String>`; `dispatched()` log is bounded (256) and fixture-only, plus `clear_dispatched()`; secrets are `RedactedSecret*` wrappers on the foreign side.

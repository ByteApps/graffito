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

## Contract 5: real mode (additive)

Fixture mode is unchanged. A real app runs the shell's state machine (the
same handlers the Slint app runs) behind the same getters.

```rust
GraffitoApp::new_real(config: AppConfig, host: Arc<dyn PlatformHost>) -> Result<Arc<GraffitoApp>, GraffitoError>
record AppConfig { data_dir: String, network: Option<String> }
record FileFilter { label: String, extensions: Vec<String> }
record PickedContent { name: String, data: Vec<u8> }
record PickedSecret  { name: String, text: Secret }
trait PlatformHost {               // implemented in Swift / Kotlin
    fn clipboard_text() -> Option<Secret>;
    fn set_clipboard_text(text: String) -> bool;
    fn set_clipboard_secret(text: Secret) -> bool;
    fn pick_file(filters: Vec<FileFilter>) -> Option<PickedContent>;        // public / binary
    fn pick_secret_file(filters: Vec<FileFilter>) -> Option<PickedSecret>;  // key material
    fn save_file(suggested_name: String, data: Vec<u8>) -> bool;
    fn save_secret_file(suggested_name: String, data: Secret) -> bool;
    fn open_url(url: String) -> bool;
    fn app_version() -> Option<String>;
    fn build_number() -> Option<String>;
    fn word_columns() -> i32;
    fn authenticate(reason: String) -> bool;   // Android keychain gate hook; no Apple call site
    fn set_secure_screen(on: bool);            // from UiAction::SecureScreenChanged
}
GraffitoError::AlreadyRunning, NotFixtureMode, UnknownNetwork { name }   // new variants
ViewSection::Failed                                                       // new last variant

GraffitoApp::set_input(input: ViewInput)   // UI-written view fields, see below
GraffitoApp::inputs() / clear_inputs()     // fixture mode: the recorded log
GraffitoApp::shutdown()                    // idempotent, any thread, never blocks
GraffitoApp::is_alive() -> bool
```

- **Threading.** One shell-owned thread owns `State`; there is no lock on it.
  `dispatch` only enqueues, never runs a handler and never blocks the caller;
  actions from any thread apply in arrival order. Worker results come back
  through the existing pending queue and its wake closure, drain on the shell
  thread, then `AppListener.changed` fires from that thread with no lock held,
  so a listener may call getters and `dispatch`. Getters serve the views last
  published and never wait for a handler. `PlatformHost` methods are called
  from the shell thread (never the UI thread) and may block on a person;
  views stay readable meanwhile, so the UI thread can present the prompt.
  The pending queue is process-wide, so only one real app can exist at a
  time (`AlreadyRunning`); dropping the app frees the slot.
- **Files are content, not paths.** The shell never sees a path the host
  returned: `pick_file` returns the bytes and a display name, `save_file`
  takes the bytes. Key material (a key-file import, a private-key export)
  uses the `_secret_` variants so it crosses as a redacting `Secret`; the
  host must not leave a temp copy. `save_*` returns `false` for both
  "cancelled" and "failed"; the host reports a failure itself. The Slint
  app's host does the file read and write itself with the same messages as
  before.
- **UI-written inputs (`ViewInput`).** Slint reads some view fields back from
  its widgets before every handler (`sync_in`: text being typed, toggles,
  selections, expanded flags). A native front end sends each change as a
  `ViewInput` (one typed variant per field; the secret ones are `Secret`). It
  rides the same channel as `dispatch`, so order between them is kept, and is
  applied before the next handler. Listeners are not told about the field the
  UI just wrote (no echo loop); the getters see it at once. Fields the shell
  itself writes (busy flags, toasts, derived labels, lists) are not inputs;
  `graffito_shell::input::NOT_UI_WRITTEN` lists them with the reason, and a
  test fails if `sync_in` reads a field that is in neither list. Fixture mode
  records inputs (`inputs()`), like `dispatched()`.
- **Failure and shutdown.** A panic in a handler or a listener is caught and
  logged; the shell thread carries on. A panic that escapes (boot, start-up)
  marks the app failed: listeners hear `ViewSection::Failed` (a late
  subscriber too), `is_alive()` is false, `dispatch` and `set_input` are
  dropped with a log line, and the dead app KEEPS the one-app-per-process slot
  until `shutdown()`. `shutdown()` (and dropping the app) only signals and
  returns, so it is safe on the UI thread even while the shell thread is
  parked in a host call; the slot frees when that thread actually exits, so a
  `new_real` right after may still see `AlreadyRunning`: retry.
- **Shutdown stops the app.** After `shutdown()` the shell thread runs
  nothing more: actions and inputs still queued behind a handler parked in a
  host call are skipped when it returns, and no new host call starts, so the
  slot frees promptly.
- **Back while a host call is open.** `NavBack` dispatched while the shell
  thread is inside a host call that waits on a person (`pick_file`,
  `save_file`, `authenticate`) is dropped, silently,
  like the Slint app drops it when a native dialog is up. Every other action
  stays queued, in order.
- **Toast.** `toast_open` closes by itself 1.5 s after the last toast
  (`toast_ticks` counts 6 down every 250 ms, a new toast restarts it), the
  same as the Slint timer. The fields are shell-written: no `ViewInput`.
- **Clipboard.** `Host::clipboard_text` returns a wiping `Zeroizing<String>`;
  handlers keep only what the view itself must hold.
- **Word columns.** A host's `word_columns` is clamped to 2..=3, the range the
  Slint host returns.
- **Inputs vs shell writes (the UI re-reads on `changed`).** The text a field
  shows must equal the text the shell holds; on a conflict the shell's value
  wins. The shell remembers every UI-written field a handler (or worker job)
  changed that the UI has not read since. A `set_input` for such a field whose
  value differs from the shell's is REJECTED (the shell value stays) and the
  field's section is notified, so the UI re-reads it. A read is a call to that
  section's getter (`compose()`, `ui()`, ... ; `route()` is not one): it
  clears the mark for the whole section. An input for a field that is not
  marked applies as before, with no echo; one that equals the shell's value
  applies and clears the mark. So a native text field must, on `changed`
  naming its section, re-read the getter and replace its text, even while the
  user is typing. Example: the UI sends `PasteCompose`, and
  `ComposeText("abcx")` typed before it saw the paste: the shell keeps the
  pasted text, notifies `Compose`, and the next input after the re-read
  applies.
  **Ordering (written down 2026-12-13).** The driver records the mark BEFORE
  it stores the new views and calls `changed` (in `publish`, from the diff
  between the last published views and the new ones: `published` already holds
  every input the UI wrote itself, so the diff is exactly the shell's writes).
  A mark holds the value the shell wrote, and a read clears it only when the
  snapshot the getter RETURNED already contains that value
  (`Driver::ack_section(section, &views_read)`). Two consequences. (1) A
  client that reads the section synchronously inside `changed` (the rule
  above) acks the write, because its read holds the new value: its next input
  for the field is accepted and applied, with no further re-read: the first
  keystroke after a quiz retry, a Paste or a salt clear is never reverted.
  (2) A getter that races a publish and still returns the OLDER snapshot
  acks nothing, so it cannot ack a write it has not seen. A client that never
  reads still has such an input rejected, as before. The FIRST publish after
  boot creates no marks (no client has an earlier view to protect), so a
  client's first input to a section it has not read yet applies. An ACCEPTED input does
  NOT notify (no echo), so a client must keep its own copy of what it sent.
- **Input sequence (stale snapshot or genuine rewrite).** Matching values
  cannot tell a snapshot published BEFORE the client's latest `set_input`
  from a shell rewrite to a value the user typed earlier (typed "appl",
  cleared, typed "apple", Verify; the shell clears the answer to "" for the
  next question: "" is among the recent values). So inputs are numbered.
  `set_input(input) -> u64` returns the input's sequence number: 1-based per
  app instance, assigned in the order inputs will be applied (ONE lock
  covers the liveness check, the numbering and the send, so concurrent
  callers are numbered as they are applied); `0` means nothing was queued (a
  dead app). A non-zero number means the input was queued while the app was
  alive: it is then applied, or the app died first, so a client waiting for
  `inputs_applied()` to reach its number must also watch `is_alive()`. The actor counts
  every input it has PROCESSED, applied or rejected, and every published
  snapshot carries that count. `inputs_applied() -> u64` returns it.
  Race-free reading: the counter and the views are stored together under one
  lock when the shell publishes, but `inputs_applied()` and a section getter
  are two calls, so a publish can land between them. Read `inputs_applied()`
  FIRST, then the section getters: a publish in between can only make the
  views newer than the counter you hold, never older, which is the safe
  direction (you may ignore a snapshot that was in fact authoritative, and
  that publish sends its own `changed`, which you then read with a counter at
  least as new; the reverse order could call a stale view authoritative).
  Thread-hop hazard: `changed` is called on the actor thread. A client that
  hops to its own thread (main queue, coroutine) before reading the sections
  reads LATER state than the `changed` call announced, and a `set_input` it
  made in between has a number the counter in `changed` does not yet cover;
  an `inputs_applied()` read after the hop can already be past `sent` while
  the section values were read before the hop (or the reverse), which calls a
  stale snapshot authoritative. So read the sections synchronously inside
  `changed` (the callback's own thread), or on the other thread read
  `inputs_applied()` FIRST and treat a snapshot taken under a lower count
  than `sent` as not acknowledged.
  Rule for clients: let `sent` be the number returned by the latest
  `set_input` for a field. On `changed` for its section, if
  `applied < sent` the snapshot predates the client's own latest input and
  its value for that field is ignored; if `applied >= sent` it is
  authoritative and the field adopts the shell's value whenever it differs
  from what is on screen (this is what makes the rewrite to "" visible).
  A REJECTED input (the "unseen shell write" rule above) is still processed:
  it consumes its number, the counter reaches it, and the section is
  re-notified with the shell's value at that count, so a client never waits
  forever. An accepted input advances the counter without notifying (the
  getters and the counter already agree). Counter limits: it starts at 0 for
  each app instance (a new app after shutdown starts at 0; numbers from the
  old one mean nothing), `clear_inputs` does not rewind it. Fixture mode:
  `set_input` returns increasing numbers and `inputs_applied()` equals the
  number of inputs received at once (also for apps that do not record).
  The return type of `set_input` changed from nothing to `u64`: source
  compatible for callers that ignore it (Kotlin ignores silently; Swift
  warns "unused result" only if the project turned warnings into errors,
  which it does not today; use `_ =` or `@discardableResult` wrappers). No
  second method was needed.
- **After shutdown.** A stopped app publishes and notifies nothing, including
  a handler that was parked in a host call when `shutdown()` ran.
- **NavBack and host calls.** The actor decides, not `dispatch`: a `NavBack`
  carries the count of host calls entered when it was dispatched, and is
  dropped if a blocking user dialog was presented since (or one is open):
  `pick_file`, `pick_secret_file`, `save_file`, `save_secret_file`,
  `authenticate`. Clipboard, `open_url`, `set_secure_screen` and the version
  getters do not count, so Copy then Back still navigates.
- **Late subscribers.** In real mode `subscribe` registers and replays on the
  shell thread, in order with publishes: the listener first hears every
  section that differs from the default views (so a UI that subscribes after
  boot still gets the current state), plus `Failed` on a dead app. Fixture
  mode is unchanged (its views are set by `load_fixture`, which notifies).
- **Busy-dot tap.** `UiAction::SyncBusyToast` shows "Syncing with the network…"
  in real mode (Slint does it in `ui/globals.slint`; the shared dispatch stays
  a no-op for Slint).
- **Stale workers.** Every real app has an epoch; a job a worker posts after
  its app is gone is dropped unrun by the next app.
- **Network.** `AppConfig.network` is validated: lower-case `mainnet`,
  `testnet4` (or `testnet`), `signet`, `regtest`, else
  `UnknownNetwork`. In the shell each source (config value, `APP_NETWORK`,
  saved `config.json`) is parsed before falling to the next.
- **Launch path.** `new_real` returns at once and makes no keychain call on
  the caller's thread. Boot, the saved-key probe (or the opted-in unlock)
  and the iCloud stamp run on shell worker threads after it returns; views
  are the defaults until the first `changed`. `network` overrides the saved
  network; pass `None` in a store build.
- **Secrets.** Clipboard text in and out crosses as `Secret`
  (`clipboard_text` can be pasted into the import field). Key storage,
  data-directory protection, backup exclusion and the iCloud contacts blob
  stay in Rust (`graffito_platform`) and are not on `PlatformHost`.
- **iCloud contacts.** The key-value change observer moved to
  `graffito_platform::data_protection` and the driver registers it (once per
  process) and posts `apply_icloud_contacts_merge`; the Slint app uses the
  same code. Unproven on a device.
- **Android restore.** `keychain::load_secret_gated` (the restore door, the
  reveal paths) needs an Activity the bridge never registers. On Android
  `new_real` installs a user-presence hook that calls
  `PlatformHost::authenticate(reason)` from the shell worker thread instead;
  unset in the Slint app. The hook is owned by the app that installed
  it: shutdown or drop clears it only while it is still that app's hook, so a
  late shutdown of an old app cannot remove a newer one's. It compiles for the Android target but CANNOT be
  proven without a device: nothing here has run a BiometricPrompt.
- **Not carried over yet.** Camera scans: the native layer decodes frames and
  dispatches the result (`ImportChanged`, `PsbtLoaded`, ...); the `*Scan`
  actions and `BackLogged` are no-ops. Safe-area and type-scale values are
  the native layer's own. `load_fixture` on a real app is refused.

## Contract additions (onboarding mockup, 2026-12-12)

All additive: `CONTRACT_VERSION` stays 1 (new actions at the END of their
enums, new view fields at the END of their structs, new fixtures after the
existing ones). Slint keeps working; the Slint adapter mirrors every new view
field and the account picker screen got the same change.

**Direct create paths (Welcome).** Three native-only `OnboardingAction`
variants, each ONE action so the driver publishes once, after the handler:

| Action (id) | Does | `cb:` line |
|---|---|---|
| `DoorCreateDevice(words)` (`onboarding.door-create-device`) | 12, 18 or 24 words from device randomness, lands on `backup-words`. Wipes a stale salt and dice rolls. | `cb: door=create words=N source=device` |
| `DoorCreateDice(words)` (`onboarding.door-create-dice`) | starts a dice sequence, lands on `dice`. `ui.return_screen = Onboarding` marks it, so back is Welcome. Rolls already entered are kept when it is re-entered with the same word count (a different count, `DoorCreateDevice`, a clear or a finished create wipes them). | `cb: door=create words=N source=dice` |
| `DoorCreateWithSalt(words)` (`onboarding.door-create-with-salt`) | device randomness mixed with the secret input `ViewInput::EntropySalt` (no new input: it existed), lands on `backup-words`. Empty or blank salt: stays, status set. The shell KEEPS `entropy_salt` while the user is in the create flow (Regenerate mixes it again) and CLEARS it when the quiz passes, on Back from `backup-words` to Welcome, and when another door is entered (a second create then needs new text: `err=empty`). After such a clear a client that reads `backup_words` inside `changed` (the normal pattern) needs nothing more: its next `EntropySalt` input applies. A client that never reads is rejected as for any unseen shell write. Entering the Import, device or salt door also wipes dice rolls (only re-entering the dice door with the same count keeps them). | `cb: door=create words=N source=salt` (or `... source=salt err=empty`) |

A word count other than 12, 18 or 24 stays on Welcome with a status line
(`cb: door=create words=N err=word-count`). Why single actions and not
`DoorCreate` then `PickEntropySource`: the actor publishes after EACH
dispatched action, so the two-step sequence makes the entropy-source route
visible to every listener in real mode. The salt is never an action payload,
never in a `cb:` line (not even its length), and Debug output of views,
inputs and actions shows secrets as `<redacted>`; the regenerate path keeps
using the salt from the input. System back: `backup-words` goes to Welcome
(as before), `dice` goes to Welcome when it was reached directly and to
`entropy-source` otherwise (`back_step` reads `ui.return_screen`); the marker
is cleared when the dice are used. The entropy-source route and
`DoorCreate` / `PickEntropySource` stay for Slint.

**Saved key.** `OnboardingView.saved_key_present` already existed (and the
action is `RestoreSavedKey`, `onboarding.restore-saved-key`). New fixture
`onboarding-saved-key` has it true.

**Key lost (2026-12-18).** `OnboardingView.key_lost: bool` plus
`key_lost_title`, `key_lost_body` and `key_lost_replace_warning` (the copy
from `graffito_shell::copy::KEYSTORE_KEY_LOST_*`, empty while `key_lost` is
false). Set when the boot unlock, the restore door or a private-key reveal
gets the keychain's key-lost answer (the saved blob is there, the phone's key
store no longer has its key; step 0 of
`plans/PLAN-graffito-android-keystore-hardening.md`). It is persistent: no
status update writes or clears it, and it ends only when `activate` succeeds
with `persist` (a create or import whose key was saved); a failed import, a
started create and a notebook / account / network switch leave it set. The
unlock and restore paths no longer write `ui.status` for it; a reveal still
puts the title in `ui.status` (Settings has no card). Clients show a
persistent card on Welcome while it is set, with "Restore from backup" (the
existing `DoorImport`) and "Create a new key", whose create action is sent
only after a confirmation showing `key_lost_replace_warning`. The shell
enforces that confirmation for every client: while `key_lost` is set, every
create action (`DoorCreate`, `DoorCreateDevice`, `DoorCreateDice`,
`DoorCreateWithSalt`, `EntropySourceAction::PickEntropySource`) is refused
(`cb: door-create refused key-lost`, nothing else changes) unless
`OnboardingAction::KeyLostAcknowledgeReplace` (`onboarding.key-lost-acknowledge-replace`,
Slint `key-lost-acknowledge-replace`) came first; clients send it, then the
create. The acknowledgement is State-only, ignored outside key-lost, and ends
with the key-lost state. Import is never guarded. A successful identity reset
also ends the state (the clear runs once `delete_secret` returns Ok; Android's
`delete_secret` discards its errors today).
Identifiers `onboarding.key-lost-card`, `onboarding.key-lost-restore`,
`onboarding.key-lost-create`, `onboarding.key-lost-confirm`,
`onboarding.key-lost-confirm-create`; fixture `onboarding-key-lost`.

Saved-wallet create guard (Sal, 2026-12-18), which widens the one above: a
create must be confirmed WHENEVER it would replace a saved wallet, not only
while key-lost (the key-lost flag lives in memory, so a relaunch forgot it).
`OnboardingView::create_replaces_saved` is true while a saved wallet was found
(the boot file probe or the restore door), while the boot check of the saved
wallet has not answered yet (the auto-unlock when opted in, the presence probe
otherwise; the window is covered without any extra keychain call), or while
`key_lost`. `OnboardingView::create_guard_pending` is true during that boot
check: a client holds a create tapped then until it clears, and confirms only
if `create_replaces_saved` is still set (else it just creates), so a phone with
no saved wallet never sees a needless confirmation. While it is set every create action
listed above is refused (`cb: door-create refused saved-wallet`, or
`... refused key-lost` while key-lost) unless
`OnboardingAction::CreateAcknowledgeReplace` (`onboarding.create-acknowledge-replace`,
Slint `create-acknowledge-replace`) came first; `KeyLostAcknowledgeReplace`
stays as an alias with the same handler. The same refusal covers the rest of
the create flow, which mints or stages a phrase: `BackupWordsAction::RegenerateWords`
and `DiceAction::DiceContinue` (the rolls are kept, so a confirmed retry
continues). An acknowledgement sent while the guard holds ONLY because the
boot check is pending (`create_guard_pending`, no wallet known yet) is ignored
(`cb: create acknowledge-replace ignored pending`): send it after the check
answers. An acknowledgement given before key-lost does not cover key-lost. It is dropped when the guard stops applying
(published-state settle), when an identity activates and on reset. The
confirmation shows `OnboardingView::create_replace_title` and
`create_replace_warning` (the key-lost wording while key-lost, else
`copy::SAVED_WALLET_REPLACE_WARNING`). Import is never guarded. Fixture
`onboarding-saved-key` carries the flag and copy.

**Quiz.** `QuizView.quiz_positions: Vec<i32>` (asked word numbers, 1-based,
ascending; set when the quiz opens, cleared on a pass) and
`quiz_wrong_positions: Vec<i32>` (after a failed `QuizSubmit`: which of them
were wrong, positions only, never words; a short answer marks the missing
positions; more entries than positions marks every asked position, so a
failure never reports an empty list). `quiz_prompt` is unchanged (flow hooks
parse it). Answer format (the `QuizAnswer` input and the `QuizSubmit`
payload): a client with one field per position joins the fields with a
single `\n`, empty fields kept, so field k is position k (an empty first
field marks only that position; a field holding two words marks its
position); the newline split is used only when, after dropping trailing empty fields,
it yields exactly the asked number of fields; any other answer (no newline,
"w1 w2 w3\n", "w1 w2\nw3", too many fields) is split on whitespace as
before. The `quiz` fixture now
has a prompt and positions `[3, 7, 11]`; new fixture `quiz-one-wrong`.

**Import key.** `ImportKeyView.import_ready: bool` and
`import_feedback_kind: ImportFeedbackKind` (`Empty`, `Valid(label)`,
`Invalid(message)`; labels: "{N}-word recovery phrase" with N 12, 18 or 24,
"Private key (xprv)", "Private key (WIF)", "Private key (hex)", "Account
public key (watch-only)"), next to the unchanged `import_feedback` text and
`import_feedback_ok`, and `import_notice: String` (additive: a one-line failure
that leaves the text in the field unchanged, such as "clipboard empty" or an
unreadable file; shown on the import screen, never in `ui.status`, and it
does not touch `import_ready` / `import_feedback_kind`; cleared on the next
edit, a successful paste or file read, and when the screen is left), and
`import_suggestion_words: SecretList` (additive, 2026-12-17: the autocomplete
words for the last typed token, one BIP-39 English word per element, at most
six, no separators; empty when there is nothing to suggest; native clients
render one chip per element. `import_suggestions` stays the Slint display
line `"… a · b"` built from the same words, and must not be split into
chips: its ellipsis and separators became chips that typed themselves into
the phrase on Android). A root key import lands on the notebook list; the
feedback no longer says the user will choose an account ("... OK — opens
your notebooks"). Fixtures `import-key-valid`, `import-key-invalid`.
**Import feedback, reworded (2026-12-13).** `ImportFeedbackKind::Incomplete(String)`
(new last variant) is returned for text made only of valid recovery-phrase
words (the last may be a prefix of a word) whose finished-word count is not
a phrase length yet: "N of 12 words" (N < 12), "N of 18 words" (12 <= N <
18, also a finished 12 followed by an unfinished word), "N of 24 words" (18
<= N < 24). It never contains or echoes a word, the unfinished last word is
not counted, `import_ready` is false, `import_feedback` carries the same
text, and clients show it in a neutral colour (Slint: `Pal.muted`). One token
that starts like a key (xprv, tprv, xpub, tpub, `tr(`, `[`) is a key in
progress, never a phrase. `Invalid(message)` stays for an unknown word,
a checksum failure at 12, 18 or 24 words, more than 24 words, and an
unrecognised key; its text is plain language, no "mnemonic", no "xprv",
and it names no word or position (the old text came from the BIP-39 parser
and included the position of an unknown word): a phrase gets "This isn't a
valid recovery phrase. Check each word for typos.", anything key-like "This
isn't a valid key." (one message for a wrong network, depth or length too).
One token is `Incomplete("1 of 12 words")` when it is a finished word of
at least 3 letters; a key or word still being typed (xprv/tprv/xpub/tpub
shorter than 111 characters, an unfinished `tr(` or `[` descriptor, hex
shorter than 64 characters, a WIF-like start, a letters-only start of a
word) is `Incomplete("Keep typing…")`, never a count of 0. Text over 4096
characters or with more than 24 words is `Invalid` before any per-word
lookup. The `Valid` label is unchanged, but the line Slint shows for a
phrase no longer says "mnemonic": "12-word recovery phrase · OK — opens your
notebooks" (an xprv still reads "xprv OK — opens your notebooks"; hex, WIF and
watch-only lines are unchanged). Fixtures: `import-key-invalid` now
shows a phrase with an unknown word, new `import-key-incomplete` ("legal
winner thank", "3 of 12 words"); 59 fixtures in all, 15 state variants
(both native `stateVariantFixtures` lists gained the name). Flow F02 only
imports valid material and asserts no feedback text, so it needed no change.
Flow F02 expected `account-picker` after an xprv import; it is `notebooks`
(spec fixed; hex and WIF land on `home`, phrase and xprv on `notebooks`).

**Account picker: cumulative list.** New `AccountPickerAction::ShowMoreAccounts`
(`account-picker.show-more-accounts`, Slint callback `show-more-accounts`),
view fields `accounts_can_load_more: bool` and `accounts_loading: bool`.
It appends the next 5 rows after the last loaded row (loaded rows never
move; account list, create-notebook and consolidate flavors alike). Step one
(ignored off the picker, while a load is pending, or with nothing more)
publishes `accounts_loading = true` and queues `ShowMoreAccountsFrom(n)`
(clients never send it; Slint callback `show-more-accounts-from`), `n` being
the row count of the request; step two derives, appends and clears the flag
(so a front end can show a spinner for a published step), but only while the
picker is still the screen with exactly `n` rows, never touching the route:
a double tap appends one page, and leaving first appends nothing and clears
`accounts_loading`. It is a no-op when `accounts_can_load_more` is false; the
list ends at BIP-32 index 2^31 - 1. Opening the switch picker loads rows
from account 0 through the page holding the active account. Log:
`cb: show-more-accounts`. The old `AccountsPage(delta)` still works
(DEPRECATED, kept for one contract release): it REPLACES the list with that
one page, and `accounts_can_load_more` is set for it; a following
`ShowMoreAccounts` appends after the last row shown. `account_page` is the
page of the last loaded row. Slint's screen is a scrolling list with a
"Show more accounts" row (no Prev / Next).

**Fixtures** (6, after `terms-accept`; 51 in all): `onboarding-saved-key`,
`quiz-one-wrong`, `import-key-valid`, `import-key-invalid`,
`account-picker-switch` (ten rows, more available), `account-picker-loading`.
The `account-picker` fixture has `accounts_can_load_more = true`. Native
tests that filter `fixtureNames()` for "routes" must also skip these six
(they are states of existing routes, like `terms-accept`).

**Identifiers** (new action ids come from the enums; the rest are in
`EXTRA_IDS`): `onboarding.door-create-device`, `onboarding.door-create-dice`,
`onboarding.door-create-with-salt`, `account-picker.show-more-accounts`;
`onboarding.more-options`, `onboarding.more-options-menu`,
`onboarding.create-12`, `onboarding.create-18`, `onboarding.create-dice`,
`onboarding.own-randomness`, `onboarding.randomness-field`,
`onboarding.saved-key-notice`, `backup-words.advanced-toggle`,
`backup-words.salt-field`, `account-picker.name-field`,
`import-key.feedback`, `quiz.word-field-1`, `quiz.word-field-2`,
`quiz.word-field-3`, `entropy-source.device-row`, `entropy-source.dice-row`.
Already generated and unchanged: `onboarding.restore-saved-key`,
`import-key.paste-import`, `import-key.import-scan`, `import-key.import-file`,
`import-key.import-confirm`, `quiz.quiz-submit`.

## Contract additions (read path, 2026-12-13)

All additive: `CONTRACT_VERSION` stays 1 (new fields at the END of their
structs, new variants at the END of their enums, new fixtures after the
existing ones). Slint keeps working and its renders do not change: the
Slint adapter ignores every new field (round-tripped items get defaults).
Every field is filled from the store record, never parsed from a display
string. "Unknown" is 0 or empty as stated; no value is invented.

**New types** (`items.rs`): `NoteStatus { Pending, Confirmed, Orphaned,
Dropped }` (`Dropped` = a pending note the mempool lost; the record's
`dropped` flag), `ActivityKind { NotePublished, NoteSent, NoteReceived,
Sweep, Consolidate }`, `NoteParty { label, address }` (label = saved
contact name or empty, address = full), `QrZoomTarget { ReceiveAddress,
PublicKeyRow(i32) }`, `SenderKind { Own, SelfOther, Contact, Address,
Unknown }` (who a sender is, so clients never string-match a label).

**Note list rows** (`NoteItem`, new fields after `locked`). Source: the
`NoteRecord` of the active notebook (`app-core/src/store.rs`).

| Field | Meaning | Unknown |
|---|---|---|
| `sender_key` | the exact key the sender filter uses (`SenderItem.key`; the argument of `ShowOnlySenders` / `ToggleSender`): the sender address of a received note, `"unknown"` when it has none, the notebook's own address for an own note | never empty |
| `sender_kind` | `Own`; `SelfOther` (this key's other notebook or account); `Contact` (saved contact); `Address` (any other known address); `Unknown` (no sender) | n/a |
| `sender_label` | the sender sheet's label (`State::sender_label`): `SelfOther` = "Self · <notebook>" or "Self · account N", `Contact` = the contact name | empty for `Own`, `Address`, `Unknown` ("You" and "Unknown sender" are the client's) |
| `sender_address` | the full address of the counterparty of a received note; the notebook's own address for an own note | empty when a received note has no sender (use `sender_key` for the filter) |
| `time_unix` | unix seconds. Confirmed: block time (`blocktime`, else the local compose time). Unconfirmed: local compose time (`created_at`, else `blocktime`) | 0. A received unconfirmed note has no time: the store keeps no first-seen time for scanned notes |
| `height` | block height | 0 (unconfirmed) |
| `status` | `NoteStatus` from the record's status and `dropped` flag, never from the height: a received unconfirmed note is `Pending` | n/a |
| `is_own`, `is_private_note`, `is_locked_note`, `is_directed` | record flags (`is_locked_note`: `locked` or `locked_multi` present). The two `*_note` names exist because Kotlin's `isPrivate` / `isLocked` accessors clash on the JVM with the existing `private` / `locked` fields | n/a |
| `body_preview` | the text on ONE line: whitespace runs (line breaks included) collapse to one space, cut at the first 280 characters (a character boundary, never inside a code point). The full text stays in `title` (what Slint renders) and in `NoteView.note_body` after the note is opened | empty when locked or not decryptable |

**Note detail** (`NoteView`, new fields after `note_unlock_busy`; the
combined `note_detail` string is unchanged; `note_txid` and `note_web_url`
already existed and are the txid and web link): `note_status`,
`note_is_own`, `note_is_private`, `note_is_locked`, `note_is_directed`,
`note_height` (0 unconfirmed), `note_time_unix` (same rule as the row),
`note_body` (the full text alone; empty when locked; filled after a
view-only self-note unlock), `note_sender: NoteParty`, `note_recipients:
Vec<NoteParty>` (every recipient of a directed note, own or received, in
output order; empty for a public or self note), `note_bumpable`,
`note_can_resend`.
Also `note_sender_kind: SenderKind` (twin of `note_sender`).

`note_bumpable` is exactly what Speed up accepts, from ONE predicate:
`app_core::compose::bump_refusal` is called by `bump_fee_build` (the
builder), by `ActBumpOpen` (it refuses before showing the dialog, with the
reason in `status`) and by the view. A keyed notebook note is bumpable only
when: own, pending, text cached, at most one recipient, no post-quantum
layer, NOT funded from the spending wallet / an external wallet / a mixed
set (`funded_by` unset: those inputs cannot be rebuilt from the notebook's
coins), fee and size known, and every recorded input still in the ledger.
A watch-only notebook (`watch_bump_open`) accepts any own pending note with
a txid while a node URL is configured (it fetches the tx from the node), so
a chain-recovered note is bumpable there.
`note_can_resend` is what `ActRetry` accepts for an own pending note: the
stored raw transaction (case a), or, failing that, a configured node to
fetch it from (case b, which also serves chain-recovered and watch-only
notes). Both are false for a received, confirmed or orphaned note. The
older `note_pending` (what Slint shows) is unchanged and narrower: pending
AND a stored raw transaction, so it is false for a chain-recovered note that
`note_can_resend` accepts via the node.
While the Note screen is open, these structured fields are re-derived
whenever the store's notes change (a scan page, a confirmation), so a note
does not stay pending or bumpable on screen. The text and passphrase are
cleared when the Note screen is left (route change away, notebook switch,
reset): `note_body`, `note_detail` (it carries a view-only unlocked
self-note's text) and `note_unlock_passphrase`; coming back to the Note
route re-opens the note by `ui.note_view_id`.

**Activity rows** (`ActivityItem`, new fields after `bumpable`; `kind` and
`status` strings are unchanged, so the typed twins have new names):
`activity_kind: ActivityKind`, `status_kind: NoteStatus`, `time_unix`
(notes: as above; sweeps and consolidates: `created_at`, 0 when absent),
`notebook_label` (same text as `notebook`), `fee_sats` (the record's fee,
0 when unknown: a chain-recovered note has none), `amount_sats` = what THIS notebook's own coins paid, as a negative number,
fee included (never positive); 0 when unknown or when the notebook paid
nothing. A client must treat 0 as "unknown or not paid from this notebook",
not as "free". Known only for:

- own note funded by the notebook alone (`funded_by` unset), not directed:
  `-fee`;
- the same, directed: `-(fee + gift_amount)`;
- sweep to another address: `-(value + fee)`;
- consolidate (destination "self"): `-fee`.

0 for: a received note (the dust it delivers is not stored); a note paid by
the spending wallet (`funded_by = spending`) or an external wallet
(`wallet:...`), since the notebook paid nothing; a "mixed" note (the record
keeps the notebook's inputs but not their values or the split, so the share
is unknown); an own note whose change goes elsewhere (`change_to`); a
chain-recovered own note (no fee, or a directed one without a gift).
`fee_sats` is 0 for a received note (the record has no fee).

**Sender filter.** `HomeAction::ShowOnlySenders(Vec<String>)` (id
`home.show-only-senders`, native-only): the keys are `SenderItem.key`s (=
`NoteItem.sender_key`). It rewrites the exclusion list, saves the store ONCE
and publishes once (`cb: show-only-senders n=<keys> hidden=<n>`).
- An EMPTY list, or one with only keys the sheet does not list (and not the
  notebook's own), ends only-mode and shows everyone: the mode is never on
  without a sender to allow.
- The notebook's own key (its own address) is always part of the selection:
  only-mode never hides the user's own notes, a note published after the
  filter was set appears, and `enforce_only_senders` never excludes (or
  persists an exclusion of) that key, lifting one if found. Hence the allowed
  list is never empty while the mode is on.
- Sibling "Self" keys (this key's other notebooks or accounts) are ordinary
  senders: hidden unless chosen.
- `HomeView.filter_only_mode` is true while the mode is on for the notebook.
  A sender first seen later is excluded instead of showing by default; when
  that changes the exclusion list, `ui.senders` and `hidden_senders_label` are
  rebuilt in the same pass, so the sheet is never stale. The
  rule runs inside `update_home_notes`, which every notes repaint passes
  (home refresh and streaming scan pages alike).
- ANY `ToggleSender` while the mode is on ENDS it: the exclusion list stays
  as it is, `filter_only_mode` turns false, later new senders show.
- The mode is held in memory per notebook for the session and cleared on
  reset, key change, archiving the notebook, and when a notebook is gone.
  The store format was NOT changed, so after a restart the senders hidden by
  an only-filter stay hidden, a brand-new one shows, and `filter_only_mode`
  reads false.

**Publish signal.** `HomeView.published_seq: u64`: per app instance, starts
at 0 on every launch (never persisted); clients compare with the last value
THEY showed. +1 each time a note publish is accepted: the three compose
broadcast results (notebook, spending, mixed), a watch-only note broadcast,
and the first rebroadcast (`ActRetry`) or speed-up that the network accepts
for a note that was recorded but whose first broadcast failed in this
session. Never changed by a failed broadcast, a rebroadcast or bump of an
already-accepted note, or a repaint. Known gap: the record does not say
"never accepted", so a note whose first broadcast failed in an EARLIER run
of the app is not signalled when it is later accepted. Slint's toast is
unchanged.

**Renamed notes.** A speed-up renames the note record (the id is the txid).
Everything keyed by the old id follows: `ui.note_view_id` (so the Note screen
re-opens the NEW pending record when the confirm screen returns to it; the
confirm screen returns to the screen the speed-up started on, the Note
screen when it started there) and the "recorded but never accepted" mark
behind `published_seq` (a bump whose own broadcast fails keeps it, so a later
accepted rebroadcast still signals once).

**Activity `bumpable` (a Slint behaviour change).** The Activity row's
`bumpable` for a note comes from the same predicate as `note_bumpable`
(it was always true). Slint therefore hides Speed up on a note that
Speed up would refuse (funded from another wallet, multi-recipient,
post-quantum, inputs missing) instead of showing the button and then an error.
The Slint Activity render is unaffected (compared byte for byte).

**QR zoom.** `UiAction::OpenQrZoom(QrZoomTarget)` (id `ui.open-qr-zoom`,
native-only) sets `UiView.qr_zoom_title` ("Receive address" or the row
label), `qr_zoom_value` (the text the QR encodes) and `qr_zoom_qr` (its
modules) together with `qr_zoom_open`. `ReceiveAddress` works only where a
notebook is open (Home, Note); `PublicKeyRow` only on the public keys
screen; an unknown row index does nothing. Any route change closes the zoom,
and the three fields are cleared whenever it is closed (so they are empty
unless `qr_zoom_open`). Closing is unchanged (`ViewInput::QrZoomOpen(false)`
or back). Slint opens its zoom itself and
leaves the three fields empty.

**Public keys.** `UiAction::SetPublicKeyRowExpanded(index, expanded)` (id
`ui.set-public-key-row-expanded`, native-only) writes
`reveal_public_rows[index].expanded`; out of range does nothing. (An action,
not a `ViewInput`: the input macro addresses one field, not a list row.)

**Fixtures** (7, after `account-picker-loading`; 58 in all, 59 with `import-key-incomplete`):
`note-own-pending`, `note-sent-two-recipients` (own, confirmed, directed,
two recipients), `note-received-unconfirmed`, `note-locked`,
`note-orphaned`, `home-only-filter`, `home-filtered-empty`. The existing
`home`, `note` and `activity` fixtures fill the new fields with consistent
sample data (every sample time is an offset from a fixed instant). Each new note,
activity and home-row fixture is checked by a test that builds the matching
store records and runs the real handlers (`read_path_tests`), so a fixture
shows only states the shell can produce (e.g. an externally funded row has
amount 0, `note-sent-two-recipients` carries the two-entry reply set, and
`home-only-filter` keeps the own key shown). Native
tests that filter `fixtureNames()` for "routes" must skip these seven too
(`stateVariantFixtures` in both native test suites).

**Identifiers.** New by action: `home.show-only-senders`,
`ui.open-qr-zoom`, `ui.set-public-key-row-expanded`. New in `EXTRA_IDS`:
`home.receive`, `home.receive-sheet`, `home.from-chip`, `home.sender-sheet`,
`home.sender-sheet.done`, `home.sender-row.<key>` (rows are keyed by
`SenderItem.key`, like funding wallets), `home.show-all-senders`,
`home.published-notice`, `notebooks.archived-toggle`, `notebooks.row-menu`,
`note.overflow`, `note.share`, `note.share-confirm`, `note.copy-txid`,
`note.speed-up`, `note.send-again`, `activity.row-menu`, `public-keys.share`,
`public-keys.copy`, `ui.sheet-close`. None of the twenty existed (the
closest, `home.compose-open`, `notebooks.nb-archive` and `activity.row.<n>`,
are different elements).

**Future: note search.** Not in this contract. A search field would be a
`ViewInput` (query text) plus a filtered `ui.notes`, built in
`update_home_notes` over the decrypted texts the store already holds, with
its own count field; it needs no store change.

## Contract additions (scanner, 2026-12-15)

All additive: `CONTRACT_VERSION` stays 1. Slint keeps working: it never
dispatches the `*Scan` actions (its per-purpose scan threads are unchanged)
and ignores the two new `ModalsView` fields.

**Types.** `ScanPurpose { ImportKey, Contact, Change, Funding, SignedPsbt }`
(`graffito_shell::scan`), `ScanStep { Continue(progress), Done, Failed(reason) }`
and the `ScanSession` object (`graffito-ffi`). `ModalsView::scan_purpose:
Option<ScanPurpose>` (None while no scan is open) and `ModalsView::scan_secure:
bool` (true only for `ImportKey`: hide the screen from screenshots while it is
open). Both are shell-written.

**Actions.** `ChangeAction::ChangeScan`, `FundingWalletScreenAction::FundingScan`,
`ContactsAction::ContactScan` and `ImportSignedPsbtAction::PsbtImportScan` are
now real in the native driver: they set `ui.scanning`, `modals.scan_hint` (the
Slint app's strings), `modals.scan_progress = 0`, `modals.scan_purpose`, and
start a new scan generation. `ImportKeyAction::ImportScan` does the same for
`ScanPurpose::ImportKey` (added 2026-12-15, the key-scan unit; see the table).
`UiAction::CancelScan` (and back) closes the overlay and cancels the
session.

**Session.** `GraffitoApp::scan_session() -> ScanSession` reads the open
purpose; create it when the scanner screen appears. `ScanSession::push_frame(
luma, width, height, row_stride) -> ScanStep` is called from the camera
analysis thread with the Y plane (`row_stride >= width`). It decodes with
`rqrr`, routes the text through the shell, and on completion posts the result
onto the shell thread through the same queue the shell's worker threads use.
The decoded text never crosses back to the native layer. `Failed` reasons:
`cancelled` (cancel, back, or a newer scan started), `no scan open`,
`stopped`, `bad frame size`, `bad frame buffer`.
After `Done` or `Failed` the native side stops the camera. A frame with no QR
is `Continue` (no dispatch).

| Purpose | Routing after decode |
|---|---|
| Contact | `normalize_addr` -> `ui.contact_input` -> `ContactsAction::PickContact` |
| Change | `normalize_addr` -> `ui.change_address`, `ui.change_expanded` -> `UiAction::ComposeChanged` |
| Funding | `ur:` parts fed to the account UR decoder (progress reported); complete -> `UiAction::FundingImportUr(parts joined by a space)`; a non-UR text -> `extract_descriptor` -> `funding_descriptor` -> `FundingWalletScreenAction::FundingChanged` |
| SignedPsbt | `ur:` parts fed to the `crypto-psbt` decoder (progress reported); complete -> `UiAction::PsbtLoaded(hex)`; a non-UR text is passed through as is |
| ImportKey | `app_core::seedqr::decode` (standard digits or compact entropy bytes) -> the mnemonic, else the payload as UTF-8, trimmed -> a `Secret` -> `import_key.import_text` and `ImportKeyAction::ImportChanged(Secret)`, cleared `import_key.import_notice` (the paste path). An empty payload or bytes that are neither a SeedQR nor UTF-8 -> nothing written to the field, `import_key.import_notice = "scan: that QR code holds no key"`, scanner closed |

Progress also lands in `modals.scan_progress`. Log: `cb: scan done
purpose=<contact|change|funding|signed-psbt|import-key>`, never the text and
never a length, for any purpose (a key's length would tell the kind of key
and the word count, and the purpose logged is the view's snapshot, so a key
QR routed under a stale public purpose must not print one either).

**Key scans.** The import field is the shell's `import_key.import_text`, which
Kotlin/Swift already show in the import `TextField` for typed, pasted and
file-read keys; a scanned key arrives there the same way and nowhere else. The
scanner is `scan_secure` (capture-proof) while open, and the import screen is a
capture-proof route. Wiped: the frame's luma copy on both sides (Kotlin
`bytes.fill(0)` after `push_frame`; Rust zeroizes the frame and every decoded
payload of every scan, including a grid whose decode failed part-way, since rqrr
writes content as it decodes), the intermediate phrase in
`seedqr::decode_standard`, and the `Secret` itself on drop. Not wiped: rqrr's
internal image buffers and its decode-stage codeword/data buffers (they hold
the payload), the uniffi `RustBuffer` the frame crosses in, the
`bip39::Mnemonic` word indices (bip39's `zeroize` feature is off
workspace-wide), the plain `String`s `on_import_changed` makes of the field text
(`dispatch.rs` copies the `Secret`'s text into one, and the handler trims it
into another), the same as
for a paste, the toolkit's copy of the field text (as for typed keys), and,
in one race, a transient outcome: `scan_session` pairs the view's snapshot of
the purpose with the live scan generation, so a key QR scanned while that
snapshot is still a stale public purpose is routed as public and builds a
plain `String` outcome (an address, a descriptor, a PSBT text), which
`deliver` then drops unwiped because the purpose no longer matches.

A key scan reads a SeedQR the way both front ends do
(`graffito_shell::scan::key_scan_mnemonic`): standard digits, or compact
entropy bytes, except that a 16/24/32-byte payload that is all ASCII text
(printable 0x20..=0x7E, plus tab, LF and CR, so a trailing newline from
`echo … | qrencode` still counts) is never compact. A genuine 12-word compact
SeedQR is all such bytes with probability (98/256)^16, about 2.1e-7; that user
can type the words. Non-ASCII UTF-8 text of compact length is not covered. It is the QR's text and goes through paste
validation, so a hex id, a UUID, base64 or a Wi-Fi password is refused instead
of becoming a recovery phrase of entropy someone else chose. In fixture mode the result is recorded as
`ImportChanged(Secret)` in `dispatched()`; a refusal records nothing and sets
the notice.

**Test hook.** `GraffitoApp::inject_scan(text) -> ScanStep` runs the same
post-decode routing for the open scan. It works in fixture mode (the resulting
action is recorded in `dispatched()` and the overlay closes) and in real mode
only when the library was built with `test-hooks` (like `storage_probe`; the
call is always exported, and answers `Failed("test hook disabled")` elsewhere).

**Fixtures.** `scanner-contact`, `scanner-change`, `scanner-funding`,
`scanner-psbt-progress` (progress 0.5), `change-custom` (Change with the custom-address field open), and `scanner-import-key` (the key scan over an empty import screen); 83 in all. `modal-scanning` now also
carries `scan_purpose = Contact`. Bindings, golden dump and snapshots
regenerated.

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
- 2026-12-12: additive (version stays 1): real mode. `GraffitoApp::new_real`, `AppConfig`, `FileFilter`, `PlatformHost` (foreign trait), `GraffitoError::{AlreadyRunning, NotFixtureMode}`; `Host::set_secure_screen` (default no-op) in the shell; bindings and golden dump regenerated.
- 2026-12-12: additive (version stays 1): real mode, review round: `ViewInput` + `set_input`/`inputs`/`clear_inputs`, `shutdown`/`is_alive`, `ViewSection::Failed`, `GraffitoError::UnknownNetwork`, content-based file methods on `PlatformHost` (`pick_file`/`save_file` changed from paths before any app used them; `pick_secret_file`, `save_secret_file`, `PickedContent`, `PickedSecret` added).
- 2026-12-12: additive (version stays 1): fixture `terms-accept` (the first-run Terms gate; 45 fixtures, listed after the modals), `ShellTab { Notes, Wallet, Settings }` and `UiAction::SelectTab(ShellTab)` (id `ui.select-tab`; runs the notebook-list, coins and settings open handlers, so it adds no `cb:` line of its own), `UiAction::OpenResetConfirm` (`ui.open-reset-confirm`) and `UiAction::OpenPqExportPrivateConfirm` (`ui.open-pq-export-private-confirm`), native-only (no Slint callback behind them: Slint assigns `show-reset-confirm` / `pq-show-export-private-confirm` directly), `UiAction::OpenDiceClearConfirm` (`ui.open-dice-clear-confirm`) and `UiAction::OpenPqBackupConfirm` (`ui.open-pq-backup-confirm`) likewise, three flow steps de-`todo`d; Swift and Kotlin bindings, `ids.txt`, flow JSON, fixture snapshot and the golden dump regenerated.
- 2026-12-12 (review fixes, version stays 1): `back_step` closes the quantum backup / export-private dialogs before the screen rules; `DiceClear` closes its confirmation; `SelectTab` has its own handlers (leave-screen cleanup, Wallet as a back-to-notebooks tab root, Settings with `return_screen = Notebooks`); `on_set_node_preset` records `node_index`; F11 opens the backup dialog (validator now checks modal-only controls); `State::stub` is hermetic (`force_memory_keychain`).
- 2026-12-12: additive (version stays 1), review round 2: no wire change. Shutdown skips queued work, `NavBack` dropped during a host call, toast auto-close, clipboard text is `Zeroizing`, word columns clamped, presence hook ownership.
- 2026-12-12: additive (version stays 1), review round 3: no wire change. Real-mode `subscribe` replays current state; `SyncBusyToast` works in real mode.
- 2026-12-12: additive (version stays 1), review round 4: no wire change. Inputs lose to unseen shell writes (re-read on `changed`); quiet after shutdown; NavBack decided on the actor.
- 2026-12-12: additive (version stays 1), onboarding mockup: `OnboardingAction::{DoorCreateDevice, DoorCreateDice, DoorCreateWithSalt}`, `AccountPickerAction::ShowMoreAccounts`, `QuizView::{quiz_positions, quiz_wrong_positions}`, `ImportKeyView::{import_ready, import_feedback_kind}` and `ImportFeedbackKind`, `AccountPickerView::{accounts_can_load_more, accounts_loading}`, six fixtures (51 in all), twenty-one identifiers, F02 expectation fixed; `AccountsPage` deprecated but working. Bindings and golden dump regenerated. See "Contract additions (onboarding mockup)".
- 2026-12-12: additive (version stays 1), input sequence: `GraffitoApp::set_input` returns `u64` (the input's sequence number), new `GraffitoApp::inputs_applied() -> u64`; the shell driver's `OnChange` carries the count. Rule for clients in Contract 5 ("Input sequence"). Bindings and golden dump regenerated.
- 2026-12-12: additive (version stays 1), review fixes: `AccountPickerAction::ShowMoreAccountsFrom(i32)` (internal second step of `ShowMoreAccounts`, clients never send it), quiz answer format (newline-joined fields), `entropy_salt` cleared on a quiz pass, Back to Welcome or another door, `ImportKeyView::import_notice`. Bindings and golden dump regenerated.
- 2026-12-13: additive (version stays 1), read path: `NoteItem`, `NoteView` and `ActivityItem` structured fields, `NoteStatus`, `ActivityKind`, `NoteParty`, `QrZoomTarget`, `HomeAction::ShowOnlySenders`, `HomeView::{filter_only_mode, published_seq}`, `UiAction::{OpenQrZoom, SetPublicKeyRowExpanded}`, `UiView::{qr_zoom_title, qr_zoom_value, qr_zoom_qr}`, review round: `SenderKind`, `NoteItem::{sender_key, sender_kind}`, `NoteView::note_sender_kind`, one shared bump predicate, seven fixtures (58 in all; 59 since `import-key-incomplete`), twenty-three identifiers. Bindings and golden dump regenerated. See "Contract additions (read path)".
- 2026-12-13: no wire change, ordering: the driver records unseen-shell-write marks before it stores and announces the views, and a read acks only a snapshot that holds the written value (Contract 5, "Ordering"). A client that reads inside `changed` needs no extra re-read.
- 2026-12-13: additive (version stays 1), import feedback: `ImportFeedbackKind::Incomplete(String)` at the end of the enum, plain-language `Invalid` messages, fixture `import-key-incomplete` (59 in all). See the onboarding additions.
- 2026-12-13: no wire change, round 3: a speed-up carries the open note id and the unaccepted mark across the rename; only-mode with unknown keys is show-all; boot creates no unseen-write marks; import line `Keep typing…` and no "mnemonic" in the valid line; Slint Activity hides Speed up on notes it would refuse (Slint behaviour change).
- 2026-12-14: additive (version stays 1), plain-language status copy: `SettingsView::node_health_caveat` (default empty; a note about a working node connection, shown as its own line under `node_health_text`; `UiView::node_health_warn` stays true when the caveat is a real warning or the check failed), and new wording for the node-health, dust-gift and invalid-address strings (`graffito_shell::copy`). Health status now reads "Connected · block 4,603" / "Connected · Electrum server 0.10.9 · block 4,603". Bindings, golden dump and fixture snapshots regenerated.
- 2026-12-14: additive (version stays 1), structured confirm and compose facts so the native apps stop guessing from display strings: `ConfirmView::{confirm_private, confirm_directed, confirm_network, confirm_recipient_name, confirm_total_sats}` (private and directed come from the signed bytes; `confirm_total_sats` is every input minus the outputs that return to the user, i.e. fee plus gifts and any payment to others, empty when an input amount is unknown), `PsbtRow::address_full` (the untruncated address; empty for outpoint-only input rows and the OP_RETURN row), `ComposeView::{cost_total_with_gift, gift_recipient_count}` (`ui.cost_total` keeps meaning fee plus folded dust). Defaults are empty/false/0; fixtures `confirm*`/`compose*` carry consistent values; Swift, Kotlin and the golden interface dump regenerated together.
- 2026-12-14: additive (version stays 1), Review shows a private note's typed text: `ConfirmView::confirm_note_plaintext: Secret` (the text of a PRIVATE note this session's compose sealed into the tx under review, bound to that compose payload and checked against the decoded bytes; empty for public notes, non-note txs, externally-signed PSBTs, rebroadcasts and bumps; cleared on cancel, on Publish and on leaving Review; render under "Your note (encrypted on-chain)", never copy it) and `ConfirmView::confirm_readers` (one line on who can read the note, from the signed header flags; an ML-KEM directed note says the sender cannot decrypt it from the chain); `TxSummary::{note_flags, note_multi_count}` in app-core; fixture `confirm-private` (68 in all), the `confirm` fixture carries the public readers line; Swift, Kotlin, Slint globals and the golden interface dump regenerated together.
- 2026-12-14: additive (version stays 1), node fee refusal: `UiView::status_fee_too_low` (default false; derived from `ui.status`, true exactly while the status carries the node's fee-too-low refusal, so it clears when the status is cleared or replaced) and `ComposeAction::ChangeFee` (from Review it cancels the confirm exactly as `ConfirmCancel` does and then opens the fee card like `CardRow("fee")`; from Compose it just opens the fee card; id `compose.change-fee`, added to `ids.txt`). Wording: the fee refusal reads "Your node turned this note down because the fee is too low. Go back and choose a higher fee.", the gift minimum "A gift must be at least 330 sats. Enter 330 or more.", and the compose quantum pill/row copy says "Quantum off" / "Quantum protection 768+1024" / "No quantum key · X of Y" instead of "PQ …". Bindings, golden dump and fixture snapshots regenerated.
- 2026-12-15: additive (version stays 1), actions for the two Compose dead ends: `ComposeView::shortfall_sats` (thousands-separated sats the selection lacks for this note, "" when funds suffice or no sats comparison exists, e.g. external-only), `ComposeView::oversize_offer_bump` (true while the draft is oversize AND a larger chunk size would fit; mirrors `ModalsView::oversize_offer_bump`, the action is the existing `ModalsAction::OversizeBump`), `ComposeView::oversize_over_chars` (characters to cut at the current chunk size, counted in characters not bytes; "" when not oversize) and `ComposeAction::AddFunds` (from Compose or Pay from, opens the receive-address QR zoom for the active notebook over the current screen; back closes it onto the same screen; id `compose.add-funds`, added to `ids.txt`). Bindings, golden dump and fixture snapshots regenerated.
- 2026-12-15: fixtures only (no contract change), Wave 5 unit A: `coins-spending` (Coins on the spending-wallet segment with three coins), `sweep-ready` and `consolidate-ready` (the sweep / consolidate form as `set_sweep_dest` / `open_notebook_consolidate` leave it: tier, rate, cost line, four coins, locktime panel); fixture count 69 -> 72 in Kotlin and Swift contract tests and both FlowSpec name lists. Snapshots added.
- 2026-12-15: additive (version stays 1), Wave 5B external wallets and the PSBT hand-off: `ExportPsbtView::psbt_base64` (the unsigned PSBT as base64, the text Copy puts on the clipboard; empty when none is built, cleared when the PSBT is discarded), five fixtures (`funding-wallets-empty`, `funding-wallet-blank`, `funding-wallet-invalid`, `export-psbt-multiframe`, `import-signed-psbt-error`; 74 in all), one identifier (`import-signed-psbt.field`). The signed-PSBT paste path is the existing `UiAction::PsbtLoaded(text)`. Bindings, golden dump and fixture snapshots regenerated.
- 2026-12-15: additive (version stays 1), native QR scanner: `ScanPurpose`, `ScanStep`, `ScanSession` (`push_frame`), `GraffitoApp::{scan_session, inject_scan}`, `ModalsView::{scan_purpose, scan_secure}`, the four `*Scan` actions made real, five fixtures (82 in all). See "Contract additions (scanner)".
- 2026-12-15: additive (version stays 1), key scan: `ImportKeyAction::ImportScan` opens the `ImportKey` scan; the result lands in the import field as a `Secret`, like a paste. One fixture, `scanner-import-key` (83 in all). See "Contract additions (scanner)".
- 2026-12-17: additive (version stays 1), async external-wallet scan: `FundingWalletScreenView::funding_busy` (default false; true while the first scan of a saved wallet runs off the shell thread, so Save is disabled; cleared on result or when the Add screen is reopened). No fixture change. Bindings, golden dump and snapshots regenerated.
- 2026-12-17: additive (version stays 1), no more shell-thread network waits: `FundingWalletRow::busy` (default false; true while a Pay-from header-tap scan or an External wallets "Refresh balance" scan of that wallet runs off the shell thread, so its header and refresh item are disabled). The watch-mode bump fetch reuses the Activity row's existing `busy`. No fixture-count change. Bindings, golden dump and snapshots regenerated.
- 2026-12-17: additive (version stays 1), async fee rates: `UiView::fees_pending` (default false; true while the fee rates are unknown — fetch running or failed — and the open screen's rate is not a custom one, so Sign / Combine are disabled; recomputed on every publish). No fixture change. Bindings, golden dump and snapshots regenerated.
- 2026-12-18: semantics only (no field change, version stays 1): `UiView::fees_pending` is now true only while the fee fetch is still RUNNING; after a FAILED fetch it is false so Sign / Combine stay tappable and the tap shows the plain status and retries (the money gate itself stays closed). A node that answers with no estimate yields known rates at the minimum relay rate, never a gate.
- 2026-12-17: additive (version stays 1), import autocomplete as data: `ImportKeyView::import_suggestion_words: SecretList` (the BIP-39 words for the last typed token, at most six, secret-typed like `import_suggestions`; Android renders one chip per element instead of splitting the Slint display line, whose "…" and "·" showed as chips and typed themselves into the phrase), one identifier (`import-key.suggestion.<n>`). No fixture change. Bindings and golden dump regenerated.
- 2026-12-18: additive (version stays 1), capture protection becomes an opt-in setting (Sal, 2026-12-18): `SettingsView::block_screenshots` (default false; native-only, shell-written, persisted as `config.json` `"block_screenshots"`, a config without the key reads as off) and `SettingsAction::SetBlockScreenshots(bool)` at the end of the enum (native-only, logs `cb: block-screenshots on|off`). While it is off a native front end flags no window and asks nothing of `set_secure_screen`; while on, the same screens and dialogs as before are capture-proof. Identifier `settings.set-block-screenshots`. No fixture-count change. Bindings, golden dump and snapshots regenerated.
- 2026-12-18: additive (version stays 1), build-type default for "Block screenshots" (Sal, 2026-12-18): `AppConfig::block_screenshots_default` (UniFFI default false; the native Android app passes true in a release build and false in a debuggable build) becomes the value of `SettingsView::block_screenshots` when `config.json` holds no saved choice. A saved true/false always wins. Apple and Slint keep false. No fixture change. Bindings and golden dump regenerated.
- 2026-12-18: additive (version stays 1), persistent key-lost state: `OnboardingView::{key_lost, key_lost_title, key_lost_body, key_lost_replace_warning}` (defaults false / empty; set on a key-lost unlock, restore or reveal, cleared only by a saved create or import, never by a status update), five identifiers (`onboarding.key-lost-*`), fixture `onboarding-key-lost` (83 in all). Copy: `copy::KEYSTORE_KEY_LOST_{TITLE,BODY,REPLACE_WARNING}` replace `KEYSTORE_KEY_LOST`. Bindings, golden dump, `ids.txt` and fixture snapshots regenerated. See "Key lost" under the onboarding additions.
- 2026-12-18: additive (version stays 1), key-lost create guard: `OnboardingAction::KeyLostAcknowledgeReplace` at the end of the enum (id `onboarding.key-lost-acknowledge-replace`, Slint callback `key-lost-acknowledge-replace`); while `OnboardingView::key_lost` is set the shell refuses every create action without it (`cb: door-create refused key-lost`); a successful reset ends the key-lost state. Copy: the key-lost body now ends "Nothing has been deleted. Restoring or creating a key replaces the saved key." Bindings, golden dump, `ids.txt` and fixture snapshots regenerated.
- 2026-12-18: additive (version stays 1), saved-wallet create guard: `OnboardingView::{create_replaces_saved, create_replace_title, create_replace_warning, create_guard_pending}` at the end of the struct (defaults false / empty; recomputed by the shell before every publish) and `OnboardingAction::CreateAcknowledgeReplace` at the end of the enum (id `onboarding.create-acknowledge-replace`, Slint callback `create-acknowledge-replace`); `KeyLostAcknowledgeReplace` is kept as an alias. While `create_replaces_saved` the shell refuses every create action without the acknowledgement (`cb: door-create refused saved-wallet`). Copy: `SAVED_WALLET_REPLACE_TITLE` "Replace the saved key?", `SAVED_WALLET_REPLACE_WARNING`. Bindings, golden dump, `ids.txt` and fixture snapshots regenerated.
- 2026-12-18: behaviour only (no type change), saved-wallet create guard round 2: `RegenerateWords` and `DiceContinue` are refused like the create doors while `create_replaces_saved` holds without an acknowledgement; `CreateAcknowledgeReplace` is ignored while only the pending boot check holds (`create_guard_pending`).
- 2026-12-18: additive (version stays 1), fixture for the Slint replace-wallet dialog: `Modal::OnboardingReplaceConfirm` at the end of the enum and of `Modal::ALL` (fixture `modal-onboarding-replace-confirm`, listed after `modal-splash`; 91 fixtures) and `OnboardingView::pending_create_words: i32` at the end of the struct (default 0; mirrors Slint's `Onboarding.pending-create-words`, the create door waiting for the confirmation; the shell sets it only in the fixture, which opens Onboarding with a saved key and 24 words pending). `open_modals` reports the modal while it is above 0; the native apps keep their own dialog state and may ignore it.

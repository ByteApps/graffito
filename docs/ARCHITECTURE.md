# Architecture

How the pieces fit, enough to find your way. For depth, read `docs/plans/native-ui-migration.md` (design and rationale) and `docs/plans/native-ui-contracts.md` (the frozen bridge and its change log). Setup is in `DEVELOPMENT.md`, tests in `docs/TESTING.md`.

## Crates and layers

From the bottom up:

| Path | Role |
| --- | --- |
| `notes-core/` | The note protocol: envelope, encryption, transaction building, chain scanning. Shared by every front end, so notes are byte-identical everywhere. |
| `graffito-core/` | Shared UI-free policy that every front end renders the same way (for example the `seclabel` security copy). |
| `app-core/` | Wallet, chain and compose logic: identity and key handling, derivation, spending, funding, PSBTs, the store, the network queue, and the chain backends (`app-core/src/chain/`). No UI. |
| `graffito-platform/` | What only the OS can do: keychain, data protection, presence checks (`src/keychain/`, `data_protection.rs`, `presence.rs`). |
| `graffito-shell/` | The UI-free app state machine. It holds `State`, the per-screen view structs (`Views`), routes, modals, actions, and the fixtures. No UI toolkit. With the `app` feature it drives `app-core` and `graffito-platform`. |
| `graffito-flows/` | Flow specs (F01 to F14) as data, plus the driver and runner that play them against the shell. |
| `graffito-ffi/` | The UniFFI bridge. One app object, one `dispatch(Action)`, one change callback, one snapshot getter per view. This is the contract the native UIs build against. |
| `src/`, `ui/` | The Slint app (Mac, iOS, Android). Its screens live under `ui/screens/`, its handlers call into the shell. |
| `android/native/` | The native Android app, Jetpack Compose. |
| `apple/` | The native Apple app, SwiftUI for iOS, iPadOS and macOS (`apple/Graffito`, `apple/GraffitoKit`). |
| `docs/companion/` | The companion web page: scanning, broadcasting through sync bundles, a read-only viewer and a single-note page. It is also the GitHub Pages tree, so editing it is publishing. |

The rule that keeps this workable: logic goes in the shell or below, never in a UI. A UI draws views and sends actions.

## How a tap flows

1. The native UI sends an `Action` over the FFI (`dispatch`).
2. The shell handles it against `State`. Anything slow runs off the shell thread, and the result comes back as a later update.
3. The shell publishes new view snapshots and calls the change callback.
4. The UI re-reads the sections that changed and redraws.

Two modes sit behind the same getters:

- **Fixtures mode.** The app object serves canned views by name (`fixture_names()`), one per screen and modal state. Screenshots, design review and most UI tests use it.
- **Real mode.** `GraffitoApp::new_real(config, host)` runs the real state machine with the OS pieces supplied through a `PlatformHost`. Flow tests and the emulator walk-throughs use it.

### The input sequence rule

Text typed by the user does not travel as an action. The UI writes it with `set_input(input)`, which returns a sequence number. The shell numbers inputs in the order it applies them, and every published snapshot carries the count it has processed (`inputs_applied()`). That count is how a UI tells a snapshot published before its last keystroke from a genuine rewrite by the shell. A UI keeps its own copy of what it sent, and it reads a section inside the change callback so the shell's own writes (a cleared field, a paste) are acknowledged. The full rule, with the ordering details, is under "Contract 5: real mode" in `docs/plans/native-ui-contracts.md`. The test is `graffito-shell/tests/input_sequence.rs`.

Secrets cross as `Secret` types, never plain strings, and each platform wraps them in a redacting type. See "Secrets across the bridge" in the contracts doc.

## Contracts, fixtures, snapshots, flows

| What | Where |
| --- | --- |
| Contract text, rules, change log | `docs/plans/native-ui-contracts.md` |
| One log entry per contract change | `docs/plans/native-ui-contracts.d/` |
| Contract version | `CONTRACT_VERSION` in `graffito-shell/src/lib.rs` |
| Dump of the bridge (`interface.txt`) | `graffito-ffi/contract/interface.txt` |
| Accessibility ids, generated from the shell | `graffito-shell/src/ids.rs`, snapshot `graffito-shell/tests/snapshots/ids.txt` |
| Fixtures (one per screen and modal state) | `graffito-shell/src/fixture.rs` |
| Fixture snapshots | `graffito-shell/tests/snapshots/fixture/` |
| Flow specs (F01 to F14), generated JSON | `graffito-shell/flows/` |
| Flow source of truth, driver, runner | `graffito-flows/src/` |
| Generated Swift and Kotlin bindings | made by `scripts/build-bridge.sh`; `--check` proves they are current |

Contract changes are additive only while screen work is running, and each is its own PR. `docs/REVIEW.md` has the rules a change must pass.

## Chain backends

The app reads and broadcasts through one `Transport` seam in `app-core/src/chain/`, and the URL picks the backend. **Esplora** is the default HTTP API. **Bitcoin Core RPC** talks to the user's own node: it takes Esplora-shaped paths and answers from JSON-RPC, using a ranged watch-only descriptor wallet for address history, so the scan and compose code does not change. A notebook is registered there before every scan (`ChainClient::register_notebooks`): one import for all new ones, and an error unless the node has finished its search. **Electrum** speaks the Electrum protocol over TCP to a personal server, with no credentials. All HTTP goes through one transport with a request pacer and 429 backoff, and operations queue through `app-core/src/netq.rs`.

## Randomness

Our keys, nonces, salts and encapsulation randomness come from the operating system, drawn in one way: `getrandom::getrandom` (0.2), called by our own code. Libraries get the bytes, never a generator. Newer getrandom versions may be in the dependency graph, because other libraries bring them; no build setting may give any version another source. `notes-core/tests/rng_backend.rs` checks this in the dependency graph, in the files of the repo and by name in the source of notes-core, app-core, graffito-platform and graffito-shell. It does not see what a library does inside, nor a flag given by hand on a command line.

The shelved Passport Prime version took its randomness from the device's hardware generator, through a patched getrandom that replaces the 0.2 line only. Newer versions go around that patch. Before that version is revived, its randomness has to be secured again.

## Where to look next

- Running and verifying a UI change: `docs/native-verify.md`.
- Why the native UI looks the way it does: `docs/plans/native-ui-ux.md`.
- Android storage decisions: `docs/plans/native-ui-android-storage.md`.
- CI and delivery: `docs/plans/ci-pull-requests.md`, `docs/plans/continuous-delivery.md`.
- What a change must pass: `docs/REVIEW.md`.

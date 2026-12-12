# native-verify

## Verification loop

`scripts/native-verify.sh` runs the whole local verification loop for the
native-UI migration, in its M0 "skeleton" form (the apps are still the bridge
spike). Design: `docs/plans/native-ui-migration.md`, "Verification loop".

    scripts/native-verify.sh [--run-id ID] [--only a,b] [--skip a,b] [--out DIR] [--keep]

Needs `ANDROID_HOME` and `ANDROID_NDK_HOME` set (the bridge and Gradle steps
use them) and `~/.cargo/bin` on `PATH`.

Everything lands in the run directory: `--out`, or
`${TMPDIR:-/tmp}/graffito-verify/<run id>` (never inside the repo). The run id
defaults to a timestamp plus the PID. Inside it: `logs/<step>.log`,
`summary.txt` (PASS / FAIL / SKIP and seconds), `shots/<platform>/`,
`sheets/` (contact sheets and `index.html`), `ios.xcresult`. Only verdict lines
go to the terminal; a failed step prints the tail of its log.

### Steps

| Step | What it does |
|---|---|
| `preflight` | Tool presence and versions. Refuses to run (names only, never values) if any `ANDROID_UPLOAD_*`, `APP_STORE_CONNECT_*`, `ASC_*`, `FASTLANE_*`, `MATCH_*`, `GH_TOKEN` or `GITHUB_TOKEN` is set. Greps this script and the scripts it calls for signing/upload references outside comments. A failed preflight skips everything after it. |
| `rust` | `cargo test --locked` for `notes-core`, `graffito-core`, `graffito-ffi`; then `app-core` with every test file except the two node suites, built the way `ci.yml` does. |
| `node` | `regtest-node.sh start --run-id <id>`; later steps see its `CN_*` / `CORE_RPC_*` variables. Then `core_rpc_conformance` with `--test-threads=1`. The exit trap stops exactly that node. |
| `bridge` | `build-bridge.sh --test-hooks`, then `build-bridge.sh --check --test-hooks` (see "Test hooks" below). |
| `ios` | `xcodegen generate`, `xcodebuild test` on the simulator, result bundle in the run dir, attachments exported with `xcresulttool export attachments`. |
| `android` | Starts the AVD headless on a free even console port in 5580-5680, waits for boot, `adb reverse` of the node port if the node step ran, `connectedDebugAndroidTest`, copies the additional test output PNGs. Emulators already attached are never used or touched; only the one this run started is stopped (by serial, then PID). |
| `macos` | `scripts/tests/mac-driver-test.sh` (in-process driver; no XCUITest, no real pointer or keyboard). |
| `slint` | `scripts/render-all.sh` into `shots/slint`. |
| `sheets` | ImageMagick contact sheets: Slint screens in pages of 8, one sheet with the iOS, macOS and Android spike screenshots side by side, and a static `index.html`. |

`--keep` leaves the node and emulator running and prints how to stop them.

### Test hooks

The bridge's `test-hooks` Cargo feature is off by default. `scripts/build-bridge.sh
--android` (what a store build would call) builds the `.so` without it;
`--test-hooks` is an explicit opt-in, which `native-verify.sh`'s bridge step
passes because the Android instrumented test needs it. What the feature turns
on:

- `graffito-ffi`: `storage_probe()` and `storage_round_trip()` do real work on
  Android (without the feature they return `None` / `false` on every host);
  `test_hooks_enabled()` reports `true`.
- `graffito-platform` (`ui-test-hooks`, which `test-hooks` forwards to): its
  `test_hooks_enabled()` gate, which on Apple lets `GRAFFITO_KEYCHAIN_MEMORY=1`
  divert key storage to memory. On Android that gate has no other effect. The
  Apple static libs and xcframework are built from the default feature set,
  so a shipped Apple build never honours that variable (debug builds, such as
  the test host, still do through `debug_assertions`).

Checks: the default-feature unit test `default_build_has_no_test_hooks`
(`cargo test -p graffito-ffi`, run by the `rust` step) asserts
`test_hooks_enabled()` is false and both hooks are inert; the instrumented
test `storageMatchesSlintApp` asserts it is true in the test build.

### Environment overrides

| Variable | Default |
|---|---|
| `NATIVE_VERIFY_IOS_DEVICE` | `iPhone 18 Pro` |
| `NATIVE_VERIFY_AVD` | `Pixel_6_API_36` |
| `NATIVE_VERIFY_BOOT_TIMEOUT` | `300` seconds |
| `BITCOIND`, `BITCOIN_CLI` | found on `PATH` |
| `ANDROID_HOME` / `ANDROID_SDK_ROOT` | `~/Library/Android/sdk` for the emulator binary |

### Timings

Measured on one full run on an M-series Mac with a warm cargo `target/`
(`--run-id m0`):

| Step | Seconds |
|---|---|
| preflight | 1 |
| rust | 273 |
| node (start + `core_rpc_conformance`) | 98 |
| bridge | 28 |
| ios | 154 |
| android (boot, build, test) | 113 |
| macos | 27 |
| slint | 20 |
| sheets | 1 |

Total about 12 minutes. Cold caches cost more: an earlier run, whose Rust
and bridge builds were not yet cached, took 347 s, 161 s and a 287 s Slint build.
The conformance suite took about 100 s here, not the 5 minutes estimated.

### Not yet covered

- The apps are the bridge spike: no real flows (F1-F14), no 28-screen tour on
  the native platforms, no light/dark or large-text passes.
- No regression comparison against approved screenshots, no review rubric.
- No second Android pass on the 16 KB page-size AVD.
- The node is exercised only by the Rust conformance suite; the native apps do
  not talk to it yet (the Android `adb reverse` is set up but unused).
- Parallel runs: node, emulator port, derived data, sockets and the macOS
  scratch dir are per run. Not per run: the iOS simulator (xcodebuild picks the
  named device; no `simctl clone` yet), `xcodegen generate` and
  `build-bridge.sh` outputs inside the worktree, and Gradle's `build/` directory.
  Two runs from the same worktree can collide there; use one worktree per run.
- No lock-file cap on the number of concurrent runs.

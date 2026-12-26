# native-verify

## Before every push: the host check

`scripts/host-check.sh` runs every test and lint that needs no emulator or
simulator (the Rust test suites, the bridge `--check`, the id, click and
changelog lints), checks each step's exit code, and fails below a floor of
passed Rust tests, so a run that tested nothing cannot pass. CI runs the same
checks; this catches a failure before it costs a CI run.

The repo's `pre-push` hook (`scripts/hooks/pre-push`) runs it on every push
whose commits change more than Markdown. git never installs hooks on clone, so
`scripts/ensure-git-hooks.sh` turns them on for the clone (all its worktrees)
the first time you run `scripts/build-bridge.sh`, the native-verify preflight,
or `wt add` (`.worktree-setup`). To turn them on by hand in a fresh clone:

    git config core.hooksPath scripts/hooks

It never overrides a different `core.hooksPath`; it warns instead. In a fresh worktree
the first host check builds everything (10 to 15 minutes), and git keeps the
remote connection open while the hook runs, so run `scripts/host-check.sh` once
before the first push there; then confirm `git status -sb` is not "ahead". Read the
emulator verdict before you push, and never chain a push with a verify run.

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
| `bridge` | `build-bridge.sh --android` and `--apple` (marker must be absent in both; the Release guard must accept the xcframework), `build-bridge.sh --test-hooks` (Android and Apple, marker present; the Release guard must refuse the xcframework), then `build-bridge.sh --check --test-hooks` (see "Test hooks" below). `--check` also diffs the golden interface dump (`graffito-ffi/contract/interface.txt`, `docs/plans/native-ui-contracts.md`). |
| `ios` | Ensures the hooks-on Apple bridge (`scripts/ensure-apple-hooks.sh`), `xcodegen generate`, `xcodebuild test` on the simulator (the `GraffitoTests` unit target holds the shell-contract smoke test `ShellContractTests`; `GraffitoUITests` the UI spike test), result bundle in the run dir, attachments exported with `xcresulttool export attachments`. |
| `android` | Runs the JVM unit tests (`:app:testDebugUnitTest`; their count is the summary's `unit-tests` line) and stops there if they fail. Then starts the AVD headless on a free even console port in 5580-5680, waits for boot, `adb reverse` of the node port if the node step ran, `connectedDebugAndroidTest` against the hooks-on `.so` in `src/debug/jniLibs` (shell-contract and flow-spec tests, `StorageTest`, the F14 tour of all 28 screens through the real activity with `NativeFlowTest`, the info/terms screen tests, `IdentifiersTest`, and the info/terms screenshots in light, dark and the largest font scale), copies the additional test output PNGs to `shots/android` in the run directory. Emulators already attached are never used or touched; only the one this run started is stopped (by serial, then PID). |
| `macos` | `scripts/tests/mac-driver-test.sh` (ensures the hooks-on Apple bridge, then the in-process driver; no XCUITest, no real pointer or keyboard; refuses to proceed unless the app reports test hooks enabled; asserts screenshots outside the shots directory are refused). |
| `slint` | `scripts/render-all.sh` into `shots/slint`. |
| `sheets` | ImageMagick contact sheets: Slint screens in pages of 8, one sheet with the iOS, macOS and Android spike screenshots side by side, and a static `index.html`. |

`--keep` leaves the node and emulator running and prints how to stop them.

### Design review

After a run that produced screenshots, run the `design-reviewer` subagent
(a user-level Claude Code agent, not kept in this repo; it reads
`docs/DESIGN-REVIEW.md` and `docs/DESIGN.md`) on the run directory: it reads
`sheets/` and `shots/<platform>/` and returns a review classed blocker, fix
or note, covering platform fidelity, ergonomics, ease of use and
intuitiveness (rubric: `docs/plans/native-ui-migration.md`, "Verification
loop", step 10). Save it as `review.md` in the run directory. Fix blockers
and fixes and run the loop again; UI work is done at zero blockers and zero
open fixes. The script does not call the subagent itself.

### Fast contract mode

`scripts/native-verify.sh --contracts [--run-id ID] [--out DIR]` runs the
contract checks only and nothing else: no node, simulator, emulator or app
build, and no preflight tool requirements beyond `cargo`. About 45 seconds
with a warm `target/`. It is one step, `contracts`, that runs:

1. `cargo test --locked -p graffito-shell`, then again with `--features uniffi`
   (fixture snapshots, the identifier snapshot `tests/snapshots/ids.txt`,
   the action-covers-callbacks test, the bridge wire tests);
2. `cargo test --locked -p graffito-ffi` (golden interface dump test);
3. `cargo test --locked -p graffito-flows` (flow JSON in sync with the Rust
   definitions, every flow valid, F14 green headless, `flows-summary.txt`);
4. `cargo tree -p graffito-shell --prefix none --format '{p}' | grep -ciE '^(slint|uniffi)'`
   (package names only) must print 0;
5. `scripts/build-bridge.sh --check --contract` (the golden dump).

Run it before opening a screen or contract pull request; the full run still
covers the Swift and Kotlin decoder tests (`FlowSpecTests`, `FlowSpecTest`),
which need a simulator and an emulator.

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
  divert key storage to memory (and `APP_KEY`, `APP_TEST_SHOW_WORDS` and
  `CN_PREVIEW` in the Slint app). On Android that gate has no other effect.
  The Apple static libs are always `--release` builds, so `debug_assertions`
  is off in them and the gate is true only with the feature: the Debug test
  host honours `GRAFFITO_KEYCHAIN_MEMORY` only when the libs were built with
  `scripts/build-bridge.sh --apple --test-hooks`. The default Apple build
  (store builds) has the hooks compiled out.

`storage_round_trip(account)` only accepts accounts named `bridge-test-<suffix>`
(lowercase alphanumerics and `-`) and refuses when a blob already exists at
that account's path, so it can never overwrite or delete a real key such as
`identity-key` (whose blob `kc-identity_key.bin` is the same file as
`identity_key`). Everything else returns `false` without touching storage.

Checks, on the built artifact rather than the feature flag:

- Marker: with `test-hooks` the library carries the exported static
  `GRAFFITO_FFI_TEST_HOOKS_MARKER` (the bytes `graffito-ffi:test-hooks=on`),
  kept through release optimisation and `strip = true`. A default build has
  no such bytes.
- `scripts/build-bridge.sh --android [--test-hooks]` scans the built `.so`
  for the marker and fails (and deletes the `.so`) if its presence does not
  match the requested mode. The two modes never share outputs (as on Apple):
  the default `.so` goes to `android/native/app/src/main/jniLibs`, the
  `--test-hooks` one to `android/native/app/src/debug/jniLibs` (the `debug`
  source set, so only debug and `androidTest` builds package it; a release
  variant never sees it) built with its own cargo `--target-dir
  target/test-hooks`. Each folder has its own gitignored stamp
  `.graffito-ffi-mode` (`default` / `test-hooks`) and its own build lock
  (`android-default`, `android-test-hooks`). The Kotlin bindings are
  identical in both modes and committed: only the default build writes them.
  `native-verify.sh`'s bridge step builds the default mode first and requires
  the marker to be absent, then `--test-hooks` and requires it present in the
  debug folder, while the main `.so` is unchanged (still stamped `default`,
  0 marker hits). The `android` step always rebuilds the debug `.so` (incremental, so a
  no-op when nothing changed) and a marker mismatch also deletes its stamp.
- `scripts/build-bridge.sh --apple [--test-hooks]` does the same scan on the
  three static libs (ios-sim, ios, macOS) and writes
  `apple/GraffitoKit/.graffito-ffi-mode` (gitignored). The two modes never
  share outputs: `--test-hooks` uses cargo `--target-dir target/test-hooks`
  and writes `apple/GraffitoKit/test-hooks/GraffitoFFI.xcframework` with its
  own stamp (gitignored); the default build keeps `apple/GraffitoKit/` and is
  never replaced by a test build. `native-verify.sh` builds the default mode
  first (marker absent), then `--test-hooks` (present). The ios and macos
  steps pass `GRAFFITO_FFI_DIR=<repo>/apple/GraffitoKit/test-hooks` to
  `xcodebuild`; the Xcode project defaults that build setting to
  `apple/GraffitoKit` (hooks-off), so a plain Debug build and every Release
  build link the default one. After a run the default xcframework is still
  hooks-off and an unsigned Release build works without rebuilding. Android
  is separated the same way (see above): after a full android step the main
  `.so` has no marker and `:app:assembleRelease` (unsigned) works without a
  rebuild.
- Builds are serialised: each mode's build in `build-bridge.sh` takes a mkdir
  lock under `target/.locks` (`scripts/dir-lock.sh`, owner PID inside, stale
  owner taken over, wait bounded by `BUILD_LOCK_TIMEOUT` seconds, default
  1800), so overlapping runs cannot rebuild the same outputs at once.
- Xcode: the `Graffito` target has a pre-build script
  (`scripts/check-release-no-hooks.sh`, wired in `apple/project.yml`) that
  fails any Release configuration whose xcframework (the folder
  `GRAFFITO_FFI_DIR` selects) carries the marker ("Release build refused");
  only configurations named `Debug*` are skipped, any other name, including
  an empty one, is scanned. Demonstrate with an
  unsigned build (`CODE_SIGNING_ALLOWED=NO`, `ARCHS=arm64` since the libs are
  arm64 only): Release fails against the hooks-on xcframework and passes
  against the default one, Debug passes against either.
- Test host: `mac-driver-test.sh` asserts the app's `ping` reports
  `hooks: true` (the bridge's `testHooksEnabled()`) and stops otherwise, so
  the in-memory keychain switch cannot be silently ignored. Today the spike
  makes no keychain call on Apple; the assertion is for when it does.
- Gradle: `:app:verifyNoTestHooksRelease` scans every `src/main/jniLibs/**/*.so`
  for the marker, and the release merge, strip, package, bundle and assemble
  tasks depend on it, so a release build fails with "Release build refused"
  if a hooks-on `.so` has been put in the main folder (the hooks-on one lives
  in `src/debug/jniLibs`, which no release variant reads). Debug and
  `androidTest` builds are not guarded: they are meant to carry the hooks.
- Unit tests (`cargo test -p graffito-ffi`, with and without
  `--features test-hooks`): `test_hooks_enabled()` equals the feature, the
  hooks are inert on a host, the account-name validation, and the marker
  contents. The instrumented `StorageTest.storageMatchesSlintApp` asserts hooks are on,
  a `bridge-test-` round trip works, and `storageRoundTrip("identity-key")`
  is `false` and leaves no `kc-identity_key.bin`.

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
- No regression comparison against approved screenshots. The design review
  is a manual step after the run (see "Design review"), not part of the script.
- No second Android pass on the 16 KB page-size AVD.
- The node is exercised only by the Rust conformance suite; the native apps do
  not talk to it yet (the Android `adb reverse` is set up but unused).
- Parallel runs: node, emulator port, derived data, sockets and the macOS
  scratch dir are per run. Not per run: the iOS simulator (xcodebuild picks the
  named device; no `simctl clone` yet), `xcodegen generate` and
  `build-bridge.sh` outputs inside the worktree, and Gradle's `build/` directory.
  Two runs from the same worktree can collide there; use one worktree per run.
- No lock-file cap on the number of concurrent runs.

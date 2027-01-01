# Testing

A map of every test layer: where it lives, what it proves, how to run it.
All commands run from the repo root with `export PATH="$HOME/.cargo/bin:$PATH"`.

Run everything that needs no emulator or simulator with
`scripts/host-check.sh` (the pre-push hook does). The emulator and simulator
layers run through `scripts/native-verify.sh`; see
[native-verify.md](native-verify.md). Setup and push rules:
[../DEVELOPMENT.md](../DEVELOPMENT.md).

## Layer table

Times are only given where measured. "Warm" means a warm `target/`.

| Layer | Lives in | Proves | Command |
|---|---|---|---|
| Shell unit and integration | `graffito-shell/src`, `graffito-shell/tests/` | The UI-free shell: routes, actions, fixtures, ids, secret fields, dependency rules | `cargo test --locked -p graffito-shell` |
| Shell with UniFFI | same | The bridge wire types and the "action covers callbacks" test | `cargo test --locked -p graffito-shell --features uniffi` |
| Shell app feature | same | The real shell (`app` feature, tests in `src`) | `cargo test -p graffito-shell --features app --lib` |
| Bridge | `graffito-ffi/src`, `graffito-ffi/tests/contract.rs` | Bridge types, fixture list, golden interface dump | `cargo test --locked -p graffito-ffi` |
| Platform | `graffito-platform/src` (tests inline) | The platform wrappers (for example presence) | `cargo test -p graffito-platform` |
| Slint UI flows | `src/tests/` (root crate `graffito`), `tests/` | The Slint app's screens and source contracts | `SLINT_EMIT_DEBUG_INFO=1 cargo test --locked -p graffito` |
| Flow specs | `graffito-flows/`, `graffito-shell/flows/F01..F14-*.json` | Flow JSON matches the Rust definitions, every flow is valid, F14 runs headless | `cargo test --locked -p graffito-flows` |
| Crypto and chain | `notes-core/`, `graffito-core/`, `app-core/tests/` | Envelope, keys, seeds, store, chain clients | `cargo test --locked -p notes-core -p graffito-core` and `cargo test --locked -p app-core` |
| Lints | `scripts/check-android-ids.py`, `scripts/check-bare-clicks.sh`, `scripts/check-design-defects.py`, `scripts/check-key-review.py` | Android test tags and clicks follow the rules; DESIGN.md's defect labels stay stable; a key-path change carries its review trailer | see below |
| Android unit (JVM) | `android/native/app/src/test` | Kotlin logic that needs no device: prompt texts against the shell's source, redaction, field sync | `cd android/native && ./gradlew :app:testDebugUnitTest` (below) |
| Android instrumentation | `android/native/app/src/androidTest` | The native Android app on an emulator | `scripts/native-verify.sh` (below) |
| Apple tests | `apple/GraffitoTests`, `apple/GraffitoUITests` | The native Apple app on a simulator or in-process on macOS | `scripts/native-verify.sh --only preflight,bridge,ios` |
| Regtest end to end | `scripts/regtest-e2e.sh` | The full pipeline against a real node | below |

`host-check.sh` runs these steps, in order: the shell, ffi and platform
tests; the shell `app` feature tests; the root crate lib tests with
`qr_roundtrip` and `type_scale_contract`; the flow tests; the bridge `--check`; the lints and the
scripts' self-tests; the contract change-log check. Its TMPDIR is a folder of
its own that is removed at the end, with whatever a failed test left there. It
fails if fewer Rust tests pass than its floor (`PASS_FLOOR` in the script).
Raise the floor when the suite grows.

## Rust layers

### graffito-shell

- Integration tests: `graffito-shell/tests/` (`fixture_snapshots.rs`,
  `ids_snapshot.rs`, `actions_cover_callbacks.rs`, `input_sequence.rs`,
  `secret_fields_contract.rs`, `shell_write_ack.rs`,
  `dependency_contract.rs`).
- `fixture_snapshots.rs` holds the fixture gates:
  - `snapshots_match`: every fixture equals its file under
    `graffito-shell/tests/snapshots/`.
  - `every_route_has_a_fixture_named_after_it`.
  - `every_modal_has_a_fixture_that_opens_exactly_it`.
  - `every_modal_in_the_ui_has_a_fixture`: see "The fixture gate".
  - `fixtures_are_deterministic`, `fixtures_hold_no_full_mainnet_address`,
    `modal_enum_matches_the_fixture_names`.
- `ids_snapshot.rs` pins the accessibility id list in
  `tests/snapshots/ids.txt`.
- `dependency_contract.rs` keeps `graffito-shell` free of Slint and UniFFI in
  its default build. The same check by hand:
  `cargo tree -p graffito-shell --prefix none --format '{p}' | grep -ciE '^(slint|uniffi)'`
  must print `0`.

Regenerate snapshots only on purpose, then read the diff:

    UPDATE_SNAPSHOTS=1 cargo test -p graffito-shell --test fixture_snapshots
    UPDATE_SNAPSHOTS=1 cargo test -p graffito-shell --test ids_snapshot

### graffito-ffi

`cargo test --locked -p graffito-ffi`, also with `--features test-hooks`.

- `tests/contract.rs`: the built bridge metadata equals the golden dump
  `graffito-ffi/contract/interface.txt`. It reads built libraries, so it
  needs the toolchain that built them; CI runs it on stable.
- In `src/lib.rs`: the bridge's `fixture_names()` equals
  `graffito_shell::fixture_names()`. A fixture added to the shell fails this test
  until the bridge list matches.
- `src/real_tests.rs`: the real shell through the bridge. A positive check on
  asynchronous delivery polls with a deadline (`heard_soon`); only a "was not
  delivered" check reads once.

This crate links the keychain, so it does not build on Linux.
`scripts/host-check.sh` tests it on a Mac; CI's Mac job does too, but only for
work into `main` (docs/REVIEW.md section 5).

### graffito-platform

Tests are inline in `graffito-platform/src` (for example `presence.rs`).
`cargo test -p graffito-platform`.

### Root crate: Slint UI flow tests

`cargo test --locked -p graffito --lib` runs `src/tests/`. The `ui_flow_*`
files drive the Slint UI headlessly. Several `*_contract.rs` files read the
source text and fail on a forbidden pattern (for example
`core_rpc_wiring_contract` walks `graffito-shell/src/app`). A change under
`graffito-shell/src/app` can break these without touching the root crate, so
run this command for any such change.

The UI harness needs `SLINT_EMIT_DEBUG_INFO=1` or it skips itself. CI's Mac job (only for work
into `main`) and `native-verify.sh` set it, `host-check.sh` does not:

    SLINT_EMIT_DEBUG_INFO=1 cargo test --locked -p graffito

The files in `tests/` (`ui_harness_*`, `ui_measure_*`, `qr_roundtrip`,
`type_scale_contract`) run with the same command.

### graffito-flows

Flow specs are data: `graffito-shell/flows/F01-create-seed.json` to
`F14-screen-tour.json`. The Rust definitions in `graffito-flows/src/defs.rs`
are the source of truth, and the JSON is generated from them.

    cargo test --locked -p graffito-flows
    UPDATE_SNAPSHOTS=1 cargo test -p graffito-flows    # regenerate JSON and summary

The tests fail if the JSON drifted, if a flow names an unknown accessibility
id, or if F14 does not run green headless. The Swift (`FlowSpecTests`) and
Kotlin (`FlowSpecTest`) decoders read the same JSON on the simulator and
emulator.

### Crypto and chain crates

- `cargo test --locked -p notes-core -p graffito-core`
- `cargo test --locked -p app-core --lib --bins` plus each test file under
  `app-core/tests/`. Two files need a live node and are left out of the
  default set: `core_rpc_conformance` (run with `--test-threads=1`) and
  `electrum_conformance`.
- `core_rpc_conformance` needs a node and fails without one. It is not a
  skip. A run that finishes in under a second did not run.
- `notebook_node` takes a notebook of the new note format through its whole
  life on a node: notes, payments, their higher fees, a join and the end,
  and closes one into another notebook of the same phrase.
  Without `--ignored` cargo prints it as `ignored, SKIPPED: ...`; with it, a
  missing node fails. It needs the same variables, and a throwaway node with
  Core 30 or newer (`scripts/regtest-node.sh start`), never a shared one:

      cargo test --locked -p app-core --test notebook_node -- --ignored --nocapture

  Its second test, `a_step_that_is_gone_is_told_from_one_that_the_node_cannot_find`, also runs on a
  node that was started with `-txindex=0`, and expects other answers there. No script does that:
  start such a node by hand after a change of what counts as not there.

  The `node` step of `scripts/native-verify.sh` runs it, in about 4 minutes. CI does not: its
  Core 29 relays one data output per transaction.

Changes to key, signing or encryption code have extra review rules; see
[REVIEW.md](REVIEW.md).

### Contract-only fast run

`scripts/native-verify.sh --contracts` runs only the contract checks (shell,
ffi, flows, the dependency check, the golden dump). About 45 seconds warm.
Run it before opening a screen or contract pull request.

## Lints

    python3 scripts/check-android-ids.py
    scripts/check-bare-clicks.sh
    python3 scripts/check-design-defects.py --self-test
    python3 scripts/check-design-defects.py
    scripts/check-bare-launches.sh
    python3 scripts/check-key-review.py --self-test
    python3 scripts/check-key-review.py --lint

- `check-android-ids.py`: every test tag in the Android app comes from
  `graffito-shell/tests/snapshots/ids.txt`. It runs in under a second. The
  emulator twin is `IdentifiersTest`, which needs a full build first.
- `check-bare-clicks.sh`: no bare `.performClick()` in the instrumentation
  tests. Use `settledClick(rule)` (`SettledClick.kt`). Opt out on one line
  with `// bare-click-ok: <reason>`.
- `check-design-defects.py`: every item in DESIGN.md's known-defects list
  carries a `Dn` label, no label appears twice, and the next unused label is
  above every label in use; every label below it is in use or listed as retired, never both.
- `check-bare-launches.sh`: no bare `ActivityScenario.launch<...>(` or
  `ActivityScenario.launch(<any activity class>)`, `launchActivity<`, `launchActivityForResult(`, a split `ActivityScenario` / `.launch(`, or `createAndroidComposeRule<` in the instrumentation tests.
  Launch a fixture and wait for a tag through `launchMainAwaiting`, and a bare
  ComponentActivity with composed content through `launchComposeAwaiting`
  (both in `LaunchRetry.kt`); they relaunch on a miss. Opt out
  on one line with `// bare-launch-ok: <reason>`; `--self-test` checks the check.
- `check-key-review.py`: a change that touches a path in `scripts/key-paths.txt`
  needs a `Key-Review: <full 40-hex sha>` trailer naming a reviewed commit of
  the PR, and ONE reviewed commit must match the PR head for every changed file
  (and the base must not have changed those files too), `docs/REVIEW.md`
  section 4. `--self-test` builds throwaway repos for each case; `--lint`
  checks `key-paths.txt` against section 4. host-check and the CI Core crates
  job run only those two. The real check is `.github/workflows/key-review.yml`
  (`pull_request_target`, required context "Key review recorded"), which runs
  the base branch's checker on the PR's commits, and in the merge queue the same
  job (`merge_group`, `--queue`: the full check per queued PR against the state
  it merged into, plus the merge result itself). `--lint` also checks that
  `key-review.yml` has no path that succeeds without the checker, and runs
  `scripts/key-path-sweep.sh`, which fails on a file using a secret or capture
  term that is neither listed nor given a reasoned line in
  `scripts/key-paths-not-listed.txt` (`--sweep` runs it alone). By hand:
  `python3 scripts/check-key-review.py --base origin/native-ui --head HEAD`.

## Android unit tests

Tests: `android/native/app/src/test/java/com/byteapps/graffito/`. They run on
the JVM: no emulator, no `.so`. They need `ANDROID_HOME`.

    cd android/native && ./gradlew :app:testDebugUnitTest

- Results: `android/native/app/build/test-results/testDebugUnitTest/` (JUnit
  XML; summarize with `scripts/junit-totals.py`).
- `scripts/native-verify.sh` runs them first in its `android` step, with their
  own line, `unit-tests`, in the summary. If they fail, the emulator is not started.
- In CI, shard 0 of the native Android tests runs them once per run, before
  its emulator starts. `scripts/host-check.sh` does not run them.
- Both fail below a floor (`ANDROID_UNIT_TEST_FLOOR` in `native-verify.sh`, the
  same number in `ci.yml`), so an empty run cannot pass.
- A test that reads a file outside `android/native` needs that file declared
  as an input in `app/build.gradle.kts` (`graffito-shell/src` is), or Gradle
  skips the test as up to date after the file changed.

## Android instrumentation tests

Tests: `android/native/app/src/androidTest/java/com/byteapps/graffito/`.
They drive the real activity on an emulator against the hooks-on `.so`
(`scripts/build-bridge.sh --android --test-hooks`).

`BlockStoreBridgeTest` (in `src/androidTestBlockStore`) is the one that no build
runs yet, because the cloud backup is off. It needs an emulator with Google Play
services and both halves of the backup switched on:

    NATIVE_VERIFY_BLOCK_STORE=1 NATIVE_VERIFY_ANDROID_TESTS=BlockStoreBridgeTest \
      scripts/native-verify.sh --only preflight,android

Run the whole suite, or a subset by class name:

    scripts/native-verify.sh --only preflight,bridge,android
    NATIVE_VERIFY_ANDROID_TESTS="ReadPathScreensTest,StorageTest" \
      scripts/native-verify.sh --only preflight,bridge,android

- Simple class names get the `com.byteapps.graffito` package.
- A full run fails below a floor (`ANDROID_TEST_FLOOR` in the script). A
  subset skips the floor.
- Needs `ANDROID_HOME`, `ANDROID_NDK_HOME` and an AVD. The script starts its
  own headless emulator and never touches one that is already attached.
- Results: `android/native/app/build/outputs/androidTest-results/connected/debug/`
  (JUnit XML). Summarize with
  `python3 scripts/junit-totals.py <dir> --floor 1`: it prints an `::error`
  line for each failing test.
- Logs and screenshots: the run directory under
  `${TMPDIR:-/tmp}/graffito-verify/<run id>` (`logs/`, `shots/android/`,
  `summary.txt`). The device log is kept there too.
- Time: one emulator ran the whole suite (about 250 tests) in about 44 minutes. CI's 4 shards took 33 to 44 minutes each on 2026-12-28 (run 52320159541), 22 to 29 of them in tests; 6 shards plan about 17.5 minutes of tests each.
- In CI the suite runs as 6 shards (the matrix list in `ci.yml` is the one
  place that sets the number; the script reads it), each on its own runner, emulator and
  node. `scripts/android-test-shard.py` assigns whole classes by measured
  seconds (`--plan` prints the assignment, `--timings` refreshes the
  numbers, `--check` verifies that every class reported). The required check
  fails unless every class reported. When the slowest shard is more than
  about 5 minutes over the others, refresh the timings.
- A PR into `native-ui` that changes only paths on the list in `ci.yml`'s
  `changes` job (the core crates, for example) leaves the emulator tests to the
  merge queue. The required check is then green and says that they did not run;
  `scripts/ci-watch.sh` reports such a run as success (docs/REVIEW.md section 5).
- A new test class must be picked up by the shard plan; run
  `python3 scripts/android-test-shard.py --plan` and check it appears.

Two helpers every screen test uses:

- `settledClick` clicks after the keyboard has settled and the target is
  scrolled into view. It exists because a tap right after typing hit the
  keyboard.
- Real-mode tests that share a node claim their key through
  `RealEnv.claimKey`, which fails by name on a second use of the same key.
  Run a new real-mode class together with the existing ones before the pull
  request.

## Apple tests

- `apple/GraffitoTests`: unit tests on the bridge, model, ids and flow specs
  (`ShellContractTests`, `FlowSpecTests`, `NativeSkeletonTests`,
  `Wave1Tests`).
- `apple/GraffitoUITests`: XCUITest for iOS (`GraffitoUITests`,
  `Wave1UITests`).
- macOS: `scripts/tests/mac-driver-test.sh` drives the app in process, with
  no real pointer or keyboard.

Run through the loop:

    scripts/native-verify.sh --only preflight,bridge,ios
    scripts/native-verify.sh --only preflight,bridge,macos

The `ios` step runs `xcodegen generate` and `xcodebuild test` on a
simulator. Override the device with `NATIVE_VERIFY_IOS_DEVICE`.

## Regtest end to end

`scripts/regtest-e2e.sh` drives the pipeline (compose, sign, broadcast, scan,
sweep) against a real node. It starts no node itself. It reads a shared
regtest node supplied through environment variables: `CN_NETWORK`,
`CN_NODE_HOST`, `CN_NODE_PORT`, `CORE_RPC_USER`, `CORE_RPC_PASS`. The
credentials are required and have no default. Never put them on a command
line or in a file in the repo.

    scripts/regtest-e2e.sh --dry-run            # parse arguments and preflight, then stop
    scripts/regtest-e2e.sh --core-rpc           # backend: the app talks Core RPC directly

Options: `--esplora` (default), `--core-rpc` or `--electrum` for the backend,
and `--network regtest|testnet4`. `--dry-run` stops before any funding or
broadcast leg. The script header documents the rest, including the extra
opt-in a testnet4 spend needs.

For a throwaway local regtest node (the one `native-verify.sh` and CI use),
`scripts/regtest-node.sh start` prints the path of an env file with the
variables above. It needs `bitcoind` and `bitcoin-cli` on `PATH`.

## The fixture gate

Every modal drawn in `ui/app.slint` needs two things, or
`every_modal_in_the_ui_has_a_fixture` fails:

1. a `graffito_shell::Modal` variant, and
2. a fixture named `modal-<kebab>`, where `<kebab>` is the component name
   without the `Modal` suffix, in kebab case. `DeleteContactModal` becomes
   `modal-delete-contact`.

Then regenerate the snapshots (`UPDATE_SNAPSHOTS=1 cargo test -p
graffito-shell --test fixture_snapshots`), re-run
`scripts/build-bridge.sh --android --apple --contract`, and add the contract
change-log file. The bridge's fixture list must equal the shell's, so the
`graffito-ffi` test fails until both agree.

## When CI fails

Run `scripts/ci-watch.sh <pr-number>`. It waits for the `pull_request` CI run of the PR's current head commit (a `workflow_dispatch` re-run is only mentioned, never the verdict; fork PRs are refused), polls to the end, and exits with a result you can act on:

- **0**: CI is green (a `neutral` or `skipped` run also exits 0, with a note saying so).
- **1**: CI failed (a job cancelled after a sibling failed counts with the failure). It prints each failed job, the failed step names, the "key lines" (`FAIL`, `error:`, `panicked at`, `assertion`, `host check:` and similar) and the last 60 lines of the failed-step log. Reproduce locally with the command the failing step names: `scripts/host-check.sh` for the Rust and contract steps, `scripts/native-verify.sh` for Android. Fix, commit, push, and run `ci-watch` again. A job that ran past its `timeout-minutes` is reported as `TIMEOUT` with the step that hung, also exit 1: find what blocked it, do not rerun blindly.
- **2**: usage error, a non-integer tunable, a fork PR, or `gh` could not read the PR, run, jobs or a job's annotations (a job whose annotations cannot be read is reported as unknown, never as infrastructure). Run `ci-watch` again.
- **3**: the PR conflicts with its base (`mergeStateStatus` DIRTY or `mergeable` CONFLICTING). GitHub runs no CI on a conflicting PR, so merge the PR's base (the message names it) into the branch, push, and run `ci-watch` again.
- **4**: no CI run for the head sha appeared within 10 minutes (check the push went through).
- **5**: infrastructure or workflow level, not code: a runner shortage (GitHub's job annotation "not acquired by Runner" or "lost communication with the server"; such a job has no step log), a job cancelled by a newer run, `startup_failure`, a run still queued past the cap, or a run that failed with no failing job. Rerun with `gh run rerun <id> --failed` where the message says so. A run cancelled by a newer run on the same head is followed to that run. A cancelled run is read job by job: a timeout or failed step still exits 1, with the tail of the full job log (GitHub's `--log-failed` prints nothing for a cancelled step). A failed `gh` call is retried three times before `ci-watch` gives up (exit 2); `CI_WATCH_POLL` is at least 10 seconds. `ci-watch` re-reads the PR head while it polls and before it reports green, and follows a push that moves it.
- **6**: the run is still in progress after `CI_WATCH_RUN_MAX` minutes (default 150: the longest job is 100 minutes, plus queue time). Check again later with the same command.
- **7**: the run needs a person to approve it (`action_required`).

TODO: document the key-review failure and its `Key-Review:` commit here, and add `key-review:` to ci-watch's key lines, once #148 merges.

`scripts/pr-merge-check.sh <pr>` also refuses a conflicting PR before you merge, and exits 2 ("could not check yet") when GitHub has not yet computed the merge state.

## Mutation-check a new test

A test that never failed proves nothing. For every new test:

1. Write the test and the fix. Run it green.
2. Remove the fix (revert the one change it covers).
3. Run the test. It must fail, and fail for the reason you expect.
4. Restore the fix and `touch` the restored file, so cargo rebuilds it.
5. Run the test green again.

A flake that only passes when it wins a race: make it lose the race on
purpose first, so the fix is proven, not waited out. A conformance or
integration run that finishes in under a second probably skipped.

## Tests of navigation and exit paths

A test of a navigation or exit path dispatches the real action
(`UiAction::NavBack`, the door, the confirm button), never assigns the route
or `screen` field by hand. A hand-set route hides exit paths: one test passed
while Back to Welcome kept a staged recovery phrase, because the test never
took the Back path.

Build test and screenshot states from shell fixtures and change only named
fields with `copy()`. Do not hand-assemble lists.

## Tests that must not skip

A test whose precondition is missing must fail, not skip. A skip reads as
green.

- Android real-mode tests take the instrumentation argument `require_node=1`
  (CI and `native-verify.sh` pass it). A missing node then fails the test.
- `core_rpc_conformance` fails without a node.
- CI test jobs print their totals and fail below a floor, so an empty run
  cannot pass.
- The Slint UI harness needs `SLINT_EMIT_DEBUG_INFO=1`; set it in every
  done-command, as CI does.
- Poll with a deadline when a result arrives asynchronously, and fail with a
  message that names what never arrived.

## Measuring the loop

`scripts/sdlc-metrics.py` reports how healthy the agent-built, agent-reviewed
PR loop is: the AI-native SDLC playbook's indicators, DORA adapted to an
integration branch, and a few harness extras (CI flakes, runner failures). Each
metric prints its definition, source and whether it is measured or a proxy.

```bash
scripts/sdlc-metrics.py                        # last 7 days against the 7 before, as a table
scripts/sdlc-metrics.py --period month --json  # last 30 days against the 30 before
scripts/sdlc-metrics.py --period week --calendar   # this calendar week so far against last week
scripts/sdlc-metrics.py --since 2026-12-01     # explicit window; the comparison is the same length before it
scripts/sdlc-metrics.py --self-test            # canned gh output and a temp ledger; prints "self-test ok"
```

- The review period defaults to `week`. The default lives in one place, the
  `PERIOD_DEFAULT` constant, and `SDLC_METRICS_PERIOD=month` overrides it.
  `--period` overrides both, and `--since` overrides the period. `--since` and `--until` take a date
  or a full ISO time.
- Every run starts with `last metrics review: N days ago (period: week)` and
  adds `review due` when N is at least the period length (7 or 30). After
  reading the numbers, run `scripts/sdlc-metrics.py --mark-reviewed`; it appends
  `{"reviewed_at", "period"}` to `reviews.jsonl`.
- The script runs from any directory (git runs in the repository root) and stops
  if the base branch does not resolve. A `gh` call that keeps failing is retried,
  then skipped; the skip, and any truncated CI listing, shows as a `NOTE:` line
  and in `meta.collection_notes`.
- Per-run job and annotation detail of finished CI runs is cached for 24 hours in
  `api-cache/` beside the ledger, so a repeat run is quick. Detail is fetched
  newest run first, up to 1500 calls, so a cap cuts the oldest detail.
- Pushes to main are first-parent commits on `origin/main` (or `main` when there is no
  `origin/main`); use `--fetch` to bring it up to date.
- Runner-shortage detection is tested against real annotations in
  `scripts/tests/fixtures/ci-watch/`.
- A full run makes a few hundred `gh` calls (a PR view each, plus job and
  annotation lookups for failed or re-run CI), so it takes a few minutes.

The review ledger and its siblings live in
`$HOME/.cache/claude-code-review/ByteApps-graffito/` and are never committed:
`ledger.jsonl` (one JSON object per review), the empty `<pr>-<sha>` marker files
(counted as code reviews with unknown findings), `reviews.jsonl`, and an optional
`ci-watch.jsonl` with one `{"at","run","pr","outcome","paged":bool}` record per
triaged CI failure. Without it the triage metric reads "not yet recorded".

Add a review to the ledger after it runs:

```bash
scripts/sdlc-ledger-append.py --pr 153 --sha <full-sha> --kind key-review --verdict APPROVE
scripts/sdlc-ledger-append.py --pr 153 --sha <full-sha> --stdin < findings.json   # a /code-review JSON array
```

`--sha` must be the full 40-character lowercase commit id (`git rev-parse <ref>`); it is
required with `--stdin` (the PR's head may have moved since the
review); without `--stdin` it defaults to the PR's current head. A record already
in the ledger for the same (pr, sha or time, kind, level) is skipped; for key and
design reviews the verdict is part of the key too. `--at` takes an ISO 8601 time and is
stored as UTC; `--level` defaults to `medium` for code reviews and empty otherwise. `scripts/sdlc-ledger-backfill.py
FILE.jsonl ...` is a one-off that reads `/code-review` results and key-review
verdicts out of Claude Code transcripts and appends them the same way; it
prints counts only.

### Known limits

What a review found, or what is known to be crude, and was left for the weekly
review to show whether it matters. Fix an item when the numbers it touches start
driving a decision.

- A7 "Repeat mistakes" is crude: recurrence is a category seen in two or more PRs,
  and a gate counts as new when its text matches no older bullet. The ledger has no
  gate id per finding. When the gate list is younger than the window (it began on
  2026-12-19), every gate counts as added.
- A8 escapes are a text match on "fixes #N", "regression", a main-bug phrase or a
  `Revert` title. A fix that never names its origin is missed.
- Backfilled review records have `sha: null`, so review rounds (A2) count each
  timestamp as a round, and A1 falls back to authored dates for them.
- A reviewed sha that is gone from the PR (amend, rebase, force-push) counts as one
  round of rework, even for a pure rebase.
- `gh pr view` may return only the first commits of a very long PR; such a PR could
  read as having fewer commits than it has. Not measured.
- B1 counts first-parent commits on the local `origin/main` or `main`; a stale ref
  undercounts. B4 time to restore is PR-level while no push CI on the base fails.
- C2 reads annotations only; a runner loss that left none is missed, and jobs whose
  annotations were skipped or failed to fetch are reported apart, not counted.
- C3 (conflicts) is not recorded: GitHub keeps no merge-state history.
- The per-run cache holds finished runs for 24 hours; a run re-run inside that time
  is read from the cache until it expires.
- The backfill assigns markers to reviews greedily, earliest review first, so two
  reviews close together can swap which of two markers each gets. The PR is right
  either way. A prompt that names two PRs, or only a branch gh cannot map, is
  skipped as ambiguous.
- Job and annotation lists are read with `gh api --paginate`. A run whose job list
  cannot be read is left out of the CI detail metrics (C1, C2, B4) with a NOTE.

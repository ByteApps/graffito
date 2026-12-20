# Review: what a change must pass before it merges

This is the bar for a pull request into `native-ui`. See `DEVELOPMENT.md` for setup and `docs/TESTING.md` for the test suites. Mechanics of the emulator run are in `docs/native-verify.md`. The contract rules are in `docs/plans/native-ui-contracts.md`.

## 1. The merge loop

Each slice of work is its own PR into `native-ui`.

1. Run `scripts/host-check.sh` before every push. `scripts/hooks/pre-push` does it for you once `git config core.hooksPath scripts/hooks` is set.
2. Open the PR. Review it: code review, including a `/code-review` pass (section 2), design review for UI (section 3), key and encryption review where it applies (section 4), a `scripts/native-verify.sh` run on the emulator, and PR CI (section 5).
3. Handle every finding as in section 2's "When a review finds something", then re-run what the fix touches.
4. When CI is green, run `scripts/pr-merge-check.sh N`, then merge with:
   `gh pr merge N -R ByteApps/graffito --merge --match-head-commit <sha>`
   The sha pins the merge to the commit you reviewed.
5. Remove the merged PR's worktree with `wt rm <name>`. Each worktree keeps its own Rust build output (often 5-15 GiB), and about 45 of them filled the disk on 2026-12-19. `wt add` also reclaims merged worktrees' `target/`, and the host check refuses to build below 20 GiB free.

Push with an explicit target, `git push origin HEAD:<remote-branch>`. Never filter push output to nothing, and check `git status -sb` is not "ahead" before you say a fix is in CI.

Anything that merges into `main` or ships to testers is a maintainer decision. It is never automatic. The `Deliver` workflow (`.github/workflows/deliver.yml`) runs on every push to `main`.

## 2. Code review

Look at:

- **Correctness.** Does it do what the PR says, including the error and exit paths?
- **Contracts are additive.** A change to the bridge between shell and native UI only adds (a field with a default, a variant at the end, a new action or fixture). Each contract change is its own PR with a new file in `docs/plans/native-ui-contracts.d/`. A screen PR never edits `graffito-shell`, a fixture or a snapshot. See "Rules for changing a contract" in `docs/plans/native-ui-contracts.md`.
- **No secrets in logs.** No seed, key, passphrase or decrypted note text in `cb:` lines, logcat, errors or screenshots.
- **Tests that fail without the fix.** Revert the fix and check the new test goes red.
- **Test state comes from the shell.** Fixtures and `copy()` with named fields, never hand-built lists, and never a route assigned by hand.

Then run Claude Code's built-in `/code-review` at medium effort on the PR (`/code-review medium --include-nits <PR URL>`; give the full URL, since a bare number resolves against whatever repo the session started in). `--include-nits` matters: a broken CLAUDE.md or REVIEW.md rule is graded a nit and is otherwise left out. Run it from a worktree of the PR's branch, so the files it reads for context match the diff. It is an independent pass for correctness bugs, and its value is that it is independent: whoever briefed or wrote the change shares its assumptions. Use the max or ultra levels only when the maintainer asks.

### When a review finds something

The same loop for every reviewer: `/code-review`, `/security-review`, the design reviewer, the key and encryption reviewer, and a failed CI run.

1. **Check the finding before acting on it.** A reviewer can be wrong. Read the code it points at; if the finding does not hold, say why in the PR instead of changing code.
2. **Fix it where it belongs.** A finding on a key or encryption path (section 4) goes to the `key-crypto-implementer`, however small the fix: the in-place exception below never applies there. Otherwise a one- or two-line fix is made in place, and anything larger goes back to the agent that wrote the unit, with the finding and the file and line.
3. **Prove the fix.** For a code finding: add or tighten a test that fails without the fix, revert the fix once to watch it go red, and re-run `scripts/host-check.sh`. A design finding is proven by a new screenshot (section 3); a documentation finding needs only the corrected text.
4. **Send it back to the same reviewer.** Blockers and fixes are re-reviewed by the reviewer that raised them, until it approves. A note is applied if it is cheap; otherwise it is written down as a follow-up (a DESIGN.md defect, or the PR description) so it is not lost.
5. **Fix the source, in the same round.** The code fix makes this PR pass; the lasting fix is in whatever let the finding through, so the next brief, plan or change does not repeat it. Ask which layer should have caught it, and change that layer:
   - a check, lint or test: section 6;
   - the brief or plan the work started from (a rule the implementer was not given, a claim never checked against the code): the orchestration brief template the briefs are written from, or the plan;
   - the agent's own instructions, when every brief would need the same rule;
   - the guides: a word or control rule in [DESIGN.md](DESIGN.md), a missed design check in [DESIGN-REVIEW.md](DESIGN-REVIEW.md)'s learned checks, a review rule in this file.

   Record it in the PR description next to the finding, and add an entry to section 6's list for every source fix, whichever layer it changed (as CLAUDE.md requires). A finding that no layer could reasonably have caught says so in the PR.

Classes map across reviewers: `/code-review` and `/security-review` **important** counts as a blocker or fix, **nit** as a note, and **pre_existing** becomes a follow-up unless the PR made it worse. A finding rejected under step 1 closes when the reviewer agrees on re-review, or when the maintainer decides; it then no longer blocks.

Nothing merges with an open blocker or fix, or without the key and encryption reviewer's approval where section 4 applies.

## 3. Design review

For any UI change, run the `design-reviewer` subagent on a native-verify run directory. The agent is a generic user-level Claude Code agent of the maintainer's, not part of this repo (a contributor without it asks the maintainer to run it); it reads Graffito's profile in [docs/DESIGN-REVIEW.md](DESIGN-REVIEW.md). A check a review round missed goes into that profile.

Changes to [docs/DESIGN.md](DESIGN.md), the living design guide, get the same reviewer, whoever wrote them: the agent reviews the diff against the code and the plans, and the change merges only once it approves. UI work itself is usually written by the `design-implementer` subagent, which reads DESIGN.md and DESIGN-REVIEW.md first.

Findings come back as **blocker**, **fix** or **note**. UI work is done at zero blockers and zero open fixes. Every fixed blocker gets a screenshot of the state it fixed, at the largest font too.

The reviewer needs real flows, not only fixtures. Before any phone hand-test, run a scripted emulator walk-through on the real shell of every flow under test, and hand its ordered screenshots and the launcher icon to the reviewer. See "Design review" in `docs/native-verify.md`.

## 4. Key and encryption code

Any change to key material or encryption code, however small, is implemented by the `key-crypto-implementer` subagent and reviewed by the `key-crypto-reviewer` subagent before it merges. Both are generic user-level agents of the maintainer's; they read the path list below.

The paths:

- `notes-core/`
- `graffito-core/` (the seclabel module)
- `app-core/`: identity, derive, keyexport, passphrase, pqkeys, secret_file, seedqr, spending, and the compose and confirm signing paths
- `graffito-platform/`: keychain, data_protection, presence
- native code that stores or shows secrets

Split such work so the key or crypto edit is its own unit. Any diff that touches these paths gets the reviewer, whoever wrote it. If the reviewer is unavailable, the review waits and the change does not merge. It is never reviewed by a substitute.

## 5. CI

Workflow: `.github/workflows/ci.yml`. On a PR it runs:

| Job | What it proves | What it does not |
| --- | --- | --- |
| Core crates (Linux) | `notes-core`, `graffito-core`, `graffito-shell` (also with `uniffi`), `graffito-flows` and `app-core` tests pass, plus the Core RPC conformance test. | Anything that links the keychain or the Slint app. |
| Changed paths | Decides which of the app jobs the PR needs. | Nothing by itself. |
| Mac app (build + tests) | The Slint app builds and its tests pass, including `graffito-shell --features app` and `graffito-ffi` (including the contract test). | Signing, Keychain with a signed build, device behaviour. |
| iOS app (build) | The Slint app compiles for iOS. | That it runs. |
| Android app (build) | The Slint app builds for Android. | That it runs. |
| Native Android tests (4 shards) | The Compose UI against the real and fixture shell on an emulator, with a test count floor per run. | Real devices, the Apple UI, mainnet. |
| Native Android app | The APK builds and the shard results are complete and balanced. | Release signing. |
| Re-run Apple jobs after a runner shortage | Retries Apple jobs when the runner pool, not the code, failed them. | Code quality. |

What CI never covers: the SwiftUI app on a simulator (run `scripts/native-verify.sh`, see `docs/native-verify.md`), real hardware, and anything that needs a signed build.

Babysit every run to the end. A red run is not "probably a flake": read the failure, fix it, and add a gate (next section). A flake gets a gate too.

## 6. Every failure tightens a gate

When a PR fails CI, or comes back from code or design review, the fix is not done until the gate that should have caught it earlier is tightened too. That can be a test, a check in `scripts/native-verify.sh` or CI, a line in the design reviewer's rubric, or a rule in a worker brief. Each round should make the next one faster.

Gates added so far, newest first, with the failure that prompted each:

- A Welcome restore worker that panicked never answered, so Welcome stayed disabled until the app was killed; the boot check of the saved wallet had the same gap (a panicked probe or auto-unlock held every create). The key and encryption review of the fix (this PR) then found that a new integration test stored the BIP-39 "abandon" test vector with only `GRAFFITO_KEYCHAIN_MEMORY=1`, which `cargo test --release` ignores, so it would have replaced the developer's real saved wallet. Two rules: work whose answer a UI waits on must answer even if it panics (`Ctx::off_thread_answered`, `State::answer_welcome`; a boot check fails closed); and an integration test that reaches the keychain (stores, loads or deletes a secret, or starts a real driver) must force and assert the memory backend first (`force_memory_keychain()` and `memory_keychain_forced()`). `graffito-shell/tests/keychain_tests_force_memory.rs` checks every such function, and every `#[test]` in such a file, under `graffito-shell/tests`; `graffito-ffi/tests/driver_test_seams_off.rs` fails if the bridge sets either driver panic seam to anything but `false`.
- A self-test rewrote the real repository's config again (#142, 2026-12-20): `pr-merge-check.sh --self-test` builds scratch repos, and under the pre-push hook's `GIT_DIR` its `git init` set `core.bare=true` on the shared repo (its `remote set-url` lines could have rewritten `origin`). Self-tests that run git on scratch repos clear every `GIT_*` variable first, and `scripts/check-selftest-git-env.sh` (host check) runs each one with `GIT_DIR` on a decoy repo and fails if the decoy's config changes. Add any new git-using self-test to its list.
- A warning tested against a guessed log line, and `| grep -q` under pipefail (#142 review): the 429 warning matched `HTTP 429`, a string Gradle never prints at its default level (`Received status code 429 from server`) or under `--info` (`HTTP/1.1 429`), so it could never fire. Test any log-matching code against the tool's real output (captured, or the lines in its source), never a remembered one. That held twice over: the first fix dropped `HTTP 429` as dead, then run 50594783096 (#148) captured Gradle printing `Failed to get resource: GET. [HTTP 429: https://…]` for the redirected plugin download. A review finding about log text is checked against a captured log too. And `if ! producer | grep -q …` under `set -o pipefail` reads a SIGPIPE'd producer as "no match": read the output into a variable, then `grep -q … <<<"$var"` or `case`. Never `| grep -q` in a pipefail script (`scripts/pr-merge-check.sh` also paginates `gh api`, since `--json files` stops at 100). The two review passes disagreed on `--refresh-dependencies` after a 429 (the first said drop it to spare the server; the second said keep it). The evidence decided: Gradle caches a failed resolution, and #135's retry without the flag replayed that miss in 3 s. So every retry refreshes. When reviewers disagree, the PR records the evidence that settled it. A third pass found the budget arithmetic itself fragile (the fourth attempt almost never fit, and the job's 60 min could still cancel the shard). The loop is now plain: three attempts, waiting 1 then 2 min, about 25 min at worst when the retries are slow refresh builds, with the step capped at 30 and the shard job at 100; and only Gradle's "What went wrong" summary decides whether a failure is a download, since `--info` logs repository probing that also matches. When review passes keep finding edge cases in one mechanism, simplify the mechanism instead of patching it again. A fifth pass found the retry logic untested and its timeouts guessed: the loop now lives in `scripts/gradle-build-retry.sh`, whose `--self-test` runs the classifier over a captured 429 log (`scripts/tests/fixtures/gradle/`, from run 50594783096) and constructed compile-error and cache-miss logs, and the 3-attempt schedule against a fake gradlew with a stubbed sleep (host check and CI). Step and job limits come from a measured green run (50615356169: UniFFI 3 min 11 s, Gradle 2 min 42 s, system image 43 s, emulator 14 min 19 s, ~21.5 min whole), not an estimate. A fourth pass re-raised the refresh question with no new evidence; a finding that reverses a recorded, evidenced decision needs new evidence to reopen it.
- A merge GitHub refused (#141, #142): a PR that changes `.github/workflows/*` cannot be merged by a token without the `workflow` scope once its base has moved on, because GitHub would have to write new workflow contents. Run `scripts/pr-merge-check.sh <pr>` before `gh pr merge`; when it says the base changed a workflow file since the branch split, merge the base in, push, and merge after CI is green.
- DESIGN.md's known-defects list was a numbered Markdown list (2026-12-19). GitHub renumbers it from 1, so after deletions the number a PR or a test comment quoted ("defect 4") no longer matched what readers saw. Defects now carry stable labels (D1, D3, …) that are retired, never reused, and `scripts/check-design-defects.py` (host check and the Linux CI job) fails on a numbered item, a duplicate label or a stale "next unused label".
- The emulator's System UI crashed during a launch on #138 (a docs-only change): `KeyboardFlagsTest.theWindowsAreExcludedFromAutofill` threw `IllegalStateException: No compose hierarchies found in the app` from inside `waitUntil`, with `com.android.systemui` killed and "Activity pause timeout" in the log. A test that launches a fixture and waits for a tag now goes through `launchMainAwaiting` (`LaunchRetry.kt`): both that error and a timeout count as "not yet", and a miss closes the scenario, wakes and unlocks the device and relaunches, up to 3 launches. `scripts/check-bare-launches.sh` (host-check, CI, native-verify) stops a bare `ActivityScenario.launch<MainActivity>`; a launch that cannot use the helper says why with `// bare-launch-ok:`.
- `keychain::is_synced` honoured only the forced stub, not `GRAFFITO_KEYCHAIN_MEMORY=1`, so a test process that set only the env switch made a real keychain query on every boot, and through it `load_secret_gated` and `reveal_secret` too (the key and encryption reviewer caught it). `is_synced` now checks `mem_keychain_enabled()` like the identity and RPC-credential store, load and delete functions; `load_secret_gated` and `reveal_secret` are covered through `is_synced` and `load_secret_protected` (`icloud_available` is not a keychain call). `graffito-platform/tests/mem_keychain_env.rs` drives every one of them with only the env switch set, in its own binary so the force cannot mask it, and fails at the first real-backend call. CI's Mac job now runs `cargo test -p graffito-platform`, which no CI job ran before.
- A process-wide test keychain leaked a key between unit tests, and a wait read a default view (2026-12-19: `Wave1Tests`' real create and dice tests logged `cb: door-create refused saved-wallet`. An earlier import had left its key in the one in-memory keychain every unit test shares, and the tests' boot-check wait passed on the default `createGuardPending = false` before startup had published, so the create went in while the probe was pending. The UI tests passed because each launch is a new process and taps come later). `startReal` now removes any saved key through the shell's own `ResetIdentity` before each real app starts, the boot-check wait first waits for a field only startup sets, and `acceptTermsIfShown` fails by name if a key is still there. A test that saves a key never relies on a fresh process, and a wait on a view flag never trusts the default view.
- A test helper set the route by hand instead of dispatching the real action, which hid an exit path (pending-mnemonic: Back to Welcome kept the staged phrase; the key and encryption reviewer caught it). A test of a navigation or exit path dispatches the real action (`UiAction::NavBack`, the door, the confirm), never assigns `screen` or the route directly. Implementer briefs say so.
- Pushes skipped part of the host set (the modal-fixture gate in #128 and stale fixture snapshots in #125), and a hand-typed zsh loop "ran" the set with every command "not found". The set now lives in `scripts/host-check.sh` (step exit codes plus a passed-test floor), and `scripts/hooks/pre-push` runs it on every push once `git config core.hooksPath scripts/hooks` is set (#129). Read the emulator verdict before pushing, and never chain a push with a verify run.
- An Android shard failed after 14 minutes with no test named in the log (W6). `junit-totals.py` now names every failing test as an `::error` annotation and exits 1, so `--log-failed` shows it (#129).
- Network flakes outside the retry patterns: a Gradle wrapper download "Connection refused", "was not found in any of the following sources", and a signature-repo fetch that could not reach github.com. The Gradle retry now matches connect errors too, and that fetch retries (#129). Every failure, flake included, gets a fix like these.
- Black screenshots of capture-protected screens (read path, #89 round 1). Screenshot tests use an unbound `SecureWindow`, and native-verify fails a near-uniform shot.
- Text cut off at the largest font (#89 rounds 1-2). Largest-font screenshots are mandatory per screen, and a test asserts no text overflow at font scale 2.
- A filter bug that was really hand-built test state (#89). Test and screenshot states come from shell fixtures, changing only named fields with `copy()`. Never hand-assemble lists.
- 112 of 152 shell tests never ran in CI (#93). CI now runs `graffito-shell --features app` (in the Mac job, because the feature does not build on Linux), and test jobs print their totals.
- A CI job with no test count (#90). Test jobs print totals and fail below a floor, so an empty run cannot pass.
- Debug Mac builds shared the real data and Keychain (#92). A Debug build now refuses to start without an explicit opt-in.
- A warning scrolled out of a fixed-height dialog at the largest font (the Wave 3 reset dialog; the truncation check could not see it). The overflow check also flags dialog text outside its scroll viewport.
- A dialog with two commit buttons dropped a pasted field on Save (Wave 3 rename contact). One Save commits every field, with a test.
- A blocker fix was verified only in code (Wave 3 round 2: the rename dialog's invalid-key state had no shot). Every fixed blocker gets a screenshot of the state it fixed, at the largest font too.
- Two screenshots of the same state under different names (Wave 3 contacts and contacts-recent). Duplicate captures now fail the pass.
- A tap right after typing hit the keyboard instead of the button (F02, then `WaveThreeScreensTest.customNodeRow...`). Screen tests click through `settledClick` (keyboard settled, scrolled into view, bounds still). For a flake that only passes when it wins a race, make it lose the race on purpose first, so the fix is proven and not waited out.
- A liveness check could not see other processes (a sandboxed `kill -0` called a live verify run's lock dead). The lock now uses a heartbeat file (#99).
- An error, or the reason for a disabled main button, sat in the page body, below the fold at large fonts or with a section open (Wave 4 Confirm and Compose, caught by the duplicate-screenshot gate). Such text goes in the bottom bar next to the button.
- A test skipped itself locally without a CI-only env var (the Slint UI harness needs `SLINT_EMIT_DEBUG_INFO=1`). native-verify now runs it with the same env as CI (#107). Worker done-commands must too.
- A test failed in CI with no reason (a wait timed out). Wait on the outcome line, fail with its message, and keep the device log (#105).
- The test environment differed between local and CI (CI's Core 29.0 node refused a multi-recipient note that the local 31.1 node accepts). The CI node is pinned to the same relay policy, and the version is in the log.
- A CI condition matched a list of outcomes and missed the real one (#109: a runner shortage came back as "cancelled" and the re-run was skipped). Condition on "not success" and let the step check the evidence.
- A local command blocked forever on a missing device (`adb -s <serial> ...` waits for it). Never address a device you did not start, and confirm a background run actually started (check its log) before waiting.
- A merge was refused for the token's missing `workflow` scope (#110). When the base changed `ci.yml` after a PR branched, merge the base into the branch locally and push over SSH first, so GitHub's merge writes no new workflow file. Order PRs that touch `ci.yml` one at a time.
- Two tests shared state on a node that keeps it for the run (#113: Wave 5B's 330-sat note marker on the key every real-mode class imported broke Wave 4's exact-balance wait; local subsets never ran both). Use one key per real-mode class, claimed through `RealEnv.claimKey`, which fails the run by name on a reuse. Run a new real-mode class locally together with the existing ones before the PR.
- A Speed up that vanished, and a Core refresh that failed after one, both in the shipping app (#112, found by Wave 5A's regtest test). The app logs why a pending note cannot be sped up (`cb: note-bump refused`), and native-verify keeps the device log locally too (`logs/device-logcat.txt`).
- A test no gate ran (graffito-ffi's fixture count sat at 67 while the shell had 69, then 77: CI's Core crates job skipped the crate, and local subset runs skip native-verify's rust step). CI's Mac job now tests graffito-ffi (#113; it links the keychain, so it does not build on Linux, which the first try missed). A crate with tests must be in some CI job that can build it. A wave that adds fixtures runs the rust step before its PR.
- A test passed only on one toolchain (graffito-ffi's `tests/contract.rs` looked for rlibs next to its executable; cargo on stable 1.100 moved each unit into `build/<pkg>/<hash>/out/`, so CI found none while the pinned 1.96.1 passed). Fixed in #115 by searching both layouts. CI's Mac job runs the full crate on stable, so a layout or toolchain drift fails a PR instead of a local upgrade.
- CI on native-UI PRs crept from 5-14 min to 40-65 min unnoticed: one job ran the whole emulator suite (about 250 tests, 44 min) and every failure re-ran all of it. It is now 4 class shards (#117, 20 min wall clock), balanced by measured seconds in `scripts/android-test-shard.py`, and the required check fails unless every class reported results. Refresh `MEASURED` with `--timings` on a run's JUnit artifacts only when the same shard is the slow one in two runs in a row. Hosted runners vary: the same planned 910 s ran from 860 to 1214 s of instrumentation in one run (#137), and the slow shard moved between runs, so one uneven run is runner speed, not drift.
- A shell change broke the root crate's `core_rpc_wiring_contract` (it walks `graffito-shell/src/app`) and the implementer never saw it: the done-command ran only `cargo check --bin graffito`, not the root lib tests. Any brief that touches `graffito-shell/src/app` includes `cargo test --locked -p graffito --lib` in its done-command.
- graffito-ffi `real_tests` flaked twice: a positive "the listener heard section X" was read the instant `wait()` saw the state, but the callback for that publish lands later. A positive assertion on asynchronous delivery polls with a deadline (`heard_soon`). Only a "was NOT delivered" check reads immediately.
- The phone test kit sent the tester to screens that don't exist (a Settings path, Network on the import screen, a "Contacts" screen), written from memory of the Slint app instead of from the native UI. Every step in a hand-test script names the path as the native screens label it, checked against the Kotlin source (or walked on the emulator) before it goes to the tester.
- The first phone hand-test found five bugs no review caught, because the design reviewer only ever saw fixture screenshots, one window at a time, with no real shell, no network and no flow. Before any phone hand-test, run a scripted emulator walk-through on the real shell of every flow under test (real typing, the scanner from every place it opens including inside sheets, Save and Cancel). Its ordered screenshots plus the launcher icon go to the design reviewer, and one real testnet4 network call runs from the emulator.
- Save on Add external wallet froze for 30 s a tap on a real phone: the funding scan ran on the shell thread (copied as-is from the Slint app), and no native test ever made a real network call, so the first real HTTPS request happened on the phone. The error also dropped reqwest's cause, and the `cb:` log never reached logcat. Gates: no network call on the shell thread (a flow test with a slow mock transport checks the screen stays live); transport errors keep their source chain; one real-network smoke on a device or emulator before a phone hand-test.
- The scanner opened under the compose options sheet on a real phone: the scanner was a composable in the activity window, and every sheet or dialog is its own window above it. Tests only opened the scanner from full screens. An overlay that can be opened from inside a sheet or dialog gets its own window, and a test opens it from inside a sheet and clicks its controls.
- Import-screen word chips showed "..." and "·" on a real phone: the shell sent a display string built for Slint, and Android split it on spaces; no test looked at the chips' text. A view field a native UI parses must be structured (a list, not a formatted line), and the import test asserts every chip is a word-list word.
- A full disk stopped verify runs three times in a day. Preflight now reclaims merged worktrees' `target/` itself (#106).
- A gate rule was too broad for a new pattern (the overflow gate treated a scrolling bottom sheet like a dialog). Narrow it with a self-test for both sides and a mutation run, never an allow-list entry.
- A CI job's trigger condition was never exercised (#101's re-run job skipped its first real shortage: `needs` reported failure, not cancelled). Test a workflow job's `if:` against the event that should fire it, not only its script body.
- A protocol change met an older copy of itself (#99's heartbeat lock read a pre-heartbeat holder's age as staleness and broke into a live run). An absent heartbeat now means "older holder", so wait (#103). Any change to a cross-worktree protocol must handle the old side.
- A gate test skipped where its precondition was missing (Wave 4's write-path test had no node in CI). CI and native-verify pass `require_node=1`, and a missing node fails instead of skipping.
- A truncated emulator system-image download (0 tests, #101's first run). CI installs the image with retries before the emulator step.
- An APK install that failed before any test ran ("Can't find service: package", #133's shard 1): the emulator had booted but its package service was not up. The emulator script waits for `adb shell pm path android` (180 s cap) and fails by name.
- A dependency download outage failed the required check with zero tests run (twice in one day). CI builds the APKs first and retries download failures only (#98). Workflow shells here are `bash -e` without pipefail: set it before piping a command whose status matters.
- A merge was refused as "base branch policy prohibits" with the required check green (#94): stale cancelled or failed runs on the head. Merge `native-ui` into the branch locally, push, and let CI run fresh.
- Two verify runs at once (two workers' pgrep checks raced). `native-verify.sh` holds a machine-wide lock, and a later run waits.
- A full disk failed a build deep in cargo (370 MiB free). Preflight fails below 20 GiB free and names the biggest target dirs.
- A push that failed quietly after a 701 s PASS (2026-12-19; also 2026-12-18): the remote drops the idle connection during a cold build. A host check over 300 s now aborts the push on purpose with "push again"; the build is warm by then.
- Shards drifting to 19 vs 31 minutes (#134, 2026-12-19): `MEASURED` in `scripts/android-test-shard.py` had shipped empty in #117, so every class was planned on a guess. The planner now refuses to run when `MEASURED` covers under 80% of the classes, and warns by name for any class it is missing.
- A Gradle retry that could not recover (#135's shard 1): the plugin portal missed the Kotlin compose plugin once, and attempts 2 and 3 replayed Gradle's cached miss in 3 s each. Retries now run with `--refresh-dependencies`. That was not enough: #139's retries of the same plugin still failed in 3 s, so a retry now also stops the Gradle daemon first and runs with `--info`, and a failed retry prints the plugin's repository lines. Those lines named the cause on #141: Maven Central answered HTTP 429, rate limiting the runner, and Google's repository does not carry the plugin. Retries now wait 1 then 2 minutes over three attempts, and the warning says when a 429 was seen (on retries only: attempt 1 runs without `--info`, and Gradle prints no 429 line at the default level).
- A shard held for 32 minutes after its 67 tests passed (#135's shard 2): the emulator did not exit after the action's `emu kill`, and the step waited on it until the job limit cancelled it. The emulator script now stops the emulator itself (force-kill after 30 s) and exits with the tests' status, and the step has a 40-minute limit.
- A docs-only PR failed on `GateSelfTest`'s largest-font launch (#138): `settings put system font_scale` reached the app after the activity launched, and one 30 s wait on that activity never saw the new scale. The helper now waits in 10 s rounds and relaunches, up to three times. The same run's `::error` gave only the exception; `junit-totals.py` now puts the test name in the message too, so `--log-failed` shows it.
- A pre-push host check in a fresh worktree filled the disk completely, the push failed and no command could run (2026-12-19): the floor and the reclaim lived only in native-verify. `scripts/ensure-disk-space.sh` now runs in the host check (so on every push), in native-verify's preflight and in `wt add`.
- A push silently failed (#93: the local branch was `agent/...`, the remote `native-ui-...`, so a bare `git push` refuses, and a grep filter hid the error). Always push with an explicit `HEAD:<remote-branch>`, never filter push output to nothing, and confirm `git status -sb` is not "ahead" before saying a fix is in CI.

## 7. Before the cutover to `main`

The cutover merges `native-ui` into `main`, which ships to testers (section 1), and it is the maintainer's call. Before it, run Claude Code's built-in `/security-review` on the whole `native-ui` diff against `main`. The command reviews the current branch's pending changes and takes no base argument, so run it from a worktree on a branch made from `native-ui` whose upstream is `origin/main` (`git branch --set-upstream-to=origin/main`), and check its summary names the port's changes, not one slice. It covers what section 4 does not: exported Android components and intents, file permissions, what reaches logs, network handling, and the QR, deep-link and paste input that reaches the shell. Its findings go through the loop above; any finding on a key or encryption path goes to the section 4 pair.


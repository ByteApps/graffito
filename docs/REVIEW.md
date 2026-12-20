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

First run `scripts/gather-gates.sh` and read every entry: they are the rules learned from past failures (section 6).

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

   Record it in the PR description next to the finding, and add a file to `docs/gates.d/` (section 6) for every source fix, whichever layer it changed (as CLAUDE.md requires). A finding that no layer could reasonably have caught says so in the PR.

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

- Note encryption, seeds and key derivation: `notes-core/`
- The security labels: `graffito-core/src/seclabel.rs`
- `app-core` (identity, derive, keyexport, passphrase, pqkeys, secret_file, seedqr, spending, pgp_import for key import, psbt_build and psbt_finalize for what gets signed and checked after signing, compose and confirm for the signing paths, and the label contract test): `app-core/src/identity.rs`, `app-core/src/derive.rs`, `app-core/src/keyexport.rs`, `app-core/src/passphrase.rs`, `app-core/src/pqkeys.rs`, `app-core/src/secret_file.rs`, `app-core/src/seedqr.rs`, `app-core/src/spending.rs`, `app-core/src/compose.rs`, `app-core/src/confirm.rs`, `app-core/src/pgp_import.rs`, `app-core/src/psbt_build.rs`, `app-core/src/psbt_finalize.rs`, `app-core/tests/security_label_contract.rs`, `app-core/src/mixed.rs` (spending-key derivation for mixed sends), `app-core/tests/entropy.rs`, `app-core/tests/entropy_bip39.rs`, `app-core/tests/common/entropy_battery.rs` (the entropy tests; `notes-core/` already holds its copies), `app-core/src/store.rs` (`unlock_note`)
- `graffito-platform` (keychain, data protection, presence, the Android backend): `graffito-platform/src/keychain/`, `graffito-platform/src/data_protection.rs`, `graffito-platform/src/presence.rs`, `graffito-platform/src/android.rs`
- Shell code that holds, stages, redacts or shows secrets (seeds, dice entropy, the staged recovery phrase, the gated keychain load, identity reset, private keys, import): `graffito-shell/src/secret.rs`, `graffito-shell/src/app/screens/private_keys.rs`, `graffito-shell/src/app/screens/backup_words.rs`, `graffito-shell/src/app/screens/import_key.rs`, `graffito-shell/src/app/screens/dice.rs`, `graffito-shell/src/app/screens/onboarding.rs`, `graffito-shell/src/app/screens/entropy_source.rs`, `graffito-shell/src/app/screens/quantum_keys.rs`, `graffito-shell/src/app/driver.rs`, `graffito-shell/src/app/screens/modals.rs`, `graffito-shell/src/app/screens/quiz.rs`, `graffito-shell/src/app/screens/account_picker.rs`, `graffito-shell/src/app/screens/settings.rs`, `graffito-shell/src/view/private_keys.rs`, `graffito-shell/src/view/backup_words.rs`, `graffito-shell/src/view/import_key.rs`; also the code that persists the key and signs with the tweaked seckey: `graffito-shell/src/app/screens/ui.rs`, `graffito-shell/src/app/screens/coins.rs`, `graffito-shell/src/app/screens/compose.rs`, `graffito-shell/src/app/screens/sweep.rs`; `graffito-shell/src/app/mod.rs` (`activate()` stores the seed; `pending_mnemonic`, the ML-KEM secret cache and `clone_fields`), `graffito-shell/src/app/boot.rs` (the launch path makes no keychain call), `graffito-shell/src/scan.rs` (`import_key` on a scanned payload), and the tests that hold the secret rules: `graffito-shell/src/app/pending_mnemonic_tests.rs`, `graffito-shell/tests/keychain_tests_force_memory.rs`, `graffito-platform/tests/mem_keychain_env.rs`, `graffito-ffi/tests/driver_test_seams_off.rs`
- The bridge that hands secrets to the native front ends, and the Slint app (`load_secret_gated`): `graffito-ffi/src/lib.rs`, `graffito-ffi/src/real.rs`, `graffito-ffi/src/app.rs`, `src/lib.rs`
- Apple native, including `AppModel.isSecure`, which decides which screens get capture protection: `apple/Graffito/RedactedSecret.swift`, `apple/Graffito/PlatformHost.swift`, `apple/Graffito/AppModel.swift`, `apple/Graffito/Screens/BackupWordsScreen.swift`, `apple/Graffito/Screens/ImportKeyScreen.swift`
- Android native, including `SECURE_ROUTES` and `isSecureRoute`, which decide which screens get capture protection: `android/native/app/src/main/java/com/byteapps/graffito/RedactedSecret.kt`, `android/native/app/src/main/java/com/byteapps/graffito/CaptureDefault.kt`, `android/native/app/src/main/java/com/byteapps/graffito/AndroidPlatformHost.kt`, `android/native/app/src/main/java/com/byteapps/graffito/ui/SecureWindow.kt`, `android/native/app/src/main/java/com/byteapps/graffito/ui/GraffitoRoot.kt`, `android/native/app/src/main/java/com/byteapps/graffito/ui/screens/KeyExportScreens.kt`, `android/native/app/src/main/java/com/byteapps/graffito/ui/screens/KeyScreens.kt`, `android/biometric/WindowSecure.java`, `android/biometric/BiometricBridge.java`
- The gate itself, because a PR that edits it could switch it off (the workflow runs the base's copy, so an edit takes effect only after it merges): `scripts/key-paths.txt`, `scripts/check-key-review.py`, `.github/workflows/` (the gate is `key-review.yml`; any workflow could run or replace it)

`scripts/key-paths.txt` is the machine-readable form of this list (one pathspec per line), and it is the source of truth. This list names the same paths, and `scripts/check-key-review.py --lint` fails when the two differ: a path added to one is added to the other. The list is by file because a new file does not match until it is added: when you add a file that stores, derives, stages or shows a secret, add it to both.

When the reviewer approves a commit, the author adds a line `Key-Review: <full 40-hex sha of the reviewed commit>` to a commit made after the review, on the PR branch (an empty commit is fine). The gate is its own workflow, `.github/workflows/key-review.yml`, with the required check context **Key review recorded**. It runs on `pull_request_target`, which executes the BASE branch's workflow and scripts, so a PR cannot edit or delete its own gate; it checks out the base tip, fetches the PR's commits as git objects only and runs `scripts/check-key-review.py` from the base on them. No PR code is built, run or imported, and its token is `contents: read`. The one exemption is the cutover PR itself (head `native-ui` in this repository, not a fork, base `main`), which prints that section 7's security review covers it. The check (path matching ignores case (git output is decoded losslessly, so a name that is not UTF-8 is gated, not a crash), and a `dir/` entry also matches the bare path `dir`, which is what a directory replaced by a symlink or submodule (gitlink) looks like; file identity is the mode plus the object id, so a file that becomes a symlink or gains the executable bit differs):

- lists the key-path files the PR changed (`git diff --no-renames` from the merge base with the base branch);
- takes as reviewed commits the trailer shas that are commits of `origin/<base>..HEAD` (reachable from the head, not from the base). A trailer naming an older commit cannot approve a deletion or a rollback, and another PR's trailer that reached the branch through a merge of the base does not count;
- passes when ONE reviewed commit matches the PR head for every changed key file (same mode and content, or absent for a deletion), in any order. The files that commit itself changed relative to the base count too: a file it changed that a later commit put back to the base's content is a mismatch (a partial revert is not what was reviewed). Files that each match a different reviewed commit are not a state anyone reviewed together, so a merge of two reviewed branches needs a trailer naming the merge. Otherwise it fails, names the closest reviewed commit and the files that differ, and a review of the current content is needed;
- fails a key file that the base changed too since the merge base (unless the base's version equals the PR's) ("native-ui changed `<file>` too"): GitHub merges the head into the current base, and that merged file is a version nobody reviewed. Merge the base into the branch, get the merged content reviewed and add a trailer for it. The merge base then moves and the case clears.

Scope and limits of the gate:

- **Bootstrap.** A `pull_request_target` workflow runs only once it is on the PR's base branch, so the PR that introduces `key-review.yml` is not gated by it (its author runs `scripts/check-key-review.py --base origin/native-ui --head HEAD` by hand). The first PR after it merges is the first one gated. After merging, add "Key review recorded" to the `native-ui` ruleset's required checks.
- **`main`.** `main` has no copy of the workflow until the cutover, so PRs into `main` are not gated before then. Section 7's security review covers the cutover; after it, `main`'s copy gates PRs into `main`. If the base branch has no checker, the run says so and applies no gate.
- **Re-runs.** The workflow runs on `opened`, `synchronize`, `reopened` and `edited`, and EVERY event runs the checker: a title or body edit cannot turn a red gate green, because there is no path through the job that succeeds without the checker, other than "the base has no checker". It costs seconds of git plumbing. `scripts/check-key-review.py --lint` enforces this on `key-review.yml` (no `if:` other than an event test, no `continue-on-error`, every `exit 0` marked `# no-checker`, both events invoke the checker, actions pinned by sha, `contents: read`). `concurrency` cancels an older run for the same PR.
- **The base moves, and the merge queue.** The PR check fetches the base branch's tip when its run starts (and prints it next to the sha the event carried), but the base can move after the green run. `native-ui` has a merge queue (method MERGE), and the queue is the answer: it re-merges each PR against the newest base, and the same `Key review recorded` job in `key-review.yml` (its `merge_group` step) re-checks there. It takes the checker from the queue's `base_sha`, never from the queued code, walks the queue branch's first-parent chain (one merge commit per queued PR) and runs the FULL check per PR, with the state that PR merged into as its base and the PR's tip as its head. The PR's own commits, trailers included, are in that range with the MERGE method, so the full check is valid there; a both-sides-only check would be weaker (it would skip the trailer and one-reviewed-commit rules, which cost nothing to re-run) and, run against the whole queue range, could not tell which side changed a file. A key file the base changed since the PR's check fails the queue run ("native-ui changed `<file>` too"; the PR then merges the base in, gets the merged content reviewed and re-queues). Two queued PRs that edit the same key file fail the second one the same way. The queue also checks the merge result itself: every key path the merge commit changes against the state it merged into must be one the PR changed, with exactly the PR's content. PR mode alone cannot close this hole (a rename on the base can carry a PR's edit of a non-key file into a key path, and a PR check sees only its own diff); the queue does. An edit made inside the merge commit fails the same way. A queue commit that is not a merge of one PR (squash or rebase method) fails the run, not passes it. `merge_group.base_sha` is the target branch's head or the head of the previous queued group; the walk starts from it either way. Without a queue (a direct merge, or `main` before it has one) the limit stands: the base can move after the green run.
- **One workflow, one context.** The `Key review recorded` job is a single job in `key-review.yml`, triggered by `pull_request_target` and by `merge_group`, with event-conditional steps. There is no second job of that name in another workflow, so no skipped same-named twin exists. Make that one context required on `native-ui` (and `main` once it has the workflow). **Do once, before making it required, on a throwaway PR:** (1) change a key path without a trailer and confirm the context is red; (2) re-run the unrelated CI jobs and confirm the PR stays blocked; (3) add a workflow job named `Key review recorded` that always passes, on the PR branch, and see whether it unblocks the merge. If it does, a same-named job from the PR's own workflows can stand in for the real one; the options are an organisation "require workflows" rule (availability unknown) or recording the limit: the gate catches forgotten and stale reviews, not a deliberate spoof; (4) add the trailer and confirm green. Record the outcome in the PR.
- **Merge method.** The repository allows merge commits only (squash and rebase are off), and the queues on `native-ui` and `main` use the MERGE method. That is what keeps the trailer range (`base..head`) and the per-PR queue walk valid: a squash or rebase would rewrite the reviewed commits' shas. Do not turn either on without redoing this section.
- **The cutover.** `main` has no checker or `key-paths.txt` until the cutover merge lands, so `main`'s queue run before then prints "key-review gate NOT applied" and exits 0: the cutover itself is not gated by this check. Section 7's security review covers it, and the merge method is decided there (one merge commit keeps the review records). From then on `main`'s own copy gates its queue. The queue walk is per merge commit, not per PR, and does not know a PR's head ref, so a queue run on `main` has no cutover exemption.
- **Open item: key state out of `mod.rs`.** `graffito-shell/src/app/mod.rs` is listed whole because `activate()` stores the seed and the file also holds `pending_mnemonic`, the ML-KEM secret cache and `clone_fields`, which makes nearly every shell PR wait on the key reviewer. Follow-up, not done: move `activate`, `clone_fields`, the `pending_mnemonic` helpers and the ML-KEM cache into a listed `graffito-shell/src/app/key_state.rs`; add a `--lint` rule that fails on `keychain::(store|load|reveal|delete)_secret`, `store_secret`, `tweaked_seckey`, `pending_mnemonic =`, `generate_mnemonic` or `derive_spending_key` in non-test production files that are not on the key list, with a marked exception per line; then unlist `mod.rs`.
- **Dependencies.** `Cargo.lock` and the root `Cargo.toml` are not key paths. A dependency bump that swaps a crypto crate goes through the normal review, plus the Dependabot and dependency-graph checks. That is a deliberate scope choice.

A rebase changes every sha, so the old trailers no longer name commits of the range: after a rebase add a new trailer naming the rebased commit (same content, so the reviewer need not look again). The check cannot prove the review happened; it catches a forgotten review and an edit after one. `scripts/check-key-review.py --lint` (host check and the CI Core crates job) fails when this list and `scripts/key-paths.txt` differ or a listed path does not exist.

The check does not cover pushes straight to `native-ui` or `main`, and no hook enforces it: merges follow section 1. The cutover range (`native-ui` into `main`) holds key changes that merged before trailers existed, so section 7's security review covers it, and the cutover's merge method is checked then.

Split such work so the key or crypto edit is its own unit. Any diff that touches these paths gets the reviewer, whoever wrote it. If the reviewer is unavailable, the review waits and the change does not merge. It is never reviewed by a substitute.

## 5. CI

Workflow: `.github/workflows/ci.yml`. (The key-review gate is its own workflow, `.github/workflows/key-review.yml`, section 4.) On a PR it runs:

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

Before reviewing or implementing, run `scripts/gather-gates.sh` and read every entry. They are the rules learned from past failures, and they bind like the rest of this file.

When a PR fails CI, or comes back from code or design review, the fix is not done until the gate that should have caught it earlier is tightened too. That can be a test, a check in `scripts/native-verify.sh` or CI, a line in the design reviewer's rubric, or a rule in a worker brief. Each round should make the next one faster.

Every failure gets a new file in `docs/gates.d/`, named `YYYY-MM-DD-NN-slug.md` (a real date, slug `[a-z0-9-]`), holding one line: what failed, the gate that now catches it, and the PR where known. One file per entry means two PRs never edit the same lines. Entries sort by the full file name, so two PRs that pick the same NN on the same day are harmless and order by slug. Never edit another PR's file. Read the list with `scripts/gather-gates.sh` (newest first) or `ls -r docs/gates.d`; `scripts/gather-gates.sh --check` runs in the host check set and in CI. Migrated entries dated 2026-12-19 and 2026-12-20 keep the order of the old list, and most of their dates are approximate.

## 7. Before the cutover to `main`

The cutover merges `native-ui` into `main`, which ships to testers (section 1), and it is the maintainer's call. Before it, run Claude Code's built-in `/security-review` on the whole `native-ui` diff against `main`. The command reviews the current branch's pending changes and takes no base argument, so run it from a worktree on a branch made from `native-ui` whose upstream is `origin/main` (`git branch --set-upstream-to=origin/main`), and check its summary names the port's changes, not one slice. It covers what section 4 does not: exported Android components and intents, file permissions, what reaches logs, network handling, and the QR, deep-link and paste input that reaches the shell. Its findings go through the loop above; any finding on a key or encryption path goes to the section 4 pair.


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

**Stop rule for plan and tooling PRs** (maintainer's decision, 2026-12-20). It covers a PR that changes only plan documents under `docs/plans/` (other than `native-ui-contracts.md` and `native-ui-contracts.d/`) or standalone internal tools that no build, CI job, gate, review check or release step runs. It never covers CI, gate, merge-check, verification, release, store or signing scripts, any section 4 key path, app code, the bridge contract, a plan for CI, gates, merge checks, verification, delivery, release or store work (`ci-pull-requests.md`, `continuous-delivery.md`), or anything that ships to testers. A plan for key or encryption work (`docs/plans/security-2026-12/`, or a plan for a section 4 path) is covered only after the key and encryption reviewer has approved the plan; its open findings go to that reviewer again with the diffs that build it. The files the rule itself asks for (the one `docs/gates.d/` entry that records the PR's own fixed findings, an Open findings section, a tool's Known limits list or doc) do not take a PR out of scope; a PR that adds any other gate entry is not covered.
For a covered PR, and for its deferred `/code-review` findings only, this replaces the open-blocker-or-fix clause of the "nothing merges" line above, steps 4 and 5 of "When a review finds something", and section 6's gate-entry timing (a deferred finding gets its entry when it is fixed). The key and encryption reviewer's approval still gates the merge. Other reviewers (design, key) keep their rules. Once three `/code-review` rounds have run, the PR may merge when round 3, or a later round, finds nothing that would change a maintainer decision or a stored format. Nits, pre-existing findings and important findings that change neither may be deferred; a finding whose grade is disputed goes to the maintainer. Every remaining finding is written where the next worker will read it: an "Open findings" section in the plan document itself, or a "Known limits" list in the tool's doc. It is fixed when the planned step is built or the tool is next touched. The PR that builds a planned step goes through that plan's Open findings item by item, fixes each one or says in the PR why it stays, and removes the closed ones; likewise a later PR that touches the tool goes through its Known limits list item by item, and fixes each one or says in the PR why it stays, before the stop rule applies to it. A deferred finding gets its `docs/gates.d/` entry when it is fixed, not when it is deferred.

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

Before reviewing or implementing, run `scripts/gather-gates.sh` and read every entry. They are the rules learned from past failures, and they bind like the rest of this file.

When a PR fails CI, or comes back from code or design review, the fix is not done until the gate that should have caught it earlier is tightened too. That can be a test, a check in `scripts/native-verify.sh` or CI, a line in the design reviewer's rubric, or a rule in a worker brief. Each round should make the next one faster.

Every failure gets a new file in `docs/gates.d/`, named `YYYY-MM-DD-NN-slug.md` (a real date, slug `[a-z0-9-]`), holding one line: what failed, the gate that now catches it, and the PR where known. One file per entry means two PRs never edit the same lines. Entries sort by the full file name, so two PRs that pick the same NN on the same day are harmless and order by slug. Never edit another PR's file. Read the list with `scripts/gather-gates.sh` (newest first) or `ls -r docs/gates.d`; `scripts/gather-gates.sh --check` runs in the host check set and in CI. Migrated entries dated 2026-12-19 and 2026-12-20 keep the order of the old list, and most of their dates are approximate.

## 7. Before the cutover to `main`

The cutover merges `native-ui` into `main`, which ships to testers (section 1), and it is the maintainer's call. Before it, run Claude Code's built-in `/security-review` on the whole `native-ui` diff against `main`. The command reviews the current branch's pending changes and takes no base argument, so run it from a worktree on a branch made from `native-ui` whose upstream is `origin/main` (`git branch --set-upstream-to=origin/main`), and check its summary names the port's changes, not one slice. It covers what section 4 does not: exported Android components and intents, file permissions, what reaches logs, network handling, and the QR, deep-link and paste input that reaches the shell. Its findings go through the loop above; any finding on a key or encryption path goes to the section 4 pair.


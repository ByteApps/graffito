# Development

How to build, test and push Graffito. Start here, then follow the links.

- Verification loop (emulator, simulator, screenshots): [docs/native-verify.md](docs/native-verify.md)
- Every test layer, with commands: [docs/TESTING.md](docs/TESTING.md)
- Review checklist for pull requests: [docs/REVIEW.md](docs/REVIEW.md)
- How the crates and front ends fit together: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Native-UI plan and contracts: `docs/plans/native-ui-migration.md`, `docs/plans/native-ui-contracts.md`

## Toolchain

All builds use the standalone `rustup` stable toolchain, not a distro or Nix
Rust. Put it first on `PATH` in every shell and every script wrapper:

    export PATH="$HOME/.cargo/bin:$PATH"

Without it, scripts fail with `cargo: command not found`.

| Need | For |
|---|---|
| `rustup` stable | everything |
| `cargo-ndk`, Android SDK, NDK | Android bridge and app |
| `ANDROID_HOME`, `ANDROID_NDK_HOME` set | `build-bridge.sh --android`, Gradle, `native-verify.sh` |
| Xcode, `xcodegen` | Apple bridge and app |
| `python3` | lints, contract scripts |
| `bitcoind`, `bitcoin-cli` on `PATH` | only `native-verify.sh`'s node step (a throwaway local regtest node) |
| `adb`, an AVD | Android instrumentation tests |
| `magick` (ImageMagick), `java` | `native-verify.sh` contact sheets and Gradle |

`scripts/native-verify.sh --only preflight` checks the tools it needs and
prints what is missing.

## Build each front end

There are three front ends over the same Rust core.

**Slint app (the shipping desktop and mobile app)**

    cargo run                         # from the repo root, package `graffito`
    cargo test -p graffito --lib      # its UI flow tests

**Native Android (Jetpack Compose over the bridge)**

    scripts/build-bridge.sh --android                 # .so + Kotlin bindings
    cd android/native && ./gradlew --console=plain :app:assembleDebug

`--android` builds the default `.so` (no test hooks). Instrumentation tests
need the hooks build: `scripts/build-bridge.sh --android --test-hooks` (see
[docs/native-verify.md](docs/native-verify.md), "Test hooks"). More:
`android/native/README.md`.

**Native Apple (SwiftUI, iOS and macOS)**

    scripts/build-bridge.sh --apple                   # xcframework + Swift bindings
    cd apple && xcodegen generate                     # writes apple/Graffito.xcodeproj
    open apple/Graffito.xcodeproj

The root `project.yml` belongs to the Slint app. The native project is
`apple/project.yml`. More: `apple/README.md`.

## The bridge and the contract

`graffito-shell` holds the UI-free shell. `graffito-ffi` exposes it through
UniFFI to Swift and Kotlin. The generated bindings and a golden interface
dump are committed, so a contract change shows up in review.

Regenerate after changing anything the bridge exports:

    scripts/build-bridge.sh --android --apple --contract

Check that the committed files are current (this is what CI and the host
check run; it writes nothing in the tree):

    scripts/build-bridge.sh --android --apple --contract --check

Do contract changes deliberately, in their own pull request
(`docs/plans/native-ui-contracts.md`).

Fixture and identifier snapshots are separate files. Regenerate them when a
fixture or an accessibility id changes on purpose, then read the diff:

    UPDATE_SNAPSHOTS=1 cargo test -p graffito-shell --test fixture_snapshots
    UPDATE_SNAPSHOTS=1 cargo test -p graffito-shell --test ids_snapshot

Flow specs have their own regeneration (`UPDATE_SNAPSHOTS=1 cargo test -p
graffito-flows`); see [docs/TESTING.md](docs/TESTING.md).

### Contract change log

Each contract change adds one file to `docs/plans/native-ui-contracts.d/`,
named `YYYY-MM-DD-NN-<slug>.md` (`NN` orders same-day entries). The file is
one line. Nothing is merged into a shared document, so two pull requests
that each add a file never conflict.

    scripts/gather-contract-changelog.sh           # print the whole log
    scripts/gather-contract-changelog.sh --check   # fail on a misnamed, empty or multi-line file

## Before every push

Run the host check. It is every test and lint that needs no emulator or
simulator, with each step's exit code checked and a floor on the number of
Rust tests that passed (so a run that tested nothing fails):

    scripts/host-check.sh

The pre-push hook runs it for you. The hook lives in `scripts/hooks`. A push
that changes only Markdown skips it.

A push of a clean tree that passed the check less than 60 minutes ago (same tree, hook, `host-check.sh` and Rust toolchain) skips it too and says so, so a push the hook aborted for being slow goes through on the next try.

- `scripts/ensure-git-hooks.sh` turns the hook on. `scripts/build-bridge.sh`,
  the `native-verify.sh` preflight and the worktree setup hook call it, so a
  fresh clone gets the gate without a setup step.
- Manual: `git config core.hooksPath scripts/hooks`. The setting is per
  clone and covers every worktree.
- In a fresh worktree, run `scripts/host-check.sh` once before the first
  push. The cold build takes 10 to 15 minutes, and the remote can drop the
  push connection while the hook is still building.
- After pushing, run `git status -sb` and confirm the branch is not
  "ahead". A push can fail quietly.
- Never chain a push with a verify run in one command line.
- If you ran `native-verify.sh`, read its emulator verdict before you push.

## Worktrees

Work on each slice in its own worktree. In the maintainer's setup, `wt add
<name>` makes a sibling folder `graffito-<name>`. It branches from the main
checkout's `HEAD`, which is rarely the branch you want. Fix that first,
and check that the `cd` worked before you run anything:

    cd ../graffito-<name> || exit 1
    git reset --hard origin/native-ui
    git branch --unset-upstream

Run the last two commands inside the new worktree only. With plain git, the
equivalent is `git worktree add -b <branch> ../graffito-<name> origin/native-ui`.

Do not run two `native-verify.sh` runs from one worktree. They share
`build/` and generated outputs. One worktree per run.

## Branches and pull requests

- Each slice is its own pull request into `native-ui`.
- Merge with a merge commit.
- Push with an explicit target, never a bare `git push`:

      git push origin HEAD:<remote-branch>

  A local branch name that differs from the remote one makes a bare push
  refuse, and a `grep` over the output can hide the error.
- Do not filter push output down to nothing.
- If the base branch changed `.github/workflows/ci.yml` after you branched,
  merge the base into your branch locally and push before merging the pull
  request.

## Reading CI failures

    gh run list --branch <branch> --limit 5
    gh run view <run-id> --log-failed

- The Android emulator tests run in 6 shards. `scripts/junit-totals.py`
  prints an `::error` annotation for every failing test, so `--log-failed`
  names them. A shard that ran no tests fails at that step.
- Download flakes (Gradle wrapper, dependency or system-image fetches) are
  retried by the workflow. If one still fails, re-run the failed jobs and
  note it.
- A required check that fails with zero tests run is usually a download
  failure, not a test failure. Look at the first red step.
- When CI fails, fix the code, then add the test or check that would have
  caught it earlier (a fixture, a lint, a floor). Say which in the pull
  request.

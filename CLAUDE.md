# CLAUDE.md

Guidance for Claude Code in this repository. Keep this file short: rules
every session needs, and where to look for the rest. Read the linked doc
for the task you are on, not all of them.

Graffito is a Bitcoin notes app for macOS, iOS and Android: Rust end to end,
with a Slint UI today and native SwiftUI and Jetpack Compose front ends being
built on the `native-ui` branch over a shared, UI-free shell.

## Where to look

| Task | Read |
|---|---|
| Build, push, worktrees, CI failures | [DEVELOPMENT.md](DEVELOPMENT.md) |
| Which test lives where, and how to run it | [docs/TESTING.md](docs/TESTING.md) |
| What a PR must pass, and the gate list | [docs/REVIEW.md](docs/REVIEW.md); before any review or implementation run `scripts/gather-gates.sh` and read every entry (files in `docs/gates.d/`) |
| How the crates and front ends fit | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| How the app should look, read and behave | [docs/DESIGN.md](docs/DESIGN.md) |
| A design review of UI work | [docs/DESIGN-REVIEW.md](docs/DESIGN-REVIEW.md) |
| The emulator and simulator verification loop | [docs/native-verify.md](docs/native-verify.md) |
| The native-UI plan and the bridge contract | `docs/plans/native-ui-migration.md`, `docs/plans/native-ui-contracts.md` |

## Rules

- **Key and encryption code** is implemented by the `key-crypto-implementer`
  subagent and reviewed by the `key-crypto-reviewer` subagent before it
  merges, however small the edit. The paths are listed in
  [docs/REVIEW.md](docs/REVIEW.md). If the reviewer is unavailable, the
  change waits; it is never reviewed by a substitute.
- **Never run anything that signs, uploads, or touches store or GitHub
  secrets.** Release and store tooling is the maintainer's.
- **Nothing merges into `main` or ships to testers without the maintainer.**
  The Deliver workflow runs on every push to `main`.
- Each slice of work is its own PR into `native-ui`. Run
  `scripts/host-check.sh` before every push (the pre-push hook does), and
  merge only when CI is green, with `--match-head-commit`.
- Contract changes are additive, in their own PR, with one new file in
  `docs/plans/native-ui-contracts.d/`.
- Every CI failure or review finding also tightens the gate that should have
  caught it. Add a file to `docs/gates.d/` (rule: [docs/REVIEW.md](docs/REVIEW.md) section 6;
  a finding deferred under section 2's stop rule gets its entry when it is fixed).
- Bump `CLASSIFY_VERSION` whenever a change makes existing notes classify
  differently, or quiet wallets never rescan.
- `app-core/examples/cli.rs` stdout is data captured by scripts. Diagnostics go to
  stderr (`eprintln!`).
- No keychain calls on the launch path: boot only probes, off the main
  thread. `save_store_file` is the one way a store reaches disk.

The maintainer's private notes, when present, load from `CLAUDE.local.md`.

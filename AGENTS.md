# Graffito: instructions for coding agents

Graffito is a Rust core with a Slint UI for Mac, iOS and Android. The app is
being ported to native UIs (SwiftUI on iOS and macOS, Kotlin and Jetpack
Compose on Android) over the same Rust core, bridged with UniFFI. That work
lives on the long-lived branch `native-ui`.

## Read before changing native UI

- `docs/plans/native-ui-migration.md`: the plan, the design (the approved
  mockup's decisions win where they differ from older text), the wave order
  and the rules the native apps inherit.
- `docs/plans/native-ui-ux.md`: the agreed UX review and its targets.
- `docs/plans/native-ui-contracts.md`: the contracts between the shell, the
  bridge and the native apps. Native code does not change them on the side;
  a missing piece is a contract change in its own pull request.
- `docs/native-verify.md`: how to run the verification loop.
- `apple/README.md` and `android/native/README.md`: the two native projects.

## Rules

- **Native controls first.** Use the control the platform provides (SwiftUI
  and Material 3). Do not recreate the Slint app's custom widgets. A custom
  view only where no native control exists, such as a QR code drawn from its
  module matrix, the die faces and the recovery-word grid.
- **Verification loop.** `scripts/native-verify.sh` must pass for the
  platforms a change touches (`--contracts` is the fast check). Then step 10,
  the design review: run the `design-reviewer` subagent
  (`.claude/agents/design-reviewer.md`) on the run's screenshots, fix what it
  finds and run again. UI work is done at zero blockers and zero open fixes.
- **Pull requests go into `native-ui`**, one milestone or platform slice
  each. Merging into `main`, shipping to testers (the delivery workflow) and
  the cutover from the Slint app each need the owner's explicit yes.
- **Never sign, upload or touch store or signing secrets** from an agent
  session. Tests use the test-hooks bridge, the in-memory keychain and a
  temporary data directory; they never reach the real keychain, the real data
  directory or a public network.
- **Secrets stay redacted.** Recovery words, private keys and pasted secrets
  cross the bridge only as the redacted types, are never logged, and screens
  that show them set the secure-screen flag.
- **This repository is public.** No machine paths, usernames, emails, team
  ids, secrets or real transaction data in committed files.

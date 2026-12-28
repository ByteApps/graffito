# CI on every pull request

Status: requested by the maintainer (2026-12-11): Android, iOS and the Mac
app built on every pull request, on GitHub's standard hosted runners (free
for this public repo). No self-hosted runner, no larger runners.

## Intent
The repo had no CI. The app crate only compiles for Apple and Android, so
changes to its screens and platform code were not compiled before review.

## What runs (`.github/workflows/ci.yml`)
- **Core crates (Linux):** `cargo test` for notes-core, graffito-core and
  app-core. `core_rpc_conformance` runs against a throwaway regtest
  Bitcoin Core started in the same job (pinned version, checked against a
  pinned SHA-256; `testwallet` funded by mining 200 blocks). It adds about
  three minutes. `electrum_conformance` is left out: it reads mainnet, so
  a regtest Electrum server can't satisfy it (`scripts/regtest-e2e.sh`
  and a manual run against the Pi cover it).
- **Mac app:** `cargo build --bin graffito` and `cargo test -p graffito`
  with `SLINT_EMIT_DEBUG_INFO=1`, so the in-process UI harness tests run.
- **iOS app:** `cargo build --bin graffito --target aarch64-apple-ios`.
  This is the whole app binary; the Xcode project only wraps and signs it.
- **Android app:** `cargo ndk` build of the cdylib for arm64 at API 26, the
  same library `scripts/build-play-bundle.sh` packages.

Since 2026-12-28 the Mac and iOS jobs run only for work into `main`, not for
pull requests or the merge queue of `native-ui` (docs/REVIEW.md section 5).

## Not included, on purpose
- No signing, archive, upload or secrets: those stay on the maintainer's
  machine. The Xcode/xcodegen wrapper and the Gradle bundle step are not
  run.
- Release-profile builds; can be added if review wants them.

## Merge queue (Dec 11)
Salvador asked for a merge queue on main. The workflow also runs on the
`merge_group` event, so a queued pull request is built and tested on top of
the latest main with the same four jobs. A ruleset on main requires those
four checks and sends merges through the queue.

## Risks
- The iOS job takes about 12 minutes on a hosted Mac runner. That is free
  for a public repo; if the repo goes private it uses the plan's Mac
  minutes.
- The core crates fetch `bip85-core` from `ByteApps/prime-bip85` over
  anonymous HTTPS. If that repo becomes private, the core job fails until
  it gets a read token.
- The Android job uses whatever NDK and platform the runner image ships,
  so an image update can break or change the build without a code
  change.
- Debug builds only: a release-only problem (for example the test
  switches #55 turns off) is not caught.
- The Mac UI tests run the app in-process on a shared runner and may be
  flaky under load; a flaky test should be fixed, never skipped.

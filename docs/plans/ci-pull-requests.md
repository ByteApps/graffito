# CI on every pull request

Status: requested by the maintainer (2026-12-11): Android, iOS and the Mac
app built on every pull request, on GitHub's standard hosted runners (free
for this public repo). No self-hosted runner, no larger runners.

## Intent
The repo had no CI. The app crate only compiles for Apple and Android, so
changes to its screens and platform code were not compiled before review.

## What runs (`.github/workflows/ci.yml`)
- **Core crates (Linux):** `cargo test` for notes-core, graffito-core and
  app-core. The two conformance suites that need a local Bitcoin Core or
  Electrum node are left out (`scripts/regtest-e2e.sh` covers them).
- **Mac app:** `cargo build --bin graffito` and `cargo test -p graffito`
  with `SLINT_EMIT_DEBUG_INFO=1`, so the in-process UI harness tests run.
- **iOS app:** `cargo build --bin graffito --target aarch64-apple-ios`.
  This is the whole app binary; the Xcode project only wraps and signs it.
- **Android app:** `cargo ndk` build of the cdylib for arm64 at API 26, the
  same library `scripts/build-play-bundle.sh` packages.

## Not included, on purpose
- No signing, archive, upload or secrets: those stay on the maintainer's
  machine. The Xcode/xcodegen wrapper and the Gradle bundle step are not
  run.
- Release-profile builds; can be added if review wants them.

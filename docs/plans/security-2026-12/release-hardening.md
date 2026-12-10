# Release-build hardening: signature self-check, test-only seed printing

Part of the Dec 2026 security audit follow-up.

## Intent
1. `notes_core::sign::schnorr_sign` verified its own signature only with
   `debug_assert!`, so release builds published a signature unchecked. A
   faulty signature (hardware glitch, miscompiled field op) can leak the
   private key, and a spend can't be taken back.
2. `APP_TEST_SHOW_WORDS` printed the recovery words to stdout in every
   build, including App Store / Play builds, if the variable was set.

## Change
1. `schnorr_sign` returns `Error::Signing` if its signature does not
   verify, in every build. Cost: one extra verification per input.
2. New `test_hooks_show_words()` in `src/screens/backup_words.rs`: the env
   var is honoured only in debug builds or with the new `ui-test-hooks`
   Cargo feature. Both call sites in backup_words.rs and the one in
   onboarding.rs use it.

## Tests / checks
- `cargo test -p notes-core` (debug) and the signing vector suites in
  `--release` pass.
- The app crate does not build on Linux (Apple/Android only), so the
  screens change was syntax-checked with rustfmt only. Needs a macOS build,
  and if the UI e2e suite runs a release build it must add
  `--features ui-test-hooks`.

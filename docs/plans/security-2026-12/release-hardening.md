# Release-build hardening: signature self-check, test-only seed printing

Part of the Dec 2026 security audit follow-up.

## Intent
1. `notes_core::sign::schnorr_sign` verified its own signature only with
   `debug_assert!`, so release builds published a signature unchecked. A
   faulty signature (hardware glitch, miscompiled field op) can leak the
   private key, and a spend can't be taken back.
2. `APP_TEST_SHOW_WORDS` printed the recovery words to stdout in every
   build, including App Store / Play builds, if the variable was set.
3. Two more test switches worked in release builds (review finding,
   2026-12-11): `APP_KEY` boots the app with whatever key material it
   holds, bypassing the keychain, and `GRAFFITO_KEYCHAIN_MEMORY=1`
   (Apple) keeps keys in memory instead of the keychain.

## Change
1. `schnorr_sign` returns `Error::Signing` if its signature does not
   verify, in every build. Cost: one extra verification per input.
2. New `test_hooks_show_words()` in `src/screens/backup_words.rs`: the env
   var is honoured only in debug builds or with the new `ui-test-hooks`
   Cargo feature. Both call sites in backup_words.rs and the one in
   onboarding.rs use it.
3. `src/lib.rs`: `test_hooks_enabled()` (debug or `ui-test-hooks`) is the
   one gate for all three switches. `app_key_env()` returns APP_KEY only
   when it is on; boot and both Settings paths use it. The Apple
   keychain's `mem_keychain_enabled()` checks it too, and
   `test_hooks_show_words()` now calls it. The developer CLI examples in
   app-core are not shipped and keep reading APP_KEY.

## Tests / checks
- `cargo test -p notes-core` (debug) and the signing vector suites in
  `--release` pass.
- The app crate does not build on Linux (Apple/Android only), so the
  screens change was syntax-checked with rustfmt only. Needs a macOS build,
  and if the UI e2e suite runs a release build it must add
  `--features ui-test-hooks`.

## Risks
- A UI automation run on a release build without `--features
  ui-test-hooks` now ignores APP_KEY and the memory keychain, so it would
  hit the real keychain or onboarding. The CI added in #57 builds debug,
  where the switches still work.
- A store build made with `ui-test-hooks` by mistake would bring the
  switches back. Nothing enforces this yet; a release check that the
  feature is off would close it.
- The signature self-check adds one verification per signed input. It is
  small next to the network round trips, and a failure stops a spend
  instead of publishing a bad signature.
- None of this is compiled on Linux. The Mac, iOS and Android builds in
  CI are the check.

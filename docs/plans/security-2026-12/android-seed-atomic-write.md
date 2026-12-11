# Android: crash-safe seed file writes

Part of the Dec 2026 security audit follow-up.

## Intent
The Android SecretStore overwrote the only copy of the wrapped seed in
place (`std::fs::write`), and `decrypt` sliced the blob without bounds
checks. A write cut off by a crash or power loss left a truncated file,
and every later launch panicked on it: the app would not open and the
seed was unreachable unless written down.

## Plan
1. `app-core/src/secret_file.rs` (host-testable; the app crate only
   builds for Apple/Android): `write_atomic` (temp file, fsync, rename,
   fsync dir, mode 0600) and `split_wrapped_blob` (bounds-checked split of
   `iv_len || iv || ct+tag`, error instead of panic).
2. `src/keychain/android.rs`: store via `write_atomic`; load splits via
   `split_wrapped_blob` before calling the keystore, so a damaged file is
   an `Err` the UI already handles.
3. No change to the blob format, so existing installs read as before.

## Tests
`app-core` `secret_file::tests`: well-formed split, damaged blobs rejected
without panicking, create/replace, an interrupted write leaves the old
file intact, file mode 0600.

## Not verified here
The Android build itself (no NDK in this environment). Needs an Android
build and an install-over-existing smoke test before merge.

## Risks
- A damaged seed file now shows an error instead of crashing, but the
  seed in it is still lost; the user needs their written-down words or
  the iCloud/Drive backup. This change stops the crash loop, it can't
  repair the file.
- The rename is atomic on Android's ext4/f2fs. A device that ignores
  fsync could still lose the newest write, leaving the previous seed file
  in place, which is the safe outcome.
- A leftover temp file from an interrupted write stays in the app's
  private directory until the next successful write replaces it.
- The Android build compiles in CI (#57), but an install over an existing
  0.1.17 install has not been tried on a device.

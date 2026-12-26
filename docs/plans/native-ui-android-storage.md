# Native Android: storage parity with the Slint app

Status: M0 follow-up. Goal: an identity created by the Slint build survives
installing the native (Compose) build over it. This note records what the
code does today and what a real upgrade test must still prove. Facts are
marked MEASURED (run on an emulator) or INFERRED (read from source).

## What the Slint app uses

| Item | Value | Evidence |
| --- | --- | --- |
| Data dir | `AndroidApp::internal_data_path()`, exported as `APP_DATA_DIR` | `src/lib.rs` `android_main` (`std::env::set_var("APP_DATA_DIR", path)`), `src/boot.rs` reads it for the note store |
| What that path is | NativeActivity's `internalDataPath`, which the framework fills from `Context.getFilesDir()` of the Activity | INFERRED from android-activity 0.6 `native_activity/mod.rs` (`internal_data_path` reads `ANativeActivity.internalDataPath`) and the framework passing `getFilesDir()` there. MEASURED consistency: a cargo-apk debug build of the Slint app, first launch on an emulator (API 36), wrote `config.json` and `contacts.json` (the note store lives under `APP_DATA_DIR`) into `files/` of the app's data directory (`adb shell run-as xyz.foundation.graffito.app ls -la files`; the data dir is `/data/user/0/<package>`), the same `files/` directory the native test measures as `Context.filesDir` |
| Blob file | `<data dir>/kc-<account>.bin`, account sanitised to `[A-Za-z0-9_]` | `graffito-platform/src/keychain/android.rs` `blob_path` |
| Keystore alias | `graffito.<account>` (AndroidKeyStore, AES-GCM, not auth-bound) | same file, `alias` |
| Where the key is kept | A new key is requested in StrongBox and made in the TEE when that fails or the new key cannot seal and open a probe text; an existing key is used where it is while a blob is saved. With no blob it protects nothing, so it is probed like a new one; with a blob whose key is gone, the new key is made in the TEE only. A store or delete with no data directory fails. Each successful store or load logs the level Android reports for its key (`cb: keystore level=...`, API 31+), and `software` for the seed shows the Settings warning | same file, `key_for_store`, `key_level`; decisions in `graffito-platform/src/keychain/level.rs`. Instrumented: `KeystoreLevelTest`, `KeystoreLevelRealModeTest` |
| When the key can be used | On API 36 and later a NEW key for the seed (`identity-key`) or the saved quantum key (`pq-imported`) is made with `setUnlockedDeviceRequired(true)`: Android refuses it while the phone is locked, for sealing and for opening. If such a key cannot be made or fails its probe, it is made without the flag, so a wallet can always be saved; if the Keystore refuses the probe as "locked" while the phone says it is not, the same key is first probed again for up to about 0.5 s. That is only a guard: at 6 unlocks of an API 36 emulator the Keystore never refused once the phone said "unlocked", and opened after 15 to 54 ms (no phone was measured). The node login's key, every key below API 36 (API 34 destroys such a key when the screen lock is removed; 35 is not measured) and every key that already exists have the older parameters. A refused read is `KEY_LOCKED`: the item is there, try again after unlocking. This protects the saved key while the phone is locked, not a copy already in the app's memory; that one is dropped when the app is left, if it is proven saved. The lock leaves the app too, and by then the item cannot be opened: `keychain/proof.rs` has what counts as proven, and without that the copy stays in memory. Seen on emulators only | `unlocked_only` and its tables in `graffito-platform/src/keychain/level.rs`; `KEY_LOCKED` in `outcome.rs`. Instrumented: `KeystoreLevelTest`, `LeavingTheAppRealModeTest` |
| Identity account | `identity-key`, so `kc-identity_key.bin` and alias `graffito.identity-key` | `src/lib.rs` `KEYCHAIN_ACCOUNT` |

Per-context dependence: the Keystore is keyed by app UID, not by Context, so
any Context of the package reaches the same alias. `getFilesDir()` is also
the same directory for the Application and any Activity context of one
package/user. The only context-sensitive parts are the Activity-only calls
(BiometricPrompt, FLAG_SECURE), which the native app does not use yet.

## What the native app uses now

- `NativeBridge.nativeInit(applicationContext)` (called from
  `GraffitoApplication.onCreate`) reaches `graffito-ffi`
  `Java_com_byteapps_graffito_NativeBridge_nativeInit`, which initialises
  `ndk_context` and calls `graffito_platform::android::set_host` with
  `Context.getFilesDir().getAbsolutePath()` and no Activity.
- The Slint app registers the same shape from `android_main` (data dir from
  `internal_data_path()`, Activity from the `AndroidApp`).
- Debug/test-hook bridge calls `storage_probe()` and
  `storage_round_trip(account)` (graffito-ffi, enabled only by the
  `test-hooks` feature, i.e. `scripts/build-bridge.sh --android --test-hooks`;
  `None`/`false` otherwise, and `test_hooks_enabled()` reports which) expose the resolved paths and exercise the plain store path
  (`store_secret_protected(.., false)`, no biometric) against the real
  AndroidKeyStore. The instrumented test asserts
  `data_dir == context.filesDir.absolutePath`, `blob_path ==
  filesDir/kc-bridge_probe.bin`, alias `graffito.bridge-probe`, and a true
  round trip. MEASURED: `scripts/native-verify.sh --only bridge,android`
  passes, and the JUnit report shows `storageMatchesSlintApp` run (2 tests,
  0 skipped, 0 failures).

## Not proven

Items 1 and 2 are not cutover conditions: the owner dropped the
upgrade-in-place test on 2026-12-22, because the app has not been released
to the public. They stay here as a record of what is untested; Slint beta
installs (Play testing) are the ones it would affect.

1. The Slint build's blob and alias for a real identity: the debug APK
   (measured above) writes nothing keychain-related until an identity
   exists, so `kc-identity_key.bin` and the alias `graffito.identity-key`
   are still INFERRED from source. Create an identity in the debug build and
   check `run-as <package> ls files` for the blob.
2. The upgrade itself: same `applicationId` and signing key for both builds
   (the native dev app is `com.byteapps.graffito.dev`; the Slint one is
   `xyz.foundation.graffito.app`, so for a real test build the native app
   with the Slint applicationId and the same debug keystore), `adb install -r`
   the native build over the Slint one, then load `identity-key` through the
   bridge and compare to the identity created before. Android keeps app data
   and Keystore entries across an in-place update signed with the same key.
3. Gated paths (biometric reveal) need an Activity registered through
   `set_host` once the native UI has one.

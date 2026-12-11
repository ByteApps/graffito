# Native Android: storage parity with the Slint app

Status: M0 follow-up. Goal: an identity created by the Slint build survives
installing the native (Compose) build over it. This note records what the
code does today (read from source; one item is still unmeasured, see the
end) and what a real upgrade test must still prove.

## What the Slint app uses

| Item | Value | Evidence |
| --- | --- | --- |
| Data dir | `AndroidApp::internal_data_path()`, exported as `APP_DATA_DIR` | `src/lib.rs` `android_main` (`std::env::set_var("APP_DATA_DIR", path)`), `src/boot.rs` reads it for the note store |
| What that path is | NativeActivity's `internalDataPath`, which the framework fills from `Context.getFilesDir()` of the Activity | android-activity 0.6 `native_activity/mod.rs` `internal_data_path` reads `ANativeActivity.internalDataPath`; the framework's `NativeActivity.onCreate` passes `getFilesDir()` there (Android framework source, from memory: not re-measured here) |
| Blob file | `<data dir>/kc-<account>.bin`, account sanitised to `[A-Za-z0-9_]` | `graffito-platform/src/keychain/android.rs` `blob_path` (line 50-56) |
| Keystore alias | `graffito.<account>` (AndroidKeyStore, AES-GCM, not auth-bound) | same file, `alias` (line 42-43) |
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
  `storage_round_trip(account)` (graffito-ffi, enabled by the `test-hooks`
  feature that `scripts/build-bridge.sh --android` passes; `None`/`false`
  otherwise) expose the resolved paths and exercise the plain store path
  (`store_secret_protected(.., false)`, no biometric) against the real
  AndroidKeyStore. The instrumented test asserts
  `data_dir == context.filesDir.absolutePath`, `blob_path ==
  filesDir/kc-bridge_probe.bin`, alias `graffito.bridge-probe`, and a true
  round trip.

## Still to prove before cutover

1. That the Slint build's `internal_data_path()` really is `getFilesDir()`
   on a device: install a Slint debug APK on an emulator (`cargo apk build`,
   cargo-apk's auto-generated debug keystore only), create an identity, and
   `adb shell run-as <package> ls files` should show `kc-identity_key.bin`.
2. The upgrade itself: same `applicationId` and signing key for both builds
   (the native dev app is `com.byteapps.graffito.dev`; the Slint one is
   `xyz.foundation.graffito.app`, so for a real test build the native app
   with the Slint applicationId and the same debug keystore), `adb install -r`
   the native build over the Slint one, then load `identity-key` through the
   bridge and compare to the identity created before. Android keeps app data
   and Keystore entries across an in-place update signed with the same key.
3. Gated paths (biometric reveal) need an Activity registered through
   `set_host` once the native UI has one.

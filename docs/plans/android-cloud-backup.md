# Android: cloud backup of the key through Block Store

Status: DESIGNED, not built (2026-12-19). Goal: Android gets the
equivalent of Apple's "Back up to iCloud" switch, using Google's Block
Store (part of Google Play services). It is offered only where Block Store
reports end-to-end encryption, and is not offered anywhere else (owner's
decision). This note records what Block Store promises, what we would
store, how the switch is gated, how a restored key is found, and how the
work splits. Facts are marked SOURCED (with the page), INFERRED (reasoned
from a source, not stated by it) or UNVERIFIED (no source found; to be
measured). Every piece of wording in this note is a proposal for design
review.

## Where things stand

- **Apple.** The key can sync through iCloud Keychain. The switch sits on the
  recovery phrase and import pages, and is on by default where iCloud is
  available. The same switch is in Settings, Key and account (DESIGN.md on
  #137). The shell drives it through `UiAction::SetIcloudBackup`,
  `on_set_icloud_backup` (`graffito-shell/src/app/screens/ui.rs`), the view
  fields `ui.icloud_backup` (in-out) and `ui.icloud_enabled` (in), and
  `keychain::is_synced` / `keychain::icloud_available`
  (`graffito-platform/src/keychain/apple.rs`). A created key is first saved
  after Check your backup; an imported one is saved on import (both go
  through `State::activate(.., persist = true)`, `graffito-shell/src/app/mod.rs`).
- **Android.** `graffito-platform/src/keychain/android.rs` wraps the key
  with a per-account AES-GCM key in AndroidKeyStore. That key cannot be
  exported. The wrapped blob is `files/kc-identity_key.bin` in app-private
  storage, the manifest sets `allowBackup="false"`, and `is_synced` and
  `icloud_available` always return false. minSdk is 34.
- **What the key is.** The keychain item holds the key *material* string that
  `app_core::identity::parse_key_material` accepts: a recovery phrase, an
  xprv, a WIF, 32-byte hex, or a watch-only account xpub or descriptor. The
  network and account index live in `config.json`, not with the key.

## 1. Block Store: verified facts

Pages fetched 2026-12-19:

- [G] Guide: https://developer.android.com/identity/block-store (the older
  URL https://developers.google.com/identity/blockstore/android redirects here)
- [R] `BlockstoreClient` reference:
  https://developers.google.com/android/reference/com/google/android/gms/auth/blockstore/BlockstoreClient
- [S] `StoreBytesData.Builder` reference:
  https://developers.google.com/android/reference/com/google/android/gms/auth/blockstore/StoreBytesData.Builder
- [D] `RetrieveBytesResponse.BlockstoreData` reference:
  https://developers.google.com/android/reference/com/google/android/gms/auth/blockstore/RetrieveBytesResponse.BlockstoreData
- [C] `BlockstoreStatusCodes`:
  https://developers.google.com/android/reference/com/google/android/gms/auth/blockstore/BlockstoreStatusCodes
- [F] Testing restore flows: https://developer.android.com/identity/block-store/testing-restore-flows
- [N] Play services release notes: https://developers.google.com/android/guides/releases
- [RC] Restore Credentials: https://developer.android.com/identity/sign-in/restore-credentials
- [P] Play Console technical quality requirements:
  https://support.google.com/googleplay/android-developer/answer/17492799
- [B] Android backup encryption (2018):
  https://security.googleblog.com/2018/10/google-and-android-have-your-back-by.html
- [H] Android help, back up or restore data: https://support.google.com/android/answer/2819582
- [A1] Apple, iCloud data security overview: https://support.apple.com/en-us/102651
- [A2] Apple Platform Security, escrow for iCloud Keychain:
  https://support.apple.com/guide/security/escrow-security-for-icloud-keychain-sec3e341e75d/web

### API surface

| Fact | Status | Source |
| --- | --- | --- |
| Library `com.google.android.gms:play-services-auth-blockstore`, current 16.4.0 (released 2024-07-25). Cloud backup and the E2EE check arrived in 16.1.0 (2022-01-10); keyed entries and `deleteBytes` in 16.2.0 (2023-02-28). | SOURCED | [G], [N] |
| `Blockstore.getClient(context)` returns a `BlockstoreClient`. Every call returns a Play services `Task`. | SOURCED | [G], [R] |
| Store: `storeBytes(StoreBytesData)` returns `Task<Integer>`, the number of bytes stored. `StoreBytesData.Builder` has `setBytes`, `setKey` and `setShouldBackupToCloud(boolean)`. A second store under the same key overwrites the first. | SOURCED | [R], [S] |
| Retrieve: `retrieveBytes(RetrieveBytesRequest)` with `setKeys(list)` or `setRetrieveAll(true)` returns a map from key to `BlockstoreData`. The map is empty if nothing is found. `BlockstoreData` exposes only `getBytes()`: there is no way to ask whether an entry reached the cloud, or whether it came from a transfer. | SOURCED | [R], [D] |
| Delete: `deleteBytes(DeleteBytesRequest)` with `setKeys` or `setDeleteAll(true)` returns `Task<Boolean>`, true if anything was deleted. | SOURCED | [R] |
| Cloud flag: with `setShouldBackupToCloud(true)` the entry "will also be backed up to the cloud in the next periodic sync". A store with the flag unset or false makes "this device's bytes previously backed up to cloud ... be deleted from the cloud upon next periodic sync". | SOURCED | [R], [G] |
| `deleteBytes` also removes the cloud copy. | UNVERIFIED (only a store with the flag false is documented to) | — |
| The local copy lives in Play services' private data directory, encrypted. Only the app that stored it can read it; Play services checks both the package name and the signing certificate. | SOURCED | [G] |
| Status codes: `FEATURE_NOT_SUPPORTED`, `MAX_SIZE_EXCEEDED`, `TOO_MANY_ENTRIES`, plus the common Play services codes. | SOURCED | [C] |

### End-to-end encryption

| Fact | Status | Source |
| --- | --- | --- |
| The exact check is `BlockstoreClient.isEndToEndEncryptionAvailable()`, which returns `Task<Boolean>`: "whether Block Store data backed up to the cloud will be end-to-end encrypted". The guide recommends calling it before turning on cloud backup. | SOURCED | [R], [G] |
| Its stated conditions are Android 9 or later and a screen lock set with a PIN, pattern or password. It returns false if either is missing. The guide's "Android 9 (API 29)" is an error in the docs: Android 9 is API 28. Our minSdk of 34 makes this moot. | SOURCED | [G], [R] |
| The guide's own wording is "end-to-end encrypted *when possible*". Read plainly, a cloud copy may be uploaded without end-to-end encryption when the conditions are not met. | SOURCED (wording); what is actually uploaded is UNVERIFIED | [G] |
| What happens to an entry stored with the cloud flag on after the screen lock is removed: whether the next sync uploads it without E2EE, keeps the old encrypted copy, or skips it. | UNVERIFIED (not documented) | — |
| What happens to the cloud copy when the screen lock is changed (a new PIN). | UNVERIFIED | — |
| Whether `isEndToEndEncryptionAvailable() == true` also means a backup Google Account exists and backup is turned on. Block Store's pages list only the Android version and the screen lock. Restore Credentials (a separate API shipped in the same library, [N]) lists "signed in to an active backup Google Account" and "Android data backup turned on with encrypted backup enrollment completed". | UNVERIFIED for Block Store; SOURCED for Restore Credentials only | [RC] |
| How the encryption works: the backup key is random and made on the device, then wrapped under the lock-screen PIN, pattern or password, which Google does not know. That wrapped key is held behind a security chip in Google's data centres. The chip releases it only on proof of the passcode, limits wrong guesses, and runs firmware that cannot be updated without erasing it. "No one (including Google) can access a user's backed-up application data without specifically knowing their passcode." | SOURCED for Android backups | [B], [H] |
| That the same escrow protects Block Store's cloud copy. | INFERRED from "the infrastructure that supports Block Store is built on top of the Backup and Restore infrastructure" [G] | [G], [B] |

### Limits

| Fact | Status | Source |
| --- | --- | --- |
| At most 16 entries (`MAX_ENTRY_COUNT = 16`); past that a store fails with `TOO_MANY_ENTRIES`. | SOURCED | [R] |
| `MAX_SIZE = 1024`, counted over the key string and the bytes together; past that a store fails with `MAX_SIZE_EXCEEDED`. The guide says "maximum 4kb per entry", and [RC] also says "4 KB per-key". The sources conflict, so **this design fits in 1024 bytes**. | SOURCED (conflict noted) | [R], [G], [RC] |
| Google expects the API to be called "a few times per day" at most, to refresh a value. | SOURCED | [R] |

### Restore

| Fact | Status | Source |
| --- | --- | --- |
| Device-to-device: the data moves "during the device-to-device restore if a google account is also transferred". That happens over the cable or wireless restore and other makers' transfer tools, but only through flows that include Google Account transfer. The target needs Android 9 or later. **This transfer is not gated on E2EE or on the cloud flag**: any stored entry goes. | SOURCED | [R], [F], [G] |
| Cloud restore: data with the cloud flag moves "during the cloud restore using Google's Backup & Restore services". The user must pick the app to restore during setup and sign in with the same account. Targets are Google's own phones from Android 9 and other phones from Android 12. | SOURCED | [R], [F], [G] |
| The user agreed to restore app data during setup, so the app needs no further consent. "When the user opens your app, you can request your token", so the value is readable on the first launch after a restore. | SOURCED | [G] |
| The data is readable before the first launch, from a `BackupAgent`. | Not needed. With `allowBackup="false"` there is no agent anyway. | — |
| Same-device uninstall and reinstall: "If the user enables Backup services ... Block Store data is persisted across an app uninstall and reinstall." **Uninstalling does not delete the entry.** | SOURCED | [G] |
| Restore Credentials is different: uninstalling deletes its key, and it transfers whatever `allowBackup` says. These are Restore Credentials statements; they are not to be read as Block Store's. | SOURCED for [RC] only | [RC], [P] |
| Whether Block Store data restores, or persists across a reinstall, when the app sets `allowBackup="false"`, as Graffito does. | **UNVERIFIED, and blocking** (see "Open questions" 1) | — |
| Play services may clear the data "on certain user actions, like user clearing app storage (among others)". | SOURCED | [R] |
| Whether turning off backup on one phone removes copies held in an *older* phone's backup set. The doc says "this device's bytes", which suggests backups are per source device. | UNVERIFIED | [G] |

### Requirements

| Fact | Status | Source |
| --- | --- | --- |
| Google Play services on the device. Data is tied to the package name and signing certificate. | SOURCED | [G] |
| A Google Account: device-to-device needs it transferred; cloud restore needs the same account as the backup. | SOURCED | [F] |
| Testing a cloud restore needs the app "submitted to the Play Store". | SOURCED | [G] |
| Minimum Play services APK version. | UNVERIFIED (not in the release notes or the reference) | — |
| Block Store is now marked legacy: "For new sign-in restoration integrations, use Restore Credentials with Credential Manager instead of Block Store." Restore Credentials holds a system-managed WebAuthn key that the app's server checks; it cannot hold arbitrary bytes, so it cannot replace Block Store here. | SOURCED | [G], [RC] |
| Play's "Zero-Tap Sign-In" requirement from April 2027 covers apps with user sign-in. Graffito has no accounts, so it does not apply. | SOURCED (scope), INFERRED (that we are out of scope) | [P] |

## 2. What gets stored

**The key material string, as the keychain holds it today, under a version
prefix.** The alternatives fail:

- **The Keystore-wrapped blob** cannot be used: its key never leaves the
  phone, so another phone could not open it.
- **BIP-39 entropy instead of the phrase** covers recovery phrases only, not
  imported xprv, WIF, hex or watch-only keys. It protects nothing more: the
  entropy *is* the key.
- **The plain material string** works for every key type and is what
  iCloud Keychain holds on Apple. Restore then goes through the same
  `parse_key_material` path as import.

Two Block Store entries, named under the app's package:

| Block Store key | Bytes | Cloud flag |
| --- | --- | --- |
| `graffito.identity-key` | `graffito-key-v1\n` followed by the trimmed material, UTF-8 | as the switch and the E2EE gate decide |
| `graffito.identity-state` | `graffito-state-v1\n` and `id=<public fingerprint>`; no secret | same as the key entry |

- **The state entry** lets boot and Settings learn "a backup exists, and it
  is this key" without reading the secret into the process. `retrieveBytes`
  has no exists-only form. The fingerprint is a public identifier
  `app-core` already computes and writes to disk in file names (for example
  the notebook's `address_output_x_fp8`); it adds no new hash. The implementer
  picks the identifier and the key reviewer approves it.
- **Order.** Write the key entry first, then the state entry. To clear,
  overwrite the state entry first, then the key entry. A live state entry
  whose key entry is missing or cleared reads as "backup damaged" at the tap
  and restores nothing.
- **Clearing is an overwrite, not a delete.** Each entry is overwritten
  with a non-secret tombstone (`graffito-key-v1-cleared`,
  `graffito-state-v1-cleared`) stored with the cloud flag false, and left in
  place. This relies only on documented behaviour: a store under the same key
  replaces the bytes [R], and a store with the flag false removes this
  device's cloud copy at the next sync [G]. It needs no secret in memory, so
  it works on a boot without auto-unlock. It does not lean on `deleteBytes`,
  whose effect on the cloud copy is UNVERIFIED. Every reader treats a
  tombstone as "no backup". Two of the 16 entries stay used.
- **Size.** The longest material accepted today (a 24-word phrase, about 216
  bytes, or a watch-only descriptor of about 150), plus the 16-byte prefix
  and the 21-byte key name, sits well under 1024. A test builds the longest
  accepted input of each kind and asserts the entry fits.
- **This format freezes when it ships.** The two key names and both
  prefixes become a frozen invariant, because restores depend on them, and
  they get golden vectors (section 7).
- **Not stored:** the network, the account index, the notebooks, the quantum
  key, RPC credentials. That matches Apple, where iCloud Keychain carries
  only the identity item. A restored key opens on the default network and
  account, exactly as Apple's does. Adding a hint later is an additive change
  inside the state entry (open question 6).

### Threat model

Who can read the backed-up key:

| | iCloud Keychain, ADP off | iCloud Keychain, ADP on | Block Store with E2EE |
| --- | --- | --- | --- |
| Server operator | No: passwords in iCloud Keychain are end-to-end encrypted even under standard protection [A1] | No [A1] | No, by Google's design and statement [B], INFERRED to cover Block Store |
| What unlocks the cloud copy | Apple Account, its second factor, and a device passcode or the iCloud security code, checked by hardware security modules with 10 tries [A2] | Same, plus the recovery contact or recovery key [A1] | Google Account sign-in on a new phone, plus the **old phone's** screen-lock PIN, pattern or password, checked by Google's data-centre chip with limited tries [B] |
| Weakest likely link | The device passcode | The device passcode | The old phone's screen lock, often 4 to 6 digits, behind the try limit |
| Key on this phone | Keychain item | Keychain item | Our Keystore-wrapped blob, **plus a second copy in Play services' private storage** [G] |
| Without E2EE | n/a (keychain is always E2EE) | n/a | Not offered by us; see the gap in section 3 |

What to say plainly:

- **With E2EE, Google cannot read the key**, on Google's own published
  design. Anyone who can sign into the user's Google Account *and* knows the
  old phone's screen lock can restore it onto a phone of their choosing. That
  is the same shape as iCloud Keychain's device-passcode recovery.
- **Google code handles the plaintext on the phone.** Play services receives
  the bytes, keeps its own local copy and does the encryption. We are
  trusting Google's on-device code, not only its servers.
- **Device-to-device transfer ignores the E2EE gate.** It needs physical
  proximity, an unlocked old phone and the Google Account transfer [F]. That
  is no weaker than the phone itself, but it is a second route out.

### App-level wrap: not recommended for v1

A wrap only helps if its key is something Google never sees:

- **A key stored alongside it in Block Store** adds nothing: it travels with
  the data.
- **A Keystore key** cannot leave the phone, so a new phone could not unwrap.
- **A user passphrase** (Argon2 through `app-core/src/passphrase.rs`) does
  protect against a server that can read the data. But it is a second secret
  the user must keep, and forgetting it loses the backup. It breaks the
  owner's "back it up right away, no extra step", and it is only as strong as
  the passphrase. It would also mean new crypto in a frozen-format record.

So v1 stores the material without our own wrap, and the claim we make is
exactly what Google states. We never say "end-to-end encrypted" without
"with your screen lock". If the gap in section 3 (the lock removed after
backup) proves real on a device and cannot be closed, an optional passphrase
wrap is the fallback (open question 3).

## 3. Gating

Probing answers one of these (a new `graffito_platform` enum, platform-neutral):

| Result | When | What the user sees |
| --- | --- | --- |
| `Available` | Play services present, `isEndToEndEncryptionAvailable()` is true | Switch enabled, on by default for a new or imported key |
| `NoScreenLock` | Play services present, check returns false, and `KeyguardManager.isDeviceSecure()` is false | Switch off and disabled, with the screen-lock reason |
| `E2eeUnavailable` | Check returns false while the phone does have a secure lock. Other causes (no backup account, backup off) are UNVERIFIED, so we cannot name one | Switch off and disabled, with a generic reason |
| `NoPlayServices` | `GoogleApiAvailability` is not `SUCCESS` (missing, disabled, needs an update), `FEATURE_NOT_SUPPORTED`, or the Slint build, which has no Play services library | Switch off and disabled, with the reason |
| `Unknown` | The check timed out or failed | Switch off and disabled, "Couldn't check backup", and the next probe tries again |

**Never on the shell thread.** `icloud_available()` is called synchronously
today in `stage_new_mnemonic` and `on_door_import`. On Apple that is a cheap
property read. On Android the E2EE check is a call into Play services that
returns a `Task`. So:

- The boot worker probes off the shell thread, beside today's iCloud stamp in
  `driver.rs`.
- The probe runs again off-thread on every app resume (a new action, section
  5) and when the recovery phrase or import page opens.
- The synchronous call sites read the cached value.

**Writes happen only while `Available`.** Every write of the key entry with
the cloud flag on is preceded by a fresh `isEndToEndEncryptionAvailable()`
in the same worker job, not the cached value. If it now says false, the job
writes no key bytes at all (writing them with the flag false would still
leave a copy for device-to-device transfer). It writes the tombstones and
reports the reason.

**When E2EE goes away later** (the screen lock is removed), the app finds out
at its next probe (launch or resume), and:

1. It overwrites both entries with tombstones, cloud flag false (section
   2). That removes the key from Block Store on the phone, and is the
   documented way to have the cloud copy deleted at the next sync. Nothing is
   left for a device-to-device transfer either, and no secret is needed.
2. It keeps the user's intent (`key_cloud_backup` in `config.json`, see
   below) and shows the switch as paused, with the reason, in Settings.
3. It shows one status message where the user is ("Backup paused: …").
4. When a later probe finds E2EE back and the intent still on, it writes
   again with the flag on and says so ("Backup on again"). That write needs
   the material, so on a boot without auto-unlock it waits until the key is
   unlocked.

**The gap we cannot close from the app.** Between the lock being removed and
the app's next launch, Play services may run a periodic sync of an entry
stored with the flag on. Whether that sync uploads it without E2EE is
UNVERIFIED (the guide's "when possible" suggests it might). We know of no
broadcast for lock removal that a third-party app can rely on (INFERRED; not
checked against a source). This is the
plan's top risk. Device check D3 (section 7) measures what can be measured,
and open question 2 asks the owner to accept, mitigate or wait.

**Without Play services** (devices without Google services, Play services
disabled, the Slint build): the switch is shown off and disabled with the
reason, nothing is written, and the app works exactly as today. We expect
the Gradle client library to stay inert on a device without Play services,
behind the `GoogleApiAvailability` check (INFERRED; D6 checks it).

**Where the intent lives.** Apple reads the backup state from the keychain
item (`is_synced`). Android cannot, because when paused there is no entry to
read. So Android keeps a non-secret `key_cloud_backup: bool` in
`config.json`, written by the toggle, and reads "backed up now" from the
state entry. `keychain::is_synced` on Android answers true only when the
state entry exists and its fingerprint matches the loaded key.

**Turning the switch off** overwrites both entries with tombstones, cloud
flag false. "Off" means Google holds no copy of this phone's key, cloud or
local, once the next sync has run.

**"Use a different key…"** (`delete_secret(KEYCHAIN_ACCOUNT)` in
`graffito-shell/src/app/screens/modals.rs`) must also run the off sequence.
Otherwise the old key survives an uninstall (backup on keeps Block Store data
[G]) and comes back on the next Welcome as "Continue with saved key". The
off sequence clears the entries only; the user's intent stays.


## 4. Restore flow

**Detecting it (launch path rules hold).** The local Keystore blob stays the
first answer:

- **Local blob present.** Boot is unchanged: no Block Store call before the
  first frame. The existing deferred unlock runs, and after it the off-thread
  state probe stamps `is_synced`.
- **No local blob.** This is the case after a restore: `allowBackup="false"`
  means the blob did not come over. The existing deferred saved-key probe
  (`identity_exists`, run off-thread after `BOOT_DEFERRED_DELAY`) also reads
  the `graffito.identity-state` entry, which holds no secret. It never reads
  the key entry. If the state entry is live (not a tombstone),
  `saved_key_present` turns true, and the new `saved_key_from_backup` is set.
- **A restore that arrives late.** If Play services finishes restoring after
  the first launch, the next `RefreshCloudBackup` (on resume) re-reads the
  state entry while Welcome shows with no local key, so the door still
  appears.
- **Nothing on the launch path shows a prompt.** `retrieveBytes` needs no
  consent [G]; it is a Play services call made from a worker.

**Offering it.** Welcome shows the existing main action, "Continue with saved
key" (DESIGN.md: the main action when a saved key is found), with one line
under it saying where the key was found (section 6). The existing create
guard ("Replace the saved key?") covers Create and Import, because
`saved_key_present` is true.

**The tap.** It goes through the existing gated restore read
(`keychain::load_secret_gated`). On Android that read gains a fallback for
when there is no local blob:

1. The presence check runs first (`user_presence_check`, the hook into
   `PlatformHost::authenticate`). This matches Apple, which gates a synced
   item before restore.
2. Read the key entry and check its prefix. A tombstone or a missing entry
   is "backup damaged" and returns nothing. The read returns the material
   and **stores nothing**.
3. The shell persists it through the normal save path: the restore-from-
   backup branch calls `activate(.., persist = true)`, where today's
   `activate_restored` passes `false`. That puts it under a fresh Keystore key
   through `store_secret_protected`.
   - This keeps the recorded invariant in `android.rs`: **loads never create a
     Keystore key; only `store_secret_protected` may** (step 0 of the
     keystore hardening, finding B4). The reviewer checks this first.
   - That save skips the Block Store write: the state entry's fingerprint
     already matches this key.
4. `activate_restored` runs on as today: auto-unlock on, first notebook,
   notebook list.
5. The backup state comes from the state entry, and the intent is set to on.
   The entries are not rewritten: they already hold this key.

**The key-lost state.** The local blob is present but its Keystore key is
gone (`onboarding.key_lost`, `is_key_lost`). Today that state can only tell
the user to restore by hand. If the state entry exists and its key entry
exists, it can offer "Continue with saved key" from the backup instead. The
tap takes the same path as above, so the blob is rewritten under a new
Keystore key by `store_secret_protected`, never by the load. This is a real gain, but it
changes a reviewed recovery path, so it is a separate unit (U5) that needs
the owner's yes (open question 7).

**Conflicts.**

- **The local key always wins at boot.** The backup is never read while a
  local key exists.
- **A backup that holds a different key** (its fingerprint differs from the
  loaded key; for example backup was turned off on this phone while another
  phone was backing up): `is_synced` is false and the switch reads off. Turning
  it on would overwrite another key's backup, so the shell asks first. It
  reuses the replace-confirm pattern, with title "Replace the backed-up key?".
  The switch tap sets `ui.show_replace_cloud_backup` and writes nothing.
  - `ConfirmReplaceCloudBackup` writes, then closes the dialog.
  - Cancel is `NavBack` or the dialog's Cancel, which sends the existing
    dismiss path. It closes the dialog and leaves the switch off.
  - The backup is never overwritten without that confirmation.
- **Create or import with no local key but a backup present** goes through
  the existing "Replace the saved key?" guard. Saving the new key with the
  switch on then replaces the backup.

**Save timing (parity with Apple, the owner wants it there right away).**

- A created key is saved after Check your backup; an imported key on import.
  Both persist through `activate()`.
- The local Keystore write stays where it is, synchronous, and must succeed
  first. The key's safety never depends on the cloud write.
- If the switch is on, the shell then queues the Block Store write on a
  worker (`ctx.off_thread`) with a `Zeroizing` copy of the material. The
  result comes back as a status: success stamps `is_synced`; failure turns the
  switch back off with the error text and leaves the local key alone.

## 5. Shell, contract and platform changes

### Naming: reuse, don't rename

`UiAction::SetIcloudBackup(bool)`, `ui.icloud_backup`, `ui.icloud_enabled`
and the id `ui.set-icloud-backup` are kept and now mean "this platform's
cloud backup of the key". Renaming any of them is not additive: it would
bump `CONTRACT_VERSION` and break the Apple screens of #137. The neutral
rename (`SetKeyCloudBackup`, `key_cloud_backup`, ...) waits for a gap
between waves and is listed as a follow-up. Its doc comments in
`graffito-shell/src/view/mod.rs` and `action.rs` say "Apple: iCloud Keychain;
Android: Block Store" from now on.

### Additive contract changes (one PR, one file in `native-ui-contracts.d/`)

- **`UiView`, at the end:**
  - `cloud_backup_label: String`: the switch label, chosen by the shell per
    platform ("Back up to iCloud" on Apple).
  - `cloud_backup_note: String`: the line under the switch. It holds the on
    explanation, the reason when unavailable, or the paused reason.
  - `cloud_backup_paused: bool`: the intent is on but E2EE is gone.
  - `show_replace_cloud_backup: bool`: the replace confirm is open.
  - All default to empty / false. Apple's current screens ignore them, and
    their Swift text moves to them in a later Apple screen PR.
- **`OnboardingView`, at the end:**
  - `saved_key_from_backup: bool`.
  - `saved_key_note: String`: the line under "Continue with saved key".
- **`UiAction`, at the end:**
  - `RefreshCloudBackup`: the front end sends it on resume. The shell
    re-probes off-thread and runs the pause or resume logic. On Apple it
    re-reads `icloud_available()`, which is harmless.
  - `ConfirmReplaceCloudBackup`: answers the "Replace the backed-up key?"
    confirm. Its open flag is a fourth `UiView` field,
    `show_replace_cloud_backup: bool` (default false). Cancel closes it
    through `NavBack` (the shell's `back_step` closes this dialog first, as
    it does for the other confirms), and the shell also clears it on any
    route change.
- **Copy constants** in the shell for every string in section 6.
- **The status strings** in `on_set_icloud_backup` ("iCloud backup on" /
  "iCloud backup off" / "iCloud: {e}") branch on `apple_platform`, so
  Android never shows "iCloud".
- **Fixtures:**
  - `backup-words-cloud-on-android`
  - `backup-words-cloud-no-lock`
  - `import-cloud-no-play-services`
  - `settings-cloud-on`
  - `settings-cloud-paused`
  - `welcome-saved-key-from-backup`
  - `modal-replace-cloud-backup`
- The PR regenerates the bindings, `interface.txt`, `ids.txt` and the fixture
  snapshots in the same change.

### Shell behaviour (not contract)

- **Boot** adds the state-entry read to the existing deferred saved-key
  probe, and the availability probe to the existing off-thread iCloud stamp
  in `driver.rs`.
- **`activate(.., persist)`** keeps the synchronous local save, then queues
  the Block Store write.
- **`on_set_icloud_backup`** on Android queues the write or the off sequence
  on a worker instead of calling `store_secret_protected` inline. It reverts
  the switch on failure, as it does today.
- **The reset path** in `modals.rs` adds the off sequence.
- **`stage_new_mnemonic` and `on_door_import`** read the cached availability.

### Platform layer: where the work is done

The contracts doc keeps key storage in Rust (`graffito_platform`), off
`PlatformHost` ("Secrets" in Contract 5). This design keeps that:

- **`graffito-platform/src/keychain/android.rs`** owns the policy and the
  record format:
  - `cloud_backup_availability()`, a blocking call made only from workers;
  - `cloud_backup_write(account, material, on)`;
  - `cloud_backup_clear(account)`;
  - `cloud_backup_state(account)`, which reads the state entry only;
  - `cloud_backup_read(account)`, gated and tap-only; it returns the
    material and never stores (the loads-never-create-a-key invariant);
  - the prefix and size checks.
  
  `apple.rs` gets the same names: availability maps from
  `icloud_available()`, and the rest return "not used here". The in-memory
  keychain (`mem_keychain_enabled()`, the forced stub) gets an in-memory Block
  Store, so tests and `State::stub` never reach Play services.
- **A small Kotlin class** in `android/native` (for example
  `platform/BlockStoreBridge.kt`) makes the Play services calls. It has
  static methods taking and returning `byte[]`, `boolean` and a status `int`,
  and blocks on each `Task` with `Tasks.await` and a timeout. We understand
  `Tasks.await` refuses to run on the main thread, which would be one more
  guard (INFERRED; not checked against a source).
  - Kotlin is needed because Play services classes are app classes. JNI's
    `FindClass` resolves through the class loader of the calling Java frame.
    A Rust worker thread attached to the VM has no app frame, so it gets the
    system loader and cannot see them (INFERRED from JNI behaviour, to be
    confirmed in U0). `graffito-ffi`'s `nativeInit` is called from
    `GraffitoApplication.onCreate`, which is an app frame, so it can resolve
    the class there and keep a global reference for `android.rs`.
  - The Kotlin side zeroes its `byte[]` after the call. Copies inside Play
    services are outside our control, and section 2 says so.
  - The Slint Android build registers no class, so it reports
    `NoPlayServices`.
- **`android/native/app/build.gradle.kts`** adds
  `play-services-auth-blockstore` (and `play-services-base` for
  `GoogleApiAvailability`).

## 6. UI and wording (proposal for design review)

DESIGN.md's voice: plain words, "key" for what the user backs up, no
"seed", "mnemonic" or "E2EE". Proposed copy:

| Place | Proposed text |
| --- | --- |
| Switch label (recovery phrase page, import page, Settings > Key and account) | **Back up to your Google Account** |
| Note under the switch, on | Your key is end-to-end encrypted with this phone's screen lock. Google can't read it. To restore it on a new phone you'll need this Google Account and this phone's screen lock. |
| Note, off (available) | Your key stays only on this phone. Keep your recovery phrase safe. |
| Unavailable, no screen lock | Set a screen lock (PIN, pattern or password) to back up your key with end-to-end encryption. |
| Unavailable, secure lock present but the check says no | Backup isn't available on this phone right now. Check that backup is on in your phone's Google settings. |
| Unavailable, no Play services | Backup needs Google Play services, which this phone doesn't have. |
| Unavailable, check failed | Couldn't check backup. It will try again when you come back to Graffito. |
| Paused (Settings, and the one-time status) | Backup paused: this phone has no screen lock, so the copy in your Google Account is being removed. Set a screen lock to back up again. |
| Resumed status | Backup on again. |
| Welcome, under "Continue with saved key" | Found in your Google Account backup. |
| Replace confirm | Title "Replace the backed-up key?"; body "Your Google Account backup holds a different key. Replacing it can't be undone. Make sure you have that key's recovery phrase."; buttons "Replace" (error colour) and "Cancel". |
| Status after a failed write | Couldn't back up your key: {reason}. It's still saved on this phone. |

Notes for the reviewer:

- **"Back up to your Google Account" versus "Back up to Google".** The longer
  form names what the user must keep, and matches how the phone's own
  settings speak of backup.
- **We don't promise "backed up" after the switch is turned on.** Block Store
  syncs periodically and cannot tell us when it has uploaded ([D] has
  `getBytes()` only), and we cannot read whether the phone's backup is turned
  on. The note says what *will* happen.
- **Placement** matches Apple's: the switch on the recovery phrase and import
  pages (the one exception to one decision per page, as on Apple), and the
  Settings row in Key and account. A disabled row shows its reason as
  supporting text, not as a dialog.

## 7. Testing

### Rust (host, CI)

`graffito-platform` with the in-memory Block Store:

- Golden vectors for both entries' bytes: one per material kind, built from
  the repo's existing test vectors, never a real key. These freeze the format.
- Round trip: write, read, parse, same material.
- Negative controls: a wrong prefix, a truncated entry, a state entry with no
  key entry, and an oversize entry, each refused by name.
- The longest accepted input of each kind fits in 1024 bytes.
- Off, pause and reset overwrite both entries with tombstones in the
  documented order, with the cloud flag false and no material in memory. A
  failure partway through never leaves a live state entry over a cleared key.
  Every reader treats a tombstone as no backup.
- Extend `graffito-platform/tests/mem_keychain_env.rs` so every new function
  with only `GRAFFITO_KEYCHAIN_MEMORY=1` set makes no real call (the REVIEW.md
  gate for `is_synced`).
- No `cb:` line carries material: lengths and outcomes only.

`graffito-shell` flow and unit tests, each dispatching the real actions:

- Boot with a local key makes no Block Store call before the first frame,
  and none at all on the shell thread (counted through the stub, like
  `real_keychain_calls()`).
- No local key with a backup state: `saved_key_present` and
  `saved_key_from_backup`. The real "Continue with saved key" action restores,
  rewraps locally and lands on Notebooks.
- Save after Check your backup and on import writes local first, then the
  backup. A failing backup write keeps the local key, turns the switch off
  and shows the status.
- The cached availability gates the default. A fresh check inside the write
  job refuses the cloud flag when it now says no.
- `RefreshCloudBackup` with E2EE gone pauses: entries cleared, intent kept,
  paused view. With E2EE back it writes again.
- "Use a different key…" through its real confirm action clears the backup.
- A backup with a different key: turning the switch on opens the replace
  confirm, and nothing is written before `ConfirmReplaceCloudBackup`.
- Every test that depends on the fix is mutation-checked: revert it and watch
  the test go red.

### Instrumentation (emulator, CI)

CI's image is `system-images;android-36;google_apis;x86_64`, which carries
Play services. It has no Google Account and no screen lock unless the test
sets one (`adb shell locksettings set-pin`).

- Whether Block Store's local store, retrieve, delete and the E2EE check
  work on that image without an account is **UNVERIFIED**. Unit U1 measures it
  first with a test-hooks-only bridge call (like today's
  `storage_round_trip`).
- If they work, an instrumented test covers local round trip, delete, and the
  E2EE check with and without a PIN. If they don't, the instrumented tests run
  against the in-memory backend and the real calls move to the device checks.
- The Compose screens are tested from shell fixtures, at the largest font
  too, as every screen is.

### Never in CI: manual device checks (maintainer)

They need a Play-distributed build (an internal testing track), a real
Google Account and spare phones. The `.dev` applicationId and debug signing
cannot reach the release build's Block Store data [G].

- **D1, cloud restore.** On phone A with a PIN, create a key with backup on,
  then Settings > Google > Backup > Back up now. Check the log for the
  `CloudSyncBackupTaskService` success line [G]. Factory-reset phone B,
  restore from the cloud ("Can't use old phone"), select Graffito, then open
  it. Expect "Continue with saved key", and the same key after the tap.
- **D2, device-to-device.** Same, through the cable or wireless restore.
- **D3, lock removal.** With backup on, remove the screen lock *without*
  opening Graffito, then Back up now. Record what the log shows (an upload or
  not, its size). Then open Graffito: expect paused and the entries cleared.
  Then restore onto a third reset phone: expect no saved key. This measures
  the gap in section 3; it cannot prove what Google stores.
- **D4, same-device reinstall** with backup on and with backup off. This
  answers the `allowBackup="false"` question for the reinstall path.
- **D5, off and reset.** Turn the switch off, or use "Use a different key…",
  then Back up now and restore onto a reset phone. Expect no saved key.
- **D6, a phone without Play services**, or with it disabled: switch disabled
  with the reason, and no crash.

Record the outcomes in this note, marked MEASURED, before the switch ships
to testers.

## 8. Rollout and risks

**Rollout:**

1. U0, the spike, answers the `allowBackup` question and the emulator
   question.
2. U1 to U4 land behind a shell flag that keeps `cloud_backup_availability()`
   reporting unavailable in store builds.
3. D1 to D6 pass on real phones.
4. The privacy policy and DESIGN.md are updated.
5. Only then does the flag come off for testers.

Nothing here touches existing notes, so `CLASSIFY_VERSION` is unchanged.

**Risks:**

- **The no-lock gap** (section 3). It is the most serious risk and cannot be
  closed from the app without a user passphrase.
- **Block Store is legacy.** New sign-in work is steered to Restore
  Credentials [G]. A future removal or behaviour change would strand the
  switch. Mitigation: the local key never depends on it, and the format is
  versioned.
- **The `allowBackup="false"` interaction** is unknown. If Block Store
  restores only with backup allowed, we would need `allowBackup="true"` plus
  `dataExtractionRules` that exclude every file. That widens the attack
  surface and needs its own review.
- **The size limit** conflicts between sources (1024 or 4 KB). We design to
  1024.
- **A second on-device copy** in Play services' storage widens where the key
  lives on the phone.
- **The Play services client libraries** are under Google's own SDK terms,
  not an open-source licence. The repo is Apache-2.0, and THIRD-PARTY needs an
  entry.
- **The privacy policy** (`docs/legal/privacy.html`) says the key is stored
  "only in the platform keychain" and names iCloud Keychain as the only
  backup. The support page (`docs/legal/support.html`) calls it "a key that
  never leaves your device". Both must change before ship.
- **DESIGN.md on #137 says "Android has no equivalent"** in two places. Once
  this ships, a design-reviewed edit replaces that.

## 9. Open questions for the owner

1. **`allowBackup="false"`.** If D4 or Google's docs show that Block Store
   needs app backup allowed, do we turn it on with every file excluded, or
   drop the feature? This blocks U2 onwards.
2. **The no-lock gap.** Do we ship accepting it (and say so in the note), add
   an optional passphrase wrap, or wait for evidence from D3?
3. **A passphrase wrap at all.** Not in v1 as proposed. Do you want it as an
   option later?
4. **Default on.** Apple defaults the switch on where iCloud is available.
   Same on Android where E2EE is available, as proposed?
5. **On E2EE loss**, clear both entries with tombstones (proposed, nothing left even for
   device-to-device transfer), or keep a local-only entry for
   device-to-device transfer?
6. **Network and account hint.** Store the network (and account index) in
   the state entry so a restored testnet key opens on testnet? Apple doesn't
   today.
7. **The key-lost recovery from backup** (U5). Offer it?
8. **Watch-only keys.** Back up an xpub or descriptor too (proposed, for
   parity with Apple), or only spending keys?
9. **The label**: "Back up to your Google Account" or "Back up to Google"?
10. **The Play services dependency** and its licence in an Apache-2.0 repo,
    and any plan for a build without Google services: acceptable?

## 10. Work split

| Unit | What | Who implements, who reviews |
| --- | --- | --- |
| U0 | Spike, no product code. A test-hooks bridge call to measure, on the emulator image and one real phone: local store, retrieve, overwrite and delete; the E2EE check with and without a PIN; the same-device reinstall with `allowBackup="false"`; and the class-loader question. Plus a **throwaway build on the Play internal testing track** (the maintainer uploads it) that keeps `allowBackup="false"` and runs one cloud restore and one device-to-device restore (D1, D2 in miniature). Results recorded here as MEASURED. | `key-crypto-implementer` (device leg by the maintainer); `key-crypto-reviewer` |
| U1 | `graffito-platform` Block Store backend and record format, golden vectors, the in-memory backend, the `mem_keychain_env` extension. The Kotlin `BlockStoreBridge`, the Gradle dependency and the `nativeInit` class registration. | **Key and crypto unit**: `key-crypto-implementer`, reviewed by `key-crypto-reviewer` |
| U2 | Contract PR: the view fields, actions, copy constants and fixtures of section 5; bindings; one `native-ui-contracts.d/` file. | Usual implementer; code review |
| U3 | Shell behaviour: boot probes, the restore fallback in the gated read, local-then-cloud save, toggle, pause and resume, the reset clear, the replace confirm. | **Key and crypto unit** (it decides when the key leaves the phone): `key-crypto-implementer`, reviewed by `key-crypto-reviewer` |
| U4 | Android Compose: the switch on the recovery phrase and import pages, the Settings row, Welcome's note, the replace dialog, `RefreshCloudBackup` on resume. UI only; it never touches the bytes. | `design-implementer`; `design-reviewer` on a native-verify run |
| U5 | Key-lost recovery from backup, if the owner agrees (question 7). | **Key and crypto unit** |
| U6 | Docs: privacy policy and support page, THIRD-PARTY entry, the DESIGN.md Android rows (after #137 merges), the contracts doc note on the reused names. | Usual implementer; `design-reviewer` for DESIGN.md |
| U7 | Device checks D1 to D6 on a Play internal-testing build. | Maintainer |

Order:

1. U0 comes first, including its internal-track restore. If the owner
   chooses to start U1 to U4 before that restore has run, they proceed at
   risk: a "no" on `allowBackup="false"` would force a redesign (open
   question 1).
2. U1 and U2 can run in parallel.
3. U3 needs both of them.
4. U4 needs U2, and U3 for the real-mode walk-through.
5. U7 gates ship.

Follow-up for a gap between waves: the neutral rename of the iCloud-named
action and fields, with a `CONTRACT_VERSION` bump.

# Android: cloud backup of the key through Block Store

Status: DESIGNED, not built (2026-12-19; revised after fourteen rounds of key, design and code review, 2026-12-20; round 6 collapsed the storage to one Block Store entry; owner decisions recorded in section 9). The spike U0 is over: what it did not settle is assumed to be the worst case (owner, 2026-12-29, section 8). Goal: Android gets the
equivalent of Apple's "Back up to iCloud" switch, using Google's Block
Store (part of Google Play services). It is offered only where Block Store
reports end-to-end encryption, and is not offered anywhere else (owner's
decision). This note records what Block Store promises, what we would
store, how the switch is gated, how a restored key is found, and how the
work splits. Facts are marked SOURCED (with the page), INFERRED (reasoned
from a source, not stated by it), UNVERIFIED (no source found; to be
measured) or MEASURED (seen in one of the runs listed in section 1, with
its limits). Every piece of wording in this note is a proposal for design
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
- **This plan reverses a recorded decision.** The comment on
  `allowBackup` in `android/play/app/src/main/AndroidManifest.xml` (about
  lines 65-80) records the owner's decision of 2026-09-11 as "the SETTLED
  design": the key stays local, with "no cloud backup of any kind on
  Android". It also records that an encrypted off-device backup (Argon2id
  then XChaCha20-Poly1305 over the BIP-39 entropy) was considered and
  declined. **The owner decided on 2026-12-20 to confirm the reversal**
  (section 9, question 13). U6
  rewrites that comment, and adds the same comment to
  `android/native/app/src/main/AndroidManifest.xml`, which has none today.
- **Owner questions.** The owner decided questions 1 to 19 on 2026-12-20,
  and question 20 and the gate rule on 2026-12-28 (section 9). Among them,
  the record holds no network or account index (question 6), U5 is not built (question 7), and one entry is
  accepted with the key reviewer's changes (question 16). On question 18
  (an explicit off whose clear had not reached Google when the phone lost
  its key), the owner decided to **suspend the clear** (the plan's
  recommendation): the cloud copy stays as the way back. On question 19
  (round 9) the owner decided on 2026-12-20, taking the recommendation: a
  restore that brings back an id whose explicit off was suspended on this
  install binds intent **off**, so the pending clear lands once the local
  copy is safe. Its extension to an import of the same key (KR1) was
  **approved** on 2026-12-20 (D8). **Question 6** (round 14, D7 revised):
  the record holds **only the key material**, as on iOS; the user supplies
  the network and account on a short restore screen (section 4, step 4a).
- **Assumed, not measured** (the owner decided on 2026-12-29, question 22):
  a record stored with the cloud flag may be uploaded without end-to-end
  encryption after the screen lock is removed, or while the check is false,
  until Graffito runs again. There is no background job (question 2). The app
  says this risk in plain words where the backup is turned on (section 6).
  The second phone reset that was to measure it is dropped.
- **What happens next.** U3b needs U3a and no further measurement. What is
  left before the switch-on is one full cloud backup and restore test with
  the finished feature (D1, section 7). The format freezes when the feature
  is first turned on for testers.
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

**The runs behind MEASURED.** Each result is from the runs named and no
more: one phone, one restore per case, two emulator images.

| Run | What it was |
| --- | --- |
| E36 | 2026-12-25, emulator, API 36, Play services 25.26, no Google Account, test app installed over USB, `allowBackup="false"` |
| E34 | 2026-12-25, emulator, API 34, Play services 23.18, same app, a shorter set |
| E36-A | 2026-12-26, emulator, API 36, Play services 26.49, test Google Account with backup turned on. The E2EE check worked; Block Store's uploads were rejected, so it says nothing about restores |
| P-USB | 2026-12-26, Pixel 11 Pro XL, Android 17: two test apps installed over USB, whose packages were not on Google Play, one with `allowBackup="false"`, one with true. Block Store logged their upload as accepted; the phone was reset and restored from the cloud with the old PIN |
| P-RESET1 | 2026-12-28, the same phone, a test app installed by Google Play: entries stored with the cloud flag, then cleared in three ways, one stored again, the PIN changed, one more stored; an upload was logged after each step; then a reset and a cloud restore, with wrong PINs tried first |
| P-PLAY | 2026-12-28, the same phone: a test app installed by Google Play (internal testing track), `allowBackup="false"` confirmed in the uploaded bundle. It stored a value with the cloud flag; the phone was reset and restored from the cloud with the old PIN; Play reinstalled the app by itself |

### API surface

| Fact | Status | Source |
| --- | --- | --- |
| Library `com.google.android.gms:play-services-auth-blockstore`, current 16.4.0 (released 2024-07-25). Cloud backup and the E2EE check arrived in 16.1.0 (2022-01-10); keyed entries and `deleteBytes` in 16.2.0 (2023-02-28). | SOURCED | [G], [N] |
| `Blockstore.getClient(context)` returns a `BlockstoreClient`. Every call returns a Play services `Task`. | SOURCED | [G], [R] |
| Store: `storeBytes(StoreBytesData)` returns `Task<Integer>`, the number of bytes stored. `StoreBytesData.Builder` has `setBytes`, `setKey` and `setShouldBackupToCloud(boolean)`. A second store under the same key overwrites the first. | SOURCED | [R], [S] |
| Retrieve: `retrieveBytes(RetrieveBytesRequest)` with `setKeys(list)` or `setRetrieveAll(true)` returns a map from key to `BlockstoreData`. The map is empty if nothing is found. `BlockstoreData` exposes only `getBytes()`: there is no way to ask whether an entry reached the cloud, or whether it came from a transfer. | SOURCED | [R], [D] |
| Store, read, overwrite and delete work with no Google Account, from a worker thread, with the application context. The cloud flag makes no local difference. A 0-byte store returns OK and the entry then reads as missing. | MEASURED | E36, E34 (round trip); E36 (0 bytes) |
| `getBytes()` returns the same array on every call, so zeroing it reaches the object's copy. A new read gives fresh bytes. | MEASURED | E36, E34 |
| **`StoreBytesData` keeps the caller's array, and the bytes are read after `storeBytes` returns.** Zeroing the array right after the call stored wrong bytes in 199 of 200 (E36) and 200 of 200 (E34) stores, and the Task still said OK. Zeroing after the Task resolved: 0 of 200 on both. | MEASURED | E36, E34 |
| **One store is all-or-nothing when a process dies.** Play services killed during a store: 159 failed calls left the old value 153 times and the new one 6 times. The app killed 0 to 6 ms after the call: 120 runs, old or new every time. Never a mix, never a truncated record. | MEASURED (emulator only) | E36 |
| **A confirmed store can still be lost by a crash of the whole phone.** A crash about a second after a store that had resolved and read back right brought the old value back, whole, 3 times of 3; a store made 8 s earlier survived 3 of 3. | MEASURED (emulator only; the gap was not timed exactly) | E36 |
| Stores land in call order: the last of 2 or 10 unawaited stores was the final value 300 times of 300. A read can overtake a store that has not resolved. | MEASURED (emulator only) | E36 |
| **A store sent by an app that then died can land later, with no fixed limit.** Queued in a frozen Play services, it lands when Play services runs again, so the delay is the length of the stall (seen after 60 s). With the new process's store queued behind the old one, the new one was the final value in 25 of 25 rounds. (Another 25 rounds sent the new store after the old one had landed and could not have shown a wrong order.) With Play services disabled instead of frozen, there is one run, in which the old store was not seen to land. | MEASURED (emulator only) | E36 |
| **A Task may never resolve while Play services is disabled**: pending after 120 s. Called while disabled and re-enabled after 40 s, a store was still pending at 100 s and resolved when the same process read the entry (one run). | MEASURED (emulator only) | E36 |
| Call times: store median 3.9 ms, at most 14; read median 2.5 ms, at most 12.1 (200 calls). The first call after a Play services restart took 0.7 to 1.1 s. | MEASURED (emulator only) | E36 |
| Delete: `deleteBytes(DeleteBytesRequest)` with `setKeys` or `setDeleteAll(true)` returns `Task<Boolean>`, true if anything was deleted. | SOURCED | [R] |
| Cloud flag: with `setShouldBackupToCloud(true)` the entry "will also be backed up to the cloud in the next periodic sync". A store with the flag unset or false makes "this device's bytes previously backed up to cloud ... be deleted from the cloud upon next periodic sync". | SOURCED | [R], [G] |
| **A tombstone stored with the flag false takes the old record out of the cloud restore**, once an upload has followed it. So did `deleteBytes`, and a tombstone with the flag true. A record stored again with the flag on, after such a clear, came back. Several entries were there; an app whose only entry is cleared may have nothing left to upload, so D5 repeats it with the real build. | SOURCED for the flag false; all four MEASURED (one restore) | [R]; P-RESET1 |
| **One "Back up now" does not prove that the last change was uploaded**: once it ended, and the phone said so, with no upload of Block Store's within 2.5 minutes; a second one uploaded. On the phone just restored, several of them brought no upload in the hours that were watched. No interval for the "periodic sync" is documented. So no text may say when the copy is online or gone. | MEASURED (one phone) | P-RESET1, [G] |
| The local copy lives in Play services' private data directory, encrypted. Only the app that stored it can read it; Play services checks both the package name and the signing certificate. | SOURCED | [G] |
| Status codes: `FEATURE_NOT_SUPPORTED`, `MAX_SIZE_EXCEEDED`, `TOO_MANY_ENTRIES`, plus the common Play services codes. | SOURCED | [C] |
| **Status 20 (`CONNECTION_SUSPENDED_DURING_CALL`) does not say whether the store landed**: 6 of 159 had. | MEASURED (emulator only) | E36 |
| **`FEATURE_NOT_SUPPORTED` (40002) can be temporary**: for about the first 40 s seen after a first boot every keyed call failed with it, then worked with the same Play services version. The cause is not known. | MEASURED (one image) | E34 |

### End-to-end encryption

| Fact | Status | Source |
| --- | --- | --- |
| The exact check is `BlockstoreClient.isEndToEndEncryptionAvailable()`, which returns `Task<Boolean>`: "whether Block Store data backed up to the cloud will be end-to-end encrypted". The guide recommends calling it before turning on cloud backup. | SOURCED | [R], [G] |
| Its stated conditions are Android 9 or later and a screen lock set with a PIN, pattern or password. It returns false if either is missing. **They are not enough**: see the next row. The guide's "Android 9 (API 29)" is an error in the docs: Android 9 is API 28. Our minSdk of 34 makes this moot. | SOURCED | [G], [R] |
| **False also means "not ready yet".** The check was false with a lock set and no account; false with an account and backup turned on; and true after one lock of the phone and an unlock with the PIN. After all three cloud restores it was false at first (P-PLAY: with a PIN set and backup on). After two it was true after one lock and PIN unlock; after the third it turned true within 20 minutes **without** one, so an unlock helps and is not a condition. What makes it turn true is UNVERIFIED. The answer does not say which cause it is. An unlock with a pattern, a password or a fingerprint was not tried, nor a reboot or a lock removed and set again. A changed PIN left it true, before and after an unlock with the new one. | MEASURED | E36, E34 (no account), E36-A, P-USB, P-PLAY, P-RESET1 |
| The guide's own wording is "end-to-end encrypted *when possible*". Read plainly, a cloud copy may be uploaded without end-to-end encryption when the conditions are not met. | SOURCED (wording); what is actually uploaded is UNVERIFIED | [G] |
| What happens to an entry stored with the cloud flag on after the screen lock is removed: whether the next sync uploads it without E2EE, keeps the old encrypted copy, or skips it. | UNVERIFIED (not documented, and no answer was found elsewhere). **We assume that it uploads it without** (question 22) | — |
| Whether an entry stored with the cloud flag is uploaded while the check is false. | UNVERIFIED: in the one try nothing was uploaded, but on that phone nothing was uploaded once the check was true either. **We assume that it is** (question 22) | P-RESET1 |
| What happens to the cloud copy when the screen lock is changed (a new PIN). | MEASURED (one restore): nothing was lost, neither an entry stored before the change nor one stored after it | P-RESET1 |
| Whether `isEndToEndEncryptionAvailable() == true` also means a backup Google Account exists and backup is turned on. Block Store's pages list only the Android version and the screen lock. Restore Credentials (a separate API shipped in the same library, [N]) lists "signed in to an active backup Google Account" and "Android data backup turned on with encrypted backup enrollment completed". | Partly MEASURED: with a lock set, the check was false with no account and false with backup just turned on (E36-A), so the lock alone is not enough. What it does when backup is turned off or the account is removed later is UNVERIFIED. SOURCED for Restore Credentials only | [RC], E36-A |
| How the encryption works: the backup key is random and made on the device, then wrapped under the lock-screen PIN, pattern or password, which Google does not know. That wrapped key is held behind a security chip in Google's data centres. The chip releases it only on proof of the passcode, limits wrong guesses, and runs firmware that cannot be updated without erasing it. "No one (including Google) can access a user's backed-up application data without specifically knowing their passcode." | SOURCED for Android backups | [B], [H] |
| That the same escrow protects Block Store's cloud copy. | INFERRED from "the infrastructure that supports Block Store is built on top of the Backup and Restore infrastructure" [G]. A restore that worked does not prove it: we have only the API's word for the encryption | [G], [B] |

### Limits

| Fact | Status | Source |
| --- | --- | --- |
| At most 16 entries (`MAX_ENTRY_COUNT = 16`); past that a store fails with `TOO_MANY_ENTRIES`. | SOURCED; MEASURED (16 stored, the 17th refused) | [R]; E36, E34 |
| **The limit is 4096 bytes**, counted over the key string and the bytes together; past that a store fails with `MAX_SIZE_EXCEEDED`. The library's `MAX_SIZE` is 4096, 4096 was stored and 4097 refused. The reference page still says 1024; the guide says "maximum 4kb per entry", and [RC] "4 KB per-key". **This design still keeps its record within 1024 bytes** (section 2, Size). | MEASURED; the sources conflict | E36, E34; [R], [G], [RC] |
| Google expects the API to be called "a few times per day" at most, to refresh a value. | SOURCED | [R] |

### Restore

| Fact | Status | Source |
| --- | --- | --- |
| Device-to-device: the data moves "during the device-to-device restore if a google account is also transferred". That happens over the cable or wireless restore and other makers' transfer tools, but only through flows that include Google Account transfer. The target needs Android 9 or later. **This transfer is not gated on E2EE or on the cloud flag**: any stored entry goes. | SOURCED | [R], [F], [G] |
| Cloud restore: data with the cloud flag moves "during the cloud restore using Google's Backup & Restore services". The user must pick the app to restore during setup and sign in with the same account. Targets are Google's own phones from Android 9 and other phones from Android 12. | SOURCED | [R], [F], [G] |
| The user agreed to restore app data during setup, so the app needs no further consent. "When the user opens your app, you can request your token", so the value is readable on the first launch after a restore. **The first read returned the value while the E2EE check still said false**, with the app opened after the PIN was set; the value was still there after the check had turned true. | SOURCED; MEASURED (one restore) | [G]; P-PLAY |
| The data is readable before the first launch, from a `BackupAgent`. | Not needed. With `allowBackup="false"` there is no agent anyway. | — |
| Same-device uninstall and reinstall: "If the user enables Backup services ... Block Store data is persisted across an app uninstall and reinstall." **Uninstalling does not delete the entry** while backup is on: it survived 2 of 2 with backup on and was gone 2 of 2 with backup off (E34: 1 of 1 each). | SOURCED; MEASURED (emulator only) | [G]; E36, E34 |
| Restore Credentials is different: uninstalling deletes its key, and it transfers whatever `allowBackup` says. These are Restore Credentials statements; they are not to be read as Block Store's. | SOURCED for [RC] only | [RC], [P] |
| **`allowBackup="false"`, as Graffito sets it, does not stop a cloud restore**: the value came back on a phone that was reset, for an app installed by Play. A reinstall keeps the entry too, with backup on (emulator). Device-to-device with `allowBackup="false"` was not tried. | MEASURED (one cloud restore, one phone); device-to-device UNVERIFIED | P-PLAY; E36, E34 (reinstall) |
| **An app installed over USB, whose package is not on Play, gets nothing back from a cloud restore**, although Block Store logged its upload as accepted: both test apps, `allowBackup` false and true, came back empty. Which of the two matters is not known; a USB install of a package that is on Play was not tried. So we test restores only with a build that Play installed, and an accepted upload does not prove that one will work. | MEASURED (one restore) | P-USB |
| Whether an entry restored onto a new phone keeps its cloud flag there, so that the new phone backs it up again without a fresh store. | UNVERIFIED. We assume that it does not, and store again after a restore (section 4) | — |
| Whether the restore needs the old phone's lock. It asked for the PIN **the phone had at the time of the last backup**. After a change that is the new one: the PIN from before it, and one never used on that phone, were both refused. One earlier restore asked for the old PIN and returned the value too (P-PLAY). Whether the question can be skipped, and what that brings back, was not tried. That the refusal means encryption with this lock is INFERRED | MEASURED (two restores) | P-RESET1, P-PLAY |
| Play services may clear the data "on certain user actions, like user clearing app storage (among others)". Clearing the app's storage removed the entry, with backup on or off. | SOURCED; MEASURED (emulator only) | [R]; E36 (both), E34 (backup on) |
| Whether turning off backup on one phone removes copies held in an *older* phone's backup set. The doc says "this device's bytes", which suggests backups are per source device. | UNVERIFIED | [G] |

### Requirements

| Fact | Status | Source |
| --- | --- | --- |
| Google Play services on the device. Data is tied to the package name and signing certificate. | SOURCED | [G] |
| A Google Account: device-to-device needs it transferred; cloud restore needs the same account as the backup. | SOURCED | [F] |
| Testing a cloud restore needs the app "submitted to the Play Store". The internal testing track is enough (one restore). That it is needed is the source's word: the USB apps that got nothing back were also not on Play. | SOURCED; the track MEASURED | [G]; P-USB, P-PLAY |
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

**One Block Store entry, holding one versioned record** (decided in round
6; see "Why one entry" below). Its name carries a `graffito.` prefix, not
the package name; Block Store already scopes entries to the calling package
and signing key [G]:

| Block Store key | Bytes | Cloud flag |
| --- | --- | --- |
| `graffito.identity` | Either a **key record**: `graffito-backup-v1\n`, then `id=<backup id>\n`, then the trimmed material, UTF-8. Or the **tombstone**: `graffito-backup-v1\n` then `cleared\n`, with no id and no secret | true for a key record (only while `Available`), false for the tombstone (the documented way to delete the cloud copy at the next sync, and it did; section 1) |

Every write and every clear is **one `storeBytes` call** with one cloud
flag. There are no phases and no second entry.

**The backup id** depends only on the material. It is pinned here as a
proposal for the key reviewer:

- `id` = the first 16 bytes, as lowercase hex, of
  SHA-256(`"graffito-backup-id-v1"` || 0x00 || the trimmed material's UTF-8
  bytes), the same bytes that follow the record's id line.
- It does not depend on the network or the account. It is not an address or
  a BIP32 fingerprint, so for **spending keys** it does not tie the Google
  Account to anything on the chain: the hash input is secret.
- **Watch-only material makes no such claim.** An xpub or descriptor is
  public, so anyone holding it can compute the same id. That adds nothing:
  the xpub itself sits in the same backup beside the id. Watch-only keys are
  not excluded on this ground; question 8 decides whether to back them up
  at all.
- The notebook fingerprint (`index_fp8`, `app-core/src/identity.rs`) was
  rejected for this. For keys without a master xprv it falls back to
  `realize(material, network, 0, 0)`, which depends on the network and is
  derived from an address key.
- Golden vectors pin the id for each material kind (section 7).
- **It hashes the string, not the key.** The same key typed with different
  spacing, or held as an xprv instead of a phrase, has a different id. That
  fails safe: it reads as "a different key", so the switch shows off and
  turning it on asks before replacing, and the restore id check compares the
  exact stored bytes. **Mnemonics and hex keys are normalized** (round 13,
  tightened in round 14 by the key review; settled now because it changes
  the id rule and must precede the freeze):
  - **One shared normalizer.** A recovery phrase is split on whitespace,
    joined with single ASCII spaces and lowercased: the **same function**
    `parse_mnemonic` applies today (`app-core/src/identity.rs`, about line
    312), extracted so every caller shares it. A 32-byte hex key is
    lowercased: it is accepted in mixed case today (`identity.rs`, about
    lines 242-243), so it is not "already canonical". xprv, WIF and
    watch-only material are case-sensitive and stay as parsed.
  - **The id function and every writer apply it themselves** (the record
    writer, and `activate`'s store of a new key), for every caller, so no caller can hash or store an unnormalized form.
  - **An existing local blob is never rewritten just to normalize it.** A
    blob saved before this rule keeps its bytes; its id and any record
    written from it are computed through the normalizer, so they match the
    normalized phrase.
  - **The verified read treats unnormalized phrase or hex material in a
    record as damaged** (this build's writers never produce one).
  The same phrase typed with different case or spacing then has one id.
- **The id is never logged or shown** (section 7's log rule names it). It
  is a stable identifier of the key.

**Where the local key's id lives, and how the intent is bound to it.** The
id is a hash of the material, and the material is not in memory on a boot
without auto-unlock. So the id is **persisted** as
a non-secret value in `config.json` in app-private storage (`allowBackup`
is false, so it never leaves the phone that way), **together with the
intent that was chosen for it**. The intent means nothing on its own: it is
the choice for the key named by `key_backup_id`.

The backup fields in `config.json`, all non-secret:

| Field | Meaning |
| --- | --- |
| `key_backup_id: Option<String>` | The backup id of the key in this phone's Keystore, as last verified. Absent when unknown |
| `key_cloud_backup: Option<bool>` | The user's choice for that id: on, off, or missing (no choice saved). Omitted when missing, never defaulted to `false` |
| `key_backup_written_here: Option<String>` | The id this install last stored successfully, with the flag on, and read back. It makes a restored phone's rewrite durable and tells "never backed up" from "removed" (F3, F4 of round 6) |
| `key_backup_removed: Vec<String>` | Every id or foreign token (below) the user has acknowledged removing ("Use a different key…", the replace confirm, the create guard, "Remove it" for a different key). Entries stay listed after their clear lands (below) |
| `key_backup_replacing: Option<String>` | The id or token of another key's record that the user acknowledged replacing (the create guard or the replace confirm), carried from the pre-store save (round 11) to the bind save or the next unlock (C3 of round 7, R2 of round 8, section 3) |
| `key_backup_cleared_here: Option<String>` | The id for which this install stored a tombstone (the clear resolved) or read one back while clearing that id; it picks the "removed" copy (section 6, round 10) |
| `key_backup_suspended_off: Option<String>` | The id of the lost key whose explicit off was suspended (question 18) when a key-lost reset unbound it (round 11: decided from disk plus the reset's C1 result); consumed by the next bind save, including the unlock bind, which binds that id with intent off and drops it for any other id; a reset that removes a binding overwrites it with the suspended id or with nothing, and one with nothing bound keeps it; an import's deliberate turn-on wins over it (KR1) (D6, question 19, round 10, section 3) |
| `key_backup_unsettled: Option<(Write \| Clear, id or token)>` | Set, with the target id or token, in the save before any store is dispatched, and in the saves listed in section 3; cleared only when a read shows an entry on which no rule would store (C4 of round 7, R1 of round 8, section 3) |
| `key_backup_ask: Option<String>` | The id of a key created or imported while the check was not ready, whose owner did not touch the switch and has not been asked yet (question 20; section 3, "The one question") |

- **Bound in one save.** `key_backup_id` and `key_cloud_backup` are only
  ever written together, in one `config.json` save. Whenever the id
  changes, the same save sets the intent: the user's choice for the new id,
  or missing.
- **Disk is right, or stale and harmless: a pre-store save, then the
  Keystore, then the bind** (round 11, replacing round 6's unbind-first
  order). Create, import and restore no longer unbind before the store.
  - **The pre-store save** writes only `key_backup_replacing` (this flow's
    acknowledgement or nothing, R2 of round 8, so a stale value never
    survives) and leaves `key_backup_id`, the intent and the marker as they
    are. **A failed pre-store save aborts the Keystore change**: the flow
    stops with an error before `store_secret_protected`.
  - **A failed Keystore store** leaves the old binding and intent exactly
    as they were; the error path's save clears `key_backup_replacing`. On a
    healthy phone with X bound on, a failed create of Y changes nothing for
    X: no unbind, no clear, X's record stays.
  - **The bind save**, after the store succeeded, replaces the binding in
    one save: the new id with its intent, the list change, the
    consumption of `key_backup_replacing` and `key_backup_suspended_off`, and the marker
    (the pending bind, below). Replacing a binding drops the old id's
    marker unless that id is listed.
  - **A crash between the store and the bind** leaves disk bound to the old
    id while the Keystore holds the new key: stale, but harmless. Writes
    need a binding verified in this process, and every clear on the disk
    binding (the explicit off and the pause rule) first runs the silent C1
    load, whose id no longer matches the binding, so nothing is written or
    cleared; listed-id clears do not depend on the binding. The next unlock
    computes the new id and binds it ("Verified at every unlock", below).
  - **Create or import** (`activate(.., persist = true)`): pre-store save,
    store the key in the Keystore, then save the new id with the switch's
    value (section 3, "At save"), and set or drop `key_backup_ask`. Today `activate`
    stores the key before saving config (`graffito-shell/src/app/mod.rs`,
    about line 1715); the bind save is new and comes after it.
  - **Restore from backup** (section 4, step 5): the same, binding intent
    on if availability is `Available` or `NotReady` at that moment (the
    normal answer right after a restore is `NotReady`), else recorded
    **missing**, not off as "At save" would (shown as off, the "copy from
    before" state, so no clear of any kind runs without a user choice;
    round 10, section 3), except for an id held
    in `key_backup_suspended_off`, which binds off (D6, question 19). It
    always drops `key_backup_ask`.
  - **Reset** ("Use a different key…", section 3): one save adds the id to
    `key_backup_removed` and unbinds; then the Keystore entry is deleted.
    The reset is the only save that unbinds without binding.
    Today reset deletes before saving (`graffito-shell/src/app/screens/modals.rs`,
    about lines 264 and 304); the order is reversed.
- **The pending bind is the whole payload** (R4 of round 8). The id, the
  intent, any change to `key_backup_removed`, the consumption of
  `key_backup_replacing` and of `key_backup_suspended_off` (D6),
  `key_backup_unsettled`, `key_backup_ask`, and on a restore the network and account chosen on the restore screen (section 4,
  step 4a, round 12) enter memory together
  and reach disk together: in the bind save, and in any `save_config` that
  carries the pending bind, including `activate`'s mid-activation saves
  (section 3, durable state). No part of it is written alone.
- **Verified at every unlock.** When the material is loaded, the shell
  computes its id. If `key_backup_id` is absent or different, one save
  writes the computed id and sets the intent to missing. **Exception**
  (round 10): that save also consumes `key_backup_suspended_off`. If the computed id
  equals it, the save binds intent **off** and sets `Clear` for that id
  (D6); any other id drops the field. No write or switch
  value for a key is ever based on a binding that this process has not
  verified against the material. (Clears may use the disk binding, next
  bullet.) This also covers an
  install that predates the feature: its first unlock binds the id with the
  intent missing, and never queues a clear.
- **Before an unlock,** probes may act on the disk binding only for clears:
  an explicit off, `key_backup_removed`, and the pause rule (section 3).
  Because of the save order, a disk binding is right, absent, or stale
  after a crash between the store and the bind (round 11); a stale one
  never drives a write or a clear, because of the C1 check below.
  **Only listed-id clears need no material.** An explicit-off clear runs the
  same silent C1 decrypt as the pause rule (C1 of round 7, section 3; round
  10): the blob is loaded without a prompt, its id must equal the binding,
  and the material is zeroized; any failure leaves the record untouched.
  **It runs only when a C1 result is needed to dispatch a clear** (round
  12): only after a read has found a key record for the bound id with the
  intent off, or for the one store an inherited marker asks for (section 3,
  durable state). A once-per-process result (an id match only, kept until the
  binding or the key-lost state changes) may decide **whether to
  dispatch**; it is never used for the clear itself. **The job that
  dispatches a clear (the pause rule's or an explicit off's) reruns the C1
  load inside the job**, just before its store (round 13). It is never
  run on a probe that would not store.
- **Saved atomically, result checked.** Today `save_config` rewrites the
  whole of `config.json` from `config_payload()` with
  `let _ = std::fs::write(..)` (`graffito-shell/src/app/mod.rs`, about lines
  1494-1496): not atomic, errors discarded. A separate writer for the new
  fields would be erased by the next settings change. So:
  - the nine fields go **into `config_payload()`** and are loaded with the
    rest of the config;
  - `save_config` itself switches to `app_core::secret_file::write_atomic`
    and **returns its result**. Existing callers that ignore it keep today's
    behaviour, and the backup paths check it (section 3, "Saving the
    intent"). As built (U3a): only with the Block Store kind; with any other
    the file is written as before;
  - `key_cloud_backup` is written only when it is `Some`, and an absent
    field loads as `None`. Every save other than a bind or a user choice
    carries the in-memory values through unchanged;
  - a round-trip test saves the nine fields, changes an unrelated setting
    and saves again, and asserts all nine survive, and that a missing
    intent stays absent, not `false`.
- **Only Block Store changes them.** New values are written only when
  `cloud_backup_kind()` is `BlockStore`. **Every other kind carries the
  loaded fields through `config_payload()` unchanged and never drops
  them** (round 13): an Android build with the feature off, or any other
  kind, that loads a `config.json` holding them writes them back as they
  were, so turning the feature back on finds the removed list, the marker
  and the rest intact. A kind that loaded none writes none.
- This is a U1 format decision and part of the surface that freezes at the
  switch-on.

**`key_backup_removed` keeps its ids.** An id is never dropped when its
clear lands, because a store that timed out in an earlier process can land
later (K1 of round 6) and bring the material back. While an id is listed:

- no probe ever offers it at Welcome, and the verified read refuses it;
- any probe, with or without a local key, that reads a key record for it
  stores the tombstone again;
- an id leaves the list only when the user backs that same key up again (a
  write for an id first removes it from the list, in the same save as its
  intent on).

The list holds 32-character hex ids, one per acknowledged removal; it is
not bounded, and in practice holds a handful.

**Why one entry** (round 6). Earlier rounds used two entries (a key entry
and a state entry with `pending`, `live` and `clearing` phases) and three
`storeBytes` calls per write or clear, so that probes could learn "a backup
exists, and it is this key" without reading the secret. Each review round
found new cut points between those calls: a cut-off clear that read as a
write in progress, mixed cloud flags between the entries, and (round 6, K1)
a timed-out key write landing after a full clear, leaving material behind a
state tombstone that no probe would ever read. The documented API allows a
single entry: `setKey` names it, a second store under the same key
overwrites it [R], and each store carries its own cloud flag [S]. With one
entry:

- a write or a clear is one call, so the old record or the new one is
  there, never a mix of two entries (one store is all-or-nothing:
  MEASURED on an emulator, section 1; a reader still treats a record that
  does not parse as damaged);
- every entry read sees the real record, so a late landing is visible to
  the next read and the reconcile repairs it; nothing can hide behind a
  state that says otherwise. Reads are not made at every probe (section 2,
  "Fewer reads"); the unsettled marker keeps them coming until the entry
  is confirmed (section 3, R1 of round 8);
- the `pending` and `clearing` phases, the state entry, its tombstone and
  the order rules between the entries are gone.

**What one entry costs.** Reading the entry reads the secret: Block Store
has no exists-only read, so every entry read brings the key record into the
app process, with no presence check.

- **Fewer reads (C8 of round 7).** The probe is split. The availability
  checks (`GoogleApiAvailability`, `isEndToEndEncryptionAvailable`,
  `isDeviceSecure`) run on every resume and page open; they read no entry.
  The entry is read only:
  - once per process, after `BOOT_DEFERRED_DELAY`;
  - as the read-back after a mutation, and after a store that returned an
    error (R1 of round 8);
  - at every probe while `key_backup_unsettled` is set (C4); while no rule
    allows a store (a clear suspended on a key-lost phone, `NotReady`, another
    key's record), one read per process is enough (round 9; section 3,
    durable state);
  - at every probe while the last read in this process did not confirm the
    desired state and a rule allows a store;
  - at Welcome, on each resume, until a saved key is found;
  - when the result turns to `NoScreenLock` while the intent is on (the
    pause rule needs to know whether a record is there).

  **The once-per-process read is never skipped** because
  `key_backup_written_here`, `key_backup_cleared_here` or an empty marker
  says all is well: a store that resolved and read back right can still be
  lost if the phone crashes soon after (lost at about 1 s, kept at 8 s,
  section 1). Those fields
  then say more than Block Store holds. A crash ends the process, so the
  next one's read sees the old value and the reconcile stores again.
  **An entry read never waits for the E2EE check** and does not depend on
  its answer; it needs only `GoogleApiAvailability` to be `SUCCESS` and no
  held store (section 3).
- **Mitigation.** The Kotlin bridge's probe call (`peek`) is a **pure byte
  parser**: it matches the prefix line, reads the id line, recomputes the id
  over the material bytes (SHA-256 with the domain tag, C6), and builds no
  `String` from the material. It zeroes the `byte[]` it was given and
  returns only the kind (none, key record, tombstone, damaged, foreign) and
  the header id or foreign token. The material crosses JNI into Rust only in
  the tap's verified read. Rust's `peek` result type holds no byte or
  string field that could carry material, checked at the type level (a
  test asserts the result is a fixed-size `Copy` type).
- **A read that times out** is abandoned, but its `Task` gets a completion
  listener that zeroes the array if the bytes arrive later.
- **The array passed to a store is zeroed only after its `Task` has
  resolved** (section 1: zeroed any earlier, the wrong bytes are stored and
  the Task says OK). For a held store that is when it resolves, by its
  listener; if it never does, the array stays in memory until the process
  ends.
- **What remains.** Play services delivers the bytes through a Binder
  parcel, and the Java runtime's moving collector may copy an array before
  it is zeroed; those copies cannot be zeroed. An attacker running code in
  the app process could call `retrieveBytes` itself, so this does not change
  who can read the key; it changes how often the key sits in the app's
  memory (heap dumps, crash reports).
- The presence check was never a cryptographic gate on the cloud copy (Block
  Store has no authentication of its own); it gates use in the app, and the
  tap keeps it.

**Reading the entry:**

- **A key record whose id is not in `key_backup_removed`** is a backup.
  The switch can read "on" only for this, and only for this phone's bound
  id (section 3).
- **The tombstone, or no entry,** is "no backup". **A missing entry already
  counts as cleared**: no job writes a tombstone over nothing (one
  exception, which needs a marker left by an earlier process: section 3,
  durable state), so upgraders
  and users who never turned backup on make no `storeBytes` call at all (a
  counted test, section 7).
- **The prefix test is exact.** A record is this format's only if its
  bytes begin with the exact first line `graffito-backup-v1\n`, newline
  included. Anything else, including a short or empty record, is foreign
  (below). (A 0-byte entry reads as missing, section 1; the parser still
  handles an empty array.)
- **A record with this format's prefix that does not parse** (a truncated
  record, a missing id line, an oversize record, or an id line that does not
  match the id recomputed over the material, C6) is "damaged". It is never
  offered at restore. **It is treated like a foreign record** (2026-12-29, key
  review of U3b; before, the reconcile overwrote it unasked): it may be a key of
  a later format that kept the first line, so it has a foreign token too (below),
  and nothing writes over it or clears it without a yes to that very record.
- **A record without that first line** (for example a later
  `graffito-backup-v2`, written by a newer build, or a short or empty
  record) is **foreign**: this build cannot read it, never offers it, and
  never overwrites it without an acknowledgement, like another key's record.
  Having no readable id, it is named by a **foreign token** (C5 of round 7):
  the first 16 bytes, as lowercase hex, of SHA-256(`"graffito-backup-foreign-v1"`
  || 0x00 || the whole record's bytes), computed in `peek`. The token
  stands in for the id in `ack_replace`, `key_backup_removed` and
  `key_backup_replacing`. Only a user-initiated write opens the replace
  confirm for it (section 3); Welcome shows the damaged state (proposal: a
  later version may add "saved by a newer version of Graffito").
- **A key record for an id in `key_backup_removed`** is re-tombstoned by
  the next probe, and never offered.
- `peek` recomputes the id over the material and reports a mismatch as
  damaged (C6); the tap's verified read recomputes it again in Rust and
  refuses a mismatch.

**"Off means Google holds no copy" is true only under these rules**, and
only for this phone's own backup, once the clear has been read back and
the next sync has run.

**Size.** The longest material accepted today (a 24-word phrase, about 216
bytes, or a watch-only descriptor of about 150), plus the 19-byte prefix,
the 36-byte id line and the 17-byte key name, is about 290 bytes. Block
Store takes 4096 (section 1); we keep our own limit of 1024, which the
record does not come near and which also fits the reference page's older
figure. A test builds the longest accepted input of each kind and
asserts the record fits.

**This format freezes when the feature is first turned on for testers.**
Until then no record exists anywhere and it can still change (section 8). The key name, the prefix, the record
layout, the tombstone bytes, the id rule and the foreign-token rule become a
frozen invariant, because restores depend on them, and they get golden
vectors. **Any later change to the format must change the prefix line**
(C5 of round 7), so that an older build sees a newer record as foreign and
never overwrites it. Question 6 is decided (D7 revised: no network or
account index in the record; the user supplies them on restore), so the
freeze waits for nothing but the switch-on itself.

**Not stored** (question 6, D7 revised 2026-12-20): the network and the
account index (the user supplies both on restore, section 4 step 4a), the
notebook index, the notebooks, the quantum key, RPC credentials. That
matches Apple, where the iCloud Keychain item holds only the trimmed key
material (`graffito-platform/src/keychain/apple.rs`, `add_item`): no
account, network, notebook index or kind.

### Threat model

Who can read the backed-up key:

| | iCloud Keychain, ADP off | iCloud Keychain, ADP on | Block Store with E2EE |
| --- | --- | --- | --- |
| Server operator | No: passwords in iCloud Keychain are end-to-end encrypted even under standard protection [A1] | No [A1] | No, by Google's design and statement [B], INFERRED to cover Block Store |
| What unlocks the cloud copy | Apple Account, its second factor, and a device passcode or the iCloud security code, checked by hardware security modules with 10 tries [A2] | Same, plus the recovery contact or recovery key [A1] | Google Account sign-in on a new phone, plus (by [B]) the **old phone's** screen-lock PIN, pattern or password, checked by Google's data-centre chip with limited tries. The restores asked for the PIN of the last backup and refused two wrong ones (section 1); what skipping it brings back was not tried |
| Weakest likely link | The device passcode | The device passcode | The old phone's screen lock, often 4 to 6 digits, behind the try limit |
| Key on this phone | Keychain item | Keychain item | Our Keystore-wrapped blob, **plus a second copy in Play services' private storage** [G] |
| The encryption gate | Keychain sync is always end-to-end encrypted | Same | **One boolean** (`isEndToEndEncryptionAvailable`) from Google's closed-source Play services, which updates itself outside our releases. We trust its answer and cannot inspect it |
| After the app is deleted | The keychain item survives app deletion (as today) | Same | The entry survives an uninstall while the phone's Google backup is on [G] (MEASURED on an emulator). This is new on Android: today an uninstall takes the Keystore key and the blob with it. Users are told (section 6) |

What to say plainly:

- **With E2EE, Google's published design says it cannot read the key.** We
  repeat no stronger claim than that, and the copy (section 6) avoids
  "Google can't read it": a restore that works does not show how the copy
  was protected, and we have only the API's answer for that.
- **Anyone with the user's Google Account and the old phone's screen lock**
  can restore the key onto a phone of their choosing. That is the same shape
  as iCloud Keychain's device-passcode recovery.
- **Google code handles the plaintext on the phone.** Play services receives
  the bytes, keeps its own local copy and does the encryption.
- **Device-to-device transfer ignores the E2EE gate.** It needs physical
  proximity, an unlocked old phone and the Google Account transfer [F].

### App-level wrap: not recommended for v1

A wrap only helps if its key is something Google never sees:

- **A key stored alongside it in Block Store** adds nothing: it travels with
  the data.
- **A Keystore key** cannot leave the phone, so a new phone could not unwrap.
- **A user passphrase** (Argon2 through `app-core/src/passphrase.rs`) does
  protect against a server that can read the data. But it is a second secret
  to keep, and forgetting it loses the backup. It breaks the owner's "back it
  up right away", and it is only as strong as the passphrase.

So v1 stores the material without our own wrap (question 3, decided). That a
lockless phone may upload the key without end-to-end encryption is assumed,
accepted and said in the app (question 22).

## 3. Gating

### Availability

The availability probe answers one of these (a new `graffito_platform`
enum, platform-neutral):

| Result | When | What it allows |
| --- | --- | --- |
| `Available` | Play services present **and** `isEndToEndEncryptionAvailable()` is true **and** `KeyguardManager.isDeviceSecure()` is true. Each condition is checked on its own | Everything |
| `NoScreenLock` | Play services present and `isDeviceSecure()` false | **Definitive**: the only result that runs the pause rule |
| `NotReady` | Play services present, `isDeviceSecure()` true, the check returns false | No write and no pause clear. Clears the user asked for run (off, a listed id) |
| `NoPlayServices` | `GoogleApiAvailability` is not `SUCCESS` (missing, disabled, needs an update) | Nothing |
| `Unknown` | The check timed out or failed, or a call returned `FEATURE_NOT_SUPPORTED` | Nothing |

**Answered** means `Available`, `NoScreenLock` or `NotReady`.

- **`NotReady` is not a loss.** With a lock set, false was the normal
  answer right after a cloud restore and right after backup was turned on;
  it turned true after one lock and an unlock with the PIN (section 1). The
  API does not say whether that is the cause, or whether there is no
  account or backup is off. So the app never clears on it, and says what
  usually helps (section 6). It checks again on every resume, which an
  unlock causes.
- **The cost:** if a user turns the phone's backup off, or removes the
  account, the app no longer removes the cloud copy by itself. The copy was
  stored while the check was true. The user can still turn the switch off
  ("Keep Google backup off"). This narrows owner decision 5 (section 9).
- **Reading does not wait for any of this.** A restore reads the entry and
  offers it whatever the check says; only `NoScreenLock` disables Continue,
  because the presence prompt cannot succeed (section 4). A write needs
  `Available`.
- **`FEATURE_NOT_SUPPORTED` is `Unknown`**, not a verdict: it can go away
  within a minute (section 1). It is never saved and never turns the intent
  off, also when a store returns it. The cost: a phone that never gets the
  API shows "Couldn't check Google backup" for good.

### Never on the shell thread, never before the first frame

Today's synchronous calls are:

- `icloud_available()` in `stage_new_mnemonic` and `on_door_import`;
- `is_synced` in `activate_restored` (`onboarding.rs`, about line 76);
- the boot stamp's `is_synced` and `icloud_available`, queued at
  `Duration::ZERO` (`driver.rs`, about lines 859-861).

On Apple they are cheap local reads. On Android each would be a call into
Play services, so the shell stops calling them directly and goes through two
functions in `graffito_platform::keychain`, the same on both platforms:

```text
pub struct BackupStamp {
    pub availability: CloudAvailability,   // enum above
    pub state: BackupEntryState,           // None | Live(id) | Cleared | Foreign(token)  (one entry, section 2)
    pub fresh: bool,                       // false until the first probe has answered
}
/// Never blocks, no I/O: the last stamp the worker published.
pub fn backup_stamp_cached(account: &str) -> BackupStamp;
/// Blocks on Play services. Serialized backup worker only (below).
pub fn backup_stamp_refresh(account: &str) -> BackupStamp;
pub fn cloud_backup_kind() -> CloudBackupKind;  // IcloudKeychain | BlockStore | None
```

- **`backup_stamp_cached` does no I/O on either platform.** Apple's
  `is_synced` is a real keychain query (`apple.rs`, about lines 473-503), so
  Apple's cached variant also returns only what a worker published.
- **Apple:** `backup_stamp_refresh` wraps today's `is_synced` and
  `icloud_available`, and stays on a worker as today (`driver.rs`, about
  lines 859-861).
- **Apple keeps its direct item read in `activate_restored`.** Today that
  function calls `keychain::is_synced` itself (`onboarding.rs`, about line
  76). Its comment gives the reason: the boot stamp sets the switch from
  `icloud_available()` while no key is loaded, so a restored local-only key
  on an iCloud-signed-in device would otherwise leave Settings claiming a
  backup that doesn't exist. `is_synced` forbids auth UI, so it cannot
  prompt. So when `cloud_backup_kind()` is `IcloudKeychain`,
  `activate_restored` keeps that call, publishes its answer into the cached
  stamp for this key, and a boot stamp queued before the activation never
  overwrites it (the generation counter, below). Only the Block Store kind
  reads the cached stamp there, and its switch rule (intent on and a key
  record for this id) cannot claim a backup from availability alone. With these
  two points, Apple's behaviour does not change; a planned test (section 7)
  holds it.
- **Android:** the first refresh runs on the backup worker after
  `BOOT_DEFERRED_DELAY`, never at `Duration::ZERO`. Until it answers, the
  cached stamp is `fresh: false`, and the switch shows off and disabled with
  "Checking Google backup…" (section 6).
- **The shell branches on `cloud_backup_kind()`**, a platform capability,
  never on `cfg(target_os)`.
- The availability probe runs again on every resume (`RefreshCloudBackup`,
  section 5) and when the recovery phrase or import page opens. The entry
  itself is read only when section 2's list ("Fewer reads") says so (C8 of
  round 7).

### One serialized backup worker

Today `off_thread` spawns a thread per call (`driver.rs`, about lines
601-620), so two jobs could interleave a write and a clear. Every Block
Store call, probe or mutation, goes through **one FIFO worker thread** owned
by the driver, the backup queue:

- **A generation counter** is held with the user's intent and the current
  local key's backup id (one mutex-protected record). Every toggle, save,
  bind, reset or restore bumps it.
- **A job re-checks inside itself** before writing: the intent, the current
  key id and the generation it was queued under. If any has moved, it does
  nothing and lets the newer job decide.
- **A write** also re-runs `isEndToEndEncryptionAvailable()` and
  `isDeviceSecure()` in the same job; the cached value is not enough.
- **One call in flight, ever (K1 of round 6).** The Kotlin bridge waits on
  each `Task` for 10 seconds (section 5). If the wait times out, the bridge
  **keeps the Task** and starts no other Block Store call, probe or
  mutation, until that Task has resolved (succeeded or failed). Meanwhile
  the stamp is `Unknown`, and queued jobs wait. When it resolves, the job
  that issued it re-reads the entry and publishes the stamp from what it
  reads, never from what it meant to write, and the reconcile runs again.
  So within one process, no store can land after a later one.
  - **Only stores are held.** A probe or the verified read that times out
    is abandoned and reports `Unknown`; a read landing late changes nothing.
  - **`GoogleApiAvailability` is checked before every call**, and no call
    starts unless it is `SUCCESS`: a Task started while Play services is
    disabled may never resolve (section 1).
  - **The way out of a held store.** Play services can be disabled during a
    store. Holding every other call would then hold for good, because in
    the one run that measured it the store resolved only when the same
    process made another call. So while a store is held, each probe that
    finds `GoogleApiAvailability` at `SUCCESS` may make **one entry read**,
    whose bytes are zeroed and whose result is not used (it can overtake
    the store). It never makes another store.
  - **A held store that never resolves** in spite of that leaves Block
    Store `Unknown` for the rest of that process ("Couldn't check Google
    backup"; nothing is written or cleared). The next process starts with
    nothing held, and its first probe reads the real record.
- **Across a restart,** a store sent by a process that then died may still
  land after the new process's first calls. One entry makes this
  repairable: every entry read sees the real record, and the reconcile
  drives it back to the desired state (the table below). Because every
  store sets `key_backup_unsettled` before it is dispatched (R1 of round 8),
  a process that died with a store in flight leaves the marker on disk, and
  the next process keeps reading the entry until a store of its own has
  landed after the old one (durable state, below). Two cases have no local binding to drive
  them, and are covered by `key_backup_removed` keeping its ids (section
  2): a removed key's record that lands late is re-tombstoned at the next
  read, with or without a local key. A timed-out Task does not always
  resolve; stores landed in call order (section 1).
- **No job touches another key's record unasked.** A write that finds a key
  record for a *different* id refuses, unless the job carries the user's
  acknowledgement for that id, recorded as `ack_replace: Some(id)` when the
  job is queued. The acknowledgement comes from the replace confirm or the
  create guard (never while key-lost, C2 of round 7). One case needs none: a
  record whose id or token is in `key_backup_removed` (the user already acknowledged removing
  it; the write replaces it in one store, so nothing has to be settled first
  and the replace confirm is not asked again). A foreign record is named by
  its token (section 2).
  - **Only a user-initiated write opens the replace confirm** (C5 of round
    7): a switch tap, or a create or import with the switch on. A write the
    reconcile starts by itself and that meets another key's or a foreign
    record refuses, keeps the intent, makes no `storeBytes` call, and leaves
    Settings showing the "different key" state (section 3, durable state).
  - **`ack_replace` always names an id read from the entry.** A confirm
    shown while the entry is unknown (the create guard during `Unknown`, or
    with no Play services) yields no ack. A later write that finds another
    id then still refuses, and opens the replace confirm.
  - For design review: with no Play services at all, the guard fires on
    every create although nothing can be replaced. Whether to keep that,
    or skip the guard when Play services is absent and there is no local
    key, is left to the design reviewer.
- **The tap read runs here as one job**, after the presence check has run on
  the tap's own worker (section 4). A person waiting up to 60 s on a prompt
  never stalls the queue, and the read never bypasses it.

### The reconcile rule

Every probe job (boot, resume, after a save, after a restore) drives the entry to the desired state for this
phone's local key. Its inputs:

- **Usable local key** (F1 of round 6, C1 of round 7): checked in the job
  that acts on it, by decrypting the blob silently and requiring the
  material's id to equal the binding it acts on (the pause rule, condition
  2). Any load failure (`NotFound`, `KeyLost` for `AliasMissing` or
  `Invalidated`, `Failed`) or an id mismatch counts as **no usable local
  key**, because the backup may then be the only readable copy (section 4,
  the key-lost state). So does the session's key-lost state
  (`onboarding.key_lost`, held in memory only: set by the boot load or
  mid-session, never written to disk; round 11). The key is not auth-bound, so
  removing the screen lock does not make it unusable (the pause rule).
- **Binding:** `key_backup_id` and the intent bound to it (section 2). The
  binding counts as **verified** once this process has computed the id from
  the material; writes and the switch need that. Clears may use the disk
  binding.
- **The intent's three values:** on, off (explicit), missing.

| Usable local key | Intent (bound) | Availability | Desired record |
| --- | --- | --- | --- |
| yes, binding verified | on | `Available` | a key record for this id, stored by this install (`key_backup_written_here` equals this id). Otherwise one store with the flag on, read back, then `key_backup_written_here` saved |
| yes (disk binding) | on | `NoScreenLock` (definitive) | no key record for this id (the pause rule below) |
| yes | on | `NotReady` | untouched: no write and no clear; retried next probe |
| any | any | `Unknown` or `NoPlayServices` | untouched; retried next probe |
| blob present and usable | off, and `key_backup_ask` does not name this id | answered | no key record for this id, retried each probe until it holds (an explicit off is the user's choice, so it may run before an unlock, on the disk binding; "usable" is the same silent C1 decrypt as the pause rule, round 10) |
| blob present, not usable (key-lost or a failed load) | off | any | untouched: an explicit off whose clear never landed is **suspended** while the key cannot be read, because the record may now be the only readable copy and is kept as the way back (question 18, the owner decided on 2026-12-20: suspend the clear, the recommendation). It resumes when the key can be read again; a key-lost reset does not drop it: the reset save moves the id into `key_backup_suspended_off` (since round 11 a create or import no longer unbinds before its store; its bind save of another id ends the off), and a later restore of that id binds intent off, so the clear lands once the local copy is safe (D6, question 19); a new key does not list it (R3 of round 8; section 3, "What key-lost pauses") |
| yes, binding not yet verified in this process | on | `Available` | untouched until the unlock verifies the binding (a write needs the material) |
| blob present | missing, unbound, or off while `key_backup_ask` names this id (nobody has chosen yet: "The one question") | any | untouched: no write and **no clear** |
| no blob; or blob not usable | on or missing (any, with no blob) | answered | untouched (B1; F1 of round 6 for key-lost) |

**What key-lost pauses** (question 18). While the phone is key-lost, every
cloud change for its own key is paused: writes, replacing another record,
the pause rule's automatic clear, listing new ids (C2 of round 7), and an
explicit off whose clear had not landed when the key was lost. That last
one is **suspended, not cancelled**: the intent stays off on disk, and the
clear resumes when the key can be read again (the C1 check passes at a
later probe), and then runs as the off row says. **An unbind does not lose
it** (F2 of round 9, D6). Since round 11 the only save that unbinds
without binding is the reset's (section 2: create, import and restore no
longer unbind before the store). Whether the off is suspended is decided
from **what is on disk plus a C1 load result** (round 11; `onboarding.key_lost`
is memory-only, so there is no persisted flag to read, and no field is
added for it): the bound intent on disk is off, `key_backup_ask` does not
name that id, and the reset is a key-lost
reset, which reset step 1 establishes from the session's key-lost state or
its own silent C1 load (`AliasMissing` or `Invalidated`; any other load that
fails is treated the same since 2026-12-29, R5). That reset save writes the id into `key_backup_suspended_off` and drops
its marker. The next bind save consumes the field: a restore of that same id
binds it with intent **off**, after the Keystore store has succeeded, and
sets the `Clear` marker, so the tombstone lands once the local copy is
safe. That tombstone dispatches only after the bind save is on disk, never
from the pending bind in memory (round 10); a bind of any other id drops the field (that key's off ends with
it). **A reset with nothing bound keeps the field as it is** (round 10):
only a save that removes a binding overwrites it, with the suspended id or
with nothing. A failed create of Y no longer touches the binding (round
11), so X stays bound with its off and the suspension simply continues; a
later key-lost reset then carries X into the field. Either way the record
is never cleared while the key cannot be read.

**A new key on a key-lost phone does not list the suspended id** (R3 of
round 8). Consistent with C2 and question 18, a create or import of a
different key leaves the old record in place, and its bind save drops
`key_backup_suspended_off` (D6), so X's off is gone, not waiting. Once the entry
is read, Settings shows the "different key in backup" state with "Remove it", so
removing it stays the user's explicit choice. An import of the same key X
never lists X: it binds X again (the key is back) with the import page's
switch value, except that while `key_backup_suspended_off` is X an untouched switch
yields to it and binds off, and so does one while the disk binding is X
with intent off (KR1 of round 10, extended in round 11; approved by the
owner on 2026-12-20, D8).

Ids the user listed in `key_backup_removed` before the key was lost are
already acknowledged removals and are still cleared (section 3,
acknowledged removals).

Two rules hold in every row with an answered result, whatever the local
key:

- **A key record for an id in `key_backup_removed` is replaced by the
  tombstone.**
- **A damaged record is a foreign one** (section 2): never touched without a yes.

**"No key record for this id" already holds**, with no `storeBytes` call,
when the entry is missing (section 2), the tombstone, or a key record for
another id. It does not hold when the entry is a key record for this id.

**Missing never clears.** A missing (or unbound) intent is shown as off and
never causes a write or a clear; only an explicit off, or the pause rule
with intent on, does. Missing is what an upgrader has, and also what a phone
has whose restore bind did not land, or whose key changed without a bind
(section 2). For all of them the entry is left as it is; the switch shows
off, and the user's next choice on it is saved as an explicit value.

Entries for a different id are never in the desired state of any row: they
change only with an acknowledgement, or when their id is in
`key_backup_removed`.

- **Failure and timeout are different outcomes.** A `storeBytes` call
  *fails* when Play services returns an error. It *times out* when the
  bridge's 10-second wait ends with no answer; it may still land, and the
  bridge holds it (above). **Two errors are not failures:** status 20 (the
  connection was lost during the call; the store may have landed) is
  handled like a timeout whose Task has resolved, so the job reads the
  entry and the reconcile settles it; `FEATURE_NOT_SUPPORTED` is `Unknown`.
  Both keep the intent.
- **A write that fails** records the intent as **missing**, never as off,
  also for a first write (2026-12-29, U3b; before, a failed first write
  recorded off). An off is the user's word, and a later import of the same key
  would take it for that. So a failed write never queues a clear either. One
  store means there is no half-written state to clean up; the next probe reads
  what is there.
- **A timeout, of a write or a clear,** keeps the intent and queues nothing
  new until the Task resolves; then the job re-reads and the reconcile
  settles it.
- **`KeepCloudBackupOff`** saves the intent off, bumps the generation and
  queues a clear.

### Writes

A write happens only while `Available`. If the fresh E2EE or screen-lock
check fails inside the job, the job writes no key record; writing it with
the flag false would still leave a copy for device-to-device transfer. That
failure is a **pause**: the intent is kept, and nothing is cleared unless
the pause rule's own conditions hold (`NoScreenLock`).
Only a Play services error from `storeBytes` itself counts as a failed write
and records the intent missing (section 3, "One rule for the Settings
switch"). A
timeout does not (the reconcile rule above).

- **A write is durable across restarts** (F3 of round 6).
  `key_backup_written_here` is saved only after the store resolved and a
  read-back shows the record. Until then the reconcile keeps storing. It
  records that this install stored the record, not that Block Store still
  has it (a crash can take it back, section 2, "Fewer reads"); the reconcile
  and the switch always need the record itself as well. After
  a restore (section 4) it is absent, so the restored phone stores the
  record with its own flag on, however many restarts that takes.
- **`key_backup_cleared_here` is saved** (round 10) when a clear for an id
  resolves or its read-back shows the tombstone, in the same save that
  settles the marker; it is keyed by id, so a stale value for another id
  never picks the "removed" copy. It holds no secret. A reset and an unbind
  leave it as it is (it names a past tombstone, still true), and so does an
  import of that same key, whatever its switch says; a later
  successful write for that id clears it, in the save of
  `key_backup_written_here`.
- **Read-backs compare exact bytes** (C6 of round 7). A write's read-back
  must return the full record bytes it stored; a clear's must return the
  tombstone's exact bytes and length. Anything else is not the desired
  state. The compare runs **in the Kotlin bridge**: the expected bytes (the
  tombstone, or the record the shell rebuilds from the material it holds)
  are passed down with the read, Kotlin compares them with what
  `retrieveBytes` returned, zeroes both, and returns only match or no
  match, so the stored record's bytes never come back across JNI for it.
  This holds for a read in a later process too, since the expected bytes
  are rebuilt, not remembered.
- **Row-1 retries are capped** (C8 of round 7): at most one store per probe
  and three per process for the same id. The cap counts only mismatched
  read-backs, timeouts and status 20 (a result other than `Available` is not a
  retry).
  After the third, the job stops for this process, the app says that it does not
  know yet whether the key was saved (the record may be there, and the intent stays
  on; 2026-12-29), and the next process (or a user tap on the switch) tries again.

### The pause rule (screen lock removed later)

The job clears (stores the tombstone, section 2) **only** when all of these
hold:

1. The result is **definitive**: `NoScreenLock`, never `NotReady`,
   `Unknown` or `NoPlayServices`.
2. A **usable local key** exists, **checked inside the pause job, at clear
   time** (F1 of round 6, tightened by C1 of round 7). A failed check also
   suspends an explicit off whose clear has not landed (question 18, the
   owner decided on 2026-12-20: suspend the clear, the recommendation; the
   reconcile table): the job decrypts the
   blob silently (`load_secret_protected`, as boot does, no prompt),
   computes the id of the material, zeroizes it, and requires that id to
   equal the record's header id and the disk binding. **Any failure leaves
   the record untouched**: no blob, key-lost by either reason
   `classify_load` (`graffito-platform/src/keychain/outcome.rs`, about line
   102) gives (`AliasMissing` or `Invalidated`), a `Failed` load (a damaged
   blob, a bad GCM tag, a `getKey` that throws), or an id mismatch. The
   mismatch case covers a **stale disk binding**: a feature-off build that
   changed the key without unbinding, or any path where a save was skipped
   (for example `activate`'s `save_config` at about line 1723, which runs
   only when auto-unlock is off; the bind is its own save and never relies on
   it, but the pause job does not trust that either). Because the job checks
   the material itself, the pause rule needs no unlock in this process.
   `load_secret_protected` returns a plain `String` today (`android.rs`,
   about line 446), so the pause job, and the explicit-off clear that runs
   the same check (round 10), wrap it in a zeroizing type at once
   (or U1 adds a variant that returns one), and zeroizes it after computing
   the id.
   - **Why a later lock removal does not break this.** The Keystore key is
     deliberately **not** auth-bound: `android.rs` (module comment, about
     lines 18-25) says `setUserAuthenticationRequired` is not set, because
     it would permanently invalidate the key when the screen lock is
     removed. So removing the lock does not make the local key unusable,
     and a pause clear on lock removal never destroys the last readable
     copy. U0 leg 14 confirms it on a device.
     From API 36 a new key also has `setUnlockedDeviceRequired(true)`: it
     cannot be used while the phone is locked, and on API 36 emulators it
     stayed usable after the lock was removed (not measured on a device).
3. The entry is a key record for that key's id. Anything else already
   counts as cleared.
4. The persisted intent is **on**. With an explicit off the reconcile row
   for off clears anyway; with a missing intent nothing is cleared.

Then:

- It keeps the user's intent (`key_cloud_backup` in `config.json`).
- It shows the switch off and disabled with the reason (no screen lock),
  with the removal wording, and shows the one-time snackbar (section 6).
- Once a lock is set again the result may first be `NotReady`; the switch
  then shows that text (section 6). When a later probe is `Available` and the intent is still on, it writes
  again (one store) and says so. That needs the material, so on a boot
  without auto-unlock it waits until the key is unlocked.

**No usable local key and a key record** (for example a device-to-device
restore onto a phone with no lock, or a key-lost phone): the entry is
**never** touched, unless its id is in `key_backup_removed`. Welcome says to
set a screen lock to continue (section 4).

**A backup for a different key** is never cleared on lock loss: it is
not this phone's key, and clearing it may destroy its only copy. The
trade-off is that such a backup may keep syncing (or sit) without our
oversight.

**The window we cannot close from the app.** Between the lock being removed
and the app's next run, Play services may sync an entry stored with the flag
on. Nothing bounds that window: the app may go unopened for weeks, be
uninstalled, or the phone may be restored and the app never opened.

- Whether that sync uploads the key without E2EE is UNVERIFIED. **We assume
  that it does** (question 22), and the app says so where the backup is
  turned on.
- The same holds for a record that stays in Block Store while the result is
  `NotReady`: the normal state after a restore, for a while.
- **No background job.** A periodic job that probes and tombstones was
  considered; the owner decided on 2026-12-20 not to build it (question 2).
  The window is narrowed only by the app's own probes.

### Elsewhere

**Without Play services** (devices without Google services, Play services
disabled, the Slint build): the switch is shown off and disabled with the
reason, nothing is written or cleared, and the app works as today. We expect
the client library to stay inert behind the `GoogleApiAvailability` check
(INFERRED; D6 checks it).

**The intent is the only trigger for a write.** The intent is
`key_cloud_backup: Option<bool>`, bound to `key_backup_id` (section 2).
Only a **persisted, bound and verified** on-intent may cause a write.
Rules:

- **Missing means off for display and writes, and never clears.**
  Existing installs upgrading to this feature have no value, so nothing is
  uploaded until the user turns the switch on, and no tombstone is written
  either (section 2: a missing entry is already cleared).
- **On the two pre-save pages** (recovery phrase, import), the switch shows
  a proposed value. It is on by default when `Available`. A user change
  there sets `touched`, which lives only until the key is saved, and on the
  import page only until the text names another key (U3a).
- **At save,** the intent is bound to the new id. While `Available`:
  `(switch || touched).then_some(switch)`, so shown off and untouched, from a
  moment before, records **missing**. While not `Available`:
  - moved **on by hand**: **on**, without a marker (2026-12-29, U3b). It is
    written once the check says `Available`; before, it was forgotten.
  - moved off by hand: off, but **missing** when a key record for this id may
    already be in the entry (round 11: an **import** whose record the last read
    found, or while the entry's state is unknown; a create makes a new key and
    cannot have one), so a copy that may be the only one is not tombstoned.
  - untouched: **missing**, the value for "no choice saved". Under `NotReady`
    it is off with `key_backup_ask`, which says that nobody chose, and the app
    asks once later ("The one question", below).

  An off is saved only where somebody chose it. The page says why the switch
  is off, and if the user locks and unlocks the phone while on it, the switch
  turns on (below). KR1's untouched switch with `key_backup_suspended_off`
  naming the id still binds off (the user's earlier choice).
- **The Settings switch** shows and sets the persisted intent for the bound
  id. It never derives a value from availability or `touched`. Settings is
  reached only with the key unlocked (INFERRED, checked in U3b), so the
  binding it shows has been verified.
- **When a reason clears on resume:**
  - On the two pre-save pages, the switch becomes enabled and on unless
    `touched`.
  - In Settings, it follows the persisted intent: with intent on, the
    reconcile rule writes again ("Google backup is on again."); with intent
    off, it stays off.
- A restore from backup binds the intent on if availability is `Available`
  or `NotReady` at that moment, in the same save that writes
  `key_backup_id` (section 4, step 5). `NotReady` is what a phone answers
  right after a restore, so without it nearly every restored key would end
  up with backup silently off; nothing is written until `Available`, and
  nothing is cleared on `NotReady`. Otherwise it records the intent
  **missing**, not off (round 10).
  This **differs from "At save"**, which can record off: for a new key there
  is no record, but a restore's record is the copy just restored from, and
  an explicit off would tombstone it at the next probe. Missing shows as
  off and never clears, so a restore never leads to a pause or off clear
  without a user choice; Settings then shows the "copy from before" state
  (turn it on, or "Keep Google backup off"). The exception is the restored
  id held in `key_backup_suspended_off`: it binds off, the user's earlier choice (D6,
  question 19). The same holds, with `Clear`, for a restored id that is still
  the disk binding with an off the user chose (`key_backup_ask` not naming it; U3a).
- **An import of the same key X while `key_backup_suspended_off` is X, or while the disk
  binding is X with intent off** (round 10; the second case added in round
  11, because a key-lost boot offers only the phrase import and no reset
  has filled the field; it extends question 19 to import, **approved by the
  owner on 2026-12-20**, D8). The disk-binding case covers both key-lost reasons,
  `AliasMissing` and `Invalidated` (round 13). It does not apply while
  `key_backup_ask` is X: nobody turned that off ("The one question", below):
  - an untouched import switch yields to the field: the bind save binds X
    with intent off and sets `Clear`;
  - a switch the user deliberately turned on (`touched`, on) wins: X binds
    on by the usual rule and the field is dropped;
  - the page never shows on and then saves off. Before the id is known
    (no valid material yet) the switch shows its proposed value and Save
    is disabled; the id is computed as soon as the material parses,
    before Save is enabled, and if it equals the field and the switch is
    untouched, the switch shows off with the note "You turned Google
    backup off for this key earlier." (copy proposed, for design review)
    before the user can save. (That Save stays disabled until the material
    parses is INFERRED from the import page and is checked in U3a.)
- "Keep Google backup off" (section 6) saves it off.
- **One rule for the Settings switch: it shows on exactly when the bound,
  verified intent is on AND the entry is a key record for that id.** Under
  `NotReady` it shows off and disabled even then, with the "not ready yet"
  text, which says that Graffito leaves the copy there as it is (section 5).
  - A write whose `storeBytes` call returns a Play services error records the
    intent as missing. A failed in-job E2EE or screen-lock check does not: it is
    a pause that keeps the intent (the Writes section above).
  - A **user-initiated** write refused because the backup holds another id
    (or a foreign record) also records missing, and opens the replace
    confirm (section 4). A write the reconcile starts by itself keeps the
    intent and opens nothing (C5 of round 7).
  - The reconcile rule makes no `storeBytes` call when the entry already
    matches the desired state, except the one store an inherited marker asks
    for (durable state, below).

**Turning the switch off** saves the intent off and queues a clear.

**Saving the intent** (R1). The backup fields are saved with
`write_atomic`, and the result is checked:

- A failed save of "on" is reported, and nothing is queued.
- A failed save of "off" is reported too, and the switch does not claim off.
  It stays on, with the turn-off failure message, and no clear is queued
  until the save succeeds.
- **`ConfirmReplaceCloudBackup` saves intent on first** (F5 of round 6).
  The confirm binds intent on for the current id in one save, and only then
  queues the write with `ack_replace` for the old id. A failed save is
  reported, nothing is queued, and the switch stays off.
- Each direction has a test with an injected write failure.

**Acknowledged removals** (R3, revised in round 6). When the user has
acknowledged removing an id that this phone's intent cannot reach ("Use a
different key…", the replace confirm, or the create guard in question 11),
the id is **added** to `key_backup_removed` (section 2), under the same
atomic-save rules. Ids are added, never overwritten (F2 of round 6): two
resets in a row keep both ids. A plain switch-off needs no entry: intent off
with a local key already drives the clear (the reconcile table).

- **A write wins for its own id.** Queueing a write for an id first removes
  that id from the list, in the same save that binds its intent on.
  Otherwise the list would clear, on every probe, the backup the user has
  just turned on.
- The reconcile honours the list on every probe, **with or without a local
  key**: a key record for a listed id is replaced by the tombstone. With one
  entry, "done" is simply that a read shows the entry is not a key record
  for that id, so no reasoning about phase order is needed. Listed ids stay
  listed (section 2), so a late landing is repaired at the next read; the
  unsettled marker (durable state, below) decides when reads happen.
- **A listed id is never offered and never read.** Welcome does not count
  its record as a saved key, and the tap's verified read refuses it
  (section 4). Otherwise a restore would turn the intent on for the removed
  key and "a write wins" would drop it from the list, bringing the key back.
- This is the one exception to "no usable local key: untouched". It applies
  only to ids the user acknowledged.

**"Use a different key…"** (`delete_secret(KEYCHAIN_ACCOUNT)` in
`graffito-shell/src/app/screens/modals.rs`) also clears, through the backup
queue. Otherwise the old key survives an uninstall [G] and comes back on the
next Welcome. **Order and precedence** (F6 of round 6):

1. **The id is computed from the material** in `State.material` (the
   session cache set by `activate`, `graffito-shell/src/app/mod.rs`, about
   line 501), or else is the id this process verified at its unlock; it is
   never taken from an in-memory field that may not be on disk yet. That
   Settings is reached only with the key unlocked, so one of the two is
   present there, is INFERRED from the shell's routes and is checked in U3b.
   **While key-lost** (the session's in-memory key-lost state is set, or
   the reset's own C1 load positively establishes key-lost: `AliasMissing` or `Invalidated`), reset
   lists **nothing**, whatever the disk binding says, and the backup is left
   alone (C2 of round 7). **Any load that does not open the key, or opens another one, leaves the
   record** (2026-12-29, key review of U3b; it replaces R5 of round 8, which
   stopped the reset at a transient `Failed` load). As built: once the reset is
   confirmed, a worker loads the saved key without a prompt and compares its id.
   Only if it opens and matches is the id listed. With any other answer nothing is
   listed, the reset goes on as for a lost key, and Welcome says "Graffito couldn't
   check your saved key, so if this phone's Google backup holds a copy of it, that
   copy was left there." The answer counts only for the wallet and the screen the
   reset was confirmed on. While the worker looks, the status line says "Graffito is
   checking your saved key before it removes it…". After 10 seconds without an answer
   nothing is erased, for the erase would call the same key store on the shell's
   thread: "Checking your saved key took too long, so nothing was removed. Try again."
   A later try is a look of its own, and the late answer is dropped by its number.
   None of these lines shows on another page or for another wallet.
   - **The key-lost recovery path this plan owns** (question 7; U5 is not
     built). On a key-lost phone with a key record for the lost key,
     Welcome keeps Continue hidden while the dead blob is there (the
     key-lost state hides the door today: INFERRED from the unlock key-lost
     path, `graffito-shell/src/app/screens/ui.rs` about line 140, and checked
     in U3b by the test below). "Use a different key…" deletes the
     blob and alias and lists nothing; Welcome then has no local blob, the
     backup refresh finds the record, and "Continue with saved key"
     restores it through section 4's normal restore path (fresh Keystore
     key; it binds intent off when the id is the one whose off was
     suspended, D6). This is the path the
     key-lost card points to (section 4).
   - **It is mid-session only** (F1 of round 9). "Use a different key…"
     exists only in Settings (`SettingsScreen.kt`, about line 648, which
     dispatches `OpenResetConfirm`; no other screen does). A phone that is
     key-lost **at boot** lands on Welcome, which has no route to it, so the
     path above applies only when key-lost is set mid-session (the unlock
     or reveal-private paths below) while Settings is reachable. The known
     route is reveal-private, which runs from Settings; whether a key-lost
     found at unlock leaves Settings reachable is INFERRED not to (the
     unlock path routes to the key-lost state) and is checked in U3b. On Welcome
     the key-lost card names only what is there: import the recovery
     phrase, or restore the backup on another phone.
   - **Key-lost found at confirm time** (2026-12-29; before, the dialog was to ask
     again): the reset goes on, the record stays, and Welcome says so (above).
   - **An unbind carries a suspended off** (F2 of round 9, D6). The reset's
     unbind removes the binding and the intent off for the lost id, and
     drops its marker (below), but writes the id into
     `key_backup_suspended_off` in the same save, when the bound intent on disk is off and
     the reset is a key-lost one (round 11: disk plus the C1 result). Two
     sequences:
     - *Sequence A:* a suspended off for X; key-lost is set mid-session; the
       user resets from Settings; Welcome offers X's record; "Continue with
       saved key" restores X. The bind save, made after the Keystore store
       succeeded, binds X with intent **off** (the owner's decision on
       question 19), consumes the field and sets `Clear` for X, so the
       tombstone lands once the local copy is safe and the user's earlier
       off is kept.
     - *Sequence B:* a suspended off for X; the user creates Y and the
       Keystore store fails on the invalidated key. Since round 11 no
       unbind runs before the store, so X stays bound with its off, the
       suspension continues, nothing was listed and X's record is
       untouched. The dead blob is still there, so the phone
       is still key-lost and shows the same key-lost card as before (F1).
       Nothing is lost.
   The flag can be set mid-session,
   not only at boot: by the unlock path (`graffito-shell/src/app/screens/ui.rs`,
   about line 140) and by the reveal-private path
   (`graffito-shell/src/app/screens/settings.rs`, about line 1621). Setting it
   bumps the backup queue's generation, so a queued job re-checks before it
   acts.
2. **One save** adds the id to `key_backup_removed`, removes
   `key_backup_id` and the intent, removes `key_backup_written_here` and
   `key_backup_ask`, and
   sets `key_backup_unsettled` to `Clear` (C4). **While key-lost** it lists
   nothing and sets no `Clear` (C2), and drops any marker for the lost id
   (the unbind rule below); it still removes the id and the intent. If it
   fails, the reset stops
   with an error, the key is not deleted, and memory keeps the old values
   (C7).
   - **The dialog's backup sentences** ("Graffito removes this key's copy from
     this phone's Google backup if it can…") are shown only when the last read found a key
     record for this id, or the entry's state is unknown; they are never shown
     while key-lost.
3. **Then** the Keystore entry is deleted (`delete_secret`), then the clear
   is queued. **The delete's result is checked** (round 10): today
   `delete_secret` removes the blob first and then discards the
   `deleteEntry` result (`delete_secret` in `android.rs`). The next
   `store_secret_protected` picks its key in `key_for_store` with
   `level::plan_key`: when `getKey` returns null it makes a new key
   (`TeeOnly` next to a blob, `StrongBoxThenTee` without one), so a missing
   key no longer breaks the restore that follows a key-lost reset. A
   permanently invalidated key left next to a blob still fails the store. U1 (the key and
   crypto unit, `graffito-platform`) changes `delete_secret` to delete the
   alias **first** and return its error, and only then remove the blob
   (that result returned too). **A missing alias counts as success**
   (round 11, narrowed in round 12; MEASURED on emulators: `getKey` returns
   null for it and `deleteEntry` returns normally): only `getKey` returning null, or
   `deleteEntry` failing with `KEY_NOT_FOUND`, means there is nothing to
   delete, which is the key-lost `AliasMissing` case. **`containsAlias`
   false is unknown, not missing**: `android.rs` (about lines 112-118)
   notes that it returns false on any keystore error, so it cannot
   establish absence; a `containsAlias` false stops the reset with an
   error. Any other error fails the reset too. A failed alias delete stops the reset with
   an error while the blob is still there: the key is unchanged, so a
   usable key still unlocks and Settings, with "Use a different key…",
   stays reachable for a retry (a key-lost phone stays in the same
   mid-session Settings session it reset from). The save of step 2 has
   already run, so the key is unbound and its id listed, and the listed-id
   rule still tombstones that record at the next read, which is what the
   user confirmed; while key-lost, nothing was listed and nothing is
   cleared.

A crash between 2 and 3 leaves a local key whose id is listed as removed.
**The list wins for the backup**: the next probe tombstones the record. The
local key is kept, because the app never deletes a local key it was not
told to delete in this process. On the next unlock it binds with the intent
missing (or off with `Clear` when `key_backup_suspended_off` names it, KR2 of round
10), so the switch shows off, and the user can reset again or turn
backup back on (which removes the id from the list, "a write wins").

**A new key while only a backup exists** (create or import after the
"Replace the saved key?" guard):

- The guard's acknowledgement for the old id or token is carried durably:
  the pre-store save (round 11; the unbind save before then) writes it as
  `key_backup_replacing` (C3 of round 7). Every pre-store save overwrites
  that field with this flow's acknowledgement or with nothing (R2 of round
  8), so an acknowledgement never outlives its flow.
- If the Keystore store then fails, the flow's error path saves
  `key_backup_replacing` cleared; nothing is listed.
- If it equals the id being bound (the same key typed again), it is
  dropped, never listed.
- With the switch on, the bind save moves it into the write's `ack_replace`
  **and also lists it** in `key_backup_removed` (R2 of round 8), so if the
  write never lands, the old record is still cleared and never offered; the
  write replaces the backup in one store.
- With it off, the bind save moves it into `key_backup_removed`, and the
  old backup is cleared, so the warning's "in this phone's backup too" stays
  true and nothing points at a key this phone no longer uses.
- If the bind never lands (a crash between the Keystore store and the
  bind), the next unlock consumes `key_backup_replacing` into
  `key_backup_removed`, in the same save that binds the computed id with
  the intent missing (or off with `Clear` when `key_backup_suspended_off` names it,
  KR2 of round 10): the user acknowledged the replacement, so the old
  record is cleared rather than left live with nothing shown.
- **A create or import on a phone key-lost by `Invalidated`** (the alias is
  still present) must remove the dead alias first, or `store_secret_protected`
  fails (round 13): next to a blob, `key_for_store` (`level::plan_key`) uses
  the key it finds, and a permanently invalidated one cannot seal. After the pre-store save and
  before the store, the flow deletes the alias by the round-12 rules: only
  `getKey` null or `deleteEntry` with `KEY_NOT_FOUND` counts as missing,
  `containsAlias` false is unknown and stops the flow with an error, and
  any other error stops it too, with nothing stored. Deleting it loses
  nothing (that key can no longer open the blob), and the new blob
  replaces the old one atomically. For `AliasMissing` there is nothing to
  delete. Tests: an import on an `Invalidated` phone deletes the alias,
  then stores and binds; with the delete failing, nothing is stored and
  the binding is unchanged.
- **While key-lost** (C2 of round 7), a create or import accepted through
  the guard (`CreateReplaceAck::KeyLost`) yields **no** acknowledgement and
  sets no `key_backup_replacing`: the backup may be the only readable copy
  of the lost key. With the switch on, the new key's user-initiated write
  then meets the old record and opens the normal replace confirm; with it
  off, the old record is left, and Settings shows the "different key" state
  (below). `CreateReplaceAck::SavedWallet` keeps its meaning. A suspended
  explicit off of the lost key is not listed either (R3 of round 8); the
  old record shows as "different key" with "Remove it".
- **A new key over the one saved on this phone** (2026-12-29) takes no copy away:
  the question before it ends with "If this phone's Google backup holds a copy of
  the old key, that copy stays there. You can remove it in Settings afterwards."
  The new key's write is then refused. While its switch is on, the page of the new
  key says so in place of the on note, and one toast does once it is open.
- **A guard answered while the entry was unknown** yields no
  acknowledgement (X4). With the switch on, the write later meets the old
  record and opens the replace confirm; with it off, Settings shows the
  "different key" state once the entry is read.
- Open question 11 decided the off case (clear). Clearing may destroy the
  old key's only copy.
- **The create guard waits until the backup state is known.** On a restored
  phone, `saved_key_present` arrives late, after the backup-queue refresh.
  The question is asked while the entry has not been read:
  - before the first probe answers (`fresh: false`);
  - while the result is `Unknown` and the entry has not been read;
  - while it is `NoPlayServices` and there is no local key.

  A failed probe does not count as an answer. A create or import in that
  time asks the guard question first ("Replace the saved key?"), as it does
  today while the boot probe is pending. As built (U3a): not through
  `create_guard_pending`, which greys Welcome out and would do so for good
  under `NoPlayServices`; a yes given in that time is about no record, so none
  is listed for removal. Wording for the unknown case is a
  proposal for design review: "Graffito couldn't check for a saved key in
  Google backup. A new key may replace one there." (proposal)

### The one question, for a key made before the check was ready

A new phone often answers `NotReady` while its owner makes the first key, so
that key records backup off. The owner of the phone never chose that.
**Decided on 2026-12-28 (question 20):** the app asks once, when backup
becomes possible.

**What is saved.** `key_backup_ask` holds the id of the key to ask about.

- **Set** only in the bind save of a create or an import, when the result at
  that moment is `NotReady`, `touched` is false, and the key was not turned
  off by hand before (an import that binds off by KR1 sets nothing).
- An import that records missing under `NotReady` (its record may already be
  in the entry) sets it too.
- **Dropped** by a restore's bind, by a bind or an unlock bind of any other
  id, by a reset, and by every choice on the switch or "Keep Google backup
  off", each in the save it makes anyway.
- A watch-only key is asked like any other, because it is offered the switch
  (question 8).
- **While it names a key, that key's off is not the user's choice**, and every
  rule treats it as missing: the off row stores no tombstone, a damaged record
  is left alone, no `Clear` marker is set for that id, and Settings shows
  "copy from before", never "removing", if a record for it is there. An entry
  that lands late after an import under `NotReady` therefore survives until
  the user has answered. A
  re-import of the same key also does not count as "turned off earlier" (KR1's
  disk-binding case): it follows the usual rule and shows no such note, and a
  key-lost reset does not write the id into `key_backup_suspended_off`.
- A create or import that dies between the Keystore store and the bind leaves
  the field unset, so that key is never asked about. The switch is in
  Settings.

**When it is shown.** The shell sets `show_cloud_backup_ask` only when all of
this holds:

- the notebooks list is the screen, with no other dialog open and no unlock
  or person check waiting;
- the key was unlocked in this process, its binding is verified, and
  `key_backup_ask` is its id;
- the latest probe of this process says `Available`. It is the ordinary probe
  (boot after `BOOT_DEFERRED_DELAY`, or resume). The question starts none of
  its own, so nothing is added to the launch path;
- it was not shown before in this process, unless it was taken down without an
  answer (below).

If the app locks or the list is left by something other than an answer, the
dialog is taken down and nothing is saved; it can come back when the
conditions hold again.

**The answers.** Each counts as asked, and the key is never asked about again.

- **Back up** runs the switch's own path: the same check that the person is
  there when the key is not in memory, the same save (intent on, the `Write`
  marker, and `key_backup_ask` dropped, in one save), then the same write
  with its fresh check, and the replace confirm if the entry holds another
  key. **If the check no longer says `Available`** (2026-12-29), the yes is saved
  without a marker and the write waits, as for a switch moved on by hand; no
  question opens by itself later. The same holds for "Replace key": the yes to that
  one record is kept in memory, and lost with the process. If the person check is cancelled, a save drops the field and records
  the intent **missing**, not off: backup stays off, a copy that is there is
  not cleared after a "yes", and the unlock's own message shows.
- **No thanks, when the dialog named a copy** (its second body, section 6), is
  an **explicit off, the same as turning the switch off**: one save drops the
  field and binds the intent off, with the `Clear` marker, and the key record
  for this id is cleared.
- **No thanks, when the dialog named no copy**: one save drops the field and
  records the intent **missing**. Nothing is stored or cleared, also when a
  record for this id lands while the dialog is open or later. An off would
  clear that record without a word to the user.
- **Back** (dismissed) is no choice to delete anything: one save drops the
  field and records the intent **missing**, whichever body was shown. Nothing
  is stored or cleared.
- **A tap outside is no answer**: the dialog stays. It opens by itself over
  the list and is asked only once, so a tap meant for a row would answer it
  for good. For the same reason the buttons and Back count only once the
  dialog has been up for half a second.

With the intent missing, backup stays off, and Settings shows "copy from
before" if a record for this id is there, with "Keep Google backup off" to
remove it. The body is chosen when the dialog opens, from the last read, and
does not change while it is open; the shell remembers which one it showed.

**What a crash or a failed save leaves.**

- Before the answer's save: the question is still open and is asked again in a
  later process. Nothing was stored.
- After the save for "Back up" and before the store: intent on and the
  marker are on disk, so the next process stores the record by the ordinary
  reconcile rule, once the key is unlocked and the result is `Available`. It
  does not ask again.
- A failed save of "Back up" shows the turn-on failure, and one of "No thanks"
  or a dismissal shows nothing. Either way the question is not repeated in this process, but
  a later one may ask again, because the disk still says it was not asked.
- A store that fails follows the ordinary rule for a failed write
  (intent missing, the turn-on failure message). The question does not come back.

### Durable state and memory (round 7)

**A different key's backup is never left live with nothing shown** (C3).
Whenever the last read finds a key record (or a foreign record) whose id or
token is not the bound id and not listed, Settings shows the state "This
phone's Google backup holds a different key", with a **Remove it** action
(`RemoveOtherCloudBackup`). The action asks to confirm ("Remove that copy from this phone's Google backup? Make sure you still have its recovery phrase or key backup."), then lists the id or token and queues the clear.
It is not offered while key-lost, since the other record may be the lost
key. (copy proposed, for design review)

**One durable "unsettled" marker** (C4 of round 7, R1 of round 8).
`key_backup_unsettled` holds `Write` or `Clear` **and the target id or
token**. It is set in the save that precedes **any** store being dispatched,
so a crash after dispatch is never forgotten:

- user-started stores: a create, import or restore bind with the switch on,
  or "Back up" on the one question (`Write`; not a restore bound under `NotReady`, which stores nothing yet:
  the reconcile sets the marker when it does); the intent-off save of a switch-off (`Clear`);
  `KeepCloudBackupOff`'s save (`Clear`); the confirm of "Remove it" for a
  different key (`Clear`, with that id or token); the reset save (`Clear`,
  for the listed id); an off-row clear that starts with no marker, such as
  an import bound off over an existing record for the same id (`Clear`,
  for that id, set in the bind save); a bind save that moves an id into
  `key_backup_removed` (`Clear`, for that id, unless the same save starts a
  write: then the marker is `Write` for the new id, and the listed id is
  covered by the definition of cleared below, since a live record for a
  listed id is one on which the listed-id rule would store);
- stores the reconcile starts by itself: the pause rule's clear, the
  listed-id re-tombstone, and the post-restore rewrite (`Write`). Each saves the marker before it
  dispatches, like a user-started store.

`RemoveOtherCloudBackup` is the "Remove it" confirm above; the bind save
that moves `key_backup_replacing` into the list is the "bind save that moves
an id" above. The marker holds one value; every save that sets it states
the one it holds.

**What an unbind save does to the marker.** (Since round 11 "unbind" here
means the reset save, or a bind save replacing an old binding.) A marker
whose id is the id being unbound is dropped by that save, unless that id is in, or
enters, `key_backup_removed` (then it stays, `Clear`, because the listed-id
rule still drives it). So a key-lost reset that lists nothing sets no
`Clear` and drops any marker for the lost id (C2; the Q7 recovery path
then offers the backup without a "removing" line), and the unbind before a
new key on a key-lost phone drops it too (R3: the old record shows as
"different key" with "Remove it", not "removing"). The drop is part of the
pending bind's payload (R4). An unbind of a lost id whose off is suspended
also writes that id into `key_backup_suspended_off` (D6), which is what
lets a later restore of it bind off.

**When it is cleared.** Only by a save made after a read shows an entry on
which **no rule would store**, in a process with no unresolved store. The
rules are the write rule, the off and pause rules, the listed-id rule, and a suspended clear (question 18): while the key
cannot be read, an explicit off whose record is still there counts as a
rule that would store once resumed, so a read during suspension never
clears the marker. Resumption itself is driven by the intent off on disk,
not by the marker. Read-backs compare exact bytes (C6). A store that
returns an error is followed by a read, never assumed to have failed
cleanly.

**A marker inherited from an earlier process** is not cleared by its first
confirming read: a store dispatched by the dead process may still land, and
there is **no fixed time** after which it cannot (section 1: it lands when
Play services runs again, however long that takes). So no timer decides.
The rule rests on order instead (it replaces the timed window of round 9):

- A process that started with a marker on disk clears it only by a
  confirming read made after **a store of its own**, sent in this process,
  has resolved **OK**. An error or status 20 does not count, whatever the read
  then shows. That store went into the queue after the dead process's, so
  the old one has landed before it, or never will. Measured in 25 of 25
  rounds on an emulator with a frozen Play services. For a disabled one there
  is a single run, in which no late landing was seen.
- If the entry already looks right, the process still makes that one store
  of the desired record: the key record again with intent on and
  `Available`, or the tombstone, **also over a missing entry**. It passes
  the same checks as any other write or clear, the C1 load included, so a
  key-lost phone sends none. This is the
  one case where a missing entry is stored over, and it needs a marker on
  disk, so an upgrader still makes no store.
- Where no rule allows a store (another key's record that the user has not
  acknowledged, a suspended clear, `NotReady` with intent on, a missing
  intent), the marker stays and the entry is read **once per process**, not at
  every probe.
- This **belongs to the process** (F3 of round 9): overwriting the marker
  in that process, for the same id or another, does not end it.
- A store that lands later still is repaired at the next entry read
  (section 8). **Until the next process's read, "was removed" or a switch shown
  on can be wrong**, after such a landing and after a crash of the phone
  (section 2, "Fewer reads").

**While it is set:**

- the entry is read at every probe (section 2, "Fewer reads"), except while
  the clear is suspended on a key-lost phone, when one read per process is
  enough, also with an inherited marker: nothing is stored then, and the
  marker stays for the process that can act. The same holds for a `Write`
  marker under `NotReady`, which can last (backup turned off), and for every
  other inherited marker where no rule allows a store: one read per process,
  not one per resume;
- no string claims "removed" or "never backed up": with `Clear` for this
  key's id, Welcome and Settings show "removing" (also while the result is
  `Unknown`); with `Clear` naming another id or token, no string says
  "your key's copy" (round 9; that wording is for design review); with
  `Write`, Settings shows "Saving your key to this phone's Google backup…"
  (copy proposed, for design review), but **only while the intent is on and
  the check says `Available`**. An inherited `Write` marker can outlast both
  (a missing intent allows no store that would clear it), and then nothing is
  being saved: the text of that state shows, for a missing intent "copy from
  before" with a key record for this id and "nothing found" without one
  (another key's record always shows "different key" instead).
  **Except while key-lost**: then no
  progress string for the phone's own key is shown, whatever the marker
  holds, and the key-lost card speaks instead (below);
- a restart keeps it, so the next process reads again.

**A suspended clear shows no "removing"** (question 18). While an explicit
off is suspended on a key-lost phone, no string says the copy is being
removed, whatever the marker holds; the key-lost card may offer the Google
restore instead (section 4). When the suspension ends, the clear resumes
under the marker (set again, with the id, if it was not on disk).

**Memory never leads disk, with one exception** (C7). For every backup
field, a change commits to memory only after the save that writes it has
succeeded; a failed save leaves memory as it was, so a later unrelated
`save_config` writes the old values back, never an uncommitted change. The
one exception is the **pending bind** of a create, import or restore: it
enters memory only after the Keystore store has succeeded, and every later
successful `save_config` carries it, which is the same-process retry
(section 4, step 5). The pending bind is **the whole payload** (R4 of round
8): the id, the intent, the change to `key_backup_removed`, the consumption
of `key_backup_replacing` and of `key_backup_suspended_off`,
`key_backup_unsettled` and `key_backup_ask` enter memory as one
value and every save that carries it writes all of them; no save writes
part of it.

- **`activate`'s own saves.** `activate` calls `save_config` mid-activation
  (`graffito-shell/src/app/mod.rs`, about line 1723, only when auto-unlock
  is off, and about line 1872). Both run after `store_secret_protected`, so
  they may carry the pending bind, and then carry all of it (R4); the
  pre-store save is its own save before the store, and the bind is its own
  save after it, never relying on either.
- **`on_set_icloud_backup`** (`graffito-shell/src/app/screens/ui.rs`, about
  line 36) re-stores the Keystore blob under a new sync mode on Apple. On
  the Block Store kind it makes **no Keystore call**: it only saves the
  intent (and the shell queues the backup job), so it never changes the key
  behind a binding.
- **A failed reset save, then an unrelated save, then a probe**: the key is
  still there, memory and disk keep the old binding and intent, and the
  probe acts on them as before the reset.

## 4. Restore flow

### Detecting it (launch path rules hold)

The local Keystore blob stays the first answer:

- **Local blob present.** Boot is unchanged: no Block Store call before the
  first frame. The first backup-queue probe after `BOOT_DEFERRED_DELAY`
  stamps the state.
- **No local blob** (the case after a restore; `allowBackup="false"` means
  the blob did not come over). The deferred saved-key probe (`identity_exists`)
  is followed by a backup-queue refresh. That refresh is the bridge's `peek`
  (section 2): it returns the record's kind and header id, never the
  material. A key record whose id is not in `key_backup_removed` sets
  `saved_key_present` and the new `saved_key_from_backup`. The tombstone, a
  missing entry, a damaged record and a listed id never do: Welcome shows no
  saved key for them. **The refresh reads the entry without waiting for the
  E2EE check**, which is false at this point on a freshly restored phone
  (section 1), and offers what it finds under `NotReady` and `Unknown`
  too.
- **A restore that lands late** is picked up by the next
  `RefreshCloudBackup` on resume, while Welcome shows with no local key.
- **Nothing on the launch path shows a prompt.** `retrieveBytes` needs no
  consent [G].

### Offering it

- **Welcome** keeps "Continue with saved key" as the main action.
  `saved_key_note` replaces the existing line in place (section 6). The
  existing line is "A saved key was found on this phone.", hardcoded in
  `OnboardingScreens.kt`, about line 170.
- **No screen lock.** If the stamp says `NoScreenLock` with no local key and
  a key record, the presence prompt cannot succeed. Today Continue would
  report "Not unlocked" every time, and the only other doors replace the
  backup.
  - So the note stays "A saved key was found in your backup.", and Continue
    is disabled. The reason beside it says to set a screen lock, with a "Set
    screen lock" TextButton (section 6).
  - The backup is left alone (the pause rule's no-usable-local-key case).
  - Resume re-probes and enables it.

### The tap: an explicit read that reports its source

`load_secret_gated` is unchanged; it gets no hidden fallback. The restore
handler reads in two explicit steps, and the result carries its source:

```text
pub enum KeySource { Local, Backup }
/// Tap worker: the presence prompt only. May wait on a person (up to ~60 s).
pub fn presence_gate(prompt: &str) -> Result<(), String>;
/// Backup queue only. One retrieveBytes of the one entry; returns the material
/// only if the id computed from it equals the record's id and is not in
/// `removed`. Never creates a Keystore key; never stores.
pub fn cloud_backup_read_verified(account: &str, removed: &[String])
    -> Result<Option<Zeroizing<String>>, String>;
// At the JNI edge the bytes arrive as Zeroizing<Vec<u8>>; they become a
// Zeroizing<String> only through a checked UTF-8 conversion (invalid UTF-8
// is "backup damaged"). String::from_utf8's error carries the bytes, so the
// failure path takes them back (FromUtf8Error::into_bytes) and zeroizes
// them too; the bytes are zeroized on every path.
```

1. **The presence check runs first, on the tap's own worker**
   (`presence_gate`, the hook into `PlatformHost::authenticate`), as Apple
   gates a synced item. It is not on the backup queue, so a person taking a
   minute over the prompt stalls nothing.
2. **If a local blob exists**, the branch calls `load_secret_protected`, not
   `load_secret_gated`. `load_secret_gated` runs `user_presence_check`
   itself (`android.rs`, about lines 689-692), which would prompt a second
   time. The source is `Local`.
   - **This two-step read applies only when `cloud_backup_kind()` is
     `BlockStore`.** Apple keeps `load_secret_gated` as today. There the OS
     prompts for the local item, and only synced items are prompted in code
     (`apple.rs`, about lines 655-661), so a `presence_gate` first would
     double-prompt.
   - A test counts exactly one presence prompt per tap, on both branches and
     for both kinds.
3. **Otherwise one job is queued on the backup queue.** It reads the entry
   in a single `retrieveBytes`, checks the prefix and layout, and computes
   the material's backup id **in the platform layer**. It returns the
   material only if that id equals the record's id and is not in
   `key_backup_removed`. The tombstone, a missing entry, a damaged record or
   a mismatch returns `Err("backup damaged")` and no material, and a listed
   id returns no material either, so a removed key is never handed out even
   if a stale Welcome offered it. The source is `Backup`. Nothing is stored.
4. **The shell's restore handler** (`driver.rs`, about lines 955-958)
   passes the source on. `activate_restored` today hardcodes
   `activate(&material, false)` (`onboarding.rs`, about line 60). It gains
   the `KeySource` argument, and **persists only when the returned source is
   `Backup`**. That decision comes from the return value, never from a view
   flag.
4a. **The restore screen: network and account** (D7 revised, round 14;
   replaces round 11's silent detection). The record holds only the key
   material, so after the verified read and before `activate` the restore
   shows a short screen that asks for:
   - **Network**, prefilled from the material when it names one: `xprv` →
     mainnet, `tprv` → a test network; a WIF's version byte (0x80 mainnet,
     0xef test); the `xpub` or `tpub` inside a watch-only xpub or descriptor.
     A test prefix prefills the phone's current network if that is a test
     network, else testnet4. A recovery phrase or 32-byte hex names none and
     prefills **mainnet**. The user can change it; a choice that contradicts
     the material's prefix is refused on the screen, since
     `parse_key_material` (`app-core/src/identity.rs`, about line 216) would
     reject it.
   - **Account number**, default 0. Only a canonical decimal in
     `0..=2147483647` is accepted (no sign, no leading zero except `0`):
     `hardened()` (`app-core/src/derive.rs`, about lines 50-51) panics on an
     index of 2^31 or more, and nothing bounds the account before
     `activate` in the app before U3a. The screen refuses `2147483648` and
     anything larger, and since U3a a saved value out of that range counts as
     not saved.
   - **The screen never activates a network the material contradicts**
     (key review): `parse_key_material(material, network)` must succeed
     for the chosen network **before** any setting changes.
   **Confirm** sets both and the notebook index 0 in memory only, then
   activates (`confirm_restore`, `app/cloud_key.rs`); a save on the way
   writes the previous values. **Cancel** zeroizes the verified
   material, leaves the record and every setting untouched, and returns to
   Welcome. The screen never shows the material. **A wrong account is
   recoverable**: the notebooks look empty, and the user switches accounts
   in Settings. **This is the one exception to "nothing enters memory
   before the store succeeds"** (C7, R4): the chosen network and account
   are set before `activate`, because the parse needs the network. They
   are put back to the previous values **on any failure before the
   Keystore store succeeds** (round 12, widened by the key review: a parse
   error, a store error or a panic on that path), and never after; once
   the store has succeeded they stay, join
   the pending bind (R4), and reach disk in the bind save or any later
   `save_config` that carries it. **The key waits at most 5 minutes**, in a
   slot that is wiped at Cancel, Back, another door, the time limit, and at
   once when the app leaves the screen (U3a); at the limit and after the app
   was away Welcome says so. **The screen's design needs design review
   in U3a** (copy and layout proposed there, not here).
   - **Cross-platform note:** the same screen is meant for iOS restores
     later (an iCloud Keychain restore also brings only the material).
     **Follow-up:** give iOS's restore the same screen, in its own unit
     after U3a.
5. **To persist**, `activate(.., persist = true)` stores it under a fresh
   Keystore key through `store_secret_protected`. This keeps the recorded
   invariant in `android.rs`: **loads never create a Keystore key; only
   `store_secret_protected` may** (step 0 of the keystore hardening, finding
   B4). The reviewer checks this first. That save makes no Block Store call.
   - **Pre-store save, store, bind** (section 2, round 11). The bind is one `config.json` save
     (`write_atomic`, result checked) carrying `key_backup_id` **and**
     `key_cloud_backup` together: true if availability is `Available` or
     `NotReady` at that moment, otherwise missing (round 10); or `false` with `Clear` when
     the id is the one held in `key_backup_suspended_off` (D6), with `key_backup_written_here`
     absent (this install has not stored the record yet). There is no later
     save of either alone. (`config.json` does not come over in a restore,
     `allowBackup="false"`.)
   - **How "just restored" is recorded.** In memory: from the moment the
     Keystore store succeeds, the backup queue's record holds the restored
     id with the persisted intent still missing. It moves to on only when a
     bind save succeeds. On disk there is no separate flag, because the
     failure being guarded is that very save. A phone whose restore bind
     never landed has a local blob, no binding, and a key record for its
     key's id.
   - **Every probe leaves the backup alone while the intent is missing or
     unbound.** That is the reconcile row "missing, or unbound" (section 3):
     no write and no clear, at boot, at resume and after a save. The pause rule needs the intent on (its
     condition 4). The next unlock binds the computed id with the intent
     missing (section 2), so after a restart such a phone stays untouched.
   - **The three cut points**, each with a test that injects the failure and
     then runs boot and resume probes: the app dies before the Keystore
     store (no local key: Welcome offers the backup again); it dies after
     the store but before the bind; the bind save returns an error. In the
     last two the record is unchanged after every probe (counted: zero
     `storeBytes` calls, after asserting that the unlock has bound the id,
     so zero does not just mean "no id"). **Exception** (round 10): when
     `key_backup_suspended_off` equals the restored id, the next unlock's bind binds it
     off with `Clear`, and the tombstone then lands after that save is on
     disk. One more test: the bind fails, the
     app restarts, an unrelated settings save succeeds, then a probe runs;
     the intent is still absent from `config.json` and the record is
     unchanged.
   - **In the same process, the restore's choice is retried; after a
     restart, the user chooses.** While the process lives, the in-memory
     intent on is the user's own restore choice, and each later successful
     `save_config` (the auto-unlock save right after the restore, or any
     other) writes the bind, after which step 6 is queued. Once the process
     ends, nothing remembers that choice, and nothing adopts it (question
     15, decided).
   - **What the user sees then,** in both cases until a bind lands. Settings
     shows the switch off (the intent is missing) with the "copy from
     before" note (section 6), and the "Keep Google backup off" button. If
     an in-process retry lands, the switch turns on by the usual rule. A tap
     on either control is a user choice and wins: it is saved as an
     explicit value and cancels the in-memory retry. Turning the switch on
     binds intent on and the reconcile then stores the record with this
     phone's flag on (`key_backup_written_here` is absent). "Keep Google
     backup off" saves an explicit off, which then clears.
6. **Then, once the intent is bound on,** the reconcile runs with a fresh
   E2EE check. The restored record is stored again whatever the restored
   entry's own flag does, because whether a restored entry keeps its cloud flag on the
   new phone is UNVERIFIED (U0 leg 6):
   - `Available` and intent on: store the record again with the flag on
     (one store, same id), read it back, then save
     `key_backup_written_here`. This is the reconcile's first row, so it is
     retried at every probe until it holds, across restarts (F3 of round 6).
   - `NotReady`, the normal case right after a restore: touch nothing, keep
     the intent on, and show the "not ready yet" text (section 6). The user
     locks the phone and unlocks it with the PIN; the resume probe then
     finds `Available` and the store above runs.
   - `NoScreenLock` (the lock was removed since the presence check): clear
     and show the off-and-disabled reason. A usable local key with a
     verified binding now exists and the intent is on, so the pause rule
     allows it.
   - `Unknown` or `NoPlayServices`: touch nothing.
7. `activate_restored` then runs as today: auto-unlock on, first notebook,
   notebook list. (The intent was already bound in step 5.) On Apple the
   switch still comes from `activate_restored`'s own `is_synced` read
   (section 3).

### The key-lost state (U5: not built, question 7)

The local blob is present but its Keystore key is gone (`onboarding.key_lost`,
`is_key_lost`). A store picks its key in `key_for_store` (`android.rs`) with
`level::plan_key`. When `getKey` returns null it makes a new key: `TeeOnly`
next to a blob, as here, and `StrongBoxThenTee` without one. A permanently
invalidated key is returned as it is and cannot seal, so re-storing over it
still fails.

- **The backup is never cleared on such a phone by the pause rule** (F1 of
  round 6): key-lost counts as no usable local key (section 3), because the
  backup may be the only readable copy. An earlier explicit off whose clear
  never landed is **suspended** too (question 18, the owner decided on
  2026-12-20: suspend the clear, the recommendation), so the cloud copy
  stays as the way back; it resumes when the key can be read again, and a
  reset followed by a restore of the same key binds that key off so the
  clear lands then (D6, question 19; a new key does not list it, R3 of
  round 8; section 3, "What key-lost pauses"). Only
  an id already in `key_backup_removed` from before the key was lost is
  still cleared; while key-lost, nothing new is listed (C2 of round 7).
- **The key-lost screen may offer the Google restore** in that case: while
  the record for the lost key is still present (a suspended clear, or no
  clear at all), the key-lost card may say that this phone's Google backup
  still holds the key. What it names depends on where it shows (F1 of
  round 9): in a session where Settings is reachable (key-lost set
  mid-session), "Use a different key…" followed by "Continue with saved
  key" brings it back here (section 3, the key-lost recovery path); on
  Welcome after a key-lost boot, which has no route to Settings, it names
  only importing the recovery phrase, or restoring the backup on another
  phone. (copy proposed, for design review)

If U5 is built, it must, in order:

1. Read and verify the backup material (steps 1 and 3 above).
2. Only then delete the old alias (`deleteEntry`), **and check its result**.
   Today `delete_secret` discards it (`android.rs`, about lines 695-706). A
   failed delete stops U5 with an error, rather than calling a store that
   would fail on the alias. Key-lost is already positively established by the
   existing rule, and the old blob is already unreadable, so nothing is lost.
3. Call `store_secret_protected`, which now creates a fresh key and writes
   the blob atomically (`write_atomic`), then bind as in step 5.

### Conflicts

- **The local key always wins at boot.** The tap's verified read never runs
  while a local key exists. Probes do read the record (section 2, "What one
  entry costs"), but only its kind and header id reach Rust.
- **A backup that holds a different key** (its id differs from the loaded
  key's id): the switch reads off. Turning it on sets
  `ui.show_replace_cloud_backup` and writes nothing.
  - `ConfirmReplaceCloudBackup` binds intent on for the current id in one
    save (section 3, "Saving the intent"), then queues the write with
    `ack_replace` for the old id, and closes the dialog.
  - Cancel (`NavBack` or the dialog's Cancel) closes it and leaves the
    switch off.
  - The backup is never overwritten without that confirmation, except a
    record whose id the user already removed (section 3).
- **Create or import with no local key but a backup present** goes through
  the existing "Replace the saved key?" guard, with the backup-specific
  warning in section 6, and then section 3's rule for a new key.

### Save timing (parity with Apple: the owner wants it there right away)

- A created key is saved after Check your backup; an imported key on import.
  Both persist through `activate()`.
- The local Keystore write stays synchronous and must succeed first. The
  key's safety never depends on the cloud write.
- With the switch on, the bind save comes next, and then the shell queues
  the write (one store) on the backup queue, with a `Zeroizing` copy of the
  material. Success stamps the state from a read-back. Failure shows the
  failure snackbar and leaves the local key alone; the switch then shows
  off, and the intent follows the round-11 rule: off for a failed first
  write with no prior record for this id, and missing for a write over an
  existing same-id record or after an unknown last read (section 3,
  failure and timeout), so a failed write never queues a clear.

## 5. Shell, contract and platform changes

### Naming: reuse, don't rename

`UiAction::SetIcloudBackup(bool)`, `ui.icloud_backup`, `ui.icloud_enabled`
and the id `ui.set-icloud-backup` are kept and now mean "this platform's
cloud backup of the key". Renaming any of them is not additive: it would
bump `CONTRACT_VERSION` and break the Apple screens of #137. The neutral
rename waits for a gap between waves. Doc comments say "Apple: iCloud
Keychain; Android: Block Store".

### Additive contract changes (one PR, one file in `native-ui-contracts.d/`)

- **`UiView`, at the end** (defaults: empty / false):
  - `cloud_backup_label: String`;
  - `cloud_backup_note: String`, the switch's supporting text;
  - `cloud_backup_info: String`, the detail of Settings' InfoHint for the
    row, there while the choice is on, also when the switch shows off
    (2026-12-29); empty on the first-run pages. When it is non-empty the row has no
    `supportingContent`. `InfoHint(text = cloud_backup_note, title = "Google
    backup", detail = cloud_backup_info)` sits directly under the row
    (`SettingsScreen.kt`, about line 240);
  - `cloud_backup_removing: bool`, true while the switch is off and disabled
    because `NoScreenLock` cleared the copy and the intent is still on.
    This is the internal "paused" state; the word never reaches the screen.
    The row then shows the warning icon. It is false under `NotReady`,
    where nothing is removed;
  - `cloud_backup_can_set_lock: bool`, true only when the reason is a
    missing screen lock; it shows Settings' "Set screen lock" button;
  - `cloud_backup_can_keep_off: bool`, true while the switch is disabled for
    any reason and the persisted intent is on, and also while the intent is
    missing, or off while `key_backup_ask` names this id, and the entry is a
    key record for this key's id (a restore whose bind did not land, section
    4, step 5; or the one question not answered yet); it shows "Keep
    Google backup off". It is false in the not-yet-checked state: no buttons
    while the text reads "Checking Google backup…";
  - `show_replace_cloud_backup: bool`;
  - `cloud_backup_other_key: bool`, true when the last read found another
    key's or a foreign record, not listed and not bound, and the phone is
    not key-lost; it shows the "different key" text and the "Remove it"
    button (C3 of round 7);
  - `show_remove_other_cloud_backup: bool`, the confirm for that button;
  - `show_cloud_backup_ask: bool`, the one question on the notebooks list
    (question 20; section 3);
  - `cloud_backup_ask_body: String`, its body, one of two: with or without the
    sentence that names a copy already there (section 6). Fixed while the
    dialog is open.
- **`OnboardingView`, at the end:**
  - `saved_key_from_backup: bool`;
  - `saved_key_note: String`; it also carries the text for a damaged key
    (section 6, Welcome);
  - `saved_key_blocked_reason: String`, the reason beside the disabled
    Continue (no screen lock). When it is non-empty Welcome also shows the
    "Set screen lock" TextButton. There is no separate bool: one field, so
    the two cannot disagree;
  - `saved_key_damaged: bool`, which hides Continue and makes "I already
    have a key" the main action.
- **`UiAction`, at the end:**
  - `RefreshCloudBackup`, sent on resume;
  - `ConfirmReplaceCloudBackup`;
  - `RemoveOtherCloudBackup` and `ConfirmRemoveOtherCloudBackup` (C3 of
    round 7);
  - `AnswerCloudBackupAsk(CloudBackupAskAnswer)`, with three answers:
    `BackUp` runs the path of `SetIcloudBackup(true)`, its person check
    included; `NoThanks` is the button, and runs the path of
    `SetIcloudBackup(false)` only if the body shown named a copy, else it
    records the intent missing; `Dismissed` is `NavBack`, and always records
    it missing. A tap outside sends nothing (section 3);
  - `KeepCloudBackupOff`, which saves the intent off while the switch is
    disabled (or in the copy-from-before state, section 4, step 5), bumps
    the generation and queues a clear (section 3);
  - `CancelCloudBackupQuestion`, the Cancel of `show_replace_cloud_backup`
    and `show_remove_other_cloud_backup`: it closes whichever is open and
    stores nothing. System back sends it too.
- **The restore's questions** (section 4, step 4a), added after the rest: over
  Welcome, as `Modal::RestoreFromBackup`, with `UiView::show_restore_from_backup`,
  `restore_network`, `restore_networks`, `restore_refused` and
  `restore_confirming`, and `UiAction::ConfirmRestore(network, account)` and
  `CancelRestore`. What each state shows is in
  `native-ui-contracts.d/2026-12-28-02-restore-from-the-backup.md`.
- **Each of the three questions is a `Modal` too** (`AskGoogleBackup`,
  `ReplaceGoogleBackup`, `RemoveOtherGoogleBackup`), as the import question
  is, so a tap that waits for the unlock is dropped when its dialog closes.
- **Copy constants** in the shell for every string in section 6. The status
  strings in `on_set_icloud_backup` branch on `cloud_backup_kind()`.
- **Fixtures:**
  - `backup-words-google-checking`
  - `backup-words-google-on`
  - `backup-words-google-no-lock`
  - `import-google-no-play-services`
  - `import-google-off`
  - `settings-google-on`
  - `settings-google-on-no-play-services`
  - `settings-google-off`
  - `settings-google-off-after-on`
  - `settings-google-off-no-lock`
  - `backup-words-google-not-ready`, `import-google-not-ready`,
    `settings-google-off-not-ready` (intent off) and
    `settings-google-on-not-ready` (intent on, the state right after a
    restore)
  - `settings-google-kept-off-no-lock`
  - `settings-google-copy-from-before` (intent missing, a key record for
    this id)
  - `settings-google-removing` (intent off, the key record not yet
    replaced by the tombstone; the marker, if any, names this key's id)
  - `settings-google-removed` (intent off, nothing unsettled,
    `key_backup_cleared_here` is this id; round 10)
  - `welcome-removing-previous-key` (no local key, a listed id's record
    still present, or `key_backup_unsettled` is `Clear`)
  - `settings-google-different-key` (with the "Remove it" button) and
    `settings-google-unreadable`
  - `settings-erase-checking`, `-too-long`, `-not-saved` and `-not-confirmed`: the
    lines of "Use a different key…" in Settings
  - `modal-remove-other-google-backup`
  - `settings-google-saving` (`key_backup_unsettled` is `Write`)
  - `settings-google-removing-unknown` (`Clear` unsettled for this key's
    id, result `Unknown`)
  - `welcome-saved-key-from-backup`
  - `welcome-saved-key-backup-no-lock` (with the "Set screen lock" button)
  - `welcome-saved-key-backup-damaged`
  - `modal-replace-google-backup`
  - `modal-ask-google-backup` and `modal-ask-google-backup-copy-there` (over
    the notebooks list; checked at the largest font)
  - `modal-replace-saved-key-backup-no-lock` (checked at the largest font:
    the body must not scroll)
  - `modal-restore-from-backup` and its `-test-key`, `-account-refused`,
    `-network-refused` and `-confirming`; `welcome-restore-ended`,
    `welcome-restore-not-stored`, `welcome-restore-stored-not-opened`
- Bindings, `interface.txt`, `ids.txt` and the fixture snapshots are
  regenerated in the same PR.
- **"Not ready yet" is a state of its own** (question 20; the wording is for
  design review). It needs a sentence and fixtures, and **no new field**:
  - `icloud_enabled` false, `icloud_backup` false (the switch is off and
    disabled), `cloud_backup_removing` false, `cloud_backup_can_set_lock`
    false;
  - `cloud_backup_can_keep_off` by its usual rule, so it is true with the
    intent on;
  - `cloud_backup_info` empty, so the text shows in full under the row; since
    2026-12-29 only while the choice is not on. With the choice on it is the
    detail with the risk, because Welcome sends the owner of a restored key to
    Settings for it;
  - `cloud_backup_note`, one text in all three places: **"Google backup
    isn't ready yet. Lock this phone, then unlock it with your PIN, pattern
    or password. If this message stays, check that Google backup is on in
    the phone's settings."** When the last read found a key record for this
    key's id (the case right after a restore), Settings adds: **"Graffito
    leaves your key's copy there as it is."** (It does not know what Google
    did with the copy.)
  - It takes the place of any other text while the result is `NotReady`,
    except "removing", "removed", "different key" and the key-lost card. It
    does replace "saving" (a `Write` marker left by an earlier process),
    because nothing is stored until the check turns true.
  - Welcome needs nothing: a saved key is offered as usual under `NotReady`.
  - Only a PIN was tried (section 1); "pattern or password" is INFERRED from
    the API's own list of locks. A fingerprint unlock was not tried, so the
    text does not name it.

### Platform layer

The contracts doc keeps key storage in Rust (`graffito_platform`), off
`PlatformHost`. This design keeps that.

- **`graffito-platform/src/keychain/android.rs`** owns the policy and the
  record format:
  - `backup_stamp_refresh` (one `peek`) and `backup_stamp_cached`;
  - `cloud_backup_write` (one store of the key record, then a read-back);
  - `cloud_backup_clear` (one store of the tombstone, then a read-back);
  - `presence_gate` and `cloud_backup_read_verified` (section 4);
  - the `ack_replace` check on every write;
  - the backup id, the record layout and the size checks.

  `apple.rs` gets the same names. The in-memory keychain gets an in-memory
  Block Store, so tests and `State::stub` never reach Play services.
- **Secret handling across JNI:**
  - Material crosses only as `byte[]` in Kotlin, never a `String`. An array
    that was read is zeroed as soon as it has been parsed or compared. **An
    array passed to `storeBytes` is zeroed only when its `Task` resolves**,
    never when the call returns or the 10-second wait ends (section 1); for
    a held Task its completion listener does it.
  - **`peek` returns no material.** It is a pure byte parser in Kotlin: it
    builds no `String` from the material, recomputes the id over the
    material bytes, computes the foreign token for a foreign record, returns
    only the kind and the id or token, and zeroes the `byte[]` it got
    (section 2, "What one entry costs"), with tests on each.
  - In Rust it is a `Zeroizing<Vec<u8>>` at the JNI edge. It becomes the
    `Zeroizing<String>` that `cloud_backup_read_verified` returns only
    through a checked UTF-8 conversion, with no other copy. On a conversion
    failure the bytes are recovered from the error and zeroized as well,
    with a test.
  - Error text is built from Play services status codes only, never from
    exception messages or the bytes.
- **A small Kotlin class** (`platform/BlockStoreBridge.kt`) makes the Play
  services calls. It has static methods on `byte[]`, `boolean` and `int`,
  and blocks on each `Task` with a timeout: **10 seconds** per call,
  proposed. A timeout returns `Unknown`, never a definitive answer. On an
  emulator a call took at most 14 ms, and 1.1 s right after Play services
  restarted (section 1), so 10 seconds leaves room.
  - **A timed-out `Task` is kept, not abandoned** (K1 of round 6). The
    bridge holds it and refuses to start any other Block Store call until
    it resolves; Rust sees `Unknown` meanwhile. When it resolves, the job
    re-reads the entry and the reconcile settles it (section 3, one
    serialized backup worker). A timeout is not a failed write, so the
    intent is kept. A returned Play services error is a failure, except
    status 20 and `FEATURE_NOT_SUPPORTED` (section 3). While a store is
    held, one discarded entry read per probe is allowed as the way out
    (section 3), and `GoogleApiAvailability` is checked before every call.
  - **An in-job check that returns `Unknown`** means no write, intent kept,
    retried at the next probe.
  - Kotlin is needed because JNI's `FindClass` resolves through the calling
    Java frame's class loader. A Rust worker thread has no app frame, so it
    cannot see app classes (MEASURED, E36: not found from a raw attached
    thread, found through a cached app class loader on that thread).
  - `graffito-ffi`'s `nativeInit`, called from
    `GraffitoApplication.onCreate`, resolves the class and keeps a global
    reference.
  - `Tasks.await` refuses the main thread: it throws
    `IllegalStateException` (MEASURED, E36).
- **The rollout switch is compile-time.** A cargo feature (`block-store`,
  off by default) on `graffito-platform` and a matching Gradle property
  decide it.
  - Off: `cloud_backup_kind()` is `None`, the Kotlin class is not registered,
    and there are **zero Block Store calls**: no probe, no read, no write.
  - Off, the UI hides the switch, as Android does today.
  - **On, with the Kotlin class absent or failing to register** (a build
    mistake), the availability is `NoPlayServices`, with a test. It never
    crashes, and it makes no call.
- **Gradle:** `play-services-auth-blockstore` and `play-services-base`
  (for `GoogleApiAvailability`), only when the property is on.

## 6. UI and wording (proposal for design review)

**The noun.** In running text the thing is "Google backup" on Android and
"iCloud backup" on Apple, never "backup" alone and never "Block Store" or
"cloud backup". The DESIGN.md Words table gets a new row (in U4's PR):

| Use | Never use | Why |
|---|---|---|
| Google backup (Android), iCloud backup (Apple) | backup (alone), cloud backup, Block Store | Names where the key's copy lives. The switch reads "Back up to your Google Account" / "Back up to iCloud". Exception: "your backup" only on Welcome and its replace warning, where the source is not known. |

### The switch

The switch is labelled **Back up to your Google Account**.

- The label wraps and never ellipsizes.
- It reuses `SwitchRow` (`SettingsScreen.kt`, about line 221), with the note
  as `supportingContent`. U4 gives `SwitchRow` an `enabled` parameter, which
  goes to both the row's selectable and the `Switch`.
- **Disabled dims only the headline and the switch.** The reason stays
  `onSurfaceVariant` at full strength, at 4.5:1 or better.
- **While the copy is being removed** (`cloud_backup_removing`), the row adds
  a warning icon in `onSurface` before the reason.
- **Placement:**
  - Recovery phrase page: below the word grid, inside the scroll.
  - Import page: below Paste, Scan and From file.
  - Settings > Key and account: directly after "Recovery phrase", before
    "Account".
- **Buttons under the row** ("Set screen lock", "Keep Google backup off")
  sit outside its click area. Each is at least 48 dp, with "Set screen lock"
  first. They appear in Settings only.
- **Visual check** at the largest font, in light and dark. On a real run,
  check that the switch turning on when the first probe answers does not
  shift the layout under the words. The probe ends the "Checking Google
  backup…" state.

### Copy

| State | Where | Text |
| --- | --- | --- |
| Not yet checked (`fresh: false`) | all three | Checking Google backup… |
| On | first-run pages | Your key goes with this phone's Google backup, locked with your screen lock. To get it back on a new phone you'll need the same Google Account and this phone's screen lock. If you remove this phone's screen lock, or while Google backup isn't ready, Google may get the copy without end-to-end encryption. If you remove the lock, open Graffito soon after, so that it can remove the copy. (last sentence new, for design review) |
| On | Settings, InfoHint text (`cloud_backup_note`) | Saved at this phone's next Google backup. Graffito can't see when that happens. |
| Choice on, but for the four rows below | Settings, InfoHint detail (`cloud_backup_info`) | To get your key back on a new phone you'll need the same Google Account and this phone's screen lock. Uninstalling Graffito doesn't remove the copy in this phone's Google backup: turn Google backup off first, and wait until it says the copy was removed. (new paragraph) If you remove this phone's screen lock, or while Google backup isn't ready, Google may get the copy without end-to-end encryption. If you remove the lock, open Graffito soon after, so that it can remove the copy. (last sentence new, for design review) |
| The same, with no screen lock, while this key's copy is being removed (2026-12-29, for design review) | Settings, InfoHint detail (`cloud_backup_info`) | Uninstalling Graffito doesn't remove the copy in this phone's Google backup: wait until Graffito says the copy was removed. The online copy goes with the phone's next backup after that. Once Google backup is on again, you'll need the same Google Account and this phone's screen lock to get your key back on a new phone. (new paragraph) If you remove this phone's screen lock, and so on as above. |
| The same, with no screen lock, while a key record for this id stays because the saved key does not open (2026-12-29, for design review) | Settings, InfoHint detail (`cloud_backup_info`) | Uninstalling Graffito doesn't remove the copy in this phone's Google backup, and Graffito can't remove it while the key saved on this phone can't be opened. Once Google backup is on again, you'll need the same Google Account and this phone's screen lock to get your key back on a new phone. (new paragraph) If you remove this phone's screen lock, and so on as above. |
| The same, while the switch shows off and can be moved, or with no screen lock: no key record for this id seen (2026-12-29, for design review) | Settings, InfoHint detail (`cloud_backup_info`) | Graffito hasn't seen your key in this phone's Google backup yet. The switch shows on once it has. If you uninstall Graffito before that, a copy may still end up there. To get your key back on a new phone you'll need the same Google Account and this phone's screen lock. (new paragraph) If you remove this phone's screen lock, and so on as above. |
| The same, once a copy of this key was removed on this phone (`key_backup_cleared_here` is this id: a pause for the screen lock, or turned off and on again) (2026-12-29, for design review) | Settings, InfoHint detail (`cloud_backup_info`) | Your key's copy was removed from this phone's Google backup, and Graffito hasn't seen a new one there yet. The switch shows on once it has. The copy online goes the next time this phone backs up. If you uninstall Graffito before the switch shows on, a copy may still end up there. To get your key back on a new phone you'll need the same Google Account and this phone's screen lock. (new paragraph) If you remove this phone's screen lock, and so on as above. |
| Off, never backed up (no key record for this id, neither `key_backup_written_here` nor `key_backup_cleared_here` is this id, and nothing unsettled; never shown while a cloud copy may persist until the next sync, round 10) | first-run pages and Settings | Your key stays only on this phone. Keep your recovery phrase or key backup safe. |
| Off, removing (intent off, `key_backup_ask` not naming this id, and the key record for this id not yet replaced, or `key_backup_unsettled` is `Clear` for this key's id, including while the result is `Unknown`; never while the clear is suspended on a key-lost phone. Settings strings key on the marker's id: a `Clear` naming another id or token never says "your key's copy", round 9; its wording is for design review) | Settings | Removing your key's copy from this phone's Google backup… Keep Graffito installed until this finishes. (new, for design review) |
| Off, removed (intent off and nothing unsettled, and this install stored or read back a tombstone for this id: `key_backup_cleared_here` is this id, or the tombstone read back with exact bytes while `key_backup_written_here` is this id; round 10) | Settings | Your key's copy was removed from this phone's Google backup. The copy online goes the next time this phone backs up. Keep your recovery phrase or key backup safe. (revised, for design review) |
| Different key in the backup (`cloud_backup_other_key`) | Settings | This phone's Google backup holds a different key. Remove it only if you still have that key's recovery phrase or key backup. (new in round 7, for design review) |
| Another key's record in the place of a new key's, switch on (2026-12-29, for design review) | first-run pages | This phone's Google backup holds a different key, so this one isn't backed up yet. After you finish here, you can remove or replace that key in Settings. |
| The same, once the new key is open | toast | Not backed up: this phone's Google backup holds a different key. See Settings. |
| A record this build can't read, damaged or of a later format (2026-12-29; whose it is, is not known) | Settings | This phone's Google backup holds a copy Graffito can't read. Remove it only if you still have its recovery phrase or key backup. |
| The same, switch on for a new key | first-run pages | This phone's Google backup holds a copy Graffito can't read, so this key isn't backed up yet. After you finish here, you can remove or replace that copy in Settings. |
| The same, once the new key is open | toast | Not backed up: this phone's Google backup holds a copy Graffito can't read. See Settings. |
| The saved key does not open for the write (2026-12-29) | Settings; the turn-on failure as a toast after a tap | Your key isn't being saved to this phone's Google backup, because the key saved on this phone couldn't be opened. Graffito tries again the next time it starts. |
| Three stores without a record seen (2026-12-29, for design review) | Settings and toast | Graffito doesn't know yet whether your key was saved to this phone's Google backup. It tries again the next time it starts. |
| No screen lock, and the saved key does not open, with its record there (2026-12-29) | Settings | The no-lock text, then: Graffito leaves your key's copy there as it is. |
| Saving (intent on, check `Available`, and `key_backup_unsettled` is `Write`) | Settings | Saving your key to this phone's Google backup… (new in round 7, for design review) |
| Off, a copy from before (intent missing, or off while `key_backup_ask` names this id; a key record for this id) | Settings | This phone's Google backup still holds a copy of this key. Turn this on to keep it backed up, or tap Keep Google backup off to remove it. (new, for design review) |
| Off, nothing found (intent missing, no key record for this id, `cloud_backup_other_key` false, and `key_backup_unsettled` is `Write`: an old save may still land, so nothing says "never backed up") | Settings | Google backup is off for this key. Turn it on to back it up. Keep your recovery phrase or key backup safe. (new, for design review) |
| No screen lock (intent off, or pre-save) | first-run pages | Google backup is off: this phone has no screen lock. Set a PIN, pattern or password now, or turn it on later in Settings. |
| No screen lock (intent off) | Settings | Google backup is off: this phone has no screen lock. Set a PIN, pattern or password to back up your key. |
| Not ready yet: lock present, check says no (any intent, or pre-save) | all three | Google backup isn't ready yet. Lock this phone, then unlock it with your PIN, pattern or password. If this message stays, check that Google backup is on in the phone's settings. (In Settings, with a key record for this id, then: Graffito leaves your key's copy there as it is.) (new, for design review; section 5) |
| Intent on, Play services missing | Settings | Graffito can't reach Google backup: Google Play services is missing, turned off or out of date on this phone. Graffito leaves your key's copy there as it is. |
| No Play services (intent off, or pre-save) | all three | Google backup is off: it needs Google Play services, which is missing, turned off or out of date on this phone. |
| Check failed (only after a probe has actually failed) | first-run pages | Couldn't check Google backup. You can turn it on later in Settings. |
| Check failed (only after a probe has actually failed) | Settings only | Couldn't check Google backup. Graffito checks again when you reopen it. |
| Removing, no screen lock | Settings row | Google backup is off: this phone has no screen lock, so your key's copy in this phone's Google backup is being removed (then: "was removed", once the tombstone is read back). Set a screen lock and it turns back on. |
| Removing, no screen lock | one-time snackbar | Google backup turned off: no screen lock, with the action "Set screen lock" |
| First turn-on by an upgrader (**option**, not decided) | snackbar | Google backup on. Tap the info button for how to restore. |
| Back on | snackbar | Google backup is on again. |
| Turning off, or "Remove it", could not be saved (nothing changed) | snackbar | Couldn't save that, so nothing changed. Try again. (new, for design review) |
| "Use a different key…", when what it must remember could not be saved (nothing was deleted) | status line | Couldn't save the change, so nothing was removed. Try again. (new, for design review) |
| Turn-on failure (the switch returns to off; there is no snackbar on success) | snackbar | Couldn't turn on Google backup. Your key is still saved on this phone. |

### Notes on the copy

- **"This phone's screen lock"** is the one of the last backup (MEASURED,
  section 1): after a PIN change the new PIN opens it, not the one before.
- **"Locked with your screen lock"** rests on the API's word and on the
  restore refusing wrong PINs (section 1). It says how the copy is stored
  while the check is true. The sentence about the risk goes with it, always.
- **The risk, said where the backup is turned on** (question 22; the wording
  is for design review): "If you remove this phone's screen lock, or while Google backup isn't ready, Google may get the copy without end-to-end encryption. If
  you remove the lock, open Graffito soon after, so that it can remove the copy." It ends the on note of the first-run pages, the info detail in
  Settings and both bodies of the one question. It names the time while the check is
  false too (2026-12-29): the user can keep the backup off. A restore turns the backup
  on as well, so Welcome's note about the key it found says so before the tap, and sends
  the reader to Settings, where the detail has the sentence.
- **No text says when the copy is online or gone.** One "Back up now" is no
  proof of an upload (section 1).
- **The Off rows are told apart by facts, not history** (F4 of round 6).
  "Never backed up", "removing" and "removed" come from the record read by
  the last probe and `key_backup_written_here` (section 2). No string says a
  copy was removed until the tombstone has been read back; until then it
  says "removing", and asks the user to keep Graffito installed.
- **An uninstall before the clear lands re-offers the removed key.**
  `config.json`, and with it `key_backup_removed`, goes with the app; the
  key record stays in Block Store [G]. A reinstall's Welcome then offers the
  removed key. This cannot be closed from the app; the "removing" strings
  and the reset dialog say to keep Graffito installed until it finishes,
  and section 8 lists it as a risk.
- **Removal wording names only this phone's Google backup.** Turning backup
  off, replacing the key or "Use a different key…" removes the copy from
  this phone's backup set only (sections 1 and 2). After a device-to-device
  or cloud restore, the old phone's backup set may still hold the key
  (UNVERIFIED, section 1, Restore). So no string promises that the key
  leaves Google backup as a whole, or is gone "for good". U0 leg 10 measures
  this; the wording stays limited whatever it finds, unless the owner and
  design review choose to strengthen it after a MEASURED result.

### Disabled while the intent is on

This covers every disabled reason with intent on: removing, not ready yet,
no Play services, and check failed (N7).

- **"Set screen lock"** appears only for the lock case
  (`cloud_backup_can_set_lock`). Kotlin opens the system screen-lock
  setting itself; this is not app navigation.
- **"Keep Google backup off"** (`cloud_backup_can_keep_off`) sends
  `KeepCloudBackupOff`. That sets the intent off and queues a clear
  (section 3).
- **After the "Keep…" tap:**
  - The row shows the plain no-lock (or not-ready) text.
  - "Keep…" disappears; "Set screen lock" stays.
  - There is no snackbar.
  - Setting a lock later does not turn backup back on (the Settings switch
    follows the persisted intent, section 3).

### Welcome

- **`saved_key_note` replaces the existing line in place:** "A saved key was
  found in your backup." Where the restore will bind the backup on, it goes on: "If you
  restore it, its Google backup stays on. See Settings for what that means." Short, so
  that "Continue with saved key" stays in sight at the largest font.
- **No screen lock** (F3): the note is unchanged. Continue is disabled, and
  the reason beside it reads "Set a screen lock (PIN, pattern or password) to
  continue.", with a "Set screen lock" TextButton.
- **Damaged:** "Couldn't open the saved key from your backup. Tap "I already
  have a key" and enter your recovery phrase or key backup."
  - Continue is hidden.
  - "I already have a key" becomes the main action.
  - "Create a new key" stays secondary.

### Other dialogs

- **The one question** (section 3; the decision is question 20, the wording is for
  design review):
  - Title: "Back up your key to your Google Account?"
  - Body: "Your key will go with this phone's Google backup, locked with your
    screen lock. Your recovery phrase or key backup stays your main backup,
    so keep it safe. You can change this in Settings at any time."
  - Buttons: "Back up" and "No thanks".
  - Second body, when the last read found a key record for this key (a late
    landing): first, as a paragraph of its own, "No thanks removes the copy that is
    already there.", then the same text (in this order since 2026-12-29: at the largest font the end is out of sight). Only under this body does "No thanks" remove anything;
    Back never does, and a tap outside leaves the dialog open.
  - Both bodies have the sentence about the risk (above) before the last one.
- **Create or import while only a backup exists:** the guard warning
  becomes "Your backup holds a saved key. A new key replaces it in this
  phone's backup too. After that, this phone can only bring the old key back
  from its recovery phrase or key backup." (revised for removal scope; for
  design re-review)
  - On a phone with no screen lock, the body starts with its own paragraph
    (12 dp below it): "To keep the saved key instead, tap Cancel and set a
    screen lock." The dialog keeps two buttons only. Fixture
    `modal-replace-saved-key-backup-no-lock`, checked at the largest font
    that the body does not scroll.
  - With the switch off, that replacement clears the backup (section 3,
    question 11).
- **The replace dialog:**
  - Title: "Replace the key in Google backup?"
  - Body: "This phone's Google backup holds a different key, or a copy Graffito can't read. Backing up this key removes that one from this phone's Google backup. Make sure you still have its recovery phrase or key backup." (revised for removal
    scope; for design re-review)
  - Buttons: "Replace key" in the error colour, and "Cancel".
- **"Use a different key…" with a copy that may be there**
  (`cloud_backup_copy_may_be_there`; Open findings, U3b), adds: "Graffito then
  removes this key's copy from this phone's Google backup if it can. The copy
  online goes the next time this phone backs up. A copy Graffito can't read, or
  one of a saved key that doesn't open, stays." and, as a second paragraph,
  "Keep Graffito installed until Welcome no longer says it's removing the key.
  Your notes and funds stay on the chain. Import the same key to get them
  back." (revised 2026-12-29; for design re-review)
- **Welcome while a removal is pending:** with no local key and a key
  record for an id in `key_backup_removed`, Welcome shows no saved key and
  the note "Removing the previous key from this phone's Google backup…"
  until the tombstone is read back. (new, for design review)

### DESIGN.md

DESIGN.md says Android has no equivalent in three places on #137 (lines 17,
80 and 86). U4's PR (or one before it) rewrites them, and line 86's "Apple
only" exception becomes one covering both platforms.

## 7. Testing

### Rust (host, CI)

`graffito-platform` with the in-memory Block Store. The in-memory backend
has a **"lands later" mode** (K1 of round 6): a store can be told to time
out at the bridge and apply itself later, after a chosen number of other
calls or after a simulated restart, so tests can drive late landings.

- **Golden vectors:**
  - the key record's bytes, the tombstone's bytes and the backup id, one per
    material kind;
  - built from the repo's existing test vectors, never a real key;
  - these freeze the format once the feature is turned on for testers.
- **Round trip:** write, read, parse, same material, same id. The id does
  not change with the network or the account.
- **Negative controls**, each refused by name (damaged, no material):
  - a wrong prefix;
  - a truncated record;
  - a record with no id line;
  - an oversize record;
  - an id mismatch at restore (the header id is not the material's);
  - a listed id at restore (`key_backup_removed`).
- **One store per mutation:** a write is exactly one `storeBytes` of the key
  record with the flag on, then one read-back; a clear is exactly one
  `storeBytes` of the tombstone with the flag false, then one read-back
  (counted).
- **`peek` returns no material** and zeroes its array (the Kotlin side has
  an instrumented twin).
- **Late landing (K1):**
  - while a timed-out store is unresolved, no other Block Store call
    starts, the stamp is `Unknown`, and queued jobs wait; when it resolves,
    the stamp comes from a read-back;
  - within one process, a toggle on-off-on with the first store timing out
    ends in the last state, and no store applies after a later one;
  - an inherited `Write` marker with the intent missing and a key record for
    this id: over several restarts Settings shows "copy from before" and
    never "Saving", with one read per process and no store. The same without
    a record shows "nothing found", and "copy from before" once the old store
    has landed; with another key's record it shows "different key";
  - across a simulated restart, with the marker inherited on disk: a key
    write that lands after the new process's first read is replaced by the
    tombstone, both with a usable local key and intent off, and with no
    local key and the id in `key_backup_removed`; the marker is cleared only
    by a confirming read made after a store of the new process has resolved OK
    (an error and status 20 leave it set, tested with each) (section 3, durable state), also when the entry was missing at the first
    read, and no passing of time clears it;
  - a tombstone that lands after a restart, with intent on and `Available`,
    is overwritten by the new process's own store;
  - a store that lands after the marker has been cleared is repaired at the
    next entry read (the once-per-process read of the following process),
    which documents the residual risk.
- **A store lost by a phone crash.** The in-memory backend can take back a
  store that resolved and read back right, at a simulated restart. For a
  write, a clear, a replacement and the post-restore rewrite: the next
  process's read sees the old value, although `key_backup_written_here` or
  `key_backup_cleared_here` is saved and no marker is set, and stores again.
- **Zeroing the input:** the backend reads the array when the store applies,
  not when it is called. A bridge that zeroes it at return, or when the wait
  ends, stores wrong bytes and turns the test red; after the Task resolves
  the array is all zeros.
- **Status 20 and `FEATURE_NOT_SUPPORTED`** from a store keep the intent and
  queue no clear; status 20 is followed by a read, tested once with the
  store applied and once without.
- **A write or clear meeting another id's key record** refuses without
  `ack_replace` for that id, and so does one meeting a damaged record. A record
  whose id or token is in `key_backup_removed` needs none.
- **The longest accepted input** of each kind fits in 1024 bytes,
  measured after normalization for a mnemonic (round 13: a 24-word phrase
  of the longest wordlist words, entered with extra spaces and capitals,
  normalizes and fits). A golden vector pins that two spellings of one
  phrase (case and spacing) give the same id and the same record bytes.
  **Round 14 (key review):** a stored, unnormalized local blob of a phrase
  gives the same id and the same record bytes as the normalized phrase,
  and the blob itself is not rewritten (its bytes are unchanged); a
  mixed-case hex key gives the same id and record bytes as its lowercase
  form; a record holding an unnormalized phrase or uppercase hex reads as
  damaged.
- **`graffito-platform/tests/mem_keychain_env.rs`** covers every new
  function with only `GRAFFITO_KEYCHAIN_MEMORY=1` set.
- **The log rule:** no `cb:` line or error string carries the material
  **or the backup id**: lengths and status codes only. The id is never shown
  in the UI either.
- **The backup id** golden vectors include the same phrase with different
  spacing, which yields a different id (fail-safe, section 2).
- **A feature-on build with the Kotlin class absent** reports
  `NoPlayServices` and makes no call.
- **The feature off** compiles with no Block Store symbol reachable, and
  `cloud_backup_kind()` is `None`.

`graffito-shell` flow and unit tests, each dispatching the real actions.
**Every counted "zero calls" test first asserts that `key_backup_id` is
bound** (N5 of round 6), so zero never just means "no id yet".

- **Launch path:**
  - No `backup_stamp_refresh` runs before `BOOT_DEFERRED_DELAY` or on the
    shell thread, counted through the stub like `real_keychain_calls()`.
  - The boot-stamp site reads only the cached stamp on both kinds, and
    `activate_restored` reads only the cached stamp on the Block Store kind.
    On the iCloud kind `activate_restored` keeps its direct `is_synced` read
    (section 3), and a test asserts that it still does.
  - `backup_stamp_cached` makes no keychain or Play services call on either
    platform (the stub counts it on Apple too).
- **Restore** through the real `RestoreSavedKey`:
  - `KeySource::Backup` persists.
  - `Local` does not.
  - An id mismatch persists nothing, and the platform returns no material.
  - A view flag set by hand never changes what persists.
  - A presence prompt held open does not delay a queued probe job.
  - **Apple: a restored local-only key on an iCloud-signed-in device never
    shows on.** iCloud kind, stub with `icloud_available` true and
    `is_synced` false; restore through the real `RestoreSavedKey`. The
    switch is off in every published view, whether the boot stamp lands
    before or after the restore.
  - **Pre-store save, store, bind** (round 11). The restore's activate makes the bind as one
    `config.json` save carrying both `key_backup_id` and intent on when
    `Available` or `NotReady` (missing otherwise, round 10; a counting save stub); no later save writes either alone.
  - **The three cut points** (section 4, step 5): death before the Keystore
    store, death between the store and the bind, and a failed bind. After
    each, boot, resume and next-unlock probes leave the record unchanged,
    with zero `storeBytes` calls, and the next unlock binds the id with the
    intent missing (or, with `key_backup_suspended_off` equal to it, off with `Clear`,
    and the tombstone lands only after that save is on disk; round 10). A later successful unrelated save in the same process
    writes the bind, and only then is the post-restore check queued. After a
    restart, an unrelated save leaves the intent absent.
  - **A listed id is never restored.** With X in `key_backup_removed` and a
    key record for X, no local key: Welcome shows no saved key and the
    removing note, and the verified read returns no material.
  - **The post-restore rewrite is durable (F3):** it is killed before the
    store resolves, and before `key_backup_written_here` is saved; after
    each restart the next probe stores again, until the read-back and the
    save both land.
- **Binding (K2 of round 6), each crash point tested:**
  - reset (intent on for X), then import Y with the switch on, killed after
    the Keystore store and before the bind: after restart and unlock, Y is
    bound with the intent missing, and no `storeBytes` carries Y (counted);
  - create Y over a backup of X (the create guard), killed before the bind:
    the switch never shows on (X is not bound to Y's material);
  - an unlock whose computed id differs from the disk `key_backup_id` binds
    the computed id with the intent missing, in one save, before any write
    is queued;
  - before an unlock, only an explicit off, listed ids and the pause rule
    drive a clear (the explicit off and the pause rule after the silent C1
    decrypt); no write runs.
- **Pause rule:**
  - `NoScreenLock` with a usable local key, verified binding and intent on
    clears.
  - **`NotReady` never clears**, whether or not this install has stored the
    record before, and never writes (both counted). An explicit off and a
    listed id still clear under it.
  - `Unknown` and `NoPlayServices` never clear.
  - **Key-lost never clears (F1):** a blob whose unlock failed with
    key-lost, intent on, and a key record for its id: no `storeBytes`
    (counted), under every answered result.
  - **The usability check runs at clear time:** a pause clear before any
    unlock in this process, with the alias returning a key and the disk
    binding on, clears; the same with `load_key` returning null clears
    nothing. A lock removal after an unlock (emulator: `locksettings
    clear`) leaves the key loadable, so the clear proceeds and the local key
    still opens afterwards.
  - **A foreign record** (another prefix) is never overwritten without an
    acknowledgement, and is never offered.
  - **A failed pre-store save** stops create, import and restore before
    the Keystore store; the old key and config are unchanged.
  - **A failed Keystore store after the pre-store save** (round 11): on a
    healthy phone with X bound on and X's record present, a create of Y
    whose store fails leaves `key_backup_id` = X, the intent on, the record
    untouched and zero `storeBytes` calls; `key_backup_replacing` is
    cleared. A kill between the store and the bind leaves X bound; boot
    and resume probes write and clear nothing (the C1 load mismatches),
    and the next unlock binds Y.
  - No usable local key with a key record never clears, and Welcome shows
    the no-lock note.
- **Serialization:**
  - A toggle on-off-on queued rapidly ends in the last state.
  - A stale job does nothing.
  - A write re-checks intent, key id and E2EE inside the job.
- **Intent:**
  - A key created while unavailable records intent off if the switch was moved
    off (or `key_backup_ask` is set), on if it was moved on (written once
    `Available`), else missing; an import while unavailable whose record may already
    exist records missing (round 11).
  - A missing `key_cloud_backup` (an upgrade) means off, and never clears.
  - **An upgrader makes zero `storeBytes` calls** (counted, after asserting
    the unlock bound the id): no `config.json` intent, then boot, unlock,
    and resume probes, with no Block Store entry; then the same
    with an explicit intent off. Neither writes a tombstone, because a
    missing entry already counts as cleared.
  - `touched` does not outlive the save.
  - The Settings switch follows the persisted intent when a reason clears.
- **The one question (question 20):**
  - Set by a create and by an import under `NotReady` with the switch
    untouched, a watch-only import included; not set under `Available`,
    `NoScreenLock`, `NoPlayServices` or `Unknown`, with `touched`, by a
    restore, or by a KR1 import that binds off.
  - Shown on the notebooks list once the key is unlocked and the latest probe
    says `Available`, in either order; not before the unlock, not on another screen, not over another
    dialog or a waiting unlock (it follows when that closes), not under
    `NotReady`, and not for a field that names another id. No probe is made
    for it (counted).
  - `BackUp`, `NoThanks`, `Dismissed` and a cancelled person check each drop the
    field; after a restart and a new `Available` nothing shows. Creating
    another key under `NotReady` asks once for that key.
  - Back up ends in the same config and the same single `storeBytes` as a
    tap on the Settings switch, and opens the replace confirm over another
    key's record.
  - **Only a named copy is cleared** (`storeBytes` calls counted, from a
    stored off and from a missing intent alike). `NoThanks` under the second
    body: intent off and exactly one store, the tombstone. `NoThanks` under
    the first body, `Dismissed` under either body, and a cancelled person
    check: intent missing and zero stores, the record left in place, also
    when it lands while the dialog is open or after the answer, over later
    probes and a restart. Settings then shows "copy from before". `NavBack`
    sends `Dismissed`; a tap outside sends nothing.
  - **Nothing is cleared before the answer:** an import under `NotReady` with
    no record found, then a record for that id lands: boot, resume and unlock
    probes, under every answered result, make zero `storeBytes` calls
    (counted, after asserting that the id is bound and the field names it),
    and Settings never says "removing". The control: with the field empty and
    the intent off, the same probe stores one tombstone.
  - A choice on the switch in Settings or "Keep Google backup off" before the
    question was shown drops it.
  - With the field set for X and the key then lost, a re-import of X with the
    switch untouched does not bind off by KR1 and shows no "turned off
    earlier" note; a key-lost reset leaves `key_backup_suspended_off` empty.
  - Locking the app while it is open takes it down with no save, and it
    shows again after the unlock.
  - Killed before the answer's save: asked again. Killed between the save
    and the store: not asked, and the next process stores the record once.
    A failed save of either answer: not repeated in this process.
- **Reconcile:** every row of section 3's table has a test. Intent off with
  a local key tombstones this id on each probe until it holds. Intent
  missing with a key record for this id makes no call. `KeepCloudBackupOff`
  bumps the generation and queues a clear.
- **The create guard** asks until the entry was read on a phone without a
  local key.
- **After a restore:** a fresh check rewrites or clears per section 4.
  **The measured order:** no local key, a key record, the check false: the
  first refresh offers the key, the restore binds intent on, no store runs
  (counted); then the check turns true, and the next resume probe stores the
  record once and the switch shows on.
- **Saves:** save after Check your backup and on import writes locally
  first. A failing backup write keeps the local key and shows the switch
  off; the intent is missing, with no clear queued (counted). **Import with an existing record:** importing X
  while X's record is present, switch on and `Available`, with the write
  failing: the intent records missing, X's record is untouched, and no
  tombstone is dispatched (counted).
- **Config saves (R1):** an injected `write_atomic` failure on "on" queues
  nothing; on "off" the switch does not claim off and no clear is queued.
  An unrelated save never writes `key_cloud_backup` when it is missing.
- **R2:** an Apple-kind save leaves the backup fields absent when none
  were loaded. **Round 13:** a non-Block-Store kind that loads a
  `config.json` with all nine fields, then makes an unrelated save,
  writes all nine back unchanged (field by field), and changes none.
- **Acknowledged removals (R3, F2):** two resets in a row (X, then Y)
  leave both ids listed; neither is offered at Welcome; both records are
  tombstoned. A listed id survives a failed clear and a restart, is honoured
  with no local key, and stays listed after its clear lands. A write for a
  listed id removes it from the list in the bind save.
- **Reset order (F6):** the id comes from the loaded material, not from an
  in-memory field; the save happens before `delete_secret`; a failed save
  stops the reset and keeps the key; a crash between the save and the
  delete leaves the local key, a listed id, a tombstoned record at the next
  probe, and an unbound switch showing off. A key-lost reset with no id
  anywhere lists nothing and leaves the backup.
- **R4:** the Settings switch is on only for a bound, verified intent on
  and a key record for this id, and never under `NotReady`, where the text
  says that Graffito leaves the copy as it is when there is one. A refused write records missing and opens
  the replace confirm. Reconcile on a matching record makes no `storeBytes`
  call (counted).
- **No buttons while checking:** `cloud_backup_can_keep_off` is false while
  `fresh` is false.
- **"Use a different key…"** through its real confirm clears the backup.
  - **Then an import with the switch on** asks nothing more: the write
    replaces the listed id's record in one store. The replace confirm is
    never opened (asserted on the view), and the record ends as the new
    id's. If the store times out, no confirm opens and the intent stays on.
- **Replace confirm (F5):** nothing is written before
  `ConfirmReplaceCloudBackup`; the confirm binds intent on before queueing
  (a counting save stub, and the job then writes); a failed save queues
  nothing; Cancel leaves the switch off.
- **Removal strings (F4):** "was removed" never shows before the tombstone
  is read back; "removing" shows from the switch-off until then; "never
  backed up" and "removed" are chosen from the record and
  `key_backup_written_here`, each with a fixture.
- **Round 7 (key review of the one-entry design):**
  - **C1, usable local key at clear time:** the pause job clears only after
    decrypting the blob and matching the id. Each failure leaves the record
    untouched, counted at zero `storeBytes`: `AliasMissing`, `Invalidated`,
    a damaged blob, a bad GCM tag, a `getKey` that throws, and an id
    mismatch. The stale-binding sequences: a feature-off build replaces the
    key without unbinding, then a feature-on build loses the lock; and an
    import while auto-unlock is already on (so `activate`'s conditional save
    is skipped) with the bind save failing. Neither clears the record.
  - **C2, key-lost with a backup present:** with the in-memory key-lost
    state set (from boot, from the unlock path and from reveal-private), reset lists
    nothing; a create or import through the guard yields no ack and no
    `key_backup_replacing`; with the switch on, the new key's write opens
    the normal replace confirm; the reset dialog's backup sentence is
    absent.
  - **Question 18, suspend the clear:** a pending explicit off (intent off,
    a key record for the bound id, the clear not yet landed), then key loss
    (each source of the flag, and a C1 load failure): the tombstone does
    **not** land (zero `storeBytes`, counted, under every answered
    result), the intent stays off on disk, and the key-lost
    card shows the restore offer (asserted on the published view).
  - **The suspended clear resumes** only when the key can be read again
    (the C1 check passes at a later probe; the `Clear` marker is on disk
    before the store and the tombstone then lands), never earlier, and no
    "removing" string shows while it is suspended.
  - **C3, the replaced backup:** create over X through the guard, killed
    between the Keystore store and the bind; after restart and unlock, X is
    listed and tombstoned (with the switch on, the bind save also lists X,
    R2 of round 8). The guard answered under `Unknown`, switch off:
    once the entry is read, Settings shows the "different key" state, and
    "Remove it" through its real confirm lists and clears X.
  - **C4, the unsettled marker:** it is on disk before any store is
    dispatched (a counting save stub ordered against the fake's store log);
    a kill after dispatch keeps "removing" across a restart, including under
    `Unknown`; it clears only after an exact read-back with no unresolved
    store; no fixture shows "removed" or "never backed up" while it is set.
  - **C5, foreign records:** for a record with another prefix line, a short
    record and an empty record: `peek` reports foreign with the token from
    the golden vectors, nothing is offered, and a reconcile write makes zero
    `storeBytes` calls and opens nothing; a switch tap opens the replace
    confirm; the token works in the list and in `ack_replace`.
  - **C6, exact read-backs:** a read-back returning other record bytes, or a
    tombstone with extra bytes, is not the desired state (the marker stays
    set); `peek` reports damaged when the id line does not match the
    material, with a vector.
  - **C7, memory and disk:** a failed save of each backup field leaves
    memory unchanged, and a following unrelated save writes the old value;
    `on_set_icloud_backup` on the Block Store kind makes no Keystore call
    (counted); `activate`'s mid-activation saves carry only the pending bind;
    a failed reset save, then an unrelated save, then a probe, acts on the
    old binding with the key still present.
  - **C8, fewer reads and fake modes:** resumes run the availability checks
    and read no entry, except in the listed cases (counted per case); row-1
    stores stop after three per process; `peek` builds no `String` (the
    Kotlin test inspects allocations through a test hook) and Rust's `peek`
    result is a fixed-size `Copy` type (a compile-time assertion). The fake
    gains three modes, each with a test: an error returned although the
    store applied (the next read-back sees it and the reconcile settles
    it); a Task that never resolves (Block Store stays `Unknown` for the
    process, nothing else is dispatched but one discarded read per probe
    with `GoogleApiAvailability` at `SUCCESS`; and a variant that such a read
    releases); a timeout that resolves as a
    failure (the job re-reads and the reconcile settles it). A timed-out
    read that arrives late is zeroed by its listener.
  - **The log rule covers Kotlin:** a lint over `BlockStoreBridge.kt` fails
    on any `Log.*` call that passes a byte array, a material variable, the
    id or the token.
- **Round 8 (key review of the owner decisions):**
  - **R1, the marker:** every store, user-started or reconcile-started (the
    pause clear, the listed-id re-tombstone, the post-restore rewrite, `RemoveOtherCloudBackup`, `KeepCloudBackupOff`, the
    intent-off save, a bind that lists an id), has the marker, with its id
    or token, on disk before the fake records the dispatch (ordered logs);
    a store that returns an error is followed by a read; the marker clears
    only when a read shows an entry on which no rule would store (a listed
    id's live record keeps it set); a key-lost reset that lists nothing
    sets no `Clear`; no "removing" string while a clear is suspended; reads
    continue at every probe while the last read did not confirm the desired
    state; in a process that started with a marker on disk, the marker
    clears only by a confirming read made after a store of that process has
    resolved.
  - **R2, `key_backup_replacing`:** a pre-store save with no acknowledgement
    clears a stale value; a failed Keystore store clears it; a value equal
    to the id being bound is dropped and not listed; with the switch on,
    the bind save lists the old id and the write carries the ack, and if
    the write is killed the old record is still tombstoned at the next read.
  - **R1/R3, the marker through suspension:** with a `Clear` marker for X
    and the key lost, a read of X's record does not clear the marker and
    no "removing" string shows; the key-lost reset drops the marker for X
    and Welcome offers the backup without "removing"; a new key Y drops it
    too.
  - **R2, one marker value:** the switch-on bind save that lists the old id
    holds `Write` for the new id, and the marker stays set while a read
    shows the old id's live record.
  - **R3, a new key on a key-lost phone:** with a suspended explicit off for
    X, a create of Y lists nothing, X's record stays, the bind save drops
    `key_backup_suspended_off` (X's off is gone), and Settings shows "different key"
    with "Remove it"; an import of X itself lists nothing
    and binds X with the import page's switch value (or off, untouched,
    while `key_backup_suspended_off` is X; KR1).
  - **R4, the pending bind payload:** a kill at each of `activate`'s
    mid-activation saves leaves either the whole payload (id, intent, list
    change, `replacing` consumed, `key_backup_suspended_off` consumed, marker, `key_backup_ask`) on disk
    or none of it.
  - **R5, a load that fails during reset** (changed on 2026-12-29): nothing is
    listed, the record stays, the erase goes on and Welcome says so.
  - **The key-lost recovery path (question 7):** key-lost set mid-session
    through reveal-private, with a key record for the lost key: Welcome
    hides Continue while the dead blob is there; the real "Use a different
    key…" confirm lists nothing and deletes the blob; Welcome then offers
    the backup, and the real "Continue with saved key" restores the same
    key (intent off when its off was suspended, D6; with no suspended off,
    intent on when `Available` or `NotReady`, else missing).
  - **The pause job's and the explicit-off clear's material** is held only
    in a zeroizing type (a test hook asserts the wrapper's drop zeroes it).
- **Round 9 (key review of round 8):**
  - **F1, mid-session only:** a phone key-lost at boot lands on Welcome,
    whose key-lost card names only importing the phrase and restoring on
    another phone (asserted on the published view; no reset route); key-lost
    set mid-session through reveal-private shows the Settings route. A reset
    whose dialog showed the backup sentence, with key-lost first established
    at the confirm, makes no save and no `delete_secret` (counted) and
    reopens the dialog with the key-lost wording; confirming that one
    resets and lists nothing.
  - **F3, the inherited marker:** process A writes X and is killed with the
    store unresolved; process B starts with `Write(X)` on disk and reads no
    entry; the user switches off and the marker becomes `Clear(X)`; B stores
    the tombstone although the entry is missing, and only a confirming read
    after that store resolved clears the marker. A's write, landing before
    B's store, is replaced by it. With another key's unacknowledged record
    in the entry, B stores nothing, the marker stays, and B reads the entry
    once (counted over several resumes).
  - **D6 / F2, a suspended off survives the reset:** sequence A (a
    suspended off for X, key-lost set mid-session through reveal-private,
    the real reset confirm, the real "Continue with saved key") ends with X
    bound with intent **off**; the ordered log shows the Keystore store
    succeeding, then the bind save (intent off, `Clear` for X, the field
    consumed), then the tombstone store, and no tombstone before the local
    store succeeded; a kill between the store and the bind leaves the field
    on disk, and the retry still binds off. Sequence B (a create of Y whose
    Keystore store fails on the invalidated key) leaves X's record
    untouched, lists nothing, leaves X bound with its off (no unbind runs
    before the store, round 11), and the phone still
    shows the same key-lost card (F1). A restore of a different id drops
    the field and binds on.
  - **Notes:** a `Clear` marker naming another id never renders "your key's
    copy"; an import bound off over an existing record for the same id has
    `Clear` on disk before its store; while suspended, one entry read per
    process (counted).
- **Round 10:**
  - **Import of the same key X while `key_backup_suspended_off` is X, or while the disk
    binding is X with intent off** (a key-lost boot, then the phrase
    import from Welcome, round 11): untouched switch:
    the bind is off with `Clear` and the field consumed; the switch is
    shown off (with the note) before Save is enabled, never on then saved
    off (asserted on the published view at each step); a deliberate turn-on
    binds on and drops the field.
  - **The unlock bind consumes the field:** an equal id binds off with
    `Clear`; any other id drops it; a reset that removes a binding with no
    suspended off overwrites a stale value with nothing; a failed create of
    Y leaves X bound off, a key-lost reset then carries X into the field,
    and the restore of X then binds off.
  - **Suspended at unbind is decided from disk plus the C1 result:** a
    key-lost reset (the in-memory state, or the reset's C1 load returning
    `AliasMissing` or `Invalidated`) with the bound intent off on disk
    writes the field; with intent on or missing, or a reset on a healthy
    key, it writes nothing; key-lost set mid-session through reveal-private
    with the in-memory state then cleared by a test hook, the reset's own
    C1 load still finds the key lost and writes it (a key-lost boot has no
    route to the reset, F1).
  - **The post-restore tombstone waits for disk:** with the bind save
    failing, no tombstone is dispatched (counted), although the pending
    bind in memory says off.
  - **An explicit-off clear before unlock** runs the silent C1 decrypt; with
    a blob whose id does not match the binding, no clear (counted).
  - **A restore while `Unknown` or `NoPlayServices`** records the intent missing; no clear of
    any kind follows (counted across boot and resume probes).
  - **The "removed" copy:** after this install stored a tombstone for X,
    Settings shows "removed", never "stays only on this phone".
  - **Reset with a missing alias** (round 11, fixed in round 12): `getKey`
    returning null, and separately `deleteEntry` reporting `KEY_NOT_FOUND`:
    the reset succeeds, the blob is removed, and the restore that follows
    stores under a fresh key. `containsAlias` returning false (a keystore
    error) stops the reset with an error and removes nothing (negative
    control).
  - **Reset with a failing `deleteEntry`:** the fake returns an error; the
    blob is still on disk, the reset stops with an error, the key still
    unlocks, the listed id's record is tombstoned by the listed-id rule
    (counted), and a retry from Settings succeeds.
  - **Row-1 cap:** two results other than `Available` and one mismatch do not
    stop the job; three mismatches or timeouts do.
  - **Rollback clear-only build:** clears a record bound on or off with a
    usable key, and listed ids; never clears under a missing intent, on a
    key-lost phone or another key's record.
- **Round 11:**
  - **The restore screen** (D7 revised): the network prefills from an
    `xprv`, `tprv`, mainnet and test WIF, `xpub`, `tpub` and a descriptor
    with each (test vectors only), and is mainnet for a recovery phrase and
    a 32-byte hex key; the account prefills 0; account `2147483647` is
    accepted and activates; `2147483648`, `-1`, `01` and empty are refused
    before any setting changes; a network choice that contradicts the
    material's prefix is refused before any setting changes (the parse
    runs first); a panic injected between Confirm and the store puts the
    previous network and account back; Confirm with testnet4 and
    account 2 applies both, then activates under them; the real Cancel leaves the record,
    `config.json` and memory settings unchanged and zeroizes the material
    (asserted); a failed Keystore store puts the previous network and
    account back; a store that succeeds with the bind save failing keeps
    the chosen values with the pending bind, and the next successful save
    writes them (round 12); after a same-phone reset from account 2,
    entering 2 lands there.
  - **Import of the same key X with X's record present, not `Available`:**
    the bind records missing; no tombstone is dispatched (counted).
  - **A failed write**, the first one or a rewrite, records missing and
    queues no clear (counted).
- **Round 13:**
  - **C1 reruns in the clearing job:** with the once-per-process result
    cached as a match, the key is then invalidated before the job runs; the
    job's own C1 load fails and no tombstone is stored (counted).
- **Every test is mutation-checked:** revert the fix and watch it go red.

### Instrumentation (emulator, CI)

CI's image (`system-images;android-36;google_apis;x86_64`) carries Play
services but no Google Account. Block Store's local calls work without one
(MEASURED on the arm64 images of API 36 and 34, section 1; to be confirmed
on CI's x86_64 image).

- The instrumented tests cover round trip, overwrite, tombstones, zeroing
  after the Task resolves, and the reinstall. The E2EE check is false there
  in every state, also with a PIN, so only the `NotReady` side can be tested;
  `Available` comes from the in-memory backend.
- The first calls after a boot may return `FEATURE_NOT_SUPPORTED`; the tests
  wait for that to pass, with a limit.
- **No restore is tested in CI or with a sideloaded build** (section 1).
- Compose screens are tested from the fixtures above, at the largest font
  too.

### U0: the spike (over)

The emulator legs, two cloud restores of plain entries and the reset with
clears and a changed PIN (P-RESET1) are done; the results are in section 1. **The
second reset is dropped** (question 22): what it was to measure is assumed to
be the worst case. What follows is kept for the record and for whoever tests
Block Store again.

**Isolation.**

- It uses its own entry names, all starting with `graffito.spike`, never
  `graffito.identity`. (The short names in the reset plan stand for them.)
- It stores only repo test vectors.
- At the end it deletes its own keys by name: `setKeys`, never
  `setDeleteAll`.
- **Testers use test Google Accounts only, on phones that hold no real key**
  (no installed Graffito with a saved key, no other wallet). The spike runs
  under the production package, so this is the only thing keeping it away
  from real data.
- **The uninstall leg (4) needs a reinstall** of the spike to delete its
  entries by name afterwards; an uninstalled app cannot delete them.

**Packages.**

- Emulator and local legs: `com.byteapps.graffito.dev`, debug-signed.
- **Restore legs need an app that Google Play installed.** Apps installed
  over USB, not known to Play, got nothing back (section 1). They ship as a throwaway build on
  the internal testing track of `com.byteapps.graffito`, which the
  maintainer uploads. Block Store ties data to the package and signing key
  [G]; the owner accepted this (question 12).
- **What counts as uploaded.** The backup page in the phone's settings can
  say the data is backed up while Block Store's own upload was rejected
  (seen in E36-A), so only Block Store's log line counts; and even an
  accepted upload does not prove a restore. No reset before that line is
  there.

**Legs:**

| Leg | What it asks | Status |
| --- | --- | --- |
| 1 | Local store, retrieve, overwrite, delete; the E2EE check with and without a PIN; the class loader | MEASURED (E36, E34, E36-A); on a phone, the store, the read and the check only (P-PLAY) |
| 2 | Same-device reinstall with `allowBackup="false"`, backup on and off | MEASURED on emulators; not on a phone (D4) |
| 3 | Lock removal: does a phone without a lock upload the key, and what does a restore bring? | UNVERIFIED, not measured: the worst case is assumed |
| 4 | The same for an app that was uninstalled before the lock was removed | UNVERIFIED, as leg 3 |
| 5 | Lock change: which PIN does the restore ask for, and does the copy survive? | MEASURED (P-RESET1): the PIN of the last backup; yes |
| 6 | Does a restored entry keep its cloud flag? | UNVERIFIED; the app stores again after a restore |
| 6a | Is a record with the flag on uploaded while the check is false? | UNVERIFIED: one try without an answer; the worst case is assumed |
| 7 | The old lock at restore, with a wrong one first | MEASURED: asked for, and two wrong ones refused (P-RESET1). Skipping the question was not tried |
| 8 | Cloud and device-to-device restore with `allowBackup="false"` | Cloud: MEASURED (P-PLAY, one restore). Device-to-device: open, needs a second phone (D2) |
| 9 | A lockless middle phone: device-to-device onto a phone with no lock, Back up now there, cloud restore onto a third | Open, needs more phones; recorded only |
| 10 | Removal across backup sets: turn backup off on phone B after a restore; does phone A's set still hold the key? | Open, needs a second phone; recorded only, section 6's wording stays limited either way |
| 11 | One store is all-or-nothing | MEASURED on an emulator (E36) |
| 11 | The flag follows the last store: a tombstone with the flag false removes the cloud copy | MEASURED (P-RESET1), beside other entries; with one entry alone: D5 |
| 12 | Late landing: does a held Task always resolve, do stores land in order, how late can an old store land? | MEASURED on an emulator (E36): not always, yes, no fixed limit |
| 13 | `getBytes()`: the same array or a copy? | MEASURED (E36, E34): the same array |
| 14 | The local key after a lock removal; `getKey` and `deleteEntry` for a missing alias and for an invalidated key | Partly MEASURED (E36, E34): for a missing alias `containsAlias` is false, `getKey` returns null and `deleteEntry` returns normally, also twice. The invalidated key, and all of it on a phone, are open; no reset needed |

**The reset that was done** (P-RESET1). The phone had a PIN, backup on and the
check true. (1) Five entries stored with the flag on. (2) One left alone, one
replaced by a tombstone with the flag false (the design's clear), one by a
tombstone with the flag true, one deleted with `deleteBytes`, and one cleared by
the flag false and then stored again with it on. (3) The PIN changed. (4) One
more entry stored. After each step a backup, and the upload line awaited. (5) A
reset and a cloud restore, entering a PIN never used on the phone, then the one
from before the change, then the current one. (6) The app opened once before the
first lock and unlock, and once after.

*No reset needed,* on the same phone: the check after a reboot; after an
unlock with a fingerprint only; how long after the unlock it turns true; leg
14 with an invalidated key and after a lock removal.

At the end the build deletes its entries by name.

### Manual device checks after the build (maintainer, never in CI)

D1, D2, D3 and D5 need the build installed by Google Play, on the phone that
is backed up and on the one that is restored: the sideloaded test apps got
nothing back (section 1).

- **D1, cloud restore of the real build.**
  1. Create a key with backup on, then Settings > Google > Backup > Back up
     now. Check for the `CloudSyncBackupTaskService` success line [G].
  2. Factory-reset a second phone and restore from the cloud.
  3. Record whether the old phone's lock was asked for, with a wrong-lock
     attempt first.
  4. Open Graffito before locking the phone: expect "Continue with saved
     key" and the same key, with the switch showing "not ready yet".
  5. Lock the phone and unlock it with the PIN: expect the switch to turn on
     and the record to be stored again, and no question on the notebooks list.
  **This is the one full backup and restore test that the switch-on waits
  for** (question 22).
- **D2, device-to-device.** The same check, through the cable or wireless
  restore. Include a target phone with no lock: expect the no-lock Welcome,
  and the backup untouched.
- **D3, lock removal.** With the real build: remove the lock, open Graffito,
  and expect the removal text and the tombstone. What was uploaded meanwhile is
  not measured (question 22).
- **D4, same-device reinstall,** with backup on and with backup off.
- **D5, off and reset.** Turn the switch off, or use "Use a different
  key…", wait until the app says the copy was removed, then Back up now and
  restore onto a reset phone from this phone's backup. Expect no saved key.
  An empty restore can have other causes, so a D1 restore on the same phone
  and account must have worked first.
- **D6, a phone without Play services:** switch disabled with the reason, no
  crash.

Outcomes are recorded in this note, marked MEASURED, before the feature
flag is turned on for testers.

## 8. Rollout, gates and risks

**The gate rule** (the owner decided on 2026-12-29, question 22; it replaces
the one of 2026-12-28). No unit waits for a measurement of Block Store. What
we do not know is taken as the worst case, and the app is built and worded for
that. **Turning the feature on for testers** waits for one full cloud backup
and restore with the finished feature (D1, section 7), and for the steps
under "Rollout".

| Question | What we know | What the app does |
| --- | --- | --- |
| Does `allowBackup="false"` stop a cloud restore? | No (MEASURED, section 1). Device-to-device: UNVERIFIED (D2) | Nothing |
| What happens after the lock is removed? | UNVERIFIED. **Assumed: uploaded without end-to-end encryption** until Graffito runs again | Clears at its next run (the pause rule) and says the risk where the backup is turned on |
| Is a record uploaded while the check is false, as after a restore? | UNVERIFIED. **Assumed: yes, without end-to-end encryption** | Stores nothing then, and leaves a record that is there: it may be the one just restored from |
| What happens after the lock is changed? | Nothing is lost, and the restore asks for the lock of the last backup (MEASURED, one restore) | Nothing |
| Does a restored entry keep its cloud flag? | UNVERIFIED. Assumed: no | Always stores again after a restore |
| Is one store all-or-nothing? | Yes, on an emulator, when a process dies (MEASURED). After a crash of the whole phone the old value can come back, but whole | Reads the entry in each new process |
| Can a timed-out store land late? | Yes, with no fixed limit, on an emulator (MEASURED) | Relies on order (section 3) |
| Does a tombstone with the flag false remove the cloud copy? | Yes (documented, and MEASURED beside other entries, one restore). With one entry alone: UNVERIFIED (D5) | Clears that way |

**Rollout:**

1. U1, U2, U3a, U3b and U4 are built and merged with the `block-store`
   feature off. In that state there are zero Block Store calls.
2. The full backup and restore test with the finished feature (D1).
3. D2 to D6 pass, or the owner accepts one that was not run.
4. The privacy and support pages are updated.
5. Only then is the feature turned on for testers, and the format freezes.

`CLASSIFY_VERSION` is unchanged.

**Risks:**

- **The check can be false on a healthy phone** (`NotReady`), and Android
  does not say why. The app then neither writes nor clears, so a user who
  never locks and unlocks, or who has backup turned off, has no new copy;
  the text says so. A copy already there stays.
- **A crash of the phone soon after a store** (lost at about 1 s, kept at
  8 s; nothing between was tried) can bring the
  old entry back although the app has read the new one and said "removed" or
  shown the switch on. The next entry read repairs it (section 2, "Fewer
  reads"); if the app is not opened again, nothing does.
- **The lock-removal window.** It has no bound; with no background job
  (question 2), only the app's own probes narrow it. The key is assumed to go
  up without end-to-end encryption in that time, which the app says
  (question 22). The same for the time while the check is false.
- **A store landing after the marker is cleared** (R1 of round 8). There is
  no fixed time after which an old store cannot land; the rule rests on the
  order in which stores land (section 3), measured on an emulator only. A
  store that breaks that order is repaired only at the next entry read.
- **Block Store is legacy** [G]. The local key never depends on it, and the
  format is versioned.
- **`allowBackup="false"`** did not stop the one cloud restore measured.
  Device-to-device is unmeasured; if that needs app backup allowed, the
  manifest change needs its own review.
- **Restores can only be tested through Google Play**, so a mistake there
  shows late: no CI run and no local build can catch it.
- **A second on-device copy** sits in Play services' storage.
- **The gate is one boolean** from closed, self-updating code.
- **The entry survives uninstall** while the phone's Google backup is on.
  This is new on Android.
- **An uninstall before a removal lands** takes `key_backup_removed` with
  it, and a reinstall's Welcome offers the removed key (section 6, notes).
- **Probes read the secret** into the app process (section 2, "What one
  entry costs"; question 16).
- **A store sent by a process that then died** can land after the next
  process's first calls; the next probe repairs it (section 3), but until
  then the entry may differ from the user's choice, and a sync may run in
  between.
- **The Play services client libraries** come under Google's SDK terms in an
  Apache-2.0 repo.
- **Turning the feature off after it has shipped on** leaves entries
  nobody watches. They keep syncing and survive uninstalls, and no build
  reconciles them. Before any such rollback, a build must still ship that
  only clears and never writes, and it clears only what the reconcile
  allows: a key record for `key_backup_id` with an explicit or bound
  intent (on or off) and a usable key (the silent C1 decrypt), plus listed
  ids. It never clears under a missing intent, on a key-lost phone, or
  another key's record (round 10).
- **Legal pages.** `docs/legal/privacy.html` ("only in the platform
  keychain") and `docs/legal/support.html` ("a key that never leaves your
  device") must change before ship.

## 9. Owner decisions and open questions

The owner decided on 2026-12-20 to accept questions 1 to 12 as the plan
recommended, to confirm question 13, and to answer 14 and 15 as below.
Questions 1, 6, 7, 8 and 10, and the background-check part of 2, carried no
proposal at first; the owner then decided on 2026-12-20 to accept each of
them as the plan's stated default, to accept question 16 with the key
reviewer's three changes as applied, and to keep the copy in question 17.
Question 18 was raised after those answers; the owner decided it on
2026-12-20 too (suspend the clear, the recommendation). Question 19 was
raised in round 9 and decided the same day (D6: a restore of an id whose
explicit off was suspended binds off). Its extension to an import of the
same key (KR1) was approved on 2026-12-20 (D8). Round 11 raised the account
index and the network on restore; the owner answered on 2026-12-20 (D7
revised): the user supplies both on a restore screen. Question 20 came from
U0's measurements; the owner decided it on 2026-12-28, together with the
narrower gate rule (question 21), which question 22 replaced on 2026-12-29. No
question is open.

1. **`allowBackup="false"`.** If Block Store needs app backup allowed, do we
   turn it on with every file excluded, or drop the feature? **Decided (the
   owner decided on 2026-12-20, the plan's default):** `allowBackup` stays
   false; if Block Store needs it, the feature stays off under the gate rule.
   MEASURED: a cloud restore does not need it (one restore);
   device-to-device is open.
2. **The lock-removal window.** Ship accepting it, add the periodic
   background tombstone check (narrows, doesn't close), add an optional
   passphrase wrap, or wait for U0's lock legs? **Decided:** accept it and say
   it in the app (the owner decided on 2026-12-29, question 22).
   **Background check decided (the owner decided on
   2026-12-20, the plan's default):** not built.
3. **A passphrase wrap at all.** **Decided:** not in v1, as proposed.
4. **Default on.** **Decided:** on by default where E2EE is available, as on
   Apple, as the design proposes.
5. **On a definitive E2EE loss.** **Decided:** clear this phone's key's
   record (the proposal; "both entries" became one entry in round 6). A
   backup of a *different* key is never cleared on lock loss; its cost, a
   backup outside our oversight, is accepted. The measured check is not
   definitive when a lock is set, so only a removed lock counts as a loss
   now (question 20).
6. **Network and account hint.** Store the network (and account index) in
   the record? **Decided (the owner decided on 2026-12-20, the plan's
   default):** the record holds **no network and no account index** (section
   2, "Not stored"). **Confirmed on 2026-12-20 (D7 revised, round 14)**
   after a brief decision to carry them: the key is the only thing that
   needs backing up, as on iOS, and the user supplies the network and
   account on a short restore screen (section 4, step 4a), prefilled from
   the material where it names a network, account 0 by default.
7. **The key-lost recovery from backup** (U5). Offer it? **Decided (the
   owner decided on 2026-12-20, the plan's default):** U5 is not built. The
   plan owns the existing path instead (cleanups of round 8): on a key-lost phone,
   "Use a different key…" lists nothing and deletes the dead blob, and
   Welcome then restores the key from the backup through the normal
   restore (section 3, with a test). That path is **mid-session only** (F1
   of round 9): the reset lives only in Settings, so a phone key-lost at
   boot, which lands on Welcome, cannot take it; there the card names
   importing the phrase or restoring on another phone. The pause rule never clears on a
   key-lost phone (F1 of round 6).
8. **Watch-only keys.** Back up an xpub or descriptor too? (Its backup id is linkable by anyone holding the
   xpub, but so is the backed-up xpub itself; the plan makes no
   unlinkability claim for watch-only, section 2.) **Decided (the owner
   decided on 2026-12-20, the plan's default):** watch-only material is
   backed up like any other (it is in the golden vectors and the size
   test).
9. **The label.** **Decided:** "Back up to your Google Account", as design
   review kept it.
10. **The Play services dependency** and its licence in an Apache-2.0 repo.
    **Decided (the owner decided on 2026-12-20, the plan's default):** the
    dependency is used, behind the `block-store` feature, and U6 adds its
    THIRD-PARTY entry.
11. **A new key with the switch off while only a backup exists.**
    **Decided:** clear the old backup after the guard's acknowledgement, as
    proposed. The cost, that clearing may destroy the old key's only copy,
    is accepted.
12. **The U0 restore legs** on a throwaway build of `com.byteapps.graffito`
    on the internal testing track, with test accounts on phones holding no
    real key. **Decided:** accepted, as proposed.
13. **Reversing the recorded no-cloud-backup decision.** The play manifest
    records, as the settled design of 2026-09-11, that the key stays local
    with no cloud backup of any kind on Android, and that an encrypted
    off-device backup was declined ("Where things stand"). **Decided: the
    reversal is confirmed.** U0 is unblocked, and U6
    rewrites the manifest comments.
14. **Finishing a cut-off clear on a phone with no local key.** Reworded in
    round 6 (N2) to cover every source of a cut-off clear: a switch-off, a
    reset or another acknowledged removal, the pause rule, and a failed
    write. **Decided: yes, finish it.** The one-entry design of round 6
    makes the original form moot: there is no `clearing` state, and a clear
    is one store, so a cut-off clear leaves the old record. The decision is
    carried out like this:
    - an acknowledged removal (`key_backup_removed`) is finished at every
      probe, with or without a local key, and stays listed so a late
      landing is finished too (section 2);
    - a switch-off is an explicit off, which clears on the disk binding even
      before an unlock (section 3, reconcile);
    - a pause-rule clear is retried at every probe that meets its
      conditions;
    - a failed write leaves no partial record to finish, and clears
      nothing: it records missing, so no clear follows.

    What cannot be finished is a removal recorded nowhere on the phone
    reading the record: another phone after a restore, or this phone after
    an uninstall took `config.json` with it (section 6, notes; section 8).
15. **A restore whose bind did not land.** **Decided: leave the backup to
    the user**, as proposed: the switch shows off with the "copy from
    before" note and "Keep Google backup off" (section 4, step 5). **The
    stated cost:** with the intent missing, the pause rule does not apply
    (its condition 4), so if such a phone loses its screen lock, its key
    record is not cleared and may sync under the lock-removal window
    (section 3), as a backup of a different key would. Until the user
    chooses, Settings also shows off while a copy exists.
16. **Probes read the secret (new in round 6).** One entry means every probe
    (boot, resume, page open) brings the key record into the app process,
    with no presence check; the Kotlin bridge parses the header, zeroes its
    array and passes only kind and id to Rust, but Binder and runtime
    copies cannot be zeroed (section 2, "What one entry costs"). The
    alternative is the two-entry design with its phases, whose cut points
    four review rounds kept finding. **Recommendation:** accept one entry
    with the `peek` mitigation; it does not change who can read the key
    (any code in the app process can call `retrieveBytes`), only how often
    the key sits in the app's memory. U0 leg 13 measures part of it. A
    second, smaller exposure sits beside it (round 12): the silent C1 load
    of the local key before an unlock, for an explicit-off clear or the
    pause rule, decrypts the key in the app process without a prompt; it
    runs for the dispatch decision at most once per process for that id,
    and again inside each job that dispatches a clear (round 13; section
    2, "Before an unlock"). The key
    reviewer (round 7) recommends accepting it with three changes, now in
    the plan: the entry is read only when needed (section 2, "Fewer reads");
    row-1 retries are capped; and `peek` is a pure byte parser, with
    moving-collector copies named and a listener zeroing late reads.
    **Decided (the owner decided on 2026-12-20):** accepted, with those
    three changes as applied.
17. **Lockless and key-lost at once (new in round 6).** The local key is not
    auth-bound, so a lock removal does not cause key-lost; but the two can
    coincide for unrelated reasons (the Keystore key lost some other way,
    and the lock removed). Then the pause rule does not clear (the backup
    may be the only readable copy), and a key record stored with the flag
    on stays through the lock-removal window. **Recommendation:** keep the
    copy; losing the key outright is the worse outcome, and the window is
    already accepted for a backup of a different key (question 5). U0 leg
    14 confirms the first premise. **Decided (the owner decided on
    2026-12-20): keep the copy.**
18. **An explicit off whose clear never landed, then the key is lost (new in
    round 7).** The user turned backup off, the clear did not land (no Play
    services for a while, the app killed), and later the local key became
    unreadable. Clearing then would remove what may be the only readable
    copy. **Decided (the owner decided on 2026-12-20: suspend the clear,
    the recommendation).** The clear is suspended while the key cannot be
    read (section 3, reconcile), consistent with question 17's "keep the
    copy": the cloud copy stays as the way back, and the key-lost screen may
    offer the Google restore. The clear resumes when the key can be read
    again; after a reset, a restore of the same key binds it off and the
    clear lands then (D6, question 19). A new key on that phone does not list the old id (R3 of
    round 8): the old record shows as "different key" with "Remove it". The
    restore on this phone goes through the key-lost recovery path the plan
    owns ("Use a different key…", then "Continue with saved key"; section 3,
    question 7), which is mid-session only (F1 of round 9). A reset there
    carries the suspended off to the restore, which binds off (question
    19, D6).
19. **The restore after a reset that ended a suspended off (new in round
    9).** Sequence A of section 3: a suspended off for X, key-lost set
    mid-session, a reset from Settings, then "Continue with saved key"
    restores X. **Decided (the owner decided on 2026-12-20, the
    recommendation):** when a restore brings back an id whose explicit off
    was suspended on this install, it binds with intent **off**, so the
    pending clear lands once the local copy is safe. The key-lost reset's
    save keeps the id in a `config.json` field, `key_backup_suspended_off` (section 2),
    consumed by the next bind. Sequence B (a create of Y that fails on the
    invalidated key) loses nothing.
20. **A false check with a lock set.** Decision 5 clears the copy on a
    definitive loss of end-to-end encryption, and the plan counted "lock
    set, check false" as one. Measured, that is also what a healthy phone
    answers right after a restore, so clearing then would remove the backup
    that was just used. **Decided (the owner decided on 2026-12-28):**
    - It is "not ready yet": no write, no clear, and a restored key binds
      with backup on (section 3). **The accepted cost:** when the user turns
      the phone's backup off or removes the account, the app leaves the copy
      in place until the user turns the switch off.
    - A key created or imported in that state still records backup off
      (decision 4: on by default only where the check is true), **but the app
      asks once** when the check turns true: "Back up your key to your Google
      Account?" Yes, no and closing the dialog all count as asked. Closing it
      never removes a copy, and "No thanks" does only if the dialog said so.
      A restored
      key, and one whose backup was turned off by hand, are never asked about
      (section 3, "The one question").
21. **The gate rule.** Must U1 and U3 wait for every unknown of U0?
    **Decided (the owner decided on 2026-12-28, as proposed):** no. U1 and
    U3a may be built and merged with the feature off; U3b waits for the two
    resets; turning the feature on for testers waits for all but the restored
    flag (section 8). The cost, that a bad answer changes or drops part of
    that work, is accepted. **Replaced by question 22.**
22. **The second reset.** Must a phone reset still show what Google uploads
    after a lock removal, and while the check is false? **Decided (the owner
    decided on 2026-12-29):** no, it is dropped, and U3b does not wait for it.
    We assume the worst: a record stored with the cloud flag may be uploaded
    without end-to-end encryption after the screen lock is removed, or while
    the check is false, until Graffito runs again. No background job (question
    2 stays). The app says it in plain words where the backup is turned on.
    One full cloud backup and restore test with the finished feature comes
    before the switch-on.

## 10. Work split

| Unit | What | Who implements, who reviews |
| --- | --- | --- |
| U0 | The spike in section 7: isolated entry names, test vectors only, dev package locally and an internal-track build for restores, cleans up by name. Results recorded here as MEASURED. **Over** (question 22); it gates nothing any more. | `key-crypto-implementer` (device legs by the maintainer); `key-crypto-reviewer` |
| U1 | `graffito-platform`: Block Store backend behind the `block-store` feature, the one-entry record format, backup id, the one-store write and clear with read-back, the held-Task rule, `peek`, stamps, the backup fields (nine, with `key_backup_cleared_here`, `key_backup_suspended_off` and `key_backup_ask`), the alias-first checked `delete_secret` with a missing alias counted as success (rounds 10 and 11), `presence_gate` and `cloud_backup_read_verified`, the `ack_replace` refusal, golden vectors, the in-memory backend, the `mem_keychain_env` extension, the "lands later" mode and the three round-7 modes of the in-memory backend, the foreign token, exact read-backs. The Kotlin `BlockStoreBridge` (bytes only; `peek` returns no material), the Gradle property, the `nativeInit` registration. | **Key and crypto unit**: `key-crypto-implementer`, reviewed by `key-crypto-reviewer` |
| U2 | Contract PR: the fields, actions, copy constants and fixtures of section 5; bindings; one `native-ui-contracts.d/` file. | Usual implementer; code review |
| U3a | Shell read path: the presence gate on the tap worker, the queued verified read, persisting off the returned source, the pre-store-save, store, bind order and the restore screen's network and account (D7 revised; it reads `app-core` identity parsing, a key path, so U3a stays a key and crypto unit) and the bind check at every unlock, the cached stamps at the boot-stamp site (both platforms) and in `activate_restored` (Block Store kind; Apple keeps its direct `is_synced` read there), the restore's bind, setting and dropping `key_backup_ask` in the binds, the "copy from before" state, listed ids never offered, the no-lock and damaged Welcome states, the create guard waiting for a fresh stamp. | **Key and crypto unit** |
| U3b | Shell write, clear and pause policy: the backup queue and generation counter, one-store writes and clears, the reconcile rule (usable local key, verified binding), the pause rule (never on key-lost), `ack_replace`, the post-restore check and `key_backup_written_here`, `key_backup_unsettled`, `key_backup_replacing`, `key_backup_suspended_off`, `key_backup_cleared_here` and the "removed" copy and the "different key" state, the usable-key decrypt check, the key-lost rules (C2), the memory-after-save rule, the reset order and `key_backup_removed`, the replace confirm saving intent on first, the removing and removed states, persisted intent (missing means no choice; an on by hand while unavailable is kept; a failed write records missing), `touched` on the pre-save pages only, `KeepCloudBackupOff`, the one question (when it shows, its answers). | **Key and crypto unit** |
| U4 | Android Compose: the switch on both pages and in Settings (`SwitchRow` with `enabled`, dimming the headline and switch only, the warning icon while removing), the InfoHint text, the two TextButtons under the row, Welcome's note and its no-lock and damaged states, the replace dialog, the one question's dialog, the snackbars, resume dispatch, the largest-font light and dark check and the no-layout-shift check, **and the DESIGN.md edits** (Words row, lines 17, 80, 86). | `design-implementer`; `design-reviewer` on a native-verify run |
| U5 | Key-lost recovery from backup (verify, delete the alias and check the result, then store and bind). **Not built**: the owner decided on 2026-12-20 (question 7) not to build it now. | **Key and crypto unit** |
| U6 | Docs: privacy and support pages, the THIRD-PARTY entry, the contracts doc note on the reused names, and the `allowBackup` comments in both manifests (rewrite the play one's "no cloud backup of any kind" paragraph; add the same comment to the native one, which has none) (question 13 confirmed 2026-12-20). | Usual implementer |
| U7 | Device checks D1 to D6 on the internal track. | Maintainer |

Order:

1. U1 and U2 first.
2. U3a needs U1 and U2.
3. U3b needs U3a and no measurement (question 22).
4. The format freezes at the switch-on, not when U1 merges.
5. U4 needs U2, and U3 for the real-mode walk-through.
6. U7 gates the feature flag: D1 with the finished feature, the one full backup
   and restore test.

The neutral rename of the iCloud-named action and fields waits for a gap
between waves, with a `CONTRACT_VERSION` bump.

## Open findings

Deferred under the stop rule (`docs/REVIEW.md` section 2). The PR that
builds each unit goes through this list item by item, fixes each one or
says why it stays, and removes the closed ones. The key and encryption
reviewer sees these again with those diffs.

- **O1 (U1):** a `getKey` null must not skip `deleteEntry`; the delete is
  always called, and its result decides.
- **O3 (U1/U3b):** a crash between the alias delete and the blob delete
  leaves a blob with no alias. Test create and import from that state, and
  update `modals.rs` (about line 264) to match.
- **O6 (U1):** one shared vector file feeds both the Kotlin `peek` and the
  Rust reader. No `Network::from_str_opt` in record parsing (it accepts
  "testnet"; the restore's Confirm takes only the names it offers). Pin the oversize number in a vector.
- **O9 (U1):** the silent C1 load zeroizes both the Rust `Vec` and the Java
  `byte[]`; add the pause-rule trigger to its call sites, and do not log the
  length on every probe.
- **O11 (U3b, written down and tested):** the user turned X's backup off, the
  clear has not run yet, and X is replaced by Y. The clear of X needs X's
  saved key (C1), which is gone, so it is dropped. X's record stays; Settings
  shows "holds a different key" and "Remove it". Nothing writes over it without
  a yes.
- **The store's listener (U1):** the bridge uses a completion listener, not a
  success listener, so a store that fails or is cancelled also zeroes its array
  and releases the hold.
- **The discarded read (U1):** never a second one while an earlier one is still
  pending, or each probe adds a waiting Task that carries the key.
- **Zeroing in the Kotlin bridge (U1)** needs an instrumentation test against
  the real Play services: the in-memory backend cannot show when the array is
  read.
- **`getBytes()` returning the same array (U1)** is known from emulators only.
  Zero the array that was parsed, and do not rely on it reaching the object's
  own copy on a phone.
- **Shown off, untouched, then `Available` at the save (U3b, stays):** the
  intent is missing and nobody is asked later. Settings offers the switch. The
  one question stays for a save under `NotReady`, the case it was made for.
- **What "Use a different key…" says of the backup:** the shell's part is built
  (2026-12-29): `UiView::cloud_backup_copy_may_be_there` is false only without
  Google's backup, with no wallet open, for a lost key, and once a read showed
  no entry, a tombstone or another key's record, with no marker about this key
  and no copy of it removed here (`key_backup_cleared_here`: the one online
  stays until the phone's next backup); unknown is true. The Android dialog
  decides by this field and no more by the switch, and its text promises no
  removal: a record this build cannot read, and the copy of a saved key that
  does not open, stay.
- **O12 (U1/U3b; the tests of U3a are fixed):** some section 7 tests cannot fail as written; fix each
  so that reverting its rule turns it red. Drop the `KEY_NOT_FOUND`
  `deleteEntry` test unless a phone shows that error: on both emulators
  `deleteEntry` returned normally for a missing alias.

## Review findings and where they were addressed

Design review findings are numbered DR1 to DR12 (round 1), DR13 to DR26
(round 2) and DR27 to DR32 (round 3) in the order they were given. B1 to B5
and F1 to F7 are the key review of round 1; N1 to N8 plus its notes are
round 2; R1 to R4 are round 3. Round 4 was a code review (CR1 to CR8) and a
key re-review (X1 to X4, then "N1 (round 4)" to "N4 (round 4)"). Round 5 is a code review
of the round-4 text, numbered CR9 to CR18 (four important findings, then six
nits). Round 6 is a key review of round 5 (K1, K2, then "F1 (round 6)" to
"F6 (round 6)" and "N1 (round 6)" to "N5 (round 6)"), plus S1, the
simplification it prompted, and D1 to D3, the owner's decisions of
2026-12-20. Round 7 is a key review of the one-entry design (C1 to C8 plus
notes); D4 and D5 are the owner's later decisions. Round 8 is a key review
of those decisions, numbered "R1 (round 8)" to "R5 (round 8)" (distinct
from round 3's R1 to R4) plus a cleanups row. Round 9 is a key review of
round 8, numbered "F1 (round 9)" to "F3 (round 9)" (distinct from round
6's F1 to F6) plus a notes row; it opened question 19, which the owner
decided the same day (D6). Round 10 is the key review of round 9 (three
fixes to the new field) and a code review (five important findings and six
nits), recorded as "KR1 (round 10)" to "KR3 (round 10)" and "CR19" to
"CR29". Round 11, the last plan round, is a code review of round 10 (six
important findings and two nits), recorded as "CR30" to "CR37"; what it
could not settle is listed under "Open at merge". A short round 12 fixed
two more findings and two nits, recorded as "CR38" to "CR41". Round 13
fixed six more, recorded as "CR42" to "CR47". Round 14 records two owner
decisions: D7 (revised; the record holds only the material, and a restore
screen asks for the network and account) and D8 (KR1 approved). Where a later round changed an earlier fix, the earlier row says
so; rows marked "superseded by S1" described the two-entry layout that
round 6 removed.

| Finding | Where | Note |
| --- | --- | --- |
| B1 | §3 pause rule, §4 offering it | Clears only on a definitive result (`NoScreenLock`) with a local key; never with no local key and a live state. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record |
| B2 | §4 the tap, §4 key-lost state, §5 platform layer | Explicit source-reporting read (now `presence_gate` plus `cloud_backup_read_verified`, after N4); persist from the returned source; id check; U5 deletes the alias before storing |
| B3 | §2 writing/clearing, §7 order tests | Key first on clear; three-phase write; pending handling; test direction fixed. A clear's first phase is now `clearing`, not `pending` (CR10). Superseded by S1 (round 6): one entry, no phases |
| B4 | §3 serialized backup worker | One FIFO queue, generation counter, in-job re-checks |
| B5 | §3 window, §7 U0 legs 3-5, §9 Q2 | Ordered lock-removal leg, uninstalled-app and lock-change legs; background check as an option Round 8: the background check was decided not built (question 2). |
| F1 | §3 never on the shell thread | Named sites; `BackupStamp` signatures; first refresh after `BOOT_DEFERRED_DELAY`. Apple's `activate_restored` keeps its direct `is_synced` read (CR12) |
| F2 | §2 backup id, §7 golden vectors | Material-only SHA-256 with a domain tag; `index_fp8` rejected with the reason |
| F3 | §4 offering it, §6 Welcome | No-lock Welcome state; Continue disabled with reason; backup untouched |
| F4 | §2 threat model, §6 copy and notes, §7 D1 and U0 leg 7 | Copy limited to sources; D1 records the old-lock ask with a wrong-lock control; uninstall note |
| F5 | §4 the tap step 6, §7 U0 leg 6 | Fresh check after restore (queued once the intent is saved on, CR9); the restored flag stays UNVERIFIED |
| F6 | §7 U0 isolation and packages, §9 Q12 | Own entry names, test vectors, delete by name, packages named |
| F7 | §5 platform layer, §7, §8 rollout | Compile-time `block-store` feature; zero calls when off |
| Notes: `isDeviceSecure` | §3 availability | Independent condition for `Available` |
| Notes: two iCloud differences | §2 threat model | The one-boolean gate; uninstall survival (new on Android) |
| Notes: bytes only, zeroize, status-code errors | §5 secret handling | As stated |
| Notes: Q6 before freeze | §2, §9 Q6 | Marked. Decided by the owner on 2026-12-20 (D4): no network or account index |
| Notes: capability, not `cfg` | §3 | `cloud_backup_kind()` |
| Notes: gate rule | §8 | Four unknowns listed Round 10: seven unknowns, now one per bullet (the all-or-nothing and late-landing unknowns were split). |
| Notes: split U3 | §10 | U3a read path, U3b policy |
| DR1 noun | §6 | "Google backup" in all copy; DESIGN.md Words row proposed |
| DR2 label and placement | §6 | Label kept, unsourced claim dropped, wraps, `SwitchRow`, placements |
| DR3 on note (blocker) | §6 copy | Replaced as given; Settings addition, plus the uninstall sentence from F4 (now "the copy in this phone's Google backup", CR11) |
| DR4 off note | §6 copy and notes | Given text kept where nothing was ever backed up. A second Settings variant after a turn-off, because F4 says "stays only on this phone" is not yet true then; for design re-review |
| DR5 unavailable states | §6 copy, §3 elsewhere | Texts as given; resume enables and turns on unless touched |
| DR6 paused (blocker) | §6, §5 fields, §3 pause rule | Off and disabled; row text; Set screen lock in Settings only; one-time snackbar; "paused" never shown; intent cancelled by "Keep Google backup off" (proposal) |
| DR7 Welcome (blocker) | §4, §6 Welcome, §5 fields | Note replaces the line in place; damaged text; Continue demoted |
| DR8 create/import with only a backup (blocker) | §6, §3 new key, §9 Q11 | Warning as given, since revised for removal scope (CR11, for design re-review); the switch-off case clears the old backup, put to the owner |
| DR9 replace dialog | §6 | As given, then the body revised for removal scope (CR11, for design re-review) |
| DR10 use a different key | §6 | As given |
| DR11 Settings row placement, success and failure | §6 | After "Recovery phrase"; no success snackbar; failure text, switch back to off |
| DR12 DESIGN.md in U4 | §6, §10 U4 | Moved from U6 to U4; lines 17, 80, 86; line 86's exception covers both platforms |
| DR13 removal copy for "not available" (blocker) | §6 copy, §5 fields and fixtures, §3 pause rule | `cloud_backup_off_reason` renamed `cloud_backup_removing`, set only for the lock case, which `cloud_backup_can_set_lock` shares; "not available" became "not ready yet", which removes nothing (question 20) |
| DR14 DR4 reworded | §6 copy | "Your key's copy leaves Google backup the next time this phone backs up. …", now "leaves this phone's Google backup" (CR11) |
| DR15 DR6 accepted, after-tap state | §6 disabled while intent on, §6 the switch | Plain text after the tap, "Keep…" disappears, "Set screen lock" stays, no snackbar; both TextButtons under the row, outside its click area, 48 dp or more, "Set screen lock" first |
| DR16 F3 without duplication | §6 Welcome, §4 offering it, §5 fields | Note unchanged; reason beside the disabled Continue; "Set screen lock" TextButton (shown when `saved_key_blocked_reason` is non-empty, after DR32) |
| DR17 `SwitchRow` `enabled` | §6 the switch | To selectable and `Switch`; dims headline and switch only; reason at full `onSurfaceVariant`, 4.5:1 or better; warning icon while removing; largest font, light and dark |
| DR18 Settings on note and InfoHint | §6 copy, §5 `cloud_backup_info` | Supporting text shortened; the rest behind the existing InfoHint; first-run pages keep the two sentences. The detail's uninstall sentence is limited to this phone's backup (CR11) |
| DR19 never-backed-up off in Settings | §6 copy, §5 fixtures | Row covers Settings; fixtures `settings-google-off`, `settings-google-off-after-on` |
| DR20 "Use a different key…" | §6 other dialogs | "removes the key from this phone now, and from Google backup the next time this phone backs up", now "from this phone's Google backup the next time it backs up" (CR11) |
| DR21 Welcome damaged | §6 Welcome, §5 `saved_key_damaged` | Continue hidden; "I already have a key" main; "Create a new key" secondary |
| DR22 resume rule scope | §3 the intent is the only trigger | First-run pages only; Settings follows the persisted intent (also N1) |
| DR23 not-yet-checked state | §3 never on the shell thread, §6 copy, §5 fixtures | "Checking Google backup…" while `fresh: false`; "Couldn't check" only after a failed probe; fixture `backup-words-google-checking` |
| DR24 Words row | §6 the noun | Headers "Use / Never use / Why"; the "your backup" exception |
| DR25 fixtures | §5 fixtures | `welcome-saved-key-backup-no-lock` with the button; `settings-google-kept-off-no-lock` |
| DR26 layout shift on first probe | §6 the switch, §10 U4 | Real-run check listed |
| N1 upload without choice (blocker) | §3 the intent is the only trigger, §7 intent tests | Only a persisted on-intent writes; saved while unavailable means off; missing means off; `touched` on pre-save pages only; Settings follows intent (reconciled with DR22) |
| N2 cut-off clear shows on (blocker) | §2 clearing, §7 order tests | Clear is state pending, key tombstone, state tombstone (its first phase is now `clearing`, CR10); switch reads on only for `live`; tests inject a failure after every phase. Superseded by S1 (round 6): one entry, no phases |
| N3 where the id lives (blocker) | §2 where the local key's id lives, §3 pause rule condition 3 | Persisted `key_backup_id` in `config.json` at save, never logged; upgrade computes at next unlock; U1 format decision. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record |
| N4a tap read and the queue (blocker) | §4 the tap, §3 serialized worker, §5 platform layer | Presence on the tap worker; one queued job, one `retrieveBytes`, id verified in the platform layer, material only on a match. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record |
| N4b other ids and the create guard (blocker) | §3 serialized worker, §3 new key, §4 conflicts, §7 | `ack_replace` required to touch another id; create guard pending until the stamp is fresh |
| N5 different-key backup trade-off | §3 pause rule, §9 Q5 and Q11, §6 other dialogs | Trade-off in both questions; lockless create warning adds "Or set a screen lock to open the saved key instead." (proposal) (wording superseded by DR31) |
| N6 Apple launch path | §3 never on the shell thread, §7 launch path | `backup_stamp_cached` does no I/O on either platform; Apple's refresh stays on a worker. `activate_restored` on Apple keeps its direct read instead of the cached stamp (CR12) |
| N7 reconcile rule | §3 the reconcile rule, §6 disabled while intent on, §5 fields | Desired-state table; failed write after phase 2 clears in the same job; `KeepCloudBackupOff` bumps the generation and queues a clear; "Keep…" offered for every disabled-with-intent-on reason (`cloud_backup_can_keep_off`). Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record Round 11 (CR33): a failed write clears nothing it did not write. |
| N8 U0 on the production package | §7 U0 isolation and legs, §9 Q12 | Test accounts on phones with no real key; reinstall to delete after the uninstall leg; leg 9 (lockless middle phone) |
| N on the id: never logged | §2, §7 log rule | Named in the log rule |
| N on the id: string hashing | §2 backup id, §7 golden vectors | Fails safe, stated; no normalization proposed, settled in U1 before the freeze Round 13 (CR44): mnemonics are now normalized (lowercase, single spaces) before storing and hashing; other kinds are not. |
| N pending with no local key | §2 reading the state, §4 detecting and the tap | Offered at the tap with the id check; never cleared. `pending` now means a write only; a cut-off clear is `clearing` and is never offered (CR10). Superseded by S1 (round 6): one entry, no phases |
| N U5 `deleteEntry` result | §4 key-lost state | Checked; a failure stops U5 |
| N class absent | §5 rollout switch, §7 | `NoPlayServices`, with a test |
| N feature turned off after shipping | §8 risks | Needs a clear-only build before any rollback |
| R1 atomic config saves | §2 where the id lives, §3 saving the intent, §7 | `write_atomic` with the result checked; failed "off" doesn't claim off; a test for each direction |
| R2 `key_backup_id` only for Block Store | §2 where the id lives, §7 | Written only when `cloud_backup_kind()` is `BlockStore`; Apple-kind test |
| R3 persisted pending clear | §3 a pending acknowledged clear, §2, §7 | `key_backup_pending_clear` saved atomically; honoured with or without a local key until tombstoned; reset records it before removing the id. Superseded by S1 (round 6): one entry, no phases |
| R4 one switch rule | §3 the intent is the only trigger, §7 | On = intent on AND live for this id; failed or refused write sets intent off; refusal opens the replace confirm; no `storeBytes` when entries match. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record |
| R note: pending from a phone that died mid-replace | §2 reading the state | Reads "damaged"; accepted, one line added. Superseded by S1 (round 6): one entry, no phases |
| DR27 intent on, Play services missing | §6 copy, §5 fixtures | New Settings text; fixture `settings-google-on-no-play-services` |
| DR28 no buttons while checking | §5 `cloud_backup_can_keep_off`, §7 | Excluded while `fresh` is false |
| DR29 first-run wording | §6 copy | First-run check-failed and no-lock texts; "checks again when you reopen it" in Settings only |
| DR30 InfoHint layout | §5 `cloud_backup_info` | No `supportingContent` when info is non-empty; `InfoHint(text, title, detail)` directly under the row |
| DR31 lockless create line | §6 other dialogs, §5 fixtures | First paragraph, 12 dp, two buttons; fixture `modal-replace-saved-key-backup-no-lock`, no scroll at the largest font |
| DR32 design notes | §6 copy, §5 OnboardingView | Upgrader snackbar marked as an option; the "not available" removal snackbar is gone (question 20); `saved_key_needs_lock` dropped in favour of `saved_key_blocked_reason` |
| CR1 restore cleared by the first probe | §4 the tap, steps 5 to 7 | Holds. Intent is persisted on with `write_atomic` before any post-restore probe is queued; test restores with no `config.json`. Superseded in part by CR9: the id and intent are now written in the restore's own activate save, and a missing intent never clears. See K2 (round 6) for the binding order Round 10: a restore binds on only when `Available`, else missing; D6's off is the exception. |
| CR2 `save_config` erases the fields | §2 where the id lives | Holds. Fields go into `config_payload()`; `save_config` uses `write_atomic` and returns its result; round-trip test across an unrelated save |
| CR3 a pending clear stuck forever | §3 a pending acknowledged clear | Holds. Done is decided from the state entry alone (as X1 revised it): done when the state is missing, a tombstone, or `live` for another id. No probe reads the key entry (corrected by CR17). Superseded by S1 (round 6): one entry, no phases |
| CR4 failed write vs pause | §3 Writes, §3 one rule for the Settings switch | Holds. A failed in-job E2EE or lock check is a pause (intent kept); only a `storeBytes` error sets intent off Round 11 (CR33): a failed write sets off only for a first write with no prior record; otherwise missing. |
| CR5 two prompts per tap | §4 the tap, step 2 | Holds. The local branch calls `load_secret_protected` after `presence_gate`; one-prompt test |
| CR6 guard drops on a failed probe; no timeout | §3 the create guard, §5 Kotlin class | Holds. Guard pending while the state is unknown (`fresh: false`, `Unknown`, or `NoPlayServices` with no local key); 10 s per `Task`, proposed; a timeout gives `Unknown` |
| CR7 watch-only id is linkable | §2 backup id, §9 Q8 | Holds. The claim is limited to spending keys; the watch-only choice is tied to question 8 |
| CR8 two secret types; package-prefix wording | §4 signature note, §5 secret handling, §2 entry names | Holds. `Zeroizing<Vec<u8>>` at the JNI edge, then a checked UTF-8 conversion to `Zeroizing<String>`; names described as `graffito.`-prefixed and scoped by Block Store to the package |
| X1 pending-clear done-rule read the key entry | §3 a pending acknowledged clear | Holds. Decided from the state entry alone: done on a tombstone or `live` for another id; `pending` for another id is "not yet", settled first. Write and clear orders make the state sufficient. A missing state entry now also counts as done, and `clearing` for the target id as not yet (CR10, CR14). Superseded by S1 (round 6): one entry, no phases |
| X2 pending clear fights a turn-on | §3 a pending acknowledged clear | Holds. Queueing a write removes the record for that id first, atomically; plain switch-off records nothing. Superseded by S1 (round 6): one entry, no phases |
| X3 two-step read on Apple | §4 the tap, step 2 | Holds. Block Store kind only; Apple keeps `load_secret_gated`; the one-prompt test covers both kinds |
| X4 ack from an unknown state | §3 serialized worker | Holds. `ack_replace` only names an id read from a state entry; no ack from an unknown state. The no-Play-services guard is marked for design review. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record |
| N1 (round 4) one atomic write | §4 the tap, step 5 | `key_backup_id` and intent on saved together; moved into the restore's activate save by CR9. See K2 (round 6) for the binding order |
| N2 (round 4) timeouts | §5 Kotlin class | A timed-out `storeBytes` leaves what landed for the reconcile, intent kept; an in-job `Unknown` means no write, retry. Made consistent with §3 by CR13. Superseded by S1 (round 6): one entry, no phases |
| N3 (round 4) watch-only id claim | §2 backup id, §9 Q8 | Claim dropped for watch-only; not excluded on this ground |
| N4 (round 4) `from_utf8` error bytes | §4 signature note, §5 secret handling | Bytes recovered from the error and zeroized, with a test |
| CR9 restore save split from activate; a missing intent cleared the restored backup | §2 where the id lives, §3 the reconcile rule and pause rule, §3 the intent, §4 the tap step 5, §5 `cloud_backup_can_keep_off`, §6 copy, §7 restore and intent tests, §9 Q15 | The restore's activate writes `key_backup_id` and intent on in one save; no later save writes either. The intent is three-valued (`Option<bool>`, omitted when missing, so no unrelated save can turn it into `false`) and **missing never clears** (new reconcile row "yes / missing: untouched"; pause rule condition 4 needs intent on). "Just restored" is recorded in memory in the backup queue's record until a save lands; on disk it is "no intent, state `live` or `pending` for this id", which every probe and the upgrader's next-unlock path leave alone. Tests for the three cut points with zero `storeBytes` calls. Settings shows a "copy from before" note with "Keep Google backup off"; automatic adoption is put to the owner. Revised by K2 (round 6): the save is the bind of an unbind-store-bind order, and every unlock re-verifies the binding. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record Round 10: the restore's intent is on when `Available`, else missing. |
| CR10 a cut-off clear read as a write in progress and was restored | §2 the entries, clearing, reading the state, frozen format, §3 stamp enum, worker, reconcile, pause rule, pending clear, §4 detecting and tap step 3, §7 order tests and negative controls, §9 Q14 | A clear's first phase is `phase=clearing`, distinct from a write's `pending`. `clearing` is never offered at restore; `cloud_backup_read_verified` refuses it by itself. With a local key the next probe finishes the clear or writes over it; with no local key it finishes the clear (put to the owner). A write for another id may overwrite a `clearing` state without acknowledgement. New order tests and a negative control. Superseded by S1 (round 6): one entry, no phases |
| CR11 removal wording promised more than this phone's backup | §6 copy, notes, other dialogs, §3 new key, §7 U0 leg 10 and D5 | Every removal string now names "this phone's Google backup" (InfoHint detail, off after on, both removing rows, the guard warning, the replace dialog, "Use a different key…"); "for good" dropped. A note explains why. U0 leg 10 measures removal across backup sets; the wording stays limited whatever it finds |
| CR12 cached stamp in `activate_restored` regressed Apple | §3 never on the shell thread, §4 the tap step 7, §7 launch path and restore tests | Apple keeps its direct `is_synced` read there, publishes it into the cached stamp, and a boot stamp queued earlier never overwrites it. Planned test: a restored local-only key on an iCloud-signed-in device never shows on, with the boot stamp landing before or after. Wording about the state entry or its phases superseded by S1 (round 6); the rule holds for the one record |
| CR13 phase-3 timeout: clear in the job, or leave for the reconcile | §3 the reconcile rule and Writes, §5 Kotlin class, §7 order tests | Chosen: an error is a failure (clear in the same job, intent off); a timeout at any phase of a write or clear stops the job with what landed, keeps the intent, and the next probe settles it. Order tests cover a timeout at each phase, both outcomes of phase 3. Superseded by S1 (round 6): one entry, no phases |
| CR14 tombstone writes for users who never opted in | §2 a missing state entry, §3 the reconcile rule, §3 the intent, §7 intent tests | A missing state entry already counts as cleared (a key entry is never written without a state entry first). Counted test: an upgrader, with intent missing and with intent off, makes zero `storeBytes` calls. Still holds under S1: a missing entry counts as cleared |
| CR15 a second replace ask after "Use a different key…" | §3 one serialized backup worker, §3 a pending acknowledged clear, §4 tap step 3, §7 "Use a different key…" tests | The write job settles a recorded pending clear for X first, then writes; no replace confirm. The record is not turned into an `ack_replace`. A settle that times out or errors stops the job, keeps the intent, and retries. Also closed: an id named by a pending clear is never offered at Welcome and never read, so a restore cannot bring it back. Superseded by S1 (round 6): one entry, no phases |
| CR16 the plan reverses a recorded decision | Where things stand, §9 Q13, §10 U6 and order | Named as a reversal of the owner's recorded 2026-09-11 decision in the play manifest; nothing is built until the owner confirms. U6 rewrites the play manifest comment and adds one to the native manifest. The owner confirmed the reversal on 2026-12-20 (D2); the gate is removed |
| CR17 CR3's note read the key entry | This table, CR3 row | Fixed to match §3 and X1: decided from the state entry alone |
| CR18 status line counted three rounds | Status line, this table's header | Five rounds, with the round numbering stated |
| S1 simplification (round 6) | §2 one entry, why one entry, what it costs, §3, §4, §5 platform layer, §7, §9 Q16 | **Adopted.** One Block Store entry, `graffito.identity`, holding either a key record (`graffito-backup-v1`, id line, material) or an id-free tombstone; every write and clear is one `storeBytes` with one flag, followed by a read-back. Removed: the state entry, the `pending` and `clearing` phases, the three-phase orders and their order tests, mixed per-entry flags, the settle-first rule and the phase-based done-rule. The documented API allows it (`setKey`, same-key overwrite [R], one flag per store [S]). Cost recorded: probes read the secret into the app process; `peek` parses in Kotlin and passes no material to Rust; question 16. A record with another prefix (a later format) is foreign: never offered, never overwritten without an acknowledgement. Only stores are held; a held store that never resolves leaves `Unknown` for the rest of the process |
| K1 late landing (blocker) | §3 one serialized backup worker and reconcile, §2 `key_backup_removed`, §5 Kotlin class, §7 late-landing tests, §7 U0 leg 12, §8 risks | Within a process: a timed-out Task is held, no other call starts until it resolves, the stamp is `Unknown` meanwhile, and the stamp comes from a read-back. Across a restart: one entry means every probe reads the real record, so a late landing is repaired by the next probe; removed ids stay listed so a removed key's late record is re-tombstoned even with no local key. The in-memory backend gets a "lands later" mode; U0 leg 12 measured resolution and ordering (section 1) |
| K2 intent not bound to the key (blocker) | §2 binding, §3 reconcile and intent, §4 step 5, §7 binding tests | The intent is bound to `key_backup_id` and written only with it. Saves go unbind, Keystore change, bind, so disk is either right or unbound; reset unbinds in the save that lists the removed id, before deleting. Every unlock recomputes the id and, on a mismatch or no id, binds the computed id with the intent missing, before any write. Before an unlock an explicit off, listed ids and the pause rule drive clears; the explicit off and the pause rule run the silent C1 decrypt first (round 10). Tests for each crash point named in the review; a failed unbind save aborts the Keystore change Round 10 (KR2): the unlock bind is off with `Clear` when `key_backup_suspended_off` names the id. Round 11 (CR31): create, import and restore no longer unbind before the store; a stale binding after a crash is harmless because writes need a verified binding and clears run the C1 load first. |
| F1 (round 6) key-lost counted as a local key | §3 reconcile inputs and pause rule, §4 key-lost state, §7 pause tests, §7 U0 leg 14, §9 Q17 | "Usable local key" means the blob is present and its Keystore alias returns a key, checked inside the job at clear time (no material, no prompt); key-lost counts as none, so the pause rule never clears on a key-lost phone (counted test). The key is not auth-bound (android.rs module comment), so a lock removal does not make it unusable; the pause rule uses the disk binding and needs no unlock in this process. U0 leg 14 confirms on a device; lockless plus key-lost is question 17 |
| F2 (round 6) one pending-clear id | §2 backup fields, §3 acknowledged removals, §7 R3 test | `key_backup_removed` is a list; ids are added, never overwritten, and stay listed after their clear lands. Two resets keep both |
| F3 (round 6) post-restore rewrite not durable | §2 `key_backup_written_here`, §3 writes and reconcile, §4 step 6, §7 restore tests | The desired state on a write is "a key record stored by this install"; `key_backup_written_here` is saved only after a read-back, so the reconcile retries the rewrite across restarts |
| F4 (round 6) removal claimed early; reinstall re-offers; off states indistinct | §6 copy and notes, §6 other dialogs and Welcome, §5 fixtures, §7 removal-string tests, §8 risks | "Removing…" until the tombstone is read back, then "was removed"; "never backed up" vs "removed" chosen from the record and `key_backup_written_here`; reset dialog and Welcome ask to keep Graffito installed; the reinstall re-offer is named as a risk that the app cannot close |
| F5 (round 6) replace confirm saved no intent | §3 saving the intent, §4 conflicts, §7 replace-confirm test | `ConfirmReplaceCloudBackup` binds intent on in one save before queueing; a failed save queues nothing |
| F6 (round 6) reset ordering and the id's source | §3 "Use a different key…", §7 reset-order test | Id computed from the loaded material; one save lists it and unbinds; then the Keystore delete; a failed save stops the reset. A crash in between: the list wins for the backup, the local key is kept and binds with the intent missing. A key-lost reset with no id lists nothing |
| N1 (round 6) mixed per-entry flags | §2 why one entry, §7 U0 leg 11 | Moot under S1 (one entry, one flag). U0 leg 11 measured that one store is all-or-nothing; the flag on an overwrite is reset 1 |
| N2 (round 6) Q14 wording | §9 Q14 | Reworded to cover switch-off, acknowledged removal, the pause rule and a failed write; marked moot in its original form under S1, with how the decision is carried out |
| N3 (round 6) clearing without material | §3 reconcile and pause rule | Moot as a `clearing` question under S1. Only listed-id clears need no material; the explicit-off clear and the pause rule's clear both load the material silently for C1's check (round 7, round 10) before any unlock; a write waits for the material |
| N4 (round 6) name the cost | §9 Q15, §9 Q16 | Q15's cost named in its decision (no pause clear while the intent is missing; Settings shows off while a copy exists). Q16 names the one-entry cost |
| N5 (round 6) counted probes without an id | §7 shell tests | Every counted zero-call test first asserts that `key_backup_id` is bound |
| D1 owner decisions, questions 1 to 12 | §9 | Accepted as recommended where the plan stated a proposal (2 in part, 3, 4, 5, 9, 11, 12). 1, 6, 7, 8, 10 and the background-check part of 2 had none and stay open; 6 still blocks the format freeze. Each open question states the default the plan carries (allowBackup stays false; no background job; network not stored; U5 not built; watch-only backed up; the dependency used). The open ones were decided later the same day (D4) |
| D2 owner decision, question 13 | Where things stand, §8 rollout, §9 Q13, §10 U6 and order | Reversal confirmed; U0 unblocked once this plan merges; the question-13 gate removed |
| D3 owner decisions, questions 14 and 15 | §9 Q14, Q15 | 14: finish cut-off clears, carried out under S1 as its row says. 15: leave the backup to the user, with the stated cost |
| C1 (round 7) usable local key too weak | §3 reconcile inputs, pause rule condition 2, §7 round 7 tests | The pause job decrypts the blob silently, computes the id and requires it to equal the record's id and the disk binding; any failure (`AliasMissing`, `Invalidated`, damaged blob, bad tag, throwing `getKey`, mismatch) leaves the record. Covers stale disk bindings (a feature-off build; a skipped save). Tests for each variant and both stale sequences |
| C2 (round 7) key-lost with a backup present | §3 reset order and new key, §3 reconcile (off suspended), §4 key-lost state, §7, §9 Q7 and Q18 | While key-lost (flag or C1 failure), reset, create and import list nothing and yield no ack; `CreateReplaceAck::KeyLost` yields none; another id's record goes through the normal replace confirm. The reset dialog's backup sentence needs a key record for this id or an unknown state. Mid-session entry points named (ui.rs about line 140, settings.rs about line 1621); setting the flag bumps the generation |
| C3 (round 7) a replaced backup stays live with nothing shown | §2 `key_backup_replacing`, §3 new key and durable state, §5 fields, actions and fixtures, §6 copy, §7 | The acknowledged old id or token is carried in the unbind save and consumed in the bind save (into `ack_replace` or the list) or at the next unlock (into the list). New Settings state "holds a different key" with "Remove it" and its confirm. Tests for the crash between store and bind and for the guard under `Unknown` Round 8 (R2): every unbind save overwrites the field, a failed store clears it, an equal id is dropped, and the switch-on bind also lists it. |
| C4 (round 7) removal finished not durable | §2 `key_backup_unsettled`, §3 durable state, §6 copy, §5 fixtures, §7 | One durable marker, set before any store is dispatched and in the reset save, cleared only after an exact read-back in a process with no unresolved store. While set: no "removed" or "never backed up"; "removing" (or "saving") on Welcome and Settings, also under `Unknown`; every probe reads the entry Round 8 (R1): the marker carries its id, is set before every store, clears only when no rule would store, and is dropped by an unbind of an unlisted id. |
| C5 (round 7) foreign records | §2 prefix test, foreign token, frozen format, §3 worker and switch rule, §7 | Foreign token = SHA-256 with its own domain tag over the whole record, computed in `peek`, used for acks and the list. Exact first-line prefix test including the newline; short and empty records are foreign. Only a user-initiated write opens the confirm. New frozen invariant: any format change must change the prefix line. Tests assert the kind and zero `storeBytes` |
| C6 (round 7) read-back | §3 writes, §2 reading the entry, §7 | Write read-backs compare full record bytes; the tombstone needs exact bytes and length. `peek` recomputes the id over the material and reports damaged on a mismatch |
| C7 (round 7) memory vs disk | §3 durable state, §7 | Every backup field commits to memory only after its save succeeds, except the pending bind of a create, import or restore. `on_set_icloud_backup` makes no Keystore call on the Block Store kind; `activate`'s mid-activation saves may carry only the pending bind; a failed reset save then an unrelated save then a probe is covered |
| C8 (round 7) Q16 with three changes | §2 "Fewer reads" and mitigation, §3 writes (cap), §7 fake modes and type check, §9 Q16 | Availability checks on every resume, entry reads only in five named cases; row-1 stores capped at three per process; `peek` a pure byte parser; moving-collector copies named; a listener zeroes late reads; three new fake modes; Rust's `peek` result a fixed-size `Copy` type; the log rule covers Kotlin `Log` calls. Q16 was then accepted by the owner on 2026-12-20 (D4) Round 8 (R1): reads also continue while unconfirmed and while an inherited marker is set. |
| Notes (round 7) | §9 Q18, §8 gate rule, §7 U0 leg 14 | The stale explicit-off case (a clear that never landed, then key loss) is question 18, suspended by default. "A tombstone with the flag false removes the cloud copy at the next sync" is its own gating unknown. U0 leg 14 records the `getKey`-null semantics. Decided by the owner as suspended (D5) Round 10: it is one of the seven in §8's gate rule. |
| D4 owner decisions on the open questions | Where things stand, §2 "Not stored" and the frozen format, §4 key-lost state, §8 rollout, §9 Q1, Q2, Q6, Q7, Q8, Q10, Q16, Q17, §10 U5 and order | The owner decided on 2026-12-20: questions 1, 2 (background part), 6, 7, 8 and 10 accepted as the plan's stated defaults (allowBackup stays false; no background job; no network or account index in the record, which unblocks U1's format freeze; U5 not built; watch-only backed up; the Play services dependency used); question 16 accepted with the key reviewer's three changes as applied; question 17: keep the copy. Question 18, raised after these answers, stays open with its recommendation |
| D5 owner decision, question 18 | Where things stand, §3 reconcile table and "what key-lost pauses", §3 pause rule condition 2, §4 key-lost state, §7 round 7 tests, §9 Q18 | The owner decided on 2026-12-20: suspend the clear (the recommendation). An explicit off whose clear had not reached Google when the phone lost its key is suspended, not cancelled, so the cloud copy stays as the way back; the key-lost screen may offer the Google restore. The clear resumes only when the key can be read again; a new key does not list the old id (R3 of round 8). Tests: a pending explicit clear then key loss lands no tombstone and shows the restore offer; the clear resumes only when the key is back. (An "honor the action" answer given earlier the same day was withdrawn before it was pushed.) Round 9 (F2, D6): an unbind carries the suspended off in `key_backup_suspended_off`, and a restore of that id binds off. |
| R1 (round 8) the unsettled marker against "Fewer reads" | §2 fields and "Fewer reads", §2 why one entry, §3 across a restart, acknowledged removals, durable state, §8 risks, §7 K1 and round 8 tests | The marker carries the id or token and is set before every store, user-started or reconcile-started (pause clear, listed-id re-tombstone, post-restore rewrite, damaged overwrite), including the intent-off save, `KeepCloudBackupOff`, "Remove it" and a bind that lists an id. Cleared only when a read shows an entry on which no rule would store. An error is followed by a read. Reads continue while the last read did not confirm; an inherited marker keeps reads at every probe until a store of the new process has resolved, and the residual risk is named. A key-lost reset that lists nothing sets no `Clear`; a suspended clear shows no "removing". Stale "every probe reads" text fixed Round 9 (F3): this belongs to the process and survives an overwrite; one read per process while suspended. |
| R2 (round 8) `key_backup_replacing` | §2 unbind wording, §3 new key, §7 | Every unbind save overwrites it with this flow's ack or nothing; a failed store clears it; equal to the bound id, it is dropped; with the switch on, the bind save also lists it. The "no-op that cannot fail" wording is gone Round 11: the pre-store save now carries it. |
| R3 (round 8) a new key on a key-lost phone | §3 what key-lost pauses, §3 new key, §3 reconcile row, §4 key-lost state, §9 Q18, §7 | The suspended id is never listed by a create or import; the old record shows as "different key" with "Remove it"; an import of the same key never lists it. D5 updated |
| R4 (round 8) the pending bind | §2 the pending bind, §3 durable state, §7 | The whole payload (id, intent, list change, `replacing` consumption, marker) enters memory and disk together, also at `activate`'s mid-activation saves Round 9 (D6): the payload also consumes `key_backup_suspended_off`. Round 10: the unlock bind consumes the field too, and its extension to import was approved on 2026-12-20 (D8). |
| R5 (round 8) a transient load failure during reset | §3 reset step 1, §7 | Changed on 2026-12-29: any load that does not open this very key leaves the record, and the reset goes on |
| Cleanups (round 8) | §2, §3 reconcile intro, pause rule, §4 step 5, §8 risks, §3 reset step 1, §4 key-lost state, §9 Q7, N3 row | Background-job text removed (question 2 decided); condition 2 loads material (with a zeroizing wrapper, since `load_secret_protected` returns a plain `String`, android.rs about line 446); "a clear never needs material" limited to explicit-off and listed-id clears; "four fields" now six; question 7's recovery path owned with a test; C6's exact compare runs in the Kotlin bridge Round 9 (F1): that recovery path is mid-session only; a key-lost boot's Welcome card names only the phrase import or another phone. Round 10 (CR19): the explicit-off clear needs material too; only listed-id clears do not. |
| F1 (round 9) the key-lost recovery path is mid-session only | §3 reset step 1, §4 key-lost card, §9 Q7 and Q18, §7 | "Use a different key…" exists only in Settings (`SettingsScreen.kt` about line 648); a key-lost boot lands on Welcome, whose card names only importing the phrase or restoring on another phone. A reset that first establishes key-lost at the confirm stops and asks again with the key-lost wording |
| F2 (round 9) an unbind ends a suspension | §3 reset step 1, §2 restore bind, §3 intent, §9 Q19, §7 | Written up: sequence A (a reset then a restore of X would undo the suspended off) became question 19, decided as D6; sequence B (a failed create of Y) loses nothing Round 11 (CR31): a failed create no longer unbinds, so sequence B keeps X bound and suspended. |
| F3 (round 9) the inherited marker's rule survives a marker overwrite | §2 "Fewer reads", §3 durable state, §7 | The rule belongs to the process that started with a marker on disk and survives any overwrite; the marker clears only by a confirming read after a store of that process has resolved, never by a timer. The A-dies, B-inherits, switch-off sequence is a test |
| Notes (round 9) | §6 copy, §3 reset step 2, §3 marker setters, §2 "Fewer reads", §2 and §3 stale lines | Settings strings key on the marker's id; step 2's key-lost exception for `Clear`; an off-row clear that starts with no marker (an import bound off over an existing record) sets the marker; one read per process while suspended; the stale "question 16" and "questions 5 and 11" lines removed |
| D6 owner decision, question 19 | Where things stand, §2 fields and restore bind, §3 reconcile table, "what key-lost pauses" and reset step 1, §4 step 5 and key-lost state, §7 round 9 tests, §9 Q18 and Q19 | The owner decided on 2026-12-20, taking the recommendation: a restore that brings back an id whose explicit off was suspended on this install binds intent off, so the pending clear lands once the local copy is safe. The reset save keeps that id in a `config.json` field, `key_backup_suspended_off`, consumed by the next bind. Test: suspended off for X, mid-session key-lost, reset, restore of X; the bind is off and the tombstone lands after the local store succeeds Round 10: the unlock bind consumes the field too, and its extension to import was approved on 2026-12-20 (D8). |
| KR1 (round 10) import of the same key while the field names it | §3 intent, §7 | Untouched switch yields to the field (off, `Clear`); a deliberate turn-on wins and drops it; the page shows off before Save is enabled. Approved by the owner on 2026-12-20 (D8) |
| KR2 (round 10) the unlock bind consumes the field | §2 fields and verified at every unlock, §4 step 5 cut points, §7 | Equal id binds off with `Clear`; other ids drop it; every unbind save that removes a binding overwrites it with the suspended id or nothing; one with nothing bound keeps it |
| KR3 (round 10) two conditions | §3 what key-lost pauses, §7 | "Suspended" at unbind is decided from disk alone (the persistent key-lost flag and the bound intent off; no Keystore load); the post-restore tombstone dispatches only after the bind save is on disk Round 11 (CR30): there is no persisted key-lost flag; the rule is disk plus the reset's C1 result. |
| CR19 (round 10) an explicit-off clear needs material | §2 before an unlock, §3 reconcile off row, K2 and N3 rows | It runs the same silent C1 decrypt as the pause rule; only listed-id clears need no material |
| CR20 (round 10) "no pause clear" before unlock | §7 binding tests, K2 row | Dropped: the pause rule may clear before an unlock after its C1 check |
| CR21 (round 10) the "removed" copy | §2 `key_backup_cleared_here`, §3 writes, §5 fixtures, §6 copy table, §10 U1 and U3b, §7 | An eighth field records the id this install stored or read back a tombstone for; "removed" keys on it; "stays only on this phone" is never shown while a cloud copy may persist |
| CR22 (round 10) restore intent | §2 restore bind, §3 intent, §4 step 5, §7 | On if `Available` at that moment; otherwise recorded **missing**, not off. This differs from the brief's "else off" and from "At save": an explicit off would tombstone the record just restored, and missing shows as off but never clears, so no clear follows a restore without a user choice. D6's off is the exception |
| CR23 (round 10) reset ignores `deleteEntry` | §3 reset step 3, §10 U1, §7 | U1 changes `delete_secret` to delete the alias first and return its error, then remove the blob; a failure stops the reset with the blob intact, so the key still unlocks and Settings stays reachable for a retry. A leftover null-key alias would fail `get_or_create_key` (android.rs about lines 148-159). The listed id is still tombstoned by the listed-id rule |
| CR24 (round 10) row-1 cap | §3 writes, §7 | Counts only mismatched read-backs and timeouts |
| CR25 (round 10) gating-unknowns count | §8 gate rule, notes rows | Seven unknowns in six bullets; the fifth bullet held two, so it is split and the count of seven stands |
| CR26 (round 10) question count | Where things stand, §9 intro | 19 questions; Q19 and D6 in the intro |
| CR27 (round 10) C7 list | §3 durable state, §7 R4 test | Includes `key_backup_suspended_off` |
| CR28 (round 10) turn-on failure copy | §6 copy table | The Text column holds only the user string; the notes moved to the State column |
| CR29 (round 10) rollback clear-only build | §8 risks, §7 | Clears only what the reconcile allows: a record bound on or off with a usable key, plus listed ids; never under a missing intent, on a key-lost phone, or another key's record |
| CR30 (round 11) no persisted key-lost flag | §3 binding inputs, reset step 1, "what key-lost pauses", §2 fields, §7 | `onboarding.key_lost` is memory-only. Chosen: the "suspended" rule reads disk (the bound intent off) plus the reset's C1 load result; no ninth field is added |
| CR31 (round 11) a failed store after the unbind | §2 binding order, §3 new key, durable state, §7 | Deferred: a pre-store save carries only `key_backup_replacing`; the binding changes only in the bind save after the store succeeds; a failed store leaves the old binding and intent. A crash between store and bind leaves a stale but harmless binding (writes need verification, clears run C1). Test added |
| CR32 (round 11) import of the same key while not `Available` | §3 "At save", §7 | An import binds missing, as a restore does, whenever a record for that id may exist (create is excluded: a new key has none); never tombstones a record the user did not turn off. KR1 extended to a disk binding of X with intent off (the key-lost boot's phrase import) |
| CR33 (round 11) a failed write queues a clear | §3 failure and writes, §9 Q14, §7 | Off only for a failed first write with no prior record; a failed rewrite of an existing same-id record records missing |
| CR34 (round 11) `delete_secret` on a missing alias | §3 reset step 3, §7, U0 leg 14 | A missing alias (`getKey` null, or `deleteEntry` with `KEY_NOT_FOUND`) counts as success; round 12: `containsAlias` false is unknown and stops the reset; U0 leg 14 records `deleteEntry`'s behaviour there |
| CR35 (round 11) restore of network-bound material | §4 step 4a, §2 "Not stored", §9 Q6, §8 gate rule, §7, Where things stand | The network is detected from the material's prefix or version byte and set before `activate` (the one exception to C7, reverted on failure); phrases and hex use the current network; a test-prefix key uses the current test network or testnet4. The account index is not detectable. Both are owner questions under "Open at merge" that gate U1's freeze Round 14 (D7 revised): silent detection replaced by a restore screen that prefills the network from the material and asks for the account. |
| CR36 (round 11) the field ordinal | §9 Q19, D6 row | "A `config.json` field" |
| CR37 (round 11) plans index | none | graffito has no plans index with a Status column; `docs/ARCHITECTURE.md` "Where to look next" lists a few plans by path without status, and was left unchanged |
| CR38 (round 12) the network after a successful store | §4 step 4a, §7 | The previous network comes back only when the Keystore store fails; after a successful store the detected network joins the pending bind (R4). Test: mainnet phone, `tprv` restore, store OK, bind save failing, the test network kept |
| CR39 (round 12) `containsAlias` false is unknown | §3 reset step 3, §7, CR34 row | Missing only from `getKey` null or `deleteEntry` with `KEY_NOT_FOUND`; a `containsAlias` false stops the reset. The round-11 test now uses those and keeps `containsAlias` false as a negative control |
| CR40 (round 12) the silent pre-unlock C1 load | §2 before an unlock, §9 Q16 | Runs only when a C1 result is needed to dispatch a clear, at most once per process for that id; named beside Q16's exposure Round 13 (CR47): the cached result only decides dispatch; the clearing job reruns C1. |
| CR41 (round 12) gate entry | `docs/gates.d/` | One entry records the plan-review lesson |
| CR42 (round 13) reset drops the account | §4 step 4a, Where things stand "Open at merge" item 1, §7 | `on_reset_identity` sets the account and notebook index to 0 before saving, so every restore lands in account 0, also on the same phone Round 14 (D7 revised): the restore screen asks for the account, so a reset no longer forces account 0. |
| CR43 (round 13) other kinds drop the fields | §2 "Only Block Store changes them", §7 R2 test | Non-Block-Store kinds carry the loaded fields through `config_payload()` unchanged and never drop them; test added |
| CR44 (round 13) phrase normalization | §2 backup id, §7 golden vectors and longest input | Mnemonics are lowercased and single-spaced before storing and hashing, settled before U1's freeze; the longest accepted input is measured after normalization Round 14 (key review): one shared normalizer (identity.rs about line 312) applied by the id function and every writer; hex lowercased too; existing blobs never rewritten; unnormalized record material reads as damaged; new golden vector. |
| CR45 (round 13) stale pre-round-11 failure text | §4 save timing, §7 intent and save tests, §10 U3b | All state the round-11 rule; import-with-existing-record failing-write test added |
| CR46 (round 13) key-lost by `Invalidated` blocks the import | §3 new key on a key-lost phone, KR1, §7 | The import or create deletes the dead alias first under the round-12 missing-alias rules; KR1's disk-binding case covers both reasons |
| CR47 (round 13) cached C1 for clears | §2 before an unlock, §9 Q16, §7 | Only the dispatch decision uses the once-per-process result; the clearing job reruns C1 |
| D7 owner decision, question 6 (revised) | Where things stand, §2 "Not stored" and frozen format, §4 step 4a, §8 gate rule and rollout, §9 Q6 and intro, §10 order, §7 | The owner decided on 2026-12-20, after briefly deciding the record would carry the network and account: the record holds **only the key material**, matching iOS, because the key is the only thing that needs backing up, and the user supplies the network and account on restore. Step 4a adds a restore screen (network prefilled from the material, else mainnet; account 0), applied through the existing network switch and account picker on Confirm; Cancel leaves everything untouched. The previous values come back on any failure before the Keystore store succeeds (key review), never after. Design review in U3a; the same screen is meant for iOS later (follow-up). Mnemonic normalization (CR44) stands |
| D8 owner decision, KR1 | Where things stand, §3 intent and new key, KR1 row | Approved on 2026-12-20: an untouched import switch yields to the suspended off; a deliberate turn-on wins |
| KR R1-R4 (round 14, key review of the header version) | §2 backup id, §4 step 4a, §7, §10 U3a, Open findings | R1: the restore screen's account accepts only 0..=2147483647. R2: the parse must succeed for the chosen network before any setting changes; the saving network switch is an open finding. R3: the shared normalizer, hex lowercased, no blob rewrite, unnormalized record material damaged, golden vector. R4: an "Open findings" section lists O1-O3, O5-O9, O11 and O12; O4 (the header rewrite) is moot with the material-only record |

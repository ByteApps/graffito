# Android: cloud backup of the key through Block Store

Status: DESIGNED, not built (2026-12-19; revised after key and design review). Goal: Android gets the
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
| Whether an entry restored onto a new phone keeps its cloud flag there, so that the new phone backs it up again without a fresh store. | UNVERIFIED (U0 leg 6) | — |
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
| `graffito.identity-state` | `graffito-state-v1\n`, then `phase=pending` or `phase=live`, then `id=<backup id>`; no secret | same as the key entry |

**The backup id** depends only on the material. It is pinned here as a
proposal for the key reviewer:

- `id` = the first 16 bytes, as lowercase hex, of
  SHA-256(`"graffito-backup-id-v1"` || 0x00 || the trimmed material's UTF-8
  bytes), the same bytes that follow the key entry's prefix.
- It does not depend on the network or the account. It is not an address or
  a BIP32 fingerprint, so it does not tie the Google Account to anything on
  the chain.
- The notebook fingerprint (`index_fp8`, `app-core/src/identity.rs`) was
  rejected for this. For keys without a master xprv it falls back to
  `realize(material, network, 0, 0)`, which depends on the network and is
  derived from an address key.
- Golden vectors pin the id for each material kind (section 7).

**The state entry** lets boot and Settings learn "a backup exists, and it
is this key" without reading the secret into the process. `retrieveBytes`
has no exists-only form.

**Writing takes three phases:**

1. state `phase=pending`, `id=<new id>`;
2. the key entry;
3. state `phase=live`, `id=<new id>`.

**Clearing goes key first, then state.**

1. The key entry is overwritten with a non-secret tombstone
   (`graffito-key-v1-cleared`), cloud flag false.
2. Then the state entry (`graffito-state-v1-cleared`), cloud flag false.

Both stay in place. This relies only on documented behaviour: a store under
the same key replaces the bytes [R], and a store with the flag false removes
this device's cloud copy at the next sync [G]. Clearing needs no secret in
memory. It does not lean on `deleteBytes`, whose effect on the cloud copy is
UNVERIFIED. Every reader treats a tombstone as "no backup". Two of the 16
entries stay used.

**Reading the state:**

- **`live`, with a key entry behind it,** is a backup.
- **`live` with a cleared or missing key entry** is "damaged", and shows at
  the tap only.
- **`pending` means a write or a clear was cut off.**
  - The next serialized job (section 3) completes it if it holds the same
    material and the gates allow a write.
  - Otherwise, with a local key present, the job blind-clears it (key, then
    state).
  - With no local key, a pending state is left alone and offers nothing.

**"Off means Google holds no copy" is true only under these rules**, and
only for this phone's own backup, once the next sync has run.

**Size.** The longest material accepted today (a 24-word phrase, about 216
bytes, or a watch-only descriptor of about 150), plus the 16-byte prefix and
the 21-byte key name, sits well under 1024. The state entry is under 100
bytes. A test builds the longest accepted input of each kind and asserts both
entries fit.

**This format freezes when it ships.** The two key names, both prefixes, the
phase field and the id rule become a frozen invariant, because restores
depend on them, and they get golden vectors. Open question 6 (a network hint
in the state entry) must be answered before U1 freezes the format.

**Not stored:** the network (unless question 6 says so), the account index,
the notebooks, the quantum key, RPC credentials. That matches Apple, where
iCloud Keychain carries only the identity item.

### Threat model

Who can read the backed-up key:

| | iCloud Keychain, ADP off | iCloud Keychain, ADP on | Block Store with E2EE |
| --- | --- | --- | --- |
| Server operator | No: passwords in iCloud Keychain are end-to-end encrypted even under standard protection [A1] | No [A1] | No, by Google's design and statement [B], INFERRED to cover Block Store |
| What unlocks the cloud copy | Apple Account, its second factor, and a device passcode or the iCloud security code, checked by hardware security modules with 10 tries [A2] | Same, plus the recovery contact or recovery key [A1] | Google Account sign-in on a new phone, plus (by [B]) the **old phone's** screen-lock PIN, pattern or password, checked by Google's data-centre chip with limited tries. Whether a Block Store restore really asks for the old lock is measured in D1 |
| Weakest likely link | The device passcode | The device passcode | The old phone's screen lock, often 4 to 6 digits, behind the try limit |
| Key on this phone | Keychain item | Keychain item | Our Keystore-wrapped blob, **plus a second copy in Play services' private storage** [G] |
| The encryption gate | Keychain sync is always end-to-end encrypted | Same | **One boolean** (`isEndToEndEncryptionAvailable`) from Google's closed-source Play services, which updates itself outside our releases. We trust its answer and cannot inspect it |
| After the app is deleted | The keychain item survives app deletion (as today) | Same | The entry survives an uninstall while the phone's Google backup is on [G]. This is new on Android: today an uninstall takes the Keystore key and the blob with it. Users are told (section 6) |

What to say plainly:

- **With E2EE, Google's published design says it cannot read the key.** We
  repeat no stronger claim than that, and the copy (section 6) avoids
  "Google can't read it" until D1 has measured the restore.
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

So v1 stores the material without our own wrap (open question 3 keeps this
open). If U0 shows that a lockless sync uploads the key, that changes the
security claim, and the gate rule in section 8 stops U1 and U3 until the
owner decides.

## 3. Gating

### Availability

The availability probe answers one of these (a new `graffito_platform`
enum, platform-neutral):

| Result | When | Definitive? |
| --- | --- | --- |
| `Available` | Play services present **and** `isEndToEndEncryptionAvailable()` is true **and** `KeyguardManager.isDeviceSecure()` is true. Each condition is checked on its own | — |
| `NoScreenLock` | Play services present and `isDeviceSecure()` false | Yes |
| `E2eeUnavailable` | Play services present, `isDeviceSecure()` true, check returns false. The cause is UNVERIFIED (no backup account? backup off?), so the copy names none | Yes |
| `NoPlayServices` | `GoogleApiAvailability` is not `SUCCESS` (missing, disabled, needs an update), or `FEATURE_NOT_SUPPORTED` | **No** |
| `Unknown` | The check timed out or failed | **No** |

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
    pub state: BackupEntryState,           // None | Pending(id) | Live(id) | Cleared
    pub fresh: bool,                       // false until the first probe has answered
}
/// Never blocks, no I/O: the last stamp the worker published.
pub fn backup_stamp_cached(account: &str) -> BackupStamp;
/// Blocks on Play services. Serialized backup worker only (below).
pub fn backup_stamp_refresh(account: &str) -> BackupStamp;
pub fn cloud_backup_kind() -> CloudBackupKind;  // IcloudKeychain | BlockStore | None
```

- **Apple:** `backup_stamp_refresh` wraps today's `is_synced` and
  `icloud_available`, and the cached variant may call them directly. Apple's
  behaviour does not change.
- **Android:** the first refresh runs on the backup worker after
  `BOOT_DEFERRED_DELAY`, never at `Duration::ZERO`. Until it answers, the
  cached stamp is `fresh: false` and the switch shows off and disabled.
- **The shell branches on `cloud_backup_kind()`**, a platform capability,
  never on `cfg(target_os)`.
- The probe runs again on every resume (`RefreshCloudBackup`, section 5) and
  when the recovery phrase or import page opens.

### One serialized backup worker

Today `off_thread` spawns a thread per call (`driver.rs`, about lines
601-620), so two jobs could interleave a write and a clear. Every Block
Store call, probe or mutation, goes through **one FIFO worker thread** owned
by the driver, the backup queue:

- **A generation counter** is held with the user's intent and the current
  local key's backup id (one mutex-protected record). Every toggle, save,
  reset or restore bumps it.
- **A job re-checks inside itself** before writing: the intent, the current
  key id and the generation it was queued under. If any has moved, it does
  nothing and lets the newer job decide.
- **A key-entry write** also re-runs `isEndToEndEncryptionAvailable()` and
  `isDeviceSecure()` in the same job; the cached value is not enough.

### Writes

A write happens only while `Available`. If the fresh check fails inside the
job, the job writes no key bytes; writing them with the flag false would
still leave a copy for device-to-device transfer. What it does then follows
the pause rule.

### The pause rule (E2EE lost later)

The job clears (tombstones, section 2) **only** when all of these hold:

1. The result is **definitive**: `NoScreenLock` or `E2eeUnavailable`, never
   `Unknown` or `NoPlayServices`.
2. A **local key exists** on this phone.
3. The state entry is `live` or `pending` for that local key's id.

Then:

- It keeps the user's intent (`key_cloud_backup` in `config.json`).
- It shows the switch off and disabled with the reason (section 6), and
  shows the one-time snackbar.
- When a later probe is `Available` and the intent is still on, it writes
  again (three phases) and says so. That needs the material, so on a boot
  without auto-unlock it waits until the key is unlocked.

**No local key and a live state entry** (for example a device-to-device
restore onto a phone with no lock): the entries are **never** touched.
Welcome says to set a screen lock to continue (section 4).

**The window we cannot close from the app.** Between the lock being removed
and the app's next run, Play services may sync an entry stored with the flag
on. Nothing bounds that window: the app may go unopened for weeks, be
uninstalled, or the phone may be restored and the app never opened.

- Whether that sync uploads the key without E2EE is UNVERIFIED. It is now an
  ordered leg of U0 (section 7) and gates U1 and U3.
- **Option, not decided:** a periodic background job (WorkManager, at most
  every 15 minutes, best effort) that probes and tombstones under the pause
  rule. It needs no secret, so it can run without unlocking. It narrows the
  window for an installed app; it does nothing once the app is uninstalled,
  and it does not close the window. Open question 2 puts it to the owner.

### Elsewhere

**Without Play services** (devices without Google services, Play services
disabled, the Slint build): the switch is shown off and disabled with the
reason, nothing is written or cleared, and the app works as today. We expect
the client library to stay inert behind the `GoogleApiAvailability` check
(INFERRED; D6 checks it).

**Where the intent lives.** Android keeps a non-secret `key_cloud_backup:
bool` in `config.json`. Rules:

- The toggle writes it.
- A restore from backup sets it.
- The disabled-state choice in section 6 cancels it.
- "Backed up now" is read from the state entry: the switch shows on only for
  a `live` state whose id matches the loaded key.

**When a reason clears on resume**, the switch becomes enabled and on unless
the user has already set it this session (`touched`, kept by the shell).

**Turning the switch off** clears (key, then state).

**"Use a different key…"** (`delete_secret(KEYCHAIN_ACCOUNT)` in
`graffito-shell/src/app/screens/modals.rs`) also clears, through the backup
queue. Otherwise the old key survives an uninstall [G] and comes back on the
next Welcome.

**A new key while only a backup exists** (create or import after the
"Replace the saved key?" guard):

- With the switch on, the three-phase write replaces the backup.
- With it off, the old backup is cleared once the new key is saved locally,
  so the warning's "in the backup too" stays true and nothing points at a key
  this phone no longer uses.
- Open question 11 asks the owner to confirm the off case.

## 4. Restore flow

### Detecting it (launch path rules hold)

The local Keystore blob stays the first answer:

- **Local blob present.** Boot is unchanged: no Block Store call before the
  first frame. The first backup-queue probe after `BOOT_DEFERRED_DELAY`
  stamps the state.
- **No local blob** (the case after a restore; `allowBackup="false"` means
  the blob did not come over). The deferred saved-key probe (`identity_exists`)
  is followed by a backup-queue refresh. That refresh reads the state entry
  only, never the key entry. A `live` state sets `saved_key_present` and the
  new `saved_key_from_backup`.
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
  a live backup, the presence prompt cannot succeed. Today Continue would
  report "unlock cancelled" every time, and the only other doors replace the
  backup.
  - So the note says to set a screen lock first, and Continue is disabled
    with that reason in the bottom bar.
  - The backup is left alone (the pause rule's no-local-key case).
  - Resume re-probes and enables it.

### The tap: an explicit read that reports its source

`load_secret_gated` is unchanged; it gets no hidden fallback. A new gated
read reports where the key came from:

```text
pub enum KeySource { Local, Backup }
/// Tap paths only. Presence check first; never creates a Keystore key; never stores.
pub fn load_secret_gated_with_source(account: &str, prompt: &str)
    -> Result<Option<(Zeroizing<String>, KeySource)>, String>;
```

1. **The presence check runs first** (`user_presence_check`, the hook into
   `PlatformHost::authenticate`), as Apple gates a synced item.
2. **It tries the local blob first.** If there is none, it tries the backup
   key entry: the prefix is checked, and a tombstone or a missing entry
   returns `Err("backup damaged")`. It returns the material with its source,
   and **stores nothing**.
3. **The shell's restore handler** (`driver.rs`, about lines 955-958)
   passes the source on. `activate_restored` today hardcodes
   `activate(&material, false)` (`onboarding.rs`, about line 60). It gains
   the `KeySource` argument, and **persists only when the returned source is
   `Backup`**. That decision comes from the return value, never from a view
   flag.
4. **Before persisting**, the shell computes the material's backup id and
   compares it with the state entry's live id. A mismatch persists nothing
   and shows the damaged message.
5. **On a match**, `activate(.., persist = true)` stores it under a fresh
   Keystore key through `store_secret_protected`. This keeps the recorded
   invariant in `android.rs`: **loads never create a Keystore key; only
   `store_secret_protected` may** (step 0 of the keystore hardening, finding
   B4). The reviewer checks this first. That save skips the Block Store write.
6. **After a restore,** the backup queue runs the fresh E2EE check, because
   whether a restored entry keeps its cloud flag on the new phone is
   UNVERIFIED (U0 measures it):
   - `Available` and intent on: rewrite with the flag on (three phases, same
     id).
   - Definitive false: clear and show the off-and-disabled reason. A local
     key now exists, so the pause rule allows it.
   - `Unknown` or `NoPlayServices`: touch nothing.
7. `activate_restored` then runs as today: auto-unlock on, first notebook,
   notebook list. The intent is set to on.

### The key-lost state (U5, only if the owner agrees: question 7)

The local blob is present but its Keystore key is gone (`onboarding.key_lost`,
`is_key_lost`). `get_or_create_key` (`android.rs`, about lines 148-159)
errors when the alias exists with a null key, and would return a
permanently invalidated key as if it were fine. So re-storing over it fails
or writes under a dead key. U5 must, in order:

1. Read and verify the backup material (steps 1, 2 and 4 above).
2. Only then delete the old alias (`deleteEntry`). Key-lost is already
   positively established by the existing rule, and the old blob is already
   unreadable, so nothing is lost.
3. Call `store_secret_protected`, which now creates a fresh key and writes
   the blob atomically (`write_atomic`).

### Conflicts

- **The local key always wins at boot.** The backup key entry is never read
  while a local key exists.
- **A backup that holds a different key** (its live id differs from the
  loaded key's id): the switch reads off. Turning it on sets
  `ui.show_replace_cloud_backup` and writes nothing.
  - `ConfirmReplaceCloudBackup` queues the three-phase write and closes the
    dialog.
  - Cancel (`NavBack` or the dialog's Cancel) closes it and leaves the
    switch off.
  - The backup is never overwritten without that confirmation.
- **Create or import with no local key but a backup present** goes through
  the existing "Replace the saved key?" guard, with the backup-specific
  warning in section 6, and then section 3's rule for a new key.

### Save timing (parity with Apple: the owner wants it there right away)

- A created key is saved after Check your backup; an imported key on import.
  Both persist through `activate()`.
- The local Keystore write stays synchronous and must succeed first. The
  key's safety never depends on the cloud write.
- With the switch on, the shell then queues the three-phase write on the
  backup queue, with a `Zeroizing` copy of the material. Success stamps the
  state. Failure turns the switch back off, shows the failure snackbar, and
  leaves the local key alone.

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
  - `cloud_backup_off_reason: bool`, true when the switch is off and
    disabled because the reason is a missing screen lock and the intent is
    on (the internal "paused" state; the word never reaches the screen);
  - `cloud_backup_can_set_lock: bool`, which shows Settings' "Set screen
    lock" button;
  - `show_replace_cloud_backup: bool`.
- **`OnboardingView`, at the end:**
  - `saved_key_from_backup: bool`;
  - `saved_key_note: String`;
  - `saved_key_blocked_reason: String`, the bottom-bar reason when Continue
    is disabled (no screen lock);
  - `saved_key_damaged: bool`, which demotes Continue from the main action.
- **`UiAction`, at the end:**
  - `RefreshCloudBackup`, sent on resume;
  - `ConfirmReplaceCloudBackup`;
  - `KeepCloudBackupOff`, which cancels the intent while the switch is
    disabled (section 6).
- **Copy constants** in the shell for every string in section 6. The status
  strings in `on_set_icloud_backup` branch on `cloud_backup_kind()`.
- **Fixtures:**
  - `backup-words-google-on`
  - `backup-words-google-no-lock`
  - `import-google-no-play-services`
  - `import-google-off`
  - `settings-google-on`
  - `settings-google-off-no-lock`
  - `welcome-saved-key-from-backup`
  - `welcome-saved-key-backup-no-lock`
  - `welcome-saved-key-backup-damaged`
  - `modal-replace-google-backup`
- Bindings, `interface.txt`, `ids.txt` and the fixture snapshots are
  regenerated in the same PR.

### Platform layer

The contracts doc keeps key storage in Rust (`graffito_platform`), off
`PlatformHost`. This design keeps that.

- **`graffito-platform/src/keychain/android.rs`** owns the policy and the
  record format:
  - `backup_stamp_refresh` and `backup_stamp_cached`;
  - `cloud_backup_write` (three phases);
  - `cloud_backup_clear` (key, then state);
  - `load_secret_gated_with_source`;
  - the backup id, the prefix and the size checks.

  `apple.rs` gets the same names. The in-memory keychain gets an in-memory
  Block Store, so tests and `State::stub` never reach Play services.
- **Secret handling across JNI:**
  - Material crosses only as `byte[]` in Kotlin, never a `String`, and is
    zeroed after each call.
  - In Rust it is a `Zeroizing<Vec<u8>>`, zeroized after use.
  - Error text is built from Play services status codes only, never from
    exception messages or the bytes.
- **A small Kotlin class** (`platform/BlockStoreBridge.kt`) makes the Play
  services calls. It has static methods on `byte[]`, `boolean` and `int`,
  and blocks on each `Task` with a timeout.
  - Kotlin is needed because JNI's `FindClass` resolves through the calling
    Java frame's class loader. A Rust worker thread has no app frame, so it
    cannot see app classes (INFERRED from JNI behaviour; U0 confirms it).
  - `graffito-ffi`'s `nativeInit`, called from
    `GraffitoApplication.onCreate`, resolves the class and keeps a global
    reference.
  - We understand `Tasks.await` refuses the main thread (INFERRED; not
    checked against a source).
- **The rollout switch is compile-time.** A cargo feature (`block-store`,
  off by default) on `graffito-platform` and a matching Gradle property
  decide it.
  - Off: `cloud_backup_kind()` is `None`, the Kotlin class is not registered,
    and there are **zero Block Store calls**: no probe, no read, no write.
  - Off, the UI hides the switch, as Android does today.
- **Gradle:** `play-services-auth-blockstore` and `play-services-base`
  (for `GoogleApiAvailability`), only when the property is on.

## 6. UI and wording (proposal for design review)

**The noun.** In running text the thing is "Google backup" on Android and
"iCloud backup" on Apple, never "backup" alone and never "Block Store" or
"cloud backup". The DESIGN.md Words table gets a new row (in U4's PR):

| Use | Avoid | Notes |
|---|---|---|
| Google backup (Android), iCloud backup (Apple) | backup (alone), cloud backup, Block Store | Where the key's copy lives. The switch reads "Back up to your Google Account" / "Back up to iCloud". |

**The switch** is labelled **Back up to your Google Account**.

- The label wraps and never ellipsizes.
- It reuses `SwitchRow` (`SettingsScreen.kt`, about line 221), with the note
  as `supportingContent`. U4 gives `SwitchRow` an `enabled` parameter.
- **Recovery phrase page:** below the word grid, inside the scroll.
- **Import page:** below Paste, Scan and From file.
- **Settings > Key and account:** directly after "Recovery phrase", before
  "Account".

Copy:

| State | Text |
| --- | --- |
| On (recovery phrase, import, Settings) | Your key goes with this phone's Google backup, locked with your screen lock. To get it back on a new phone you'll need the same Google Account and this phone's screen lock. |
| On, Settings adds | Saved at this phone's next Google backup. Graffito can't see when that happens. Uninstalling Graffito doesn't remove it: turn this off first. |
| Off, nothing ever backed up (recovery phrase, import) | Your key stays only on this phone. Keep your recovery phrase or key backup safe. |
| Off in Settings, after being on | Your key's copy is removed from Google backup at this phone's next Google backup. Keep your recovery phrase or key backup safe. |
| No screen lock | Google backup is off: this phone has no screen lock. Set a PIN, pattern or password to back up your key. |
| Lock present, check says no | Google backup isn't available on this phone right now. |
| No Play services | Google backup is off: it needs Google Play services, which is missing, turned off or out of date on this phone. |
| Check failed | Couldn't check Google backup. Graffito checks again when you reopen it. |
| Lock removed after it was on (Settings row) | Google backup is off: this phone has no screen lock, so your key's copy is being removed. Set a screen lock and it turns back on. |
| Same, one-time snackbar | Google backup turned off: no screen lock, with the action "Set screen lock" |
| Back on | Google backup is on again. |
| Turn-on failure snackbar | Couldn't turn on Google backup. Your key is still saved on this phone. (The switch returns to off. No snackbar on success.) |

- **Notes on the copy.** The on note names only what the sources support,
  and D1 checks the "this phone's screen lock" part. If D1 finds a restore
  that does not ask for the old lock, the note changes before ship. The Off
  rows are split, because "stays only on this phone" is true only where
  nothing was ever written. After a turn-off it is true once the next sync
  runs, and older phones' backups are UNVERIFIED.
- **Lock removed after it was on.** The switch is drawn off and disabled.
  - The "Set screen lock" TextButton appears in Settings only. Kotlin opens
    the system screen-lock setting itself; this is not app navigation.
  - **Cancelling the intent while the switch is disabled** (proposal): a
    second TextButton, "Keep Google backup off", sends `KeepCloudBackupOff`.
    It clears the intent, so setting a lock later does not turn backup back
    on.
- **Welcome, `saved_key_note`:**
  - Found: "A saved key was found in your backup."
  - No screen lock (proposal; new state from F3): "A saved key was found in
    your backup. Set a screen lock to open it." Continue is disabled, with
    "Set a screen lock (PIN, pattern or password) first." in the bottom bar.
  - Damaged: "Couldn't open the saved key from your backup. Tap "I already
    have a key" and enter your recovery phrase or key backup." After that,
    Continue is no longer the main action (`saved_key_damaged`).
- **Create or import while only a backup exists:** the guard warning
  becomes "Your backup holds a saved key. A new key replaces it, in the
  backup too. The old key can then only come back from its recovery phrase
  or key backup." With the switch off, that replacement clears the backup
  (section 3, question 11).
- **The replace dialog:**
  - Title: "Replace the key in Google backup?"
  - Body: "Google backup holds a different key. Backing up this key removes
    that one for good. Make sure you still have its recovery phrase or key
    backup."
  - Buttons: "Replace key" in the error colour, and "Cancel".
- **"Use a different key…" with backup on** adds: "This removes the key from
  this phone and from Google backup. Your notes and funds stay on the chain;
  import the same key to get them back."
- **DESIGN.md** says Android has no equivalent in three places on #137
  (lines 17, 80 and 86). U4's PR (or one before it) rewrites them, and line
  86's "Apple only" exception becomes one covering both platforms.

## 7. Testing

### Rust (host, CI)

`graffito-platform` with the in-memory Block Store:

- **Golden vectors:**
  - both entries' bytes and the backup id, one per material kind;
  - built from the repo's existing test vectors, never a real key;
  - these freeze the format.
- **Round trip:** write, read, parse, same material, same id. The id does
  not change with the network or the account.
- **Negative controls**, each refused by name:
  - a wrong prefix;
  - a truncated entry;
  - a live state over a cleared key ("damaged");
  - an oversize entry;
  - an id mismatch at restore.
- **Order tests:**
  - A write leaves `pending` then the key then `live`.
  - A clear tombstones the key **before** the state, so a cut-off clear
    never leaves a live key entry behind a cleared state. A cut-off write
    leaves `pending`, never a `live` state over a missing key.
  - A pending state is completed or blind-cleared with a local key, and left
    alone without one.
- **The longest accepted input** of each kind fits in 1024 bytes.
- **`graffito-platform/tests/mem_keychain_env.rs`** covers every new
  function with only `GRAFFITO_KEYCHAIN_MEMORY=1` set.
- **No `cb:` line or error string** carries material: lengths and status
  codes only.
- **The feature off** compiles with no Block Store symbol reachable, and
  `cloud_backup_kind()` is `None`.

`graffito-shell` flow and unit tests, each dispatching the real actions:

- **Launch path:**
  - No `backup_stamp_refresh` runs before `BOOT_DEFERRED_DELAY` or on the
    shell thread, counted through the stub like `real_keychain_calls()`.
  - The `activate_restored` and boot-stamp sites read only the cached stamp.
- **Restore** through the real `RestoreSavedKey`:
  - `KeySource::Backup` persists.
  - `Local` does not.
  - An id mismatch persists nothing.
  - A view flag set by hand never changes what persists.
- **Pause rule:**
  - Definitive false with a local key clears.
  - `Unknown` and `NoPlayServices` never clear.
  - No local key with a live state never clears, and Welcome shows the
    no-lock note.
- **Serialization:**
  - A toggle on-off-on queued rapidly ends in the last state.
  - A stale job does nothing.
  - A write re-checks intent, key id and E2EE inside the job.
- **After a restore:** a fresh check rewrites or clears per section 4.
- **Saves:** save after Check your backup and on import writes locally
  first. A failing backup write keeps the local key and turns the switch off.
- **"Use a different key…"** through its real confirm clears the backup.
- **Replace confirm:** nothing is written before `ConfirmReplaceCloudBackup`,
  and Cancel leaves the switch off.
- **Every test is mutation-checked:** revert the fix and watch it go red.

### Instrumentation (emulator, CI)

CI's image (`system-images;android-36;google_apis;x86_64`) carries Play
services but no Google Account. Whether Block Store's local calls work there
is UNVERIFIED and measured in U0.

- If the local calls work there, the instrumented tests cover round trip,
  overwrite, tombstones, and E2EE with and without a PIN
  (`adb shell locksettings set-pin`).
- If they don't, the tests run against the in-memory backend.
- Compose screens are tested from the fixtures above, at the largest font
  too.

### U0: the spike (before U1 and U3)

**Isolation.**

- It uses its own entry names (`graffito.spike.key`, `graffito.spike.state`),
  never `graffito.identity-key`.
- It stores only repo test vectors.
- At the end it deletes its own keys by name: `setKeys`, never
  `setDeleteAll`.

**Packages.**

- Emulator and local legs: `com.byteapps.graffito.dev`, debug-signed.
- Restore legs need Play, so they ship as a throwaway build on the internal
  testing track of `com.byteapps.graffito`, which the maintainer uploads.
  Block Store ties data to the package and signing key [G]; open question 12
  asks the owner to accept this.

**Legs:**

1. Local store, retrieve, overwrite and delete, and the E2EE check with and
   without a PIN, on the emulator and one phone. Confirms the class-loader
   question.
2. Same-device reinstall with `allowBackup="false"`, backup on and backup
   off.
3. **Lock removal, in this order:**
   1. With an entry stored with the flag on, remove the source phone's
      lock.
   2. Back up now, and record the upload log line and size.
   3. Restore onto a reset phone and record what arrives.
   4. **Only then** open the spike on the source.
4. **The uninstalled app:** store with the flag on, uninstall, remove the
   lock, Back up now, restore onto a reset phone.
5. **Lock change:** store, change the PIN, Back up now, restore, and record
   which PIN the restore asks for.
6. **The restored cloud flag:** after a cloud restore, does the entry upload
   again from the new phone without a fresh store? Observed through Back up
   now and a second restore.
7. **The old lock at restore (D1 in miniature):** does the restore ask for
   the old phone's lock? Includes a wrong-lock negative control.
8. Cloud restore and device-to-device restore with `allowBackup="false"`.

### Manual device checks after the build (maintainer, never in CI)

- **D1, cloud restore of the real build.**
  1. Create a key with backup on, then Settings > Google > Backup > Back up
     now. Check for the `CloudSyncBackupTaskService` success line [G].
  2. Factory-reset a second phone and restore from the cloud.
  3. Record whether the old phone's lock was asked for, with a wrong-lock
     attempt first.
  4. Open Graffito: expect "Continue with saved key" and the same key.
- **D2, device-to-device.** The same check, through the cable or wireless
  restore. Include a target phone with no lock: expect the no-lock Welcome,
  and the backup untouched.
- **D3, lock removal.** A U0 leg (above), repeated with the real build.
- **D4, same-device reinstall,** with backup on and with backup off.
- **D5, off and reset.** Turn the switch off, or use "Use a different
  key…", then Back up now and restore onto a reset phone. Expect no saved
  key.
- **D6, a phone without Play services:** switch disabled with the reason, no
  crash.

Outcomes are recorded in this note, marked MEASURED, before the feature
flag is turned on for testers.

## 8. Rollout, gates and risks

**The gate rule.** An unknown that would change the stored format or the
security claim blocks U1 and U3 until U0 has measured it and the owner has
decided. There are four such unknowns today:

- the `allowBackup="false"` interaction;
- what happens after the lock is removed;
- what happens after the lock is changed;
- whether a restored entry keeps its cloud flag.

**Rollout:**

1. U0 runs.
2. U1 to U4 build with the `block-store` feature off. In that state there
   are zero Block Store calls.
3. D1 to D6 pass.
4. The privacy and support pages are updated.
5. Only then is the feature turned on for testers.

`CLASSIFY_VERSION` is unchanged.

**Risks:**

- **The lock-removal window.** It has no bound, and the background check
  only narrows it.
- **Block Store is legacy** [G]. The local key never depends on it, and the
  format is versioned.
- **`allowBackup="false"`.** If Block Store needs app backup allowed, the
  manifest change needs its own review.
- **The size limit** conflicts between sources (we design to 1024).
- **A second on-device copy** sits in Play services' storage.
- **The gate is one boolean** from closed, self-updating code.
- **The entry survives uninstall** while the phone's Google backup is on.
  This is new on Android.
- **The Play services client libraries** come under Google's SDK terms in an
  Apache-2.0 repo.
- **Legal pages.** `docs/legal/privacy.html` ("only in the platform
  keychain") and `docs/legal/support.html` ("a key that never leaves your
  device") must change before ship.

## 9. Open questions for the owner

1. **`allowBackup="false"`.** If Block Store needs app backup allowed, do we
   turn it on with every file excluded, or drop the feature?
2. **The lock-removal window.** Ship accepting it, add the periodic
   background tombstone check (narrows, doesn't close), add an optional
   passphrase wrap, or wait for U0's lock legs?
3. **A passphrase wrap at all.** Not in v1 as proposed. Do you want it as an
   option later?
4. **Default on.** On by default where E2EE is available, as on Apple?
5. **On a definitive E2EE loss**, clear both entries (proposed), or keep a
   copy for device-to-device transfer only?
6. **Network and account hint.** Store the network (and account index) in
   the state entry? **This must be answered before U1 freezes the format.**
7. **The key-lost recovery from backup** (U5). Offer it?
8. **Watch-only keys.** Back up an xpub or descriptor too?
9. **The label.** "Back up to your Google Account" (design review keeps it),
   or another?
10. **The Play services dependency** and its licence in an Apache-2.0 repo:
    acceptable?
11. **A new key with the switch off while only a backup exists.** Clear the
    old backup (proposed), or leave it?
12. **The U0 restore legs** need a throwaway build of
    `com.byteapps.graffito` on the internal testing track. Acceptable, or
    another package?

## 10. Work split

| Unit | What | Who implements, who reviews |
| --- | --- | --- |
| U0 | The spike in section 7: isolated entry names, test vectors only, dev package locally and an internal-track build for restores, cleans up by name. Results recorded here as MEASURED. **Gates U1 and U3.** | `key-crypto-implementer` (device legs by the maintainer); `key-crypto-reviewer` |
| U1 | `graffito-platform`: Block Store backend behind the `block-store` feature, the record format, backup id, three-phase write and clear, stamps, `load_secret_gated_with_source`, golden vectors, the in-memory backend, the `mem_keychain_env` extension. The Kotlin `BlockStoreBridge` (bytes only), the Gradle property, the `nativeInit` registration. | **Key and crypto unit**: `key-crypto-implementer`, reviewed by `key-crypto-reviewer` |
| U2 | Contract PR: the fields, actions, copy constants and fixtures of section 5; bindings; one `native-ui-contracts.d/` file. | Usual implementer; code review |
| U3a | Shell read path: the source-reporting restore, the id check, persisting off the returned source, the cached stamps at the launch-path sites, the no-lock Welcome state. | **Key and crypto unit** |
| U3b | Shell write, clear and pause policy: the backup queue and generation counter, three-phase writes and key-first clears, the pause rule, the post-restore check, the reset clear, replace confirm, intent and `touched`. | **Key and crypto unit** |
| U4 | Android Compose: the switch on both pages and in Settings (`SwitchRow` with `enabled`), Welcome's note, the replace dialog, the snackbar and Set screen lock button, resume dispatch, **and the DESIGN.md edits** (Words row, lines 17, 80, 86). | `design-implementer`; `design-reviewer` on a native-verify run |
| U5 | Key-lost recovery from backup (delete the alias, then store), if the owner agrees. | **Key and crypto unit** |
| U6 | Docs: privacy and support pages, the THIRD-PARTY entry, the contracts doc note on the reused names. | Usual implementer |
| U7 | Device checks D1 to D6 on the internal track. | Maintainer |

Order:

1. U0 comes first.
2. U2 can start alongside it.
3. U1 waits for U0 under the gate rule.
4. U3a and U3b need U1 and U2.
5. U4 needs U2, and U3 for the real-mode walk-through.
6. U7 gates the feature flag.

The neutral rename of the iCloud-named action and fields waits for a gap
between waves, with a `CONTRACT_VERSION` bump.

## Review findings and where they were addressed

Design review findings are numbered DR1 to DR12 in the order they were
given.

| Finding | Where | Note |
| --- | --- | --- |
| B1 | §3 pause rule, §4 offering it | Clears only on definitive false with a local key; never with no local key and a live state |
| B2 | §4 the tap, §4 key-lost state, §5 platform layer | `load_secret_gated_with_source`; persist from the returned source; id check; U5 deletes the alias before storing |
| B3 | §2 writing/clearing, §7 order tests | Key first on clear; three-phase write; pending handling; test direction fixed |
| B4 | §3 serialized backup worker | One FIFO queue, generation counter, in-job re-checks |
| B5 | §3 window, §7 U0 legs 3-5, §9 Q2 | Ordered lock-removal leg, uninstalled-app and lock-change legs; background check as an option |
| F1 | §3 never on the shell thread | Named sites; `BackupStamp` signatures; first refresh after `BOOT_DEFERRED_DELAY` |
| F2 | §2 backup id, §7 golden vectors | Material-only SHA-256 with a domain tag; `index_fp8` rejected with the reason |
| F3 | §4 offering it, §6 Welcome | No-lock Welcome state; Continue disabled with reason; backup untouched |
| F4 | §2 threat model, §6 copy and notes, §7 D1 and U0 leg 7 | Copy limited to sources; D1 records the old-lock ask with a wrong-lock control; uninstall note |
| F5 | §4 the tap step 6, §7 U0 leg 6 | Fresh check after restore; restored flag measured |
| F6 | §7 U0 isolation and packages, §9 Q12 | Own entry names, test vectors, delete by name, packages named |
| F7 | §5 platform layer, §7, §8 rollout | Compile-time `block-store` feature; zero calls when off |
| Notes: `isDeviceSecure` | §3 availability | Independent condition for `Available` |
| Notes: two iCloud differences | §2 threat model | The one-boolean gate; uninstall survival (new on Android) |
| Notes: bytes only, zeroize, status-code errors | §5 secret handling | As stated |
| Notes: Q6 before freeze | §2, §9 Q6 | Marked |
| Notes: capability, not `cfg` | §3 | `cloud_backup_kind()` |
| Notes: gate rule | §8 | Four unknowns listed |
| Notes: split U3 | §10 | U3a read path, U3b policy |
| DR1 noun | §6 | "Google backup" in all copy; DESIGN.md Words row proposed |
| DR2 label and placement | §6 | Label kept, unsourced claim dropped, wraps, `SwitchRow`, placements |
| DR3 on note (blocker) | §6 copy | Replaced as given; Settings addition, plus the uninstall sentence from F4 |
| DR4 off note | §6 copy and notes | Given text kept where nothing was ever backed up. A second Settings variant after a turn-off, because F4 says "stays only on this phone" is not yet true then; for design re-review |
| DR5 unavailable states | §6 copy, §3 elsewhere | Texts as given; resume enables and turns on unless touched |
| DR6 paused (blocker) | §6, §5 fields, §3 pause rule | Off and disabled; row text; Set screen lock in Settings only; one-time snackbar; "paused" never shown; intent cancelled by "Keep Google backup off" (proposal) |
| DR7 Welcome (blocker) | §4, §6 Welcome, §5 fields | Note replaces the line in place; damaged text; Continue demoted |
| DR8 create/import with only a backup (blocker) | §6, §3 new key, §9 Q11 | Warning as given; the switch-off case clears the old backup, put to the owner |
| DR9 replace dialog | §6 | As given |
| DR10 use a different key | §6 | As given |
| DR11 Settings row placement, success and failure | §6 | After "Recovery phrase"; no success snackbar; failure text, switch back to off |
| DR12 DESIGN.md in U4 | §6, §10 U4 | Moved from U6 to U4; lines 17, 80, 86; line 86's exception covers both platforms |

# Android: cloud backup of the key through Block Store

Status: DESIGNED, not built (2026-12-19; revised after five rounds of key, design and code review, 2026-12-20). Goal: Android gets the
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
- **This plan reverses a recorded decision.** The comment on
  `allowBackup` in `android/play/app/src/main/AndroidManifest.xml` (about
  lines 65-80) records the owner's decision of 2026-09-11 as "the SETTLED
  design": the key stays local, with "no cloud backup of any kind on
  Android". It also records that an encrypted off-device backup (Argon2id
  then XChaCha20-Poly1305 over the BIP-39 entropy) was considered and
  declined. Nothing in this plan is built until the owner confirms the
  reversal (section 9, question 13). U6 then rewrites that comment, and adds
  the same comment to `android/native/app/src/main/AndroidManifest.xml`,
  which has none today.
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

Two Block Store entries. Their names carry a `graffito.` prefix, not the package name; Block Store already scopes entries to the calling package and signing key [G]:

| Block Store key | Bytes | Cloud flag |
| --- | --- | --- |
| `graffito.identity-key` | `graffito-key-v1\n` followed by the trimmed material, UTF-8 | as the switch and the E2EE gate decide |
| `graffito.identity-state` | `graffito-state-v1\n`, then `phase=pending` (a write in progress), `phase=live` or `phase=clearing` (a clear in progress), then `id=<backup id>`; no secret | same as the key entry, except that a clear's `phase=clearing` is stored with the flag false |

**The backup id** depends only on the material. It is pinned here as a
proposal for the key reviewer:

- `id` = the first 16 bytes, as lowercase hex, of
  SHA-256(`"graffito-backup-id-v1"` || 0x00 || the trimmed material's UTF-8
  bytes), the same bytes that follow the key entry's prefix.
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
  exact stored bytes. v1 does not normalize. Normalizing later would change
  the format, so U1 settles it before the freeze (proposal: no
  normalization).
- **The id is never logged or shown** (section 7's log rule names it). It
  is a stable identifier of the key.

**Where the local key's id lives.** The id is a hash of the material, and the
material is not in memory on a boot without auto-unlock or in a background
job. So the id is **persisted at save time** as a non-secret value,
`key_backup_id`, in `config.json` in app-private storage (`allowBackup` is
false, so it never leaves the phone that way).

- `activate(.., persist = true)` writes it, before any Block Store job is
  queued, **only when `cloud_backup_kind()` is `BlockStore`**. An Apple-kind
  save leaves it absent, with a test.
- **The id and the intent are written in one save.** That same
  `config.json` save carries `key_cloud_backup` too: the switch's value at a
  create or import (section 3, "At save"), and on at a restore from backup
  (section 4, step 5). There is no separate later save of either, so no
  crash or failed save can leave one without the other.
- "Use a different key…" first records a pending clear for it (section 3),
  then removes it.
- **Saved atomically, result checked.** Today `save_config` rewrites the
  whole of `config.json` from `config_payload()` with
  `let _ = std::fs::write(..)` (`graffito-shell/src/app/mod.rs`, about lines
  1494-1496): not atomic, errors discarded. A separate writer for the new
  fields would be erased by the next settings change. So:
  - `key_cloud_backup`, `key_backup_id` and `key_backup_pending_clear` go
    **into `config_payload()`** and are loaded with the rest of the config.
  - `save_config` itself switches to `app_core::secret_file::write_atomic`
    and **returns its result**. Existing callers that ignore it keep today's
    behaviour, and the backup paths check it (section 3, "Saving the
    intent").
  - A round-trip test saves the three fields, then changes an unrelated
    setting and saves again, and asserts all three survive. It also starts
    from a config with no `key_cloud_backup` and asserts that the unrelated
    save leaves it absent, not `false`.
  - **`key_cloud_backup` is an `Option<bool>`, omitted from the file when
    missing.** `config_payload()` writes it only when it is `Some`, and
    loading treats an absent field as `None`, never as a default `false`.
    Only a user choice (the switch, "Keep Google backup off", the value
    saved with a created or imported key) or the restore's activate ever
    sets it. Every other `save_config` (auto-unlock, settings, notebooks)
    carries the in-memory value through unchanged, so it can never turn a
    missing intent into an explicit off.
- An install that predates this feature has none. The next unlock computes
  and writes it, **alone**: that save never writes `key_cloud_backup` and
  never queues a clear. Until then, jobs that need it do nothing. A missing
  intent never causes a write or a clear (section 3, "The intent is the only
  trigger"), so this path is safe on a phone whose restore save did not land
  (section 4, step 5), which looks the same on disk.
- This is a U1 format decision and part of the frozen surface.

**The state entry** lets boot and Settings learn "a backup exists, and it
is this key" without reading the secret into the process. `retrieveBytes`
has no exists-only form.

**Writing takes three phases:**

1. state `phase=pending`, `id=<new id>`;
2. the key entry;
3. state `phase=live`, `id=<new id>`.

**Clearing also takes three phases, key before state:**

1. state `phase=clearing`, `id=<this id>`, cloud flag false;
2. the key entry overwritten with a non-secret tombstone
   (`graffito-key-v1-cleared`), cloud flag false;
3. the state entry overwritten with its tombstone
   (`graffito-state-v1-cleared`), cloud flag false.

The two in-progress phases are distinct on purpose. `pending` says "a key
the user wants backed up is being written"; `clearing` says "a key is being
removed". A clear cut off after its phase 1 leaves `clearing` while the key
entry still holds the material, and that state must never be mistaken for a
write in progress (section 4 never offers it).

A clear cut off at any point leaves `clearing` or a tombstone, never `live`,
so the switch can never read "on" for a backup that is gone. Both tombstones
stay in place. This relies only on documented behaviour: a store under
the same key replaces the bytes [R], and a store with the flag false removes
this device's cloud copy at the next sync [G]. Clearing needs no secret in
memory. It does not lean on `deleteBytes`, whose effect on the cloud copy is
UNVERIFIED. Every reader treats a tombstone as "no backup". Two of the 16
entries stay used.

**Reading the state:**

- **`live`, with a key entry behind it,** is a backup. The switch reads "on"
  only for `live`.
- **`live` with a cleared or missing key entry** is "damaged", and shows at
  the tap only.
- **`pending` means a write was cut off.**
  - With a local key, the next probe job drives the entries to the desired
    state (the reconcile rule, section 3): it completes the write or clears.
    With a missing intent it leaves them alone (the "yes / missing" row).
  - With no local key, a pending state is offered at the tap like a live
    one. The tap's id check (section 4) decides: a key entry whose id matches
    the pending id restores; anything else is "damaged". It is never cleared.
  - A pending state restored from a phone that died mid-replace (the state
    names the new id, the key entry still holds the old key) therefore reads
    "damaged". This is accepted: the old key's own recovery phrase or key
    backup is the way back.
- **`clearing` means a clear was cut off.** It reads as "no backup"
  everywhere: the switch is off, and it is **never offered at restore**
  (Welcome does not count it as a saved key, and
  `cloud_backup_read_verified` refuses it by itself, section 4). A removed
  key therefore never comes back through a cut-off clear.
  - With a local key whose id it names, the next probe finishes the clear,
    or, if the intent is on and the result is `Available`, writes again over
    it (three phases, same id). The reconcile table (section 3) gives the
    row for each intent and result; `Unknown` and `NoPlayServices` touch
    nothing.
  - With no local key, the next probe **finishes the clear** (phases 2 and 3
    for the id it names). This is the one exception to "no local key:
    untouched" besides an acknowledged pending clear (section 3). It loses
    nothing reachable, because a `clearing` state is never offered, and it
    stops a key the user removed from syncing on under a cloud flag set
    before the clear began. It is put to the owner as question 14.
  - A write for a different id that meets `clearing` needs no
    acknowledgement: the entry is already on its way out and nothing can
    restore from it.

**"Off means Google holds no copy" is true only under these rules**, and
only for this phone's own backup, once the next sync has run.

**A missing state entry already counts as "cleared".** Every write stores
the state entry (phase 1) before the key entry, so a key entry of ours never
exists without a state entry. A phone with no state entry therefore holds
nothing to remove, and no job writes tombstones there. Upgraders and users
who never turned backup on make no `storeBytes` call at all (a counted
test, section 7).

**Size.** The longest material accepted today (a 24-word phrase, about 216
bytes, or a watch-only descriptor of about 150), plus the 16-byte prefix and
the 21-byte key name, sits well under 1024. The state entry is under 100
bytes. A test builds the longest accepted input of each kind and asserts both
entries fit.

**This format freezes when it ships.** The two key names, both prefixes, the
phase field and the id rule become a frozen invariant, because restores
depend on them, and they get golden vectors. The phase field's values are
`pending`, `live` and `clearing`, plus the two tombstones; each has a vector.
Open question 6 (a network hint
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
    pub state: BackupEntryState,           // None | Pending(id) | Live(id) | Clearing(id) | Cleared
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
  reads the cached stamp there, and its switch rule (intent on and `live`
  for this id) cannot claim a backup from availability alone. With these
  two points, Apple's behaviour does not change; a planned test (section 7)
  holds it.
- **Android:** the first refresh runs on the backup worker after
  `BOOT_DEFERRED_DELAY`, never at `Duration::ZERO`. Until it answers, the
  cached stamp is `fresh: false`, and the switch shows off and disabled with
  "Checking Google backup…" (section 6).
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
- **No job touches another key's entries unasked.** A write or clear that
  finds a `live` or `pending` state for a *different* id refuses, unless the
  job carries the user's acknowledgement for that id. The acknowledgement
  comes from the replace confirm or the create guard, and is recorded as
  `ack_replace: Some(id)` when the job is queued. A `clearing` state for a
  different id does not refuse a write (section 2, reading the state).
  - **A recorded pending clear is settled first, not re-asked.** When
    `key_backup_pending_clear` names id X (the user acknowledged removing X,
    for example through "Use a different key…") and a write for a new id
    finds the state `live`, `pending` or `clearing` for X, the write job
    first runs the clear of X (section 2's three phases), then writes. The
    replace confirm is not shown a second time. The record is not turned
    into an `ack_replace`: the clear runs under the record's own rule
    (section 3, a pending acknowledged clear), and the write then meets a
    tombstone, which needs no acknowledgement. If that clear times out or
    returns an error, the job stops before the write, the intent is kept,
    and the next probe retries both; no replace confirm is opened.
  - **`ack_replace` always names an id read from a state entry.** A confirm
    shown while the state is unknown (the create guard during `Unknown`, or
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

Every probe job (boot, resume, after a save, after a restore, and the
optional background job) drives the entries to the desired state for this
phone's local key, using the persisted `key_backup_id`. The persisted
intent has three values: **on**, **off** (an explicit
`key_cloud_backup: false` in `config.json`) and **missing** (no value).

| Local key | Persisted intent | Availability | Desired entries |
| --- | --- | --- | --- |
| yes | on | `Available` | `live` for this id (three-phase write; needs the material, so it waits for an unlock if none is in memory). Also over a `clearing` state for this id |
| yes | on | `NoScreenLock` or `E2eeUnavailable` (definitive) | cleared for this id (the pause rule below) |
| yes | on or off | `Unknown` or `NoPlayServices` | untouched; retried next probe |
| yes | off | definitive or `Available` | cleared for this id, retried each probe until it holds. A `clearing` state for this id is finished. |
| yes | missing | definitive or `Available` | untouched: no write and **no clear**, except a `clearing` state, which is finished as with no local key, and an acknowledged pending clear (below) |
| yes | missing | `Unknown` or `NoPlayServices` | untouched |
| no | any | definitive or `Available` | untouched (B1), except a `clearing` state, which is finished (section 2), and an acknowledged pending clear (below) |
| no | any | `Unknown` or `NoPlayServices` | untouched |

**A `clearing` state is finished by any probe whose result is definitive
or `Available`**, whatever its id and whatever the row, except where the row
writes `live` for this id over it. It records a removal already under way,
and it is never offered (section 2).

**"Cleared for this id" already holds**, with no `storeBytes` call, when
the state entry is missing (section 2), a tombstone, or `live` for another
id. It does not hold when the state is `live`, `pending` or `clearing` for
this id. A `pending` state for another id is left alone (it needs an
acknowledgement).

**Missing never clears.** A missing intent is shown as off and never causes
a write, and it never drives a clear of a `live` or `pending` state either;
only an explicit off, or the pause rule with intent on, does (a `clearing`
state is already a recorded removal and is finished). Missing is what an
upgrader has, and also what a phone has whose restore save did not land
(section 4, step 5). For both, the entries are left as they are; the switch
shows off, and the user's next choice on it is saved as an explicit value.

Entries for a different id are never in the desired state of any row: they
change only with an acknowledgement, or when they are `clearing`.

- **Failure and timeout are different outcomes.** A `storeBytes` call
  *fails* when Play services returns an error. It *times out* when the
  bridge's 10-second wait (section 5) ends with no answer; it may still have
  landed.
- **A write that fails after phase 2** (the key bytes are in Block Store but
  the state is not `live`) runs the clear in the same job, and the intent
  is set off. The key bytes never sit uploaded behind a state that says
  otherwise after an error.
- **A timeout at any phase, of a write or a clear, stops the job** with
  whatever landed in place: `pending` or `live` for a write, `clearing` or a
  tombstone for a clear. The intent is kept, nothing is cleared in that job,
  and the next probe's reconcile settles it from the state entry, as the
  table says. A write's phase-3 timeout thus leaves the user's chosen key
  bytes behind `pending` until the next probe, which is acceptable because
  the intent is on and the job passed its E2EE check; a `pending` state is
  only offered at restore with the id check.
- **`KeepCloudBackupOff`** sets the intent off, bumps the generation and
  queues a clear.

### Writes

A write happens only while `Available`. If the fresh E2EE or screen-lock
check fails inside the job, the job writes no key bytes; writing them with
the flag false would still leave a copy for device-to-device transfer. That
failure is a **pause**: the intent is kept, and the pause rule applies.
Only a Play services error from `storeBytes` itself counts as a failed write
and sets the intent off (section 3, "One rule for the Settings switch"). A
timeout does not (the reconcile rule above).

### The pause rule (E2EE lost later)

The job clears (tombstones, section 2) **only** when all of these hold:

1. The result is **definitive**: `NoScreenLock` or `E2eeUnavailable`, never
   `Unknown` or `NoPlayServices`.
2. A **local key exists** on this phone.
3. The state entry is `live`, `pending` or `clearing` for that local key's
   id (read from the persisted `key_backup_id`, so no material is needed).
   Any other state already counts as cleared.
4. The persisted intent is **on**. With an explicit off the reconcile row
   for off clears anyway; with a missing intent nothing is cleared (the
   reconcile rule).

Then:

- It keeps the user's intent (`key_cloud_backup` in `config.json`).
- It shows the switch off and disabled with the reason for *that* result
  (no screen lock, or not available), with the removal wording, and shows
  the matching one-time snackbar (section 6). Both definitive results get
  removal wording, because both clear.
- When a later probe is `Available` and the intent is still on, it writes
  again (three phases) and says so. That needs the material, so on a boot
  without auto-unlock it waits until the key is unlocked.

**No local key and a live state entry** (for example a device-to-device
restore onto a phone with no lock): the entries are **never** touched.
Welcome says to set a screen lock to continue (section 4).

**A live backup for a different key** is never cleared on lock loss: it is
not this phone's key, and clearing it may destroy its only copy. The
trade-off is that such a backup may keep syncing (or sit) without our
oversight. Open questions 5 and 11 carry it.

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

**The intent is the only trigger for a write.** Android keeps a
non-secret `key_cloud_backup: Option<bool>` in `config.json` (omitted when
missing, section 2). Only a **persisted**
on-intent may cause a write for a saved key. Rules:

- **Missing means off for display and writes, and never clears.**
  Existing installs upgrading to this feature have no value, so nothing is
  uploaded until the user turns the switch on, and no tombstone is written
  either (section 2: a missing state entry is already cleared). A missing
  intent never drives a clear of a `live` or `pending` state for this key;
  an explicit off does, and so does the pause rule with intent on (the
  reconcile rule).
- **On the two pre-save pages** (recovery phrase, import), the switch shows
  a proposed value. It is on by default when `Available`. A user change
  there sets `touched`, which lives only until the key is saved.
- **At save,** the intent is persisted as the switch's value if the
  availability is `Available` at that moment, and **off otherwise**. A key
  saved while backup is unavailable records off; it is never written later
  without the user turning it on.
- **The Settings switch** shows and sets the persisted intent. It never
  derives a value from availability or `touched`.
- **When a reason clears on resume:**
  - On the two pre-save pages, the switch becomes enabled and on unless
    `touched`.
  - In Settings, it follows the persisted intent: with intent on, the
    reconcile rule writes again ("Google backup is on again."); with intent
    off, it stays off.
- A restore from backup sets the intent on, in the same save that writes
  `key_backup_id` (section 4, step 5).
- "Keep Google backup off" (section 6) sets it off.
- **One rule for the Settings switch: it shows on exactly when the intent is
  on AND the state is `live` for `key_backup_id`.**
  - A write whose `storeBytes` call returns a Play services error sets the
    intent off. A failed in-job E2EE or screen-lock check does not: it is a
    pause that keeps the intent (the Writes section above).
  - A write refused because the backup holds another id also sets the intent
    off, and opens the replace confirm (section 4).
  - The reconcile rule makes no `storeBytes` call when the entries already
    match the desired state.

**Turning the switch off** sets the intent off and queues a clear.

**Saving the intent** (R1). `key_cloud_backup`, `key_backup_id` and the
pending clear are saved with `write_atomic`, and the result is checked:

- A failed save of "on" is reported, and nothing is queued.
- A failed save of "off" is reported too, and the switch does not claim off.
  It stays on, with the turn-off failure message, and no clear is queued
  until the save succeeds.
- Each direction has a test with an injected write failure.

**A pending acknowledged clear** (R3). When the user has acknowledged a
clear of an id that this phone's intent cannot reach ("Use a different
key…", the replace confirm, or the create guard in question 11), its target
id is saved next to the intent as `key_backup_pending_clear`, under the same
atomic-save rules. A plain switch-off needs no record: intent off with a
local key already drives the clear (the reconcile table).

- **A write wins over an old record for its own id.** Queueing a write for
  an id first removes any pending-clear record for that id, saved
  atomically. Otherwise the record would clear, on every probe, the backup
  the user has just turned on.

- The reconcile rule honours it on every probe, **with or without a local
  key**. Whether it is done is decided **from the state entry alone**; no
  probe reads the key entry (the refresh reads the state entry only, and the
  key entry is read only by the tap's verified read):
  - **done** when the state entry is missing, a tombstone, or `live` for
    another id;
  - **not yet** when the state is `live`, `pending` or `clearing` for the
    target id (the job clears it), or `pending` for another id (the
    reconcile settles that pending state first, then decides).
- **Why the state alone is enough.** Every clear tombstones the key entry
  before the state, and every write overwrites the key entry before marking
  the state `live`. So a tombstoned state, or a `live` one for another id,
  means the old material is already gone from the key entry. A newer key's
  write therefore completes the old record instead of being refused against
  it forever; it settles the record first if the state still names the
  target id (section 3, one serialized backup worker).
- **An id named by a pending clear is never offered and never read.** If
  the state is still `live` or `pending` for that id on a phone with no
  local key (the user chose "Use a different key…" and the clear has not
  landed), Welcome does not count it as a saved key and the tap's verified
  read refuses it (section 4). Otherwise a restore would turn the intent on
  for the removed key, and "a write wins over an old record" would drop the
  record, bringing the key back.
- Together with finishing a `clearing` state (section 2), this is an
  exception to "no local key: untouched". It applies only to an id the user
  acknowledged.
- **On reset:** first record the pending clear for the current
  `key_backup_id`, then remove `key_backup_id`. A clear that fails (Play
  services unreachable, the app killed) is retried at the next probe instead
  of being forgotten.

**"Use a different key…"** (`delete_secret(KEYCHAIN_ACCOUNT)` in
`graffito-shell/src/app/screens/modals.rs`) also clears, through the backup
queue. Otherwise the old key survives an uninstall [G] and comes back on the
next Welcome.

**A new key while only a backup exists** (create or import after the
"Replace the saved key?" guard):

- With the switch on, the three-phase write replaces the backup.
- With it off, the old backup is cleared once the new key is saved locally,
  so the warning's "in this phone's backup too" stays true and nothing points at a key
  this phone no longer uses. The clear carries the guard's acknowledgement
  for the old id (`ack_replace`).
- Open question 11 asks the owner to confirm the off case. Clearing may
  destroy the old key's only copy.
- **The create guard waits until the backup state is known.** On a restored
  phone, `saved_key_present` arrives late, after the backup-queue refresh.
  `create_guard_pending` stays true while the state entry has not been read:
  - before the first probe answers (`fresh: false`);
  - while the result is `Unknown`;
  - while it is `NoPlayServices` and there is no local key.

  A failed probe does not count as an answer. A create or import in that
  time asks the guard question first ("Replace the saved key?"), as it does
  today while the boot probe is pending. Wording for the unknown case is a
  proposal for design review: "Graffito couldn't check for a saved key in
  Google backup. A new key may replace one there." (proposal)

## 4. Restore flow

### Detecting it (launch path rules hold)

The local Keystore blob stays the first answer:

- **Local blob present.** Boot is unchanged: no Block Store call before the
  first frame. The first backup-queue probe after `BOOT_DEFERRED_DELAY`
  stamps the state.
- **No local blob** (the case after a restore; `allowBackup="false"` means
  the blob did not come over). The deferred saved-key probe (`identity_exists`)
  is followed by a backup-queue refresh. That refresh reads the state entry
  only, never the key entry. A `live` or `pending` state sets
  `saved_key_present` and the new `saved_key_from_backup` (a pending one is
  settled by the tap's id check). A `clearing` state, a tombstone, and a
  state for an id named by `key_backup_pending_clear` never do: Welcome
  shows no saved key for them (section 2, section 3).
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
  - So the note stays "A saved key was found in your backup.", and Continue
    is disabled. The reason beside it says to set a screen lock, with a "Set
    screen lock" TextButton (section 6).
  - The backup is left alone (the pause rule's no-local-key case).
  - Resume re-probes and enables it.

### The tap: an explicit read that reports its source

`load_secret_gated` is unchanged; it gets no hidden fallback. The restore
handler reads in two explicit steps, and the result carries its source:

```text
pub enum KeySource { Local, Backup }
/// Tap worker: the presence prompt only. May wait on a person (up to ~60 s).
pub fn presence_gate(prompt: &str) -> Result<(), String>;
/// Backup queue only. One retrieveBytes for both entries; returns the material
/// only if its backup id equals the state entry's id. Never creates a Keystore
/// key; never stores.
pub fn cloud_backup_read_verified(account: &str)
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
3. **Otherwise one job is queued on the backup queue.** It reads both entries
   in a single `retrieveBytes`, checks both prefixes, and computes the
   material's backup id **in the platform layer**. It returns the material
   only if that id equals the state entry's (`live` or `pending`) id. A
   tombstone, a missing entry or a mismatch returns `Err("backup damaged")`
   and no material. **A `clearing` state returns no material** by itself,
   whatever the key entry holds, so a key being removed is never handed out
   even if a stale Welcome offered it. The job also takes the id named by
   `key_backup_pending_clear`, if any, and returns no material for a state
   naming it. The source is `Backup`. Nothing is stored.
4. **The shell's restore handler** (`driver.rs`, about lines 955-958)
   passes the source on. `activate_restored` today hardcodes
   `activate(&material, false)` (`onboarding.rs`, about line 60). It gains
   the `KeySource` argument, and **persists only when the returned source is
   `Backup`**. That decision comes from the return value, never from a view
   flag.
5. **To persist**, `activate(.., persist = true)` stores it under a fresh
   Keystore key through `store_secret_protected`. This keeps the recorded
   invariant in `android.rs`: **loads never create a Keystore key; only
   `store_secret_protected` may** (step 0 of the keystore hardening, finding
   B4). The reviewer checks this first. That save skips the Block Store write.
   - **The restore's activate writes the id and the intent in one save.**
     With source `Backup`, the one `config.json` save that activate makes
     (`write_atomic`, result checked) carries `key_backup_id` **and**
     `key_cloud_backup: true` together. There is no second, later save of
     either, so no crash or failed save can leave the id with no intent.
     (`config.json` does not come over in a restore, `allowBackup="false"`.)
   - **How "just restored" is recorded.** In memory: from the moment the
     Keystore store succeeds, the backup queue's record holds the restored
     id with the persisted intent still missing. It moves to on only when a
     `config.json` save carrying it succeeds. If the restore's save fails,
     the restore still completes, the failure is logged by status only, and
     any later successful save (`save_config` writes the whole
     `config_payload()`, which carries the in-memory intent and id) persists
     both; only then is step 6 queued. On disk there is no separate flag,
     because the failure being guarded is that very save. A phone whose
     restore save never landed has a local blob, no intent, and a state
     entry `live` or `pending` for its key's id.
   - **Every probe leaves the backup alone while the intent is missing.**
     That is the reconcile row "yes / missing" (section 3): no write and no
     clear, at boot, at resume, after a save, and in the optional background
     job. The pause rule needs the intent on (its condition 4). The
     upgrader's "computed at next unlock" path writes `key_backup_id` alone
     and never the intent (section 2), so after a restart such a phone stays
     untouched too.
   - **The three cut points**, each with a test that injects the failure and
     then runs boot and resume probes: the app dies before the Keystore
     store (no local key: Welcome offers the backup again); it dies after
     the store but before the save; the save returns an error. In the last
     two the backup's state entry is unchanged after every probe (counted:
     zero `storeBytes` calls). One more test: the save fails, the app
     restarts, an unrelated settings save succeeds, then a probe runs; the
     intent is still absent from `config.json` and the state entry is
     unchanged.
   - **In the same process, the restore's choice is retried; after a
     restart, the user chooses.** While the process lives, the in-memory
     intent on is the user's own restore choice, and each later successful
     `save_config` (the auto-unlock save right after the restore, or any
     other) persists it, after which step 6 is queued. Once the process
     ends, nothing remembers that choice, and nothing adopts it.
   - **What the user sees then,** in both cases until a save lands. Settings
     shows the switch off (the persisted intent is missing, which shows as
     off) with the "copy from before" note (section 6), and the "Keep Google
     backup off" button. If an in-process retry lands, the switch turns on
     by the usual rule. A tap on either control is a user choice and wins:
     it is saved as an explicit value and cancels the in-memory retry. Turning the switch on saves intent on
     and then queues step 6, as the restore's own save would have: the
     state already names this id, so the only write is step 6's rewrite with
     the flag on. "Keep Google backup off" saves an explicit
     off, which then clears. Nothing adopts the intent automatically
     (question 15).
6. **Then, once the intent is saved on,** the backup queue runs the fresh
   E2EE check, because whether a restored entry keeps its cloud flag on the
   new phone is UNVERIFIED (U0 measures it):
   - `Available` and intent on: rewrite with the flag on (three phases, same
     id).
   - Definitive false: clear and show the off-and-disabled reason. A local
     key now exists and the intent is on, so the pause rule allows it.
   - `Unknown` or `NoPlayServices`: touch nothing.
7. `activate_restored` then runs as today: auto-unlock on, first notebook,
   notebook list. (The intent was already saved in step 5.) On Apple the
   switch still comes from `activate_restored`'s own `is_synced` read
   (section 3).

### The key-lost state (U5, only if the owner agrees: question 7)

The local blob is present but its Keystore key is gone (`onboarding.key_lost`,
`is_key_lost`). `get_or_create_key` (`android.rs`, about lines 148-159)
errors when the alias exists with a null key, and would return a
permanently invalidated key as if it were fine. So re-storing over it fails
or writes under a dead key. U5 must, in order:

1. Read and verify the backup material (steps 1 and 3 above).
2. Only then delete the old alias (`deleteEntry`), **and check its result**.
   Today `delete_secret` discards it (`android.rs`, about lines 695-706). A
   failed delete stops U5 with an error, rather than calling a store that
   would fail on the alias. Key-lost is already positively established by the
   existing rule, and the old blob is already unreadable, so nothing is lost.
3. Call `store_secret_protected`, which now creates a fresh key and writes
   the blob atomically (`write_atomic`).

### Conflicts

- **The local key always wins at boot.** The backup key entry is never read
  while a local key exists.
- **A backup that holds a different key** (its live id differs from the
  loaded key's id): the switch reads off. Turning it on sets
  `ui.show_replace_cloud_backup` and writes nothing.
  - `ConfirmReplaceCloudBackup` queues the three-phase write with
    `ack_replace` for the old id, and closes the dialog.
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
  - `cloud_backup_info: String`, the detail of Settings' InfoHint for the
    row (empty on the first-run pages). When it is non-empty the row has no
    `supportingContent`. `InfoHint(text = cloud_backup_note, title = "Google
    backup", detail = cloud_backup_info)` sits directly under the row
    (`SettingsScreen.kt`, about line 240);
  - `cloud_backup_removing: bool`, true while the switch is off and disabled
    because a definitive result (no screen lock, or not available) cleared
    the copy and the intent is still on. This is the internal "paused" state;
    the word never reaches the screen. The row then shows the warning icon;
  - `cloud_backup_can_set_lock: bool`, true only when the reason is a
    missing screen lock; it shows Settings' "Set screen lock" button;
  - `cloud_backup_can_keep_off: bool`, true while the switch is disabled for
    any reason and the persisted intent is on, and also while the intent is
    missing and the state is `live` or `pending` for this key's id (a
    restore whose save did not land, section 4, step 5); it shows "Keep
    Google backup off". It is false in the not-yet-checked state: no buttons
    while the text reads "Checking Google backup…";
  - `show_replace_cloud_backup: bool`.
- **`OnboardingView`, at the end:**
  - `saved_key_from_backup: bool`;
  - `saved_key_note: String`;
  - `saved_key_blocked_reason: String`, the reason beside the disabled
    Continue (no screen lock). When it is non-empty Welcome also shows the
    "Set screen lock" TextButton. There is no separate bool: one field, so
    the two cannot disagree;
  - `saved_key_damaged: bool`, which hides Continue and makes "I already
    have a key" the main action.
- **`UiAction`, at the end:**
  - `RefreshCloudBackup`, sent on resume;
  - `ConfirmReplaceCloudBackup`;
  - `KeepCloudBackupOff`, which saves the intent off while the switch is
    disabled (or in the copy-from-before state, section 4, step 5), bumps
    the generation and queues a clear (section 3).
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
  - `settings-google-off-unavailable`
  - `settings-google-kept-off-no-lock`
  - `settings-google-copy-from-before` (intent missing, state `live` for
    this id)
  - `welcome-saved-key-from-backup`
  - `welcome-saved-key-backup-no-lock` (with the "Set screen lock" button)
  - `welcome-saved-key-backup-damaged`
  - `modal-replace-google-backup`
  - `modal-replace-saved-key-backup-no-lock` (checked at the largest font:
    the body must not scroll)
- Bindings, `interface.txt`, `ids.txt` and the fixture snapshots are
  regenerated in the same PR.

### Platform layer

The contracts doc keeps key storage in Rust (`graffito_platform`), off
`PlatformHost`. This design keeps that.

- **`graffito-platform/src/keychain/android.rs`** owns the policy and the
  record format:
  - `backup_stamp_refresh` and `backup_stamp_cached`;
  - `cloud_backup_write` (three phases);
  - `cloud_backup_clear` (clearing, key tombstone, state tombstone);
  - `presence_gate` and `cloud_backup_read_verified` (section 4);
  - the `ack_replace` check on every write and clear;
  - the backup id, the prefix and the size checks.

  `apple.rs` gets the same names. The in-memory keychain gets an in-memory
  Block Store, so tests and `State::stub` never reach Play services.
- **Secret handling across JNI:**
  - Material crosses only as `byte[]` in Kotlin, never a `String`, and is
    zeroed after each call.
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
  proposed. A timeout returns `Unknown`, never a definitive answer, and U0
  measures real call times so the number can be tuned before U1 ships.
  - **A timed-out `storeBytes` may have landed.** The job stops at that
    phase and leaves whatever landed (section 3, the reconcile rule:
    "failure and timeout are different outcomes"). It never runs the clear
    in the same job on a timeout, even at phase 3, and the next probe's
    reconcile settles the state. A timeout is not a failed write, so the
    intent is kept. Only a returned Play services error is a failure.
  - **An in-job check that returns `Unknown`** means no write, intent kept,
    retried at the next probe.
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
| On | first-run pages | Your key goes with this phone's Google backup, locked with your screen lock. To get it back on a new phone you'll need the same Google Account and this phone's screen lock. |
| On | Settings, InfoHint text (`cloud_backup_note`) | Saved at this phone's next Google backup. Graffito can't see when that happens. |
| On | Settings, InfoHint detail (`cloud_backup_info`) | To get it back on a new phone you'll need the same Google Account and this phone's screen lock. Uninstalling Graffito doesn't remove the copy in this phone's Google backup: turn this off first. |
| Off, never backed up | first-run pages and Settings | Your key stays only on this phone. Keep your recovery phrase or key backup safe. |
| Off after being on | Settings | Your key's copy leaves this phone's Google backup the next time this phone backs up. Keep your recovery phrase or key backup safe. |
| Off, a copy from before (intent missing, state `live` or `pending` for this id) | Settings | This phone's Google backup still holds a copy of this key. Turn this on to keep it backed up, or tap Keep Google backup off to remove it. (new, for design review) |
| No screen lock (intent off, or pre-save) | first-run pages | Google backup is off: this phone has no screen lock. Set a PIN, pattern or password now, or turn it on later in Settings. |
| No screen lock (intent off) | Settings | Google backup is off: this phone has no screen lock. Set a PIN, pattern or password to back up your key. |
| Lock present, check says no (intent off, or pre-save) | all three | Google backup isn't available on this phone right now. |
| Intent on, Play services missing | Settings | Graffito can't reach Google backup: Google Play services is missing, turned off or out of date on this phone. Your key's copy there is unchanged. |
| No Play services (intent off, or pre-save) | all three | Google backup is off: it needs Google Play services, which is missing, turned off or out of date on this phone. |
| Check failed (only after a probe has actually failed) | first-run pages | Couldn't check Google backup. You can turn it on later in Settings. |
| Check failed (only after a probe has actually failed) | Settings only | Couldn't check Google backup. Graffito checks again when you reopen it. |
| Removing, no screen lock | Settings row | Google backup is off: this phone has no screen lock, so your key's copy in this phone's Google backup is being removed. Set a screen lock and it turns back on. |
| Removing, no screen lock | one-time snackbar | Google backup turned off: no screen lock, with the action "Set screen lock" |
| Removing, not available | Settings row | Google backup is off: it isn't available on this phone right now, so your key's copy in this phone's Google backup is being removed. It turns back on when it's available again. |
| Removing, not available | one-time snackbar, stays until dismissed | Google backup turned off: not available on this phone (no action) |
| First turn-on by an upgrader (**option**, not decided) | snackbar | Google backup on. Tap the info button for how to restore. |
| Back on | snackbar | Google backup is on again. |
| Turn-on failure | snackbar | Couldn't turn on Google backup. Your key is still saved on this phone. The switch returns to off. There is no snackbar on success. |

### Notes on the copy

- **The on note names only what the sources support.** D1 checks the "this
  phone's screen lock" part. If D1 finds a restore that does not ask for the
  old lock, the note changes before ship.
- **The two Off rows are split** because "stays only on this phone" is true
  only where nothing was ever written.
- **Removal wording names only this phone's Google backup.** Turning backup
  off, replacing the key or "Use a different key…" removes the copy from
  this phone's backup set only (sections 1 and 2). After a device-to-device
  or cloud restore, the old phone's backup set may still hold the key
  (UNVERIFIED, section 1, Restore). So no string promises that the key
  leaves Google backup as a whole, or is gone "for good". U0 leg 10 measures
  this; the wording stays limited whatever it finds, unless the owner and
  design review choose to strengthen it after a MEASURED result.

### Disabled while the intent is on

This covers every disabled reason with intent on: removing, no Play
services, and check failed (N7).

- **"Set screen lock"** appears only for the lock case
  (`cloud_backup_can_set_lock`). Kotlin opens the system screen-lock
  setting itself; this is not app navigation.
- **"Keep Google backup off"** (`cloud_backup_can_keep_off`) sends
  `KeepCloudBackupOff`. That sets the intent off and queues a clear
  (section 3).
- **After the "Keep…" tap:**
  - The row shows the plain no-lock (or unavailable) text.
  - "Keep…" disappears; "Set screen lock" stays.
  - There is no snackbar.
  - Setting a lock later does not turn backup back on (the Settings switch
    follows the persisted intent, section 3).

### Welcome

- **`saved_key_note` replaces the existing line in place:** "A saved key was
  found in your backup."
- **No screen lock** (F3): the note is unchanged. Continue is disabled, and
  the reason beside it reads "Set a screen lock (PIN, pattern or password) to
  continue.", with a "Set screen lock" TextButton.
- **Damaged:** "Couldn't open the saved key from your backup. Tap "I already
  have a key" and enter your recovery phrase or key backup."
  - Continue is hidden.
  - "I already have a key" becomes the main action.
  - "Create a new key" stays secondary.

### Other dialogs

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
  - Body: "This phone's Google backup holds a different key. Backing up
    this key removes that one from this phone's Google backup. Make sure you
    still have its recovery phrase or key backup." (revised for removal
    scope; for design re-review)
  - Buttons: "Replace key" in the error colour, and "Cancel".
- **"Use a different key…" with backup on** adds: "This removes the key from
  this phone now, and from this phone's Google backup the next time it backs
  up. Your notes and funds stay on the chain; import the same key to get
  them back." (revised for removal scope; for design re-review)

### DESIGN.md

DESIGN.md says Android has no equivalent in three places on #137 (lines 17,
80 and 86). U4's PR (or one before it) rewrites them, and line 86's "Apple
only" exception becomes one covering both platforms.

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
  - a `clearing` state over an intact, matching key entry (no material);
  - an oversize entry;
  - an id mismatch at restore.
- **Order tests:**
  - A write leaves `pending`, then the key, then `live`.
  - A clear leaves `clearing`, then the key tombstone, then the state
    tombstone. A clear never writes `pending`.
  - Cut off at every point of each (an injected failure after each phase),
    the state is never `live` unless the key entry holds that id's material.
    The switch never reads on for a gone backup.
  - A write that returns an error after phase 2 is cleared in the same job,
    and the intent is off.
  - **A timeout at each phase** (of a write and of a clear) stops the job
    with what landed, runs no clear in that job, and keeps the intent. For a
    write's phase-3 timeout, both outcomes are covered (phase 3 landed, or
    not): the next probe with intent on and `Available` ends in `live`; with
    intent off it ends cleared.
  - With a local key and an intent on or off, a pending state is driven to
    the desired state by the next probe; with a missing intent it is left
    alone. Without a local key it is never touched, and is offered at the
    tap.
  - **A clear cut off after phase 1** (`clearing`, key entry still holding
    the material) on a phone with no local key: Welcome offers no saved key,
    `cloud_backup_read_verified` returns no material even with a matching
    key entry, no restore turns backup on, and the next probe finishes the
    clear. With a local key and intent on and `Available`, the next probe
    writes over it; with intent off, it finishes the clear.
  - A write or clear meeting another id's `live` or `pending` state refuses
    without `ack_replace` for that id. A write meeting another id's
    `clearing` state proceeds.
- **The longest accepted input** of each kind fits in 1024 bytes.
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

`graffito-shell` flow and unit tests, each dispatching the real actions:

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
  - **The restore save is one write.** The restore's activate makes one
    `config.json` save carrying both `key_backup_id` and intent on (a
    counting save stub); no later save writes either alone.
  - **The three cut points** (section 4, step 5): death before the Keystore
    store, death between the store and the save, and a failed save. After
    each, boot, resume and next-unlock probes leave the state entry
    unchanged, with zero `storeBytes` calls, and the upgrader's next-unlock
    path writes `key_backup_id` without the intent. A later successful
    unrelated save persists the in-memory intent and id, and only then is
    the post-restore check queued.
  - **An id with a recorded pending clear is never restored.** With
    `key_backup_pending_clear` naming X and the state `live` for X, no local
    key: Welcome shows no saved key, and the verified read returns no
    material.
- **Pause rule:**
  - Definitive false with a local key clears.
  - `Unknown` and `NoPlayServices` never clear.
  - No local key with a live state never clears, and Welcome shows the
    no-lock note.
- **Serialization:**
  - A toggle on-off-on queued rapidly ends in the last state.
  - A stale job does nothing.
  - A write re-checks intent, key id and E2EE inside the job.
- **Intent:**
  - A key saved while unavailable records intent off and is never written
    later.
  - A missing `key_cloud_backup` (an upgrade) means off, and never clears.
  - **An upgrader makes zero `storeBytes` calls** (counted): no
    `config.json` intent, then boot, unlock (which writes `key_backup_id`),
    resume and background probes, with no Block Store entries; then the
    same with an explicit intent off. Neither writes a tombstone, because a
    missing state entry already counts as cleared.
  - `touched` does not outlive the save.
  - The Settings switch follows the persisted intent when a reason clears.
- **Reconcile:** intent off with a local key tombstones this id on each
  probe until it holds. Intent missing with a `live` state for this id
  makes no call. Every row of section 3's table has a test, including both
  `clearing` rows and the no-local-key `clearing` exception. `KeepCloudBackupOff` bumps the generation and queues
  a clear.
- **The create guard** stays pending until the stamp is fresh on a phone
  without a local key.
- **After a restore:** a fresh check rewrites or clears per section 4.
- **Saves:** save after Check your backup and on import writes locally
  first. A failing backup write keeps the local key and turns the switch off.
- **Config saves (R1):** an injected `write_atomic` failure on "on" queues
  nothing; on "off" the switch does not claim off and no clear is queued.
  An unrelated save never writes `key_cloud_backup` when it is missing
  (CR9).
- **R2:** an Apple-kind save leaves `key_backup_id` absent.
- **R3:** a pending clear survives a failed clear and a restart, is honoured
  with no local key, and is removed only once the state is tombstoned.
  "Use a different key…" records it before removing `key_backup_id`.
- **R4:** the Settings switch is on only for intent on and `live` for this
  id. A refused write sets intent off and opens the replace confirm.
  Reconcile on matching entries makes no `storeBytes` call (counted).
- **No buttons while checking:** `cloud_backup_can_keep_off` is false while
  `fresh` is false.
- **"Use a different key…"** through its real confirm clears the backup.
  - **Then an import with the switch on** asks nothing more: the write job
    settles the recorded clear of X first, then writes the new key. The
    replace confirm is never opened (asserted on the view), and the state
    ends `live` for the new id. If the settle times out, no confirm opens,
    the intent stays on, and the next probe completes both.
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
- **Testers use test Google Accounts only, on phones that hold no real key**
  (no installed Graffito with a saved key, no other wallet). The spike runs
  under the production package, so this is the only thing keeping it away
  from real data.
- **The uninstall leg (4) needs a reinstall** of the spike to delete its
  entries by name afterwards; an uninstalled app cannot delete them.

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
9. **A lockless middle phone:** device-to-device restore onto a phone with no
   lock, Back up now there, then a cloud restore onto a third phone. Record
   what arrives (does a lockless phone re-upload a restored entry?).
10. **Removal across backup sets:** store with the flag on on phone A, Back
    up now, restore onto phone B, turn backup off on B (tombstones), Back up
    now on B, then restore onto a reset phone C from A's backup set and from
    B's. Record whether A's set still holds the key. The result is recorded
    only; section 6's wording stays limited to this phone's backup either
    way.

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
  key…", then Back up now and restore onto a reset phone from this phone's
  backup. Expect no saved key.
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

1. The owner confirms question 13, then U0 runs.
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
- **Turning the feature off after it has shipped on** leaves entries
  nobody watches. They keep syncing and survive uninstalls, and no build
  reconciles them. Before any such rollback, a build must still ship that
  only clears (tombstones for `key_backup_id`) and never writes.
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
5. **On a definitive E2EE loss**, clear both entries for this phone's key
   (proposed), or keep a copy for device-to-device transfer only? A backup
   of a *different* key is never cleared on lock loss, because clearing may
   destroy its only copy; the cost is that it sits outside our oversight.
   Is that the right trade?
6. **Network and account hint.** Store the network (and account index) in
   the state entry? **This must be answered before U1 freezes the format.**
7. **The key-lost recovery from backup** (U5). Offer it?
8. **Watch-only keys.** Back up an xpub or descriptor too? (Its backup id is
   linkable by anyone holding the xpub, but so is the backed-up xpub itself;
   the plan makes no unlinkability claim for watch-only, section 2.)
9. **The label.** "Back up to your Google Account" (design review keeps it),
   or another?
10. **The Play services dependency** and its licence in an Apache-2.0 repo:
    acceptable?
11. **A new key with the switch off while only a backup exists.** Clear the
    old backup (proposed, after the guard's acknowledgement), or leave it?
    Clearing may destroy the old key's only copy; leaving it keeps a backup
    this phone no longer watches.
12. **The U0 restore legs** need a throwaway build of
    `com.byteapps.graffito` on the internal testing track, with test accounts
    on phones holding no real key. Acceptable, or another package?
13. **Reversing the recorded no-cloud-backup decision.** The play manifest
    records, as the settled design of 2026-09-11, that the key stays local
    with no cloud backup of any kind on Android, and that an encrypted
    off-device backup was declined ("Where things stand"). This plan
    reverses that. Do you confirm the reversal? Until you do, nothing is
    built, the U0 spike included, and U6 rewrites the comment only once you
    have.
14. **Finishing a cut-off clear with no local key.** A `clearing` state
    (a clear cut off after its first phase, with the key entry still holding
    the material) is never offered at restore. The plan has a phone with no
    local key finish that clear at its next probe (section 2), so a key the
    user removed does not sync on. The alternative is to leave it untouched,
    as other states are without a local key. Finish it (proposed), or leave
    it?
15. **A restore whose save did not land.** The phone then has the restored
    key and a backup of it, but no saved intent. The plan leaves the backup
    alone and shows the switch off with a "copy from before" note and
    "Keep Google backup off" (section 4, step 5). The alternative is to
    adopt intent on automatically when the state is `live` for this key's
    id, which is closer to what the user chose but is an inferred consent.
    Leave it to the user (proposed), or adopt? A trade-off comes with
    leaving it: with a missing intent the pause rule does not apply (its
    condition 4), so if such a phone loses its screen lock, its live entry
    is not cleared and may sync under the lock-removal window (section 3),
    as a backup of a different key would.

## 10. Work split

| Unit | What | Who implements, who reviews |
| --- | --- | --- |
| U0 | The spike in section 7: isolated entry names, test vectors only, dev package locally and an internal-track build for restores, cleans up by name. Results recorded here as MEASURED. **Gates U1 and U3.** | `key-crypto-implementer` (device legs by the maintainer); `key-crypto-reviewer` |
| U1 | `graffito-platform`: Block Store backend behind the `block-store` feature, the record format, backup id, three-phase write and clear, stamps, `key_backup_id`, `presence_gate` and `cloud_backup_read_verified`, the `ack_replace` refusal, golden vectors, the in-memory backend, the `mem_keychain_env` extension. The Kotlin `BlockStoreBridge` (bytes only), the Gradle property, the `nativeInit` registration. | **Key and crypto unit**: `key-crypto-implementer`, reviewed by `key-crypto-reviewer` |
| U2 | Contract PR: the fields, actions, copy constants and fixtures of section 5; bindings; one `native-ui-contracts.d/` file. | Usual implementer; code review |
| U3a | Shell read path: the presence gate on the tap worker, the queued verified read, persisting off the returned source, `key_backup_id` at save, the cached stamps at the boot-stamp site (both platforms) and in `activate_restored` (Block Store kind; Apple keeps its direct `is_synced` read there), the restore's one-save id and intent, the "copy from before" state, the no-lock and damaged Welcome states, the create guard waiting for a fresh stamp. | **Key and crypto unit** |
| U3b | Shell write, clear and pause policy: the backup queue and generation counter, three-phase writes and clears, the reconcile rule, the pause rule, `ack_replace`, the post-restore check, the reset clear, the replace confirm, persisted intent (missing means off, saved-while-unavailable means off), `touched` on the pre-save pages only, `KeepCloudBackupOff`. | **Key and crypto unit** |
| U4 | Android Compose: the switch on both pages and in Settings (`SwitchRow` with `enabled`, dimming the headline and switch only, the warning icon while removing), the InfoHint text, the two TextButtons under the row, Welcome's note and its no-lock and damaged states, the replace dialog, the snackbars, resume dispatch, the largest-font light and dark check and the no-layout-shift check, **and the DESIGN.md edits** (Words row, lines 17, 80, 86). | `design-implementer`; `design-reviewer` on a native-verify run |
| U5 | Key-lost recovery from backup (verify, delete the alias and check the result, then store), if the owner agrees. | **Key and crypto unit** |
| U6 | Docs: privacy and support pages, the THIRD-PARTY entry, the contracts doc note on the reused names, and the `allowBackup` comments in both manifests (rewrite the play one's "no cloud backup of any kind" paragraph; add the same comment to the native one, which has none), once the owner has confirmed question 13. | Usual implementer |
| U7 | Device checks D1 to D6 on the internal track. | Maintainer |

Order:

1. The owner confirms question 13. U0 comes first after that.
2. U2 can start alongside it.
3. U1 waits for U0 under the gate rule.
4. U3a and U3b need U1 and U2.
5. U4 needs U2, and U3 for the real-mode walk-through.
6. U7 gates the feature flag.

The neutral rename of the iCloud-named action and fields waits for a gap
between waves, with a `CONTRACT_VERSION` bump.

## Review findings and where they were addressed

Design review findings are numbered DR1 to DR12 (round 1), DR13 to DR26
(round 2) and DR27 to DR32 (round 3) in the order they were given. B1 to B5
and F1 to F7 are the key review of round 1; N1 to N8 plus its notes are
round 2; R1 to R4 are round 3. Round 4 was a code review (CR1 to CR8) and a
key re-review (X1 to X4, then "N1 (round 4)" to "N4 (round 4)"). Round 5 is a code review
of the round-4 text, numbered CR9 to CR18 (four important findings, then six
nits). Where a later round changed an earlier fix, the earlier row says so.

| Finding | Where | Note |
| --- | --- | --- |
| B1 | §3 pause rule, §4 offering it | Clears only on definitive false with a local key; never with no local key and a live state |
| B2 | §4 the tap, §4 key-lost state, §5 platform layer | Explicit source-reporting read (now `presence_gate` plus `cloud_backup_read_verified`, after N4); persist from the returned source; id check; U5 deletes the alias before storing |
| B3 | §2 writing/clearing, §7 order tests | Key first on clear; three-phase write; pending handling; test direction fixed. A clear's first phase is now `clearing`, not `pending` (CR10) |
| B4 | §3 serialized backup worker | One FIFO queue, generation counter, in-job re-checks |
| B5 | §3 window, §7 U0 legs 3-5, §9 Q2 | Ordered lock-removal leg, uninstalled-app and lock-change legs; background check as an option |
| F1 | §3 never on the shell thread | Named sites; `BackupStamp` signatures; first refresh after `BOOT_DEFERRED_DELAY`. Apple's `activate_restored` keeps its direct `is_synced` read (CR12) |
| F2 | §2 backup id, §7 golden vectors | Material-only SHA-256 with a domain tag; `index_fp8` rejected with the reason |
| F3 | §4 offering it, §6 Welcome | No-lock Welcome state; Continue disabled with reason; backup untouched |
| F4 | §2 threat model, §6 copy and notes, §7 D1 and U0 leg 7 | Copy limited to sources; D1 records the old-lock ask with a wrong-lock control; uninstall note |
| F5 | §4 the tap step 6, §7 U0 leg 6 | Fresh check after restore (queued once the intent is saved on, CR9); restored flag measured |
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
| DR13 removal copy for "not available" (blocker) | §6 copy, §5 fields and fixtures, §3 pause rule | Row and snackbar texts added; `cloud_backup_off_reason` renamed `cloud_backup_removing`, set for both clearing results; `cloud_backup_can_set_lock` for the lock case only; fixture `settings-google-off-unavailable`. Both removing rows now say "in this phone's Google backup" (CR11) |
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
| N2 cut-off clear shows on (blocker) | §2 clearing, §7 order tests | Clear is state pending, key tombstone, state tombstone (its first phase is now `clearing`, CR10); switch reads on only for `live`; tests inject a failure after every phase |
| N3 where the id lives (blocker) | §2 where the local key's id lives, §3 pause rule condition 3 | Persisted `key_backup_id` in `config.json` at save, never logged; upgrade computes at next unlock; U1 format decision |
| N4a tap read and the queue (blocker) | §4 the tap, §3 serialized worker, §5 platform layer | Presence on the tap worker; one queued job, one `retrieveBytes`, id verified in the platform layer, material only on a match |
| N4b other ids and the create guard (blocker) | §3 serialized worker, §3 new key, §4 conflicts, §7 | `ack_replace` required to touch another id; create guard pending until the stamp is fresh |
| N5 different-key backup trade-off | §3 pause rule, §9 Q5 and Q11, §6 other dialogs | Trade-off in both questions; lockless create warning adds "Or set a screen lock to open the saved key instead." (proposal) (wording superseded by DR31) |
| N6 Apple launch path | §3 never on the shell thread, §7 launch path | `backup_stamp_cached` does no I/O on either platform; Apple's refresh stays on a worker. `activate_restored` on Apple keeps its direct read instead of the cached stamp (CR12) |
| N7 reconcile rule | §3 the reconcile rule, §6 disabled while intent on, §5 fields | Desired-state table; failed write after phase 2 clears in the same job; `KeepCloudBackupOff` bumps the generation and queues a clear; "Keep…" offered for every disabled-with-intent-on reason (`cloud_backup_can_keep_off`) |
| N8 U0 on the production package | §7 U0 isolation and legs, §9 Q12 | Test accounts on phones with no real key; reinstall to delete after the uninstall leg; leg 9 (lockless middle phone) |
| N on the id: never logged | §2, §7 log rule | Named in the log rule |
| N on the id: string hashing | §2 backup id, §7 golden vectors | Fails safe, stated; no normalization proposed, settled in U1 before the freeze |
| N pending with no local key | §2 reading the state, §4 detecting and the tap | Offered at the tap with the id check; never cleared. `pending` now means a write only; a cut-off clear is `clearing` and is never offered (CR10) |
| N U5 `deleteEntry` result | §4 key-lost state | Checked; a failure stops U5 |
| N class absent | §5 rollout switch, §7 | `NoPlayServices`, with a test |
| N feature turned off after shipping | §8 risks | Needs a clear-only build before any rollback |
| R1 atomic config saves | §2 where the id lives, §3 saving the intent, §7 | `write_atomic` with the result checked; failed "off" doesn't claim off; a test for each direction |
| R2 `key_backup_id` only for Block Store | §2 where the id lives, §7 | Written only when `cloud_backup_kind()` is `BlockStore`; Apple-kind test |
| R3 persisted pending clear | §3 a pending acknowledged clear, §2, §7 | `key_backup_pending_clear` saved atomically; honoured with or without a local key until tombstoned; reset records it before removing the id |
| R4 one switch rule | §3 the intent is the only trigger, §7 | On = intent on AND live for this id; failed or refused write sets intent off; refusal opens the replace confirm; no `storeBytes` when entries match |
| R note: pending from a phone that died mid-replace | §2 reading the state | Reads "damaged"; accepted, one line added |
| DR27 intent on, Play services missing | §6 copy, §5 fixtures | New Settings text; fixture `settings-google-on-no-play-services` |
| DR28 no buttons while checking | §5 `cloud_backup_can_keep_off`, §7 | Excluded while `fresh` is false |
| DR29 first-run wording | §6 copy | First-run check-failed and no-lock texts; "checks again when you reopen it" in Settings only |
| DR30 InfoHint layout | §5 `cloud_backup_info` | No `supportingContent` when info is non-empty; `InfoHint(text, title, detail)` directly under the row |
| DR31 lockless create line | §6 other dialogs, §5 fixtures | First paragraph, 12 dp, two buttons; fixture `modal-replace-saved-key-backup-no-lock`, no scroll at the largest font |
| DR32 design notes | §6 copy, §5 OnboardingView | Upgrader snackbar marked as an option; "not available" removal snackbar stays until dismissed; `saved_key_needs_lock` dropped in favour of `saved_key_blocked_reason` |
| CR1 restore cleared by the first probe | §4 the tap, steps 5 to 7 | Holds. Intent is persisted on with `write_atomic` before any post-restore probe is queued; test restores with no `config.json`. Superseded in part by CR9: the id and intent are now written in the restore's own activate save, and a missing intent never clears |
| CR2 `save_config` erases the fields | §2 where the id lives | Holds. Fields go into `config_payload()`; `save_config` uses `write_atomic` and returns its result; round-trip test across an unrelated save |
| CR3 a pending clear stuck forever | §3 a pending acknowledged clear | Holds. Done is decided from the state entry alone (as X1 revised it): done when the state is missing, a tombstone, or `live` for another id. No probe reads the key entry (corrected by CR17) |
| CR4 failed write vs pause | §3 Writes, §3 one rule for the Settings switch | Holds. A failed in-job E2EE or lock check is a pause (intent kept); only a `storeBytes` error sets intent off |
| CR5 two prompts per tap | §4 the tap, step 2 | Holds. The local branch calls `load_secret_protected` after `presence_gate`; one-prompt test |
| CR6 guard drops on a failed probe; no timeout | §3 the create guard, §5 Kotlin class | Holds. Guard pending while the state is unknown (`fresh: false`, `Unknown`, or `NoPlayServices` with no local key); 10 s per `Task`, proposed; a timeout gives `Unknown` |
| CR7 watch-only id is linkable | §2 backup id, §9 Q8 | Holds. The claim is limited to spending keys; the watch-only choice is tied to question 8 |
| CR8 two secret types; package-prefix wording | §4 signature note, §5 secret handling, §2 entry names | Holds. `Zeroizing<Vec<u8>>` at the JNI edge, then a checked UTF-8 conversion to `Zeroizing<String>`; names described as `graffito.`-prefixed and scoped by Block Store to the package |
| X1 pending-clear done-rule read the key entry | §3 a pending acknowledged clear | Holds. Decided from the state entry alone: done on a tombstone or `live` for another id; `pending` for another id is "not yet", settled first. Write and clear orders make the state sufficient. A missing state entry now also counts as done, and `clearing` for the target id as not yet (CR10, CR14) |
| X2 pending clear fights a turn-on | §3 a pending acknowledged clear | Holds. Queueing a write removes the record for that id first, atomically; plain switch-off records nothing |
| X3 two-step read on Apple | §4 the tap, step 2 | Holds. Block Store kind only; Apple keeps `load_secret_gated`; the one-prompt test covers both kinds |
| X4 ack from an unknown state | §3 serialized worker | Holds. `ack_replace` only names an id read from a state entry; no ack from an unknown state. The no-Play-services guard is marked for design review |
| N1 (round 4) one atomic write | §4 the tap, step 5 | `key_backup_id` and intent on saved together; moved into the restore's activate save by CR9 |
| N2 (round 4) timeouts | §5 Kotlin class | A timed-out `storeBytes` leaves what landed for the reconcile, intent kept; an in-job `Unknown` means no write, retry. Made consistent with §3 by CR13 |
| N3 (round 4) watch-only id claim | §2 backup id, §9 Q8 | Claim dropped for watch-only; not excluded on this ground |
| N4 (round 4) `from_utf8` error bytes | §4 signature note, §5 secret handling | Bytes recovered from the error and zeroized, with a test |
| CR9 restore save split from activate; a missing intent cleared the restored backup | §2 where the id lives, §3 the reconcile rule and pause rule, §3 the intent, §4 the tap step 5, §5 `cloud_backup_can_keep_off`, §6 copy, §7 restore and intent tests, §9 Q15 | The restore's activate writes `key_backup_id` and intent on in one save; no later save writes either. The intent is three-valued (`Option<bool>`, omitted when missing, so no unrelated save can turn it into `false`) and **missing never clears** (new reconcile row "yes / missing: untouched"; pause rule condition 4 needs intent on). "Just restored" is recorded in memory in the backup queue's record until a save lands; on disk it is "no intent, state `live` or `pending` for this id", which every probe and the upgrader's next-unlock path leave alone. Tests for the three cut points with zero `storeBytes` calls. Settings shows a "copy from before" note with "Keep Google backup off"; automatic adoption is put to the owner |
| CR10 a cut-off clear read as a write in progress and was restored | §2 the entries, clearing, reading the state, frozen format, §3 stamp enum, worker, reconcile, pause rule, pending clear, §4 detecting and tap step 3, §7 order tests and negative controls, §9 Q14 | A clear's first phase is `phase=clearing`, distinct from a write's `pending`. `clearing` is never offered at restore; `cloud_backup_read_verified` refuses it by itself. With a local key the next probe finishes the clear or writes over it; with no local key it finishes the clear (put to the owner). A write for another id may overwrite a `clearing` state without acknowledgement. New order tests and a negative control |
| CR11 removal wording promised more than this phone's backup | §6 copy, notes, other dialogs, §3 new key, §7 U0 leg 10 and D5 | Every removal string now names "this phone's Google backup" (InfoHint detail, off after on, both removing rows, the guard warning, the replace dialog, "Use a different key…"); "for good" dropped. A note explains why. U0 leg 10 measures removal across backup sets; the wording stays limited whatever it finds |
| CR12 cached stamp in `activate_restored` regressed Apple | §3 never on the shell thread, §4 the tap step 7, §7 launch path and restore tests | Apple keeps its direct `is_synced` read there, publishes it into the cached stamp, and a boot stamp queued earlier never overwrites it. Planned test: a restored local-only key on an iCloud-signed-in device never shows on, with the boot stamp landing before or after |
| CR13 phase-3 timeout: clear in the job, or leave for the reconcile | §3 the reconcile rule and Writes, §5 Kotlin class, §7 order tests | Chosen: an error is a failure (clear in the same job, intent off); a timeout at any phase of a write or clear stops the job with what landed, keeps the intent, and the next probe settles it. Order tests cover a timeout at each phase, both outcomes of phase 3 |
| CR14 tombstone writes for users who never opted in | §2 a missing state entry, §3 the reconcile rule, §3 the intent, §7 intent tests | A missing state entry already counts as cleared (a key entry is never written without a state entry first). Counted test: an upgrader, with intent missing and with intent off, makes zero `storeBytes` calls |
| CR15 a second replace ask after "Use a different key…" | §3 one serialized backup worker, §3 a pending acknowledged clear, §4 tap step 3, §7 "Use a different key…" tests | The write job settles a recorded pending clear for X first, then writes; no replace confirm. The record is not turned into an `ack_replace`. A settle that times out or errors stops the job, keeps the intent, and retries. Also closed: an id named by a pending clear is never offered at Welcome and never read, so a restore cannot bring it back |
| CR16 the plan reverses a recorded decision | Where things stand, §9 Q13, §10 U6 and order | Named as a reversal of the owner's recorded 2026-09-11 decision in the play manifest; nothing is built until the owner confirms. U6 rewrites the play manifest comment and adds one to the native manifest |
| CR17 CR3's note read the key entry | This table, CR3 row | Fixed to match §3 and X1: decided from the state entry alone |
| CR18 status line counted three rounds | Status line, this table's header | Five rounds, with the round numbering stated |

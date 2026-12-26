//! Where Android reports a wrapping key is kept, and which secure hardware a
//! NEW key is asked for (steps 1 and 2 of
//! `plans/PLAN-graffito-android-keystore-hardening.md`).
//!
//! Platform-independent like `outcome`: `android.rs` compiles only for
//! Android, so the decisions live here, where host tests run them, and the
//! Android backend calls them rather than restating them.
//!
//! The level is what the OS reports about its own key, not something this app
//! verifies. A level that cannot be read is [`SecurityLevel::Unknown`]; it
//! never fails a load or a store.
//!
//! | StrongBox attempt for a new key | what happens | `strongbox=` in the log |
//! |---|---|---|
//! | key made, probe text sealed and opened | used | `made` |
//! | key made, probe failed | replaced by one made in the TEE | `probe-failed` |
//! | `StrongBoxUnavailableException` | one retry in the TEE | `unavailable` |
//! | any other `ProviderException` | one retry in the TEE | `provider-error` |
//! | anything else | the store fails, no retry | none |
//! | API level below 28, no StrongBox API | made in the TEE | `not-offered` |
//! | not tried: a blob is saved and its key is gone | made in the TEE | `saved-blob` |
//!
//! INVARIANT: a StrongBox key can sit next to a blob only after it passed a
//! probe or sealed that blob. A store takes a key it finds next to a blob
//! without a probe (it may be the only one that opens the blob), so an
//! unproven one must never get there, a process that dies half way included:
//!
//! | blob saved | key under the alias | the store ([`plan_key`]) |
//! |---|---|---|
//! | no | no | the StrongBox attempt above |
//! | no | yes | it protects nothing: probed, and replaced by a TEE key if that fails |
//! | yes | yes | used as it is, never probed, never replaced |
//! | yes | no | a TEE key, with no StrongBox attempt |

//! THE KEY NEEDS THE PHONE UNLOCKED (step 3 of that plan; [`unlocked_only`]).
//! A new key of a wallet is first asked for with
//! `setUnlockedDeviceRequired(true)`, in the order of the first table. A key made
//! that way is always probed, in the TEE too. What follows:
//!
//! | the attempt | what happens | `unlocked-only=` in the log |
//! |---|---|---|
//! | key made, probe text sealed and opened | used | `yes` |
//! | the Keystore says locked, the phone says it is not (just unlocked) | the attempt again, for about 2 s, then the next row | as it ends |
//! | anything else failed | the first table once more, without the flag: the key every earlier build made | `refused` |
//! | the phone is locked | the store fails with `KEY_LOCKED`; no other key is made, and one just made for an alias that had none is deleted | none |
//! | another account, or below API 36 | not attempted, `setUnlockedDeviceRequired` is not called | none |
//!
//! An existing key is never made again to get the flag: a wallet saved over an
//! older one keeps that one's key.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::outcome::account_class;

/// `KeyInfo.getSecurityLevel()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityLevel {
    /// A separate secure chip.
    StrongBox,
    /// The trusted execution environment.
    Tee,
    /// Secure hardware of a kind the OS does not name.
    UnknownSecure,
    /// No secure hardware.
    Software,
    /// Not reported: below API 31, never read, or the read failed.
    Unknown,
}

impl SecurityLevel {
    /// From a `KeyProperties.SECURITY_LEVEL_*` constant; a value this build
    /// does not know is `Unknown`.
    pub fn from_key_properties(v: i32) -> Self {
        match v {
            2 => SecurityLevel::StrongBox,
            1 => SecurityLevel::Tee,
            0 => SecurityLevel::Software,
            -1 => SecurityLevel::UnknownSecure,
            _ => SecurityLevel::Unknown,
        }
    }

    /// The `KeyProperties.SECURITY_LEVEL_*` constant.
    fn key_properties(self) -> i32 {
        match self {
            SecurityLevel::StrongBox => 2,
            SecurityLevel::Tee => 1,
            SecurityLevel::Software => 0,
            SecurityLevel::UnknownSecure => -1,
            SecurityLevel::Unknown => -2,
        }
    }

    /// The word used in the `cb:` log line.
    pub fn as_str(self) -> &'static str {
        match self {
            SecurityLevel::StrongBox => "strongbox",
            SecurityLevel::Tee => "tee",
            SecurityLevel::UnknownSecure => "unknown_secure",
            SecurityLevel::Software => "software",
            SecurityLevel::Unknown => "unknown",
        }
    }
}

/// The first Android version on which a key that needs the phone unlocked was
/// seen to outlive the removal of the screen lock. API 34 destroys such a key
/// then, without an error; API 35 is not measured. Emulators only
/// (`reports/ANDROID-KEYSTORE-LOCK-REMOVAL-2026-12-25.md`).
const API_UNLOCKED_ONLY: i32 = 36;

/// Is a NEW key for `account` asked for with `setUnlockedDeviceRequired(true)`?
/// The one place that decides: the wallet's seed and the saved quantum key, not
/// the node login, on Android versions where it is known to be safe.
pub fn unlocked_only(account: &str, sdk: i32) -> bool {
    sdk >= API_UNLOCKED_ONLY && matches!(account_class(account), "seed" | "quantum")
}

/// The `cb:` line a successful store or load logs. Account class only.
pub fn level_log_line(account: &str, level: SecurityLevel) -> String {
    format!("cb: keystore level={} account={}", level.as_str(), account_class(account))
}

/// The last level read for the seed's key in this process. Reading it back is
/// an atomic load, never a Keystore call, so any thread may ask.
pub struct SeedLevel(AtomicI32);

impl SeedLevel {
    pub const fn new() -> Self {
        SeedLevel(AtomicI32::new(-2)) // Unknown
    }

    /// Keep `level` if `account` is the seed. `Unknown` does not replace a
    /// known level: one failed read must not take the warning down while the
    /// key is the same (a new or deleted key goes through [`Self::forget`]).
    pub fn record(&self, account: &str, level: SecurityLevel) {
        if account_class(account) == "seed" && level != SecurityLevel::Unknown {
            self.0.store(level.key_properties(), Ordering::Relaxed);
        }
    }

    /// The seed's key was replaced or deleted: what was read no longer holds.
    pub fn forget(&self, account: &str) {
        if account_class(account) == "seed" {
            self.0.store(SecurityLevel::Unknown.key_properties(), Ordering::Relaxed);
        }
    }

    pub fn get(&self) -> SecurityLevel {
        SecurityLevel::from_key_properties(self.0.load(Ordering::Relaxed))
    }

    /// Only a level that positively says "software" is degraded; one that was
    /// not reported is not.
    pub fn degraded(&self) -> bool {
        self.get() == SecurityLevel::Software
    }
}

impl Default for SeedLevel {
    fn default() -> Self {
        Self::new()
    }
}

/// How `generateKey` failed when StrongBox was asked for, by exception CLASS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenerateFault {
    /// `android.security.keystore.StrongBoxUnavailableException`.
    StrongBoxUnavailable,
    /// Any other `java.security.ProviderException`.
    Provider,
    /// The phone is locked: no key is made in place of the one asked for.
    Locked,
    /// Another exception, or a JNI failure with none pending.
    Other,
}

/// How a new key came to be made where it was; the word in the log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrongBoxResult {
    /// Made in StrongBox, and it passed the probe.
    Made,
    /// Made in StrongBox, or left under the alias with no blob, but it could
    /// not seal and open the probe text.
    ProbeFailed,
    Unavailable,
    ProviderError,
    NotOffered,
    /// Not tried: a blob is saved whose key is gone ([`KeyPlan::TeeOnly`]).
    SavedBlob,
}

impl StrongBoxResult {
    pub fn as_str(self) -> &'static str {
        match self {
            StrongBoxResult::Made => "made",
            StrongBoxResult::ProbeFailed => "probe-failed",
            StrongBoxResult::Unavailable => "unavailable",
            StrongBoxResult::ProviderError => "provider-error",
            StrongBoxResult::NotOffered => "not-offered",
            StrongBoxResult::SavedBlob => "saved-blob",
        }
    }

    /// Must a key be made in the TEE? Everything but a working StrongBox key.
    pub fn needs_tee_key(self) -> bool {
        self != StrongBoxResult::Made
    }
}

/// What a store does about its key; the table is in the module doc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPlan<K> {
    /// Seal with it. It may be the only key that opens the saved blob.
    Use(K),
    /// It protects nothing and nothing says it works: probe it first.
    ProbeFirst(K),
    StrongBoxThenTee,
    TeeOnly,
}

/// `existing` is the key the lookup positively found (or found absent), and
/// `blob_saved` is what [`blob_saved`] said.
pub fn plan_key<K>(blob_saved: bool, existing: Option<K>) -> KeyPlan<K> {
    match (blob_saved, existing) {
        (true, Some(key)) => KeyPlan::Use(key),
        (false, Some(key)) => KeyPlan::ProbeFirst(key),
        (false, None) => KeyPlan::StrongBoxThenTee,
        (true, None) => KeyPlan::TeeOnly,
    }
}

/// Is a blob saved at `path`? `false` only when the file is positively not
/// there; any other error is an error, and fails the store.
///
/// The folder is synced before "no" is answered: a key is made or replaced on
/// that answer, and a deletion still only in memory could be undone by a
/// power cut, putting the old blob next to an unproven key.
pub fn blob_saved(path: &Path) -> std::io::Result<bool> {
    match std::fs::File::open(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let dir = path.parent().ok_or(e)?;
            std::fs::File::open(dir)?.sync_all()?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// The folder a store or delete works in: the registered one, else the one
/// from the environment. With neither it is an error, never a made-up path
/// where no blob would ever be found.
pub fn blob_dir(registered: Option<PathBuf>, env: Option<PathBuf>) -> Result<PathBuf, String> {
    registered.or(env).filter(|d| d.is_absolute()).ok_or_else(|| "no data directory".to_string())
}

/// One store or delete at a time, whatever the account.
pub struct StoreLock(Mutex<()>);

impl StoreLock {
    pub const fn new() -> Self {
        StoreLock(Mutex::new(()))
    }

    /// Not reentrant. A holder that panicked left nothing in the mutex to be
    /// wrong, so a poisoned lock is taken as it is.
    pub fn hold(&self) -> MutexGuard<'_, ()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for StoreLock {
    fn default() -> Self {
        Self::new()
    }
}

/// What a key just made in StrongBox must seal and open before it is used.
/// Fixed and not secret. Longer than any seed phrase or quantum key we store
/// (215 bytes, host-tested); RPC credentials are typed and have no limit.
pub const PROBE_TEXT: [u8; 1024] = [b'g'; 1024];

/// The verdict on a probed key: `opened` is what decrypting
/// the sealed [`PROBE_TEXT`] gave, `None` if sealing or opening failed.
/// Only for a key just made in StrongBox or one with no blob
/// ([`KeyPlan::ProbeFirst`]): a key next to a blob is never probed.
pub fn after_probe(opened: Option<&[u8]>) -> StrongBoxResult {
    if opened == Some(&PROBE_TEXT[..]) { StrongBoxResult::Made } else { StrongBoxResult::ProbeFailed }
}

/// After a failed StrongBox attempt: `Some` = retry once in the TEE (and log
/// the reason), `None` = the store fails with that error.
pub fn tee_fallback(fault: GenerateFault) -> Option<StrongBoxResult> {
    match fault {
        GenerateFault::StrongBoxUnavailable => Some(StrongBoxResult::Unavailable),
        GenerateFault::Provider => Some(StrongBoxResult::ProviderError),
        GenerateFault::Locked | GenerateFault::Other => None,
    }
}

/// For how long a key that needs the phone unlocked is tried again when the
/// Keystore still says "locked" on a phone that says it is unlocked: it hears of
/// the unlock a little later. A guess, until `KeystoreLevelTest` has measured it.
/// Not longer, because the Slint app stores on the thread that takes its touches,
/// and Android calls it stuck after 5 s; the attempts come on top.
pub const REFUSED_LIMIT: Duration = Duration::from_secs(2);
/// Between two of those attempts.
pub const REFUSED_PAUSE: Duration = Duration::from_millis(200);

/// What follows a failed attempt at a key that needs the phone unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextKey {
    /// None: the store fails with `KEY_LOCKED`.
    Locked,
    /// The same attempt, after [`REFUSED_PAUSE`].
    Again,
    /// One as every earlier build made it, so that a wallet can always be saved.
    AsBefore,
}

/// `refused`: the Keystore said "locked", whatever the phone says (`fault` is
/// `Locked` only when both do). `since`: the time since it first did.
pub fn after_unlocked_only(fault: GenerateFault, refused: bool, since: Duration) -> NextKey {
    match fault {
        GenerateFault::Locked => NextKey::Locked,
        _ if refused && since < REFUSED_LIMIT => NextKey::Again,
        _ => NextKey::AsBefore,
    }
}

/// The `cb:` line for a new key, one per key, once it is really made.
/// `unlocked_only`: whether it needs the phone unlocked; `None` if that was not
/// asked for.
pub fn create_log_line(account: &str, result: StrongBoxResult, unlocked_only: Option<bool>) -> String {
    let flag = match unlocked_only {
        Some(true) => " unlocked-only=yes",
        Some(false) => " unlocked-only=refused",
        None => "",
    };
    format!("cb: keystore create account={} strongbox={}{flag}", account_class(account), result.as_str())
}

/// The `cb:` line when a new key was needed and none could be made.
pub fn create_failed_log_line(account: &str) -> String {
    format!("cb: keystore create-failed account={}", account_class(account))
}

#[cfg(test)]
mod tests {
    use super::*;
    use SecurityLevel as L;

    const LEVELS: [SecurityLevel; 5] = [L::StrongBox, L::Tee, L::UnknownSecure, L::Software, L::Unknown];

    /// The values are `KeyProperties.SECURITY_LEVEL_*` (android.jar, API 36).
    #[test]
    fn levels_map_from_the_key_properties_constants() {
        for (v, want, word) in [
            (2, L::StrongBox, "strongbox"),
            (1, L::Tee, "tee"),
            (0, L::Software, "software"),
            (-1, L::UnknownSecure, "unknown_secure"),
            (-2, L::Unknown, "unknown"),
        ] {
            assert_eq!(L::from_key_properties(v), want);
            assert_eq!(want.key_properties(), v);
            assert_eq!(want.as_str(), word);
        }
        for v in [3, 100, -3, i32::MIN, i32::MAX] {
            assert_eq!(L::from_key_properties(v), L::Unknown, "value {v}");
        }
    }

    #[test]
    fn only_a_software_seed_key_is_degraded() {
        for l in LEVELS {
            let s = SeedLevel::new();
            assert_eq!(s.get(), L::Unknown);
            assert!(!s.degraded(), "nothing read yet");
            s.record("identity-key", l);
            assert_eq!(s.get(), l);
            assert_eq!(s.degraded(), l == L::Software, "{l:?}");
        }
    }

    #[test]
    fn other_accounts_never_touch_the_seed_level() {
        let s = SeedLevel::new();
        for a in ["pq-imported", "rpc-creds-testnet4", "bridge-test-x"] {
            s.record(a, L::Software);
            assert!(!s.degraded(), "{a}");
        }
        s.record("identity-key", L::Software);
        for a in ["pq-imported", "rpc-creds-testnet4", "bridge-test-x"] {
            s.record(a, L::Tee);
            s.forget(a);
            assert!(s.degraded(), "{a}");
        }
    }

    #[test]
    fn an_unreadable_level_keeps_the_known_one_until_the_key_changes() {
        let s = SeedLevel::new();
        s.record("identity-key", L::Software);
        s.record("identity-key", L::Unknown);
        assert!(s.degraded());
        s.record("identity-key", L::Tee);
        assert!(!s.degraded());
        s.record("identity-key", L::Software);
        s.forget("identity-key");
        assert_eq!(s.get(), L::Unknown);
        assert!(!s.degraded());
    }

    #[test]
    fn provider_failures_fall_back_to_the_tee_and_nothing_else_does() {
        assert_eq!(tee_fallback(GenerateFault::StrongBoxUnavailable), Some(StrongBoxResult::Unavailable));
        assert_eq!(tee_fallback(GenerateFault::Provider), Some(StrongBoxResult::ProviderError));
        assert_eq!(tee_fallback(GenerateFault::Locked), None);
        assert_eq!(tee_fallback(GenerateFault::Other), None);
    }

    /// Weaker parameters only when waiting has not helped, or cannot; a phone
    /// that turns out to be locked never gets them.
    #[test]
    fn a_refusal_by_an_unlocked_phone_is_tried_again_for_a_while() {
        use GenerateFault::*;
        let last = REFUSED_LIMIT - Duration::from_millis(1);
        for since in [Duration::ZERO, last, REFUSED_LIMIT, Duration::MAX] {
            assert_eq!(after_unlocked_only(Locked, true, since), NextKey::Locked);
            for fault in [StrongBoxUnavailable, Provider, Other] {
                let again = if since <= last { NextKey::Again } else { NextKey::AsBefore };
                assert_eq!(after_unlocked_only(fault, true, since), again, "{fault:?} {since:?}");
                assert_eq!(after_unlocked_only(fault, false, since), NextKey::AsBefore, "{fault:?} {since:?}");
            }
        }
    }

    /// `android.rs` does not compile here, so by source: a refusal is not taken
    /// for a bad key, on the way to that decision.
    #[test]
    fn android_brings_a_refusal_to_that_decision() {
        let src = include_str!("android.rs");
        let body = |name: &str| src.split(name).nth(1).unwrap().split("\n}\n").next().unwrap();
        let retry = body("fn create_key<'e>(").split("match create_with(env, alias_str, new, false,").next().unwrap();
        for part in [
            "loop {",
            "create_with(env, alias_str, new, true, &mut unproven, generated)",
            "refused_since.get_or_insert_with(Instant::now).elapsed()",
            "after_unlocked_only(failed.fault, failed.refused, since)",
            "NextKey::Locked => return Err(failed.rethrow(env)),",
            "NextKey::Again => std::thread::sleep(REFUSED_PAUSE),",
            "NextKey::AsBefore => break,",
        ] {
            assert_eq!(retry.matches(part).count(), 1, "{part}: {retry}");
        }
        assert!(body("fn probe_key<'e>(").contains("failed.fault == GenerateFault::Locked || (unlocked_only && failed.refused)"));
        let make = body("fn create_with<'e>(");
        assert!(make.contains("Ok(Err(failed)) if unlocked_only && failed.refused => return Err(failed),"));
        assert_eq!(make.matches("*unproven = true; // until its probe has passed").count(), 2);
        assert_eq!(make.matches("probe_key(env, &key, alias_str, unlocked_only)?").count(), 2);
    }

    #[test]
    fn only_a_strongbox_key_that_opens_the_probe_text_is_kept() {
        assert_eq!(after_probe(Some(&PROBE_TEXT[..])), StrongBoxResult::Made);
        let mut wrong = PROBE_TEXT;
        wrong[PROBE_TEXT.len() - 1] ^= 1;
        for opened in [None, Some(&[][..]), Some(&PROBE_TEXT[1..]), Some(&wrong[..])] {
            assert_eq!(after_probe(opened), StrongBoxResult::ProbeFailed);
        }
        assert!(!StrongBoxResult::Made.needs_tee_key());
        use StrongBoxResult::*;
        for r in [ProbeFailed, Unavailable, ProviderError, NotOffered, SavedBlob] {
            assert!(r.needs_tee_key(), "{r:?}");
        }
    }

    /// Throwaway quantum keys, and the longest 24-word phrase (8-letter words).
    #[test]
    fn the_probe_text_is_longer_than_the_secrets_we_store() {
        use app_core::passphrase::MlKemLevel::*;
        let mut longest = 24 * 9 - 1;
        for level in [MlKem512, MlKem768, MlKem1024] {
            let (_, armor) = app_core::pqkeys::generate_native_private(level, &[]).unwrap();
            longest = longest.max(armor.len());
        }
        assert!(PROBE_TEXT.len() > longest, "longest stored secret: {longest} bytes");
    }

    /// Account by SDK. Below 36 nothing is asked for: 34 loses such a key with
    /// the screen lock, 35 is not measured.
    #[test]
    fn only_the_wallets_keys_and_only_from_api_36_need_the_phone_unlocked() {
        for sdk in [i32::MIN, 0, 26, 28, 31, 33, 34, 35, 36, 37, 40] {
            for (account, wallet) in [
                ("identity-key", true), ("pq-imported", true), ("rpc-creds-mainnet", false), ("rpc-creds-testnet4", false),
                ("rpc-creds-identity-key", false), ("bridge-test-level", false), ("identity-key2", false), ("", false),
            ] {
                assert_eq!(unlocked_only(account, sdk), wallet && sdk >= 36, "{account} on {sdk}");
            }
        }
    }

    #[test]
    fn log_lines_name_the_class_not_the_account() {
        assert_eq!(level_log_line("identity-key", L::Tee), "cb: keystore level=tee account=seed");
        assert_eq!(level_log_line("pq-imported", L::StrongBox), "cb: keystore level=strongbox account=quantum");
        assert_eq!(level_log_line("rpc-creds-testnet4", L::Software), "cb: keystore level=software account=rpc");
        assert_eq!(create_log_line("identity-key", StrongBoxResult::Made, None), "cb: keystore create account=seed strongbox=made");
        assert_eq!(create_log_line("rpc-creds-testnet4", StrongBoxResult::Unavailable, None), "cb: keystore create account=rpc strongbox=unavailable");
        assert_eq!(create_log_line("pq-imported", StrongBoxResult::ProviderError, None), "cb: keystore create account=quantum strongbox=provider-error");
        assert_eq!(create_log_line("identity-key", StrongBoxResult::ProbeFailed, None), "cb: keystore create account=seed strongbox=probe-failed");
        assert_eq!(create_log_line("x", StrongBoxResult::NotOffered, None), "cb: keystore create account=other strongbox=not-offered");
        assert_eq!(create_log_line("identity-key", StrongBoxResult::SavedBlob, None), "cb: keystore create account=seed strongbox=saved-blob");
        assert_eq!(create_log_line("identity-key", StrongBoxResult::Unavailable, Some(true)), "cb: keystore create account=seed strongbox=unavailable unlocked-only=yes");
        assert_eq!(create_log_line("pq-imported", StrongBoxResult::Unavailable, Some(false)), "cb: keystore create account=quantum strongbox=unavailable unlocked-only=refused");
        assert_eq!(create_failed_log_line("identity-key"), "cb: keystore create-failed account=seed");
        assert_eq!(create_failed_log_line("rpc-creds-testnet4"), "cb: keystore create-failed account=rpc");
    }

    #[test]
    fn a_key_next_to_a_blob_is_used_and_one_without_is_probed() {
        assert_eq!(plan_key(true, Some(7)), KeyPlan::Use(7));
        assert_eq!(plan_key(false, Some(7)), KeyPlan::ProbeFirst(7));
    }

    /// The process could die before the probe, and the next store would find
    /// that key next to the blob and use it.
    #[test]
    fn no_strongbox_key_is_made_next_to_a_blob() {
        assert_eq!(plan_key::<()>(true, None), KeyPlan::TeeOnly);
        assert_eq!(plan_key::<()>(false, None), KeyPlan::StrongBoxThenTee);
    }

    #[test]
    fn only_a_file_that_is_not_there_counts_as_no_blob() {
        let dir = std::env::temp_dir().join(format!("graffito-blob-saved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let blob = dir.join("kc-x.bin");
        assert!(!blob_saved(&blob).unwrap());
        std::fs::write(&blob, b"").unwrap();
        assert!(blob_saved(&blob).unwrap(), "an empty file is there");
        assert!(blob_saved(&blob.join("below-a-file")).is_err());
        assert!(blob_saved(&dir.join("no-folder").join("kc-x.bin")).is_err());
        let endless = dir.join("loop");
        std::os::unix::fs::symlink(&endless, &endless).unwrap();
        assert!(blob_saved(&endless).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_store_without_a_data_directory_is_an_error() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(blob_dir(p("/a"), p("/b")).unwrap(), PathBuf::from("/a"));
        assert_eq!(blob_dir(None, p("/b")).unwrap(), PathBuf::from("/b"));
        for env in [None, p(""), p("."), p("files")] {
            assert!(blob_dir(None, env.clone()).is_err(), "{env:?}");
        }
    }

    #[test]
    fn the_store_lock_excludes_and_survives_a_panic() {
        let lock = StoreLock::new();
        let inside = AtomicI32::new(0);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..50 {
                        let _held = lock.hold();
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0, "two holders");
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
        std::thread::scope(|s| {
            let died = s.spawn(|| {
                let _held = lock.hold();
                panic!("while holding the lock");
            });
            assert!(died.join().is_err());
        });
        assert!(lock.0.is_poisoned());
        drop(lock.hold());
    }
}

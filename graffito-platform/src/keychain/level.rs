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

use std::sync::atomic::{AtomicI32, Ordering};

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
    /// Another exception, or a JNI failure with none pending.
    Other,
}

/// How a new key came to be made where it was; the word in the log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrongBoxResult {
    /// Made in StrongBox, and it passed the probe.
    Made,
    /// Made in StrongBox, but it could not seal and open the probe text.
    ProbeFailed,
    Unavailable,
    ProviderError,
    NotOffered,
}

impl StrongBoxResult {
    pub fn as_str(self) -> &'static str {
        match self {
            StrongBoxResult::Made => "made",
            StrongBoxResult::ProbeFailed => "probe-failed",
            StrongBoxResult::Unavailable => "unavailable",
            StrongBoxResult::ProviderError => "provider-error",
            StrongBoxResult::NotOffered => "not-offered",
        }
    }

    /// Must a key be made in the TEE? Everything but a working StrongBox key.
    pub fn needs_tee_key(self) -> bool {
        self != StrongBoxResult::Made
    }
}

/// What a key just made in StrongBox must seal and open before it is used.
/// Fixed and not secret. Longer than any seed phrase or quantum key we store
/// (215 bytes, host-tested); RPC credentials are typed and have no limit.
pub const PROBE_TEXT: [u8; 1024] = [b'g'; 1024];

/// The verdict on a key just made in StrongBox: `opened` is what decrypting
/// the sealed [`PROBE_TEXT`] gave, `None` if sealing or opening failed.
/// Only for such a key: a TEE key or an existing one is never probed.
pub fn after_probe(opened: Option<&[u8]>) -> StrongBoxResult {
    if opened == Some(&PROBE_TEXT[..]) { StrongBoxResult::Made } else { StrongBoxResult::ProbeFailed }
}

/// After a failed StrongBox attempt: `Some` = retry once in the TEE (and log
/// the reason), `None` = the store fails with that error.
pub fn tee_fallback(fault: GenerateFault) -> Option<StrongBoxResult> {
    match fault {
        GenerateFault::StrongBoxUnavailable => Some(StrongBoxResult::Unavailable),
        GenerateFault::Provider => Some(StrongBoxResult::ProviderError),
        GenerateFault::Other => None,
    }
}

/// The `cb:` line for a new key, one per key.
pub fn create_log_line(account: &str, result: StrongBoxResult) -> String {
    format!("cb: keystore create account={} strongbox={}", account_class(account), result.as_str())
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
        assert_eq!(tee_fallback(GenerateFault::Other), None);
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
        for r in [ProbeFailed, Unavailable, ProviderError, NotOffered] {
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

    #[test]
    fn log_lines_name_the_class_not_the_account() {
        assert_eq!(level_log_line("identity-key", L::Tee), "cb: keystore level=tee account=seed");
        assert_eq!(level_log_line("pq-imported", L::StrongBox), "cb: keystore level=strongbox account=quantum");
        assert_eq!(level_log_line("rpc-creds-testnet4", L::Software), "cb: keystore level=software account=rpc");
        assert_eq!(create_log_line("identity-key", StrongBoxResult::Made), "cb: keystore create account=seed strongbox=made");
        assert_eq!(create_log_line("rpc-creds-testnet4", StrongBoxResult::Unavailable), "cb: keystore create account=rpc strongbox=unavailable");
        assert_eq!(create_log_line("pq-imported", StrongBoxResult::ProviderError), "cb: keystore create account=quantum strongbox=provider-error");
        assert_eq!(create_log_line("identity-key", StrongBoxResult::ProbeFailed), "cb: keystore create account=seed strongbox=probe-failed");
        assert_eq!(create_log_line("x", StrongBoxResult::NotOffered), "cb: keystore create account=other strongbox=not-offered");
    }
}

//! "Key lost": what a load does when the wrapped blob is still on disk but the
//! key that wraps it is not (step 0 of
//! `plans/PLAN-graffito-android-keystore-hardening.md`, reviewer finding B4).
//!
//! Before step 0 the Android load path went through `get_or_create_key`: with
//! the Keystore alias gone (device transfer, a Keystore reset, later an
//! auth-bound key after the screen lock is removed) it silently generated a
//! FRESH key, the decrypt failed on the GCM tag, the user saw a generic error,
//! and the fresh key now occupied the alias. A load now never creates a key,
//! and the cases below reach the caller as ONE distinct error, [`KEY_LOST`].
//!
//! This module is platform-independent on purpose: `android.rs` only compiles
//! for Android, so the decision table lives here, where host tests run it, and
//! the Android backend calls it rather than restating it.
//!
//! | blob on disk | alias in Keystore | Java exception (by class)            | outcome            |
//! |--------------|-------------------|--------------------------------------|--------------------|
//! | absent       | any               | any                                  | `NotFound` (as before: `Ok(None)`, no Keystore call) |
//! | present      | absent (or `getKey` null) | none                         | `KeyLost(AliasMissing)` |
//! | present      | present           | `KeyPermanentlyInvalidatedException` | `KeyLost(Invalidated)` |
//! | present      | present           | `UnrecoverableKeyException`          | `KeyLost(Unrecoverable)` |
//! | present      | present           | any other (e.g. `AEADBadTagException`) | `Failed` (generic error, as before) |
//! | present      | present           | none                                 | `Decrypted`        |
//!
//! A bad GCM tag with the alias present stays a generic failure: it can be a
//! damaged blob as well as a wrong key, and a phone that already hit B4 holds
//! a squatter key under the alias, so it lands there too.

/// The error string a load returns when the key is lost. Like `"cancelled"`,
/// it is a sentinel callers compare exactly (see [`is_key_lost`]); it carries
/// no account name and no secret.
pub const KEY_LOST: &str = "keystore-key-lost";

/// Whether a keychain error string is the [`KEY_LOST`] sentinel.
pub fn is_key_lost(err: &str) -> bool {
    err == KEY_LOST
}

/// The Java exception a Keystore call ended with, identified by its CLASS
/// (`IsInstanceOf` on the captured throwable or its causes), never by its
/// message text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeystoreFault {
    /// No exception.
    None,
    /// `android.security.keystore.KeyPermanentlyInvalidatedException`.
    PermanentlyInvalidated,
    /// `java.security.UnrecoverableKeyException`.
    Unrecoverable,
    /// Any other exception, or a JNI failure with none pending.
    Other,
}

/// Why the key counts as lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostReason {
    AliasMissing,
    Invalidated,
    Unrecoverable,
}

impl LostReason {
    /// The word used in the `cb:` log line.
    pub fn as_str(self) -> &'static str {
        match self {
            LostReason::AliasMissing => "alias-missing",
            LostReason::Invalidated => "invalidated",
            LostReason::Unrecoverable => "unrecoverable",
        }
    }
}

/// What a load of one account resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// No blob: nothing saved (`Ok(None)`).
    NotFound,
    /// The blob is there and its key is gone: [`KEY_LOST`].
    KeyLost(LostReason),
    /// Some other failure: the generic error string, as before step 0.
    Failed,
    /// The decrypt went through.
    Decrypted,
}

/// The decision table in the module doc. `alias_present` is false only when
/// the get-only lookup positively reported no key (`containsAlias` false or
/// `getKey` null); a lookup that threw passes `true` with its fault.
pub fn classify_load(blob_present: bool, alias_present: bool, fault: KeystoreFault) -> LoadOutcome {
    if !blob_present {
        return LoadOutcome::NotFound;
    }
    if !alias_present {
        return LoadOutcome::KeyLost(LostReason::AliasMissing);
    }
    match fault {
        KeystoreFault::None => LoadOutcome::Decrypted,
        KeystoreFault::PermanentlyInvalidated => LoadOutcome::KeyLost(LostReason::Invalidated),
        KeystoreFault::Unrecoverable => LoadOutcome::KeyLost(LostReason::Unrecoverable),
        KeystoreFault::Other => LoadOutcome::Failed,
    }
}

/// The account CLASS for log lines: `seed` (`identity-key`), `quantum`
/// (`pq-imported`), `rpc` (`rpc-creds-<network>`), else `other`. Never the
/// account name itself in a log.
pub fn account_class(account: &str) -> &'static str {
    match account {
        "identity-key" => "seed",
        "pq-imported" => "quantum",
        a if a.starts_with("rpc-creds-") => "rpc",
        _ => "other",
    }
}

/// The `cb:` line a lost key logs (one per detection).
pub fn key_lost_log_line(account: &str, reason: LostReason) -> String {
    format!("cb: keystore key-lost account={} reason={}", account_class(account), reason.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeystoreFault as F;

    const FAULTS: [KeystoreFault; 4] = [F::None, F::PermanentlyInvalidated, F::Unrecoverable, F::Other];

    #[test]
    fn the_table() {
        assert_eq!(classify_load(true, false, F::None), LoadOutcome::KeyLost(LostReason::AliasMissing));
        assert_eq!(classify_load(true, true, F::PermanentlyInvalidated), LoadOutcome::KeyLost(LostReason::Invalidated));
        assert_eq!(classify_load(true, true, F::Unrecoverable), LoadOutcome::KeyLost(LostReason::Unrecoverable));
        assert_eq!(classify_load(true, true, F::None), LoadOutcome::Decrypted);
    }

    /// Negative controls: a blob that is not there is never "key lost"
    /// whatever the Keystore says, and an unrelated exception with the alias
    /// present (a bad GCM tag, a provider error) stays the generic failure.
    #[test]
    fn negative_controls() {
        for alias in [false, true] {
            for f in FAULTS {
                assert_eq!(classify_load(false, alias, f), LoadOutcome::NotFound, "alias={alias} fault={f:?}");
            }
        }
        assert_eq!(classify_load(true, true, F::Other), LoadOutcome::Failed);
        assert!(!matches!(classify_load(true, true, F::Other), LoadOutcome::KeyLost(_)));
    }

    #[test]
    fn sentinel_is_exact() {
        assert!(is_key_lost(KEY_LOST));
        assert!(!is_key_lost("cancelled"));
        assert!(!is_key_lost(""));
        // A generic error that merely mentions it is not the state.
        assert!(!is_key_lost(&format!("{KEY_LOST} :: java exception")));
    }

    #[test]
    fn log_line_names_the_class_not_the_account() {
        assert_eq!(key_lost_log_line("identity-key", LostReason::AliasMissing), "cb: keystore key-lost account=seed reason=alias-missing");
        assert_eq!(key_lost_log_line("pq-imported", LostReason::Invalidated), "cb: keystore key-lost account=quantum reason=invalidated");
        let l = key_lost_log_line("rpc-creds-testnet4", LostReason::Unrecoverable);
        assert_eq!(l, "cb: keystore key-lost account=rpc reason=unrecoverable");
        assert!(!l.contains("testnet4"));
        assert_eq!(account_class("bridge-test-x"), "other");
    }
}

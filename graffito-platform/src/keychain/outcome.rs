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
//! "Key lost" is only ever POSITIVELY established: its message tells the
//! user to restore, and Welcome's create/import then overwrites a blob that
//! might still open. Anything ambiguous is `Failed`, which keeps the
//! "Continue with saved key" door for a retry.
//!
//! | blob on disk | `getKey` (no `containsAlias` pre-check) | Java exception (by class, cause chain searched) | outcome |
//! |---|---|---|---|
//! | absent  | not called | none | `NotFound` (as before: `Ok(None)`, no Keystore call) |
//! | present | null (KEY_NOT_FOUND) | none | `KeyLost(AliasMissing)` |
//! | present | any | `KeyPermanentlyInvalidatedException` anywhere in the chain | `KeyLost(Invalidated)` |
//! | present | any | `android.security.KeyStoreException` with the number `ERROR_USER_AUTHENTICATION_REQUIRED` in the chain | `Locked`: [`KEY_LOCKED`], try again after unlocking |
//! | present | throws | `UnrecoverableKeyException` with neither in its chain | `Failed` (generic error, door stays) |
//! | present | any | any other (e.g. `AEADBadTagException`) | `Failed` (generic error, as before) |
//! | present | key | none | `Decrypted` |
//!
//! Why `UnrecoverableKeyException` alone is not "lost" (Keystore2 behaviour as
//! recalled in review, NOT verified against AOSP source): `getKey` returns
//! null only for KEY_NOT_FOUND and throws `UnrecoverableKeyException` for
//! every other keystore error, transient ones included; and `containsAlias`
//! returns false on ANY error, which is why loads do not consult it.
//!
//! "Locked" is how a key made with `setUnlockedDeviceRequired(true)`
//! (`super::level::unlocked_only`) answers while the phone is locked: the key
//! is there and opens the blob again after the unlock. Android does not flag
//! the error as transient, so it is told by its number.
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

/// The error string of a load or store that the phone's lock refused. A
/// sentinel like [`KEY_LOST`], and the opposite of it: the key and the blob are
/// both as they were, and the same call works after the phone is unlocked.
pub const KEY_LOCKED: &str = "the phone is locked";

/// Whether a load gave no key only because nobody has unlocked it: the prompt
/// was refused, or the phone is locked. The saved key is still there, and
/// trying again is all there is to do.
pub fn is_not_unlocked(err: &str) -> bool {
    err == crate::presence::CANCELLED || err == KEY_LOCKED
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
    /// `android.security.KeyStoreException` in the chain whose
    /// `getNumericErrorCode()` is `ERROR_USER_AUTHENTICATION_REQUIRED`. Our keys
    /// are not auth-bound, so the phone's lock is what it asks for.
    Locked,
    /// `java.security.UnrecoverableKeyException` with neither of the two above
    /// in its cause chain. Ambiguous
    /// (transient keystore errors throw it too), so NOT "key lost".
    Unrecoverable,
    /// Any other exception, or a JNI failure with none pending.
    Other,
}

/// Why the key counts as lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostReason {
    /// `getKey` returned null (KEY_NOT_FOUND).
    AliasMissing,
    /// `KeyPermanentlyInvalidatedException`, directly or as a cause.
    Invalidated,
}

impl LostReason {
    /// The word used in the `cb:` log line.
    pub fn as_str(self) -> &'static str {
        match self {
            LostReason::AliasMissing => "alias-missing",
            LostReason::Invalidated => "invalidated",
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
    /// The phone is locked and the key needs it unlocked: [`KEY_LOCKED`].
    Locked,
    /// Some other failure: the generic error string, as before step 0.
    Failed,
    /// The decrypt went through; for a look without a decrypt
    /// ([`load_behind_prompt`]), the key was found.
    Decrypted,
}

/// The decision table in the module doc. `alias_present` is false only when
/// the get-only lookup positively reported no key (`getKey` returned null);
/// a lookup that threw passes `true` with its fault.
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
        KeystoreFault::Locked => LoadOutcome::Locked,
        // Ambiguous: also every transient keystore error. Never "lost".
        KeystoreFault::Unrecoverable => LoadOutcome::Failed,
        KeystoreFault::Other => LoadOutcome::Failed,
    }
}

/// A load behind the system prompt. `look` runs first, without a prompt: when it
/// proves that there is nothing to open (no blob, or its key is gone), that is
/// the answer and nobody is asked. Every other outcome asks, also a look that
/// failed: it proves nothing. `read` runs only after `ask` passed.
pub fn load_behind_prompt<T>(
    account: &str,
    look: impl FnOnce() -> LoadOutcome,
    ask: impl FnOnce() -> Result<(), String>,
    read: impl FnOnce() -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    match look() {
        LoadOutcome::NotFound => return Ok(None),
        LoadOutcome::KeyLost(reason) => {
            eprintln!("{}", key_lost_log_line(account, reason));
            return Err(KEY_LOST.to_string());
        }
        LoadOutcome::Locked | LoadOutcome::Failed | LoadOutcome::Decrypted => {}
    }
    ask()?;
    read()
}

/// Whether a new store needs the key of the saved item deleted first: only when that
/// key is positively invalidated for good. A key that is gone needs nothing, and
/// every other answer may leave a key that still opens the item.
pub fn key_has_to_go(outcome: LoadOutcome) -> bool {
    outcome == LoadOutcome::KeyLost(LostReason::Invalidated)
}

/// Delete a saved item: its key first, then the file. A key that could not be
/// deleted is the error, and the file is not touched. A file that is not there is
/// deleted already.
pub fn delete_key_then_file(
    key: impl FnOnce() -> Result<(), String>,
    file: impl FnOnce() -> std::io::Result<()>,
) -> Result<(), String> {
    key()?;
    match file() {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("remove blob: {}", e.kind())),
        _ => Ok(()),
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

/// The `cb:` line when the phone's lock refused a load or a store.
pub fn key_locked_log_line(account: &str) -> String {
    format!("cb: keystore locked account={}", account_class(account))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key first, checked; the file only after it.
    #[test]
    fn a_delete_that_fails_leaves_the_file() {
        use std::io::{Error, ErrorKind};
        let deleted = std::cell::Cell::new(false);
        let file = || {
            deleted.set(true);
            Ok(())
        };
        assert_eq!(delete_key_then_file(|| Err("no".into()), file), Err("no".into()));
        assert!(!deleted.get(), "the file went although its key is still there");
        let key = || {
            assert!(!deleted.get(), "the file went before its key");
            Ok(())
        };
        assert_eq!(delete_key_then_file(key, file), Ok(()));
        assert!(deleted.get());
        assert_eq!(delete_key_then_file(|| Ok(()), || Err(Error::from(ErrorKind::NotFound))), Ok(()));
        assert!(delete_key_then_file(|| Ok(()), || Err(Error::from(ErrorKind::PermissionDenied))).is_err());
    }

    /// Every other answer may come from a key that still opens the item.
    #[test]
    fn only_an_invalidated_key_is_deleted_before_a_store() {
        assert!(key_has_to_go(LoadOutcome::KeyLost(LostReason::Invalidated)));
        for keep in [
            LoadOutcome::KeyLost(LostReason::AliasMissing),
            LoadOutcome::NotFound,
            LoadOutcome::Locked,
            LoadOutcome::Failed,
            LoadOutcome::Decrypted,
        ] {
            assert!(!key_has_to_go(keep), "{keep:?}");
        }
    }
    use KeystoreFault as F;

    const FAULTS: [KeystoreFault; 5] = [F::None, F::PermanentlyInvalidated, F::Locked, F::Unrecoverable, F::Other];

    #[test]
    fn the_table() {
        assert_eq!(classify_load(true, false, F::None), LoadOutcome::KeyLost(LostReason::AliasMissing));
        assert_eq!(classify_load(true, true, F::PermanentlyInvalidated), LoadOutcome::KeyLost(LostReason::Invalidated));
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
        // A bare UnrecoverableKeyException is ambiguous (transient keystore
        // errors throw it too): a generic failure, never "lost", so Welcome
        // keeps the retry door and nothing invites overwriting the blob.
        assert_eq!(classify_load(true, true, F::Unrecoverable), LoadOutcome::Failed);
    }

    /// Locked is its own answer: never lost, never missing, never a sentinel of
    /// another state.
    #[test]
    fn locked_is_neither_lost_nor_missing() {
        assert_eq!(classify_load(true, true, F::Locked), LoadOutcome::Locked);
        assert!(!is_key_lost(KEY_LOCKED));
        for (err, not_unlocked) in [(KEY_LOCKED, true), ("cancelled", true), (KEY_LOST, false), ("", false), ("java exception", false)] {
            assert_eq!(is_not_unlocked(err), not_unlocked, "{err}");
        }
        assert!(!is_not_unlocked(&format!("{KEY_LOCKED} :: x")));
        assert_eq!(key_locked_log_line("identity-key"), "cb: keystore locked account=seed");
        assert_eq!(key_locked_log_line("rpc-creds-testnet4"), "cb: keystore locked account=rpc");
    }

    /// Nothing to open: no prompt and no read. Anything else, also a look that
    /// failed, asks first and reads only after a pass.
    #[test]
    fn a_prompt_is_shown_only_for_something_that_may_open() {
        for blob in [false, true] {
            for alias in [false, true] {
                for f in FAULTS {
                    for passes in [false, true] {
                        let look = classify_load(blob, alias, f);
                        let steps = std::cell::RefCell::new(Vec::new());
                        let r = load_behind_prompt(
                            "bridge-test-x",
                            || look,
                            || {
                                steps.borrow_mut().push("ask");
                                if passes { Ok(()) } else { Err("cancelled".into()) }
                            },
                            || {
                                steps.borrow_mut().push("read");
                                Ok(Some("text"))
                            },
                        );
                        let lost = !alias || f == F::PermanentlyInvalidated;
                        let (want, ran): (Result<Option<&str>, String>, &[&str]) = match (blob, lost, passes) {
                            (false, ..) => (Ok(None), &[]),
                            (true, true, _) => (Err(KEY_LOST.into()), &[]),
                            (true, false, false) => (Err("cancelled".into()), &["ask"]),
                            (true, false, true) => (Ok(Some("text")), &["ask", "read"]),
                        };
                        assert_eq!((r, &steps.borrow()[..]), (want, ran), "blob={blob} alias={alias} {f:?} {passes}");
                    }
                }
            }
        }
    }

    /// `android.rs` does not compile here, so by source: its gated reads go
    /// through the function above, and the look before the prompt makes no key
    /// and decrypts nothing.
    #[test]
    fn androids_gated_reads_look_before_they_ask() {
        let src = include_str!("android.rs");
        let body = |name: &str| src.split(name).nth(1).unwrap().split("\n}\n").next().unwrap();
        let gated = body("pub fn load_secret_gated(");
        for part in ["load_behind_prompt(", "|| look_for_key(account)", "|| user_presence_check(prompt)", "|| load_secret_protected(account, prompt)"] {
            assert!(gated.contains(part), "{part}: {gated}");
        }
        assert!(body("pub fn reveal_secret(").contains("load_secret_gated(account, prompt)"));
        assert_eq!(src.matches("user_presence_check(prompt)").count(), 1, "no other way to the prompt");
        let look = body("fn look_for_key(");
        assert!(look.contains("load_key("));
        for never in ["decrypt(", "load_secret", "key_for_store(", "create_key(", "containsAlias", "fs::"] {
            assert!(!look.contains(never), "{never}: {look}");
        }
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
        let l = key_lost_log_line("rpc-creds-testnet4", LostReason::AliasMissing);
        assert_eq!(l, "cb: keystore key-lost account=rpc reason=alias-missing");
        assert!(!l.contains("testnet4"));
        assert_eq!(account_class("bridge-test-x"), "other");
    }
}

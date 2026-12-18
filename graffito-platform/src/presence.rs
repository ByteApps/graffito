//! The user-presence hook slot (Android keychain gate), kept free of Android
//! types so its ownership rule is testable on any host.
//!
//! One slot per process, like the one-app-per-process driver slot. An app
//! installs a hook and gets back an ownership token; it may clear the slot
//! only while the slot still holds THAT hook, so a late shutdown or drop of
//! an old app can never remove the hook a newer app installed.

use std::sync::{Arc, Mutex};

/// `Ok(())` = the user was verified, `Err(msg)` = refused.
pub type UserPresenceHook = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// The error a refused presence prompt reports — the same word Apple's
/// gate returns (`keychain/apple.rs`: `LAContext` reply `false`,
/// `errSecUserCanceled`). The shell matches it literally (`Err(e) if e ==
/// "cancelled"`: the reveal, the restore tap, the deferred unlock), so a
/// refusal on Android takes the same quiet "cancelled" branch as on Apple
/// instead of the generic error branch.
pub const CANCELLED: &str = "cancelled";

/// Map a host prompt verdict (`PlatformHost::authenticate`) to the gate's
/// result. A refusal is `Err(CANCELLED)`; the caller decrypts nothing.
pub fn verdict(authenticated: bool) -> Result<(), String> {
    if authenticated {
        Ok(())
    } else {
        Err(CANCELLED.to_string())
    }
}

/// `BiometricBridge.await` codes (`android/biometric/BiometricBridge.java`)
/// plus the Rust side's API-level sentinel.
pub const BRIDGE_SUCCEEDED: i32 = 1;
pub const BRIDGE_API_TOO_OLD: i32 = -1;

/// Map the Activity path's outcome to the gate's result. Only SUCCEEDED
/// verifies; an old API level is a distinct, non-cancel error (there was no
/// prompt to refuse); every other code (cancel, lockout, timeout, error) is
/// a refusal, as Apple's `evaluatePolicy` reply `false` is.
pub fn bridge_outcome(code: i32) -> Result<(), String> {
    match code {
        BRIDGE_SUCCEEDED => Ok(()),
        BRIDGE_API_TOO_OLD => Err("biometric prompt needs Android 9 or newer".into()),
        _ => Err(CANCELLED.to_string()),
    }
}

pub struct PresenceSlot(Mutex<Option<UserPresenceHook>>);

fn same(a: &UserPresenceHook, b: &UserPresenceHook) -> bool {
    Arc::as_ptr(a) as *const () == Arc::as_ptr(b) as *const ()
}

impl PresenceSlot {
    pub const fn new() -> Self {
        PresenceSlot(Mutex::new(None))
    }

    /// Install `hook`, replacing any other. The returned token (a clone of
    /// the hook) is what [`clear_if_owner`](Self::clear_if_owner) needs.
    pub fn install(&self, hook: UserPresenceHook) -> UserPresenceHook {
        *self.0.lock().unwrap() = Some(hook.clone());
        hook
    }

    /// Clear the slot only if it still holds `token`'s hook. True if cleared.
    pub fn clear_if_owner(&self, token: &UserPresenceHook) -> bool {
        let mut g = self.0.lock().unwrap();
        if g.as_ref().is_some_and(|cur| same(cur, token)) {
            *g = None;
            true
        } else {
            false
        }
    }

    pub fn get(&self) -> Option<UserPresenceHook> {
        self.0.lock().unwrap().clone()
    }
}

impl Default for PresenceSlot {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(tag: &'static str) -> UserPresenceHook {
        Arc::new(move |_| if tag == "ok" { Ok(()) } else { Err(tag.to_string()) })
    }

    #[test]
    fn a_stale_owner_cannot_clear_a_newer_apps_hook() {
        let slot = PresenceSlot::new();
        let a = slot.install(hook("ok"));
        let b = slot.install(hook("ok")); // app B replaced A's hook
        assert!(!slot.clear_if_owner(&a), "A's late shutdown removed B's hook");
        assert!(slot.get().is_some());
        assert!(slot.clear_if_owner(&b));
        assert!(slot.get().is_none());
        assert!(!slot.clear_if_owner(&b), "second clear is a no-op");
    }

    /// The shell's cancel branches match this literal; Apple returns it.
    #[test]
    fn a_refusal_reports_the_word_the_shell_matches() {
        assert_eq!(CANCELLED, "cancelled");
        assert_eq!(verdict(true), Ok(()));
        assert_eq!(verdict(false), Err("cancelled".to_string()));
    }

    #[test]
    fn only_a_bridge_success_verifies_and_every_refusal_is_cancelled() {
        assert_eq!(bridge_outcome(BRIDGE_SUCCEEDED), Ok(()));
        // ERROR (3) covers cancel/lockout/no hardware/timeout; 0 and 2 are
        // the bridge's other states — none may verify.
        for code in [0, 2, 3, 99, i32::MIN] {
            assert_eq!(bridge_outcome(code), Err("cancelled".to_string()), "code {code}");
        }
        let old = bridge_outcome(BRIDGE_API_TOO_OLD).unwrap_err();
        assert_ne!(old, CANCELLED, "no prompt was shown, so it is not a cancel");
    }

    /// Both Android gates are `cfg(target_os = "android")`, so no host test
    /// runs them: pin by source that each maps its refusal through this
    /// module and none spells its own refusal string.
    #[test]
    fn both_android_gates_map_their_refusal_through_this_module() {
        let activity = include_str!("keychain/android.rs");
        let hook = include_str!("../../graffito-ffi/src/app.rs");
        let old = concat!("not ", "authenticated\"");
        assert!(activity.contains("crate::presence::bridge_outcome(outcome)"), "Activity gate bypasses bridge_outcome");
        assert!(hook.contains("graffito_platform::presence::verdict(host.authenticate("), "hook bypasses verdict");
        assert!(!activity.contains(old), "Activity gate spells its own refusal");
        assert!(!hook.contains(old), "hook spells its own refusal");
    }
}

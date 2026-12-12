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
}

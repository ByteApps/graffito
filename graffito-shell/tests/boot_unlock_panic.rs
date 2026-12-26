//! The boot auto-unlock panics: the boot check still ends, as a keychain
//! error (fail closed), so a create asks first. See `boot_check_panic/mod.rs`.
#![cfg(feature = "app")]

mod boot_check_panic;

#[test]
fn a_panicking_boot_unlock_fails_closed() {
    let v = boot_check_panic::a_panicked_boot_check_fails_closed(true, "unlock");
    // The line of a key that could not be read, never the panic payload.
    assert_eq!(v.ui.status.as_str(), graffito_shell::copy::SAVED_KEY_UNREAD);
}

//! The boot auto-unlock panics: the boot check still ends, as a keychain
//! error (fail closed), so a create asks first. See `boot_check_panic/mod.rs`.
#![cfg(feature = "app")]

use graffito_shell::app::driver::KEYCHAIN_WORKER_FAILED;

mod boot_check_panic;

#[test]
fn a_panicking_boot_unlock_fails_closed() {
    let v = boot_check_panic::a_panicked_boot_check_fails_closed(true, "unlock");
    // The existing generic keychain-error status, never the panic payload.
    assert_eq!(v.ui.status.as_str(), format!("keychain: {KEYCHAIN_WORKER_FAILED}"));
}

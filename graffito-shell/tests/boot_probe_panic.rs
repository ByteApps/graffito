//! The boot presence probe (auto-unlock off) panics: the boot check still
//! ends, as "found" (fail closed), so a create asks first. See
//! `boot_check_panic/mod.rs`.
#![cfg(feature = "app")]

mod boot_check_panic;

#[test]
fn a_panicking_boot_probe_fails_closed() {
    let v = boot_check_panic::a_panicked_boot_check_fails_closed(false, "probe");
    assert_eq!(v.ui.status.as_str(), "", "the probe has no status of its own");
}

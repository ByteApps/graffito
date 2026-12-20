//! Source contract: the bridge never turns on the shell's panic test seams.
//! `DriverOptions::fail_restore_read` and `fail_boot_key_check` are plain
//! fields that ship in release builds (like `fail_boot`); only the shell's
//! own tests may set them, so the FFI pins both to `false`.

#[test]
fn the_bridge_pins_the_driver_panic_seams_off() {
    let src = include_str!("../src/app.rs");
    for field in ["fail_restore_read", "fail_boot_key_check"] {
        let uses: Vec<&str> = src.lines().map(str::trim).filter(|l| l.starts_with(field)).collect();
        assert_eq!(uses, [format!("{field}: false,").as_str()], "{field}: set exactly once, to false");
    }
}

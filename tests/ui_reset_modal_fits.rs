//! The "Switch identity?" modal says what is lost, and all of it (title to
//! buttons) stays inside the window, also at the largest type scale.
use graffito::{AppWindow, Metrics, Ui};
use i_slint_backend_testing::{ElementHandle, ElementRoot};
use slint::ComponentHandle;

#[test]
fn reset_modal_names_the_quantum_key_and_fits() {
    if std::env::var("SLINT_EMIT_DEBUG_INFO").as_deref() != Ok("1") {
        eprintln!("SKIP: needs SLINT_EMIT_DEBUG_INFO=1");
        return;
    }
    i_slint_backend_testing::init_no_event_loop();
    let app = AppWindow::new().expect("AppWindow");
    let ui = app.global::<Ui>();
    ui.set_show_reset_confirm(true);
    // The largest scale is `platform::TYPE_SCALE_MAX`; the desktop is always 1.0.
    for (w, h, scale) in [(440.0, 620.0, 1.0), (480.0, 780.0, 1.0), (402.0, 874.0, 1.6), (411.0, 915.0, 1.6)] {
        for icloud in [false, true] {
            app.window().set_size(slint::LogicalSize::new(w, h));
            app.global::<Metrics>().set_type_scale(scale);
            ui.set_icloud_backup(icloud);
            slint::platform::update_timers_and_animations();
            let one = |label: &str| {
                let mut found: Vec<ElementHandle> = app
                    .root_element()
                    .query_descendants()
                    .match_predicate({
                        let label = label.to_string();
                        move |e| e.accessible_label().is_some_and(|l| l.contains(&label))
                    })
                    .find_all();
                assert!(!found.is_empty(), "{label:?} is not shown at {w}x{h} scale {scale}");
                found.remove(0)
            };
            one("This returns to onboarding.");
            one("Your notes and funds stay on the chain. Import the same keys with the same account to get them back.");
            one("Back up your recovery phrase or private key, and any quantum key, first. They are deleted from this device for good.");
            let top = one("Switch identity?").absolute_position().y;
            let button = one("Remove key & switch");
            let bottom = button.absolute_position().y + button.size().height;
            eprintln!("{w}x{h} scale {scale} icloud {icloud}: {top}..{bottom}");
            assert!(top >= 0.0 && bottom <= h, "{w}x{h} scale {scale} icloud {icloud}: {top}..{bottom}");
        }
    }
}

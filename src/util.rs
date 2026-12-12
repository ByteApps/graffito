//! Slint-side helpers (camera preview, scan overlay, safe-area / type-scale
//! application). The toolkit-free helpers live in `graffito-shell`.

use crate::*;

/// A per-frame preview closure for [`camera::capture_frames`] — pushes each
/// downscaled frame to the shared `camera-frame` image so the scan overlay
/// shows a live view (QR detection, not the preview, is what's throttled).
pub(crate) fn scan_preview(weak: slint::Weak<AppWindow>) -> impl FnMut(&[u8], u32, u32) {
    move |rgba: &[u8], pw: u32, ph: u32| {
        let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(pw, ph);
        buf.make_mut_bytes().copy_from_slice(rgba);
        let _ = weak.upgrade_in_event_loop(move |w| w.global::<Modals>().set_camera_frame(slint::Image::from_rgba8(buf)));
    }
}

/// Show the shared scan overlay and clear the cancel flag (call on the UI thread
/// before spawning the capture thread).
pub(crate) fn begin_scan(
    st: &Rc<RefCell<State>>,
    weak: &slint::Weak<AppWindow>,
    cancel: &Arc<AtomicBool>,
    hint: &str,
) {
    cancel.store(false, Ordering::Relaxed);
    if let Some(w) = weak.upgrade() {
        let mut s = st.borrow_mut();
        s.sync_in(&w);
        s.view.modals.scan_hint = hint.into();
        s.view.modals.scan_progress = 0.0;
        s.view.ui.scanning = true;
        s.sync_out(&w);
    }
}


/// Push the platform type scale into the UI when it CHANGES — at boot, and
/// from the slow poll after a font-size change: the Android manifest keeps
/// `fontScale` in `configChanges` so the activity is NOT recreated (a
/// recreation re-runs `android_main` inside the same process, which is how
/// the safe-area insets were lost on 2026-09-05), so the new value has to be
/// noticed here instead. Desktop is a no-op (always 1.0).
pub(crate) fn apply_type_scale(win: &AppWindow) {
    let scale = platform::type_scale();
    let m = win.global::<Metrics>();
    if (m.get_type_scale() - scale).abs() > 0.001 {
        println!("cb: type-scale os={:.3} applied={scale:.3}", platform::os_font_scale());
        m.set_type_scale(scale);
        m.set_word_columns(platform::word_columns());
    }
}

/// Read the platform safe-area insets (converting with the window's scale
/// factor) and push them into the UI. Cheap; called on a few startup ticks
/// and a slow rotation poll. No-op on desktop (insets are 0).
pub(crate) fn apply_safe_area(win: &AppWindow, v: &mut graffito_shell::Views) {
    apply_type_scale(win);
    let scale = win.window().scale_factor();
    let (top, bottom) = platform::safe_area_insets(scale);
    // A phone in portrait always has a status bar, so a (0, 0) reading after
    // a real inset was known is the platform not knowing YET (window detached
    // across a background/foreground or activity recreation), never a real
    // layout — keep the last good value rather than sliding the header under
    // the status bar until the next poll succeeds.
    if platform::has_insets() && top <= 0.0 && v.ui.safe_top > 0.0 {
        return;
    }
    if (v.ui.safe_top - top).abs() > 0.5 || (v.ui.safe_bottom - bottom).abs() > 0.5 {
        println!("cb: safe-area top={top:.1} bottom={bottom:.1} scale={scale:.2}");
    }
    v.ui.safe_top = top;
    v.ui.safe_bottom = bottom;
    // Reveal the UI once the inset is known — immediately on desktop (no
    // insets), or as soon as a mobile window reports a real top inset. Until
    // then a splash cover hides the content so it never visibly slides down
    // from under the status bar on cold start.
    if !platform::has_insets() || top > 0.0 {
        v.modals.ready = true;
    }
}

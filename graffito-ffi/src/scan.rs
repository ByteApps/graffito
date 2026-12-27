//! Camera scanning over the bridge. The native layer owns the camera and
//! hands luma frames to a [`ScanSession`]; the session decodes the QR codes
//! (rqrr) and routes the text through the shell's own routing
//! (`graffito_shell::scan`), then posts the result onto the shell thread. The
//! decoded text never crosses back to Kotlin/Swift.
//!
//! Surface and rules: `docs/plans/native-ui-contracts.md`, "Contract
//! additions (scanner)".

use crate::app::{notify, diff_sections, GraffitoApp, Shared};
use graffito_shell::app::driver::ScanLink;
use graffito_shell::app::pending::post;
use graffito_shell::scan::{Fed, Outcome, ScanRouter};
use graffito_shell::{Action, ScanPurpose};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use zeroize::Zeroize;

/// What one frame did to the scan.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ScanStep {
    /// Nothing complete yet; keep sending frames. `progress` is the fraction
    /// of an animated QR reassembled so far (0 for a plain QR).
    Continue { progress: f32 },
    /// The scan completed and its result went into the shell. Stop the camera.
    Done,
    /// The scan cannot complete (cancelled, not open, not supported, a bad
    /// frame). Stop the camera; `reason` is for a log, not for the user.
    Failed { reason: String },
}

/// Frames larger than this per side are refused (a 1280x720 analysis frame is
/// what the native layers send).
pub(crate) const MAX_SIDE: u32 = 4096;

enum Sink {
    /// Real mode: results go to the shell thread.
    Real(ScanLink),
    /// Fixture mode: the resulting action is recorded, the overlay closes.
    Fixture(Arc<Shared>),
}

/// One open scan. Create it with `GraffitoApp::scan_session()` when the
/// scanner screen appears; feed it frames from the camera analysis thread.
#[derive(uniffi::Object)]
pub struct ScanSession {
    purpose: Option<ScanPurpose>,
    router: Mutex<Option<ScanRouter>>,
    sink: Sink,
    /// The scan generation this session belongs to (real mode).
    generation: u64,
    finished: AtomicBool,
    last_progress: Mutex<f32>,
}

impl ScanSession {
    fn refuse(&self, reason: &str) -> ScanStep {
        ScanStep::Failed { reason: reason.to_string() }
    }

    /// The post-decode half, shared by `push_frame` and `inject_scan`.
    fn route(&self, purpose: ScanPurpose, payloads: &[Vec<u8>]) -> ScanStep {
        let mut guard = self.router.lock().unwrap();
        let router = guard.get_or_insert_with(|| ScanRouter::new(purpose));
        let mut progress = *self.last_progress.lock().unwrap();
        for p in payloads {
            match router.feed(p) {
                Err(reason) => return self.refuse(&reason),
                Ok(Fed::Continue(pr)) => progress = progress.max(pr),
                Ok(Fed::Done(outcome)) => {
                    // No scan logs a length: a key's would tell a 12-word
                    // phrase from a 24-word one, or a WIF from an xprv, and
                    // `purpose` is the view's snapshot, so a key QR routed
                    // under a stale public purpose must not leak one either.
                    println!("cb: scan done purpose={}", purpose.log_name());
                    self.finished.store(true, Ordering::SeqCst);
                    self.deliver(purpose, outcome);
                    return ScanStep::Done;
                }
            }
        }
        let mut last = self.last_progress.lock().unwrap();
        if progress > *last {
            *last = progress;
            if let Sink::Real(link) = &self.sink {
                let gen = self.generation;
                let cur = link.generation.clone();
                post(&link.poster, move |s| {
                    if s.view.ui.scanning && cur.load(Ordering::SeqCst) == gen {
                        s.view.modals.scan_progress = progress;
                    }
                });
            }
        }
        ScanStep::Continue { progress: *last }
    }

    fn deliver(&self, purpose: ScanPurpose, outcome: Outcome) {
        match &self.sink {
            Sink::Real(link) => {
                let gen = self.generation;
                let cur = link.generation.clone();
                post(&link.poster, move |s| {
                    // A cancelled or superseded scan drops its result.
                    if !s.view.ui.scanning
                        || s.view.modals.scan_purpose != Some(purpose)
                        || cur.load(Ordering::SeqCst) != gen
                    {
                        return;
                    }
                    outcome.apply(s);
                });
            }
            Sink::Fixture(shared) => {
                let notice = outcome.notice();
                let action: Option<Action> = outcome.into_action();
                let changed = {
                    let mut st = shared.state.lock().unwrap();
                    let mut next = st.views.clone();
                    next.ui.scanning = false;
                    next.modals.scan_purpose = None;
                    if let Some(n) = notice {
                        next.import_key.import_notice = n.into();
                    }
                    let changed = diff_sections(&st.views, &next);
                    st.views = next;
                    if let (true, Some(action)) = (st.record, action) {
                        if st.dispatched.len() == crate::app::DISPATCH_LOG_CAP {
                            st.dispatched.pop_front();
                        }
                        st.dispatched.push_back(action);
                    }
                    changed
                };
                if !changed.is_empty() {
                    notify(shared, changed);
                }
            }
        }
    }
}

/// Decode every QR in a luma frame. `row_stride` may exceed `width`.
pub(crate) fn decode_frame(luma: &[u8], width: u32, height: u32, row_stride: u32) -> Result<Vec<Vec<u8>>, String> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err("bad frame size".into());
    }
    let (w, h, stride) = (width as usize, height as usize, row_stride as usize);
    if stride < w || luma.len() < (h - 1) * stride + w {
        return Err("bad frame buffer".into());
    }
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| luma[y * stride + x]);
    let mut out = Vec::new();
    for grid in prepared.detect_grids() {
        // Room for the largest QR (7089 numeric digits) up front, so a key's
        // bytes are never left behind in a buffer the Vec grew out of.
        let mut payload = Vec::with_capacity(8192);
        if decode_into(&mut payload, |p| grid.decode_to(p).is_ok()) {
            out.push(payload);
        }
    }
    Ok(out)
}

/// Run one grid decode into `payload`. rqrr writes content as it decodes, so
/// a decode that fails part-way can leave part of a key in the buffer: a
/// failed decode wipes it (its whole capacity) before the buffer is dropped.
pub(crate) fn decode_into(payload: &mut Vec<u8>, decode: impl FnOnce(&mut Vec<u8>) -> bool) -> bool {
    let ok = decode(payload);
    if !ok {
        payload.zeroize();
    }
    ok
}

/// Hand a frame's decoded payloads to `f`, then wipe every one of them
/// (whole capacity), whatever the scan's purpose: a public scan pays one
/// memset, which keeps the rule unconditional, like the frame wipe. The wipe
/// runs from a drop guard, so it also runs if `f` panics.
pub(crate) fn use_then_wipe<R>(payloads: &mut [Vec<u8>], f: impl FnOnce(&[Vec<u8>]) -> R) -> R {
    struct Wipe<'a>(&'a mut [Vec<u8>]);
    impl Drop for Wipe<'_> {
        fn drop(&mut self) {
            self.0.iter_mut().for_each(|p| p.zeroize());
        }
    }
    let guard = Wipe(payloads);
    f(guard.0)
}

#[uniffi::export]
impl ScanSession {
    /// Decode one camera frame and route what it holds. `luma` is the Y plane
    /// (one byte per pixel, `row_stride` bytes per row). Safe to call from the
    /// camera analysis thread. After `Done` or `Failed`, stop sending frames.
    pub fn push_frame(&self, luma: Vec<u8>, width: u32, height: u32, row_stride: u32) -> ScanStep {
        // The picture of a key QR is the key: every frame is wiped when this
        // returns, on every path (a public scan pays one memset, which keeps
        // the rule unconditional).
        let luma = zeroize::Zeroizing::new(luma);
        if self.finished.load(Ordering::SeqCst) {
            return ScanStep::Done;
        }
        let Some(purpose) = self.purpose else { return self.refuse("no scan open") };
        if let Sink::Real(link) = &self.sink {
            if !link.is_alive() {
                return self.refuse("stopped");
            }
            if link.cancel.load(Ordering::SeqCst) || link.generation.load(Ordering::SeqCst) != self.generation {
                return self.refuse("cancelled");
            }
        }
        match decode_frame(&luma, width, height, row_stride) {
            Err(e) => self.refuse(&e),
            Ok(mut payloads) => use_then_wipe(&mut payloads, |p| self.route(purpose, p)),
        }
    }
}

#[uniffi::export]
impl GraffitoApp {
    /// Start a scan session for the scan that is open now (`modals().scan_purpose`).
    /// Call it when the scanner screen appears. With no scan open, the
    /// session's first frame answers `Failed`.
    pub fn scan_session(&self) -> Arc<ScanSession> {
        let purpose = self.shared.state.lock().unwrap().views.modals.scan_purpose;
        let (sink, generation) = match &self.real {
            Some(real) => {
                let link = real.scan_link();
                let g = link.generation.load(Ordering::SeqCst);
                (Sink::Real(link), g)
            }
            None => (Sink::Fixture(Arc::clone(&self.shared)), 0),
        };
        Arc::new(ScanSession {
            purpose,
            router: Mutex::new(None),
            sink,
            generation,
            finished: AtomicBool::new(false),
            last_progress: Mutex::new(0.0),
        })
    }

    /// Test hook: route `text` as if the camera had decoded it, for the scan
    /// that is open now. Works in fixture mode and in builds with the
    /// `test-hooks` feature; elsewhere it does nothing and answers `Failed`.
    pub fn inject_scan(&self, text: String) -> ScanStep {
        let allowed = self.real.is_none() || cfg!(feature = "test-hooks");
        if !allowed {
            return ScanStep::Failed { reason: "test hook disabled".into() };
        }
        let session = self.scan_session();
        let Some(purpose) = session.purpose else { return session.refuse("no scan open") };
        let mut payload = [text.into_bytes()];
        let step = session.route(purpose, &payload);
        payload[0].zeroize();
        step
    }
}

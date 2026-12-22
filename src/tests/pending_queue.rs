//! Worker-result queue tests: they drive the real Slint window, so they live
//! with the adapter (the queue itself is in `graffito-shell`).

use crate::*;

/// U5's core claim: FIFO across every kind, not just within one — see
/// [`post`]'s and [`State::apply_pending`]'s doc comments. Three jobs
/// are posted (via the real [`post`], from three separate threads
/// joined before the next is spawned, so push order is deterministic)
/// and must apply in that exact order when `apply_pending` drains the
/// queue. `post` pushes onto [`QUEUE`] synchronously, before it merely
/// SCHEDULES the event-loop invoke (never awaited here), so this
/// asserts the ordering `post`/`apply_pending` provide without
/// depending on Slint's event loop ever running that invoke — this
/// test drives `apply_pending` directly, the same way the real
/// `Ui::apply-pending` callback does.
#[test]
fn apply_pending_runs_jobs_in_fifo_arrival_order() {
    // Serializes against every other test that posts/drains the
    // process-global `QUEUE`/`SCAN_LANE` directly — see
    // `QUEUE_TEST_LOCK`'s own doc comment.
    let _queue_lock = QUEUE_TEST_LOCK.lock().expect("queue test lock");
    i_slint_backend_testing::init_no_event_loop();
    let app = AppWindow::new().expect("AppWindow");
    let weak = app.as_weak();

    let order: std::sync::Arc<std::sync::Mutex<Vec<u32>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));

    // Sequential spawn+join (not three concurrently-running threads):
    // the ordering claim is about PUSH order, not about which thread
    // happens to finish its work first — joining each before the next
    // is spawned pins push order to 0, 1, 2 deterministically.
    for tag in 0..3u32 {
        let o = order.clone();
        let w = weak.clone();
        std::thread::spawn(move || {
            post_via(&w, move |_st| {
                o.lock().expect("order mutex").push(tag);
            });
        })
        .join()
        .expect("post thread");
    }

    let mut st = State::test_stub(
        Network::Regtest,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );
    st.apply_pending(&app);

    assert_eq!(*order.lock().expect("order mutex"), vec![0, 1, 2]);
    // apply_pending must leave the queue empty behind it.
    assert!(QUEUE.lock().expect("pending queue mutex").is_empty());
}


/// Retry path: with the `State` borrowed (a handler parked in a nested
/// modal loop), `apply_pending_try` must not panic, must leave the job
/// queued and the net-busy flag set, and must run both once the borrow
/// is released.
#[test]
fn apply_pending_try_survives_held_borrow_and_retries() {
    let _queue_lock = QUEUE_TEST_LOCK.lock().expect("queue test lock");
    i_slint_backend_testing::init_no_event_loop();
    let app = AppWindow::new().expect("AppWindow");
    let weak = app.as_weak();
    let st = std::rc::Rc::new(std::cell::RefCell::new(State::test_stub(
        Network::Regtest,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    )));
    let ran = std::sync::Arc::new(AtomicBool::new(false));
    let r = ran.clone();
    post_via(&weak, move |_st| r.store(true, Ordering::SeqCst));
    NET_BUSY_PENDING.store(true, Ordering::SeqCst);

    {
        let _held = st.borrow_mut();
        apply_pending_try(&st, &weak); // must not panic
        assert!(!ran.load(Ordering::SeqCst));
        assert_eq!(QUEUE.lock().expect("pending queue mutex").len(), 1);
        assert!(NET_BUSY_PENDING.load(Ordering::SeqCst));
        assert!(RETRY_SCHEDULED.load(Ordering::SeqCst));
    }

    // Borrow released: the 50 ms retry timer applies everything.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(60));
    slint::platform::update_timers_and_animations();
    assert!(ran.load(Ordering::SeqCst));
    assert!(QUEUE.lock().expect("pending queue mutex").is_empty());
    assert!(!NET_BUSY_PENDING.load(Ordering::SeqCst));
    assert!(!RETRY_SCHEDULED.load(Ordering::SeqCst));
    assert_eq!(
        shell_sync::pull_all(&app).ui.net_busy,
        NET_OPS.load(Ordering::SeqCst) > 0
    );
}

const GATE_TEST_MNEMONIC: &str = "abandon abandon abandon abandon abandon abandon abandon \
                                   abandon abandon abandon abandon about";

/// U1 streaming (`plans/PLAN-graffito-history-scaling.md`): admit/drain
/// must balance 1:1 per scan no matter how many pages it took —
/// `apply_refresh_page` (the per-page half) must NEVER touch the
/// scan-gate, only the FINAL `apply_refresh_result` may drain it.
/// Mirrors a real `refresh_async` worker's post sequence — N partial
/// posts, then one final post, each drained through `apply_pending`
/// exactly like the real `Ui.apply-pending` callback would — and
/// asserts `scan_gate.busy()` stays true across every partial and only
/// goes false after the final.
#[test]
fn refresh_page_and_final_balance_the_scan_gate() {
    let _queue_lock = QUEUE_TEST_LOCK.lock().expect("queue test lock");
    i_slint_backend_testing::init_no_event_loop();
    let mut st =
        State::test_stub(Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir()
        .join(format!("graffito-pending-gate-balance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    st.data_dir = dir;
    st.activate(GATE_TEST_MNEMONIC, false).expect("activate");
    let address = st.identity().expect("ident").address.clone();

    let app = AppWindow::new().expect("AppWindow");
    let weak = app.as_weak();

    // The real admission site is `refresh_async`'s `scan_lane_submit`
    // callback — reproduced directly here since this test drives
    // `apply_refresh_page`/`apply_refresh_result` without going
    // through the scan lane itself.
    st.scan_gate.admit_notebook();
    st.update_scan_gate();
    assert!(st.scan_gate.busy(), "an admitted scan must read busy");

    for page_num in 1..=3u32 {
        let page = app_core::notes_core::bundle::SyncBundle {
            full: false,
            network: Network::Regtest.as_str().to_string(),
            ..Default::default()
        };
        let addr = address.clone();
        post_via(&weak, move |st| st.apply_refresh_page(addr, page_num, page));
        st.apply_pending(&app);
        assert!(st.scan_gate.busy(), "gate must still be busy after partial {page_num}");
    }

    let addr = address.clone();
    post_via(&weak, move |st| {
        st.apply_refresh_result(
            RefreshResult {
                address: addr,
                bundle: Some(Ok(app_core::notes_core::bundle::SyncBundle {
                    full: true,
                    network: Network::Regtest.as_str().to_string(),
                    ..Default::default()
                })),
                new_stats: None,
                statuses: Vec::new(),
                dropped_lookup: HashMap::new(),
                dropped_unspent: HashMap::new(),
                paths: 4,
                pages: 3,
            },
        );
    });
    st.apply_pending(&app);
    assert!(!st.scan_gate.busy(), "the final post is the only thing that may drain the gate");
}

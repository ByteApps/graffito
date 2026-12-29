//! The launch path asks the keychain only from worker threads: never the
//! thread that called `Driver::start`, never the actor. And a stopped
//! driver's boot workers do not ask at all. The platform's call trace says
//! which thread made each call. One test in this binary: the trace and the
//! driver are both process-wide.
#![cfg(feature = "app")]

#[path = "common/test_dir.rs"]
mod test_dir;

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions, BOOT_DEFERRED_DELAY};
use graffito_shell::host::{FileFilters, PickedFile};
use graffito_shell::{Host, TestHost};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;
use test_dir::test_dir;

fn wait(what: &str, cond: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !cond() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A [`TestHost`] whose first call of boot (`install_cb_log_file`, on the
/// actor, before any worker starts) records the actor's thread and holds boot
/// there until `go`.
#[derive(Default)]
struct GateHost {
    inner: TestHost,
    actor: Mutex<Option<ThreadId>>,
    go: AtomicBool,
}

impl Host for GateHost {
    fn install_cb_log_file(&self) {
        *self.actor.lock().unwrap() = Some(std::thread::current().id());
        wait("the test opens the gate", || self.go.load(Ordering::SeqCst));
    }
    fn clipboard_text(&self) -> Option<Zeroizing<String>> {
        self.inner.clipboard_text()
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        self.inner.set_clipboard_text(text)
    }
    fn set_clipboard_secret(&self, text: &str) -> bool {
        self.inner.set_clipboard_secret(text)
    }
    fn pick_file(&self, filters: FileFilters<'_>, secret: bool) -> Result<Option<PickedFile>, String> {
        self.inner.pick_file(filters, secret)
    }
    fn save_file(&self, name: &str, data: &[u8], secret: bool) -> Result<bool, String> {
        self.inner.save_file(name, data, secret)
    }
    fn open_url(&self, url: &str) -> bool {
        self.inner.open_url(url)
    }
    fn app_version(&self) -> Option<String> {
        self.inner.app_version()
    }
    fn build_number(&self) -> Option<String> {
        self.inner.build_number()
    }
    fn word_columns(&self) -> i32 {
        self.inner.word_columns()
    }
    fn icloud_load_blob(&self) -> Option<String> {
        self.inner.icloud_load_blob()
    }
    fn icloud_save_blob(&self, blob: &str) -> bool {
        self.inner.icloud_save_blob(blob)
    }
    fn icloud_available(&self) -> bool {
        self.inner.icloud_available()
    }
    fn protect_data_dir(&self, dir: &Path) {
        self.inner.protect_data_dir(dir)
    }
    fn exclude_from_backup(&self, path: &Path) {
        self.inner.exclude_from_backup(path)
    }
    fn keep_out_of_backup(&self, path: &Path) -> std::io::Result<()> {
        self.inner.keep_out_of_backup(path)
    }
}

#[test]
fn launch_asks_the_keychain_on_workers_only_and_not_at_all_once_stopped() {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let me = std::thread::current().id();

    // Both boot branches (the presence probe, the auto-unlock), stopped and
    // live. The live legs are the control: the trace sees the same workers.
    // With the new notebooks too: they ask nothing and write nothing before the wallet is open.
    let legs = [false, true].into_iter().flat_map(|nbk| [(false, true, nbk), (true, true, nbk), (false, false, nbk), (true, false, nbk)]);
    for (auto_unlock, stopped, new_notebooks) in legs {
        let leg = format!("auto_unlock={auto_unlock} stopped={stopped} new_notebooks={new_notebooks}");
        let dir = test_dir("launch-threads");
        std::fs::write(dir.join("config.json"), format!(r#"{{"auto_unlock": {auto_unlock}}}"#)).unwrap();
        let host = Arc::new(GateHost::default());
        let opts = DriverOptions {
            boot: BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), new_notebooks, ..Default::default() },
            offline: true,
            ..Default::default()
        };

        graffito_platform::trace::start();
        // The last leg's actor may still be freeing the process slot.
        let end = Instant::now() + Duration::from_secs(30);
        let d = loop {
            match Driver::start(host.clone(), opts.clone(), Arc::new(|_, _, _| {}), Arc::new(|| {})) {
                Ok(d) => break d,
                Err(e) => assert!(Instant::now() < end, "{leg}: {e}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        wait("the actor reached boot", || host.actor.lock().unwrap().is_some());
        let actor = host.actor.lock().unwrap().unwrap();
        assert_ne!(actor, me, "{leg}: boot runs on its own thread");
        if stopped {
            d.shutdown();
        }
        host.go.store(true, Ordering::SeqCst);

        if stopped {
            // `startup` still runs and starts its workers; the actor then
            // exits and drops its hold on the host.
            wait("the actor exited", || Arc::strong_count(&host) == 1);
            std::thread::sleep(BOOT_DEFERRED_DELAY + Duration::from_millis(500));
            assert_eq!(graffito_platform::trace::calling_threads().len(), 0, "{leg}: a stopped driver asked the keychain");
        } else {
            // The iCloud pair, then the probe or the unlock.
            wait("every boot worker asked", || graffito_platform::trace::calling_threads().len() >= 3);
            wait("the boot check answered", || !d.views().onboarding.welcome_busy);
            assert_eq!(d.views().nbk_list.offered, new_notebooks, "{leg}");
            let callers = graffito_platform::trace::calling_threads();
            assert!(!callers.contains(&me), "{leg}: a keychain call on the caller's thread");
            assert!(!callers.contains(&actor), "{leg}: a keychain call on the actor");
            d.shutdown();
            wait("the actor exited", || Arc::strong_count(&host) == 1);
        }
        graffito_platform::trace::stop();
        let names = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        assert_eq!(names.filter(|n| n.starts_with("nbk")).count(), 0, "{leg}: a notebook file before a wallet is open");
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert_eq!(graffito_shell::app::test_keychain::real_keychain_calls(), 0, "no real keychain call");
}

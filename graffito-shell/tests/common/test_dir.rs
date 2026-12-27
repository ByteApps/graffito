//! A data folder for one test: new, empty, and removed when the test ends.
//! Shared by the unit tests (`crate::app::test_dir`) and the integration tests.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Dirs(RefCell<Vec<PathBuf>>);

impl Drop for Dirs {
    fn drop(&mut self) {
        for dir in self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

thread_local! {
    /// The folders this thread made. Each test runs on a thread of its own, so
    /// they go when it ends, passed or failed.
    static DIRS: Dirs = const { Dirs(RefCell::new(Vec::new())) };
}

/// The folder is always made here: a name that exists is never taken over.
pub fn test_dir(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    loop {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("graffito-test-{tag}-{now:x}-{}", N.fetch_add(1, Ordering::Relaxed)));
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                DIRS.with(|d| d.0.borrow_mut().push(dir.clone()));
                return dir;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => panic!("{}: {e}", dir.display()),
        }
    }
}

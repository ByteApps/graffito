//! Route the process's stdout/stderr to logcat (Android only).
//!
//! The shell narrates every user action as `println!("cb: …")`. On Android
//! fds 1/2 point at /dev/null, so those lines never reached `adb logcat`.
//! This swaps both fds for a pipe and forwards each line to
//! `__android_log_write` under the tag `graffito`. It adds no new output:
//! only what the process already prints (the shell keeps secrets out of
//! `cb:` lines by contract), so nothing new is exposed.

use std::ffi::CString;
use std::io::{BufRead, BufReader};
use std::os::raw::{c_char, c_int};
use std::os::unix::io::FromRawFd;

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

const ANDROID_LOG_INFO: c_int = 4;

/// Idempotent; call once at process init.
pub fn redirect_stdio_to_logcat() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let mut fds = [0 as c_int; 2];
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        if libc::dup2(fds[1], 1) < 0 || libc::dup2(fds[1], 2) < 0 {
            libc::close(fds[0]);
            libc::close(fds[1]);
            return;
        }
        libc::close(fds[1]);
        let reader = std::fs::File::from_raw_fd(fds[0]);
        let _ = std::thread::Builder::new().name("logcat-pipe".into()).spawn(move || {
            let tag = CString::new("graffito").expect("tag");
            for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
                // Interior NULs would truncate the C string; replace them.
                let clean: Vec<u8> = line.into_iter().map(|b| if b == 0 { b' ' } else { b }).collect();
                if let Ok(text) = CString::new(clean) {
                    __android_log_write(ANDROID_LOG_INFO, tag.as_ptr(), text.as_ptr());
                }
            }
        });
    });
}

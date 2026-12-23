//! SecretStore backend (PLAN "Key storage"), dispatched by platform:
//! - Apple (macOS + iOS): Keychain + LAContext — `apple`.
//! - Android: AES-GCM key in the AndroidKeyStore wrapping the material blob
//!   at rest — `android`; `level.rs` has where that key lives.
//!
//! Both expose the same surface: `store_secret_protected`, `is_synced`,
//! `load_secret_protected`, `reveal_secret`, `delete_secret`, plus the
//! `--spike` helpers (`spike`, `spike_auth`).
//!
//! Apple additionally carries the crash-safe two-phase write — a store
//! never destroys the live item before a verified copy exists under a
//! staging account, and a load adopts a staging copy left by an
//! interrupted write (`spike_atomic`, `spike_atomic_auth`). Android's
//! backend writes one encrypted blob file, through
//! `app_core::secret_file::write_atomic` (temp file + rename), so an
//! interrupted store leaves the previous file intact.

// Platform-independent: the "key lost" decision table and its sentinel
// (Android uses it; the shell matches the sentinel on every platform).
mod outcome;
pub use outcome::*;
// Platform-independent: Android's key security level and StrongBox fallback.
mod level;
pub use level::*;

/// One item holds both fields as `"<user>\n<pass>"`: bitcoind's
/// `rpcuser`/`rpcpassword` are single config-file tokens and never contain a
/// newline, so this can't collide with either half. Built in one buffer of
/// the final size (a growing string frees its old, unwiped buffer) that is
/// wiped on drop.
#[cfg(any(target_vendor = "apple", target_os = "android", test))]
fn encode_rpc_creds(user: &str, pass: &str) -> zeroize::Zeroizing<String> {
    let mut blob = zeroize::Zeroizing::new(String::with_capacity(user.len() + 1 + pass.len()));
    blob.push_str(user);
    blob.push('\n');
    blob.push_str(pass);
    blob
}

#[cfg(any(target_vendor = "apple", target_os = "android", test))]
fn decode_rpc_creds(blob: &str) -> Option<(String, zeroize::Zeroizing<String>)> {
    blob.split_once('\n').map(|(u, p)| (u.to_string(), zeroize::Zeroizing::new(p.to_string())))
}

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
pub use apple::*;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::*;

/// Only Android reports where a key is kept; see `android::seed_security_level`.
#[cfg(not(target_os = "android"))]
pub fn seed_security_level() -> SecurityLevel {
    SecurityLevel::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wipes<T: zeroize::ZeroizeOnDrop>(_: &T) {}

    /// The stored bytes are exactly `user`, a newline, `pass`, built without
    /// growing the buffer; both it and the password read back are wiped on
    /// drop (this does not compile when either is a plain `String`).
    #[test]
    fn rpc_creds_blob_is_exact_wiped_and_never_grown() {
        for (user, pass) in [("alice", "s3cret"), ("", ""), ("u", ""), ("", "p"), ("ü", " long pass: with spaces and symbols @/#")] {
            let blob = encode_rpc_creds(user, pass);
            wipes(&blob);
            assert_eq!(blob.as_bytes(), [user.as_bytes(), b"\n", pass.as_bytes()].concat());
            let want = String::with_capacity(user.len() + 1 + pass.len()).capacity();
            assert_eq!(blob.capacity(), want, "the blob buffer was reallocated");
            let (u, p) = decode_rpc_creds(&blob).unwrap();
            wipes(&p);
            assert_eq!((u.as_str(), p.as_str()), (user, pass));
        }
        assert!(decode_rpc_creds("no newline").is_none());
    }
}

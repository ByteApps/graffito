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
// Platform-independent: what still counts as saved while the phone is locked.
mod proof;
pub use proof::*;
// Platform-independent: the format of a key's cloud backup, and its words.
mod backup_record;
pub use backup_record::*;
mod backup_state;
pub use backup_state::*;
// Platform-independent: one write, clear or read of the backup in Block Store. The
// tests compile it always, so they run without the feature.
#[cfg(any(feature = "block-store", test))]
mod block_store;
#[cfg(any(feature = "block-store", test))]
pub use block_store::*;
// Beside the module and not in it: the shell's tests include `block_store.rs`.
#[cfg(test)]
mod block_store_tests;
// For tests, here and in the shell; never in an app for a phone.
#[cfg(all(any(feature = "block-store", test), not(target_os = "android")))]
mod block_store_mem;
#[cfg(all(any(feature = "block-store", test), not(target_os = "android")))]
pub use block_store_mem::*;

/// A Bitcoin Core RPC login with the node it was entered for, kept as one item
/// so that no write can change one without the other. No `Debug`: it would
/// print the password.
#[derive(Clone, PartialEq)]
pub struct RpcLogin {
    pub user: String,
    pub pass: zeroize::Zeroizing<String>,
    /// The shell's key of that node; `Some("")` while there is none yet. `None`:
    /// saved by a build that did not store it.
    pub node: Option<String>,
}

/// Starts the node in a stored login. A build that does not know it reads the
/// node as the end of the password, so its node refuses the login.
#[cfg(any(target_vendor = "apple", target_os = "android", test))]
const NODE_LINE: &str = "\nnode=";

/// One item holds all fields as `"<user>\n<pass>"`, then `"\nnode=<node>"`:
/// bitcoind's `rpcuser`/`rpcpassword` are single config-file tokens and never
/// contain a newline, so this can't collide with either. Built in one buffer of
/// the final size (a growing string frees its old, unwiped buffer) that is
/// wiped on drop.
#[cfg(any(target_vendor = "apple", target_os = "android", test))]
fn encode_rpc_creds(login: &RpcLogin) -> zeroize::Zeroizing<String> {
    let node = login.node.as_deref().map_or(["", ""], |n| [NODE_LINE, n]);
    let parts = [login.user.as_str(), "\n", login.pass.as_str(), node[0], node[1]];
    let mut blob = zeroize::Zeroizing::new(String::with_capacity(parts.iter().map(|p| p.len()).sum()));
    parts.iter().for_each(|p| blob.push_str(p));
    blob
}

#[cfg(any(target_vendor = "apple", target_os = "android", test))]
fn decode_rpc_creds(blob: &str) -> Option<RpcLogin> {
    let (user, rest) = blob.split_once('\n')?;
    let (pass, node) = match rest.rsplit_once(NODE_LINE) {
        Some((p, n)) => (p, Some(n.to_string())),
        None => (rest, None),
    };
    Some(RpcLogin { user: user.to_string(), pass: zeroize::Zeroizing::new(pass.to_string()), node })
}

/// The bytes of a stored secret as text, in the same buffer (no copy). The
/// buffer is wiped on drop, also when it is not UTF-8, and the error does not
/// show any of it.
fn secret_text(mut bytes: zeroize::Zeroizing<Vec<u8>>) -> Result<zeroize::Zeroizing<String>, String> {
    match String::from_utf8(std::mem::take(&mut *bytes)) {
        Ok(s) => Ok(zeroize::Zeroizing::new(s)),
        Err(e) => {
            drop(zeroize::Zeroizing::new(e.into_bytes()));
            Err("the stored secret is not text".into())
        }
    }
}

/// The answer of `saved_item_is` from a read: the item opened and `same` says
/// yes. An error stays one, so the caller keeps its copy.
fn opened_is(
    read: Result<Option<zeroize::Zeroizing<String>>, String>,
    same: &mut dyn FnMut(SavedItem) -> bool,
) -> Result<bool, String> {
    Ok(read?.is_some_and(|text| same(SavedItem::Opened(&text))))
}

/// Every read of a stored secret returns a type that wipes itself on drop.
/// Outside the tests, so that the Android build checks its backend too.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
const _: () = {
    const fn wipes_on_drop<T: zeroize::ZeroizeOnDrop>(_: fn(&str, &str) -> Result<Option<T>, String>) {}
    wipes_on_drop(load_secret_protected);
    wipes_on_drop(load_secret_gated);
    wipes_on_drop(reveal_secret);
    const fn quiet_too<T: zeroize::ZeroizeOnDrop>(_: fn(&str) -> Result<Option<T>, String>) {}
    quiet_too(load_secret_quiet);
};

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
pub use apple::*;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::*;

#[cfg(all(target_os = "android", feature = "block-store"))]
mod block_store_jni;
#[cfg(all(target_os = "android", feature = "block-store"))]
pub use block_store_jni::register_block_store_bridge;
#[cfg(all(target_os = "android", feature = "block-store", feature = "ui-test-hooks"))]
pub use block_store_jni::test_block_store_calls;

#[cfg(any(target_vendor = "apple", target_os = "android"))]
mod cloud_backup;
#[cfg(any(target_vendor = "apple", target_os = "android"))]
pub use cloud_backup::*;

/// Only Android reports where a key is kept; see `android::seed_security_level`.
#[cfg(not(target_os = "android"))]
pub fn seed_security_level() -> SecurityLevel {
    SecurityLevel::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wipes<T: zeroize::ZeroizeOnDrop>(_: &T) {}

    /// The secret keeps its buffer, and an error names nothing of it.
    #[test]
    fn secret_text_moves_the_buffer_and_never_shows_it() {
        let bytes = zeroize::Zeroizing::new(b"abandon about".to_vec());
        let at = bytes.as_ptr();
        let text = secret_text(bytes).unwrap();
        wipes(&text);
        assert_eq!((text.as_str(), text.as_ptr()), ("abandon about", at));
        let err = secret_text(zeroize::Zeroizing::new(b"abandon \xff about".to_vec())).unwrap_err();
        assert_eq!(err, "the stored secret is not text");
    }

    /// Only an item that opened, with the text the caller holds, lets it go.
    #[test]
    fn only_the_same_text_read_back_counts_as_saved() {
        let read = |t: &str| Ok(Some(zeroize::Zeroizing::new(t.to_string())));
        let ask = |r| opened_is(r, &mut |t| t.is("abandon about"));
        assert_eq!(ask(read("abandon about")), Ok(true));
        assert_eq!(ask(read("legal winner")), Ok(false));
        assert_eq!(ask(Ok(None)), Ok(false));
        for e in [KEY_LOST, "UserNotAuthenticatedException", "cancelled"] {
            assert_eq!(ask(Err(e.to_string())), Err(e.to_string()));
        }
    }

    /// The stored bytes are exactly `user`, a newline, `pass` and the node, if
    /// known, built without growing the buffer; both it and the password read
    /// back are wiped on drop (this does not compile when either is a plain
    /// `String`). Without a node they are the bytes of older builds.
    #[test]
    fn rpc_creds_blob_is_exact_wiped_and_never_grown() {
        for (user, pass) in [("alice", "s3cret"), ("", ""), ("u", ""), ("", "p"), ("ü", " long pass: with spaces and symbols @/#")] {
            for (node, end) in [(None, ""), (Some(""), "\nnode="), (Some("http://h:8332"), "\nnode=http://h:8332")] {
                let login = RpcLogin { user: user.into(), pass: zeroize::Zeroizing::new(pass.into()), node: node.map(String::from) };
                let blob = encode_rpc_creds(&login);
                wipes(&blob);
                assert_eq!(*blob, format!("{user}\n{pass}{end}"));
                assert_eq!(blob.capacity(), String::with_capacity(blob.len()).capacity(), "the blob buffer was reallocated");
                let back = decode_rpc_creds(&blob).unwrap();
                wipes(&back.pass);
                assert!(back == login, "{user:?} {node:?}");
            }
        }
        assert!(decode_rpc_creds("no newline").is_none());
    }

    /// The node is what follows the LAST "\nnode=": a password with that text in
    /// it is read back whole, and names no other node.
    #[test]
    fn a_password_that_contains_the_node_line_is_read_back_whole() {
        for pass in ["a\nnode=b", "\nnode=http://evil:1", "a\nnode="] {
            for node in ["", "http://h:8332"] {
                let login = RpcLogin { user: "u".into(), pass: zeroize::Zeroizing::new(pass.into()), node: Some(node.into()) };
                assert!(decode_rpc_creds(&encode_rpc_creds(&login)).unwrap() == login, "{pass:?} {node:?}");
            }
        }
    }
}

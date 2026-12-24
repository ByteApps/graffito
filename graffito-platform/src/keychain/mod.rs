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

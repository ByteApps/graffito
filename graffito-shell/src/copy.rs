//! User-facing wording for the status and error lines that both front ends
//! (the Slint app and the native apps) show from the shared shell. One place,
//! no dependencies, so the fixture builds the same text the real code does.

/// Group digits with thousands separators: 4603 -> "4,603".
pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c as char);
    }
    out
}

/// Node health: the node did not answer (the cause goes to the log, not here).
pub const NODE_UNREACHABLE: &str = "Couldn't reach the node. Check the address and that the node is running.";

/// Node health: the node answered but refused the RPC user name and password.
pub const NODE_CREDENTIALS_REJECTED: &str = "The node didn't accept this user name and password. Check them and try again.";

/// Caveat on a working Bitcoin Core connection: no `txindex`.
pub const CAVEAT_NO_TXINDEX: &str = "Senders of notes from outside the app won't show. Turn on txindex on your node to fix this.";

/// Status of a working Bitcoin Core connection.
pub fn core_connected(tip_height: u64) -> String {
    format!("Connected \u{b7} block {}", commas(tip_height))
}

/// Status of a working Electrum connection. `server_version` is what the
/// server reports ("electrs/0.10.9", "electrs 0.10.9"); only the version
/// number is shown.
pub fn electrum_connected(server_version: &str, tip_height: u64) -> String {
    let v = server_version.split(['/', ' ']).filter(|p| !p.is_empty()).last().unwrap_or(server_version);
    format!("Connected \u{b7} Electrum server {v} \u{b7} block {}", commas(tip_height))
}

/// The node refused a broadcast because the fee is below its minimum.
pub const NODE_FEE_TOO_LOW: &str = "Your node turned this note down because the fee is too low. Go back and choose a higher fee.";

/// Gift amount under the dust floor.
pub fn gift_below_dust(dust_sats: u64) -> String {
    let n = commas(dust_sats);
    format!("A gift must be at least {n} sats. Enter {n} or more.")
}

/// An address that does not parse for the active network.
pub fn invalid_address(network: &str) -> String {
    format!("This isn't a {network} address. Check it and try again.")
}

/// The phone's key store lost the key that wraps the saved wallet key (the
/// blob is still there but cannot be opened). Shown on Welcome; the way back
/// is importing the key again. Step 0 of
/// plans/PLAN-graffito-android-keystore-hardening.md.
pub const KEYSTORE_KEY_LOST: &str = "Your phone's key store no longer has the key for this wallet. Restore it from your recovery phrase.";

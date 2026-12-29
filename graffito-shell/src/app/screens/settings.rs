//! Screen.settings — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::keychain::RpcLogin;
use crate::app::*;
use app_core::chain::{colons_only_in_ipv6, has_host, is_ambiguous_node_url, is_host_name, is_host_port, is_node_address_error, is_url_scheme, node_url_authority, split_core_userinfo, strip_saved_explorer_login, NodeCreds};
/// The one splitting rule for a node URL lives in app-core, next to the
/// transport that needs it too.
pub use app_core::chain::{split_saved_url_userinfo, split_url_userinfo};
use zeroize::Zeroize;

#[cfg(test)]
thread_local! {
    /// Test seam: what [`reported_key_protection`] answers on this thread. A
    /// host build reports no level, so the lines could not be seen in `State`.
    pub(in crate::app) static REPORTED_KEY_PROTECTION: std::cell::Cell<Option<(keychain::SecurityLevel, bool, bool)>> =
        const { std::cell::Cell::new(None) };
}

/// The seed key's reported level, whether it is degraded, and whether this is
/// an Apple platform (it picks the warning's words). Atomic reads only.
fn reported_key_protection() -> (keychain::SecurityLevel, bool, bool) {
    #[cfg(test)]
    if let Some(r) = REPORTED_KEY_PROTECTION.with(|c| c.get()) {
        return r;
    }
    (keychain::seed_security_level(), keychain::protection_degraded(), cfg!(target_vendor = "apple"))
}

/// `SettingsView::key_storage_line`. Nothing for `Software` (the warning says
/// it) or `Unknown`, which is every level off Android.
fn key_storage_line(has_key: bool, level: keychain::SecurityLevel) -> &'static str {
    use keychain::SecurityLevel::*;
    match level {
        _ if !has_key => "",
        StrongBox => crate::copy::KEY_STORAGE_STRONGBOX,
        Tee => crate::copy::KEY_STORAGE_TEE,
        UnknownSecure => crate::copy::KEY_STORAGE_UNKNOWN_SECURE,
        Software | Unknown => "",
    }
}

/// The title and text of the `key_protection_degraded` card.
fn key_warning(degraded: bool, apple: bool) -> (&'static str, &'static str) {
    use crate::copy::*;
    match (degraded, apple) {
        (false, _) => ("", ""),
        (true, true) => (KEY_WARNING_TITLE_APPLE, KEY_WARNING_BODY_APPLE),
        (true, false) => (KEY_WARNING_TITLE_ANDROID, KEY_WARNING_BODY_ANDROID),
    }
}

/// [`load_backend_settings`]'s node-dropdown counterpart to its local
/// `fill` — the node picker gets an extra UI-managed row `fill` doesn't
/// (the explorer picker has no "Bitcoin Core" concept, so it stays on the
/// plain two-row-tail `fill`): `<presets…>, "Bitcoin Core", "Custom…"`.
/// U12 (`plans/PLAN-graffito-app-core-rpc.md` §2.5) moves the `bitcoind+`
/// storage prefix out of user-facing text — a stored Core base now selects
/// the dedicated row and displays as bare `host:port` (`display_core_url`),
/// never the raw prefixed string; anything else follows the original
/// preset-or-Custom matching unchanged. Returns
/// `(options, selected_index, esplora_custom_text, core_address_text)` —
/// exactly one of the last two is ever non-empty.
pub fn fill_node(
    presets: Vec<(&'static str, Option<&'static str>)>,
    cur: Option<&str>,
) -> (Vec<String>, i32, String, String) {
    let mut opts: Vec<String> = presets.iter().map(|(l, _)| (*l).into()).collect();
    let core_row = presets.len();
    let electrum_row = presets.len() + 1;
    let custom_row = presets.len() + 2;
    opts.push("Bitcoin Core".into());
    // "Electrum server" (2026-09-06, plans/PLAN-graffito-electrum.md): a personal
    // electrs, the server Sparrow uses — no credentials, no watch wallet.
    // Shares the address field with the Core row (only one is visible).
    opts.push("Electrum server".into());
    opts.push("Custom…".into());

    if let Some(u) = cur {
        if u.starts_with("bitcoind+") {
            return (opts, core_row as i32, "".into(), display_core_url(u).into());
        }
        if u.starts_with("electrum+") {
            return (opts, electrum_row as i32, "".into(), display_electrum_url(u).into());
        }
    }
    let idx = presets.iter().position(|(_, u)| match (u, cur) {
        (None, None) => true,
        (Some(a), Some(b)) => *a == b,
        _ => false,
    });
    match idx {
        Some(i) => (opts, i as i32, "".into(), "".into()),
        None => (opts, custom_row as i32, cur.unwrap_or("").into(), "".into()),
    }
}

/// Default Bitcoin Core `-rpcport` per network — confirmed against the
/// installed `bitcoind` v30.2.0's own `-help-debug` text: `-rpcport=<port>
/// … (default: 8332, testnet3: 18332, testnet4: 48332, signet: 38332,
/// regtest: 18443)`. This app has no Testnet3 variant.
pub fn core_rpc_default_port(network: Network) -> u16 {
    match network {
        Network::Mainnet => 8332,
        Network::Testnet4 => 48332,
        Network::Signet => 38332,
        Network::Regtest => 18443,
    }
}

/// Default Electrum TCP port per network — electrs's own defaults
/// (`--network` → `electrum_rpc_addr`): mainnet 50001, testnet4 40001,
/// signet 60601, regtest 60401.
pub fn electrum_default_port(network: Network) -> u16 {
    match network {
        Network::Mainnet => 50001,
        Network::Testnet4 => 40001,
        Network::Signet => 60601,
        Network::Regtest => 60401,
    }
}

/// Genesis block hash per network — what an Electrum server's
/// `server.features.genesis_hash` must equal for it to be indexing the
/// chain this identity lives on (a mainnet electrs under a testnet4
/// identity would otherwise scan an empty history and look "synced").
pub fn expected_genesis_hex(network: Network) -> &'static str {
    match network {
        Network::Mainnet => "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f",
        Network::Testnet4 => "00000000da84f2bafbbc53dee25a72ae507ff4914b867c565be350b0da8bf043",
        Network::Signet => "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6",
        Network::Regtest => "0f9188f13cb7b2c71f2a335e3a4fc328bf5beb436012afca590b1a11466e2206",
    }
}

/// Normalize what a person types into the Settings "Electrum server"
/// field into the stored `electrum+tcp://host:port` form
/// (plans/PLAN-graffito-electrum.md — the prefix is a STORAGE format like
/// `bitcoind+`, never shown). Accepted: `host`, `host:port`,
/// `tcp://host[:port]`, a pasted `electrum+tcp://…`; `ssl://` and
/// `electrum+ssl://` are refused with a clear message until certificate
/// pinning ships. No userinfo: Electrum servers have no credentials.
pub fn compose_electrum_url(input: &str, network: Network) -> Result<String, String> {
    let raw = input.trim();
    let raw = raw.strip_prefix("electrum+").unwrap_or(raw);
    if raw.is_empty() {
        return Err("enter a host, e.g. 192.168.1.10 or umbrel.local:50001".to_string());
    }
    let rest = if let Some(r) = raw.strip_prefix("tcp://") {
        r
    } else if raw.starts_with("ssl://") || raw.starts_with("tls://") {
        return Err(NO_SSL.to_string());
    } else if raw.contains("://") && raw.contains('@') {
        // Not the scheme message: its quote could be a piece of a password.
        return Err("an Electrum server takes no username or password".to_string());
    } else if let Some((sch, _)) = raw.split_once("://") {
        // Quoted only when it has the form of a scheme: "user:password" has not.
        let quoted = if is_url_scheme(sch) { format!(" {sch:?}") } else { String::new() };
        return Err(format!("unsupported scheme{quoted} — enter host:port"));
    } else {
        raw
    };
    let authority = rest.trim_end_matches('/');
    if authority.contains('@') {
        return Err("an Electrum server takes no username or password".to_string());
    }
    let (host, port) = parse_host_port(authority, "enter a host, e.g. 192.168.1.10 or umbrel.local:50001")?;
    let port = port.unwrap_or_else(|| electrum_default_port(network));
    Ok(format!("electrum+tcp://{host}:{port}"))
}

/// The inverse of [`compose_electrum_url`] for display: bare `host:port`.
pub fn display_electrum_url(base: &str) -> String {
    let rest = base.strip_prefix("electrum+").unwrap_or(base);
    rest.strip_prefix("tcp://").unwrap_or(rest).trim_end_matches('/').to_string()
}

/// `host[:port]` with a bracketed-IPv6 literal allowed — the authority
/// grammar `compose_core_url` and `compose_electrum_url` share. An error never
/// quotes the text: `alice:s3cret`, a login without its `@`, reads as a port.
/// Only an IPv6 address has a `:` of its own ([`colons_only_in_ipv6`]). Without
/// brackets its last group is the port when an address is left before it.
/// Any other host has the characters of a name ([`is_host_name`]) only.
pub fn parse_host_port(authority: &str, empty_msg: &str) -> Result<(String, Option<u16>), String> {
    // `parse` alone takes a `+` too.
    let port_of = |p: &str| match p.parse::<u16>() {
        Ok(n) if p.bytes().all(|b| b.is_ascii_digit()) => Ok(n),
        _ => Err("invalid port".to_string()),
    };
    let is_ipv6 = |h: &str| {
        h.contains(':') && colons_only_in_ipv6(h) && h.split_once('%').is_none_or(|(_, zone)| is_host_name(zone))
    };
    if authority.is_empty() || authority.starts_with(['?', '#']) {
        return Err(empty_msg.to_string());
    }
    if authority.contains('/') {
        return Err("node address must be host[:port] only, no path".to_string());
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let Some(end) = rest.find(']') else {
            return Err("unterminated IPv6 literal — missing ']'".to_string());
        };
        let (h, after) = rest.split_at(end);
        if h.is_empty() {
            return Err(empty_msg.to_string());
        }
        let after = &after[1..];
        let port = if after.is_empty() {
            None
        } else if let Some(p) = after.strip_prefix(':') {
            if p.is_empty() {
                return Err("empty port after ':'".to_string());
            }
            Some(port_of(p)?)
        } else {
            return Err("unexpected text after IPv6 literal".to_string());
        };
        if !is_ipv6(h) {
            return Err(BAD_HOST.to_string());
        }
        return Ok((format!("[{h}]"), port));
    }
    match authority.rsplit_once(':') {
        Some(("", _)) => Err(empty_msg.to_string()),
        Some((h, p)) if is_host_name(h) || is_ipv6(h) => Ok((h.to_string(), Some(port_of(p)?))),
        Some(_) if is_ipv6(authority) => Ok((format!("[{authority}]"), None)),
        None if is_host_name(authority) => Ok((authority.to_string(), None)),
        _ => Err(BAD_HOST.to_string()),
    }
}

/// Why a typed node URL is refused when [`is_ambiguous_node_url`] says so. It
/// quotes nothing: any piece of the input may be a piece of a password.
const UNCLEAR_ADDRESS: &str = "the address is unclear — enter the host and the login separately";
const BAD_HOST: &str = "the host isn't valid — enter host:port only";
/// The custom field takes a full URL, not a host and a port.
const FULL_ADDRESS: &str = "enter a full address, e.g. https://mempool.space/api";
const NO_SSL: &str = "SSL Electrum servers aren't supported yet — use the plain TCP port (50001)";
const NO_ZONE: &str = "an IPv6 address with a zone (%) isn't supported here — use another address or a host name";
/// The same for a typed block explorer address that holds an `@`.
const EXPLORER_LOGIN: &str = "enter the address without a login";
const EXPLORER_NO_HOST: &str = "enter a full address, e.g. https://mempool.space";

/// Refuse a host (from [`parse_host_port`]) that the URL parser of HTTP
/// requests does not take: an IPv6 address with a zone. An Electrum server is
/// not reached over HTTP, so there a zone works.
fn check_http_host(host: &str) -> Result<(), String> {
    if host.contains(':') && host.contains('%') { Err(NO_ZONE.to_string()) } else { Ok(()) }
}

/// `http://` or `https://`, in any case: the URL parser of requests, and a
/// browser, take both.
fn is_web_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(s, _)| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"))
}

/// A typed custom node URL, without its login, as it is stored: it has one of
/// the schemes that `AnyTransport::new` takes, and is unchanged,
/// except that over HTTP an IPv6 address without brackets gets them (its last
/// group is the port by the rule of [`parse_host_port`]), and an Electrum
/// address without a port gets the network's default one, as in
/// [`compose_electrum_url`]: the transport needs it.
fn check_custom_url(url: &str, network: Network) -> Result<String, String> {
    if url.starts_with("electrum+ssl://") {
        return Err(NO_SSL.to_string());
    }
    if !is_web_url(url) && !["bitcoind+http://", "bitcoind+https://", "electrum+tcp://"].iter().any(|s| url.starts_with(s)) {
        return Err(FULL_ADDRESS.to_string());
    }
    let authority = node_url_authority(url);
    // `::1` is a host, though it starts with a `:`.
    if !has_host(url) && !authority.starts_with("::") {
        return Err(FULL_ADDRESS.to_string());
    }
    let (host, port) = parse_host_port(authority, FULL_ADDRESS)?;
    if url.starts_with("electrum+") {
        return Ok(match port {
            Some(_) => url.to_string(),
            None => format!("electrum+tcp://{host}:{}", electrum_default_port(network)),
        });
    }
    check_http_host(&host)?;
    if authority.starts_with('[') || !host.contains(':') {
        return Ok(url.to_string());
    }
    let host = host.trim_matches(['[', ']']);
    let port = port.map_or(String::new(), |p| format!(":{p}"));
    Ok(url.replacen(authority, &format!("[{host}]{port}"), 1))
}

/// Whether a stored node URL is a Bitcoin Core one, the only kind of server
/// that takes a login. A login found in any other URL is dropped, never saved.
pub fn takes_login(url: &str) -> bool {
    url.starts_with("bitcoind+")
}

/// Normalize what a person types into the Settings "Bitcoin Core" node-
/// address field into the stored `bitcoind+http(s)://host:port` form (U12,
/// `plans/PLAN-graffito-app-core-rpc.md` §2.5) — the ONLY thing that changes is
/// how the field is spelled; `AnyTransport::new`/`node_backend_label` in
/// app-core/src/chain.rs still read/produce exactly this prefix, untouched.
/// Strips inline `user:pass@` userinfo first ([`split_core_userinfo`]:
/// everything before the last `@`) and returns it separately so the caller
/// can route it through `route_core_rpc_creds` exactly like a typed
/// credential — a credential pasted here must never reach `config.json`
/// either. An error quotes nothing but the scheme of an input without an `@`:
/// any other piece of it may be a piece of a password.
///
/// An input that reads both as a host with a path and as a login
/// ([`is_ambiguous_node_url`]) is refused, not guessed at.
///
/// Accepted shapes (network default port fills in whenever none is given):
///   `host`                   -> `bitcoind+http://host:<default>`
///   `host:port`               -> `bitcoind+http://host:port`
///   `http://host[:port]`      -> `bitcoind+http://host:<port|default>`
///   `https://host[:port]`     -> `bitcoind+https://host:<port|default>`
///   `bitcoind+http(s)://…`    -> re-normalized the same way (paste-tolerant
///                                — a Sparrow-style export, or the app's own
///                                stored string, both still work if pasted)
/// Anything else (empty, a path component, an unsupported scheme, a
/// non-numeric port) is rejected with a message meant to be shown verbatim.
pub fn compose_core_url(input: &str, network: Network) -> Result<(String, Option<NodeCreds>), String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("enter a host, e.g. 192.168.1.10 or umbrel.local:8332".to_string());
    }
    if is_ambiguous_node_url(raw) {
        return Err(UNCLEAR_ADDRESS.to_string());
    }
    // Paste-tolerant: a full `bitcoind+…` base (this app's own stored
    // shape, or a Sparrow-style export) re-normalizes the same as a bare
    // host would.
    let raw = raw.strip_prefix("bitcoind+").unwrap_or(raw);
    if raw.is_empty() {
        return Err("enter a host, e.g. 192.168.1.10 or umbrel.local:8332".to_string());
    }

    let (scheme, rest) = if let Some(r) = raw.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = raw.strip_prefix("http://") {
        ("http", r)
    } else if let Some((s, _)) = raw.split_once("://").filter(|(s, _)| !raw.contains('@') || is_url_scheme(s)) {
        let quoted = if raw.contains('@') || !is_url_scheme(s) { String::new() } else { format!(" {s:?}") };
        return Err(format!("unsupported scheme{quoted} — use http:// or https://"));
    } else {
        ("http", raw)
    };

    let (authority, creds) = split_core_userinfo(rest);
    let authority = authority.trim_end_matches('/');
    let (host, port) = parse_host_port(
        authority,
        "enter a host, e.g. 192.168.1.10 or umbrel.local:8332",
    )?;
    check_http_host(&host)?;
    let port = port.unwrap_or_else(|| core_rpc_default_port(network));
    Ok((format!("bitcoind+{scheme}://{host}:{port}"), creds))
}

/// The inverse of [`compose_core_url`] for display: a stored `bitcoind+
/// http(s)://host:port` base back into what the node-address field shows —
/// bare `host:port` for the (default) `http` scheme, `https://host:port`
/// when the scheme is `https` (kept explicit so redisplaying then
/// resubmitting the SAME text round-trips to the SAME stored URL — eliding
/// it would silently downgrade an https node back to http on next save).
/// Never called with credentials still embedded: every producer of a stored
/// node URL (`compose_core_url`, `migrate_inline_node_creds`) strips them
/// first, so there is nothing left to redact here.
pub fn display_core_url(base: &str) -> String {
    let rest = base.strip_prefix("bitcoind+").unwrap_or(base);
    if let Some(host_port) = rest.strip_prefix("http://") {
        host_port.trim_end_matches('/').to_string()
    } else if let Some(host_port) = rest.strip_prefix("https://") {
        format!("https://{}", host_port.trim_end_matches('/'))
    } else {
        rest.to_string()
    }
}

/// The Bitcoin Core node that requests to `url` reach, as `scheme://host:port`:
/// two spellings of one node (case, a path, the scheme's own port, an IPv6
/// address) give the same text. `None` for any other kind of server. A saved
/// address that does not parse is only equal to itself.
///
/// The port left out is 80 or 443, as the transport dials it; the network's
/// default port is already in an address that [`compose_core_url`] made.
pub fn core_node_key(url: &str) -> Option<String> {
    let rest = url.strip_prefix("bitcoind+")?;
    let scheme = rest.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
    let default_port = match scheme.as_deref() {
        Some("http") => 80,
        Some("https") => 443,
        _ => return Some(url.to_string()),
    };
    let Ok((host, port)) = parse_host_port(node_url_authority(url), "") else { return Some(url.to_string()) };
    let host = host.to_ascii_lowercase();
    let host = match host.trim_matches(['[', ']']).parse::<std::net::Ipv6Addr>() {
        Ok(ip) => format!("[{ip}]"),
        Err(_) => host,
    };
    Some(format!("{}://{host}:{}", scheme.unwrap_or_default(), port.unwrap_or(default_port)))
}

/// Render an Electrum server's `server.version`/`server.features`/tip as
/// the node-health line — a chain mismatch is a WARNING that names both
/// sides, since a mainnet server under a testnet4 identity would otherwise
/// look synced with nothing in it.
pub fn format_electrum_status(
    status: &app_core::chain::ElectrumStatus,
    network: Network,
    expected_genesis: &str,
) -> (String, bool) {
    if !app_core::chain::network_matches_genesis(&status.genesis_hash, expected_genesis) {
        return (
            format!(
                "{} indexes a different chain (genesis {}…) — this identity is on {}",
                status.server_version,
                &status.genesis_hash[..8.min(status.genesis_hash.len())],
                network.as_str()
            ),
            true,
        );
    }
    (crate::copy::electrum_connected(&status.server_version, status.tip_height), false)
}

/// Render one [`app_core::chain::NodeStatus`] preflight (plan §2.2/§2.3) as
/// a status line and a separate caveat line (empty when there is nothing to
/// add), plus whether it should use the warning tint. Every condition here
/// is a WARNING, never something this app silently works around or hides — a pruned node's missing history, a
/// missing txindex's degraded sender attribution, and an in-progress
/// rescan (which must never be mistaken for an empty wallet) all get named
/// explicitly. An all-clear reports the tip height so "it's actually
/// talking to your node" is visible too.
///
/// `prune_height` of `0` (or absent while `pruned` is true) means the node
/// is pruned-CAPABLE but hasn't actually deleted any blocks yet — a very
/// common state right after `-prune` is turned on, since Core only starts
/// deleting once it's past its target size. Telling the user "history
/// before block 0 can't be recovered" there is nonsense (nothing is
/// missing) and actively misleading, so that case gets an honest,
/// non-alarming note instead of the strong warning; only a real nonzero
/// prune height gets the "can't be recovered" wording and the warn tint.
pub fn format_node_status(status: &NodeStatus) -> (String, String, bool) {
    // A reachable node is always "Connected"; everything the user should
    // know about it is a caveat, kept in its own field so a front end can
    // show it as a separate line. `warn` is true when any caveat is a real
    // warning (the pruned-capable note is informational only).
    let mut caveats: Vec<String> = Vec::new();
    let mut warn = false;
    if status.pruned {
        match status.prune_height {
            Some(h) if h > 0 => {
                warn = true;
                caveats.push(format!(
                    "Pruned below block {}. Notes and history before it can't be recovered.",
                    commas(h)
                ));
            }
            _ => caveats.push(
                "Pruned-capable, nothing pruned yet. All history is still available.".to_string(),
            ),
        }
    }
    if !status.txindex {
        warn = true;
        caveats.push(crate::copy::CAVEAT_NO_TXINDEX.to_string());
    }
    if status.initial_block_download {
        warn = true;
        caveats.push("The node is still syncing to the chain tip.".to_string());
    }
    if status.wallet_scanning == Some(true) {
        warn = true;
        caveats.push("The node is rescanning. Balances and notes may be incomplete until it finishes.".to_string());
    }
    (crate::copy::core_connected(status.tip_height), caveats.join(" "), warn)
}

/// Task #14: one PENDING record's dropped-check inputs, snapshotted on the
/// UI thread (cheap field reads) before handing off to a worker that does
/// the actual HTTP round trips. `current_txid` is the record's LATEST txid
/// (an RBF bump supersedes the original — only the current attempt going
/// missing counts as "dropped"); `first_input` is what
/// `ChainClient::outpoint_unspent` checks.
pub struct DroppedCheck {
    pub current_txid: String,
    pub first_input: (String, u32),
}

/// Pure form of `State::core_rpc_should_persist`: default true (an absent
/// entry — every pre-U10 config, and every network nobody has touched the
/// switch for) else whatever was explicitly stored. A free function so the
/// default rule is testable without constructing a `State` (plan §2.4 /
/// U10).
pub fn core_rpc_persist_default_true(save_creds: &HashMap<String, bool>, network_key: &str) -> bool {
    save_creds.get(network_key).copied().unwrap_or(true)
}

/// Parse the "Save credentials" per-network preference map out of a loaded
/// config.json `Value` — mirrors the boot loader's `str_map` closure for
/// `node_urls`/`explorers` but for booleans, factored into a free function
/// so the config round-trip is unit-testable (plan §2.4 / U10). An absent
/// or malformed key yields an empty map, matching `core_rpc_persist_default_true`'s
/// default-true-when-absent behavior for every entry.
pub fn parse_core_rpc_save_creds(config: &serde_json::Value) -> HashMap<String, bool> {
    config
        .get("core_rpc_save_creds")
        .and_then(|v| v.as_object())
        .map(|o| o.iter().filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b))).collect())
        .unwrap_or_default()
}

/// Pure decision: resolve Bitcoin Core RPC credentials for a `base` given
/// the "Save credentials" switch state and both possible sources —
/// extracted from [`core_rpc_creds_for`] so the switch logic is testable
/// without a live Keychain (plan §2.4 / U10). A non-`bitcoind+` base always
/// resolves to `None`, regardless of either input (Esplora never touches
/// either source). Otherwise: `persist == true` returns whatever the
/// Keychain lookup found (today's unconditional behavior, byte-identical
/// for every user who never touches the new switch); `persist == false`
/// returns the in-session slot instead — the Keychain is not consulted at
/// all in that branch, by construction of the caller only doing the lookup
/// when `persist` is true (see `core_rpc_creds_for`).
pub fn resolve_core_rpc_creds<T>(base: &str, persist: bool, keychain_creds: Option<T>, session_creds: Option<T>) -> Option<T> {
    if !base.starts_with("bitcoind+") {
        return None;
    }
    if persist { keychain_creds } else { session_creds }
}

/// Whether `login` was entered for `node`. One that an older build saved names
/// no node: it is for the stored one, unless that was stored after it
/// (`core_rpc_old_login_void`).
fn login_is_for(login: &RpcLogin, node: &str, old_void: bool, stored_node: Option<&str>) -> bool {
    match &login.node {
        Some(n) => n == node,
        None => !old_void && stored_node == Some(node),
    }
}

fn login_is_for_stored_node(login: &RpcLogin, old_void: bool, stored_node: Option<&str>) -> bool {
    stored_node.is_some_and(|node| login_is_for(login, node, old_void, stored_node))
}

/// Where the login of a network is: [`State::core_rpc_login_source`]. It was made when the owner
/// asked, and the keychain is read later: a login entered in between names its own node, so it
/// is still sent to no other. No `Debug`, as [`RpcLogin`].
pub(in crate::app) struct LoginSource {
    network: Network,
    persist: bool,
    /// `core_rpc_migrate_pending`
    waits: bool,
    old_void: bool,
    stored_node: Option<String>,
    /// Only if it may be the one.
    session: Option<RpcLogin>,
}

impl LoginSource {
    /// See [`State::core_rpc_creds_for`]. Reads the keychain.
    pub(in crate::app) fn creds_for(self, base: &str) -> Option<NodeCreds> {
        let node = core_node_key(base)?;
        let (old_void, stored) = (self.old_void, self.stored_node.clone());
        let login = self.held()?;
        login_is_for(&login, &node, old_void, stored.as_deref()).then_some((login.user, login.pass))
    }

    /// See [`State::held_core_rpc_login`]. Reads the keychain.
    fn held(self) -> Option<RpcLogin> {
        let saved = if !self.persist {
            None
        } else {
            keychain::load_rpc_creds(self.network.as_str()).unwrap_or_else(|e| {
                println!("cb: rpc-creds load err={e}");
                None
            })
        };
        let for_stored = |l: &RpcLogin| login_is_for_stored_node(l, self.old_void, self.stored_node.as_deref());
        let persist = self.persist && (!self.waits || saved.as_ref().is_some_and(for_stored));
        resolve_core_rpc_creds("bitcoind+", persist, saved, self.session)
    }
}

/// Where a freshly typed/pasted RPC credential is written, given the
/// current "Save credentials" switch state (plan §2.4 / U10) — shared by
/// `on_set_node_core_creds` and `on_set_node_custom`'s inline-userinfo
/// path so a pasted `user:pass@host` can't become a persisted credential
/// behind the user's back just because it arrived via a different field.
/// `store`/`delete` are the Keychain operations, injected so this is
/// testable without a live Keychain: for `persist == false` neither is
/// ever called — the credential goes straight into `session_creds`
/// instead, and clearing both fields removes the session entry the same
/// way it deletes the Keychain item on the `persist == true` side.
pub fn route_core_rpc_creds(
    persist: bool,
    network_key: &str,
    login: RpcLogin,
    session_creds: &mut HashMap<String, RpcLogin>,
    store: impl FnOnce(&RpcLogin) -> Result<(), String>,
    delete: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let empty = login.user.is_empty() && login.pass.is_empty();
    if persist {
        if empty { delete() } else { store(&login) }
    } else {
        if empty {
            session_creds.remove(network_key);
        } else {
            session_creds.insert(network_key.to_string(), login);
        }
        Ok(())
    }
}

/// Core logic for flipping the "Save credentials" switch for one network —
/// factored out of the `on_set_node_core_save_creds` UI callback so the
/// ON→OFF deletion (design invariant: leaving a stale secret behind after
/// the user says "don't save" is worse than not having the feature) is
/// testable without a live Keychain. `delete`/`store` are injected exactly
/// like [`route_core_rpc_creds`]. Turning OFF unconditionally deletes
/// whatever the Keychain holds for this network and returns `login`, so the
/// caller can seed the session slot with it (continuity — the user doesn't lose
/// what they just typed, only where it lives); turning ON persists it, if there
/// is one, and returns `None` (nothing left to hold in session). Returns the
/// delete/store `Err` untouched so the caller can revert the UI toggle
/// rather than claim success.
pub fn apply_core_rpc_persist_toggle(
    enabled: bool,
    login: Option<RpcLogin>,
    delete: impl FnOnce() -> Result<(), String>,
    store: impl FnOnce(&RpcLogin) -> Result<(), String>,
) -> Result<Option<RpcLogin>, String> {
    if enabled {
        login.map_or(Ok(()), |l| store(&l))?;
        Ok(None)
    } else {
        delete()?;
        Ok(login)
    }
}

/// U11 defense-in-depth: `on_set_node_custom`'s inline-userinfo stripping
/// only ran on a URL typed/pasted THIS session — a `config.json` already
/// on disk (hand-edited, migrated from an older build, or written before
/// that stripping shipped) can still carry `bitcoind+http://user:pass@
/// host:port` verbatim, and would otherwise be loaded, used, and displayed
/// in the Settings field with the credential in plain sight. Applies
/// [`split_saved_url_userinfo`] to every entry of a just-loaded `node_urls` map,
/// rewriting it in place to the creds-free form (also when the userinfo has
/// no `:` and so no credential), and returns the `(network, user, pass)`
/// triples found in Bitcoin Core URLs (no other server [`takes_login`]) — in the SAME shape
/// `on_set_node_custom` routes through `route_core_rpc_creds`, so the
/// caller can treat a migrated credential exactly like a freshly typed
/// one. Pure / host-testable; does not touch the Keychain (the boot path
/// must make zero Keychain calls — see `flush_core_rpc_migration`).
pub fn migrate_inline_node_creds(node_urls: &mut HashMap<String, String>) -> InlineCredsMigration {
    let mut found = InlineCredsMigration { creds: Vec::new(), rewritten: false };
    for (net, url) in node_urls.iter_mut() {
        let (clean, creds) = split_saved_url_userinfo(url);
        if clean == *url {
            continue;
        }
        found.rewritten = true;
        url.zeroize();
        *url = clean;
        if let Some((user, pass)) = creds.filter(|_| takes_login(url)) {
            found.creds.push((net.clone(), user, pass));
        }
    }
    found
}

/// Take the login out of every entry of a just-loaded `explorers` map: it would
/// go into every transaction link. No login is kept, and an entry with no host
/// left is dropped ([`strip_saved_explorer_login`]). True when something
/// changed, so the config on disk must be written again.
pub fn strip_explorer_logins(explorers: &mut HashMap<String, String>) -> bool {
    let mut rewritten = false;
    explorers.retain(|_, url| {
        let clean = strip_saved_explorer_login(url);
        if clean.as_deref() == Some(url.as_str()) {
            return true;
        }
        rewritten = true;
        url.zeroize();
        let keep = clean.is_some();
        *url = clean.unwrap_or_default();
        keep
    });
    rewritten
}

/// What [`migrate_inline_node_creds`] took out of the loaded node URLs.
pub struct InlineCredsMigration {
    /// `(network, user, pass)` for every Core URL that held a credential.
    pub creds: Vec<(String, String, Zeroizing<String>)>,
    /// Some URL changed, so the config on disk must be written again. True
    /// with empty `creds` when a userinfo had no `:` or the server takes none.
    pub rewritten: bool,
}

/// Snapshot every PENDING record (sweep/consolidate txs AND notes) in
/// `store` into the (current-txid, first-input) pairs a worker thread needs
/// — shared by both the async and synchronous refresh paths so they exhibit
/// identical dropped-detection behavior.
pub fn gather_dropped_checks(store: &Store) -> Vec<DroppedCheck> {
    let tx_checks = store.txs.iter().filter(|t| t.status == NoteStatus::Pending).filter_map(|t| {
        let current_txid = t.txids.last()?.clone();
        let first = t.inputs.first()?;
        Some(DroppedCheck { current_txid, first_input: (first.txid.clone(), first.vout) })
    });
    let note_checks = store.notes.iter().filter(|n| n.status == NoteStatus::Pending).filter_map(|n| {
        let current_txid = n.txids.last()?.clone();
        let first = n.spent.first()?;
        Some(DroppedCheck { current_txid, first_input: (first.txid.clone(), first.vout) })
    });
    tx_checks.chain(note_checks).collect()
}

/// The worker-thread half of task #14: run `checks` (see
/// [`gather_dropped_checks`]) against a live `client`, returning the two
/// maps `RefreshResult` carries — `tx_lookup_status` once per DISTINCT
/// current txid, `outpoint_unspent` only for the ones that came back
/// `NotFound` (the common "still pending"/"confirmed" cases never pay for
/// the extra round trip).
pub fn fetch_dropped_checks(
    client: &ChainClient<AnyTransport>,
    address: &str,
    checks: &[DroppedCheck],
) -> (HashMap<String, TxLookupStatus>, HashMap<(String, u32), bool>) {
    let mut lookup = HashMap::new();
    let mut unspent = HashMap::new();
    for c in checks {
        let status = *lookup
            .entry(c.current_txid.clone())
            .or_insert_with(|| client.tx_lookup_status(&c.current_txid));
        if status == TxLookupStatus::NotFound {
            unspent.entry(c.first_input.clone()).or_insert_with(|| {
                client
                    .outpoint_unspent(address, &c.first_input.0, c.first_input.1)
                    .unwrap_or(false)
            });
        }
    }
    (lookup, unspent)
}

/// The UI-thread half: apply the two maps `fetch_dropped_checks` gathered
/// against `store`'s pending txs AND notes, logging `cb: tx-dropped
/// txid=<t>` once per NEW transition into dropped (task #14's log
/// contract).
pub fn apply_dropped_checks(
    store: &mut Store,
    lookup: &HashMap<String, TxLookupStatus>,
    unspent: &HashMap<(String, u32), bool>,
) {
    let lookup_fn = |txid: &str| lookup.get(txid).copied().unwrap_or(TxLookupStatus::Unknown);
    let unspent_fn = |_addr: &str, txid: &str, vout: u32| {
        unspent.get(&(txid.to_string(), vout)).copied()
    };
    let mut newly = store.resolve_dropped_tx(lookup_fn, unspent_fn);
    newly.extend(store.resolve_dropped_notes(lookup_fn, unspent_fn));
    for txid in newly {
        println!("cb: tx-dropped txid={txid}");
    }
}

/// The health line of an Electrum server that gave no status. It quotes nothing
/// of `e`: the text of a failed connection holds the address, and one saved by
/// an older build may hold a login, and a server's message can say anything.
/// Only the code of its error is logged.
fn server_problem(e: &app_core::Error) -> String {
    // `ElectrumTransport::call`: "electrum [code]: message".
    if let app_core::Error::Http(said) = e {
        if let Some((code, _)) = said.strip_prefix("electrum [").and_then(|s| s.split_once(']')) {
            if let Ok(code) = code.parse::<i64>() {
                eprintln!("node-health: electrum error code={code}");
            }
            return crate::copy::SERVER_ANSWERED_ERROR.to_string();
        }
    }
    if matches!(e, app_core::Error::Json(_)) {
        // An answer without what was asked for.
        return crate::copy::SERVER_ANSWERED_ERROR.to_string();
    }
    if is_node_address_error(&e.to_string()) {
        crate::copy::NODE_ADDRESS_INVALID.to_string()
    } else if e.to_string().starts_with("http: electrum+ssl ") {
        NO_SSL.to_string() // `AnyTransport::new` refused it
    } else {
        crate::copy::NODE_UNREACHABLE.to_string()
    }
}

/// Ask an Electrum server for its version and tip: the health line, and
/// whether it is a warning. Blocks: for a worker thread.
pub(in crate::app) fn check_electrum_server(client: Result<ChainClient<AnyTransport>, app_core::Error>, network: Network) -> (String, bool) {
    match client {
        Ok(client) => match &client.transport {
            AnyTransport::Electrum(t) => match t.server_status() {
                Ok(status) => format_electrum_status(&status, network, expected_genesis_hex(network)),
                Err(e) => (server_problem(&e), true),
            },
            _ => (String::new(), false),
        },
        Err(e) => (server_problem(&e), true),
    }
}

/// The same for a Bitcoin Core node: the health line, its caveat, and whether
/// it is a warning.
pub(in crate::app) fn check_core_node(client: Result<ChainClient<AnyTransport>, app_core::Error>) -> (String, String, bool) {
    match client {
        Ok(client) => match &client.transport {
            AnyTransport::Core(t) => match t.preflight() {
                Ok(status) => format_node_status(&status),
                Err(e) if is_node_address_error(&e.to_string()) => {
                    (crate::copy::NODE_ADDRESS_INVALID.to_string(), String::new(), true)
                }
                // The node ANSWERED — it just refused these credentials.
                // Saying "couldn't reach the node" there sends the user
                // hunting the address and the network instead of the one
                // thing that is wrong (Sal, Android pass 2026-09-10).
                Err(e) if e.is_auth_rejected() => {
                    (crate::copy::NODE_CREDENTIALS_REJECTED.to_string(), String::new(), true)
                }
                Err(app_core::Error::Transport(said)) if said.starts_with(app_core::chain::NODE_REDIRECTED) => {
                    eprintln!("node-health: {said}");
                    (crate::copy::SERVER_ANSWERED_ERROR.to_string(), String::new(), true)
                }
                Err(e) => {
                    eprintln!("node-health: unreachable: {e}");
                    (crate::copy::NODE_UNREACHABLE.to_string(), String::new(), true)
                }
            },
            // Unreachable: the caller checked that the base starts with
            // "bitcoind+", which `AnyTransport::new` always maps to Core.
            AnyTransport::Esplora(_) | AnyTransport::Electrum(_) => (String::new(), String::new(), false),
        },
        Err(e) if is_node_address_error(&e.to_string()) => {
            (crate::copy::NODE_ADDRESS_INVALID.to_string(), String::new(), true)
        }
        Err(e) => {
            eprintln!("node-health: unreachable: {e}");
            (crate::copy::NODE_UNREACHABLE.to_string(), String::new(), true)
        }
    }
}

impl State {
/// Populate the Settings node + explorer dropdown models, selected indices,
/// and custom-URL text from the device-level config (this network's entry).
/// The value is matched against the network's presets; a non-preset value
/// selects the trailing "Custom…" row and prefills its text field. An absent
/// entry (None) matches the first preset (mempool.space, the network default).
pub fn load_backend_settings(&mut self) {
    let st = self;
    fn fill(
        presets: Vec<(&'static str, Option<&'static str>)>,
        cur: Option<&str>,
    ) -> (Vec<String>, i32, String) {
        let mut opts: Vec<String> = presets.iter().map(|(l, _)| (*l).into()).collect();
        opts.push("Custom…".into());
        let idx = presets
            .iter()
            .position(|(_, u)| match (u, cur) {
                (None, None) => true,
                (Some(a), Some(b)) => *a == b,
                _ => false,
            })
            .unwrap_or(presets.len());
        let custom = if idx == presets.len() { cur.unwrap_or("") } else { "" };
        (opts, idx as i32, custom.into())
    }

    let net = st.network;
    let (n_opts, n_idx, n_custom, n_core_addr) =
        fill_node(node_presets(net), st.node_urls.get(net.as_str()).map(String::as_str));
    st.view.ui.node_options = n_opts.iter().map(|o| o.to_string()).collect();
    st.view.ui.node_index = n_idx;
    st.view.settings.node_custom_text = n_custom.to_string();
    st.view.ui.node_address_text = n_core_addr.into();

    let (e_opts, e_idx, e_custom) =
        fill(explorer_presets(net), st.explorers.get(net.as_str()).map(String::as_str));
    st.view.settings.explorer_options = e_opts.iter().map(|o| o.to_string()).collect();
    st.view.settings.explorer_index = e_idx;
    st.view.settings.explorer_custom_text = e_custom.to_string();
}

/// Populate the Bitcoin Core section of the node card (backend label + RPC
/// credential fields) from the CURRENT node config — called only from
/// Settings interactions (open, or a node/credentials edit while Settings
/// is open), never from `update_home`/the refresh paths. That is
/// what keeps RPC-credential Keychain reads off the hot path: this is the
/// "Settings opened" lazy-load point the plan's §2.4 asks for
/// (`plans/PLAN-graffito-app-core-rpc.md`), not something that runs on boot or
/// on every scan.
pub fn update_node_backend_ui(&mut self) {
    let st = self;
    let base = st.base_url();
    let is_core = base.as_deref().is_some_and(|b| b.starts_with("bitcoind+"));
    st.view.ui.node_is_core = is_core;
    st.view.ui.node_is_electrum = base.as_deref().is_some_and(|b| b.starts_with("electrum+"));
    st.view.ui.node_backend_label = base.as_deref().map(node_backend_label).unwrap_or("Esplora").into();
    // "Save credentials" switch (plan §2.4 / U10): a device-level per-network
    // preference, so it's meaningful even for an Esplora base (set it before
    // the early return) — the user may flip it before ever pointing at a
    // Core node.
    let persist = st.core_rpc_should_persist(st.network);
    st.view.settings.node_core_save_creds = persist;
    if !is_core {
        // Only the HEALTH line is about the active backend. The credential
        // fields are NOT: U12 reveals them as soon as "Bitcoin Core" is
        // picked in the dropdown (`node-core-row-selected`), which is
        // before any address has been submitted — so `is_core` is still
        // false while the user is filling them in. Blanking them here
        // wiped what they had just typed the moment anything called this,
        // most visibly the "Save credentials" button (Sal 2026-08-01):
        // it saves, then refreshes health, and the refresh emptied both
        // fields even though the save had succeeded.
        st.view.settings.node_health_text = "".into();
        st.view.settings.node_health_caveat = "".into();
        st.view.ui.node_health_warn = false;
    }
    // Credentials are per-NETWORK and independent of which backend is
    // currently active, so they are resolved the same way either way. Only
    // the login of another Core node than the stored one is never shown: the
    // next Save would send it to this one.
    // Safe w.r.t. the zero-launch-path-keychain-calls rule: every caller of
    // this function is a Settings tap (settings-open, the network, the node preset /
    // address / custom-URL handlers, and the two credential callbacks) —
    // none runs before the first frame.
    let net = st.network.as_str();
    let login = st.held_core_rpc_login(st.network);
    let login = login.filter(|l| st.stored_core_node(net).is_none() || st.login_is_for_stored_node(l, net));
    let (user, pass) = login.map_or_else(Default::default, |l| (l.user, l.pass));
    st.view.settings.node_core_user = user;
    st.view.settings.node_core_pass = pass.into();
}

/// Preflight a configured Bitcoin Core node (plan §2.2/§2.3/U4,
/// `CoreRpcTransport::preflight`) and render it honestly in Settings — a
/// bonus courtesy, never a gate: the user is never blocked from proceeding
/// on a pruned/scanning/no-txindex node, only told about it. A no-op for an
/// Esplora base (`update_node_backend_ui` clears the health line and
/// returns before any network call). Runs on a worker thread exactly like
/// the account-picker's used/new probe (`show_notebook_picker`) — a
/// one-off user-facing check, not a scan-lane job. Also the U11 lazy point
/// for `flush_core_rpc_migration` — a config.json loaded with an inline
/// credential still on it (see `migrate_inline_node_creds`) gets that
/// credential routed to the Keychain/session slot here, never on the
/// launch path.
pub fn refresh_node_health(&mut self) {
    let st = self;
    st.name_node_of_old_login();
    st.drop_login_of_another_node_with(keychain::delete_rpc_creds); // before the flush, which would save it
    st.flush_core_rpc_migration();
    st.update_node_backend_ui();
    let Some(base) = st.base_url() else { return };
    let network = st.network;
    if base.starts_with("electrum+") {
        // No credentials to wait for: dial the server, read its version and
        // tip, and refuse a server indexing another chain (genesis check).
        st.view.settings.node_health_text = "checking server…".into();
        st.view.settings.node_health_caveat = "".into();
        st.view.ui.node_health_warn = false;
        let weak = st.poster.clone();
        std::thread::spawn(move || {
            let _net_guard = NetOpGuard::new(weak.clone());
            let (text, warn) = check_electrum_server(open_client(&base, network, None), network);
            let r = NodeHealthResult { network, base: base.clone(), text: text.into(), caveat: String::new(), warn };
            post(&weak, move |st| st.apply_node_health_result(r));
        });
        return;
    }
    if !base.starts_with("bitcoind+") {
        return;
    }
    // Honest UI when credentials are missing (plan §2.4 / U10 design point
    // 5): with nothing to authenticate with, don't dial the node and let it
    // 401 into a generic "couldn't reach the node" line — say so directly.
    // Covers both the OFF-and-nothing-typed-this-session case and the
    // pre-existing ON-but-never-saved case identically.
    let creds = st.core_rpc_creds_for(&base, network);
    if creds.is_none() {
        let dropped = st.core_rpc_login_asked.contains(network.as_str());
        let text = if dropped { crate::copy::NODE_NEEDS_ITS_OWN_LOGIN } else { "enter RPC credentials to connect" };
        st.view.settings.node_health_text = text.into();
        st.view.settings.node_health_caveat = "".into();
        st.view.ui.node_health_warn = true;
        return;
    }
    st.view.settings.node_health_text = "checking node…".into();
        st.view.settings.node_health_caveat = "".into();
    st.view.ui.node_health_warn = false;
    let weak = st.poster.clone();
    std::thread::spawn(move || {
        let _net_guard = NetOpGuard::new(weak.clone());
        let (text, caveat, warn) = check_core_node(open_client(&base, network, creds));
        let r = NodeHealthResult { network, base: base.clone(), text: text.into(), caveat, warn };
        post(&weak, move |st| st.apply_node_health_result(r));
    });
}

/// Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md):
/// repaint every row from `st.compose_defaults` — called from
/// `update_settings_identity` (Settings open) and after every
/// `on_set_compose_default_*` handler so a save is reflected immediately.
pub fn update_compose_defaults_ui(&mut self) {
    let d = &self.compose_defaults;
    self.view.settings.compose_default_visibility = if d.visibility_private { "private" } else { "public" }.into();
    self.view.settings.compose_default_fee_tier = fee_tier_name(d.fee_tier).into();
    self.view.settings.compose_default_fee_rate = d.fee_rate.clone().into();
    self.view.settings.compose_default_gift = d.gift_sats.to_string().into();
    self.view.settings.compose_default_payfrom = d.pay_from.clone().into();
    self.view.settings.compose_default_coins = d.coins.clone().into();
    self.view.settings.compose_default_pq_mlkem = if d.pq_mlkem_off { "off" } else { "on" }.into();
}

pub fn on_set_compose_default_visibility(&mut self, v: String) {
    let private = v.as_str() != "public";
    self.compose_defaults.visibility_private = private;
    self.save_config();
    println!("cb: set-compose-default visibility={}", if private { "private" } else { "public" });
    self.update_compose_defaults_ui();
}

pub fn on_set_compose_default_fee(&mut self, tier: String, rate: String) {
    let idx = fee_tier_index(tier.as_str());
    self.compose_defaults.fee_tier = idx;
    if idx == 3 {
        self.compose_defaults.fee_rate = rate.trim().to_string();
    }
    self.save_config();
    if idx == 3 && !self.compose_defaults.fee_rate.is_empty() {
        println!("cb: set-compose-default fee=custom rate={}", self.compose_defaults.fee_rate);
    } else {
        println!("cb: set-compose-default fee={}", fee_tier_name(idx));
    }
    self.update_compose_defaults_ui();
}

/// Settings row: refuses (never saves) a gift below the 330-sat taproot
/// dust limit — this is the HARD gate half of the plan's dust rule (the
/// other half is the compose sheet's own refusal, `on_set_compose_gift`).
pub fn on_set_compose_default_gift(&mut self, t: String) {
    match t.trim().parse::<u64>() {
        Ok(n) if n >= DUST_SATS => {
            self.compose_defaults.gift_sats = n;
            self.save_config();
            println!("cb: set-compose-default gift={n}");
            self.view.settings.compose_default_gift_error = "".into();
        }
        _ => {
            println!("cb: set-compose-default gift=err below-dust");
            self.view.settings.compose_default_gift_error = crate::copy::gift_below_dust(DUST_SATS).into();
        }
    }
    // Always redisplay the STORED value (not necessarily what was just
    // typed) — a refused entry must not silently masquerade as saved.
    self.update_compose_defaults_ui();
}

pub fn on_set_compose_default_payfrom(&mut self, kind: String) {
    let kind = kind.to_string();
    self.compose_defaults.pay_from = kind.clone();
    self.save_config();
    println!("cb: set-compose-default pay-from={kind}");
    self.update_compose_defaults_ui();
}

pub fn on_set_compose_default_coins(&mut self, kind: String) {
    let kind = kind.to_string();
    self.compose_defaults.coins = kind.clone();
    self.save_config();
    println!("cb: set-compose-default coins={kind}");
    self.update_compose_defaults_ui();
}

pub fn on_set_compose_default_pq_mlkem(&mut self, v: String) {
    let off = v.as_str() == "off";
    self.compose_defaults.pq_mlkem_off = off;
    self.save_config();
    println!("cb: set-compose-default pq={}", if off { "off" } else { "on" });
    self.update_compose_defaults_ui();
}

/// Audit M2: say in Settings where the saved key is kept, and surface a
/// key-protection downgrade instead of letting it pass silently. Atomic reads
/// only, never a Keystore call: this runs on every activate, boot included.
///
/// Settings opening and every identity change come here through
/// `update_settings_identity`. The calls outside it are the places that can
/// change the answer without it: a reset, a re-store, a reveal's load and the
/// key store's answer to a tap that waited for the seed (`finish_unlock`).
pub(in crate::app) fn refresh_key_protection(&mut self) {
    let (level, degraded, apple) = reported_key_protection();
    let v = &mut self.view.settings;
    v.key_protection_degraded = self.ident.is_some() && degraded;
    let has_key = self.ident.as_ref().is_some_and(|i| !i.is_watch()) && !self.view.onboarding.key_lost;
    v.key_storage_line = key_storage_line(has_key && !degraded, level).into();
    let (title, body) = key_warning(v.key_protection_degraded, apple);
    v.key_warning_title = title.into();
    v.key_warning_body = body.into();
}

pub fn update_settings_identity(&mut self) {
    let st = self;
    st.update_compose_defaults_ui();
    let policy = st.lock_time_policy;
    st.view.settings.locktime_mode = policy.as_str().into();
    st.view.settings.locktime_text = st.lock_time().to_string().into();
    st.view.settings.locktime_effective = locktime_caption(policy, st.store.as_ref().map(|s| s.tip_height)).into();
    st.view.settings.settings_network = st.network.as_str().into();
    // Runs on every activate, including the import paths that never paint
    // home — see `update_identity_flags`.
    st.update_identity_flags();
    st.refresh_key_protection();
    let hierarchical = st.wallet_public().is_some_and(|w| w.hierarchical);
    st.view.settings.settings_hierarchical = hierarchical;
    if let Some(i) = &st.ident {
        let (active_n, archived_n) = st
            .notebooks
            .as_ref()
            .map(|ix| (ix.active(st.account).count(), ix.archived_count(st.account)))
            .unwrap_or((0, 0));
        let acct_part = if hierarchical { format!(" · account {}", st.account) } else { String::new() };
        st.view.settings.settings_identity = format!(
                "{}{} · {}{acct_part} · {} notebook{}{}",
                i.kind,
                if i.is_watch() { " · watch-only" } else { "" },
                st.network.as_str(),
                active_n,
                if active_n == 1 { "" } else { "s" },
                if archived_n > 0 { format!(" ({archived_n} archived)") } else { String::new() }
            )
            .into();
    }
    if let Some(store) = &st.store {
        st.view.settings.chunk_text = store.chunk_size.to_string().into();
    }
}

/// Identity-derived UI flags, refreshed on EVERY path that activates an
/// identity — not only the ones that paint home.
///
/// These lived in `update_home` alone, which meant they went stale after a
/// hierarchical seed import: `go_home_or_list` only calls `update_home` when
/// the notebook is already listed, and multi-notebook material deliberately
/// is not listed at import time, so the import landed on the notebook LIST
/// with both flags at their `false` defaults. Visible fallout: Settings hid
/// "Public keys" until the user opened a notebook once, and — worse — a
/// watch-only ranged xpub (also multi-notebook) left `watch-only` false, so
/// the UI offered "Private keys" and the compose surfaces for an identity
/// that has no private key. The Rust callbacks gate on `AppIdentity::full()`
/// so nothing could actually be signed, but the affordances should not have
/// been there. Boot was always fine — it calls `update_home` before landing.
pub fn update_identity_flags(&mut self) {
    let st = self;
    let Some(ident) = &st.ident else { return };
    st.view.ui.watch_only = ident.is_watch();
    // Single-key imports (wif/hex) have no account-level public material —
    // no xpub/descriptor to export — so hide the "Public keys" entry rather
    // than route to a dead-end hint (mirrors hiding Private for watch-only).
    st.view.settings.reveal_can_public = !matches!(ident.kind, "wif" | "hex");
}

/// Source Bitcoin Core RPC credentials for a `bitcoind+` base, honoring the
/// per-network "Save credentials" switch (`State::core_rpc_should_persist`,
/// plan §2.4 / U10). ON (the default — every pre-U10 install and every
/// network nobody has touched the switch for) reads the Keychain lazily,
/// exactly as before: this runs on every call, i.e. on every network
/// request against a Core backend, NOT once at boot or once at
/// Settings-open — deliberately, so caching the credential in `State`
/// itself never becomes tempting (the mistake that cost two shipped builds
/// on the identity item, builds 42/44). A plain, no-ACL keychain read has
/// no prompt to block on, so re-reading per request costs a little I/O and
/// nothing else. OFF reads the session-only slot on `State` instead and
/// the Keychain is never touched. Never called for an Esplora base (this
/// function's first check short-circuits before either source is
/// consulted). A Keychain error (never expected — this item carries no
/// ACL) degrades to no creds rather than failing the request outright; an
/// auth-required node then answers 401, which the caller already surfaces
/// as an ordinary network error — never a panic, never a credential in a
/// log line either way.
///
/// A login taken out of a saved URL is in the session slot, whatever the
/// switch says, until `flush_core_rpc_migration` saves it: while the network
/// is in `core_rpc_migrate_pending`, that one is used, unless the keychain
/// (read only when the switch is on) already holds one.
///
/// A login is only ever sent to the node it was entered for, and every request
/// gets its login here: for any other `base` there is none.
pub fn core_rpc_creds_for(&self, base: &str, network: Network) -> Option<NodeCreds> {
    self.core_rpc_login_source(network).creds_for(base)
}

/// All that decides on the login for `network` but the keychain itself, for a worker that reads it.
pub(in crate::app) fn core_rpc_login_source(&self, network: Network) -> LoginSource {
    let net = network.as_str();
    let persist = self.core_rpc_should_persist(network);
    let waits = self.core_rpc_migrate_pending.contains(net);
    LoginSource {
        network,
        persist,
        waits,
        old_void: self.core_rpc_old_login_void.contains(net),
        stored_node: self.stored_core_node(net),
        session: if persist && !waits { None } else { self.keys.core_rpc_session_creds.get(net).cloned() },
    }
}

/// The login held for `network`, whichever node it is for. One that waits in
/// `core_rpc_migrate_pending` is behind a saved one for the stored node only.
pub(in crate::app) fn held_core_rpc_login(&self, network: Network) -> Option<RpcLogin> {
    self.core_rpc_login_source(network).held()
}

/// The key of the Core node stored for `net`, if one is.
fn stored_core_node(&self, net: &str) -> Option<String> {
    self.node_urls.get(net).and_then(|u| core_node_key(u))
}

fn login_is_for_stored_node(&self, login: &RpcLogin, net: &str) -> bool {
    login_is_for_stored_node(login, self.core_rpc_old_login_void.contains(net), self.stored_core_node(net).as_deref())
}

/// Write `login` where the login of the active network is kept.
fn write_core_rpc_login(&mut self, login: RpcLogin) -> Result<(), String> {
    let net = self.network.as_str();
    route_core_rpc_creds(
        self.core_rpc_should_persist(self.network),
        net,
        login,
        &mut self.keys.core_rpc_session_creds,
        |l| keychain::store_rpc_creds(net, l),
        || keychain::delete_rpc_creds(net),
    )
}

/// A login that an older build saved gets the stored node written into it, the
/// first time Settings reads it. When that fails it is tried again.
fn name_node_of_old_login(&mut self) {
    let net = self.network.as_str();
    let old = self.held_core_rpc_login(self.network).filter(|l| l.node.is_none() && self.login_is_for_stored_node(l, net));
    if let Some(login) = old {
        let result = self.write_core_rpc_login(RpcLogin { node: self.stored_core_node(net), ..login });
        println!("cb: core-rpc-login node written ok={}", result.is_ok());
    }
}

/// Store the active network's node (`None`: the default one) and show it in
/// the address field. The only way a Settings handler changes it. The login
/// held keeps its own node; `refresh_node_health`, which every handler ends
/// with, removes it. Only one entered while no Core node was stored is for the
/// next node, this one. No order of the writes, and no failed one, gives a
/// login to a node it was not entered for.
fn store_node(&mut self, url: Option<String>) {
    self.name_node_of_old_login(); // while its node is still known
    let net = self.network.as_str();
    let old = self.stored_core_node(net);
    match url {
        Some(url) => self.node_urls.insert(net.to_string(), url),
        None => self.node_urls.remove(net),
    };
    let node = self.stored_core_node(net);
    if node != old {
        self.core_rpc_old_login_void.insert(net.to_string());
    }
    self.save_config();
    if old.is_none() && node.is_some() {
        if let Some(login) = self.held_core_rpc_login(self.network).filter(|l| l.node.as_deref() == Some("")) {
            let result = self.write_core_rpc_login(RpcLogin { node, ..login });
            println!("cb: core-rpc-login node written ok={}", result.is_ok());
        }
    }
    self.show_stored_node_address("");
}

/// Remove the login held for this network when it belongs to another Core node
/// than the stored one. While another kind of server is stored it stays, for
/// the way back. When the keychain fails, `core_rpc_creds_for` still keeps it
/// from being sent, and the next call tries again. Settings only, like
/// `flush_core_rpc_migration`: never on the launch path.
pub(in crate::app) fn drop_login_of_another_node_with(&mut self, delete: impl FnOnce(&str) -> Result<(), String>) {
    let net = self.network.as_str();
    if self.stored_core_node(net).is_none() {
        return;
    }
    let Some(login) = self.held_core_rpc_login(self.network).filter(|l| !self.login_is_for_stored_node(l, net)) else { return };
    self.keys.core_rpc_session_creds.remove(net);
    self.core_rpc_migrate_pending.remove(net);
    let result = if self.core_rpc_should_persist(self.network) { delete(net) } else { Ok(()) };
    self.keys.core_rpc_login_dropped.insert(net.to_string(), login);
    self.core_rpc_login_asked.insert(net.to_string());
    println!("cb: core-rpc-login of another node dropped ok={}", result.is_ok());
}

/// Save the login the user just typed (or cleared: both empty) for the active
/// network, through [`route_core_rpc_creds`]. It is for the Core node stored
/// now, or, when there is none, for the next one. It replaces a login that still
/// waits in `core_rpc_migrate_pending`, so that one is dropped FIRST: a later
/// flush would write it over the new one, or bring it back after a clear. The
/// login of another node that it replaces is remembered, only to be hidden.
/// Returns the state of the "Save credentials" switch with the result.
fn save_core_rpc_creds(&mut self, user: &str, pass: &str) -> (bool, Result<(), String>) {
    let net = self.network.as_str();
    let persist = self.core_rpc_should_persist(self.network);
    let replaced = self.held_core_rpc_login(self.network);
    if let Some(l) = replaced.filter(|l| l.node.as_deref() != Some("") && !self.login_is_for_stored_node(l, net)) {
        self.keys.core_rpc_login_dropped.insert(net.to_string(), l);
    }
    self.core_rpc_migrate_pending.remove(net);
    if persist {
        self.keys.core_rpc_session_creds.remove(net);
    }
    let result = self.write_core_rpc_login(self.typed_login(user, pass));
    if result.is_ok() && !(user.is_empty() && pass.is_empty()) {
        self.core_rpc_login_asked.remove(net);
    }
    (persist, result)
}

/// A login typed now: for the stored Core node, or for the next one.
fn typed_login(&self, user: &str, pass: &str) -> RpcLogin {
    let node = Some(self.stored_core_node(self.network.as_str()).unwrap_or_default());
    RpcLogin { user: user.to_string(), pass: Zeroizing::new(pass.to_string()), node }
}

/// A Core address from the address field, checked and in its stored form, with
/// the login typed inside it. The text shown for the stored node means that
/// node, although it leaves out a port that is not the network's default one.
fn check_core_address(&self, typed: &str) -> Result<(String, Option<NodeCreds>), String> {
    let stored = self.node_urls.get(self.network.as_str()).filter(|u| takes_login(u));
    match stored.filter(|u| display_core_url(u) == typed && check_custom_url(u, self.network).is_ok()) {
        Some(u) => Ok((u.clone(), None)),
        None => compose_core_url(typed, self.network),
    }
}

/// [`Self::check_core_address`] for the address that stands in the Core row
/// while its login is saved. `None`: nothing was typed there. The row shares
/// its field with the Electrum row, whose stored address is not one for it.
fn typed_core_address(&self) -> Result<Option<(String, Option<NodeCreds>)>, String> {
    let typed = Zeroizing::new(self.view.ui.node_address_text.trim().to_string());
    let stored = self.node_urls.get(self.network.as_str()).filter(|u| u.starts_with("electrum+"));
    if typed.is_empty() || stored.is_some_and(|u| display_electrum_url(u) == *typed) {
        return Ok(None);
    }
    self.check_core_address(&typed).map(Some)
}

/// The Keychain-touching follow-through to [`migrate_inline_node_creds`]:
/// route every network in `core_rpc_migrate_pending` to the Keychain (if
/// that network's "Save credentials" switch is on) or leave it in the
/// session-only slot (if it's off) — exactly like `on_set_node_custom`'s
/// inline-creds branch, reusing the same [`route_core_rpc_creds`]. Called
/// from `refresh_node_health`, which only ever runs from a Settings-screen
/// UI callback — NEVER the launch path, so a migrated credential's
/// Keychain write happens well after the first frame, never during boot
/// (if the app quits before that, the credential is lost and must be typed
/// again)
/// (the same "defer to a lazy point" rule U6/U10 already follow for their
/// own Keychain calls). A no-op (drains nothing) once the pending set is
/// empty, so repeat calls from every `refresh_node_health` invocation cost
/// nothing.
///
/// A login the keychain already holds for the stored node wins: the waiting
/// one is dropped. When
/// the keychain cannot be read or written, the network goes back into the
/// pending set: requests keep using the session login and the next call tries
/// again.
pub fn flush_core_rpc_migration(&mut self) {
    self.flush_core_rpc_migration_with(keychain::load_rpc_creds, keychain::store_rpc_creds);
}

/// [`Self::flush_core_rpc_migration`] with the keychain calls injected, so a
/// failing one can be tested.
pub(in crate::app) fn flush_core_rpc_migration_with(
    &mut self,
    load: impl Fn(&str) -> Result<Option<RpcLogin>, String>,
    store: impl Fn(&str, &RpcLogin) -> Result<(), String>,
) {
    let s = self;
    if s.core_rpc_migrate_pending.is_empty() {
        return;
    }
    let pending: Vec<String> = s.core_rpc_migrate_pending.drain().collect();
    for net in pending {
        let Some(login) = s.keys.core_rpc_session_creds.get(&net).cloned() else {
            continue;
        };
        let persist = core_rpc_persist_default_true(&s.core_rpc_save_creds, &net);
        let existing = if persist { load(&net).map(|c| c.is_some_and(|l| s.login_is_for_stored_node(&l, &net))) } else { Ok(false) };
        if existing == Ok(true) {
            s.keys.core_rpc_session_creds.remove(&net);
            println!("cb: core-rpc-migrate net={net} persist={persist} kept-existing");
            continue;
        }
        let result = existing.and_then(|_| {
            route_core_rpc_creds(
                persist,
                &net,
                login,
                &mut s.keys.core_rpc_session_creds,
                |l| store(&net, l),
                || Ok(()), // an empty login (`:@host`): nothing to save
            )
        });
        match result {
            Ok(()) => {
                // route_core_rpc_creds only touches session_creds on the
                // persist==false branch — a successful persist==true store
                // leaves our load-time stash sitting in memory uselessly
                // (never read once persisted — see `core_rpc_creds_for`),
                // so drop it explicitly, same as `on_set_node_core_save_creds`
                // does on its own ON transition.
                if persist {
                    s.keys.core_rpc_session_creds.remove(&net);
                }
                println!("cb: core-rpc-migrate net={net} persist={persist} ok");
            }
            Err(e) => {
                println!("cb: core-rpc-migrate net={net} persist={persist} err={e}");
                s.core_rpc_migrate_pending.insert(net); // the loop runs over the drained copy
            }
        }
    }
}
}

impl State {
/// Settings → "Block screenshots" (app-wide; with no saved choice, on in a
/// native Android release build and off elsewhere). Persists the choice
/// (the only writer of `block_screenshots_saved`) and publishes it; the native front ends decide from
/// `SettingsView::block_screenshots` whether their secret screens are hidden
/// from capture. A plain config write: no keychain call, no prompt.
pub fn on_set_block_screenshots(&mut self, on: bool) {
    println!("cb: block-screenshots {}", if on { "on" } else { "off" });
    self.block_screenshots = on;
    self.block_screenshots_saved = Some(on);
    self.view.settings.block_screenshots = on;
    self.save_config();
}

/// Whether the boot unlock shows the system prompt before it reads the saved
/// key: on unless the user turned it off, and only where it can be asked.
pub(crate) fn asks_to_unlock(&self) -> bool {
    self.can_ask_to_unlock && self.ask_to_unlock_saved != Some(false)
}

/// The front end says whether it can ask now ([`UiAction::SetCanAskToUnlock`]).
/// What the setting comes to is published; the saved choice stays, a prompt
/// that is up is not touched, and nothing is read.
pub(crate) fn on_set_can_ask_to_unlock(&mut self, can: bool) {
    if can != self.can_ask_to_unlock {
        println!("cb: can-ask-to-unlock {}", if can { "yes" } else { "no" });
    }
    self.can_ask_to_unlock = can;
    self.view.settings.ask_to_unlock = self.asks_to_unlock();
}

/// Settings → "Ask to unlock". On at once; off only after a fresh check of the
/// person ([`State::finish_ask_off`]). Neither reads the key.
pub fn on_set_ask_to_unlock(&mut self, on: bool) {
    if !self.can_ask_to_unlock {
        println!("cb: ask-to-unlock not offered");
        return;
    }
    if on {
        if self.ask_off == AskOff::Asked {
            self.ask_off = AskOff::Void;
        }
        if !self.asks_to_unlock() {
            self.save_ask_to_unlock(true);
        }
        return;
    }
    if !self.asks_to_unlock() {
        return;
    }
    // The boot check and a restore can have a prompt of their own up.
    if self.prompt_is_up() || self.boot_check_pending || self.welcome_busy != WelcomeBusy::Idle {
        println!("cb: ask-to-unlock busy");
        return;
    }
    println!("cb: ask-to-unlock check");
    self.view.ui.status = "".into();
    self.ask_off = AskOff::Asked;
    boot_keys::confirm_person(&self.poster, self.host.clone(), crate::copy::ASK_TO_UNLOCK_OFF_REASON, State::finish_ask_off);
}

/// The answer of that check. Not passed (cancelled, failed, timed out, or no
/// prompt at all): the setting stays on.
pub(in crate::app) fn finish_ask_off(&mut self, passed: bool) {
    let asked = std::mem::replace(&mut self.ask_off, AskOff::Idle);
    if asked != AskOff::Asked {
        println!("cb: ask-to-unlock stale-drop");
    } else if passed {
        self.save_ask_to_unlock(false);
    } else {
        println!("cb: ask-to-unlock kept");
        self.view.ui.status = crate::copy::ASK_TO_UNLOCK_KEPT.into();
    }
}

/// The only writer of `ask_to_unlock_saved`. A choice that could not be written
/// is not shown as made: the next launch would not follow it.
fn save_ask_to_unlock(&mut self, on: bool) {
    let was = self.ask_to_unlock_saved.replace(on);
    if let Err(e) = self.try_save_config() {
        println!("cb: ask-to-unlock save-err={:?}", e.kind());
        self.ask_to_unlock_saved = was;
        self.view.ui.status = crate::copy::ASK_TO_UNLOCK_UNSAVED.into();
    } else {
        println!("cb: ask-to-unlock {}", if on { "on" } else { "off" });
    }
    self.view.settings.ask_to_unlock = self.asks_to_unlock();
}

pub fn on_set_spending_enabled(&mut self, on: bool) {
        println!("cb: set-spending enabled={on}");
        if let Some(store) = self.store.as_mut() {
            store.spending_set_enabled(on);
        }
        self.save_spending();
        self.update_spending_ui();
        // No more scans of a wallet that is off: nothing else would clear its failure.
        if !on && crate::copy::ends_sync_failure(crate::copy::SPENDING_SCANNED, &self.view.ui.status) {
            self.view.ui.status = "".into();
        }
        if on && !self.spending_scanned {
            self.spending_refresh_async();
        }
    }

pub fn on_spending_refresh(&mut self) {
        self.spending_refresh_async();
    }

pub fn on_open_coins(&mut self) {
        println!("cb: open-coins");
        self.update_home();
        self.update_spending_ui();
        if self.view.ui.coins_segment.clone() == "spending" && self.spending_capable && !self.spending_scanned {
            self.spending_refresh_async();
        }
        self.view.ui.status = "".into();
        self.view.ui.screen = Route::Coins;
    }

pub fn on_open_source(&mut self) {
        println!("cb: open-source");
        let _ = self.host.open_url(SOURCE_URL);
    }

pub fn on_sweep_open(&mut self) {
        println!("cb: sweep-open");
        // The send-to picker's sweep entry lands on screen 16 (fee tiers
        // shown) once a destination is picked — lazily (re)fetch here so
        // it's ready by then (network-efficiency, 2026-07-23).
        self.refresh_fees_price();
        self.pending_spending_sweep_index = None; // a fresh manual pick, not the spending-wallet shortcut
        // A wallet sweep's inputs include spending-wallet coins — ALWAYS kick
        // a fresh scan here (not just when never-scanned). A prior scan can be
        // stale: coins may have arrived since, or gap-discovery may not have
        // reached the funded index yet, which showed ONLY notebook coins in
        // the sweep preview until the user backed out and re-entered. The scan
        // runs while the user is on the picker; apply_spending_refresh_result
        // repaints screen 16 with the spending coins when it lands.
        if self.spending_capable
            && self.store.as_ref().map(|st| st.spending.enabled).unwrap_or(false)
        {
            self.spending_refresh_async();
        }
        self.view.ui.sweep_kind = "sweep".into();
        self.set_pick_mode("sweep");
        self.pull_icloud_contacts_on_open();
        self.view.ui.contact_input = "".into();
        self.view.ui.status = "".into();
        self.view.ui.screen = Route::Contacts;
    }

pub fn on_spending_sweep_here(&mut self) {
        self.ensure_spending_source();
        let Some(src) = self.spending_source.clone() else {
            self.view.ui.status = "spending wallet unavailable for this identity".into();
            return;
        };
        let Some(idx) = self.store.as_ref().map(|st| st.spending.next_receive) else { return };
        let Ok(d) = src.derive(0, idx) else { return };
        self.pending_spending_sweep_index = Some(idx);
        self.view.ui.sweep_kind = "sweep".into();
        self.set_pick_mode("sweep");
        self.set_sweep_dest(d.address);
    }

pub fn on_open_info(&mut self, kind: String) {
        let (title, body): (&str, String) = match kind.as_str() {
            "about" => ("About", about_body(&*self.host)),
            "privacy" => ("Privacy", PRIVACY.to_string()),
            "help" => ("Help", HELP.to_string()),
            "faq" => ("Q & A", FAQ.to_string()),
            // Terms & disclaimer re-views through the SAME info screen (25) as
            // the others, so Settings sub-screens share one scroll-top UX. The
            // centered screen 24 is now purely the first-run accept gate.
            "terms" => ("Terms & disclaimer", DISCLAIMER.to_string()),
            _ => return,
        };
        self.view.info.info_title = title.into();
        self.view.info.info_body = body.as_str().into();
        // The Slint attribution rides the About entry only. Section 2 of the
        // Slint Royalty-free license makes it a condition of the grant, so
        // this flag is load-bearing, not cosmetic — see THIRD-PARTY.md.
        self.view.info.info_show_slint = kind.as_str() == "about";
        self.view.ui.screen = Route::Info;
        println!("cb: open-info {kind}");
    }

pub fn on_open_account_picker(&mut self) {
        let Some(material) = self.seed_or_say_unlock("account-picker") else { return };
        println!("cb: account-picker open");
        let page = self.account / 5;
        self.view.account_picker.account_pick_mode = "switch".into();
        show_account_picker(&mut self.view, &material, self.network, page, Some(self.account));
    }

pub fn on_set_network(&mut self, net: String) {
        let Some(n) = Network::from_str_opt(net.as_str()) else { return };
        if n == self.network {
            return;
        }
        // The seed first: without it the other network's wallet cannot open,
        // so an open wallet stays on this one and nothing changes.
        let material = crate::app::app_key_env()
            .map(|m| SeedCopy::session(m.into()))
            .or_else(|| self.seed_or_say_unlock("set-network"));
        if material.is_none() && self.ident.is_some() {
            return;
        }
        let before = (self.network, self.nb_index);
        self.network = n;
        println!("cb: set-network {}", self.network.as_str());
        // A message about the old network; the scans below show nothing here.
        self.view.ui.status = "".into();
        // Notebooks are PER-NETWORK (`notebooks-<net>-<fp8>.json`), so a
        // network is a wallet context exactly like an account is — reset to
        // notebook 0 the same way the Settings account switch does, or the
        // active index would carry over to a chain that may not list it.
        self.nb_index = 0;
        // With a wallet the config follows once that wallet is open here
        // (`activate` saves it): a stop in between must not start the next launch
        // on a network that this key does not open.
        if material.is_none() {
            self.save_config();
        }
        // Same key material, new network: re-derive + reload store.
        if let Some(m) = material {
            match self.activate_copy(&m) {
                Ok(()) => {
                    // A network this key has never touched starts with an
                    // EMPTY index, so the switch used to land on an empty
                    // notebook list (Sal 2026-08-01). Auto-create its first
                    // notebook, same guard and same wording as the account
                    // switch above. Safe w.r.t. gap discovery: activate()
                    // already decided `discovery_pending` from whether the
                    // index FILE existed, so writing an entry now cannot
                    // suppress the probe that recovers a used seed's other
                    // notebooks — it just means index 0 is listed first.
                    let empty = self
                        .notebooks
                        .as_ref()
                        .map(|ix| ix.active(self.account).count() == 0)
                        .unwrap_or(true);
                    if empty {
                        self.ensure_first_onboarded_notebook();
                    }
                    self.update_home();
                    self.update_notebook_list();
                    self.refresh_async();
                    self.spending_refresh_async(); // CHANGE 5
                }
                Err(_) => {
                    // The open wallet stays, and so does its network.
                    (self.network, self.nb_index) = before;
                    self.view.ui.status = crate::copy::NETWORK_NOT_CHANGED.into();
                }
            }
        }
        self.view.settings.settings_network = self.network.as_str().into();
        // Settings stays open: its node fields would go on showing the address
        // and the login of the other network's node, and the next Save send them.
        // Its health line, too, is about that node until this one is checked.
        self.load_backend_settings();
        self.refresh_node_health();
    }

pub fn on_set_chunk(&mut self, t: String) {
        match t.trim().parse::<usize>() {
            Ok(n) if (20..=100_000).contains(&n) => {
                if let Some(store) = &mut self.store {
                    store.chunk_size = n;
                }
                self.save_store();
                self.chunk = Some(n); // device-level: every notebook, on activate
                self.save_config();
                println!("cb: set-chunk-size {n} ok");
                self.view.settings.chunk_text = n.to_string().into();
                if n == 100_000 || n == 80 {
                    self.view.settings.chunk_custom = false;
                }
                self.view.ui.status = "".into();
            }
            _ => {
                println!("cb: set-chunk-size err=range");
                self.view.ui.status = "Bytes per piece must be 20 to 100000".into();
            }
        }
    }

pub fn on_set_locktime(&mut self, mode: String, height: String) {
        let policy = parse_locktime_mode(mode.as_str(), height.as_str());
        let Some(policy) = policy else {
            println!("cb: set-locktime err=range");
            self.view.ui.status = "locktime must be a block height below 500000000".into();
            return;
        };
        self.lock_time_policy = policy;
        if let Some(store) = &mut self.store {
            store.lock_time = policy; // device-level: every notebook, on activate
        }
        self.save_store();
        self.save_config();
        let effective = self.lock_time();
        println!("cb: set-locktime {} effective={effective} ok", policy.as_str());
        self.view.settings.locktime_mode = policy.as_str().into();
        self.view.settings.locktime_text = effective.to_string().into();
        self.view.settings.locktime_effective = locktime_caption(policy, self.store.as_ref().map(|st| st.tip_height)).into();
        self.view.ui.status = "".into();
    }

pub fn on_set_node_preset(&mut self, i: i32) {
        // Slint assigns `Ui.node-index` before calling this; a native front
        // end sends only the action, so record the selection here too.
        self.view.ui.node_index = i;
        let presets = node_presets(self.network);
        let i = i as usize;
        if i < presets.len() {
            self.store_node(presets[i].1.map(String::from));
            println!("cb: set-node-preset {}", presets[i].0);
        } else if i == presets.len() {
            println!("cb: set-node-preset core");
        } else if i == presets.len() + 1 {
            println!("cb: set-node-preset electrum");
        } else {
            println!("cb: set-node-preset custom");
        }
        self.view.ui.status = "".into();
        // Every preset is Esplora — this both clears a previously-active
        // Core node's credential fields/health line and is a no-op (no
        // network call) whenever the picker was already on Esplora.
        self.refresh_node_health();
    }

/// After a refusal the address field of the Core and Electrum rows still holds
/// what was typed, which may be a login: show what is stored, as Settings does
/// when it opens, but only an address of this row (`prefix`). One of the other
/// kind of server would be saved as this kind at the next submit.
fn show_stored_node_address(&mut self, prefix: &str) {
    let stored = self.node_urls.get(self.network.as_str()).map(String::as_str).filter(|u| u.starts_with(prefix));
    let (_, _, _, address) = fill_node(node_presets(self.network), stored);
    self.view.ui.node_address_text.zeroize();
    self.view.ui.node_address_text = address;
}

pub fn on_set_node_address(&mut self, t: String) {
        let t = Zeroizing::new(t); // it may hold a password
        match self.check_core_address(t.trim()) {
            Ok((v, inline_creds)) => {
                self.store_node(Some(v.clone()));
                println!("cb: set-node-address {v}");
                if let Some((user, pass)) = &inline_creds {
                    let (persist, result) = self.save_core_rpc_creds(user, pass);
                    match result {
                        Ok(()) => println!(
                            "cb: set-node-address inline-creds redacted stored=ok persist={persist}"
                        ),
                        Err(e) => {
                            println!("cb: set-node-address inline-creds redacted stored=err ({e})")
                        }
                    }
                }
                self.view.ui.status = "".into();
            }
            Err(msg) => {
                println!("cb: set-node-address err={msg}");
                self.show_stored_node_address("bitcoind+");
                self.view.ui.status = format!("Bitcoin node address: {msg}").into();
            }
        }
        self.refresh_node_health();
    }

/// The "Electrum server" row's field (plans/PLAN-graffito-electrum.md): store
/// `electrum+tcp://host:port`, redisplay it canonically, then check the
/// server (version, tip, and that it indexes THIS network's chain).
pub fn on_set_node_electrum_address(&mut self, t: String) {
        let t = Zeroizing::new(t); // it may hold a password
        match compose_electrum_url(t.trim(), self.network) {
            Ok(v) => {
                self.store_node(Some(v.clone()));
                println!("cb: set-node-address {v}");
                self.view.ui.status = "".into();
            }
            Err(msg) => {
                println!("cb: set-node-address err={msg}");
                self.show_stored_node_address("electrum+");
                self.view.ui.status = format!("Electrum server: {msg}").into();
            }
        }
        self.refresh_node_health();
    }

pub fn on_set_node_custom(&mut self, t: String) {
        let net = self.network.as_str().to_string();
        // Strip any inline `user:pass@` userinfo BEFORE it ever reaches
        // config.json or this `cb:` log line (plan §2.4 — "the stored node
        // URL must contain NO credentials"). A pasted
        // `bitcoind+http://user:pass@host:8332` is routed exactly like the
        // credential fields below (`route_core_rpc_creds` — Keychain when
        // the "Save credentials" switch is on, the session-only slot when
        // it's off, so a pasted credential can't become a persisted one
        // behind the user's back); the value that gets
        // stored/logged/displayed is always the creds-free form.
        // Any other kind of server takes no login, so one is dropped.
        let t = Zeroizing::new(t);
        // An empty field removes a custom address only. With a node of another
        // row stored the field is empty anyway (after a refusal, or when it was
        // just opened), so submitting it changes nothing, and the status says what to enter.
        if t.trim().is_empty() {
            let stored = self.node_urls.get(&net).map(String::as_str);
            if fill_node(node_presets(self.network), stored).2.is_empty() {
                println!("cb: set-node-custom unchanged");
                self.view.settings.node_custom_text = String::new();
                self.view.ui.status = format!("Bitcoin node address: {FULL_ADDRESS}");
                return;
            }
        }
        let (v, inline_creds) = split_url_userinfo(t.trim());
        let had_login = v != t.trim();
        let checked = if t.trim().is_empty() {
            Ok(v) // the default
        } else if is_ambiguous_node_url(t.trim()) {
            Err(UNCLEAR_ADDRESS.to_string())
        } else {
            check_custom_url(&v, self.network)
        };
        let v = match checked {
            Ok(v) => v,
            Err(msg) => {
                println!("cb: set-node-address err={msg}");
                // The field still holds what was typed: show what Settings
                // shows there when it opens.
                let stored = self.node_urls.get(&net).map(String::as_str);
                let (_, _, custom, _) = fill_node(node_presets(self.network), stored);
                self.view.settings.node_custom_text.zeroize();
                self.view.settings.node_custom_text = custom;
                self.view.ui.status = format!("Bitcoin node address: {msg}");
                self.refresh_node_health();
                return;
            }
        };
        if v != t.trim() {
            // The field still holds what was typed: show what is stored.
            self.view.settings.node_custom_text = v.clone();
        }
        self.store_node((!v.is_empty()).then(|| v.clone()));
        println!("cb: set-node-custom {}", if v.is_empty() { "default" } else { &v });
        if let Some((user, pass)) = inline_creds.as_ref().filter(|_| takes_login(&v)) {
            let (persist, result) = self.save_core_rpc_creds(user, pass);
            match result {
                Ok(()) => println!(
                    "cb: set-node-custom inline-creds redacted stored=ok persist={persist}"
                ),
                Err(e) => println!("cb: set-node-custom inline-creds redacted stored=err ({e})"),
            }
        }
        self.view.ui.status = if had_login && !takes_login(&v) {
            "Bitcoin node address: saved without the login — this kind of server takes no username or password".into()
        } else {
            "".into()
        };
        self.refresh_node_health();
    }

/// `pass` is borrowed from the action's `Secret`; this handler makes no plain
/// copy of it.
///
/// The login is for the address that stands in the field next to it, so a new
/// address is stored with it, or nothing is when the address is refused. A
/// login typed inside that address is the one saved, as when the address is
/// submitted alone.
pub fn on_set_node_core_creds(&mut self, user: String, pass: &str) {
        let user = user.trim().to_string();
        let address = match self.typed_core_address() {
            Ok(a) => a,
            Err(msg) => {
                println!("cb: set-node-core-creds err={msg}");
                // All three fields show what is stored: the typed login next to
                // the stored address would go to that node at the next Save.
                self.show_stored_node_address("bitcoind+");
                self.update_node_backend_ui();
                self.view.ui.status = format!("Bitcoin node address: {msg}");
                return;
            }
        };
        let (url, inline_creds) = address.map_or((None, None), |(url, creds)| (Some(url), creds));
        let node = url.as_deref().and_then(core_node_key).or_else(|| self.stored_core_node(self.network.as_str()));
        let (user, pass) = inline_creds.as_ref().map_or((user.as_str(), pass), |(u, p)| (u.as_str(), p.as_str()));
        // The fields are filled with the login held. Sent back unchanged it is
        // still the login of its own node, not one entered for this node.
        let unchanged = inline_creds.is_none()
            && self.held_core_rpc_login(self.network).is_some_and(|l| {
                l.user == user && l.pass.as_str() == pass && l.node.as_deref() != Some("") && (node.is_none() || l.node != node)
            });
        if let Some(url) = url {
            println!("cb: set-node-address {url}");
            self.store_node(Some(url));
        }
        if unchanged {
            println!("cb: set-node-core-creds unchanged");
            self.view.ui.status = "".into();
            self.refresh_node_health();
            return;
        }
        let (persist, result) = self.save_core_rpc_creds(user, pass);
        match &result {
            Ok(()) => println!(
                "cb: set-node-core-creds ok user_len={} pass_len={} persist={persist}",
                user.len(),
                pass.len()
            ),
            Err(e) => println!("cb: set-node-core-creds err={e}"),
        }
        self.view.ui.status = if result.is_ok() { "".into() } else { "couldn't save RPC credentials".into() };
        self.refresh_node_health();
        if result.is_err() {
            // A FAILED save stored nothing, so the refresh above resolves
            // this network's credentials as absent and empties the fields —
            // destroying what the user typed on top of not saving it. Put
            // it back so they can fix the cause and press Save again
            // (reproducible on any unsigned dev build, where SecItemAdd
            // returns -34018).
            self.view.settings.node_core_user = user.into();
            self.view.settings.node_core_pass = pass.into();
        }
    }

pub fn on_set_node_core_save_creds(&mut self, enabled: bool) {
        let net = self.network.as_str().to_string();
        let net_key = net.clone();
        let typed = (
            self.view.settings.node_core_user.to_string(),
            Zeroizing::new(self.view.settings.node_core_pass.as_str().to_string()),
        );
        // With the address of another node typed (or a bad one), the login on
        // the screen is not for the stored node: move the one held instead, and
        // leave the typed one on the screen.
        let stored = self.stored_core_node(&net);
        let for_another = match self.typed_core_address() {
            Ok(Some((url, _))) => core_node_key(&url) != stored,
            Ok(None) => false,
            Err(_) => true,
        };
        let held = self.held_core_rpc_login(self.network);
        let is_typed = |l: &RpcLogin| l.user == typed.0 && l.pass == typed.1;
        // What is held keeps its node; a login typed here is for the stored one.
        let login = if for_another || held.as_ref().is_some_and(is_typed) {
            held
        } else {
            Some(self.typed_login(&typed.0, &typed.1)).filter(|_| !(typed.0.is_empty() && typed.1.is_empty()))
        };
        let holds_one = login.is_some();
        let result = apply_core_rpc_persist_toggle(
            enabled,
            login,
            || keychain::delete_rpc_creds(&net),
            |l| keychain::store_rpc_creds(&net, l),
        );
        match result {
            Ok(session) => {
                if holds_one {
                    self.core_rpc_login_asked.remove(&net);
                }
                self.core_rpc_save_creds.insert(net_key.clone(), enabled);
                match session {
                    Some(entry) => {
                        self.keys.core_rpc_session_creds.insert(net_key, entry);
                    }
                    None => {
                        self.keys.core_rpc_session_creds.remove(&net_key);
                    }
                }
                self.save_config();
                println!("cb: set-node-core-save-creds {enabled} ok");
            }
            Err(e) => {
                self.view.settings.node_core_save_creds = !enabled;
                println!("cb: set-node-core-save-creds {enabled} err={e}");
            }
        }
        self.update_node_backend_ui();
        self.refresh_node_health();
        if for_another {
            self.view.settings.node_core_user = typed.0;
            self.view.settings.node_core_pass = typed.1.into();
        }
    }

pub fn on_set_explorer_preset(&mut self, i: i32) {
        let net = self.network.as_str().to_string();
        let presets = explorer_presets(self.network);
        let i = i as usize;
        if i < presets.len() {
            match presets[i].1 {
                Some(url) => { self.explorers.insert(net, url.to_string()); }
                None => { self.explorers.remove(&net); }
            }
            self.save_config();
            self.update_activity(); // refresh live Explorer links
            println!("cb: set-explorer-preset {}", presets[i].0);
        } else {
            println!("cb: set-explorer-preset custom");
        }
        self.view.ui.status = "".into();
    }

pub fn on_set_explorer_custom(&mut self, t: String) {
        let net = self.network.as_str().to_string();
        let t = Zeroizing::new(t);
        // The address goes into config.json, the log line below and every
        // transaction link, so one that may hold a login is refused, and so is
        // one without a web scheme or a valid host. An empty field
        // removes a custom address, and changes nothing while a preset is stored.
        if t.trim().is_empty() {
            let stored = self.explorers.get(&net).map(String::as_str);
            if explorer_presets(self.network).iter().any(|(_, url)| *url == stored) {
                println!("cb: set-explorer-custom unchanged");
                self.view.settings.explorer_custom_text = String::new();
                self.view.ui.status = format!("Block explorer: {EXPLORER_NO_HOST}");
                return;
            }
        }
        let refusal = if t.contains('@') {
            Some(EXPLORER_LOGIN)
        } else {
            // `name:text`, a login without its `@`, is no host and port.
            let ok = t.trim().is_empty() || (is_web_url(t.trim()) && is_host_port(node_url_authority(t.trim())));
            (!ok).then_some(EXPLORER_NO_HOST)
        };
        if let Some(msg) = refusal {
            println!("cb: set-explorer-custom err={msg}");
            // The field still holds what was typed: show what is stored.
            self.view.settings.explorer_custom_text.zeroize();
            self.view.settings.explorer_custom_text = self.explorers.get(&net).cloned().unwrap_or_default();
            self.view.ui.status = format!("Block explorer: {msg}");
            return;
        }
        let v = t.trim().to_string();
        if v.is_empty() {
            self.explorers.remove(&net);
        } else {
            self.explorers.insert(net, v.clone());
        }
        self.save_config();
        self.update_activity(); // refresh live Explorer links
        println!("cb: set-explorer-custom {}", if v.is_empty() { "default" } else { &v });
        self.view.ui.status = "".into();
    }

pub fn on_reveal_public(&mut self) {
        let material = crate::app::app_key_env()
            .map(zeroize::Zeroizing::new)
            .or_else(|| self.keys.material.copy());
        let Some(material) = material else {
            self.view.public_keys.reveal_public_rows = Vec::new();
            self.view.ui.reveal_fingerprint = "".into();
            self.view.ui.reveal_public_hint = "No key material cached this session — open Private keys once (it re-authenticates), or restart the app."
                    .into();
            self.view.ui.screen = Route::PublicKeys;
            println!("cb: reveal-public no-material");
            return;
        };
        match app_core::keyexport::export_formats(&material, self.network, self.account, self.nb_index) {
            Ok(f) => {
                let mut rows: Vec<crate::RevealRow> = Vec::new();
                if let Some(v) = f.account_xpub.as_deref() {
                    rows.push(crate::RevealRow {
                        label: "Account xpub".into(),
                        value: v.into(),
                        qr: qr::qr_matrix(v),
                        expanded: false,
                    });
                }
                if let Some(v) = f.descriptor.as_deref() {
                    rows.push(crate::RevealRow {
                        label: "Descriptor (tr)".into(),
                        value: v.into(),
                        qr: qr::qr_matrix(v),
                        expanded: false,
                    });
                }
                let fp_line = match f.fingerprint.as_deref() {
                    Some(fp) => format!("{fp} · account {}", self.account),
                    None => format!("account {}", self.account),
                };
                println!("cb: reveal-public ok rows={}", rows.len());
                self.view.ui.reveal_fingerprint = fp_line.into();
                let no_rows = rows.is_empty();
                self.view.public_keys.reveal_public_rows = rows;
                // A single hex/WIF key import has a leaf key but no account
                // node — legitimately nothing public to export. Explain the
                // empty screen instead of leaving it blank.
                self.view.ui.reveal_public_hint = if no_rows {
                    "This key has no account-level public material — a single hex/WIF import can't yield a watch-only xpub or descriptor.".into()
                } else {
                    "".into()
                };
            }
            Err(e) => {
                self.view.public_keys.reveal_public_rows = Vec::new();
                self.view.ui.reveal_public_hint = format!("Couldn't derive public keys: {e}").into();
                println!("cb: reveal-public err");
            }
        }
        self.view.ui.screen = Route::PublicKeys;
    }

/// Settings → Private keys. The biometric/keychain gate waits for a HUMAN,
    /// so it runs on a worker thread and the result comes back through `post`
    /// (the same trampoline as the deferred auto-unlock). On Android the app's
    /// native thread is ALSO the thread that drains touch input, so blocking
    /// it on the prompt tripped the 5 s input watchdog ("Graffito isn't
    /// responding") the moment anything was touched while the prompt was up
    /// (Sal's Pixel, 2026-09-05). On Apple the system prompt is modal, so this
    /// only matters for the watchdog — but one shape for all platforms.
    pub fn on_reveal_private(&mut self) {
        self.view.ui.status = "".into();
        let wallet = self.wallet_poster();
        let cell = self.keys.material.clone();
        std::thread::spawn(move || {
            // A panicked read still answers, or `reveal_asked` would stay set
            // and every later prompt be refused.
            let r = std::panic::catch_unwind(|| keychain::reveal_secret(KEYCHAIN_ACCOUNT, "reveal your keys"))
                .unwrap_or_else(|_| Err(boot_keys::KEYCHAIN_WORKER_FAILED.to_string()));
            let r = cell.hold_for_return(r);
            wallet.post(move |st| st.apply_reveal_private(r.take()));
        });
        self.keys.reveal_asked = true;
    }

    pub(in crate::app) fn apply_reveal_private(&mut self, r: Result<Option<Zeroizing<String>>, String>) {
        self.keys.reveal_asked = false;
        self.note_seed_read(&r);
        match r {
            Ok(Some(_)) if self.keys.material.is_away() => {
                println!("cb: reveal-private away");
                self.view.ui.status = "authentication cancelled".into();
            }
            Ok(Some(secret)) => {
                match app_core::keyexport::export_formats(&secret, self.network, self.account, self.nb_index)
                {
                    Ok(f) => {
                        let fp_line = match f.fingerprint.as_deref() {
                            Some(fp) => format!("{fp} · account {}", self.account),
                            None => format!("account {}", self.account),
                        };
                        self.view.ui.reveal_fingerprint = fp_line.into();
                        self.view.private_keys.reveal_has_recovery = f.mnemonic.is_some();
                        self.view.private_keys.reveal_has_xprv = f.account_xprv.is_some();
                        self.view.private_keys.reveal_has_hex = f.leaf_hex.is_some();
                        self.view.private_keys.reveal_has_wif = f.leaf_wif.is_some();
                        // Nothing selected yet — the screen shows only the
                        // pills until one is tapped.
                        self.view.ui.reveal_private_format = "".into();
                        self.view.private_keys.reveal_private_value = "".into();
                        self.view.private_keys.reveal_private_qr = Default::default();
                        self.view.private_keys.reveal_words_col1 = "".into();
                        self.view.private_keys.reveal_word_list = Default::default();
                        self.view.private_keys.reveal_words_col2 = "".into();
                        self.view.private_keys.reveal_show_seedqr = false;
                        self.view.private_keys.reveal_seedqr_image = Default::default();
                        // Hex/WIF picker: the active account's notebooks,
                        // defaulting to the active notebook. Hidden in the UI
                        // for recovery/xprv, but harmless to populate always.
                        self.view.private_keys.reveal_nb_rows = self.private_nb_rows();
                        self.view.private_keys.reveal_nb_index = self.nb_index as i32;
                        println!("cb: reveal-private ok");
                        self.keys.reveal_formats = Some(f);
                        self.view.ui.status = "".into();
                        self.view.ui.screen = Route::PrivateKeys;
                    }
                    Err(_) => {
                        println!("cb: reveal-private err");
                        self.view.ui.status = crate::copy::KEY_NOT_SHOWN.into();
                    }
                }
            }
            Ok(None) => {
                println!("cb: reveal-private no-key");
                self.view.ui.status = crate::copy::NO_KEY_TO_REVEAL.into();
            }
            Err(e) if keychain::is_key_lost(&e) => {
                println!("cb: reveal-private key-lost");
                // Settings has no key-lost card: the status names the state
                // here, and the persistent flag carries it to Welcome.
                self.view.ui.status = crate::copy::KEYSTORE_KEY_LOST_TITLE.into();
                self.view.onboarding.set_key_lost();
            }
            Err(e) if keychain::is_not_unlocked(&e) => {
                println!("cb: reveal-private cancelled");
                self.view.ui.status = "authentication cancelled".into();
            }
            Err(e) => {
                println!("cb: reveal-private err={e}");
                self.view.ui.status = crate::copy::SAVED_KEY_UNREAD_REVEAL.into();
            }
        }
        // The load may be the first to read the level, or have found the key
        // gone, and Back to Settings does not recompute the line.
        self.refresh_key_protection();
    }

pub fn on_open_pq_keys(&mut self) {
        // User-initiated — the LAUNCH-PATH rule's other sanctioned door for
        // loading an imported ML-KEM secret from the Keychain this session
        // (a no-op once already cached).
        self.ensure_pq_imported_loaded();
        // The key that an erase left is shown here, with its Remove.
        self.keys.pq_look.left = false;
        self.clear_status_if(crate::copy::QUANTUM_KEY_LEFT);
        self.view.quantum_keys.pq_import_text = "".into();
        self.view.quantum_keys.pq_import_error = self.quantum_key_problem().into();
        self.view.ui.pq_import_source = "".into();
        self.view.ui.pq_show_backup_confirm = false;
        self.view.quantum_keys.pq_gen_extra = "".into();
        self.view.ui.pq_show_replace_confirm = false;
        self.view.ui.pq_show_export_private_confirm = false;
        self.view.modals.pq_imported_private_value = "".into();
        self.view.modals.pq_imported_private_qr = Default::default();
        self.pq_pending_replace = None;
        self.update_pq_keys_screen();
        // Where Back goes: Compose, when opened from there (`back_step`).
        // Settings keeps its own origin, so only a stale marker is dropped.
        match self.view.ui.screen {
            Route::Compose => {
                self.view.compose.card_open = false;
                self.view.compose.sheet_kind = "".into();
                self.view.ui.return_screen = Route::QuantumKeys;
            }
            Route::QuantumKeys => {}
            _ if self.view.ui.return_screen == Route::QuantumKeys => self.view.ui.return_screen = Route::Home,
            _ => {}
        }
        self.view.ui.screen = Route::QuantumKeys;
        // Log-contract landing signal (graffito-app-selfpq.sh) — emitted
        // LAST, after ensure_pq_imported_loaded (which blocks on a
        // SecurityAgent keychain prompt on a freshly-resigned debug build)
        // and set_screen, so it fires only once the screen is truly shown.
        println!("cb: pq-keys open");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SettingsAction, TestHost};

    /// The password reaches the credential store exactly as typed, spaces
    /// included (only the user name is trimmed). "Save credentials" is off,
    /// so the store is the session slot and no keychain is asked.
    #[test]
    fn node_core_creds_action_stores_the_password_as_typed() {
        let mut st = State::stub(
            Arc::new(TestHost::new()),
            Network::Regtest,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        let net = st.network.as_str().to_string();
        st.node_urls.insert(net.clone(), "bitcoind+http://127.0.0.1:1".into()); // nothing listens there
        st.core_rpc_save_creds.insert(net.clone(), false);
        let set = |u: &str, p: &str| SettingsAction::SetNodeCoreCreds(u.into(), crate::Secret::from(p));
        st.dispatch_settings(set(" alice ", " test pass "));
        let l = st.keys.core_rpc_session_creds.get(&net).expect("a session entry");
        assert_eq!((l.user.as_str(), l.pass.as_str()), ("alice", " test pass "));
        st.dispatch_settings(set("", ""));
        assert!(!st.keys.core_rpc_session_creds.contains_key(&net), "clearing both fields removes it");
    }

    /// A password stripped from a saved node URL reaches the keychain item as
    /// it was, in the stored `user`, newline, `pass` form, and leaves the
    /// session slot. The stub `State` keeps this in the in-memory keychain.
    #[test]
    fn migrated_rpc_password_is_stored_unchanged() {
        let mut st = State::stub(
            Arc::new(TestHost::new()),
            Network::Signet,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        assert!(graffito_platform::memory_keychain_forced());
        let net = Network::Signet.as_str().to_string();
        let creds = ("alice".to_string(), Zeroizing::new(" test pass ".to_string()));
        st.keys.core_rpc_session_creds.insert(net.clone(), RpcLogin { user: creds.0.clone(), pass: creds.1.clone(), node: None });
        st.core_rpc_migrate_pending.insert(net.clone());
        st.node_urls.insert(net.clone(), "bitcoind+http://127.0.0.1:1".into());
        st.flush_core_rpc_migration();
        assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty());
        let raw = keychain::load_secret_protected("rpc-creds-signet", "").unwrap();
        assert_eq!(raw.as_ref().map(|s| s.as_str()), Some("alice\n test pass "));
        assert_eq!(st.core_rpc_creds_for("bitcoind+http://127.0.0.1:1", Network::Signet), Some(creds));
        keychain::delete_rpc_creds(&net).unwrap();
    }

    /// Settings pins `ui.status`, so opening it must not show what another
    /// screen left there. Back from one of its own sub-screens is not an
    /// opening: a message set there is still shown.
    #[test]
    fn opening_settings_drops_another_screens_status_and_back_keeps_its_own() {
        let opens: [fn(&mut State); 2] = [
            |st| st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Settings)),
            |st| st.dispatch_notebooks(crate::NotebooksAction::SettingsOpen),
        ];
        for open in opens {
            let mut st = State::stub(
                Arc::new(TestHost::new()),
                Network::Regtest,
                HashMap::new(),
                HashMap::new(),
                HashMap::new(),
                HashMap::new(),
            );
            st.view.ui.screen = Route::Notebooks;
            st.view.ui.status = "synced · 5 notes".into();
            open(&mut st);
            assert_eq!(st.view.ui.screen, Route::Settings);
            assert_eq!(st.view.ui.status, "", "left over from another screen");

            st.dispatch_settings(SettingsAction::OpenPqKeys);
            assert_eq!(st.view.ui.screen, Route::QuantumKeys, "precondition: on a sub-screen");
            st.view.ui.status = "a result of the sub-screen".into();
            // The app's own back (the driver sends `NavBack` here).
            assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
            assert_eq!(st.view.ui.screen, Route::Settings);
            assert_eq!(st.view.ui.status, "a result of the sub-screen");
        }
    }
}

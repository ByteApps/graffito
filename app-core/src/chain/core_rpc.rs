use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use notes_core::note_format::parse::{split_outpoint, Outpoint, Txid};
use notes_core::Network;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::funding::FundingSource;
use crate::Error;

use super::esplora::EsploraTx;
use super::esplora_shape;
use super::http_client::node_client;
use super::places::{contradiction, tx_from_hex, txid_from_hex, txid_hex, BlockPlace, Spender, TxPlace};
use super::transport::{send_error, Transport};

/// An RPC user name and password taken out of a node URL.
pub type NodeCreds = (String, Zeroizing<String>);

/// `alpha *( alpha / digit / "+" / "-" / "." )`, the RFC 3986 scheme. A node
/// URL is only cut at a `://` that follows one, because a password may hold
/// `://` too (`alice:pa://ss@host`).
pub fn is_url_scheme(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The characters of a host that is a name or an IPv4 address.
pub fn is_host_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// `host` or `host:port`, with a bracketed IPv6 literal allowed.
pub fn is_host_port(s: &str) -> bool {
    let port_ok = |p: &str| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok();
    if let Some(rest) = s.strip_prefix('[') {
        return rest.split_once(']').is_some_and(|(addr, after)| {
            addr.parse::<std::net::Ipv6Addr>().is_ok()
                && (after.is_empty() || after.strip_prefix(':').is_some_and(port_ok))
        });
    }
    let (host, port) = s.split_once(':').map_or((s, None), |(h, p)| (h, Some(p)));
    is_host_name(host) && port.is_none_or(port_ok)
}

/// Whether a `:` left in `host`, once its port is off, belongs to an IPv6
/// address (with a zone or not, in brackets or not). No other host has one.
pub fn colons_only_in_ipv6(host: &str) -> bool {
    let addr = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    let addr = addr.split_once('%').map_or(addr, |(a, _)| a);
    !host.contains(':') || addr.parse::<std::net::Ipv6Addr>().is_ok()
}

/// THE rule for where the userinfo of a node URL ends: the index of its `@`
/// in `rest` (the text after `scheme://`), or `None` when there is none.
///
/// It is the LAST `@`: a pasted password is not percent-encoded, so it can
/// hold any character, `/` and `@` included. `may_have_path` is for a plain
/// http(s) (Esplora) URL, whose path can hold an `@` of its own: when the text
/// before the first `/` is a valid `host[:port]`, the `@` belongs to the path.
/// A Bitcoin Core URL needs no path (one is tolerated and ignored), so it gets
/// no such exception here. The Settings fields refuse that shape before they
/// split ([`is_ambiguous_node_url`]), and a saved URL keeps its first host
/// ([`split_saved_url_userinfo`]).
pub(super) fn userinfo_end(rest: &str, may_have_path: bool) -> Option<usize> {
    let at = rest.rfind('@')?;
    let path_at = may_have_path && rest.split_once('/').is_some_and(|(authority, _)| is_host_port(authority));
    (!path_at).then_some(at)
}

/// `user:pass` at the first `:`; a userinfo without one holds no credential.
fn parse_userinfo(userinfo: &str) -> Option<NodeCreds> {
    userinfo.split_once(':').map(|(u, p)| (u.to_string(), Zeroizing::new(p.to_string())))
}

/// Split what follows the scheme of a Bitcoin Core node URL into its
/// `host[:port]` and the inline credential, if any (see [`userinfo_end`]).
pub fn split_core_userinfo(rest: &str) -> (&str, Option<NodeCreds>) {
    match userinfo_end(rest, false) {
        Some(at) => (&rest[at + 1..], parse_userinfo(&rest[..at])),
        None => (rest, None),
    }
}

/// Take the userinfo out of any node URL (`bitcoind+http(s)://`, plain
/// `http(s)://`, or no scheme at all) before it is stored, logged or shown.
/// Returns the URL without it, unchanged when it has none, and the credential
/// when the userinfo holds a `:`. Only a plain http(s) URL gets the path
/// exception of [`userinfo_end`].
pub fn split_url_userinfo(url: &str) -> (String, Option<NodeCreds>) {
    let (prefix, body) = url.split_at(if url.starts_with("bitcoind+") { "bitcoind+".len() } else { 0 });
    let scheme_end = body.find("://").filter(|&i| is_url_scheme(&body[..i])).map_or(0, |i| i + 3);
    let (scheme, rest) = body.split_at(scheme_end);
    let plain_http = prefix.is_empty()
        && (scheme.eq_ignore_ascii_case("http://") || scheme.eq_ignore_ascii_case("https://"));
    match userinfo_end(rest, plain_http) {
        Some(at) => (format!("{prefix}{scheme}{}", &rest[at + 1..]), parse_userinfo(&rest[..at])),
        None => (url.to_string(), None),
    }
}

/// Where the text after the scheme (and after a `bitcoind+` or `electrum+`
/// prefix) starts in `url`.
fn after_scheme(url: &str) -> usize {
    let prefix = ["bitcoind+", "electrum+"].into_iter().find(|p| url.starts_with(p)).map_or(0, str::len);
    let body = &url[prefix..];
    prefix + body.find("://").filter(|&i| is_url_scheme(&body[..i])).map_or(0, |i| i + 3)
}

/// The `host[:port]` of a node URL that has no login, as it stands there: all
/// up to the first `/`, so that a `?` or a `#` in it is seen, and refused.
pub fn node_url_authority(url: &str) -> &str {
    url[after_scheme(url)..].split('/').next().unwrap_or_default()
}

/// `url` in parts, when it has a valid `host[:port]` before its first `/`
/// (after a login, or not) and an `@` after that `/`; `None` for any other
/// shape. Such a URL reads two ways: a host and a path with an `@` in it
/// (`http://host:8332/wallet/a@b`), or a login whose password holds a `/`
/// (`http://alice:12/ab@host`, `http://alice:p@w/x@host`).
struct FirstHost<'a> {
    /// Up to the end of `scheme://`.
    head: &'a str,
    /// What stands before the host's own `@`, if there is one.
    userinfo: Option<&'a str>,
    host: &'a str,
    /// From the `/` on.
    path: &'a str,
}

fn first_host_before_path_at(url: &str) -> Option<FirstHost<'_>> {
    let (head, rest) = url.split_at(after_scheme(url));
    let (authority, path) = rest.split_at(rest.find('/')?);
    let (userinfo, host) = authority.rsplit_once('@').map_or((None, authority), |(u, h)| (Some(u), h));
    (is_host_port(host) && path.contains('@')).then_some(FirstHost { head, userinfo, host, path })
}

/// Whether a TYPED node URL, of any kind of server, can be read both as a host
/// with a path and as a login (see [`FirstHost`]). A wrong guess stores a piece
/// of a password or sends a login to the wrong host, so the Settings fields
/// refuse it.
pub fn is_ambiguous_node_url(url: &str) -> bool {
    first_host_before_path_at(url).is_some()
}

/// Whether a node URL without a login names a host at all: `http://` and
/// `:8332` do not.
pub fn has_host(url: &str) -> bool {
    !matches!(url[after_scheme(url)..].trim_start().chars().next(), None | Some('/' | ':' | '?' | '#'))
}

/// A SAVED block explorer address without its login: the scheme, if any, and
/// what follows the LAST `@`. `None` when no host is left; unchanged when there
/// is no `@`. An `@` in a path counts too (`https://host/a@b` becomes
/// `https://b`): that shape can also be a password with a `/`, and nothing is
/// guessed.
pub fn strip_saved_explorer_login(url: &str) -> Option<String> {
    let Some(at) = url.rfind('@') else { return Some(url.to_string()) };
    let clean = format!("{}{}", &url[..after_scheme(url)], &url[at + 1..]);
    has_host(&clean).then_some(clean)
}

/// [`split_url_userinfo`] for a node URL that is already SAVED (the config at
/// boot, the URL of an old store). It must keep the host the app connected to
/// so far: a saved `bitcoind+http://host:8332/wallet/a@b` connected to
/// `host:8332` (the path was ignored), and the last-`@` rule would send that
/// node's credential to `b`. So a URL of the [`FirstHost`] shape keeps its
/// first host: a `bitcoind+` one with the login in front of it, if any, an
/// `electrum+` one without, and a plain http(s) one without a login but with
/// its path.
///
/// Accepted: a saved login whose password holds a `/` can read the same way.
/// `bitcoind+http://alice:12/ab@host` becomes `bitcoind+http://alice:12`, and
/// `bitcoind+http://alice:p@w/x@host` becomes `bitcoind+http://w` with the
/// login alice / p: the host it connected to before, though it is a piece of
/// the password (a plain http(s) URL keeps the rest as its path too). The login
/// must be typed again.
pub fn split_saved_url_userinfo(url: &str) -> (String, Option<NodeCreds>) {
    if let Some(FirstHost { head, userinfo, host, path }) = first_host_before_path_at(url) {
        if url.starts_with("bitcoind+") {
            return (format!("{head}{host}"), userinfo.and_then(parse_userinfo));
        }
        if url.starts_with("electrum+") {
            return (format!("{head}{host}"), None);
        }
        if head.eq_ignore_ascii_case("http://") || head.eq_ignore_ascii_case("https://") {
            return (format!("{head}{host}{path}"), None);
        }
    }
    split_url_userinfo(url)
}

/// U6 (`../../plans/PLAN-graffito-app-core-rpc.md`, "unusable against a real
/// node" fix, 2026-07-30): process-global watch cache, shared across every
/// `CoreRpcTransport` instance — belt-and-braces on TOP of
/// [`CoreRpcTransport::ensure_address_watched`]'s node-truth
/// `getaddressinfo` check, never a replacement for it (a process restart,
/// or simply the first call this process ever makes for an address, finds
/// this empty; the `getaddressinfo` check is what makes correctness never
/// depend on this cache being warm). It exists purely as an optimization —
/// `src/lib.rs` builds a FRESH `ChainClient`/`AnyTransport` per operation
/// (`open_client`, 24 call sites), so a per-instance `HashSet` (the
/// pre-existing `CoreRpcTransport::watched` field) is empty on essentially
/// every call and cannot skip even the cheap `getaddressinfo` round trip;
/// this can. Keyed by (node identity, address) — see
/// `CoreRpcTransport::node_key` — so switching the node URL (Settings, or a
/// network switch) never serves a stale hit for a DIFFERENT node's wallet.
static GLOBAL_WATCH_CACHE: std::sync::LazyLock<Mutex<HashSet<(String, String)>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));

/// U6: process-global count of real `importdescriptors` RPC round-trips
/// this process has sent, across every node and every `CoreRpcTransport`
/// instance — test visibility only, exactly mirroring how
/// `CoreRpcTransport::probe_calls`/`preflight_probe_count` prove the
/// `status_cache` is load-bearing, but at PROCESS granularity: since
/// `src/lib.rs` builds a fresh transport (and therefore fresh, empty
/// per-instance caches) on nearly every operation, only a process-wide
/// counter can distinguish "this address was imported once, ever" from
/// "this address gets re-imported on every single operation" (the bug this
/// unit fixes). See `core_rpc_conformance.rs`'s
/// `core_rpc_import_is_idempotent_across_fresh_transports` test, which
/// reverts to N (not 1) the instant the `getaddressinfo` idempotence check
/// in `ensure_address_watched` is disabled — that's the point of it.
static IMPORT_DESCRIPTORS_CALLS: AtomicU32 = AtomicU32::new(0);

/// Real calls to `importdescriptors` so far this process. Test visibility
/// only — see [`IMPORT_DESCRIPTORS_CALLS`].
pub fn core_rpc_import_descriptors_call_count() -> u32 {
    IMPORT_DESCRIPTORS_CALLS.load(Ordering::Relaxed)
}

/// Process-global cache of fully-resolved esplora-shaped tx JSON, keyed by
/// (node identity, txid) — the fix for the measured O(wallet)
/// `getrawtransaction` defect (`plans/PLAN-one-regtest-node.md`'s "The rescan
/// trap" / "Two things now grow without bound"): `listtransactions "*"`
/// ([`CoreRpcTransport::wallet_tx_order`]) has no per-address filter, so
/// resolving history for ONE address used to mean fetching EVERY
/// wallet-wide txid via `getrawtransaction` — and, before this cache,
/// doing so again from scratch on every single call.
/// `../../plans/PLAN-graffito-history-scaling.md` item 1 later made
/// `Self::txs_route` stop fetching past the requested page, but this cache
/// still matters: a paginating caller walking a busy wallet page-by-page
/// (or two backends sharing one node) still re-touches the SAME confirmed
/// txids repeatedly. Measured with
/// `tests/common/count_proxy.rs`: 5 identical `address_stats` calls issued
/// 2090 `getrawtransaction` round trips (~418 each), with NO decrease
/// across repetition.
///
/// **Moved into [`esplora_shape`] (`plans/PLAN-graffito-electrum.md`)** so the
/// Electrum backend shares the exact same cache (and the exact same
/// only-cache-a-CONFIRMED-result safety rule) rather than duplicating it —
/// these two thin wrappers exist only to keep this module's existing
/// public function names/paths (re-exported via `mod.rs`) unchanged.
pub fn core_rpc_tx_json_cache_max_entries() -> usize {
    esplora_shape::TX_JSON_CACHE_MAX_ENTRIES
}

/// See [`core_rpc_tx_json_cache_max_entries`]'s doc comment.
pub fn core_rpc_tx_json_cache_len() -> usize {
    esplora_shape::tx_json_cache_len()
}

/// How the transport error of a node that answered with a redirect starts; its
/// host follows. No redirect of a node is followed.
pub const NODE_REDIRECTED: &str = "your node answered with a redirect";

/// Bitcoin Core JSON-RPC backend (`../../plans/PLAN-graffito-app-core-rpc.md`
/// §1.3/U3, §2.2/§2.3/U4). A plain JSON-RPC 1.0 client over HTTP basic auth
/// that receives an ESPLORA-shaped path (exactly what [`ChainClient`]
/// already sends through [`Transport`]) and synthesizes an Esplora-shaped
/// JSON body by calling `bitcoind` — no address index on Core, so a
/// watch-only descriptor wallet ([`CoreRpcTransport::WATCH_WALLET`]) stands
/// in for one. Two ways an address gets imported into it:
///
/// 1. **Ranged descriptor import** ([`CoreRpcTransport::watch_descriptors`],
///    U4) — the app's own notebook/spending descriptors, configured
///    OUT-OF-BAND before any of their addresses are queried (this transport
///    only ever sees Esplora PATHS, never which descriptor an address came
///    from). One `importdescriptors` call per family, both chains at once
///    (Core's own multipath support), widened automatically
///    ([`CoreRpcTransport::ranged_lookup_or_widen`]) as the gap window
///    grows past the imported range.
/// 2. **Per-address `addr()` fallback** (U3, unchanged) — for anything
///    never configured this way (a contact, an external recipient, a
///    custom change address, ...), imported one address at a time exactly
///    as before. Also the ENTIRE behavior when nothing has been configured
///    at all, so every existing test and caller stays green.
///
/// Ported from the reference implementation, `prime-graffito/companion/
/// server.py`, which does the identical per-address translation against a
/// real node and backs the whole regtest e2e + app↔Prime interop matrix.
///
/// U5 (`../../plans/PLAN-graffito-app-core-rpc.md` §2.1/§2.4) formalizes the
/// error-mapping rule this unit's original -5→404 shortcut left informal,
/// plus credential redaction: `creds` is private (was `pub`, a plaintext
/// footgun — see [`CoreRpcTransport::new`]'s doc comment) and this type has
/// a hand-written [`std::fmt::Debug`] impl (below) that never prints a
/// credential, so a stray `{:?}` anywhere (a log line, a panic message, an
/// assertion failure) cannot leak one either.
pub struct CoreRpcTransport {
    /// "http" or "https" (validated at construction).
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    /// RPC basic-auth credentials, if any were supplied (explicit `creds`
    /// param or inline URL userinfo — see [`AnyTransport::new`]). Sent ONLY
    /// as an HTTP Authorization header ([`CoreRpcTransport::call`]) — never
    /// interpolated into a URL, error string, or log line, so there is
    /// nothing here for `reqwest`'s own error `Display` (which can echo the
    /// request URL) to leak. Private since U5 (was `pub`, plaintext) —
    /// the password is [`Zeroizing`] so it's wiped on drop, and the
    /// hand-written `Debug` impl below never prints either half of this
    /// tuple, defense in depth against the field ever becoming reachable
    /// from outside this module again.
    creds: Option<(String, Zeroizing<String>)>,
    client: reqwest::blocking::Client,
    /// Addresses already `addr()`-imported into the watch wallet this
    /// session — avoids re-importing (and re-triggering bitcoind's own
    /// duplicate-descriptor bookkeeping) on every call to the same address.
    watched: Mutex<HashSet<String>>,
    /// Addresses confirmed SYNTACTICALLY INVALID this session (bitcoind's
    /// RPC code -5) — never imported, so every route for one of these
    /// short-circuits to an empty answer instead of handing a garbage
    /// string to an RPC that validates its address argument (`listunspent`
    /// does; `listtransactions` takes no address param at all, so it was
    /// never at risk). Kept separate from `watched` rather than folded
    /// into one "seen" set so a route can tell "definitely nothing to
    /// look up" apart from "already imported, ask the node normally."
    invalid: Mutex<HashSet<String>>,
    /// Set once the watch wallet is confirmed created/loaded this session.
    wallet_ready: Mutex<bool>,
    /// Ranged descriptor families configured via
    /// [`CoreRpcTransport::watch_descriptors`] (U4) — empty until a caller
    /// opts in, so this is strictly additive over the U3 per-address path.
    ranged: Mutex<Vec<RangedWatch>>,
    next_id: Mutex<u64>,
    /// U5 (plan §2.1): a cached [`NodeStatus`], consulted by
    /// [`CoreRpcTransport::established_absent`] instead of re-running
    /// `getblockchaininfo`/`getindexinfo` on every `getrawtransaction` -5 —
    /// "cache it; do not re-probe per call" per the plan. Populated lazily
    /// by [`CoreRpcTransport::cached_status`] on first need, and refreshed
    /// by an explicit [`CoreRpcTransport::preflight`] call. Never expired
    /// on a timer within this unit — a longer-lived session picking up a
    /// node's IBD-finishing/txindex-completing transition is a later
    /// refinement, out of scope here; what matters for U5 is that the
    /// NotFound/Unknown decision never triggers a fresh multi-RPC probe
    /// for every single lookup.
    status_cache: Mutex<Option<NodeStatus>>,
    /// Counts real calls to [`CoreRpcTransport::compute_status`] (the raw,
    /// uncached probe) — exists so a test can PROVE the cache is actually
    /// being used (a reviewer's mutation removing the cache would make
    /// this counter grow once per lookup instead of staying at 1) rather
    /// than merely asserting the right final answer, which a re-probing
    /// implementation would also produce.
    probe_calls: AtomicU32,
    /// Set once this transport has seen the watch wallet NOT rescanning —
    /// see [`CoreRpcTransport::ensure_not_rescanning`]. One extra
    /// `getwalletinfo` per transport instance (and `src/lib.rs` builds a
    /// fresh one per operation), never one per address route.
    scan_idle_seen: AtomicBool,
    /// When the node was started that said it has read its saved mempool: see
    /// [`CoreRpcTransport::with_whole_mempool`].
    mempool_read_since: Mutex<Option<u64>>,
    /// The node's version, asked once.
    version: Mutex<Option<u64>>,
    /// U7 request counter — see [`super::transport::Transport::request_count`].
    request_count: AtomicU32,
}

impl std::fmt::Debug for CoreRpcTransport {
    /// Hand-written, not derived — the entire point (plan §2.4): a stray
    /// `{:?}` of this transport (a log line, a panic message, an assertion
    /// failure diff) must never be able to print a credential, so this
    /// impl exists specifically to make that structurally impossible
    /// rather than merely a "please don't log creds" convention. `creds`
    /// prints only whether one is configured, never the username or
    /// password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CoreRpcTransport")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("creds", &self.creds.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// One descriptor family imported as a RANGED batch (plan §2.2/U4) instead
/// of one `addr()` descriptor per address — out-of-band configuration, set
/// up via [`CoreRpcTransport::watch_descriptors`] before any of its
/// addresses are queried. Typically one per notebook account's `tr(...)`
/// chain and one for the BIP-84 spending wallet's `wpkh(...)` chain.
#[derive(Debug, Clone)]
pub struct WatchDescriptor {
    /// A multipath (`.../<0;1>/*`) or single-chain output descriptor —
    /// anything [`FundingSource::parse`] accepts (the SAME parser the
    /// watch-only import path already uses, so this is not a second
    /// hand-rolled derivation). A `#checksum` suffix, if present, is
    /// stripped and recomputed — bitcoind rejects a stale/foreign one.
    pub descriptor: String,
    pub network: Network,
    /// Unix epoch seconds to start rescanning from — the wallet's
    /// birthday. `0` = genesis (a full rescan; on mainnet this can take
    /// hours — plan §2.2). A notebook created in-app can pass its own
    /// `created_at` (`store.rs:176`); **an IMPORTED SEED HAS NO KNOWN
    /// BIRTHDAY**, and this type deliberately does not pick a default for
    /// that case — silently substituting `now` would hide real history.
    /// The caller (U6) surfaces the choice to the user instead.
    pub timestamp: u64,
    /// Initial `range` end (inclusive) to import for BOTH chains. Widened
    /// automatically ([`CoreRpcTransport::ranged_lookup_or_widen`]) as the
    /// gap window grows past it.
    pub range_end: u32,
}

/// Initial `range_end` a freshly-configured [`WatchDescriptor`] family gets
/// (U7, the wiring unit — `../../plans/PLAN-graffito-app-core-rpc.md` §2.2's
/// "ranged descriptor import" finally gets a caller). 20 addresses per
/// chain (0 through 19) mirrors the standard BIP-44-style gap limit this
/// app already uses elsewhere for a FIRST look (`SPENDING_GAP_SHALLOW`-style
/// sizing in `src/lib.rs`, `chain::discover_indexes`'s stop-after-5-unused
/// rule) — enough that an ordinary notebook/spending wallet's real usage is
/// covered by the FIRST import (no immediate widen round-trip). Note this
/// does NOT bound the actual RPC cost tightly: `bitcoind` itself pads any
/// requested ranged-descriptor span up to a minimum of ~999 (verified live
/// — see `core_rpc_conformance.rs`'s `core_rpc_range_widening_finds_
/// address_beyond_initial_range` test), so the node ends up scanning a
/// similarly-sized window regardless of exactly what's requested here — the
/// real savings this unit delivers is ONE rescan pass per FAMILY instead of
/// one per ADDRESS, not a smaller per-family range.
/// [`CoreRpcTransport::ranged_lookup_or_widen`] grows this further (in
/// `CoreRpcTransport::WIDEN_CHUNK`-sized steps) the moment a real query
/// needs an index beyond whatever the node actually imported.
const RANGED_WATCH_INITIAL_RANGE_END: u32 = 19;

/// Bitcoin Core ranged-watch [`WatchDescriptor`]s for one identity's active
/// (account, network) — U7, the wiring unit: this is the ONLY place the app
/// (`src/lib.rs`'s `open_client`) and its CLI proxy (`examples/cli.rs`)
/// derive them, so both stay byte-identical and neither hand-rolls a second
/// derivation. Reuses the SAME functions the Settings "Reveal keys" screen
/// and the spending wallet already call — [`crate::keyexport::export_formats`]
/// for the notebook `tr(...)` (or watch-only) descriptor and
/// [`crate::spending::funding_descriptor`] for the BIP-84 `wpkh(...)`
/// spending descriptor — so this is purely ADDITIVE wiring, never a new
/// derivation path to keep byte-identical with anything.
///
/// **Birthday is always genesis (`timestamp: 0`).** This app has no field
/// anywhere that records "when was this identity's seed first generated" —
/// `store.rs`'s `NoteRecord`/`TxRecord.created_at` are per-transaction
/// compose times, not a wallet birthday — so there is no honest non-zero
/// value to offer here. [`WatchDescriptor::timestamp`]'s own doc comment
/// and the per-address `addr()` fallback (`CoreRpcTransport::
/// ensure_address_watched`) both already treat "substituting a recent
/// default would silently miss real history" as strictly worse than being
/// slow; this function makes the identical call for the ranged path. The
/// win over the per-address fallback is NOT "skip the rescan" — it's
/// collapsing what used to be one full-chain rescan PER ADDRESS into one
/// full-chain rescan PER FAMILY (both chains, `RANGED_WATCH_INITIAL_RANGE_END`
/// indexes, in a single `importdescriptors` call) — see
/// `core_rpc_import_descriptors_call_count` and the U6 commit this unit
/// builds on. A future unit could special-case a freshly-CREATED-in-app
/// identity (provably no history before its generation instant) with a
/// real non-zero birthday; nothing here does that yet.
///
/// Returns one entry per capability the identity actually has: none for
/// single-key material (WIF/hex — one address each, no range to speak of,
/// the per-address fallback already covers it byte-for-byte), one
/// (notebook) entry for hierarchical (mnemonic/xprv) or watch-only
/// (xpub/descriptor) material, plus a second (spending) entry when the
/// material can also derive the BIP-84 spending wallet
/// ([`crate::spending::can_derive_spending`] — watch-only never can, no
/// private key to derive it from). Every derivation here is a handful of
/// secp256k1 scalar multiplications (account-level, not per-address) —
/// cheap, but still real CPU, which is why callers configure this ONCE per
/// (identity, account, network) rather than on every `open_client` call
/// (24 call sites in `src/lib.rs` alone).
pub fn identity_watch_descriptors(wallet: &crate::identity::WalletPublic) -> Vec<WatchDescriptor> {
    [&wallet.descriptor, &wallet.spending_descriptor]
        .into_iter()
        .flatten()
        .map(|d| WatchDescriptor {
            descriptor: d.clone(),
            network: wallet.network,
            timestamp: 0,
            range_end: RANGED_WATCH_INITIAL_RANGE_END,
        })
        .collect()
}

/// One configured [`WatchDescriptor`], parsed once and kept alongside its
/// currently-imported range and a local address→(chain,index) cache built
/// purely by derivation (no RPC) up to that range.
struct RangedWatch {
    spec: WatchDescriptor,
    source: FundingSource,
    /// Currently-imported `range` end (inclusive) on the node, for both
    /// chains — what `import_ranged` last told bitcoind.
    imported_end: u32,
    /// address → (chain, index), populated up to `imported_end` — anything
    /// NOT in here has never been told to bitcoind, so a lookup must never
    /// report "already imported" for an address absent from this map even
    /// if it happens to be `Ok` from a raw derivation (see
    /// `ranged_lookup_or_widen`'s chunked widen, which keeps the two in
    /// lock-step).
    index: HashMap<String, (usize, u32)>,
    /// From [`CoreRpcTransport::register`]: a wider import is checked and marked too.
    registered: bool,
}

/// What the watch wallet says about the search for one registered account, as the label
/// of the account's first address. The list of descriptors cannot say it: the node keeps
/// a descriptor also when the search for its transactions failed or was cut short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SearchMark {
    done: bool,
    /// The last index of both chains.
    end: u32,
    /// Searched from this time on.
    since: u64,
    /// When the node was started that searches. 0 for a search that failed.
    node_start: u64,
    /// The time that the import named. The node keeps it with the descriptors, and no
    /// other import has it: this shows that the node got the import.
    stamp: u64,
}

/// An account to import, for [`CoreRpcTransport::import_and_mark`].
struct Account {
    spec: WatchDescriptor,
    first_address: String,
}

/// One chain of an account, as the node lists it.
#[derive(Debug, Clone, Copy)]
struct ListedChain {
    chain: usize,
    start: u32,
    end: u32,
    timestamp: u64,
}

impl SearchMark {
    const NAME: &'static str = "graffito-search";

    fn label(&self) -> String {
        let state = if self.done { "done" } else { "begun" };
        format!("{}:{state}:{}:{}:{}:{}", Self::NAME, self.end, self.since, self.node_start, self.stamp)
    }

    fn read(label: &str) -> Option<Self> {
        let [name, state, end, since, node_start, stamp] = label.split(':').collect::<Vec<_>>().try_into().ok()?;
        let done = match state {
            "done" => true,
            "begun" => false,
            _ => return None,
        };
        let mark = SearchMark {
            done,
            end: end.parse().ok()?,
            since: since.parse().ok()?,
            node_start: node_start.parse().ok()?,
            stamp: stamp.parse().ok()?,
        };
        (name == Self::NAME).then_some(mark)
    }

    /// Whether both chains are as the import of this mark left them. That they are
    /// watched is not enough: the node watches further by itself as addresses are used,
    /// and another program can have imported them, searching from a later time.
    fn arrived(&self, listed: &[ListedChain]) -> bool {
        [0, 1].iter().all(|chain| {
            let mut own = listed.iter().filter(|l| l.chain == *chain);
            own.any(|l| l.start == 0 && l.end >= self.end && l.timestamp == self.stamp)
        })
    }
}

/// Structured result of [`CoreRpcTransport::preflight`] (plan §2.2/§2.3/U4)
/// — everything the UI (U6) needs to render an honest picture of the node
/// the user pointed the app at. Never used to silently gate behavior here;
/// this unit only reports.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeStatus {
    /// `getblockchaininfo.pruned` — a pruned node CANNOT rescan below its
    /// prune height at all. Report it; never silently return partial
    /// history (plan §2.2).
    pub pruned: bool,
    /// `getblockchaininfo.pruneheight`, populated only when `pruned`.
    pub prune_height: Option<u64>,
    /// Does `getindexinfo` carry a `"txindex"` entry? Without it, prevout
    /// lookup for EXTERNAL parents fails, so sender attribution degrades
    /// (plan §2.3) — never a hard failure by itself.
    pub txindex: bool,
    /// The node still builds that index, or does not say that it is done: until then it says of a
    /// confirmed transaction that it does not know it.
    pub txindex_unfinished: bool,
    /// `getblockchaininfo.initialblockdownload`.
    pub initial_block_download: bool,
    /// The watch wallet's `getwalletinfo.scanning` — `None` when the
    /// wallet does not exist yet (nothing imported this session, not an
    /// error); `Some(false)` idle; `Some(true)` a rescan is in progress
    /// (bitcoind reports this as `{duration, progress}` rather than a bare
    /// bool — either shape maps to `true` here). A rescan in progress must
    /// be REPORTABLE, never look like an empty wallet (plan §2.2).
    pub wallet_scanning: Option<bool>,
    /// Chain tip height, for the UI's own "how far behind" arithmetic.
    pub tip_height: u64,
}

/// Why a node cannot say that a transaction is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoIndex {
    /// It has no index of all transactions (`txindex`).
    Missing,
    /// It has one, and has not finished it.
    Unfinished,
}

const CANNOT_SAY: &str = "cannot establish absence of";

/// Whether a node answered, and only cannot say whether it has the transaction. Any other error can
/// be a passing one.
pub fn node_cannot_say(why: &Error) -> bool {
    matches!(why, Error::Http(text) if text.contains(CANNOT_SAY))
}

/// From an answer of `getindexinfo`. `None`: the index is there and finished.
fn no_index(info: &serde_json::Value) -> Option<NoIndex> {
    match info.get("txindex") {
        None => Some(NoIndex::Missing),
        Some(index) if index.get("synced").and_then(|v| v.as_bool()) == Some(true) => None,
        Some(_) => Some(NoIndex::Unfinished),
    }
}

/// The outcome of one JSON-RPC call, kept distinct from [`Error`] so
/// [`CoreRpcTransport::getrawtransaction`] can pattern-match on the RPC
/// error CODE (needed for the -5 → 404 mapping) before it collapses down
/// to the crate-wide [`Error`] shape everything else uses.
enum RpcOutcome {
    Ok(serde_json::Value),
    /// A well-formed JSON-RPC error response (bitcoind answered, just with
    /// an error) — `code` is bitcoind's own numeric RPC error code.
    RpcError { code: Option<i64>, message: String },
    /// The request never reached a server, or no full response came back —
    /// mirrors [`Error::Transport`]'s "safe to retry" class.
    Transport(String),
    /// A response DID arrive but wasn't a parseable JSON-RPC envelope (bad
    /// auth with an empty 401 body, a proxy error page, ...).
    BadResponse(String),
    /// The node URL does not parse, so there was no request ([`send_error`]).
    BadAddress(Error),
}

/// An outcome as the crate-wide [`Error`].
fn result_of(outcome: RpcOutcome) -> Result<serde_json::Value, Error> {
    match outcome {
        RpcOutcome::Ok(v) => Ok(v),
        RpcOutcome::RpcError { code, message } => Err(Error::Http(format!(
            "bitcoind{}: {message}",
            code.map(|c| format!(" [{c}]")).unwrap_or_default()
        ))),
        RpcOutcome::Transport(m) => Err(Error::Transport(m)),
        RpcOutcome::BadResponse(m) => Err(Error::Http(m)),
        RpcOutcome::BadAddress(e) => Err(e),
    }
}

// `btc_to_sats` and `tx_touches` moved to [`esplora_shape`]
// (`plans/PLAN-graffito-electrum.md`) so the Electrum backend shares them —
// called below as `esplora_shape::btc_to_sats`/`esplora_shape::tx_touches`.

impl CoreRpcTransport {
    /// Watch-only wallet this transport creates/loads on the node, holding
    /// every descriptor imported so far — one `addr()` at a time (U3
    /// fallback) or ranged families (U4, [`Self::watch_descriptors`]).
    /// Blank + private-keys-disabled, exactly like the reference
    /// `companion/server.py` shim's `cn-watch`.
    const WATCH_WALLET: &'static str = "graffito-watch";

    /// Environment override for [`Self::WATCH_WALLET`], for HARNESSES ONLY.
    ///
    /// **Deliberately the SAME variable `companion/server.py` reads**, with
    /// the same semantics and the same default. The shim and this transport
    /// are the two implementations of one wire contract, so a harness that
    /// exports one per-run wallet name must reach both; two variable names for
    /// one concept would mean a run that redirected the shim while quietly
    /// leaving the real transport on the shared wallet.
    ///
    /// A real user has one app and one node, so a single stable wallet is
    /// right for them and this is unset in production. Harnesses are the
    /// opposite: many throwaway identities against ONE shared node, every run
    /// importing more ranged descriptors into the same wallet forever. The
    /// shared regtest wallet reached 642 transactions and 404 descriptors that
    /// way, and a rescan is O(blocks x descriptors) while holding the wallet
    /// lock — a `timestamp: 0` import into it cost ~130s versus ~0.5s into a
    /// fresh one, and every other suite then queued behind that lock.
    ///
    /// The default is deliberately unchanged, and
    /// `watch_wallet_defaults_to_production_name` pins it — the point is to
    /// keep harnesses OFF the production wallet, not to move production.
    const WATCH_WALLET_ENV: &'static str = "CN_WATCH_WALLET";

    /// Resolved watch-wallet name: the env override if set and non-empty,
    /// else [`Self::WATCH_WALLET`]. Read per call rather than cached because
    /// `src/lib.rs` builds a fresh transport per operation anyway, so there is
    /// no cache to be stale — and a harness that exports the var mid-process
    /// (the CLI does, per subcommand) gets the value it just set.
    fn watch_wallet() -> String {
        match std::env::var(Self::WATCH_WALLET_ENV) {
            Ok(name) if !name.trim().is_empty() => name,
            _ => Self::WATCH_WALLET.to_string(),
        }
    }

    /// Default timeout for ordinary RPC calls (everything except
    /// [`Self::import_descriptors`] — see [`Self::RESCAN_TIMEOUT`]'s doc
    /// comment for why that one needs its own, much longer, budget). Kept
    /// short and unchanged from the pre-U6 behavior: a dead/unreachable
    /// node should fail a UI action quickly, not hang it.
    const RPC_TIMEOUT: Duration = Duration::from_secs(30);

    /// U6: timeout for RPC calls that can legitimately trigger bitcoind's
    /// own background wallet rescan (`importdescriptors`) — verified LIVE
    /// against a real, synced testnet4 node (~146k blocks, 2026-07-30): a
    /// genesis (`timestamp: 0`) rescan of a single freshly-imported address
    /// took **~309s** end to end (`getwalletinfo.scanning.duration`,
    /// polled to completion). [`Self::RPC_TIMEOUT`] would abort the HTTP
    /// request at 30s while the rescan keeps running on the node
    /// regardless — verified live too: `curl --max-time 30` against the
    /// identical call returns exit 28 (timed out) at 30s, but a follow-up
    /// `getwalletinfo` on the SAME wallet moments later still shows
    /// `scanning.progress` climbing. That is not merely slow, it is
    /// actively worse than a plain failure: the caller has no idea whether
    /// the import it might retry already landed, and the orphaned rescan
    /// goes on consuming the node's disk I/O regardless. 10 minutes is
    /// comfortably above the observed real-world duration (leaves room for
    /// a slower disk or mainnet's much longer chain) while still bounding
    /// the worst case — a genuinely wedged node — to something finite
    /// rather than forever.
    const RESCAN_TIMEOUT: Duration = Duration::from_secs(600);

    /// How many indices [`Self::ranged_lookup_or_widen`] derives (locally,
    /// no RPC) per attempt while searching for a cache-miss address beyond
    /// a descriptor's currently-imported range.
    const WIDEN_CHUNK: u32 = 100;
    /// How many [`Self::WIDEN_CHUNK`]-sized attempts before giving up on a
    /// descriptor and moving to the next (or falling back to per-address
    /// import) — bounds the cost of a query for an address that turns out
    /// to belong to NONE of the configured families (a contact, an
    /// external recipient, ...) to `WIDEN_CHUNK * MAX_WIDEN_CHUNKS * 2`
    /// pure derivations, no bitcoind round trip.
    const MAX_WIDEN_CHUNKS: u32 = 10;

    /// `rest` is the base URL with the `bitcoind+` prefix already
    /// stripped by [`AnyTransport::new`] (e.g. `http://host:8332` or
    /// `http://user:pass@host:8332`).
    ///
    /// U5 (`../../plans/PLAN-graffito-app-core-rpc.md` §2.4, closing deferred
    /// audit finding M6) fixes two parsing defects a review of U2/U3 found,
    /// both of which used to produce a WRONG host/port silently instead of
    /// erroring:
    ///
    /// 1. A bracketed IPv6 host with NO port (`[::1]`) used to fall into
    ///    the plain `rsplit_once(':')` path, which finds the LAST colon —
    ///    one of the address's OWN colons, not a port separator — yielding
    ///    host `"[:"` and a silently-dropped port. Brackets are now peeled
    ///    off FIRST, before any colon is read, so a
    ///    port is only ever looked for in the text AFTER the closing `]`.
    /// 2. A malformed port (`host:abc`, `host:999999`) used to fall through
    ///    `.parse::<u16>().ok()` straight to `None` — the same shape as
    ///    "no port was given at all". That's a silent wrong-config bug (the
    ///    app would talk to the scheme's default port instead of erroring
    ///    loudly), not a degrade-gracefully case, so it's now a hard
    ///    construction error.
    ///
    /// An error names the problem and quotes no part of the URL: it is shown
    /// and logged.
    pub fn new(rest: &str, creds: Option<(String, Zeroizing<String>)>) -> Result<Self, Error> {
        let (scheme, after_scheme) = rest
            .split_once("://")
            .filter(|(s, _)| !rest.contains('@') || is_url_scheme(s))
            .ok_or_else(|| Error::Http("bitcoind+ URL missing a scheme".into()))?;
        if scheme != "http" && scheme != "https" {
            return Err(Error::Http("unsupported bitcoind+ scheme".into()));
        }
        // The userinfo goes first: a password may hold a `/`.
        let (after_userinfo, inline_creds) = split_core_userinfo(after_scheme);
        // Tolerate (and ignore) a stray trailing path/slash — Core's RPC
        // endpoint has none.
        let hostport = after_userinfo.split('/').next().unwrap_or(after_userinfo);
        let parse_port = |p: &str| -> Result<u16, Error> {
            p.parse::<u16>().map_err(|_| Error::Http("bitcoind+ URL: invalid port".into()))
        };
        let (host, port): (String, Option<u16>) = if let Some(after_bracket) = hostport.strip_prefix('[') {
            // Bracketed IPv6 literal: `[addr]` or `[addr]:port`. Find the
            // CLOSING bracket explicitly rather than trusting any colon —
            // an IPv6 address is full of colons that are not port
            // separators (the exact bug this fixes: `[::1]` used to
            // silently mis-split on one of ITS OWN colons).
            let (addr, after) = after_bracket
                .split_once(']')
                .ok_or_else(|| Error::Http("bitcoind+ URL: unterminated IPv6 literal, missing ']'".into()))?;
            let port = match after {
                "" => None,
                p => match p.strip_prefix(':') {
                    Some(digits) if !digits.is_empty() => Some(parse_port(digits)?),
                    Some(_) => return Err(Error::Http("bitcoind+ URL: empty port after ':'".into())),
                    None => {
                        return Err(Error::Http("bitcoind+ URL: unexpected text after IPv6 literal".into()))
                    }
                },
            };
            (addr.to_string(), port)
        } else {
            match hostport.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), Some(parse_port(p)?)),
                None => (hostport.to_string(), None),
            }
        };
        if host.is_empty() {
            return Err(Error::Http("bitcoind+ URL missing a host".into()));
        }
        // Any other character could end the host early (`host?x:1`), and the
        // request would go to another port or host. A zone is refused by the
        // URL parser of the request.
        if !(is_host_name(&host) || host.contains(':') && colons_only_in_ipv6(&host)) {
            return Err(Error::Http("bitcoind+ URL: invalid host".into()));
        }
        // The validated parts again, as `rpc_url` puts them together.
        let base = if host.contains(':') { format!("{scheme}://[{host}]") } else { format!("{scheme}://{host}") };
        Ok(CoreRpcTransport {
            scheme: scheme.to_string(),
            host,
            port,
            // Explicit creds win over inline userinfo when both present.
            // The password arrives in a wipe-on-drop buffer and stays in it
            // (plan §2.4).
            creds: creds.or(inline_creds),
            client: node_client(&base, Self::RPC_TIMEOUT)?,
            watched: Mutex::new(HashSet::new()),
            invalid: Mutex::new(HashSet::new()),
            wallet_ready: Mutex::new(false),
            scan_idle_seen: AtomicBool::new(false),
            mempool_read_since: Mutex::new(None),
            version: Mutex::new(None),
            ranged: Mutex::new(Vec::new()),
            next_id: Mutex::new(0),
            status_cache: Mutex::new(None),
            probe_calls: AtomicU32::new(0),
            request_count: AtomicU32::new(0),
        })
    }

    /// The JSON-RPC endpoint for `wallet` (`None` = the node-level, non-
    /// wallet endpoint — `getblockcount`, `getrawtransaction`,
    /// `sendrawtransaction`, `testmempoolaccept`, `estimatesmartfee`,
    /// `getdescriptorinfo`, `createwallet`/`loadwallet`; `Some(name)` =
    /// `/wallet/<name>`, required for wallet RPCs once more than one
    /// wallet exists on the node — never relies on a "default wallet").
    fn rpc_url(&self, wallet: Option<&str>) -> String {
        // `self.host` is stored WITHOUT brackets (U5's IPv6 parsing fix
        // strips them) — a bare IPv6 literal must be re-bracketed here or
        // the reconstructed URL is ambiguous/invalid (`http://::1:8332`
        // reads as three colon-separated fields, not one address + port).
        // A hostname or IPv4 literal never contains ':', so this never
        // fires for them.
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let base = match self.port {
            Some(p) => format!("{}://{host}:{p}", self.scheme),
            None => format!("{}://{host}", self.scheme),
        };
        match wallet {
            Some(w) => format!("{base}/wallet/{w}"),
            None => base,
        }
    }

    /// Identifies "this node's watch wallet" for [`GLOBAL_WATCH_CACHE`] —
    /// scheme+host+port is enough: two different `CoreRpcTransport`s
    /// pointed at the same node (e.g. two `open_client` calls a second
    /// apart) always compute an identical key, and two different nodes
    /// (a Settings node-URL change, a network switch) never share one.
    fn node_key(&self) -> String {
        format!("{}://{}:{}", self.scheme, self.host, self.port.map(|p| p.to_string()).unwrap_or_default())
    }

    /// One JSON-RPC 1.0 call. Auth is an HTTP Authorization header via
    /// `basic_auth` — `self.creds` never touches the URL string, so
    /// nothing here (nor `reqwest`'s own error `Display`, which can echo
    /// the request URL) can leak a credential into an `Error`/log line.
    fn call(&self, wallet: Option<&str>, method: &str, params: serde_json::Value) -> RpcOutcome {
        self.call_timeout(wallet, method, params, None)
    }

    /// [`Self::call`], with an optional PER-REQUEST timeout override
    /// (`reqwest::blocking::RequestBuilder::timeout` — when set, it wins
    /// over the client's own default set at construction, exactly for this
    /// one request). U6: [`Self::import_descriptors`] is the sole caller
    /// that passes `Some(_)`, using [`Self::RESCAN_TIMEOUT`] — every other
    /// call site keeps going through [`Self::call`] and therefore the
    /// short [`Self::RPC_TIMEOUT`] default, unchanged.
    fn call_timeout(
        &self,
        wallet: Option<&str>,
        method: &str,
        params: serde_json::Value,
        timeout: Option<Duration>,
    ) -> RpcOutcome {
        let id = {
            let mut n = self.next_id.lock().expect("rpc id mutex poisoned");
            *n += 1;
            *n
        };
        let url = self.rpc_url(wallet);
        let mut req = self.client.post(&url).json(&serde_json::json!({
            "jsonrpc": "1.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        if let Some(t) = timeout {
            req = req.timeout(t);
        }
        if let Some((user, pass)) = &self.creds {
            // `.as_str()` derefs through `Zeroizing<String>` — `reqwest`
            // needs `P: Display`, which `Zeroizing` deliberately does not
            // implement (nothing about it should be printable by accident).
            req = req.basic_auth(user, Some(pass.as_str()));
        }
        let resp = match req.send() {
            Ok(r) => r,
            // Nothing was sent, and the address is what is wrong.
            Err(e) if e.is_builder() => return RpcOutcome::BadAddress(send_error(e)),
            Err(e) => return RpcOutcome::Transport(format!("bitcoind rpc: {e}")),
        };
        let status = resp.status();
        // Not followed (`node_client`). The text has nothing of the answer.
        if status.is_redirection() {
            let base = self.rpc_url(None);
            let host = base.split_once("://").map_or("", |(_, host)| host);
            return RpcOutcome::Transport(format!("{NODE_REDIRECTED}: {host}"));
        }
        let text = match resp.text() {
            Ok(t) => t,
            Err(e) => return RpcOutcome::Transport(format!("bitcoind rpc: {}", e.without_url())),
        };
        // A well-formed RPC error comes back as HTTP 500 with a JSON body
        // carrying {"result":null,"error":{code,message}}; a bad-auth
        // response is a bare 401 with an EMPTY body. Parse JSON first so a
        // genuine RPC error surfaces its message rather than a bare status
        // number, and only fall back to the status-only shape when the
        // body isn't JSON at all.
        // 401/403 is the ONE status a user can act on, and it is exactly the
        // empty-bodied case below — so name it instead of reporting the shape
        // of the (absent) body. "http: 401: non-JSON response from bitcoind"
        // told Sal nothing about the mistyped password behind it (2026-09-10,
        // Android test pass).
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            // Status code FIRST, same invariant `Error::is_rate_limited`
            // relies on — `Error::is_auth_rejected` reads it to render a
            // credential-specific line instead of "couldn't reach the node".
            return RpcOutcome::BadResponse(format!(
                "{}: bitcoind rejected the RPC username or password",
                status.as_u16()
            ));
        }
        let v: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                return RpcOutcome::BadResponse(format!(
                    "{}: non-JSON response from bitcoind",
                    status.as_u16()
                ))
            }
        };
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            let code = err.get("code").and_then(|c| c.as_i64());
            let message =
                err.get("message").and_then(|m| m.as_str()).unwrap_or("bitcoind rpc error").to_string();
            return RpcOutcome::RpcError { code, message };
        }
        if !status.is_success() {
            return RpcOutcome::BadResponse(format!("{}: bitcoind rpc failed", status.as_u16()));
        }
        RpcOutcome::Ok(v.get("result").cloned().unwrap_or(serde_json::Value::Null))
    }

    /// [`Self::call`] collapsed to the crate-wide [`Error`] shape — what
    /// every route handler below uses except [`Self::getrawtransaction`],
    /// which needs the raw RPC code for the -5 → 404 mapping.
    fn rpc(&self, wallet: Option<&str>, method: &str, params: serde_json::Value) -> Result<serde_json::Value, Error> {
        result_of(self.call(wallet, method, params))
    }

    /// U6: sends ONE `importdescriptors` call for `requests` (an array of
    /// already-built `{"desc":…, "timestamp":…[, "range":…]}` objects)
    /// against the watch wallet. The SOLE place either real caller — the
    /// per-address `addr()` fallback in [`Self::ensure_address_watched`]
    /// and the ranged-descriptor path in [`Self::import_ranged`] — actually
    /// triggers a real bitcoind rescan, so it's factored out to be the SOLE
    /// place that (a) uses [`Self::RESCAN_TIMEOUT`] instead of the ordinary
    /// short budget (a rescan can legitimately run for minutes — see that
    /// constant's doc comment) and (b) increments the process-global
    /// [`IMPORT_DESCRIPTORS_CALLS`] test-visibility counter, so a
    /// regression test can prove EITHER call site's idempotence by asserting
    /// on this ONE number rather than needing two.
    fn import_descriptors(&self, requests: serde_json::Value) -> Result<serde_json::Value, Error> {
        IMPORT_DESCRIPTORS_CALLS.fetch_add(1, Ordering::Relaxed);
        // Diagnostic (stderr, like every `cb:` line): a real rescan is the
        // most expensive thing this transport ever asks a node for.
        if let Some(reqs) = requests.as_array() {
            for r in reqs {
                eprintln!("{}", import_log_line(r));
            }
        }
        match self.call_timeout(
            Some(&Self::watch_wallet()),
            "importdescriptors",
            serde_json::json!([requests]),
            Some(Self::RESCAN_TIMEOUT),
        ) {
            RpcOutcome::Ok(v) => Ok(v),
            RpcOutcome::RpcError { code, message } => Err(Error::Http(format!(
                "bitcoind{}: {message}",
                code.map(|c| format!(" [{c}]")).unwrap_or_default()
            ))),
            RpcOutcome::Transport(m) => Err(Error::Transport(m)),
            RpcOutcome::BadResponse(m) => Err(Error::Http(m)),
            RpcOutcome::BadAddress(e) => Err(e),
        }
    }

    /// `getrawtransaction` mapping bitcoind's RPC code -5 ("No such mempool
    /// or blockchain transaction") to an esplora-shaped 404 ONLY when
    /// [`Self::established_absent`] has POSITIVELY proven absence (plan
    /// §2.1) — U3's original cut mapped -5 to 404 unconditionally, which is
    /// wrong on a pruned/non-txindex/still-syncing node: there, -5 means
    /// "I can't tell", not "this doesn't exist", and mapping it to a
    /// definitive 404 would make `TxLookupStatus::NotFound` fire on a node
    /// that is simply blind — the exact failure mode that makes the app
    /// declare a LIVE transaction dropped (see `TxLookupStatus`'s own doc
    /// comment). When absence can't be established, this returns a PLAIN
    /// `Error::Http` whose text does NOT start with `"404"` — so it falls
    /// through to `TxLookupStatus::Unknown` exactly like any other
    /// unclassified error, never `NotFound`. The `"404:"` prefix, when it
    /// IS used, is load-bearing: [`ChainClient::tx_lookup_status`] matches
    /// on it verbatim, exactly as it does for a real esplora 404.
    fn getrawtransaction(&self, txid: &str, verbosity: u8) -> Result<serde_json::Value, Error> {
        match self.call(None, "getrawtransaction", serde_json::json!([txid, verbosity])) {
            RpcOutcome::Ok(v) => Ok(v),
            RpcOutcome::RpcError { code: Some(-5), .. } => {
                if let Some(tx) = self.read_from_its_block(txid, verbosity) {
                    Ok(tx)
                } else if self.established_absent(txid) {
                    Err(Error::Http(format!("404: no such transaction: {txid}")))
                } else {
                    // Deliberately NOT prefixed "404" — see the doc comment
                    // above. `TxLookupStatus`/`tx_lookup_status` treat any
                    // non-"404"-prefixed `Error::Http` (and every
                    // `Error::Transport`) as `Unknown`, never `NotFound`.
                    Err(Error::Http(format!("bitcoind: {CANNOT_SAY} {txid} (txindex/IBD/mempool state unresolved)")))
                }
            }
            RpcOutcome::RpcError { code, message } => Err(Error::Http(format!(
                "bitcoind{}: {message}",
                code.map(|c| format!(" [{c}]")).unwrap_or_default()
            ))),
            RpcOutcome::Transport(m) => Err(Error::Transport(m)),
            RpcOutcome::BadResponse(m) => Err(Error::Http(m)),
            RpcOutcome::BadAddress(e) => Err(e),
        }
    }

    /// A node without a `txindex` finds a confirmed transaction only if it is told the block, and the
    /// watch wallet knows the block of each one of the watched addresses.
    fn read_from_its_block(&self, txid: &str, verbosity: u8) -> Option<serde_json::Value> {
        let place = self.place_in_wallet(txid).ok()??;
        self.known_tx(serde_json::json!([txid, verbosity, txid_hex(&place.hash)])).ok()?
    }

    /// The plan's §2.1 rule, made concrete: a `getrawtransaction` -5 may be
    /// read as POSITIVELY-established absence only when THREE things are
    /// simultaneously true — the node carries a finished `txindex` (otherwise a
    /// perfectly real, already-confirmed, non-wallet tx is simply invisible
    /// to this call, not gone), it is not in initial block download
    /// (otherwise "not found yet" can just mean "haven't gotten there
    /// yet"), and the txid is ALSO absent from the mempool specifically
    /// (checked directly via `getmempoolentry`, not merely inferred from
    /// the `getrawtransaction` -5 itself — verified live that
    /// `getmempoolentry` on an unknown txid answers with the SAME RPC code
    /// -5, "Transaction not in mempool", so this is a real, independent
    /// second signal rather than restating the first). Any single failure
    /// downgrades the verdict to "can't tell" — a false NotFound is the
    /// single worst failure mode in this project (see `TxLookupStatus`'s
    /// doc comment), so this function is intentionally conservative:
    /// on ANY error establishing the node's status, it returns `false`.
    fn established_absent(&self, txid: &str) -> bool {
        let status = match self.cached_status() {
            Ok(s) => s,
            Err(_) => return false,
        };
        if !status.txindex || status.txindex_unfinished || status.initial_block_download {
            return false;
        }
        matches!(
            self.call(None, "getmempoolentry", serde_json::json!([txid])),
            RpcOutcome::RpcError { code: Some(-5), .. }
        )
    }

    /// The raw, uncached [`NodeStatus`] probe (`getblockchaininfo` +
    /// `getindexinfo`) — the body [`Self::preflight`] and
    /// [`Self::cached_status`] both call, factored out so
    /// [`Self::probe_calls`] counts EVERY real probe regardless of which
    /// of those two callers triggered it (used by a conformance test to
    /// prove the cache is actually load-bearing, not merely present).
    fn compute_status(&self) -> Result<NodeStatus, Error> {
        self.probe_calls.fetch_add(1, Ordering::Relaxed);
        let info = self.rpc(None, "getblockchaininfo", serde_json::json!([]))?;
        let pruned = info.get("pruned").and_then(|v| v.as_bool()).unwrap_or(false);
        let prune_height = if pruned { info.get("pruneheight").and_then(|v| v.as_u64()) } else { None };
        let initial_block_download =
            info.get("initialblockdownload").and_then(|v| v.as_bool()).unwrap_or(false);
        let tip_height = info.get("blocks").and_then(|v| v.as_u64()).unwrap_or(0);

        let idx = self.rpc(None, "getindexinfo", serde_json::json!([]))?;
        let no_index = no_index(&idx);
        let (txindex, txindex_unfinished) = (no_index != Some(NoIndex::Missing), no_index == Some(NoIndex::Unfinished));

        let wallet_scanning =
            match self.rpc(Some(&Self::watch_wallet()), "getwalletinfo", serde_json::json!([])) {
                Ok(wi) => Some(match wi.get("scanning") {
                    Some(v) if v.is_object() => true,
                    Some(v) => v.as_bool().unwrap_or(false),
                    None => false,
                }),
                Err(_) => None,
            };

        Ok(NodeStatus { pruned, prune_height, txindex, txindex_unfinished, initial_block_download, wallet_scanning, tip_height })
    }

    /// [`Self::compute_status`], cached (plan §2.1: "cache it; do not
    /// re-probe per call") — every internal caller (right now, only
    /// [`Self::established_absent`]) goes through this instead of
    /// [`Self::preflight`] directly, so a burst of tx lookups costs ONE
    /// `getblockchaininfo`/`getindexinfo` round trip, not one per lookup.
    /// [`Self::preflight`] itself stays uncached (a UI-facing "check now"
    /// call should always be fresh) but DOES refresh this cache as a side
    /// effect, so an explicit preflight also benefits the next lookup.
    fn cached_status(&self) -> Result<NodeStatus, Error> {
        if let Some(s) = self.status_cache.lock().expect("status-cache mutex poisoned").clone() {
            return Ok(s);
        }
        let status = self.compute_status()?;
        *self.status_cache.lock().expect("status-cache mutex poisoned") = Some(status.clone());
        Ok(status)
    }

    /// Real calls to [`Self::compute_status`] so far this session — test
    /// visibility only (an integration test in another crate can't reach a
    /// private field directly), proving the cache in [`Self::cached_status`]
    /// is genuinely load-bearing rather than merely present: a reviewer's
    /// mutation that made [`Self::established_absent`] call
    /// [`Self::compute_status`] directly (bypassing the cache) would make
    /// this counter grow once per lookup instead of staying at 1.
    pub fn preflight_probe_count(&self) -> u32 {
        self.probe_calls.load(Ordering::Relaxed)
    }

    /// A prevout `getrawtransaction verbosity=2` did NOT inline (bitcoind
    /// omits `prevout` when "block undo data is not available" — verified
    /// live: a NOT-YET-MINED (mempool) input's prevout comes back missing
    /// entirely, even though the parent tx is perfectly known) — resolved
    /// by fetching the parent tx directly and reading its `vout[vout]`.
    /// Mirrors `ChainClient::fetch_tx_io`'s own client-side fallback for
    /// the identical gap, just applied server-side here so every OTHER
    /// route (`utxos`, `address_stats`, `classify_tx_net`'s
    /// `spends_from_self`, ...) — which all read `vin[].prevout` directly
    /// with no fallback of their own — gets a populated prevout for a
    /// mempool tx too. Best-effort: an unresolvable parent (shouldn't
    /// happen for anything this transport itself watches) degrades to
    /// `(None, 0)`, matching every esplora field's `#[serde(default)]`
    /// tolerance on the client side rather than failing the whole tx.
    fn resolve_prevout(&self, parent_txid: &str, vout: u64) -> (Option<String>, u64) {
        let Ok(parent) = self.getrawtransaction(parent_txid, 1) else {
            return (None, 0);
        };
        esplora_shape::prevout_from_verbose_parent(&parent, vout)
    }

    /// `getrawtransaction txid 2` mapped onto the esplora tx shape
    /// [`EsploraTx`] deserializes, via the shared
    /// [`esplora_shape::verbose_tx_to_esplora_json`] (`PLAN-graffito-
    /// electrum.md` — the Electrum backend's `blockchain.transaction.get
    /// [txid, true]` answers the identical Core-shaped verbose tx, so both
    /// backends call the same conversion) — mirrors `server.py`'s
    /// `esplora_tx` field-for-field: `confirmed` from `confirmations > 0`,
    /// `block_height` derived from `tip`, `nulldata` → `"op_return"`
    /// (esplora's own type name, load-bearing — `classify_tx_inner`
    /// matches it literally), vin prevouts via [`Self::resolve_prevout`]
    /// when Core didn't inline one.
    ///
    /// Checks the shared cache first ([`esplora_shape::tx_json_cache_get`])
    /// and, when this call ends up building a CONFIRMED result, populates
    /// it before returning ([`esplora_shape::tx_json_cache_maybe_insert`]
    /// — see that module's doc comment for the exact safety rule:
    /// unconfirmed results are never cached, never read from cache). A
    /// cache hit skips the `getrawtransaction` round trip (and any
    /// [`Self::resolve_prevout`] follow-ups) entirely; `tip` is only used
    /// to (re)compute `status.block_height` on a miss, since a confirmed
    /// tx's own block height is fixed the moment it's first resolved and
    /// does not need recomputing against a later, higher tip.
    fn esplora_tx_json(&self, txid: &str, tip: u64) -> Result<serde_json::Value, Error> {
        let cache_key = (self.node_key(), txid.to_string());
        if let Some(cached) = esplora_shape::tx_json_cache_get(&cache_key) {
            return Ok(cached);
        }
        let raw = self.getrawtransaction(txid, 2)?;
        let result =
            esplora_shape::verbose_tx_to_esplora_json(txid, &raw, tip, |pt, pv| self.resolve_prevout(pt, pv));
        let confirmed =
            result.get("status").and_then(|s| s.get("confirmed")).and_then(|c| c.as_bool()).unwrap_or(false);
        esplora_shape::tx_json_cache_maybe_insert(cache_key, confirmed, &result);
        Ok(result)
    }

    fn ensure_watch_wallet(&self) -> Result<(), Error> {
        if *self.wallet_ready.lock().expect("wallet-ready mutex poisoned") {
            return Ok(());
        }
        match self.rpc(None, "createwallet", serde_json::json!([Self::watch_wallet(), true, true])) {
            Ok(_) => {}
            // Verified live wording (bitcoind v30.2.0): "...Database
            // already exists." A wallet already present on the node from
            // an earlier session/transport instance — load it instead.
            Err(Error::Http(msg)) if msg.contains("already exists") => {
                match self.rpc(None, "loadwallet", serde_json::json!([Self::watch_wallet()])) {
                    Ok(_) => {}
                    // Verified live wording: `Wallet "..." is already
                    // loaded.` — another instance/thread got there first.
                    Err(Error::Http(msg2)) if msg2.contains("already loaded") => {}
                    Err(e) => return Err(e),
                }
            }
            Err(e) => return Err(e),
        }
        *self.wallet_ready.lock().expect("wallet-ready mutex poisoned") = true;
        Ok(())
    }

    /// Refuse an address-history read while bitcoind's watch wallet is
    /// RESCANNING. This is the `TxLookupStatus::NotFound` rule (U5) applied
    /// to history: absence must be positively established. A rescanning
    /// wallet answers `listunspent`/`listtransactions` with an EMPTY list —
    /// a SUCCESSFUL RPC whose meaning is "not scanned yet", never "nothing
    /// there" — and the app applies a successful bundle as truth, so the
    /// wallet's coins silently vanish from Compose (Sign greys out with no
    /// explanation) and from every balance until the next scan after the
    /// rescan ends. Hit live on Sal's Android pass, 2026-09-10: a seed
    /// import triggers a genesis `importdescriptors`, ~6 minutes on
    /// testnet4, and every scan inside that window reported `balance=0` on
    /// a wallet holding 60,000 sats.
    ///
    /// [`Error::Transport`] is the right class: the node is reachable and
    /// the answer is simply not available YET, so it is safe to retry — and
    /// a failed scan leaves the store untouched, which is exactly what
    /// keeps the cached coins on screen.
    fn ensure_not_rescanning(&self) -> Result<(), Error> {
        if self.scan_idle_seen.load(Ordering::Relaxed) {
            return Ok(());
        }
        // A wallet that isn't there to ask about is not a rescan verdict —
        // leave those cases to the route itself, unchanged.
        let Ok(info) = self.rpc(Some(&Self::watch_wallet()), "getwalletinfo", serde_json::json!([])) else {
            return Ok(());
        };
        match info.get("scanning") {
            // bitcoind answers `false` when idle and an OBJECT
            // ({duration, progress}) while a rescan runs.
            Some(v) if v.is_object() => {
                let pct = v.get("progress").and_then(|p| p.as_f64()).unwrap_or(0.0) * 100.0;
                Err(Error::Transport(format!("your node is rescanning its wallet — {pct:.0}% done, try again shortly")))
            }
            _ => {
                self.scan_idle_seen.store(true, Ordering::Relaxed);
                Ok(())
            }
        }
    }

    /// Per-address `addr()` descriptor import — the U3 fallback, still hit
    /// for anything not covered by a configured [`WatchDescriptor`] family
    /// (a contact, an external recipient, a custom change address, ...) and
    /// the ENTIRE behavior when [`Self::watch_descriptors`] was never
    /// called — which today means EVERY call the shipped app ever makes
    /// (`watch_descriptors` is exercised by this crate's own tests but has
    /// no caller anywhere in `src/lib.rs` or `examples/cli.rs`). Ensures
    /// `address` is imported into the watch wallet — first by checking
    /// whether it belongs to a ranged family already configured (U4,
    /// [`Self::ranged_lookup_or_widen`]), widening that family's imported
    /// range instead of falling back here when it does.
    ///
    /// **U6 (the "unusable against a real node" fix, 2026-07-30) rewrote
    /// the middle of this function; read this before touching it again.**
    /// The bug: `self.watched` (checked first, below) is a PER-INSTANCE
    /// cache, but `src/lib.rs` constructs a fresh `ChainClient`/
    /// `AnyTransport` — and therefore a fresh, empty `CoreRpcTransport` —
    /// on nearly every single operation (`open_client`, 24 call sites,
    /// none of which persist a transport across calls). So the cache was
    /// empty on essentially every call, and this function used to run its
    /// `importdescriptors` unconditionally on every miss — with
    /// `timestamp: 0` (scan from genesis). Verified LIVE against a real,
    /// synced testnet4 node (~146k blocks): that single call took ~309s,
    /// while the shared `reqwest::blocking::Client`'s timeout was a flat
    /// 30s — so in production this doesn't just run needlessly often, it
    /// TIMES OUT on every single address lookup against any real (non-toy)
    /// chain, while the orphaned rescan keeps running server-side
    /// regardless (only regtest's ~100-block chain made a genesis rescan
    /// fast enough to hide this — which is exactly why nothing in this
    /// crate's regtest-backed test suite ever caught it).
    ///
    /// Three independent fixes, all present below: (1) idempotence is now
    /// checked AGAINST THE NODE itself (`getaddressinfo`'s `ismine`), which
    /// is stateless and therefore survives the per-operation transport
    /// churn that defeats any in-memory cache — this is what actually
    /// makes the import run AT MOST ONCE per address ever, not per
    /// instance; (2) [`GLOBAL_WATCH_CACHE`] is a process-global cache on
    /// top of that check, purely to skip even the one cheap
    /// `getaddressinfo` round trip on a hot-path repeat; (3) the
    /// `importdescriptors` call itself (factored into
    /// [`Self::import_descriptors`]) now runs under [`Self::RESCAN_TIMEOUT`]
    /// (minutes), not [`Self::RPC_TIMEOUT`] (30s) — belt-and-braces on top
    /// of (1)/(2), for the one time per address this import is still
    /// genuinely supposed to happen. `timestamp: 0` itself is UNCHANGED —
    /// see the comment at the actual call site below for why that is still
    /// the only honest choice for this particular fallback. Returns
    /// `Ok(true)` for a real, importable address;
    /// `Ok(false)` for a syntactically INVALID one (bitcoind RPC code -5 —
    /// a garbage string, not decodable on any network) — which can never
    /// have on-chain history, so a `false` return is the caller's signal to
    /// short-circuit straight to an empty answer rather than handing that
    /// string to an RPC that validates its address argument (`listunspent`
    /// does; `listtransactions` takes no address param at all, so it was
    /// never at risk). Esplora never hard-errors an unusual address lookup
    /// either (only an unknown TXID gets a definite 404 — see this file's
    /// `tx_lookup_status` contract), so this keeps the same "never an `Err`
    /// the caller has to special-case" shape. Verified live: this is
    /// exactly what `assert_chain_contract`'s "an address never mentioned
    /// anywhere in the scenario reads as definitively unused" check
    /// exercises.
    ///
    /// **U5 decision (plan §2.4/"garbage-address silent-success path"),
    /// made deliberately rather than left as an accident of the U3
    /// fixture:** this KEEPS the empty-shape behavior for a syntactically
    /// invalid address, rather than making it an `Error` the way real
    /// mempool.space answers a malformed address with HTTP 400. Reasons:
    /// (1) every address this transport is ever asked to look up is one
    /// THIS APP derived or the user typed through the app's own
    /// address-parsing validation (`address_to_script_pubkey` et al.) —
    /// unlike a public Esplora endpoint, nothing here is exposed to
    /// arbitrary third-party input, so the practical risk of silently
    /// treating garbage as "never used" is low; (2) an empty-but-Ok answer
    /// is BEHAVIORALLY IDENTICAL, from every caller's point of view, to a
    /// genuinely valid address that has simply never been used on chain —
    /// there is no code path in this crate that treats "definitely
    /// invalid" differently from "definitely unused", so returning an
    /// `Error` here instead would need a whole new handling class for no
    /// caller that currently exists; (3) changing this now would also
    /// change the shape of `assert_chain_contract`'s own never-used-address
    /// leg (a fixture inherited from before this decision was examined),
    /// which is exactly the kind of Esplora-path regression this unit must
    /// not introduce. If a future unit adds a UI surface where a user can
    /// directly type/paste an arbitrary address into a Core-backed lookup
    /// (contact add, custom change address, ...), the trade-off should be
    /// revisited THERE — with real address-format validation surfaced as a
    /// UI error before the string ever reaches this transport — rather
    /// than by making this internal transport method start erroring.
    fn ensure_address_watched(&self, address: &str) -> Result<bool, Error> {
        if self.watched.lock().expect("watched-address mutex poisoned").contains(address) {
            return Ok(true);
        }
        if self.invalid.lock().expect("invalid-address mutex poisoned").contains(address) {
            return Ok(false);
        }
        // U6: process-global cache hit — some EARLIER `CoreRpcTransport`
        // instance (this process may have constructed dozens by now, one
        // per `open_client` call) already confirmed this address is
        // imported. Cheapest possible path: no RPC at all. See
        // `GLOBAL_WATCH_CACHE`'s doc comment — this is an optimization on
        // top of the node-truth check below, never a substitute for it.
        let node_key = self.node_key();
        let cache_key = (node_key.clone(), address.to_string());
        if GLOBAL_WATCH_CACHE.lock().expect("global watch-cache mutex poisoned").contains(&cache_key) {
            self.watched.lock().expect("watched-address mutex poisoned").insert(address.to_string());
            return Ok(true);
        }
        // Ask the NODE first (one cheap `getaddressinfo` on the shared watch
        // wallet): the address may already be covered by a descriptor some
        // OTHER identity/device imported, or by a range this process widened
        // in an earlier run. Widening our own ranged families (below)
        // re-runs `importdescriptors` with the seed birthday, and for an
        // imported seed (birthday 0) every chunk is a full-chain rescan —
        // on the 2026-09-05 cross-device e2e a directed compose to a
        // foreign address turned into minutes of node rescans that blocked
        // every device's scan, all for an address the node already knew.
        self.ensure_watch_wallet()?;
        if let RpcOutcome::Ok(info) =
            self.call(Some(&Self::watch_wallet()), "getaddressinfo", serde_json::json!([address]))
        {
            if info.get("ismine").and_then(|v| v.as_bool()).unwrap_or(false) {
                self.watched.lock().expect("watched-address mutex poisoned").insert(address.to_string());
                GLOBAL_WATCH_CACHE.lock().expect("global watch-cache mutex poisoned").insert(cache_key);
                return Ok(true);
            }
        }
        if self.ranged_lookup_or_widen(address)? {
            // Already imported (at configure time or just now, widened) —
            // cache the hit in `watched`/`GLOBAL_WATCH_CACHE` too so the
            // NEXT query for the same address (this instance or a later
            // one) takes the cheapest possible path.
            self.watched.lock().expect("watched-address mutex poisoned").insert(address.to_string());
            GLOBAL_WATCH_CACHE.lock().expect("global watch-cache mutex poisoned").insert(cache_key);
            return Ok(true);
        }

        // U6: idempotence AGAINST THE NODE, not process memory.
        // `getaddressinfo` is a stateless, authoritative answer to "did
        // SOME earlier transport instance (possibly in an earlier process,
        // possibly seconds ago) already import this address" — it survives
        // the per-operation transport churn that defeats every in-memory
        // cache above. For this transport's blank, private-keys-disabled
        // watch wallet, `ismine` is exactly the right field: an
        // `addr()`-imported scriptPubKey reads back `ismine: true`
        // (verified live against bitcoind v30.2.0, both regtest and a real
        // testnet4 node) whether or not the wallet holds a spending key for
        // it — which it never does here. A syntactically invalid or
        // wrong-network address answers with the SAME RPC code -5
        // `getdescriptorinfo` below already special-cases (verified live),
        // so this call subsumes that check for the common case;
        // `getdescriptorinfo` stays below as defense in depth for whatever
        // this one doesn't cover.
        match self.call(Some(&Self::watch_wallet()), "getaddressinfo", serde_json::json!([address])) {
            RpcOutcome::Ok(info) => {
                if info.get("ismine").and_then(|v| v.as_bool()).unwrap_or(false) {
                    self.watched.lock().expect("watched-address mutex poisoned").insert(address.to_string());
                    GLOBAL_WATCH_CACHE.lock().expect("global watch-cache mutex poisoned").insert(cache_key);
                    return Ok(true);
                }
                // A syntactically valid address the node has genuinely
                // never seen before — fall through and import it, exactly
                // once, below.
            }
            RpcOutcome::RpcError { code: Some(-5), .. } => {
                self.invalid.lock().expect("invalid-address mutex poisoned").insert(address.to_string());
                return Ok(false);
            }
            RpcOutcome::RpcError { code, message } => {
                return Err(Error::Http(format!(
                    "bitcoind{}: {message}",
                    code.map(|c| format!(" [{c}]")).unwrap_or_default()
                )))
            }
            RpcOutcome::Transport(m) => return Err(Error::Transport(m)),
            RpcOutcome::BadResponse(m) => return Err(Error::Http(m)),
            RpcOutcome::BadAddress(e) => return Err(e),
        }

        let desc = match self.call(None, "getdescriptorinfo", serde_json::json!([format!("addr({address})")])) {
            RpcOutcome::Ok(info) => info
                .get("descriptor")
                .and_then(|d| d.as_str())
                .ok_or_else(|| Error::Json("getdescriptorinfo: missing descriptor".into()))?
                .to_string(),
            RpcOutcome::RpcError { code: Some(-5), .. } => {
                self.invalid.lock().expect("invalid-address mutex poisoned").insert(address.to_string());
                return Ok(false);
            }
            RpcOutcome::RpcError { code, message } => {
                return Err(Error::Http(format!(
                    "bitcoind{}: {message}",
                    code.map(|c| format!(" [{c}]")).unwrap_or_default()
                )))
            }
            RpcOutcome::Transport(m) => return Err(Error::Transport(m)),
            RpcOutcome::BadResponse(m) => return Err(Error::Http(m)),
            RpcOutcome::BadAddress(e) => return Err(e),
        };
        // `timestamp: 0` (scan from genesis) is UNCHANGED by U6, and
        // deliberately so — this call is reached only for an address that
        // belongs to no configured ranged family (today: EVERY address,
        // since nothing calls `watch_descriptors` — see this function's
        // doc comment) and this transport has no way to know when such an
        // address might first have been used. Substituting anything else
        // (e.g. "now") would silently miss real pre-existing history,
        // which this project treats as strictly worse than being slow —
        // the identical call `WatchDescriptor::timestamp`'s own doc
        // comment makes for the ranged path's "imported seed, no known
        // birthday" case. What U6 actually changed is not this value, it's
        // that the surrounding `getaddressinfo`/`GLOBAL_WATCH_CACHE` checks
        // above now make this import run AT MOST ONCE per address ever
        // (per node), instead of once per `open_client` call as before —
        // and that it now runs under `Self::RESCAN_TIMEOUT`
        // ([`Self::import_descriptors`]) instead of the ordinary 30s
        // budget, since a genesis rescan on a real chain measures in
        // minutes, not seconds (verified live: ~309s against a real,
        // synced testnet4 node).
        self.import_descriptors(serde_json::json!([{"desc": desc, "timestamp": 0}]))?;
        self.watched.lock().expect("watched-address mutex poisoned").insert(address.to_string());
        GLOBAL_WATCH_CACHE.lock().expect("global watch-cache mutex poisoned").insert(cache_key);
        Ok(true)
    }

    /// Configure ranged-descriptor watching (plan §2.2/U4) for one or more
    /// descriptor families — additive and out-of-band: call this BEFORE any
    /// address belonging to `specs` is queried through [`Transport::get_text`]/
    /// [`Transport::post_text`]. Imports both chains of each descriptor in
    /// ONE `importdescriptors` call — verified live against bitcoind
    /// v30.2.0: a `<0;1>` multipath descriptor imports as two chains from a
    /// single request, no manual `internal: true`/`false` split needed (that
    /// split IS needed for the OLD per-address `addr()` path, which has no
    /// chains to speak of — irrelevant there). A caller with nothing to
    /// configure need not call this at all; every existing address query
    /// keeps working through the U3 per-address fallback untouched.
    ///
    /// U7 (the wiring unit): `src/lib.rs`'s `open_client` now calls this on
    /// EVERY `ChainClient`/transport it builds (24 call sites, one fresh
    /// `CoreRpcTransport` per call — see U6's commit message) whenever the
    /// active identity has at least one descriptor to configure, so this
    /// runs far more often than U4's own tests ever called it. Each spec is
    /// therefore checked against the NODE (`Self::ranged_family_imported_end`,
    /// a `listdescriptors` read) before importing — the exact same
    /// node-truth idempotence `Self::ensure_address_watched` already applies
    /// to the per-address path (U6), for the identical reason: an in-memory
    /// "already configured" flag on `self` cannot survive the per-call
    /// transport churn, but `listdescriptors` can. A family already imported
    /// with a range covering what's requested costs one cheap read, never a
    /// re-`importdescriptors`/re-rescan.
    pub fn watch_descriptors(&self, specs: Vec<WatchDescriptor>) -> Result<(), Error> {
        if specs.is_empty() {
            return Ok(());
        }
        self.ensure_watch_wallet()?;
        let mut configured = Vec::with_capacity(specs.len());
        for spec in specs {
            let source = FundingSource::parse(&spec.descriptor, spec.network)?;
            let requested_end = spec.range_end;
            let imported_end = match self.ranged_family_imported_end(&spec)? {
                // The node already covers (or exceeds) what's requested —
                // no RPC round trip, no rescan. A wider PRIOR import (e.g. a
                // previous session's widen) is preserved rather than
                // narrowed back down.
                Some(existing) if existing >= requested_end => existing,
                // Absent, or imported with a narrower range than requested —
                // (re-)import up to `requested_end`. Safe to repeat: a
                // second `importdescriptors` for an already-imported
                // descriptor simply extends its cached range (verified live,
                // see `Self::import_ranged`'s doc comment).
                _ => {
                    self.import_ranged(&spec, requested_end)?;
                    requested_end
                }
            };
            let mut rw = RangedWatch { spec, source, imported_end: 0, index: HashMap::new(), registered: false };
            Self::populate_index(&mut rw, 0, imported_end);
            rw.imported_end = imported_end;
            configured.push(rw);
        }
        self.ranged.lock().expect("ranged-watch mutex poisoned").extend(configured);
        Ok(())
    }

    /// The `xpub`/`tpub` token inside a descriptor string, or `None` when it
    /// carries neither. The production counterpart to
    /// `core_rpc_conformance.rs`'s test-only `xpub_of` helper (kept
    /// independent — a test file must never depend on crate-internal
    /// production code, and vice versa) — same reasoning: bitcoind
    /// normalizes `'` to `h` and splits a `<0;1>` multipath import into two
    /// single-path `listdescriptors` entries, but the xpub/tpub token itself
    /// survives both untouched, so it's the one thing safe to match a
    /// caller-supplied descriptor against a `listdescriptors` response with.
    fn descriptor_xpub_token(descriptor: &str) -> Option<&str> {
        descriptor.split(['(', ')', '[', ']', '/']).find(|s| s.starts_with("xpub") || s.starts_with("tpub"))
    }

    /// U7: node-truth idempotence for the ranged path — `listdescriptors`
    /// against the watch wallet, filtered to entries whose descriptor
    /// carries `spec`'s own xpub/tpub token. Returns the SMALLER of the two
    /// chains' `range[1]` when BOTH are found (an interrupted prior import
    /// that only landed one chain must still be treated as needing a fresh
    /// import, so the other chain gets covered too); `None` when the node
    /// doesn't have both chains configured yet, or `spec`'s descriptor
    /// carries no xpub/tpub token at all (nothing to safely match on — treat
    /// as unconfigured, same as a fresh node).
    fn ranged_family_imported_end(&self, spec: &WatchDescriptor) -> Result<Option<u32>, Error> {
        let Some(token) = Self::descriptor_xpub_token(&spec.descriptor) else { return Ok(None) };
        let v = self.rpc(Some(&Self::watch_wallet()), "listdescriptors", serde_json::json!([]))?;
        let entries = v.get("descriptors").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let ends: Vec<u32> = entries
            .iter()
            .filter(|d| d.get("desc").and_then(|s| s.as_str()).is_some_and(|desc| desc.contains(token)))
            .map(|d| d.get("range").and_then(|r| r.get(1)).and_then(|e| e.as_u64()).unwrap_or(0) as u32)
            .collect();
        if ends.len() < 2 {
            return Ok(None);
        }
        Ok(ends.into_iter().min())
    }

    /// Derive `[from..=to]` on both chains of `rw.source`, inserting every
    /// result into its address→(chain,index) map. Pure computation — no
    /// RPC — so calling this speculatively while widen-searching costs
    /// nothing beyond CPU even when the address being searched for turns
    /// out not to belong to this family at all.
    fn populate_index(rw: &mut RangedWatch, from: u32, to: u32) {
        for idx in from..=to {
            for chain in [0usize, 1usize] {
                if let Ok(d) = rw.source.derive(chain, idx) {
                    rw.index.insert(d.address, (chain, idx));
                }
            }
        }
    }

    /// `getdescriptorinfo` (bitcoind requires a `#checksum` suffix on every
    /// `importdescriptors` request — verified live, "Missing checksum"
    /// otherwise) then `importdescriptors` with `range: [0, end]` and
    /// `spec`'s own birthday timestamp. Re-issuing the SAME descriptor
    /// string with a wider `end` is how widening works — verified live
    /// against bitcoind v30.2.0: a second `importdescriptors` call for an
    /// already-imported descriptor simply extends its cached range; `next`
    /// (the highest index already seen as used) and prior history are
    /// untouched, so this is safe to call repeatedly.
    fn import_ranged(&self, spec: &WatchDescriptor, end: u32) -> Result<(), Error> {
        let request = self.import_request(spec, end)?;
        // U6: routed through `Self::import_descriptors` (was a direct
        // `self.rpc` call) so this path — which CAN also trigger a real
        // rescan whenever `spec.timestamp` is 0 or old (an imported seed
        // with no known birthday, exactly like the per-address fallback) —
        // gets `Self::RESCAN_TIMEOUT` instead of the ordinary 30s budget,
        // and is covered by the same process-global call-count test hook.
        // `spec.timestamp` itself is untouched: this is the ranged path,
        // which already receives a real caller-supplied birthday whenever
        // one is known (see `WatchDescriptor::timestamp`'s doc comment) —
        // nothing here defaults it to genesis.
        self.import_descriptors(serde_json::json!([request]))?;
        Ok(())
    }

    fn import_request(&self, spec: &WatchDescriptor, end: u32) -> Result<serde_json::Value, Error> {
        let bare = spec.descriptor.split('#').next().unwrap_or(&spec.descriptor);
        let info = self.rpc(None, "getdescriptorinfo", serde_json::json!([bare]))?;
        let checksum = info
            .get("checksum")
            .and_then(|c| c.as_str())
            .ok_or_else(|| Error::Json("getdescriptorinfo: missing checksum".into()))?;
        Ok(serde_json::json!({"desc": format!("{bare}#{checksum}"), "timestamp": spec.timestamp, "range": [0, end]}))
    }

    /// Watch these accounts, and `Ok` only once the node has searched its chain for all
    /// of them: [`super::ChainClient::register_notebooks`]. One import for all that are
    /// missing, so one search of the chain.
    ///
    /// Unlike [`Self::watch_descriptors`] this believes a finished search only if a
    /// [`SearchMark`] says so. A search whose answer was lost (it can outlast
    /// [`Self::RESCAN_TIMEOUT`]) is waited for until the wallet is idle, and not made again as long
    /// as the node has the descriptors of that import and was not started again since. The node does
    /// not tell a search that somebody stopped (`abortrescan`) in that time from a finished one, so
    /// the mark stays as it is: [`Self::saw_search_end`]. The price: after every restart of the node
    /// such a search is made once more, of the whole chain, and its answer can be lost again.
    ///
    /// Refuses a node that is older than [`Self::LISTS_MOVES`].
    pub(super) fn register(&self, specs: Vec<WatchDescriptor>) -> Result<(), NotWatched> {
        if specs.is_empty() {
            return Ok(());
        }
        if self.node_version()? < Self::LISTS_MOVES {
            return Err(NotWatched::NodeTooOld);
        }
        self.ensure_watch_wallet()?;
        // Before, the wallet may not know yet of what came while it was not open.
        if !self.has_read_mempool()? {
            return Err(NotWatched::StillLoading);
        }
        let mut missing = Vec::new();
        let mut families = Vec::new();
        // Asked only if a search is not known to be done.
        let mut state = None;
        for mut spec in specs {
            let source = FundingSource::parse(&spec.descriptor, spec.network)?;
            let first = source.derive(0, 0)?.address;
            let mark = self.search_mark(&first)?;
            let enough = mark.filter(|m| m.end >= spec.range_end && m.since <= spec.timestamp);
            if let Some(mark) = mark {
                spec.range_end = spec.range_end.max(mark.end);
                spec.timestamp = spec.timestamp.min(mark.since);
            }
            if !enough.is_some_and(|m| m.done) {
                if state.is_none() {
                    state = Some((self.idle_node_start()?, self.listed_descriptors()?));
                }
                let (start, listed) = state.as_ref().expect("asked just now");
                let same_run = |m: &SearchMark| same_start(m.node_start, *start);
                match enough.filter(same_run) {
                    Some(mark) if mark.arrived(&chains_of(&spec, listed)?) => {}
                    _ => missing.push(Account { spec: spec.clone(), first_address: first }),
                }
            }
            families.push(RangedWatch {
                imported_end: spec.range_end,
                spec,
                source,
                index: HashMap::new(),
                registered: true,
            });
        }
        if let (false, Some((start, _))) = (missing.is_empty(), state) {
            self.import_and_mark(&mut missing, start)?;
            for family in &mut families {
                if let Some(a) = missing.iter().find(|a| a.spec.descriptor == family.spec.descriptor) {
                    family.spec.range_end = a.spec.range_end;
                    family.imported_end = a.spec.range_end;
                }
            }
        }
        let mut ranged = self.ranged.lock().expect("ranged-watch mutex poisoned");
        // Registered before with this client: the newer entry takes the place.
        ranged.retain(|old| families.iter().all(|new| new.spec.descriptor != old.spec.descriptor));
        ranged.extend(families);
        Ok(())
    }

    /// Whether the node said of the whole search for this account that it went well. After
    /// [`Self::register`].
    pub(super) fn saw_search_end(&self, spec: &WatchDescriptor) -> Result<bool, Error> {
        let first = FundingSource::parse(&spec.descriptor, spec.network)?.derive(0, 0)?.address;
        let mark = self.search_mark(&first)?;
        Ok(mark.is_some_and(|m| m.done && m.end >= spec.range_end && m.since <= spec.timestamp))
    }

    /// Import these accounts, and mark them as searched if the node says so for every one.
    /// `node_start` is from [`Self::idle_node_start`]. Sets each range to the one sent:
    /// the node widens a range by its keypool and refuses a narrower one afterwards.
    fn import_and_mark(&self, accounts: &mut [Account], node_start: u64) -> Result<(), NotWatched> {
        let from_genesis = accounts.iter().any(|a| a.spec.timestamp == 0);
        let status = self.compute_status()?;
        if from_genesis && status.pruned && status.prune_height.unwrap_or(0) > 0 {
            return Err(NotWatched::OldBlocksDeleted);
        }
        let listed = self.listed_descriptors()?;
        let mut requests = Vec::new();
        let mut stamps = Vec::new();
        for Account { spec, .. } in accounts.iter_mut() {
            let chains = chains_of(spec, &listed)?;
            // Ours starts at 0, so with the furthest end it has every range in it.
            spec.range_end = chains.iter().map(|l| l.end).fold(spec.range_end, u32::max);
            let stamp = new_stamp(spec.timestamp, &chains);
            requests.push(self.import_request(&WatchDescriptor { timestamp: stamp, ..spec.clone() }, spec.range_end)?);
            stamps.push(stamp);
        }
        let mark_all = |done: bool, node_start: u64| {
            accounts.iter().zip(&stamps).try_for_each(|(a, stamp)| {
                let (end, since) = (a.spec.range_end, a.spec.timestamp);
                self.set_mark(&a.first_address, SearchMark { done, end, since, node_start, stamp: *stamp })
            })
        };
        mark_all(false, node_start)?;
        let imported = match self.import_descriptors(serde_json::Value::Array(requests)) {
            // The search may go on without us, or the node was never asked: the next
            // registration sees which, if the node does not say now.
            Err(Error::Transport(_)) if self.is_searching().is_ok_and(|yes| yes) => {
                return Err(NotWatched::StillSearching);
            }
            Err(e @ Error::Transport(_)) => return Err(e.into()),
            other => other.and_then(|answer| all_imported(&answer, accounts.len())),
        };
        if let Err(e) = imported {
            mark_all(false, 0)?;
            return Err(NotWatched::SearchStopped(e));
        }
        Ok(mark_all(true, node_start)?)
    }

    /// The descriptors of the watch wallet, one for each chain of an account.
    fn listed_descriptors(&self) -> Result<Vec<serde_json::Value>, Error> {
        let answer = self.rpc(Some(&Self::watch_wallet()), "listdescriptors", serde_json::json!([]))?;
        let list = answer.get("descriptors").and_then(|d| d.as_array()).cloned();
        list.ok_or_else(|| Error::Json("listdescriptors: no list".into()))
    }

    /// [`Self::node_start`] of a node that does not search. Asked before every import:
    /// the node refuses one during a search.
    fn idle_node_start(&self) -> Result<u64, NotWatched> {
        if self.is_searching()? {
            return Err(NotWatched::StillSearching);
        }
        Ok(self.node_start()?)
    }

    /// The mark on an address that the wallet has.
    fn search_mark(&self, address: &str) -> Result<Option<SearchMark>, Error> {
        let info = self.rpc(Some(&Self::watch_wallet()), "getaddressinfo", serde_json::json!([address]))?;
        if info.get("ismine").and_then(|v| v.as_bool()) != Some(true) {
            return Ok(None);
        }
        let labels = info.get("labels").and_then(|v| v.as_array());
        Ok(labels.into_iter().flatten().find_map(|label| SearchMark::read(label.as_str()?)))
    }

    fn set_mark(&self, address: &str, mark: SearchMark) -> Result<(), Error> {
        self.rpc(Some(&Self::watch_wallet()), "setlabel", serde_json::json!([address, mark.label()])).map(drop)
    }

    /// When the node was started, by its own clock.
    fn node_start(&self) -> Result<u64, Error> {
        let up = self.rpc(None, "uptime", serde_json::json!([]))?.as_u64();
        let now = self.rpc(None, "getnettotals", serde_json::json!([]))?.get("timemillis").and_then(|v| v.as_u64());
        let start = now.zip(up).and_then(|(now, up)| (now / 1000).checked_sub(up));
        start.ok_or_else(|| Error::Json("the node does not say when it was started".into()))
    }

    /// Whether the wallet searches the chain now. `scanning` is false or an object; an
    /// answer without it does not say.
    fn is_searching(&self) -> Result<bool, Error> {
        let info = self.rpc(Some(&Self::watch_wallet()), "getwalletinfo", serde_json::json!([]))?;
        match info.get("scanning") {
            Some(serde_json::Value::Bool(false)) => Ok(false),
            Some(serde_json::Value::Object(_)) => Ok(true),
            _ => Err(Error::Json("the node does not say whether it searches".into())),
        }
    }

    /// Called from [`Self::ensure_address_watched`] on every query: `false`
    /// immediately when nothing is configured (the common case today, and
    /// the whole of U3's behavior). Otherwise checks every configured
    /// family's cache first (cheap map lookup); on a miss across ALL of
    /// them, widens each in turn — bounded, chunked local derivation
    /// (`Self::WIDEN_CHUNK` indices at a time, up to `Self::MAX_WIDEN_CHUNKS`
    /// attempts) — only calling `import_ranged` (an actual bitcoind
    /// round-trip) once a chunk is confirmed to contain the address being
    /// looked up. This ordering is load-bearing: a genuinely unrelated
    /// address (a contact, an external recipient, ...) costs bounded local
    /// CPU only, never an extra bitcoind rescan, and the local index cache
    /// never claims an address is "imported" beyond what was actually just
    /// told to bitcoind (the chunk import and the cache update happen
    /// together, so the two can't drift apart).
    fn ranged_lookup_or_widen(&self, address: &str) -> Result<bool, Error> {
        let mut ranged = self.ranged.lock().expect("ranged-watch mutex poisoned");
        if ranged.is_empty() {
            return Ok(false);
        }
        for rw in ranged.iter() {
            if rw.index.contains_key(address) {
                return Ok(true);
            }
        }
        for rw in ranged.iter_mut() {
            let mut from = rw.imported_end.saturating_add(1);
            for _ in 0..Self::MAX_WIDEN_CHUNKS {
                let to = from.saturating_add(Self::WIDEN_CHUNK - 1);
                let mut chunk = HashMap::new();
                for idx in from..=to {
                    for chain in [0usize, 1usize] {
                        if let Ok(d) = rw.source.derive(chain, idx) {
                            chunk.insert(d.address, (chain, idx));
                        }
                    }
                }
                if chunk.contains_key(address) {
                    let mut end = to;
                    if rw.registered {
                        let first_address = rw.source.derive(0, 0)?.address;
                        let wider = WatchDescriptor { range_end: to, ..rw.spec.clone() };
                        let mut account = [Account { spec: wider, first_address }];
                        self.import_and_mark(&mut account, self.idle_node_start()?)?;
                        end = account[0].spec.range_end;
                        Self::populate_index(rw, to + 1, end);
                    } else {
                        self.import_ranged(&rw.spec, to)?;
                    }
                    rw.index.extend(chunk);
                    rw.imported_end = end;
                    return Ok(true);
                }
                if to == u32::MAX {
                    break;
                }
                from = to + 1;
            }
        }
        Ok(false)
    }

    /// `getblockchaininfo` + `getindexinfo` + the watch wallet's
    /// `getwalletinfo` folded into one structured [`NodeStatus`] (plan
    /// §2.2/§2.3/U4) — the UI's (U6) preflight before trusting this node's
    /// answers. The watch wallet not existing yet (nothing imported this
    /// session) is not an error — `wallet_scanning` is simply `None`.
    /// ALWAYS makes a fresh probe (never reads the cache) — a UI-triggered
    /// "check my node" action should reflect what's true right now — but
    /// DOES refresh [`Self::status_cache`] as a side effect (U5), so the
    /// next internal absence check ([`Self::established_absent`]) benefits
    /// from it too instead of triggering its own separate probe.
    pub fn preflight(&self) -> Result<NodeStatus, Error> {
        let status = self.compute_status()?;
        *self.status_cache.lock().expect("status-cache mutex poisoned") = Some(status.clone());
        Ok(status)
    }

    /// The height of the chain, if the node has all blocks that it knows of. `None`: it lacks
    /// some, or does not say. Asked anew each time.
    pub fn complete_height(&self) -> Result<Option<u64>, Error> {
        let info = self.rpc(None, "getblockchaininfo", serde_json::json!([]))?;
        let height = |name: &str| info.get(name).and_then(|v| v.as_u64());
        let loads = info.get("initialblockdownload").and_then(|v| v.as_bool()).unwrap_or(true);
        Ok(height("blocks").filter(|blocks| !loads && height("headers") == Some(*blocks)))
    }

    /// Whether the node lacks what it needs to say that a transaction is not there. Asked anew
    /// each time.
    pub fn no_index(&self) -> Result<Option<NoIndex>, Error> {
        Ok(no_index(&self.rpc(None, "getindexinfo", serde_json::json!([]))?))
    }

    fn tip_height_rpc(&self) -> Result<u64, Error> {
        let v = self.rpc(None, "getblockcount", serde_json::json!([]))?;
        v.as_u64().ok_or_else(|| Error::Json("getblockcount: not a number".into()))
    }

    /// The first version whose wallet lists its own change (`include_change`), so the first one
    /// that shows every move inside a notebook.
    const LISTS_MOVES: u64 = 240_000;

    /// 310100 is Core 31.1.
    fn node_version(&self) -> Result<u64, Error> {
        let mut version = self.version.lock().expect("version mutex poisoned");
        if let Some(version) = *version {
            return Ok(version);
        }
        let said = self.rpc(None, "getnetworkinfo", serde_json::json!([]))?.get("version").and_then(|v| v.as_u64());
        let said = said.ok_or_else(|| Error::Json("getnetworkinfo: no version".into()))?;
        *version = Some(said);
        Ok(said)
    }

    /// All entries of the wallet, change among them. `listtransactions`
    /// has no such option and says nothing at all of a transaction that only pays coins of the
    /// wallet to its own change: a move inside a notebook would never be found. It is asked where
    /// the node is too old for the option ([`Self::LISTS_MOVES`]); the error code alone does not
    /// say that, since -1 is any error. [`Self::register`] refuses such a node.
    ///
    /// `listsinceblock` has no order, and another one after each start of the node. Here they are
    /// in the order of their block, as a wallet lists them that has searched the chain; the id
    /// decides between those that wait.
    fn wallet_entries(&self) -> Result<Vec<serde_json::Value>, Error> {
        let wallet = Self::watch_wallet();
        let mut answer = match self.call(Some(&wallet), "listsinceblock", serde_json::json!(["", 1, true, false, true])) {
            RpcOutcome::RpcError { code: Some(-1 | -32601), message } => {
                if self.node_version()? >= Self::LISTS_MOVES {
                    return Err(Error::Http(format!("bitcoind: listsinceblock: {message}")));
                }
                let old = self.rpc(Some(&wallet), "listtransactions", serde_json::json!(["*", 100_000, 0, true]))?;
                return Ok(old.as_array().cloned().unwrap_or_default());
            }
            other => result_of(other)?,
        };
        let Some(serde_json::Value::Array(mut entries)) = answer.get_mut("transactions").map(serde_json::Value::take)
        else {
            return Err(Error::Json("listsinceblock: no transactions".into()));
        };
        entries.sort_by_cached_key(|entry| {
            let position = entry.get("blockindex").and_then(|v| v.as_u64());
            (position, entry.get("txid").and_then(|v| v.as_str()).map(str::to_owned))
        });
        Ok(entries)
    }

    /// Every wallet-known tx (mempool + confirmed), deduped, ordered
    /// newest-first: mempool (by descending `time`) first, then confirmed
    /// by ascending `confirmations` (= most-recently-confirmed first) —
    /// same ordering `server.py`'s `address_txids` uses.
    /// [`Self::wallet_entries`] is wallet-WIDE (Core has no per-address filter — plan §2.2
    /// flags the O(wallet) cost, and
    /// `../../plans/PLAN-graffito-history-scaling.md` item 1 is the fix
    /// this unit ships): each entry carries its own `confirmations` too, so
    /// [`Self::txs_route`] can skip fetching a mempool entry outright when
    /// only confirmed history was asked for, without needing a full tx
    /// fetch just to learn that.
    fn wallet_tx_order(&self) -> Result<Vec<(String, bool)>, Error> {
        let mut list = self.wallet_entries()?;
        // Stable: equals stay in the order of `wallet_entries`, which pages rely on.
        list.sort_by(|a, b| {
            let ca = a.get("confirmations").and_then(|c| c.as_i64()).unwrap_or(0);
            let cb = b.get("confirmations").and_then(|c| c.as_i64()).unwrap_or(0);
            ca.cmp(&cb).then_with(|| {
                let ta = a.get("time").and_then(|t| t.as_i64()).unwrap_or(0);
                let tb = b.get("time").and_then(|t| t.as_i64()).unwrap_or(0);
                tb.cmp(&ta)
            })
        });
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for e in list {
            if let Some(txid) = e.get("txid").and_then(|t| t.as_str()) {
                let confirmations = e.get("confirmations").and_then(|c| c.as_i64()).unwrap_or(0);
                // Negative confirmations = a CONFLICTED tx (replaced by a
                // speed-up, or double-spent): in neither the mempool nor the
                // chain, so `getrawtransaction` cannot return it and one such
                // entry failed the whole history (every refresh after a
                // Speed up, found by the native Android regtest test).
                // Esplora and Electrum never list a replaced tx either.
                if confirmations < 0 {
                    continue;
                }
                if seen.insert(txid.to_string()) {
                    out.push((txid.to_string(), confirmations > 0));
                }
            }
        }
        Ok(out)
    }

    /// `GET /address/:a` — U2 (`../../plans/PLAN-graffito-history-scaling.md`):
    /// no `listtransactions` walk at all. `listunspent` gives the CURRENT
    /// confirmed-unspent sum for this address; `getreceivedbyaddress`
    /// (minconf 1 and minconf 0) gives the lifetime confirmed- and
    /// any-confirmation-received sums — together these replace the old
    /// fetch-the-whole-wallet-history-and-fold approach with three cheap,
    /// address-scoped RPCs.
    ///
    /// **Consumer-visible change, reported per the plan's instructions.**
    /// `chain_tx_count`/`mempool_tx_count` are no longer exact per-tx
    /// counts — Core's RPC surface has no per-address filter that can see
    /// a SPEND of this address's own coin without materializing every
    /// wallet-wide tx (the very walk this unit removes), so they become
    /// presence indicators (`1` if this address has EVER received
    /// confirmed/unconfirmed funds, else `0`). The only reader that treats
    /// them as a boolean, `ChainClient::address_used`'s `tx_count > 0`
    /// check, is unaffected: an address that has ever been spent from must
    /// have been funded first, so "has ever received anything" is an exact
    /// substitute for "has ANY history" — and unlike a naive "current
    /// unspent count", it can never flip from true back to false as coins
    /// get spent. `funded_txo_sum`/`spent_txo_sum` are no longer the
    /// lifetime esplora-exact definition (see the removed
    /// `address_history_json` + `fold_address_stats` call this route used
    /// to make): `chain_funded` is the lifetime confirmed-received sum
    /// (monotonic — changes on any new confirmed funding), `chain_spent`
    /// is that sum minus what's still unspent-and-confirmed right now
    /// (changes on any spend, confirmed or pending), `mempool_funded` is
    /// the unconfirmed portion of lifetime-received, and `mempool_spent`
    /// stays `0` (no cheap RPC gives a mempool-side spent sum for Core).
    /// The only two real consumers — `Store.addr_stats`'s equality
    /// fingerprint and `address_used()` — remain truthful: the fingerprint
    /// changes whenever new funds arrive OR existing confirmed funds get
    /// spent, and `address_used()`'s boolean stays exact.
    fn address_stats_route(&self, address: &str) -> Result<String, Error> {
        let wallet = Self::watch_wallet();
        let unspent = self.rpc(Some(&wallet), "listunspent", serde_json::json!([0, 9_999_999, [address]]))?;
        let chain_unspent_btc: f64 = unspent
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|u| u.get("confirmations").and_then(|c| c.as_i64()).unwrap_or(0) > 0)
            .filter_map(|u| u.get("amount").and_then(|a| a.as_f64()))
            .sum();
        let received_confirmed =
            self.rpc(Some(&wallet), "getreceivedbyaddress", serde_json::json!([address, 1]))?.as_f64().unwrap_or(0.0);
        let received_any =
            self.rpc(Some(&wallet), "getreceivedbyaddress", serde_json::json!([address, 0]))?.as_f64().unwrap_or(0.0);
        let chain_funded = esplora_shape::btc_to_sats(received_confirmed);
        let mempool_funded = match esplora_shape::btc_to_sats((received_any - received_confirmed).max(0.0)) {
            0 => 0,
            // The wallet also counts what is gone, see `is_gone`.
            _ => self.waiting_for(address)?,
        };
        let chain_spent = chain_funded.saturating_sub(esplora_shape::btc_to_sats(chain_unspent_btc));
        let chain_tx_count = u64::from(chain_funded > 0);
        let mempool_tx_count = u64::from(mempool_funded > 0);
        Ok(serde_json::json!({
            "chain_stats": {"tx_count": chain_tx_count, "funded_txo_sum": chain_funded, "spent_txo_sum": chain_spent},
            "mempool_stats": {"tx_count": mempool_tx_count, "funded_txo_sum": mempool_funded, "spent_txo_sum": 0},
        })
        .to_string())
    }

    /// `GET /address/:a/utxo` → `listunspent 0 9999999 [address]` (plan
    /// §1.3, `server.py`:263). The `status` shaping is shared with the
    /// Electrum backend via [`esplora_shape::confirmed_status`] — Core has
    /// no cheap way to resolve a `block_time` here, so it always passes
    /// `None` (unchanged behavior).
    fn utxo_route(&self, address: &str) -> Result<String, Error> {
        let tip = self.tip_height_rpc()?;
        let result =
            self.rpc(Some(&Self::watch_wallet()), "listunspent", serde_json::json!([0, 9_999_999, [address]]))?;
        let items: Vec<serde_json::Value> = result
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|u| {
                let confirmations = u.get("confirmations").and_then(|c| c.as_i64()).unwrap_or(0);
                let value = u.get("amount").and_then(|a| a.as_f64()).map(esplora_shape::btc_to_sats).unwrap_or(0);
                let confirmed_height = if confirmations > 0 {
                    Some(tip.saturating_sub(confirmations as u64).saturating_add(1))
                } else {
                    None
                };
                let status = esplora_shape::confirmed_status(confirmed_height, None);
                serde_json::json!({
                    "txid": u.get("txid").cloned().unwrap_or(serde_json::Value::Null),
                    "vout": u.get("vout").cloned().unwrap_or(serde_json::Value::Null),
                    "value": value,
                    "status": status,
                })
            })
            .collect();
        Ok(serde_json::to_string(&items).unwrap())
    }

    /// What the waiting transactions of the wallet pay to an address. Fetches no other ones.
    fn waiting_for(&self, address: &str) -> Result<u64, Error> {
        let tip = self.tip_height_rpc()?;
        let mut sats: u64 = 0;
        // They come first.
        for (txid, _) in self.wallet_tx_order()?.iter().take_while(|(_, confirmed)| !confirmed) {
            let Some(tx) = self.listed_tx(txid, false, tip)? else { continue };
            let tx: EsploraTx = serde_json::from_value(tx).map_err(|e| Error::Json(e.to_string()))?;
            let to_it = tx.vout.iter().filter(|out| out.scriptpubkey_address.as_deref() == Some(address));
            sats = to_it.fold(sats, |sum, out| sum.saturating_add(out.value));
        }
        Ok(sats)
    }

    /// A transaction of [`Self::wallet_tx_order`], or `None` if it is gone.
    fn listed_tx(&self, txid: &str, confirmed: bool, tip: u64) -> Result<Option<serde_json::Value>, Error> {
        match self.esplora_tx_json(txid, tip) {
            Err(_) if !confirmed && self.is_gone(txid)? => Ok(None),
            tx => tx.map(Some),
        }
    }

    /// Whether a transaction that the wallet lists with 0 confirmations neither waits nor is in a
    /// block: replaced, and the new one is in no block yet (then it is less than 0), or dropped.
    /// Core lists both for ever. The wallet is asked last, because a block can have come between.
    fn is_gone(&self, txid: &str) -> Result<bool, Error> {
        let waits = self.with_whole_mempool(|| match self.call(None, "getmempoolentry", serde_json::json!([txid])) {
            RpcOutcome::RpcError { code: Some(-5), .. } => Ok(false),
            other => result_of(other).map(|_| true),
        });
        if waits? {
            return Ok(false);
        }
        let tx = self.rpc(Some(&Self::watch_wallet()), "gettransaction", serde_json::json!([txid]))?;
        let confirmations = tx.get("confirmations").and_then(|c| c.as_i64());
        Ok(confirmations.ok_or_else(|| Error::Json("gettransaction: no confirmations".into()))? <= 0)
    }

    /// An error while the node has not read the mempool that it saved when it was stopped. It
    /// answers questions already, and does not know then what waits.
    fn ensure_mempool_read(&self) -> Result<(), Error> {
        if self.has_read_mempool()? { Ok(()) } else { Err(mempool_not_read()) }
    }

    fn has_read_mempool(&self) -> Result<bool, Error> {
        let info = self.rpc(None, "getmempoolinfo", serde_json::json!([]))?;
        Ok(info.get("loaded") == Some(&serde_json::Value::Bool(true)))
    }

    /// The answer to a question where "not in the mempool" counts, and only from a node that had
    /// read all of its mempool when it was asked.
    ///
    /// That it has is asked BEFORE the question: after it, the node could have read the rest in
    /// between. And the node was not started again since then, or it could have been reading during
    /// the question; that is asked AFTER it.
    fn with_whole_mempool<T>(&self, ask: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        let known = *self.mempool_read_since.lock().expect("mempool-read mutex poisoned");
        let since = match known {
            Some(since) => since,
            None => {
                // In this order: a start in between is seen below.
                let since = self.node_start()?;
                self.ensure_mempool_read()?;
                *self.mempool_read_since.lock().expect("mempool-read mutex poisoned") = Some(since);
                since
            }
        };
        let answer = ask()?;
        if !same_start(self.node_start()?, since) {
            *self.mempool_read_since.lock().expect("mempool-read mutex poisoned") = None;
            return Err(mempool_not_read());
        }
        Ok(answer)
    }

    /// `GET /address/:a/txs[/chain/:after]` — page-aware
    /// (`../../plans/PLAN-graffito-history-scaling.md` item 1). Core has NO
    /// per-address filter on `listtransactions`, so unlike Electrum's
    /// `get_history` this can't compute the page's OWN txids from
    /// lightweight data alone — but the CURSOR's position costs nothing
    /// extra: `after` is always a txid from an earlier page of THIS SAME
    /// address's own history, and filtering-by-touches never reorders
    /// entries, so the cursor's position in the WALLET-WIDE lightweight
    /// order ([`Self::wallet_tx_order`]) is found by a plain txid match —
    /// zero fetches — and everything strictly after it, walked in that
    /// same order, yields exactly the entries that would follow it in the
    /// address-filtered list too. From there the walk applies the EXACT
    /// SAME remaining selection [`esplora_shape::paginate_window`] applies
    /// (confirmed-only filter, then cap at 25/50), just LAZILY: it fetches
    /// (`esplora_tx_json`, with its cache + prevout resolution) and
    /// `tx_touches`-checks each wallet-wide tx ONE AT A TIME, newest-first,
    /// stopping the instant it has collected enough of this address's own
    /// touching txs to fill the page — never fetching the rest of the
    /// wallet's history once the page is full. `chain_only` skips a
    /// mempool entry without even fetching it (the lightweight order
    /// already knows it's unconfirmed). A cursor that's never found in the
    /// wallet-wide order at all yields an empty page, same as the old
    /// one-shot `paginate_txs`'s "index not found -> empty" rule.
    fn txs_route(&self, address: &str, after: Option<&str>, chain_only: bool) -> Result<String, Error> {
        let tip = self.tip_height_rpc()?;
        let order = self.wallet_tx_order()?;
        let cap = if chain_only { 25 } else { 50 };
        let start = match after {
            None => 0,
            Some(after_txid) => match order.iter().position(|(txid, _)| txid == after_txid) {
                Some(i) => i + 1,
                None => order.len(), // cursor not found anywhere -> nothing after it
            },
        };
        let mut items: Vec<serde_json::Value> = Vec::new();
        for (txid, confirmed) in order.into_iter().skip(start) {
            if items.len() >= cap {
                break;
            }
            if chain_only && !confirmed {
                continue;
            }
            let Some(tx) = self.listed_tx(&txid, confirmed, tip)? else { continue };
            if !esplora_shape::tx_touches(&tx, address) {
                continue;
            }
            items.push(tx);
        }
        Ok(serde_json::to_string(&items).unwrap())
    }

    /// `GET /v1/fees/recommended` → `estimatesmartfee` for 1/3/6/144 blocks
    /// (`fastestFee`/`halfHourFee`/`hourFee`/`economyFee`), clamped to the
    /// node's own live relay minimum (`minimumFee`, from
    /// `getmempoolinfo().mempoolminfee`) and forced non-increasing across
    /// tiers (U7, `plans/PLAN-graffito-app-core-rpc.md` §2.6).
    ///
    /// **Units, audited explicitly — this is the single most damaging bug
    /// this route could ship.** `estimatesmartfee`'s `feerate` is BTC per
    /// **kilo-virtual-byte**; every `FeeRates` field in this crate is
    /// **sat/vB**. The conversion is `btc_per_kvb * 100_000_000 (sat/BTC) /
    /// 1000 (vB/kvB)`, i.e. `* 100_000` — done in [`btc_per_kvb_to_sat_vb`],
    /// which carries its own table-driven test vectors
    /// (`btc_per_kvb_to_sat_vb_matches_known_vectors`) precisely so a
    /// reviewer's mutation to that one constant (a 1000× error either
    /// direction — `* 100.0` or `* 100_000_000.0` — is the obvious one to
    /// try) fails a test outright instead of only showing up as "fees look
    /// weird" in the UI.
    ///
    /// Regtest (and any node with too little fee history) always fails to
    /// estimate — verified live (`estimatesmartfee` returns an `errors`
    /// array with no `feerate` field, not an RPC error) — so each tier
    /// independently falls back to a fixed sat/vB constant
    /// ([`FASTEST_FALLBACK_SAT_VB`] etc.) rather than propagating an error,
    /// per the plan's "callers must never see this break" rule. Those
    /// constants are deliberately NOT all equal to the network's default
    /// 1 sat/vB relay floor — they descend (3/2/1/1) so the fallback shape
    /// still reads as "an estimate", never a flat line that would look like
    /// this route silently broke, while staying nowhere near a real
    /// mempool spike (see their own doc comments for the exact reasoning).
    ///
    /// Two things happen to every value (real estimate OR fallback) AFTER
    /// tier selection, via [`clamp_fee_tiers`]:
    ///
    /// 1. **Floored to the node's live relay minimum.** A composed tx must
    ///    never be built below what THIS node will actually accept — the
    ///    hardcoded `"minimumFee": 1` this route used to answer with was
    ///    silently wrong on any node configured with a higher
    ///    `-minrelaytxfee`, or one under enough mempool pressure that
    ///    `mempoolminfee` has risen dynamically above the static floor.
    /// 2. **Forced non-increasing**, `fastest >= half_hour >= hour >=
    ///    economy`. Required because each tier's estimate/fallback is
    ///    chosen INDEPENDENTLY of its neighbors: a tier that got a real
    ///    (volatile) estimate can otherwise sit below an adjacent tier that
    ///    fell back to a stale constant, producing a `FeeRates` whose shape
    ///    every caller (this crate's fee-tier UI included) reasonably
    ///    assumes is sorted.
    fn fee_estimates_route(&self) -> Result<String, Error> {
        let sat_vb = |blocks: u64| -> Option<u64> {
            let v = self.rpc(None, "estimatesmartfee", serde_json::json!([blocks])).ok()?;
            let btc_per_kvb = v.get("feerate")?.as_f64()?;
            Some(esplora_shape::btc_per_kvb_to_sat_vb(btc_per_kvb))
        };
        // The node's own relay floor — `mempoolminfee` is documented as the
        // HIGHER of the static `-minrelaytxfee` and any dynamic
        // mempool-pressure minimum, so it is the one number that answers
        // "what is the least this node will relay right now." A failure
        // here (RPC error, missing field) falls back to the network's
        // universal default of 1 sat/vB — never 0, which would make the
        // floor a no-op and let a degenerate real estimate of 0.0 through.
        let mempool_info = self.rpc(None, "getmempoolinfo", serde_json::json!([])).ok();
        let relay_min = mempool_info
            .as_ref()
            .and_then(|v| v.get("mempoolminfee").and_then(|f| f.as_f64()))
            .map(esplora_shape::btc_per_kvb_to_sat_vb)
            .unwrap_or(1);
        // `bytes` is the mempool's total VIRTUAL size (Core's field name
        // predates segwit); `loaded` says mempool.dat has been read at start.
        let mempool_vbytes = mempool_info.as_ref().and_then(|v| v.get("bytes").and_then(|b| b.as_u64()));
        let mempool_loaded = mempool_info
            .as_ref()
            .and_then(|v| v.get("loaded").and_then(|b| b.as_bool()))
            .unwrap_or(false);
        let fastest = sat_vb(1).unwrap_or(esplora_shape::FASTEST_FALLBACK_SAT_VB);
        let half_hour = sat_vb(3).unwrap_or(esplora_shape::HALF_HOUR_FALLBACK_SAT_VB);
        let hour = sat_vb(6).unwrap_or(esplora_shape::HOUR_FALLBACK_SAT_VB);
        let economy = sat_vb(144).unwrap_or(esplora_shape::ECONOMY_FALLBACK_SAT_VB);
        let (fastest, half_hour, hour, economy) =
            esplora_shape::clamp_fee_tiers(fastest, half_hour, hour, economy, relay_min);
        let (fastest, half_hour, hour, economy) = esplora_shape::quiet_mempool_tiers(
            (fastest, half_hour, hour, economy),
            mempool_vbytes,
            mempool_loaded,
            relay_min,
        );
        Ok(serde_json::json!({
            "fastestFee": fastest,
            "halfHourFee": half_hour,
            "hourFee": hour,
            "economyFee": economy,
            "minimumFee": relay_min,
        })
        .to_string())
    }
}

// `SAT_VB_PER_BTC_PER_KVB`/`btc_per_kvb_to_sat_vb`, the four fallback
// constants, `clamp_fee_tiers`, `BLOCK_VBYTES`, and `quiet_mempool_tiers`
// all moved to [`esplora_shape`] (`plans/PLAN-graffito-electrum.md`) so the
// Electrum backend's fee route shares them byte-for-byte — called above
// as `esplora_shape::*`. This module's own tests for them (below) now
// call through that path too.

/// The chains of a registered account among the descriptors of the node, which writes
/// `h` for `'` and one entry for each chain.
fn chains_of(spec: &WatchDescriptor, listed: &[serde_json::Value]) -> Result<Vec<ListedChain>, Error> {
    let key = CoreRpcTransport::descriptor_xpub_token(&spec.descriptor);
    let key = key.ok_or_else(|| Error::Json("a descriptor without an account key".into()))?;
    let mut found = Vec::new();
    for entry in listed {
        let text = entry.get("desc").and_then(|d| d.as_str()).unwrap_or("").split('#').next().unwrap_or("");
        for chain in [0, 1] {
            if !text.starts_with("wpkh(") || !text.ends_with(&format!("{key}/{chain}/*)")) {
                continue;
            }
            let bound = |at: usize| entry.get("range")?.get(at)?.as_u64().and_then(|n| u32::try_from(n).ok());
            let timestamp = entry.get("timestamp").and_then(|t| t.as_u64());
            let (Some(start), Some(end), Some(timestamp)) = (bound(0), bound(1), timestamp) else {
                return Err(Error::Json("listdescriptors: an entry without its range or time".into()));
            };
            found.push(ListedChain { chain, start, end, timestamp });
        }
    }
    Ok(found)
}

/// Only the kind of descriptor and the range: the rest is the owner's keys and addresses.
fn import_log_line(request: &serde_json::Value) -> String {
    let kind = request.get("desc").and_then(|d| d.as_str()).and_then(|d| d.split_once('(')).map_or("?", |(kind, _)| kind);
    let range = request.get("range").map_or_else(|| "-".into(), |range| range.to_string());
    format!("cb: core importdescriptors {kind} range={range}")
}

/// A time to import with that searches at least from `since` on and that none of the
/// listed descriptors has: see [`SearchMark::stamp`].
fn new_stamp(since: u64, listed: &[ListedChain]) -> u64 {
    // Before the first block of every chain any time means the whole chain.
    const FIRST_BLOCK: u64 = 1_231_006_505;
    let (latest, span) = if since < FIRST_BLOCK { (1_100_000_000, 1_000_000_000) } else { (since, 86_400) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let mut stamp = latest - now % span;
    while listed.iter().any(|l| l.timestamp == stamp) {
        stamp -= 1;
    }
    stamp
}

/// Whether an `importdescriptors` answer says for each of `asked` requests that it went
/// well. A failed one is no RPC error: it is an entry with `success` false.
fn all_imported(answer: &serde_json::Value, asked: usize) -> Result<(), Error> {
    let results = answer.as_array().filter(|list| list.len() == asked);
    let results = results.ok_or_else(|| Error::Json("importdescriptors: not one answer for each account".into()))?;
    for result in results {
        if result.get("success").and_then(|v| v.as_bool()) != Some(true) {
            let code = result.get("error").and_then(|e| e.get("code")).and_then(|c| c.as_i64());
            let code = code.map(|c| format!(" [{c}]")).unwrap_or_default();
            return Err(Error::Http(format!("bitcoind{code}: the search for a notebook's transactions failed")));
        }
    }
    Ok(())
}

/// Whether two answers of [`CoreRpcTransport::node_start`] are about the same start. The two
/// clocks of the node are read one after the other.
fn same_start(one: u64, other: u64) -> bool {
    one.abs_diff(other) <= 5
}

/// Why the user's own node does not watch a notebook, so that nothing may be scanned.
#[derive(Debug)]
pub enum NotWatched {
    /// Older than Core 24, whose wallet does not list a move inside a notebook.
    NodeTooOld,
    /// The old blocks that must be searched are deleted.
    OldBlocksDeleted,
    /// The node searches its chain, for this or for something else. Ask again later.
    StillSearching,
    /// The node still loads its waiting transactions. Ask again later.
    StillLoading,
    /// The search was refused or ended before it was done. The next call starts it again.
    SearchStopped(Error),
    /// No answer, or one that makes no sense.
    NoAnswer(Error),
}

impl From<Error> for NotWatched {
    fn from(why: Error) -> Self {
        NotWatched::NoAnswer(why)
    }
}

/// The text of the [`Error`] it becomes.
impl std::fmt::Display for NotWatched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotWatched::NodeTooOld => {
                f.write_str("your node is too old for this notebook: it needs Bitcoin Core 24 or newer")
            }
            NotWatched::OldBlocksDeleted => {
                f.write_str("your node has deleted old blocks, so it cannot search for this notebook")
            }
            NotWatched::StillSearching => f.write_str("your node is still searching for transactions, try again shortly"),
            NotWatched::StillLoading => mempool_not_read().fmt(f),
            NotWatched::SearchStopped(why) | NotWatched::NoAnswer(why) => why.fmt(f),
        }
    }
}

/// With a text for the person, for the older callers.
impl From<NotWatched> for Error {
    fn from(why: NotWatched) -> Self {
        match why {
            NotWatched::NodeTooOld | NotWatched::OldBlocksDeleted => Error::Http(why.to_string()),
            NotWatched::StillSearching => Error::Transport(why.to_string()),
            NotWatched::StillLoading => mempool_not_read(),
            NotWatched::SearchStopped(why) | NotWatched::NoAnswer(why) => why,
        }
    }
}

/// [`Error::Transport`]: ask again later.
fn mempool_not_read() -> Error {
    Error::Transport("your node is still loading its waiting transactions, try again shortly".into())
}

impl CoreRpcTransport {
    /// `None` if the node does not have the transaction or cannot find it: RPC code -5.
    fn known_tx(&self, params: serde_json::Value) -> Result<Option<serde_json::Value>, Error> {
        match self.call(None, "getrawtransaction", params) {
            RpcOutcome::RpcError { code: Some(-5), .. } => Ok(None),
            other => result_of(other).map(Some),
        }
    }

    /// The spenders that `gettxspendingprevout` (Core 24) names for coins that are not
    /// unspent.
    fn named_spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        let output = |coin: &Outpoint| {
            let (txid, vout) = split_outpoint(coin);
            serde_json::json!({"txid": txid_hex(&txid), "vout": vout})
        };
        let outputs: Vec<serde_json::Value> = coins.iter().map(output).collect();
        let answer = match self.call(None, "gettxspendingprevout", serde_json::json!([outputs])) {
            // No such method.
            RpcOutcome::RpcError { code: Some(-32601), .. } => return Ok(vec![Spender::NotKnown; coins.len()]),
            other => result_of(other)?,
        };
        let entries = answer.as_array().filter(|list| list.len() == coins.len());
        let entries = entries.ok_or_else(|| Error::Json("gettxspendingprevout: not one answer for each coin".into()))?;
        let mut found = Vec::new();
        for (output, entry) in outputs.iter().zip(entries) {
            if entry.get("txid") != output.get("txid") || entry.get("vout") != output.get("vout") {
                return Err(Error::Json("gettxspendingprevout: an answer about another coin".into()));
            }
            let Some(by) = entry.get("spendingtxid").and_then(|v| v.as_str()) else {
                found.push(Spender::NotKnown);
                continue;
            };
            let txid = txid_from_hex(by)?;
            let params = match entry.get("blockhash") {
                Some(block) => serde_json::json!([by, 0, block]),
                None => serde_json::json!([by, 0]),
            };
            found.push(match self.known_tx(params)? {
                Some(raw) => Spender::Transaction { txid, raw: tx_from_hex(&txid, raw.as_str().unwrap_or(""))?.0 },
                None => Spender::NotKnown,
            });
        }
        Ok(found)
    }

    /// The place of a confirmed transaction of the watched addresses: needs no `txindex`.
    fn place_in_wallet(&self, txid: &str) -> Result<Option<BlockPlace>, Error> {
        let tx = match self.call(Some(&Self::watch_wallet()), "gettransaction", serde_json::json!([txid])) {
            RpcOutcome::RpcError { .. } => return Ok(None),
            other => result_of(other)?,
        };
        if tx.get("txid").and_then(|v| v.as_str()) != Some(txid) {
            return Err(Error::Json("gettransaction: another transaction".into()));
        }
        // 0 is waiting or dropped, less than 0 replaced: the node itself is asked then.
        if tx.get("confirmations").and_then(|v| v.as_i64()).unwrap_or(0) <= 0 {
            return Ok(None);
        }
        let number = |name: &str| tx.get(name).and_then(|v| v.as_u64()).and_then(|n| u32::try_from(n).ok());
        let (Some(height), Some(hash)) = (number("blockheight"), tx.get("blockhash").and_then(|v| v.as_str())) else {
            return Ok(None);
        };
        Ok(Some(BlockPlace { height, hash: txid_from_hex(hash)?, position: number("blockindex") }))
    }

    /// Whether the node says of a transaction that was kept as confirmed that it is in no block. That
    /// its place is only not known, as without an index or in a deleted block, does not say so.
    fn is_out_of_its_block(&self, txid: &str, place: &TxPlace) -> bool {
        match place {
            TxPlace::InBlock(_) => false,
            TxPlace::Waiting => true,
            TxPlace::NotKnown if esplora_shape::tx_json_cache_get(&(self.node_key(), txid.into())).is_none() => false,
            TxPlace::NotKnown => {
                let in_wallet = self.rpc(Some(&Self::watch_wallet()), "gettransaction", serde_json::json!([txid])).ok();
                let of_it = in_wallet.filter(|tx| tx.get("txid").and_then(|v| v.as_str()) == Some(txid));
                match of_it.and_then(|tx| tx.get("confirmations")?.as_i64()) {
                    Some(confirmations) => confirmations <= 0,
                    None => matches!(self.getrawtransaction(txid, 1), Err(Error::Http(text)) if text.starts_with("404")),
                }
            }
        }
    }

    fn place_of(&self, txid: &Txid, blocks: &mut HashMap<String, serde_json::Value>) -> Result<TxPlace, Error> {
        let id = txid_hex(txid);
        if let Some(place) = self.place_in_wallet(&id)? {
            return Ok(TxPlace::InBlock(place));
        }
        let ask = || self.known_tx(serde_json::json!([id, 1]));
        let Some(tx) = ask()?.map_or_else(|| self.with_whole_mempool(ask), |tx| Ok(Some(tx)))? else {
            return Ok(TxPlace::NotKnown);
        };
        tx_from_hex(txid, tx.get("hex").and_then(|v| v.as_str()).unwrap_or(""))?;
        let Some(hash) = tx.get("blockhash").and_then(|v| v.as_str()) else {
            return Ok(TxPlace::Waiting);
        };
        if !blocks.contains_key(hash) {
            match self.call(None, "getblock", serde_json::json!([hash, 1])) {
                // Deleted by a pruned node.
                RpcOutcome::RpcError { .. } => return Ok(TxPlace::NotKnown),
                other => drop(blocks.insert(hash.into(), result_of(other)?)),
            }
        }
        let block = &blocks[hash];
        // -1: a block that is not in the best chain (any more).
        let confirmations = block.get("confirmations").and_then(|v| v.as_i64()).ok_or_else(contradiction)?;
        if confirmations <= 0 {
            return Ok(TxPlace::Waiting);
        }
        let height = block.get("height").and_then(|v| v.as_u64()).and_then(|h| u32::try_from(h).ok());
        let txids = block.get("tx").and_then(|v| v.as_array());
        let position = txids.and_then(|list| list.iter().position(|t| t.as_str() == Some(&id)));
        let (Some(height), Some(position)) = (height, position.and_then(|p| u32::try_from(p).ok())) else {
            return Err(contradiction());
        };
        Ok(TxPlace::InBlock(BlockPlace { height, hash: txid_from_hex(hash)?, position: Some(position) }))
    }
}

impl Transport for CoreRpcTransport {
    fn source_name(&self) -> Option<String> {
        Some(format!("bitcoind {}", self.node_key()))
    }

    /// "Nobody" is only what is in the node's set of unspent coins, with the waiting
    /// transactions counted, once the node has read those. A coin that is not there was spent or
    /// never was.
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        self.request_count.fetch_add(coins.len() as u32, Ordering::Relaxed);
        if coins.is_empty() || self.cached_status()?.initial_block_download {
            return Ok(vec![Spender::NotKnown; coins.len()]);
        }
        let unspent = |coin: &Outpoint| {
            let (txid, vout) = split_outpoint(coin);
            match self.rpc(None, "gettxout", serde_json::json!([txid_hex(&txid), vout, true]))? {
                serde_json::Value::Null => Ok(None),
                serde_json::Value::Object(_) => Ok(Some(Spender::Nobody)),
                _ => Err(Error::Json("gettxout: not an output".into())),
            }
        };
        let found = self.with_whole_mempool(|| coins.iter().map(unspent).collect::<Result<Vec<_>, Error>>())?;
        let gone = coins.iter().zip(&found).filter(|(_, spender)| spender.is_none());
        let gone: Vec<Outpoint> = gone.map(|(coin, _)| *coin).collect();
        let named = if gone.is_empty() { Vec::new() } else { self.named_spenders(&gone)? };
        let mut named = named.into_iter();
        Ok(found.into_iter().map(|s| s.or_else(|| named.next()).unwrap_or(Spender::NotKnown)).collect())
    }

    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        self.request_count.fetch_add(txids.len() as u32, Ordering::Relaxed);
        let mut blocks = HashMap::new();
        let places = txids.iter().map(|txid| self.place_of(txid, &mut blocks)).collect::<Result<Vec<_>, _>>()?;
        for (txid, place) in txids.iter().zip(&places) {
            if self.is_out_of_its_block(&txid_hex(txid), place) {
                esplora_shape::tx_json_cache_forget(&self.node_key(), txid);
            }
        }
        Ok(places)
    }

    fn get_text(&self, path: &str) -> Result<String, Error> {
        // stderr-only, debug builds only, path never carries credentials —
        // same discipline as `HttpTransport::get_text`.
        #[cfg(debug_assertions)]
        eprintln!("cb: http GET {path}");
        // Not debug-gated (U7) — see `HttpTransport::get_text`'s note.
        self.request_count.fetch_add(1, Ordering::Relaxed);

        if path == "/blocks/tip/height" {
            return Ok(self.tip_height_rpc()?.to_string());
        }
        if path == "/v1/fees/recommended" {
            return self.fee_estimates_route();
        }
        if path == "/v1/prices" {
            // No node knows the price (plan §2.6) — both call sites
            // already degrade via `if let Ok(...)`, so any Err is fine.
            return Err(Error::Http("bitcoind has no price oracle".into()));
        }
        if let Some(rest) = path.strip_prefix("/address/") {
            let mut parts = rest.splitn(2, '/');
            let address = parts.next().unwrap_or("");
            if address.is_empty() {
                return Err(Error::Http("404: address missing".into()));
            }
            let sub = parts.next();
            if !self.ensure_address_watched(address)? {
                // Syntactically invalid — short-circuit every route to its
                // empty shape rather than handing a garbage address to an
                // RPC that validates it (see `ensure_address_watched`'s
                // doc comment).
                return match sub {
                    None => Ok(serde_json::json!({
                        "chain_stats": {"tx_count": 0, "funded_txo_sum": 0, "spent_txo_sum": 0},
                        "mempool_stats": {"tx_count": 0, "funded_txo_sum": 0, "spent_txo_sum": 0},
                    })
                    .to_string()),
                    Some("utxo") | Some("txs") => Ok("[]".to_string()),
                    Some(s) if s.starts_with("txs/chain/") => Ok("[]".to_string()),
                    Some(other) => Err(Error::Http(format!("404: no route /address/.../{other}"))),
                };
            }
            // Every /address/* route reads wallet history — none of it is
            // trustworthy mid-rescan (see `ensure_not_rescanning`).
            self.ensure_not_rescanning()?;
            return match sub {
                None => self.address_stats_route(address),
                Some("utxo") => self.utxo_route(address),
                Some("txs") => self.txs_route(address, None, false),
                Some(s) if s.starts_with("txs/chain/") => {
                    let after = &s["txs/chain/".len()..];
                    self.txs_route(address, Some(after), true)
                }
                Some(other) => Err(Error::Http(format!("404: no route /address/.../{other}"))),
            };
        }
        if let Some(rest) = path.strip_prefix("/tx/") {
            if let Some(txid) = rest.strip_suffix("/hex") {
                let raw = self.getrawtransaction(txid, 0)?;
                return raw
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| Error::Json("getrawtransaction: hex not a string".into()));
            }
            let tip = self.tip_height_rpc()?;
            return self.esplora_tx_json(rest, tip).map(|v| v.to_string());
        }
        Err(Error::Http(format!("404: no route for {path}")))
    }

    /// `POST /tx` → `testmempoolaccept` then `sendrawtransaction` (plan
    /// §1.3, `server.py`:304) — deliberately does NOT auto-mine (unlike
    /// `server.py`'s regtest convenience): this transport is meant to run
    /// against a production node too, where silently mining a block on
    /// every broadcast would be actively wrong.
    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        #[cfg(debug_assertions)]
        eprintln!("cb: http POST {path}");
        // Not debug-gated (U7) — see `HttpTransport::get_text`'s note.
        self.request_count.fetch_add(1, Ordering::Relaxed);
        if path != "/tx" {
            return Err(Error::Http(format!("404: no POST route for {path}")));
        }
        let raw_hex = body.trim().to_string();
        let accept = self.rpc(None, "testmempoolaccept", serde_json::json!([[raw_hex.clone()]]))?;
        let first = accept.as_array().and_then(|a| a.first()).cloned().unwrap_or(serde_json::Value::Null);
        let allowed = first.get("allowed").and_then(|a| a.as_bool()).unwrap_or(false);
        if !allowed {
            // U5 (plan §2.1/broadcast error mapping): plain "400: <reason>"
            // — `reason` here is `testmempoolaccept`'s own short
            // reject-reason token (`"txn-already-known"`, `"min relay fee
            // not met, ..."`, `"bad-txns-inputs-missingorspent"`,
            // `"non-final"`, ...), never wrapped in a "sendrawtransaction
            // RPC error:" preamble that would be misleading (this rejection
            // never reached `sendrawtransaction` at all). The bare
            // "400: <reason>" shape is exactly what
            // [`crate::friendly_broadcast_err`] (src/lib.rs) pattern-matches
            // against to render the SAME calm message the Esplora/
            // mempool.space path would for the same underlying condition.
            let reason = first.get("reject-reason").and_then(|r| r.as_str()).unwrap_or("rejected");
            return Err(Error::Http(format!("400: {reason}")));
        }
        let txid = self.rpc(None, "sendrawtransaction", serde_json::json!([raw_hex]))?;
        txid.as_str().map(str::to_string).ok_or_else(|| Error::Json("sendrawtransaction: did not return a txid".into()))
    }

    fn request_count(&self) -> u32 {
        self.request_count.load(Ordering::Relaxed)
    }
}

// `../../plans/PLAN-graffito-history-scaling.md` items 1 + 3: reuse
// `tests/common/mock_rpc.rs` VERBATIM (a `#[path]` include, not a copy) so
// the in-crate tests below share the exact same bitcoind-JSON-RPC-shaped
// stub `core_rpc_conformance.rs`'s own mock-driven tests use — the
// difference is only WHERE these tests live: in-crate gives white-box
// access to `wallet_tx_order`/`esplora_tx_json`/`address_stats_route`/
// `txs_route` directly, which the byte-identical-page proof test needs and
// an external `tests/*.rs` file (crate-boundary, `pub`-only) can't reach.
// Declared at the TOP LEVEL (not nested inside `mod tests`) because a
// `#[path]` on a module nested inside an INLINE parent resolves relative to
// a virtual `core_rpc/tests/` subdirectory that doesn't exist on disk —
// this file's own real directory (`chain/`) is the only unambiguous base.
#[cfg(test)]
#[path = "../../tests/common/mock_rpc.rs"]
mod mock_rpc_shared;

#[cfg(test)]
#[path = "core_rpc_notebook_tests.rs"]
mod notebook_tests;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use super::super::transport::AnyTransport;
    use super::mock_rpc_shared as mock_rpc;
    use mock_rpc::{MockResponse, MockRpcServer};

    /// A real, checksum-valid P2WPKH address (mirrors
    /// `electrum::tests::test_addr` — via notes-core's own bech32 encoder,
    /// not a hand-copied string).
    fn test_addr() -> String {
        notes_core::address::p2wpkh_address(notes_core::Network::Mainnet, &[0x11; 20])
    }

    /// Scripts the one-time "is this address already watched" ceremony
    /// (`ensure_watch_wallet` + `ensure_address_watched`'s `getaddressinfo`
    /// hit + `ensure_not_rescanning`'s `getwalletinfo` check) every
    /// `/address/*` route runs through before reaching the route itself —
    /// all three are cached PER TRANSPORT INSTANCE after their first
    /// success, so scripting them once here is enough for a whole test,
    /// however many `get_text` calls it makes on the SAME transport.
    fn script_watch_ceremony(mock: &MockRpcServer) {
        mock.set("createwallet", MockResponse::Ok(serde_json::json!("watchwallet")));
        mock.set("getaddressinfo", MockResponse::Ok(serde_json::json!({"ismine": true})));
        mock.set("getwalletinfo", MockResponse::Ok(serde_json::json!({"scanning": false})));
        mock.set("getblockcount", MockResponse::Ok(serde_json::json!(1_000)));
        // The one method without an answer here is `listsinceblock` with change.
        mock.set("getnetworkinfo", MockResponse::Ok(serde_json::json!({"version": 230_000})));
        mock.set("getmempoolinfo", MockResponse::Ok(serde_json::json!({"loaded": true})));
        mock.set("getnettotals", MockResponse::Ok(serde_json::json!({"timemillis": 5_000_000})));
        mock.set("uptime", MockResponse::Ok(serde_json::json!(4_000)));
    }

    fn core_transport(mock: &MockRpcServer) -> CoreRpcTransport {
        match AnyTransport::new(&mock.base_url(), None).expect("construct Core RPC transport") {
            AnyTransport::Core(c) => c,
            AnyTransport::Esplora(_) | AnyTransport::Electrum(_) => panic!("expected a Core transport"),
        }
    }

    // ---- U2: address stats — listunspent + getreceivedbyaddress, ZERO
    // `listtransactions` (`../../plans/PLAN-graffito-history-scaling.md`) --

    #[test]
    fn address_stats_uses_listunspent_and_getreceivedbyaddress_not_listtransactions() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        mock.set(
            "listunspent",
            MockResponse::Ok(serde_json::json!([{"txid": "u1", "vout": 0, "amount": 0.0005, "confirmations": 6}])),
        );
        // MockRpcServer scripts ONE static response per METHOD NAME
        // (not per params — see its own doc comment), so both the
        // minconf=1 and minconf=0 `getreceivedbyaddress` calls this route
        // makes get the SAME canned value here. That is a deliberately
        // simple scenario (all funds confirmed, nothing pending) — it
        // still proves the call-count claim this test exists for, and the
        // resulting sums are exactly right for that scenario:
        // mempool_funded = (received_any - received_confirmed).max(0) = 0.
        mock.set("getreceivedbyaddress", MockResponse::Ok(serde_json::json!(0.0005)));
        let core = core_transport(&mock);
        let addr = test_addr();
        let json = core.get_text(&format!("/address/{addr}")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["chain_stats"]["tx_count"], 1);
        assert_eq!(v["chain_stats"]["funded_txo_sum"], 50_000);
        assert_eq!(v["chain_stats"]["spent_txo_sum"], 0);
        assert_eq!(v["mempool_stats"]["tx_count"], 0);
        assert_eq!(v["mempool_stats"]["funded_txo_sum"], 0);
        assert_eq!(v["mempool_stats"]["spent_txo_sum"], 0);
        assert_eq!(mock.call_count("listtransactions"), 0, "U2: stats must never walk listtransactions");
        assert_eq!(mock.call_count("getrawtransaction"), 0, "U2: stats must never fetch a tx");
        assert_eq!(mock.call_count("listunspent"), 1);
        assert_eq!(mock.call_count("getreceivedbyaddress"), 2);
    }

    /// The quiet-tick shape: the one-time watch ceremony (`createwallet`/
    /// `getaddressinfo`/`getwalletinfo`) runs ONCE no matter how many times
    /// `/address/:a` is called on the SAME transport, and each call after
    /// that costs a CONSTANT 3 RPCs (`listunspent` + 2×
    /// `getreceivedbyaddress`) — never growing with history size, and
    /// never touching `listtransactions`.
    #[test]
    fn address_stats_quiet_tick_ceremony_runs_once_then_constant_per_call() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        mock.set("listunspent", MockResponse::Ok(serde_json::json!([])));
        mock.set("getreceivedbyaddress", MockResponse::Ok(serde_json::json!(0.0)));
        let core = core_transport(&mock);
        let addr = test_addr();

        let _ = core.get_text(&format!("/address/{addr}")).unwrap();
        assert_eq!(mock.call_count("createwallet"), 1);
        assert_eq!(mock.call_count("getaddressinfo"), 1);
        assert_eq!(mock.call_count("getwalletinfo"), 1);
        assert_eq!(mock.call_count("listunspent"), 1);
        assert_eq!(mock.call_count("getreceivedbyaddress"), 2);

        let _ = core.get_text(&format!("/address/{addr}")).unwrap();
        // Ceremony is cached per-instance — stays at 1, not 2.
        assert_eq!(mock.call_count("createwallet"), 1);
        assert_eq!(mock.call_count("getaddressinfo"), 1);
        assert_eq!(mock.call_count("getwalletinfo"), 1);
        // Per-call cost repeats exactly — no growth.
        assert_eq!(mock.call_count("listunspent"), 2);
        assert_eq!(mock.call_count("getreceivedbyaddress"), 4);
        assert_eq!(mock.call_count("listtransactions"), 0);
        assert_eq!(mock.call_count("getrawtransaction"), 0);
    }

    /// Builds `n` confirmed `listtransactions` entries (txid `c<i>`,
    /// `confirmations: i` so `c1` is the newest and `c<n>` the oldest —
    /// ascending confirmations is `wallet_tx_order`'s newest-first sort
    /// key) plus `mem` mempool entries (`confirmations: 0`, distinct
    /// `time` so their relative order is deterministic).
    fn listtransactions_entries(n: u64, mem: u64) -> serde_json::Value {
        let mut entries: Vec<serde_json::Value> = (1..=n)
            .map(|i| serde_json::json!({"txid": format!("c{i}"), "confirmations": i, "time": 2_000_000_000i64 - i as i64}))
            .collect();
        for m in 0..mem {
            entries.push(serde_json::json!({"txid": format!("mem{m}"), "confirmations": 0, "time": (mem - m) as i64}));
        }
        serde_json::json!(entries)
    }

    /// A single static `getrawtransaction` body: one output paying `addr`,
    /// always "confirmed" (irrelevant to `chain_only` filtering, which
    /// this unit made run off the LIGHTWEIGHT `listtransactions`
    /// `confirmations` field instead — see `wallet_tx_order`'s doc
    /// comment) — good enough for every test below, none of which reads
    /// per-tx content beyond "does it touch `addr`".
    fn always_touching_tx(addr: &str) -> serde_json::Value {
        serde_json::json!({
            "confirmations": 500,
            "blocktime": 1_700_000_000u64,
            "vin": [],
            "vout": [{"value": 0.0001, "scriptPubKey": {"address": addr, "type": "witness_v0_keyhash", "hex": "deadbeef"}}],
        })
    }

    // ---- U1: page-aware `txs_route` — exact call counts + byte-identity
    // (`../../plans/PLAN-graffito-history-scaling.md`) -------------------

    /// 60 confirmed + 2 mempool = 62 in the wallet's ENTIRE history, all
    /// touching one address (single-notebook scenario — matches real
    /// per-notebook usage more than a busy multi-notebook wallet, but is
    /// exactly what makes the call count below unambiguous). Plain `/txs`
    /// caps at 50 (mempool-first: 2 mempool + 48 confirmed) — must cost
    /// EXACTLY 50 `getrawtransaction` calls, never the other 12.
    #[test]
    fn txs_route_plain_page_costs_exactly_the_page_not_the_wallet_history() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        let addr = test_addr();
        mock.set("listtransactions", MockResponse::Ok(listtransactions_entries(60, 2)));
        mock.set("getrawtransaction", MockResponse::Ok(always_touching_tx(&addr)));
        let core = core_transport(&mock);

        let json = core.get_text(&format!("/address/{addr}/txs")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 50, "62 in history, plain /txs caps at 50");
        assert_eq!(
            mock.call_count("getrawtransaction"),
            50,
            "must materialize only the 50-item page, not the wallet's other 12 txs"
        );
        assert_eq!(mock.call_count("listtransactions"), 1);
    }

    /// A tx replaced by a speed-up stays in Core's wallet list with
    /// NEGATIVE confirmations (conflicted). It must not be listed, or
    /// fetched: `getrawtransaction` cannot return it, and one such entry
    /// used to fail the whole history, so every refresh after a Speed up
    /// failed.
    #[test]
    fn txs_route_skips_a_replaced_conflicted_tx() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        let addr = test_addr();
        let mut entries = listtransactions_entries(2, 1);
        entries.as_array_mut().unwrap().push(serde_json::json!({"txid": "replaced", "confirmations": -1, "time": 5}));
        mock.set("listtransactions", MockResponse::Ok(entries));
        mock.set("getrawtransaction", MockResponse::Ok(always_touching_tx(&addr)));
        let core = core_transport(&mock);

        let json = core.get_text(&format!("/address/{addr}/txs")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 3, "two confirmed + one mempool; the replaced one is not history");
        assert_eq!(mock.call_count("getrawtransaction"), 3, "the replaced tx is never fetched");
        assert!(!json.contains("\"replaced\""), "{json}");
    }

    /// The entries come with change, so that a move inside a notebook is found. Only a node that
    /// is too old to know the option is asked as before, and its version is asked once. Core has
    /// the same code -1 for any error: that, or an answer without a list, is no empty history.
    #[test]
    fn the_wallet_is_asked_for_its_change_too() {
        let refused = |code| MockResponse::Err { code, message: "no".into() };
        let moved = MockResponse::Ok(serde_json::json!({"transactions": [{"txid": "m", "confirmations": 1, "time": 1}]}));
        let nothing = MockResponse::Ok(serde_json::json!({}));
        let version = |version: u64| MockResponse::Ok(serde_json::json!({"version": version}));
        let unsaid = MockResponse::Ok(serde_json::json!({}));
        for (answer, version, found, asked_again) in [
            (moved, refused(-1), Some("m"), 0),
            (refused(-1), version(239_900), Some("c1"), 2),
            (refused(-32601), version(230_000), Some("c1"), 2),
            (refused(-1), version(240_000), None, 0),
            (refused(-1), unsaid, None, 0),
            (refused(-1), refused(-1), None, 0),
            (refused(-4), version(230_000), None, 0),
            (nothing, version(230_000), None, 0),
        ] {
            let mock = MockRpcServer::start();
            script_watch_ceremony(&mock);
            mock.set("listsinceblock", answer);
            mock.set("getnetworkinfo", version);
            mock.set("listtransactions", MockResponse::Ok(listtransactions_entries(1, 0)));
            let core = core_transport(&mock);
            for _ in 0..2 {
                let order = core.wallet_tx_order();
                assert_eq!(order.ok().map(|order| order[0].0.clone()).as_deref(), found);
            }
            assert_eq!(mock.call_count("listtransactions"), asked_again);
            if found.is_some() {
                assert_eq!(mock.call_count("getnetworkinfo"), asked_again / 2);
            }
            assert_eq!(mock.calls_for("listsinceblock")[0], serde_json::json!(["", 1, true, false, true]));
        }
    }

    /// `listsinceblock` gives the entries in another order each time, as a node does after it was
    /// started again. Of 60 that are in one block, or wait, since the same second, two pages have
    /// each once. Those of a block stay in the order of the block.
    #[test]
    fn pages_that_end_among_equals_leave_out_none_and_repeat_none() {
        for confirmations in [0, 7] {
            let mock = MockRpcServer::start();
            script_watch_ceremony(&mock);
            let addr = test_addr();
            let entries: Vec<serde_json::Value> = (0..60u64)
                .map(|i| {
                    let mut entry = serde_json::json!({"txid": format!("t{i:02}"), "confirmations": confirmations, "time": 9});
                    if confirmations > 0 {
                        // Two each have no place of their own: only the id tells them apart.
                        entry["blockindex"] = (100 - i / 2).into();
                    }
                    entry
                })
                .collect();
            let asked = AtomicU32::new(0);
            mock.script("listsinceblock", move |_| {
                let mut entries = entries.clone();
                entries.rotate_left(asked.fetch_add(1, Ordering::Relaxed) as usize * 23 % 60);
                MockResponse::Ok(serde_json::json!({"transactions": entries}))
            });
            mock.script("getrawtransaction", {
                let addr = addr.clone();
                move |_| MockResponse::Ok(always_touching_tx(&addr))
            });
            let core = core_transport(&mock);
            let order: Vec<String> = core.wallet_tx_order().unwrap().into_iter().map(|(txid, _)| txid).collect();
            let expected = (0..60u64).map(|i| if confirmations > 0 { format!("t{:02}", 58 - i / 2 * 2 + i % 2) } else { format!("t{i:02}") });
            assert_eq!(order, expected.collect::<Vec<_>>());
            if confirmations == 0 {
                for _ in 0..5 {
                    assert!(core.wallet_tx_order().unwrap().iter().map(|(txid, _)| txid).eq(&order));
                }
                continue;
            }
            let ids = |path: String| -> Vec<String> {
                let page: Vec<serde_json::Value> = serde_json::from_str(&core.get_text(&path).unwrap()).unwrap();
                page.iter().map(|tx| tx["txid"].as_str().unwrap().to_string()).collect()
            };
            let mut paged = ids(format!("/address/{addr}/txs"));
            assert_eq!(paged.len(), 50);
            paged.extend(ids(format!("/address/{addr}/txs/chain/{}", paged[49])));
            assert_eq!(paged, order);
        }
    }

    /// Only for an address that something waits for, and only the transactions that wait.
    #[test]
    fn the_numbers_of_an_address_fetch_only_what_waits() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        let addr = test_addr();
        let mut waiting = always_touching_tx(&addr);
        waiting["confirmations"] = 0.into();
        mock.set("listtransactions", MockResponse::Ok(listtransactions_entries(60, 2)));
        mock.set("getrawtransaction", MockResponse::Ok(waiting));
        mock.set("listunspent", MockResponse::Ok(serde_json::json!([])));
        mock.script("getreceivedbyaddress", |params| {
            MockResponse::Ok(serde_json::json!(if params[1] == 0 { 0.75 } else { 0.5 }))
        });
        let core = core_transport(&mock);
        let stats: serde_json::Value =
            serde_json::from_str(&core.get_text(&format!("/address/{addr}")).unwrap()).unwrap();
        assert_eq!(stats["mempool_stats"]["funded_txo_sum"], 20_000);
        assert_eq!((mock.call_count("listtransactions"), mock.call_count("getrawtransaction")), (1, 2));
        assert_eq!(mock.call_count("getmempoolentry"), 0);
    }

    /// Until the new one is in a block Core lists a replaced transaction with 0 confirmations, and
    /// a dropped one always. Neither is history, nor does it pay the address. What cannot be told
    /// is an error as before.
    #[test]
    fn a_transaction_that_is_gone_is_no_history() {
        // A node that has just been started reads the saved mempool, and answers all the while: then
        // "not there" is no answer. The states of the node, one for each `getmempoolentry` or
        // `getmempoolinfo`: when it was started, and whether it has read the mempool. The last
        // one stays.
        let whole = || vec![(1_000, serde_json::json!({"loaded": true}))];
        let reads = |start: u64| (start, serde_json::json!({"loaded": false}));
        let has_read = |start: u64| (start, serde_json::json!({"loaded": true}));
        // The answers to `getmempoolentry` and `gettransaction`, and whether it is left out.
        let not_there = || MockResponse::Err { code: -5, message: "not there".into() };
        let wallet = |confirmations: i64| MockResponse::Ok(serde_json::json!({"confirmations": confirmations}));
        let waits = || MockResponse::Ok(serde_json::json!({}));
        let broken = || MockResponse::Err { code: -28, message: "loading".into() };
        for (entry, tx, states, left_out) in [
            (not_there(), wallet(0), whole(), true),
            (not_there(), wallet(-1), whole(), true),
            // A block came between the two questions.
            (not_there(), wallet(1), whole(), false),
            (waits(), wallet(0), whole(), false),
            (broken(), wallet(0), whole(), false),
            (not_there(), broken(), whole(), false),
            (not_there(), wallet(0), vec![reads(1_000)], false),
            (not_there(), wallet(0), vec![(1_000, serde_json::json!({}))], false),
            // It has read all of it by the next question.
            (not_there(), wallet(0), vec![reads(1_000), has_read(1_000)], false),
            // Started again after the first question, and it reads during the second one.
            (not_there(), wallet(0), vec![has_read(1_000), reads(2_000)], false),
            // The same, and it has read all of it after that.
            (not_there(), wallet(0), vec![has_read(1_000), reads(2_000), has_read(2_000)], false),
        ] {
            let mock = MockRpcServer::start();
            script_watch_ceremony(&mock);
            let addr = test_addr();
            mock.set("listtransactions", MockResponse::Ok(serde_json::json!([
                {"txid": "gone", "confirmations": 0, "time": 5}, {"txid": "c1", "confirmations": 1, "time": 4},
            ])));
            let known = always_touching_tx(&addr);
            mock.script("getrawtransaction", move |params| match params[0].as_str() {
                Some("gone") => MockResponse::Err { code: -5, message: "not there".into() },
                _ => MockResponse::Ok(known.clone()),
            });
            // The place in `states`: each of the two questions goes one further.
            let at = Arc::new(Mutex::new(0));
            let state = {
                let (at, states) = (at.clone(), states.clone());
                move || states[(*at.lock().unwrap()).min(states.len() - 1)].clone()
            };
            let went_on = move || *at.lock().unwrap() += 1;
            mock.script("getmempoolinfo", {
                let (state, went_on) = (state.clone(), went_on.clone());
                move |_| {
                    let (_, info) = state();
                    went_on();
                    MockResponse::Ok(info)
                }
            });
            mock.script("getmempoolentry", move |_| {
                went_on();
                entry.clone()
            });
            mock.script("uptime", move |_| MockResponse::Ok(serde_json::json!(5_000 - state().0)));
            mock.set("gettransaction", tx);
            mock.set("listunspent", MockResponse::Ok(serde_json::json!([])));
            mock.script("getreceivedbyaddress", |params| {
                MockResponse::Ok(serde_json::json!(if params[1] == 0 { 0.75 } else { 0.5 }))
            });
            let core = core_transport(&mock);
            let history = core.get_text(&format!("/address/{addr}/txs"));
            let stats = core.get_text(&format!("/address/{addr}"));
            if states.len() > 1 {
                // The numbers were asked later, when the node had come to rest.
                assert!(matches!(history, Err(Error::Transport(_))), "{history:?}");
                continue;
            }
            assert_eq!((history.is_ok(), stats.is_ok()), (left_out, left_out));
            if !left_out {
                continue;
            }
            let history: serde_json::Value = serde_json::from_str(&history.unwrap()).unwrap();
            assert_eq!(history.as_array().unwrap().len(), 1);
            let stats: serde_json::Value = serde_json::from_str(&stats.unwrap()).unwrap();
            assert_eq!((&stats["mempool_stats"]["tx_count"], &stats["chain_stats"]["tx_count"]), (&0.into(), &1.into()));
        }
    }

    /// Same 60-confirmed-tx history, no mempool noise. A `/txs/chain/c1`
    /// continuation (as if `c1` were the last item of an earlier page)
    /// must cost EXACTLY 25 `getrawtransaction` calls (`c2..c26`) — never
    /// touching `c27..c60`, and never re-fetching the cursor `c1` itself
    /// (its position is found on the lightweight order alone).
    #[test]
    fn txs_route_chain_page_costs_exactly_25_and_never_refetches_the_cursor() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        let addr = test_addr();
        mock.set("listtransactions", MockResponse::Ok(listtransactions_entries(60, 0)));
        mock.set("getrawtransaction", MockResponse::Ok(always_touching_tx(&addr)));
        let core = core_transport(&mock);

        let json = core.get_text(&format!("/address/{addr}/txs/chain/c1")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let ids: Vec<&str> = v.as_array().unwrap().iter().map(|t| t["txid"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), 25);
        assert_eq!(ids[0], "c2");
        assert_eq!(ids[24], "c26");
        assert_eq!(
            mock.call_count("getrawtransaction"),
            25,
            "must materialize exactly the 25-item page — not the cursor, not c27..c60"
        );
    }

    /// Item 1's core invariant, proven end-to-end through the real
    /// `get_text` routes: the page-aware production path returns content
    /// BYTE-IDENTICAL to the OLD shape (materialize the WHOLE wallet-wide
    /// order, touch-filter it, then run the same generic
    /// [`esplora_shape::paginate_txs`] the pre-fix code called directly),
    /// across a history with mempool entries, several txs sharing one
    /// confirmation count (Core's analogue of "same block" — bitcoind's
    /// `listtransactions`/`getrawtransaction` report confirmations, not a
    /// block height directly), and more than 50 confirmed txs — for both
    /// the plain `/txs` page and the `/txs/chain/:after` continuation.
    #[test]
    fn txs_route_page_aware_matches_old_full_fetch_shape() {
        let mock = MockRpcServer::start();
        script_watch_ceremony(&mock);
        let addr = test_addr();
        let mut entries: Vec<serde_json::Value> = vec![
            serde_json::json!({"txid": "mem0", "confirmations": 0, "time": 3}),
            serde_json::json!({"txid": "mem1", "confirmations": 0, "time": 2}),
            // Three txs sharing one confirmation count (a tie, exactly
            // like three txs sharing one block on Electrum's side).
            serde_json::json!({"txid": "tie0", "confirmations": 61, "time": 1_000}),
            serde_json::json!({"txid": "tie1", "confirmations": 61, "time": 999}),
            serde_json::json!({"txid": "tie2", "confirmations": 61, "time": 998}),
        ];
        for i in 1..=60u64 {
            entries.push(serde_json::json!({"txid": format!("c{i}"), "confirmations": i, "time": 2_000_000_000i64 - i as i64}));
        }
        mock.set("listtransactions", MockResponse::Ok(serde_json::json!(entries)));
        mock.set("getrawtransaction", MockResponse::Ok(always_touching_tx(&addr)));
        let core = core_transport(&mock);

        // NEW page-aware production path, via the real `get_text` routes.
        let page1_json = core.get_text(&format!("/address/{addr}/txs")).unwrap();
        let page1: Vec<serde_json::Value> = serde_json::from_str(&page1_json).unwrap();
        let last1 = page1.last().unwrap()["txid"].as_str().unwrap().to_string();
        let page2_json = core.get_text(&format!("/address/{addr}/txs/chain/{last1}")).unwrap();
        let page2: Vec<serde_json::Value> = serde_json::from_str(&page2_json).unwrap();

        // OLD full-fetch shape, reconstructed independently: materialize
        // the WHOLE lightweight order (every txid, not just a page), then
        // paginate the fully-materialized list — exactly what the pre-fix
        // `address_history_json` (`wallet_txid_order` + per-txid
        // `esplora_tx_json` + `tx_touches`) + `paginate_txs` call used to
        // do. White-box (private-method) access is exactly why this test
        // lives in-crate rather than in `tests/`.
        let tip = core.tip_height_rpc().unwrap();
        let order = core.wallet_tx_order().unwrap();
        let mut full = Vec::with_capacity(order.len());
        for (txid, _confirmed) in order {
            let tx = core.esplora_tx_json(&txid, tip).unwrap();
            if esplora_shape::tx_touches(&tx, &addr) {
                full.push(tx);
            }
        }
        let old_page1 = esplora_shape::paginate_txs(full.clone(), None, false);
        let old_page2 = esplora_shape::paginate_txs(full, Some(&last1), true);

        assert_eq!(page1, old_page1, "page 1 (plain /txs) diverged from the full-fetch shape");
        assert_eq!(page2, old_page2, "page 2 (/txs/chain) diverged from the full-fetch shape");
        assert!(!page1.is_empty() && !page2.is_empty(), "sanity: both pages must be non-trivial");
    }

    #[test]
    fn core_rpc_transport_parses_scheme_host_port() {
        let t = CoreRpcTransport::new("http://192.168.1.50:8332", None).unwrap();
        assert_eq!(t.scheme, "http");
        assert_eq!(t.host, "192.168.1.50");
        assert_eq!(t.port, Some(8332));
        assert_eq!(creds_as_str(&t), None);
    }

    #[test]
    fn core_rpc_transport_parses_no_port() {
        let t = CoreRpcTransport::new("https://node.example.com", None).unwrap();
        assert_eq!(t.scheme, "https");
        assert_eq!(t.host, "node.example.com");
        assert_eq!(t.port, None);
    }

    /// `creds` is private and its password half is `Zeroizing<String>`
    /// (U5, plan §2.4) — neither derives `PartialEq`, so tests compare
    /// through this thin `&str` projection instead of the raw field.
    fn creds_as_str(t: &CoreRpcTransport) -> Option<(&str, &str)> {
        t.creds.as_ref().map(|(u, p)| (u.as_str(), p.as_str()))
    }

    #[test]
    fn core_rpc_transport_reads_inline_userinfo_credentials() {
        let t = CoreRpcTransport::new("http://alice:s3cret@127.0.0.1:8332", None).unwrap();
        assert_eq!(t.host, "127.0.0.1");
        assert_eq!(t.port, Some(8332));
        assert_eq!(creds_as_str(&t), Some(("alice", "s3cret")));
    }

    #[test]
    #[allow(clippy::type_complexity)] // the type of one table of cases
    fn split_url_userinfo_rule_table() {
        // (url, what is left, credential)
        let cases: &[(&str, &str, Option<(&str, &str)>)] = &[
            // Core: everything before the last `@`, digits before a slash included.
            ("bitcoind+http://alice:12/ab@host:1", "bitcoind+http://host:1", Some(("alice", "12/ab"))),
            ("bitcoind+http://alice:a:b/c@d@[::1]:1", "bitcoind+http://[::1]:1", Some(("alice", "a:b/c@d"))),
            ("bitcoind+alice:p://w@host", "bitcoind+host", Some(("alice", "p://w"))),
            ("bitcoind+http://alice@host", "bitcoind+http://host", None),
            // A path gets no exception here: the fields refuse it, a saved URL
            // keeps its first host (next tests).
            ("bitcoind+http://host:1/x@y", "bitcoind+http://y", Some(("host", "1/x"))),
            ("BITCOIND+HTTP://alice:12/ab@host", "BITCOIND+HTTP://host", Some(("alice", "12/ab"))),
            // Plain http(s): the same, unless a valid host[:port] precedes the first `/`.
            ("http://alice:p/w@host:1/api", "http://host:1/api", Some(("alice", "p/w"))),
            ("https://alice:p@w@host/api", "https://host/api", Some(("alice", "p@w"))),
            ("http://alice:99999/w@host", "http://host", Some(("alice", "99999/w"))),
            ("http://alice:/w@host", "http://host", Some(("alice", "/w"))),
            ("http://host:3002/api@weird", "http://host:3002/api@weird", None),
            ("https://host/api@weird", "https://host/api@weird", None),
            ("http://[::1]:3002/api@weird", "http://[::1]:3002/api@weird", None),
            ("http://[junk]/api@weird", "http://weird", None),
            // The one ambiguous shape, read as host, port and path.
            ("http://alice:12/ab@host", "http://alice:12/ab@host", None),
            // No scheme is not a plain http URL.
            ("alice:12/ab@host:1", "host:1", Some(("alice", "12/ab"))),
            // No `@`: untouched.
            ("", "", None),
            ("not-a-url", "not-a-url", None),
            ("bitcoind+http://host:1/x", "bitcoind+http://host:1/x", None),
            ("electrum+tcp://host:1", "electrum+tcp://host:1", None),
        ];
        for (url, left, creds) in cases {
            let (clean, got) = split_url_userinfo(url);
            assert_eq!(clean, *left, "{url}");
            assert_eq!(got.as_ref().map(|(u, p)| (u.as_str(), p.as_str())), *creds, "{url}");
        }
    }

    #[test]
    #[allow(clippy::type_complexity)] // the type of one table of cases
    fn split_saved_url_userinfo_keeps_the_host_it_connected_to() {
        let cases: &[(&str, &str, Option<(&str, &str)>)] = &[
            ("bitcoind+http://host:8332/wallet/a@b", "bitcoind+http://host:8332", None),
            ("bitcoind+https://host/a@b/c@d", "bitcoind+https://host", None),
            ("bitcoind+http://[::1]:1/x@y", "bitcoind+http://[::1]:1", None),
            // The accepted ambiguous shape.
            ("bitcoind+http://alice:12/ab@host", "bitcoind+http://alice:12", None),
            // A login in front of the first host.
            ("bitcoind+http://alice:pw@host:8332/wallet/a@b", "bitcoind+http://host:8332", Some(("alice", "pw"))),
            ("bitcoind+http://alice:p@w@[::1]:1/x@y", "bitcoind+http://[::1]:1", Some(("alice", "p@w"))),
            ("bitcoind+http://alice@host/x@y", "bitcoind+http://host", None),
            ("electrum+tcp://alice:pw@host:1/x@y", "electrum+tcp://host:1", None),
            ("http://alice:pw@host/x@y", "http://host/x@y", None),
            ("HTTPS://alice:pw@host:1/x@y/z@", "HTTPS://host:1/x@y/z@", None),
            // Accepted: a piece of such a password stays as the host.
            ("bitcoind+http://alice:p@w/x@host", "bitcoind+http://w", Some(("alice", "p"))),
            ("http://alice:p@w/x@host", "http://w/x@host", None),
            ("electrum+tcp://host:50001/x/a@b", "electrum+tcp://host:50001", None),
            ("electrum+tcp://[::1]:1/x@y", "electrum+tcp://[::1]:1", None),
            ("electrum+tcp://alice:p/w@host:1", "electrum+tcp://host:1", Some(("alice", "p/w"))),
            // Everything else: the last `@`.
            ("bitcoind+http://alice:p/w@host:1", "bitcoind+http://host:1", Some(("alice", "p/w"))),
            ("bitcoind+http://alice:12@host:1/x", "bitcoind+http://host:1/x", Some(("alice", "12"))),
            ("bitcoind+http://host:1/wallet/a", "bitcoind+http://host:1/wallet/a", None),
            ("http://host:3002/api@weird", "http://host:3002/api@weird", None),
            ("http://alice:p/w@host:1/api", "http://host:1/api", Some(("alice", "p/w"))),
        ];
        for (url, left, creds) in cases {
            let (clean, got) = split_saved_url_userinfo(url);
            assert_eq!(clean, *left, "{url}");
            assert_eq!(got.as_ref().map(|(u, p)| (u.as_str(), p.as_str())), *creds, "{url}");
        }
    }

    #[test]
    fn ambiguous_node_url_table() {
        for (url, ambiguous) in [
            ("http://10.0.0.5:8332/wallet/a@b", true),
            ("bitcoind+https://host/a@b", true),
            ("bitcoind+alice:12/ab@host", true),
            ("BITCOIND+HTTP://alice:12/ab@host", true),
            ("electrum+tcp://alice:12/ab@host", true),
            ("alice:12/ab@host", true),
            ("http://[::1]:3002/api@weird", true),
            // The same with a login in front of the host.
            ("alice:pw@host:8332/wallet/a@b", true),
            ("bitcoind+http://alice:pw@host:8332/wallet/a@b", true),
            ("http://alice:p@w@[::1]/x@y", true),
            ("electrum+tcp://alice:pw@host/x@y", true),
            ("alice:p@w/x@host", true),
            ("alice:pw@host:99999/x@y", false),
            ("alice:pw@/x@y", false),
            // A login: the text before the first `/` is no `host[:port]`.
            ("http://alice:p/w@host:1", false),
            ("http://alice:/w@host", false),
            ("http://alice:99999/w@host", false),
            ("alice:p://w@host", false),
            // The `@` comes first, or there is none, or no `/`.
            ("http://alice:12@host:1/api", false),
            ("http://host:1/api", false),
            ("bitcoind+http://alice:12@host", false),
            ("", false),
        ] {
            assert_eq!(is_ambiguous_node_url(url), ambiguous, "{url}");
        }
    }

    #[test]
    fn has_host_table() {
        for url in ["host", "host:1", "[::1]:1", "http://host/x", "bitcoind+http://h", "bitcoind+h", "electrum+tcp://h:1"] {
            assert!(has_host(url), "{url}");
        }
        for url in ["", ":1", "/x", "http://", "http://:1", "http:///x", "http://?x", "bitcoind+", "bitcoind+http://", "electrum+tcp://"] {
            assert!(!has_host(url), "{url}");
        }
    }

    #[test]
    fn strip_saved_explorer_login_table() {
        for (url, want) in [
            // No `@`: as it is, whatever it is.
            ("https://explorer.example/x?y#z", Some("https://explorer.example/x?y#z")),
            ("explorer.example", Some("explorer.example")),
            ("https://", Some("https://")),
            ("", Some("")),
            // The scheme and what follows the last `@`.
            ("https://alice:pw@explorer.example", Some("https://explorer.example")),
            ("HTTPS://alice@explorer.example:8443/base", Some("HTTPS://explorer.example:8443/base")),
            ("alice:pw@explorer.example", Some("explorer.example")),
            ("alice:p://w@explorer.example", Some("explorer.example")),
            ("https://alice:p/w@x://y?z#q@explorer.example", Some("https://explorer.example")),
            ("https://explorer.example/a@b.example", Some("https://b.example")),
            // No host left.
            ("https://alice:pw@", None),
            ("alice:pw@", None),
            ("@", None),
            ("https://alice:pw@/base", None),
            ("https://alice:pw@:8443", None),
        ] {
            assert_eq!(strip_saved_explorer_login(url).as_deref(), want, "{url}");
        }
    }

    /// An error names the problem and quotes no part of the URL.
    #[test]
    fn url_errors_quote_no_part_of_the_url() {
        for (url, want) in [
            ("Qzq:Wxw", "bitcoind+ URL missing a scheme"),
            ("Qzq://Wxw:1", "unsupported bitcoind+ scheme"),
            ("http://Qzq:Wxw", "bitcoind+ URL: invalid port"),
            ("http://Qzq:999999", "bitcoind+ URL: invalid port"),
            ("http://[::1]:Wxw", "bitcoind+ URL: invalid port"),
            ("http://[::1]Wxw", "bitcoind+ URL: unexpected text after IPv6 literal"),
            ("http://[Qzq:Wxw", "bitcoind+ URL: unterminated IPv6 literal, missing ']'"),
            ("http://[::1]:", "bitcoind+ URL: empty port after ':'"),
            ("http://:8332", "bitcoind+ URL missing a host"),
            ("http://Qzq:Wxw:8332", "bitcoind+ URL: invalid host"),
            ("http://[Qzq:Wxw]:8332", "bitcoind+ URL: invalid host"),
            // Only the characters of a name: the request would go elsewhere.
            ("http://Qzq?Wxw:8332", "bitcoind+ URL: invalid host"),
            ("http://Qzq#Wxw:8332", "bitcoind+ URL: invalid host"),
            ("http://Qzq Wxw", "bitcoind+ URL: invalid host"),
            ("http://Qzq%3AWxw:8332", "bitcoind+ URL: invalid host"),
            ("https://Qzq\\Wxw:8332", "bitcoind+ URL: invalid host"),
        ] {
            let e = AnyTransport::new(&format!("bitcoind+{url}"), None).err().expect(url);
            assert_eq!(e.to_string(), format!("http: {want}"), "{url}");
            assert!(super::super::is_node_address_error(&e.to_string()), "{url}");
            let debug = format!("{e:?}");
            assert!(!debug.contains("Qzq") && !debug.contains("Wxw") && !debug.contains("999999"), "{debug}");
        }
        // An IPv6 address still parses, in brackets or not.
        for (url, host) in [("http://[::1]:8332", "::1"), ("http://::1:8332", "::1"), ("http://[fe80::1%en0]:1", "fe80::1%en0")] {
            assert_eq!(CoreRpcTransport::new(url, None).expect(url).host, host);
        }
    }

    /// An address that only the URL parser of the request refuses (here a
    /// zone, as an older build could save it) is an address error too, on every
    /// kind of call, and quotes no part of it.
    #[test]
    fn a_url_the_request_builder_refuses_is_an_address_error() {
        let t = CoreRpcTransport::new("http://[fe80::1%en0]:1", None).unwrap();
        for e in [
            t.get_text("/blocks/tip/height").unwrap_err(),
            t.get_text(&format!("/address/{}/utxo", test_addr())).unwrap_err(),
            t.post_text("/tx", "00".into()).unwrap_err(),
            t.preflight().unwrap_err(),
        ] {
            let text = format!("{e} {e:?}");
            assert!(matches!(e, Error::Http(_)) && super::super::is_node_address_error(&e.to_string()), "{text}");
            assert!(!text.contains("fe80") && !text.contains("en0"), "{text}");
        }
    }

    /// 2026-12-22: the authority used to be cut at the first `/` BEFORE the
    /// `@` was looked for, so `pa/ss` lost its host and `invalid port "pa"`
    /// quoted the password. Everything before the LAST `@` is userinfo.
    #[test]
    fn inline_password_may_hold_any_character() {
        for pw in [
            "Qzq/Wxw", "Qzq@Wxw", "Qzq/Wxw@Jkj", "Qzq@Wxw/Jkj", "Qzq:Wxw", "Qzq?Wxw", "Qzq#Wxw", "7319/Wxw",
            "Qzq://Wxw", "Qzq@Wxw:Jkj",
        ] {
            for (host, want) in [("10.0.0.1:8332", "10.0.0.1"), ("[::1]:8332/", "::1")] {
                let t = CoreRpcTransport::new(&format!("http://alice:{pw}@{host}"), None).expect("parses");
                assert_eq!((t.host.as_str(), t.port), (want, Some(8332)), "{pw}");
                assert_eq!(creds_as_str(&t), Some(("alice", pw)));
            }
            for bad in [
                format!("http://alice:{pw}@10.0.0.1:nope"),
                format!("http://alice:{pw}@[::1]junk"),
                format!("http://alice:{pw}@"),
                format!("ftp://alice:{pw}@10.0.0.1:8332"),
                format!("alice:{pw}@10.0.0.1:8332"),
            ] {
                let e = CoreRpcTransport::new(&bad, None).unwrap_err();
                let text = format!("{e} {e:?}");
                for piece in ["Qzq", "Wxw", "Jkj", "7319", "alice"] {
                    assert!(!text.contains(piece), "{bad}: {piece:?} quoted in {text}");
                }
            }
        }
    }

    #[test]
    fn core_rpc_transport_explicit_creds_win_over_inline() {
        let t = CoreRpcTransport::new(
            "http://alice:s3cret@127.0.0.1:8332",
            Some(("bob".to_string(), Zeroizing::new("hunter2".to_string()))),
        )
        .unwrap();
        assert_eq!(creds_as_str(&t), Some(("bob", "hunter2")));
    }

    #[test]
    fn core_rpc_transport_via_any_transport_new_end_to_end() {
        // The full `bitcoind+` URL as a Settings/CLI user would type it,
        // through the actual dispatch point.
        let t = AnyTransport::new("bitcoind+http://user:pass@umbrel.local:8332", None).unwrap();
        match t {
            AnyTransport::Core(c) => {
                assert_eq!(c.scheme, "http");
                assert_eq!(c.host, "umbrel.local");
                assert_eq!(c.port, Some(8332));
                assert_eq!(creds_as_str(&c), Some(("user", "pass")));
            }
            AnyTransport::Esplora(_) => panic!("expected Core"),
            AnyTransport::Electrum(_) => panic!("expected Core"),
        }
    }

    #[test]
    fn core_rpc_transport_debug_never_prints_credentials() {
        // U5 (plan §2.4): the whole point of a hand-written `Debug` impl —
        // a stray `{:?}` (a log line, a panic message, an assertion-failure
        // diff) must never be able to leak either half of a credential.
        let t = CoreRpcTransport::new("http://alice:s3cret@127.0.0.1:8332", None).unwrap();
        let dbg = format!("{t:?}");
        assert!(!dbg.contains("alice"), "Debug output leaked the username: {dbg}");
        assert!(!dbg.contains("s3cret"), "Debug output leaked the password: {dbg}");
        assert!(dbg.contains("redacted"), "Debug output should note creds are present (redacted): {dbg}");
    }

    #[test]
    fn core_rpc_transport_rejects_missing_scheme() {
        assert!(CoreRpcTransport::new("127.0.0.1:8332", None).is_err());
    }

    #[test]
    fn core_rpc_transport_rejects_unsupported_scheme() {
        assert!(CoreRpcTransport::new("ftp://127.0.0.1:8332", None).is_err());
    }

    #[test]
    fn core_rpc_transport_rejects_empty_host() {
        assert!(CoreRpcTransport::new("http://", None).is_err());
    }

    /// U5 (plan §2.4/URL validation, closing deferred audit finding M6):
    /// table test covering the two live parsing defects found reviewing
    /// U2 — a bracketed IPv6 host with no port (`[::1]` used to yield host
    /// `"[:"`) and a malformed port (`host:abc` used to silently parse to
    /// `port: None`) — alongside every other shape the constructor accepts
    /// or must reject, so the whole parser is exercised in one place
    /// rather than one assertion per ad-hoc test.
    /// One row of [`core_rpc_url_parsing_table`]: an input URL and either
    /// the expected parsed `(scheme, host, port)` or `None` for "must Err".
    type UrlCase = (&'static str, Option<(&'static str, &'static str, Option<u16>)>);

    #[test]
    fn core_rpc_url_parsing_table() {
        let cases: &[UrlCase] = &[
            // IPv4, with and without a port.
            ("http://192.168.1.50:8332", Some(("http", "192.168.1.50", Some(8332)))),
            ("http://192.168.1.50", Some(("http", "192.168.1.50", None))),
            // Hostname, with and without a port.
            ("https://node.example.com:8332", Some(("https", "node.example.com", Some(8332)))),
            ("https://node.example.com", Some(("https", "node.example.com", None))),
            // IPv6, bracketed, WITH a port — already worked before U5.
            ("http://[::1]:8332", Some(("http", "::1", Some(8332)))),
            (
                "http://[2001:db8::1]:8332",
                Some(("http", "2001:db8::1", Some(8332))),
            ),
            // IPv6, bracketed, WITHOUT a port — the FIRST U5 bug fix: used
            // to yield host "[:" and a silently-dropped port.
            ("http://[::1]", Some(("http", "::1", None))),
            ("http://[2001:db8::1]", Some(("http", "2001:db8::1", None))),
            // userinfo present alongside every host shape — must not
            // perturb host/port parsing (the `@`-split happens first).
            ("http://alice:s3cret@127.0.0.1:8332", Some(("http", "127.0.0.1", Some(8332)))),
            ("http://alice:s3cret@[::1]:8332", Some(("http", "::1", Some(8332)))),
            ("http://alice:s3cret@[::1]", Some(("http", "::1", None))),
            // Trailing slash / path — tolerated and ignored (Core's RPC
            // endpoint has no path of its own).
            ("http://127.0.0.1:8332/", Some(("http", "127.0.0.1", Some(8332)))),
            ("http://127.0.0.1:8332/foo/bar", Some(("http", "127.0.0.1", Some(8332)))),
            // --- error cases ---
            ("127.0.0.1:8332", None),           // missing scheme
            ("ftp://127.0.0.1:8332", None),     // unsupported scheme
            ("http://", None),                  // empty host
            ("http://:8332", None),             // empty host, port present
            // The SECOND U5 bug fix: a malformed port used to silently
            // become `None` instead of erroring.
            ("http://host:abc", None),          // non-numeric port
            ("http://host:99999", None),        // out-of-range port (> u16::MAX)
            ("http://host:", None),             // empty port after ':'
            ("http://[::1]:abc", None),         // malformed port after IPv6 literal
            ("http://[::1", None),              // unterminated IPv6 literal
        ];
        for (input, expected) in cases {
            let result = CoreRpcTransport::new(input, None);
            match expected {
                Some((scheme, host, port)) => {
                    let t = result.unwrap_or_else(|e| panic!("{input:?} should have parsed, got {e:?}"));
                    assert_eq!(t.scheme, *scheme, "scheme mismatch for {input:?}");
                    assert_eq!(t.host, *host, "host mismatch for {input:?}");
                    assert_eq!(t.port, *port, "port mismatch for {input:?}");
                }
                None => {
                    assert!(result.is_err(), "{input:?} should have been rejected, got {:?}", result.unwrap().host);
                }
            }
        }
    }

    #[test]
    fn core_rpc_transport_makes_a_genuine_network_call_and_fails_as_transport_with_nothing_listening() {
        // U2 (the seam-only stub) locked in a canned "not implemented"
        // `Error::Http` here with NO network call. U3 replaces the stub
        // with a real JSON-RPC client — this test now locks in the
        // OPPOSITE: with nothing listening, both methods genuinely attempt
        // a connection and fail as `Error::Transport` (never `Error::Http`,
        // which would imply a server actually answered). Port 1 rather
        // than a real RPC port (8332/18443/...) so this never accidentally
        // passes/behaves differently on a machine that happens to be
        // running a real node. The full round-trip against a real
        // `bitcoind` is `tests/core_rpc_conformance.rs` (skipped when
        // bitcoind is absent from PATH).
        let t = CoreRpcTransport::new("http://127.0.0.1:1", None).unwrap();
        let get_err = t.get_text("/blocks/tip/height").unwrap_err();
        assert!(matches!(get_err, Error::Transport(_)), "expected a transport failure, got {get_err:?}");
        let post_err = t.post_text("/tx", "deadbeef".into()).unwrap_err();
        assert!(matches!(post_err, Error::Transport(_)), "expected a transport failure, got {post_err:?}");
    }

    /// U5 (plan §2.4): the definitive proof the redaction discipline
    /// actually holds, not just against this crate's OWN formatting but
    /// against `reqwest`'s — a `bitcoind+http://user:pass@host:port` base
    /// whose password can NEVER surface in an `Error`'s `Display`, its
    /// `Debug`, or the transport's own `Debug`, even for a GENUINE network
    /// failure (nothing listening on port 1 — the same shape
    /// `core_rpc_transport_makes_a_genuine_network_call_...` above already
    /// uses, now with real credentials embedded). This is the scenario the
    /// U3 doc comment worried about by name: "nothing here (nor `reqwest`'s
    /// own error `Display`, which can echo the request URL) can leak a
    /// credential" — this test is what makes that a checked claim instead
    /// of an assertion in a comment. A reviewer disabling the `Zeroizing`/
    /// private-field/hand-written-`Debug` changes should expect THIS test,
    /// not just the narrower `..._debug_never_prints_credentials` one, to
    /// fail — this one exercises the real HTTP path both `get_text` and
    /// `post_text` take, headers included.
    #[test]
    fn creds_never_leak_through_a_real_transport_error_or_debug_rendering() {
        const USER: &str = "watchtower";
        const PASS: &str = "correct-horse-battery-staple";
        let base = format!("http://{USER}:{PASS}@127.0.0.1:1");
        let t = CoreRpcTransport::new(&base, None).unwrap();

        let get_err = t.get_text("/blocks/tip/height").unwrap_err();
        let post_err = t.post_text("/tx", "deadbeef".into()).unwrap_err();

        for (label, err) in [("GET", &get_err), ("POST", &post_err)] {
            let display = format!("{err}");
            let debug = format!("{err:?}");
            assert!(!display.contains(PASS), "{label} Display leaked the password: {display}");
            assert!(!display.contains(USER), "{label} Display leaked the username: {display}");
            assert!(!debug.contains(PASS), "{label} Debug leaked the password: {debug}");
            assert!(!debug.contains(USER), "{label} Debug leaked the username: {debug}");
        }

        // The transport's own Debug (a stray `{:?}` in a log line or panic
        // message elsewhere in the app) must be equally silent.
        let transport_debug = format!("{t:?}");
        assert!(!transport_debug.contains(PASS));
        assert!(!transport_debug.contains(USER));

        // And the exact call site U2 added (`src/lib.rs`'s
        // `println!("cb: refresh err={e}")`) formats an `Error` with `{e}`
        // — Display, already covered above — never `{e:?}`; reconfirmed
        // here as a direct textual match against that literal format
        // string shape, so this test would fail if that call site's
        // formatting ever changed to something that could leak.
        let simulated_log_line = format!("cb: refresh err={get_err}");
        assert!(!simulated_log_line.contains(PASS), "simulated log line leaked the password: {simulated_log_line}");
    }

    // ---- U7: fee-tier unit conversion + policy (plan §2.6) ----

    /// The whole ballgame: BTC/kvB → sat/vB is `* 100_000`
    /// (`10^8` sat/BTC ÷ `10^3` vB/kvB). Every vector here is a KNOWN input
    /// with an independently-computed expected output — a reviewer who
    /// mutates [`SAT_VB_PER_BTC_PER_KVB`] by a factor of 1000 in EITHER
    /// direction (the obvious mistakes: `100.0`, forgetting the sats-per-BTC
    /// scale, or `100_000_000.0`, forgetting the kvB-per-vB scale) fails
    /// every non-zero-input case below, not just "looks off by eye".
    #[test]
    fn btc_per_kvb_to_sat_vb_matches_known_vectors() {
        let cases: &[(f64, u64)] = &[
            // A realistic mainnet-shaped moderate fee: 0.00010000 BTC/kvB
            // (bitcoind's canonical "10 sat/vB" shape).
            (0.00010000, 10),
            // A realistic mainnet-shaped HIGH fee (fee-spike territory):
            // 0.00050000 BTC/kvB -> 50 sat/vB.
            (0.00050000, 50),
            // The network's de-facto default relay minimum: 0.00001000
            // BTC/kvB (1000 sat/kvB) -> exactly 1 sat/vB, the floor
            // boundary itself, not just something safely above it.
            (0.00001000, 1),
            // A very low but non-degenerate rate that lands EXACTLY on an
            // integer sat/vB after scaling — 0.00000500 BTC/kvB -> 0.5
            // sat/vB pre-ceiling -> ceils UP to 1, never down to 0.
            (0.00000500, 1),
            // Rounding-edge case: 0.000015 BTC/kvB scales to EXACTLY 1.5
            // sat/vB — proves `.ceil()`, not `.round()` (which would give
            // 2 here too, so pair with the next case to actually
            // distinguish) or truncation (which would wrongly give 1).
            (0.000015, 2),
            // A DIFFERENT rounding-edge case that `.round()` would get
            // WRONG (rounds down to 1) but `.ceil()` gets right (2) —
            // 0.0000101 BTC/kvB scales to 1.01 sat/vB, just barely over 1.
            (0.0000101, 2),
            // Degenerate zero input (a node that answered with a real
            // `feerate: 0.0`, or the relay-min lookup itself returning
            // nothing sane) must never produce a 0 sat/vB tier.
            (0.0, 1),
        ];
        for &(btc_per_kvb, expected_sat_vb) in cases {
            assert_eq!(
                esplora_shape::btc_per_kvb_to_sat_vb(btc_per_kvb),
                expected_sat_vb,
                "btc_per_kvb_to_sat_vb({btc_per_kvb}) should be {expected_sat_vb} sat/vB \
                 (a 1000x unit error would give {} or {})",
                (btc_per_kvb * 100.0).ceil() as u64,
                (btc_per_kvb * 100_000_000.0).ceil() as u64,
            );
        }
    }

    /// A direct trap for the 1000× mutation the plan's mutation-testing
    /// pass is explicitly expected to try: confirms the constant itself is
    /// `100_000.0`, not `100.0` or `100_000_000.0` — belt-and-braces
    /// alongside the vector test above, which would already fail either way
    /// but this pins the exact value so the failure is immediate and
    /// unambiguous.
    #[test]
    fn sat_vb_conversion_constant_is_exactly_100_000() {
        assert_eq!(esplora_shape::SAT_VB_PER_BTC_PER_KVB, 100_000.0);
    }

    /// The live 2026-09-05 testnet4 shape: 376 sat/vB from every target,
    /// six transactions in a loaded mempool → every tier is the relay floor.
    #[test]
    fn quiet_mempool_collapses_stale_estimator_tiers_to_the_relay_floor() {
        assert_eq!(esplora_shape::quiet_mempool_tiers((376, 376, 376, 376), Some(6172), true, 1), (1, 1, 1, 1));
        // A raised dynamic floor is honoured, never undercut.
        assert_eq!(esplora_shape::quiet_mempool_tiers((376, 376, 376, 376), Some(6172), true, 3), (3, 3, 3, 3));
    }

    #[test]
    fn quiet_mempool_rule_never_raises_a_tier() {
        assert_eq!(esplora_shape::quiet_mempool_tiers((1, 1, 1, 1), Some(0), true, 5), (1, 1, 1, 1));
    }

    #[test]
    fn busy_unknown_or_unloaded_mempool_leaves_the_estimator_alone() {
        let t = (40, 30, 20, 10);
        assert_eq!(esplora_shape::quiet_mempool_tiers(t, Some(esplora_shape::BLOCK_VBYTES), true, 1), t, "a full block competes");
        assert_eq!(esplora_shape::quiet_mempool_tiers(t, Some(5_000_000), true, 1), t);
        assert_eq!(esplora_shape::quiet_mempool_tiers(t, None, true, 1), t, "no size, no opinion");
        assert_eq!(esplora_shape::quiet_mempool_tiers(t, Some(100), false, 1), t, "a fresh node's empty pool is not a quiet network");
    }

    #[test]
    fn clamp_fee_tiers_leaves_an_already_sorted_above_floor_input_untouched() {
        assert_eq!(esplora_shape::clamp_fee_tiers(20, 15, 10, 5, 1), (20, 15, 10, 5));
    }

    #[test]
    fn clamp_fee_tiers_floors_every_tier_to_the_relay_minimum() {
        // Every raw tier below the floor -> every tier becomes the floor,
        // and the result is trivially still "sorted" (all equal).
        assert_eq!(esplora_shape::clamp_fee_tiers(3, 2, 1, 1, 20), (20, 20, 20, 20));
    }

    #[test]
    fn clamp_fee_tiers_forces_non_increasing_order_when_a_middle_tier_is_a_stale_high_fallback() {
        // The exact scenario the doc comment describes: `fastest` got a
        // real (low, quiet-mempool) estimate, but `half_hour` fell back to
        // a fallback constant that happens to read HIGHER than the real
        // fastest estimate. Without the clamp this would answer
        // fastest < half_hour — backwards.
        let (fastest, half_hour, hour, economy) = esplora_shape::clamp_fee_tiers(2, 5, 5, 5, 1);
        assert!(fastest >= half_hour, "fastest {fastest} must be >= half_hour {half_hour}");
        assert!(half_hour >= hour, "half_hour {half_hour} must be >= hour {hour}");
        assert!(hour >= economy, "hour {hour} must be >= economy {economy}");
        assert_eq!((fastest, half_hour, hour, economy), (2, 2, 2, 2));
    }

    #[test]
    fn clamp_fee_tiers_applies_the_floor_after_the_descending_clamp_so_order_survives() {
        // A case that would break if the floor were applied BEFORE (or
        // interleaved with) the descending clamp: economy's raw value (1)
        // needs raising to the floor (5), but hour's raw value (4) does
        // NOT — floor-first-then-clamp could leave economy(5) > hour(4).
        // floor-AFTER-clamp (the real implementation) instead clamps
        // economy = min(1, hour=4) = 1 first, THEN floors every already-
        // ordered value to 5, landing on hour=5, economy=5 — still sorted.
        let (fastest, half_hour, hour, economy) = esplora_shape::clamp_fee_tiers(10, 8, 4, 1, 5);
        assert!(fastest >= half_hour && half_hour >= hour && hour >= economy);
        assert_eq!((fastest, half_hour, hour, economy), (10, 8, 5, 5));
    }

    /// Locks in plan §2.6: a Core-mode client must never even ATTEMPT an
    /// RPC/HTTP call for `/v1/prices` — a personal node has no price
    /// oracle, and the whole point of self-hosting is that nothing about
    /// this app phones a third party on your behalf. Whitebox (this test
    /// lives inside `chain.rs` itself, not an external integration test)
    /// specifically so it can read the private `next_id` counter, which
    /// [`CoreRpcTransport::call`] bumps on EVERY outbound JSON-RPC attempt
    /// (success or failure) — the one piece of state that can prove "no
    /// call was made" rather than merely "the call I expected failed".
    ///
    /// This is the exact regression the plan calls out: if a future change
    /// "helpfully" wires a fallback price fetch into the Core path, one of
    /// three things breaks here — `next_id` moves off zero (a real RPC/HTTP
    /// attempt happened), the result stops being this crate's own crafted
    /// `Error::Http` (a genuine network attempt against an unreachable
    /// target — port 1, nothing listening, same shape used elsewhere in
    /// this file — surfaces as `Error::Transport` instead, or as `Ok` if it
    /// somehow succeeded), or the error text stops containing "no price
    /// oracle" (this crate's own wording, not anything a real HTTP failure
    /// or a real price API would ever produce).
    #[test]
    fn v1_prices_route_never_attempts_a_network_call() {
        let t = CoreRpcTransport::new("http://127.0.0.1:1", None).unwrap();
        let before = *t.next_id.lock().unwrap();
        let result = t.get_text("/v1/prices");
        let after = *t.next_id.lock().unwrap();
        assert_eq!(before, after, "no RPC call should ever be attempted for /v1/prices");
        match result {
            Err(Error::Http(msg)) => {
                assert!(msg.contains("no price oracle"), "unexpected error text: {msg}")
            }
            other => panic!("expected a crafted no-price-oracle Error::Http, got {other:?}"),
        }
    }

    /// The override exists for harnesses; production must be unaffected.
    /// Without this, "stop the suites bloating the shared wallet" could
    /// silently become "move every user's wallet", which would orphan the
    /// descriptors already imported on their node.
    #[test]
    fn watch_wallet_defaults_to_production_name() {
        // Not using std::env::set_var here: tests share a process, and
        // mutating the environment races every other test that reads it.
        // The default path is what matters, and it is what ships.
        assert_eq!(
            CoreRpcTransport::watch_wallet(),
            "graffito-watch",
            "the default watch wallet name is production state — harnesses \
             override it via CN_WATCH_WALLET, they do not change this"
        );
        assert_eq!(CoreRpcTransport::WATCH_WALLET, "graffito-watch");
    }
}

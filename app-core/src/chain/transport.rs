use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use notes_core::note_format::parse::{Outpoint, Txid};
use zeroize::Zeroizing;

use crate::Error;

use super::core_rpc::{split_url_userinfo, userinfo_end, CoreRpcTransport};
use super::electrum::ElectrumTransport;
use super::http_client::{http_client, is_loopback_base};
use super::places::{self, Spender, TxPlace};

pub trait Transport {
    fn get_text(&self, path: &str) -> Result<String, Error>;
    fn post_text(&self, path: &str, body: String) -> Result<String, Error>;

    /// [`Self::get_text`] for each path: one text per path, in the order asked,
    /// or the error of the first path that has one. A backend that can ask many
    /// things at once overrides this; the texts stay the same.
    fn get_texts(&self, paths: &[String]) -> Result<Vec<String>, Error> {
        paths.iter().map(|path| self.get_text(path)).collect()
    }

    /// Who spent each of these coins, one answer per coin and in that order. Not
    /// checked: [`super::ChainClient::who_spent`] is the way to ask. A backend that has
    /// no Esplora paths for it overrides this.
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        places::esplora_spenders(self, coins)
    }

    /// Where each of these transactions is, likewise: see
    /// [`super::ChainClient::tx_places`].
    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        places::esplora_places(self, txids)
    }

    /// Which server answers: the kind of node and its address, without a login. The same name
    /// means the same server. `None`: it does not say, and then what one client heard counts
    /// for no other one ([`super::ChainClient::source`]).
    fn source_name(&self) -> Option<String> {
        None
    }

    /// Count of `get_text`/`post_text` calls made through this transport
    /// instance so far, each path of a `get_texts` counted (U7, `plans/PLAN-graffito-history-scaling.md`) — the
    /// cheap, always-on counterpart to the `#[cfg(debug_assertions)]`
    /// `cb: http …` trace: a caller (namely `apply_refresh_result`) snapshots
    /// it once per scan and prints it as a NUMBER, so a regression to O(N)
    /// requests shows up in suite output as a number, never as a timeout
    /// (`regtest-hides-cost-bugs`). Default `0` for any future `Transport`
    /// impl that doesn't wire a counter — never a hard build error, since
    /// this is instrumentation, not a correctness contract.
    fn request_count(&self) -> u32 {
        0
    }
}

/// Task #14 (dropped-pending detection): the outcome of a `/tx/:txid`
/// lookup, kept distinct from a plain `Option` so a definitive "no such
/// tx" (esplora 404) can never be confused with "couldn't tell" (network
/// error, non-404 status, bad body) — see [`ChainClient::tx_lookup_status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxLookupStatus {
    /// The node has it — Some(confirmed-in-a-block?).
    Found(bool),
    /// The node definitively has no record of this txid.
    NotFound,
    /// Anything else — never grounds for a dropped verdict.
    Unknown,
}

pub struct HttpTransport {
    base: String,
    /// Or why there is none, which every request then answers with.
    client: Result<reqwest::blocking::Client, Error>,
    /// Whether requests through this transport go through the global
    /// inter-request pacer. The pacer exists to be polite to SHARED public
    /// infrastructure (mempool.space's per-IP 429 limits) — a loopback
    /// server (regtest server.py, a local node) needs no such courtesy,
    /// and pacing it would only slow the e2e suites and shift their
    /// timing calibrations. A LAN node (`umbrel.local`, `192.168.…`) stays
    /// paced, which is harmless at 5 req/s.
    paced: bool,
    /// U7 request counter — see [`Transport::request_count`].
    request_count: AtomicU32,
}

impl HttpTransport {
    pub fn new(base: impl Into<String>) -> Self {
        Self::with_timeout(base, Duration::from_secs(30))
    }

    /// [`Self::new`] with another time limit for each request.
    pub fn with_timeout(base: impl Into<String>, timeout: Duration) -> Self {
        let base = base.into();
        let paced = !is_loopback_base(&base);
        HttpTransport {
            client: http_client(&base, timeout),
            base,
            paced,
            request_count: AtomicU32::new(0),
        }
    }
}

/// Process-global request pacer: `HttpTransport`s are constructed ad-hoc per
/// operation (a scan spins up several in a row), so nothing on `self` can
/// hold the "last request" timestamp — it has to be a process-wide static.
/// Holds the `Instant` of the most recently RESERVED slot (not necessarily
/// already elapsed).
static LAST_REQUEST_SLOT: Mutex<Option<Instant>> = Mutex::new(None);

/// Minimum spacing between the start of consecutive requests, across every
/// `HttpTransport` instance and every worker thread.
const MIN_REQUEST_SPACING: Duration = Duration::from_millis(200);

/// Block the calling thread until at least [`MIN_REQUEST_SPACING`] has
/// passed since the previous request STARTED. Concurrent callers each
/// reserve their own slot under the lock (compute + stamp only — the
/// actual sleep happens after unlocking) so they serialize onto distinct
/// 200ms-apart slots instead of racing to stamp "now" and all sleeping the
/// same short amount.
fn pace() {
    let wait = {
        let mut slot = LAST_REQUEST_SLOT.lock().expect("request pacer mutex poisoned");
        let now = Instant::now();
        let next_slot = match *slot {
            Some(prev) if prev + MIN_REQUEST_SPACING > now => prev + MIN_REQUEST_SPACING,
            _ => now,
        };
        *slot = Some(next_slot);
        next_slot.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

/// 429 retry-with-backoff delay for a given attempt (1-based: the delay
/// before retry #1, #2, #3). `retry_after_secs` is the server's
/// `Retry-After` header, if present and parseable as a plain integer
/// second count — it wins over the exponential fallback (1s / 2s / 4s for
/// attempts 1/2/3), and either way the result is capped at 10s so a
/// misbehaving/huge header value can't stall a scan indefinitely. Pure —
/// no I/O — so it's covered by a direct unit test rather than exercised
/// through real HTTP/real sleeps.
fn retry_delay(attempt: u32, retry_after_secs: Option<u64>) -> Duration {
    let secs = retry_after_secs.unwrap_or(match attempt {
        1 => 1,
        2 => 2,
        _ => 4,
    });
    Duration::from_secs(secs.min(10))
}

/// Parses a `Retry-After` header value as a plain integer second count
/// (mempool.space's own shape). The HTTP-date form is not handled — a
/// header we can't parse this way just falls back to the exponential
/// schedule in [`retry_delay`].
fn parse_retry_after(value: Option<&reqwest::header::HeaderValue>) -> Option<u64> {
    value?.to_str().ok()?.trim().parse().ok()
}

/// Trims a response body down to something fit for a UI status line: an
/// HTML error page (mempool.space's 429 body is one) gets its markup
/// stripped, everything is whitespace-collapsed, and the whole thing is
/// capped at ~120 chars — with the numeric status ALWAYS first, so
/// existing callers that sniff the front of an `Error::Http` message (e.g.
/// [`ChainClient::tx_lookup_status`]'s "starts with 404" check) keep
/// working unchanged. Pure — direct unit test, no HTTP involved.
fn trim_error_body(status: u16, body: &str) -> String {
    const MAX_LEN: usize = 120;
    // Drop anything from the first tag-opening '<' onward (`<html`, `</`,
    // `<!DOCTYPE`) — good enough to strip an HTML document without a real
    // HTML parser, while a bare comparison in a rejection body ("min relay
    // fee not met, 429 < 1000") passes through untouched.
    let tag_start = body.match_indices('<').find_map(|(i, _)| {
        let next = body[i + 1..].chars().next()?;
        (next.is_ascii_alphabetic() || next == '/' || next == '!').then_some(i)
    });
    let text_only = match tag_start {
        Some(i) => &body[..i],
        None => body,
    };
    let collapsed = text_only.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed: String = collapsed.chars().take(MAX_LEN).collect();
    if trimmed.is_empty() {
        format!("{status}")
    } else {
        format!("{status}: {trimmed}")
    }
}

impl Transport for HttpTransport {
    fn source_name(&self) -> Option<String> {
        Some(format!("esplora {}", split_url_userinfo(&self.base).0))
    }

    // `.send()` failing means the request never reached a server at all
    // (DNS, connection refused/reset, timeout) — `Error::Transport`, the
    // class `ChainClient::broadcast` retries once. A `.text()` failure
    // happens after a response header/status DID arrive, but a body that
    // never fully lands (connection dropped mid-transfer) is the same
    // "no usable server response" shape, so it's tagged `Transport` too.
    // Only a cleanly-received non-2xx status (a real response, just an
    // error one) is `Error::Http` — never retried, since retrying a
    // rejected request can't help... with ONE exception: a clean 429 is
    // retried up to 3 times (delay from `Retry-After` if the server sent
    // one, else 1s/2s/4s), since a 429'd request was never accepted by the
    // server in the first place — retrying it is exactly as safe as the
    // first attempt (including the broadcast POST: a 429'd tx was never
    // accepted, and rebroadcasting an already-accepted tx is a harmless
    // no-op anyway, see `ChainClient::broadcast`'s own doc comment). Every
    // attempt, including retries, goes through the global pacer
    // (`pace()`) so a burst of scan requests can't 429 itself in the first
    // place. Retries exhausted ⇒ falls through to the normal non-2xx
    // handling below, same as any other error status.
    fn get_text(&self, path: &str) -> Result<String, Error> {
        let client = self.client.as_ref().map_err(Error::clone)?;
        let url = format!("{}{}", self.base, path);
        // Per-request instrumentation for the networking-efficiency work
        // (2026-07-22) — debug builds only, so release/App Store builds never
        // log request paths. Suites/repros run the debug binary and grep these.
        //
        // STDERR, never stdout (fixed 2026-07-25): `examples/cli.rs` is a
        // UNIX-style filter whose stdout is DATA — callers capture it with
        // `$(…)` (a PSBT from `fund-build`, an address, a descriptor, bundle
        // JSON). Tracing to stdout spliced these lines into that data and
        // broke every such command: `regtest-e2e.sh`'s external-funding legs
        // died with `fund-sign … not a valid PSBT (base64 or hex)` because
        // the captured "PSBT" started with 7 `cb: http GET …` lines. Every
        // other `cli:`/`cb:` line already goes to stderr; keep it that way.
        // (The GUI redirects both streams to one log, so its suites' greps
        // are unaffected.)
        #[cfg(debug_assertions)]
        eprintln!("cb: http GET {path}");
        // Not debug-gated (U7) — one atomic add per logical call, counted
        // once regardless of 429 retries below (a retry is the SAME logical
        // request, not a second one, for the purposes of the per-scan count
        // a caller snapshots via `request_count()`).
        self.request_count.fetch_add(1, Ordering::Relaxed);
        let mut attempt = 0u32;
        loop {
            if self.paced {
                pace();
            }
            let resp = client.get(&url).send().map_err(send_error)?;
            let status = resp.status();
            let retry_after = parse_retry_after(resp.headers().get(reqwest::header::RETRY_AFTER));
            let text = resp.text().map_err(body_error)?;
            if status.is_success() {
                return Ok(text);
            }
            if status.as_u16() == 429 && attempt < 3 {
                attempt += 1;
                std::thread::sleep(retry_delay(attempt, retry_after));
                continue;
            }
            return Err(Error::Http(trim_error_body(status.as_u16(), &text)));
        }
    }

    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        let client = self.client.as_ref().map_err(Error::clone)?;
        let url = format!("{}{}", self.base, path);
        // stderr, not stdout — see the `get_text` note above.
        #[cfg(debug_assertions)]
        eprintln!("cb: http POST {path}");
        // Not debug-gated (U7) — see the `get_text` note above.
        self.request_count.fetch_add(1, Ordering::Relaxed);
        let mut attempt = 0u32;
        loop {
            if self.paced {
                pace();
            }
            let resp = client
                .post(&url)
                .body(body.clone())
                .send()
                .map_err(send_error)?;
            let status = resp.status();
            let retry_after = parse_retry_after(resp.headers().get(reqwest::header::RETRY_AFTER));
            let text = resp.text().map_err(body_error)?;
            if status.is_success() {
                return Ok(text);
            }
            if status.as_u16() == 429 && attempt < 3 {
                attempt += 1;
                std::thread::sleep(retry_delay(attempt, retry_after));
                continue;
            }
            return Err(Error::Http(trim_error_body(status.as_u16(), &text)));
        }
    }

    fn request_count(&self) -> u32 {
        self.request_count.load(Ordering::Relaxed)
    }
}

/// The backend seam (`../../plans/PLAN-graffito-app-core-rpc.md` §1.2):
/// second-chain-backend selection rides the URL **scheme**, not a separate
/// settings enum. `AnyTransport` implements [`Transport`] by delegating to
/// whichever variant [`AnyTransport::new`] picked, so `ChainClient`, every
/// free scan function, `netq`, `store`, `compose`, and the whole UI layer
/// stay untouched — no `dyn`, no generics fallout.
// Boxing `Core` would shrink the enum but ripples `AnyTransport::Core(_)`
// through every match site in this crate, its tests/examples, and the
// graffito shell — out of scope for a hygiene-only pass.
#[allow(clippy::large_enum_variant)]
pub enum AnyTransport {
    /// `http(s)://host/api` — mempool.space/Esplora, unchanged behavior.
    Esplora(HttpTransport),
    /// `bitcoind+http(s)://host[:port]` — Bitcoin Core JSON-RPC.
    Core(CoreRpcTransport),
    /// `electrum+tcp://host:port` — Electrum protocol
    /// (`plans/PLAN-graffito-electrum.md`). `electrum+ssl://` is a recognized
    /// prefix too, but [`AnyTransport::new`] refuses it outright (a
    /// follow-up unit) rather than ever constructing this variant for it.
    Electrum(ElectrumTransport),
}

impl AnyTransport {
    /// Parses `base` and picks a backend. Anything that does not start
    /// with `bitcoind+` or `electrum+` is handed to [`HttpTransport::new`]
    /// EXACTLY as every call site already did — this refactor must not
    /// change one byte of the Esplora path's behavior (request paths,
    /// pacing, 429 retry, error classification all untouched).
    ///
    /// `creds` is an explicit parameter (not read from anywhere) so
    /// `app-core` stays platform-agnostic — a later unit sources it from
    /// the platform Keychain; `examples/cli.rs` reads
    /// `CORE_RPC_USER`/`CORE_RPC_PASS` env vars instead. When `base` also
    /// carries inline `user:pass@` userinfo (`bitcoind+http://user:pass@
    /// host:8332`, needed so the CLI can address a node with no Keychain
    /// at all), the explicit `creds` parameter wins if both are present.
    /// `creds` is meaningless for `electrum+`/plain Esplora bases and is
    /// simply ignored for them (Electrum needs no credentials at all —
    /// electrs already indexes every scripthash).
    pub fn new(base: &str, creds: Option<(String, Zeroizing<String>)>) -> Result<Self, Error> {
        if base.starts_with("electrum+ssl://") {
            // Out of scope for this unit (TLS + cert pinning, Sparrow-
            // style) — refused with a clear error rather than silently
            // falling through to plain TCP or to Esplora.
            return Err(Error::Http(
                "electrum+ssl is not supported yet — use electrum+tcp:// or a Bitcoin Core / Esplora backend".into(),
            ));
        }
        if let Some(rest) = base.strip_prefix("electrum+") {
            return Ok(AnyTransport::Electrum(ElectrumTransport::new(rest)?));
        }
        match base.strip_prefix("bitcoind+") {
            Some(rest) => Ok(AnyTransport::Core(CoreRpcTransport::new(rest, creds)?)),
            None => Ok(AnyTransport::Esplora(HttpTransport::new(base))),
        }
    }
}

impl Transport for AnyTransport {
    fn source_name(&self) -> Option<String> {
        match self {
            AnyTransport::Esplora(t) => t.source_name(),
            AnyTransport::Core(t) => t.source_name(),
            AnyTransport::Electrum(t) => t.source_name(),
        }
    }
    fn get_text(&self, path: &str) -> Result<String, Error> {
        match self {
            AnyTransport::Esplora(t) => t.get_text(path),
            AnyTransport::Core(t) => t.get_text(path),
            AnyTransport::Electrum(t) => t.get_text(path),
        }
    }
    fn get_texts(&self, paths: &[String]) -> Result<Vec<String>, Error> {
        match self {
            AnyTransport::Esplora(t) => t.get_texts(paths),
            AnyTransport::Core(t) => t.get_texts(paths),
            AnyTransport::Electrum(t) => t.get_texts(paths),
        }
    }
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        match self {
            AnyTransport::Esplora(t) => t.spenders(coins),
            AnyTransport::Core(t) => t.spenders(coins),
            AnyTransport::Electrum(t) => t.spenders(coins),
        }
    }
    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        match self {
            AnyTransport::Esplora(t) => t.tx_places(txids),
            AnyTransport::Core(t) => t.tx_places(txids),
            AnyTransport::Electrum(t) => t.tx_places(txids),
        }
    }
    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        match self {
            AnyTransport::Esplora(t) => t.post_text(path, body),
            AnyTransport::Core(t) => t.post_text(path, body),
            AnyTransport::Electrum(t) => t.post_text(path, body),
        }
    }
    fn request_count(&self) -> u32 {
        match self {
            AnyTransport::Esplora(t) => t.request_count(),
            AnyTransport::Core(t) => t.request_count(),
            AnyTransport::Electrum(t) => t.request_count(),
        }
    }
}

/// "Bitcoin Core" / "Electrum" / "Esplora" — small label for the Settings
/// UI to name the active backend from its stored node URL.
pub fn node_backend_label(base: &str) -> &'static str {
    if base.starts_with("bitcoind+") {
        "Bitcoin Core"
    } else if base.starts_with("electrum+") {
        "Electrum"
    } else {
        "Esplora"
    }
}

/// The error of a request that got no response. A base URL that does not parse
/// fails here too: nothing was sent, and the URL is left out of the text.
pub(super) fn send_error(e: reqwest::Error) -> Error {
    if e.is_builder() {
        Error::Http(format!("node URL: {}", describe_net_error(&e.without_url())))
    } else {
        Error::Transport(describe_net_error(&e))
    }
}

/// The error of a response whose body did not arrive. The URL is left out: after
/// a redirect it is one that the server chose.
fn body_error(e: reqwest::Error) -> Error {
    Error::Transport(describe_net_error(&e.without_url()))
}

/// Whether `e`, the text of an [`Error`], says that the node address itself is
/// bad, whatever the kind of node: [`send_error`]'s builder errors and those of
/// `CoreRpcTransport::new` and `ElectrumTransport::new`. Nothing was sent then.
/// A new error of that sort must start with one of these.
pub fn is_node_address_error(e: &str) -> bool {
    const STARTS: [&str; 5] =
        ["node URL: ", "bitcoind+ URL", "unsupported bitcoind+ scheme", "electrum+ URL", "electrum+tcp URL"];
    e.strip_prefix("http: ").is_some_and(|what| STARTS.iter().any(|s| what.starts_with(s)))
}

/// Full text of a transport error: the error's own message plus every
/// `source()` below it, joined with ": ". reqwest's top-level Display is just
/// "error sending request for url (...)" — the DNS / connect / TLS / timeout
/// cause lives only in the chain. Any `scheme://user:pass@` userinfo in the
/// text is stripped, so credentials can never reach a status line or log.
pub(crate) fn describe_net_error(e: &(dyn std::error::Error + 'static)) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(err) = cur {
        let msg = err.to_string();
        // Wrappers often repeat their source's text; keep each fragment once.
        if !msg.is_empty() && !parts.iter().any(|p| p.contains(&msg)) {
            parts.push(msg);
        }
        cur = err.source();
    }
    redact_userinfo(&parts.join(": "))
}

/// Drop `user[:pass]@` from every `scheme://` authority in `s`, by the rule
/// the node URL itself is split with ([`userinfo_end`]). Each URL is read up
/// to the next whitespace.
pub(crate) fn redact_userinfo(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let url = tail.split(char::is_whitespace).next().unwrap_or(tail);
        rest = userinfo_end(url, true).map_or(tail, |at| &tail[at + 1..]);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Layer(&'static str, Option<Box<Layer>>);
    impl std::fmt::Display for Layer {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    impl std::error::Error for Layer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            self.1.as_deref().map(|l| l as &(dyn std::error::Error + 'static))
        }
    }

    /// An Esplora URL is parsed at the first request; its error quotes no part
    /// of it either, and is no transport error: nothing was sent.
    #[test]
    fn a_bad_esplora_url_is_not_quoted() {
        for base in ["http://Qzq:Wxw", "http://Qzq:Wxw:1", "Qzq:Wxw", "Wxw", "http://[Qzq:Wxw]", "http://[::1]Wxw"] {
            let t = AnyTransport::new(base, None).unwrap();
            for e in [t.get_text("/x").unwrap_err(), t.post_text("/x", String::new()).unwrap_err()] {
                let text = format!("{e} {e:?}");
                assert!(text.starts_with("http: node URL: "), "{base}: {text}");
                assert!(is_node_address_error(&e.to_string()), "{base}: {text}");
                assert!(!text.to_lowercase().contains("qzq") && !text.to_lowercase().contains("wxw"), "{base}: {text}");
            }
        }
    }

    /// A client that could not be made is an error of each request, no panic.
    #[test]
    fn a_missing_client_is_an_error_of_the_request() {
        let e = Error::Transport("http client: x".into());
        let t = HttpTransport { client: Err(e.clone()), ..HttpTransport::new("http://127.0.0.1:1") };
        assert_eq!(t.get_text("/x"), Err(e.clone()));
        assert_eq!(t.post_text("/x", String::new()), Err(e));
    }

    /// What a node said, or a node that was not reached, is no address error.
    #[test]
    fn other_errors_are_not_address_errors() {
        for e in ["", "http: ", "http: 429", "http: bad-txns-in-belowout", "transport: node URL: x", "transport: electrum resolve h:1: x"] {
            assert!(!is_node_address_error(e), "{e}");
        }
    }

    #[test]
    fn net_error_keeps_the_whole_source_chain() {
        let e = Layer(
            "error sending request for url (https://mempool.space/api/x)",
            Some(Box::new(Layer("client error (Connect)", Some(Box::new(Layer("dns error: failed to lookup address", None)))))),
        );
        assert_eq!(
            describe_net_error(&e),
            "error sending request for url (https://mempool.space/api/x): client error (Connect): dns error: failed to lookup address"
        );
    }

    #[test]
    fn net_error_never_carries_url_credentials() {
        let e = Layer(
            "error sending request for url (http://rpcuser:s3cret@10.0.0.5:8332/)",
            Some(Box::new(Layer("connect to http://rpcuser:s3cret@10.0.0.5:8332 refused", None))),
        );
        let t = describe_net_error(&e);
        assert!(!t.contains("s3cret") && !t.contains("rpcuser"), "{t}");
        assert!(t.contains("10.0.0.5:8332"), "{t}");
    }

    /// The same with characters that used to end the search for the `@`.
    #[test]
    fn net_error_never_carries_a_piece_of_an_odd_password() {
        for pw in ["Qzq/Wxw", "Qzq@Wxw", "Qzq/Wxw@Jkj", "Qzq?Wxw", "Qzq#Wxw", "Qzq)Wxw", "Qzq://Wxw"] {
            let t = redact_userinfo(&format!("error for url (http://alice:{pw}@10.0.0.5:8332/x): refused"));
            assert_eq!(t, "error for url (http://10.0.0.5:8332/x): refused", "{pw}");
        }
        // A path's '@' stays, and a second URL is still cleaned.
        assert_eq!(
            redact_userinfo("(http://127.0.0.1:3002/api@weird) (https://a:b@h.example/x)"),
            "(http://127.0.0.1:3002/api@weird) (https://h.example/x)"
        );
        assert_eq!(redact_userinfo("http://h.example/x;http://a:b@i.example/y"), "http://h.example/x;http://i.example/y");
    }

    // ---- 429 handling: pure backoff schedule, body trimming, is_rate_limited ----

    #[test]
    fn retry_delay_uses_retry_after_when_present_and_caps_at_10s() {
        assert_eq!(retry_delay(1, Some(3)), Duration::from_secs(3));
        assert_eq!(retry_delay(2, Some(3)), Duration::from_secs(3));
        // A server sending an outrageous Retry-After must not stall a scan.
        assert_eq!(retry_delay(1, Some(9_999)), Duration::from_secs(10));
    }

    #[test]
    fn retry_delay_falls_back_to_exponential_schedule_without_retry_after() {
        assert_eq!(retry_delay(1, None), Duration::from_secs(1));
        assert_eq!(retry_delay(2, None), Duration::from_secs(2));
        assert_eq!(retry_delay(3, None), Duration::from_secs(4));
        // Any attempt beyond 3 still saturates at the attempt-3 delay —
        // callers never actually retry past 3, but the function itself
        // doesn't need its own extra cap for that.
        assert_eq!(retry_delay(4, None), Duration::from_secs(4));
    }

    #[test]
    fn trim_error_body_strips_html_and_keeps_status_first() {
        let html = "<html><head><title>429 Too Many Requests</title></head>\
                     <body>You have been rate limited</body></html>";
        let trimmed = trim_error_body(429, html);
        assert!(trimmed.starts_with("429"));
        assert!(!trimmed.contains('<'));
        assert!(trimmed.len() < html.len());
    }

    #[test]
    fn trim_error_body_caps_long_plain_bodies() {
        let long = "x".repeat(500);
        let trimmed = trim_error_body(500, &long);
        assert!(trimmed.starts_with("500:"));
        // 120 chars of body plus the "500: " prefix.
        assert!(trimmed.len() <= 120 + "500: ".len());
    }

    #[test]
    fn trim_error_body_preserves_short_plain_bodies() {
        assert_eq!(trim_error_body(404, "Transaction not found"), "404: Transaction not found");
        // No body at all still carries the status.
        assert_eq!(trim_error_body(503, ""), "503");
    }

    #[test]
    fn loopback_bases_are_exempt_from_pacing() {
        assert!(!HttpTransport::new("http://127.0.0.1:18797/regtest/api").paced);
        // Public and LAN hosts stay paced.
        assert!(HttpTransport::new("https://mempool.space/api").paced);
        assert!(HttpTransport::new("http://umbrel.local:3006/api").paced);
    }

    #[test]
    fn trim_error_body_keeps_plain_text_comparisons() {
        // bitcoind rejection bodies carry bare '<' comparisons — only a
        // tag-opening '<' starts the strip.
        assert_eq!(
            trim_error_body(400, "sendrawtransaction min relay fee not met, 429 < 1000"),
            "400: sendrawtransaction min relay fee not met, 429 < 1000"
        );
        assert_eq!(trim_error_body(400, "fee too low, 100 < 110 <html>junk</html>"), "400: fee too low, 100 < 110");
    }

    #[test]
    fn is_rate_limited_true_only_for_a_429_http_error() {
        assert!(Error::Http(trim_error_body(429, "rate limited")).is_rate_limited());
        assert!(!Error::Http(trim_error_body(404, "not found")).is_rate_limited());
        assert!(!Error::Transport("connection reset".into()).is_rate_limited());
    }

    // ---- AnyTransport / CoreRpcTransport (U2: the backend seam) --------

    #[test]
    fn any_transport_picks_esplora_for_non_bitcoind_urls() {
        for base in [
            "https://mempool.space/api",
            "http://127.0.0.1:18797/regtest/api",
            "https://blockstream.info/api",
        ] {
            let t = AnyTransport::new(base, None).unwrap();
            assert!(matches!(t, AnyTransport::Esplora(_)), "{base} must select Esplora");
        }
    }

    #[test]
    fn any_transport_picks_core_for_bitcoind_scheme() {
        let t = AnyTransport::new("bitcoind+http://127.0.0.1:8332", None).unwrap();
        assert!(matches!(t, AnyTransport::Core(_)));
    }

    #[test]
    fn any_transport_esplora_behavior_is_unaffected() {
        // Constructing through AnyTransport must be indistinguishable from
        // constructing HttpTransport directly — same base stored, same
        // pacing decision (loopback exemption untouched).
        let base = "http://127.0.0.1:18797/regtest/api";
        match AnyTransport::new(base, None).unwrap() {
            AnyTransport::Esplora(t) => assert_eq!(t.base, base),
            AnyTransport::Core(_) => panic!("expected Esplora"),
            AnyTransport::Electrum(_) => panic!("expected Esplora"),
        }
    }

    /// Two servers never have one name, and a login is not in it.
    #[test]
    fn each_server_has_its_own_name() {
        use super::super::ChainClient;
        use notes_core::Network::{Regtest, Testnet4};
        let source = |base: &str, network| ChainClient::new(AnyTransport::new(base, None).unwrap(), network).source();
        let all = [
            source("http://127.0.0.1:8332", Regtest),
            source("http://127.0.0.1:8332", Testnet4),
            source("http://127.0.0.1:8333", Regtest),
            source("https://127.0.0.1:8332", Regtest),
            source("bitcoind+http://127.0.0.1:8332", Regtest),
            source("bitcoind+http://127.0.0.1:8333", Regtest),
            source("electrum+tcp://127.0.0.1:8332", Regtest),
            source("electrum+tcp://127.0.0.2:8332", Regtest),
        ];
        for (i, one) in all.iter().enumerate() {
            assert!(!all[..i].contains(one), "{i}");
        }
        assert_eq!(source("http://127.0.0.1:8332", Regtest), all[0]);
        for login in ["http://ana:secret@127.0.0.1:8332", "bitcoind+http://ana:secret@127.0.0.1:8332"] {
            let name = AnyTransport::new(login, None).unwrap().source_name().unwrap();
            assert!(!name.contains("secret") && !name.contains("ana"), "{login}");
        }
        assert_eq!(source("http://ana:secret@127.0.0.1:8332", Regtest), all[0]);

        struct Nameless;
        impl Transport for Nameless {
            fn get_text(&self, _: &str) -> Result<String, Error> {
                Err(Error::Http("404".into()))
            }
            fn post_text(&self, _: &str, _: String) -> Result<String, Error> {
                Err(Error::Http("404".into()))
            }
        }
        let nameless = ChainClient::new(Nameless, Regtest);
        assert_ne!(nameless.source(), nameless.source());
    }

    #[test]
    fn node_backend_label_reflects_scheme() {
        assert_eq!(node_backend_label("https://mempool.space/api"), "Esplora");
        assert_eq!(node_backend_label("http://127.0.0.1:18797/regtest/api"), "Esplora");
        assert_eq!(node_backend_label("bitcoind+http://127.0.0.1:8332"), "Bitcoin Core");
        assert_eq!(node_backend_label("electrum+tcp://127.0.0.1:50001"), "Electrum");
    }

    // ---- AnyTransport / ElectrumTransport (plans/PLAN-graffito-electrum.md) --

    #[test]
    fn any_transport_picks_electrum_for_electrum_tcp_scheme() {
        let t = AnyTransport::new("electrum+tcp://127.0.0.1:50001", None).unwrap();
        assert!(matches!(t, AnyTransport::Electrum(_)));
    }

    #[test]
    fn any_transport_rejects_electrum_ssl_with_a_clear_error() {
        // `AnyTransport` carries no `Debug` impl (matches `CoreRpcTransport`'s
        // own hand-written-Debug-only stance elsewhere), so this checks the
        // error via `if let` rather than `.unwrap_err()`/`{:?}`.
        match AnyTransport::new("electrum+ssl://127.0.0.1:50002", None) {
            Err(Error::Http(msg)) => assert!(
                msg.contains("electrum+ssl") && msg.to_lowercase().contains("not supported"),
                "expected a clear electrum+ssl-unsupported message, got {msg}"
            ),
            Err(_) => panic!("expected Error::Http"),
            Ok(_) => panic!("electrum+ssl:// must be refused, not constructed"),
        }
    }

    #[test]
    fn any_transport_electrum_ignores_creds_and_still_constructs() {
        // Electrum needs no credentials at all — passing some must not
        // error or otherwise change construction.
        let t = AnyTransport::new(
            "electrum+tcp://127.0.0.1:50001",
            Some(("ignored".to_string(), Zeroizing::new("ignored".to_string()))),
        )
        .unwrap();
        assert!(matches!(t, AnyTransport::Electrum(_)));
    }
}

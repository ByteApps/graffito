//! What the HTTP client under `HttpTransport` and `CoreRpcTransport` does on
//! the wire and what its errors say, against local servers only. The first
//! version of this file passed on reqwest 0.12 with its built-in roots; an
//! update of the TLS or HTTP library must leave every expectation as it is.

#[path = "common/tls_server.rs"]
mod tls_server;

use app_core::chain::{AnyTransport, HttpTransport, Transport};

use app_core::Error;
use zeroize::Zeroizing;

use tls_server::{client_hello, response, Server};

fn core(url: &str) -> AnyTransport {
    AnyTransport::new(&format!("bitcoind+{url}"), Some(("alice".into(), Zeroizing::new("s3cret".into())))).unwrap()
}

/// base64 of `alice:s3cret`.
const LOGIN: &str = "authorization: Basic YWxpY2U6czNjcmV0";

fn no_login(text: &str) {
    for piece in ["alice", "s3cret", "YWxpY2U6czNjcmV0", "Basic"] {
        assert!(!text.contains(piece), "{piece} in {text}");
    }
}

// ---- TLS ------------------------------------------------------------------

struct Hello {
    ciphers: Vec<u16>,
    extensions: std::collections::BTreeMap<u16, Vec<u8>>,
}

fn parse_hello(body: &[u8]) -> Hello {
    let u16_at = |i: usize| u16::from_be_bytes([body[i], body[i + 1]]) as usize;
    assert_eq!(body[0], 1, "a ClientHello");
    let mut i = 4 + 2 + 32;
    i += 1 + body[i] as usize;
    let n = u16_at(i);
    let ciphers = body[i + 2..i + 2 + n].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
    i += 2 + n;
    i += 1 + body[i] as usize;
    let end = i + 2 + u16_at(i);
    i += 2;
    let mut extensions = std::collections::BTreeMap::new();
    while i < end {
        let (kind, n) = (u16_at(i) as u16, u16_at(i + 2));
        extensions.insert(kind, body[i + 4..i + 4 + n].to_vec());
        i += 4 + n;
    }
    Hello { ciphers, extensions }
}

/// Only TLS 1.3 and 1.2, only http/1.1, the host name sent, and exactly the
/// cipher suites, groups and signature schemes of the ring provider: another
/// provider has other lists.
#[test]
fn the_client_hello_is_the_same() {
    let hello = |connect: fn(u16)| parse_hello(&client_hello(connect));
    for h in [
        hello(|port| {
            let e = HttpTransport::new(format!("https://localhost:{port}")).get_text("/x").unwrap_err();
            assert!(matches!(e, Error::Transport(_)), "{e:?}");
        }),
        hello(|port| {
            let e = core(&format!("https://localhost:{port}")).get_text("/blocks/tip/height").unwrap_err();
            assert!(matches!(e, Error::Transport(_)), "{e:?}");
        }),
    ] {
        assert_eq!(h.extensions[&43], [4, 3, 4, 3, 3], "supported versions");
        assert_eq!(h.extensions[&16], b"\x00\x09\x08http/1.1", "ALPN");
        assert_eq!(h.extensions[&0], b"\x00\x0c\x00\x00\x09localhost", "server name");
        assert_eq!(
            h.ciphers,
            [0x1302, 0x1301, 0x1303, 0xc02c, 0xc02b, 0xcca9, 0xc030, 0xc02f, 0xcca8, 0x00ff],
            "cipher suites"
        );
        assert_eq!(h.extensions[&10], [0, 6, 0, 0x18, 0, 0x1d, 0, 0x17], "groups");
        assert_eq!(
            h.extensions[&13],
            [0, 18, 5, 3, 4, 3, 8, 7, 8, 6, 8, 5, 8, 4, 6, 1, 5, 1, 4, 1],
            "signature schemes"
        );
        assert_eq!(h.extensions.keys().copied().collect::<Vec<_>>(), [0, 5, 10, 11, 13, 16, 23, 35, 43, 45, 51]);
    }
}

/// A certificate of a CA that is not in the bundled list is refused before
/// anything of the request is sent, the login of a node too.
#[test]
fn an_unknown_issuer_is_refused() {
    let server = Server::https("localhost", |_, _| response("200 OK", "", "1"));
    let base = format!("https://localhost:{}", server.port);
    let e = HttpTransport::new(base.as_str()).get_text("/x").unwrap_err();
    assert_eq!(
        e,
        Error::Transport(format!(
            "error sending request for url ({base}/x): client error (Connect): invalid peer certificate: UnknownIssuer"
        ))
    );
    let e = core(&base).get_text("/blocks/tip/height").unwrap_err();
    assert_eq!(e, Error::Transport(format!("bitcoind rpc: error sending request for url ({base}/)")));
    assert!(server.seen().is_empty());
}

// ---- What is sent ---------------------------------------------------------

#[test]
fn a_request_carries_these_headers_and_no_others() {
    let server = Server::http(|_, _| response("200 OK", "", r#"{"result":7,"error":null}"#));
    let host = format!("127.0.0.1:{}", server.port);
    let t = HttpTransport::new(format!("http://{host}"));
    t.get_text("/a?b=c").unwrap();
    t.post_text("/tx", "00ff".into()).unwrap();
    assert_eq!(core(&format!("http://{host}")).get_text("/blocks/tip/height").unwrap(), "7");
    let rpc = r#"{"id":1,"jsonrpc":"1.0","method":"getblockcount","params":[]}"#;
    assert_eq!(
        server.seen(),
        [
            format!("GET /a?b=c HTTP/1.1\r\naccept: */*\r\nhost: {host}\r\n\r\n"),
            format!("POST /tx HTTP/1.1\r\ncontent-length: 4\r\naccept: */*\r\nhost: {host}\r\n\r\n00ff"),
            format!(
                "POST / HTTP/1.1\r\ncontent-type: application/json\r\n{LOGIN}\r\ncontent-length: {}\r\naccept: */*\r\nhost: {host}\r\n\r\n{rpc}",
                rpc.len()
            ),
        ]
    );
}

// ---- Redirects ------------------------------------------------------------

/// The JSON-RPC of a node follows no redirect: neither the request nor the
/// login leaves for another address, and the error names the node only. An
/// explorer's redirect is followed, without the login; that request also shows
/// that the target can be reached.
#[test]
fn a_node_request_is_not_redirected_and_no_login_is_sent_to_a_target() {
    let target = Server::http(|_, _| response("200 OK", "", r#"{"result":7,"error":null}"#));
    let there = format!("Location: http://eve:pw@127.0.0.1:{}/there\r\n", target.port);
    for status in ["301 Moved Permanently", "302 Found", "303 See Other", "307 Temporary Redirect", "308 Permanent Redirect"] {
        let there = there.clone();
        let node = Server::http(move |_, _| response(status, &there, ""));
        let host = format!("127.0.0.1:{}", node.port);
        assert_eq!(
            core(&format!("http://{host}")).get_text("/blocks/tip/height"),
            Err(Error::Transport(format!("your node answered with a redirect: {host}"))),
            "{status}"
        );
        assert_eq!(node.seen().len(), 1, "{status}");
        assert!(node.seen()[0].contains(LOGIN), "{status}");
    }
    assert!(target.seen().is_empty());

    let there = format!("Location: http://127.0.0.1:{}/there\r\n", target.port);
    let first = Server::http(move |_, _| response("307 Temporary Redirect", &there, ""));
    HttpTransport::new(format!("http://alice:s3cret@127.0.0.1:{}", first.port)).get_text("/x").unwrap();
    assert!(first.seen().len() == 1 && first.seen()[0].contains(LOGIN), "{:?}", first.seen());
    let seen = target.seen();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].starts_with("GET /there "), "{}", seen[0]);
    no_login(&seen[0]);
}

/// The control of the test above: on the same host and port an explorer's
/// login is sent again. A node's request is not, there either.
#[test]
fn a_login_follows_an_explorers_redirect_on_the_same_server() {
    let start = || {
        Server::http(|n, _| match n {
            0 => response("307 Temporary Redirect", "Location: /there\r\n", ""),
            _ => response("200 OK", "", r#"{"result":7,"error":null}"#),
        })
    };
    let explorer = start();
    HttpTransport::new(format!("http://alice:s3cret@127.0.0.1:{}", explorer.port)).get_text("/x").unwrap();
    let seen = explorer.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].starts_with("GET /there ") && seen[1].contains(LOGIN), "{}", seen[1]);

    let node = start();
    core(&format!("http://127.0.0.1:{}", node.port)).get_text("/blocks/tip/height").unwrap_err();
    assert_eq!(node.seen().len(), 1);
}

#[test]
fn redirects_end_after_ten() {
    let server = Server::http(|_, _| response("302 Found", "Location: /again\r\n", ""));
    let base = format!("http://127.0.0.1:{}", server.port);
    assert_eq!(
        HttpTransport::new(base.as_str()).get_text("/x"),
        Err(Error::Transport(format!("error following redirect for url ({base}/x): too many redirects")))
    );
    assert_eq!(server.seen().len(), 11);
}

// ---- Error texts ----------------------------------------------------------

/// Every way a request can fail, as a real error, with a login in the URL and
/// in the header. The texts are what the shell reads the cause from.
#[test]
fn the_errors_say_the_cause_and_no_login() {
    let cut = Server::http(|_, _| "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort".into());
    let junk = Server::http(|_, _| "no http at all\r\n\r\n".into());
    let empty = Server::http(|_, _| String::new());
    // A label over 63 bytes is refused by the resolver itself: no query.
    let long = "x".repeat(64) + ".invalid";
    let sending = |h: &str, path: &str| format!("error sending request for url (http://{h}{path})");
    for (host, start, cause) in [
        ("127.0.0.1:1".to_string(), sending("127.0.0.1:1", "/x"), ": client error (Connect): tcp connect error: Connection refused"),
        (format!("{long}:1"), sending(&format!("{long}:1"), "/x"), ": client error (Connect): dns error: "),
        (format!("127.0.0.1:{}", cut.port), "error decoding response body: ".into(), "end of file before message length reached"),
        (format!("127.0.0.1:{}", junk.port), sending(&format!("127.0.0.1:{}", junk.port), "/x"), ": client error (SendRequest): invalid HTTP version parsed"),
        (format!("127.0.0.1:{}", empty.port), sending(&format!("127.0.0.1:{}", empty.port), "/x"), ": client error (SendRequest): connection closed before message completed"),
    ] {
        let esplora = AnyTransport::new(&format!("http://alice:s3cret@{host}"), None).unwrap();
        for e in [esplora.get_text("/x").unwrap_err(), esplora.post_text("/x", "00".into()).unwrap_err()] {
            let Error::Transport(text) = &e else { panic!("{host}: {e:?}") };
            assert!(text.starts_with(&start) && text.contains(cause), "{host}: {text}");
            no_login(&format!("{e} {e:?}"));
        }
        let e = core(&format!("http://{host}")).get_text("/blocks/tip/height").unwrap_err();
        let expected = match start.strip_suffix("/x)") {
            Some(s) => format!("bitcoind rpc: {s}/)"),
            None => "bitcoind rpc: error decoding response body".into(),
        };
        assert_eq!(e, Error::Transport(expected), "{host}");
        no_login(&format!("{e} {e:?}"));
    }
}

// ---- One client, one provider ---------------------------------------------

/// Crates that would bring a second crypto or TLS library, HTTP/2 or the
/// system's proxy settings. Their names in `Cargo.lock` are what a feature
/// that reaches them would add, on any target.
fn unwanted(lock: &str) -> Vec<&str> {
    let names = lock.lines().filter_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"'));
    names
        .filter(|n| {
            ["aws-lc", "openssl-s", "native-tls", "tokio-native-tls", "hyper-tls", "system-configuration"]
                .iter()
                .any(|p| n.starts_with(p))
                || ["openssl", "h2"].contains(n)
        })
        .collect()
}

#[test]
fn ring_is_the_only_tls_provider_in_the_lock_file() {
    let lock = include_str!("../../Cargo.lock");
    assert_eq!(unwanted(lock), [""; 0]);
    // Two rustls would make the client refuse our settings.
    for name in ["rustls", "ring", "webpki-roots", "reqwest"] {
        assert_eq!(lock.matches(&format!("name = \"{name}\"\n")).count(), 1, "{name}");
    }
}

#[test]
fn mutation_another_provider_is_caught() {
    for name in ["aws-lc-rs", "aws-lc-sys", "openssl", "openssl-sys", "native-tls", "h2", "system-configuration"] {
        assert_eq!(unwanted(&format!("[[package]]\nname = \"{name}\"\nversion")), [name]);
    }
    assert_eq!(unwanted("name = \"openssl-probe\"\n"), [""; 0]);
}

/// The places in `source` that make a reqwest client by themselves.
fn own_clients(source: &str) -> usize {
    if !source.contains("reqwest") {
        return 0;
    }
    let source: String = source.split_whitespace().collect();
    let made = ["Client::builder(", "Client::new(", "Client::default(", "ClientBuilder", "blocking::get("];
    made.iter()
        .flat_map(|m| source.match_indices(m))
        .filter(|(i, _)| !source[..*i].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        .count()
}

/// A client built elsewhere panics, and would trust other roots if it did not.
#[test]
fn every_client_is_made_in_one_place() {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>, seen: &mut usize) {
        for entry in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()) {
            let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
            if entry.file_type().unwrap().is_dir() {
                if name != "target" && !name.starts_with('.') {
                    walk(&path, found, seen);
                }
            } else if name.ends_with(".rs") {
                *seen += 1;
                // This file spells the calls out.
                if !path.ends_with("app-core/tests/http_client.rs") && own_clients(&std::fs::read_to_string(&path).unwrap()) > 0 {
                    found.push(path.display().to_string());
                }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (mut found, mut seen) = (Vec::new(), 0);
    walk(root, &mut found, &mut seen);
    assert!(seen > 100, "{seen} files");
    assert_eq!(found, [root.join("app-core/src/chain/http_client.rs").display().to_string()]);
}

#[test]
fn mutation_a_client_made_elsewhere_is_caught() {
    for call in [
        "reqwest::blocking::Client::builder().build()",
        "use reqwest::blocking::Client; Client::new()",
        "reqwest::blocking::Client\n    ::builder()",
        "let c: reqwest::blocking::Client = Default::default(); reqwest::blocking::Client::default()",
        "reqwest::ClientBuilder::new()",
        "reqwest::blocking::get(url)",
    ] {
        assert!(own_clients(call) > 0, "{call}");
    }
    assert_eq!(own_clients("reqwest; ChainClient::new(t)"), 0);
}

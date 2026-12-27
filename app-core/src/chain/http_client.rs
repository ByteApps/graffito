//! The one place that makes an HTTP client.
//!
//! The TLS settings are ours, not the library's defaults: the ring provider,
//! TLS 1.3 and 1.2, http/1.1, and the bundled Mozilla roots as the only trust
//! anchors, the same on every system. Since reqwest 0.13 a client that is
//! built without them panics (no crypto provider is installed), for plain
//! http too, so nothing else in the workspace builds one:
//! `every_client_is_made_in_one_place` in `tests/http_client.rs`.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::redirect::Policy;
use rustls::{ClientConfig, RootCertStore};

use super::transport::describe_net_error;
use crate::Error;

/// A client for the server at `base` whose requests end after `timeout`. It
/// follows up to ten redirects.
pub fn http_client(base: &str, timeout: Duration) -> Result<reqwest::blocking::Client, Error> {
    client(base, bundled_roots(), Policy::limited(10), timeout)
}

/// The same for the JSON-RPC of a Bitcoin node, which needs no redirect: none
/// is followed, and the 3xx answer is what the request returns.
pub(super) fn node_client(base: &str, timeout: Duration) -> Result<reqwest::blocking::Client, Error> {
    client(base, bundled_roots(), Policy::none(), timeout)
}

/// Whether the host of `base` is this device: 127.0.0.0/8, ::1, one of them
/// written as an IPv6 address (`::ffff:127.0.0.1`), or `localhost`. A name under
/// `localhost` does not count: what it resolves to depends on the system. The
/// unspecified address (0.0.0.0, ::) counts: dialled, it is this device, so what
/// is sent to it goes to no proxy. The URL is read by the parser of the request
/// itself, so this is the host that is dialled.
pub(super) fn is_loopback_base(base: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base) else { return false };
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    let name = host.strip_suffix('.').unwrap_or(host);
    let this_device = |ip: IpAddr| ip.is_loopback() || ip.is_unspecified();
    name == "localhost" || host.parse().is_ok_and(|ip: IpAddr| this_device(ip.to_canonical()))
}

fn bundled_roots() -> RootCertStore {
    webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect()
}

/// A proxy that the environment names is used for every host but this device.
fn client(base: &str, roots: RootCertStore, redirects: Policy, timeout: Duration) -> Result<reqwest::blocking::Client, Error> {
    let failed = |e: &(dyn std::error::Error + 'static)| Error::Transport(format!("http client: {}", describe_net_error(e)));
    // Deprecated for its lack of post-quantum key exchange, not for a fault.
    // The other provider, aws-lc-rs, is a second crypto library in every build.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let mut tls = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| failed(&e))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"http/1.1".to_vec()];
    let mut builder = reqwest::blocking::Client::builder().timeout(timeout).redirect(redirects).tls_backend_preconfigured(tls);
    if is_loopback_base(base) {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|e| failed(&e))
}

#[cfg(test)]
#[path = "../../tests/common/tls_server.rs"]
mod tls_server;

#[cfg(test)]
mod tests {
    use super::*;
    use super::tls_server::{response, test_ca, Server};
    use crate::chain::transport::send_error;

    const SHORT: Duration = Duration::from_millis(500);

    fn error_of(client: &reqwest::blocking::Client, url: &str) -> Error {
        match client.get(url).send() {
            Err(e) => send_error(e),
            Ok(r) => panic!("{url} answered {}", r.status()),
        }
    }

    /// With the CA of the test server trusted, its certificate is accepted for
    /// its own name only. The first half shows that the second refuses the
    /// name, and that the refusals of `an_unknown_issuer_is_refused` are about
    /// the issuer.
    #[test]
    fn a_wrong_host_name_is_refused() {
        let mut roots = RootCertStore::empty();
        roots.add(test_ca()).unwrap();
        let client = client("https://localhost", roots, Policy::none(), SHORT * 10).unwrap();

        let good = Server::https("localhost", |_, _| response("200 OK", "", "1"));
        let answer = client.get(format!("https://localhost:{}/", good.port)).send().unwrap();
        assert_eq!(answer.text().unwrap(), "1");

        let bad = Server::https("other.example", |_, _| response("200 OK", "", "1"));
        let url = format!("https://localhost:{}/", bad.port);
        assert_eq!(
            error_of(&client, &url),
            Error::Transport(format!(
                "error sending request for url ({url}): client error (Connect): invalid peer certificate: \
                 certificate not valid for name \"localhost\"; certificate is only valid for DnsName(\"other.example\")"
            ))
        );
        assert!(bad.seen().is_empty());
    }

    #[test]
    fn a_loopback_base_is_told_by_its_host() {
        for base in [
            "http://127.0.0.1:18797/regtest/api",
            "http://127.9.8.7:8332",
            "http://localhost:3000/api",
            "https://LocalHost",
            "http://[::1]:3000/api",
            "http://alice:s3cret@127.0.0.1:1",
            "http://localhost.:3000",
            "http://[::ffff:127.0.0.1]:3000",
            "http://[::ffff:7f09:807]",
            "http://0.0.0.0:3000",
            "http://[::]:3000",
            "http://[::ffff:0.0.0.0]",
        ] {
            assert!(is_loopback_base(base), "{base}");
        }
        for base in [
            "https://mempool.space/testnet4/api",
            "http://umbrel.local:3006/api",
            "http://192.168.1.10:3000/api",
            "http://[2001:db8::1]:3000",
            "http://node.localhost:3000/api",
            "http://a.Node.localhost.",
            "http://localhost.example",
            "http://xlocalhost",
            "http://localhost..",
            "http://localhost.local",
            "http://[::ffff:192.168.1.10]:3000",
            "http://[::2]",
            "http://0.0.0.1",
            "http://127.0.0.1.example",
            "http://localhost:1@h.example",
            "http://h.example#@localhost/",
            "http://h.example/x@127.0.0.1",
            "",
        ] {
            assert!(!is_loopback_base(base), "{base}");
        }
    }

    /// The bundled Mozilla list, whole and with nothing added. That both
    /// clients use it is `an_unknown_issuer_is_refused` for a root too many.
    #[test]
    fn the_trusted_roots_are_the_bundled_list() {
        let list = webpki_roots::TLS_SERVER_ROOTS;
        assert!(list.len() > 100, "{} roots", list.len());
        assert_eq!(bundled_roots().roots, list);
        let source = include_str!("http_client.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!(source.matches("client(base, bundled_roots(), ").count(), 2, "both clients");
        assert_eq!(source.matches("bundled_roots()").count(), 3, "and the function itself");
        assert_eq!(source.matches(".with_root_certificates(roots)").count(), 1);
        for other in ["roots.add", "mut roots", ".extend(", "dangerous", "platform_verifier", "tls_certs"] {
            assert!(!source.contains(other), "{other}");
        }
    }

    #[test]
    fn a_silent_server_times_out() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        assert_eq!(
            error_of(&http_client(&url, SHORT).unwrap(), &url),
            Error::Transport(format!("error sending request for url ({url}): operation timed out"))
        );
    }
}

//! The one place that makes an HTTP client.
//!
//! The TLS settings are ours, not the library's defaults: the ring provider,
//! TLS 1.3 and 1.2, http/1.1, and the bundled Mozilla roots as the only trust
//! anchors, the same on every system. Since reqwest 0.13 a client that is
//! built without them panics (no crypto provider is installed), for plain
//! http too, so nothing else in the workspace builds one:
//! `every_client_is_made_in_one_place` in `tests/http_client.rs`.

use std::sync::Arc;
use std::time::Duration;

use rustls::{ClientConfig, RootCertStore};

use super::transport::describe_net_error;
use crate::Error;

/// A client whose requests end after `timeout`.
pub fn http_client(timeout: Duration) -> Result<reqwest::blocking::Client, Error> {
    client_that_trusts(webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect(), timeout)
}

fn client_that_trusts(roots: RootCertStore, timeout: Duration) -> Result<reqwest::blocking::Client, Error> {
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
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .tls_backend_preconfigured(tls)
        .build()
        .map_err(|e| failed(&e))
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
        let client = client_that_trusts(roots, SHORT * 10).unwrap();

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
    fn a_silent_server_times_out() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        assert_eq!(
            error_of(&http_client(SHORT).unwrap(), &url),
            Error::Transport(format!("error sending request for url ({url}): operation timed out"))
        );
    }
}

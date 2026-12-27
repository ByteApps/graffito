//! Which requests go through a proxy that the environment names: none to this
//! device, for either transport. The environment is set on a child process, so
//! no other test sees it.

#[path = "common/tls_server.rs"]
mod tls_server;

use std::process::Command;
use std::time::Duration;

use app_core::chain::{AnyTransport, HttpTransport, Transport};
use tls_server::{response, Server};

const ANSWER: &str = r#"{"result":7,"error":null}"#;
const PORT: &str = "GRAFFITO_TEST_SERVER_PORT";

fn ask_both(base: &str) -> [bool; 2] {
    let explorer = HttpTransport::with_timeout(base, Duration::from_secs(5));
    let node = AnyTransport::new(&format!("bitcoind+{base}"), None).unwrap();
    [explorer.get_text("/x").is_ok(), node.get_text("/blocks/tip/height").is_ok()]
}

/// The child process of the test below; without its variable it does nothing.
#[test]
fn child() {
    let Ok(port) = std::env::var(PORT) else { return };
    for host in ["127.0.0.1", "localhost"] {
        assert_eq!(ask_both(&format!("http://{host}:{port}")), [true; 2], "{host}");
    }
    // Nothing listens there: only the proxy could answer.
    for base in ["http://[::1]:1", "https://127.0.0.1:1"] {
        assert_eq!(ask_both(base), [false; 2], "{base}");
    }
    // The control: a name that does not resolve is answered by the proxy.
    assert_eq!(ask_both("http://node.invalid"), [true; 2]);
}

#[test]
fn a_request_to_this_device_never_uses_a_proxy() {
    let proxy = Server::http(|_, _| response("200 OK", "", ANSWER));
    let server = Server::http(|_, _| response("200 OK", "", ANSWER));
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", "child"]).env(PORT, server.port.to_string());
    for name in ["NO_PROXY", "no_proxy", "REQUEST_METHOD"] {
        child.env_remove(name);
    }
    for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
        child.env(name, format!("http://127.0.0.1:{}", proxy.port));
    }
    let out = child.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let through: Vec<String> = proxy.seen().iter().map(|r| r.lines().next().unwrap().to_string()).collect();
    assert_eq!(through, ["GET http://node.invalid/x HTTP/1.1", "POST http://node.invalid/ HTTP/1.1"], "{text}");
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
    assert_eq!(server.seen().len(), 4);
}

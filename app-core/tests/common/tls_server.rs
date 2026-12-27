//! A local HTTP(S) server for the tests of the HTTP client, with certificates
//! made here from fixed test seeds: nothing is read from a file, and no random
//! draw is needed. Not in `mod.rs`: only the users of it need `rustls` and
//! `ring` as dev-dependencies (`#[path]`).

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    match body.len() {
        n @ 0..=127 => out.push(n as u8),
        n @ 128..=255 => out.extend([0x81, n as u8]),
        n => out.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend(body);
    out
}

fn name(cn: &str) -> Vec<u8> {
    let attribute = [vec![0x06, 3, 0x55, 4, 3], der(0x0c, cn.as_bytes())].concat();
    der(0x30, &der(0x31, &der(0x30, &attribute)))
}

const ED25519: [u8; 7] = [0x30, 5, 0x06, 3, 0x2b, 0x65, 0x70];
const CA_NAME: &str = "Graffito test CA";

/// An X.509 v3 certificate for `subject`, signed by `issuer`. With `dns` it is
/// a server's certificate for that host name, without it a CA's.
fn certificate(subject: &str, key: &Ed25519KeyPair, dns: Option<&str>, issuer: &Ed25519KeyPair) -> Vec<u8> {
    let extension = match dns {
        Some(d) => [vec![0x06, 3, 0x55, 0x1d, 0x11], der(0x04, &der(0x30, &der(0x82, d.as_bytes())))].concat(),
        None => [vec![0x06, 3, 0x55, 0x1d, 0x13, 1, 1, 0xff], der(0x04, &der(0x30, &[1, 1, 0xff]))].concat(),
    };
    let bits = |b: &[u8]| der(0x03, &[&[0u8], b].concat());
    let tbs = der(
        0x30,
        &[
            vec![0xa0, 3, 2, 1, 2],
            vec![2, 1, 1],
            ED25519.to_vec(),
            name(CA_NAME),
            der(0x30, &[der(0x17, b"200101000000Z"), der(0x17, b"490101000000Z")].concat()),
            name(subject),
            der(0x30, &[ED25519.to_vec(), bits(key.public_key().as_ref())].concat()),
            der(0xa3, &der(0x30, &der(0x30, &extension))),
        ]
        .concat(),
    );
    let signature = bits(issuer.sign(&tbs).as_ref());
    der(0x30, &[tbs, ED25519.to_vec(), signature].concat())
}

const CA_SEED: [u8; 32] = [7; 32];
const SERVER_SEED: [u8; 32] = [9; 32];

fn pair(seed: &[u8; 32]) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(seed).unwrap()
}

/// The certificate of the CA that signs every server certificate here.
pub fn test_ca() -> CertificateDer<'static> {
    certificate(CA_NAME, &pair(&CA_SEED), None, &pair(&CA_SEED)).into()
}

pub struct Server {
    pub port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Plain http on 127.0.0.1. `answer` gets the number of the request (from
    /// 0) and its text, and returns the raw response.
    pub fn http(answer: impl Fn(usize, &str) -> String + Send + 'static) -> Server {
        Server::start(None, answer)
    }

    /// https on 127.0.0.1 with a certificate of [`test_ca`] for `dns`.
    #[allow(deprecated)] // The ring provider: see `chain::http_client`.
    pub fn https(dns: &str, answer: impl Fn(usize, &str) -> String + Send + 'static) -> Server {
        let mut key = vec![0x30, 0x2e, 2, 1, 0, 0x30, 5, 0x06, 3, 0x2b, 0x65, 0x70, 4, 0x22, 4, 0x20];
        key.extend(SERVER_SEED);
        let cert = certificate("server", &pair(&SERVER_SEED), Some(dns), &pair(&CA_SEED));
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.into()], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)))
            .unwrap();
        Server::start(Some(Arc::new(config)), answer)
    }

    fn start(tls: Option<Arc<rustls::ServerConfig>>, answer: impl Fn(usize, &str) -> String + Send + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
                match &tls {
                    None => serve(stream, &log, &answer),
                    Some(config) => {
                        let conn = rustls::ServerConnection::new(config.clone()).unwrap();
                        serve(rustls::StreamOwned::new(conn, stream), &log, &answer);
                    }
                }
            }
        });
        Server { port, seen }
    }

    /// The text of every request that arrived so far.
    pub fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

/// One request and its answer; a client that gives up in the handshake is no
/// request.
fn serve(mut stream: impl Read + Write, log: &Mutex<Vec<String>>, answer: &impl Fn(usize, &str) -> String) {
    let mut text = Vec::new();
    let mut byte = [0u8; 1];
    let read = |text: &mut Vec<u8>, stream: &mut dyn Read, byte: &mut [u8; 1]| match stream.read(byte) {
        Ok(1) => {
            text.push(byte[0]);
            true
        }
        _ => false,
    };
    while !text.ends_with(b"\r\n\r\n") {
        if !read(&mut text, &mut stream, &mut byte) {
            return;
        }
    }
    let head = String::from_utf8_lossy(&text).to_lowercase();
    let length = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |n| n.parse().unwrap());
    let end = text.len() + length;
    while text.len() < end && read(&mut text, &mut stream, &mut byte) {}
    let text = String::from_utf8_lossy(&text).into_owned();
    let number = {
        let mut log = log.lock().unwrap();
        log.push(text.clone());
        log.len() - 1
    };
    let _ = stream.write_all(answer(number, &text).as_bytes());
    let _ = stream.flush();
}

/// A whole response that ends the connection.
pub fn response(status: &str, headers: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}", body.len())
}

/// The first TLS record a client sends to a server that then hangs up.
pub fn client_hello(connect: impl FnOnce(u16)) -> Vec<u8> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let reader = std::thread::spawn(move || {
        let (mut stream, _): (TcpStream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut head = [0u8; 5];
        stream.read_exact(&mut head).unwrap();
        assert_eq!(head[0], 22, "a handshake record");
        let mut body = vec![0u8; u16::from_be_bytes([head[3], head[4]]) as usize];
        stream.read_exact(&mut body).unwrap();
        body
    });
    connect(port);
    reader.join().unwrap()
}

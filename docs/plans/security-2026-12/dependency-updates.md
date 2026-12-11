# Security dependency updates (Cargo.lock only)

Part of the Dec 2026 security audit follow-up.

## Intent
`cargo audit` reported 28 vulnerability advisories on main (0.1.17). Clear
every one that a semver-compatible update fixes, without touching
Cargo.toml requirements or code.

## Change
Lockfile-only `cargo update -p ...`:
rustls 0.23.41 -> 0.23.48 (4 advisories, incl. a ServerHello downgrade to
classical key exchange), rustls-webpki 0.103.13 -> 0.103.17, webpki-roots
1.0.8 -> 1.0.12, serde_json 1.0.150 -> 1.0.157 (3), url 2.5.8 -> 2.5.9,
quinn-proto, quinn-udp, tokio, crossbeam-epoch, event-listener,
pulldown-cmark, rustix 1.1.x, webbrowser.

This supersedes Dependabot PR #50 (rustls 0.23.46); #50 is left for the
maintainer to close.

## Left for separate, reviewed upgrades (need a semver-major bump)
- crypto-bigint 0.5 timing issues (via k256 0.13; fixed in 0.7.6)
- curve25519-dalek 4.1 AVX-512 bug (via pgp; fixed in 5.1)
- rsa 0.9 Marvin attack, ml-dsa 0.0.4 timing (via pgp, paths unused here)
- quick-xml 0.39, lru 0.16 (UI toolkit dependencies)

## Verified
- `cargo audit`: 28 -> 6 vulnerabilities.
- `cargo test --no-fail-fast -p notes-core -p app-core -p graffito-core`:
  all pass except `core_rpc_conformance` and `electrum_conformance`, which
  need a live regtest node / Electrum server and fail the same way on main.
- Not verified here: the macOS/iOS/Android app builds.

## Risks
- A patch release can still change behaviour. rustls and tokio are the
  ones on the network path; the core test suites pass, and the CI added
  in #57 builds the apps.
- Six advisories stay open until the semver-major upgrades above. Each of
  those needs its own review, because k256 and pgp sit on the signing and
  key-import paths.
- If #50 (Dependabot) merges first, this lockfile change conflicts and
  needs a rebase; closing #50 is the maintainer's call.

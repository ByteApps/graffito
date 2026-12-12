//! Prints the golden interface dump of a built bridge library.
//!
//!     cargo run -q -p graffito-ffi --bin contract-dump -- <libgraffito_ffi.a|.dylib|.so>
//!
//! `scripts/build-bridge.sh --contract` writes it to
//! `graffito-ffi/contract/interface.txt`.
#[path = "../contract_dump.rs"]
mod contract_dump;

fn main() {
    let path = std::env::args().nth(1).expect("usage: contract-dump <library>");
    let items = contract_dump::metadata_of(std::path::Path::new(&path)).expect("read UniFFI metadata");
    print!("{}", contract_dump::dump(items, graffito_shell::CONTRACT_VERSION));
}

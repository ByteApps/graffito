# ML-KEM encapsulation-key check (FIPS 203 §7.2)

Part of the Dec 2026 security audit follow-up.

## Intent
A contact's ML-KEM public key (ek) is accepted today if it has the right
length. FIPS 203 §7.2 also requires every 12-bit coefficient to be reduced
mod q (`ByteEncode12(ByteDecode12(ek)) == ek`). ml-kem 0.2.x does not run
that half of the check, so a malformed key is accepted and encapsulated to
without complaint.

## Plan
1. `notes-core/src/pq.rs`: add `pub fn check_ek(alg, ek)` (length + decode
   / re-encode round trip). Call it from `encapsulate` and `import_public`.
   Validation only: no wire-format or derivation change, so the frozen
   protocol vectors are untouched.
2. `app-core/src/pgp_import.rs`: run the same check on native public armor
   and on the ek extracted from an OpenPGP algorithm-35 subkey; a failure
   is `ImportError::WrongAlg` with a user-facing message.
3. Later, separately: moving to ml-kem 0.3 (which runs the check itself)
   is a dependency upgrade with its own review.

## Tests (written first, failed before the fix)
- `pq::tests::check_ek_*`, `import_public_rejects_non_canonical_ek`,
  `encapsulate_refuses_non_canonical_ek`
- `pgp_import::tests::native_public_rejects_non_canonical_ek`
- `native_public_round_trips_all_levels` now uses a real keygen ek; its old
  `i % 256` byte pattern was itself an invalid key.

## Done when
`cargo test -p notes-core -p app-core -p graffito-core` passes (the
`core_rpc_conformance` suite needs a regtest node and is unaffected).

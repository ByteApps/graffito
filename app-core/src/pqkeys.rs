//! Per-notebook seed-derived ML-KEM receive keys (post-quantum note
//! support, `../../reports/GRAFFITO-ENCRYPTION-LAYERS.md`): one keypair per
//! (notebook, ML-KEM level), deterministic from the seed so recovery from
//! the seed words reproduces exactly the same key every time.
//!
//! # Derivation, FROZEN once shipped
//!
//! ```text
//! child  = CKDpriv(master, m/20561'/0'/network'/account'/index')
//! seed64 = HKDF-SHA256(salt = "graffito/mlkem/bip32", ikm = child.key)
//!            .expand(info = "mlkem-seed" || alg_id(1), 64)
//! MlKemKeypair::from_seed(alg, &seed64)
//! ```
//!
//! The child key comes from `derive::mlkem_child_key` (held by
//! `identity::MlKemRoot`), the HKDF step from notes-core
//! (`notes_core::pq::mlkem_keypair_from_child_key`), so the device app and
//! this one derive byte-identical keys. Every level of the path is
//! hardened, and it never touches a secp256k1 leaf whose public key is on
//! chain. Only material with a BIP-32 master (seed words or a master
//! xprv) has a derived receive key; an account xprv, WIF or hex key has
//! none, and its owner can use a generated "My quantum key" instead. An
//! earlier leaf-derived scheme was removed before the first public
//! release. See docs/plans/security-2026-12/mlkem-derivation-v2.md.
//!
//! `alg_id` (`notes_core::pq::MlKemAlg::id()`) in the HKDF `info` makes
//! the three levels independent draws from the same child key, so
//! compromising one level's decapsulation key reveals nothing about the
//! other two.

use serde::{Deserialize, Serialize};

use notes_core::pq::{MlKemAlg, MlKemKeypair, MlKemSecret};
use zeroize::Zeroizing;

use crate::passphrase::MlKemLevel;

/// [`MlKemLevel`] (this crate's UI-facing enum, also used by
/// `passphrase::SecurityChoice`) <-> [`MlKemAlg`] (notes-core's crypto-
/// facing enum, also used by `compose::ComposeRequest::pq_mlkem`) — the
/// two exist for different audiences (UI copy/labels vs. the actual
/// `SealLayers` the compose path builds) but always name the same three
/// parameter sets, so converting between them is total in both
/// directions.
pub fn pq_alg(level: MlKemLevel) -> MlKemAlg {
    match level {
        MlKemLevel::MlKem512 => MlKemAlg::MlKem512,
        MlKemLevel::MlKem768 => MlKemAlg::MlKem768,
        MlKemLevel::MlKem1024 => MlKemAlg::MlKem1024,
    }
}

/// The inverse of [`pq_alg`].
pub fn from_pq_alg(alg: MlKemAlg) -> MlKemLevel {
    match alg {
        MlKemAlg::MlKem512 => MlKemLevel::MlKem512,
        MlKemAlg::MlKem768 => MlKemLevel::MlKem768,
        MlKemAlg::MlKem1024 => MlKemLevel::MlKem1024,
    }
}

/// The notebook's ML-KEM receive keypair at `alg`, the one to advertise
/// to contacts and show in the app (see the module doc). `None` for
/// watch-only and for material without a BIP-32 master.
pub fn receive_keypair(ident: &crate::identity::AppIdentity, alg: MlKemAlg) -> Option<MlKemKeypair> {
    ident.mlkem_root().map(|root| root.keypair(alg))
}

/// The notebook's own decapsulation secrets at all three levels, the set
/// a scan tries against every RECEIVED, KEM-flagged locked note
/// (`store::Store::apply_bundle`'s `mlkem_secrets` parameter,
/// `store::Store::unlock_note`'s `secrets` parameter). Order is
/// `[512, 768, 1024]`; callers that also hold imported secrets append
/// those themselves. Empty when there is no [`receive_keypair`]. Trying a
/// wrong secret is safe: ML-KEM implicit rejection yields a random shared
/// secret and the AEAD tag check fails. The Vec has room for one more secret,
/// so appending an imported one does not leave the old buffer unwiped.
pub fn receive_secrets(ident: &crate::identity::AppIdentity) -> Vec<MlKemSecret> {
    match ident.mlkem_root() {
        Some(root) => {
            let mut secrets = Vec::with_capacity(ALL_ALGS.len() + 1);
            secrets.extend(ALL_ALGS.into_iter().map(|alg| root.keypair(alg).secret()));
            secrets
        }
        None => Vec::new(),
    }
}

const ALL_ALGS: [MlKemAlg; 3] = [MlKemAlg::MlKem512, MlKemAlg::MlKem768, MlKemAlg::MlKem1024];

/// Graffito-native PRIVATE armor for a derived (or any other) keypair —
/// thin passthrough to `notes_core::pq::export_private` so callers never
/// need to reach into notes-core directly for this.
pub fn export_private_armor(kp: &MlKemKeypair) -> Zeroizing<String> {
    notes_core::pq::export_private(kp.alg(), kp.seed())
}

/// Graffito-native PUBLIC armor — what a contact receives when sharing
/// this notebook's pq receive key (round-trips through
/// [`crate::pgp_import::parse_mlkem_key`]/[`set_contact_pq_key`] on the
/// other end).
pub fn export_public_armor(kp: &MlKemKeypair) -> String {
    notes_core::pq::export_public(kp.alg(), kp.ek())
}

/// Human-checkable fingerprint (short hex, grouped in fours) — passthrough
/// to `MlKemKeypair::fingerprint`, exposed here so callers that only
/// import app-core's `pqkeys` module (not notes-core directly) can still
/// show a confirmation string after a keypair derivation or import.
pub fn fingerprint(kp: &MlKemKeypair) -> String {
    kp.fingerprint()
}

/// Bridge a successful [`crate::pgp_import::parse_mlkem_key`] SECRET-key
/// import into this crate's own native PRIVATE armor — the ONE form the
/// app layer persists an imported ML-KEM secret in (its `pq-imported`
/// keychain account), regardless of whether the original was an OpenPGP
/// key or graffito-native armor. Also hands back the reconstructed
/// [`MlKemKeypair`] so the caller can show a fingerprint/level immediately
/// without re-parsing the armor it just wrote.
///
/// Errors:
/// - `imported.secret` is `None` (a public-only key/cert): "public key
///   only — it can't receive notes; import it on a contact instead" — the
///   exact UI-facing guidance for this case (use [`set_contact_pq_key`]
///   instead).
/// - `imported.secret` is [`crate::pgp_import::MlKemSecretMaterial::Expanded`]:
///   this crate's native private armor only has a slot for the 64-byte
///   seed form (see `pgp_import`'s module doc for why every real source —
///   rpgp 0.20 and graffito-native alike — is Seed-only in practice; this
///   branch exists only so the match stays exhaustive against the wider
///   wire format `MlKemSecretMaterial` documents).
pub fn import_to_native_private(
    imported: &crate::pgp_import::ImportedMlKem,
) -> Result<(MlKemKeypair, Zeroizing<String>), String> {
    use crate::pgp_import::MlKemSecretMaterial;

    let seed = match &imported.secret {
        Some(MlKemSecretMaterial::Seed(s)) => s,
        Some(MlKemSecretMaterial::Expanded(_)) => {
            return Err(
                "this key's secret material is in an expanded form this app can't store — \
                 re-export it from its original source in seed form"
                    .into(),
            );
        }
        None => {
            return Err(
                "public key only — it can't receive notes; import it on a contact instead".into(),
            );
        }
    };
    let alg = MlKemAlg::from_id(match imported.alg {
        crate::pgp_import::MlKemLevel::MlKem512 => 0x01,
        crate::pgp_import::MlKemLevel::MlKem768 => 0x02,
        crate::pgp_import::MlKemLevel::MlKem1024 => 0x03,
    })
    .expect("pgp_import::MlKemLevel always maps to a valid MlKemAlg id");
    let kp = MlKemKeypair::from_seed(alg, seed);
    let armor = export_private_armor(&kp);
    Ok((kp, armor))
}

/// Generate a fresh, NON-seed-derived ML-KEM keypair for the app's "My
/// quantum key" slot (`plans/PLAN-graffito-quantum-key.md`) — the counterpart to
/// [`import_to_native_private`], writing the SAME native private armor
/// format so the caller stores it in the identical keychain account
/// (`pq-imported`) either way. `extra` is optional caller-supplied entropy
/// (a typed passphrase, dice rolls — any bytes); it is only ever MIXED
/// alongside a full fresh TRNG draw, never a substitute for it — see
/// `notes_core::pq::generate_mlkem_seed`'s doc for the exact rule. Pass an
/// empty slice for no extra entropy, which is byte-equivalent to
/// [`MlKemKeypair::generate`]'s own draw.
///
/// This deliberately never touches the notebook's seed-derived receive key
/// ([`receive_keypair`]) — a self-KEM layer is only meaningful when
/// encapsulated to a keypair with NO seed ancestry (see notes-core
/// `pq.rs`'s self-note-layers section doc), and this is that keypair's
/// only generator.
pub fn generate_native_private(
    level: MlKemLevel,
    extra: &[u8],
) -> Result<(MlKemKeypair, Zeroizing<String>), crate::Error> {
    let kp = MlKemKeypair::generate_with_extra(pq_alg(level), extra)
        .map_err(|e| crate::Error::Store(e.to_string()))?;
    let armor = export_private_armor(&kp);
    Ok((kp, armor))
}

/// Where a notebook's (or a contact's) ML-KEM key comes from — persisted
/// by the app layer (Phase C) in its config, never here (app-core stores
/// no config of its own). The imported SECRET material itself is never
/// held by this type or by app-core at all: only its public fingerprint
/// and declared level, matching app-core's pure/host-testable design —
/// the app layer keychains any imported secret and passes it back in as
/// a plain [`MlKemSecret`] parameter wherever it's needed (`store::
/// Store::apply_bundle`/`unlock_note`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PqKeySource {
    /// This notebook's own seed-derived key at the given level —
    /// [`receive_keypair`]/[`receive_secrets`] reconstruct it on demand
    /// from the seed; nothing about it needs to be stored beyond which
    /// level was chosen.
    Derived(MlKemLevel),
    /// An externally supplied key (an OpenPGP cert's ML-KEM subkey, or
    /// another graffito notebook's exported public key) — identified by
    /// its fingerprint so the UI can show/confirm which key is active
    /// without holding any secret material.
    Imported { fingerprint: String, alg: MlKemLevel },
}

/// Accepts either graffito-native PUBLIC armor or an OpenPGP cert/key
/// (routed through [`crate::pgp_import::parse_mlkem_key`] and re-armored
/// to native public form for storage — a `Contact` only ever holds the
/// native form, never OpenPGP framing) and sets `contact.mlkem_ek`,
/// returning the key's fingerprint for the UI to show as confirmation.
///
/// A SECRET-carrying input (an OpenPGP secret key, or graffito-native
/// PRIVATE armor) is accepted too — only its PUBLIC half is ever stored
/// on the contact (a contact's pq key exists to seal notes TO them, never
/// to decrypt anything ourselves), so no secret material leaks into
/// `Contact::mlkem_ek` even if the caller pastes a full private export by
/// mistake. The error's text is a sentence for the screen, as it is.
pub fn set_contact_pq_key(
    contact: &mut crate::store::Contact,
    input: &str,
) -> Result<String, crate::pgp_import::ImportError> {
    use notes_core::pq::{export_public, fingerprint as pq_fingerprint, import_public};

    // Native public armor first (the common case: a contact shared their
    // exported key directly) — falls through to the OpenPGP/native-private
    // importer for everything else.
    let (alg, ek) = match import_public(input) {
        Ok(v) => v,
        Err(_) => {
            let imported = crate::pgp_import::parse_mlkem_key(input)?;
            let alg = MlKemAlg::from_id(match imported.alg {
                crate::pgp_import::MlKemLevel::MlKem512 => 0x01,
                crate::pgp_import::MlKemLevel::MlKem768 => 0x02,
                crate::pgp_import::MlKemLevel::MlKem1024 => 0x03,
            })
            .expect("pgp_import::MlKemLevel always maps to a valid MlKemAlg id");
            (alg, imported.ek)
        }
    };

    let fp = pq_fingerprint(alg, &ek);
    contact.mlkem_ek = Some(export_public(alg, &ek));
    Ok(fp)
}

/// The compose screen's Quantum-encryption-row caption for a contact's
/// stored pq key: `(level, "<level name> · <fingerprint>")` on success. A
/// `Contact::mlkem_ek` is ALWAYS graffito-native public armor by
/// construction (`set_contact_pq_key` above never stores OpenPGP framing
/// on a contact), so this goes straight through `notes_core::pq::
/// import_public` rather than the fuller `pgp_import::parse_mlkem_key`
/// auto-detection that import-time parsing needs — pure formatting, no
/// crypto, safe to call on every recipient change without re-deriving
/// anything. Callers are expected to cache the result and only recompute
/// it when the resolved recipient address changes (parsing an armored
/// blob on every UI repaint would be wasted work, not incorrectness).
pub fn contact_pq_display(armor: &str) -> Result<(MlKemLevel, String), String> {
    use notes_core::pq::{fingerprint as pq_fingerprint, import_public};
    let (alg, ek) = import_public(armor).map_err(|e| e.to_string())?;
    let level = from_pq_alg(alg);
    Ok((level, format!("{} · {}", level.name(), pq_fingerprint(alg, &ek))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Contact;

    /// A throwaway keypair for the armor/contact tests (they need any
    /// valid keypair, not a seed-derived one).
    fn test_keypair(byte: u8, alg: MlKemAlg) -> MlKemKeypair {
        MlKemKeypair::from_seed(alg, &[byte; 64])
    }

    // ---- alg/level conversion ------------------------------------------

    #[test]
    fn pq_alg_and_from_pq_alg_are_inverses() {
        for level in [MlKemLevel::MlKem512, MlKemLevel::MlKem768, MlKemLevel::MlKem1024] {
            assert_eq!(from_pq_alg(pq_alg(level)), level);
        }
    }

    #[test]
    fn mlkem_level_serde_round_trips_as_plain_variant_names() {
        for (level, name) in [
            (MlKemLevel::MlKem512, "\"MlKem512\""),
            (MlKemLevel::MlKem768, "\"MlKem768\""),
            (MlKemLevel::MlKem1024, "\"MlKem1024\""),
        ] {
            let json = serde_json::to_string(&level).unwrap();
            assert_eq!(json, name);
            let back: MlKemLevel = serde_json::from_str(&json).unwrap();
            assert_eq!(back, level);
        }
    }

    // ---- armor / fingerprint passthroughs -------------------------------

    #[test]
    fn export_private_and_public_armor_round_trip_via_notes_core() {
        let kp = test_keypair(0x55, MlKemAlg::MlKem768);
        let priv_armor = export_private_armor(&kp);
        let pub_armor = export_public_armor(&kp);

        let (alg, seed) = notes_core::pq::import_private(&priv_armor).unwrap();
        assert_eq!(alg, MlKemAlg::MlKem768);
        assert_eq!(&*seed, kp.seed());

        let (alg2, ek) = notes_core::pq::import_public(&pub_armor).unwrap();
        assert_eq!(alg2, MlKemAlg::MlKem768);
        assert_eq!(ek, kp.ek());
    }

    #[test]
    fn fingerprint_matches_notes_core_directly() {
        let kp = test_keypair(0x66, MlKemAlg::MlKem1024);
        assert_eq!(fingerprint(&kp), kp.fingerprint());
        assert_eq!(fingerprint(&kp), notes_core::pq::fingerprint(MlKemAlg::MlKem1024, kp.ek()));
    }

    // ---- import_to_native_private ----------------------------------------

    #[test]
    fn import_to_native_private_accepts_seed_form() {
        use crate::pgp_import::{ImportSource, ImportedMlKem, MlKemLevel as PgpLevel, MlKemSecretMaterial};

        let seed = [0x42u8; 64];
        let expected = MlKemKeypair::from_seed(MlKemAlg::MlKem768, &seed);
        let imported = ImportedMlKem {
            ek: expected.ek().to_vec(),
            secret: Some(MlKemSecretMaterial::Seed(zeroize::Zeroizing::new(seed))),
            source: ImportSource::GraffitoNative,
            alg: PgpLevel::MlKem768,
        };

        let (kp, armor) = import_to_native_private(&imported).unwrap();
        assert_eq!(kp.alg(), MlKemAlg::MlKem768);
        assert_eq!(kp.seed(), &seed);
        assert_eq!(kp.ek(), expected.ek());

        let (alg, round_seed) = notes_core::pq::import_private(&armor).unwrap();
        assert_eq!(alg, MlKemAlg::MlKem768);
        assert_eq!(*round_seed, seed);
    }

    #[test]
    fn import_to_native_private_rejects_public_only() {
        use crate::pgp_import::{ImportSource, ImportedMlKem, MlKemLevel as PgpLevel};

        let imported = ImportedMlKem {
            ek: vec![0u8; MlKemAlg::MlKem768.ek_len()],
            secret: None,
            source: ImportSource::GraffitoNative,
            alg: PgpLevel::MlKem768,
        };
        let err = match import_to_native_private(&imported) {
            Ok(_) => panic!("expected an error"),
            Err(e) => e,
        };
        assert!(err.contains("public key only"), "unexpected error: {err}");
    }

    #[test]
    fn import_to_native_private_rejects_expanded_form() {
        use crate::pgp_import::{ImportSource, ImportedMlKem, MlKemLevel as PgpLevel, MlKemSecretMaterial};

        let imported = ImportedMlKem {
            ek: vec![0u8; MlKemAlg::MlKem768.ek_len()],
            secret: Some(MlKemSecretMaterial::Expanded(zeroize::Zeroizing::new(vec![0u8; 2400]))),
            source: ImportSource::GraffitoNative,
            alg: PgpLevel::MlKem768,
        };
        let err = match import_to_native_private(&imported) {
            Ok(_) => panic!("expected an error"),
            Err(e) => e,
        };
        assert!(err.contains("expanded"), "unexpected error: {err}");
    }

    // ---- set_contact_pq_key ---------------------------------------------

    fn blank_contact() -> Contact {
        Contact {
            address: "bcrt1paddr".into(),
            name: String::new(),
            network: "regtest".into(),
            updated_at: 0,
            synced: false,
            mlkem_ek: None,
        }
    }

    #[test]
    fn set_contact_pq_key_accepts_native_public_armor() {
        let kp = test_keypair(0x77, MlKemAlg::MlKem768);
        let armor = export_public_armor(&kp);
        let mut c = blank_contact();

        let fp = set_contact_pq_key(&mut c, &armor).unwrap();
        assert_eq!(fp, kp.fingerprint());
        assert!(c.mlkem_ek.is_some());

        // Stored form re-parses to the exact same (alg, ek).
        let (alg, ek) = notes_core::pq::import_public(c.mlkem_ek.as_deref().unwrap()).unwrap();
        assert_eq!(alg, MlKemAlg::MlKem768);
        assert_eq!(ek, kp.ek());
    }

    #[test]
    fn set_contact_pq_key_accepts_native_private_armor_but_stores_only_public() {
        // A user pastes a PRIVATE export by mistake (or on purpose, to
        // register "my own" key as a contact for self-testing) — only the
        // public half must ever land on the contact.
        let kp = test_keypair(0x88, MlKemAlg::MlKem512);
        let priv_armor = export_private_armor(&kp);
        let mut c = blank_contact();

        let fp = set_contact_pq_key(&mut c, &priv_armor).unwrap();
        assert_eq!(fp, kp.fingerprint());
        let stored = c.mlkem_ek.clone().unwrap();
        assert!(stored.contains("PUBLIC KEY"));
        assert!(!stored.contains("PRIVATE KEY"));
        let (alg, ek) = notes_core::pq::import_public(&stored).unwrap();
        assert_eq!(alg, MlKemAlg::MlKem512);
        assert_eq!(ek, kp.ek());
    }

    #[test]
    fn set_contact_pq_key_rejects_garbage() {
        let mut c = blank_contact();
        let err = set_contact_pq_key(&mut c, "not a key at all");
        assert!(err.unwrap_err().to_string().starts_with("This doesn't look like an OpenPGP key"));
        assert!(c.mlkem_ek.is_none());
    }

    #[test]
    fn set_contact_pq_key_overwrites_a_previous_key() {
        let kp1 = test_keypair(0x99, MlKemAlg::MlKem512);
        let kp2 = test_keypair(0xaa, MlKemAlg::MlKem1024);
        let mut c = blank_contact();
        set_contact_pq_key(&mut c, &export_public_armor(&kp1)).unwrap();
        let fp2 = set_contact_pq_key(&mut c, &export_public_armor(&kp2)).unwrap();
        assert_eq!(fp2, kp2.fingerprint());
        let (alg, ek) = notes_core::pq::import_public(c.mlkem_ek.as_deref().unwrap()).unwrap();
        assert_eq!(alg, MlKemAlg::MlKem1024);
        assert_eq!(ek, kp2.ek());
    }

    // ---- contact_pq_display ---------------------------------------------

    #[test]
    fn contact_pq_display_reports_level_and_fingerprint() {
        let kp = test_keypair(0x55, MlKemAlg::MlKem1024);
        let armor = export_public_armor(&kp);
        let (level, line) = contact_pq_display(&armor).unwrap();
        assert_eq!(level, MlKemLevel::MlKem1024);
        assert!(line.starts_with("ML-KEM-1024 · "));
        assert!(line.contains(&kp.fingerprint()));
    }

    #[test]
    fn contact_pq_display_matches_the_actual_stored_form() {
        // Exactly the round trip the compose screen exercises: set a
        // contact's key via set_contact_pq_key, then feed the STORED
        // armor (not the original export) into contact_pq_display.
        let kp = test_keypair(0x66, MlKemAlg::MlKem512);
        let mut c = blank_contact();
        set_contact_pq_key(&mut c, &export_public_armor(&kp)).unwrap();
        let (level, line) = contact_pq_display(c.mlkem_ek.as_deref().unwrap()).unwrap();
        assert_eq!(level, MlKemLevel::MlKem512);
        assert!(line.contains(&kp.fingerprint()));
    }

    #[test]
    fn contact_pq_display_rejects_garbage() {
        assert!(contact_pq_display("not a key").is_err());
    }

    // ---- generate_native_private ("My quantum key" generation) ----------

    #[test]
    fn generate_native_private_round_trips_with_matching_level_and_fingerprint() {
        for level in [MlKemLevel::MlKem512, MlKemLevel::MlKem768, MlKemLevel::MlKem1024] {
            let (kp, armor) = generate_native_private(level, b"").unwrap();
            assert_eq!(kp.alg(), pq_alg(level));

            let (alg, seed) = notes_core::pq::import_private(&armor).unwrap();
            assert_eq!(alg, pq_alg(level));
            assert_eq!(&*seed, kp.seed());

            // The armor reconstructs the exact same keypair, so its
            // fingerprint (and therefore ek) matches too.
            let reconstructed = MlKemKeypair::from_seed(alg, &seed);
            assert_eq!(reconstructed.fingerprint(), kp.fingerprint());
            assert_eq!(reconstructed.ek(), kp.ek());
        }
    }

    #[test]
    fn generate_native_private_empty_and_nonempty_extra_both_produce_valid_keypairs() {
        let (empty_kp, _) = generate_native_private(MlKemLevel::MlKem768, b"").unwrap();
        assert_eq!(empty_kp.ek().len(), MlKemAlg::MlKem768.ek_len());

        let (salted_kp, _) =
            generate_native_private(MlKemLevel::MlKem768, b"correct horse battery staple").unwrap();
        assert_eq!(salted_kp.ek().len(), MlKemAlg::MlKem768.ek_len());

        let (dice_kp, _) = generate_native_private(MlKemLevel::MlKem768, b"3 1 4 1 5 9 2 6").unwrap();
        assert_eq!(dice_kp.ek().len(), MlKemAlg::MlKem768.ek_len());
    }

    #[test]
    fn generate_native_private_two_generations_differ() {
        // Same level, same extra-entropy text, twice — the TRNG draw
        // dominates the mix (`generate_mlkem_seed`'s belt-and-suspenders
        // rule), so two calls must never collide.
        let (a, _) = generate_native_private(MlKemLevel::MlKem768, b"same salt").unwrap();
        let (b, _) = generate_native_private(MlKemLevel::MlKem768, b"same salt").unwrap();
        assert_ne!(a.seed(), b.seed());
        assert_ne!(a.ek(), b.ek());

        // And the empty-extra path is likewise never deterministic.
        let (c, _) = generate_native_private(MlKemLevel::MlKem512, b"").unwrap();
        let (d, _) = generate_native_private(MlKemLevel::MlKem512, b"").unwrap();
        assert_ne!(c.seed(), d.seed());
    }
}

/// The receive keys (`receive_keypair`/`receive_secrets`), tested through
/// real identities so the plumbing in `identity::realize` is covered too.
#[cfg(test)]
mod receive_key_tests {
    use super::*;
    use crate::identity::{parse_key_material, realize, AppIdentity};
    use bitcoin::bip32::{DerivationPath, Xpriv};
    use bitcoin::secp256k1::Secp256k1;
    use notes_core::pq::{mlkem_keypair_from_child_key, seal_directed_pq, unlock_received, LockedBody, SealLayers};
    use notes_core::Network;
    use std::str::FromStr;

    const NET: Network = Network::Regtest;
    const MNEMONIC: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    const ALGS: [MlKemAlg; 3] = [MlKemAlg::MlKem512, MlKemAlg::MlKem768, MlKemAlg::MlKem1024];

    fn master_on(net: Network) -> Xpriv {
        let m = bip39::Mnemonic::parse(MNEMONIC).unwrap();
        Xpriv::new_master(crate::derive::btc_network(net), &m.to_seed("")).unwrap()
    }

    fn master() -> Xpriv {
        master_on(NET)
    }

    fn ident_on(net: Network, material: &str, account: u32, index: u32) -> AppIdentity {
        realize(&parse_key_material(material, net).unwrap(), net, account, index).unwrap()
    }

    fn ident(material: &str, account: u32, index: u32) -> AppIdentity {
        ident_on(NET, material, account, index)
    }

    fn ek_of(kp: &MlKemKeypair) -> Vec<u8> {
        kp.ek().to_vec()
    }

    /// The path, written out by hand and walked with the bitcoin crate,
    /// must give the key the app advertises.
    #[test]
    fn mnemonic_notebook_key_comes_from_the_hardened_child() {
        let secp = Secp256k1::new();
        for (account, index) in [(0, 0), (0, 3), (2, 1)] {
            let path = DerivationPath::from_str(&format!("m/20561'/0'/3'/{account}'/{index}'")).unwrap();
            let child = master().derive_priv(&secp, &path).unwrap();
            let id = ident(MNEMONIC, account, index);
            for alg in ALGS {
                let got = receive_keypair(&id, alg).expect("full identity has a receive key");
                let want = mlkem_keypair_from_child_key(&child.private_key.secret_bytes(), alg);
                assert_eq!(ek_of(&got), ek_of(&want), "{alg:?} {account}/{index}");
            }
        }
    }

    /// The bitcoin crate (this app) and notes-core's own BIP-32 (the
    /// device app) must walk the path to the same child key. Pinned to the
    /// same vector as notes-core's `pinned_derivation_vectors_per_level`.
    #[test]
    fn app_and_device_bip32_agree_on_the_child_key() {
        let seed = hex::decode("000102030405060708090a0b0c0d0e0f").unwrap();
        let app_master = Xpriv::new_master(bitcoin::Network::Bitcoin, &seed).unwrap();
        let app_child = crate::derive::mlkem_child_key(&app_master, Network::Mainnet, 0, 0).unwrap();
        let device_master = notes_core::bip32::Xprv::from_seed(&seed).unwrap();
        let device_child = device_master
            .derive_path(&notes_core::pq::mlkem_child_path(Network::Mainnet, 0, 0).unwrap())
            .unwrap();
        assert_eq!(*app_child, device_child.key);
        assert_eq!(
            hex::encode(*app_child),
            "3a3ba7bcb7b308d35350a3ef4d273129af8d467fc9e0b8f54ec10a001b559ef1"
        );
    }

    #[test]
    fn the_key_is_not_derived_from_the_on_chain_leaf() {
        let id = ident(MNEMONIC, 0, 0);
        let leaf = id.leaf_secret().unwrap();
        for alg in ALGS {
            let from_leaf = mlkem_keypair_from_child_key(leaf, alg);
            assert_ne!(ek_of(&receive_keypair(&id, alg).unwrap()), ek_of(&from_leaf));
        }
    }

    #[test]
    fn each_network_gets_its_own_key() {
        let keys: Vec<Vec<u8>> = [Network::Mainnet, Network::Testnet4, Network::Signet, Network::Regtest]
            .into_iter()
            .map(|n| ek_of(&receive_keypair(&ident_on(n, MNEMONIC, 0, 0), MlKemAlg::MlKem768).unwrap()))
            .collect();
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[i + 1..] {
                assert_ne!(a, b, "two networks share a receive key");
            }
        }
    }

    #[test]
    fn master_xprv_and_its_mnemonic_get_the_same_key() {
        let from_words = ident(MNEMONIC, 0, 1);
        let from_xprv = ident(&master().to_string(), 0, 1);
        let a = receive_keypair(&from_words, MlKemAlg::MlKem768).unwrap();
        let b = receive_keypair(&from_xprv, MlKemAlg::MlKem768).unwrap();
        assert_eq!(ek_of(&a), ek_of(&b));
    }

    #[test]
    fn material_without_a_master_has_no_derived_key() {
        let secp = Secp256k1::new();
        let account = master().derive_priv(&secp, &DerivationPath::from_str("m/86'/1'/0'").unwrap()).unwrap();
        let hex_leaf = hex::encode([0x42u8; 32]);
        for material in [account.to_string(), hex_leaf] {
            let id = ident(&material, 0, 0);
            assert!(id.mlkem_root().is_none(), "{} has no master", id.kind);
            assert!(receive_keypair(&id, MlKemAlg::MlKem768).is_none());
            assert!(receive_secrets(&id).is_empty());
        }
    }

    #[test]
    fn receive_secrets_are_the_three_levels_in_order() {
        let id = ident(MNEMONIC, 0, 0);
        let secrets = receive_secrets(&id);
        assert!(secrets.capacity() > secrets.len(), "room for an imported secret without reallocating");
        assert_eq!(secrets.len(), 3);
        for (i, alg) in ALGS.iter().enumerate() {
            let MlKemSecret::Seed(s) = &secrets[i] else { panic!("seed form") };
            assert_eq!(s, receive_keypair(&id, *alg).unwrap().seed());
        }
    }

    #[test]
    fn a_note_sealed_to_the_receive_key_opens() {
        let me = ident(MNEMONIC, 0, 0);
        let my = me.full().unwrap();
        let sender = notes_core::bundle::Identity::from_app_seed(&[0xA1; 32]).unwrap();
        let outpoint = [9u8; 36];
        let kp = receive_keypair(&me, MlKemAlg::MlKem768).unwrap();
        let (pq_flags, body) = seal_directed_pq(
            &sender.tweaked_seckey,
            &sender.output_x,
            &my.output_x,
            &outpoint,
            b"hello",
            SealLayers { mlkem_ek: Some((MlKemAlg::MlKem768, kp.ek())), password: None },
        )
        .unwrap();
        let locked = LockedBody {
            pq_flags,
            body,
            sender_x: sender.output_x,
            recipient_x: my.output_x,
            outpoint,
        };
        let opened = receive_secrets(&me)
            .iter()
            .find_map(|s| unlock_received(&locked, &my.tweaked_seckey, Some(s), None).ok());
        assert_eq!(opened.as_deref(), Some(&b"hello"[..]));
    }

    #[test]
    fn watch_only_has_no_receive_key() {
        let secp = Secp256k1::new();
        let account = master().derive_priv(&secp, &DerivationPath::from_str("m/86'/1'/0'").unwrap()).unwrap();
        let xpub = bitcoin::bip32::Xpub::from_priv(&secp, &account);
        let id = ident(&xpub.to_string(), 0, 0);
        assert!(id.is_watch());
        assert!(receive_keypair(&id, MlKemAlg::MlKem768).is_none());
        assert!(receive_secrets(&id).is_empty());
    }
}

//! Recovery phrases an import asks about first: published examples, and
//! phrases with many repeated words. Everything happens in memory: nothing is
//! logged or sent, and no copy of the words is made.
//!
//! This is not a measure of how random a phrase is. That cannot be seen from
//! a finished phrase, so no answer here says that one is good.

use crate::identity::KeyMaterial;

/// Why an import asks before it takes a phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhraseConcern {
    /// It is one of [`PUBLISHED`].
    Published,
    /// At least a quarter of its words are repeats ([`many_repeats`]).
    Repeated,
}

/// The reason to ask about `m`, if there is one. A published example is only
/// that, whatever its words. Private keys and account keys have none.
pub fn phrase_concern(m: &KeyMaterial) -> Option<PhraseConcern> {
    let KeyMaterial::Mnemonic(m) = m else { return None };
    // The parser has lowercased the words and dropped the extra white space.
    if PUBLISHED.iter().any(|p| m.words().eq(p.split(' '))) {
        return Some(PhraseConcern::Published);
    }
    many_repeats(m.word_indices()).then_some(PhraseConcern::Repeated)
}

/// Whether at least a quarter of the words already stand further ahead in the
/// phrase: 3 of 12, 5 of 18, 6 of 24.
///
/// One repeat is common (1 in 32 random phrases of 12 words, 1 in 8 of 24),
/// so the number of repeats decides. A random phrase gets this far once in
/// 390 thousand (12 words), 300 million (18) and 850 million (24); see
/// `random_phrases_are_not_called_repeated`.
fn many_repeats(words: impl Iterator<Item = usize> + Clone) -> bool {
    let repeats = words.clone().enumerate().filter(|(i, w)| words.clone().take(*i).any(|before| before == *w)).count();
    repeats * 4 >= words.count()
}

/// Widely published phrases of 12, 18 and 24 words, lowercase, single spaces.
/// Each was read from the source named above it. One that repeats a word all
/// through ("all all all ...") needs no entry: [`many_repeats`] finds it.
const PUBLISHED: &[&str] = &[
    // The English test vectors BIP-39 links to (vectors.json of python-mnemonic),
    // all of 12, 18 and 24 words, in the order of the file.
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
    "legal winner thank year wave sausage worth useful legal winner thank yellow",
    "letter advice cage absurd amount doctor acoustic avoid letter advice cage above",
    "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong",
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon agent",
    "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal will",
    "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter always",
    "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo when",
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art",
    "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title",
    "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic bless",
    "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo vote",
    "ozone drill grab fiber curtain grace pudding thank cruise elder eight picnic",
    "gravity machine north sort system female filter attitude volume fold club stay feature office ecology stable narrow fog",
    "hamster diagram private dutch cause delay private meat slide toddler razor book happy fancy gospel tennis maple dilemma loan word shrug inflict delay length",
    "scheme spot photo card baby mountain device kick cradle pact join borrow",
    "horn tenant knee talent sponsor spell gate clip pulse soap slush warm silver nephew swap uncle crack brave",
    "panda eyebrow bullet gorilla call smoke muffin taste mesh discover soft ostrich alcohol speed nation flash devote level hobby quick inner drive ghost inside",
    "cat swing flag economy stadium alone churn speed unique patch report train",
    "light rule cinnamon wrap drastic word pride squirrel upgrade then income fatal apart sustain crack supply proud access",
    "all hour make first leader extend hole alien behind guard gospel lava path output census museum junior mass reopen famous sing advance salt reform",
    "vessel ladder alter error federal sibling chat ability sun glass valve picture",
    "scissors invite lock maple supreme raw rapid void congress muscle digital elegant little brisk hair mango congress clump",
    "void come effort suffer camp survey warrior heavy shoot primary clutch crush open amazing screen patrol group space point ten exist slush involve unfold",
    // BIP-49, BIP-84 and BIP-86 use the first vector above; these are the results of the BIP-85
    // test vectors.
    "girl mad pet galaxy egg matter matrix prison refuse sense ordinary nose",
    "near account window bike charge season chef number sketch tomorrow excuse sniff circle vital hockey outdoor supply token",
    "puppy ocean match cereal symbol another shed magic wrap hammer bulb intact gadget divorce twin tonight reason outdoor destroy simple truth cigar social volcano",
    // The books Mastering Bitcoin and Mastering Ethereum, chapter 5.
    "army van defense carry jealous true garbage claim echo media make crunch",
    "cake apple borrow silk endorse fitness top denial coil riot stay wolf luggage oxygen faint major edit measure invite love trap field dilemma oblige",
    "wolf juice proud gown wool unfair wall cliff insect more detail hub",
    // The default accounts of Hardhat, Foundry (Anvil) and Truffle's wallet provider tests, and
    // the Substrate development phrase.
    "test test test test test test test test test test test junk",
    "candy maple cake sugar pudding cream honey rich smooth crumble sweet treat",
    "bottom drive obey lake curtain smoke basket hold race lonely fit walk",
    // The test vectors of the SeedQR format specification.
    "attack pizza motion avocado network gather crop fresh patrol unusual wild holiday candy pony ranch winter theme error hybrid van cereal salon goddess expire",
    "atom solve joy ugly ankle message setup typical bean era cactus various odor refuse element afraid meadow quick medal plate wisdom swap noble shallow",
    "sound federal bonus bleak light raise false engage round stock update render quote truck quality fringe palace foot recipe labor glow tortoise potato still",
    "forum undo fragile fade shy sign arrest garment culture tube off merit",
    "good battle boil exact add seed angle hurry success glad carbon whisper",
    "approve fruit lens brass ring actual stool coin doll boss strong rate",
    "dignity utility vacant shiver thought canoe feel multiply item youth actor coyote",
    "corn voice scrap arrow original diamond trial property benefit choose junk lock",
    "vocal tray giggle tool duck letter category pattern train magnet excite swamp",
    "vacuum bridge buddy supreme exclude milk consider tail expand wasp pattern nuclear",
    // The default phrases of the public emulators and test suites of three hardware signers.
    "glory promote mansion idle axis finger extra february uncover one trip resource lawn turtle enact monster seven myth punch hobby comfort wild raise skin",
    "wife shiver author away frog air rough vanish fantasy frozen noodle athlete pioneer citizen symptom firm much faith extend rare axis garment kiwi clarify",
    "alcohol woman abuse must during monitor noble actual mixed trade anger aisle",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::parse_key_material;
    use notes_core::Network;
    use sha2::Digest;

    fn concern(text: &str) -> Option<PhraseConcern> {
        phrase_concern(&parse_key_material(text, Network::Mainnet).unwrap_or_else(|e| panic!("{text}: {e}")))
    }

    /// A mistyped entry would match nothing: every one is a valid phrase, in
    /// the form it is compared in, and there once.
    #[test]
    fn every_published_phrase_is_valid_and_recognised() {
        for (i, p) in PUBLISHED.iter().enumerate() {
            assert_eq!(concern(p), Some(PhraseConcern::Published), "{p}");
            assert_eq!(p.split_whitespace().collect::<Vec<_>>().join(" "), p.to_lowercase(), "{p}");
            assert!(!PUBLISHED[..i].contains(p), "twice: {p}");
        }
        for n in [12, 18, 24] {
            assert!(PUBLISHED.iter().any(|p| p.split(' ').count() == n), "{n} words");
        }
    }

    /// The test vectors again, made from their entropy.
    #[test]
    fn the_bip39_vectors_are_all_there() {
        let entropy = [
        "00000000000000000000000000000000",
        "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f",
        "80808080808080808080808080808080",
        "ffffffffffffffffffffffffffffffff",
        "000000000000000000000000000000000000000000000000",
        "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f",
        "808080808080808080808080808080808080808080808080",
        "ffffffffffffffffffffffffffffffffffffffffffffffff",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f",
        "8080808080808080808080808080808080808080808080808080808080808080",
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        "9e885d952ad362caeb4efe34a8e91bd2",
        "6610b25967cdcca9d59875f5cb50b0ea75433311869e930b",
        "68a79eaca2324873eacc50cb9c6eca8cc68ea5d936f98787c60c7ebc74e6ce7c",
        "c0ba5a8e914111210f2bd131f3d5e08d",
        "6d9be1ee6ebd27a258115aad99b7317b9c8d28b6d76431c3",
        "9f6a2878b2520799a44ef18bc7df394e7061a224d2c33cd015b157d746869863",
        "23db8160a31d3e0dca3688ed941adbf3",
        "8197a4a47f0425faeaa69deebc05ca29c0a5b5cc76ceacc0",
        "066dca1a2bb7e8a1db2832148ce9933eea0f3ac9548d793112d9a95c9407efad",
        "f30f8c1da665478f49b001d94c5fc452",
        "c10ec20dc3cd9f652c7fac2f1230f7a3c828389a14392f05",
        "f585c11aec520db57dd353c69554b21a89b20fb0650966fa0a9d6f74fd989d8f",
        ];
        for (e, listed) in entropy.iter().zip(PUBLISHED) {
            let m = bip39::Mnemonic::from_entropy(&hex::decode(e).unwrap()).unwrap();
            assert_eq!(m.to_string(), *listed);
        }
    }

    #[test]
    fn case_and_white_space_do_not_hide_a_published_phrase() {
        let p = PUBLISHED[0];
        for text in [p.to_uppercase(), format!("\n  {}\t", p.replace(' ', "  \n")), p.replace("about", "About")] {
            assert_eq!(concern(&text), Some(PhraseConcern::Published), "{text:?}");
        }
        // Another valid last word makes another phrase.
        let near = p.replace("about", "actual");
        assert_eq!(concern(&near), Some(PhraseConcern::Repeated));
    }

    /// `n` words, the first `n - repeats` all different and then the first one
    /// again and again.
    fn with_repeats(n: usize, repeats: usize) -> impl Iterator<Item = usize> + Clone {
        (0..n).map(move |i| if i < n - repeats { i + 1 } else { 1 })
    }

    #[test]
    fn a_quarter_of_repeats_is_the_limit() {
        for (n, limit) in [(12, 3), (18, 5), (24, 6)] {
            for r in 0..n {
                assert_eq!(many_repeats(with_repeats(n, r)), r >= limit, "{r} repeats in {n} words");
            }
        }
        // Where they stand does not matter: pairs, blocks, three words mixed.
        assert!(many_repeats([1, 1, 2, 2, 3, 3, 4, 5, 6, 7, 8, 9].into_iter()));
        assert!(many_repeats([1, 2, 3, 4, 5, 6, 7, 8, 9, 1, 2, 3].into_iter()));
        assert!(many_repeats([1, 2, 1, 3, 2, 1, 3, 1, 2, 1, 3, 1].into_iter()));
        assert!(!many_repeats([1, 1, 2, 2, 3, 4, 5, 6, 7, 8, 9, 10].into_iter()));
    }

    #[test]
    fn a_phrase_with_many_repeats_is_recognised() {
        // Twelve times the same word can be a valid phrase, and is no entry.
        assert_eq!(concern(&["all"; 12].join(" ")), Some(PhraseConcern::Repeated));
        assert_eq!(concern(&["type"; 12].join(" ")), Some(PhraseConcern::Repeated));
    }

    #[test]
    fn other_keys_have_no_concern() {
        for text in [
            "1111111111111111111111111111111111111111111111111111111111111111",
            "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi",
        ] {
            assert_eq!(concern(text), None);
        }
    }

    /// Exact: the chance that `n` independent words out of 2048 have at least
    /// `limit` repeats.
    fn false_alarm(n: usize, limit: usize) -> f64 {
        let mut distinct = vec![0.0; n + 1]; // chance of each number of different words
        distinct[0] = 1.0;
        for _ in 0..n {
            for k in (0..=n).rev() {
                let new = if k > 0 { distinct[k - 1] * (2048 - (k - 1)) as f64 / 2048.0 } else { 0.0 };
                distinct[k] = distinct[k] * k as f64 / 2048.0 + new;
            }
        }
        distinct[..=n - limit].iter().sum()
    }

    #[test]
    fn random_phrases_are_not_called_repeated() {
        for (n, limit, one_in) in [(12, 3, 3.9e5), (18, 5, 2.9e8), (24, 6, 8.5e8)] {
            let p = false_alarm(n, limit);
            assert!(p < 1.0 / one_in && p > 0.9 / one_in, "{n} words: 1 in {:.3e}", 1.0 / p);
        }
        assert!((1.0 / false_alarm(12, 1) - 31.5).abs() < 0.1, "one repeat is common");
        for i in 0..2_000u32 {
            let entropy = sha2::Sha256::digest(i.to_be_bytes());
            let m = bip39::Mnemonic::from_entropy(&entropy[..[16, 24, 32][i as usize % 3]]).unwrap();
            assert_eq!(phrase_concern(&KeyMaterial::Mnemonic(m)), None, "{i}");
        }
    }
}

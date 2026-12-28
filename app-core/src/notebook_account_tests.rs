//! Tests of `notebook_account`. Keys come from published test vectors.

use super::*;
use crate::identity::parse_key_material;
use bitcoin::bip32::Xpriv;
use bitcoin::secp256k1::Secp256k1;
use notes_core::note_format::own_cards::OwnCards;
use serde_json::{json, Value};

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
/// The published account key of BIP-84 (m/84'/0'/0' of `PHRASE`).
const ZPUB: &str = "zpub6rFR7y4Q2AijBEqTUquhVz398htDFrtymD9xYYfG1m4wAcvPhXNfE3EfH1r1ADqtfSdVCToUG868RvUUkgDKf31mGDtKsAYz2oz2AGutZYs";

fn phrase() -> KeyMaterial {
    parse_key_material(PHRASE, Network::Mainnet).unwrap()
}

fn notebook() -> Notebook {
    Notebook::from_key(&phrase(), Network::Mainnet, 0).unwrap()
}

fn book() -> AddressBook {
    AddressBook::new(&notebook()).unwrap()
}

/// A book in which these indexes are used and confirmed.
fn book_with(receive: &[u32], change: &[u32]) -> AddressBook {
    let mut b = book();
    for (chain, list) in [(RECEIVE, receive), (CHANGE, change)] {
        for i in list {
            b.mark_used(chain, *i, true).unwrap();
        }
    }
    b
}

/// The public key of an account, made with the bitcoin crate alone.
fn xpub_at(master: &Xpriv, path: [u32; 3]) -> Xpub {
    let secp = Secp256k1::new();
    let path = path.map(|i| ChildNumber::from_hardened_idx(i).unwrap());
    Xpub::from_priv(&secp, &master.derive_priv(&secp, &path).unwrap())
}

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../docs/note-format-vectors.json")).unwrap()
}

fn network(number: &Value) -> Network {
    match number.as_u64().unwrap() {
        0 => Network::Mainnet,
        1 => Network::Testnet4,
        2 => Network::Signet,
        3 => Network::Regtest,
        n => panic!("network {n}"),
    }
}

/// Reserves the next change index; the id is for tests that release it.
fn reserve(b: &mut AddressBook) -> Result<u32, Error> {
    b.reserve_change().map(|r| r.index)
}

fn pending(b: &AddressBook) -> Vec<u32> {
    b.pending_change().map(|r| r.index).collect()
}

fn release(b: &mut AddressBook, index: u32) {
    let id = b.pending_change().find(|r| r.index == index).expect("pending").id;
    b.release_change(id).unwrap();
}

/// The transaction with this change index is handed to the network.
fn send(b: &mut AddressBook, index: u32) {
    let id = b.pending_change().find(|r| r.index == index).expect("pending").id;
    b.mark_sent(id).unwrap();
}

fn message<T>(r: Result<T, Error>) -> String {
    r.err().expect("an error").to_string()
}

// --- addresses ---

#[test]
fn bip84_published_vectors_from_the_phrase_and_from_the_account_key() {
    let mut raw = bitcoin::base58::decode_check(ZPUB).unwrap();
    raw[..4].copy_from_slice(&[0x04, 0x88, 0xB2, 0x1E]); // the same key with the prefix `xpub`
    let xpub = Xpub::decode(&raw).unwrap();
    for n in [notebook(), Notebook::from_account_xpub(&xpub, None, Network::Mainnet).unwrap()] {
        assert_eq!((n.number(), n.path().as_str()), (0, "m/84'/0'/0'"));
        assert_eq!(n.address(RECEIVE, 0).unwrap().address, "bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu");
        assert_eq!(n.mailbox(0).unwrap().address, "bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu");
        assert_eq!(n.address(RECEIVE, 1).unwrap().address, "bc1qnjg0jd8228aq7egyzacy8cys3knf9xvrerkf9g");
        assert_eq!(n.address(CHANGE, 0).unwrap().address, "bc1q8c6fshw2dlwun7ekn9qwf37cu2rn755upcp6el");
    }
    let key = notebook().private_key(&phrase(), RECEIVE, 0).unwrap();
    let wif = "KyZpNDKnfs94vbrwhJneDi77V6jF64PWPF8x5cdJb8ifgg2DUc9d";
    assert_eq!(key.seckey.as_slice(), bitcoin::PrivateKey::from_wif(wif).unwrap().inner.secret_bytes().as_slice());
}

#[test]
fn addresses_of_the_note_format_vectors() {
    let v = vectors();
    let rows = v["keys"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for row in rows {
        let net = network(&row["network"]);
        let number = row["notebook"].as_u64().unwrap() as u32;
        let seed = hex::decode(row["bip32_seed"].as_str().unwrap()).unwrap();
        let master = Xpriv::new_master(btc_network(net), &seed).unwrap();
        let own = Notebook::from_key(&KeyMaterial::Xprv(master), net, number).unwrap();
        let xpub = xpub_at(&master, [84, coin_type(net), number]);
        let read_only = Notebook::from_account_xpub(&xpub, None, net).unwrap();
        for n in [own, read_only] {
            assert_eq!(n.number(), number);
            for (chain, name) in [(RECEIVE, "script_0_0"), (CHANGE, "script_1_0")] {
                assert_eq!(hex::encode(n.address(chain, 0).unwrap().spk), row[name].as_str().unwrap());
            }
            let boxes = row["mailboxes"].as_object().unwrap();
            assert!(boxes.contains_key("255"));
            for (card, hash) in boxes {
                let script = hex::encode(n.mailbox(card.parse().unwrap()).unwrap().spk);
                assert_eq!(script, format!("0014{}", hash.as_str().unwrap()), "card {card}");
            }
        }
    }
}

/// The money of today's spending wallet of account n is the money of notebook n.
#[test]
fn a_notebook_is_the_spending_wallet_of_the_same_account() {
    for net in [Network::Mainnet, Network::Testnet4, Network::Signet, Network::Regtest] {
        let material = parse_key_material(PHRASE, net).unwrap();
        for number in [0, 1, 7] {
            let n = Notebook::from_key(&material, net, number).unwrap();
            for (chain, index) in [(RECEIVE, 0), (RECEIVE, 1), (RECEIVE, 510), (CHANGE, 0), (CHANGE, 33)] {
                let today = derive_spending_key(&material, net, number, chain as u32, index).unwrap();
                let ours = n.address(chain, index).unwrap();
                assert_eq!((&ours.address, &ours.spk), (&today.address, &today.script_pubkey));
                let key = n.private_key(&material, chain, index).unwrap();
                assert_eq!((key.seckey.as_slice(), &key.address), (today.seckey.as_slice(), &ours.address));
            }
        }
    }
}

#[test]
fn a_read_only_notebook_gives_the_same_addresses_and_keeps_the_origin() {
    let secp = Secp256k1::new();
    for (net, number) in [(Network::Mainnet, 0), (Network::Regtest, 3)] {
        let material = parse_key_material(PHRASE, net).unwrap();
        let master = crate::derive::master_from_mnemonic(&bip39::Mnemonic::parse(PHRASE).unwrap(), net).unwrap();
        let xpub = xpub_at(&master, [84, coin_type(net), number]);
        let own = Notebook::from_key(&material, net, number).unwrap();
        for origin in [None, Some(master.fingerprint(&secp))] {
            let n = Notebook::from_account_xpub(&xpub, origin, net).unwrap();
            assert_eq!((n.network(), n.number(), n.path()), (net, number, own.path()));
            for chain in [RECEIVE, CHANGE] {
                for index in [0, 1, 2, 19, 20, 510, MAX_INDEX] {
                    assert_eq!(n.address(chain, index).unwrap().spk, own.address(chain, index).unwrap().spk);
                }
            }
            // A state saved by one is read by the other.
            let saved = AddressBook::new(&own).unwrap().to_json().unwrap();
            assert!(AddressBook::from_json(&saved, &n).is_ok());
            // With the origin it is the very source of the spending wallet.
            let same = n.source().definite(0, 5).unwrap() == own.source().definite(0, 5).unwrap();
            assert_eq!(same, origin.is_some());
        }
    }
}

#[test]
fn keys_that_have_no_such_account_are_refused() {
    let hex_key = parse_key_material(&"01".repeat(32), Network::Mainnet).unwrap();
    assert!(Notebook::from_key(&hex_key, Network::Mainnet, 0).is_err());
    assert!(Notebook::from_key(&phrase(), Network::Mainnet, MAX_INDEX + 1).is_err());
    let master = crate::derive::master_from_mnemonic(&bip39::Mnemonic::parse(PHRASE).unwrap(), Network::Mainnet).unwrap();
    let account = xpub_at(&master, [84, 0, 0]);
    assert_eq!(Notebook::from_account_xpub(&account, None, Network::Regtest).err(), Some(Error::XpubNetwork));
    let secp = Secp256k1::new();
    let deeper = account.derive_pub(&secp, &[ChildNumber::from_normal_idx(0).unwrap()]).unwrap();
    for wrong in [Xpub::from_priv(&secp, &master), deeper] {
        assert!(message(Notebook::from_account_xpub(&wrong, None, Network::Mainnet)).contains("not the public key of an account"));
    }
    // An index or chain that does not exist is an error, not a panic.
    for (chain, index) in [(2, 0), (RECEIVE, MAX_INDEX + 1), (CHANGE, u32::MAX)] {
        assert!(notebook().address(chain, index).is_err());
        assert!(notebook().private_key(&phrase(), chain, index).is_err());
        assert!(book().mark_used(chain, index, true).is_err());
        assert!(RestoreScan::new(&notebook()).answer(chain, index, History::None).is_err());
    }
}

#[test]
fn the_key_of_another_phrase_is_refused() {
    let other = parse_key_material("zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong", Network::Mainnet).unwrap();
    assert!(message(notebook().private_key(&other, RECEIVE, 0)).contains("does not belong"));
}

/// Compiles only while `SpendingKey` has no `Debug`: with one, `_` is ambiguous.
#[test]
fn a_private_key_cannot_be_printed() {
    trait NoDebug<A> {
        fn check() {}
    }
    impl<T: ?Sized> NoDebug<()> for T {}
    impl<T: ?Sized + std::fmt::Debug> NoDebug<u8> for T {}
    <SpendingKey as NoDebug<_>>::check();
}

// --- which index is next ---

#[test]
fn a_change_index_is_reserved_released_and_never_given_twice() {
    let mut b = book();
    assert_eq!(b.next_change(), Ok(0));
    assert_eq!([reserve(&mut b), reserve(&mut b), reserve(&mut b)], [Ok(0), Ok(1), Ok(2)]);
    assert_eq!(pending(&b), [0, 1, 2]);

    // Dropped before it was broadcast: free again, and the hole is filled first.
    release(&mut b, 1);
    assert_eq!([reserve(&mut b), reserve(&mut b)], [Ok(1), Ok(3)]);

    // Broadcast: used.
    send(&mut b, 0);
    assert_eq!(pending(&b), [1, 2, 3]);
    assert!(b.release_change(0).is_err());
    assert!(b.release_change(9).is_err());
    for i in 1..4 {
        release(&mut b, i);
    }
    assert_eq!(b.next_change(), Ok(1));

    // Seen on the chain although it was released: used all the same.
    b.mark_used(CHANGE, 1, true).unwrap();
    assert_eq!(b.next_change(), Ok(2));
}

/// A dropped transaction may be reported twice. By then its index can belong to a
/// newer one, which must not lose it.
#[test]
fn a_late_second_release_does_not_free_the_index_of_a_newer_transaction() {
    let mut b = book();
    let old = b.reserve_change().unwrap();
    b.release_change(old.id).unwrap();
    // The number is not used again after a restart either, with nothing pending.
    let mut b = AddressBook::from_json(&b.to_json().unwrap(), &notebook()).unwrap();
    let new = b.reserve_change().unwrap();
    assert_eq!(new.index, old.index);
    assert!(message(b.release_change(old.id)).contains("not reserved"));
    assert_eq!(b.pending_change().collect::<Vec<_>>(), [new]);
    assert_eq!(b.next_change(), Ok(1));

    // Once it is settled the id is worth nothing.
    b.mark_sent(new.id).unwrap();
    assert!(b.release_change(new.id).is_err());
    assert_eq!((b.pending_change().count(), b.next_change()), (0, Ok(1)));
}

#[test]
fn reservations_end_with_the_last_id() {
    let mut v: Value = serde_json::from_str(&book().to_json().unwrap()).unwrap();
    v["next_reservation"] = json!(u64::MAX);
    let mut b = AddressBook::from_json(&v.to_string(), &notebook()).unwrap();
    assert!(b.reserve_change().is_err());
    assert_eq!(b.pending_change().count(), 0);
}

/// Indexes left over from transactions that never left the app lock the notebook
/// until the start-up rule settles them.
#[test]
fn leftover_reservations_are_settled_at_the_start() {
    let mut b = book();
    while b.reserve_change().is_ok() {}
    let mut b = AddressBook::from_json(&b.to_json().unwrap(), &notebook()).unwrap();
    assert_eq!(b.pending_change().count(), 20);
    assert!(b.next_change().is_err());

    b.settle_pending(|_| Settle::Keep).unwrap();
    assert_eq!(b.pending_change().count(), 20, "no answer releases nothing");

    b.settle_pending(|r| match r.index {
        0 => Settle::Used { confirmed: true },
        1 => Settle::Used { confirmed: false },
        4 => Settle::Keep,
        _ => Settle::Dropped,
    })
    .unwrap();
    assert_eq!(pending(&b), [4]);
    assert_eq!((b.used[CHANGE].get(&0), b.used[CHANGE].get(&1)), (Some(&Use::Confirmed), Some(&Use::Unconfirmed)));
    assert_eq!([reserve(&mut b), reserve(&mut b), reserve(&mut b)], [Ok(2), Ok(3), Ok(5)]);
}

#[test]
fn change_skips_what_another_wallet_used() {
    let mut b = book_with(&[], &[0, 1, 3]);
    assert_eq!([reserve(&mut b), reserve(&mut b)], [Ok(2), Ok(4)]);
}

#[test]
fn no_change_address_beyond_what_a_restore_finds() {
    // Nothing confirmed: 0..=19 are within reach, 20 is not.
    let mut b = book();
    for i in 0..20 {
        assert_eq!(reserve(&mut b), Ok(i));
    }
    assert!(message(reserve(&mut b)).contains("wait for a confirmation"));
    assert_eq!(b.pending_change().count(), 20, "a refusal reserves nothing");
    // Broadcast is not enough, confirmed is.
    send(&mut b, 0);
    assert!(reserve(&mut b).is_err());
    b.mark_used(CHANGE, 0, true).unwrap();
    assert_eq!(reserve(&mut b), Ok(20));
    assert!(reserve(&mut b).is_err());
}

#[test]
fn a_top_up_takes_the_lowest_unused_odd_index() {
    let mut b = book();
    assert_eq!([b.next_top_up(), b.next_top_up()], [Ok(1), Ok(1)], "shown again until it is paid");
    b.mark_used(RECEIVE, 0, true).unwrap();
    b.mark_used(RECEIVE, 2, true).unwrap();
    assert_eq!(b.next_top_up(), Ok(1));
    b.mark_used(RECEIVE, 1, false).unwrap();
    assert_eq!(b.next_top_up(), Ok(3));
    // A mailbox far beyond the gap does not pull top-ups there: a restore would not find them.
    b.mark_used(RECEIVE, 510, true).unwrap();
    assert_eq!(b.next_top_up(), Ok(3));

    let mut b = book();
    for i in (1..20).step_by(2) {
        assert_eq!(b.next_top_up(), Ok(i));
        b.mark_used(RECEIVE, i, false).unwrap();
    }
    assert!(b.next_top_up().is_err());
    b.mark_used(RECEIVE, 1, true).unwrap();
    assert_eq!(b.next_top_up(), Ok(21));
}

// --- the payment before a card ---

#[test]
fn payment_before_a_card_as_in_the_vectors() {
    let v = vectors();
    let v = &v["own_payment_before_a_card"];
    let single = v["single"].as_array().unwrap();
    assert_eq!(single.len(), 6);
    for row in single {
        let used: Vec<u32> = serde_json::from_value(row["used_receive_indexes"].clone()).unwrap();
        let want = row["pay_index"].as_u64().map_or(CardGap::Ready, |i| CardGap::PayFirst(i as u32));
        let (mut b, card) = (book_with(&used, &[]), row["card"].as_u64().unwrap() as u8);
        assert_eq!(b.gap_before_card(card), Ok(want), "{row}");
        if let CardGap::PayFirst(i) = want {
            b.mark_used(RECEIVE, i, true).unwrap();
        }
        let reached = b.gap_before_card(card) == Ok(CardGap::Ready);
        assert_eq!(row["scan_reaches_mailbox"], reached, "{row}");
    }
    // Asserted for each card below.
    assert_eq!(v["idle_cards_1_to_255"]["every_mailbox_reached"], true);

    let (mut b, mut paid) = (book(), Vec::new());
    assert_eq!(b.gap_before_card(0), Ok(CardGap::Ready));
    for card in 1..=255u8 {
        if let CardGap::PayFirst(i) = b.gap_before_card(card).unwrap() {
            paid.push((u32::from(card), i));
            b.mark_used(RECEIVE, i, true).unwrap();
        }
        assert_eq!(b.gap_before_card(card), Ok(CardGap::Ready));
    }
    let want: Vec<(u32, u32)> = serde_json::from_value(v["idle_cards_1_to_255"]["payments"].clone()).unwrap();
    assert_eq!(paid, want);
    assert_eq!(paid.last(), Some(&(250, 498)));
}

/// A mailbox is asked for directly, so one just past the gap can be known: a scan
/// still stops before it.
#[test]
fn a_used_address_counts_up_to_20_past_the_one_before() {
    for (used, last) in [
        (&[][..], -1),
        (&[19], 19),
        (&[20], -1),
        (&[1, 20], 20),
        (&[1, 21], 21),
        (&[1, 22], 1),
        (&[1, 21, 41, 62], 41),
    ] {
        assert_eq!(last_found(used.iter().copied()), last, "{used:?}");
    }
    assert_eq!(book_with(&[2, 22], &[]).gap_before_card(21), Ok(CardGap::Ready));
    assert_eq!(book_with(&[1, 22], &[]).gap_before_card(11), Ok(CardGap::PayFirst(20)));
}

#[test]
fn the_payment_before_a_card_has_to_be_confirmed_and_is_made_once() {
    let mut b = book();
    // Neither a reserved change nor a payment on the other chain counts.
    b.reserve_change().unwrap();
    b.mark_used(CHANGE, 5, true).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::PayFirst(18)));
    b.mark_used(RECEIVE, 18, false).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::WaitFor(18)));
    b.mark_used(RECEIVE, 18, true).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::Ready));
    // Not taken back by a later, older answer.
    b.mark_used(RECEIVE, 18, false).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::Ready));
    // Card 255 with nothing before it: paying mailbox 254 would not help.
    assert!(book().gap_before_card(255).is_err());
}

/// Any payment on its way counts, not only the notebook's own: paying as well would
/// be for nothing.
#[test]
fn an_unconfirmed_payment_that_will_be_enough_is_waited_for() {
    // (confirmed, unconfirmed, card, answer)
    for (confirmed, unconfirmed, card, want) in [
        (&[][..], &[1][..], 10, CardGap::WaitFor(1)),
        (&[], &[15], 17, CardGap::WaitFor(15)), // the mailbox before, 32, is out of reach still
        (&[], &[1, 3, 19], 10, CardGap::WaitFor(19)),
        (&[], &[18, 19], 10, CardGap::WaitFor(18)), // its own payment
        (&[1], &[21, 41], 30, CardGap::WaitFor(21)), // both are needed, 21 first
        (&[1, 25], &[10], 20, CardGap::WaitFor(10)), // links up with a confirmed one
        (&[3], &[1], 12, CardGap::PayFirst(22)),
        (&[], &[20], 10, CardGap::PayFirst(18)), // a scan would not find it
    ] {
        let mut b = book_with(confirmed, &[]);
        for i in unconfirmed {
            b.mark_used(RECEIVE, *i, false).unwrap();
        }
        assert_eq!(b.gap_before_card(card), Ok(want), "{confirmed:?} {unconfirmed:?} {card}");
        // Once everything is confirmed the answer is Ready where it was to wait.
        if let CardGap::WaitFor(_) = want {
            for i in unconfirmed {
                b.mark_used(RECEIVE, *i, true).unwrap();
            }
            assert_eq!(b.gap_before_card(card), Ok(CardGap::Ready));
        }
    }
}

fn reloaded(b: &AddressBook) -> AddressBook {
    let back = AddressBook::from_json(&b.to_json().unwrap(), &notebook()).unwrap();
    assert_eq!(&back, b);
    back
}

/// A stranger pays the shown top-up address and replaces the payment: the card must
/// not wait for it for good.
#[test]
fn a_payment_that_is_gone_is_not_waited_for() {
    let mut b = book();
    b.mark_used(RECEIVE, 1, false).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::WaitFor(1)));
    b.mark_gone(RECEIVE, 1).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::PayFirst(18)));
    let mut b = reloaded(&b);
    assert_eq!(b.gap_before_card(10), Ok(CardGap::PayFirst(18)));
    assert!(b.is_used(RECEIVE, 1));
    assert_eq!(b.next_top_up(), Ok(3), "not given again while another is free");

    // Seen again, it counts again.
    b.mark_used(RECEIVE, 1, false).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::WaitFor(1)));
    b.mark_gone(RECEIVE, 1).unwrap();
    b.mark_used(RECEIVE, 1, true).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::Ready));
}

#[test]
fn the_notebooks_own_payment_is_made_again_when_it_is_gone() {
    let mut b = book();
    for _ in 0..2 {
        assert_eq!(b.gap_before_card(10), Ok(CardGap::PayFirst(18)));
        b.mark_used(RECEIVE, 18, false).unwrap();
        assert_eq!(b.gap_before_card(10), Ok(CardGap::WaitFor(18)));
        b.mark_gone(RECEIVE, 18).unwrap();
        b = reloaded(&b);
    }
    // Another payment on its way is still waited for.
    b.mark_used(RECEIVE, 3, false).unwrap();
    assert_eq!(b.gap_before_card(10), Ok(CardGap::WaitFor(3)));

    // 5 would have brought mailbox 24 into reach; 1 alone does not.
    let mut b = book_with(&[3], &[]);
    b.mark_used(RECEIVE, 1, false).unwrap();
    b.mark_used(RECEIVE, 5, false).unwrap();
    assert_eq!(b.gap_before_card(12), Ok(CardGap::WaitFor(5)));
    b.mark_gone(RECEIVE, 5).unwrap();
    assert_eq!(b.gap_before_card(12), Ok(CardGap::PayFirst(22)));
}

#[test]
fn only_an_unconfirmed_use_can_be_gone_and_it_stays_used() {
    let mut b = book_with(&[18], &[0]);
    let before = b.clone();
    b.mark_gone(RECEIVE, 18).unwrap();
    b.mark_gone(CHANGE, 0).unwrap();
    assert_eq!(b, before, "confirmed is final");
    assert_eq!(b.gap_before_card(10), Ok(CardGap::Ready));

    // Neither free nor pending: such an index has no payment that could be gone.
    let r = b.reserve_change().unwrap();
    let before = b.clone();
    for (chain, index) in [(RECEIVE, 1), (CHANGE, r.index), (CHANGE, 7), (2, 0), (CHANGE, 1 << 31)] {
        assert!(b.mark_gone(chain, index).is_err(), "{chain}/{index}");
    }
    assert_eq!(b, before);

    b.mark_sent(r.id).unwrap();
    b.mark_gone(CHANGE, r.index).unwrap();
    assert!(b.release_change(r.id).is_err());
    assert_eq!(reloaded(&b).next_change(), Ok(r.index + 1));

    // Gone does not count as confirmed: 20 past nothing is still the end.
    let mut b = book();
    while b.reserve_change().is_ok() {}
    send(&mut b, 19);
    b.mark_gone(CHANGE, 19).unwrap();
    assert_eq!(reserve(&mut b), Ok(19));
    assert!(b.next_change().is_err());
}

// --- an index that is given again ---

fn pay_and_lose(b: &mut AddressBook, chain: usize, index: u32) {
    b.mark_used(chain, index, false).unwrap();
    b.mark_gone(chain, index).unwrap();
}

/// A stranger pays each top-up address that is shown, and replaces the payment.
#[test]
fn payments_that_are_gone_do_not_end_the_top_ups() {
    let mut b = book();
    while b.reserve_change().is_ok() {} // the other chain does not matter
    for i in (1..20).step_by(2) {
        assert_eq!((b.next_top_up(), b.is_used(RECEIVE, i)), (Ok(i), false));
        pay_and_lose(&mut b, RECEIVE, i);
    }
    pay_and_lose(&mut b, RECEIVE, 0); // a mailbox is no top-up address
    let mut b = reloaded(&b);
    assert_eq!((b.next_top_up(), b.is_used(RECEIVE, 1)), (Ok(1), true), "the caller sees it was given before");
    pay_and_lose(&mut b, RECEIVE, 1);
    assert_eq!(b.next_top_up(), Ok(1), "as often as it takes");

    // Paid, or the older payment is back: waited for, and the next one is given.
    b.mark_used(RECEIVE, 1, false).unwrap();
    assert_eq!(b.next_top_up(), Ok(3));
    let mut waiting = b.clone();
    // Confirmed: a new address is within reach and comes first, the old ones rest.
    b.mark_used(RECEIVE, 1, true).unwrap();
    assert_eq!((b.next_top_up(), b.is_used(RECEIVE, 21)), (Ok(21), false));
    b.mark_used(RECEIVE, 21, false).unwrap();
    assert_eq!(b.next_top_up(), Ok(3), "never the confirmed 1");

    // Every one waits: the gone mailbox is not given in their place.
    for i in (3..20).step_by(2) {
        waiting.mark_used(RECEIVE, i, false).unwrap();
    }
    assert!(message(waiting.next_top_up()).contains("wait for a confirmation"));
    // Nor one that is gone out of reach.
    pay_and_lose(&mut waiting, RECEIVE, 21);
    assert!(waiting.next_top_up().is_err());
}

/// 20 own notes with a low fee are dropped by the network together.
#[test]
fn payments_that_are_gone_do_not_end_the_change() {
    let mut b = book();
    for i in 0..20 {
        assert_eq!(reserve(&mut b), Ok(i));
        send(&mut b, i);
    }
    assert!(b.next_change().is_err(), "waiting ones are not given again");
    for i in 0..20 {
        b.mark_gone(CHANGE, i).unwrap();
    }
    pay_and_lose(&mut b, CHANGE, 20); // out of reach
    let mut b = reloaded(&b);
    for i in 0..20 {
        assert_eq!((b.next_change(), b.is_used(CHANGE, i)), (Ok(i), true));
        assert_eq!(reserve(&mut b), Ok(i), "never one that is reserved");
        b = reloaded(&b);
    }
    assert!(message(reserve(&mut b)).contains("wait for a confirmation"));
    assert_eq!(b.pending_change().count(), 20);

    // Dropped before it was broadcast: gone as before, not free.
    release(&mut b, 7);
    assert!(b.is_used(CHANGE, 7));
    assert_eq!(b.next_change(), Ok(7));
    // Confirmed: 27 is the end now, and what is free comes first.
    b.mark_used(CHANGE, 7, true).unwrap();
    assert_eq!((b.next_change(), b.is_used(CHANGE, 21)), (Ok(21), false));
}

/// The same again, round after round, with each broadcast marked as documented.
#[test]
fn change_that_is_lost_again_and_again_is_given_again() {
    let mut b = book();
    for round in 0..3 {
        for i in 0..20 {
            let r = b.reserve_change().unwrap();
            assert_eq!(r.index, i, "round {round}");
            b.mark_sent(r.id).unwrap();
            assert!(b.mark_sent(r.id).is_err() && b.release_change(r.id).is_err());
        }
        assert_eq!((b.pending_change().count(), b.next_change().is_err()), (0, true), "all wait");
        for i in 0..20 {
            b.mark_gone(CHANGE, i).unwrap();
        }
        b = reloaded(&b);
    }
    // Marked by address only: the start-up rule settles what is left over.
    for _ in 0..20 {
        let r = b.reserve_change().unwrap();
        b.mark_used(CHANGE, r.index, false).unwrap();
        b.mark_gone(CHANGE, r.index).unwrap();
    }
    assert_eq!(b.pending_change().count(), 20);
    b.settle_pending(|_| Settle::Dropped).unwrap();
    assert_eq!(b.next_change(), Ok(0));
}

/// Another device with the same phrase pays the address that our own transaction has
/// reserved, and that payment goes away while ours is still with a signer.
#[test]
fn a_payment_of_another_device_does_not_take_the_reservation() {
    let mut b = book();
    let ours = b.reserve_change().unwrap();
    for i in 1..20 {
        pay_and_lose(&mut b, CHANGE, i);
    }
    // Seen by address, or by a scan.
    let (mut seen, _) = restore(&notebook(), [&[], &[]]);
    seen.answers[CHANGE].insert(0, History::Unconfirmed);
    for i in 0..=u8::MAX {
        seen.answers[RECEIVE].entry(mailbox_index(i)).or_insert(History::None);
    }
    seen.answers[CHANGE].insert(20, History::None);
    let mut scanned = b.clone();
    seen.update(&mut scanned).unwrap();
    b.mark_used(CHANGE, 0, false).unwrap();
    assert_eq!(scanned, b);

    let mut b = reloaded(&b);
    assert_eq!(b.pending_change().collect::<Vec<_>>(), [ours]);
    b.mark_gone(CHANGE, 0).unwrap();
    let mut b = reloaded(&b);
    for i in 1..20 {
        assert_eq!(reserve(&mut b), Ok(i), "never 0: our transaction has it");
    }
    assert!(b.next_change().is_err());
    // Ours is sent after all, or dropped: only then can 0 be given again.
    let mut sent = b.clone();
    sent.mark_sent(ours.id).unwrap();
    assert!(sent.next_change().is_err(), "it waits");
    b.release_change(ours.id).unwrap();
    assert_eq!(b.next_change(), Ok(0));
}

/// The older payment comes back while a newer transaction has the index.
#[test]
fn a_payment_that_comes_back_does_not_take_the_reservation() {
    let mut b = book();
    let old = b.reserve_change().unwrap();
    b.mark_sent(old.id).unwrap();
    for i in 0..20 {
        pay_and_lose(&mut b, CHANGE, i);
    }
    let new = b.reserve_change().unwrap();
    assert_eq!((new.index, new.id != old.id), (old.index, true));
    let start = b.clone();

    // Seen twice, then gone again: the newer transaction may still be broadcast.
    for _ in 0..2 {
        b.mark_used(CHANGE, 0, false).unwrap();
        assert_eq!(b.pending_change().collect::<Vec<_>>(), [new]);
        assert_eq!(b.next_change(), Ok(1));
        b = reloaded(&b);
    }
    let back = b.clone();
    b.mark_gone(CHANGE, 0).unwrap();
    assert_eq!((reloaded(&b), b.next_change()), (start.clone(), Ok(1)));

    // The newer one is dropped while the older one waits: the index waits.
    let mut b = back.clone();
    assert!(b.release_change(old.id).is_err());
    b.release_change(new.id).unwrap();
    assert_eq!(b.next_change(), Ok(1));
    b.mark_gone(CHANGE, 0).unwrap();
    assert_eq!(b.next_change(), Ok(0));

    // The newer one is broadcast: settled by its id, with and without the older one.
    for mut b in [start, back.clone()] {
        b.settle_pending(|r| if r == new { Settle::Used { confirmed: false } } else { Settle::Keep }).unwrap();
        assert_eq!((b.pending_change().count(), b.next_change()), (0, Ok(1)));
        assert!(b.release_change(new.id).is_err());
        b.mark_gone(CHANGE, 0).unwrap();
        let third = b.reserve_change().unwrap();
        assert_eq!(third.index, 0);
        assert!(b.release_change(new.id).is_err(), "a late release frees no newer transaction");
        assert_eq!(b.pending_change().collect::<Vec<_>>(), [third]);
    }

}

/// The older payment confirms while the newer transaction is with a signer: it can
/// still be sent, or be dropped.
#[test]
fn a_confirmed_payment_does_not_take_the_reservation() {
    let mut b = book();
    let old = b.reserve_change().unwrap();
    b.mark_sent(old.id).unwrap();
    for i in 0..20 {
        pay_and_lose(&mut b, CHANGE, i);
    }
    let new = b.reserve_change().unwrap();
    assert_eq!(new.index, 0);
    b.mark_used(CHANGE, 0, true).unwrap();
    let b = reloaded(&b);
    assert_eq!(b.pending_change().collect::<Vec<_>>(), [new]);

    type End = fn(&mut AddressBook, u64) -> Result<(), Error>;
    let ends: [End; 5] = [
        |b, id| b.mark_sent(id),
        |b, id| b.release_change(id),
        |b, _| b.settle_pending(|_| Settle::Used { confirmed: false }),
        |b, _| b.settle_pending(|_| Settle::Used { confirmed: true }),
        |b, _| b.settle_pending(|_| Settle::Dropped),
    ];
    for end in ends {
        let mut b = b.clone();
        end(&mut b, new.id).unwrap();
        b.mark_gone(CHANGE, 0).unwrap();
        let mut b = reloaded(&b);
        assert_eq!((b.pending_change().count(), b.used[CHANGE].get(&0)), (0, Some(&Use::Confirmed)));
        assert_eq!([reserve(&mut b), reserve(&mut b)], [Ok(20), Ok(1)], "never the confirmed 0");
    }
}

/// "Wait for a confirmation" ends: one payment confirms, or one goes away.
#[test]
fn the_refusal_ends_when_one_payment_confirms_or_goes() {
    let mut b = book();
    for i in 0..20 {
        b.mark_used(RECEIVE, i, false).unwrap();
        b.mark_used(CHANGE, i, false).unwrap();
    }
    let next = |b: &AddressBook| [b.next_top_up().ok(), b.next_change().ok()];
    assert_eq!(next(&b), [None, None]);
    let mut gone = b.clone();
    for chain in [RECEIVE, CHANGE] {
        b.mark_used(chain, 5, true).unwrap();
        gone.mark_gone(chain, 5).unwrap();
    }
    assert_eq!(next(&b), [Some(21), Some(20)]);
    assert_eq!(next(&gone), [Some(5), Some(5)]);
}

// --- restore ---

/// Runs a scan against a chain on which `used` is used. Returns the asked indexes too.
fn restore(n: &Notebook, used: [&[u32]; 2]) -> (RestoreScan, [BTreeSet<u32>; 2]) {
    let mut scan = RestoreScan::new(n);
    let mut asked: [BTreeSet<u32>; 2] = Default::default();
    loop {
        let ask = scan.to_ask().unwrap();
        if ask.is_empty() {
            return (scan, asked);
        }
        for a in ask {
            assert_eq!(a.address, n.address(a.chain, a.index).unwrap().address);
            assert!(asked[a.chain].insert(a.index), "asked twice: {}/{}", a.chain, a.index);
            let history = if used[a.chain].contains(&a.index) { History::Confirmed } else { History::None };
            scan.answer(a.chain, a.index, history).unwrap();
        }
    }
}

#[test]
fn a_scan_looks_20_past_the_last_used_address() {
    // (used on the note chain, highest index asked, next change)
    for (used, last, next) in [
        (&[][..], 19, 0),
        (&[0], 20, 1),
        (&[19], 39, 0),
        (&[20], 19, 0), // beyond the gap: not found
        (&[0, 20], 40, 1),
        (&[0, 21], 20, 1),
        (&[0, 1, 2, 22, 42], 62, 3),
    ] {
        let (scan, asked) = restore(&notebook(), [&[], used]);
        assert_eq!(asked[CHANGE], (0..=last).collect(), "{used:?}");
        let mut b = book();
        scan.update(&mut b).unwrap();
        assert_eq!(b.next_change(), Ok(next), "{used:?}");
    }
}

#[test]
fn every_mailbox_is_asked_for_in_a_notebook_with_history() {
    let (scan, asked) = restore(&notebook(), [&[1, 60, 510], &[]]);
    let mut want: BTreeSet<u32> = (0..=21).collect();
    want.extend((0..=255).map(|g| 2 * g));
    assert_eq!(asked[RECEIVE], want);
    let mut b = book();
    scan.update(&mut b).unwrap();
    assert!(b.is_used(RECEIVE, 60) && b.is_used(RECEIVE, 510), "mailboxes beyond the gap, card 255 too");
    assert_eq!(b.next_top_up(), Ok(3));
    assert_eq!(b.gap_before_card(11), Ok(CardGap::PayFirst(20)), "a scan of another wallet still stops before 60");

    // History on the note chain alone is history as well.
    assert!(restore(&notebook(), [&[510], &[0]]).1[RECEIVE].contains(&510));
    // Without any, the mailboxes are not asked for (3.3).
    let (scan, asked) = restore(&notebook(), [&[], &[]]);
    assert_eq!(asked, [(0..20).collect(), (0..20).collect()]);
    assert_eq!(scan.has_history(), Some(false));
}

#[test]
fn a_missing_answer_is_not_an_empty_address() {
    let n = notebook();
    let mut scan = RestoreScan::new(&n);
    assert_eq!(scan.has_history(), None);
    for a in scan.to_ask().unwrap().iter().skip(1) {
        scan.answer(a.chain, a.index, History::None).unwrap();
    }
    assert_eq!(scan.has_history(), None);
    assert_eq!(scan.to_ask().unwrap().len(), 1);
    assert!(message(scan.update(&mut book())).contains("not finished"));
    scan.answer(RECEIVE, 0, History::Unconfirmed).unwrap();
    assert_eq!(scan.has_history(), Some(true));
    assert!(scan.update(&mut book()).is_err(), "the mailboxes are still missing");
}

#[test]
fn a_scan_adds_to_a_book_and_takes_nothing_away() {
    let n = notebook();
    let mut b = book();
    for _ in 0..3 {
        b.reserve_change().unwrap();
    }
    send(&mut b, 0); // broadcast, and the server does not know it yet
    let (scan, _) = restore(&n, [&[0], &[1]]);
    scan.update(&mut b).unwrap();
    assert!(b.is_used(CHANGE, 0) && b.is_used(CHANGE, 1));
    assert_eq!(pending(&b), [1, 2], "a payment that is found settles no reservation");
    assert_eq!(b.next_change(), Ok(3));

    let other = Notebook::from_key(&phrase(), Network::Mainnet, 1).unwrap();
    assert!(message(scan.update(&mut AddressBook::new(&other).unwrap())).contains("another notebook"));
}

#[test]
fn a_restore_stops_after_two_notebooks_in_a_row_without_history() {
    for (history, next) in [
        (&[][..], Some(0)),
        (&[false], Some(1)),
        (&[false, false], None),
        (&[true, false], Some(2)),
        (&[false, true, false], Some(3)),
        (&[true, false, false], None),
    ] {
        assert_eq!(next_notebook_to_restore(history), next, "{history:?}");
    }
}

// --- the saved state ---

fn filled() -> AddressBook {
    let mut b = book_with(&[0, 1], &[0]);
    b.mark_used(CHANGE, 1, false).unwrap();
    b.mark_used(RECEIVE, 5, false).unwrap();
    b.mark_gone(RECEIVE, 5).unwrap();
    b.reserve_change().unwrap();
    b.reserve_change().unwrap();
    release(&mut b, 2);
    b
}

#[test]
fn a_book_goes_on_after_a_restart() {
    let b = filled();
    let mut back = AddressBook::from_json(&b.to_json().unwrap(), &notebook()).unwrap();
    assert_eq!(back, b);
    assert_eq!(pending(&back), [3]);
    assert_eq!([reserve(&mut back), reserve(&mut back)], [Ok(2), Ok(4)]);
    assert_eq!(back.next_top_up(), Ok(3));
}

/// The format, byte for byte in meaning: a change here breaks files already saved.
#[test]
fn the_saved_form_is_pinned() {
    let saved: Value = serde_json::from_str(&filled().to_json().unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({
            "version": 1, "network": "mainnet", "notebook": 0,
            "account": "7c8fda2df649c2af",
            "receive_used": [
                {"index": 0, "state": "confirmed"}, {"index": 1, "state": "confirmed"}, {"index": 5, "state": "gone"},
            ],
            "change_used": [{"index": 0, "state": "confirmed"}, {"index": 1, "state": "unconfirmed"}],
            "change_pending": [{"id": 1, "index": 3}], "next_reservation": 2,
        })
    );
}

/// The tag of the account must not lead from a saved file to the chain, or back.
#[test]
fn the_tag_of_the_account_is_made_from_what_is_never_published() {
    // The published key of BIP-84: 4 version, 1 depth, 4 parent, 4 number, 32 chain code, 33 key.
    let raw = bitcoin::base58::decode_check(ZPUB).unwrap();
    let hash = Sha256::digest([b"graffito/notebook-book/v1", &raw[45..78], &raw[13..45]].concat());
    let tag = notebook().account_tag().unwrap();
    assert_eq!(tag, hex::encode(&hash[..8]));

    // The same keys on the chain side, another chain code: another tag.
    let mut other = raw.clone();
    other[..4].copy_from_slice(&[0x04, 0x88, 0xB2, 0x1E]);
    let same = Xpub::decode(&other).unwrap();
    other[13] ^= 1;
    let changed = Xpub::decode(&other).unwrap();
    let tag_of = |x: &Xpub| Notebook::from_account_xpub(x, None, Network::Mainnet).unwrap().account_tag().unwrap();
    assert_eq!(tag_of(&same), tag);
    assert_ne!(tag_of(&changed), tag);

    // Not the hash of an address, as it once was.
    for (chain, index) in [RECEIVE, CHANGE].into_iter().flat_map(|c| (0..40).map(move |i| (c, i))) {
        let spk = notebook().address(chain, index).unwrap().spk;
        assert_ne!(hex::encode(&Sha256::digest(spk)[..8]), tag, "{chain}/{index}");
    }
}

#[test]
fn unknown_fields_are_ignored() {
    let mut v: Value = serde_json::from_str(&filled().to_json().unwrap()).unwrap();
    v["later"] = json!({"a": [1]});
    v["change_used"][0]["later"] = json!("x");
    assert_eq!(AddressBook::from_json(&v.to_string(), &notebook()), Ok(filled()));
}

#[test]
fn an_unreadable_state_is_an_error_and_never_an_empty_book() {
    let good = filled().to_json().unwrap();
    let read = |text: &str| AddressBook::from_json(text, &notebook());
    for text in ["", " ", "null", "[]", "{}", "{\"version\":1}", "\0\0\0\0"] {
        assert!(message(read(text)).contains("cannot be read"), "{text:?}");
    }
    for end in 0..good.len() {
        assert!(read(&good[..end]).is_err(), "cut at {end}");
    }
    let v: Value = serde_json::from_str(&good).unwrap();
    for field in v.as_object().unwrap().keys() {
        let mut cut = v.clone();
        cut.as_object_mut().unwrap().remove(field);
        assert!(message(read(&cut.to_string())).contains("cannot be read"), "without {field}");
    }
    for (field, value) in [
        ("version", json!(0)),
        ("version", json!("1")),
        ("change_pending", json!([3])), // no id
        ("change_pending", json!([{"index": 3}])),
        ("change_pending", json!([{"id": 1, "index": 21}])), // out of reach: 0 is the last confirmed one
        ("change_pending", json!([{"id": 0, "index": 3}, {"id": 1, "index": 3}])), // an index twice
        ("change_pending", json!([{"id": 1, "index": 3}, {"id": 1, "index": 4}])), // an id twice
        ("change_pending", json!([{"id": 2, "index": 3}])), // an id not given yet
        ("change_pending", json!([{"id": 1, "index": 2147483648u32}])),
        ("change_pending", json!([{"id": 1, "index": -1}])),
        ("next_reservation", json!(1)), // the pending id again
        ("next_reservation", json!(-1)),
        ("change_used", json!([{"index": 4294967295u32, "state": "confirmed"}])),
        ("change_used", json!([{"index": 0, "state": "confirmed"}, {"index": 0, "state": "gone"}])),
        ("change_used", json!([{"index": 0, "state": "lost"}])),
        ("change_used", json!([{"index": 0, "state": "Gone"}])),
        ("change_used", json!([{"index": 0, "state": null}])),
        ("change_used", json!([{"index": 0, "confirmed": true}])),
        ("receive_used", json!([{"index": 0}])),
        ("receive_used", Value::Null),
    ] {
        let mut bad = v.clone();
        bad[field] = value;
        assert!(message(read(&bad.to_string())).contains("cannot be read"), "{bad}");
    }
    let mut newer = v.clone();
    newer["version"] = json!(2);
    assert!(message(read(&newer.to_string())).contains("newer version"));
}

#[test]
fn a_state_of_another_notebook_is_refused() {
    let saved = filled().to_json().unwrap();
    let zoo = parse_key_material("zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong", Network::Mainnet).unwrap();
    for other in [
        Notebook::from_key(&phrase(), Network::Mainnet, 1).unwrap(),
        Notebook::from_key(&zoo, Network::Mainnet, 0).unwrap(),
    ] {
        assert!(message(AddressBook::from_json(&saved, &other)).contains("another notebook"));
    }
    // Test networks share their keys, so only the name tells them apart.
    let on = |net| Notebook::from_key(&parse_key_material(PHRASE, net).unwrap(), net, 0).unwrap();
    let testnet = AddressBook::new(&on(Network::Testnet4)).unwrap().to_json().unwrap();
    assert!(message(AddressBook::from_json(&testnet, &on(Network::Signet))).contains("another notebook"));
}

/// The mailbox that a card names is the address that the notebook watches, for all
/// 256 cards: the two crates derive it each in their own way.
#[test]
fn the_mailboxes_in_the_cards_are_those_of_the_notebook() {
    let seed = [7; 32];
    let master = notes_core::bip32::Xprv::from_seed(&seed).unwrap();
    for (net, number) in [(Network::Mainnet, 0), (Network::Testnet4, 2)] {
        let key = KeyMaterial::Xprv(Xpriv::new_master(btc_network(net), &seed).unwrap());
        let n = Notebook::from_key(&key, net, number).unwrap();
        let cards = OwnCards::from_master(&master, net, number).unwrap();
        for g in 0..=255 {
            let card = cards.card(g, "", false).unwrap();
            assert_eq!(card.card().mailbox_script(), n.mailbox(g).unwrap().spk, "card {g}");
        }
    }
}

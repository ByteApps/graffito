//! A note with a passphrase or quantum protection that the spending wallet, or
//! the notebook together with other coins, would pay for: Sign refuses it in
//! words before a key is asked for or anything is signed, Compose goes on
//! showing the layer, and the note goes out once it is turned off. A note
//! without a layer goes out as before. Every tap runs through the driver's own
//! dispatch with the seed locked, so that a question to the key store is seen.
//! (Paid by an external wallet alone: `external_note_tests`.)

use super::boot_keys::QuantumAnswer;
use super::external_note_tests::{change_is_fine, change_says, kem, pay_outside, payer_wallet, reader, NOT_TYPED};
use super::money_text_tests::add_spending;
use super::unlock_tests::{armor, asks, key, launched, lost, reads, Answer, App};
use super::*;
use crate::{copy, ChangeAction, ComposeAction, ContactsAction, PayFromAction, Route, UiAction};
use app_core::notes_core::envelope::{decode_note, FLAG_MLKEM, FLAG_PW};
use bitcoin::hashes::{sha256, Hash};

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const REFUSED: &str = copy::LAYERS_NEED_NOTEBOOK;

/// What the coins of a note are, besides or instead of the notebook's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Payer {
    Spending,
    NotebookAndSpending,
    NotebookAndChange,
}
use Payer::*;
const PAYERS: [Payer; 3] = [Spending, NotebookAndSpending, NotebookAndChange];

impl Payer {
    fn sign(self) -> ComposeAction {
        if self == Spending { ComposeAction::SpendingComposeSend } else { ComposeAction::ComposeSendMixed }
    }

    fn kind(self) -> &'static str {
        if self == Spending { "compose-spending" } else { "compose-mixed" }
    }
}

/// A contact with a quantum key.
fn contact(app: &mut App, n: u8) -> String {
    let address = reader(n).address(Network::Regtest);
    app.st.contacts.push(app_core::store::Contact {
        address: address.clone(),
        name: format!("Reader {n}"),
        network: "regtest".into(),
        updated_at: 0,
        synced: false,
        mlkem_ek: Some(app_core::notes_core::pq::export_public(kem(n).alg(), kem(n).ek())),
    });
    address
}

/// A private note is being written, to myself or to a contact with a quantum
/// key, and the notebook pays. The quantum question of a note to myself (the
/// first one) is open.
fn writing(to_contact: bool, item: Answer) -> App {
    let mut app = launched(true, item);
    if to_contact {
        let address = contact(&mut app, 9);
        app.tap(ContactsAction::PickContact(address));
        app.st.view.compose.compose_text = "hello".into();
        app.st.refresh_compose_from("edit");
    } else {
        app.open_note_to_self();
    }
    // The other coins are found while the note is open: a funded spending wallet
    // is the first choice for a new note.
    add_spending(&mut app.st, 90_000);
    app.st.spending_scanned = true;
    app.st.change_coins = vec![app_core::chain::ChangeCoin {
        index: 0,
        address: String::new(),
        script_pubkey_hex: String::new(),
        txid: "ef".repeat(32),
        vout: 1,
        value: 40_000,
        confirmed: true,
    }];
    assert!(app.st.view.compose.compose_private);
    assert_eq!(app.st.payfrom_active_source, "notebook");
    app
}

/// Another payer is chosen, as Pay from does it.
fn pay_with(app: &mut App, payer: Payer) {
    let coin = |txid: &str, vout: u32| format!("{}:{vout}", txid.repeat(32));
    match payer {
        Spending => {
            app.tap(PayFromAction::ToggleCoin("notebook".into(), coin("cd", 0)));
            app.tap(PayFromAction::ToggleCoin("spending".into(), coin("ab", 0)));
        }
        NotebookAndSpending => app.tap(PayFromAction::ToggleCoin("spending".into(), coin("ab", 0))),
        NotebookAndChange => app.tap(PayFromAction::ToggleCoin("notebook".into(), coin("ef", 1))),
    }
    let mut sources: Vec<&str> = app.st.mixed_selected.iter().map(|(s, ..)| s.as_str()).collect();
    sources.sort();
    let want: &[&str] = match payer {
        Spending => &["spending"],
        NotebookAndSpending => &["notebook", "spending"],
        NotebookAndChange => &["change", "notebook"],
    };
    assert_eq!(sources, want);
    assert!(app.st.view.ui.spend_enough);
}

/// Sign says why not: no prompt, no read, nothing signed, still on the note.
fn refuses(app: &mut App, payer: Payer, what: &str) {
    refuses_with(app, payer, REFUSED, what);
}

fn refuses_with(app: &mut App, payer: Payer, says: &str, what: &str) {
    let before = (asks().len(), reads());
    app.tap(payer.sign());
    assert_eq!(app.status(), says, "{what}");
    assert_eq!((app.asked(), asks().len(), reads()), (0, before.0, before.1), "{what}: asked");
    assert!(app.st.pending_broadcast.is_none() && app.st.built_psbt.is_none(), "{what}: signed");
    assert!(app.st.keys.pending_unlock.is_none() && app.st.view.ui.screen == Route::Compose, "{what}");
}

/// Sign asks for the seed once and the note is on Review: its transaction.
fn goes_out(app: &mut App, payer: Payer, what: &str) -> bitcoin::Transaction {
    app.tap(payer.sign());
    assert_eq!((app.asked(), app.status()), (1, copy::UNLOCK_WAITING), "{what}");
    app.answer(key(ABANDON));
    let p = app.st.pending_broadcast.as_ref().unwrap_or_else(|| panic!("{what}: {}", app.status()));
    assert_eq!((app.st.view.ui.screen, p.kind), (Route::Confirm, payer.kind()), "{what}");
    bitcoin::consensus::encode::deserialize_hex(&p.raw_hex).unwrap()
}

fn layers(tx: &bitcoin::Transaction) -> u8 {
    let payloads: Vec<Vec<u8>> = tx
        .output
        .iter()
        .filter_map(|o| app_core::notes_core::tx::op_return_payload(o.script_pubkey.as_bytes()).map(<[u8]>::to_vec))
        .collect();
    decode_note(&payloads).expect("a note").flags & (FLAG_PW | FLAG_MLKEM)
}

/// The outputs, every byte of them. Of a private note's text, which is sealed
/// with a new nonce each time, only the length and the layers.
fn outputs(tx: &bitcoin::Transaction, private: bool) -> String {
    let mut outs = tx.output.clone();
    for o in outs.iter_mut().filter(|o| private && o.script_pubkey.is_op_return()) {
        o.script_pubkey = bitcoin::ScriptBuf::from(vec![0; o.script_pubkey.len()]);
    }
    let mut bytes = bitcoin::consensus::encode::serialize(&outs);
    bytes.push(layers(tx));
    sha256::Hash::hash(&bytes).to_string()[..16].to_string()
}

#[test]
fn a_passphrase_is_refused_by_every_other_payer_until_it_is_off() {
    for payer in PAYERS {
        for to_contact in [false, true] {
            let what = format!("{payer:?} to_contact={to_contact}");
            let mut app = writing(to_contact, Ok(None));
            if !to_contact {
                app.quantum(0, QuantumAnswer::Present(Ok(false)));
            }
            app.tap(ComposeAction::PqMlkemToggled(false));
            app.tap(ComposeAction::SetPassphraseEnabled(true));
            app.tap(ComposeAction::PqGeneratePassphrase);
            pay_with(&mut app, payer);
            assert!(app.st.view.compose.pill_passphrase_on, "{what}");
            assert!(!app.st.view.compose.pq_security_label.is_empty(), "{what}: the layers are shown");
            refuses(&mut app, payer, &what);
            assert!(app.st.view.compose.pill_passphrase_on, "{what}: still on");
            app.tap(ComposeAction::SetPassphraseEnabled(false));
            assert!(!app.st.view.compose.pill_passphrase_on, "{what}");
            assert_eq!(layers(&goes_out(&mut app, payer, &what)), 0, "{what}");
        }
    }
}

#[test]
fn quantum_protection_is_refused_by_every_other_payer_until_it_is_off() {
    for payer in PAYERS {
        for to_contact in [false, true] {
            let what = format!("{payer:?} to_contact={to_contact}");
            let mut app = writing(to_contact, armor(7));
            if !to_contact {
                app.quantum(0, QuantumAnswer::Present(Ok(true))); // saved, and not read
            }
            let shown = app.st.view.compose.pill_quantum.clone();
            assert!(shown.starts_with("Quantum protection "), "{what}: {shown}");
            pay_with(&mut app, payer);
            refuses(&mut app, payer, &what);
            let v = &app.st.view.compose;
            assert_eq!((&v.pill_quantum, v.pill_quantum_tappable, v.pq_mlkem_enabled), (&shown, true, true), "{what}");
            app.tap(ComposeAction::PqMlkemToggled(false));
            assert_eq!(app.st.view.compose.pill_quantum, "Quantum off", "{what}");
            assert_eq!(layers(&goes_out(&mut app, payer, &what)), 0, "{what}");
            assert_eq!(reads(), 0, "{what}: the quantum key is not needed");
        }
    }
}

/// The other choices of Compose: with several recipients it is the same, and
/// then each of them gets the gift shown, from the coins that were chosen.
#[test]
fn several_recipients_the_gift_and_the_coins_are_as_shown() {
    for payer in PAYERS {
        let what = format!("{payer:?}");
        let mut app = writing(true, Ok(None));
        let second = contact(&mut app, 10);
        app.tap(ComposeAction::AddRecipientOpen);
        app.tap(ContactsAction::PickContact(second.clone()));
        app.tap(ComposeAction::SetComposeGift("1234".into()));
        pay_with(&mut app, payer);
        refuses(&mut app, payer, &what);
        app.tap(ComposeAction::PqMlkemToggled(false));
        let tx = goes_out(&mut app, payer, &what);
        for address in [reader(9).address(Network::Regtest), second] {
            let spk = Recipient::parse(Network::Regtest, &address).unwrap().spk;
            let paid: Vec<u64> =
                tx.output.iter().filter(|o| o.script_pubkey.as_bytes() == spk).map(|o| o.value.to_sat()).collect();
            assert_eq!(paid, [1234], "{what}");
        }
        let mut spent: Vec<(String, u32)> =
            tx.input.iter().map(|i| (i.previous_output.txid.to_string(), i.previous_output.vout)).collect();
        let mut chosen: Vec<(String, u32)> = app.st.mixed_selected.iter().map(|(_, t, v)| (t.clone(), *v)).collect();
        spent.sort();
        chosen.sort();
        assert_eq!(spent, chosen, "{what}");
    }
}

/// Whether there is a quantum key is not known yet when Sign is tapped: that is
/// settled before the seed is asked for, and without reading the key. One known
/// to be lost, or that cannot be asked about, has the words it always has.
#[test]
fn an_unknown_quantum_key_is_settled_before_the_seed() {
    for payer in PAYERS {
        for (there, says) in [
            (Ok(true), REFUSED),
            (Err(keychain::KEY_LOST.to_string()), copy::QUANTUM_KEY_LOST),
            (Err("busy".to_string()), copy::QUANTUM_KEY_UNREAD),
            (Ok(false), copy::UNLOCK_WAITING),
        ] {
            let mut app = writing(false, armor(7));
            pay_with(&mut app, payer);
            app.tap(payer.sign());
            assert_eq!((asks(), app.asked(), app.status()), (vec![false], 0, copy::QUANTUM_KEY_READING));
            app.quantum(0, QuantumAnswer::Present(there));
            assert_eq!((app.status(), app.asked()), (says, usize::from(says == copy::UNLOCK_WAITING)), "{payer:?}");
            assert!(app.st.pending_broadcast.is_none(), "{payer:?}: signed");
            assert_eq!(app.st.view.ui.screen, Route::Compose);
            if says == copy::UNLOCK_WAITING {
                app.answer(key(ABANDON));
                let p = app.st.pending_broadcast.as_ref().unwrap_or_else(|| panic!("{payer:?}: {}", app.status()));
                assert_eq!(p.kind, payer.kind());
            }
            assert!(reads() == 0 && app.st.keys.pq_imported.is_none(), "{payer:?}: read");
        }
    }
}

/// A saved key already known to be lost: Sign says so before the seed is asked
/// for, and with the protection off the note goes out.
#[test]
fn a_lost_quantum_key_is_said_before_the_seed() {
    for payer in PAYERS {
        let mut app = writing(false, lost());
        app.quantum(0, QuantumAnswer::Present(Err(keychain::KEY_LOST.to_string())));
        assert_eq!(app.st.keys.pq_look.saved, PqSaved::Lost);
        pay_with(&mut app, payer);
        refuses_with(&mut app, payer, copy::QUANTUM_KEY_LOST, "lost");
        app.tap(ComposeAction::PqMlkemToggled(false));
        assert_eq!(layers(&goes_out(&mut app, payer, "off")), 0);
    }
}

/// A key seen before that is not there now: refused once in its own words, and
/// the next Sign goes on, as with the notebook.
#[test]
fn a_quantum_key_that_went_away_is_said_once_unread() {
    for payer in PAYERS {
        let mut app = writing(false, Ok(None));
        app.quantum(0, QuantumAnswer::Present(Ok(true)));
        app.tap(ComposeAction::PqPanelToggled(true)); // finds none
        assert_eq!(app.st.keys.pq_look.saved, PqSaved::Unknown);
        pay_with(&mut app, payer);
        let before = reads();
        for says in [copy::QUANTUM_KEY_GONE, copy::UNLOCK_WAITING] {
            app.tap(payer.sign());
            let n = asks().len() - 1;
            assert!(!asks()[n], "{payer:?}: a read");
            app.quantum(n, QuantumAnswer::Present(Ok(false)));
            assert_eq!(app.status(), says, "{payer:?}");
        }
        assert_eq!(reads(), before);
    }
}

/// The handler refuses on its own too, for a front end that calls it itself,
/// and reads nothing either.
#[test]
fn the_handlers_alone_refuse_a_layer() {
    for payer in [Spending, NotebookAndSpending] {
        for (item, known_lost, says) in [(armor(7), false, REFUSED), (lost(), true, copy::QUANTUM_KEY_LOST)] {
            let mut app = writing(false, item.clone());
            if known_lost {
                app.quantum(0, QuantumAnswer::Read(item));
            }
            pay_with(&mut app, payer);
            app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
            app.st.dispatch_compose(payer.sign());
            assert_eq!((app.status(), reads()), (says, 0), "{payer:?}");
            assert!(app.st.pending_broadcast.is_none() && app.st.keys.pq_imported.is_none(), "{payer:?}");
        }
    }
}

/// Text that no transaction can carry turns Sign off, and shortening it turns it
/// on again, whichever payer it was measured for.
#[test]
fn a_note_too_large_is_measured_for_every_payer_and_shortened() {
    for payer in PAYERS {
        // Too many chunks for a note, and too large to be relayed.
        for (chunk, len) in [(80, 30_000), (app_core::store::DEFAULT_CHUNK, 120_000)] {
            let what = format!("{payer:?} chunk={chunk}");
            let mut app = writing(true, Ok(None));
            app.tap(ComposeAction::PqMlkemToggled(false));
            app.st.store.as_mut().unwrap().chunk_size = chunk;
            let coin = &mut app.st.store.as_mut().unwrap().utxos[0];
            coin.value = 9_000_000;
            app.st.spending_coins[0].value = 9_000_000;
            pay_with(&mut app, payer);
            let write = |app: &mut App, text: String| {
                app.st.view.compose.compose_text = text.into();
                app.st.refresh_compose_from("edit");
            };
            write(&mut app, "x".repeat(len));
            assert_eq!((app.st.view.ui.spend_enough, &*app.st.view.compose.cost_line), (false, copy::NOTE_TOO_LARGE), "{what}");
            app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
            app.tap(payer.sign());
            assert_eq!(app.status(), copy::NOTE_TOO_LARGE, "{what}");
            assert!(app.st.pending_broadcast.is_none(), "{what}");
            write(&mut app, "hello".into());
            assert!(app.st.view.ui.spend_enough, "{what}: shortened");
            app.tap(payer.sign());
            assert!(app.st.pending_broadcast.is_some(), "{what}: {}", app.status());
        }
    }
}

/// The note is measured while the change address is not valid too: both are
/// said, and shortening the note leaves only the address.
#[test]
fn a_note_too_large_is_measured_with_a_change_address_that_is_not_valid() {
    for payer in PAYERS {
        let mut app = writing(true, Ok(None));
        app.tap(ComposeAction::PqMlkemToggled(false));
        app.st.store.as_mut().unwrap().utxos[0].value = 9_000_000;
        app.st.spending_coins[0].value = 9_000_000;
        pay_with(&mut app, payer);
        app.tap(ChangeAction::ChangePick("custom".into()));
        app.st.view.ui.change_address = "bcrt1nonsense".into();
        app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        for (len, line) in [(120_000, copy::NOTE_TOO_LARGE), (5, "")] {
            app.st.view.compose.compose_text = "x".repeat(len);
            app.tap(UiAction::ComposeChanged);
            app.st.refresh_compose_from("edit");
            let large = !line.is_empty();
            assert_eq!((app.st.compose_oversize, app.st.view.compose.cost_line.as_str()), (large, line), "{payer:?}");
            assert_eq!(app.st.view.change.change_error, "Not a valid regtest address.", "{payer:?}");
            assert!(!(large && app.st.view.ui.spend_enough), "{payer:?}: Sign is on");
            app.tap(payer.sign());
            let says = if large { copy::NOTE_TOO_LARGE } else { NOT_VALID };
            assert_eq!(app.status(), says, "{payer:?}");
            assert!(app.st.pending_broadcast.is_none(), "{payer:?}: signed");
        }
    }
}

const NOT_VALID: &str = "change address isn't a valid regtest address";

/// A custom change address that is not there or not valid is refused before the seed is asked
/// for, and no price is shown; once typed, it gets the leftover.
fn needs_the_change_address(payer: Payer) {
    let mut app = writing(true, Ok(None));
    app.tap(ComposeAction::PqMlkemToggled(false));
    pay_with(&mut app, payer);
    app.tap(ChangeAction::ChangePick("custom".into()));
    let words = NOT_TYPED.map(|typed| (typed, copy::CHANGE_ADDRESS_EMPTY, "Change: enter an address"));
    for (typed, words, line) in words.into_iter().chain([("bcrt1nonsense", NOT_VALID, "Change: ⚠ invalid")]) {
        app.st.view.ui.change_address = typed.into();
        app.tap(UiAction::ComposeChanged);
        app.st.refresh_compose_from("edit");
        refuses_with(&mut app, payer, words, typed);
        let v = &app.st.view;
        assert_eq!((v.compose.cost_line.as_str(), v.ui.cost_total.as_str()), ("", ""), "{payer:?} {typed:?}");
        assert_eq!(v.ui.change_amount, line, "{payer:?} {typed:?}");
        assert!(v.ui.spend_enough, "{payer:?} {typed:?}: the coins do cover it");
    }
    let address = reader(12).address(Network::Regtest);
    app.st.view.ui.change_address = address.clone();
    app.tap(UiAction::ComposeChanged);
    app.st.refresh_compose_from("edit");
    let tx = goes_out(&mut app, payer, "typed");
    let spk = Recipient::parse(Network::Regtest, &address).unwrap().spk;
    let last = tx.output.last().unwrap();
    assert!(last.script_pubkey.as_bytes() == spk && last.value.to_sat() > 10_000, "{payer:?}: {last:?}");
}

#[test]
fn the_spending_wallet_does_not_pay_without_the_change_address() {
    needs_the_change_address(Spending);
}

#[test]
fn a_mix_does_not_pay_without_the_change_address() {
    needs_the_change_address(NotebookAndSpending);
    needs_the_change_address(NotebookAndChange);
}

/// The spending wallet alone cannot pay its leftover to the notebook.
#[test]
fn the_spending_wallet_refuses_a_change_place_it_does_not_pay() {
    let mut app = writing(true, Ok(None));
    app.tap(ComposeAction::PqMlkemToggled(false));
    pay_with(&mut app, Spending);
    for place in ["notebook", "wallet:gone"] {
        app.tap(ChangeAction::ChangePick(place.into()));
        change_says(&app.st, copy::OWN_CHANGE, place);
        refuses_with(&mut app, Spending, copy::OWN_CHANGE, place);
    }
    app.tap(ChangeAction::ChangePick("spending".into()));
    change_is_fine(&app.st, "spending");
    goes_out(&mut app, Spending, "spending");
}

/// A mix cannot pay its leftover to an external wallet that is not in it, as
/// when the choice was made for another payer. Choosing again cures it.
#[test]
fn a_mix_refuses_a_change_place_it_does_not_pay() {
    for payer in [NotebookAndSpending, NotebookAndChange] {
        for cure in ["notebook", "spending"] {
            let mut app = writing(true, Ok(None));
            app.tap(ComposeAction::PqMlkemToggled(false));
            app.tap(ChangeAction::ChangePick("wallet:gone".into()));
            pay_with(&mut app, payer);
            change_says(&app.st, copy::OWN_CHANGE, "stale");
            refuses_with(&mut app, payer, copy::OWN_CHANGE, "stale");
            app.tap(ChangeAction::ChangePick(cure.into()));
            change_is_fine(&app.st, cure);
            goes_out(&mut app, payer, cure);
        }
    }
}

/// A change place that Sign refuses is refused before the quantum key of a note
/// to myself is asked about, in the driver and in the handler.
#[test]
fn a_refused_change_place_asks_nothing_about_the_quantum_key() {
    let places = [("custom", "bcrt1nonsense", NOT_VALID), ("custom", "", copy::CHANGE_ADDRESS_EMPTY), ("wallet:gone", "", "")];
    for payer in [Some(Spending), Some(NotebookAndSpending), Some(NotebookAndChange), None] {
        for (place, typed, words) in places {
            let what = format!("{payer:?} {place} {typed}");
            let mut app = writing(false, armor(7));
            let sign = match payer {
                Some(payer) => {
                    pay_with(&mut app, payer);
                    payer.sign()
                }
                None => {
                    let desk = payer_wallet();
                    let id = desk.id.clone();
                    app.st.funding_wallets.push(desk);
                    pay_outside(&mut app.st, &id, &[(1, 50_000)]);
                    app.st.view.ui.screen = Route::Compose;
                    ComposeAction::FundBuild
                }
            };
            app.tap(ChangeAction::ChangePick(place.into()));
            app.st.view.ui.change_address = typed.into();
            app.st.refresh_compose_from("edit");
            assert!(app.st.keys.pq_look.saved == PqSaved::NotAsked && app.st.quantum_key_missing(), "{what}");
            let words = match (words, payer) {
                ("", None) => copy::EXTERNAL_CHANGE,
                ("", _) => copy::OWN_CHANGE,
                _ => words,
            };
            let before = (asks().len(), reads());
            for by_driver in [true, false] {
                app.st.view.ui.status = String::new();
                match by_driver {
                    true => app.tap(sign.clone()),
                    false => app.st.dispatch_compose(sign.clone()),
                }
                assert_eq!(app.status(), words, "{what} by_driver={by_driver}");
                assert_eq!((app.asked(), asks().len(), reads()), (0, before.0, before.1), "{what}");
                assert_eq!(app.st.keys.pq_look.saved, PqSaved::NotAsked, "{what}: the key store was asked");
                assert!(app.st.keys.pending_unlock.is_none() && app.st.built_psbt.is_none(), "{what}");
            }
        }
    }
}

/// The notebook's measure of the note does not outlive the notebook as payer.
#[test]
fn a_note_too_large_for_the_notebook_is_shortened_for_the_spending_wallet() {
    let mut app = writing(true, Ok(None));
    app.tap(ComposeAction::PqMlkemToggled(false));
    app.st.view.compose.compose_text = "x".repeat(120_000).into();
    app.st.refresh_compose_from("edit");
    assert!(app.st.compose_oversize);
    app.st.view.compose.compose_text = "hello".into();
    pay_with(&mut app, Spending);
    assert!(!app.st.compose_oversize && app.st.view.ui.spend_enough);
}

/// The outputs of notes without a layer, as they were built before the refusal
/// was added (the values are from that version).
#[test]
fn a_note_without_a_layer_has_the_same_outputs_as_before() {
    let mut got = Vec::new();
    for payer in PAYERS {
        for to_contact in [false, true] {
            for private in [false, true] {
                let mut app = writing(to_contact, Ok(None));
                if !to_contact {
                    app.quantum(0, QuantumAnswer::Present(Ok(false)));
                }
                app.tap(ComposeAction::PqMlkemToggled(false));
                app.tap(ComposeAction::SetComposeVisibility(private));
                pay_with(&mut app, payer);
                let tx = goes_out(&mut app, payer, &format!("{payer:?} {to_contact} {private}"));
                got.push(outputs(&tx, private));
            }
        }
    }
    assert_eq!(got, BEFORE);
}

#[rustfmt::skip]
const BEFORE: [&str; 12] = [
    "b404bef7f4b64699", "32317ea2c122505a", "a0a6474ba758d498", "66c765a20cf8cc49",
    "7ee962e9bdd5d7d3", "242b00eebc11aa68", "0af3470b49f2bbf3", "36de19ff6a7900a7",
    "25cb775a82801a1f", "45b94dc8305ac7e1", "79883a0a5a6363d6", "6ec9dd7185ce2802",
];

/// A public note has no layer, whatever was switched on while it was private.
#[test]
fn a_public_note_is_not_refused() {
    for payer in PAYERS {
        let mut app = writing(true, Ok(None));
        app.tap(ComposeAction::SetPassphraseEnabled(true));
        pay_with(&mut app, payer);
        app.tap(ComposeAction::SetComposeVisibility(false));
        assert_eq!(layers(&goes_out(&mut app, payer, "public")), 0);
    }
}

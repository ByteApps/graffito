//! The fixtures of the new notebooks: each draft and each state of `view/nbk.rs`. Everything is
//! invented, as in [`crate::fixture`]. The addresses are of the public all-"abandon" test phrase
//! on regtest, m/84'/1'/0'/0/1, 3 and 5.

use crate::copy::notebooks as text;
use crate::qr::qr_matrix;
use crate::route::Route;
use crate::view::*;

pub(crate) const A1: &str = "bcrt1qd7spv5q28348xl4myc8zmh983w5jx32cs707jh";
pub(crate) const A3: &str = "bcrt1qynpgs6wap6h9uvy7j0xlesew2w82qn039tzepj";
pub(crate) const A5: &str = "bcrt1qr7scvm07ta0ldzlrmk7rnmc9lk356yarcts3za";
pub(crate) const LONG_NAME: &str = "Everything I want to remember about the winter we walked along the coast";
pub(crate) const LONG_PERSON: &str = "Alexandrina Featherstonehaugh";
/// All the bitcoin there will ever be.
pub(crate) const ALL_SATS: u64 = 2_100_000_000_000_000;

/// The states next to the three drafts that have a route of their own. In the order of
/// `fixture::VARIANTS`.
pub(crate) const STATES: &[&str] = &[
    "nbk-list-empty", "nbk-list-searching", "nbk-list-search-stopped", "nbk-list-states",
    "nbk-list-locked", "nbk-list-two-unused", "nbk-list-making", "nbk-list-archived", "nbk-list-long",
    "nbk-notebook-empty", "nbk-notebook-searching", "nbk-notebook-search-stopped",
    "nbk-notebook-server-searching", "nbk-notebook-unreachable", "nbk-notebook-node-too-old",
    "nbk-notebook-node-deleted-blocks", "nbk-notebook-locked", "nbk-notebook-opening",
    "nbk-notebook-newer-app", "nbk-notebook-file-missing", "nbk-notebook-file-set-aside",
    "nbk-notebook-senders", "nbk-notebook-closed-notes", "nbk-notebook-waiting", "nbk-notebook-lost",
    "nbk-notebook-waits-search", "nbk-notebook-waits-cards", "nbk-notebook-waits-file",
    "nbk-notebook-cards-gone", "nbk-notebook-missing", "nbk-notebook-missing-unsure", "nbk-notebook-long",
    "nbk-add-bitcoin-used", "nbk-add-bitcoin-used-anyway", "nbk-add-bitcoin-shown-again",
    "nbk-add-bitcoin-incoming", "nbk-add-bitcoin-none", "nbk-add-bitcoin-locked", "nbk-add-bitcoin-long",
];

/// An invented transaction id. With 5000 none of them looks like an address ("bc1").
pub(crate) fn id(n: u64) -> String {
    let mut x = (5000 + n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    (0..4)
        .map(|_| {
            x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            format!("{:016x}", z ^ (z >> 31))
        })
        .collect()
}

pub(crate) fn person(contact: u32, name: &str) -> NbkPerson {
    NbkPerson { contact, name: name.into() }
}

fn row(number: u32, name: &str, sats: u64, notes: u32, newest: NbkNewest, note: &str) -> NbkRow {
    NbkRow {
        number,
        name: name.into(),
        sats: Some(sats),
        notes: Some(notes),
        line: text::row_line(Some(sats), Some(notes)),
        newest,
        snippet: text::snippet(newest, note),
        unread: Some(0),
        status: NbkStatus::UpToDate,
        status_line: String::new(),
    }
}

fn with_status(mut r: NbkRow, status: NbkStatus) -> NbkRow {
    r.status = status;
    r.status_line = text::status_line(status).into();
    r
}

/// A notebook that no server was ever asked about.
fn never_searched(number: u32, name: &str, status: NbkStatus) -> NbkRow {
    let known = NbkRow { sats: None, notes: None, line: text::row_line(None, None), unread: None, ..row(number, name, 0, 0, NbkNewest::NotKnown, "") };
    with_status(known, status)
}

fn set_new(l: &mut NbkListView, new: NbkNew) {
    l.new_notebook = new;
    let own_node = matches!(l.status, NbkStatus::ServerUnreachable { own_node: true });
    l.new_text = text::name_server(text::new_text(new), own_node);
}

fn set_list_status(l: &mut NbkListView, status: NbkStatus) {
    l.status = status;
    l.notice = text::list_notice(status);
}

/// Draft 01.
pub(crate) fn list() -> NbkListView {
    let mut l = NbkListView { offered: true, empty_text: text::NO_NOTEBOOKS_YET.into(), ..Default::default() };
    set_list_status(&mut l, NbkStatus::UpToDate);
    set_new(&mut l, NbkNew::Ready);
    l.rows = vec![
        row(0, "Diary", 24_300, 12, NbkNewest::Public, "Walked to the harbour before work."),
        NbkRow { unread: Some(1), ..row(1, "Letters with Ana", 8_140, 7, NbkNewest::Private, "") },
        row(2, "Shop log", 1_905, 3, NbkNewest::Public, "Open again on Monday."),
        row(3, "Travel", 0, 0, NbkNewest::NoNotes, ""),
    ];
    l
}

fn note(n: u64, from: NbkFrom, not_sure: Option<NbkNotSure>, by_you: NbkByYou, kind: NbkKind, body: &str, place: NbkPlace) -> NbkNote {
    NbkNote {
        id: id(n),
        kind,
        kind_line: text::kind_line(kind).into(),
        closed: None,
        text: text::note_text(kind, None, body),
        place,
        place_line: text::place_line(place),
        block_time: None,
        unread: false,
        ..NbkNote::sent_by(from, not_sure, by_you)
    }
}

const PRIVATE: NbkKind = NbkKind::Private { password: false };

fn block(height: u64) -> NbkPlace {
    NbkPlace::Final { height }
}

fn set_status(b: &mut NbkView, status: NbkStatus) {
    b.status = status;
    b.notice = text::status_notice(status);
    b.empty = if b.notes.is_empty() { text::empty(status, b.sats, b.waits_for.iter().any(|w| w.why == NbkWhy::ScanIncomplete)) } else { NbkNotice::default() };
}

fn set_sats(b: &mut NbkView, sats: Option<u64>) {
    b.sats = sats;
    b.bitcoin_line = text::bitcoin_line(sats);
}

/// Draft 02.
pub(crate) fn notebook() -> NbkView {
    let nothing = NbkByYou::Nothing;
    let ana = person(1, "Ana");
    let mut b = NbkView { number: 0, name: "Diary".into(), can_add_bitcoin: true, ..Default::default() };
    set_sats(&mut b, Some(24_300));
    let mut notes = vec![
        note(6, NbkFrom::Myself, None, nothing.clone(), PRIVATE, "Idea for the garden: beans along the wall.", NbkPlace::Waiting),
        note(1, NbkFrom::Contact { person: ana.clone(), proof: NbkProof::SenderProof }, None, nothing.clone(), PRIVATE, "The keys are under the blue pot.", NbkPlace::InBlock { height: 231_408, confirmations: Some(3) }),
        NbkNote {
            unread: true,
            ..note(2, NbkFrom::SaysItIsFrom { person: ana.clone() }, Some(NbkNotSure::NotOnChain), nothing.clone(), PRIVATE, "Can you bring the ladder?", block(231_390))
        },
        note(3, NbkFrom::Unknown, None, nothing.clone(), NbkKind::Public, "I can lend you the 50 until Friday.", block(231_301)),
        note(4, NbkFrom::SaysItIsFrom { person: ana }, Some(NbkNotSure::NotOnChain), NbkByYou::Verified, PRIVATE, "Dinner moved to eight.", block(231_282)),
        note(5, NbkFrom::Myself, None, nothing, NbkKind::Public, "Happy birthday, Ben!", block(230_990)),
    ];
    // Dec 27, 14:05 and 11:20, Dec 26, 20:02 and 16:45, Dec 24, 18:12, UTC. The first one waits.
    let times = [1_798_380_300, 1_798_370_400, 1_798_315_320, 1_798_303_500, 1_798_135_920];
    for (note, time) in notes.iter_mut().skip(1).zip(times) {
        note.block_time = Some(time);
    }
    b.set_notes(notes);
    set_status(&mut b, NbkStatus::UpToDate);
    b
}

/// A notebook before any search is done.
fn not_known(status: NbkStatus) -> NbkView {
    let mut b = NbkView { number: 3, name: "Travel".into(), ..Default::default() };
    set_sats(&mut b, None);
    set_status(&mut b, status);
    b
}

fn needs_owner(b: &mut NbkView, waits_for: Vec<NbkWaitsFor>) {
    set_status(b, NbkStatus::NeedsOwner);
    b.waits_for = waits_for;
}

/// The notebook waits for one entry of which it is not known whether it was sent.
pub(crate) fn wait_for_not_sure(b: &mut NbkView, n: u64, what: NbkSent, who: NbkPerson, address: &str, sats: u64) {
    needs_owner(b, vec![text::waits_for(NbkWhy::EarlierNotSure, NbkStops::Everything)]);
    b.waiting = vec![waiting(n, what, vec![paid(Some(who), address, sats)], false, NbkGiveUp::NotOffered)];
}

pub(crate) fn paid(who: Option<NbkPerson>, address: &str, sats: u64) -> NbkPaid {
    NbkPaid { line: text::paid_line(who.as_ref(), address, sats), person: who, address: address.into(), sats }
}

pub(crate) fn waiting(n: u64, what: NbkSent, paid: Vec<NbkPaid>, sent: bool, give_up: NbkGiveUp) -> NbkWaiting {
    let what_line = text::sent_line(what).into();
    let offer = if sent { NbkOffer::Nothing } else { NbkOffer::SendAgain };
    let give_up_title = if give_up == NbkGiveUp::Offered { text::give_up_title(what).into() } else { String::new() };
    NbkWaiting { id: id(n), what, what_line, paid, sent, text: text::waiting_text(sent, give_up).into(), give_up, offer, give_up_title }
}

fn lost(n: u64, what: NbkSent, paid: Vec<NbkPaid>, why: NbkWhyLost) -> NbkLost {
    NbkLost { id: id(n), what, what_line: text::sent_line(what).into(), paid, why, text: text::lost_text(why) }
}

fn card(n: u64, known: Option<(u8, &str)>) -> NbkCard {
    NbkCard { key: id(n), number: known.map(|k| k.0), name: known.map_or(String::new(), |k| k.1.into()) }
}

/// Drafts 03 and 03b, and the states without a draft.
fn add_bitcoin(name: &str, state: NbkAddress, address: &str) -> NbkAddBitcoinView {
    NbkAddBitcoinView {
        number: 0,
        name: name.into(),
        state,
        intro: if address.is_empty() { String::new() } else { text::add_intro(name) },
        address: address.into(),
        address_qr: if address.is_empty() { Default::default() } else { qr_matrix(&address.to_uppercase()) },
        address_note: text::address_note(state).into(),
        notice: text::address_notice(state),
        old_address_button: if state == NbkAddress::FreshAfterUsed { text::USE_OLD_ADDRESS.into() } else { String::new() },
        copy_button: match state {
            _ if address.is_empty() => "",
            NbkAddress::FreshAfterUsed => text::COPY_NEW_ADDRESS,
            _ => text::COPY_ADDRESS,
        }
        .into(),
        incoming: Vec::new(),
    }
}

fn incoming(n: u64, sats: u64) -> NbkIncoming {
    NbkIncoming { id: id(n), sats, line: text::incoming_line(sats) }
}

/// Fills the page of `v.ui.screen` with its draft, unless a state is there already.
pub(crate) fn draft(v: &mut Views) {
    if v.nbk_list.offered {
        return;
    }
    v.nbk_list = list();
    match v.ui.screen {
        Route::NbkNotebook => v.nbk = notebook(),
        Route::NbkAddBitcoin => {
            v.nbk = notebook();
            v.nbk_add_bitcoin = add_bitcoin("Diary", NbkAddress::New, A1);
        }
        _ => {}
    }
}

/// The state fixture `name`. False: it is none of [`STATES`].
pub(crate) fn state(v: &mut Views, name: &str) -> bool {
    if !STATES.contains(&name) {
        return false;
    }
    v.nbk_list = list();
    if let Some(rest) = name.strip_prefix("nbk-list-") {
        v.ui.screen = Route::NbkList;
        list_state(&mut v.nbk_list, rest);
    } else if let Some(rest) = name.strip_prefix("nbk-notebook-") {
        v.ui.screen = Route::NbkNotebook;
        v.nbk = notebook_state(rest);
    } else if let Some(rest) = name.strip_prefix("nbk-add-bitcoin-") {
        v.ui.screen = Route::NbkAddBitcoin;
        v.nbk = notebook();
        v.nbk_add_bitcoin = add_bitcoin_state(rest);
    }
    true
}

fn list_state(l: &mut NbkListView, name: &str) {
    let refused = |why| NbkNew::Refused { why };
    match name {
        "empty" => l.rows.clear(),
        "searching" => {
            l.rows.clear();
            set_list_status(l, NbkStatus::Searching { first: true, own_node: true });
            l.empty_text.clear();
            set_new(l, refused(NbkWhyNoNew::StillSearching));
        }
        "search-stopped" => {
            l.rows.truncate(1);
            set_list_status(l, NbkStatus::SearchStopped { own_node: true });
            set_new(l, refused(NbkWhyNoNew::SearchStopped));
        }
        "states" => {
            set_list_status(l, NbkStatus::ServerUnreachable { own_node: true });
            set_new(l, refused(NbkWhyNoNew::ServerUnreachable));
            let status = [
                NbkStatus::Searching { first: true, own_node: true },
                NbkStatus::SearchStopped { own_node: true },
                NbkStatus::NodeCannot { why: NbkNodeCannot::OldBlocksDeleted },
                NbkStatus::NotReadable { why: NbkNotReadable::NewerApp },
                NbkStatus::NotAsked,
            ];
            let names = ["Garden", "Music", "Recipes", "Letters", "Work"];
            l.rows = vec![row(0, "Diary", 24_300, 12, NbkNewest::Private, "")];
            l.rows.push(with_status(row(1, "Family", 9_100, 4, NbkNewest::Private, ""), NbkStatus::NeedsOwner));
            l.rows.push(with_status(
                row(2, "Ideas", 1, 1, NbkNewest::Public, "First idea"),
                NbkStatus::ServerUnreachable { own_node: true },
            ));
            for (number, (name, status)) in (3..).zip(names.into_iter().zip(status)) {
                l.rows.push(never_searched(number, name, status));
            }
        }
        "locked" => {
            set_list_status(l, NbkStatus::NotReadable { why: NbkNotReadable::Locked });
            set_new(l, refused(NbkWhyNoNew::Locked));
            for r in &mut l.rows {
                // The list knows the counts while locked, and nothing of the notes.
                *r = with_status(NbkRow { newest: NbkNewest::NotKnown, snippet: String::new(), unread: None, ..r.clone() }, l.status);
            }
        }
        "two-unused" => {
            l.rows.push(row(4, "Garden", 0, 0, NbkNewest::NoNotes, ""));
            set_new(l, refused(NbkWhyNoNew::TwoUnused));
        }
        "making" => set_new(l, NbkNew::Making),
        "archived" => l.archived = vec![row(5, "Old diary", 0, 31, NbkNewest::Private, "")],
        "long" => {
            l.rows = vec![
                NbkRow { unread: Some(u32::MAX), ..row(0, LONG_NAME, ALL_SATS, u32::MAX, NbkNewest::Public, &"A long note that goes on and on. ".repeat(12)) },
                with_status(row(1, LONG_NAME, ALL_SATS, u32::MAX, NbkNewest::Private, ""), NbkStatus::Searching { first: false, own_node: true }),
            ];
        }
        _ => unreachable!("{name} is in STATES"),
    }
}

fn notebook_state(name: &str) -> NbkView {
    use NbkStops::*;
    let mut b = notebook();
    let own_node = true;
    let (ana, ben) = (|| Some(person(1, "Ana")), || Some(person(2, "Ben")));
    let because = |stops, why: &[NbkWhy]| why.iter().map(|w| text::waits_for(*w, stops)).collect::<Vec<_>>();
    match name {
        "empty" => {
            b = NbkView { number: 3, name: "Travel".into(), can_add_bitcoin: true, ..Default::default() };
            set_sats(&mut b, Some(0));
            set_status(&mut b, NbkStatus::UpToDate);
        }
        "searching" => b = not_known(NbkStatus::Searching { first: true, own_node }),
        "search-stopped" => b = not_known(NbkStatus::SearchStopped { own_node }),
        "server-searching" => set_status(&mut b, NbkStatus::Searching { first: false, own_node: false }),
        "unreachable" => set_status(&mut b, NbkStatus::ServerUnreachable { own_node }),
        "node-too-old" => b = not_known(NbkStatus::NodeCannot { why: NbkNodeCannot::TooOld }),
        "node-deleted-blocks" => b = not_known(NbkStatus::NodeCannot { why: NbkNodeCannot::OldBlocksDeleted }),
        "locked" => {
            let mut notes = std::mem::take(&mut b.notes);
            for n in &mut notes {
                if matches!(n.kind, NbkKind::Private { .. }) {
                    let from = match n.from {
                        NbkFrom::Myself => NbkFrom::Myself,
                        _ => NbkFrom::NotOpen { notebook_of: None },
                    };
                    *n = NbkNote { id: n.id.clone(), block_time: n.block_time, ..note(0, from, None, NbkByYou::Nothing, n.kind, "", n.place) };
                    n.closed = Some(NbkClosed::Locked);
                    n.text = text::note_text(n.kind, n.closed, "");
                }
            }
            b.set_notes(notes);
            b.can_add_bitcoin = false;
            set_status(&mut b, NbkStatus::NotReadable { why: NbkNotReadable::Locked });
        }
        "opening" => b = not_known(NbkStatus::NotReadable { why: NbkNotReadable::Opening }),
        "newer-app" => b = not_known(NbkStatus::NotReadable { why: NbkNotReadable::NewerApp }),
        "file-missing" => b = not_known(NbkStatus::NotReadable { why: NbkNotReadable::FileMissing }),
        "file-set-aside" => b = not_known(NbkStatus::NotReadable { why: NbkNotReadable::FileSetAside }),
        "senders" => b.set_notes(every_sender()),
        "closed-notes" => {
            b.set_notes(every_closed());
            b.unfinished = true;
        }
        "waiting" => {
            needs_owner(&mut b, because(Everything, &[NbkWhy::EarlierNotSure]));
            b.waiting = vec![
                waiting(40, NbkSent::ToContacts { password: false }, vec![paid(ana(), A3, 1_000), paid(ben(), A5, 330)], true, NbkGiveUp::NotOffered),
                waiting(41, NbkSent::Public, Vec::new(), false, NbkGiveUp::Offered),
                waiting(42, NbkSent::Payment, vec![paid(None, A5, 12_500)], false, NbkGiveUp::AfterRestart),
                waiting(43, NbkSent::CardHash, Vec::new(), false, NbkGiveUp::NotOffered),
            ];
        }
        "lost" => {
            needs_owner(&mut b, because(Everything, &[NbkWhy::LostNotTold]));
            b.lost = vec![
                lost(50, NbkSent::ToContacts { password: true }, vec![paid(ana(), A3, 1_000)], NbkWhyLost::CoinSpent { confirmations: 1 }),
                lost(51, NbkSent::Myself { password: false }, Vec::new(), NbkWhyLost::CoinNeverMade { confirmations: 144 }),
                lost(52, NbkSent::Card, Vec::new(), NbkWhyLost::BuiltOnLost),
                lost(53, NbkSent::End, vec![paid(None, A5, 24_180)], NbkWhyLost::GivenUp),
            ];
        }
        "waits-search" => {
            let mut all = because(UntilSeen, &[NbkWhy::ChainBroken, NbkWhy::ChainPassedOn]);
            all.extend(because(Nothing, &[NbkWhy::ChainEnded]));
            all.extend(because(Everything, &[
                NbkWhy::SentNotFound, NbkWhy::TwoSpends, NbkWhy::SignatureWrong, NbkWhy::OrderNotKnown, NbkWhy::ScanIncomplete,
            ]));
            all.extend([true, false].map(text::search_end_not_seen));
            needs_owner(&mut b, all);
        }
        "waits-cards" => {
            let mut all = because(PrivateNotes, &[
                NbkWhy::CardNameNeeded, NbkWhy::CardMissing, NbkWhy::CardChainNotOpen, NbkWhy::CardWithoutProof,
            ]);
            all.extend(because(Nothing, &[NbkWhy::CardsMadeAgain]));
            needs_owner(&mut b, all);
        }
        "waits-file" => {
            let all = because(Everything, &[
                NbkWhy::DiskRefused, NbkWhy::FilesBusy, NbkWhy::BackupNotOff, NbkWhy::FileChanged,
                NbkWhy::ServerProofWrong, NbkWhy::AddressesWrong, NbkWhy::ProgramError,
            ]);
            needs_owner(&mut b, all);
        }
        "cards-gone" => {
            needs_owner(&mut b, Vec::new());
            b.gone_cards = vec![card(60, Some((3, "Mia"))), card(61, Some((4, "Mia at work")))];
            (b.gone_cards_title, b.gone_cards_text) = (text::GONE_CARDS_TITLE.into(), text::GONE_CARDS.into());
        }
        "missing" | "missing-unsure" => {
            needs_owner(&mut b, because(Everything, &[NbkWhy::ScanIncomplete]));
            let to_ana = vec![paid(ana(), A3, 1_000)];
            let line = text::missing_line(NbkSent::ToContacts { password: false }, &to_ana);
            b.missing = NbkMissing {
                steps: vec![id(70), id(73)],
                cards: vec![card(71, Some((5, "Mia"))), card(72, None)],
                text: text::MISSING.into(),
                title: text::MISSING_TITLE.into(),
                step_lines: vec![NbkMissingStep { id: id(70), line, paid: to_ana }, NbkMissingStep { id: id(73), ..Default::default() }],
                ask_title: text::LET_GO_TITLE.into(),
                ask_text: text::LET_GO.into(),
                can_let_go: true,
            };
            if name == "missing-unsure" {
                b.missing = NbkMissing {
                    text: text::missing_cannot_say(false),
                    title: text::MISSING_UNSURE_TITLE.into(),
                    ask_title: String::new(),
                    ask_text: String::new(),
                    can_let_go: false,
                    ..b.missing
                };
            }
        }
        "long" => {
            b.name = LONG_NAME.into();
            set_sats(&mut b, Some(ALL_SATS));
            let long = person(9, LONG_PERSON);
            b.set_notes(vec![
                note(80, NbkFrom::SaysItIsFrom { person: long.clone() }, Some(NbkNotSure::ServerContradictsItself), NbkByYou::Nothing, PRIVATE, &"A long note that goes on and on. ".repeat(40), block(9_999_999)),
                note(81, NbkFrom::Contact { person: long, proof: NbkProof::ChainNamesAnotherCard }, Some(NbkNotSure::Waiting), NbkByYou::Nothing, PRIVATE, &"Donaudampfschifffahrt".repeat(12), NbkPlace::Waiting),
            ]);
        }
        _ => unreachable!("{name} is in STATES"),
    }
    b
}

/// Every way in which a sender is known or not.
fn every_sender() -> Vec<NbkNote> {
    let ana = || person(1, "Ana");
    let nothing = || NbkByYou::Nothing;
    let contact = |proof| NbkFrom::Contact { person: ana(), proof };
    let from = [
        (contact(NbkProof::SenderProof), None, nothing()),
        (contact(NbkProof::Chain), None, nothing()),
        (contact(NbkProof::ChainNamesAnotherCard), None, nothing()),
        (contact(NbkProof::SenderProof), Some(NbkNotSure::Waiting), nothing()),
        (NbkFrom::NotebookOf { person: ana() }, None, nothing()),
        (NbkFrom::SaysItIsFrom { person: ana() }, Some(NbkNotSure::NotChecked), nothing()),
        (NbkFrom::SaysItIsFrom { person: ana() }, Some(NbkNotSure::ServerContradictsItself), nothing()),
        (NbkFrom::SaysItIsFrom { person: ana() }, Some(NbkNotSure::ChainBroken), nothing()),
        (NbkFrom::SaysItIsFrom { person: ana() }, Some(NbkNotSure::ChainEnded), nothing()),
        (NbkFrom::SaysItIsFrom { person: ana() }, Some(NbkNotSure::NotOnChain), NbkByYou::Verified),
        (NbkFrom::Unknown, Some(NbkNotSure::SeveralContacts), nothing()),
        (NbkFrom::Unknown, None, NbkByYou::Picked { person: person(2, "Ben") }),
        (NbkFrom::Myself, None, nothing()),
        (NbkFrom::NotebookOf { person: ana() }, None, NbkByYou::Verified),
        (NbkFrom::SaysItIsFrom { person: ana() }, Some(NbkNotSure::NotOnChain), NbkByYou::Picked { person: person(2, "Ben") }),
    ];
    (10..)
        .zip(from)
        .map(|(n, (from, not_sure, by_you))| {
            let place = if not_sure == Some(NbkNotSure::Waiting) { NbkPlace::Waiting } else { block(231_400 - n) };
            note(n, from, not_sure, by_you, PRIVATE, "Hello.", place)
        })
        .collect()
}

/// Every reason why a note is not open, and the rows that are no note.
fn every_closed() -> Vec<NbkNote> {
    use NbkClosed::*;
    let closed = [Locked, PasswordNeeded, NoPairKeyYet, Damaged, NotForUs, NotYet];
    let mut out: Vec<_> = (100..)
        .zip(closed)
        .map(|(n, why)| {
            let kind = NbkKind::Private { password: why == PasswordNeeded };
            let of = (n % 2 == 0).then(|| person(1, "Ana"));
            let from = NbkFrom::NotOpen { notebook_of: of };
            let NbkNote { closed, from_line, from_detail, .. } = NbkNote::closed_from(from.clone(), None, NbkByYou::Nothing, Some(why));
            let text = text::note_text(kind, closed, "");
            NbkNote { closed, from_line, from_detail, text, ..note(n, from, None, NbkByYou::Nothing, kind, "", block(231_400 - n)) }
        })
        .collect();
    for (n, kind, from) in [
        (110, NbkKind::CannotRead, NbkFrom::Unknown),
        (111, NbkKind::Card, NbkFrom::Myself),
        (112, NbkKind::End, NbkFrom::Myself),
    ] {
        out.push(note(n, from, None, NbkByYou::Nothing, kind, "", block(231_400 - n)));
    }
    out
}

fn add_bitcoin_state(name: &str) -> NbkAddBitcoinView {
    match name {
        "used" => add_bitcoin("Diary", NbkAddress::FreshAfterUsed, A3),
        "used-anyway" => add_bitcoin("Diary", NbkAddress::UsedAnyway, A1),
        "shown-again" => add_bitcoin("Diary", NbkAddress::ShownAgain, A5),
        "incoming" => NbkAddBitcoinView { incoming: vec![incoming(90, 20_000), incoming(91, 1)], ..add_bitcoin("Diary", NbkAddress::New, A3) },
        "none" => NbkAddBitcoinView { incoming: vec![incoming(90, 20_000)], ..add_bitcoin("Diary", NbkAddress::NotYet { why: NbkNoAddress::TooManyUnpaid }, "") },
        "locked" => add_bitcoin("Diary", NbkAddress::NotYet { why: NbkNoAddress::Locked }, ""),
        "long" => NbkAddBitcoinView { incoming: vec![incoming(92, ALL_SATS)], ..add_bitcoin(LONG_NAME, NbkAddress::FreshAfterUsed, A3) },
        _ => unreachable!("{name} is in STATES"),
    }
}

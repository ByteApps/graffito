//! From what the engine says of a new notebook to what its screens show (`view/nbk.rs`). No key
//! here; the opened text of a private note is only in [`Facts::page`].
//!
//! No rest arm below: a new variant in the engine stops this from compiling.

use app_core::bitcoin;
use app_core::derive::btc_network;
use app_core::notebook_account::{Notebook, CHANGE};
use app_core::notebook_scan::NotebookScan;
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use app_core::notes_core::note_format::parse::{ParsedTx, Txid};

use crate::copy::notebooks as text;
use crate::view::*;

/// A notebook as it is shown, and as it is shown while Graffito is locked.
#[derive(Clone, Default)]
pub(in crate::app) struct Facts {
    pub row: NbkRow,
    pub page: NbkView,
    pub archived: bool,
    pub locked: NbkView,
}

/// An id as nodes write it.
pub(in crate::app) fn id_text(id: &[u8; 32]) -> String {
    hex::encode(id.iter().rev().copied().collect::<Vec<_>>())
}

fn no_answer(why: engine::NoAnswer) -> NbkWhy {
    match why {
        engine::NoAnswer::NotInScan => NbkWhy::SentNotFound,
        engine::NoAnswer::TwoSpends => NbkWhy::TwoSpends,
        engine::NoAnswer::NotSigned => NbkWhy::SignatureWrong,
        engine::NoAnswer::PlaceNotKnown => NbkWhy::OrderNotKnown,
        engine::NoAnswer::ScanIncomplete => NbkWhy::ScanIncomplete,
    }
}

pub(in crate::app) fn store_refused(why: &store::StoreError) -> NbkWhy {
    match why {
        store::StoreError::Disk(_) => NbkWhy::DiskRefused,
        // Shut: at a lock, when nobody hears it any more.
        store::StoreError::Busy | store::StoreError::Shut => NbkWhy::FilesBusy,
        store::StoreError::Backup(_) => NbkWhy::BackupNotOff,
        store::StoreError::Changed => NbkWhy::FileChanged,
        store::StoreError::Waits => NbkWhy::EarlierNotSure,
        store::StoreError::TellFirst => NbkWhy::LostNotTold,
        store::StoreError::NotShown(_) => NbkWhy::ServerProofWrong,
        store::StoreError::Refused(_) => NbkWhy::ProgramError,
        store::StoreError::Addresses(_) => NbkWhy::AddressesWrong,
    }
}

fn goes_on(so: &engine::GoesOn) -> Option<(NbkWhy, NbkStops)> {
    match so {
        engine::GoesOn::At(_) | engine::GoesOn::NewChain(engine::WhyNew::First) => None,
        engine::GoesOn::NewChain(engine::WhyNew::Ended) => Some((NbkWhy::ChainEnded, NbkStops::Nothing)),
        engine::GoesOn::NewChain(engine::WhyNew::Broken) => Some((NbkWhy::ChainBroken, NbkStops::UntilSeen)),
        engine::GoesOn::NewChain(engine::WhyNew::PassedOn) => Some((NbkWhy::ChainPassedOn, NbkStops::UntilSeen)),
        engine::GoesOn::NoAnswer(why) => Some((no_answer(*why), NbkStops::Everything)),
    }
}

fn cards(list: &engine::CardList) -> Option<(NbkWhy, NbkStops)> {
    let why = match list {
        engine::CardList::Known => return None,
        engine::CardList::MadeAgain => return Some((NbkWhy::CardsMadeAgain, NbkStops::Nothing)),
        engine::CardList::NotKnown(why) => match why {
            engine::CardsNotKnown::NoAnswer(why) => no_answer(*why),
            engine::CardsNotKnown::CannotName => NbkWhy::CardNameNeeded,
            engine::CardsNotKnown::LacksOne => NbkWhy::CardMissing,
            engine::CardsNotKnown::Store(why @ (store::StoreError::Waits | store::StoreError::TellFirst)) => {
                return Some((store_refused(why), NbkStops::Everything))
            }
            engine::CardsNotKnown::Store(why) => store_refused(why),
        },
    };
    Some((why, NbkStops::PrivateNotes))
}

/// The contacts have no names yet: `person` gives none, and no contact is handed to the engine.
fn from(sender: &engine::Sender) -> NbkFrom {
    let person = |contact| NbkPerson { contact, name: String::new() };
    match sender {
        engine::Sender::Myself => NbkFrom::Myself,
        engine::Sender::Contact { contact, by } => NbkFrom::Contact {
            person: person(*contact),
            proof: match by {
                engine::By::Tag => NbkProof::SenderProof,
                engine::By::Chain { names_another_card: false } => NbkProof::Chain,
                engine::By::Chain { names_another_card: true } => NbkProof::ChainNamesAnotherCard,
            },
        },
        engine::Sender::NotebookOf(contact) => NbkFrom::NotebookOf { person: person(*contact) },
        engine::Sender::SaysItIsFrom(contact) => NbkFrom::SaysItIsFrom { person: person(*contact) },
        engine::Sender::Unknown => NbkFrom::Unknown,
        engine::Sender::NotOpen { notebook_of } => NbkFrom::NotOpen { notebook_of: notebook_of.map(person) },
    }
}

fn not_sure(why: engine::NotSure) -> NbkNotSure {
    match why {
        engine::NotSure::Waiting => NbkNotSure::Waiting,
        engine::NotSure::NotChecked => NbkNotSure::NotChecked,
        engine::NotSure::ServerContradictsItself => NbkNotSure::ServerContradictsItself,
        engine::NotSure::ChainBroken => NbkNotSure::ChainBroken,
        engine::NotSure::ChainEnded => NbkNotSure::ChainEnded,
        engine::NotSure::SeveralContacts => NbkNotSure::SeveralContacts,
        engine::NotSure::NotOnChain => NbkNotSure::NotOnChain,
    }
}

fn closed(why: engine::Closed) -> NbkClosed {
    match why {
        engine::Closed::Locked => NbkClosed::Locked,
        engine::Closed::PasswordNeeded => NbkClosed::PasswordNeeded,
        engine::Closed::NoPairKeyYet => NbkClosed::NoPairKeyYet,
        engine::Closed::Damaged => NbkClosed::Damaged,
        engine::Closed::NotForUs => NbkClosed::NotForUs,
        engine::Closed::NotYet => NbkClosed::NotYet,
    }
}

fn place(at: engine::Place) -> NbkPlace {
    match at {
        engine::Place::Waiting => NbkPlace::Waiting,
        engine::Place::InBlock { height, confirmations } => NbkPlace::InBlock { height, confirmations },
        engine::Place::Final { height } => NbkPlace::Final { height },
    }
}

fn sent(as_: store::SentAs) -> NbkSent {
    match as_ {
        store::SentAs::Public => NbkSent::Public,
        store::SentAs::ToContacts { password } => NbkSent::ToContacts { password },
        store::SentAs::Myself { password } => NbkSent::Myself { password },
        store::SentAs::Card => NbkSent::Card,
        store::SentAs::CardHash => NbkSent::CardHash,
        store::SentAs::Payment => NbkSent::Payment,
        store::SentAs::End => NbkSent::End,
    }
}

fn why_lost(why: store::WhyLost) -> NbkWhyLost {
    match why {
        store::WhyLost::CoinSpent { confirmations } => NbkWhyLost::CoinSpent { confirmations },
        store::WhyLost::CoinNeverMade { confirmations } => NbkWhyLost::CoinNeverMade { confirmations },
        store::WhyLost::BuiltOnLost => NbkWhyLost::BuiltOnLost,
        store::WhyLost::GivenUp => NbkWhyLost::GivenUp,
    }
}

/// Whom an own transaction pays: each output but the data and what comes back to the owner.
/// `change`: the index of its change, which may be newer than the last scan (`scanned`).
pub(in crate::app) fn paid(
    tx: &ParsedTx,
    change: Option<u32>,
    notebook: &Notebook,
    scanned: impl Fn(&[u8]) -> bool,
) -> Vec<NbkPaid> {
    let change = change.and_then(|index| notebook.address(CHANGE, index).ok());
    let is_own = |script: &bitcoin::Script| {
        scanned(script.as_bytes()) || change.as_ref().is_some_and(|own| own.spk.as_slice() == script.as_bytes())
    };
    let outputs = tx.outputs().iter().map(|o| (bitcoin::Script::from_bytes(&o.script_pubkey), o.value));
    outputs
        .filter(|(script, _)| !script.is_op_return() && !is_own(script))
        .map(|(script, sats)| {
            let address = bitcoin::Address::from_script(script, btc_network(notebook.network())).map(|a| a.to_string());
            let address = address.unwrap_or_default();
            NbkPaid { line: text::paid_line(None, &address, sats), person: None, address, sats }
        })
        .collect()
}

/// `opened`: the text of a private note, if it is open.
fn note(row: &engine::NoteRow, opened: Option<&str>) -> NbkNote {
    let (kind, why, said) = match &row.what {
        engine::What::Public { text, .. } => (NbkKind::Public, None, text.as_str()),
        engine::What::Private { password, closed: why } => {
            // Without the text it is not open, whatever else is said.
            let why = why.map(closed).or(opened.is_none().then_some(NbkClosed::NotYet));
            (NbkKind::Private { password: *password }, why, opened.unwrap_or_default())
        }
        engine::What::Card => (NbkKind::Card, None, ""),
        engine::What::End => (NbkKind::End, None, ""),
        engine::What::CannotRead => (NbkKind::CannotRead, None, ""),
    };
    // A mark counts only for the contact whose card is saved with it: without that it would follow
    // the name. No contact is known here yet, so it is of nobody.
    let by_you = NbkByYou::Nothing;
    let place = place(row.place);
    NbkNote {
        id: id_text(&row.txid),
        unread: row.sender != engine::Sender::Myself && !row.marks.read,
        kind,
        kind_line: text::kind_line(kind).into(),
        closed: why,
        text: text::note_text(kind, why, said),
        place,
        place_line: text::place_line(place),
        ..NbkNote::sent_by(from(&row.sender), row.not_sure.map(not_sure), by_you)
    }
}

/// Bitcoin that no transaction spends, waiting payments to the notebook with it.
pub(in crate::app) fn sats_of(scan: &NotebookScan) -> u64 {
    scan.coins.iter().filter(|c| c.spent_by.is_none()).map(|c| c.coin.sats).sum()
}

pub(in crate::app) fn set_status(page: &mut NbkView, status: NbkStatus) {
    page.status = status;
    page.notice = text::status_notice(status);
    page.empty = if page.notes.is_empty() { text::empty(status, page.sats) } else { NbkNotice::default() };
}

pub(in crate::app) fn set_row_status(row: &mut NbkRow, status: NbkStatus) {
    row.status = status;
    row.status_line = text::status_line(status).into();
}

impl Facts {
    /// `notes` as the engine lists them, the latest last. `None`: nothing was ever searched.
    fn new(index: &store::IndexRow, known: Option<(&NotebookScan, Vec<NbkNote>)>, status: NbkStatus) -> Self {
        let sats = known.as_ref().map(|(scan, _)| sats_of(scan));
        let mut page = NbkView {
            number: index.number,
            name: index.name.clone(),
            sats,
            bitcoin_line: text::bitcoin_line(sats),
            ..Default::default()
        };
        let mut locked = page.clone();
        let mut row = NbkRow { number: index.number, name: index.name.clone(), sats, ..Default::default() };
        if let Some((scan, mut notes)) = known {
            notes.reverse();
            let mut closed: Vec<_> = engine::while_locked(scan).iter().map(|row| note(row, None)).collect();
            closed.retain(|n| notes.iter().any(|shown| shown.id == n.id)); // not the hidden ones
            closed.reverse();
            (row.newest, row.snippet) = match notes.first() {
                None => (NbkNewest::NoNotes, text::snippet(NbkNewest::NoNotes, "")),
                Some(n) if n.kind == NbkKind::Public => (NbkNewest::Public, text::snippet(NbkNewest::Public, &n.text)),
                Some(_) => (NbkNewest::Private, text::snippet(NbkNewest::Private, "")),
            };
            row.notes = Some(u32::try_from(notes.len()).unwrap_or(u32::MAX));
            page.set_notes(notes);
            locked.set_notes(closed);
        }
        row.line = text::row_line(row.sats, row.notes);
        set_row_status(&mut row, status);
        set_status(&mut page, status);
        set_status(&mut locked, NbkStatus::NotReadable { why: NbkNotReadable::Locked });
        Facts { row, page, locked, archived: index.archived }
    }

    /// From the disk alone, before a server was asked: private notes are not tried yet.
    pub fn from_disk(index: &store::IndexRow, scan: Option<&NotebookScan>, status: NbkStatus) -> Self {
        let rows = |scan: &NotebookScan| {
            let not_yet = |row: &engine::NoteRow| {
                let mut n = note(row, None);
                if n.closed.is_some() {
                    (n.closed, n.text) = (Some(NbkClosed::NotYet), text::note_text(n.kind, Some(NbkClosed::NotYet), ""));
                }
                n.unread = false; // the marks are not read here
                n
            };
            engine::while_locked(scan).iter().map(not_yet).collect()
        };
        Facts::new(index, scan.map(|scan| (scan, rows(scan))), status)
    }

    /// After a refresh. `refused`: a file that could not be written.
    pub fn from_state(
        index: &store::IndexRow,
        scan: &NotebookScan,
        notebook: &Notebook,
        state: &engine::NotebookState,
        session: &engine::Session,
        book: &store::Book,
        refused: Option<&store::StoreError>,
    ) -> Self {
        let shown = state.notes.iter().filter(|row| !row.marks.hidden);
        let notes: Vec<_> = shown.map(|row| note(row, session.text(&row.txid))).collect();
        let mut waits_for: Vec<_> = [goes_on(&state.goes_on), cards(&state.cards)].into_iter().flatten().collect();
        waits_for.extend(refused.map(|why| (store_refused(why), NbkStops::Everything)));
        let not_sure: Vec<Txid> = book.not_sure().map(store::Entry::txid).collect();
        let whom = |e: &store::Entry| paid(e.transaction(), e.change_index(), notebook, |script| scan.is_own(script));
        let lost: Vec<_> = book.lost().iter().map(|l| {
            let (what, why) = (sent(l.entry.meant()), why_lost(l.why));
            let what_line = text::sent_line(what).into();
            let paid = whom(&l.entry);
            NbkLost { id: id_text(&l.entry.txid()), what, what_line, paid, why, text: text::lost_text(why) }
        }).collect();
        let waiting = |entry: &store::Entry| {
            let what = sent(entry.meant());
            let sent = !not_sure.contains(&entry.txid());
            let give_up = NbkGiveUp::NotOffered;
            let text = text::waiting_text(sent, give_up).into();
            // "Speed up" is not offered before it does something.
            let offer = if sent { NbkOffer::Nothing } else { NbkOffer::SendAgain };
            let (what_line, paid) = (text::sent_line(what).into(), whom(entry));
            NbkWaiting { id: id_text(&entry.txid()), what, what_line, paid, sent, text, give_up, offer }
        };
        let gone = |card: &store::GoneCard| NbkCard { key: hex::encode(card.card), number: Some(card.number), name: card.name.clone() };
        let gone_cards: Vec<_> = book.gone_cards().map(gone).collect();
        let pressing = waits_for.iter().any(|(_, stops)| *stops != NbkStops::Nothing);
        let status = match refused {
            Some(_) => NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused },
            None if pressing || !lost.is_empty() || !gone_cards.is_empty() => NbkStatus::NeedsOwner,
            None => NbkStatus::UpToDate,
        };
        let mut facts = Facts::new(index, Some((scan, notes)), status);
        facts.row.unread = Some(facts.page.notes.iter().filter(|n| n.unread).count() as u32);
        let page = &mut facts.page;
        page.unfinished = state.unfinished;
        page.waits_for = waits_for.into_iter().map(|(why, stops)| text::waits_for(why, stops)).collect();
        page.waiting = book.journal().iter().rev().map(waiting).collect();
        page.gone_cards_text = if gone_cards.is_empty() { String::new() } else { text::GONE_CARDS.into() };
        (page.lost, page.gone_cards) = (lost, gone_cards);
        facts
    }

    /// It was found just now and is being restored.
    pub fn set_searching(&mut self, own_node: bool) {
        let status = NbkStatus::Searching { first: true, own_node };
        set_row_status(&mut self.row, status);
        set_status(&mut self.page, status);
    }

    /// Nothing of the notes, as long as Graffito is locked.
    pub fn lock(&mut self) {
        self.page = self.locked.clone();
        (self.row.newest, self.row.unread) = (NbkNewest::NotKnown, None);
        self.row.snippet.clear();
    }
}

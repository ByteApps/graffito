//! From what the engine says of a new notebook to what its screens show (`view/nbk.rs`). No key
//! here; the opened text of a private note is only in [`Facts::page`].
//!
//! No rest arm below: a new variant in the engine stops this from compiling.

use std::collections::{BTreeMap, BTreeSet};

use app_core::bitcoin;
use app_core::chain::NoIndex;
use app_core::derive::btc_network;
use app_core::notebook_account::{Notebook, CHANGE};
use app_core::notebook_scan::{NotebookScan, ScannedTx, Whose};
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use app_core::notes_core::note_format::card::CardHash;
use app_core::notes_core::note_format::card_record::{CardRecord, Present};
use app_core::notes_core::note_format::parse::{ParsedTx, Txid};
use app_core::notes_core::note_format::read::Note;
use app_core::notes_core::note_format::shape::Class;

use crate::copy::notebooks as text;
use crate::view::*;

/// A notebook as it is shown, and as it is shown while Graffito is locked.
#[derive(Clone, Default)]
pub(in crate::app) struct Facts {
    pub row: NbkRow,
    pub page: NbkView,
    pub archived: bool,
    /// Its file could not be read when this was said. What the scan says of its bitcoin is not
    /// certain then, also when a later status says something else.
    pub not_read: bool,
    /// A server answered for all of it since the unlock, nobody doubts the end of a search, and what
    /// it said was taken. A later failure or a lock ends it.
    pub is_whole: bool,
    /// [`Sendings::count`](super::nbk_work::Sendings::count) before the server was asked. Something that was sent
    /// since can be missing here.
    pub asked: u64,
    /// Of all notebooks, those whose last answer lacks a transaction of theirs that another one has. `None`: what is
    /// said here is no answer of a server, so it changes nothing of that.
    pub lacking: Option<BTreeSet<u32>>,
    /// Nobody saw a search of this notebook end: one of before ([`store::Book::unseen_end`]), or the last.
    pub end_not_seen: bool,
    pub locked: NbkView,
    /// Some of it is in a block. `None`: it was never searched.
    pub used: Option<bool>,
    pub incoming: Vec<NbkIncoming>,
    /// The setting, and whether the present own card promises the same. `None`: there is no card,
    /// or it is not known. With the name on that card.
    pub proof: NbkSenderProof,
    pub own_card: Option<(bool, String)>,
    /// By [`NbkNote::id`], what the owner says of the sender: whether the note named the contact then,
    /// and the card of the contact. Who has that card is looked up when the note is shown.
    pub marks: BTreeMap<String, (bool, CardHash)>,
    /// What was lost and the owner was told of. It is on no page any more, and it may still
    /// arrive: they are asked before each new note.
    pub told_lost: Vec<Txid>,
    /// Of all that was lost, told or not, what only moved bitcoin inside the notebook.
    pub lost_moves: BTreeSet<Txid>,
    /// The own transactions that the server has, each by its very id.
    pub there: BTreeSet<String>,
    /// The private notes that a refresh got to, open or not, also the hidden ones. `None`: there was no
    /// refresh since the unlock.
    pub tried: Option<BTreeSet<Txid>>,
}

/// What the book alone says, and no server.
#[derive(Clone, Default)]
pub(in crate::app) struct FromBook {
    waiting: Vec<NbkWaiting>,
    lost: Vec<NbkLost>,
    gone_cards: Vec<NbkCard>,
    missing: NbkMissing,
    proof: NbkSenderProof,
    own_card: Option<(bool, String)>,
    told_lost: Vec<Txid>,
    lost_moves: BTreeSet<Txid>,
    there: BTreeSet<String>,
}

/// What the server showed that it does not have, when it was asked last. Nothing else is given up or
/// let go: "not known" can mean that it cannot say.
#[derive(Default)]
pub(in crate::app) struct NotThere {
    /// Own transactions of the journal.
    pub sent: BTreeSet<Txid>,
    /// What was final once: only after a search of the whole notebook, on a server that the owner
    /// chose.
    pub settled: Option<store::Missing>,
    /// Own transactions of the journal, and what was final once, that would be here if the server
    /// could say that it does not have them.
    pub cannot_say: BTreeSet<Txid>,
    pub unsure: Option<store::Missing>,
    /// Nobody saw the owner's node end its own search of the chain, when the whole notebook was searched
    /// here last. If something is `unsure`, that is why.
    pub unseen_end: bool,
    /// Why it cannot. `None`: it is not known, and nothing is said of those two.
    pub no_index: Option<NoIndex>,
    /// What each step was that was in a block and that the scan lacks now, as the last scan with it
    /// says. Not on the disk: after a lock only the ids are left.
    pub what: BTreeMap<Txid, (NbkSent, Vec<NbkPaid>)>,
}

/// The private notes that a refresh got to.
pub(in crate::app) fn tried(notes: &[engine::NoteRow]) -> BTreeSet<Txid> {
    let tried = |row: &&engine::NoteRow| matches!(row.what, engine::What::Private { closed, .. } if closed != Some(engine::Closed::NotYet));
    notes.iter().filter(tried).map(|row| row.txid).collect()
}

impl NotThere {
    /// Of one that nobody says to have. With it go its other versions, so each of them counts.
    pub fn give_up(&self, book: &store::Book, id: Txid) -> NbkGiveUp {
        match book.versions_to_give_up(id) {
            None => NbkGiveUp::AfterRestart,
            Some(versions) if versions.is_subset(&self.sent) => NbkGiveUp::Offered,
            Some(_) => NbkGiveUp::NotOffered,
        }
    }

    /// Why these versions are not offered, if that is only because the server cannot say.
    pub fn no_give_up(&self, versions: &BTreeSet<Txid>) -> Option<NoIndex> {
        let only_that = !versions.is_subset(&self.sent) && versions.iter().all(|v| self.sent.contains(v) || self.cannot_say.contains(v));
        self.no_index.filter(|_| only_that)
    }

    /// Every own step that was in a block in the scan `before` and is not in the scan `now`.
    pub fn keep_what(&mut self, before: Option<&NotebookScan>, now: &NotebookScan, notebook: &Notebook) {
        self.what.retain(|id, _| !now.transactions.contains_key(id));
        let Some(before) = before else { return };
        let left = before.transactions.iter().filter(|(id, _)| !now.transactions.contains_key(*id));
        for (id, there) in left.filter(|(_, there)| there.whose == Whose::Own && there.height.is_some()) {
            if let Some(what) = meant(there, notebook) {
                self.what.insert(*id, (what, paid(&there.tx, None, notebook, |script| before.is_own(script))));
            }
        }
    }
}

/// An id as nodes write it.
pub(in crate::app) fn id_text(id: &[u8; 32]) -> String {
    hex::encode(id.iter().rev().copied().collect::<Vec<_>>())
}

pub(in crate::app) fn no_answer(why: engine::NoAnswer) -> NbkWhy {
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
        // Not agreed: the owner is asked with the next tap on "review".
        store::StoreError::TellFirst | store::StoreError::LostNotAgreed => NbkWhy::LostNotTold,
        store::StoreError::NotShown(_) => NbkWhy::ServerProofWrong,
        // The review page asks about a high fee, and has no button before the yes.
        store::StoreError::HighFeeNotAgreed | store::StoreError::Refused(_) => NbkWhy::ProgramError,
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

/// [`Facts::is_whole`] after a refresh. `refused`: what the server said was not taken. Each
/// [`engine::NoAnswer`] is a scan that does not fit to itself or to the journal, so its coins can be too few
/// or too many.
pub(in crate::app) fn is_whole(refused: Option<&store::StoreError>, goes_on: &engine::GoesOn, end_not_seen: bool) -> bool {
    use engine::{GoesOn, NoAnswer, WhyNew};
    let has_answer = match goes_on {
        GoesOn::At(_) | GoesOn::NewChain(WhyNew::First | WhyNew::Ended | WhyNew::Broken | WhyNew::PassedOn) => true,
        GoesOn::NoAnswer(
            NoAnswer::NotInScan | NoAnswer::TwoSpends | NoAnswer::NotSigned | NoAnswer::PlaceNotKnown | NoAnswer::ScanIncomplete,
        ) => false,
    };
    refused.is_none() && !end_not_seen && has_answer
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

/// Without the names: those are put in when the page is shown (`app/nbk_cards.rs`), since they can
/// change without a look at the notebook.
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

pub(in crate::app) fn closed(why: engine::Closed) -> NbkClosed {
    match why {
        engine::Closed::Locked => NbkClosed::Locked,
        engine::Closed::PasswordNeeded => NbkClosed::PasswordNeeded,
        engine::Closed::NoPairKeyYet => NbkClosed::NoPairKeyYet,
        engine::Closed::Damaged => NbkClosed::Damaged,
        engine::Closed::NotForUs => NbkClosed::NotForUs,
        engine::Closed::NotYet => NbkClosed::NotYet,
    }
}

pub(in crate::app) fn place(at: engine::Place) -> NbkPlace {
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

/// What a step of the chain was. `None`: this version cannot read it.
fn meant(step: &ScannedTx, notebook: &Notebook) -> Option<NbkSent> {
    let (Class::Step { note, .. } | Class::End { note }) = &step.class else { return None };
    match note {
        Note::Public { .. } => Some(NbkSent::Public),
        Note::SelfNote { password, .. } => Some(NbkSent::Myself { password: *password }),
        Note::ContactNote { password, .. } | Note::PairNote { password, .. } => Some(NbkSent::ToContacts { password: *password }),
        Note::UncheckedCard(_) => CardRecord::of(&step.tx, notebook.network()).map(|_| NbkSent::Card),
        Note::CardHash(_) => Some(NbkSent::CardHash),
        Note::Payment => Some(NbkSent::Payment),
        Note::End => Some(NbkSent::End),
        Note::NotANote | Note::CannotRead(_) => None,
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
fn note(row: &engine::NoteRow, scan: &NotebookScan, opened: Option<&str>) -> NbkNote {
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
    // The mark of the owner comes with the names: see [`Facts::marks`].
    let by_you = NbkByYou::Nothing;
    let place = place(row.place);
    NbkNote {
        id: id_text(&row.txid),
        unread: row.sender != engine::Sender::Myself && !row.marks.read,
        kind,
        kind_line: text::kind_line(kind).into(),
        closed: why,
        text: text::note_text(kind, why, said),
        block_time: scan.transactions.get(&row.txid).filter(|tx| tx.height.is_some()).and_then(|tx| tx.time),
        place,
        place_line: text::place_line(place),
        ..NbkNote::closed_from(from(&row.sender), row.not_sure.map(not_sure), by_you, why)
    }
}

/// All that is said of its sender, in a note that is there: the seven fields of [`NbkNote::sent_by`].
pub(in crate::app) fn set_sender(note: &mut NbkNote, from: NbkFrom, not_sure: Option<NbkNotSure>, by_you: NbkByYou) {
    let NbkNote { from, not_sure, by_you, proven, from_line, from_detail, row_detail, .. } = NbkNote::closed_from(from, not_sure, by_you, note.closed);
    (note.from, note.not_sure, note.by_you, note.proven) = (from, not_sure, by_you, proven);
    (note.from_line, note.from_detail, note.row_detail) = (from_line, from_detail, row_detail);
}

/// A mark that was saved without a card is of nobody: it would follow the name.
fn mark(marks: &store::Marks) -> Option<(bool, CardHash)> {
    marks.sender.map(|card| (marks.verified_by_you, card))
}

/// Bitcoin that no transaction spends, waiting payments to the notebook with it.
pub(in crate::app) fn sats_of(scan: &NotebookScan) -> u64 {
    scan.coins.iter().filter(|c| c.spent_by.is_none()).map(|c| c.coin.sats).sum()
}

/// A payment that waits costs its sender nothing, so it does not make the search go on.
pub(in crate::app) fn is_in_a_block(scan: &NotebookScan) -> bool {
    scan.transactions.values().any(|tx| tx.height.is_some())
}

/// Payments of others to the notebook that are in no block.
fn incoming(scan: &NotebookScan) -> Vec<NbkIncoming> {
    let waits = scan.transactions.iter().filter(|(_, tx)| tx.height.is_none() && tx.whose != Whose::Own);
    let paid = waits.map(|(id, tx)| {
        let own = tx.tx.outputs().iter().filter(|output| scan.is_own(&output.script_pubkey));
        let sats = own.map(|output| output.value).sum();
        NbkIncoming { id: id_text(id), sats, line: text::incoming_line(sats) }
    });
    paid.filter(|paid| paid.sats > 0).collect()
}

pub(in crate::app) fn set_status(page: &mut NbkView, status: NbkStatus) {
    page.status = status;
    page.notice = text::status_notice(status);
    let lacks = page.waits_for.iter().any(|waits| waits.why == NbkWhy::ScanIncomplete);
    page.empty = if page.notes.is_empty() { text::empty(status, page.sats, lacks) } else { NbkNotice::default() };
}

/// Whether its file could not be read, or not be written. A notebook that is locked was read before.
pub(in crate::app) fn not_read(status: NbkStatus) -> bool {
    matches!(status, NbkStatus::NotReadable { why } if !matches!(why, NbkNotReadable::Locked | NbkNotReadable::Opening))
}

pub(in crate::app) fn set_row_status(row: &mut NbkRow, status: NbkStatus) {
    row.status = status;
    row.status_line = text::status_line(status).into();
}

/// The setting of the sender proof, and what the present own card promises.
pub(in crate::app) fn proof_of(book: &store::Book) -> (NbkSenderProof, Option<(bool, String)>) {
    let proof = match book.proof() {
        store::Proof::On => NbkSenderProof::On,
        store::Proof::Off => NbkSenderProof::Off,
        store::Proof::OnAskOnce => NbkSenderProof::OnAskOnce,
    };
    let card = match book.cards().present() {
        Present::Card(card) => Some((card.card().card().has_promise(), card.card().card().name().into())),
        Present::NoCard(_) | Present::NotKnown => None,
    };
    (proof, card)
}

pub(in crate::app) fn told_lost(book: &store::Book) -> Vec<Txid> {
    book.lost().iter().filter(|lost| lost.is_told()).map(|lost| lost.entry.txid()).collect()
}

impl FromBook {
    /// `scan` is only for telling the own addresses.
    pub fn new(
        book: &store::Book,
        scan: Option<&NotebookScan>,
        notebook: &Notebook,
        not_there: &NotThere,
    ) -> Self {
        // Also a higher fee that did not get to the server, which has the version before it.
        let not_arrived = |id: &Txid| scan.is_some_and(|scan| book.older_one_waits(id, scan));
        let not_sure: Vec<Txid> = book.not_sure().map(store::Entry::txid).collect();
        let is_own = |script: &[u8]| scan.is_some_and(|scan| scan.is_own(script));
        // Only the newest one, a note, and in no block that the scan has seen.
        let is_note = |of| matches!(of, store::SentAs::Public | store::SentAs::ToContacts { .. } | store::SentAs::Myself { .. });
        let waits = |id: &Txid| scan.is_some_and(|scan| scan.transactions.get(id).is_some_and(|tx| tx.height.is_none()));
        let newest = book.journal().last().filter(|entry| is_note(entry.meant()) && waits(&entry.txid()));
        let faster = newest.map(store::Entry::txid);
        let whom = |e: &store::Entry| paid(e.transaction(), e.change_index(), notebook, is_own);
        let only_moves = |e: &&store::Entry| e.meant() == store::SentAs::Payment && whom(e).is_empty();
        let lost = |l: &store::Lost| {
            let (what, why) = (sent(l.entry.meant()), why_lost(l.why));
            let what_line = text::sent_line(what).into();
            let paid = whom(&l.entry);
            NbkLost { id: id_text(&l.entry.txid()), what, what_line, paid, why, text: text::lost_text(why) }
        };
        let waiting = |entry: &store::Entry| {
            let (id, what) = (entry.txid(), sent(entry.meant()));
            let sent = !not_sure.contains(&id) && !not_arrived(&id);
            let give_up = match sent {
                true => NbkGiveUp::NotOffered,
                // The server has another version of it, so it is not given up.
                false if not_arrived(&id) => NbkGiveUp::NotOffered,
                false => not_there.give_up(book, id),
            };
            let versions = book.versions_to_give_up(id).filter(|_| !sent && !not_arrived(&id));
            let why_not = versions.and_then(|versions| not_there.no_give_up(&versions));
            let text = why_not.map_or_else(|| text::waiting_text(sent, give_up).into(), |why| text::waiting_cannot_say(why == NoIndex::Unfinished));
            let offer = match () {
                () if !sent && entry.meant().can_go_again() => NbkOffer::SendAgain,
                () if !sent => NbkOffer::Nothing,
                () if faster == Some(id) => NbkOffer::Faster,
                () => NbkOffer::Nothing,
            };
            let (what_line, paid) = (text::sent_line(what).into(), whom(entry));
            let give_up_title = if give_up == NbkGiveUp::Offered { text::give_up_title(what).into() } else { String::new() };
            NbkWaiting { id: id_text(&id), what, what_line, paid, sent, text, give_up, offer, give_up_title }
        };
        let card = |hash, known: Option<(u8, &str)>| {
            NbkCard { key: hex::encode(hash), number: known.map(|k| k.0), name: known.map_or(String::new(), |k| k.1.into()) }
        };
        let step = |id: &Txid| {
            let known = not_there.what.get(id);
            let line = known.map_or_else(String::new, |(what, paid)| text::missing_line(*what, paid));
            NbkMissingStep { id: id_text(id), line, paid: known.map_or_else(Vec::new, |(_, paid)| paid.clone()) }
        };
        let can = not_there.settled.as_ref().map(|missing| (missing, true, text::MISSING.into()));
        let why_unsure = || match not_there.no_index {
            _ if not_there.unseen_end => Some(text::MISSING_UNSEEN_END.to_owned()),
            why => why.map(|why| text::missing_cannot_say(why == NoIndex::Unfinished)),
        };
        let cannot = || Some((not_there.unsure.as_ref()?, false, why_unsure()?));
        let missing = can.or_else(cannot).map_or_else(NbkMissing::default, |(missing, can_let_go, text)| NbkMissing {
            steps: missing.steps().iter().map(id_text).collect(),
            cards: missing.cards().iter().map(|m| card(m.card, m.known.as_ref().map(|(n, name)| (*n, name.as_str())))).collect(),
            text,
            title: if can_let_go { text::MISSING_TITLE } else { text::MISSING_UNSURE_TITLE }.into(),
            step_lines: missing.steps().iter().map(step).collect(),
            ask_title: if can_let_go { text::LET_GO_TITLE.into() } else { String::new() },
            ask_text: if can_let_go { text::LET_GO.into() } else { String::new() },
            can_let_go,
        });
        let (proof, own_card) = proof_of(book);
        let seen = scan.into_iter().flat_map(|scan| scan.transactions.iter());
        let seen = seen.filter(|(id, tx)| tx.whose == Whose::Own && !book.journal().iter().any(|e| e.txid() == **id));
        let known = book.journal().iter().map(store::Entry::txid).filter(|id| book.server_has(id));
        FromBook {
            there: seen.map(|(id, _)| *id).chain(known).map(|id| id_text(&id)).collect(),
            told_lost: told_lost(book),
            lost_moves: book.lost().iter().map(|l| &l.entry).filter(only_moves).map(store::Entry::txid).collect(),
            waiting: book.journal().iter().rev().map(waiting).collect(),
            lost: book.lost().iter().filter(|l| !l.is_told()).map(lost).collect(),
            gone_cards: book.gone_cards().map(|gone| card(gone.card, Some((gone.number, &gone.name)))).collect(),
            missing,
            proof,
            own_card,
        }
    }
}

impl Facts {
    /// `notes` as the engine lists them, the latest last. `None`: nothing was ever searched.
    fn new(index: &store::IndexRow, known: Option<(&NotebookScan, Vec<NbkNote>)>, status: NbkStatus) -> Self {
        let sats = known.as_ref().map(|(scan, _)| sats_of(scan));
        let used = known.as_ref().map(|(scan, _)| is_in_a_block(scan));
        let incoming = known.as_ref().map_or_else(Vec::new, |(scan, _)| incoming(scan));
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
            let mut closed: Vec<_> = engine::while_locked(scan).iter().map(|row| note(row, scan, None)).collect();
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
        Facts { row, page, locked, archived: index.archived, not_read: not_read(status), used, incoming, ..Default::default() }
    }

    /// From the disk alone, before a server was asked: private notes are not tried yet.
    /// `unseen_end`: [`store::Book::unseen_end`], maybe of another server than the one that is set now.
    pub fn from_disk(index: &store::IndexRow, scan: Option<&NotebookScan>, status: NbkStatus, unseen_end: bool) -> Self {
        let rows = |scan: &NotebookScan| {
            let not_yet = |row: &engine::NoteRow| {
                let mut n = note(row, scan, None);
                if n.closed.is_some() {
                    (n.closed, n.text) = (Some(NbkClosed::NotYet), text::note_text(n.kind, Some(NbkClosed::NotYet), ""));
                }
                n.unread = false; // the marks are not read here
                n
            };
            engine::while_locked(scan).iter().map(not_yet).collect()
        };
        let mut facts = Facts::new(index, scan.map(|scan| (scan, rows(scan))), status);
        facts.page.can_add_bitcoin = status == NbkStatus::NotAsked; // its book is good
        facts.end_not_seen = unseen_end;
        facts.page.waits_for.extend(unseen_end.then(|| text::search_end_not_seen(false)));
        set_status(&mut facts.page, status);
        facts
    }

    /// After a refresh. `refused`: a file that could not be written.
    pub fn from_state(
        index: &store::IndexRow,
        scan: &NotebookScan,
        notebook: &Notebook,
        state: &engine::NotebookState,
        session: &engine::Session,
        book: &store::Book,
        not_there: &NotThere,
        refused: Option<&store::StoreError>,
    ) -> Self {
        let shown = state.notes.iter().filter(|row| !row.marks.hidden);
        let notes: Vec<_> = shown.map(|row| note(row, scan, session.text(&row.txid))).collect();
        let mut waits_for: Vec<_> = [goes_on(&state.goes_on), cards(&state.cards)].into_iter().flatten().collect();
        waits_for.extend(refused.map(|why| (store_refused(why), NbkStops::Everything)));
        let from_book = FromBook::new(book, Some(scan), notebook, not_there);
        let pressing = waits_for.iter().any(|(_, stops)| *stops != NbkStops::Nothing);
        let status = match refused {
            // The server's proof was refused, not the disk.
            Some(store::StoreError::NotShown(_)) => NbkStatus::NeedsOwner,
            Some(_) => NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused },
            None if pressing || !from_book.lost.is_empty() || !from_book.gone_cards.is_empty() => NbkStatus::NeedsOwner,
            None => NbkStatus::UpToDate,
        };
        let mut facts = Facts::new(index, Some((scan, notes)), status);
        facts.end_not_seen = book.unseen_end() || not_there.unseen_end;
        facts.is_whole = is_whole(refused, &state.goes_on, facts.end_not_seen);
        facts.marks = state.notes.iter().filter_map(|row| Some((id_text(&row.txid), mark(&row.marks)?))).collect();
        facts.count_unread();
        let page = &mut facts.page;
        page.unfinished = state.unfinished;
        page.waits_for = waits_for.into_iter().map(|(why, stops)| text::waits_for(why, stops)).collect();
        page.waits_for.extend(book.unseen_end().then(|| text::search_end_not_seen(not_there.unseen_end)));
        set_status(page, status); // what is missing is known now
        page.can_add_bitcoin = true;
        facts.set_book(from_book);
        facts.tried = Some(tried(&state.notes));
        facts
    }

    fn count_unread(&mut self) {
        self.row.unread = Some(self.page.notes.iter().filter(|n| n.unread).count() as u32);
    }

    /// What the book has of one note now.
    pub fn set_marks(&mut self, id: &str, marks: &store::Marks) {
        if let Some(note) = self.page.notes.iter_mut().find(|note| note.id == id) {
            note.unread &= !marks.read;
        }
        match mark(marks) {
            Some(mark) => drop(self.marks.insert(id.into(), mark)),
            None => drop(self.marks.remove(id)),
        }
        if self.row.unread.is_some() {
            self.count_unread();
        }
    }

    /// A private note was tried with a password: its text, or why it is closed all the same. Who sent
    /// it only a refresh says, and until then that is not checked.
    pub fn set_text(&mut self, id: &str, what: Result<&str, NbkClosed>) {
        let mut notes = std::mem::take(&mut self.page.notes);
        if let Some(note) = notes.iter_mut().find(|note| note.id == id && matches!(note.kind, NbkKind::Private { .. })) {
            note.closed = what.err();
            note.text = text::note_text(note.kind, note.closed, what.unwrap_or_default());
            if let (Ok(_), NbkFrom::NotOpen { notebook_of }) = (&what, &note.from) {
                let from = notebook_of.clone().map_or(NbkFrom::Unknown, |person| NbkFrom::NotebookOf { person });
                set_sender(note, from, Some(NbkNotSure::NotChecked), NbkByYou::Nothing);
            } else if what.is_err() {
                // What is said of the sender depends on why it is closed: for some it is never checked.
                set_sender(note, note.from.clone(), note.not_sure, note.by_you.clone());
            }
        }
        self.page.set_notes(notes);
    }

    /// Whether another refresh gets further: some notes are left, and this one got to one that the
    /// refresh `before` did not get to. So it ends when all were tried, whatever is still left.
    pub fn gets_further(&self, before: Option<&Facts>) -> bool {
        let Some(now) = self.tried.as_ref().filter(|_| self.page.unfinished) else { return false };
        before.and_then(|before| before.tried.as_ref()).is_none_or(|before| !now.is_subset(before))
    }

    pub fn set_book(&mut self, from_book: FromBook) {
        let page = &mut self.page;
        let (title, text) = if from_book.gone_cards.is_empty() { ("", "") } else { (text::GONE_CARDS_TITLE, text::GONE_CARDS) };
        (page.gone_cards_title, page.gone_cards_text) = (title.into(), text.into());
        let FromBook { waiting, lost, gone_cards, missing, told_lost, lost_moves, there, proof, own_card } = from_book;
        (page.waiting, page.lost, page.gone_cards, page.missing) = (waiting, lost, gone_cards, missing);
        (self.told_lost, self.lost_moves, self.there) = (told_lost, lost_moves, there);
        (self.proof, self.own_card) = (proof, own_card);
    }

    pub fn name(&mut self, name: &str, archived: bool) {
        for shown in [&mut self.row.name, &mut self.page.name, &mut self.locked.name] {
            *shown = name.into();
        }
        self.archived = archived;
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
        self.is_whole = false;
        (self.row.newest, self.row.unread) = (NbkNewest::NotKnown, None);
        self.row.snippet.clear();
        self.own_card = None; // its name; the book says it again
        self.marks.clear();
        self.tried = None; // after the unlock nothing was tried yet
    }
}

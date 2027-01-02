//! What the workers do for writing in a new notebook: price what is typed, make and read the
//! signed bytes, and send them. The signed bytes ([`Made`]) stay here, in the notebook that
//! they are of: the shell thread has only the page that was read from them, and a number to send
//! them by. They go with the notebook at the lock.
//!
//! Only [`Open::send`] gives anything to a server, once for each tap, and the book is saved first.

use std::cell::RefCell;

use app_core::notebook_account::CHANGE;
use app_core::notebook_confirm::{Paid, What as Is};
use app_core::notebook_scan::Whose;
use app_core::notebook_send::{self as engine, Before, NewNote, Refusal, To, Writer};
use app_core::notes_core::bundle::FeeRates;
use app_core::notes_core::note_format::build::FeeRate;
use app_core::notes_core::note_format::card::{Card, CardHash};
use app_core::notes_core::note_format::card_record::Present;
use app_core::notes_core::note_format::coins::Place;
use app_core::notes_core::note_format::parse::ParsedTx;
use app_core::notebook_store::{Agreed, Entry};
use app_core::notes_core::note_format::shape::Class;
use app_core::notes_core::note_format::read::Note;
use app_core::notes_core::note_format::text::clean_text;
use app_core::notes_core::pq::PwCost;
use zeroize::Zeroizing;

use super::acts::good_book;
use super::own::Made;
use super::super::nbk_facts::{no_answer, store_refused, told_lost, FromBook};
use super::super::nbk_review::{page, refused, Beside};
use super::*;
use crate::secret::Secret;
use crate::view::{NbkFeeSpeed, NbkProblem, NbkReaders, NbkRefused, NbkReviewOf, NbkReviewView, NbkSending, NbkWhy};

/// What is typed, for one worker. No `Debug`.
#[derive(Clone)]
pub(in crate::app) struct Draft {
    pub text: Secret,
    pub readers: NbkReaders,
    pub to: Vec<Whom>,
    pub password: Option<(Secret, PwCost)>,
    pub introduce: bool,
}

#[derive(Clone)]
pub(in crate::app) struct Whom {
    pub script: Vec<u8>,
    /// The card that a private note is sealed for, if there is one that may be used.
    pub card: Option<Card>,
    /// Whose card that is, and which.
    pub of: Option<(u32, CardHash)>,
    pub sats: u64,
}

pub(in crate::app) enum Make {
    Note(Draft),
    /// The same coins again: it is not known whether it was sent.
    Again(Txid),
    /// The same note with a higher fee.
    Faster(Txid),
}

/// What the owner wants to look at. The number `turn` is of this one alone: nothing else is sent
/// by it.
pub(in crate::app) struct Wanted {
    pub turn: u64,
    pub number: u32,
    pub name: String,
    pub make: Make,
    /// `None`: that of the server for `speed`.
    pub rate: Option<FeeRate>,
    pub speed: NbkFeeSpeed,
    /// The lost ones that may still arrive, and beside which the owner wants to pay all the same.
    pub agreed: Vec<Txid>,
    pub knows_public: bool,
    /// Scripts of contacts, with the name.
    pub names: Vec<(Vec<u8>, String)>,
}

/// Signed, and not given out.
pub(super) struct Ready {
    pub(super) turn: u64,
    pub(super) made: Made,
    /// Whether the notes carried the sender proof when it was made.
    pub(super) proof: bool,
    /// The lost ones beside which the owner wants to pay: these are forgotten in the write that saves
    /// this one, and only there.
    pub(super) agreed: Vec<Txid>,
    /// The cards of contacts that a new note was made with. Without any: a step, and one that takes the
    /// place of another. That one can be out already, and says the same to the same cards.
    pub(super) cards: Vec<(u32, CardHash)>,
}

/// What a note would cost.
pub(in crate::app) struct Priced {
    pub fee: u64,
    /// What the own card adds, if there is one to bring.
    pub card: Option<Option<u64>>,
    /// By recipient: whether an own transaction paid the address already.
    pub used: Vec<bool>,
}

/// Sats for 1,000 vB: economy, usual, fast.
pub(in crate::app) type Rates = [u64; 3];

pub(super) fn rates(of: &FeeRates) -> Rates {
    // Without an estimate the least that is relayed.
    [of.economy, of.hour, of.fastest].map(|per_vb| ((per_vb * 1_000.0).ceil() as u64).max(1_000))
}

/// The text as the engine writes it. It is a copy of a private one, so it is wiped.
pub(in crate::app) fn cleaned(text: &str) -> Option<Zeroizing<String>> {
    clean_text(text).ok().map(Zeroizing::new)
}

/// Whether what came out of the signed bytes is what was typed. The engine has compared a public
/// text. `opened`: the text of a private one.
pub(in crate::app) fn is_meant(draft: &Draft, is_public: bool, brings_card: bool, opened: Option<&str>) -> bool {
    if is_public != (draft.readers == NbkReaders::Everyone) {
        return false;
    }
    let text = cleaned(draft.text.as_str());
    is_public
        || (text.is_some()
            && opened == text.as_ref().map(|text| text.as_str())
            && brings_card == (draft.introduce && draft.readers == NbkReaders::Contacts))
}

/// Bitcoin that the notebook would have if `without`, which wait, had not been made.
fn sats_without(scan: &NotebookScan, without: &[Txid]) -> u64 {
    let there = scan.coins.iter().filter(|found| {
        found.spent_by.is_none_or(|by| without.contains(&by)) && !without.contains(&split_outpoint(&found.coin.outpoint).0)
    });
    there.map(|found| found.coin.sats).sum()
}

impl Held {
    /// See [`Facts::told_lost`].
    pub(super) fn told_lost(&self) -> Vec<Txid> {
        if let HeldBook::Good(book) = &self.book { told_lost(book) } else { Vec::new() }
    }
}

/// What the notebook knows of others before it is taken out.
pub(super) struct Around {
    /// Scripts of this person in other notebooks.
    own: Vec<(Vec<u8>, Notebook, Place)>,
    /// Scripts that own transactions paid, without what is replaced.
    paid: Vec<Vec<u8>>,
    /// Something public was written before.
    public: bool,
    /// All versions of what is replaced.
    versions: Vec<Txid>,
}

impl Around {
    /// The scripts of [`Open::around`] that an own transaction paid.
    pub(super) fn paid_before(&self) -> &[Vec<u8>] {
        &self.paid
    }
}

/// A server of which only what was asked before is known, or one whose answers are kept.
struct Heard<'a> {
    of: Option<&'a dyn Transport>,
    said: RefCell<BTreeMap<String, String>>,
}

impl Transport for Heard<'_> {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        if let Some(said) = self.said.borrow().get(path) {
            return Ok(said.clone());
        }
        let text = self.of.ok_or_else(|| Error::Transport("not asked".into()))?.get_text(path)?;
        self.said.borrow_mut().insert(path.into(), text.clone());
        Ok(text)
    }
    fn post_text(&self, _: &str, _: String) -> Result<String, Error> {
        Err(Error::Transport("only read".into()))
    }
}

/// `None`: the job is over, and nobody hears it.
pub(super) fn why_not(why: &Trouble) -> Option<NbkRefused> {
    Some(match why {
        Trouble::Over => return None,
        Trouble::Unreachable | Trouble::Stopped | Trouble::NodeBusy(_) | Trouble::NodeCannot(_) => NbkRefused::ServerMissing,
        Trouble::NoAnswer => NbkRefused::NotebookWaits { why: no_answer(NoAnswer::ScanIncomplete) },
        Trouble::Newer => NbkRefused::NotebookWaits { why: NbkWhy::DiskRefused },
        Trouble::Store(StoreError::Changed) => NbkRefused::LookAgain,
        Trouble::Store(why) => NbkRefused::NotebookWaits { why: store_refused(why) },
    })
}

/// Hands the draft to the engine in its own form. A private one stays private: without a card, or
/// without any recipient, the engine refuses it.
fn as_note<R>(draft: &Draft, make: impl FnOnce(&NewNote<'_>) -> R) -> R {
    let text = draft.text.as_str();
    let password = draft.password.as_ref().map(|(password, cost)| (password.as_str(), *cost));
    match draft.readers {
        NbkReaders::Everyone => {
            let to: Vec<Paid> = draft.to.iter().map(|to| Paid { script: to.script.clone(), sats: to.sats }).collect();
            make(&NewNote::Public { text, to: &to })
        }
        NbkReaders::Contacts | NbkReaders::NotChosen => {
            let to: Vec<To<'_>> = draft.to.iter().map(|to| To { card: to.card.as_ref(), sats: to.sats }).collect();
            make(&NewNote::Private { text, to: &to, password, introduce: draft.introduce })
        }
        NbkReaders::Myself => make(&NewNote::Myself { text, password }),
    }
}

/// `work` with all that the engine writes with. An error if nothing was seen since the unlock.
pub(super) fn with_writer<T: Transport, R>(
    net: &ChainClient<T>,
    material: &KeyMaterial,
    held: &mut Held,
    around: &Around,
    names: &[(Vec<u8>, String)],
    work: impl FnOnce(&Writer<'_, T>, &mut Book) -> R,
) -> Result<R, Trouble> {
    with_writer_and_cards(net, material, held, around, names, |writer, _, book| work(writer, book))
}

pub(super) fn with_writer_and_cards<T: Transport, R>(
    net: &ChainClient<T>,
    material: &KeyMaterial,
    held: &mut Held,
    around: &Around,
    names: &[(Vec<u8>, String)],
    work: impl FnOnce(&Writer<'_, T>, &OwnCards, &mut Book) -> R,
) -> Result<R, Trouble> {
    good_book(held)?;
    let Held { keys, own: cards, session, book: HeldBook::Good(book), scan: Some(scan), state: Some(state), .. } = held else {
        return Err(Trouble::NoAnswer);
    };
    let own = |script: &[u8]| {
        let here = scan.place_of(script).map(|at| (keys.notebook(), at));
        here.or_else(|| around.own.iter().find(|(own, ..)| own == script).map(|(_, notebook, at)| (notebook, *at)))
    };
    let contact = |script: &[u8]| names.iter().find(|(of, _)| of == script).map(|(_, name)| name.clone());
    let writer = Writer { net, material, keys, session, state, scan, own: &own, contact: &contact };
    Ok(work(&writer, cards, book))
}

impl Open {
    /// For the [`Job::Review`] that comes next.
    pub fn says_wanted(&self, wanted: Wanted) {
        self.says().wanted = Some(wanted);
    }

    fn next_wanted(&self) -> Option<Wanted> {
        self.says().wanted.take()
    }

    pub fn says_price(&self, version: u64, priced: Option<Result<Priced, NbkRefused>>) {
        self.say(News::Priced(version, priced));
    }

    pub fn says_before(&self, turn: u64, before: Option<Result<Before, NbkRefused>>) {
        self.say(News::Before(turn, before));
    }

    pub fn not_sent(&self, id: &str, why: NbkRefused) {
        self.say(News::NotSent(id.into(), why));
    }

    pub fn has_wanted(&self) -> bool {
        self.says().wanted.is_some()
    }

    /// `work` with the notebook out of the vault, as in [`Self::take`], because it asks a server or
    /// takes long: a lock does not wait for it. Only for a job on the lane of all scans.
    pub(super) fn outside<R>(&self, number: u32, work: impl FnOnce(&mut Held) -> Result<R, Trouble>) -> Result<R, Trouble> {
        let mut held = {
            let mut vault = self.vault()?;
            self.held(&mut vault, number)?;
            let held = vault.held.remove(&number).ok_or(Trouble::Over)?;
            vault.out.insert(number);
            held
        };
        let done = work(&mut held);
        if matches!(done, Err(Trouble::Store(StoreError::Changed))) {
            held.book = HeldBook::No(StoreError::Changed.into());
        }
        // Over: it is dropped here, with what was signed.
        let mut vault = self.vault()?;
        vault.held.insert(number, held);
        vault.out.remove(&number);
        self.back.notify_all();
        done
    }

    /// What all notebooks say of these scripts. `without`: a transaction that is replaced. None of
    /// its versions counts: they pay the same, and only one can be in a block.
    pub(super) fn around(&self, number: u32, scripts: &[Vec<u8>], without: Option<&Txid>) -> Result<Around, Trouble> {
        let vault = self.vault()?;
        let mut around = Around { own: Vec::new(), paid: Vec::new(), public: false, versions: Vec::new() };
        if let (Some(id), Some(HeldBook::Good(book))) = (without, vault.held.get(&number).map(|held| &held.book)) {
            around.versions = book.versions_of(id).into_iter().map(Entry::txid).collect();
        }
        let pays = |tx: &ParsedTx| {
            let outputs = tx.outputs().iter().map(|output| output.script_pubkey.clone());
            outputs.filter(|script| scripts.contains(script)).collect::<Vec<_>>()
        };
        for (n, held) in &vault.held {
            if let HeldBook::Good(book) = &held.book {
                let entries = book.journal().iter().filter(|entry| !around.versions.contains(&entry.txid()));
                around.paid.extend(entries.flat_map(|entry| pays(entry.transaction())));
            }
            let Some(scan) = &held.scan else { continue };
            if *n != number {
                let place = |script: &Vec<u8>| Some((script.clone(), held.keys.notebook().clone(), scan.place_of(script)?));
                around.own.extend(scripts.iter().filter_map(place));
            }
            for (id, tx) in scan.transactions.iter().filter(|(_, tx)| tx.whose == Whose::Own) {
                around.public |= matches!(&tx.class, Class::Step { note: Note::Public { .. }, .. });
                if !around.versions.contains(id) {
                    around.paid.extend(pays(&tx.tx));
                }
            }
        }
        Ok(around)
    }

    // --- what it would cost ---

    /// The page of writing is open: what is new, what a fee is now, and what an estimate asks of a
    /// server, so that no server is asked while somebody types.
    pub(super) fn get_ready_to_write(&self, server: &Server<'_>, number: u32) -> Result<(), Trouble> {
        self.look_and_say(server, number, false)?;
        let net = self.net(server);
        self.say(News::Rates(net.fee_rates().ok().map(|of| rates(&of))));
        let (material, around) = (self.material()?, self.around(number, &[], None)?);
        let done = self.outside(number, |held| {
            let heard = ChainClient::new(Heard { of: Some(&net.transport), said: RefCell::default() }, self.about.network);
            let note = NewNote::Myself { text: "a", password: None };
            let least = FeeRate::per_kvb(1_000).ok_or(Trouble::NoAnswer)?;
            // Also if this one cannot be written: what was heard is what the next one asks.
            with_writer(&heard, &material, held, &around, &[], |from, book| engine::cost(from, book, &note, least).is_ok())?;
            held.heard = heard.transport.said.into_inner();
            Ok(())
        });
        self.say(News::CanPrice);
        match done {
            Err(why @ Trouble::Over) => Err(why),
            _ => Ok(()), // the page says "not known yet"
        }
    }

    /// `None`: not known. No server is asked and nothing is signed.
    pub fn price(&self, number: u32, draft: &Draft, rate: FeeRate) -> Option<Result<Priced, NbkRefused>> {
        let scripts: Vec<_> = draft.to.iter().map(|to| to.script.clone()).collect();
        let (material, around) = (self.material().ok()?, self.around(number, &scripts, None).ok()?);
        let done = self.with_held(number, |held| {
            let said = RefCell::new(std::mem::take(&mut held.heard));
            let net = ChainClient::new(Heard { of: None, said }, self.about.network);
            let done = with_writer(&net, &material, held, &around, &[], |from, book| {
                let cost = |introduce| {
                    let draft = Draft { introduce, ..draft.clone() };
                    as_note(&draft, |note| engine::cost(from, book, note, rate)).map(|cost| cost.fee)
                };
                let fee = cost(draft.introduce)?;
                let has_card = matches!(book.cards().present(), Present::Card(_)) && draft.readers == NbkReaders::Contacts;
                let card = has_card.then(|| {
                    let (with, without) = (cost(true).ok()?, cost(false).ok()?);
                    with.checked_sub(without)
                });
                let used = scripts.iter().map(|script| around.paid.contains(script)).collect();
                Ok(Priced { fee, card, used })
            });
            held.heard = net.transport.said.into_inner();
            done
        });
        match done.ok()? {
            Ok(priced) => Some(Ok(priced)),
            Err(why) => Some(Err(refused(&why))).filter(|why| !matches!(why, Err(NbkRefused::ServerMissing))),
        }
    }

    /// What the waiting `id` cost, for the page "Speed up". `None`: not known.
    pub fn before(&self, number: u32, id: Txid) -> Option<Result<Before, NbkRefused>> {
        let (material, around) = (self.material().ok()?, self.around(number, &[], None).ok()?);
        let net = ChainClient::new(Heard { of: None, said: RefCell::default() }, self.about.network);
        let done = self.with_held(number, |held| {
            with_writer(&net, &material, held, &around, &[], |from, book| engine::paid_before(from, book, &id))
        });
        Some(done.ok()?.map_err(|why| refused(&why)))
    }

    // --- the signed bytes ---

    /// Makes what the owner asked for last, and says the page of it. Nothing leaves the device.
    pub(super) fn review(&self, server: &Server<'_>) {
        while let Some(wanted) = self.next_wanted() {
            let turn = wanted.turn;
            let made = match self.make(server, wanted) {
                Ok(made) => made,
                Err(why) => match why_not(&why) {
                    Some(why) => Err(why),
                    None => return,
                },
            };
            println!("cb: nbk review ok={}", made.is_ok());
            self.say(News::Reviewed(turn, made.map(Box::new)));
        }
    }

    pub(super) fn no_review(&self, why: &Trouble) {
        let wanted = self.says().wanted.take();
        if let (Some(wanted), Some(why)) = (wanted, why_not(why)) {
            self.say(News::Reviewed(wanted.turn, Err(why)));
        }
    }

    fn make(&self, server: &Server<'_>, wanted: Wanted) -> Result<Result<NbkReviewView, NbkRefused>, Trouble> {
        let number = wanted.number;
        self.was_told(number, &wanted.agreed)?;
        self.look_at(server, number, false)?;
        let net = self.net(server);
        let rate = match (wanted.rate, &wanted.make) {
            (Some(rate), _) => Some(rate),
            (None, make) => match net.fee_rates() {
                Ok(of) => {
                    let [economy, normal, fast] = rates(&of);
                    FeeRate::per_kvb(match wanted.speed {
                        NbkFeeSpeed::Economy => economy,
                        NbkFeeSpeed::Fast => fast,
                        NbkFeeSpeed::Normal | NbkFeeSpeed::Custom => normal, // the shell never asks for its own rate without it
                    })
                }
                // It takes the least one with which it can replace the first.
                Err(_) if matches!(make, Make::Again(_)) => FeeRate::per_kvb(1_000),
                Err(why) => return Err(self.failed(why)),
            },
        };
        let Some(rate) = rate else { return Ok(Err(NbkRefused::AmountsTooHigh)) };
        let (replaces, scripts) = match &wanted.make {
            Make::Note(draft) => (None, draft.to.iter().map(|to| to.script.clone()).collect()),
            Make::Again(id) | Make::Faster(id) => (Some(*id), self.scripts_of(number, id)?),
        };
        let (material, around) = (self.material()?, self.around(number, &scripts, replaces.as_ref())?);
        // What the note costs without the own card is asked after the note: with the same answers.
        let net = ChainClient::new(Heard { of: Some(&net.transport), said: RefCell::default() }, self.about.network);
        self.outside(number, |held| {
            drop_ready(held, None);
            // One that takes the place of another pays nobody anew.
            let is_new = matches!(wanted.make, Make::Note(_));
            if let Some(why) = not_agreed(good_book(held)?.1, &wanted.agreed, is_new) {
                return Ok(Err(why));
            }
            let made = with_writer(&net, &material, held, &around, &wanted.names, |from, book| match &wanted.make {
                Make::Note(draft) => as_note(draft, |note| engine::write(from, book, note, rate)).map(|made| (made, None)),
                Make::Again(id) => engine::send_again(from, book, id, rate).map(|made| (made, None)),
                Make::Faster(id) => {
                    let before = engine::paid_before(from, book, id)?;
                    engine::speed_up(from, book, id, rate).map(|made| (made, Some(before)))
                }
            })?;
            let (made, before) = match made {
                Ok(made) => made,
                Err(Refusal::Store(StoreError::Shut)) => return Err(Trouble::Over),
                Err(why) => return Ok(Err(refused(&why))),
            };
            let card_fee = match (&wanted.make, made.facts().fee()) {
                (Make::Note(draft), Some(fee)) if draft.introduce => {
                    let without = Draft { introduce: false, ..draft.clone() };
                    let cost = with_writer(&net, &material, held, &around, &[], |from, book| {
                        as_note(&without, |note| engine::cost(from, book, note, rate))
                    });
                    cost.ok().and_then(Result::ok).and_then(|cost| fee.checked_sub(cost.fee))
                }
                _ => None, // of the same bytes again it is not known
            };
            let (session, keys) = (&held.session, &held.keys);
            let scan = held.scan.as_ref().ok_or(Trouble::NoAnswer)?;
            let is_public = matches!(made.facts().what(), Is::Public { .. });
            let password = match &wanted.make {
                Make::Note(draft) => draft.password.as_ref().map(|(password, _)| password.as_str()),
                Make::Again(_) | Make::Faster(_) => None,
            };
            let inside = if is_public { None } else { made.inside(session, scan, keys, password) };
            let brings_card = inside.as_ref().is_some_and(|inside| inside.with_card);
            let opened = inside.map(|inside| Secret::from(inside.text));
            let meant = match &wanted.make {
                Make::Note(draft) => is_meant(draft, is_public, brings_card, opened.as_ref().map(Secret::as_str)),
                Make::Again(_) | Make::Faster(_) => true, // the same bytes of the text
            };
            let beside = Beside {
                number,
                name: wanted.name.clone(),
                of: match (&wanted.make, before) {
                    (Make::Again(id), _) => NbkReviewOf::SendAgain { id: id_text(id) },
                    (Make::Faster(id), Some(before)) => NbkReviewOf::HigherFee { id: id_text(id), old_fee: before.fee },
                    _ => NbkReviewOf::NewNote,
                },
                opened,
                has: sats_without(scan, &around.versions),
                highest: scan.transactions.values().filter_map(|tx| tx.height).max(),
                brings_card,
                card_fee,
                paid_before: around.paid.clone(),
                pays_again: !wanted.agreed.is_empty(),
                first_public: !wanted.knows_public && !around.public,
            };
            let page = page(&made, beside);
            let proof = matches!(&held.book, HeldBook::Good(book) if book.proof().is_on());
            let cards = match &wanted.make {
                Make::Note(draft) => draft.to.iter().filter_map(|to| to.of).collect(),
                Make::Again(_) | Make::Faster(_) => Vec::new(),
            };
            held.ready = Some(Ready { turn: wanted.turn, made: Made::Note(made), proof, agreed: wanted.agreed, cards });
            if !meant {
                drop_ready(held, None);
                return Ok(Err(NbkRefused::NotWhatWasMeant { problems: vec![NbkProblem::Text] }));
            }
            Ok(Ok(page))
        })
    }

    /// The owner said yes to paying beside these, so they have seen them.
    pub(super) fn was_told(&self, number: u32, agreed: &[Txid]) -> Result<(), Trouble> {
        self.outside(number, |held| {
            let (keys, book) = good_book(held)?;
            Ok(book.told(keys, agreed)?)
        })
    }

    /// The scripts of a transaction of the journal, without its text and its change.
    fn scripts_of(&self, number: u32, id: &Txid) -> Result<Vec<Vec<u8>>, Trouble> {
        self.with_held(number, |held| {
            good_book(held)?;
            let Held { keys, book: HeldBook::Good(book), .. } = held else { return Err(Trouble::NoAnswer) };
            let entry = book.journal().iter().find(|entry| entry.txid() == *id);
            let change = entry.and_then(|entry| entry.change_index()).and_then(|index| keys.notebook().address(CHANGE, index).ok());
            let outputs = entry.map(|entry| entry.transaction().outputs()).unwrap_or_default().iter();
            let others = outputs.map(|output| &output.script_pubkey).filter(|script| script.first() != Some(&0x6a));
            Ok(others.filter(|script| change.as_ref().is_none_or(|own| own.spk != **script)).cloned().collect())
        })
    }

    /// The owner left the review: its bytes are gone, and its change address is free again.
    pub fn drop_review(&self, number: u32, turn: u64) {
        let _ = self.with_held(number, |held| {
            drop_ready(held, Some(turn));
            Ok(())
        });
    }

    // --- sending ---

    /// The owner tapped "send" on the review with this number: saves that these bytes go out, gives
    /// them to the server once, and says what it answered. `id`: as the page shows it. `high_fee`: the
    /// transaction whose high fee the owner said yes to, or none. `sending` ends with the answer, or when
    /// nothing goes out.
    pub fn send(&self, server: &Server<'_>, number: u32, turn: u64, id: &str, high_fee: Option<Txid>, sending: Sending) {
        let saved = self.with_held_beside(number, |held, people| {
            // Another one stays: it is what the owner looks at now.
            let Some(ready) = held.ready.take_if(|ready| ready.turn == turn && ready.made.facts().txid() == id) else {
                return Ok(Err(NbkRefused::LookAgain));
            };
            let (keys, book) = good_book(held)?;
            // The shell looked too. What a job found since, it has not heard yet.
            let same_cards = ready.cards.iter().all(|(contact, card)| people.is_sealed_for(*contact, card));
            if book.proof().is_on() != ready.proof || !same_cards {
                let _ = ready.made.discard(book, keys);
                return Ok(Err(NbkRefused::LookAgain));
            }
            let agreed = Agreed { lost: &ready.agreed, high_fee };
            Ok(Ok(ready.made.send_agreed(book, keys, &agreed)?.into_bytes()))
        });
        let bytes = match saved {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(why)) => return self.say(News::NotSent(id.into(), why)),
            Err(why) => {
                println!("cb: nbk send not saved");
                if let Some(why) = why_not(&why) {
                    self.say(News::NotSent(id.into(), why));
                }
                return;
            }
        };
        after_the_save();
        // Locked since: nothing goes out any more. The book has it as not sure, and it can go again.
        if self.is_over() {
            return;
        }
        let answer = self.net(server).broadcast(&hex::encode(bytes));
        drop(sending); // before the look that follows
        if self.is_over() {
            return;
        }
        let state = match answer {
            Ok(said) if said.trim() == id => NbkSending::Taken,
            Err(Error::Http(_)) => NbkSending::ServerRefused,
            Ok(_) | Err(_) => NbkSending::NotSure,
        };
        println!("cb: nbk send {state:?}");
        self.say(News::Sent(id.into(), state));
        let _ = self.with_held(number, |held| {
            let Held { keys, book: HeldBook::Good(book), scan, not_there, .. } = held else { return Ok(()) };
            let now = Box::new(FromBook::new(book, scan.as_ref(), keys.notebook(), not_there));
            self.say(News::Did(Did::Book { number, now, whole: false })); // and then the shell looks once
            Ok(())
        });
    }
}

/// Why nothing is signed beside what was lost, after a look. What the page knew can be older than the
/// book: the look has told the page, so it asks next time. The book asks once more when it is sent.
/// `is_new`: it takes the place of nothing.
pub(super) fn not_agreed(book: &Book, agreed: &[Txid], is_new: bool) -> Option<NbkRefused> {
    let lost: Vec<Txid> = book.lost().iter().map(|lost| lost.entry.txid()).collect();
    if is_new && !lost.iter().all(|id| agreed.contains(id)) {
        return Some(NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold });
    }
    // One of them is there after all: that may be the payment that the owner wanted to make again.
    (!agreed.iter().all(|id| lost.contains(id))).then_some(NbkRefused::LookAgain)
}

/// A test stops a send here: [`AfterSave`].
#[cfg(not(test))]
fn after_the_save() {}

/// `turn`: only if it is that one.
pub(super) fn drop_ready(held: &mut Held, turn: Option<u64>) {
    if held.ready.as_ref().is_none_or(|ready| turn.is_some_and(|turn| turn != ready.turn)) {
        return;
    }
    if let (Some(ready), HeldBook::Good(book)) = (held.ready.take(), &mut held.book) {
        // If this fails, the next opening of the book frees the address.
        let _ = ready.made.discard(book, &held.keys);
    }
}

/// Stops a send whose book is saved, before anything is given to the server, until this is dropped.
#[cfg(test)]
pub(in crate::app) struct AfterSave(Arc<AtomicBool>);

#[cfg(test)]
static AFTER_SAVE: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

#[cfg(test)]
impl AfterSave {
    pub fn stop() -> Self {
        let there = Arc::new(AtomicBool::new(false));
        *AFTER_SAVE.lock().unwrap_or_else(PoisonError::into_inner) = Some(there.clone());
        AfterSave(there)
    }

    pub fn is_there(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
impl Drop for AfterSave {
    fn drop(&mut self) {
        *AFTER_SAVE.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
fn after_the_save() {
    let stop = || AFTER_SAVE.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while let Some(there) = stop().filter(|_| std::time::Instant::now() < end) {
        there.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

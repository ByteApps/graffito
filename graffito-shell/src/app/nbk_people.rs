//! The contacts on the workers' side: their file, what a refresh takes over for them, and a card
//! that came in. The shell thread gets [`People`], which has no card but the one in use.
//!
//! All that changes them goes through [`Open::change_people`]: cards, trust and name in one write,
//! and only then in memory. If the contacts are other ones by then, nothing is saved and the owner
//! looks again.
//!
//! A card is judged with one notebook, the one of the page or the first that there is. A card
//! that has a key or the address of ANOTHER own notebook is refused in the same way as one of this
//! one, also when a refresh finds it as the next one of a contact. That a chain is over, or that the
//! transaction of a card does not have it, is saved with the contact. What the disk refused of that
//! stays over a lock ([`Unsaved`]), and is gone when the app ends: then the next refresh has to find it
//! again. Gone at the lock: how else the chains stand, how far they were walked, and the card that the
//! owner is asked about.

use app_core::notebook_cards::{self as engine, card_is_there, Asks, CardWalks, For, Late, Looked, Over, Reader, Unfinished};
use app_core::notebook_state::{Contact, ContactChain};
use app_core::notebook_store::{clean_contact_name, Contacts, ContactsKey};
use app_core::notes_core::note_format::card::{short_code_words, Card, CardHash};
use app_core::notes_core::note_format::contact::PlacedCard;

use super::super::nbk_card_facts::{chain_over, contact_chain, not_accepted, not_taken, why_asked};
use super::*;
use crate::secret::Secret;
use crate::view::{NbkCheckWords, NbkContactChain, NbkNotAccepted, NbkNotTaken, NbkUnfinished, NbkWhyAsked};

/// Why nothing is sealed for a contact, as long as the disk does not take it: by the number of the
/// contact. No name, card or key. The shell keeps it over a lock.
pub(in crate::app) type Unsaved = Arc<Mutex<BTreeMap<u32, NbkContactChain>>>;

/// Of the vault, so it is dropped with it.
#[derive(Default)]
pub(super) struct Held {
    key: Option<ContactsKey>,
    slot: Option<Slot<Contacts>>,
    now: Contacts,
    /// Without a slot: why the file is not there. `FileSetAside`: it could not be read, and the
    /// contacts start anew; said until the next unlock.
    why: Option<NbkNotReadable>,
    /// By contact: why the last refresh did not take the next card, and how the chain stands. What
    /// [`stops_sealing`] is here too, for as long as the disk does not take it.
    refused: BTreeMap<u32, NbkNotTaken>,
    chains: BTreeMap<u32, NbkContactChain>,
    walks: BTreeMap<u32, CardWalks>,
    /// The card that the owner is asked about, with the number of that look.
    asks: Option<(u64, Box<Asks>)>,
}

/// One contact, for the shell thread. No `Debug`.
#[derive(Clone)]
pub(in crate::app) struct Known {
    pub number: u32,
    pub name: String,
    /// The one in use.
    pub card: Card,
    pub hash: CardHash,
    /// All that this contact ever had: a mark names one of them.
    pub cards: Vec<CardHash>,
    pub words: NbkCheckWords,
    pub compared: bool,
    pub stopped: bool,
    pub refused: Option<NbkNotTaken>,
    pub chain: NbkContactChain,
}

impl Known {
    /// Nothing is sealed for the card in use: the owner first takes a new one by hand and compares.
    pub fn asks_for_card(&self) -> bool {
        stops_sealing(self.chain)
    }
}

#[derive(Clone)]
pub(in crate::app) struct People {
    pub all: Vec<Known>,
    pub why: Option<NbkNotReadable>,
    /// Own cards that a restore found and the owner called theirs.
    pub mine: BTreeSet<CardHash>,
}

/// Not read yet.
impl Default for People {
    fn default() -> Self {
        People { all: Vec::new(), why: Some(NbkNotReadable::Opening), mine: BTreeSet::new() }
    }
}

/// A card that the owner gave, for the [`Job::Card`] that comes next.
pub(in crate::app) struct CardGiven {
    /// The notebook that looks. A note is one of it.
    pub number: u32,
    pub turn: u64,
    pub given: Given,
    pub whose: Option<u32>,
}

pub(in crate::app) enum Given {
    Text(Secret),
    /// Out of a file.
    Card(Box<PlacedCard>),
    /// The one behind this note of the notebook that looks.
    BehindNote(Txid),
}

/// What became of it.
pub(in crate::app) enum CardLook {
    YourOwn,
    AlreadyHeld { contact: u32, in_use: bool },
    OfContact(u32),
    /// Taken and saved.
    Takes(u32),
    Asks { card: CardHash, name: String, proof: bool, why: NbkWhyAsked, same_keys: bool, words: NbkCheckWords },
    NotAccepted(NbkNotAccepted),
    /// It is recorded, and in no block yet. `name`: as on the card, empty if it has none or could not be
    /// read again.
    Waits { name: String },
    /// The owner's own node cannot find a transaction that is not of an own notebook.
    NodeCannotSay(NoIndex),
    LookAgain,
    NotSaved(NbkNotReadable),
}

impl CardLook {
    /// The server did not answer, or could not: another one may.
    pub fn is_of_server(&self) -> bool {
        matches!(self, CardLook::NodeCannotSay(_) | CardLook::Waits { .. } | CardLook::NotAccepted(NbkNotAccepted::Unfinished { .. }))
    }
}

fn hash_of(contact: &Contact) -> Option<CardHash> {
    contact.cards.last().map(|held| held.card.card.hash(&held.card.origin))
}

fn not_readable(why: &Trouble) -> NbkNotReadable {
    match why {
        Trouble::Newer => NbkNotReadable::NewerApp,
        Trouble::Over => NbkNotReadable::Locked, // nobody hears it
        Trouble::Unreachable | Trouble::Stopped | Trouble::NodeBusy(_) | Trouble::NodeCannot(_) | Trouble::NoAnswer | Trouble::Store(_) => {
            NbkNotReadable::DiskRefused
        }
    }
}

/// No answer of a server mends a chain that is over: only a card that the owner accepts does. One that
/// has the card where it has to be mends [`ContactChain::NotRecorded`], and no answer does not.
pub(in crate::app) fn chain_now(before: Option<NbkContactChain>, found: ContactChain) -> NbkContactChain {
    let now = contact_chain(found);
    let stays = |before: &NbkContactChain| match before {
        NbkContactChain::NotRecorded => card_is_there(found).is_none(),
        before => over_of(*before).is_some() && over_of(now).is_none(),
    };
    before.filter(stays).unwrap_or(now)
}

fn stops_sealing(chain: NbkContactChain) -> bool {
    chain == NbkContactChain::NotRecorded || over_of(chain).is_some()
}

fn over_of(chain: NbkContactChain) -> Option<Over> {
    match chain {
        NbkContactChain::Broken => Some(Over::Broken),
        NbkContactChain::Ended => Some(Over::Ended),
        NbkContactChain::NotChecked
        | NbkContactChain::Checked
        | NbkContactChain::Waiting
        | NbkContactChain::NotRecorded
        | NbkContactChain::ServerContradictsItself => None,
    }
}

/// By contact: the card in use, and what stops the sealing for it and the disk did not take yet.
type Earlier = BTreeMap<u32, (CardHash, NbkContactChain)>;

/// Not to a contact with another card by now: the owner can have accepted one meanwhile.
pub(in crate::app) fn put_earlier(all: &mut [Contact], earlier: &Earlier) {
    for contact in all {
        let Some((_, chain)) = earlier.get(&contact.number).filter(|(card, _)| hash_of(contact) == Some(*card)) else { continue };
        match over_of(*chain) {
            Some(over) => contact.set_over(over),
            None => contact.set_not_recorded(),
        }
    }
}

fn lock(unsaved: &Unsaved) -> MutexGuard<'_, BTreeMap<u32, NbkContactChain>> {
    unsaved.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Held {
    /// `unsaved`: from before the lock.
    pub fn open(files: &Files, material: &KeyMaterial, network: Network, unsaved: &Unsaved) -> Result<Self, Trouble> {
        let key = ContactsKey::from_key(material, network).map_err(|_| Trouble::Over)?;
        let mut held = Held { key: Some(key), chains: lock(unsaved).clone(), ..Held::default() };
        held.read(files)?;
        Ok(held)
    }

    /// An error only if the job is over. Without the contacts a notebook opens all the same, and
    /// then nobody in it is known.
    fn read(&mut self, files: &Files) -> Result<(), Trouble> {
        let Some(key) = &self.key else { return Err(Trouble::Over) };
        (self.now, self.slot, self.why) = match files.read_contacts(key).map_err(Trouble::from) {
            Ok(Read::NoneYet(slot)) => (Contacts::default(), Some(slot), None),
            Ok(Read::Good(now, slot)) => (now, Some(slot), None),
            Ok(Read::SetAside(slot)) => (Contacts::default(), Some(slot), Some(NbkNotReadable::FileSetAside)),
            Ok(Read::Newer) => (Contacts::default(), None, Some(NbkNotReadable::NewerApp)),
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(_) => (Contacts::default(), None, Some(NbkNotReadable::DiskRefused)),
        };
        Ok(())
    }

    pub fn shown(&self) -> People {
        let all = self.now.all().iter().filter_map(|contact| self.known(contact)).collect();
        People { all, why: self.why, mine: self.now.mine().clone() }
    }

    fn known(&self, contact: &Contact) -> Option<Known> {
        let (card, hash) = (contact.cards.last()?.card.card.clone(), hash_of(contact)?);
        Some(Known {
            number: contact.number,
            name: self.now.name(contact.number)?.into(),
            hash,
            cards: contact.cards.iter().map(|held| held.card.card.hash(&held.card.origin)).collect(),
            words: NbkCheckWords::of(short_code_words(&hash)),
            compared: contact.is_compared(),
            stopped: contact.is_stopped(),
            refused: self.refused.get(&contact.number).copied().filter(|_| contact.is_stopped()),
            chain: self.chain(contact),
            card,
        })
    }

    fn chain(&self, contact: &Contact) -> NbkContactChain {
        let found = self.chains.get(&contact.number).copied();
        match contact.chain_is_over() {
            Some(over) => chain_over(over),
            None if contact.is_not_recorded() && found.is_none_or(|found| over_of(found).is_none()) => NbkContactChain::NotRecorded,
            None => found.unwrap_or_default(),
        }
    }

    /// Whether what was sealed for this card of a contact may still go out: it is the one in use, and
    /// nothing stops the sealing.
    pub fn is_sealed_for(&self, number: u32, card: &CardHash) -> bool {
        let contact = self.now.get(number);
        contact.is_some_and(|contact| hash_of(contact).as_ref() == Some(card) && !stops_sealing(self.chain(contact)))
    }

    /// [`Self::unsaved`], each with the card that it is about.
    fn earlier(&self) -> Earlier {
        let card = |number| self.now.get(number).and_then(hash_of);
        self.unsaved().into_iter().filter_map(|(number, chain)| Some((number, (card(number)?, chain)))).collect()
    }

    /// What [`stops_sealing`] and is not in the file. Without the file: all of it.
    fn unsaved(&self) -> BTreeMap<u32, NbkContactChain> {
        let is_saved = |contact: &Contact, chain| match over_of(chain) {
            Some(_) => contact.chain_is_over().is_some(),
            None => contact.is_not_recorded(),
        };
        let all = self.chains.iter().filter(|(_, chain)| stops_sealing(**chain));
        all.filter(|(number, chain)| self.now.get(**number).is_none_or(|contact| !is_saved(contact, **chain))).map(|(n, c)| (*n, *c)).collect()
    }
}

impl Open {
    /// For the [`Job::Card`] that comes next.
    pub fn says_card_given(&self, given: CardGiven) {
        self.says().card = Some(given);
    }

    /// For a refresh and for a look at a card: all of them, as they are now.
    pub(super) fn people(&self) -> Result<Contacts, Trouble> {
        let mut vault = self.vault()?;
        if vault.people.why == Some(NbkNotReadable::DiskRefused) {
            let files = vault.files.clone().ok_or(Trouble::Newer)?;
            vault.people.read(&files)?;
            self.say(News::People(vault.people.shown()));
        }
        Ok(vault.people.now.clone())
    }

    /// The one way to change them. `Late`: they are other ones by now, nothing was saved, and the
    /// owner looks again.
    pub(super) fn change_people<R>(&self, change: impl FnOnce(&mut Contacts) -> Result<R, Late>) -> Result<Result<R, Late>, Trouble> {
        self.change_people_and(change, |_, _| {})
    }

    /// `and`: what goes with the change once it is saved, before anybody else has the vault.
    fn change_people_and<R>(
        &self,
        change: impl FnOnce(&mut Contacts) -> Result<R, Late>,
        and: impl FnOnce(&mut Held, &R),
    ) -> Result<Result<R, Late>, Trouble> {
        self.people()?; // the disk refused before: once more
        let mut vault = self.vault()?;
        let files = vault.files.clone().ok_or(Trouble::Newer)?;
        let Held { key: Some(key), slot: Some(slot), now, why, .. } = &mut vault.people else {
            return Err(if vault.people.why == Some(NbkNotReadable::NewerApp) { Trouble::Newer } else { StoreError::Busy.into() });
        };
        let mut next = now.clone();
        let done = match change(&mut next) {
            Ok(done) => done,
            Err(late) => return Ok(Err(late)),
        };
        let is_new = !next.is_same(now);
        if is_new {
            match files.write_contacts(key, slot, &next) {
                Ok(()) => (*now, *why) = (next, why.filter(|why| *why == NbkNotReadable::FileSetAside)),
                Err(StoreError::Changed) => {
                    vault.people.read(&files)?;
                    self.say(News::People(vault.people.shown()));
                    return Ok(Err(Late));
                }
                Err(why) => return Err(why.into()),
            }
        }
        and(&mut vault.people, &done);
        if is_new {
            self.say(News::People(vault.people.shown()));
        }
        Ok(Ok(done))
    }

    /// What a refresh found about the contacts. `true`: they are not those of the refresh any more,
    /// now in `had`, and it has to be made again with them.
    pub(super) fn takes_over(&self, state: &NotebookState, had: &mut Contacts) -> Result<bool, Trouble> {
        let mut earlier: Earlier;
        // How the chain stands of a card that comes in the place of one that is gone. Said once it is
        // saved: until then the gone one is in use.
        let mut instead = BTreeMap::new();
        {
            let mut vault = self.vault()?;
            let people = &mut vault.people;
            let before = (people.refused.clone(), people.chains.clone());
            earlier = people.earlier();
            // Of other contacts it says nothing: the owner can have accepted another card since.
            let found = if state.is_of(people.now.all()) { &state.contacts[..] } else { &[] };
            for found in found {
                let mut chain = chain_now(people.chains.get(&found.contact).copied(), found.chain);
                if found.in_use_is_gone && !stops_sealing(chain) {
                    instead.insert(found.contact, std::mem::replace(&mut chain, NbkContactChain::NotRecorded));
                }
                people.chains.insert(found.contact, chain);
                // Later it is only known that one was refused before.
                match found.not_taken.map(not_taken) {
                    Some(NbkNotTaken::StoppedBefore) | None => {}
                    Some(why) => drop(people.refused.insert(found.contact, why)),
                }
            }
            if before != (people.refused.clone(), people.chains.clone()) {
                self.say(News::People(people.shown()));
            }
            *lock(&self.unsaved) = people.unsaved();
            if people.slot.is_none() {
                return Ok(false);
            }
            earlier.retain(|number, (_, chain)| {
                *chain = people.chains.get(number).copied().unwrap_or_default();
                stops_sealing(*chain) && !instead.contains_key(number)
            });
        }
        // What the disk did not take before comes first, and alone: the look did not know it, and a chain
        // that is over gives no card. The next one knows it.
        let _ = self.change_people(|people| people.change(|all| {
            put_earlier(all, &earlier);
            Ok(())
        }))?;
        // Nothing of the look is put to other contacts than its own.
        let _ = self.change_people_and(|people| people.change(|all| state.take_over(all)), |held, ()| held.chains.extend(instead))?;
        {
            let vault = self.vault()?;
            *lock(&self.unsaved) = vault.people.unsaved();
        }
        let now = self.people()?;
        let others = !now.is_same(had);
        *had = now;
        Ok(others)
    }

    /// What stops a contact and the disk did not take before: a card is looked at with it, or the stop
    /// of the old one lands on the new. `false`: the contacts are other ones by now.
    fn saves_earlier(&self) -> Result<bool, Trouble> {
        let earlier = self.vault()?.people.earlier();
        if earlier.is_empty() {
            return Ok(true);
        }
        let saved = self.change_people_and(
            |people| people.change(|all| {
                put_earlier(all, &earlier);
                Ok(())
            }),
            |held, ()| *lock(&self.unsaved) = held.unsaved(),
        )?;
        Ok(saved.is_ok())
    }

    // --- a card that came in ---

    pub(super) fn look_at_cards(&self, server: &Server<'_>, number: u32) -> Result<(), Trouble> {
        while let Some(CardGiven { turn, given, whose, .. }) = self.next_card_given(number) {
            let looked = match self.look_at(server, number, false).and_then(|()| self.judge(server, number, turn, &given, whose)) {
                Ok(looked) => looked,
                Err(Trouble::Over) => return Err(Trouble::Over),
                Err(why @ (Trouble::Store(_) | Trouble::Newer)) => CardLook::NotSaved(not_readable(&why)),
                Err(_) => {
                    self.card_not_looked_at(turn);
                    continue;
                }
            };
            println!("cb: nbk card asks={}", matches!(looked, CardLook::Asks { .. }));
            self.say(News::CardLooked(turn, Box::new(looked)));
        }
        Ok(())
    }

    /// Whether a card has something of an own notebook other than `number`. For a job that has that one
    /// taken out of the vault, and does not hold the vault. Yes also while another job has one out:
    /// nothing is known of its keys then.
    pub(super) fn is_of_another(&self, number: u32, card: &Card) -> bool {
        // Over: nothing is taken over any more, and nothing is saved.
        self.vault().map_or(true, |vault| {
            vault.out.iter().any(|of| *of != number) || vault.held.iter().any(|(of, held)| *of != number && held.has_part_of(card))
        })
    }

    fn next_card_given(&self, number: u32) -> Option<CardGiven> {
        self.says().card.take_if(|given| given.number == number)
    }

    fn card_not_looked_at(&self, turn: u64) {
        let why = NbkNotAccepted::Unfinished { why: NbkUnfinished::NoAnswer };
        self.say(News::CardLooked(turn, Box::new(CardLook::NotAccepted(why))));
    }

    /// There is no server to ask.
    pub(super) fn no_look_at_card(&self, number: u32) {
        if let Some(given) = self.next_card_given(number) {
            self.card_not_looked_at(given.turn);
        }
    }

    fn judge(&self, server: &Server<'_>, number: u32, turn: u64, given: &Given, whose: Option<u32>) -> Result<CardLook, Trouble> {
        let net = self.net(server);
        before_a_judgement(self.id);
        self.people()?; // the disk refused before: once more
        if !self.saves_earlier()? {
            return Ok(CardLook::LookAgain);
        }
        let people = self.people()?;
        let behind = match given {
            Given::BehindNote(note) => match self.card_of_note(&net, number, note)? {
                Ok(card) => Some(card),
                Err(why @ NbkNotAccepted::Unfinished { .. }) => {
                    let no_index = note::why_not_found(&net, server);
                    return Ok(no_index.map_or(CardLook::NotAccepted(why), CardLook::NodeCannotSay));
                }
                Err(why) => return Ok(CardLook::NotAccepted(why)),
            },
            Given::Text(_) | Given::Card(_) => None,
        };
        let mut walks = {
            let held = &mut self.vault()?.people;
            held.asks = None;
            held.walks.remove(&number).unwrap_or_default()
        };
        let given = match (given, &behind) {
            (_, Some(card)) => engine::Given::Card(card),
            (Given::Text(text), None) => engine::Given::Text(text.as_str().trim()),
            (Given::Card(card), None) => engine::Given::Card(card),
            (Given::BehindNote(_), None) => return Err(Trouble::NoAnswer), // it has one here
        };
        let whose = whose.map_or(For::NewContact(people.next_number()), For::Contact);
        let looked = self.outside(number, |held| {
            let super::Held { keys, own, book: HeldBook::Good(book), scan: Some(scan), .. } = held else { return Err(Trouble::NoAnswer) };
            let others = |card: &Card| self.is_of_another(number, card);
            let reader = Reader { net: &net, keys, own, scan, addresses: book.addresses(), contacts: people.all(), others: &others };
            let mut looked = engine::look_at_card(&reader, &mut walks, given, whose);
            for _ in 1..ROUNDS {
                self.go_on()?;
                if !matches!(looked, Err(engine::NotAccepted::Unfinished(Unfinished::ChainNotChecked))) {
                    break;
                }
                looked = engine::look_at_card(&reader, &mut walks, given, whose);
            }
            Ok(looked)
        })?;
        let mut vault = self.vault()?;
        vault.people.walks.insert(number, walks);
        let looked = match looked {
            Ok(looked) => looked,
            Err(why) => {
                drop(vault); // the node is asked
                // Its transaction has this card, or it would have been refused before.
                if why == engine::NotAccepted::Unfinished(Unfinished::WaitsForABlock) {
                    let card = engine::card_given(&net, self.about.network, given);
                    // Somebody else wrote it: one that could turn the text around it is not said.
                    return Ok(CardLook::Waits { name: card.ok().and_then(|card| clean_contact_name(card.card.name())).unwrap_or_default() });
                }
                // These two are also what such a node gives: it says of the transaction of somebody else
                // only that it does not know it, and trying again does not help.
                let no_answer = matches!(why, engine::NotAccepted::Unfinished(Unfinished::NoAnswer | Unfinished::ChainNotChecked));
                let no_index = if no_answer { note::why_not_found(&net, server) } else { None };
                return Ok(no_index.map_or_else(|| CardLook::NotAccepted(not_accepted(why)), CardLook::NodeCannotSay));
            }
        };
        Ok(match looked {
            Looked::YourOwn => CardLook::YourOwn,
            Looked::AlreadyHeld { contact, in_use } => CardLook::AlreadyHeld { contact, in_use },
            Looked::OfContact(contact) => CardLook::OfContact(contact),
            Looked::Takes(takes) => {
                drop(vault);
                let contact = takes.contact();
                let put = self.change_people_and(|people| people.change(|all| takes.put(all)), |held, ()| {
                    // That the card of before was not there says nothing of this one.
                    if held.chains.get(&contact).is_some_and(|chain| stops_sealing(*chain)) {
                        held.chains.remove(&contact);
                    }
                    *lock(&self.unsaved) = held.unsaved();
                })?;
                match put {
                    Ok(()) => CardLook::Takes(contact),
                    Err(Late) => CardLook::LookAgain,
                }
            }
            Looked::Asks(asks) => {
                let look = CardLook::Asks {
                    card: asks.card_hash(),
                    name: asks.card().name().into(),
                    proof: asks.card().has_promise(),
                    why: why_asked(asks.why()),
                    same_keys: asks.same_keys(),
                    words: NbkCheckWords::of(asks.code()),
                };
                vault.people.asks = Some((turn, asks));
                look
            }
        })
    }

    /// The owner left the page: the card is gone.
    pub fn drop_card(&self) {
        if let Ok(mut vault) = self.vault() {
            vault.people.asks = None;
        }
    }

    /// Something waits for one of these jobs that ended before it came.
    pub fn has_card_job(&self, job: Job) -> bool {
        let said = self.says();
        match job {
            Job::Card(number) => said.card.as_ref().is_some_and(|given| given.number == number),
            Job::ReviewCard(_) => said.new_card.is_some(),
            Job::Password(number) => said.typed.as_ref().is_some_and(|typed| typed.number == number),
            Job::Behind(number) => said.behind.is_some_and(|(of, ..)| of == number),
            Job::Step(_) => said.step.is_some() || said.estimate.is_some(),
            _ => false,
        }
    }

    // --- what the owner says ---

    /// The card of that look, if it still is `card`.
    pub fn accept_card(&self, turn: u64, card: &CardHash, name: &str, compared: bool) {
        let asks = match self.vault() {
            Ok(mut vault) => vault.people.asks.take_if(|(of, asks)| *of == turn && asks.card_hash() == *card),
            Err(_) => return,
        };
        let done = match asks {
            Some((_, asks)) => self.change_people_and(|people| people.accept(*asks, name, compared), |held, contact| {
                // Both were about the card of before. Said in any case: the contacts can be the same as they were.
                held.refused.remove(contact);
                held.chains.remove(contact);
                *lock(&self.unsaved) = held.unsaved();
                self.say(News::People(held.shown()));
            }),
            None => Ok(Err(Late)),
        };
        println!("cb: nbk card added={}", matches!(done, Ok(Ok(_))));
        match done {
            Err(Trouble::Over) => {}
            Ok(Ok(contact)) => self.say(News::CardAdded(turn, contact)),
            Ok(Err(Late)) => self.say(News::CardLooked(turn, Box::new(CardLook::LookAgain))),
            Err(why) => self.say(News::CardLooked(turn, Box::new(CardLook::NotSaved(not_readable(&why))))),
        }
    }

    /// A tap of the owner on a page of the contacts.
    pub fn people_say(&self, change: impl FnOnce(&mut Contacts) -> Result<(), Late>) {
        match self.change_people(change) {
            Ok(Ok(())) | Err(Trouble::Over) => {}
            // They are said anew, and the page shows what is so.
            Ok(Err(Late)) => println!("cb: nbk contact late"),
            Err(why) => {
                println!("cb: nbk contact not saved");
                self.say(News::PeopleNotSaved(not_readable(&why)));
            }
        }
    }
}

impl super::Held {
    fn has_part_of(&self, card: &Card) -> bool {
        match (&self.book, &self.scan) {
            (HeldBook::Good(book), Some(scan)) => {
                engine::has_part_of(&self.keys, &self.own, scan, book.addresses(), card).unwrap_or(true)
            }
            (_, scan) => self.own.shares_a_key(card) || scan.as_ref().is_some_and(|scan| scan.is_own(&card.mailbox_script())),
        }
    }
}

/// A test stops the worker here: [`BeforeJudgement`].
#[cfg(not(test))]
fn before_a_judgement(_: u64) {}

/// Holds the looks at a card in these notebooks, after the notebook was refreshed and before the card
/// is judged, until this is dropped. Nothing is held meanwhile.
#[cfg(test)]
pub(in crate::app) struct BeforeJudgement(u64, Arc<AtomicBool>);

#[cfg(test)]
static BEFORE_JUDGEMENT: Mutex<Vec<(u64, Arc<AtomicBool>)>> = Mutex::new(Vec::new());

#[cfg(test)]
impl BeforeJudgement {
    pub fn stops(open: &Open) -> Self {
        let there = Arc::new(AtomicBool::new(false));
        BEFORE_JUDGEMENT.lock().unwrap_or_else(PoisonError::into_inner).push((open.id, there.clone()));
        BeforeJudgement(open.id, there)
    }

    pub fn is_there(&self) -> bool {
        self.1.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
impl Drop for BeforeJudgement {
    fn drop(&mut self) {
        BEFORE_JUDGEMENT.lock().unwrap_or_else(PoisonError::into_inner).retain(|(id, _)| *id != self.0);
    }
}

#[cfg(test)]
fn before_a_judgement(id: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let stop = || {
        let all = BEFORE_JUDGEMENT.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().find(|(of, _)| *of == id).map(|(_, there)| there.clone())
    };
    while let Some(there) = stop().filter(|_| std::time::Instant::now() < end) {
        there.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

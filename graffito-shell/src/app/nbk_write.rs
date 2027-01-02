//! Writing, reviewing and sending in the new notebooks, on the shell thread: what is typed, what
//! the pages say, and which review the owner looks at. The work is in `nbk_send.rs`.
//!
//! A review is only ever of the draft that it was made of. Whatever changes that draft, leaves the
//! page or closes the notebooks drops it ([`State::drop_review`]), and [`State::send_note`] sends
//! nothing but the review on the page.

use app_core::notebook_send::Before;
use app_core::notes_core::address::Recipient;
use app_core::notes_core::note_format::build::{dust_limit, FeeRate};
use app_core::notes_core::note_format::card::{Card, CardHash};

use super::super::nbk_review::{cost, high_fee, of_the_bitcoin, paid, sent, sent_line, short};
use super::super::nbk_work::{Draft, Make, Priced, Rates, Wanted, Whom};
use super::*;
use crate::copy::notebooks::{name_server, notice_names_server};
use crate::copy::notebooks_write as text;
use crate::secret::Secret;

/// What nodes relay by default, in sats for 1,000 vB.
const LEAST_RATE: u64 = 1_000;

/// A saved contact, as far as a note needs it ([`State::set_people`]).
#[derive(Clone)]
pub(super) struct Person {
    pub number: u32,
    pub name: String,
    pub card: Option<Card>,
    /// Which one that is, with its place.
    pub hash: CardHash,
    /// The card is not used before the owner has compared a new one.
    pub to_compare: bool,
    /// With it: there is no new one yet, so the owner has to ask for it first.
    pub to_ask: bool,
}

impl Person {
    fn usable_card(&self) -> Option<&Card> {
        self.card.as_ref().filter(|_| !self.to_compare)
    }

    fn has_card(&self) -> NbkHasCard {
        match (&self.card, self.to_compare) {
            (_, true) => NbkHasCard::HasToBeCompared,
            (Some(_), false) => NbkHasCard::Yes,
            (None, false) => NbkHasCard::No,
        }
    }
}

struct Chosen {
    key: String,
    contact: Option<u32>,
    script: Vec<u8>,
    line: String,
    sats: u64,
}

/// Each speed that has a rate now.
const SPEEDS: [NbkFeeSpeed; 3] = [NbkFeeSpeed::Economy, NbkFeeSpeed::Normal, NbkFeeSpeed::Fast];

/// The fee that the owner chose.
#[derive(Clone, Copy, Default)]
struct Fee {
    speed: NbkFeeSpeed,
    /// For `NbkFeeSpeed::Custom`.
    per_kvb: Option<u64>,
}

impl Fee {
    /// `None`: not known, or none that is taken ([`Self::refused`]).
    fn rate(self, rates: Option<Rates>) -> Option<FeeRate> {
        let per_kvb = match (self.speed, rates) {
            (NbkFeeSpeed::Custom, _) => self.per_kvb.filter(|rate| *rate >= LEAST_RATE)?,
            (NbkFeeSpeed::Economy, Some([economy, ..])) => economy,
            (NbkFeeSpeed::Normal, Some([_, normal, _])) => normal,
            (NbkFeeSpeed::Fast, Some([.., fast])) => fast,
            (_, None) => return None,
        };
        FeeRate::per_kvb(per_kvb)
    }

    fn refused(self) -> Option<NbkRefused> {
        match (self.speed, self.per_kvb) {
            (NbkFeeSpeed::Custom, rate) if rate.unwrap_or(0) < LEAST_RATE => Some(NbkRefused::FeeTooLow { least: LEAST_RATE }),
            (NbkFeeSpeed::Custom, Some(rate)) if FeeRate::per_kvb(rate).is_none() => Some(NbkRefused::AmountsTooHigh),
            _ => None,
        }
    }
}

/// The page of writing. No `Debug`.
struct Writing {
    number: u32,
    text: Secret,
    readers: NbkReaders,
    /// The owner has said that it is private, and not only the page.
    wants_private: bool,
    to: Vec<Chosen>,
    keys: u32,
    password_on: bool,
    password: Secret,
    again: Secret,
    weak: bool,
    password_cost: NbkPasswordCost,
    brings_card: bool,
    fee: Fee,
    ask: NbkAsk,
    /// The lost ones that `NbkAsk::PayAgain` is about: a yes is about these, and no later one.
    asked: Vec<Txid>,
    /// How many addresses were not taken, and why the last one was not.
    addresses_refused: NbkAddressRefused,
    /// Why the last contact was not taken, or the last review not made. Until the next change, or
    /// the next review if [`NbkRefused::needs_a_change`] says that this one can be asked for again.
    refused: Option<NbkRefused>,
    /// Goes up with every change.
    version: u64,
    /// The last estimate, and of which version it is.
    priced: Option<(u64, Option<Result<Priced, NbkRefused>>)>,
}

/// The page "Speed up".
struct Raising {
    number: u32,
    id: Txid,
    /// `None`: there was none on the page yet, and the owner chose none ([`Raising::chosen`]). Once there is
    /// one it stays, with its [`Self::rate`], whatever a server says later: the tap on "Review higher
    /// fee" is about what the page shows.
    fee: Option<Fee>,
    /// Of `fee`. `None` with a `fee`: none that is taken.
    rate: Option<FeeRate>,
    before: Option<Result<Before, NbkRefused>>,
    /// The number of the question that was asked last, until its answer is there. Each one is asked on a
    /// thread of its own, so an answer of before a look can come after that of behind it.
    asking: Option<u64>,
    /// As [`Writing::refused`].
    refused: Option<NbkRefused>,
}

/// What a worker signs now.
struct Making {
    turn: u64,
    number: u32,
    /// Leaving this page takes the wish back.
    from: Route,
    /// The cards that it is being sealed for, by contact.
    cards: Vec<(u32, Option<CardHash>)>,
}

/// What is on the review page. The bytes are in the notebook, on the workers' side.
struct Reviewed {
    turn: u64,
    number: u32,
    /// The cards that it was sealed for, by contact.
    cards: Vec<(u32, Option<CardHash>)>,
    /// The transaction whose high fee the owner said yes to.
    high_fee: Option<Txid>,
}

/// What was sent last, until the page says how it ended.
struct Sending {
    number: u32,
    id: String,
    draft: Option<Writing>,
    /// It is no note: its page is that of the own card.
    is_step: bool,
}

#[derive(Default)]
pub(super) struct Writes {
    page: Option<Writing>,
    raising: Option<Raising>,
    rates: Option<Rates>,
    turn: u64,
    making: Option<Making>,
    reviewed: Option<Reviewed>,
    sending: Option<Sending>,
    /// An estimate runs. There is one at a time, of the newest draft.
    pricing: bool,
    /// The owner has read what a public note is.
    knows_public: bool,
    pub(super) people: Vec<Person>,
}

impl Notebooks {
    /// What was lost, told or not: `NbkAsk::PayAgain` is asked about these before each new
    /// transaction.
    pub(super) fn may_still_arrive(&self, number: u32) -> Vec<Txid> {
        let Some(row) = self.rows.get(&number) else { return Vec::new() };
        let untold = row.facts.page.lost.iter().filter_map(|lost| id_of(&lost.id));
        untold.chain(row.facts.told_lost.iter().copied()).collect()
    }
}

impl Writes {
    /// The notebooks are closed: nothing that was signed counts, and no worker is heard any more.
    pub fn close(&mut self) {
        self.turn += 1;
        (self.making, self.reviewed, self.raising, self.sending, self.rates) = Default::default();
        self.pricing = false;
        if let Some(page) = &mut self.page {
            page.priced = None;
        }
    }

    /// Nothing that was typed is left.
    pub fn lock(&mut self) {
        self.page = None;
        self.people.clear();
        self.close();
    }

    pub fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    /// The number of a new wish: no other one of a note or a card has it.
    pub fn next_turn(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    /// A new question about what the one on the page "Speed up" cost: its number, and of which one.
    pub(super) fn next_before(&mut self) -> Option<(u64, u32, Txid)> {
        let turn = self.next_turn();
        let raising = self.raising.as_mut()?;
        raising.asking = Some(turn);
        Some((turn, raising.number, raising.id))
    }

    fn person(&self, contact: Option<u32>) -> Option<&Person> {
        self.people.iter().find(|person| Some(person.number) == contact)
    }

    /// The recipients without a card that a private note could be sealed for.
    fn without_card(&self, page: &Writing) -> Vec<usize> {
        let no_card = |to: &Chosen| self.person(to.contact).and_then(Person::usable_card).is_none();
        page.to.iter().enumerate().filter(|(_, to)| no_card(to)).map(|(i, _)| i).collect()
    }

    /// What the draft lacks by itself.
    fn lacks(&self, page: &Writing) -> Option<NbkRefused> {
        if let Some(why) = page.refused.as_ref().filter(|why| why.needs_a_change()) {
            return Some(why.clone());
        }
        let private = page.readers != NbkReaders::Everyone;
        match page.readers {
            NbkReaders::NotChosen => return Some(NbkRefused::NobodyChosen),
            NbkReaders::Contacts if page.to.is_empty() => return Some(NbkRefused::NobodyChosen),
            NbkReaders::Contacts => {
                if let Some(first) = self.without_card(page).first() {
                    return Some(NbkRefused::NoContactCard { recipient: *first as u32 });
                }
            }
            NbkReaders::Myself if !page.to.is_empty() => return Some(NbkRefused::Recipients),
            NbkReaders::Everyone | NbkReaders::Myself => {}
        }
        for (recipient, to) in (0..).zip(&page.to) {
            let least = dust_limit(&to.script);
            if to.sats < least {
                return Some(NbkRefused::TooLittle { recipient, least });
            }
        }
        if page.text.as_str().trim().is_empty() {
            return Some(NbkRefused::TextEmpty);
        }
        if private && page.password_on {
            if page.password.is_empty() {
                return Some(NbkRefused::PasswordEmpty);
            }
            if page.password != page.again {
                return Some(NbkRefused::PasswordsDiffer);
            }
        }
        page.fee.refused()
    }

    fn draft(&self, page: &Writing) -> Draft {
        let private = page.readers != NbkReaders::Everyone;
        let whom = |to: &Chosen| {
            let whose = self.person(to.contact).filter(|person| person.usable_card().is_some());
            let card = whose.and_then(Person::usable_card).cloned();
            let of = whose.map(|person| (person.number, person.hash));
            Whom { script: card.as_ref().map_or_else(|| to.script.clone(), Card::mailbox_script), card, of, sats: to.sats }
        };
        Draft {
            text: page.text.clone(),
            readers: page.readers,
            to: page.to.iter().map(whom).collect(),
            password: (private && page.password_on).then(|| (page.password.clone(), cost(page.password_cost))),
            introduce: page.readers == NbkReaders::Contacts && page.brings_card,
        }
    }

    fn cards(&self, of: impl Iterator<Item = u32>) -> Vec<(u32, Option<CardHash>)> {
        let usable = |person: &&Person| person.usable_card().is_some();
        of.map(|contact| (contact, self.person(Some(contact)).filter(usable).map(|person| person.hash))).collect()
    }
}

impl Writing {
    fn new(number: u32) -> Self {
        Writing {
            number,
            text: Secret::default(),
            readers: NbkReaders::Myself,
            wants_private: false,
            to: Vec::new(),
            keys: 0,
            password_on: false,
            password: Secret::default(),
            again: Secret::default(),
            weak: false,
            password_cost: NbkPasswordCost::default(),
            brings_card: false,
            fee: Fee::default(),
            ask: NbkAsk::Nothing,
            asked: Vec::new(),
            addresses_refused: NbkAddressRefused::default(),
            refused: None,
            version: 0,
            priced: None,
        }
    }

    fn password_state(&self) -> NbkPasswordState {
        match () {
            () if !self.password_on => NbkPasswordState::Off,
            () if self.password.is_empty() => NbkPasswordState::Empty,
            () if !self.again.is_empty() && self.again != self.password => NbkPasswordState::Differs,
            () if self.weak => NbkPasswordState::Weak,
            () => NbkPasswordState::Typed,
        }
    }

    /// Public, and with that without what only a private note has.
    fn make_public(&mut self) {
        (self.readers, self.wants_private) = (NbkReaders::Everyone, false);
        (self.password_on, self.weak, self.brings_card) = (false, false, false);
        (self.password, self.again) = Default::default();
    }

    /// False: they are there already.
    fn add(&mut self, contact: Option<u32>, script: Vec<u8>, line: String, card: NbkHasCard) -> bool {
        if self.to.iter().any(|to| to.script == script || (contact.is_some() && to.contact == contact)) {
            return false;
        }
        self.keys += 1;
        let sats = dust_limit(&script);
        self.to.push(Chosen { key: format!("r{}", self.keys), contact, script, line, sats });
        if self.readers == NbkReaders::Everyone {
            return true;
        }
        let nothing_yet = self.text.is_empty() && !self.password_on && !self.wants_private && self.to.len() == 1;
        // Whose card has to be compared can still get a private note, and not before that. So the page
        // stays private, and only the owner makes it public.
        if card == NbkHasCard::Yes || (card == NbkHasCard::HasToBeCompared && nothing_yet) {
            self.readers = NbkReaders::Contacts;
        } else if nothing_yet {
            self.make_public();
        } else {
            // It stays private, and the owner says what becomes of it.
            (self.readers, self.ask) = (NbkReaders::Contacts, NbkAsk::NoLongerPrivate);
        }
        true
    }

    fn refuse_address(&mut self, why: &str) {
        self.addresses_refused.count += 1;
        self.addresses_refused.text = why.into();
    }

    fn remove(&mut self, goes: impl Fn(&Chosen) -> bool) {
        self.to.retain(|to| !goes(to));
        if self.to.is_empty() && self.readers == NbkReaders::Contacts {
            self.readers = NbkReaders::Myself;
        }
    }
}

impl State {
    /// The actions of writing. The key is here for those that need it ([`State::unlock_first`]).
    pub(super) fn on_write(&mut self, a: NbkAction) {
        let on_review = matches!(self.view.ui.screen, Route::NbkReview | Route::NbkStepReview);
        let answers_review = matches!(a, NbkAction::Answer(..)) && on_review;
        match a {
            NbkAction::WriteNote => {
                // The owner went back and tries again: what the last review failed of is asked anew.
                if let Some(page) = &mut self.keys.nbk.write.page {
                    page.refused = None;
                }
                self.open_writing();
            }
            NbkAction::ReviewNote => self.review_note(),
            NbkAction::Send(id) => self.send_note(&id),
            NbkAction::SendAgain(id) => self.send_again(&id),
            NbkAction::Faster(id) => self.open_faster(&id),
            NbkAction::Answer(id, ask, answer) => self.answer_note(&id, ask, answer),
            NbkAction::FeeSpeed(speed) => self.set_fee(|fee| fee.speed = speed),
            NbkAction::FeeRate(rate) => self.set_fee(|fee| *fee = Fee { speed: NbkFeeSpeed::Custom, per_kvb: Some(rate) }),
            a => self.change_draft(a),
        }
        // An answer on the review changes that page alone.
        self.keys.nbk.stale |= !answers_review;
    }

    fn open_writing(&mut self) {
        if let Some(number) = self.show_writing() {
            self.look_at_notebooks(Job::Write(number));
            self.price_draft();
        }
    }

    fn show_writing(&mut self) -> Option<u32> {
        let nbk = &mut self.keys.nbk;
        let number = nbk.shown.filter(|number| nbk.ready && nbk.rows.contains_key(number))?;
        if nbk.write.page.as_ref().is_none_or(|page| page.number != number) {
            nbk.write.page = Some(Writing::new(number));
        }
        self.view.ui.screen = Route::NbkWrite;
        Some(number)
    }

    /// Everything that changes the draft. A review of the one before is gone with it.
    fn change_draft(&mut self, a: NbkAction) {
        let network = self.network;
        let writes = &mut self.keys.nbk.write;
        let on_page = self.view.ui.screen == Route::NbkWrite;
        let Some(mut page) = writes.page.take_if(|_| on_page) else { return };
        let known = |key: &str| page.to.iter().any(|to| to.key == key);
        let changes = match &a {
            NbkAction::RemoveRecipient(key) | NbkAction::RecipientSats(key, _) => known(key),
            NbkAction::AddContact(contact) => writes.person(Some(*contact)).is_some(),
            NbkAction::SetReaders(readers) => match readers {
                NbkReaders::Everyone => true,
                NbkReaders::Myself => page.to.is_empty(),
                NbkReaders::Contacts => !page.to.is_empty() && writes.without_card(&page).is_empty(),
                NbkReaders::NotChosen => false,
            },
            // Only a private note has a password, and only one to contacts brings the card.
            NbkAction::PasswordOn(_) => page.readers != NbkReaders::Everyone,
            NbkAction::NotePassword(_) | NbkAction::NotePasswordAgain(_) => page.password_on,
            NbkAction::BringCard(false) if page.brings_card => true, // it can be why there is no estimate
            NbkAction::BringCard(_) => {
                page.readers == NbkReaders::Contacts && matches!(&page.priced, Some((_, Some(Ok(Priced { card: Some(_), .. })))))
            }
            _ => true,
        };
        if !changes {
            writes.page = Some(page);
            return;
        }
        (page.refused, page.ask) = (None, NbkAsk::Nothing);
        page.version += 1;
        match a {
            NbkAction::AddContact(contact) => {
                if let Some(person) = writes.person(Some(contact)) {
                    // Only somebody with a card has an address here.
                    let added = person.card.as_ref().is_some_and(|card| {
                        page.add(Some(contact), card.mailbox_script(), person.name.clone(), person.has_card())
                    });
                    if !added {
                        page.refused = Some(NbkRefused::Recipients);
                    }
                }
            }
            NbkAction::AddAddress(typed) => match Recipient::parse(network, typed.as_str()) {
                // Said beside its field and not of the draft, which can be reviewed without it.
                Ok(to) => {
                    page.addresses_refused.text.clear();
                    if !page.add(None, to.spk, short(&to.address), NbkHasCard::No) {
                        page.refuse_address(text::ADDRESS_IS_THERE);
                    }
                }
                // Without what was typed: that can be a key.
                Err(_) => page.refuse_address(text::ADDRESS_NOT_USABLE),
            },
            NbkAction::RemoveRecipient(key) => page.remove(|to| to.key == key),
            NbkAction::RecipientSats(key, sats) => {
                page.to.iter_mut().filter(|to| to.key == key).for_each(|to| to.sats = sats);
            }
            NbkAction::SetReaders(NbkReaders::Everyone) => page.make_public(),
            NbkAction::SetReaders(readers) => (page.readers, page.wants_private) = (readers, true),
            NbkAction::NoteText(typed) => page.text = typed,
            NbkAction::PasswordOn(on) => {
                (page.password_on, page.weak) = (on, false);
                (page.password, page.again) = Default::default();
            }
            NbkAction::NotePassword(typed) => {
                page.weak = !app_core::passphrase::check(typed.as_str()).ok;
                page.password = typed;
            }
            NbkAction::NotePasswordAgain(typed) => page.again = typed,
            NbkAction::PasswordCost(cost) => page.password_cost = cost,
            NbkAction::BringCard(on) => page.brings_card = on,
            _ => {}
        }
        writes.page = Some(page);
        self.drop_review();
        self.price_draft();
    }

    fn set_fee(&mut self, change: impl FnOnce(&mut Fee)) {
        let writes = &mut self.keys.nbk.write;
        match self.view.ui.screen {
            Route::NbkWrite => {
                if let Some(page) = &mut writes.page {
                    change(&mut page.fee);
                    (page.refused, page.ask) = (None, NbkAsk::Nothing);
                    page.version += 1;
                }
            }
            Route::NbkFaster => {
                if let Some(raising) = &mut writes.raising {
                    let mut fee = raising.chosen(writes.rates);
                    change(&mut fee);
                    if let (NbkFeeSpeed::Custom, None, Some(Ok(before))) = (fee.speed, fee.per_kvb, &raising.before) {
                        fee.per_kvb = Some(before.least);
                    }
                    raising.rate = fee.rate(writes.rates);
                    (raising.fee, raising.refused) = (Some(fee), None);
                }
            }
            _ => return,
        }
        self.drop_review();
        self.price_draft();
    }

    /// The contacts are these now. What was sealed for another card of somebody goes, and the page
    /// says to look again.
    pub(super) fn set_people(&mut self, people: Vec<Person>) {
        let writes = &mut self.keys.nbk.write;
        writes.people = people;
        let sealed = writes.reviewed.as_ref().map(|r| &r.cards).or(writes.making.as_ref().map(|m| &m.cards));
        if sealed.is_some_and(|cards| writes.cards(cards.iter().map(|(contact, _)| *contact)) != *cards) {
            let on_review = self.view.ui.screen == Route::NbkReview;
            self.drop_review();
            if on_review {
                self.refuse_review(NbkRefused::LookAgain);
            } else if let Some(page) = &mut self.keys.nbk.write.page {
                page.refused = Some(NbkRefused::LookAgain);
            }
        }
        if let Some(page) = &mut self.keys.nbk.write.page {
            page.version += 1;
        }
        self.price_draft();
    }

    // --- the review ---

    /// Why the notebook takes no new note now.
    pub(super) fn notebook_waits(&self, number: u32, private_to_contacts: bool) -> Option<NbkRefused> {
        let nbk = &self.keys.nbk;
        match nbk.closed() {
            Some(NbkStatus::NotReadable { why: NbkNotReadable::Locked }) => return Some(NbkRefused::Locked),
            Some(_) => return Some(NbkRefused::LookAgain),
            None => {}
        }
        // Until the server answers, it is not known whether that one was sent.
        if nbk.write.is_sending() {
            return Some(NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure });
        }
        let page = &nbk.rows.get(&number)?.facts.page;
        if page.waiting.iter().any(|waiting| !waiting.sent) {
            return Some(NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure });
        }
        // What was lost is asked about, and not refused.
        page.waits_for.iter().filter(|waits| waits.why != NbkWhy::LostNotTold).find_map(|waits| match waits.stops {
            NbkStops::Everything => Some(NbkRefused::NotebookWaits { why: waits.why }),
            NbkStops::PrivateNotes if private_to_contacts => Some(NbkRefused::OwnCardsWait { why: waits.why }),
            NbkStops::PrivateNotes | NbkStops::UntilSeen | NbkStops::Nothing => None,
        })
    }

    fn cannot_review(&self, page: &Writing) -> Option<NbkRefused> {
        let nbk = &self.keys.nbk;
        let waits = self.notebook_waits(page.number, page.readers == NbkReaders::Contacts);
        waits.or_else(|| nbk.write.lacks(page)).or_else(|| match &page.priced {
            // Of the draft, or of the bitcoin of now. Everything else the review finds out.
            Some((version, Some(Err(why)))) if *version == page.version && (why.needs_a_change() || of_the_bitcoin(why)) => Some(why.clone()),
            _ => None,
        })
    }

    fn review_note(&mut self) {
        let writes = &self.keys.nbk.write;
        if writes.making.is_some() {
            return;
        }
        match self.view.ui.screen {
            Route::NbkWrite => {
                let Some(page) = &writes.page else { return };
                if page.ask != NbkAsk::Nothing || self.cannot_review(page).is_some() {
                    return;
                }
                let lost = self.keys.nbk.may_still_arrive(page.number);
                if !lost.is_empty() {
                    if let Some(page) = &mut self.keys.nbk.write.page {
                        // Nothing is signed before the answer.
                        (page.ask, page.asked, page.refused) = (NbkAsk::PayAgain, lost, None);
                    }
                    return;
                }
                self.sign_draft(Vec::new());
            }
            Route::NbkFaster => {
                let Some(raising) = &writes.raising else { return };
                // Only what the page shows, with the button on.
                let Some(fee) = raising.fee.filter(|_| self.faster_page(raising).is_some_and(|page| page.can_review)) else { return };
                let (number, id, rate) = (raising.number, raising.id, raising.rate);
                self.sign(number, Make::Faster(id), (fee.speed, rate), Vec::new());
            }
            _ => {}
        }
    }

    fn sign_draft(&mut self, agreed: Vec<Txid>) {
        let writes = &self.keys.nbk.write;
        if let Some(page) = &writes.page {
            let (number, draft, fee) = (page.number, writes.draft(page), (page.fee.speed, page.fee.rate(writes.rates)));
            self.sign(number, Make::Note(draft), fee, agreed);
        }
    }

    /// Asks a worker for the signed bytes and their page. Nothing leaves the device. Without a rate it is
    /// that of the server for the speed.
    fn sign(&mut self, number: u32, make: Make, (speed, rate): (NbkFeeSpeed, Option<FeeRate>), agreed: Vec<Txid>) {
        self.drop_review();
        let nbk = &mut self.keys.nbk;
        let Some(row) = nbk.rows.get(&number) else { return };
        // What the last one failed of can be over.
        if let Some(page) = &mut nbk.write.page {
            page.refused = None;
        }
        if let Some(raising) = &mut nbk.write.raising {
            raising.refused = None;
        }
        nbk.write.turn += 1;
        let turn = nbk.write.turn;
        let names = nbk.write.people.iter().filter_map(|p| Some((p.card.as_ref()?.mailbox_script(), p.name.clone()))).collect();
        let name = row.facts.row.name.clone();
        let knows_public = nbk.write.knows_public;
        nbk.says(|open| open.says_wanted(Wanted { turn, number, name, make, rate, speed, agreed, knows_public, names }));
        let from = self.view.ui.screen;
        let page = nbk.write.page.as_ref().filter(|_| from == Route::NbkWrite);
        let cards = nbk.write.cards(page.into_iter().flat_map(|page| page.to.iter().filter_map(|to| to.contact)));
        nbk.write.making = Some(Making { turn, number, from, cards });
        if self.base_url().is_none() {
            self.reviewed(turn, Err(NbkRefused::ServerMissing));
        } else if !self.keys.nbk.busy.contains(&Job::Review(number)) {
            self.look_at_notebooks(Job::Review(number));
        } // the one that runs goes on with this
    }

    /// The job ended. What came too late for it starts another one.
    pub(super) fn review_ended(&mut self, number: u32) {
        let nbk = &self.keys.nbk;
        let Some(turn) = nbk.write.making.as_ref().filter(|making| making.number == number).map(|making| making.turn) else { return };
        if nbk.open.as_ref().is_some_and(|open| open.0.has_wanted()) {
            self.look_at_notebooks(Job::Review(number));
        } else {
            self.reviewed(turn, Err(NbkRefused::ServerMissing));
        }
    }

    /// The answer of a worker. If the owner has gone on since, its bytes are dropped.
    pub(super) fn reviewed(&mut self, turn: u64, made: Result<Box<NbkReviewView>, NbkRefused>) {
        let writes = &mut self.keys.nbk.write;
        let Some(Making { number, from, cards, .. }) = writes.making.take_if(|making| making.turn == turn) else {
            if let Ok(page) = made {
                self.drop_bytes(page.number, turn);
            }
            return;
        };
        match made {
            Ok(page) => {
                writes.reviewed = Some(Reviewed { turn, number, cards, high_fee: None });
                self.view.nbk_review = page;
                if from != Route::NbkReview {
                    self.view.ui.return_screen = from;
                    self.view.ui.screen = Route::NbkReview;
                }
            }
            Err(why) => match from {
                Route::NbkWrite => {
                    if let Some(page) = &mut writes.page {
                        page.refused = Some(why);
                    }
                }
                Route::NbkFaster => {
                    if let Some(raising) = &mut writes.raising {
                        raising.refused = Some(why);
                    }
                }
                _ => self.refuse_review(why),
            },
        }
    }

    /// Nothing can be sent from the review page, and it says why.
    fn refuse_review(&mut self, why: NbkRefused) {
        let review = std::mem::take(&mut *self.view.nbk_review);
        let NbkReviewView { number, name, of, of_text, .. } = review;
        let own_node = self.keys.nbk.own_node();
        // Here its button would change nothing: the way on is back, where it is made again.
        let NbkNotice { title, text: body, .. } = refused_notice(&why, "", own_node);
        *self.view.nbk_review = NbkReviewView {
            number,
            name,
            of,
            of_text,
            refused_notice: NbkNotice { title, text: body, ..Default::default() },
            refused_short: refused_short(&why, "", own_node),
            refused: Some(why),
            back_button: text::back_button(self.view.ui.return_screen).into(),
            ..Default::default()
        };
        self.view.nbk_review.set_what(NbkWhat::Nothing);
    }

    /// What was signed or is being signed counts no more.
    fn drop_review(&mut self) {
        self.keys.nbk.write.making = None;
        if let Some(Reviewed { turn, number, .. }) = self.keys.nbk.write.reviewed.take() {
            *self.view.nbk_review = NbkReviewView::default();
            self.drop_bytes(number, turn);
        }
    }

    pub(super) fn drop_bytes(&self, number: u32, turn: u64) {
        self.beside("nbk-drop", move |open| open.drop_review(number, turn));
    }

    /// `work` on a thread of its own: it reads or writes on the disk. `false`: there is none.
    pub(super) fn beside(&self, name: &str, work: impl FnOnce(&Open) + Send + 'static) -> bool {
        let nbk = &self.keys.nbk;
        let Some(Unlocked(open)) = nbk.open.as_ref().filter(|_| nbk.ready) else { return false };
        let open = Arc::downgrade(open);
        let work = move || {
            if let Some(open) = open.upgrade() {
                work(&open);
            }
        };
        crate::app::pending::worker(name).spawn(work).is_ok()
    }

    /// Before every publish: a review lives as long as its page.
    /// `own_node`: of the server that the notebooks asked till now.
    pub(super) fn settle_writing(&mut self, own_node: bool) {
        let (writes, screen) = (&self.keys.nbk.write, self.view.ui.screen);
        let left = writes.making.as_ref().is_some_and(|making| making.from != screen);
        if left || (writes.reviewed.is_some() && screen != Route::NbkReview) {
            self.drop_review();
            self.keys.nbk.stale = true;
        }
        // The notebooks were closed: another server, or a lock.
        let writes = &self.keys.nbk.write;
        if writes.reviewed.is_none() && !self.view.nbk_review.id.is_empty() {
            *self.view.nbk_review = NbkReviewView::default();
        }
        if writes.sending.is_none() {
            end_sending(&mut self.view.nbk_sent, own_node);
        }
    }

    fn answer_note(&mut self, id: &str, ask: NbkAsk, answer: NbkAnswer) {
        match self.view.ui.screen {
            Route::NbkWrite if id.is_empty() => self.answer_draft(ask, answer),
            Route::NbkRecordCard if id.is_empty() => self.answer_beside_lost(ask, answer),
            Route::NbkClose | Route::NbkReceivedSats if id.is_empty() => self.answer_step(ask, answer),
            screen @ (Route::NbkReview | Route::NbkStepReview) => {
                let step = &mut self.view.nbk_step_review;
                let is_step = screen == Route::NbkStepReview;
                let review = if is_step { &mut step.review } else { &mut *self.view.nbk_review };
                if review.id != id || review.question.ask != ask || ask == NbkAsk::Nothing {
                    return;
                }
                match answer {
                    NbkAnswer::Understood if ask == NbkAsk::FirstPublicNote => {
                        review.question = high_fee(review);
                        review.can_send = review.may_send();
                        self.keys.nbk.write.knows_public = true;
                    }
                    NbkAnswer::Understood if ask == NbkAsk::HighFee => {
                        review.question = NbkQuestion::default();
                        review.can_send = review.may_send();
                        if is_step {
                            self.keys.nbk.cards.agrees_to_high_fee(id_of(id));
                        } else if let Some(reviewed) = &mut self.keys.nbk.write.reviewed {
                            reviewed.high_fee = id_of(id);
                        }
                    }
                    NbkAnswer::NotNow => {
                        self.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {});
                    }
                    _ => {}
                }
                let step = &mut self.view.nbk_step_review;
                step.can_send = step.may_send();
            }
            _ => {}
        }
    }

    fn answer_draft(&mut self, ask: NbkAsk, answer: NbkAnswer) {
        let writes = &mut self.keys.nbk.write;
        let Some(mut page) = writes.page.take_if(|page| page.ask == ask && ask != NbkAsk::Nothing) else { return };
        let without = writes.without_card(&page);
        let mut pays = false;
        match (ask, answer) {
            (_, NbkAnswer::NotNow) => page.ask = NbkAsk::Nothing,
            (NbkAsk::NoLongerPrivate, NbkAnswer::KeepPrivate) => {
                let keys: Vec<String> = without.iter().map(|i| page.to[*i].key.clone()).collect();
                page.remove(|to| keys.contains(&to.key));
                (page.ask, page.wants_private) = (NbkAsk::Nothing, true);
            }
            (NbkAsk::NoLongerPrivate, NbkAnswer::MakePublic) => {
                page.make_public();
                page.ask = NbkAsk::Nothing;
            }
            (NbkAsk::PayAgain, NbkAnswer::PayAgain) => (page.ask, pays) = (NbkAsk::Nothing, true),
            _ => {}
        }
        page.version += 1;
        let agreed = std::mem::take(&mut page.asked);
        writes.page = Some(page);
        if pays && self.keys.nbk.write.page.as_ref().is_some_and(|page| self.cannot_review(page).is_none()) {
            self.sign_draft(agreed);
        } else {
            self.price_draft();
        }
    }

    // --- sending ---

    /// Sends the review that is on the page, once. Every other id, and every question that is still
    /// open, does nothing.
    fn send_note(&mut self, id: &str) {
        let review = &self.view.nbk_review;
        if self.view.ui.screen != Route::NbkReview || !review.can_send || !review.may_send() || review.id != id {
            return;
        }
        let Some(Reviewed { turn, number, cards, high_fee }) = self.keys.nbk.write.reviewed.take() else { return };
        let writes = &self.keys.nbk.write;
        let same_cards = writes.cards(cards.iter().map(|(contact, _)| *contact)) == cards;
        let Some(url) = self.base_url().filter(|_| same_cards) else {
            self.drop_bytes(number, turn);
            self.refuse_review(if same_cards { NbkRefused::ServerMissing } else { NbkRefused::LookAgain });
            return;
        };
        let review = std::mem::take(&mut *self.view.nbk_review);
        self.give_to_server(url, (number, turn), &review, high_fee, false);
    }

    /// What `review` was made of goes out, once. The page after sending says how it ended. `high_fee`:
    /// the transaction whose high fee the owner said yes to.
    pub(super) fn give_to_server(&mut self, url: String, (number, turn): (u32, u64), review: &NbkReviewView, high_fee: Option<Txid>, is_step: bool) {
        let (id, network) = (review.id.as_str(), self.network);
        let (title, body, _) = text::sending(NbkSending::Sending);
        self.view.nbk_sent = NbkSentView {
            number,
            name: review.name.clone(),
            id: id.into(),
            what: sent(&review.what),
            what_line: if is_step { String::new() } else { sent_line(review) },
            paid: paid(review),
            state: NbkSending::Sending,
            title: title.into(),
            text: body.into(),
            ..Default::default()
        };
        self.view.ui.screen = Route::NbkSent;
        let writes = &mut self.keys.nbk.write;
        let draft = writes.page.take_if(|_| !is_step && review.of == NbkReviewOf::NewNote);
        if draft.is_some() {
            self.view.nbk_write = NbkWriteView::default(); // the client empties its fields
        }
        writes.sending = Some(Sending { number, id: id.into(), draft, is_step });

        let login = self.core_rpc_login_source(network);
        let own_node = core_node_key(&url).is_some();
        let sends = id.to_string();
        // What was seen until now can lack it, whatever becomes of it.
        let sending = self.keys.nbk.sendings.starts(&self.poster);
        self.keys.nbk.stale = true;
        let started = self.beside("nbk-send", move |open| {
            let _busy = NetOpGuard::new(open.poster.clone());
            // Before anything is saved: without a server there is nothing to be unsure of.
            match open_client(&url, network, login.creds_for(&url)) {
                Ok(net) => {
                    let watch = |_: &[&Notebook]| Ok(());
                    let (searches, height) = (|| super::node_searches(&net), || super::complete_height(&net));
                    let server = Server {
                        net: &net, watch: &watch, searches: &searches, height: &height,
                        searched_whole: &|_| Ok(false), no_index: &|| None, own_node, chosen: false,
                    };
                    open.send(&server, number, turn, &sends, high_fee, sending);
                }
                Err(_) => {
                    open.drop_review(number, turn);
                    open.not_sent(&sends, NbkRefused::ServerMissing);
                }
            }
        });
        if !started {
            self.not_sent(id, NbkRefused::ProgramError);
        }
    }

    /// The book did not take it, so nothing went out. The draft is there again.
    pub(super) fn not_sent(&mut self, id: &str, why: NbkRefused) {
        let writes = &mut self.keys.nbk.write;
        let Some(Sending { number, draft, is_step, .. }) = writes.sending.take_if(|sending| sending.id == id) else { return };
        if is_step {
            self.view.nbk_sent = NbkSentView::default();
            return self.step_not_sent(why);
        }
        if writes.page.is_none() {
            writes.page = draft;
        }
        let NbkSentView { name, .. } = std::mem::take(&mut self.view.nbk_sent);
        if self.view.ui.screen == Route::NbkSent {
            self.view.ui.screen = Route::NbkReview;
        }
        *self.view.nbk_review = NbkReviewView { number, name, ..Default::default() };
        self.refuse_review(why);
    }

    /// What the server answered.
    pub(super) fn sent(&mut self, id: &str, state: NbkSending) {
        let own_node = self.keys.nbk.own_node();
        let writes = &mut self.keys.nbk.write;
        if writes.sending.take_if(|sending| sending.id == id).is_some() && self.view.nbk_sent.id == id {
            set_sent(&mut self.view.nbk_sent, state, false, own_node);
        }
    }

    /// A look at the notebook says more of what was sent than the answer to it.
    pub(super) fn follow_sent(&mut self, number: u32) {
        let own_node = self.keys.nbk.own_node();
        let page = &mut self.view.nbk_sent;
        let followed = matches!(page.state, NbkSending::Taken | NbkSending::NotSure | NbkSending::ServerRefused);
        let Some(row) = self.keys.nbk.rows.get(&number) else { return };
        // This very one, and not another version of it.
        let (facts, there) = (&row.facts.page, row.facts.there.contains(&page.id));
        if !followed || page.number != number || facts.lost.iter().any(|lost| lost.id == page.id) {
            return;
        }
        let offer = facts.waiting.iter().find(|waiting| waiting.id == page.id).map_or(NbkOffer::Nothing, |waiting| waiting.offer);
        match () {
            () if there => set_sent(page, NbkSending::Taken, offer == NbkOffer::Faster, own_node),
            () if page.state == NbkSending::Taken => set_sent(page, NbkSending::NotSure, false, own_node),
            () => {}
        }
        // Where the notebook does not offer it, it would do nothing.
        let again = if offer == NbkOffer::SendAgain { text::sending(page.state).2 } else { "" };
        page.again_button = again.into();
    }

    fn send_again(&mut self, id: &str) {
        let nbk = &self.keys.nbk;
        let offered = |page: &NbkView| page.waiting.iter().any(|w| w.id == id && w.offer == NbkOffer::SendAgain);
        let Some((number, id)) = nbk.shows(offered).zip(id_of(id)).filter(|_| nbk.write.making.is_none() && nbk.write.sending.is_none()) else { return };
        if !matches!(self.view.ui.screen, Route::NbkNotebook | Route::NbkSent) {
            return;
        }
        let name = nbk.rows.get(&number).map_or(String::new(), |row| row.facts.row.name.clone());
        let of = NbkReviewOf::SendAgain { id: super::super::nbk_facts::id_text(&id) };
        self.drop_review();
        *self.view.nbk_review = NbkReviewView { number, name, of_text: text::of_text(&of), of, ..Default::default() };
        self.view.nbk_review.set_what(NbkWhat::Nothing);
        (self.view.ui.return_screen, self.view.ui.screen) = (Route::NbkNotebook, Route::NbkReview);
        let speed = NbkFeeSpeed::default();
        let rate = Fee { speed, per_kvb: None }.rate(self.keys.nbk.write.rates);
        self.sign(number, Make::Again(id), (speed, rate), Vec::new());
    }

    // --- a higher fee ---

    fn open_faster(&mut self, id: &str) {
        let offered = |page: &NbkView| page.waiting.iter().any(|w| w.id == id && w.offer == NbkOffer::Faster);
        let Some((number, id)) = self.keys.nbk.shows(offered).zip(id_of(id)) else { return };
        if !matches!(self.view.ui.screen, Route::NbkNotebook | Route::NbkSent) {
            return;
        }
        self.drop_review();
        self.keys.nbk.write.raising = Some(Raising { number, id, fee: None, rate: None, before: None, asking: None, refused: None });
        self.view.ui.screen = Route::NbkFaster;
        self.look_at_notebooks(Job::Write(number));
        self.ask_before();
    }

    fn ask_before(&mut self) {
        let Some((turn, number, id)) = self.keys.nbk.write.next_before() else { return };
        if !self.beside("nbk-before", move |open| open.says_before(turn, open.before(number, id))) {
            self.before(turn, None);
        }
    }

    /// The answer to the last question. Every earlier one is about what was seen before it.
    pub(super) fn before(&mut self, turn: u64, before: Option<Result<Before, NbkRefused>>) {
        if let Some(raising) = self.keys.nbk.write.raising.as_mut().filter(|raising| raising.asking == Some(turn)) {
            raising.asking = None;
            raising.before = before.or(raising.before.take());
        }
    }

    // --- what it would cost ---

    /// A look ended or the server said its fees: what is on the page can be priced now.
    pub(super) fn can_price(&mut self, rates: Option<Rates>) {
        let writes = &mut self.keys.nbk.write;
        writes.rates = rates.or(writes.rates);
        if let Some(page) = &mut writes.page {
            page.version += 1; // the same draft, and the estimate before is old
        }
        self.ask_before();
        self.price_draft();
    }

    /// Asks for an estimate of the draft as it is now, unless one runs: that one is followed by this.
    fn price_draft(&mut self) {
        let writes = &self.keys.nbk.write;
        let Some(page) = writes.page.as_ref().filter(|_| !writes.pricing) else { return };
        let (number, version, draft) = (page.number, page.version, writes.draft(page));
        let Some(rate) = page.fee.rate(writes.rates).filter(|_| page.ask == NbkAsk::Nothing && writes.lacks(page).is_none()) else { return };
        self.keys.nbk.write.pricing = self.beside("nbk-price", move |open| open.says_price(version, open.price(number, &draft, rate)));
    }

    pub(super) fn priced(&mut self, version: u64, priced: Option<Result<Priced, NbkRefused>>) {
        self.keys.nbk.write.pricing = false;
        if let Some(page) = &mut self.keys.nbk.write.page {
            let is_old = page.version != version;
            page.priced = Some((version, priced));
            if is_old {
                self.price_draft();
            }
        }
    }

    // --- the pages ---

    /// The notebooks are open again. After a lock the page starts anew: nothing typed was kept. No
    /// server is asked, so the cost is not known before the owner asks for something.
    pub(super) fn write_again(&mut self) {
        match self.view.ui.screen {
            // After another server with the draft of before.
            Route::NbkWrite => {
                self.show_writing();
            }
            Route::NbkReview | Route::NbkFaster if self.keys.nbk.write.reviewed.is_none() => {
                self.view.ui.screen = Route::NbkNotebook;
            }
            _ => {}
        }
    }

    pub(super) fn paint_writing(&mut self) {
        let asks = self.asks_for_rates();
        let writes = &mut self.keys.nbk.write;
        if let Some(raising) = writes.raising.as_mut().filter(|_| !asks) {
            raising.hold(writes.rates);
        }
        let writes = &self.keys.nbk.write;
        let page = writes.page.as_ref().and_then(|page| self.write_page(page));
        let faster = writes.raising.as_ref().and_then(|raising| self.faster_page(raising));
        if let Some(page) = page {
            self.view.nbk_write = page;
        }
        if let Some(faster) = faster {
            *self.view.nbk_faster = faster;
        }
    }

    fn write_page(&self, page: &Writing) -> Option<NbkWriteView> {
        let writes = &self.keys.nbk.write;
        let row = self.keys.nbk.rows.get(&page.number)?;
        let facts = &row.facts.page;
        let priced = page.priced.as_ref().and_then(|(_, priced)| priced.as_ref()).and_then(|priced| priced.as_ref().ok());
        let used = |i: usize| priced.is_some_and(|priced| priced.used.len() == page.to.len() && priced.used[i]);
        let recipients: Vec<NbkRecipient> = page.to.iter().enumerate().map(|(i, to)| {
            let person = writes.person(to.contact);
            let card = person.map_or(NbkHasCard::No, Person::has_card);
            let card_text = if person.is_some_and(|person| person.to_ask) { text::ASK_FOR_NEW_CARD } else { text::recipient_card(card) };
            NbkRecipient {
                key: to.key.clone(),
                person: person.map(|person| NbkPerson { contact: person.number, name: person.name.clone() }),
                line: to.line.clone(),
                card,
                sats: to.sats,
                used_before: used(i),
                card_text: card_text.into(),
            }
        }).collect();
        let lines = |card: Option<NbkHasCard>| -> Vec<String> {
            recipients.iter().filter(|r| card.is_none_or(|card| r.card == card)).map(|r| r.line.clone()).collect()
        };
        let (names, without, not_compared) = (lines(None), lines(Some(NbkHasCard::No)), lines(Some(NbkHasCard::HasToBeCompared)));
        let unlocked = [without.clone(), not_compared].concat();
        let (to_ask, to_compare): (Vec<_>, Vec<_>) = page.to.iter()
            .filter_map(|to| writes.person(to.contact)).filter(|person| person.to_compare)
            .partition(|person| person.to_ask);
        let [to_ask, to_compare] = [to_ask, to_compare].map(|all| all.iter().map(|person| person.name.clone()).collect::<Vec<_>>());
        let theirs = page.to.iter().map(|to| to.sats).fold(0, u64::saturating_add);
        let fee = priced.map(|priced| priced.fee);
        let rate = page.fee.rate(writes.rates).map(|rate| rate.fee(1_000));
        let mut costs = text::costs(fee, rate, &names, Some(theirs), fee.map(|fee| fee.saturating_add(theirs)), facts.sats);
        let card = priced.and_then(|priced| priced.card).filter(|_| page.readers == NbkReaders::Contacts);
        let bring_card = match card {
            // Also without an estimate: the owner can take back what they chose.
            None if page.brings_card && page.readers == NbkReaders::Contacts => NbkBringCard::Chosen { extra: None },
            None => NbkBringCard::NotOffered,
            Some(extra) if page.brings_card => NbkBringCard::Chosen { extra },
            Some(extra) => NbkBringCard::Offered { extra },
        };
        text::card_in_the_fee(&mut costs, bring_card);
        let mut warnings = Vec::new();
        if rate.is_some_and(|rate| rate >= text::HIGH_FEE_PER_KVB) {
            warnings.push(text::high_fee_to_change());
        }
        for (n, r) in (0..).zip(&recipients).filter(|(_, r)| r.used_before) {
            warnings.push(text::warning(NbkWarn::AddressUsedBefore { recipient: n }, &r.line));
        }
        let making = writes.making.as_ref().is_some_and(|making| making.from == Route::NbkWrite);
        let blocked = self.cannot_review(page);
        let can_review = blocked.is_none() && !making && page.ask == NbkAsk::Nothing;
        // Also why the last one failed, if it can be asked for again.
        let refused = blocked.or_else(|| page.refused.clone());
        // Whose card has to be compared first, and whether there is a new one yet.
        let compares_first = match &refused {
            Some(NbkRefused::NoContactCard { recipient }) => page.to.get(*recipient as usize).and_then(|to| writes.person(to.contact)),
            _ => None,
        }.filter(|person| person.to_compare).map(|person| person.to_ask);
        let about = match &refused {
            Some(NbkRefused::NoContactCard { recipient } | NbkRefused::TooLittle { recipient, .. }) => {
                names.get(*recipient as usize).cloned().unwrap_or_default()
            }
            _ => String::new(),
        };
        let own_node = self.keys.nbk.own_node();
        let state = page.password_state();
        let mut view = NbkWriteView {
            number: page.number,
            name: row.facts.row.name.clone(),
            readers_line: text::readers_line(page.readers, &names, &unlocked),
            readers_detail: text::readers_detail(page.readers, &without, &to_compare, &to_ask),
            recipients,
            fields: NbkFields::Typing,
            text: page.text.clone(),
            password_state: state,
            password: page.password.clone(),
            password_again: page.again.clone(),
            password_cost: page.password_cost,
            password_text: text::password_text(state).into(),
            bring_card,
            bring_card_text: text::bring_card_text(bring_card),
            fee_speed: page.fee.speed,
            cost_line: text::cost_line(&costs),
            cost_detail: text::cost_detail(&costs, &names),
            costs,
            warnings,
            review_button: if making { text::PREPARING } else { text::review_button(page.readers) }.into(),
            can_review,
            refused_notice: match (&refused, compares_first) {
                (Some(_), Some(to_ask)) => text::compare_first(&about, to_ask),
                (Some(why), None) => refused_notice(why, &about, own_node),
                (None, _) => NbkNotice::default(),
            },
            refused_short: match (&refused, compares_first) {
                (Some(_), Some(to_ask)) => text::compare_first_short(&about, to_ask),
                (Some(why), None) => refused_short(why, &about, own_node),
                (None, _) => String::new(),
            },
            refused,
            private_off: text::private_off(&without, &to_compare, &to_ask),
            address_refused: page.addresses_refused.clone(),
            speed_rates: SPEEDS.into_iter().filter_map(|speed| {
                let rate = Fee { speed, per_kvb: None }.rate(writes.rates)?;
                Some(NbkSpeedRate { speed, per_kvb: rate.fee(1_000) })
            }).collect(),
            question: text::question(page.ask, &unlocked),
            ..Default::default()
        };
        view.set_readers(page.readers);
        Some(view)
    }

    /// The first answer about the fees is on its way. The page "Speed up" waits for it, so that it does not
    /// begin with a fee that the owner has to type.
    fn asks_for_rates(&self) -> bool {
        let nbk = &self.keys.nbk;
        let number = nbk.write.raising.as_ref().map(|raising| raising.number);
        nbk.write.rates.is_none() && number.is_some_and(|number| nbk.busy.contains(&Job::Write(number)))
    }

    fn faster_page(&self, raising: &Raising) -> Option<NbkFasterView> {
        let writes = &self.keys.nbk.write;
        let row = self.keys.nbk.rows.get(&raising.number)?;
        let id = super::super::nbk_facts::id_text(&raising.id);
        let waiting = row.facts.page.waiting.iter().find(|waiting| waiting.id == id);
        let paid = waiting.map_or(&[][..], |waiting| &waiting.paid);
        let names: Vec<String> = paid.iter().map(|paid| paid.person.as_ref().map_or_else(|| short(&paid.address), |p| p.name.clone())).collect();
        let theirs = paid.iter().map(|paid| paid.sats).sum::<u64>();
        let is_early = raising.fee.is_none() && self.asks_for_rates();
        let before = raising.before.as_ref().and_then(|before| before.as_ref().ok()).filter(|_| !is_early);
        let chosen = raising.chosen(writes.rates);
        let rate = if raising.fee.is_some() { raising.rate } else { chosen.rate(writes.rates).filter(|_| !is_early) };
        let speeds = if is_early { Vec::new() } else { raising.speeds(writes.rates) };
        // The same bytes with another number in them.
        let fee = before.zip(rate).map(|(before, rate)| rate.fee(before.fee.saturating_mul(1_000) / before.rate.max(1)));
        let has = before.zip(row.facts.page.sats).map(|(before, sats)| sats + before.fee + theirs);
        let blocked = self.notebook_waits(raising.number, false).or_else(|| raising.cannot_review(chosen, rate)).or_else(|| {
            waiting.is_none().then_some(NbkRefused::LookAgain)
        });
        let making = writes.making.as_ref().is_some_and(|making| making.from == Route::NbkFaster);
        let can_review = blocked.is_none() && !making && before.is_some() && rate.is_some();
        let not_known = raising.before.as_ref().and_then(|before| before.as_ref().err());
        let refused = blocked.or_else(|| raising.refused.clone()).or_else(|| not_known.cloned());
        let high = rate.is_some_and(|rate| rate.fee(1_000) >= text::HIGH_FEE_PER_KVB);
        let own_node = self.keys.nbk.own_node();
        let what_line = |waiting: &NbkWaiting| match waiting.what {
            NbkSent::ToContacts { .. } if !names.is_empty() => text::private_note_to(&names),
            _ => waiting.what_line.clone(),
        };
        let about = NbkFasterView {
            number: raising.number,
            name: row.facts.row.name.clone(),
            id,
            what: waiting.map(|waiting| waiting.what),
            what_line: waiting.map_or(String::new(), what_line),
            refused_notice: refused.as_ref().map(|why| refused_notice(why, "", own_node)).unwrap_or_default(),
            refused_short: refused.as_ref().map(|why| refused_short(why, "", own_node)).unwrap_or_default(),
            ..Default::default()
        };
        // No fee helps: it waits no more, or it is none that can be raised.
        if waiting.is_none() || refused.as_ref().is_some_and(is_final) {
            return Some(NbkFasterView { refused, back_button: text::BACK_TO_NOTEBOOK.into(), ..about });
        }
        Some(NbkFasterView {
            old_fee: before.map(|before| before.fee),
            old_fee_per_kvb: before.map(|before| before.rate),
            least_per_kvb: before.map(|before| before.least),
            fee_speed: chosen.speed,
            speed_rates: speeds.iter().filter_map(|speed| raising.speed_rate(*speed, writes.rates)).collect(),
            speeds,
            fee_hint: before.map_or(String::new(), |before| text::fee_hint(before.least, before.rate)),
            costs_title: text::new_cost(fee, before.map(|before| before.fee)),
            costs: text::costs(fee, rate.map(|rate| rate.fee(1_000)), &names, Some(theirs), fee.map(|fee| fee + theirs), has),
            same_text: text::ONLY_THE_FEE.into(),
            warnings: if high { vec![text::warning(NbkWarn::HighFee, "")] } else { Vec::new() },
            review_button: if making { text::PREPARING } else { text::REVIEW_FEE }.into(),
            can_review,
            refused,
            ..about
        })
    }
}

/// Of raising a fee: another fee does not help, and neither does another try on the same page.
fn is_final(why: &NbkRefused) -> bool {
    why.needs_a_change() && !matches!(why, NbkRefused::FeeTooLow { .. })
}

impl Raising {
    /// Each speed that is enough to take the place of the one before, and the owner's own rate.
    fn speeds(&self, rates: Option<Rates>) -> Vec<NbkFeeSpeed> {
        let Some(Ok(before)) = &self.before else { return Vec::new() };
        let enough = |speed: &NbkFeeSpeed| self.speed_rate(*speed, rates).is_some_and(|of| of.per_kvb >= before.least);
        let mut all: Vec<_> = SPEEDS.into_iter().filter(enough).collect();
        all.push(NbkFeeSpeed::Custom);
        all
    }

    /// The speed that is chosen has the rate that it had then. `None`: not known, or an own rate.
    fn speed_rate(&self, speed: NbkFeeSpeed, rates: Option<Rates>) -> Option<NbkSpeedRate> {
        let is_chosen = self.fee.is_some_and(|fee| fee.speed == speed);
        let rate = if is_chosen { self.rate } else { Fee { speed, per_kvb: None }.rate(rates) };
        rate.filter(|_| speed != NbkFeeSpeed::Custom).map(|rate| NbkSpeedRate { speed, per_kvb: rate.fee(1_000) })
    }

    /// The page has a fee to show now: it is the chosen one until the owner chooses another.
    fn hold(&mut self, rates: Option<Rates>) {
        if self.fee.is_none() && matches!(self.before, Some(Ok(_))) {
            let fee = self.chosen(rates);
            if let Some(rate) = fee.rate(rates) {
                (self.fee, self.rate) = (Some(fee), Some(rate));
            }
        }
    }

    /// Until the owner chooses, it is the first speed that is enough. Without one it is the least rate
    /// that is, in the field of an own one.
    fn chosen(&self, rates: Option<Rates>) -> Fee {
        self.fee.unwrap_or_else(|| {
            let least = self.before.as_ref().and_then(|before| before.as_ref().ok()).map(|before| before.least);
            match self.speeds(rates).first() {
                Some(NbkFeeSpeed::Custom) => Fee { speed: NbkFeeSpeed::Custom, per_kvb: least },
                Some(speed) => Fee { speed: *speed, per_kvb: None },
                None => Fee::default(),
            }
        })
    }

    fn cannot_review(&self, fee: Fee, rate: Option<FeeRate>) -> Option<NbkRefused> {
        if let Some(why) = self.refused.as_ref().filter(|why| why.needs_a_change()) {
            return Some(why.clone());
        }
        match (&self.before, rate) {
            (Some(Err(why)), _) if why.needs_a_change() => Some(why.clone()),
            (Some(Ok(before)), Some(rate)) if rate.fee(1_000) < before.least => Some(NbkRefused::FeeTooLow { least: before.least }),
            // Also when it is less than any node takes: what is enough here is more than that.
            (Some(Ok(before)), None) if matches!(fee.refused(), Some(NbkRefused::FeeTooLow { .. })) => {
                Some(NbkRefused::FeeTooLow { least: before.least.max(LEAST_RATE) })
            }
            _ => fee.refused(),
        }
    }
}

/// Why something cannot be done. A text about somebody stays: a name is no server.
pub(super) fn refused_notice(why: &NbkRefused, about: &str, own_node: bool) -> NbkNotice {
    let notice = text::refused(why, about);
    if about.is_empty() { notice_names_server(notice, own_node) } else { notice }
}

/// The same in one line, beside the button.
pub(super) fn refused_short(why: &NbkRefused, about: &str, own_node: bool) -> String {
    let short = text::refused_short(why, about);
    if about.is_empty() { name_server(&short, own_node) } else { short }
}

/// What the page after sending says.
fn set_sent(page: &mut NbkSentView, state: NbkSending, faster: bool, own_node: bool) {
    let (title, body, again) = match page.what {
        Some(NbkSent::Payment | NbkSent::End) => text::sending_step(state),
        _ => text::sending(state),
    };
    page.state = state;
    (page.title, page.text, page.again_button) = (name_server(title, own_node), name_server(body, own_node), again.into());
    page.faster_button = if faster { text::SPEED_UP.into() } else { String::new() };
}

/// Whom it went to is gone, and what was being sent is not known any more.
pub(super) fn lock_sent(page: &mut NbkSentView, own_node: bool) {
    page.paid.clear();
    page.what_line.clear();
    end_sending(page, own_node);
}

/// Nobody hears the answer any more.
fn end_sending(page: &mut NbkSentView, own_node: bool) {
    if page.state == NbkSending::Sending {
        set_sent(page, NbkSending::NotSure, false, own_node);
    }
}

// Last in the file, as in nbk_work.rs.
#[cfg(test)]
impl Writes {
    pub fn is_pricing(&self) -> bool {
        self.pricing
    }

    /// The answer to the last question about what the note cost is not there yet.
    pub fn asks_before(&self) -> bool {
        self.raising.as_ref().is_some_and(|raising| raising.asking.is_some())
    }

    /// No server said what a fee is, and the owner has chosen none.
    pub fn forgets_rates(&mut self) {
        self.rates = None;
        let raising = self.raising.as_mut().expect("the page is open");
        (raising.fee, raising.rate) = (None, None);
    }

    /// The page "Speed up" has not heard yet what the note cost.
    pub fn forgets_what_it_cost(&mut self) {
        self.raising.as_mut().expect("the page is open").before = None;
    }

    /// Something is on its way to the server.
    pub fn now_sends(&mut self, id: &str) {
        self.sending = Some(Sending { number: 0, id: id.into(), draft: None, is_step: false });
    }

    /// The last review was refused.
    pub fn refuses(&mut self, why: NbkRefused) {
        self.page.as_mut().expect("the page is open").refused = Some(why);
    }
}

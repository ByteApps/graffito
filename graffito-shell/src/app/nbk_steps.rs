//! The end of a notebook and the sats that came with notes, on the workers' side: what a step would
//! do, and the signed bytes of it. The steps are the engine's ([`app_core::notebook_pay`]); this
//! only says which one comes next.
//!
//! An estimate signs nothing and reserves nothing. What was signed stays in the notebook as
//! [`Ready`](super::send::Ready) and goes out in [`Open::send`], like a note: after the owner saw
//! it, and with their own answers to what the engine asks.

use app_core::notebook_account::RECEIVE;
use app_core::notebook_confirm::Role;
use app_core::notebook_pay::{self as engine, Estimate, Moving, WhyStays};
use app_core::notebook_send::{Prepared, Refusal, Writer};
use app_core::notes_core::note_format::build::FeeRate;
use app_core::notes_core::note_format::BuildError;

use super::super::nbk_review::{n, page, refused, stays, Beside};
use super::acts::good_book;
use super::own::Made;
use super::send::{drop_ready, not_agreed, rates, why_not, with_writer, Ready};
use super::*;
use crate::view::{NbkReviewOf, NbkStays};

/// Who gets what is left of a notebook that is closed.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::app) enum RestTo {
    /// Another one of the owner, on the address that it shows for "Add bitcoin".
    Notebook(u32),
    Script(Vec<u8>),
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::app) enum Goal {
    Close(RestTo),
    /// The sats on the mailboxes go to the rest of the notebook.
    MoveReceived,
}

/// What the owner wants, exactly as the page showed it. No `Debug`.
pub(in crate::app) struct StepWanted {
    pub turn: u64,
    pub number: u32,
    pub notebook: String,
    pub goal: Goal,
    /// The lost ones beside which the owner said yes to paying.
    pub agreed: Vec<Txid>,
}

/// What the engine says of a step before it is signed.
#[derive(Default)]
pub(in crate::app) struct Estimated {
    /// The coins that it spends, and what they have. 0: there is nothing to do.
    pub coins: u32,
    pub spent: u64,
    pub fee: u64,
    pub arrives: u64,
    pub more: u32,
    pub stays: NbkStays,
    /// Those of them that are worth less than it costs to move them, and their sum.
    pub small: (u32, u64),
    /// Bitcoin that waits for a block and so stays.
    pub unconfirmed: bool,
    /// What a waiting transaction of this notebook holds.
    pub being_spent: Option<u64>,
}

impl Estimated {
    fn of(said: &Estimate) -> Self {
        let small = said.stays.of(|why| matches!(why, WhyStays::TooSmall | WhyStays::TooMany));
        let being_spent = said.stays.of(|why| why == WhyStays::BeingSpent);
        Estimated {
            coins: n(said.spends.len()),
            spent: said.spent(),
            fee: said.fee,
            arrives: said.arrives,
            more: n(said.more),
            stays: stays(&said.stays),
            small: (n(small.0), small.1),
            unconfirmed: said.stays.of(|why| why == WhyStays::NotInABlock).0 > 0,
            being_spent: Some(being_spent.1).filter(|_| being_spent.0 > 0),
        }
    }
}

type Step = Result<Prepared, Refusal>;

/// The next step to the end: the end itself, unless the engine wants another one first.
fn next_to_the_end<T: Transport>(from: &Writer<'_, T>, book: &mut Book, rest_to: &[u8], rate: FeeRate) -> Step {
    match engine::end(from, book, &[], rest_to, rate) {
        Err(Refusal::JoinFirst) => match engine::join_before_end(from, book, rate)? {
            Moving::Next(join) => Ok(*join),
            Moving::Nothing(_) => Err(Refusal::JoinFirst),
        },
        Err(Refusal::PayToNotebookFirst(coin)) => engine::pay_to_notebook(from, book, &coin.outpoint, rate),
        made => made,
    }
}

/// In the words of the two pages.
fn why_no_step(why: &Refusal, goal: &Goal) -> NbkRefused {
    match (why, goal) {
        // It lies on a mailbox, and only another transaction of the notebook moves it on.
        (Refusal::Build(BuildError::NewestCoin(_)), Goal::MoveReceived) => NbkRefused::BitcoinNotReady,
        _ => refused(why),
    }
}

impl Open {
    /// For the [`Job::Step`] that comes next. Nothing is signed for it.
    pub fn says_estimate(&self, wanted: StepWanted) {
        self.says().estimate = Some(wanted);
    }

    /// The same, to be signed for the owner to look at.
    pub fn says_step(&self, wanted: StepWanted) {
        let mut said = self.says();
        (said.estimate, said.step) = (None, Some(wanted));
    }

    fn next_step(&self) -> Option<StepWanted> {
        self.says().step.take()
    }

    fn next_estimate(&self) -> Option<StepWanted> {
        self.says().estimate.take()
    }

    pub(super) fn steps(&self, server: &Server<'_>) -> Result<(), Trouble> {
        loop {
            if let Some(wanted) = self.next_step() {
                let made = as_said(self.make_step(server, &wanted))?;
                println!("cb: nbk step review ok={}", made.is_ok());
                self.say(News::StepReviewed(wanted.turn, made.map(Box::new)));
            } else if let Some(wanted) = self.next_estimate() {
                let said = as_said(self.estimate(server, &wanted))?;
                println!("cb: nbk step estimate ok={}", said.is_ok());
                self.say(News::Estimated(wanted.turn, said.map(Box::new)));
            } else {
                return Ok(());
            }
        }
    }

    pub(super) fn no_steps(&self, why: &Trouble) {
        let Some(why) = why_not(why) else { return };
        if let Some(wanted) = self.next_step() {
            self.say(News::StepReviewed(wanted.turn, Err(why.clone())));
        }
        if let Some(wanted) = self.next_estimate() {
            self.say(News::Estimated(wanted.turn, Err(why)));
        }
    }

    /// Where the rest goes. `gives`: the other notebook hands out its address, and has that in its
    /// book before anything is signed. An estimate does without: all its addresses cost the same.
    fn rest_to(&self, number: u32, to: &RestTo, gives: bool) -> Result<Result<Vec<u8>, NbkRefused>, Trouble> {
        match to {
            RestTo::Notebook(other) if *other == number => Ok(Err(NbkRefused::Recipients)),
            RestTo::Notebook(other) => self.with_held(*other, |held| {
                let (keys, book) = good_book(held)?;
                let index = if gives { book.top_up(keys)?.index } else { 1 };
                let address = keys.notebook().address(RECEIVE, index).map_err(StoreError::Addresses)?;
                Ok(Ok(address.spk))
            }),
            // The engine refuses the addresses of this notebook. What lies on a mailbox of another one
            // would look like it came with a note.
            RestTo::Script(script) => {
                let material = self.material()?;
                let numbers: Vec<u32> = self.vault()?.index.notebooks.iter().map(|row| row.number).collect();
                for other in numbers.into_iter().filter(|other| *other != number) {
                    self.go_on()?;
                    let other = Notebook::from_key(&material, self.about.network, other).map_err(|_| Trouble::Over)?;
                    if other.is_mailbox(script) {
                        return Ok(Err(NbkRefused::Recipients));
                    }
                }
                Ok(Ok(script.clone()))
            }
        }
    }

    /// `None`: the server names no fee that can be.
    pub(super) fn rate_now(&self, server: &Server<'_>) -> Result<Option<FeeRate>, Trouble> {
        let [_, normal, _] = rates(&self.net(server).fee_rates().map_err(|why| self.failed(why))?);
        Ok(FeeRate::per_kvb(normal))
    }

    fn estimate(&self, server: &Server<'_>, wanted: &StepWanted) -> Result<Result<Estimated, NbkRefused>, Trouble> {
        let number = wanted.number;
        let closes = matches!(wanted.goal, Goal::Close(_));
        // Another place for the rest changes nothing in the notebook, and a whole search takes long.
        let is_whole = |held: &mut Held| Ok(held.state.is_some() && held.scan.as_ref().is_some_and(NotebookScan::is_whole));
        if !closes || !self.with_held(number, is_whole)? {
            self.look_at(server, number, closes)?;
        }
        let Some(rate) = self.rate_now(server)? else { return Ok(Err(NbkRefused::AmountsTooHigh)) };
        let rest_to = match &wanted.goal {
            Goal::Close(to) => match self.rest_to(number, to, false)? {
                Ok(script) => Some(script),
                Err(why) => return Ok(Err(why)),
            },
            Goal::MoveReceived => None,
        };
        let (net, material, around) = (self.net(server), self.material()?, self.around(number, &[], None)?);
        let said = self.outside(number, |held| {
            with_writer(&net, &material, held, &around, &[], |from, book| match &rest_to {
                Some(script) => engine::estimate_end(from, book, script, rate),
                None => engine::estimate_emptying(from, book, rate),
            })
        })?;
        Ok(match said {
            Ok(said) => Ok(Estimated::of(&said)),
            // A notebook without any bitcoin has none on its cards either.
            Err(Refusal::NoCoin) if !closes => Ok(Estimated::default()),
            Err(why) => Err(why_no_step(&why, &wanted.goal)),
        })
    }

    /// Signs the next step, and reads the page from the signed bytes. Nothing leaves the device.
    fn make_step(&self, server: &Server<'_>, wanted: &StepWanted) -> Result<Result<NbkStepReviewView, NbkRefused>, Trouble> {
        let number = wanted.number;
        self.was_told(number, &wanted.agreed)?;
        // For an end always the whole notebook, and now: what the search does not find stays in it.
        self.look_at(server, number, matches!(wanted.goal, Goal::Close(_)))?;
        let Some(rate) = self.rate_now(server)? else { return Ok(Err(NbkRefused::AmountsTooHigh)) };
        let rest_to = match &wanted.goal {
            Goal::Close(to) => match self.rest_to(number, to, true)? {
                Ok(script) => Some(script),
                Err(why) => return Ok(Err(why)),
            },
            Goal::MoveReceived => None,
        };
        let net = self.net(server);
        let (material, around) = (self.material()?, self.around(number, rest_to.as_slice(), None)?);
        self.outside(number, |held| {
            drop_ready(held, None);
            if let Some(why) = not_agreed(good_book(held)?.1, &wanted.agreed, true) {
                return Ok(Err(why));
            }
            let made = with_writer(&net, &material, held, &around, &[], |from, book| match &rest_to {
                Some(script) => next_to_the_end(from, book, script, rate),
                None => match engine::empty_mailboxes(from, book, rate)? {
                    Moving::Next(step) => Ok(*step),
                    Moving::Nothing(_) => Err(Refusal::LookAgain), // the page said something else
                },
            })?;
            let made = match made {
                Ok(made) => made,
                Err(Refusal::Store(StoreError::Shut)) => return Err(Trouble::Over),
                Err(why) => return Ok(Err(why_no_step(&why, &wanted.goal))),
            };
            let scan = held.scan.as_ref().ok_or(Trouble::NoAnswer)?;
            let beside = Beside {
                number,
                name: wanted.notebook.clone(),
                of: NbkReviewOf::NewNote,
                opened: None,
                has: sats_of(scan),
                highest: scan.transactions.values().filter_map(|tx| tx.height).max(),
                brings_card: false,
                card_fee: None,
                paid_before: around.paid_before().to_vec(),
                pays_again: !wanted.agreed.is_empty(),
                first_public: false,
            };
            let view = NbkStepReviewView::of(page(&made, beside), None, arrives(&made));
            let proof = good_book(held)?.1.proof().is_on();
            held.ready = Some(Ready { turn: wanted.turn, made: Made::Note(made), proof, agreed: wanted.agreed.clone(), cards: Vec::new() });
            Ok(Ok(view))
        })
    }
}

/// What the chosen place gets: the one output of an end with sats, in the signed bytes. `None`: nothing
/// is paid out by this one.
fn arrives(made: &Prepared) -> Option<u64> {
    if made.after() != engine::After::Ended {
        return None;
    }
    let mut paid = made.facts().outputs().iter().filter(|output| !matches!(output.role, Role::Data { .. }));
    paid.next().map(|output| output.sats).filter(|_| paid.next().is_none())
}

/// `Err`: the job is over, and nobody hears it.
fn as_said<R>(done: Result<Result<R, NbkRefused>, Trouble>) -> Result<Result<R, NbkRefused>, Trouble> {
    match done {
        Ok(done) => Ok(done),
        Err(why) => why_not(&why).map(Err).ok_or(Trouble::Over),
    }
}

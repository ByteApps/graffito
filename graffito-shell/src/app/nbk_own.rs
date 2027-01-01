//! The own contact card on the workers' side: the present one to be handed over, and a new record
//! of one, signed for the owner to look at.
//!
//! A card is handed over only as [`engine::hand_over`] gives it: its record is in a block, its
//! chain is open, and the engine has read it back. What was signed stays in the notebook as
//! [`Ready`](super::send::Ready), and goes out in [`Open::send`] like a note.

use app_core::notebook_cards::{self as engine, Form, HandOver, NewCard, NoCard, PreparedCard, RecordAs, SenderProof, Which};
use app_core::notebook_account::RECEIVE;
use app_core::notebook_confirm::{Facts as Signed, Paid};
use app_core::notebook_pay::{estimate_emptying, pay, After};
use app_core::notebook_send::{Prepared, Writer};
use app_core::notebook_store::{Agreed, ToSend};
use app_core::notes_core::note_format::build::{FeeRate, MIN_CHANGE};
use app_core::notes_core::note_format::card::CardHash;
use app_core::notes_core::note_format::coins::Cards;
use app_core::notes_core::note_format::card_record::{Recorded, WrittenCard};
use app_core::notes_core::note_format::parse::Txid;

use super::super::nbk_card_facts::{contacts_see, no_card, own_chain, still_waits};
use super::super::nbk_facts::place;
use super::super::nbk_review::{page, Beside};
use super::acts::good_book;
use super::send::{drop_ready, not_agreed, rates, why_not, with_writer, with_writer_and_cards, Ready};
use super::*;
use crate::copy::notebooks_cards as text;
use crate::copy::notebooks_write::after_text;
use crate::secret::Secret;
use crate::view::*;

/// What was signed: only [`Self::send_agreed`] gives the bytes.
pub(super) enum Made {
    Note(Prepared),
    /// Its own `send` also looks at the setting of the sender proof.
    Card(PreparedCard),
}

impl Made {
    pub fn facts(&self) -> &Signed {
        match self {
            Made::Note(made) => made.facts(),
            Made::Card(made) => made.facts(),
        }
    }

    pub fn send_agreed(self, book: &mut Book, keys: &NotebookKeys, agreed: &Agreed<'_>) -> Result<ToSend, StoreError> {
        match self {
            Made::Note(made) => made.send_agreed(book, keys, agreed),
            Made::Card(made) => made.send_agreed(book, keys, agreed),
        }
    }

    pub fn discard(self, book: &mut Book, keys: &NotebookKeys) -> Result<(), StoreError> {
        match self {
            Made::Note(made) => made.discard(book, keys),
            Made::Card(made) => made.discard(book, keys),
        }
    }
}

/// The page of the own card, as if nothing had to be asked. The shell thread says whether it may
/// be shared ([`NbkOwnCardView::settle`]). No `Debug`.
pub(in crate::app) struct OwnCardPage {
    pub view: NbkOwnCardView,
    /// Of the card that was read back, for the question whether it is the owner's.
    pub hash: Option<CardHash>,
    /// As it is saved. Empty unless the page has a link.
    pub file: Vec<u8>,
    /// The next card waits until the sats that came with notes are moved. Only what is known: the
    /// engine says it again before it makes one.
    pub moves_first: bool,
}

/// A card to record, exactly as the page showed it.
pub(in crate::app) struct NewCardWanted {
    pub turn: u64,
    pub number: u32,
    pub notebook: String,
    pub which: NbkWhichCard,
    pub form: NbkCardForm,
    pub name: Secret,
    pub proof: bool,
    /// The gone cards that the owner saw and said yes to.
    pub despite: Vec<CardHash>,
    /// The lost ones beside which the owner said yes to paying.
    pub agreed: Vec<Txid>,
}

impl OwnCardPage {
    pub fn refused(number: u32, why: NbkNoCard) -> Self {
        let first = why == NbkNoCard::NoCardYet;
        let again = matches!(why, NbkNoCard::RecordFirst { .. } | NbkNoCard::Refused { why: NbkRefused::RecordCardFirst });
        let button = if first { text::MAKE_CARD } else if again { text::RECORD_AGAIN } else { "" };
        let (state, notice) = (NbkOwnCardState::Refused, text::no_card(&why));
        let view = NbkOwnCardView { number, state, notice, record_button: button.into(), refused: Some(why), ..Default::default() };
        OwnCardPage { view, hash: None, file: Vec::new(), moves_first: false }
    }
}

fn own_page(number: u32, given: Result<HandOver, NoCard>, state: &NotebookState, book: &Book) -> OwnCardPage {
    let mut page = match given {
        Err(why) => OwnCardPage::refused(number, no_card(&why)),
        Ok(HandOver::Waits(waits)) => {
            let waits: Vec<_> = waits.iter().map(still_waits).collect();
            let (state, notice) = (NbkOwnCardState::Waits, text::still_waits(&waits));
            let view = NbkOwnCardView { number, state, notice, waits, ..Default::default() };
            OwnCardPage { view, hash: None, file: Vec::new(), moves_first: false }
        }
        Ok(HandOver::Ready(card)) => {
            let (form, link) = match card.form {
                Form::Pointer(link) => (NbkCardForm::Whole, link),
                Form::File { link } => (NbkCardForm::Hash, link),
            };
            let qr: Vec<_> = Some(crate::qr::qr_matrix(&link)).filter(|qr| *qr != Default::default()).into_iter().collect();
            let offers_whole = form == NbkCardForm::Hash;
            let view = NbkOwnCardView {
                number,
                state: NbkOwnCardState::Ready,
                card_number: Some(card.number),
                card_name: card.name,
                form,
                sender_proof: card.has_promise,
                made_here: card.made_here,
                place: place(card.place),
                qr_text: text::qr_text(qr.len()).into(),
                qr,
                link: Secret::from(link),
                words: NbkCheckWords::of(card.code),
                publish_button: if offers_whole { text::PUT_ON_BITCOIN.into() } else { String::new() },
                publish_text: if offers_whole { text::PUT_ON_BITCOIN_TEXT.into() } else { String::new() },
                ..Default::default()
            };
            OwnCardPage { view, hash: Some(card.hash), file: card.file, moves_first: false }
        }
    };
    let view = &mut page.view;
    let found = book.cards().cards().filter_map(|card| match card {
        WrittenCard::MadeHere(_) => None,
        WrittenCard::Restored(card) => Some(card.card().card()),
    });
    view.restored = found.map(|card| NbkRestoredCard {
        number: card.number(),
        name: card.name().into(),
        sender_proof: card.has_promise(),
        line: text::restored_line(card.number(), card.name(), card.has_promise()),
    }).collect();
    view.not_made_here = state.not_made_here.iter().map(|record| {
        let name = match record.recorded() {
            Recorded::Card(card) => card.name().to_owned(),
            Recorded::Hash(_) => String::new(),
        };
        NbkCardNotMadeHere { id: id_text(record.carrier()), line: text::not_made_here_line(&name), name }
    }).collect();
    view.restored_text = if view.restored.is_empty() { String::new() } else { text::LOOK_AT_RESTORED.into() };
    view.not_made_here_text = if view.not_made_here.is_empty() { String::new() } else { text::NOT_MADE_HERE.into() };
    view.chain = state.latest.as_ref().map(own_chain);
    page
}

/// The least that makes a restore look as far as the next card: to the own receive address `index`.
/// The payment is a step of its own and waits for a block before the card is made. It is not made if
/// contacts could not follow the notebook behind it.
fn pay_first<T: Transport>(from: &Writer<'_, T>, book: &mut Book, index: u32, rate: FeeRate) -> Result<Prepared, NoCard> {
    let to = from.keys.notebook().address(RECEIVE, index).map_err(StoreError::Addresses)?;
    let made = pay(from, book, &Paid { script: to.spk, sats: MIN_CHANGE }, rate)?;
    if made.after() == After::ChainStops {
        made.discard(book, from.keys)?;
        return Err(NoCard::PayMailboxFirst(index));
    }
    Ok(made)
}

/// The address counts as paid by one that was lost, and by nothing else. So that payment is made once
/// more: the owner said yes to paying beside all that was lost ([`not_agreed`]).
fn was_only_paid_by_a_lost_one(from: &Writer<'_, impl Transport>, book: &Book, index: u32) -> bool {
    let Ok(to) = from.keys.notebook().address(RECEIVE, index) else { return false };
    let pays = |tx: &ParsedTx| tx.outputs().iter().any(|output| output.script_pubkey == to.spk);
    let waits = book.journal().iter().any(|entry| pays(entry.transaction()));
    let is_there = from.scan.transactions.values().any(|seen| pays(&seen.tx));
    !waits && !is_there && book.lost().iter().any(|lost| pays(lost.entry.transaction()))
}

impl Open {
    /// For the [`Job::ReviewCard`] that comes next.
    pub fn says_new_card(&self, wanted: NewCardWanted) {
        self.says().new_card = Some(wanted);
    }

    fn next_new_card(&self) -> Option<NewCardWanted> {
        self.says().new_card.take()
    }

    /// On the lane of all scans, as [`State::look_at_notebooks`] starts every [`Job::OwnCard`], also one more after
    /// `News::Ended`: [`Self::outside`] is only for that.
    ///
    /// [`State::look_at_notebooks`]: crate::app::State
    pub(super) fn own_card(&self, server: &Server<'_>, number: u32) -> Result<(), Trouble> {
        let done = self.look_at(server, number, false).and_then(|()| self.hand_over(server, number));
        let page = match done {
            Ok(mut page) => {
                page.moves_first = self.moves_first(server, number)?;
                page
            }
            Err(why) => match why_not(&why) {
                Some(why) => OwnCardPage::refused(number, NbkNoCard::Refused { why }),
                None => return Err(Trouble::Over),
            },
        };
        println!("cb: nbk own card {:?}", page.view.state);
        self.say(News::OwnCard(number, Box::new(page)));
        Ok(())
    }

    pub(super) fn no_own_card(&self, number: u32) {
        let why = NbkNoCard::Refused { why: NbkRefused::ServerMissing };
        self.say(News::OwnCard(number, Box::new(OwnCardPage::refused(number, why))));
    }

    fn hand_over(&self, server: &Server<'_>, number: u32) -> Result<OwnCardPage, Trouble> {
        let (material, around) = (self.material()?, self.around(number, &[], None)?);
        let net = self.net(server);
        self.outside(number, |held| {
            with_writer_and_cards(&net, &material, held, &around, &[], |from, _, book| {
                own_page(number, engine::hand_over(from, book), from.state, book)
            })
        })
    }

    /// Whether [`engine::record_card`] of the next card would refuse for the sats that came with notes.
    /// Nothing is signed for it. Without an answer it is not known, which the page does not say: the
    /// review finds it out. Nothing is asked when nothing came in on a card. The only
    /// error is `Over`.
    pub(in crate::app) fn moves_first(&self, server: &Server<'_>, number: u32) -> Result<bool, Trouble> {
        let on_a_card = |held: &mut Held| {
            let coins = held.scan.iter().flat_map(|scan| &scan.coins).filter(|found| found.spent_by.is_none());
            Ok(coins.into_iter().any(|found| Cards::Next(0).is_mailbox(found.coin.place)))
        };
        let said = self.with_held(number, on_a_card).and_then(|on_a_card| {
            if !on_a_card {
                return Ok(false);
            }
            let Some(rate) = self.rate_now(server)? else { return Ok(false) };
            let (net, material, around) = (self.net(server), self.material()?, self.around(number, &[], None)?);
            self.outside(number, |held| {
                with_writer(&net, &material, held, &around, &[], |from, book| {
                    estimate_emptying(from, book, rate).is_ok_and(|said| !said.spends.is_empty())
                })
            })
        });
        match said {
            Err(Trouble::Over) => Err(Trouble::Over),
            said => Ok(said.unwrap_or(false)),
        }
    }

    // --- a record ---

    /// Makes what the owner asked for last, and says the page of it. Nothing leaves the device.
    pub(super) fn review_card(&self, server: &Server<'_>) -> Result<(), Trouble> {
        while let Some(wanted) = self.next_new_card() {
            let turn = wanted.turn;
            let made = match self.make_card(server, wanted) {
                Ok(made) => made,
                Err(why) => match why_not(&why) {
                    Some(why) => Err(NbkNoCard::Refused { why }),
                    None => return Err(Trouble::Over),
                },
            };
            println!("cb: nbk card review ok={}", made.is_ok());
            self.say(News::CardReviewed(turn, made.map(Box::new)));
        }
        Ok(())
    }

    pub(super) fn no_review_of_card(&self, why: &Trouble) {
        if let (Some(wanted), Some(why)) = (self.next_new_card(), why_not(why)) {
            self.say(News::CardReviewed(wanted.turn, Err(NbkNoCard::Refused { why })));
        }
    }

    fn make_card(&self, server: &Server<'_>, wanted: NewCardWanted) -> Result<Result<NbkStepReviewView, NbkNoCard>, Trouble> {
        let number = wanted.number;
        self.was_told(number, &wanted.agreed)?;
        self.look_at(server, number, false)?;
        let net = self.net(server);
        let [_, normal, _] = rates(&net.fee_rates().map_err(|why| self.failed(why))?);
        let Some(rate) = FeeRate::per_kvb(normal) else {
            return Ok(Err(NbkNoCard::Refused { why: NbkRefused::AmountsTooHigh }));
        };
        let new = NewCard {
            which: match wanted.which {
                NbkWhichCard::Next => Which::Next,
                NbkWhichCard::Again => Which::Again,
            },
            name: wanted.name.as_str().trim(),
            record: match wanted.form {
                NbkCardForm::Whole => RecordAs::Whole,
                // The page never asks for one behind a note.
                NbkCardForm::Hash | NbkCardForm::HashBehindNote => RecordAs::Hash,
            },
            proof: if wanted.proof { SenderProof::On } else { SenderProof::Off },
            despite_gone: &wanted.despite,
        };
        let (material, around) = (self.material()?, self.around(number, &[], None)?);
        self.outside(number, |held| {
            drop_ready(held, None);
            // Also the same card once more is paid anew.
            if let Some(why) = not_agreed(good_book(held)?.1, &wanted.agreed, true) {
                return Ok(Err(NbkNoCard::Refused { why }));
            }
            let made = with_writer_and_cards(&net, &material, held, &around, &[], |from, own, book| {
                match engine::record_card(from, own, book, &new, rate) {
                    Err(NoCard::PayMailboxFirst(index)) => pay_first(from, book, index, rate).map(Made::Note),
                    Err(NoCard::PaymentWaits(index)) if was_only_paid_by_a_lost_one(from, book, index) => {
                        pay_first(from, book, index, rate).map(Made::Note)
                    }
                    made => made.map(Made::Card),
                }
            })?;
            let made = match made {
                Ok(made) => made,
                Err(why) => return Ok(Err(no_card(&why))),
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
                paid_before: Vec::new(),
                pays_again: !wanted.agreed.is_empty(),
                first_public: false,
            };
            let (review, see) = match &made {
                Made::Card(card) => (page(card.prepared(), beside), Some(contacts_see(card.contacts_see()))),
                // Behind it the owner asks for the card again.
                Made::Note(step) => {
                    let after = NbkAfter::AskAgain;
                    (NbkReviewView { after, after_text: after_text(after), ..page(step, beside) }, None)
                }
            };
            let view = NbkStepReviewView::of(review, see, None);
            let proof = good_book(held)?.1.proof().is_on();
            held.ready = Some(Ready { turn: wanted.turn, made, proof, agreed: wanted.agreed, cards: Vec::new() });
            Ok(Ok(view))
        })
    }
}

//! The fixtures of writing, reviewing and sending in the new notebooks: each draft and each state
//! of `view/nbk_write.rs`. Everything is invented, as in [`crate::fixture_notebooks`].

use crate::copy::notebooks_write as text;
use crate::fixture_notebooks::{id, list, notebook, paid, person, wait_for_not_sure, waiting, A1, A3, A5, ALL_SATS, LONG_NAME, LONG_PERSON};
use crate::route::Route;
use crate::view::*;

/// The states next to the four pages that have a route of their own. In the order of
/// `fixture::VARIANTS`.
pub(crate) const STATES: &[&str] = &[
    "nbk-notebook-faster",
    "nbk-write-empty", "nbk-write-several", "nbk-write-public", "nbk-write-one-without-card", "nbk-write-address",
    "nbk-write-myself", "nbk-write-password", "nbk-write-password-weak", "nbk-write-bring-card",
    "nbk-write-high-fee", "nbk-write-used-before", "nbk-write-too-long", "nbk-write-no-bitcoin",
    "nbk-write-waits", "nbk-write-locked", "nbk-write-no-longer-private", "nbk-write-long",
    "nbk-review-first", "nbk-review-public", "nbk-review-public-nobody", "nbk-review-first-public",
    "nbk-review-myself", "nbk-review-password", "nbk-review-brings-card", "nbk-review-high-fee",
    "nbk-review-waits-own", "nbk-review-waits-others", "nbk-review-new-chain", "nbk-review-pay-again",
    "nbk-review-locked-until", "nbk-review-send-again", "nbk-review-higher-fee", "nbk-review-stays",
    "nbk-review-problem", "nbk-review-text-not-shown", "nbk-review-long",
    "nbk-sent-sending", "nbk-sent-not-sure", "nbk-sent-server-refused",
    "nbk-faster-too-low", "nbk-faster-in-a-block", "nbk-faster-not-the-newest",
];

const TO_ANA: &str = "The builder can start in March. I said yes.";
const TO_BEN: &str = "Dinner on Saturday at seven?";
const TO_MYSELF: &str = "Ask about the blue door before the end of the month.";
const PASSWORD: &str = "nine lamps by the harbour";
/// What the notebook has in the drafts.
const HAS: u64 = 24_300;
const DUST: u64 = 294;
/// 2 sat/vB, as in the drafts.
const RATE: u64 = 2_000;

fn said(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

// --- writing ---

fn to(contact: u32, name: &str, card: NbkHasCard) -> NbkRecipient {
    NbkRecipient {
        key: format!("r{contact}"),
        person: Some(person(contact, name)),
        line: name.into(),
        card,
        sats: DUST,
        used_before: false,
    }
}

/// Fills what follows from the rest, as the wiring will.
fn settle(w: &mut NbkWriteView, fee: Option<u64>, has: Option<u64>) {
    let names: Vec<String> = w.recipients.iter().map(|r| r.line.clone()).collect();
    let with = |card: NbkHasCard| -> Vec<String> {
        w.recipients.iter().filter(|r| r.card == card).map(|r| r.line.clone()).collect()
    };
    let (without, to_compare) = (with(NbkHasCard::No), with(NbkHasCard::HasToBeCompared));
    let unlocked = [without.clone(), to_compare.clone()].concat();
    w.readers_line = text::readers_line(w.readers, &names, &unlocked);
    w.readers_detail = text::readers_detail(w.readers, &without, &to_compare);
    w.ask_card_button = if without.is_empty() || w.readers != NbkReaders::Everyone { String::new() } else { text::ASK_FOR_CARD.into() };
    w.password_text = text::password_text(w.password_state).into();
    w.bring_card_text = text::bring_card_text(w.bring_card);
    let per_kvb = Some(if fee.is_some_and(|f| f > 100_000) { text::HIGH_FEE_PER_KVB } else { RATE });
    let theirs = w.recipients.iter().map(|r| r.sats).sum::<u64>();
    w.costs = text::costs(fee, per_kvb, &names, Some(theirs), fee.map(|f| f + theirs), has);
    w.cost_line = text::cost_line(&w.costs);
    w.cost_detail = text::cost_detail(&w.costs, &names);
    w.warnings.clear();
    if fee.is_some() && per_kvb >= Some(text::HIGH_FEE_PER_KVB) {
        w.warnings.push(text::warning(NbkWarn::HighFee, ""));
    }
    for (n, r) in (0..).zip(&w.recipients) {
        if r.used_before {
            w.warnings.push(text::warning(NbkWarn::AddressUsedBefore { recipient: n }, &r.line));
        }
    }
    w.review_button = text::review_button(w.readers).into();
    w.can_review = w.refused.is_none();
    w.refused_notice = w.refused.as_ref().map(|why| text::refused(why, "")).unwrap_or_default();
}

fn write(readers: NbkReaders, recipients: Vec<NbkRecipient>, body: &str, fee: Option<u64>) -> NbkWriteView {
    let mut w = NbkWriteView { number: 0, name: "Diary".into(), recipients, text: body.into(), ..Default::default() };
    w.set_readers(readers);
    w.fields = NbkFields::Typing;
    settle(&mut w, fee, Some(HAS));
    w
}

/// Draft 04.
fn to_ana() -> NbkWriteView {
    write(NbkReaders::Contacts, vec![to(1, "Ana", NbkHasCard::Yes)], TO_ANA, Some(632))
}

fn refuse(w: &mut NbkWriteView, why: NbkRefused, fee: Option<u64>, has: Option<u64>) {
    w.refused = Some(why);
    settle(w, fee, has);
}

fn write_state(name: &str) -> NbkWriteView {
    use NbkHasCard::{No, Yes};
    let mut w = to_ana();
    match name {
        "empty" => {
            w = write(NbkReaders::NotChosen, Vec::new(), "", None);
            refuse(&mut w, NbkRefused::NobodyChosen, None, Some(HAS));
        }
        // Draft 04b.
        "several" => {
            let all = vec![to(1, "Ana", Yes), to(2, "Ben", Yes), to(3, "Margarethe Oppenheimer-Castellanos", Yes)];
            w = write(NbkReaders::Contacts, all, "", None);
            refuse(&mut w, NbkRefused::TextEmpty, None, Some(HAS));
        }
        // Draft 05.
        "public" => w = write(NbkReaders::Everyone, vec![to(2, "Ben", No)], TO_BEN, Some(528)),
        "one-without-card" => {
            let all = vec![to(1, "Ana", Yes), to(2, "Ben", No), to(4, "Mia", NbkHasCard::HasToBeCompared)];
            w = write(NbkReaders::Everyone, all, TO_BEN, Some(652));
        }
        "address" => {
            let short = "bcrt1qynp…tzepj";
            let one = NbkRecipient { key: "a0".into(), person: None, line: short.into(), sats: 5_000, ..to(0, "", No) };
            w = write(NbkReaders::Everyone, vec![one], TO_BEN, Some(528));
        }
        "myself" => w = write(NbkReaders::Myself, Vec::new(), TO_MYSELF, Some(484)),
        "password" | "password-weak" => {
            let weak = name == "password-weak";
            w.password = if weak { "ana1" } else { PASSWORD }.into();
            w.password_again = w.password.clone();
            w.password_state = if weak { NbkPasswordState::Weak } else { NbkPasswordState::Typed };
            settle(&mut w, Some(666), Some(HAS));
        }
        "bring-card" => {
            w.bring_card = NbkBringCard::Offered { extra: Some(2_620) };
            settle(&mut w, Some(632), Some(HAS));
        }
        "high-fee" => {
            w.fee_speed = NbkFeeSpeed::Custom;
            settle(&mut w, Some(158_000), Some(1_000_000));
        }
        "used-before" => {
            w.recipients[0].used_before = true;
            settle(&mut w, Some(632), Some(HAS));
        }
        "too-long" => {
            w.text = "A note that goes on and on. ".repeat(4_000).into();
            refuse(&mut w, NbkRefused::TextTooLong, None, Some(HAS));
        }
        "no-bitcoin" => refuse(&mut w, NbkRefused::NoBitcoin, Some(632), Some(0)),
        "waits" => refuse(&mut w, NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure }, Some(632), Some(HAS)),
        "locked" => {
            w.lock();
            refuse(&mut w, NbkRefused::Locked, None, None);
        }
        // Draft 20.
        "no-longer-private" => {
            w.recipients.push(to(2, "Ben", No));
            refuse(&mut w, NbkRefused::NoContactCard { recipient: 1 }, None, Some(HAS));
            w.refused_notice = text::refused(&NbkRefused::NoContactCard { recipient: 1 }, "Ben");
            w.question = text::question(NbkAsk::NoLongerPrivate, &said(&["Ben"]));
        }
        "long" => {
            let all = (1..=8).map(|n| NbkRecipient { sats: ALL_SATS / 100, ..to(n, LONG_PERSON, Yes) }).collect();
            w = write(NbkReaders::Contacts, all, &"Donaudampfschifffahrt".repeat(40), Some(999_999_999));
            w.name = LONG_NAME.into();
            settle(&mut w, Some(999_999_999), Some(ALL_SATS));
        }
        _ => unreachable!("{name} is in STATES"),
    }
    w
}

// --- reviewing ---

pub(crate) fn data(bytes: u32) -> NbkOutput {
    output(NbkOutputRole::Data { bytes: Some(bytes) }, 0, "")
}

pub(crate) fn output(role: NbkOutputRole, sats: u64, address: &str) -> NbkOutput {
    let line = text::output_line(&role, sats);
    NbkOutput { role, sats, address: address.into(), line }
}

/// `to`: names with addresses; each gets [`DUST`]. `data_outputs`: how many.
pub(crate) fn review(what: NbkWhat, to: &[(&str, &str)], body: &str, data_outputs: usize, fee: u64) -> NbkReviewView {
    let names = said(&to.iter().map(|t| t.0).collect::<Vec<_>>());
    let given = DUST * to.len() as u64;
    let from = if matches!(what, NbkWhat::Public { .. }) { NbkTextFrom::SignedBytes } else { NbkTextFrom::OpenedAgain };
    let mut outputs = vec![data(80); data_outputs];
    for (name, address) in to {
        outputs.push(output(NbkOutputRole::Recipient { name: Some(name.to_string()) }, DUST, address));
    }
    outputs.push(output(NbkOutputRole::Change, HAS - fee - given, A1));
    let mut r = NbkReviewView {
        number: 0,
        name: "Diary".into(),
        id: id(200),
        what_line: text::what_line(&what, &names),
        what_detail: text::what_detail(&what).into(),
        text_from: from,
        text_label: text::text_label(&what, from).into(),
        text: body.into(),
        permanent: text::PERMANENT.into(),
        costs: text::costs(Some(fee), Some(RATE), &names, Some(given), Some(fee + given), Some(HAS)),
        inputs: vec![NbkInput { id: id(201), output: 0, ours: true, sats: Some(HAS) }],
        details_line: text::details_line(1, outputs.len()),
        outputs,
        vsize: fee * 1_000 / RATE,
        send_button: text::send_button(&what).into(),
        ..Default::default()
    };
    r.set_what(what);
    r.can_send = r.may_send();
    r
}

fn private(password: bool, with_earlier_key: bool) -> NbkWhat {
    NbkWhat::ToContacts { recipients: 1, password, with_earlier_key }
}

const PUBLIC: NbkWhat = NbkWhat::Public { behind: NbkBehind::Nothing };

/// Draft 06.
fn review_ana() -> NbkReviewView {
    review(private(false, true), &[("Ana", A3)], TO_ANA, 2, 632)
}

/// Draft 07.
fn review_ben() -> NbkReviewView {
    review(PUBLIC, &[("Ben", A5)], TO_BEN, 1, 528)
}

fn warn(r: &mut NbkReviewView, why: &[NbkWarn]) {
    r.warnings = why.iter().map(|w| text::warning(*w, "Ana")).collect();
}

fn set_of(r: &mut NbkReviewView, of: NbkReviewOf) {
    r.of_text = text::of_text(&of);
    r.of = of;
}

fn review_state(name: &str) -> NbkReviewView {
    let mut r = review_ana();
    match name {
        // Draft 06b.
        "first" => {
            r = review(private(false, false), &[("Ana", A3)], TO_ANA, 18, 3_574);
            r.first = NbkFirstNote::Yes { later: Some(926) };
            r.first_note = text::first_note(r.first, "Ana");
        }
        "public" => r = review_ben(),
        "public-nobody" => r = review(PUBLIC, &[], "The shop is closed for repairs.", 1, 466),
        // Draft 21.
        "first-public" => {
            r = review_ben();
            r.question = text::question(NbkAsk::FirstPublicNote, &[]);
        }
        "myself" => r = review(NbkWhat::Myself { password: false }, &[], TO_MYSELF, 2, 484),
        "password" => r = review(private(true, true), &[("Ana", A3)], TO_ANA, 2, 666),
        "brings-card" => {
            r = review(private(false, false), &[("Ana", A3)], TO_ANA, 34, 6_194);
            r.brings_card = NbkGoesAlong::OwnCard;
            r.brings_card_text = text::brings_card(r.brings_card).into();
        }
        "high-fee" => {
            r.costs = text::costs(Some(158_000), Some(text::HIGH_FEE_PER_KVB), &said(&["Ana"]), Some(DUST), Some(158_294), Some(1_000_000));
            r.inputs[0].sats = Some(1_000_000);
            *r.outputs.last_mut().unwrap() = output(NbkOutputRole::Change, 841_706, A1);
            warn(&mut r, &[NbkWarn::HighFee]);
            r.question = text::question(NbkAsk::HighFee, &[]);
        }
        "waits-own" => warn(&mut r, &[NbkWarn::InputWaitsOnOwn, NbkWarn::AddressUsedBefore { recipient: 0 }]),
        "waits-others" => warn(&mut r, &[NbkWarn::InputWaitsOnOthers]),
        "new-chain" => warn(&mut r, &[NbkWarn::ChainEnded, NbkWarn::ChainBroken, NbkWarn::ChainPassedOn]),
        "pay-again" => {
            warn(&mut r, &[NbkWarn::BothCouldGoThrough]);
            r.question = text::question(NbkAsk::PayAgain, &[]);
        }
        "locked-until" => {
            r.lock_time = NbkLockTime::Height { height: 231_500 };
            warn(&mut r, &[NbkWarn::LockedUntilHeight { height: 231_500 }, NbkWarn::LockedUntilTime { time: 1_798_380_300 }]);
        }
        "send-again" => set_of(&mut r, NbkReviewOf::SendAgain { id: id(41) }),
        "higher-fee" => {
            r = review(private(false, true), &[("Ana", A3)], TO_ANA, 2, 1_264);
            set_of(&mut r, NbkReviewOf::HigherFee { id: id(40), old_fee: 632 });
        }
        "stays" => {
            let coins = [
                (250, NbkWhyStays::TooSmall), (4_000, NbkWhyStays::NotInABlock), (600, NbkWhyStays::TooMany),
                (9_000, NbkWhyStays::BeingSpent), (294, NbkWhyStays::LaterCard), (294, NbkWhyStays::OnlyAtTheEnd),
            ];
            r.stays = NbkStays {
                sats: 5_438,
                coins: coins.map(|(sats, why)| NbkStayingCoin { sats, why }).to_vec(),
                text: text::stays_text(5_438, true),
            };
            r.after = NbkAfter::ChainStops;
            r.after_text = text::after_text(r.after);
        }
        "problem" => {
            let why = NbkRefused::NotWhatWasMeant { problems: vec![NbkProblem::PublicNotPrivate, NbkProblem::UnknownAddress { output: 2 }] };
            r.refused_notice = text::refused(&why, "");
            r.refused = Some(why);
        }
        "text-not-shown" => {
            r.text_from = NbkTextFrom::NotShown;
            r.text_label = String::new();
            r.text = Default::default();
        }
        "long" => {
            let all = [LONG_PERSON; 8].map(|n| (n, A3));
            let what = NbkWhat::ToContacts { recipients: 8, password: true, with_earlier_key: false };
            r = review(what, &all, &"Donaudampfschifffahrt".repeat(40), 60, 9_876);
            r.name = LONG_NAME.into();
        }
        _ => unreachable!("{name} is in STATES"),
    }
    r.can_send = r.may_send();
    r
}

// --- sending ---

fn sent(state: NbkSending) -> NbkSentView {
    let (title, body, again) = text::sending(state);
    NbkSentView {
        number: 0,
        name: "Diary".into(),
        id: id(200),
        what: Some(NbkSent::ToContacts { password: false }),
        paid: vec![paid(Some(person(1, "Ana")), A3, DUST)],
        state,
        title: title.into(),
        text: body.into(),
        again_button: again.into(),
        faster_button: if state == NbkSending::Taken { text::SPEED_UP.into() } else { String::new() },
    }
}

fn faster(why: Option<NbkRefused>) -> NbkFasterView {
    let names = said(&["Ana"]);
    let fee = if why.is_some() { None } else { Some(1_264) };
    let what = NbkSent::ToContacts { password: false };
    NbkFasterView {
        number: 0,
        name: "Diary".into(),
        id: id(40),
        what: Some(what),
        what_line: crate::copy::notebooks::sent_line(what).into(),
        old_fee: Some(632),
        old_fee_per_kvb: Some(RATE),
        least_per_kvb: Some(3_000),
        fee_speed: NbkFeeSpeed::Fast,
        costs: text::costs(fee, fee.map(|_| 4_000), &names, Some(DUST), fee.map(|f| f + DUST), Some(HAS)),
        same_text: text::ONLY_THE_FEE.into(),
        warnings: Vec::new(),
        review_button: text::REVIEW_FEE.into(),
        can_review: why.is_none(),
        refused_notice: why.as_ref().map(|w| text::refused(w, "")).unwrap_or_default(),
        refused: why,
    }
}

/// Fills the page of `v.ui.screen` with its draft, unless a state is there already.
pub(crate) fn draft(v: &mut Views) {
    if v.nbk_list.offered {
        return;
    }
    v.nbk_list = list();
    v.nbk = notebook();
    match v.ui.screen {
        Route::NbkWrite => v.nbk_write = to_ana(),
        Route::NbkReview => {
            v.nbk_write = to_ana();
            *v.nbk_review = review_ana();
        }
        Route::NbkSent => v.nbk_sent = sent(NbkSending::Taken),
        Route::NbkFaster => *v.nbk_faster = faster(None),
        _ => {}
    }
}

/// The state fixture `name`. False: it is none of [`STATES`].
pub(crate) fn state(v: &mut Views, name: &str) -> bool {
    if !STATES.contains(&name) {
        return false;
    }
    v.nbk_list = list();
    v.nbk = notebook();
    if let Some(rest) = name.strip_prefix("nbk-write-") {
        v.ui.screen = Route::NbkWrite;
        v.nbk_write = write_state(rest);
    } else if let Some(rest) = name.strip_prefix("nbk-review-") {
        v.ui.screen = Route::NbkReview;
        *v.nbk_review = review_state(rest);
        match v.nbk_review.of {
            NbkReviewOf::NewNote => {}
            NbkReviewOf::SendAgain { .. } => {
                v.ui.return_screen = Route::NbkNotebook;
                wait_for_not_sure(&mut v.nbk, 41, NbkSent::ToContacts { password: false }, person(1, "Ana"), A3, DUST);
            }
            NbkReviewOf::HigherFee { .. } => {
                v.ui.return_screen = Route::NbkFaster;
                *v.nbk_faster = faster(None);
            }
        }
    } else if let Some(rest) = name.strip_prefix("nbk-sent-") {
        v.ui.screen = Route::NbkSent;
        v.nbk_sent = sent(match rest {
            "sending" => NbkSending::Sending,
            "not-sure" => NbkSending::NotSure,
            "server-refused" => NbkSending::ServerRefused,
            _ => unreachable!("{name} is in STATES"),
        });
    } else if let Some(rest) = name.strip_prefix("nbk-faster-") {
        v.ui.screen = Route::NbkFaster;
        *v.nbk_faster = faster(Some(match rest {
            "too-low" => NbkRefused::FeeTooLow { least: 3_000 },
            "in-a-block" => NbkRefused::InABlock,
            "not-the-newest" => NbkRefused::NotTheNewest,
            _ => unreachable!("{name} is in STATES"),
        }));
    } else {
        v.ui.screen = Route::NbkNotebook;
        let mut one = waiting(40, NbkSent::Myself { password: false }, Vec::new(), true, NbkGiveUp::NotOffered);
        one.offer = NbkOffer::Faster;
        v.nbk.waiting = vec![one];
    }
    true
}

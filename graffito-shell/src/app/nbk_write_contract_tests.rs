//! The contract of writing, reviewing and sending (`view/nbk_write.rs`) before the engine is wired
//! in: each fact of the engine has one here, back works, and nothing typed is printed.
//!
//! As in `nbk_contract_tests.rs`, the functions below have no rest arm: a new variant in the engine
//! stops this from compiling. The ones that the app uses are in `nbk_review.rs`.

use super::nbk_contract_tests::{boot, every_action};
use super::nbk_review::*;
use super::nbk_work::{cleaned, is_meant, Draft};
use super::*;
use crate::copy::notebooks_write as text;
use crate::view::*;
use crate::NbkAction;
use app_core::notebook_confirm as confirm;
use app_core::notebook_pay as pay;
use app_core::notebook_send as send;
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use app_core::notes_core::note_format::self_note::SealError;
use app_core::notes_core::note_format::{BuildError, WriteError};
use app_core::notes_core::pq::PwCost;

fn cost_back(of: PwCost) -> NbkPasswordCost {
    match of {
        PwCost::Standard => NbkPasswordCost::Standard,
        PwCost::Strong => NbkPasswordCost::Strong,
        PwCost::Maximum => NbkPasswordCost::Maximum,
    }
}

/// What the page offers for each kind of note that the engine writes.
fn readers(note: &send::NewNote<'_>) -> NbkReaders {
    match note {
        send::NewNote::Public { text: _, to: _ } => NbkReaders::Everyone,
        send::NewNote::Private { text: _, to: _, password: _, introduce: _ } => NbkReaders::Contacts,
        send::NewNote::Myself { text: _, password: _ } => NbkReaders::Myself,
    }
}

fn every_problem() -> Vec<confirm::Problem> {
    use confirm::Problem::*;
    vec![
        NotWhatWasBuilt, PublicNotPrivate, OtherKind, PaymentRecord, CannotSend(confirm::CannotSend::NotANote), Password,
        Text, CardRecord, DataOutput(1), RecipientMissing(1), NotMeant(1), RecipientOrder, RecipientAmount(1),
        UnknownAddress(1), Change(1), CoinTwice(1), NotOurCoin(1), AmountUnknown(1), Amount(1), Signature(1), NewestCoin,
        Amounts,
    ]
}

/// The limit of the texts is that of the engine, and so is the strength chosen first.
#[test]
fn the_numbers_are_those_of_the_engine() {
    assert_eq!(text::HIGH_FEE_PER_KVB, confirm::HIGH_FEE_PER_KVB);
    assert!(text::warning(NbkWarn::HighFee, "").text.contains(&text::rate(confirm::HIGH_FEE_PER_KVB)));
    assert!(cost(NbkPasswordCost::default()) == PwCost::DEFAULT);
    for of in [PwCost::Standard, PwCost::Strong, PwCost::Maximum] {
        assert!(cost(cost_back(of)) == of);
    }
}

/// The total is what the engine says leaves, also where that is more than the fee and the
/// recipients.
#[test]
fn the_total_is_not_added_up_from_its_parts() {
    let of = |leaving| text::costs(Some(600), Some(2_000), &[], Some(294), leaving, Some(10_000));
    assert_eq!((of(Some(1_000)).total, of(Some(1_000)).stays), (Some(1_000), Some(9_000)));
    assert_eq!((of(None).total, of(None).stays), (None, None));
}

/// No two problems of the engine look the same here, and each says that nothing was sent.
#[test]
fn each_problem_of_the_engine_has_one_fact() {
    let mut facts: Vec<_> = every_problem().into_iter().map(|p| format!("{:?}", problem(p))).collect();
    facts.sort();
    facts.dedup();
    assert_eq!(facts.len(), 22);
    let refusal = send::Refusal::NotWhatWasMeant(every_problem());
    let notice = text::refused(&refused(&refusal), "");
    assert_eq!((notice.title.as_str(), notice.way_out), ("Nothing was sent", NbkWayOut::Nothing));
    assert!(matches!(refused(&refusal), NbkRefused::NotWhatWasMeant { problems } if problems.len() == 22));
}

/// Every refusal has a text, and none of the engine's own words ("money") gets to the screen.
#[test]
fn each_refusal_of_the_engine_has_a_text() {
    use send::Refusal as R;
    let kind = std::io::ErrorKind::Other;
    let mut all = vec![
        R::NoAnswer(engine::NoAnswer::NotInScan), R::LookAgain, R::OtherNotebook, R::NoContactCard(0),
        R::OwnCard(engine::CardsNotKnown::CannotName), R::OwnCard(engine::CardsNotKnown::LacksOne),
        R::OwnCard(engine::CardsNotKnown::NoAnswer(engine::NoAnswer::TwoSpends)),
        R::OwnCard(engine::CardsNotKnown::Store(store::StoreError::Busy)), R::RecordCardFirst,
        R::TooLittle { recipient: 0, least: 294 }, R::EmptyMailboxFirst, R::AddMoneyFirst, R::NoCoin, R::NoMoreCards,
        R::SearchFirst, R::JoinFirst, R::NotTheNewest, R::InABlock, R::NotFromHere, R::FeeTooLow { least: 3_000 },
        R::TooFarBack, R::Store(store::StoreError::Disk(kind)), R::Store(store::StoreError::Waits),
        R::Store(store::StoreError::TellFirst), R::NotSigned, R::NotWhatWasMeant(Vec::new()),
    ];
    let built = [
        BuildError::MissingTransaction([1; 32]), BuildError::NotThatTransaction, BuildError::NoAnswer, BuildError::SeveralSpends,
        BuildError::NotAnOwnChain, BuildError::JoinFirst, BuildError::NotAStep, BuildError::UnknownCoin,
        BuildError::SameCoinTwice, BuildError::Recipient, BuildError::ChangeScript, BuildError::Amounts,
        BuildError::NotEnoughMoney, BuildError::TooLarge, BuildError::NotReplaceable, BuildError::CardHashWithoutCard,
        BuildError::Differs("a test"),
    ];
    let words = [WriteError::Empty, WriteError::ControlCharacter, WriteError::PayloadTooLarge, WriteError::TooLong, WriteError::NotARecord];
    let sealed = [
        SealError::EmptyPassword, SealError::NoRandomBytes, SealError::OutOfMemory, SealError::Recipients,
        SealError::OtherNetwork, SealError::SenderProof, SealError::Check,
    ];
    all.extend(built.map(R::Build));
    all.extend(words.map(|w| R::Build(BuildError::Text(w))));
    all.extend(sealed.map(|s| R::Build(BuildError::Seal(s))));
    for why in &all {
        let notice = text::refused(&refused(why), "Ana");
        assert!(!notice.text.is_empty(), "{why:?}");
        let short = text::refused_short(&refused(why), "Ana");
        assert!(!short.is_empty() && short.ends_with('.') && short.len() <= 70 && short != notice.title, "{why:?}: {short}");
        assert!(!short.to_lowercase().contains("money"), "{why:?}");
        assert_eq!(notice.button.is_empty(), notice.way_out == NbkWayOut::Nothing, "{why:?}");
        assert!(!format!("{notice:?}").to_lowercase().contains("money"), "{why:?}");
    }
    let one = |why: &send::Refusal| text::refused(&refused(why), "Ana").text;
    assert!(one(&R::TooLittle { recipient: 0, least: 294 }).contains("294 sats to Ana"));
    assert!(one(&R::FeeTooLow { least: 3_001 }).contains("3.1 sat/vB"), "a least rate is rounded up");
    // The same trouble with the own cards stops private notes only.
    assert_eq!(refused(&R::OwnCard(engine::CardsNotKnown::LacksOne)), NbkRefused::OwnCardsWait { why: NbkWhy::CardMissing });
}

/// Beside the button stands what to do, for every reason and for everything that a notebook waits for.
#[test]
fn the_line_beside_the_button_says_what_to_do() {
    use NbkRefused as R;
    let short = |why: R| text::refused_short(&why, "");
    assert_eq!(short(R::TextTooLong), "The note is too long. Make it shorter.");
    assert_eq!(short(R::NoBitcoin), "Add bitcoin to this notebook first.");
    assert_eq!(short(R::FeeTooLow { least: 3_000 }), "Choose at least 3 sat/vB.");
    assert_eq!(short(R::NotebookWaits { why: NbkWhy::EarlierNotSure }), "Wait until it is known whether your last note was sent.");
    assert_eq!(text::refused_short(&R::NoContactCard { recipient: 0 }, "Ben"), "You need the contact card of Ben first.");
    assert_eq!(text::compare_first_short("Ben", false), "Compare Ben’s new contact card first.");
    assert_eq!(text::compare_first_short("Ben", true), "Ask for Ben’s new card · no private note yet");
    let problems = vec![];
    let page = [
        R::Locked, R::NobodyChosen, R::TextEmpty, R::TextNotAllowed, R::PasswordEmpty, R::PasswordsDiffer, R::PayToNotebookFirst,
        R::WaitForABlock, R::NoContactCard { recipient: 0 }, R::Recipients, R::OtherNetwork, R::BitcoinNotReady, R::NotEnoughBitcoin,
        R::AmountsTooHigh, R::TooLarge, R::ServerMissing, R::NoRandomNumbers, R::NotEnoughMemory, R::NotFromHere, R::NotReplaceable,
        R::NotWhatWasMeant { problems }, R::ProgramError,
    ];
    let whys = [
        NbkWhy::SentNotFound, NbkWhy::TwoSpends, NbkWhy::SignatureWrong, NbkWhy::OrderNotKnown, NbkWhy::ScanIncomplete, NbkWhy::ChainEnded,
        NbkWhy::ChainBroken, NbkWhy::ChainPassedOn, NbkWhy::CardsMadeAgain, NbkWhy::CardNameNeeded, NbkWhy::CardMissing, NbkWhy::CardChainNotOpen,
        NbkWhy::CardWithoutProof, NbkWhy::DiskRefused, NbkWhy::FilesBusy, NbkWhy::BackupNotOff, NbkWhy::FileChanged, NbkWhy::EarlierNotSure,
        NbkWhy::LostNotTold, NbkWhy::ServerProofWrong, NbkWhy::AddressesWrong, NbkWhy::ProgramError,
    ];
    for why in page.into_iter().chain(whys.map(|why| R::NotebookWaits { why })).chain(whys.map(|why| R::OwnCardsWait { why })) {
        let (said, whole) = (text::refused_short(&why, ""), text::refused(&why, ""));
        assert!(said.ends_with('.') && said.len() <= 70, "{why:?}: {said}");
        assert_ne!(said, whole.title, "{why:?}: only what is wrong");
    }
}

/// Why the text is not there, for each note, and never for one whose text is there or for a step.
#[test]
fn a_text_that_is_not_shown_says_why() {
    let id = String::new();
    let (again, higher) = (NbkReviewOf::SendAgain { id: id.clone() }, NbkReviewOf::HigherFee { id, old_fee: 1 });
    for is in [NbkWhat::Myself { password: true }, NbkWhat::Myself { password: false }, NbkWhat::ToContacts { recipients: 1, password: true, with_earlier_key: true }] {
        let said = |of: &NbkReviewOf| text::text_missing(&is, of, NbkTextFrom::NotShown);
        assert!(said(&NbkReviewOf::NewNote).contains("cannot be sent"), "{is:?}");
        for of in [&again, &higher] {
            assert!(said(of).contains("the same text as before") && !said(of).contains("cannot be sent"), "{is:?}");
            assert_eq!(said(of).contains("password"), is != NbkWhat::Myself { password: false }, "{is:?}");
            assert!(text::text_missing(&is, of, NbkTextFrom::OpenedAgain).is_empty());
        }
    }
    for step in [NbkWhat::CardHash { known: true }, NbkWhat::End, NbkWhat::Payment { keeps_chain: true }] {
        assert!(text::text_missing(&step, &NbkReviewOf::NewNote, NbkTextFrom::NotShown).is_empty(), "{step:?}");
    }
}

/// Said of each note that brings a new key, so not of a "first" one; and the key opens nothing from before it.
#[test]
fn a_note_that_brings_a_key_says_what_it_means_for_the_later_ones() {
    let said = |later| text::first_note(NbkFirstNote::Yes { later }, "Ana").text;
    assert_eq!(
        said(None),
        "This note also carries what Ana needs to read your notes, so it costs more. Later ones cost less. Later notes to Ana reuse one \
         key from this note. If someone else gets that key or opens this note, they can read all later notes to Ana until the key is renewed."
    );
    assert!(said(Some(926)).contains(" Later ones cost about 926 sats. ") && !said(None).contains(['\n']));
    assert_eq!(text::first_note(NbkFirstNote::No, "Ana"), NbkNotice::default());
}

/// Each kind of transaction: who can read it, whether the page is hidden, and the button.
#[test]
fn what_the_bytes_say_decides_the_words_and_the_button() {
    use confirm::What as W;
    let line = |is: &W, to: &[&str]| text::what_line(&what(is), &to.iter().map(|t| t.to_string()).collect::<Vec<_>>());
    let contacts = |password| W::ToContacts { recipients: 2, password, with_earlier_key: false };
    assert_eq!(line(&contacts(false), &["Ana", "Ben"]), "Private note to Ana and Ben. Only you, Ana and Ben can read it.");
    assert_eq!(line(&contacts(true), &["Ana", "Ben"]), "Private note to Ana and Ben, with a password.");
    // A key that is used again is said, and what the password still does.
    let of_ana = |password, with_earlier_key| what(&W::ToContacts { recipients: 1, password, with_earlier_key });
    let said = |password, with_earlier_key| text::what_text(&of_ana(password, with_earlier_key), &["Ana".into()]);
    let again = "It uses the key of an earlier note again: whoever gets that key or opens that note ";
    let locked = "Only you and Ana can read it, and they need the password.";
    assert_eq!((said(false, false), said(true, false)), (String::new(), locked.into()));
    assert_eq!(said(false, true), format!("{again}can read this one too."));
    assert_eq!(said(true, true), format!("{locked} {again}needs only the password to read this one."));
    for (password, with_earlier_key) in [(false, false), (false, true), (true, false), (true, true)] {
        let small = text::what_detail(&of_ana(password, with_earlier_key));
        assert_eq!(small, "Anyone can still see that this notebook sent something to an address, and when.");
    }
    // The heading is the same with it.
    let one = |password, with_earlier_key| line(&W::ToContacts { recipients: 1, password, with_earlier_key }, &["Ana"]);
    assert_eq!((one(false, true), one(true, true)), (one(false, false), one(true, false)));
    assert_eq!(one(true, true), "Private note to Ana, with a password.");
    assert_eq!(line(&W::Myself { password: true }, &[]), "Private note to yourself, with a password.");
    assert_eq!(text::what_text(&what(&W::Myself { password: true }), &[]), "Only you can read it, and only with the password.");
    // Of many the heading says how many, and each name is in the line of what they get.
    let many: Vec<String> = (1..=16).map(|n| format!("Ana{n:02}")).collect();
    let all: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(line(&W::ToContacts { recipients: 16, password: false, with_earlier_key: false }, &all), "Private note to 16 people. Only you and they can read it.");
    assert!(line(&W::ToContacts { recipients: 3, password: false, with_earlier_key: false }, &all[..3]).contains("Ana03"));
    let costs = text::costs(Some(1), Some(1), &many, Some(1), Some(2), Some(3));
    let sent_to = &costs.lines.iter().find(|line| line.kind == NbkCostKind::SentTo).unwrap().label;
    assert!(many.iter().all(|name| sent_to.contains(name)));
    assert_eq!(text::what_line(&NbkWhat::Public { behind: NbkBehind::Nothing }, &many), "Public note to 16 people. Anyone can read it, forever.");
    for private in [contacts(false), contacts(true), W::Myself { password: false }, W::Myself { password: true }] {
        assert_eq!(text::send_button(&what(&private)), "Send private note");
        assert!(what(&private).hides_page());
    }
    // These are sent from other pages, or not at all.
    for other in [W::Payment { keeps_chain: true }, W::End, W::CannotSend(confirm::CannotSend::NotANote), W::CannotSend(confirm::CannotSend::BadCard)] {
        assert_eq!(text::send_button(&what(&other)), "");
        assert!(what(&other).hides_page());
    }
    // Nobody can make a `PublicText` out of the engine, so the public one is named here.
    let public = |behind| NbkWhat::Public { behind };
    assert_eq!(text::send_button(&public(NbkBehind::Nothing)), "Publish public note");
    assert!(!public(NbkBehind::Nothing).hides_page());
    let pointer = behind(&Some(confirm::Behind::CardPointer(std::array::from_fn(|i| i as u8))));
    assert!(matches!(&pointer, NbkBehind::CardPointer { id } if id.starts_with("1f1e") && id.ends_with("0100")));
    assert!(text::what_detail(&public(pointer)).contains("contact card"));
    assert_eq!(behind(&None), NbkBehind::Nothing);
}

/// The rest of `Facts` and of `Prepared`: nothing is lost on the way, and every warning says so in
/// its title.
#[test]
fn the_other_facts_of_the_engine_have_one_each() {
    use confirm::{LockTime, Role, Warning};
    let mut warnings = vec![
        warning(Warning::HighFee), warning(Warning::LockedUntilHeight(9)), warning(Warning::LockedUntilTime(9)),
        waits(send::InputWaits::OnOwn), waits(send::InputWaits::OnOthers),
    ];
    let new = [engine::WhyNew::First, engine::WhyNew::Ended, engine::WhyNew::Broken, engine::WhyNew::PassedOn];
    warnings.extend(new.into_iter().filter_map(starts_chain));
    assert_eq!(warnings.len(), 8, "only the first chain is no warning");
    for (i, why) in warnings.iter().enumerate() {
        let said = text::warning(*why, "Ana");
        assert!(!said.title.is_empty() && !said.text.is_empty(), "{why:?}");
        assert!(!warnings[..i].contains(why), "{why:?} twice");
    }
    assert!(text::warning(NbkWarn::LockedUntilHeight { height: 9 }, "").text.contains("block 10"));

    let roles = [
        Role::Data { bytes: Some(80) }, Role::Data { bytes: None }, Role::Recipient { name: Some("Ana".into()) },
        Role::Recipient { name: None }, Role::Change, Role::Unknown,
    ];
    let mut lines: Vec<_> = roles.iter().map(|r| text::output_line(&role(r), 294)).collect();
    lines.dedup();
    assert_eq!(lines.len(), 6);
    assert_eq!(text::output_line(&NbkOutputRole::Own { notebook: 1 }, 294), "294 sats to another address of yours");

    assert_eq!(lock_time(LockTime::None), NbkLockTime::Nothing);
    assert_eq!(lock_time(LockTime::Height(9)), NbkLockTime::Height { height: 9 });
    assert_eq!(lock_time(LockTime::Time(9)), NbkLockTime::Time { time: 9 });

    use pay::{After, WhyStays};
    let next = [After::ChainGoesOn, After::ChainAsBefore, After::ChainStops, After::AskAgain, After::ThenCard { more: 1 }, After::ThenEnd { more: 2 }, After::Ended];
    let said: Vec<_> = next.into_iter().map(|a| text::after_text(after(a))).collect();
    assert_eq!(said.iter().filter(|t| t.is_empty()).count(), 2, "{said:?}");
    let stay = [WhyStays::TooSmall, WhyStays::NotInABlock, WhyStays::TooMany, WhyStays::BeingSpent, WhyStays::LaterCard, WhyStays::OnlyAtTheEnd];
    let mut said: Vec<_> = stay.into_iter().map(|w| text::why_stays(why_stays(w))).collect();
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 6);
}

/// A note to contacts, to oneself and to everybody, as the engine takes them.
#[test]
fn each_kind_of_note_has_its_button() {
    let to: [send::To<'_>; 0] = [];
    let private = send::NewNote::Private { text: "a", to: &to, password: None, introduce: true };
    for (note, button) in [
        (send::NewNote::Public { text: "a", to: &[] }, "Review public note"),
        (private, "Review private note"),
        (send::NewNote::Myself { text: "a", password: Some(("b", cost(NbkPasswordCost::Strong))) }, "Review private note"),
    ] {
        let page = readers(&note);
        assert_eq!(text::review_button(page), button);
        assert_eq!(page.hides_page(), button == "Review private note");
    }
}

/// The real back from each page, and from a review to the page it was opened from.
#[test]
fn back_leaves_each_page_to_where_it_came_from() {
    let stop = std::sync::atomic::AtomicBool::new(false);
    for (name, way) in [
        ("nbk-write", &[Route::NbkNotebook, Route::NbkList][..]),
        ("nbk-review", &[Route::NbkWrite, Route::NbkNotebook]),
        ("nbk-review-higher-fee", &[Route::NbkFaster, Route::NbkNotebook]),
        ("nbk-review-send-again", &[Route::NbkNotebook, Route::NbkList]),
        ("nbk-sent", &[Route::NbkNotebook, Route::NbkList]),
        ("nbk-faster", &[Route::NbkNotebook, Route::NbkList]),
    ] {
        let mut st = boot(true);
        st.view = crate::fixture(name).unwrap();
        for to in way {
            assert!(st.nav_back(&stop, &mut |_| {}), "{name}");
            assert_eq!(st.view.ui.screen, *to, "{name}");
        }
    }
}

/// "Send again" and then no: the earlier entry is as it was, the notebook waits for it, and only
/// that one can be sent. With the real answer and the real back; whoever wires `Answer` keeps this.
#[test]
fn leaving_a_send_again_review_leaves_the_earlier_entry_not_sure() {
    let mut st = boot(true);
    st.view = crate::fixture("nbk-review-send-again").unwrap();
    let NbkReviewOf::SendAgain { id: earlier } = st.view.nbk_review.of.clone() else { panic!("not a send-again") };
    let review = st.view.nbk_review.id.clone();
    assert_ne!(review, earlier, "the new bytes are others than the stored ones");
    let before = st.view.nbk.clone();
    st.dispatch_nbk(NbkAction::Answer(review, NbkAsk::FirstPublicNote, NbkAnswer::NotNow));
    assert!(st.view.ui.screen == Route::NbkNotebook || st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
    let v = &st.view;
    assert!(v.ui.screen == Route::NbkNotebook && v.nbk == before);
    let [one] = &v.nbk.waiting[..] else { panic!("one entry waits") };
    assert!(one.id == earlier && !one.sent && one.offer == NbkOffer::SendAgain);
    assert!(v.nbk.waits_for.iter().any(|w| w.why == NbkWhy::EarlierNotSure && w.stops == NbkStops::Everything));
}

/// Text, password and a pasted address (which can be anything that was in the clipboard) are in the
/// actions, and `Debug` of an action, as a log would print it, has none of them.
#[test]
fn no_action_prints_the_text_or_the_password() {
    let typed = [
        NbkAction::NoteText("PRIVATE WORDS".into()),
        NbkAction::NotePassword("PRIVATE WORDS".into()),
        NbkAction::NotePasswordAgain("PRIVATE WORDS".into()),
        NbkAction::AddAddress("PRIVATE WORDS".into()),
    ];
    for action in typed {
        assert!(every_action().iter().any(|a| std::mem::discriminant(a) == std::mem::discriminant(&action)));
        for said in [format!("{action:?}"), format!("{:?}", crate::Action::Nbk(action.clone())), format!("{action:#?}")] {
            assert!(!said.contains("PRIVATE") && said.contains("redacted"), "{said}");
        }
    }
}

/// Public bytes of a draft that was private, and the other way round, are not what was meant.
#[test]
fn the_review_is_of_what_was_typed_and_for_whom() {
    let draft = |readers, introduce| Draft { text: " the door ".into(), readers, to: Vec::new(), password: None, introduce };
    // The type wipes this copy of the text.
    let text: Option<zeroize::Zeroizing<String>> = cleaned(" the door ");
    let text = text.as_ref().map(|text| text.as_str());
    for readers in [NbkReaders::Everyone, NbkReaders::Contacts, NbkReaders::Myself, NbkReaders::NotChosen] {
        let public = readers == NbkReaders::Everyone;
        assert!(is_meant(&draft(readers, false), public, false, if public { None } else { text }), "{readers:?}");
        assert!(!is_meant(&draft(readers, false), !public, false, text), "{readers:?}");
        assert!(!is_meant(&draft(readers, false), !public, false, None), "{readers:?}");
    }
    let of = |introduce, brings, opened| is_meant(&draft(NbkReaders::Contacts, introduce), false, brings, opened);
    assert!(of(true, true, text) && !of(true, false, text) && !of(false, true, text));
    assert!(!of(false, false, None) && !of(false, false, Some("the window")));
    let empty = Draft { text: "".into(), ..draft(NbkReaders::Myself, false) };
    assert!(!is_meant(&empty, false, false, None), "no text on either side is no match");
}

/// Everything on the way of a note has the large stack: Rust's own 2 MiB hold for no thread here.
#[test]
fn the_threads_that_write_notes_have_a_large_stack() {
    // One array, and no copy of it: more than the 2 MiB, and well within the 8.
    let deep = || {
        let mut there = [1u8; 5 << 20];
        std::hint::black_box(&mut there).iter().map(|b| *b as usize).sum::<usize>()
    };
    assert_eq!(super::pending::worker("deep").spawn(deep).unwrap().join().unwrap(), 5 << 20);
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |file: &str| std::fs::read_to_string(src.join(file)).unwrap();
    let driver = read("driver.rs");
    let shell = driver.split("Builder::new()").nth(1).unwrap();
    assert!(shell.split(".spawn(").next().unwrap().contains(".stack_size(crate::app::pending::STACK)"));
    let pending = read("app/pending.rs");
    let lane = pending.split("pub fn spawn_scan_lane_worker").nth(1).unwrap();
    assert!(lane.lines().nth(1).unwrap().contains("worker(\"scan-lane\").spawn("));
    for file in ["nbk.rs", "nbk_acts.rs", "nbk_cards.rs", "nbk_own.rs", "nbk_people.rs", "nbk_send.rs", "nbk_work.rs", "nbk_write.rs"] {
        let code = read(&format!("app/{file}"));
        assert!(!code.contains("thread::spawn(") && !code.contains("Builder::new()"), "{file}");
    }
}

/// What stops a second review of the same note is only what the owner can change.
#[test]
fn a_passing_failure_stops_no_second_review() {
    use NbkRefused as R;
    let why = NbkWhy::EarlierNotSure;
    for passes in [R::ServerMissing, R::LookAgain, R::WaitForABlock, R::NotebookWaits { why }, R::OwnCardsWait { why }, R::NotEnoughBitcoin, R::Locked] {
        assert!(!passes.needs_a_change(), "{passes:?}");
    }
    for stays in [R::TextTooLong, R::NoContactCard { recipient: 0 }, R::FeeTooLow { least: 1 }, R::NotWhatWasMeant { problems: vec![] }, R::InABlock] {
        assert!(stays.needs_a_change(), "{stays:?}");
    }
}

use std::cell::Cell;

use super::*;
use CloudAvailability::*;

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const WIF: &str = "L4rK1yDtCWekvXuE6oXD9jCYfFNV2cWRpVuPLBcCU2z8TrisoyY1";
const FOREIGN: &[u8] = b"graffito-backup-v2\nwhat a newer build knows";
const DAMAGED: &[u8] = b"graffito-backup-v1\nid=";

fn new() -> (MemBlockStore, BlockStore) {
    let mem = MemBlockStore::new();
    (mem.clone(), BlockStore::new(Box::new(mem)))
}

fn record(material: &str) -> Vec<u8> {
    key_record(material).unwrap().1.to_vec()
}

fn is_tombstone(mem: &MemBlockStore) -> bool {
    mem.entry() == Some((tombstone().to_vec(), false))
}

fn stamp(availability: CloudAvailability, state: BackupEntryState) -> BackupStamp {
    BackupStamp { availability, state, fresh: true }
}

/// The checks, one look, ONE store with the cloud flag on, one compare.
#[test]
fn a_write_is_one_store_and_one_read_back() {
    let (mem, store) = new();
    let (did, now) = store.write(PHRASE, None, &[], || true);
    assert_eq!((did, now), (BackupWrite::Stored, stamp(Available, BackupEntryState::Live(backup_id(PHRASE)))));
    let calls = [MemCall::EndToEnd, MemCall::Peek, MemCall::Store { cloud: true, tombstone: false }, MemCall::Compare];
    assert_eq!(mem.take_calls(), calls);
    assert!(mem.entry() == Some((record(PHRASE), true)));
}

/// The user decided otherwise while the checks ran: neither is sent. It is asked last,
/// after the saved key was opened.
#[test]
fn a_job_nobody_wants_any_more_sends_nothing() {
    let (mem, store) = new();
    assert_eq!(store.write(PHRASE, None, &[], || false).0, BackupWrite::Overtaken);
    assert_eq!(mem.entry(), None);
    mem.put(&record(PHRASE), true);
    let opened = Cell::new(false);
    let own_key = || {
        opened.set(true);
        true
    };
    let (did, now) = store.clear(backup_id(PHRASE), ClearFor::TurnedOff, false, own_key, || {
        assert!(opened.get());
        false
    });
    assert_eq!((did, now), (BackupClear::Overtaken, stamp(Available, BackupEntryState::Live(backup_id(PHRASE)))));
    assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0);
}

/// The same for a clear: the tombstone, with the cloud flag off.
#[test]
fn a_clear_is_one_store_and_one_read_back() {
    let (mem, store) = new();
    mem.put(&record(PHRASE), true);
    let (did, now) = store.clear(backup_id(PHRASE), ClearFor::Removed, false, || panic!("not its own key"), || true);
    assert_eq!((did, now), (BackupClear::Cleared, stamp(Available, BackupEntryState::Cleared)));
    let calls = [MemCall::EndToEnd, MemCall::Peek, MemCall::Store { cloud: false, tombstone: true }, MemCall::Compare];
    assert_eq!(mem.take_calls(), calls);
    assert!(is_tombstone(&mem));
}

#[test]
fn nothing_is_written_unless_available() {
    for (set, says) in [
        ((|m| m.set_end_to_end(Ok(false))) as fn(&MemBlockStore), NotReady),
        (|m| m.set_end_to_end(Err(CallError::TimedOut)), Unknown),
        (|m| m.set_end_to_end(Err(CallError::NotSupported)), Unknown),
        (|m| m.set_end_to_end(Err(CallError::Failed(Some(8)))), Unknown),
        (|m| m.set_screen_lock(Ok(false)), NoScreenLock),
        (|m| m.set_screen_lock(Err(CallError::Failed(None))), Unknown),
        (|m| m.set_play_services(false), NoPlayServices),
        (|m| m.next_read_fails(CallError::TimedOut), Unknown),
    ] {
        let (mem, store) = new();
        set(&mem);
        let (did, now) = store.write(PHRASE, None, &[], || true);
        assert_eq!((did, now.availability), (BackupWrite::NotNow(says), says));
        assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0, "{says:?}");
        assert!(mem.entry().is_none());
    }
}

/// A missing screen lock is found also when the encryption check would say yes.
#[test]
fn every_condition_counts_on_its_own() {
    let (mem, store) = new();
    assert_eq!(store.probe().availability, Available);
    mem.set_screen_lock(Ok(false));
    assert_eq!(store.probe().availability, NoScreenLock);
}

/// The entry is read whatever the checks say: a restored phone says "not ready".
#[test]
fn a_probe_reads_the_entry_whatever_the_checks_say() {
    let (mem, store) = new();
    mem.put(&record(PHRASE), true);
    let live = BackupEntryState::Live(backup_id(PHRASE));
    mem.set_end_to_end(Ok(false));
    assert_eq!(store.probe(), stamp(NotReady, live));
    mem.set_end_to_end(Err(CallError::TimedOut));
    assert_eq!(store.probe(), stamp(Unknown, live));
    mem.set_screen_lock(Ok(false));
    assert_eq!(store.probe(), stamp(NoScreenLock, live));
    // and the probe that does not read keeps what was found
    mem.take_calls();
    mem.set_screen_lock(Ok(true));
    mem.set_end_to_end(Ok(true));
    assert_eq!(store.probe_availability(stamp(Unknown, live)), stamp(Available, live));
    assert_eq!(mem.take_calls(), [MemCall::EndToEnd]);
    // a read without an answer leaves nothing that looks like "no backup"
    mem.next_read_fails(CallError::NotSupported);
    assert_eq!(store.probe(), stamp(Unknown, BackupEntryState::Unread));
    mem.set_play_services(false);
    assert_eq!(store.probe(), stamp(NoPlayServices, BackupEntryState::Unread));
}

/// Another key's record and a foreign one stay, unless this very one was agreed to.
#[test]
fn another_record_is_replaced_only_with_an_acknowledgement() {
    let foreign = |mem: &MemBlockStore, store: &BlockStore| {
        mem.put(FOREIGN, true);
        match store.probe().state {
            BackupEntryState::Foreign(token) => token,
            other => panic!("{other:?}"),
        }
    };
    for (bytes, is_foreign) in [(record(WIF), false), (FOREIGN.to_vec(), true)] {
        let (mem, store) = new();
        let other = if is_foreign { foreign(&mem, &store) } else { backup_id(WIF) };
        for (ack, removed) in [(None, vec![]), (Some(backup_id("no such key")), vec![backup_id("nor this")]), (Some(backup_id(PHRASE)), vec![])] {
            mem.put(&bytes, true);
            mem.take_calls();
            assert_eq!(store.write(PHRASE, ack, &removed, || true).0, BackupWrite::OtherRecord(other));
            assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0);
            assert!(mem.entry() == Some((bytes.clone(), true)));
        }
        for (ack, removed) in [(Some(other), vec![]), (None, vec![other])] {
            mem.put(&bytes, true);
            assert_eq!(store.write(PHRASE, ack, &removed, || true).0, BackupWrite::Stored);
            assert!(mem.entry() == Some((record(PHRASE), true)));
        }
    }
}

#[test]
fn a_write_over_its_own_or_a_cleared_record_asks_nothing() {
    for there in [record(PHRASE), tombstone().to_vec()] {
        let (mem, store) = new();
        mem.put(&there, false);
        assert_eq!(store.write(PHRASE, None, &[], || true).0, BackupWrite::Stored);
        assert!(mem.entry() == Some((record(PHRASE), true)));
    }
}

/// Our first line and then something unknown may be a key of a later format: neither a
/// write nor a clear of the own key takes it, only a yes to this very record.
#[test]
fn a_record_that_begins_like_ours_is_not_touched_without_a_yes() {
    let later = |n: u8| [b"graffito-backup-v1\nsealed=".as_slice(), &[n; 40]].concat();
    let (mem, store) = new();
    mem.put(&later(1), true);
    let BackupEntryState::Foreign(token) = store.probe().state else { panic!() };
    let id = backup_id(PHRASE);
    assert_eq!(store.write(PHRASE, None, &[], || true).0, BackupWrite::OtherRecord(token));
    for why in [ClearFor::TurnedOff, ClearFor::LockGone, ClearFor::Removed] {
        mem.set_screen_lock(Ok(why != ClearFor::LockGone));
        for anyway in [false, true] {
            assert_eq!(store.clear(id, why, anyway, || true, || true).0, BackupClear::NothingToClear, "{why:?}");
        }
    }
    mem.set_screen_lock(Ok(true));
    // Another one came after the yes.
    mem.put(&later(2), true);
    assert!(matches!(store.write(PHRASE, Some(token), &[token], || true).0, BackupWrite::OtherRecord(_)));
    assert_eq!(store.clear(token, ClearFor::Removed, false, || panic!(), || true).0, BackupClear::NothingToClear);
    assert!(mem.entry() == Some((later(2), true)));
    mem.put(&later(1), true);
    assert_eq!(store.clear(token, ClearFor::Removed, false, || panic!(), || true).0, BackupClear::Cleared);
    mem.put(&later(1), true);
    assert_eq!(store.write(PHRASE, Some(token), &[], || true).0, BackupWrite::Stored);
}

#[test]
fn a_text_that_is_no_key_is_not_written() {
    let (mem, store) = new();
    assert_eq!(store.write(" ", None, &[], || true).0, BackupWrite::NotAKeyText);
    assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0);
}

/// This phone's own key has to open, as the last thing before the store; else the
/// record may be the only copy.
#[test]
fn an_own_clear_needs_the_own_key() {
    for why in [ClearFor::TurnedOff, ClearFor::LockGone] {
        let there = record(PHRASE);
        let (mem, store) = new();
        mem.put(&there, true);
        mem.set_screen_lock(Ok(why == ClearFor::TurnedOff));
        let checks: &[MemCall] = if why == ClearFor::TurnedOff { &[MemCall::EndToEnd, MemCall::Peek] } else { &[MemCall::Peek] };
        let id = backup_id(PHRASE);
        assert_eq!(store.clear(id, why, false, || false, || true).0, BackupClear::OwnKeyNotOpen);
        assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0);
        assert!(mem.entry() == Some((there, true)));
        let asked = Cell::new(false);
        let own_key = || {
            asked.set(true);
            assert_eq!(mem.take_calls(), checks, "asked after the look and before the store");
            true
        };
        assert_eq!(store.clear(id, why, false, own_key, || true).0, BackupClear::Cleared);
        assert!(asked.get() && is_tombstone(&mem));
    }
}

/// Each reason with each answer of the clear's own check. With a screen lock, also one
/// that came back since the clear was asked for, a clear for its loss sends nothing and
/// does not open the key; one the user asked for goes out all the same.
#[test]
fn a_clear_for_a_lost_screen_lock_needs_it_to_be_gone_still() {
    let answers = [(Ok(false), Ok(false), NoScreenLock), (Ok(true), Ok(false), NotReady), (Ok(true), Ok(true), Available), (Ok(true), Err(CallError::TimedOut), Unknown)];
    for (screen_lock, end_to_end, says) in answers {
        for why in [ClearFor::LockGone, ClearFor::TurnedOff, ClearFor::Removed] {
            for (there, anyway) in [(Some(record(PHRASE)), false), (None, true)] {
                let (mem, store) = new();
                if let Some(there) = &there {
                    mem.put(there, true);
                }
                mem.set_screen_lock(screen_lock);
                mem.set_end_to_end(end_to_end);
                let opened = Cell::new(false);
                let own_key = || {
                    opened.set(true);
                    true
                };
                let goes = says != Unknown && (why != ClearFor::LockGone || says == NoScreenLock);
                let (did, now) = store.clear(backup_id(PHRASE), why, anyway, own_key, || true);
                assert_eq!(did, if goes { BackupClear::Cleared } else { BackupClear::NotNow(says) }, "{why:?} {says:?}");
                assert_eq!(MemBlockStore::stores(&mem.take_calls()), usize::from(goes), "{why:?} {says:?}");
                assert_eq!(opened.get(), goes && why.own_key(), "{why:?} {says:?}");
                assert_eq!(now.availability, says);
                assert!(if goes { is_tombstone(&mem) } else { mem.entry() == there.map(|t| (t, true)) });
            }
        }
    }
}

/// Only the record that is meant goes, and the key is not opened for nothing.
#[test]
fn a_clear_leaves_every_other_record() {
    let own_key = || -> bool { panic!("opened the saved key for nothing") };
    for (there, why) in [
        (record(WIF), ClearFor::TurnedOff),
        (record(WIF), ClearFor::Removed),
        (FOREIGN.to_vec(), ClearFor::TurnedOff),
        (FOREIGN.to_vec(), ClearFor::Removed),
        (DAMAGED.to_vec(), ClearFor::TurnedOff),
        (DAMAGED.to_vec(), ClearFor::Removed),
    ] {
        for anyway in [false, true] {
            let (mem, store) = new();
            mem.put(&there, true);
            assert_eq!(store.clear(backup_id(PHRASE), why, anyway, own_key, || true).0, BackupClear::NothingToClear);
            assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0);
            assert!(mem.entry() == Some((there.clone(), true)));
        }
    }
    // A removed foreign record goes by its token.
    let (mem, store) = new();
    mem.put(FOREIGN, true);
    let BackupEntryState::Foreign(token) = store.probe().state else { panic!() };
    assert_eq!(store.clear(token, ClearFor::Removed, false, own_key, || true).0, BackupClear::Cleared);
    assert!(is_tombstone(&mem));
}

/// Who never had a backup makes no store; only `anyway` does, with the own key open.
#[test]
fn a_missing_entry_counts_as_cleared() {
    for there in [None, Some(tombstone().to_vec())] {
        let (mem, store) = new();
        if let Some(there) = &there {
            mem.put(there, false);
        }
        let id = backup_id(PHRASE);
        assert_eq!(store.clear(id, ClearFor::TurnedOff, false, || true, || true).0, BackupClear::NothingToClear);
        assert_eq!(store.clear(id, ClearFor::TurnedOff, true, || false, || true).0, BackupClear::OwnKeyNotOpen);
        assert_eq!(MemBlockStore::stores(&mem.take_calls()), 0);
        assert_eq!(store.clear(id, ClearFor::TurnedOff, true, || true, || true).0, BackupClear::Cleared);
        assert_eq!(MemBlockStore::stores(&mem.take_calls()), 1);
    }
}

/// A clear goes out without the encryption check, but not without an answer.
#[test]
fn a_clear_needs_an_answered_check() {
    let id = backup_id(PHRASE);
    for (screen_lock, end_to_end, play, says) in [
        (Ok(true), Ok(false), true, Ok(())),
        (Ok(false), Ok(false), true, Ok(())),
        (Ok(true), Err(CallError::TimedOut), true, Err(Unknown)),
        (Err(CallError::Failed(None)), Ok(true), true, Err(Unknown)),
        (Ok(true), Ok(true), false, Err(NoPlayServices)),
    ] {
        let (mem, store) = new();
        mem.put(&record(PHRASE), true);
        mem.set_screen_lock(screen_lock);
        mem.set_end_to_end(end_to_end);
        mem.set_play_services(play);
        let did = store.clear(id, ClearFor::Removed, false, || panic!(), || true).0;
        match says {
            Ok(()) => assert!(did == BackupClear::Cleared && is_tombstone(&mem)),
            Err(why) => assert!(did == BackupClear::NotNow(why) && !is_tombstone(&mem)),
        }
    }
}

/// While a store has no answer nothing else is sent, whoever asks; then the entry
/// says what became of it.
#[test]
fn a_late_store_holds_everything_until_it_ends() {
    let (mem, store) = new();
    mem.next_store(StoreMode::Late { after: 9, lands: true, end: Ok(()) });
    let (did, now) = store.write(PHRASE, None, &[], || true);
    assert_eq!((did, now), (BackupWrite::Pending, stamp(Unknown, BackupEntryState::Unread)));
    assert_eq!(store.late_store(), LateStore::Pending);
    mem.take_calls();
    // One unseen read for each probe, and nothing else.
    assert_eq!(store.clear(backup_id(PHRASE), ClearFor::TurnedOff, true, || panic!(), || true).0, BackupClear::NotNow(Unknown));
    assert_eq!(store.write(WIF, None, &[], || true).0, BackupWrite::NotNow(Unknown));
    assert_eq!(store.probe(), stamp(Unknown, BackupEntryState::Unread));
    assert_eq!(store.read_verified(&[]).unwrap_err(), BACKUP_NO_ANSWER);
    assert_eq!(mem.take_calls(), [MemCall::Discarded; 3]);
    mem.settle();
    assert_eq!(store.late_store(), LateStore::Ended { well: true });
    assert_eq!(store.probe(), stamp(Available, BackupEntryState::Live(backup_id(PHRASE))));
    // On, off: the last one wins, since nothing overtook the first.
    assert_eq!(store.clear(backup_id(PHRASE), ClearFor::TurnedOff, false, || true, || true).0, BackupClear::Cleared);
    assert_eq!(store.late_store(), LateStore::None);
    assert!(is_tombstone(&mem));
}

/// A held store ends when a probe's unseen read gets through, or as a failure.
#[test]
fn a_held_store_can_be_freed_and_can_fail() {
    let (mem, store) = new();
    mem.next_store(StoreMode::Never { read_frees: true });
    assert_eq!(store.write(PHRASE, None, &[], || true).0, BackupWrite::Pending);
    assert_eq!(store.probe().state, BackupEntryState::Live(backup_id(PHRASE)));

    let (mem, store) = new();
    mem.next_store(StoreMode::Late { after: 1, lands: false, end: Err(CallError::Failed(None)) });
    assert_eq!(store.write(PHRASE, None, &[], || true).0, BackupWrite::Pending);
    store.probe();
    assert_eq!(store.late_store(), LateStore::Ended { well: false });
    assert_eq!(store.probe(), stamp(Available, BackupEntryState::None));
}

/// Never answered: unknown for this process, with one unseen read in all while that
/// is unanswered too, and none without Play services. The next process is free.
#[test]
fn a_store_that_never_ends_blocks_this_process_only() {
    let (mem, store) = new();
    mem.next_store(StoreMode::Never { read_frees: false });
    assert_eq!(store.write(PHRASE, None, &[], || true).0, BackupWrite::Pending);
    mem.take_calls();
    mem.set_play_services(false);
    assert_eq!(store.probe().availability, Unknown);
    assert!(mem.take_calls().is_empty(), "no call without Play services");
    mem.set_play_services(true);
    mem.keep_discarded_reads();
    for _ in 0..3 {
        assert_eq!(store.probe(), stamp(Unknown, BackupEntryState::Unread));
    }
    assert_eq!(mem.take_calls(), [MemCall::Discarded]);
    mem.restart();
    assert_eq!(store.probe(), stamp(Available, BackupEntryState::None));
}

/// Status 20 and "not supported" are no failures; the read after them says what
/// is there, landed or not.
#[test]
fn errors_are_followed_by_a_read_and_only_a_failure_is_one() {
    let mine = BackupEntryState::Live(backup_id(PHRASE));
    for lands in [false, true] {
        for (error, did) in [
            (CallError::Suspended, BackupWrite::Unsettled),
            (CallError::NotSupported, BackupWrite::NotNow(Unknown)),
            (CallError::Failed(Some(8)), BackupWrite::Failed(Some(8))),
        ] {
            let (mem, store) = new();
            mem.next_store(StoreMode::Error { error, lands });
            let (got, now) = store.write(PHRASE, None, &[], || true);
            assert_eq!((got, now.state), (did, if lands { mine } else { BackupEntryState::None }), "{error:?}");
            assert_eq!(mem.take_calls().last(), Some(&MemCall::Peek));
        }
        let (mem, store) = new();
        mem.put(&record(PHRASE), true);
        mem.next_store(StoreMode::Error { error: CallError::Suspended, lands });
        let (got, now) = store.clear(backup_id(PHRASE), ClearFor::Removed, false, || panic!(), || true);
        assert_eq!((got, now.state), (BackupClear::Unsettled, if lands { BackupEntryState::Cleared } else { mine }));
    }
}

/// "OK" counts only with the exact bytes read back.
#[test]
fn a_store_counts_only_when_it_reads_back_exactly() {
    let (mem, store) = new();
    mem.next_store(StoreMode::Wrong(b"graffito-backup-v1\ncleared\n\n"));
    mem.put(&record(PHRASE), true);
    let (did, now) = store.clear(backup_id(PHRASE), ClearFor::Removed, false, || panic!(), || true);
    assert!(did == BackupClear::NotReadBack && matches!(now.state, BackupEntryState::Foreign(_)));

    let (mem, store) = new();
    mem.next_store(StoreMode::Wrong(&[0; 90]));
    let (did, now) = store.write(PHRASE, None, &[], || true);
    assert!(did == BackupWrite::NotReadBack && matches!(now.state, BackupEntryState::Foreign(_)));
}

/// A store of an earlier process lands after this one's first look. This one's own
/// store comes behind it and stays; what lands later still shows at the next look.
#[test]
fn a_store_of_a_process_that_died_is_settled_by_a_later_one() {
    let (mem, store) = new();
    let id = backup_id(PHRASE);
    mem.next_store(StoreMode::Late { after: 100, lands: true, end: Ok(()) });
    store.write(PHRASE, None, &[], || true);
    mem.restart();
    assert_eq!(store.probe().state, BackupEntryState::None);
    assert_eq!(store.clear(id, ClearFor::Removed, true, || panic!(), || true).0, BackupClear::Cleared);
    mem.settle();
    assert!(is_tombstone(&mem));
    mem.put(&record(PHRASE), true);
    assert_eq!(store.probe().state, BackupEntryState::Live(id));
}

/// A crash of the phone can take back what was read back; the next look sees it.
#[test]
fn a_crash_of_the_phone_can_bring_the_old_entry_back() {
    let (mem, store) = new();
    let id = backup_id(PHRASE);
    store.write(PHRASE, None, &[], || true);
    assert_eq!(store.clear(id, ClearFor::Removed, false, || panic!(), || true).0, BackupClear::Cleared);
    mem.crash_of_the_phone();
    assert_eq!(store.probe().state, BackupEntryState::Live(id));
    mem.crash_of_the_phone();
    assert_eq!(store.probe().state, BackupEntryState::Live(id), "one store is lost, not two");
}

/// The key text comes out for one whole record that was not removed; one read.
#[test]
fn the_verified_read_gives_only_a_whole_record_that_was_not_removed() {
    let (mem, store) = new();
    mem.put(&record(PHRASE), true);
    // "Not ready" is how a restored phone starts.
    mem.set_end_to_end(Ok(false));
    assert_eq!(store.read_verified(&[backup_id(WIF)]).unwrap().unwrap().as_str(), PHRASE);
    assert_eq!(mem.take_calls(), [MemCall::Read]);
    assert!(store.read_verified(&[backup_id(WIF), backup_id(PHRASE)]).unwrap().is_none());
    let mut wrong_id = record(PHRASE);
    let id_of_another = backup_id(WIF).to_hex();
    wrong_id[22..54].copy_from_slice(id_of_another.as_bytes());
    for bad in [&wrong_id[..], DAMAGED, FOREIGN, b"", &tombstone()] {
        mem.put(bad, true);
        assert_eq!(store.read_verified(&[]).unwrap_err(), BACKUP_DAMAGED);
    }
    mem.empty();
    assert_eq!(store.read_verified(&[]).unwrap_err(), BACKUP_DAMAGED);
    mem.put(&record(PHRASE), true);
    mem.next_read_fails(CallError::TimedOut);
    assert_eq!(store.read_verified(&[]).unwrap_err(), BACKUP_NO_ANSWER);
    mem.set_play_services(false);
    assert_eq!(store.read_verified(&[]).unwrap_err(), BACKUP_NO_ANSWER);
}

/// The log lines and errors are fixed words.
#[test]
fn no_result_shows_an_id_or_a_length() {
    let id = backup_id(PHRASE);
    let shown = format!("{:?} {:?} {:?}", BackupWrite::OtherRecord(id), stamp(Available, BackupEntryState::Live(id)), Unsettled::Write(id));
    assert!(!shown.contains(&id.to_hex()[..6]), "{shown}");
    let src = include_str!("block_store.rs");
    let printed: Vec<&str> = src.lines().map(str::trim).filter(|l| l.contains("println!")).collect();
    assert_eq!(
        printed,
        [
            r#"eprintln!("cb: cloud-backup write {} entry={}", word(did), entry_word(stamp.state));"#,
            r#"eprintln!("cb: cloud-backup clear {} entry={}", clear_word(did), entry_word(stamp.state));"#,
        ]
    );
}

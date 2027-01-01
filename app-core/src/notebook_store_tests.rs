//! Tests of `notebook_store`, on real files, with published test mnemonics and signed
//! transactions of a made-up chain.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::OnceLock;

use notes_core::note_format::build::{end as last_one, payment, pay_to_notebook, Draft, FeeRate, Payment, Unsigned};
use notes_core::note_format::card_record::{own_card_records, Present, WrittenCard};
use notes_core::note_format::coins::{
    end_input, note_input, Cards, Coin, EndInput, Facts as ChainFacts, NoteInput, OpenChain, Place,
};
use notes_core::note_format::contact::Standing;
use notes_core::note_format::signed::Signed;
use notes_core::tx::TxOut;

use super::*;
use crate::chain::{AddrStats, EsploraTx};
use crate::identity::{index_fp8, parse_key_material, KeyMaterial};
use crate::notebook_account::RECEIVE;
use crate::notebook_confirm::{Lookups, Meant, MeantBehind, Paid};
use crate::notebook_scan::{find_notebooks, scan_notebook, search_notebook, NotebookSource, Reach};
use crate::notebook_tx::sign;

const PHRASE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHER: &str = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong";
const NET: Network = Network::Regtest;
const DEEP: Answer = Answer::InBlock { confirmations: FINAL };
const TEXT: &str = "Meet me at noon";

// --- a disk that fails ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// Nothing was written.
    Before,
    /// Half of the bytes are in the unfinished file.
    During,
    /// The new file is in place, and the error comes after that.
    After,
}

thread_local! {
    /// How many writes this thread began.
    static WRITES: Cell<usize> = const { Cell::new(0) };
    /// Which of them fails, and how.
    static FAULT: Cell<Option<(usize, Fault)>> = const { Cell::new(None) };
}

thread_local! {
    /// A file that is set aside is moved, and the system reports an error all the same.
    static LATE_ERROR: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn late_error() -> std::io::Result<()> {
    if LATE_ERROR.get() { Err(ErrorKind::StorageFull.into()) } else { Ok(()) }
}

fn fail_at(write: usize, fault: Fault) {
    WRITES.set(0);
    FAULT.set(Some((write, fault)));
}

fn heal() {
    FAULT.set(None);
}

const BROKEN: StoreError = StoreError::Disk(ErrorKind::StorageFull);

/// Called before each write.
pub(super) fn fault(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    WRITES.set(WRITES.get() + 1);
    match FAULT.get() {
        Some((n, Fault::Before)) if n == WRITES.get() => Err(BROKEN),
        Some((n, Fault::During)) if n == WRITES.get() => {
            let name = format!("{}.tmp", path.file_name().unwrap().to_str().unwrap());
            std::fs::write(path.with_file_name(name), &bytes[..bytes.len() / 2]).unwrap();
            Err(BROKEN)
        }
        _ => Ok(()),
    }
}

/// Called after each rename.
pub(super) fn fault_after() -> Result<(), StoreError> {
    match FAULT.get() {
        Some((n, Fault::After)) if n == WRITES.get() => Err(BROKEN),
        _ => Ok(()),
    }
}

// --- a phrase, its keys and a folder ---

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("graffito-nbk-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn files(&self) -> Files {
        Files::new(&self.0, NET, "73c5da0a", |_| Ok(())).unwrap()
    }

    fn names(&self) -> Vec<String> {
        let list = |dir: &Path| -> Vec<String> {
            let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
            entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
        };
        let (mut outside, inside) = (list(&self.0), list(&self.0.join(LOCAL)));
        outside.retain(|name| name != LOCAL);
        // Each file is where it belongs.
        assert!(outside.iter().all(|name| name.starts_with("nbk-index-")), "{outside:?}");
        assert!(!inside.iter().any(|name| name.starts_with("nbk-index-")), "{inside:?}");
        let mut names: Vec<_> = [outside, inside].concat().into_iter().filter(|name| name != LOCK).collect();
        names.sort();
        names
    }

    fn at(&self, name: &str) -> PathBuf {
        let dir = if name.starts_with("nbk-index-") { self.0.clone() } else { self.0.join(LOCAL) };
        dir.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOOK: &str = "nbk-book-regtest-73c5da0a-0.json";
const INDEX: &str = "nbk-index-regtest-73c5da0a.json";
const SCAN: &str = "nbk-scan-regtest-73c5da0a-0.json";

fn material(words: &str) -> KeyMaterial {
    parse_key_material(words, NET).unwrap()
}

fn keys_of(words: &str, network: Network, number: u32) -> NotebookKeys {
    NotebookKeys::from_key(&material(words), network, number).unwrap()
}

fn keys() -> &'static NotebookKeys {
    static MADE: OnceLock<NotebookKeys> = OnceLock::new();
    MADE.get_or_init(|| keys_of(PHRASE, NET, 0))
}

fn cards_from(words: &str, number: u32) -> OwnCards {
    let keys = keys_of(words, NET, number);
    crate::notebook_keys::CardsToMake::of(&material(words), keys.notebook()).unwrap().make().unwrap()
}

fn own() -> &'static OwnCards {
    static MADE: OnceLock<OwnCards> = OnceLock::new();
    MADE.get_or_init(|| cards_from(PHRASE, 0))
}

fn second() -> &'static OwnCards {
    static MADE: OnceLock<OwnCards> = OnceLock::new();
    MADE.get_or_init(|| cards_from(PHRASE, 1))
}

fn script(chain: usize, index: u32) -> Vec<u8> {
    keys().notebook().address(chain, index).unwrap().spk
}

fn stranger() -> Vec<u8> {
    [&[0, 20][..], &[7; 20]].concat()
}

fn new_book(dir: &Dir) -> Book {
    let files = dir.files();
    let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
    files.new_notebook(keys(), &mut slot, &mut Index::default(), unused(keys()), "Diary").unwrap()
}

fn unused(keys: &NotebookKeys) -> NeverUsed {
    match keys.notebook().number() {
        0 => NeverUsed::phrase_just_made(keys.notebook()).unwrap(),
        _ => NeverUsed::as_if_searched(keys.notebook()),
    }
}

fn open(dir: &Dir) -> Opened {
    dir.files().open_book(keys(), own()).unwrap()
}

fn good(dir: &Dir) -> Book {
    match open(dir) {
        Opened::Good(book) => *book,
        Opened::Restore(r) => panic!("{:?}", r.why()),
        Opened::Newer => panic!("newer"),
    }
}

fn restoring(dir: &Dir) -> Restoring {
    match open(dir) {
        Opened::Restore(r) => *r,
        _ => panic!("not a restore"),
    }
}

// --- a chain, and transactions of notebook 0 ---

#[derive(Clone, Default)]
struct World {
    txs: Vec<(Vec<u8>, ParsedTx, Option<u32>)>,
    coins: Vec<Coin>,
}

fn rate(sats: u64) -> FeeRate {
    FeeRate::per_vb(sats).unwrap()
}

impl World {
    /// Somebody pays the top-up addresses 1, 3, 5, …
    fn new(sats: &[u64]) -> Self {
        let output = sats.iter().enumerate().map(|(i, sats)| bitcoin::TxOut {
            value: bitcoin::Amount::from_sat(*sats),
            script_pubkey: script(RECEIVE, 2 * i as u32 + 1).into(),
        });
        let funding = bitcoin::Transaction {
            version: bitcoin::transaction::Version::ONE,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![bitcoin::TxIn::default()],
            output: output.collect(),
        };
        let raw = bitcoin::consensus::serialize(&funding);
        let tx = ParsedTx::parse(&raw).unwrap();
        let coins = (0..sats.len()).map(|i| Coin {
            outpoint: tx.outpoint(i).unwrap(),
            sats: sats[i],
            place: Place { chain: 0, index: 2 * i as u32 + 1 },
            confirmed: true,
        });
        World { coins: coins.collect(), txs: vec![(raw, tx, Some(100))] }
    }

    fn put(&mut self, sent: &ToSend, height: Option<u32>) {
        self.txs.push((sent.0.clone(), ParsedTx::parse(&sent.0).unwrap(), height));
    }

    fn with_facts<T>(&self, ask: impl FnOnce(&ChainFacts<'_>) -> T) -> T {
        self.with_cards(&WrittenCards::new(NET), ask)
    }

    fn with_cards<T>(&self, written: &WrittenCards, ask: impl FnOnce(&ChainFacts<'_>) -> T) -> T {
        ask(&ChainFacts {
            transaction: &|id| self.txs.iter().map(|(_, tx, _)| tx).find(|tx| tx.txid() == *id),
            is_own: &|script| place_of(script).is_some(),
            cards_written: written,
            checked: &[],
            not_allowed: &[],
        })
    }

    /// Signs and checks it, as the confirm screen does.
    fn facts(&self, tx: &Unsigned, meant: &Meant<'_>, change: Option<u32>) -> Facts {
        let known = Lookups {
            notebook: keys().notebook(),
            coins: &self.coins,
            change_index: change,
            transaction: &|id| self.txs.iter().map(|(_, tx, _)| tx).find(|tx| tx.txid() == *id),
            own: &|script| place_of(script).map(|place| (keys().notebook(), place)),
            contact: &|_| None,
            chain: OpenChain::None,
            has_card: false,
            tip: None,
        };
        let signed = sign(keys().notebook(), &material(PHRASE), tx, change.unwrap_or(0)).unwrap();
        let facts = signed.read(tx, meant, &known).unwrap();
        assert!(facts.may_be_sent(), "{:?}", facts.problems());
        facts
    }

    /// Coin `n` goes to a change address.
    fn moved(&self, n: usize, change: u32, fee: u64) -> Facts {
        let tx = pay_to_notebook(self.coins[n], script(CHANGE, change), rate(fee), 0).unwrap();
        self.facts(&tx, &Meant::Payment { to: &[], keeps_chain: false }, Some(change))
    }

    /// Pays from the coins with these numbers alone.
    fn paid(&self, coins: &[usize], to: Vec<u8>, sats: u64, change: u32, fee: u64) -> Facts {
        let coins: Vec<_> = coins.iter().map(|n| self.coins[*n]).collect();
        let keep: Vec<_> = coins.iter().map(|c| c.outpoint).collect();
        let pay = Payment {
            to: &TxOut { value: sats, script_pubkey: to.clone() },
            coins: &coins,
            cards: Cards::Next(0),
            chain: OpenChain::None,
            has_card: false,
            keep: &keep,
        };
        let tx = self.with_facts(|f| payment(&pay, script(CHANGE, change), rate(fee), 0, f)).unwrap();
        self.facts(&tx, &Meant::Payment { to: &[Paid { script: to, sats }], keeps_chain: false }, Some(change))
    }

    /// Ends with the coin of this number alone: these are paid, and `rest_to` gets what is left.
    fn ended(&self, coin: usize, to: &[(&[u8], u64)], rest_to: &[u8], fee: u64) -> Facts {
        let coins = [self.coins[coin]];
        let to: Vec<_> = to.iter().map(|(script, sats)| Paid { script: script.to_vec(), sats: *sats }).collect();
        let outputs = to.iter().map(|to| TxOut { value: to.sats, script_pubkey: to.script.clone() }).collect();
        let end = self.with_facts(|f| {
            let first = end_input(OpenChain::None, &coins, Cards::Next(0), rate(fee), f);
            let Ok(EndInput::Use(first)) = first else { panic!("{first:?}") };
            last_one(first, &coins, outputs, rest_to.to_vec(), rate(fee), 0, f).unwrap()
        });
        self.facts(&end.transaction, &Meant::End { to: &to, rest_to }, None)
    }

    fn draft(&self, make: impl FnOnce(notes_core::note_format::coins::FirstInput) -> Draft, change: u32) -> Unsigned {
        let asked = self.with_facts(|f| note_input(OpenChain::None, &self.coins, Cards::Next(0), rate(1), f));
        let Ok(NoteInput::Use(first)) = asked else { panic!("{asked:?}") };
        make(first).build(&self.coins, Cards::Next(0), script(CHANGE, change), rate(2), 0).unwrap()
    }

    /// Records the hash of a card.
    fn card(&self, card: &OwnCard, change: u32) -> Facts {
        let tx = self.draft(|first| Draft::card_hash(first, card).unwrap(), change);
        self.facts(&tx, &Meant::CardHash(card.card()), Some(change))
    }

    fn restored(&self) -> AfterRestore {
        self.restored_for(own())
    }

    fn restored_for(&self, own: &OwnCards) -> AfterRestore {
        let signed = self.txs[1..].iter().filter_map(|(raw, tx, height)| {
            let (id, _) = split_outpoint(&tx.inputs()[0].spends);
            let before = self.txs.iter().map(|(_, tx, _)| tx).find(|tx| tx.txid() == id)?;
            let standing = height.map_or(Standing::Waiting, |height| Standing::InBlock { height, index: 1 });
            Some((Signed::check(&tx.txid(), raw, 0, before).unwrap(), standing))
        });
        let signed: Vec<_> = signed.collect();
        let written = WrittenCards::before_restore(NET);
        let list = signed.iter().map(|(tx, standing)| (tx, *standing));
        let records = self.with_cards(&written, |facts| own_card_records(list, facts));
        own.after_restore(&records.unwrap(), Some("Ana"))
    }

    fn scan(&self) -> FullScan {
        search_notebook(self, keys().notebook()).unwrap().0
    }

    fn touches(&self, address: &str) -> Vec<&(Vec<u8>, ParsedTx, Option<u32>)> {
        let script = address.parse::<bitcoin::Address<_>>().unwrap().assume_checked().script_pubkey().into_bytes();
        let has = |tx: &ParsedTx| tx.outputs().iter().any(|o| o.script_pubkey == script);
        let spends = |tx: &ParsedTx| {
            let from = |i: &notes_core::note_format::parse::ParsedInput| {
                self.txs.iter().any(|(_, t, _)| t.output_at(&i.spends).is_some_and(|o| o.script_pubkey == script))
            };
            tx.inputs().iter().any(from)
        };
        self.txs.iter().filter(|(_, tx, _)| has(tx) || spends(tx)).collect()
    }
}

impl NotebookSource for World {
    fn stats(&self, addresses: &[&str]) -> Result<Vec<AddrStats>, Error> {
        let count = |address: &str, confirmed: bool| {
            self.touches(address).iter().filter(|(_, _, h)| h.is_some() == confirmed).count() as u64
        };
        let stats = addresses.iter().map(|a| AddrStats {
            chain_tx_count: count(a, true),
            chain_funded: 0,
            chain_spent: 0,
            mempool_tx_count: count(a, false),
            mempool_funded: 0,
            mempool_spent: 0,
        });
        Ok(stats.collect())
    }

    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error> {
        let list = self.touches(address).into_iter().map(|(_, tx, height)| {
            let status = serde_json::json!({"confirmed": height.is_some(), "block_height": height});
            let tx = serde_json::json!({"txid": txid_hex(&tx.txid()), "vin": [], "vout": [], "status": status});
            serde_json::from_value(tx).unwrap()
        });
        Ok(list.collect())
    }

    fn raw_txs(&self, txids: &[&str]) -> Result<Vec<String>, Error> {
        let raw = |id: &&str| {
            let found = self.txs.iter().find(|(_, tx, _)| txid_hex(&tx.txid()) == **id);
            found.map(|(raw, ..)| hex::encode(raw)).ok_or_else(|| Error::Http("404".into()))
        };
        txids.iter().map(raw).collect()
    }
}

fn place_of(wanted: &[u8]) -> Option<Place> {
    static MADE: OnceLock<BTreeMap<Vec<u8>, Place>> = OnceLock::new();
    let known = MADE.get_or_init(|| {
        let all = (0..2).flat_map(|chain| (0..8).map(move |index| Place { chain, index }));
        all.map(|p| (script(p.chain as usize, p.index), p)).collect()
    });
    known.get(wanted).copied()
}

fn reserved(book: &mut Book) -> (Reservation, Change) {
    let r = book.reserve(keys()).unwrap();
    (r, Change::Reserved(r))
}

fn id(facts: &Facts) -> Txid {
    txid_from_hex(facts.txid()).unwrap()
}

fn unsure(book: &Book) -> Vec<Txid> {
    book.not_sure().map(Entry::txid).collect()
}

// --- what is written and read ---

#[test]
fn everything_in_a_book_comes_back() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let card = own().card(0, "Ana", true).unwrap();
    let facts = world.card(&card, r.index);
    let sent = book.save_send(keys(), &facts, change, Some(&card)).unwrap();
    assert_eq!(Some(&*sent.0), facts.bytes_to_send());
    let marks = Marks { read: true, hidden: true, verified_by_you: true, sender: Some([4; 32]) };
    book.set_marks(keys(), [9; 32], marks.clone()).unwrap();
    book.set_proof(keys(), false).unwrap();

    let again = good(&dir);
    assert_eq!(again.addresses(), book.addresses());
    assert!(again.addresses().is_used(CHANGE, r.index));
    assert!(again.marks(&[9; 32]) == marks && again.marks(&[8; 32]) == Marks::default());
    assert_eq!((again.proof(), again.proof().is_on()), (Proof::Off, false));
    let [entry] = again.journal() else { panic!() };
    assert_eq!((entry.txid(), entry.meant()), (id(&facts), SentAs::CardHash));
    assert_eq!(entry.change_index(), Some(r.index));
    // Without its signatures, in the file too.
    assert!(entry.transaction().inputs().iter().all(|input| input.witness.is_empty()));
    let signature = ParsedTx::parse(&sent.0).unwrap().inputs()[0].witness[0].clone();
    let text = std::fs::read_to_string(dir.at(BOOK)).unwrap();
    assert!(text.contains(facts.txid()) && !text.contains(&hex::encode(&signature)));
    let origin = *entry.transaction().inputs().first().map(|i| &i.spends).unwrap();
    let Present::Card(present) = again.cards().present() else { panic!() };
    assert_eq!((present.card(), present.origin()), (&card, &origin));
    assert!(matches!(again.cards().cards().next(), Some(WrittenCard::MadeHere(_))));
    assert_eq!(again.carrier(&card.card().hash(&origin)), Some(&id(&facts)));
}

#[test]
fn the_index_and_the_scan_come_back() {
    let dir = Dir::new();
    let files = dir.files();
    drop(new_book(&dir));
    let Read::Good(mut index, mut slot) = files.read_index().unwrap() else { panic!() };
    assert!(index.notebooks[0].name == "Diary" && index.notebooks[0].number == 0);
    (index.notebooks[0].balance_sats, index.found) = (5, 7);
    files.write_index(&mut slot, &index).unwrap();
    assert!(matches!(files.read_index().unwrap(), Read::Good(read, _) if read == index));

    let Read::NoneYet(mut slot) = files.read_scan(keys().notebook()).unwrap() else { panic!() };
    let scan = World::new(&[60_000]).scan();
    files.write_scan(&mut slot, &scan).unwrap();
    let Read::Good(read, _) = files.read_scan(keys().notebook()).unwrap() else { panic!() };
    assert_eq!(read.to_json().unwrap(), scan.to_json().unwrap());
    assert_eq!(dir.names(), [BOOK, INDEX, SCAN]);
}

/// One folder is marked, when it is made and at every start, and it has all but the index:
/// [`Dir::names`] checks that for every test. Without the mark there are no files.
#[test]
fn only_the_index_is_in_the_backup() {
    let dir = Dir::new();
    let start = |answer: std::io::Result<()>| {
        let mut marked = Vec::new();
        let files = Files::new(&dir.0, NET, "73c5da0a", |path| {
            assert!(path.is_dir());
            marked.push(path.to_path_buf());
            answer
        });
        assert_eq!(marked, [dir.0.join("nbk-local")]);
        files
    };
    let denied = || Err(ErrorKind::PermissionDenied.into());
    assert_eq!(start(denied()).err(), Some(StoreError::Backup(ErrorKind::PermissionDenied)));
    assert!(start(Ok(())).is_ok());
    drop(new_book(&dir));
    assert_eq!(start(denied()).err(), Some(StoreError::Backup(ErrorKind::PermissionDenied)));
    assert!(start(Ok(())).is_ok());
    std::fs::write(dir.at(SCAN), "x").unwrap();
    assert!(matches!(dir.files().read_scan(keys().notebook()).unwrap(), Read::SetAside(_)));
    assert_eq!(dir.names(), [BOOK.to_string(), INDEX.into(), format!("{SCAN}.aside-1")]);
}

/// What a person wrote, and what tells whom they paid, is in no error and no `Debug`.
#[test]
fn nothing_shows_a_text_or_an_address() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let tx = world.draft(|first| Draft::public(first, vec![], TEXT, None).unwrap(), r.index);
    let meant = Meant::Public { text: TEXT, to: &[], behind: None::<MeantBehind<'_>> };
    let facts = world.facts(&tx, &meant, Some(r.index));
    let sent = book.save_send(keys(), &facts, change, None).unwrap();
    assert_eq!(format!("{sent:?}"), format!("ToSend({} bytes)", sent.0.len()));
    let len = book.journal()[0].raw.len();
    assert_eq!(format!("{:?}", book.journal()[0]), format!("Entry {{ raw_len: {len}, meant: Public }}"));

    let failed = Files::new(&dir.0.join("secret-folder"), NET, "73c5da0a", |_| Ok(())).err().unwrap();
    assert_eq!(failed, StoreError::Disk(ErrorKind::NotFound));
    assert!(!failed.to_string().contains("secret-folder"), "{failed}");
}

// --- the MAC ---

fn body(dir: &Dir) -> String {
    let text = std::fs::read_to_string(dir.at(BOOK)).unwrap();
    text.split_once('\n').unwrap().1.to_string()
}

/// A book with a restored card 0 and a card 1 made here, whose newest one is known.
fn with_two_cards(dir: &Dir) {
    let mut world = World::new(&[60_000, 50_000]);
    let first = own().card(0, "Ana", true).unwrap();
    let facts = world.card(&first, 0);
    world.put(&ToSend(facts.bytes_to_send().unwrap().to_vec()), Some(101));
    let mut book = restoring(dir).finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap();
    let (r, change) = reserved(&mut book);
    let card = own().card(1, "Ana", true).unwrap();
    let mut rest = world.clone();
    rest.coins.retain(|coin| ParsedTx::parse(facts.bytes_to_send().unwrap()).unwrap().inputs()[0].spends != coin.outpoint);
    let facts = rest.card(&card, r.index);
    book.save_send(keys(), &facts, change, Some(&card)).unwrap();
}

/// Each change is one that everything but the MAC accepts: with a new MAC the book is read.
#[test]
fn a_book_that_was_changed_goes_the_way_of_a_restore() {
    let flip = |body: &str| body.replacen("\"made\":\"restored\"", "\"made\":\"here\"", 1);
    let newest = |body: &str| body.replacen("\"newest\":\"last-card\"", "\"newest\":\"not-known\"", 1);
    let order = |body: &str| {
        let mut book: serde_json::Value = serde_json::from_str(body).unwrap();
        book["cards"]["cards"].as_array_mut().unwrap().reverse();
        book["carriers"].as_array_mut().unwrap().reverse();
        book.to_string()
    };
    let proof = |body: &str| body.replacen("\"proof\":\"on-ask-once\"", "\"proof\":\"off\"", 1);
    let journal = |body: &str| {
        let mut book: serde_json::Value = serde_json::from_str(body).unwrap();
        book["journal"].as_array_mut().unwrap().clear();
        book.to_string()
    };
    type Change<'a> = (&'a str, &'a dyn Fn(&str) -> String);
    let changes: [Change<'_>; 5] =
        [("made", &flip), ("newest", &newest), ("order", &order), ("proof", &proof), ("journal", &journal)];
    for (what, change) in changes {
        let dir = Dir::new();
        with_two_cards(&dir);
        let before = body(&dir);
        let after = change(&before);
        assert_ne!(before, after, "{what}");
        let whole = std::fs::read(dir.at(BOOK)).unwrap();

        std::fs::write(dir.at(BOOK), frame(keys().book_key(), 1, &after)).unwrap();
        drop(good(&dir));

        let line = &whole[..whole.len() - before.len()];
        let forged = [line, after.as_bytes()].concat();
        std::fs::write(dir.at(BOOK), &forged).unwrap();
        let found = restoring(&dir);
        assert_eq!(found.why(), WhyRestore::SetAside, "{what}");
        assert!(matches!(found.cards().present(), Present::NotKnown), "{what}");
        let aside = dir.at(&format!("{BOOK}.aside-1"));
        assert_eq!(std::fs::read(aside).unwrap(), forged);
        assert!(!dir.at(BOOK).exists());
        // It is not a new notebook either, now or later.
        assert_eq!(restoring(&dir).why(), WhyRestore::Missing);
    }
}

#[test]
fn every_byte_of_a_book_counts_and_a_cut_one_is_not_read() {
    let dir = Dir::new();
    drop(new_book(&dir));
    let whole = std::fs::read(dir.at(BOOK)).unwrap();
    let key = keys().book_key();
    assert!(open_frame(key, &whole).is_some());
    for i in 0..whole.len() {
        let mut other = whole.clone();
        other[i] ^= 1;
        assert!(open_frame(key, &other).is_none(), "byte {i}");
        assert!(open_frame(key, &whole[..i]).is_none(), "cut at {i}");
    }
    assert!(open_frame(key, &[&whole[..], b" "].concat()).is_none());
    std::fs::write(dir.at(BOOK), &whole[..whole.len() - 1]).unwrap();
    assert_eq!(restoring(&dir).why(), WhyRestore::SetAside);
}

#[test]
fn the_book_of_another_notebook_network_or_phrase_is_not_read() {
    for (words, network, number) in [(PHRASE, NET, 1), (PHRASE, Network::Signet, 0), (OTHER, NET, 0)] {
        let theirs = keys_of(words, network, number);
        let dir = Dir::new();
        let phrase = index_fp8(&material(words), NET).unwrap();
        let files = Files::new(&dir.0, network, &phrase, |_| Ok(())).unwrap();
        let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
        drop(files.new_notebook(&theirs, &mut slot, &mut Index::default(), unused(&theirs), "").unwrap());
        let name = format!("nbk-book-{}-{phrase}-{number}.json", network.as_str());
        std::fs::rename(dir.at(&name), dir.at(BOOK)).unwrap();
        assert_eq!(restoring(&dir).why(), WhyRestore::SetAside);
    }
}

/// A caller that mixes notebooks up gets an error, and the good file keeps its name.
#[test]
fn a_mix_up_of_the_caller_costs_no_file() {
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let files = dir.files();
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    let (next, other) = (keys_of(PHRASE, NET, 1), keys_of(OTHER, NET, 0));
    assert!(files.open_book(keys(), second()).is_err());
    assert!(files.open_book(&other, own()).is_err());
    assert!(book.reserve(&next).is_err());
    assert!(book.reserve(&other).is_err());
    assert!(Files::new(&dir.0, NET, "../../ab", |_| Ok(())).is_err());
    let mut world = World::new(&[60_000]);
    let facts = world.card(&second().card(0, "Ana", false).unwrap(), 0);
    world.put(&ToSend(facts.bytes_to_send().unwrap().to_vec()), None);
    let theirs = world.restored_for(second());
    assert!(theirs.cards()[0].1.is_some());
    assert!(book.cards_from_chain(keys(), &theirs, &BTreeSet::new()).is_err());
    assert_eq!(dir.names(), [BOOK, INDEX]);
    assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before);
}

// --- newer versions, and names for what cannot be read ---

#[test]
fn a_file_of_a_newer_version_is_left_byte_for_byte() {
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let files = dir.files();
    let key = keys().book_key();
    let body = body(&dir);
    let inside = |part: &str| {
        let mut book: serde_json::Value = serde_json::from_str(&body).unwrap();
        book[part]["version"] = 99.into();
        frame(key, 1, &book.to_string())
    };
    for newer in [frame(key, 2, "of another form"), inside("addresses"), inside("cards")] {
        std::fs::write(dir.at(BOOK), &newer).unwrap();
        assert!(matches!(open(&dir), Opened::Newer));
        assert_eq!(book.reserve(keys()), Err(StoreError::Changed));
        let Read::Good(mut index, mut slot) = files.read_index().unwrap() else { panic!() };
        assert!(files.new_notebook(keys(), &mut slot, &mut index, unused(keys()), "").is_err());
        assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), newer);
    }
    // One that only says so is a damaged one.
    let text = String::from_utf8(frame(key, 1, &body)).unwrap().replacen("book 1 ", "book 2 ", 1);
    std::fs::write(dir.at(BOOK), text).unwrap();
    assert_eq!(restoring(&dir).why(), WhyRestore::SetAside);

    let newer = r#"{"version":99,"something":[]}"#;
    for name in [INDEX, SCAN] {
        std::fs::write(dir.at(name), newer).unwrap();
    }
    assert!(matches!(files.read_index().unwrap(), Read::Newer));
    assert!(matches!(files.read_scan(keys().notebook()).unwrap(), Read::Newer));
    for name in [INDEX, SCAN] {
        assert_eq!(std::fs::read_to_string(dir.at(name)).unwrap(), newer);
    }
}

#[test]
fn files_set_aside_never_replace_each_other() {
    let dir = Dir::new();
    let files = dir.files();
    // Somebody else's file has the second name already.
    std::fs::write(dir.at(&format!("{INDEX}.aside-2")), "mine").unwrap();
    for n in 1..=3 {
        std::fs::write(dir.at(INDEX), format!("damaged {n}")).unwrap();
        let Read::SetAside(mut slot) = files.read_index().unwrap() else { panic!() };
        assert!(matches!(files.read_index().unwrap(), Read::NoneYet(_)));
        // The one after it can be written.
        files.write_index(&mut slot, &Index::default()).unwrap();
        std::fs::remove_file(dir.at(INDEX)).unwrap();
    }
    let read = |n: u32| std::fs::read_to_string(dir.at(&format!("{INDEX}.aside-{n}"))).unwrap();
    assert_eq!([1, 2, 3, 4].map(read), ["damaged 1", "mine", "damaged 2", "damaged 3"]);
    assert_eq!(dir.names().len(), 4);
}

/// An index of another phrase, and one with a notebook twice, are not taken.
#[test]
fn an_index_that_is_not_as_written_is_set_aside() {
    let dir = Dir::new();
    drop(new_book(&dir));
    let text = std::fs::read_to_string(dir.at(INDEX)).unwrap();
    let row = &text[text.find("[{").unwrap() + 1..text.len() - 2];
    for wrong in [
        text.replace("73c5da0a", "73c5da0b"),
        text.replace("regtest", "mainnet"),
        text.replace(row, &format!("{row},{row}")),
        text.replace("\"archived\":false,", ""),
        text.replacen('{', "{\"more\":1,", 1),
        text[..text.len() - 1].to_string(),
    ] {
        assert_ne!(wrong, text);
        std::fs::write(dir.at(INDEX), &wrong).unwrap();
        assert!(matches!(dir.files().read_index().unwrap(), Read::SetAside(_)), "{wrong}");
    }
}

/// A disk that does not answer says nothing about the file.
#[test]
fn a_disk_error_sets_nothing_aside() {
    let dir = Dir::new();
    let files = dir.files();
    std::fs::create_dir(dir.at(BOOK)).unwrap();
    assert!(matches!(files.open_book(keys(), own()), Err(StoreError::Disk(_))));
    assert_eq!(dir.names(), [BOOK]);

    std::fs::write(dir.at(INDEX), "damaged").unwrap();
    fail_at(0, Fault::After);
    let failed = dir.files().read_index();
    heal();
    assert!(matches!(failed, Err(BROKEN)));
    assert_eq!(std::fs::read_to_string(dir.at(&format!("{INDEX}.aside-1"))).unwrap(), "damaged");
}

/// The only copy is under the new name then, and stays there.
#[test]
fn an_error_after_the_rename_costs_no_file() {
    let dir = Dir::new();
    let files = dir.files();
    std::fs::write(dir.at(INDEX), "damaged").unwrap();
    LATE_ERROR.set(true);
    let failed = files.read_index();
    LATE_ERROR.set(false);
    assert!(matches!(failed, Err(BROKEN)));
    assert_eq!(dir.names(), [format!("{INDEX}.aside-1")]);
    assert_eq!(std::fs::read_to_string(dir.at(&format!("{INDEX}.aside-1"))).unwrap(), "damaged");
}

// --- two writers ---

#[test]
fn a_second_writer_reads_again_first() {
    let dir = Dir::new();
    let mut one = new_book(&dir);
    let mut two = good(&dir);
    let r = one.reserve(keys()).unwrap();
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    assert_eq!(two.set_proof(keys(), false), Err(StoreError::Changed));
    assert_eq!(two.proof(), Proof::On);
    assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before);
    one.release(keys(), r).unwrap();

    // Nor does it bring a file back that somebody deleted.
    std::fs::remove_file(dir.at(BOOK)).unwrap();
    assert_eq!(one.set_proof(keys(), false), Err(StoreError::Changed));
    assert!(!dir.at(BOOK).exists());
}

/// Behind a shut gate nothing is read or written, by a book that was opened before either. Once a
/// writer is in, whoever holds the gate waits until the file is written.
#[test]
fn a_shut_gate_stops_every_file_and_an_open_one_is_held() {
    static DISK: Mutex<()> = Mutex::new(());
    let dir = Dir::new();
    let mut other = new_book(&dir);
    let shut = Arc::new(AtomicBool::new(false));
    let is_shut = shut.clone();
    let gate = move || (!is_shut.load(Ordering::SeqCst)).then(|| DISK.lock().unwrap());
    let files = dir.files().only_through(Arc::new(gate));
    let Ok(Opened::Good(mut book)) = files.open_book(keys(), own()) else { panic!() };
    let Ok(Read::Good(index, mut slot)) = files.read_index() else { panic!() };
    let Ok(Read::NoneYet(mut scan_slot)) = files.read_scan(keys().notebook()) else { panic!() };
    let scan = World::new(&[10_000]).scan().into_scan();

    let local = dir.files().local();
    let held = hold(&local).unwrap();
    std::thread::scope(|threads| {
        let writer = threads.spawn(|| book.set_proof(keys(), false));
        let until = Instant::now() + Duration::from_secs(1);
        while DISK.try_lock().is_ok() {
            assert!(Instant::now() < until, "the gate is not held during the write");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(20));
        assert!(DISK.try_lock().is_err(), "the gate is free before the file is written");
        drop(held);
        writer.join().unwrap().unwrap();
    });

    shut.store(true, Ordering::SeqCst);
    let before = dir.names();
    let bytes = |dir: &Dir| dir.names().iter().map(|name| std::fs::read(dir.at(name)).ok()).collect::<Vec<_>>();
    let were = bytes(&dir);
    assert_eq!(book.set_proof(keys(), true), Err(StoreError::Shut));
    assert!(!book.proof().is_on());
    assert_eq!(files.write_index(&mut slot, &index), Err(StoreError::Shut));
    assert_eq!(files.write_scan(&mut scan_slot, &scan), Err(StoreError::Shut));
    assert_eq!(files.read_index().err(), Some(StoreError::Shut));
    assert_eq!(files.read_scan(keys().notebook()).err(), Some(StoreError::Shut));
    assert_eq!(files.open_book(keys(), own()).err(), Some(StoreError::Shut));
    assert_eq!((dir.names(), bytes(&dir)), (before, were));
    // Without a gate all is as before.
    assert_eq!(other.set_proof(keys(), true), Err(StoreError::Changed));
}

#[test]
fn many_writers_at_once_lose_nothing() {
    let dir = Dir::new();
    drop(new_book(&dir));
    let changed = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for writer in 0..4u8 {
            let (dir, changed) = (&dir, &changed);
            scope.spawn(move || {
                for n in 0..5u8 {
                    let marks = Marks { read: true, ..Marks::default() };
                    while let Err(e) = good(dir).set_marks(keys(), [writer * 16 + n; 32], marks.clone()) {
                        assert_eq!(e, StoreError::Changed);
                        changed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    let book = good(&dir);
    let all = (0..4).flat_map(|w| (0..5).map(move |n| [w * 16 + n; 32]));
    assert!(all.into_iter().all(|note| book.marks(&note).read), "{changed:?} times changed");
    assert_eq!(dir.names(), [BOOK, INDEX]);
}

/// A scan that began before the book went on does not take its reservation away.
#[test]
fn a_scan_of_an_older_book_is_not_taken() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    let before = book.addresses().clone();
    let mut after = before.clone();
    scan_notebook(&world, keys().notebook(), &mut after, None, Reach::Everything).unwrap();
    let (r, _) = reserved(&mut book);
    assert_eq!(book.scanned(keys(), &before, after.clone()), Err(StoreError::Changed));
    book.release(keys(), r).unwrap();

    let before = book.addresses().clone();
    let mut after = before.clone();
    scan_notebook(&world, keys().notebook(), &mut after, None, Reach::Everything).unwrap();
    book.scanned(keys(), &before, after).unwrap();
    assert!(good(&dir).addresses().is_used(RECEIVE, 1));
}

/// Another process has the lock: nobody waits for ever, and nothing is written.
#[test]
fn a_lock_of_another_process_is_waited_for_only_a_short_time() {
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    let theirs = File::options().write(true).open(dir.at(LOCK)).unwrap();
    theirs.lock().unwrap();
    let start = Instant::now();
    assert_eq!(book.set_proof(keys(), false), Err(StoreError::Busy));
    assert!(start.elapsed() < PATIENCE * 5);
    assert!(matches!(dir.files().open_book(keys(), own()), Err(StoreError::Busy)));
    assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before);
    drop(theirs);
    book.set_proof(keys(), false).unwrap();
}

// --- new or restored ---

/// The index is lost too, and only a file of the notebook tells that it existed.
#[test]
fn a_notebook_that_left_a_file_is_not_a_new_one() {
    for left in [BOOK.to_string(), format!("{BOOK}.aside-1"), SCAN.into(), format!("{SCAN}.aside-3")] {
        let dir = Dir::new();
        let files = dir.files();
        std::fs::write(dir.at(&left), "x").unwrap();
        // The file of notebook 10 is not that of notebook 1.
        std::fs::write(dir.at("nbk-book-regtest-73c5da0a-10.json"), "x").unwrap();
        let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
        let mut index = Index::default();
        let made = files.new_notebook(keys(), &mut slot, &mut index, unused(keys()), "");
        assert_eq!(made.err(), Some(StoreError::Refused("this notebook exists already")), "{left}");
        assert!(index.notebooks.is_empty());
        let next = keys_of(PHRASE, NET, 1);
        files.new_notebook(&next, &mut slot, &mut index, unused(&next), "").unwrap();
    }
}

/// The number of a new notebook comes from a search that found nothing at it, for it alone.
#[test]
fn a_new_notebook_needs_a_search_without_history() {
    let dir = Dir::new();
    let files = dir.files();
    let numbers = |n| Notebook::from_key(&material(PHRASE), NET, n);
    let found = find_notebooks(&World::new(&[60_000]), numbers).unwrap();
    assert!(found.never_used(0).is_none(), "it has history");
    assert!(found.never_used(3).is_none(), "it was not searched");
    let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
    let mut index = Index::default();
    let other = files.new_notebook(keys(), &mut slot, &mut index, found.never_used(1).unwrap(), "");
    assert_eq!(other.err(), Some(StoreError::Refused("another notebook was searched")));
    let next = keys_of(PHRASE, NET, 1);
    files.new_notebook(&next, &mut slot, &mut index, found.never_used(1).unwrap(), "").unwrap();
}

/// The index came back from a backup and the book did not.
#[test]
fn a_notebook_without_its_book_is_restored() {
    let dir = Dir::new();
    drop(new_book(&dir));
    std::fs::remove_file(dir.at(BOOK)).unwrap();
    let files = dir.files();
    let Read::Good(mut index, mut slot) = files.read_index().unwrap() else { panic!() };
    let again = files.new_notebook(keys(), &mut slot, &mut index, unused(keys()), "Diary");
    assert!(matches!(again, Err(StoreError::Refused(_))));

    let mut world = World::new(&[60_000]);
    let card = own().card(0, "Ana", false).unwrap();
    let facts = world.card(&card, 0);
    world.put(&ToSend(facts.bytes_to_send().unwrap().to_vec()), None);
    let found = restoring(&dir);
    assert_eq!(found.why(), WhyRestore::Missing);
    assert!(matches!(found.cards().present(), Present::NotKnown));
    let book = found.finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap();
    drop(book);

    let mut book = good(&dir);
    assert!(book.addresses().is_used(CHANGE, 0) && book.addresses().is_used(RECEIVE, 1));
    assert_eq!(book.addresses().next_change().unwrap(), 1);
    let cards: Vec<_> = book.cards().cards().collect();
    assert!(matches!(cards[..], [WrittenCard::Restored(found)] if *found.card() == card));
    assert_eq!(book.carrier(&card.card().hash(cards[0].origin())), Some(&id(&facts)));
    // The proof is on, and stays a question until it is answered.
    assert!(book.proof() == Proof::OnAskOnce && book.proof().is_on());
    book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
    assert_eq!(good(&dir).proof(), Proof::OnAskOnce);
    book.set_proof(keys(), true).unwrap();
    assert_eq!(good(&dir).proof(), Proof::On);
}

#[test]
fn a_restore_does_not_take_the_scan_or_the_cards_of_another_notebook() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let found = restoring(&dir);
    let second_book = keys_of(PHRASE, NET, 1);
    let (theirs, _) = search_notebook(&world, second_book.notebook()).unwrap();
    assert!(found.finish(keys(), &theirs, &world.restored(), &Settled::none()).is_err());
    // Nor the keys of that one, with its own scan or with ours.
    let refused = StoreError::Refused("the keys of another notebook");
    for scan in [&theirs, &world.scan()] {
        assert_eq!(found.finish(&second_book, scan, &world.restored(), &Settled::none()).err(), Some(refused.clone()));
    }
    assert!(dir.names().is_empty());
}

// --- sending ---

/// "As before" is the address of a transaction that this one replaces, not any used one.
#[test]
fn a_change_address_is_used_again_only_by_a_replacement() {
    let dir = Dir::new();
    let world = World::new(&[60_000, 50_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = world.moved(0, r.index, 2);
    book.save_send(keys(), &first, change, None).unwrap();
    book.answer(keys(), &[(id(&first), Answer::Waiting)]).unwrap();
    let refused = Err(StoreError::Refused("the change address was not reserved"));
    let beside = world.moved(1, r.index, 2);
    assert_eq!(book.save_send(keys(), &beside, Change::AsBefore(r.index), None).map(drop), refused);
    // A replacement at an address that is used, and not by what it replaces.
    let (r2, change2) = reserved(&mut book);
    let second = world.moved(1, r2.index, 2);
    book.save_send(keys(), &second, change2, None).unwrap();
    book.answer(keys(), &[(id(&second), Answer::Waiting)]).unwrap();
    let mixed = world.moved(0, r2.index, 9);
    assert_eq!(book.save_send(keys(), &mixed, Change::AsBefore(r2.index), None).map(drop), refused);
    book.save_send(keys(), &world.moved(0, r.index, 9), Change::AsBefore(r.index), None).unwrap();
}

/// Every write of a whole send fails in every way, and the app starts again. The state is
/// always one that the rule names, no bytes came out without their entry on the disk, and
/// nothing is sent beside what may have been sent.
#[test]
fn a_stop_at_any_step_of_a_send() {
    let world = World::new(&[60_000, 50_000]);
    let card = own().card(0, "Ana", true).unwrap();
    let facts = world.card(&card, 0);
    let spent = ParsedTx::parse(facts.bytes_to_send().unwrap()).unwrap().inputs()[0].spends;
    let left = world.coins.iter().position(|coin| coin.outpoint != spent).unwrap();

    /// How far it came, and whether it had the bytes.
    fn run(dir: &Dir, facts: &Facts, card: &OwnCard) -> (usize, bool, Result<(), StoreError>) {
        let mut done = (0, false, Ok(()));
        let result = (|| {
            let files = dir.files();
            let Read::NoneYet(mut slot) = files.read_index()? else { panic!() };
            let mut book = files.new_notebook(keys(), &mut slot, &mut Index::default(), unused(keys()), "")?;
            done.0 = 1;
            let r = book.reserve(keys())?;
            done.0 = 2;
            let sent = book.save_send(keys(), facts, Change::Reserved(r), Some(card))?;
            done.0 = 3;
            done.1 = !sent.into_bytes().is_empty();
            book.answer(keys(), &[(id(facts), DEEP)])?;
            assert!(book.lost().is_empty());
            done.0 = 4;
            Ok(())
        })();
        done.2 = result;
        done
    }

    heal();
    WRITES.set(0);
    assert_eq!(run(&Dir::new(), &facts, &card), (4, true, Ok(())));
    let writes = WRITES.get();
    assert_eq!(writes, 5, "the index, and the book four times");
    let mut seen = BTreeSet::new();
    for write in 1..=writes {
        for fault in [Fault::Before, Fault::During, Fault::After] {
            let dir = Dir::new();
            fail_at(write, fault);
            let (step, had_bytes, result) = run(&dir, &facts, &card);
            heal();
            let at = format!("write {write}, {fault:?}");
            assert_eq!(result, Err(BROKEN), "{at}");
            assert_eq!(step, [0, 0, 1, 2, 3][write - 1], "{at}");
            assert_eq!(had_bytes, step >= 3, "{at}");

            // The app starts again.
            assert!(!matches!(dir.files().read_index().unwrap(), Read::SetAside(_) | Read::Newer), "{at}");
            let mut book = match open(&dir) {
                Opened::Restore(found) => {
                    assert!(step == 0 && found.why() == WhyRestore::Missing, "{at}");
                    seen.insert("restore");
                    continue;
                }
                Opened::Good(book) => *book,
                Opened::Newer => panic!("{at}"),
            };
            assert_eq!(book.addresses().pending_change().count(), 0, "{at}");
            let entries = book.journal().len();
            let on_disk = write == 4 && fault == Fault::After || step == 3 && fault != Fault::After;
            assert_eq!(entries, usize::from(on_disk), "{at}");
            assert!(entries == 1 || !had_bytes || (write, fault) == (5, Fault::After), "{at}");
            let recorded = write >= 4 && (on_disk || step == 3);
            assert_eq!(book.addresses().is_used(CHANGE, 0), recorded, "{at}");
            assert_eq!(matches!(book.cards().present(), Present::Card(_)), recorded, "{at}");
            assert_eq!(unsure(&book).len(), entries, "{at}");

            // Another send waits exactly if the first may be out.
            let r = book.reserve(keys()).unwrap();
            let other = world.moved(left, r.index, 2);
            let result = book.save_send(keys(), &other, Change::Reserved(r), None);
            if entries == 1 {
                assert_eq!(result.unwrap_err(), StoreError::Waits, "{at}");
                seen.insert("not sure");
            } else {
                result.unwrap();
                seen.insert(if recorded { "settled" } else { "dropped" });
            }
        }
    }
    assert_eq!(seen, ["restore", "dropped", "not sure", "settled"].into());
}

/// After an error the book in memory is the old one. If the disk has the new one, it says so.
#[test]
fn a_failed_save_gives_no_bytes_and_changes_nothing() {
    let world = World::new(&[60_000]);
    for fault in [Fault::Before, Fault::During, Fault::After] {
        let dir = Dir::new();
        let mut book = new_book(&dir);
        let (r, change) = reserved(&mut book);
        let (facts, before) = (world.moved(0, r.index, 2), book.addresses().clone());
        fail_at(1, fault);
        assert_eq!(book.save_send(keys(), &facts, change, None).unwrap_err(), BROKEN);
        heal();
        assert!(book.journal().is_empty() && *book.addresses() == before);
        let again = book.save_send(keys(), &facts, change, None);
        assert_eq!(again.err(), (fault == Fault::After).then_some(StoreError::Changed), "{fault:?}");
        assert_eq!(good(&dir).journal().len(), 1);
    }
}

/// The same with an error of the disk itself: the unfinished file cannot be made.
#[test]
fn a_disk_that_refuses_the_file_gives_no_bytes() {
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let facts = World::new(&[60_000]).moved(0, r.index, 2);
    let in_the_way = dir.at(&format!("{BOOK}.tmp"));
    std::fs::create_dir(&in_the_way).unwrap();
    let failed = book.save_send(keys(), &facts, change, None);
    assert!(matches!(failed, Err(StoreError::Disk(_))), "{failed:?}");
    assert!(good(&dir).journal().is_empty());
    std::fs::remove_dir(&in_the_way).unwrap();
    book.save_send(keys(), &facts, change, None).unwrap();
}

/// Nobody is paid twice: while it is not sure whether the first was sent, only what spends its
/// coins again is taken, and this is the way out if no answer ever comes.
#[test]
fn an_uncertain_send_waits_or_is_built_again_from_the_same_coins() {
    let dir = Dir::new();
    let world = World::new(&[60_000, 50_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = world.paid(&[0], stranger(), 5_000, r.index, 2);
    book.save_send(keys(), &first, change, None).unwrap();

    let mut book = good(&dir);
    assert_eq!(unsure(&book), [id(&first)]);
    let (r2, change2) = reserved(&mut book);
    let beside = world.paid(&[1], stranger(), 5_000, r2.index, 2);
    for answer in [Answer::NoAnswer, Answer::NotKnown] {
        book.answer(keys(), &[(id(&first), answer)]).unwrap();
        assert!(book.lost().is_empty());
        assert_eq!(book.save_send(keys(), &beside, change2, None).unwrap_err(), StoreError::Waits);
        assert_eq!(unsure(&book), [id(&first)]);
    }
    // "Send again": the same coin, to the same change address.
    let again = world.paid(&[0], stranger(), 5_000, r.index, 5);
    book.save_send(keys(), &again, Change::AsBefore(r.index), None).unwrap();
    assert_eq!(unsure(&book), [id(&first), id(&again)]);
    assert_eq!(book.save_send(keys(), &beside, change2, None).unwrap_err(), StoreError::Waits);
    // The server has one of the two, and it does not matter which.
    for known in [&first, &again] {
        let mut book = good(&dir);
        book.answer(keys(), &[(id(known), Answer::Waiting)]).unwrap();
        assert!(book.lost().is_empty());
        assert!(unsure(&book).is_empty());
        assert_eq!(book.journal().len(), 2);
        // Nothing of that is saved: the next start asks again.
        assert_eq!(unsure(&good(&dir)).len(), 2);
    }
    let mut book = good(&dir);
    book.answer(keys(), &[(id(&first), DEEP)]).unwrap();
    assert!(book.lost().is_empty());
    let (r2, change2) = reserved(&mut book);
    let beside = world.paid(&[1], stranger(), 5_000, r2.index, 2);
    book.save_send(keys(), &beside, change2, None).unwrap();
    assert_eq!(good(&dir).journal().len(), 1);
}

/// A spends coins 1 and 2, B in its place 2 and 3. A transaction of coin 3 alone would take the
/// place of B and could be in a block beside A.
#[test]
fn what_replaces_a_send_replaces_all_versions_of_it() {
    let dir = Dir::new();
    let world = World::new(&[20_000, 20_000, 20_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let a = world.paid(&[0, 1], stranger(), 5_000, r.index, 2);
    book.save_send(keys(), &a, change, None).unwrap();
    let same = Change::AsBefore(r.index);
    let b = world.paid(&[1, 2], stranger(), 5_000, r.index, 3);
    book.save_send(keys(), &b, same, None).unwrap();
    let c = world.paid(&[2], stranger(), 5_000, r.index, 4);
    for answer in [Answer::NoAnswer, Answer::Waiting] {
        book.answer(keys(), &[(id(&b), answer)]).unwrap();
        assert!(matches!(book.save_send(keys(), &c, same, None), Err(StoreError::Refused(_))));
    }
    let c = world.paid(&[0, 2], stranger(), 5_000, r.index, 4);
    book.save_send(keys(), &c, same, None).unwrap();
    // Which of the three the server has is open again.
    assert_eq!(unsure(&book).len(), 3);
}

/// A coin of the send was spent by somebody else with the phrase: it can never be built again.
/// The notebook does not wait for it for ever, and the person is told what was not made.
#[test]
fn a_send_that_can_never_be_made_is_given_back() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000, 50_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = world.paid(&[0], stranger(), 5_000, r.index, 2);
    let sent = book.save_send(keys(), &first, change, None).unwrap();
    book.answer(keys(), &[(id(&first), Answer::Waiting)]).unwrap();
    // A second one spends the change of the first.
    world.put(&sent, None);
    let tx = ParsedTx::parse(&sent.0).unwrap();
    let at = tx.outputs().iter().position(|o| o.script_pubkey == script(CHANGE, r.index)).unwrap();
    world.coins.push(Coin {
        outpoint: tx.outpoint(at).unwrap(),
        sats: tx.outputs()[at].value,
        place: Place { chain: 1, index: r.index },
        confirmed: false,
    });
    let (r2, change2) = reserved(&mut book);
    let next = world.moved(2, r2.index, 2);
    book.save_send(keys(), &next, change2, None).unwrap();

    let mut book = good(&dir);
    let coin_from = world.txs[0].0.clone();
    let other = world.moved(0, 6, 9).bytes_to_send().unwrap().to_vec();
    let never = |spender: &[u8], coin_from: &[u8], confirmations| {
        let (spender, coin_from) = (spender.to_vec(), coin_from.to_vec());
        [(id(&first), Answer::Never { spender, coin_from, confirmations })]
    };
    let mut forged: bitcoin::Transaction = bitcoin::consensus::deserialize(&other).unwrap();
    let mut unsigned = forged.clone();
    unsigned.input[0].witness.clear();
    // The same signature on another amount.
    forged.output[0].value -= bitcoin::Amount::ONE_SAT;
    let [forged, unsigned] = [forged, unsigned].map(|tx| bitcoin::consensus::serialize(&tx));
    let beside = world.moved(1, 6, 9).bytes_to_send().unwrap().to_vec();
    for (what, spender, coin_from) in [
        ("another amount", &forged, &coin_from),
        ("no signature", &unsigned, &coin_from),
        ("another coin", &beside, &coin_from),
        ("itself", &sent.0, &coin_from),
        ("a coin of another transaction", &other, &other),
        ("no transaction", &vec![1, 2], &coin_from),
    ] {
        let result = book.answer(keys(), &never(spender, coin_from, 100));
        assert_eq!(result, Err(StoreError::NotShown(NotShown(vec![id(&first)]))), "{what}");
    }
    book.answer(keys(), &never(&other, &coin_from, FINAL - 1)).unwrap();
    assert!(book.lost().is_empty());
    assert_eq!((book.journal().len(), unsure(&book).len()), (2, 2));

    book.answer(keys(), &never(&other, &coin_from, FINAL)).unwrap();
    let lost: BTreeMap<_, _> = book.lost().iter().map(|lost| (lost.entry.txid(), lost.why)).collect();
    let spent = WhyLost::CoinSpent { confirmations: FINAL };
    assert_eq!(lost, [(id(&first), spent), (id(&next), WhyLost::BuiltOnLost)].into());
    assert!(good(&dir).journal().is_empty());
}

/// A send, one that spends its change, and what can end both. Coin 1 has nothing to do with them.
struct Chain {
    dir: Dir,
    world: World,
    first: Facts,
    child: Facts,
    other: Txid,
    never: Answer,
}

/// With `card`, the first one carries it, and there is no coin 1.
fn chain(card: Option<&OwnCard>) -> Chain {
    let dir = Dir::new();
    let mut world = World::new(if card.is_some() { &[60_000] } else { &[60_000, 50_000] });
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = card.map_or_else(|| world.moved(0, r.index, 2), |card| world.card(card, r.index));
    let sent = book.save_send(keys(), &first, change, card).unwrap();
    world.put(&sent, None);
    book.answer(keys(), &[(id(&first), Answer::Waiting)]).unwrap();
    let tx = ParsedTx::parse(&sent.0).unwrap();
    let at = tx.outputs().iter().position(|o| o.script_pubkey == script(CHANGE, r.index)).unwrap();
    let place = Place { chain: 1, index: r.index };
    world.coins.push(Coin { outpoint: tx.outpoint(at).unwrap(), sats: tx.outputs()[at].value, place, confirmed: false });
    let (r2, change2) = reserved(&mut book);
    let child = world.moved(world.coins.len() - 1, r2.index, 2);
    book.save_send(keys(), &child, change2, None).unwrap();
    let other = world.moved(0, 6, 9);
    let spender = other.bytes_to_send().unwrap().to_vec();
    let never = Answer::Never { spender, coin_from: world.txs[0].0.clone(), confirmations: FINAL };
    Chain { dir, first, child, other: id(&other), never, world }
}

fn journal(book: &Book) -> BTreeSet<Txid> {
    book.journal().iter().map(Entry::txid).collect()
}

/// Of which the person was not told.
fn lost(book: &Book) -> BTreeSet<Txid> {
    book.lost().iter().filter(|lost| !lost.is_told()).map(|lost| lost.entry.txid()).collect()
}

/// Of which the person was told: they are asked before each payment.
fn told(book: &Book) -> BTreeSet<Txid> {
    book.lost().iter().filter(|lost| lost.is_told()).map(|lost| lost.entry.txid()).collect()
}

/// A stop at any place of the write: the send is in the journal or among the lost, never in
/// neither, and the next start says so.
#[test]
fn what_was_lost_survives_a_stop_until_the_person_was_told() {
    for fault in [Fault::Before, Fault::During, Fault::After] {
        let c = chain(None);
        let both = BTreeSet::from([id(&c.first), id(&c.child)]);
        let answers = [(id(&c.first), c.never.clone())];
        let mut book = good(&c.dir);
        fail_at(1, fault);
        assert_eq!(book.answer(keys(), &answers), Err(BROKEN));
        heal();
        assert_eq!((journal(&book), lost(&book)), (both.clone(), BTreeSet::new()), "{fault:?}");

        let mut book = good(&c.dir);
        let saved = fault == Fault::After;
        let expected = if saved { (BTreeSet::new(), both.clone()) } else { (both.clone(), BTreeSet::new()) };
        assert_eq!((journal(&book), lost(&book)), expected, "{fault:?}");
        book.answer(keys(), &answers).unwrap();

        // The next start has them, with the reason and without signatures.
        let mut book = good(&c.dir);
        assert_eq!((journal(&book), lost(&book)), (BTreeSet::new(), both.clone()));
        let why: BTreeMap<_, _> = book.lost().iter().map(|lost| (lost.entry.txid(), lost.why)).collect();
        assert_eq!(why[&id(&c.first)], WhyLost::CoinSpent { confirmations: FINAL });
        assert_eq!(why[&id(&c.child)], WhyLost::BuiltOnLost);
        let inputs = |lost: &Lost| lost.entry.transaction().inputs().iter().all(|i| i.witness.is_empty());
        assert!(book.lost().iter().all(inputs));
        assert_eq!(book.to_ask(), [id(&c.first), id(&c.child), c.other].into());

        // Nothing else is sent before the person knows of each.
        let (r, change) = reserved(&mut book);
        let beside = c.world.moved(1, r.index, 2);
        assert_eq!(book.save_send(keys(), &beside, change, None).unwrap_err(), StoreError::TellFirst);

        // A stop while it is written that the person was told.
        fail_at(1, fault);
        assert_eq!(book.told(keys(), &[id(&c.first)]), Err(BROKEN));
        heal();
        let mut book = good(&c.dir);
        assert_eq!(lost(&book).contains(&id(&c.first)), !saved);
        book.told(keys(), &[id(&c.first), [7; 32]]).unwrap();
        assert_eq!(lost(&good(&c.dir)), [id(&c.child)].into());
        let (r, change) = reserved(&mut book);
        let beside = c.world.moved(1, r.index, 2);
        assert_eq!(book.save_send(keys(), &beside, change, None).unwrap_err(), StoreError::TellFirst);
        book.told(keys(), &[id(&c.child)]).unwrap();
        assert_eq!(book.save_send(keys(), &beside, change, None).unwrap_err(), StoreError::LostNotAgreed);
        assert_eq!(told(&good(&c.dir)), both, "nobody said yes to paying beside them");
        let lost_ones = [id(&c.first), id(&c.child)];
        book.save_send_agreed(keys(), &beside, change, None, &beside_all(&lost_ones)).unwrap();
        assert_eq!((journal(&good(&c.dir)), lost(&good(&c.dir))), ([id(&beside)].into(), BTreeSet::new()));
    }
}

fn beside_all(lost: &[Txid]) -> Agreed<'_> {
    Agreed { lost, high_fee: None }
}

/// "Both could go through" is asked before each payment, until the person said yes to one that is
/// saved: the book takes none beside a loss without a yes to exactly what is lost. No restart, no search and no other send forgets what they were told of.
#[test]
fn what_the_person_was_told_of_stays_until_a_yes_is_saved() {
    let c = chain(None);
    let (first, child) = (id(&c.first), id(&c.child));
    let both = BTreeSet::from([first, child]);
    good(&c.dir).answer(keys(), &[(first, c.never.clone())]).unwrap();
    let send = |book: &mut Book, agreed: &[Txid]| {
        let (r, change) = reserved(book);
        let facts = c.world.moved(1, r.index, 2);
        let sent = book.save_send_agreed(keys(), &facts, change, None, &beside_all(agreed)).map(drop);
        if sent.is_err() {
            book.release(keys(), r).unwrap();
        }
        sent
    };
    // A yes to one that they were not told of is no yes.
    assert_eq!(send(&mut good(&c.dir), &[first, child]), Err(StoreError::TellFirst));
    good(&c.dir).told(keys(), &[first, child]).unwrap();
    let before = std::fs::read(c.dir.at(BOOK)).unwrap();
    let mut book = good(&c.dir);
    assert_eq!((told(&book), lost(&book)), (both.clone(), BTreeSet::new()));
    assert!(book.to_ask().is_superset(&both), "the server can have them after all");
    // Told once more, and no answer: nothing is written.
    book.told(keys(), &[first]).unwrap();
    book.answer(keys(), &[(first, Answer::NotKnown), (child, Answer::NoAnswer)]).unwrap();
    assert_eq!(std::fs::read(c.dir.at(BOOK)).unwrap(), before);

    // Without a yes, with one to a part of it, and with one that is also about something that is not
    // lost (any more), nothing goes and nothing is forgotten.
    for agreed in [&[][..], &[first], &[child], &[first, child, [7; 32]]] {
        assert_eq!(send(&mut book, agreed), Err(StoreError::LostNotAgreed), "{}", agreed.len());
        assert_eq!((told(&good(&c.dir)), journal(&good(&c.dir))), (both.clone(), BTreeSet::new()));
    }
    // A yes that was not saved, and one that was.
    for (fault, saved) in [(Fault::Before, false), (Fault::During, false), (Fault::After, true)] {
        std::fs::write(c.dir.at(BOOK), &before).unwrap();
        let mut book = good(&c.dir);
        let (r, change) = reserved(&mut book);
        let facts = c.world.moved(1, r.index, 2);
        fail_at(1, fault);
        assert_eq!(book.save_send_agreed(keys(), &facts, change, None, &beside_all(&[first, child])).map(drop), Err(BROKEN));
        heal();
        assert_eq!(told(&book), both);
        assert_eq!(told(&good(&c.dir)), if saved { BTreeSet::new() } else { both.clone() }, "{fault:?}");
    }

    // What spends the coin of the first one takes its place, and that of what was built on it.
    std::fs::write(c.dir.at(BOOK), &before).unwrap();
    let mut book = good(&c.dir);
    let (r, change) = reserved(&mut book);
    book.save_send(keys(), &c.world.moved(0, r.index, 4), change, None).unwrap();
    assert_eq!(told(&good(&c.dir)), both, "and nobody said yes to paying beside them");

    // The server has one after all: it is in the journal again, and can be lost as something new.
    std::fs::write(c.dir.at(BOOK), &before).unwrap();
    let mut book = good(&c.dir);
    book.answer(keys(), &[(first, Answer::Waiting), (c.other, Answer::NotKnown)]).unwrap();
    assert_eq!((journal(&book), told(&book)), ([first].into(), [child].into()));
    book.answer(keys(), &[(first, c.never.clone())]).unwrap();
    assert_eq!((lost(&good(&c.dir)), told(&good(&c.dir))), ([first].into(), [child].into()));

    // The file says for each whether they were told. Without that it is damaged.
    let mut body: serde_json::Value = serde_json::from_str(&body(&c.dir)).unwrap();
    assert!(body["lost"][0].as_object_mut().unwrap().remove("told").is_some());
    std::fs::write(c.dir.at(BOOK), frame(keys().book_key(), BOOK_VERSION, &body.to_string())).unwrap();
    assert_eq!(restoring(&c.dir).why(), WhyRestore::SetAside);
}

/// The server had made up the block of the other one, or the chain changed.
#[test]
fn a_lost_send_that_arrives_after_all_is_in_the_journal_again() {
    let young = Answer::InBlock { confirmations: 1 };
    let c = chain(None);
    let (first, child) = (id(&c.first), id(&c.child));
    let both = BTreeSet::from([first, child]);
    good(&c.dir).answer(keys(), &[(first, c.never.clone())]).unwrap();
    let before = std::fs::read(c.dir.at(BOOK)).unwrap();

    // While its rival is final, or nobody says that it is not, it stays lost.
    for there in [Answer::Waiting, young.clone(), DEEP] {
        for rival in [None, Some(Answer::NoAnswer), Some(Answer::InBlock { confirmations: 0 }), Some(DEEP)] {
            let mut answers = vec![(first, there.clone()), (child, there.clone())];
            answers.extend(rival.map(|rival| (c.other, rival)));
            good(&c.dir).answer(keys(), &answers).unwrap();
            assert_eq!(std::fs::read(c.dir.at(BOOK)).unwrap(), before);
        }
    }
    // That the rival is not final any more does not bring back what the server does not have.
    for gone in [Answer::NoAnswer, Answer::NotKnown, Answer::InBlock { confirmations: 0 }] {
        good(&c.dir).answer(keys(), &[(first, gone), (c.other, Answer::NotKnown)]).unwrap();
        assert_eq!(std::fs::read(c.dir.at(BOOK)).unwrap(), before);
    }

    for there in [Answer::Waiting, young] {
        for rival in [Answer::NotKnown, Answer::Waiting, Answer::InBlock { confirmations: FINAL - 1 }] {
            std::fs::write(c.dir.at(BOOK), &before).unwrap();
            let mut book = good(&c.dir);
            book.answer(keys(), &[(first, there.clone()), (c.other, rival.clone())]).unwrap();
            assert_eq!((journal(&book), lost(&book)), ([first].into(), [child].into()));
            assert!(unsure(&book).is_empty());
            assert_eq!(unsure(&good(&c.dir)), [first]);
            // And it can be lost again.
            book.answer(keys(), &[(first, c.never.clone())]).unwrap();
            assert_eq!((journal(&book), lost(&book)), (BTreeSet::new(), both.clone()));

            // Who has the child has what it spends from.
            std::fs::write(c.dir.at(BOOK), &before).unwrap();
            let mut book = good(&c.dir);
            book.answer(keys(), &[(child, there.clone()), (c.other, rival)]).unwrap();
            assert_eq!((journal(&book), lost(&book)), (both.clone(), BTreeSet::new()));
            // Nobody is paid twice: it is waited for again after the next start.
            let mut book = good(&c.dir);
            let (r, change) = reserved(&mut book);
            let beside = c.world.moved(1, r.index, 2);
            assert_eq!(book.save_send(keys(), &beside, change, None).unwrap_err(), StoreError::Waits);
        }
    }
    // In a final block it is done.
    std::fs::write(c.dir.at(BOOK), &before).unwrap();
    let mut book = good(&c.dir);
    book.answer(keys(), &[(child, DEEP), (first, DEEP), (c.other, Answer::NotKnown)]).unwrap();
    assert!(good(&c.dir).journal().is_empty() && good(&c.dir).lost().is_empty());
}

/// Nothing could settle it in the journal, and the notebook would wait for ever.
#[test]
fn what_was_built_on_something_that_is_gone_comes_back_only_in_a_final_block() {
    let c = chain(None);
    let (first, child) = (id(&c.first), id(&c.child));
    let mut book = good(&c.dir);
    book.answer(keys(), &[(first, c.never.clone())]).unwrap();
    // The person sent it again with other bytes, and the book forgot the first one alone.
    book.told(keys(), &[first, child]).unwrap();
    let (r, change) = reserved(&mut book);
    let beside = c.world.moved(0, r.index, 4);
    book.save_send_agreed(keys(), &beside, change, None, &beside_all(&[first])).unwrap();
    book.answer(keys(), &[(child, Answer::Waiting), (c.other, Answer::NotKnown)]).unwrap();
    assert_eq!((journal(&book), told(&book)), ([id(&beside)].into(), [child].into()));
    book.answer(keys(), &[(child, DEEP), (c.other, Answer::NotKnown)]).unwrap();
    assert!(journal(&good(&c.dir)) == [id(&beside)].into() && good(&c.dir).lost().is_empty());
}

/// A higher fee, or the same once more, of what is in the journal pays nobody anew: that something
/// else is lost asks nothing. It does as soon as somebody gets more than before.
#[test]
fn what_takes_the_place_of_a_waiting_one_needs_no_yes_beside_a_loss() {
    let dir = Dir::new();
    let world = World::new(&[60_000, 50_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let waits = world.paid(&[0], stranger(), 20_000, r.index, 2);
    book.save_send(keys(), &waits, change, None).unwrap();
    book.answer(keys(), &[(id(&waits), Answer::Waiting)]).unwrap();
    let (r1, change1) = reserved(&mut book);
    let gone = world.paid(&[1], stranger(), 20_000, r1.index, 2);
    book.save_send(keys(), &gone, change1, None).unwrap();
    book.give_up(keys(), id(&gone)).unwrap();
    book.told(keys(), &[id(&gone)]).unwrap();

    let same = Change::AsBefore(r.index);
    let more = world.paid(&[0], stranger(), 20_001, r.index, 4);
    let mut other = stranger();
    *other.last_mut().unwrap() ^= 1;
    let others = world.paid(&[0], other, 20_000, r.index, 4);
    for facts in [&more, &others] {
        assert_eq!(book.save_send(keys(), facts, same, None).unwrap_err(), StoreError::LostNotAgreed);
    }
    book.save_send(keys(), &world.paid(&[0], stranger(), 20_000, r.index, 4), same, None).unwrap();
    assert_eq!(told(&good(&dir)), [id(&gone)].into(), "nobody said yes to paying beside it");

    // The one in the journal keeps the lost one out, with its coin. One without that coin does not.
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let (r1, change1) = reserved(&mut book);
    let gone = world.paid(&[1], stranger(), 20_000, r1.index, 2);
    book.save_send(keys(), &gone, change1, None).unwrap();
    book.give_up(keys(), id(&gone)).unwrap();
    book.told(keys(), &[id(&gone)]).unwrap();
    let (r, change) = reserved(&mut book);
    let instead = world.paid(&[0, 1], stranger(), 20_000, r.index, 2);
    book.save_send(keys(), &instead, change, None).unwrap();
    book.answer(keys(), &[(id(&instead), Answer::Waiting)]).unwrap();
    let less = world.paid(&[0], stranger(), 20_000, r.index, 6);
    let same = Change::AsBefore(r.index);
    assert_eq!(book.save_send(keys(), &less, same, None).unwrap_err(), StoreError::LostNotAgreed);
    book.save_send(keys(), &world.paid(&[0, 1], stranger(), 20_000, r.index, 6), same, None).unwrap();
}

/// Who gets the rest gets fewer sats when the fee is raised. That pays nobody anew as long as each
/// output is one of before, to the same script, and none of them is larger.
#[test]
fn who_gets_the_rest_may_get_less_of_it_without_a_yes() {
    let world = World::new(&[60_000, 50_000, 40_000]);
    let [a, b, c] = [1, 2, 3].map(|n| [&[0, 20][..], &[n; 20]].concat());
    let (a, b, c) = (a.as_slice(), b.as_slice(), c.as_slice());
    // The first one waits, and one that paid `c` was lost.
    let beside_a_loss = |waits: &Facts| {
        let dir = Dir::new();
        let mut book = new_book(&dir);
        book.save_send(keys(), waits, Change::None, None).unwrap();
        book.answer(keys(), &[(id(waits), Answer::Waiting)]).unwrap();
        let (r, change) = reserved(&mut book);
        let gone = world.paid(&[1], c.to_vec(), 20_000, r.index, 2);
        book.save_send(keys(), &gone, change, None).unwrap();
        book.give_up(keys(), id(&gone)).unwrap();
        book.told(keys(), &[id(&gone)]).unwrap();
        (dir, book)
    };
    let goes = |waits: &Facts, next: &Facts| {
        let (_dir, mut book) = beside_a_loss(waits);
        match book.save_send(keys(), next, Change::None, None) {
            Ok(_) => true,
            Err(StoreError::LostNotAgreed) => false,
            Err(why) => panic!("{why:?}"),
        }
    };
    let gets = |facts: &Facts, script: &[u8]| facts.outputs().iter().filter(|o| o.script == script).map(|o| o.sats).max().unwrap();

    let alone = world.ended(0, &[], b, 2);
    let less = world.ended(0, &[], b, 9);
    assert!(gets(&less, b) < gets(&alone, b));
    assert!(goes(&alone, &less));
    assert!(!goes(&less, &alone), "the rest gets larger");
    assert!(!goes(&alone, &world.ended(0, &[], a, 9)), "somebody else");
    assert!(!goes(&alone, &world.ended(0, &[], c, 9)), "the one that the lost one paid");

    // With somebody beside the rest, each is looked at alone.
    let both = world.ended(0, &[(a, 20_000)], b, 2);
    assert!(goes(&both, &world.ended(0, &[(a, 20_000)], b, 9)));
    assert!(goes(&both, &world.ended(0, &[(a, 19_999)], b, 9)));
    let more = world.ended(0, &[(a, 20_001)], b, 9);
    assert!(gets(&more, b) < gets(&both, b) && !goes(&both, &more), "one gets more, and the rest less");
    let more = world.ended(0, &[(a, 10_000)], b, 2);
    assert!(gets(&more, b) > gets(&both, b) && !goes(&both, &more), "one gets less, and the rest more");
    // The sum for `a` is lower, and there is one payment more.
    let split = world.ended(0, &[(a, 10_000), (a, 9_000)], b, 40);
    assert!(gets(&split, b) < gets(&both, b) && !goes(&both, &split), "one more output");

    // Two for one script: each new one needs one of before that is as large.
    let two = world.ended(0, &[(a, 10_000), (a, 20_000)], b, 2);
    assert!(goes(&two, &world.ended(0, &[(a, 19_000), (a, 10_000)], b, 20)));
    assert!(!goes(&two, &world.ended(0, &[(a, 15_000), (a, 10_001)], b, 20)), "both are not above 10,000");

    // Fewer sats to the same one, and it takes the place of nothing.
    let (_dir, mut book) = beside_a_loss(&alone);
    let beside = world.ended(2, &[], b, 2);
    assert!(gets(&beside, b) < gets(&alone, b));
    assert_eq!(book.save_send(keys(), &beside, Change::None, None).unwrap_err(), StoreError::LostNotAgreed);
}

/// A server or a slip can name any fee. The yes is for one transaction, and no other version of it.
#[test]
fn a_high_fee_needs_a_yes_for_this_very_transaction() {
    let dir = Dir::new();
    let world = World::new(&[600_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let [under, high, higher] = [499, 500, 501].map(|fee| world.moved(0, r.index, fee));
    let limit = crate::notebook_confirm::HIGH_FEE_PER_KVB;
    assert!(under.fee_per_kvb() < Some(limit) && high.fee_per_kvb() >= Some(limit));
    assert!(high.warnings().contains(&crate::notebook_confirm::Warning::HighFee));
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    for high_fee in [None, Some(id(&under)), Some(id(&higher))] {
        let agreed = Agreed { lost: &[], high_fee };
        assert_eq!(book.save_send_agreed(keys(), &high, change, None, &agreed).unwrap_err(), StoreError::HighFeeNotAgreed);
    }
    assert_eq!(book.save_send(keys(), &high, change, None).unwrap_err(), StoreError::HighFeeNotAgreed);
    assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before);
    book.save_send(keys(), &under, change, None).unwrap();
    let agreed = Agreed { lost: &[], high_fee: Some(id(&high)) };
    book.save_send_agreed(keys(), &high, Change::AsBefore(r.index), None, &agreed).unwrap();
    assert_eq!(journal(&good(&dir)), [id(&under), id(&high)].into());
}

/// The very same transaction, made and confirmed again, is not in the book twice.
#[test]
fn a_lost_send_that_is_sent_again_is_not_lost() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    // What is left is too little for a change.
    let first = world.paid(&[0], stranger(), 59_700, 0, 2);
    book.save_send(keys(), &first, Change::None, None).unwrap();
    let spender = world.moved(0, 6, 9).bytes_to_send().unwrap().to_vec();
    let never = Answer::Never { spender, coin_from: world.txs[0].0.clone(), confirmations: FINAL };
    book.answer(keys(), &[(id(&first), never)]).unwrap();
    assert_eq!((journal(&book), lost(&book)), (BTreeSet::new(), [id(&first)].into()));
    book.save_send(keys(), &first, Change::None, None).unwrap();
    assert_eq!((journal(&good(&dir)), lost(&good(&dir))), ([id(&first)].into(), BTreeSet::new()));
}

/// The list of own cards that was made meanwhile does not have its card.
#[test]
fn a_lost_card_that_arrives_after_all_makes_the_newest_one_unknown() {
    let card = own().card(0, "Ana", true).unwrap();
    let c = chain(Some(&card));
    let mut book = good(&c.dir);
    book.answer(keys(), &[(id(&c.first), c.never.clone())]).unwrap();
    book.cards_from_chain(keys(), &World::new(&[60_000]).restored(), &BTreeSet::new()).unwrap();
    assert!(matches!(book.cards().present(), Present::NoCard(_)));
    book.answer(keys(), &[(id(&c.first), Answer::Waiting), (c.other, Answer::NotKnown)]).unwrap();
    assert!(matches!(good(&c.dir).cards().present(), Present::NotKnown));
}

/// Somebody pays the notebook, the payment is in no block, and the notebook spends it
/// `steps` transactions later. Gives that send and the payment. Coin 1 has nothing to do with them.
fn on_a_strangers_payment(dir: &Dir, steps: u32) -> (World, Facts, Vec<u8>) {
    let mut world = World::new(&[60_000, 50_000]);
    let mut paid = Vec::new();
    let mut coin = 0;
    for step in 0..steps {
        let payment = world.paid(&[coin], script(RECEIVE, 5 + 2 * step), 40_000 - 5_000 * u64::from(step), 8 + step, 2);
        let sent = ToSend(payment.bytes_to_send().unwrap().to_vec());
        world.put(&sent, None);
        let tx = ParsedTx::parse(&sent.0).unwrap();
        let at = tx.outputs().iter().position(|o| o.script_pubkey == script(RECEIVE, 5 + 2 * step)).unwrap();
        let (outpoint, sats) = (tx.outpoint(at).unwrap(), tx.outputs()[at].value);
        world.coins.push(Coin { outpoint, sats, place: Place { chain: 0, index: 5 + 2 * step }, confirmed: false });
        coin = world.coins.len() - 1;
        if step == 0 {
            paid = sent.0;
        }
    }
    let mut book = new_book(dir);
    let (r, change) = reserved(&mut book);
    let ours = world.moved(coin, r.index, 2);
    book.save_send(keys(), &ours, change, None).unwrap();
    (world, ours, paid)
}

/// Sends coin 1, which has nothing to do with the others.
fn send_beside(book: &mut Book, world: &World, agreed: &[Txid]) -> Result<(), StoreError> {
    let (r, change) = reserved(book);
    let sent = book.save_send_agreed(keys(), &world.moved(1, r.index, 2), change, None, &beside_all(agreed)).map(drop);
    if sent.is_err() {
        book.release(keys(), r).unwrap();
    }
    sent
}

/// The sender of a payment that we spent replaces it. The coin never exists, so nothing ever
/// spends it, and the answer that the notebook waits for never comes.
#[test]
fn a_send_from_a_payment_that_the_sender_replaced_does_not_block_the_notebook() {
    let dir = Dir::new();
    let (world, ours, paid) = on_a_strangers_payment(&dir, 1);
    let funding = world.txs[0].0.clone();
    let instead = world.moved(0, 12, 9);
    let spender = instead.bytes_to_send().unwrap().to_vec();
    let ours_raw = ours.bytes_to_send().unwrap().to_vec();
    let beside = world.moved(1, 12, 9).bytes_to_send().unwrap().to_vec();
    let mut book = good(&dir);
    for _ in 0..3 {
        book.answer(keys(), &[(id(&ours), Answer::NotKnown)]).unwrap();
        assert_eq!(send_beside(&mut book, &world, &[]), Err(StoreError::Waits));
    }
    let gone = |made_by: &[u8], spender: &[u8], coin_from: &[u8], confirmations| {
        let [made_by, spender, coin_from] = [made_by, spender, coin_from].map(<[u8]>::to_vec);
        [(id(&ours), Answer::CoinNeverMade { made_by, spender, coin_from, confirmations })]
    };
    let mut unsigned: bitcoin::Transaction = bitcoin::consensus::deserialize(&spender).unwrap();
    unsigned.input[0].witness.clear();
    let unsigned = bitcoin::consensus::serialize(&unsigned);
    for (what, answer) in [
        ("not what our coin is from", gone(&beside, &spender, &funding, FINAL)),
        ("our own transaction", gone(&ours_raw, &spender, &paid, FINAL)),
        ("the payment itself", gone(&paid, &paid, &funding, FINAL)),
        ("another coin", gone(&paid, &beside, &funding, FINAL)),
        ("no signature", gone(&paid, &unsigned, &funding, FINAL)),
        ("a coin of another transaction", gone(&paid, &spender, &paid, FINAL)),
        ("no transaction", gone(&[1], &spender, &funding, FINAL)),
    ] {
        assert_eq!(book.answer(keys(), &answer), Err(StoreError::NotShown(NotShown(vec![id(&ours)]))), "{what}");
        assert_eq!(good(&dir).journal().len(), 1, "{what}");
    }
    book.answer(keys(), &gone(&paid, &spender, &funding, FINAL - 1)).unwrap();
    assert_eq!(good(&dir).journal().len(), 1);

    book.answer(keys(), &gone(&paid, &spender, &funding, FINAL)).unwrap();
    let mut book = good(&dir);
    assert_eq!(book.lost()[0].why, WhyLost::CoinNeverMade { confirmations: FINAL });
    assert_eq!(book.to_ask(), [id(&ours), id(&instead)].into());
    assert_eq!(send_beside(&mut book, &world, &[]), Err(StoreError::TellFirst));
    book.told(keys(), &[id(&ours)]).unwrap();
    assert_eq!(send_beside(&mut book, &world, &[]), Err(StoreError::LostNotAgreed));
    send_beside(&mut book, &world, &[id(&ours)]).unwrap();
}

/// Two steps back there is no evidence, and a server may have none at all: the person decides.
#[test]
fn a_send_that_no_answer_settles_can_be_given_up() {
    let dir = Dir::new();
    let (mut world, ours, paid) = on_a_strangers_payment(&dir, 2);
    let (made_by, coin_from) = (paid, world.txs[0].0.clone());
    let spender = world.moved(0, 12, 9).bytes_to_send().unwrap().to_vec();
    let deep = Answer::CoinNeverMade { made_by, spender, coin_from, confirmations: FINAL };
    let mut book = good(&dir);
    assert!(matches!(book.answer(keys(), &[(id(&ours), deep)]), Err(StoreError::NotShown(_))));
    assert_eq!(send_beside(&mut book, &world, &[]), Err(StoreError::Waits));

    // Another version of it, and one that spends its change.
    let index = book.journal()[0].change_index().unwrap();
    let coin = world.coins.len() - 1;
    let again = world.moved(coin, index, 9);
    let sent = book.save_send(keys(), &again, Change::AsBefore(index), None).unwrap();
    world.put(&sent, None);
    let tx = ParsedTx::parse(&sent.0).unwrap();
    let place = Place { chain: 1, index };
    world.coins.push(Coin { outpoint: tx.outpoint(0).unwrap(), sats: tx.outputs()[0].value, place, confirmed: false });
    let (r, change) = reserved(&mut book);
    book.answer(keys(), &[(id(&again), Answer::Waiting)]).unwrap();
    let child = world.moved(coin + 1, r.index, 2);
    book.save_send(keys(), &child, change, None).unwrap();
    let all = BTreeSet::from([id(&ours), id(&again), id(&child)]);

    // The server has had one of them, and whoever has that can send it on.
    for answer in [Answer::Waiting, Answer::NotKnown, Answer::NoAnswer] {
        book.answer(keys(), &[(id(&again), answer)]).unwrap();
        for one in [&ours, &again] {
            assert_eq!(book.give_up(keys(), id(one)), Err(StoreError::Refused("the server has had it")));
        }
    }
    assert!(matches!(book.give_up(keys(), [7; 32]), Err(StoreError::Refused(_))));
    let mut book = good(&dir);
    fail_at(1, Fault::Before);
    assert_eq!(book.give_up(keys(), id(&ours)), Err(BROKEN));
    heal();
    assert_eq!((journal(&book), lost(&book)), (all.clone(), BTreeSet::new()));
    book.give_up(keys(), id(&ours)).unwrap();

    let mut book = good(&dir);
    assert_eq!((journal(&book), lost(&book), book.to_ask()), (BTreeSet::new(), all.clone(), all.clone()));
    let why: BTreeMap<_, _> = book.lost().iter().map(|lost| (lost.entry.txid(), lost.why)).collect();
    let (up, built) = (WhyLost::GivenUp, WhyLost::BuiltOnLost);
    assert_eq!(why, [(id(&ours), up), (id(&again), up), (id(&child), built)].into());
    let given_up = std::fs::read(dir.at(BOOK)).unwrap();
    assert_eq!(send_beside(&mut book, &world, &[]), Err(StoreError::TellFirst));
    let each: Vec<_> = all.iter().copied().collect();
    book.told(keys(), &each).unwrap();
    assert_eq!(send_beside(&mut book, &world, &[id(&again)]), Err(StoreError::LostNotAgreed));
    send_beside(&mut book, &world, &each).unwrap();

    // It is there after all, and with it every version, or a later one would take the place of one.
    let versions = BTreeSet::from([id(&ours), id(&again)]);
    for (there, answer, in_journal, still_lost) in [
        (&again, Answer::Waiting, versions, [id(&child)].into()),
        (&child, Answer::InBlock { confirmations: 1 }, all, BTreeSet::new()),
        (&again, DEEP, BTreeSet::new(), [id(&child)].into()),
        (&ours, DEEP, BTreeSet::new(), [id(&child)].into()),
    ] {
        std::fs::write(dir.at(BOOK), &given_up).unwrap();
        let mut book = good(&dir);
        book.answer(keys(), &[(id(there), answer)]).unwrap();
        let book = good(&dir);
        assert_eq!((journal(&book), lost(&book)), (in_journal, still_lost));
    }
}

/// The card of a send that was given up can be the newest one or not.
#[test]
fn giving_up_a_card_makes_the_list_unknown() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let card = own().card(0, "Ana", true).unwrap();
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let facts = world.card(&card, r.index);
    book.save_send(keys(), &facts, change, Some(&card)).unwrap();
    assert_eq!(book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()), Err(StoreError::Waits));
    book.give_up(keys(), id(&facts)).unwrap();
    assert!(good(&dir).cards_to_find() && matches!(book.cards().present(), Present::NotKnown));
    book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
    assert!(matches!(good(&dir).cards().present(), Present::NoCard(_)));
}

/// A spends coins 0 and 1, B in its place 1 and 2. What takes the place of a lost one goes
/// before the person was told, but not beside another version of it.
#[test]
fn what_takes_the_place_of_a_lost_send_need_not_wait() {
    let dir = Dir::new();
    let world = World::new(&[20_000, 20_000, 20_000, 20_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let same = Change::AsBefore(r.index);
    let a = world.paid(&[0, 1], stranger(), 5_000, r.index, 2);
    book.save_send(keys(), &a, change, None).unwrap();
    let b = world.paid(&[1, 2], stranger(), 5_000, r.index, 3);
    book.save_send(keys(), &b, same, None).unwrap();
    book.give_up(keys(), id(&a)).unwrap();
    assert_eq!(lost(&book), [id(&a), id(&b)].into());
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    for (coins, result) in [
        (&[3][..], Err(StoreError::TellFirst)),
        (&[2], Err(StoreError::TellFirst)),
        (&[0], Err(StoreError::TellFirst)),
        (&[1], Ok(())),
        (&[0, 2], Ok(())),
    ] {
        std::fs::write(dir.at(BOOK), &before).unwrap();
        let mut book = good(&dir);
        let next = world.paid(coins, stranger(), 5_000, r.index, 4);
        // An address of a lost one can be used again only by what takes its place.
        let change = if coins == [3] { reserved(&mut book).1 } else { same };
        let next = if let Change::Reserved(r) = change { world.paid(coins, stranger(), 5_000, r.index, 4) } else { next };
        assert_eq!(book.save_send(keys(), &next, change, None).map(drop), result, "{coins:?}");
    }
    // The same one again.
    std::fs::write(dir.at(BOOK), &before).unwrap();
    let mut book = good(&dir);
    assert_eq!(book.save_send(keys(), &b, same, None).map(drop), Ok(()));
    assert_eq!((journal(&book), lost(&book)), ([id(&b)].into(), [id(&a)].into()));
}

/// One answer that shows nothing costs the others nothing, and is not passed over.
#[test]
fn a_bad_answer_does_not_stop_the_good_ones() {
    let dir = Dir::new();
    let world = World::new(&[60_000, 50_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = world.moved(0, r.index, 2);
    book.save_send(keys(), &first, change, None).unwrap();
    book.answer(keys(), &[(id(&first), Answer::Waiting)]).unwrap();
    let (r, change) = reserved(&mut book);
    let second = world.moved(1, r.index, 2);
    book.save_send(keys(), &second, change, None).unwrap();
    let bad = Answer::Never { spender: vec![1], coin_from: vec![2], confirmations: FINAL };
    let expected = StoreError::NotShown(NotShown(vec![id(&first)]));
    assert_eq!(book.answer(keys(), &[(id(&first), bad), (id(&second), DEEP)]), Err(expected.clone()));
    assert_eq!(journal(&good(&dir)), [id(&first)].into());
    assert_eq!(format!("{expected:?}"), "NotShown(NotShown(1))");
}

/// Without a search there is only the first notebook of a phrase that was just made.
#[test]
fn a_further_notebook_comes_from_a_search() {
    let next = keys_of(PHRASE, NET, 1);
    assert!(NeverUsed::phrase_just_made(next.notebook()).is_err());
    let dir = Dir::new();
    let files = dir.files();
    let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
    let mut index = Index::default();
    files.new_notebook(&next, &mut slot, &mut index, unused(&next), "").unwrap();
    let made = files.new_notebook(keys(), &mut slot, &mut index, unused(keys()), "");
    assert_eq!(made.err(), Some(StoreError::Refused("a further notebook comes from a search")));
    let searched = NeverUsed::as_if_searched(keys().notebook());
    files.new_notebook(keys(), &mut slot, &mut index, searched, "").unwrap();
}

/// A block can be replaced, and a server can lie: a young block says that the server has it,
/// and nothing leaves the journal.
#[test]
fn a_young_block_ends_nothing() {
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = world.moved(0, r.index, 2);
    let again = world.moved(0, r.index, 9);
    book.save_send(keys(), &first, change, None).unwrap();
    book.save_send(keys(), &again, Change::AsBefore(r.index), None).unwrap();
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    for confirmations in 1..FINAL {
        book.answer(keys(), &[(id(&first), Answer::InBlock { confirmations })]).unwrap();
        assert!(book.lost().is_empty());
        assert!(unsure(&book).is_empty());
        assert_eq!(book.journal().len(), 2);
    }
    assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before);
    // The block is gone again.
    book.answer(keys(), &[(id(&first), Answer::NotKnown)]).unwrap();
    assert!(book.lost().is_empty());
    assert_eq!(unsure(&book).len(), 2);
    book.answer(keys(), &[(id(&first), DEEP)]).unwrap();
    assert!(book.lost().is_empty());
    assert!(good(&dir).journal().is_empty());
}

/// What spends from a replaced transaction is as open as that one.
#[test]
fn a_replacement_opens_what_was_built_on_the_old_one() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let first = world.moved(0, r.index, 2);
    let sent = book.save_send(keys(), &first, change, None).unwrap();
    book.answer(keys(), &[(id(&first), Answer::Waiting)]).unwrap();
    world.put(&sent, None);
    let tx = ParsedTx::parse(&sent.0).unwrap();
    let place = Place { chain: 1, index: r.index };
    world.coins.push(Coin { outpoint: tx.outpoint(0).unwrap(), sats: tx.outputs()[0].value, place, confirmed: false });
    let (r2, change2) = reserved(&mut book);
    let child = world.moved(1, r2.index, 2);
    book.save_send(keys(), &child, change2, None).unwrap();
    book.answer(keys(), &[(id(&child), Answer::Waiting)]).unwrap();
    assert!(unsure(&book).is_empty());

    let again = world.moved(0, r.index, 9);
    book.save_send(keys(), &again, Change::AsBefore(r.index), None).unwrap();
    assert_eq!(unsure(&book), [id(&first), id(&child), id(&again)]);
    book.answer(keys(), &[(id(&again), DEEP)]).unwrap();
    assert!(matches!(book.lost(), [lost] if lost.entry.txid() == id(&child) && lost.why == WhyLost::BuiltOnLost));
}

/// The version of a send that got into a block ends the others. If that one has the card too,
/// the card stays; if none has it any more, the newest card is not known.
#[test]
fn a_card_follows_the_transaction_that_carries_it() {
    let world = World::new(&[60_000]);
    let card = own().card(0, "Ana", true).unwrap();
    for other_has_it in [true, false] {
        let dir = Dir::new();
        let mut book = new_book(&dir);
        let (r, change) = reserved(&mut book);
        let first = world.card(&card, r.index);
        book.save_send(keys(), &first, change, Some(&card)).unwrap();
        let hash = card.card().hash(book.cards().cards().next().unwrap().origin());
        let (other, carries) = if other_has_it {
            let tx = world.draft(|input| Draft::card(input, &card).unwrap(), r.index);
            (world.facts(&tx, &Meant::Card(card.card()), Some(r.index)), Some(&card))
        } else {
            (world.moved(0, r.index, 9), None)
        };
        book.save_send(keys(), &other, Change::AsBefore(r.index), carries).unwrap();
        // At once, not only when it is in a block.
        let now = good(&dir);
        assert_eq!(now.carrier(&hash), other_has_it.then(|| id(&other)).as_ref());
        assert_eq!(matches!(now.cards().present(), Present::NotKnown), !other_has_it);
        book.answer(keys(), &[(id(&other), DEEP)]).unwrap();
        assert!(book.lost().is_empty());
        let mut book = good(&dir);
        if other_has_it {
            assert_eq!(book.carrier(&hash), Some(&id(&other)));
            assert!(matches!(book.cards().present(), Present::Card(_)));
        } else {
            assert_eq!(book.carrier(&hash), None);
            assert!(matches!(book.cards().present(), Present::NotKnown));
            // Until the chain was asked.
            book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
            assert!(matches!(good(&dir).cards().present(), Present::NoCard(_)));
        }
    }
}

/// Which step was final, whatever the order in which the server says so: none is forgotten before
/// a scan knows the latest one.
#[test]
fn a_final_step_is_kept_until_a_scan_knows_a_later_one() {
    let card = own().card(0, "Ana", true).unwrap();
    for order in [[0, 1], [1, 0]] {
        for at_once in [true, false] {
            let dir = Dir::new();
            let mut world = World::new(&[60_000, 50_000]);
            let mut book = new_book(&dir);
            let (r, change) = reserved(&mut book);
            let first = world.card(&card, r.index);
            let sent = book.save_send(keys(), &first, change, Some(&card)).unwrap();
            book.answer(keys(), &[(id(&first), Answer::Waiting)]).unwrap();
            let spent = ParsedTx::parse(&sent.0).unwrap().inputs()[0].spends;
            world.coins.retain(|coin| coin.outpoint != spent);
            let (r, change) = reserved(&mut book);
            let second = world.card(&numbered(1), r.index);
            book.save_send(keys(), &second, change, Some(&numbered(1))).unwrap();
            let cards: BTreeSet<CardHash> =
                book.cards().cards().map(|card| card.card().card().hash(card.origin())).collect();

            // Young blocks are none.
            let young = Answer::InBlock { confirmations: FINAL - 1 };
            book.answer(keys(), &[(id(&first), young.clone()), (id(&second), young)]).unwrap();
            assert_eq!(good(&dir).settled(), &Settled::none());
            let answers = order.map(|n| (id([&first, &second][n]), DEEP));
            if at_once {
                book.answer(keys(), &answers).unwrap();
            } else {
                answers.iter().for_each(|one| good(&dir).answer(keys(), std::slice::from_ref(one)).unwrap());
            }
            let mut book = good(&dir);
            let both = Settled { steps: [id(&first), id(&second)].into(), cards: cards.clone() };
            assert_eq!(book.settled(), &both);
            assert_eq!(format!("{both:?}"), "Settled(2 steps, 2 cards)");

            // A scan has the order. The cards stay, and nothing to add changes nothing.
            book.settle(keys(), Settled { steps: [id(&second)].into(), cards: BTreeSet::new() }).unwrap();
            let latest = Settled { steps: [id(&second)].into(), cards };
            assert_eq!(good(&dir).settled(), &latest);
            book.settle(keys(), Settled::none()).unwrap();
            assert_eq!(good(&dir).settled(), &latest);
        }
    }
    // A payment is no step.
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let moved = world.moved(0, r.index, 2);
    book.save_send(keys(), &moved, change, None).unwrap();
    book.answer(keys(), &[(id(&moved), DEEP)]).unwrap();
    assert!(book.journal().is_empty() && book.settled() == &Settled::none());
}

/// In one write: the card leaves the list, and its name and number stay for the owner.
#[test]
fn a_card_that_is_gone_keeps_its_name() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000]);
    let empty = world.clone();
    let facts = world.card(&numbered(0), 0);
    world.put(&ToSend(facts.bytes_to_send().unwrap().to_vec()), None);
    let settled = Settled { steps: [[7; 32]].into(), cards: [[8; 32]].into() };
    let mut book = restoring(&dir).finish(keys(), &world.scan(), &world.restored(), &settled).unwrap();
    assert_eq!(good(&dir).settled(), &settled);
    let hash = book.cards().cards().next().map(|card| card.card().card().hash(card.origin())).unwrap();

    // Not asked for, so nothing is said to be gone; and what is there is not gone.
    book.cards_from_chain(keys(), &world.restored(), &[hash].into()).unwrap();
    assert!(good(&dir).gone_names().next().is_none() && listed(&book) == [0]);

    let gone = [hash].into();
    fail_at(1, Fault::Before);
    assert_eq!(book.cards_from_chain(keys(), &empty.restored(), &gone), Err(BROKEN));
    heal();
    assert!(listed(&book) == [0] && book.gone_cards().next().is_none());
    book.cards_from_chain(keys(), &empty.restored(), &gone).unwrap();
    let mut book = good(&dir);
    assert!(listed(&book).is_empty());
    let told: Vec<_> = book.gone_cards().map(|gone| (gone.card, gone.number, gone.name.as_str())).collect();
    assert_eq!(told, [(hash, 0, "Ana")]);
    book.told_of_cards(keys(), &[[1; 32]]).unwrap();
    assert_eq!(good(&dir).gone_cards().count(), 1);
    book.told_of_cards(keys(), &[hash]).unwrap();
    let mut book = good(&dir);
    assert_eq!((book.gone_cards().count(), book.gone_names().collect::<Vec<_>>()), (0, vec!["Ana"]));
    book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
    assert!(good(&dir).gone_names().next().is_none() && listed(&book) == [0]);
}

/// A card that is gone is recorded again from the same coin, so it has the same hash. After every
/// step that changes the list, the book on the disk is read.
#[test]
fn a_gone_card_that_is_recorded_again_costs_no_book() {
    let dir = Dir::new();
    let empty = World::new(&[60_000]);
    let mut world = empty.clone();
    let facts = world.card(&numbered(0), 0);
    world.put(&ToSend(facts.bytes_to_send().unwrap().to_vec()), None);
    let mut book = restoring(&dir).finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap();
    let hash = book.cards().cards().next().map(|card| card.card().card().hash(card.origin())).unwrap();
    let state = |book: &Book| (listed(book), book.gone_names().count(), book.cards_to_find());
    let lose = |book: &mut Book| {
        book.cards_from_chain(keys(), &empty.restored(), &[hash].into()).unwrap();
        assert_eq!(state(&good(&dir)), (vec![], 1, false));
    };
    lose(&mut book);

    // Sent again, and the person knows of it or not.
    let (r, change) = reserved(&mut book);
    let again = empty.card(&numbered(0), r.index);
    assert_ne!(id(&again), id(&facts));
    book.save_send(keys(), &again, change, Some(&numbered(0))).unwrap();
    assert_eq!(book.carrier(&hash), Some(&id(&again)));
    let mut book = good(&dir);
    assert_eq!((state(&book), book.journal().len()), ((vec![0], 0, false), 1));

    // Given up, back again, and lost for good to another transaction.
    book.give_up(keys(), id(&again)).unwrap();
    let mut book = good(&dir);
    assert_eq!(state(&book), (vec![], 0, true));
    book.cards_from_chain(keys(), &empty.restored(), &[hash].into()).unwrap();
    book.answer(keys(), &[(id(&again), Answer::Waiting)]).unwrap();
    let mut book = good(&dir);
    assert_eq!((state(&book), book.journal().len()), ((vec![], 0, true), 1));
    let mut there = empty.clone();
    there.put(&ToSend(again.bytes_to_send().unwrap().to_vec()), None);
    book.cards_from_chain(keys(), &there.restored(), &BTreeSet::new()).unwrap();
    assert_eq!(state(&good(&dir)), (vec![0], 0, false));
    let spender = empty.moved(0, 6, 9).bytes_to_send().unwrap().to_vec();
    let never = Answer::Never { spender, coin_from: empty.txs[0].0.clone(), confirmations: FINAL };
    book.answer(keys(), &[(id(&again), never)]).unwrap();
    let mut book = good(&dir);
    assert_eq!((state(&book), lost(&book)), ((vec![], 0, true), [id(&again)].into()));

    // Gone, and then in a final block after all.
    book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
    book.told(keys(), &[id(&again)]).unwrap();
    lose(&mut book);
    let (r, change) = reserved(&mut book);
    let third = empty.card(&numbered(0), r.index);
    book.save_send(keys(), &third, change, Some(&numbered(0))).unwrap();
    good(&dir).answer(keys(), &[(id(&third), DEEP)]).unwrap();
    let book = good(&dir);
    assert_eq!((state(&book), book.settled().cards.clone()), ((vec![0], 0, false), [hash].into()));

    // The book is lost while a card is gone: the next one starts from the chain.
    std::fs::remove_file(dir.at(BOOK)).unwrap();
    let mut book = restoring(&dir).finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap();
    lose(&mut book);
    std::fs::remove_file(dir.at(BOOK)).unwrap();
    drop(restoring(&dir).finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap());
    assert_eq!(state(&good(&dir)), (vec![0], 0, false));
}

/// Whatever goes wrong in this code: a book that could not be read again is not written. The one
/// on the disk and the one in memory stay.
#[test]
fn a_book_that_could_not_be_read_is_not_written() {
    type Break<'a> = &'a dyn Fn(&mut State);
    let listed_and_gone = |state: &mut State| {
        let card = *state.carriers.keys().next().unwrap();
        state.gone_cards.push(GoneCard { card, number: 0, name: "Ana".into(), told: false });
    };
    let entry_twice = |state: &mut State| state.journal.push(state.journal[0].clone());
    let in_both = |state: &mut State| {
        let entry = state.journal[0].clone();
        state.lost.push(Lost { entry, why: WhyLost::GivenUp, by: None, parent: None, told: false });
    };
    let known_and_to_find = |state: &mut State| state.cards_to_find = true;
    let breaks: [Break<'_>; 4] = [&listed_and_gone, &entry_twice, &in_both, &known_and_to_find];
    for (n, broken) in breaks.into_iter().enumerate() {
        let dir = Dir::new();
        with_two_cards(&dir);
        let mut book = good(&dir);
        let before = std::fs::read(dir.at(BOOK)).unwrap();
        let made = book.change(keys(), |state| {
            broken(state);
            Ok(())
        });
        assert!(matches!(made, Err(StoreError::Refused(_))), "{n}");
        assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before, "{n}");
        assert_eq!((book.journal().len(), book.lost().len(), book.gone_names().count()), (1, 0, 0), "{n}");
        assert!(!book.cards_to_find());
        // It still can be written.
        book.set_proof(keys(), false).unwrap();
        assert_eq!(good(&dir).proof(), Proof::Off);

        // Nor is it the start of a book.
        let mut state = book.state.clone();
        broken(&mut state);
        let other = Dir::new();
        let Restoring { files, slot, .. } = restoring(&other);
        assert!(matches!(Book::start(&files, slot, keys(), state), Err(StoreError::Refused(_))), "{n}");
        assert!(!other.at(BOOK).exists());
    }
}

/// How long the check before each write takes. Run it with `--release --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn time_of_a_large_book() {
    let dir = Dir::new();
    with_two_cards(&dir);
    let mut book = good(&dir);
    book.change(keys(), |state| {
        for n in 0..10_000u32 {
            let mut note = [0; 32];
            note[..4].copy_from_slice(&n.to_le_bytes());
            state.marks.insert(note, Marks { read: true, sender: Some([4; 32]), ..Marks::default() });
        }
        (0..5_000).for_each(|i| state.addresses.mark_used(CHANGE, i, true).unwrap());
        Ok(())
    })
    .unwrap();
    let size = std::fs::metadata(dir.at(BOOK)).unwrap().len();
    let start = Instant::now();
    (0..20).for_each(|n| book.set_proof(keys(), n % 2 == 0).unwrap());
    let write = start.elapsed() / 20;
    let start = Instant::now();
    (0..20).for_each(|_| drop(good(&dir)));
    println!("{size} bytes: a change {write:?}, reading {:?}", start.elapsed() / 20);
}

/// What the book says was final or is gone is read as strictly as the rest, also with a right MAC.
#[test]
fn what_was_final_or_is_gone_is_read_strictly() {
    let made = || {
        let dir = Dir::new();
        with_two_cards(&dir);
        let mut book = good(&dir);
        let settled = Settled { steps: [[7; 32]].into(), cards: [[8; 32]].into() };
        book.settle(keys(), settled).unwrap();
        (dir, book)
    };
    type Edit<'a> = &'a dyn Fn(&mut serde_json::Value);
    let gone = |card: &str| serde_json::json!({"card": card, "number": 3, "name": "Ana", "told": false});
    let (one, two) = ("09".repeat(32), "0a".repeat(32));
    let read = |edit: Edit<'_>| {
        let (dir, _book) = made();
        let mut book: serde_json::Value = serde_json::from_str(&body(&dir)).unwrap();
        edit(&mut book);
        std::fs::write(dir.at(BOOK), frame(keys().book_key(), 1, &book.to_string())).unwrap();
        matches!(open(&dir), Opened::Good(_))
    };
    assert!(read(&|_| {}) && read(&|book| book["gone_cards"] = serde_json::json!([gone(&one), gone(&two)])));
    for field in ["final_steps", "final_cards", "gone_cards"] {
        assert!(!read(&|book| drop(book.as_object_mut().unwrap().remove(field))), "{field}");
        assert!(!read(&|book| book[field] = serde_json::json!(["00"])), "{field}");
        let twice = |book: &mut serde_json::Value| {
            let first = if field == "gone_cards" { gone(&one) } else { book[field][0].clone() };
            book[field] = serde_json::json!([first, first]);
        };
        assert!(!read(&twice), "{field}");
    }
    let (dir, book) = made();
    let listed = book.cards().cards().next().map(|c| hex::encode(c.card().card().hash(c.origin()))).unwrap();
    drop(dir);
    assert!(!read(&|book| book["gone_cards"] = serde_json::json!([gone(&listed)])), "in the list and gone");
    assert!(!read(&|book| {
        let mut entry = gone(&one);
        entry["more"] = true.into();
        book["gone_cards"] = serde_json::json!([entry]);
    }));
}

fn numbered(number: u8) -> OwnCard {
    own().card(number, "Ana", true).unwrap()
}

/// Card 0 in a final block, and card 1 that waits and is replaced by `other`: gives those two.
fn replaced_card(dir: &Dir, world: &mut World, other: Option<&OwnCard>) -> [Facts; 2] {
    let mut book = new_book(dir);
    let send = |book: &mut Book, world: &World, card: &OwnCard| {
        let (r, change) = reserved(book);
        let facts = world.card(card, r.index);
        let sent = book.save_send(keys(), &facts, change, Some(card)).unwrap();
        let spent = ParsedTx::parse(&sent.0).unwrap().inputs()[0].spends;
        let coin = world.coins.iter().position(|coin| coin.outpoint == spent).unwrap();
        (facts, sent, coin, r.index)
    };
    let (older, sent, coin, _) = send(&mut book, world, &numbered(0));
    world.put(&sent, Some(101));
    world.coins.remove(coin);
    book.answer(keys(), &[(id(&older), DEEP)]).unwrap();
    let (first, _, coin, index) = send(&mut book, world, &numbered(1));
    let second = other.map_or_else(|| world.moved(coin, index, 9), |card| world.card(card, index));
    book.save_send(keys(), &second, Change::AsBefore(index), other).unwrap();
    world.coins.remove(coin);
    [first, second]
}

fn listed(book: &Book) -> Vec<u8> {
    book.cards().cards().map(|card| card.card().card().number()).collect()
}

/// The list never counts as known with an older card missing, whichever of the two arrives.
#[test]
fn a_card_replaced_by_another_one_loses_no_older_card() {
    for arrives in [0, 1] {
        let dir = Dir::new();
        let mut world = World::new(&[60_000, 50_000]);
        let sent = replaced_card(&dir, &mut world, Some(&numbered(2)));
        let mut book = good(&dir);
        assert!(matches!(book.cards().present(), Present::NotKnown) && book.cards_to_find());
        assert_eq!(book.journal().len(), 2);

        // The server shows neither: a list without them is not taken.
        assert_eq!(book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()), Err(StoreError::Waits));
        assert!(good(&dir).cards_to_find());

        // It shows the other one, and then this one is in a block.
        let sent = sent.map(|facts| ToSend(facts.bytes_to_send().unwrap().to_vec()));
        let mut before = world.clone();
        before.put(&sent[1 - arrives], None);
        book.cards_from_chain(keys(), &before.restored(), &BTreeSet::new()).unwrap();
        assert_eq!((listed(&good(&dir)), good(&dir).cards_to_find()), (vec![0, 2 - arrives as u8], false));
        let made = ParsedTx::parse(&sent[arrives].0).unwrap().txid();
        book.answer(keys(), &[(made, DEEP)]).unwrap();
        let mut book = good(&dir);
        assert!(book.journal().is_empty() && book.cards_to_find());
        assert!(matches!(book.cards().present(), Present::NotKnown));

        world.put(&sent[arrives], Some(102));
        book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
        assert_eq!((listed(&good(&dir)), good(&dir).cards_to_find()), (vec![0, 1 + arrives as u8], false));
    }
}

/// A new card does not make a list whole that was given up.
#[test]
fn a_new_card_does_not_end_the_search_for_the_others() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000, 50_000, 40_000]);
    let [_, second] = replaced_card(&dir, &mut world, None);
    let mut book = good(&dir);
    book.answer(keys(), &[(id(&second), DEEP)]).unwrap();
    let (r, change) = reserved(&mut book);
    let facts = world.card(&numbered(2), r.index);
    let sent = book.save_send(keys(), &facts, change, Some(&numbered(2))).unwrap();
    assert!(good(&dir).cards_to_find() && matches!(book.cards().present(), Present::NotKnown));
    world.put(&sent, None);
    book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
    assert_eq!((listed(&good(&dir)), good(&dir).cards_to_find()), (vec![0, 2], false));
}

/// The list was made while the server did not show a card, and that one arrives.
#[test]
fn a_card_that_the_list_from_the_chain_missed_makes_it_unknown() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000, 50_000]);
    let [first, second] = replaced_card(&dir, &mut world, None);
    let mut book = good(&dir);
    // What replaced it is there, so the list without it is right for now.
    book.answer(keys(), &[(id(&second), Answer::Waiting)]).unwrap();
    book.cards_from_chain(keys(), &world.restored(), &BTreeSet::new()).unwrap();
    assert_eq!((listed(&good(&dir)), good(&dir).cards_to_find()), (vec![0], false));
    book.answer(keys(), &[(id(&first), DEEP)]).unwrap();
    assert!(good(&dir).cards_to_find() && matches!(book.cards().present(), Present::NotKnown));
}

#[test]
fn what_a_send_pays_is_marked_and_what_does_not_fit_is_refused() {
    let dir = Dir::new();
    let world = World::new(&[60_000, 20_000]);
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let before = std::fs::read(dir.at(BOOK)).unwrap();
    let card = own().card(0, "Ana", true).unwrap();
    let (moved, carries) = (world.moved(0, r.index, 2), world.card(&card, r.index));
    let elsewhere = world.moved(0, 5, 2);
    let other_name = own().card(0, "Eve", true).unwrap();
    let not_ours = second().card(0, "Ana", true).unwrap();
    let theirs = world.card(&not_ours, r.index);
    let refused = [
        (&theirs, change, Some(&not_ours)),
        (&elsewhere, change, None),
        (&moved, Change::None, None),
        (&moved, Change::AsBefore(r.index), None),
        (&moved, Change::Reserved(Reservation { id: 7, ..r }), None),
        (&moved, change, Some(&card)),
        (&carries, change, None),
        (&carries, change, Some(&other_name)),
    ];
    for (n, (facts, change, card)) in refused.into_iter().enumerate() {
        let result = book.save_send(keys(), facts, change, card);
        assert!(matches!(result, Err(StoreError::Refused(_))), "{n}: {result:?}");
    }
    assert_eq!(std::fs::read(dir.at(BOOK)).unwrap(), before);

    // An own top-up address that is paid, and no change: the reserved address is free again.
    let own_address = world.paid(&[1], script(RECEIVE, 3), 19_700, r.index, 2);
    assert!(own_address.outputs().len() == 1);
    book.save_send(keys(), &own_address, change, None).unwrap();
    let book = good(&dir);
    assert!(book.addresses().is_used(RECEIVE, 3) && !book.addresses().is_used(RECEIVE, 1));
    assert_eq!(book.addresses().next_change().unwrap(), r.index);
    assert_eq!(book.journal()[0].change_index(), None);
}

/// The facts of notebook 0 in the book of notebook 1.
#[test]
fn a_book_sends_nothing_of_another_notebook() {
    let dir = Dir::new();
    let files = dir.files();
    let theirs = keys_of(PHRASE, NET, 1);
    let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
    let mut book = files.new_notebook(&theirs, &mut slot, &mut Index::default(), unused(&theirs), "").unwrap();
    let r = book.reserve(&theirs).unwrap();
    let facts = World::new(&[60_000]).moved(0, r.index, 2);
    let result = book.save_send(&theirs, &facts, Change::Reserved(r), None);
    assert_eq!(result.unwrap_err(), StoreError::Refused("a transaction of another notebook"));
}

/// Every file of each phrase is gone, also what was set aside or not finished, and a book that is
/// still open somewhere writes nothing afterwards: not without a folder, and not into the folder of
/// the next wallet, which can be of the same phrase.
#[test]
fn erase_leaves_no_file_and_a_late_write_makes_none() {
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let kept = dir.0.join("config.json");
    std::fs::write(&kept, "{}").unwrap();
    for name in ["nbk-index-main-00000000.json", "nbk-index-regtest-73c5da0a.json.aside-1", "nbk-index-regtest-73c5da0a.json.tmp"] {
        std::fs::write(dir.0.join(name), "x").unwrap();
    }
    std::fs::write(dir.at("nbk-scan-regtest-73c5da0a-0.json.tmp"), "x").unwrap();
    erase_all(&dir.0).unwrap();
    let left = |dir: &Dir| -> Vec<_> { std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name()).collect() };
    assert_eq!(left(&dir), ["config.json"]);
    let id = [7; 32];
    let read = Marks { read: true, ..Marks::default() };
    assert_eq!(book.set_marks(keys(), id, read.clone()).unwrap_err(), StoreError::Disk(ErrorKind::NotFound));
    assert_eq!(left(&dir), ["config.json"]);
    let _next = dir.files();
    assert_eq!(book.set_marks(keys(), id, read).unwrap_err(), StoreError::Changed);
    std::fs::remove_file(&kept).unwrap();
    assert_eq!(dir.names(), Vec::<String>::new());
    // Nothing there is no error.
    erase_all(&dir.0).unwrap();
    erase_all(&dir.0).unwrap();
}

/// After the short wait the files go, also under a process that never lets go.
#[test]
fn erase_does_not_stop_at_a_lock_of_another_process() {
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let theirs = File::options().write(true).open(dir.at(LOCK)).unwrap();
    theirs.lock().unwrap();
    let start = Instant::now();
    erase_all(&dir.0).unwrap();
    assert!((PATIENCE..PATIENCE * 5).contains(&start.elapsed()), "{:?}", start.elapsed());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
    drop(theirs);
    assert_eq!(book.set_proof(keys(), false), Err(StoreError::Disk(ErrorKind::NotFound)));
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}

// --- the address that the owner was shown ---

/// It is in the file before the caller has it. The same one again writes nothing, also after a
/// restart, and the one before it is named only if it was paid.
#[test]
fn a_shown_address_is_saved_first_and_stays_until_it_is_paid() {
    for fault in [Fault::Before, Fault::During, Fault::After] {
        let dir = Dir::new();
        let mut book = new_book(&dir);
        fail_at(1, fault);
        assert_eq!(book.top_up(keys()), Err(BROKEN), "{fault:?}");
        heal();
        let mut book = good(&dir);
        assert_eq!(book.top_up(keys()), Ok(TopUp { index: 1, before: None }));
        let written = body(&dir);
        assert_eq!(good(&dir).top_up(keys()), book.top_up(keys()));
        assert_eq!(body(&dir), written, "nothing more is written");

        let before = book.addresses().clone();
        let mut after = before.clone();
        after.mark_used(RECEIVE, 1, false).unwrap();
        book.scanned(keys(), &before, after).unwrap();
        assert_eq!(book.top_up(keys()), Ok(TopUp { index: 3, before: Some(1) }));
        assert_eq!(good(&dir).top_up(keys()), Ok(TopUp { index: 3, before: Some(1) }));
        // The payment to it is gone: nothing was paid before 3.
        let before = book.addresses().clone();
        let mut after = before.clone();
        after.mark_gone(RECEIVE, 1).unwrap();
        book.scanned(keys(), &before, after).unwrap();
        assert_eq!(book.top_up(keys()), Ok(TopUp { index: 3, before: None }));
        assert!(book.addresses().is_used(RECEIVE, 1) && !book.addresses().is_paid(RECEIVE, 1));
    }
}

/// Only what a whole search asked for and did not find is gone, and never what an own transaction
/// pays that the server may not have yet.
#[test]
fn only_a_whole_search_says_that_a_payment_is_gone() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000]);
    let scan = world.scan();
    let mut book = restoring(&dir).finish(keys(), &scan, &world.restored(), &Settled::none()).unwrap();
    let (r, change) = reserved(&mut book);
    let facts = world.moved(0, r.index, 2);
    let sent = book.save_send(keys(), &facts, change, None).unwrap();
    let before = book.addresses().clone();
    let mut paid = before.clone();
    paid.mark_used(RECEIVE, 3, false).unwrap();
    book.scanned(keys(), &before, paid).unwrap();

    let gone = |book: &Book, scan: &NotebookScan| {
        let mut after = book.addresses().clone();
        book.mark_gone(scan, &mut after).unwrap();
        let is_gone = |(chain, index): &(usize, u32)| !after.is_paid(*chain, *index);
        after.used().filter(is_gone).collect::<Vec<_>>()
    };
    let whole = world.scan();
    assert_eq!(gone(&book, &whole), [(RECEIVE, 3)], "not the change that is on its way");
    let quick = scan_notebook(&world, keys().notebook(), &mut book.addresses().clone(), Some(&whole), Reach::Refresh { cards: 1 });
    assert_eq!(gone(&book, &quick.unwrap()), []);
    // Given up it may still arrive, also after the owner was told.
    let sent_id = id(&facts);
    book.give_up(keys(), sent_id).unwrap();
    assert_eq!(gone(&book, &whole), [(RECEIVE, 3)]);
    book.told(keys(), &[sent_id]).unwrap();
    assert_eq!(told(&book), [sent_id].into());
    assert_eq!(gone(&book, &whole), [(RECEIVE, 3)], "nor the change of a lost one");
    world.put(&sent, None);
    assert_eq!(gone(&book, &world.scan()), [(RECEIVE, 3)]);
}

// --- the highest block, and what the final ones spend ---

/// Said before, they go into the same write as what was seen there, and nothing else writes them. A
/// server can name another block, also a lower one. Who named it is kept with it.
#[test]
fn the_highest_block_is_saved_with_what_was_seen_in_it() {
    let block = |height, of| Some(SeenBlock { height, of: [of; 32] });
    let at = |height, of| SeenBlocks { chosen: block(height, of), claims: block(height + 1_000, of + 1).into_iter().chain(block(height + 10, 9)).collect() };
    let dir = Dir::new();
    let world = World::new(&[60_000]);
    let mut restoring = restoring(&dir);
    restoring.saw_block(at(100, 1));
    let mut book = restoring.finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap();
    assert_eq!(*good(&dir).highest_blocks(), at(100, 1));

    for (next, fault) in [(at(107, 2), None), (at(105, 2), None), (at(108, 3), Some(Fault::Before)), (at(109, 4), Some(Fault::During))] {
        let saved = book.highest_blocks().clone();
        book.saw_block(next.clone());
        assert_eq!((book.highest_blocks(), good(&dir).highest_blocks()), (&saved, &saved), "not written yet");
        let before = book.addresses().clone();
        if let Some(fault) = fault {
            fail_at(1, fault);
            assert_eq!(book.scanned(keys(), &before, before.clone()), Err(BROKEN));
            heal();
            assert_eq!((book.highest_blocks(), good(&dir).highest_blocks()), (&saved, &saved));
        }
        // An answer that changes nothing else writes it too.
        if fault.is_some() { book.answer(keys(), &[]) } else { book.scanned(keys(), &before, before.clone()) }.unwrap();
        assert_eq!((book.highest_blocks(), good(&dir).highest_blocks()), (&next, &next));
    }
    // What an answer brings, once.
    let written = body(&dir);
    book.saw_block(at(109, 4));
    fail_at(1, Fault::Before);
    book.answer(keys(), &[]).unwrap();
    heal();
    assert_eq!(body(&dir), written);
    assert_eq!(format!("{:?}", block(5, 1).unwrap()), "SeenBlock(5)");
}

/// The coins of a final step and card stay when a later scan does not have them, over a restart, until
/// the owner lets them go.
#[test]
fn what_a_final_one_spends_is_kept_until_it_is_let_go() {
    let dir = Dir::new();
    let mut world = World::new(&[60_000]);
    let empty = world.clone();
    let facts = world.card(&numbered(0), 0);
    let raw = facts.bytes_to_send().unwrap().to_vec();
    world.put(&ToSend(raw.clone()), None);
    let spends = spent_by(&ParsedTx::parse(&raw).unwrap());
    let mut book = restoring(&dir).finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap();
    book.keep_final_spends(keys(), &world.scan()).unwrap();
    assert!(book.final_spends(&id(&facts)).is_empty(), "not final");
    let card = book.cards().cards().next().map(|card| card.card().card().hash(card.origin())).unwrap();
    // The card alone, whose carrier the book knows, and the step alone.
    for settled in [Settled { steps: [].into(), cards: [card].into() }, Settled { steps: [id(&facts)].into(), cards: [].into() }] {
        book.state.settled = settled;
        book.keep_final_spends(keys(), &world.scan()).unwrap();
        assert_eq!(good(&dir).final_spends(&id(&facts)), spends);
        for _ in 0..2 {
            book.keep_final_spends(keys(), &empty.scan()).unwrap();
            assert_eq!(good(&dir).final_spends(&id(&facts)), spends, "missed, and kept");
        }
        let missing = book.missing(&empty.scan()).unwrap().unwrap();
        let (steps, cards): (Vec<_>, Vec<_>) = (missing.steps().iter().copied().collect(), missing.cards().iter().map(|m| m.card).collect());
        book.drop_missing(keys(), missing.agreed(&steps, &cards).unwrap()).unwrap();
        book.keep_final_spends(keys(), &empty.scan()).unwrap();
        assert!(good(&dir).final_spends(&id(&facts)).is_empty());
    }

    // Settled by an answer, before a scan has it.
    let dir = Dir::new();
    let mut book = new_book(&dir);
    let (r, change) = reserved(&mut book);
    let facts = empty.card(&numbered(0), r.index);
    book.save_send(keys(), &facts, change, Some(&numbered(0))).unwrap();
    book.answer(keys(), &[(id(&facts), DEEP)]).unwrap();
    assert_eq!(good(&dir).final_spends(&id(&facts)), spends);
}

/// It is in the first write of the book, new or restored, and goes only with a search that was seen to end.
#[test]
fn a_book_keeps_that_nobody_saw_its_search_end() {
    for unseen in [false, true] {
        let (made, found) = (Dir::new(), Dir::new());
        let Read::NoneYet(mut slot) = made.files().read_index().unwrap() else { panic!() };
        let never_used = if unseen { unused(keys()).end_not_seen() } else { unused(keys()) };
        drop(made.files().new_notebook(keys(), &mut slot, &mut Index::default(), never_used, "Diary").unwrap());
        let world = World::new(&[60_000]);
        let mut restore = restoring(&found);
        restore.end_not_seen(unseen);
        drop(restore.finish(keys(), &world.scan(), &world.restored(), &Settled::none()).unwrap());
        for dir in [&made, &found] {
            let mut book = good(dir);
            assert_eq!(book.unseen_end(), unseen);
            book.reserve(keys()).unwrap();
            assert_eq!(good(dir).unseen_end(), unseen, "another write keeps it");
            book.saw_search_end(keys()).unwrap();
            assert!(!book.unseen_end() && !good(dir).unseen_end());
        }
    }
}

#[test]
fn the_highest_block_and_the_spent_coins_are_read_strictly() {
    use serde_json::{json, Value};
    let read = |field: &str, value: Option<Value>| {
        let dir = Dir::new();
        drop(new_book(&dir));
        let mut book: Value = serde_json::from_str(&body(&dir)).unwrap();
        assert!(book["highest"].is_null() && book["final_spends"] == json!([]));
        match value {
            Some(value) => book[field] = value,
            None => drop(book.as_object_mut().unwrap().remove(field)),
        }
        std::fs::write(dir.at(BOOK), frame(keys().book_key(), 1, &book.to_string())).unwrap();
        matches!(open(&dir), Opened::Good(_))
    };
    let (id, coin) = ("07".repeat(32), "08".repeat(36));
    let spends = json!({"txid": id, "coins": [coin]});
    assert!(read("highest", Some(json!({"height": 5, "txid": id}))) && read("final_spends", Some(json!([spends]))));
    for bad in [json!(5), json!({"height": 5}), json!({"height": -1, "txid": id}), json!({"height": 5, "txid": "07"}), json!({"height": 5, "txid": id, "more": 1})] {
        assert!(!read("highest", Some(bad.clone())), "{bad}");
    }
    for bad in [json!([spends, spends]), json!([{"txid": id, "coins": [id]}]), json!([{"txid": id}]), Value::Null] {
        assert!(!read("final_spends", Some(bad.clone())), "{bad}");
    }
    assert!(!read("highest", None) && !read("final_spends", None), "it lacks the field");
    assert!(read("claims", Some(json!([{"height": 5, "txid": id}]))) && !read("claims", Some(json!([{"height": 5}]))));
    assert!(read("unseen_end", Some(json!(true))) && !read("unseen_end", None) && !read("unseen_end", Some(json!(1))));
}

/// Nobody knows who named the block of a file that does not say so.
#[test]
fn a_block_of_a_file_from_before_is_only_a_claim() {
    use serde_json::{json, Value};
    let dir = Dir::new();
    drop(new_book(&dir));
    let mut book: Value = serde_json::from_str(&body(&dir)).unwrap();
    assert!(book.as_object_mut().unwrap().remove("claims").is_some());
    book["highest"] = json!({"height": 5, "txid": "07".repeat(32)});
    std::fs::write(dir.at(BOOK), frame(keys().book_key(), 1, &book.to_string())).unwrap();
    assert_eq!(*good(&dir).highest_blocks(), SeenBlocks { chosen: None, claims: vec![SeenBlock { height: 5, of: [7; 32] }] });
}

#[test]
fn a_shown_address_is_read_strictly() {
    let read = |top_up: Option<serde_json::Value>| {
        let dir = Dir::new();
        new_book(&dir).top_up(keys()).unwrap();
        let mut book: serde_json::Value = serde_json::from_str(&body(&dir)).unwrap();
        assert_eq!(book["top_up"], serde_json::json!({"index": 1, "before": null}));
        match top_up {
            Some(top_up) => book["top_up"] = top_up,
            None => drop(book.as_object_mut().unwrap().remove("top_up")),
        }
        std::fs::write(dir.at(BOOK), frame(keys().book_key(), 1, &book.to_string())).unwrap();
        matches!(open(&dir), Opened::Good(_))
    };
    assert!(read(Some(serde_json::Value::Null)) && read(Some(serde_json::json!({"index": 5, "before": 3}))));
    assert!(!read(None), "it lacks the field");
    for bad in [
        serde_json::json!({"index": 2, "before": null}), serde_json::json!({"index": 3, "before": 2}),
        serde_json::json!({"index": 3}), serde_json::json!({"index": u32::MAX, "before": null}),
        serde_json::json!({"index": 3, "before": null, "more": 1}),
    ] {
        assert!(!read(Some(bad.clone())), "{bad}");
    }
}

//! What the views of the new notebooks may hold and say, over all of their fixtures.

use graffito_shell::*;

fn all() -> Vec<(&'static str, Views)> {
    let out: Vec<_> = fixture_names().iter().filter(|n| n.starts_with("nbk-")).map(|n| (*n, fixture(n).unwrap())).collect();
    assert_eq!(out.len(), 41);
    out
}

fn has_word(text: &str, word: &str) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|w| w == word)
}

/// Every string of the three views, by what may be in it. Not from `Debug`, which withholds some.
/// No struct is taken apart with `..`: a new field has to be put on one side.
#[derive(Default)]
struct Strings {
    /// Fields for the id of a transaction or a card: exactly 64 hex digits.
    ids: Vec<String>,
    /// Fields that may have an address.
    addresses: Vec<String>,
    rest: Vec<String>,
}

impl Strings {
    fn of(v: &Views) -> Self {
        let mut s = Strings::default();
        let NbkListView { offered: _, status: _, notice, rows, archived, empty_text, new_notebook: _, new_text } = &v.nbk_list;
        s.notice(notice);
        s.rest([empty_text, new_text]);
        for row in rows.iter().chain(archived) {
            let NbkRow { number: _, name, sats: _, notes: _, line, newest: _, snippet, unread: _, status: _, status_line } = row;
            s.rest([name, line, snippet, status_line]);
        }
        let NbkView {
            number: _, name, status: _, notice, sats: _, bitcoin_line, can_add_bitcoin: _, notes, empty, shows_private_text: _,
            unfinished: _, waits_for, waiting, lost, gone_cards, gone_cards_text, missing,
        } = &v.nbk;
        s.rest([name, bitcoin_line, gone_cards_text]);
        s.notice(notice);
        s.notice(empty);
        notes.iter().for_each(|n| s.note(n));
        for NbkWaitsFor { why: _, stops: _, notice } in waits_for {
            s.notice(notice);
        }
        for NbkWaiting { id, what: _, what_line, paid, sent: _, text, give_up: _ } in waiting {
            s.ids.push(id.clone());
            s.rest([what_line, text]);
            s.paid(paid);
        }
        for NbkLost { id, what: _, what_line, paid, why: _, text } in lost {
            s.ids.push(id.clone());
            s.rest([what_line, text]);
            s.paid(paid);
        }
        let NbkMissing { steps, cards, text } = missing;
        s.ids.extend(steps.iter().cloned());
        s.rest([text]);
        for NbkCard { key, number: _, name } in gone_cards.iter().chain(cards) {
            s.ids.push(key.clone());
            s.rest([name]);
        }
        let NbkAddBitcoinView {
            number: _, name, state: _, intro, address, address_qr: _, address_note, notice, old_address_button, copy_button, incoming,
        } = &v.nbk_add_bitcoin;
        s.addresses.push(address.clone());
        s.rest([name, intro, address_note, old_address_button, copy_button]);
        s.notice(notice);
        for NbkIncoming { id, sats: _, line } in incoming {
            s.ids.push(id.clone());
            s.rest([line]);
        }
        s
    }

    fn rest<const N: usize>(&mut self, all: [&String; N]) {
        self.rest.extend(all.into_iter().cloned());
    }

    fn notice(&mut self, NbkNotice { title, text, button, way_out: _ }: &NbkNotice) {
        self.rest([title, text, button]);
    }

    fn person(&mut self, NbkPerson { contact: _, name }: &NbkPerson) {
        self.rest([name]);
    }

    fn paid(&mut self, all: &[NbkPaid]) {
        for NbkPaid { person, address, sats: _, line } in all {
            person.iter().for_each(|p| self.person(p));
            self.addresses.extend([address.clone(), line.clone()]);
        }
    }

    fn note(&mut self, n: &NbkNote) {
        let NbkNote {
            id, from, not_sure: _, by_you, proven: _, from_line, from_detail, kind: _, kind_line, closed: _, text, place: _,
            place_line, block_time: _, unread: _,
        } = n;
        self.ids.push(id.clone());
        self.rest([from_line, from_detail, kind_line, text, place_line]);
        match from {
            NbkFrom::Unknown | NbkFrom::Myself | NbkFrom::NotOpen { notebook_of: None } => {}
            NbkFrom::Contact { person, proof: _ }
            | NbkFrom::NotebookOf { person }
            | NbkFrom::SaysItIsFrom { person }
            | NbkFrom::NotOpen { notebook_of: Some(person) } => self.person(person),
        }
        match by_you {
            NbkByYou::Nothing | NbkByYou::Verified => {}
            NbkByYou::Picked { person } => self.person(person),
        }
    }

    /// What must not be in a view, or where it must not be.
    fn wrong(&self) -> Option<String> {
        if let Some(id) = self.ids.iter().find(|id| id.len() != 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
            return Some(format!("not an id: {} characters", id.len()));
        }
        if self.rest.iter().any(|t| ["bcrt1", "bc1", "tb1"].iter().any(|a| t.contains(a))) {
            return Some("an address in a field that is not for one".into());
        }
        for text in self.addresses.iter().chain(&self.rest) {
            for bad in ["xprv", "xpub", "tprv", "tpub", "vprv", "vpub", "zprv", "zpub", "pkh(", "wsh(", "tr(", "84'", "84h"] {
                if text.contains(bad) {
                    return Some(bad.into());
                }
            }
            let hex = text.split(|c: char| !c.is_ascii_hexdigit()).map(str::len).max().unwrap_or(0);
            if hex > 20 {
                return Some(format!("{hex} hex digits"));
            }
            // A private key for import: 51 or 52 characters.
            let mut words = text.split(|c: char| !c.is_ascii_alphanumeric());
            if words.any(|w| matches!(w.len(), 51 | 52) && w.starts_with(['5', 'K', 'L', '9', 'c'])) {
                return Some("a private key for import".into());
            }
        }
        None
    }
}

/// Never a key, a descriptor or the bytes of a transaction, an id only in its own fields, and an
/// address only on "Add bitcoin" and where the owner paid it.
#[test]
fn no_view_holds_a_key_a_descriptor_or_a_transaction() {
    let mut ids = 0;
    for (name, v) in all() {
        let strings = Strings::of(&v);
        assert_eq!(strings.wrong(), None, "{name}");
        ids += strings.ids.len();
    }
    assert!(ids > 50, "{ids}");
}

/// The check above finds a private key wherever it stands, also one that is as long as an id.
#[test]
fn a_key_in_a_view_is_found() {
    let views = |name: &str| fixture(name).unwrap();
    let key = "1f".repeat(32);
    type Put = fn(&mut Views) -> &mut String;
    let fields: [(&str, Put); 13] = [
        ("nbk-list", |v| &mut v.nbk_list.rows[0].name),
        ("nbk-list", |v| &mut v.nbk_list.rows[0].snippet),
        ("nbk-list", |v| &mut v.nbk_list.new_text),
        ("nbk-notebook", |v| &mut v.nbk.name),
        ("nbk-notebook", |v| &mut v.nbk.notes[0].text),
        ("nbk-notebook", |v| &mut v.nbk.notes[0].from_line),
        ("nbk-notebook", |v| &mut v.nbk.notes[0].from_detail),
        ("nbk-notebook", |v| &mut v.nbk.notice.text),
        ("nbk-notebook-waiting", |v| &mut v.nbk.waiting[0].text),
        ("nbk-notebook-waiting", |v| &mut v.nbk.waiting[0].paid[0].line),
        ("nbk-notebook-lost", |v| &mut v.nbk.lost[0].paid[0].address),
        ("nbk-notebook-missing", |v| &mut v.nbk.missing.cards[0].name),
        ("nbk-add-bitcoin", |v| &mut v.nbk_add_bitcoin.address),
    ];
    for (i, (name, put)) in fields.into_iter().enumerate() {
        for bad in [key.clone(), key.to_uppercase(), format!("See {key}."), key[..32].into(), format!("K{}", "w".repeat(51))] {
            let mut v = views(name);
            *put(&mut v) = bad.clone();
            assert!(Strings::of(&v).wrong().is_some(), "{name}, field {i}: {} characters", bad.len());
        }
    }
    // In the field of an id only what looks like one: one digit more or less, or capitals, is wrong.
    for (id, fits) in [(key.clone(), true), (key[1..].into(), false), (format!("{key}0"), false), (key.to_uppercase(), false)] {
        let mut v = views("nbk-notebook");
        v.nbk.notes[0].id = id;
        assert_eq!(Strings::of(&v).wrong().is_none(), fits);
    }
}

/// A log or a panic message with a view in it has no note and no name of a person.
#[test]
fn debug_withholds_the_text_the_names_and_who_was_paid() {
    let person = || NbkPerson { contact: 1, name: "Xerxes-Quill".into() };
    let contact = || NbkFrom::Contact { person: person(), proof: NbkProof::SenderProof };
    let mut notes = Vec::new();
    for from in [
        contact(), NbkFrom::NotebookOf { person: person() }, NbkFrom::SaysItIsFrom { person: person() },
        NbkFrom::NotOpen { notebook_of: Some(person()) },
        NbkFrom::Contact { person: person(), proof: NbkProof::ChainNamesAnotherCard },
    ] {
        for by_you in [NbkByYou::Nothing, NbkByYou::Verified, NbkByYou::Picked { person: person() }] {
            let mut n = NbkNote::sent_by(from.clone(), None, by_you);
            assert!(n.from_line.contains("Xerxes-Quill"));
            n.text = "Marmalade under the stairs".into();
            notes.push(n);
        }
    }
    let mut v = fixture("nbk-notebook-waiting").unwrap();
    v.nbk.set_notes(notes);
    let to = "bcrt1qmarmalade";
    v.nbk.waiting[0].paid = vec![NbkPaid { person: Some(person()), address: to.into(), sats: 5, line: format!("Xerxes-Quill {to}") }];
    for printed in [format!("{v:?}"), format!("{v:#?}")] {
        for (what, secret) in [("name", "Xerxes"), ("text", "armalade"), ("text", "stairs")] {
            assert!(!printed.contains(secret), "Debug shows a {what}");
        }
        assert!(printed.contains("proven") && printed.contains("text_len"));
    }
}

/// `proven` and `shows_private_text` are what the types say, in every fixture.
#[test]
fn the_two_facts_about_notes_are_never_out_of_step() {
    let (mut proven, mut private) = ([0, 0], [0, 0]);
    for (name, v) in all() {
        for n in &v.nbk.notes {
            let same = NbkNote::sent_by(n.from.clone(), n.not_sure, n.by_you.clone());
            assert_eq!((n.proven, &n.from_line, &n.from_detail), (same.proven, &same.from_line, &same.from_detail), "{name}");
            assert_eq!(n.proven, n.from_line.starts_with("From"), "{name}: {}", n.from_line);
            proven[n.proven as usize] += 1;
        }
        let open = v.nbk.notes.iter().any(|n| matches!(n.kind, NbkKind::Private { .. }) && n.closed.is_none());
        assert_eq!(v.nbk.shows_private_text, open, "{name}");
        private[open as usize] += 1;
    }
    assert!(proven.iter().chain(&private).all(|n| *n > 0), "{proven:?} {private:?}");
    let shows = |name| fixture(name).unwrap().nbk.shows_private_text;
    assert!(shows("nbk-notebook") && !shows("nbk-notebook-locked") && !shows("nbk-notebook-closed-notes"));

    let public = NbkNote { text: "Hello".into(), ..Default::default() };
    let mut b = NbkView::default();
    b.set_notes(vec![public.clone(), NbkNote { kind: NbkKind::Private { password: true }, ..public.clone() }]);
    assert!(b.shows_private_text);
    b.set_notes(vec![public]);
    assert!(!b.shows_private_text);
}

/// The words of the design, in what the fixtures show and in the source of all texts.
#[test]
fn the_texts_keep_to_the_words() {
    let source = include_str!("../src/copy/notebooks.rs");
    let shown: Vec<_> = all().into_iter().map(|(name, v)| (name, Strings::of(&v))).collect();
    for word in ["money", "balance", "wallet", "taproot", "prefix"] {
        assert!(!has_word(source, word), "copy/notebooks.rs: {word}");
        for (name, Strings { ids: _, addresses, rest }) in &shown {
            assert!(!addresses.iter().chain(rest).any(|t| has_word(t, word)), "{name}: {word}");
        }
    }
}

/// Not known is not nothing: no "0 sats" for a notebook that was never searched.
#[test]
fn what_is_not_known_is_never_a_zero() {
    let mut seen = 0;
    for (name, v) in all() {
        for r in v.nbk_list.rows.iter().filter(|r| r.sats.is_none()) {
            assert_eq!(r.line, "Not known yet", "{name}");
            seen += 1;
        }
        if v.ui.screen == Route::NbkNotebook && v.nbk.sats.is_none() {
            assert_eq!(v.nbk.bitcoin_line, "Not known yet", "{name}");
            assert_eq!(v.nbk.empty, NbkNotice::default(), "{name}: says that there are no notes");
            seen += 1;
        }
    }
    assert!(seen > 10, "{seen}");
}

/// The list does not show a private note, and a refused button says why.
#[test]
fn rows_and_reasons_are_filled() {
    for (name, v) in all() {
        for r in &v.nbk_list.rows {
            if r.newest == NbkNewest::Private {
                assert_eq!(r.snippet, "Private note", "{name}");
            }
        }
        let refused = matches!(v.nbk_list.new_notebook, NbkNew::Refused { .. });
        assert_eq!(refused, !v.nbk_list.new_text.is_empty(), "{name}");
        for notice in [&v.nbk_list.notice, &v.nbk.notice, &v.nbk.empty, &v.nbk_add_bitcoin.notice] {
            assert_eq!(notice.button.is_empty(), notice.way_out == NbkWayOut::Nothing, "{name}: {notice:?}");
        }
        if v.nbk_list.notice.way_out == NbkWayOut::TryAgain {
            assert_eq!(v.nbk_list.notice.button, "Try again", "{name}: the list has no search of one notebook");
        }
        for n in v.nbk.notes.iter() {
            assert!(!n.text.is_empty() && !n.from_line.is_empty() && !n.place_line.is_empty(), "{name}: {n:?}");
            assert!(n.block_time.is_none() || n.place != NbkPlace::Waiting, "{name}: a time without a block");
        }
        for w in &v.nbk.waits_for {
            assert!(!w.notice.title.is_empty() && !w.notice.text.is_empty(), "{name}: {w:?}");
            assert_eq!(w.notice.button.is_empty(), w.notice.way_out == NbkWayOut::Nothing, "{name}: {w:?}");
        }
        let a = &v.nbk_add_bitcoin;
        assert_eq!(a.address.is_empty(), a.address_qr.is_empty(), "{name}");
        if !a.address.is_empty() {
            assert_eq!(a.address_qr, qr_matrix(&a.address.to_uppercase()), "{name}");
        }
    }
}

/// No fixture from before shows anything of them.
#[test]
fn older_fixtures_are_as_before() {
    for name in fixture_names().iter().filter(|n| !n.starts_with("nbk-")) {
        let v = fixture(name).unwrap();
        let d = Views::default();
        assert!((v.nbk_list, v.nbk, v.nbk_add_bitcoin) == (d.nbk_list, d.nbk, d.nbk_add_bitcoin), "{name}");
    }
}

//! Snapshot contract for the named fixtures. Each fixture state is stored as
//! its `{:#?}` dump in `tests/snapshots/fixture/<name>.snap`; any difference
//! fails the test. Secrets print redacted in `Debug`, QR matrices as a size
//! plus a hash. Regenerate after an intended change with
//! `UPDATE_SNAPSHOTS=1 cargo test -p graffito-shell --test fixture_snapshots`.

use graffito_shell::fixture::{route_name, MODALS, SCREENS, VARIANTS};
use graffito_shell::{fixture, fixture_names, open_modals, Modal, Route};
use std::collections::HashSet;
use std::path::PathBuf;

fn snap_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/fixture")
}

fn render(name: &str) -> String {
    let v = fixture(name).unwrap_or_else(|| panic!("fixture {name} must load"));
    let mut out = format!("{v:#?}\n");
    // `Debug` withholds these. Here they are invented, and a change of a text has to show.
    for n in &v.nbk.notes {
        out += &format!("note: {:?} / {:?} / {:?}\n", n.from_line, n.from_detail, n.text);
        if !n.row_detail.is_empty() {
            out += &format!("row: {:?}\n", n.row_detail);
        }
    }
    for p in v.nbk.waiting.iter().flat_map(|w| &w.paid).chain(v.nbk.lost.iter().flat_map(|l| &l.paid)).chain(v.nbk.missing.step_lines.iter().flat_map(|s| &s.paid)) {
        out += &format!("paid: {:?} / {:?}\n", p.line, p.address);
    }
    for s in &v.nbk.missing.step_lines {
        out += &format!("missing: {:?}\n", s.line);
    }
    let (w, r, f) = (&v.nbk_write, &v.nbk_review, &v.nbk_faster);
    for r in &w.recipients {
        out += &format!("recipient: {:?}\n", r.line);
    }
    for o in &r.outputs {
        out += &format!("output: {:?} / {:?}\n", o.line, o.address);
    }
    for c in [&w.costs, &r.costs, &f.costs] {
        c.lines.iter().for_each(|l| out += &format!("cost: {:?}\n", l.label));
    }
    for said in w.warnings.iter().chain(&r.warnings).chain(&f.warnings) {
        out += &format!("warning: {:?}\n", said.text);
    }
    for text in [
        &w.readers_line, &w.readers_detail, &w.cost_detail, &w.refused_notice.text, &w.question.text, &r.what_line,
        &r.first_note.text, &r.refused_notice.text, &r.question.text, &f.refused_notice.text,
        &w.refused_short, &w.private_off, &r.refused_short, &v.nbk_sent.what_line,
    ] {
        if !text.is_empty() {
            out += &format!("says: {text:?}\n");
        }
    }
    out += &cards(&v);
    out
}

/// As above, for the pages of cards, contacts, one note and closing.
fn cards(v: &graffito_shell::Views) -> String {
    let (own, rec, set, add) = (&v.nbk_own_card, &v.nbk_record_card, &v.nbk_card_settings, &v.nbk_add_contact);
    let (c, cmp, n, close) = (&v.nbk_contact, &v.nbk_compare, &v.nbk_note_page, &v.nbk_close);
    let (step, got) = (&v.nbk_step_review.review, &v.nbk_received_sats);
    let mut out = String::new();
    for words in [&own.words, &add.words, &cmp.words].iter().filter(|w| !w.words.is_empty()) {
        out += &format!("words: {} / {:?}\n", words.words.join(" "), words.not_a_phrase);
    }
    let lines = own.restored.iter().map(|r| &r.line).chain(own.not_made_here.iter().map(|r| &r.line)).chain(step.outputs.iter().map(|o| &o.line));
    let texts = [
        &own.card_name, &own.notice.text, &own.question.text, &rec.permanent, &rec.refused_notice.text, &rec.question.text,
        &set.record_first_notice.text, &set.refused_notice.text, &set.question.text, &v.nbk_contacts.empty.text, &add.text,
        &add.card_name, &add.why_text, &add.same_name_text, &add.contact_name_note, &add.words_text, &add.words_detail,
        &add.without_text, &add.notice.text, &c.compared_text, &c.proposed_name, &c.proposed_name_text, &c.write_button,
        &c.stopped_notice.text, &c.notice.text, &c.question.text, &cmp.text, &cmp.if_different, &cmp.notice.text, &n.sender_title,
        &n.sender_text, &n.note.from_line, &n.note.text, &n.about.write_button, &n.password_text, &n.password_error, &close.refused_notice.text, &step.what_line,
        &step.refused_notice.text, &got.refused_notice.text,
    ];
    for text in lines.chain(texts).filter(|t| !t.is_empty()) {
        out += &format!("says: {text:?}\n");
    }
    out
}

#[test]
fn snapshots_match() {
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let dir = snap_dir();
    let mut bad = Vec::new();
    for name in fixture_names() {
        let path = dir.join(format!("{name}.snap"));
        let got = render(name);
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            if std::fs::read_to_string(&path).ok().as_deref() != Some(got.as_str()) {
                std::fs::write(&path, &got).unwrap();
            }
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(want) if want == got => {}
            Ok(want) => {
                let line = want.lines().zip(got.lines()).position(|(a, b)| a != b).map(|i| i + 1).unwrap_or_else(|| want.lines().count().min(got.lines().count()) + 1);
                bad.push(format!("{name}: differs from tests/snapshots/fixture/{name}.snap (first difference at line {line})"));
            }
            Err(_) => bad.push(format!("{name}: missing snapshot tests/snapshots/fixture/{name}.snap")),
        }
    }
    if update {
        // Drop snapshots of fixtures that no longer exist.
        let names: HashSet<String> = fixture_names().iter().map(|n| format!("{n}.snap")).collect();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            if !names.contains(e.file_name().to_string_lossy().as_ref()) {
                std::fs::remove_file(e.path()).unwrap();
            }
        }
        return;
    }
    assert!(bad.is_empty(), "fixture snapshots out of date (UPDATE_SNAPSHOTS=1 regenerates):\n{}", bad.join("\n"));
}

#[test]
fn no_stray_snapshot_files() {
    let names: HashSet<String> = fixture_names().iter().map(|n| format!("{n}.snap")).collect();
    for e in std::fs::read_dir(snap_dir()).expect("snapshot dir").flatten() {
        let f = e.file_name().to_string_lossy().to_string();
        assert!(names.contains(&f), "stray snapshot file {f}");
    }
}

#[test]
fn names_are_unique_and_all_load() {
    let names = fixture_names();
    let set: HashSet<&&str> = names.iter().collect();
    assert_eq!(set.len(), names.len(), "duplicate fixture name");
    // NAMES is the authoritative list; it must be exactly screens + modals + variants.
    let expected: HashSet<&str> = SCREENS.iter().map(|(_, n)| *n).chain(MODALS.iter().copied()).chain(VARIANTS.iter().copied()).collect();
    let actual: HashSet<&str> = names.iter().copied().collect();
    assert_eq!(actual, expected, "fixture_names() must be exactly SCREENS + MODALS + VARIANTS");
    assert_eq!(names.len(), SCREENS.len() + MODALS.len() + VARIANTS.len());
    for n in names {
        assert!(fixture(n).is_some(), "{n} must load");
    }
    assert!(fixture("no-such-fixture").is_none());
}

#[test]
fn every_route_has_a_fixture_named_after_it() {
    // Exhaustive match: adding a Route variant breaks this until it is listed.
    fn all(r: Route) -> Route {
        match r {
            Route::Onboarding | Route::ImportKey | Route::BackupWords | Route::Quiz | Route::Home | Route::Note
            | Route::Compose | Route::Contacts | Route::Settings | Route::AccountPicker | Route::Coins
            | Route::Activity | Route::FundingWallet | Route::ExportPsbt | Route::ImportSignedPsbt
            | Route::FundingWallets | Route::Sweep | Route::Notebooks | Route::PublicKeys | Route::PrivateKeys
            | Route::PayFrom | Route::Change | Route::Terms | Route::Info | Route::Confirm
            | Route::EntropySource | Route::Dice | Route::QuantumKeys
            | Route::NbkList | Route::NbkNotebook | Route::NbkAddBitcoin
            | Route::NbkWrite | Route::NbkReview | Route::NbkSent | Route::NbkFaster
            | Route::NbkOwnCard | Route::NbkRecordCard | Route::NbkCardSettings | Route::NbkContacts | Route::NbkAddContact
            | Route::NbkContact | Route::NbkCompare | Route::NbkNotePage | Route::NbkClose | Route::NbkStepReview
            | Route::NbkBitcoin | Route::NbkReceivedSats => r,
        }
    }
    assert_eq!(SCREENS.len(), 47);
    let mut seen = HashSet::new();
    for (r, name) in SCREENS {
        assert!(seen.insert(all(r)), "route listed twice: {name}");
        assert_eq!(route_name(r), name);
        let v = fixture(name).unwrap();
        assert_eq!(v.ui.screen, r, "fixture {name} must show its own route");
        assert!(open_modals(&v).is_empty(), "screen fixture {name} must have no modal open");
    }
}

#[test]
fn every_modal_has_a_fixture_that_opens_exactly_it() {
    for name in MODALS.iter().copied() {
        let v = fixture(name).unwrap_or_else(|| panic!("{name} missing"));
        assert_eq!(open_modals(&v), vec![Modal::from_fixture_name(name).expect("name derivable from the enum")], "{name} must open exactly its own modal");
    }
}

/// The modals ui/app.slint can draw (its `if …: XxxModal { }` lines) all have
/// a fixture, so a new modal in the UI fails here until it gets one.
#[test]
fn every_modal_in_the_ui_has_a_fixture() {
    let src = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ui/app.slint")).expect("ui/app.slint");
    let mut found = 0;
    for line in src.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_suffix(": Modal { }").or_else(|| l.split(": ").nth(1).and_then(|r| r.strip_suffix(" { }")).filter(|r| r.ends_with("Modal"))) else {
            continue;
        };
        let comp = rest.rsplit(' ').next().unwrap().trim_end_matches(':');
        let comp = comp.strip_suffix("Modal").unwrap_or(comp);
        if comp.is_empty() {
            continue;
        }
        let mut kebab = String::from("modal");
        for c in comp.chars() {
            if c.is_ascii_uppercase() {
                kebab.push('-');
                kebab.push(c.to_ascii_lowercase());
            } else {
                kebab.push(c);
            }
        }
        assert!(MODALS.contains(&kebab.as_str()), "ui/app.slint draws {comp}Modal but there is no fixture {kebab}");
        assert!(Modal::from_fixture_name(&kebab).is_some(), "ui/app.slint draws {comp}Modal but graffito_shell::Modal has no variant for {kebab}");
        found += 1;
    }
    assert!(found >= 15, "expected to find the modals in ui/app.slint, found {found}");
}

#[test]
fn fixtures_are_deterministic() {
    for n in fixture_names() {
        assert_eq!(render(n), render(n));
    }
}

/// No complete mainnet address (`bc1…`, 42 or more characters) in any fixture.
#[test]
fn fixtures_hold_no_full_mainnet_address() {
    for n in fixture_names() {
        let dump = render(n); // with what `Debug` withholds
        for (i, _) in dump.match_indices("bc1") {
            let run = dump[i..].chars().take_while(|c| c.is_ascii_alphanumeric()).count();
            assert!(run < 42, "{n}: full mainnet-shaped address");
        }
    }
}

/// The enum and the fixture-name list agree, and every variant is distinct.
#[test]
fn modal_enum_matches_the_fixture_names() {
    let from_enum: Vec<&str> = Modal::ALL.iter().map(|m| m.fixture_name()).collect();
    assert_eq!(from_enum, MODALS.to_vec());
    let set: HashSet<_> = Modal::ALL.iter().collect();
    assert_eq!(set.len(), Modal::ALL.len());
}

/// `terms-accept` is the first-run gate; `terms` stays the read-only re-view.
#[test]
fn terms_accept_is_the_first_run_state_of_the_terms_route() {
    assert_eq!(VARIANTS[0], "terms-accept");
    let accept = fixture("terms-accept").unwrap();
    let review = fixture("terms").unwrap();
    assert_eq!(accept.ui.screen, Route::Terms);
    assert!(accept.ui.terms_accept_mode);
    assert!(!review.ui.terms_accept_mode);
    assert!(open_modals(&accept).is_empty());
}

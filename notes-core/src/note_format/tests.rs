//! The vectors of `docs/note-format-vectors.json`, read from the file, and
//! edge cases made by hand. Inside the crate because the split vectors use
//! limits smaller than the 80 bytes that the public function is fixed to.

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::card::UncheckedCard;
use super::output::{data_script, public_note, read_output, record_note, DataOutput};
use super::read::{read_note, CannotRead, Note, MAX_RECIPIENTS};
use super::record::{Kind, Trailer, END_RECORD, PAYMENT_RECORD};
use super::text::{clean_text, read_text, split_at_most, split_text};
use super::{WriteError, MAX_OUTPUT_BYTES, MAX_PAYLOAD_BYTES, MAX_SCRIPT_BYTES};
use crate::decode::decode_transaction;

// --- helpers ---

pub(super) fn vectors() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../docs/note-format-vectors.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The rows of a group. A group that is missing or empty fails the test.
pub(super) fn rows<'a>(all: &'a Value, group: &str) -> &'a [Value] {
    let rows = all[group]
        .as_array()
        .unwrap_or_else(|| panic!("no group {group}"));
    assert!(!rows.is_empty(), "group {group} has no cases");
    rows
}

pub(super) fn text_of<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field]
        .as_str()
        .unwrap_or_else(|| panic!("no text {field} in {row}"))
}

pub(super) fn bytes_of(row: &Value, field: &str) -> Vec<u8> {
    hex::decode(text_of(row, field)).unwrap()
}

pub(super) fn number_of(row: &Value, field: &str) -> usize {
    row[field]
        .as_u64()
        .unwrap_or_else(|| panic!("no number {field} in {row}"))
        .try_into()
        .unwrap()
}

/// The word the vectors use for a result.
pub(super) fn verdict(note: &Note) -> &'static str {
    match note {
        Note::NotANote => "not-a-note",
        Note::CannotRead(_) => "cannot-read",
        Note::Public { .. } => "public-note",
        Note::CardHash(_) => "card-hash",
        Note::UncheckedCard(_) => "card",
        Note::SelfNote { .. } => "private-self-note",
        Note::ContactNote { .. } | Note::PairNote { .. } => "private-note",
        Note::End => "end",
        Note::Payment => "payment-that-keeps-the-chain",
    }
}

/// Reads scripts that are all well-formed data outputs.
fn read_scripts(scripts: &[Vec<u8>], recipients: &[&[u8]]) -> Note {
    let payloads: Vec<&[u8]> = scripts
        .iter()
        .map(|s| match read_output(s) {
            DataOutput::Payload(p) => p,
            other => panic!("{other:?}"),
        })
        .collect();
    read_note(&payloads, recipients)
}

fn public(text: &str) -> Note {
    Note::Public {
        text: text.into(),
        trailer: None,
    }
}

fn cannot(why: CannotRead) -> Note {
    Note::CannotRead(why)
}

/// `n` different recipient scripts.
fn people(n: usize) -> Vec<Vec<u8>> {
    (0..n)
        .map(|i| [&[0, 20][..], &[u8::try_from(i).unwrap(); 20]].concat())
        .collect()
}

fn slices(v: &[Vec<u8>]) -> Vec<&[u8]> {
    v.iter().map(Vec::as_slice).collect()
}

// --- vectors ---

#[test]
#[should_panic(expected = "no group text_accepted")]
fn a_missing_group_fails() {
    rows(&serde_json::json!({}), "text_accepted");
}

#[test]
#[should_panic(expected = "group text_accepted has no cases")]
fn an_empty_group_fails() {
    rows(&serde_json::json!({ "text_accepted": [] }), "text_accepted");
}

#[test]
fn vectors_of_accepted_and_refused_text() {
    let all = vectors();
    for row in rows(&all, "text_accepted") {
        let bytes = bytes_of(row, "utf8");
        let text = read_text(&bytes).unwrap_or_else(|| panic!("{row}"));
        assert_eq!(text.as_bytes(), bytes);
        assert_eq!(
            clean_text(text).as_deref(),
            Ok(text),
            "a writer changes nothing: {row}"
        );
        assert_eq!(read_note(&[&bytes], &[]), public(text));
        assert_eq!(row["ok"], true);
    }
    for row in rows(&all, "text_refused") {
        let bytes = bytes_of(row, "bytes");
        assert_eq!(read_text(&bytes), None, "{row}");
        assert_eq!(row["ok"], false);
        let note = read_note(&[&bytes], &[]);
        assert!(!matches!(note, Note::Public { .. }), "{row}");
        if bytes.first() != Some(&0xff) {
            assert_eq!(note, Note::NotANote, "{row}");
        }
    }
}

#[test]
fn vectors_of_split_text() {
    let all = vectors();
    for row in rows(&all, "split_text") {
        let (text, limit) = (text_of(row, "text"), number_of(row, "max_output_bytes"));
        let want: Vec<&str> = row["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o.as_str().unwrap())
            .collect();
        let pieces = split_at_most(text, limit);
        let got: Vec<String> = pieces.iter().map(hex::encode).collect();
        assert_eq!(got, want, "{}", row["what"]);
        assert_eq!(pieces.concat(), text);
        if limit == MAX_OUTPUT_BYTES {
            assert_eq!(split_text(text), pieces);
        }
    }
}

#[test]
fn vectors_of_data_output_scripts() {
    let all = vectors();
    for row in rows(&all, "op_return_scripts") {
        let payload = vec![b'x'; number_of(row, "payload_bytes")];
        let script = [bytes_of(row, "script_prefix"), payload.clone()].concat();
        assert_eq!(read_output(&script), DataOutput::Payload(&payload), "{row}");
        let written = data_script(&payload);
        if payload.len() <= MAX_OUTPUT_BYTES {
            assert_eq!(written, Ok(script), "{row}");
        } else {
            assert_eq!(written, Err(WriteError::PayloadTooLarge), "{row}");
        }
    }
}

/// What the outputs of a transaction are, as far as the payloads decide. `None`:
/// there is no data output. The shape (4.4) is not checked.
fn read_outputs(scripts: &[Vec<u8>]) -> Option<Note> {
    let outputs: Vec<DataOutput> = scripts.iter().map(|s| read_output(s)).collect();
    let first = outputs.iter().position(|o| *o != DataOutput::Other)?;
    let mut payloads = Vec::new();
    for output in &outputs {
        match output {
            DataOutput::Payload(p) => payloads.push(*p),
            DataOutput::Malformed => return Some(Note::NotANote),
            DataOutput::Other => {}
        }
    }
    // The change is the last output before the data; an end has none (4.4).
    let ends = payloads[0].starts_with(&END_RECORD);
    let recipients = slices(&scripts[..if ends { first } else { first.saturating_sub(1) }]);
    Some(read_note(&payloads, &recipients))
}

/// Rows of `shapes` that only the checks of 4.4 refuse. They are not made
/// here; the payloads alone look like a note.
const REFUSED_BY_THE_SHAPE: [&str; 11] = [
    "output after the data, one input",
    "two outputs after the data",
    "no change",
    "change is not P2WPKH",
    "change is P2WSH",
    "change is another witness version with 20 bytes",
    "change script with an extra byte",
    "data outputs not together",
    "data output with money",
    "end without a payout",
    "end with an output after it",
];

#[test]
fn vectors_of_shapes_as_far_as_the_payloads_decide() {
    let all = vectors();
    let mut by_shape = Vec::new();
    for row in rows(&all, "shapes") {
        let (what, want) = (text_of(row, "what"), text_of(row, "verdict"));
        let scripts: Vec<Vec<u8>> = rows(row, "outputs")
            .iter()
            .map(|o| bytes_of(o, "script"))
            .collect();
        let Some(note) = read_outputs(&scripts) else {
            assert_eq!(want, "payment", "{what}");
            continue;
        };
        if REFUSED_BY_THE_SHAPE.contains(&what) {
            assert_eq!(want, "not-a-note", "{what}");
            by_shape.push(what);
        } else {
            assert_eq!(verdict(&note), want, "{what}");
        }
        // What we would write for the same content is the same bytes.
        let data: Vec<Vec<u8>> = scripts
            .into_iter()
            .filter(|s| read_output(s) != DataOutput::Other)
            .collect();
        match &note {
            Note::Public { text, trailer }
                if text.len() <= MAX_OUTPUT_BYTES
                    && data.len() == 1 + usize::from(trailer.is_some()) =>
            {
                assert_eq!(public_note(text, *trailer), Ok(data), "{what}");
            }
            // One row has the record in two outputs, which only a reader takes.
            Note::Payment if data.len() == 1 => {
                assert_eq!(record_note(&PAYMENT_RECORD), Ok(data), "{what}");
            }
            Note::End => assert_eq!(record_note(&END_RECORD), Ok(data), "{what}"),
            _ => {}
        }
    }
    by_shape.sort_unstable();
    let mut listed = REFUSED_BY_THE_SHAPE;
    listed.sort_unstable();
    assert_eq!(by_shape, listed, "a row of the list is gone");
}

/// The size is looked at before the bytes (4.2, 6.4 step 1). Of the walk to the
/// next transaction only this is decided here: whether this one is a step.
#[test]
fn vectors_of_the_oversized_step() {
    let all = vectors();
    let mut sizes = Vec::new();
    for row in rows(&all, "oversized_step") {
        let count = number_of(row, "fill_count");
        let raw = [
            bytes_of(row, "raw_start"),
            bytes_of(row, "fill").repeat(count),
            bytes_of(row, "raw_end"),
        ]
        .concat();
        assert_eq!(Sha256::digest(&raw)[..], bytes_of(row, "raw_sha256"));
        let tx = decode_transaction(&raw).unwrap();
        assert_eq!(tx.txid()[..], bytes_of(row, "txid"));

        let scripts: Vec<Vec<u8>> = tx.outputs.into_iter().map(|o| o.script_pubkey).collect();
        let note = read_outputs(&scripts).unwrap();
        assert_eq!(verdict(&note), text_of(row, "verdict"), "{count}");
        let step = match text_of(row, "walk_to_the_next_transaction") {
            "proven" => true,
            "chain-broken" => false,
            other => panic!("{other}"),
        };
        assert_eq!(note != Note::NotANote, step, "{count}");

        // The transaction that spends it is a step in both rows.
        let next = decode_transaction(&bytes_of(row, "next_transaction")).unwrap();
        let scripts: Vec<Vec<u8>> = next.outputs.into_iter().map(|o| o.script_pubkey).collect();
        let note = read_outputs(&scripts).expect("a data output");
        assert_ne!(note, Note::NotANote, "{count}");
        sizes.push(count);
    }
    sizes.sort_unstable();
    assert_eq!(sizes, [MAX_PAYLOAD_BYTES, MAX_PAYLOAD_BYTES + 1]);
}

/// The signed transactions of the chain that have a record. The names say what
/// they are; the walks over them are not made here.
#[test]
fn vectors_of_the_records_in_the_chain() {
    let all = vectors();
    for (name, want) in [
        ("t0 card hash", "card-hash"),
        ("t1 public note", "public-note"),
        ("t2 payment", "payment-that-keeps-the-chain"),
        ("t2 card 1, kind 03", "card"),
        ("t2 of an unknown kind", "cannot-read"),
        ("t3 private note", "private-note"),
        ("t4 end", "end"),
        ("t4 end, then another data output", "cannot-read"),
    ] {
        let raw = bytes_of(&all["chain"]["transactions"], name);
        let tx = decode_transaction(&raw).unwrap();
        let scripts: Vec<Vec<u8>> = tx.outputs.into_iter().map(|o| o.script_pubkey).collect();
        assert_eq!(
            read_outputs(&scripts).as_ref().map(verdict),
            Some(want),
            "{name}"
        );
    }
}

/// How many data outputs the payload bytes take (4.5). The virtual bytes and
/// the fees of the group belong to the whole transaction.
#[test]
fn vectors_of_sizes_as_far_as_the_data_outputs() {
    let all = vectors();
    for row in rows(&all, "sizes") {
        let (bytes, outputs) = (number_of(row, "bytes"), number_of(row, "outputs"));
        if bytes == 0 {
            assert_eq!(outputs, 0, "{row}");
            continue;
        }
        let mut record = vec![0; bytes];
        record[..PAYMENT_RECORD.len()].copy_from_slice(&PAYMENT_RECORD);
        assert_eq!(record_note(&record).unwrap().len(), outputs, "{row}");
        // Letters without a space are cut at the same places.
        let text = "x".repeat(bytes);
        assert_eq!(public_note(&text, None).unwrap().len(), outputs, "{row}");
    }
}

/// The group stores what each input is, not its bytes. A name that is not
/// known here fails.
#[test]
fn vectors_of_limits() {
    let all = vectors();
    let limits = all["limits"].as_object().expect("no group limits");
    assert!(!limits.is_empty(), "group limits has no cases");
    let card = bytes_of(&all["card"], "card");

    let record = |kind: u8, rest: &[u8]| [&[0xff, 1, kind], rest].concat();
    let contacts = |count: usize, rest: usize| {
        let body = vec![0; count * 1_168 + rest];
        (
            record(2, &[&[u8::try_from(count).unwrap()][..], &body].concat()),
            count,
        )
    };
    let costs = |kind: u8, t: u8, m: u8, p: u8| {
        (
            record(kind, &[&[0; 16][..], &[t, m, p], &[0; 41]].concat()),
            0,
        )
    };
    for (what, want) in limits {
        let (bytes, recipients) = match what.as_str() {
            "private note record of zero bytes, 64 recipients" => contacts(64, 106),
            "65 recipients" => contacts(65, 106),
            "count 0" => (contacts(0, 106).0, 1),
            "1 recipient, one byte short" => contacts(1, 105),
            "text of 100,000 letters" => (vec![b'x'; 100_000], 0),
            "text of 100,001 letters" => (vec![b'x'; 100_001], 0),
            "password block, t 1, m 10, p 1" => costs(0x81, 1, 10, 1),
            "t 16, m 18" => costs(0x81, 16, 18, 1),
            "t 0" => costs(0x81, 0, 16, 1),
            "t 17" => costs(0x81, 17, 16, 1),
            "m 9" => costs(0x81, 3, 9, 1),
            "m 19" => costs(0x81, 3, 19, 1),
            "p 0" => costs(0x81, 3, 16, 0),
            "p 2" => costs(0x81, 3, 16, 2),
            "kind 81 without a full password block" => (record(0x81, &[0; 5]), 0),
            "kind 83" => costs(0x83, 3, 16, 1),
            "self-note record of 43 bytes" => (record(1, &[0; 40]), 0),
            "self-note record of 44 bytes" => (record(1, &[0; 41]), 0),
            "card hash of 34 bytes" => (record(6, &[0; 31]), 0),
            "card pointer without text" => (record(4, &[0; 32]), 0),
            "card hash with a recipient" => (record(6, &[0; 32]), 1),
            "card with a recipient" => (record(3, &card), 1),
            other => panic!("a new row: {other}"),
        };
        let to = people(recipients);
        let payloads: Vec<&[u8]> = bytes.chunks(MAX_OUTPUT_BYTES).collect();
        let note = read_note(&payloads, &slices(&to));
        assert_eq!(verdict(&note), want.as_str().unwrap(), "{what}");
    }
}

#[test]
fn vectors_of_whole_records_are_cut_and_joined_again() {
    let all = vectors();
    let check = |record: &[u8], to: &[&[u8]], want: Note| {
        let scripts = record_note(record).unwrap();
        assert_eq!(scripts.len(), record.len().div_ceil(MAX_OUTPUT_BYTES));
        let (last, full) = scripts.split_last().unwrap();
        assert!(full.iter().all(|s| s.len() == 3 + MAX_OUTPUT_BYTES) && last.len() > 2);
        assert_eq!(read_scripts(&scripts, to), want);
    };
    for row in rows(&all, "self_notes") {
        let record = bytes_of(row, "record");
        let password = record[2] == 0x81;
        check(
            &record,
            &[],
            Note::SelfNote {
                password,
                record: record.clone(),
            },
        );
    }
    for row in rows(&all, "private_notes") {
        let record = bytes_of(row, "record");
        let to: Vec<Vec<u8>> = rows(row, "recipients")
            .iter()
            .map(|r| bytes_of(r, "script"))
            .collect();
        let password = record[2] == 0x82;
        check(
            &record,
            &slices(&to),
            Note::ContactNote {
                password,
                record: record.clone(),
            },
        );
    }
    let card = &all["card"];
    check(
        &bytes_of(card, "on_chain_record"),
        &[],
        Note::UncheckedCard(UncheckedCard::new(&bytes_of(card, "card"))),
    );
    // With the promise (7.8) too: `read_note` does not look inside a card.
    let promise = bytes_of(card, "with_the_promise");
    let record = [&Kind::Card.header()[..], &promise].concat();
    let promise = UncheckedCard::new(&promise);
    check(&record, &[], Note::UncheckedCard(promise));
    let hash: [u8; 32] = bytes_of(card, "card_hash").try_into().unwrap();
    let record = bytes_of(card, "card_hash_record");
    assert_eq!(Trailer::CardHash(hash).to_bytes().as_slice(), record);
    check(&record, &[], Note::CardHash(hash));
}

/// Sealed records of the other groups: each passes the checks that need no key,
/// also where opening it fails later.
#[test]
fn vectors_of_sealed_records_pass_the_checks_before_opening() {
    let all = vectors();
    let ask = |row: &Value, to: &[Vec<u8>], want: &str| {
        let note = read_scripts(&record_note(&bytes_of(row, "record")).unwrap(), &slices(to));
        assert_eq!(verdict(&note), want, "{row}");
    };
    let script = |row: &Value, field: &str| vec![bytes_of(row, field)];
    ask(
        &all["self_note_with_control_character"],
        &[],
        "private-self-note",
    );
    for row in rows(&all, "self_note_with_password_and_bad_text") {
        ask(row, &[], "private-self-note");
    }
    let row = &all["all_zero_x25519_key_well_wrapped"];
    ask(row, &script(row, "recipient_script"), "private-note");
    // These groups do not store the scripts.
    ask(
        &all["different_key_for_one_recipient"],
        &people(2),
        "private-note",
    );
    for pair in rows(&all["repeated_random"], "pairs") {
        for row in [&pair["first"], &pair["second"]] {
            let record = bytes_of(row, "record");
            if record[2] & 0x7f == 1 {
                ask(row, &[], "private-self-note");
            } else {
                // Kind 02: the count of recipients stands behind the header.
                // It is taken from there, so only the length is checked.
                assert_eq!(record[2], 2, "{}", pair["what"]);
                ask(row, &people(record[3].into()), "private-note");
            }
        }
    }
    for row in rows(&all["received_after_restore"], "notes") {
        ask(row, &script(row, "mailbox_script"), "private-note");
    }
    for row in rows(&all["sender_proof"], "rows") {
        let to: Vec<Vec<u8>> = rows(row, "recipient_scripts")
            .iter()
            .map(|s| hex::decode(s.as_str().unwrap()).unwrap())
            .collect();
        ask(row, &to, "private-note");
    }
}

/// The rows of `refused` that need no key: a length, a count or a cost.
#[test]
fn vectors_of_sealed_records_refused_before_opening() {
    let all = vectors();
    let mut asked = 0;
    let mut ask = |row: &Value, what: &str, record: &[u8], to: &[&[u8]]| {
        // Null where a row does not apply, as the costs without a password.
        let Some(want) = row["refused"][what].as_str() else {
            return;
        };
        assert_eq!(verdict(&read_note(&[record], to)), want, "{what}");
        asked += 1;
    };
    // The three cost bytes stand behind the header and 16 bytes of salt.
    let with_cost = |record: &[u8], at: usize, cost: u8| {
        let mut changed = record.to_vec();
        changed[3 + 16 + at] = cost;
        changed
    };
    for row in rows(&all, "self_notes") {
        let record = bytes_of(row, "record");
        ask(row, "cut to 43 bytes", &record[..43], &[]);
        ask(row, "17 passes", &with_cost(&record, 0, 17), &[]);
    }
    for row in rows(&all, "private_notes") {
        let record = bytes_of(row, "record");
        let mut to: Vec<Vec<u8>> = rows(row, "recipients")
            .iter()
            .map(|r| bytes_of(r, "script"))
            .collect();
        ask(row, "17 passes", &with_cost(&record, 0, 17), &slices(&to));
        ask(row, "2^19 KiB", &with_cost(&record, 1, 19), &slices(&to));
        ask(row, "2 lanes", &with_cost(&record, 2, 2), &slices(&to));
        ask(
            row,
            "second recipient missing",
            &record,
            &slices(&to[..to.len() - 1]),
        );
        to.push(vec![7; 22]);
        ask(row, "one recipient too many", &record, &slices(&to));
    }
    assert_eq!(asked, 10, "a row is gone or new");
}

// --- data outputs, by hand ---

#[test]
fn a_writer_puts_1_to_80_bytes_into_an_output() {
    assert_eq!(data_script(&[]), Err(WriteError::Empty));
    for (len, head) in [
        (1, &[0x6a, 1][..]),
        (75, &[0x6a, 75]),
        (76, &[0x6a, 0x4c, 76]),
        (80, &[0x6a, 0x4c, 80]),
    ] {
        assert_eq!(
            data_script(&vec![7; len]),
            Ok([head, &vec![7; len]].concat())
        );
    }
    for len in [81, 255, 256, 257, 65_536 + 1] {
        assert_eq!(
            data_script(&vec![7; len]),
            Err(WriteError::PayloadTooLarge),
            "{len}"
        );
    }
    // A single byte 1..16 is not written as a number opcode.
    assert_eq!(data_script(&[16]), Ok(vec![0x6a, 1, 16]));
}

/// Each form of the push at the lengths around every border: only the shortest
/// one is read.
#[test]
fn only_the_shortest_push_is_read() {
    for len in [1usize, 16, 75, 76, 80, 81, 255, 256, 65_535, 65_536] {
        let data = vec![7; len];
        let shortest = [75, 255, 65_535].iter().filter(|most| len > **most).count();
        let forms = [
            (len <= 75).then(|| vec![len as u8]),
            u8::try_from(len).ok().map(|n| vec![0x4c, n]),
            u16::try_from(len)
                .ok()
                .map(|n| [&[0x4d][..], &n.to_le_bytes()].concat()),
            Some([&[0x4e][..], &(len as u32).to_le_bytes()].concat()),
        ];
        for (i, form) in forms.into_iter().enumerate() {
            let Some(form) = form else { continue };
            let script = [&[0x6a][..], &form, &data].concat();
            let want = if i == shortest {
                DataOutput::Payload(&data)
            } else {
                DataOutput::Malformed
            };
            assert!(read_output(&script) == want, "{len} bytes, form {i}");
        }
    }
}

#[test]
fn a_script_that_is_not_one_push_is_malformed() {
    let good = data_script(b"Hello").unwrap();
    let mut bad: Vec<Vec<u8>> = vec![
        vec![0x6a],                                  // no push
        vec![0x6a, 0],                               // an empty push
        vec![0x6a, 0x4c],                            // no length
        vec![0x6a, 0x4c, 0],                         // an empty push, long form
        vec![0x6a, 0x4d, 0],                         // half a length
        vec![0x6a, 0x4e, 0, 0, 1],                   // three quarters of a length
        vec![0x6a, 0x4e, 0xff, 0xff, 0xff, 0xff, 1], // claims 4 GiB
        vec![0x6a, 0x4f],                            // OP_1NEGATE
        [&good[..], b"\x05Hello"].concat(),          // two pushes
        [&good[..], b"\0"].concat(),                 // a byte too many
        good[..good.len() - 1].to_vec(),             // cut short
        b"\x6a\x4c\x05Hello".to_vec(),               // the wrong form
    ];
    bad.extend((0x51..=0x60).map(|op| vec![0x6a, op])); // OP_1 to OP_16
    for script in bad {
        assert_eq!(
            read_output(&script),
            DataOutput::Malformed,
            "{}",
            hex::encode(&script)
        );
    }
    for script in [
        &b""[..],
        b"\x05Hello",
        b"\0\x14aaaaaaaaaaaaaaaaaaaa",
        b"\0\x6a\x01x",
    ] {
        assert_eq!(read_output(script), DataOutput::Other);
    }
}

// --- text, by hand ---

#[test]
fn only_line_feed_and_tab_are_allowed_control_characters() {
    for n in 0..0x110000u32 {
        let Some(c) = char::from_u32(n) else { continue };
        let refused = n < 0x20 && n != 0x0a && n != 0x09 || (0x7f..0xa0).contains(&n);
        let mut buf = [0; 4];
        assert_eq!(
            read_text(c.encode_utf8(&mut buf).as_bytes()).is_none(),
            refused,
            "U+{n:04X}"
        );
    }
}

#[test]
fn a_writer_changes_line_ends_and_nothing_else() {
    assert_eq!(
        clean_text("a\r\nb\rc\r\r\n\nd\r").as_deref(),
        Ok("a\nb\nc\n\n\nd\n")
    );
    // e and an accent stay two characters; spaces at the ends stay.
    assert_eq!(
        clean_text(" e\u{301}\u{e9}\t \n").as_deref(),
        Ok(" e\u{301}\u{e9}\t \n")
    );
    assert_eq!(clean_text(""), Err(WriteError::Empty));
    for bad in ["a\0", "\u{7f}", "\u{85}", "a\u{1b}[0m"] {
        assert_eq!(clean_text(bad), Err(WriteError::ControlCharacter));
        assert_eq!(public_note(bad, None), Err(WriteError::ControlCharacter));
    }
    assert_eq!(public_note("", None), Err(WriteError::Empty));
}

#[test]
fn a_character_is_never_cut() {
    for c in ["\u{e9}", "\u{4f60}", "\u{1f600}"] {
        for shift in 0..c.len() {
            let text = "x".repeat(shift) + &c.repeat(60);
            let scripts = public_note(&text, None).unwrap();
            assert!(scripts.len() > 1);
            assert_eq!(
                read_scripts(&scripts, &[]),
                public(&text),
                "{c} moved by {shift}"
            );
        }
    }
    // The same character cut by a writer that breaks the rule: nothing is shown.
    let (a, b) = "\u{4f60}".as_bytes().split_at(1);
    assert_eq!(read_note(&[a, b], &[]), Note::NotANote);
    assert_eq!(read_note(&[b"Hello", a, b], &[]), Note::NotANote);
}

/// The cut stays in front of a character that joins, for both ends of every
/// range of 5.3 and not for their neighbours.
#[test]
fn the_list_of_joining_characters_is_the_one_of_the_format() {
    let ranges: [(u32, u32); 10] = [
        (0x300, 0x36f),
        (0x1ab0, 0x1aff),
        (0x1dc0, 0x1dff),
        (0x200d, 0x200d),
        (0x20d0, 0x20ff),
        (0xfe00, 0xfe0f),
        (0xfe20, 0xfe2f),
        (0x1f3fb, 0x1f3ff),
        (0xe0020, 0xe007f),
        (0xe0100, 0xe01ef),
    ];
    let first_piece = |c: u32| {
        let text = "x".repeat(80) + &String::from(char::from_u32(c).unwrap()) + "y";
        split_text(&text)[0].len()
    };
    for (low, high) in ranges {
        assert_eq!(
            [low - 1, low, high, high + 1].map(first_piece),
            [80, 79, 79, 80],
            "{low:X}"
        );
    }
    // After a joiner, and between two halves of a flag, but not beside one half.
    let cut = |tail: &str| split_text(&("x".repeat(76) + tail))[0].len();
    assert_eq!(cut("x\u{200d}\u{1f467}"), 76);
    assert_eq!(cut("\u{1f1e6}\u{1f1ff}"), 76);
    assert_eq!(cut("\u{1f1e6}\u{1f200}"), 80);
    assert_eq!(cut("\u{1f1e5}\u{1f1e6}"), 80);
}

#[test]
fn a_cut_looks_back_16_bytes_and_no_further() {
    for (c, name) in [('\n', "line feed"), (' ', "space")] {
        let first = |at: usize| {
            let mut text = "x".repeat(100);
            text.replace_range(at - 1..at, &c.to_string());
            split_text(&text)[0].len()
        };
        assert_eq!(
            [first(80), first(64), first(63), first(81)],
            [80, 64, 80, 80],
            "{name}"
        );
    }
    // A line feed wins over a later space, and a space also in front of an accent.
    let text = "x".repeat(65) + "\nxx xx \u{301}" + &"x".repeat(40);
    assert_eq!(split_text(&text)[0].len(), 66);
    let text = "x".repeat(79) + " \u{301}yy";
    assert_eq!(split_text(&text)[0].len(), 80);
    // Nothing but accents: the largest cut, and an end.
    let text = "\u{301}".repeat(100);
    assert_eq!(
        split_text(&text)
            .iter()
            .map(|p| p.len())
            .collect::<Vec<_>>(),
        [80, 80, 40]
    );
}

#[test]
fn text_lengths_around_the_borders_are_written_and_read() {
    for (len, outputs) in [
        (1, 1),
        (75, 1),
        (76, 1),
        (80, 1),
        (81, 2),
        (160, 2),
        (161, 3),
        (255, 4),
        (256, 4),
    ] {
        let text = "x".repeat(len);
        let scripts = public_note(&text, None).unwrap();
        assert_eq!(scripts.len(), outputs, "{len}");
        assert_eq!(read_scripts(&scripts, &[]), public(&text));
    }
    // One long output is read as well, although it is never written.
    assert_eq!(
        read_note(&["x".repeat(5_000).as_bytes()], &[]),
        public(&"x".repeat(5_000))
    );
}

/// 6.4 limits the payloads that are read, 6.5 the scripts that are written:
/// a full output takes 83 bytes, so a note is written up to fewer letters
/// than are read.
#[test]
fn what_is_written_stays_below_what_is_read() {
    let full = MAX_SCRIPT_BYTES / 83; // 1,204 outputs, 68 bytes left
    let most = full * 80 + (MAX_SCRIPT_BYTES - full * 83 - 2);
    let scripts = public_note(&"x".repeat(most), None).unwrap();
    assert_eq!(
        scripts.iter().map(Vec::len).sum::<usize>(),
        MAX_SCRIPT_BYTES
    );
    assert_eq!(
        public_note(&"x".repeat(most + 1), None),
        Err(WriteError::TooLong)
    );
    assert_eq!(
        public_note(&"x".repeat(most), Some(Trailer::CardHash([0; 32]))),
        Err(WriteError::TooLong)
    );
    assert_eq!(
        record_note(&[&[0xff, 1, 1][..], &vec![0; most]].concat()),
        Err(WriteError::TooLong)
    );

    // The limit of a reader covers all payloads, and comes before the text check.
    let (long, one) = (vec![b'x'; MAX_PAYLOAD_BYTES], b"x");
    assert_eq!(verdict(&read_note(&[&long], &[])), "public-note");
    assert_eq!(read_note(&[&long, one], &[]), cannot(CannotRead::TooLong));
    assert_eq!(
        read_note(&[&long, b"\xc0"], &[]),
        cannot(CannotRead::TooLong)
    );
    assert_eq!(
        read_note(&[one, &[&END_RECORD[..], &long].concat()], &[]),
        cannot(CannotRead::TooLong)
    );
}

// --- records, by hand ---

#[test]
fn text_that_looks_like_a_record_is_text() {
    for text in [
        "\u{ff}\t\u{ff}",
        "FF 01 06",
        "PNTE100 x",
        "\u{feff}\u{fffd}",
    ] {
        let scripts = public_note(text, None).unwrap();
        assert_eq!(read_scripts(&scripts, &[]), public(text));
    }
}

/// A record starts at the first byte of an output and nowhere else.
#[test]
fn a_record_inside_an_output_with_text_is_not_found() {
    let hash = Trailer::CardHash([7; 32]);
    let joined = [b"Hello", &hash.to_bytes()[..]].concat();
    assert_eq!(read_note(&[&joined], &[]), Note::NotANote);
    let scripts = public_note("Hello", Some(hash)).unwrap();
    assert_eq!(scripts.len(), 2);
    assert_eq!(
        read_scripts(&scripts, &[]),
        Note::Public {
            text: "Hello".into(),
            trailer: Some(hash)
        }
    );
}

#[test]
fn a_text_with_a_part_that_cannot_be_read_is_not_shown() {
    let bad: [(&[u8], CannotRead); 10] = [
        (&[0xff], CannotRead::Damaged),
        (&[0xff, 1], CannotRead::Damaged),
        (&[0xff, 1, 6], CannotRead::Damaged),
        (&[0xff, 0], CannotRead::OtherVersion(0)),
        (&[0xff, 2, 6], CannotRead::OtherVersion(2)),
        (&[0xff, 1, 9], CannotRead::UnknownKind(9)),
        (&[0xff, 1, 0x86], CannotRead::UnknownKind(0x86)),
        (&[0xff, 1, 3], CannotRead::WrongPlace),
        (&[0xff, 1, 7], CannotRead::WrongPlace),
        (&[0xff, 1, 8], CannotRead::WrongPlace),
    ];
    for (record, why) in bad {
        assert_eq!(
            read_note(&[b"Hello", record], &[]),
            cannot(why),
            "{record:?}"
        );
    }
    // With whole records of a later version or kind too.
    for head in [[0xff, 2, 6], [0xff, 1, 9]] {
        let record = [&head[..], &[7; 32]].concat();
        assert_eq!(
            verdict(&read_note(&[b"Hello", &record], &[])),
            "cannot-read"
        );
        assert_eq!(verdict(&read_note(&[&record], &[])), "cannot-read");
    }
    // Text behind a record belongs to the record.
    let hash = Trailer::CardHash([7; 32]).to_bytes();
    assert_eq!(
        read_note(&[&hash, b"Hello"], &[]),
        cannot(CannotRead::Damaged)
    );
    assert_eq!(
        read_note(&[b"Hello", &hash, b"Hello"], &[]),
        cannot(CannotRead::Damaged)
    );
    // A text that is not valid is not a note, whatever follows.
    assert_eq!(read_note(&[b"\xc0", &[0xff, 2]], &[]), Note::NotANote);
}

#[test]
fn a_record_may_be_cut_anywhere_but_an_end_may_not() {
    let pointer = Trailer::CardPointer([0xff; 32]);
    let bytes = pointer.to_bytes();
    for at in 1..bytes.len() {
        let (a, b) = bytes.split_at(at);
        let want = Note::Public {
            text: "Hi".into(),
            trailer: Some(pointer),
        };
        assert_eq!(read_note(&[b"Hi", a, b], &[]), want);
    }
    assert_eq!(read_note(&[&END_RECORD], &[]), Note::End);
    assert_eq!(
        read_note(&[&[0xff], &[1, 7]], &[]),
        cannot(CannotRead::Damaged)
    );
    assert_eq!(
        read_note(&[&[0xff, 1], &[7]], &[]),
        cannot(CannotRead::Damaged)
    );
    assert_eq!(
        record_note(&END_RECORD),
        Ok(vec![vec![0x6a, 3, 0xff, 1, 7]])
    );
}

/// Kind 08 has exactly three bytes and any number of recipients. Unlike an end
/// it is not tied to the first payload.
#[test]
fn a_payment_that_keeps_the_chain_is_three_bytes() {
    let to = people(3);
    let to = slices(&to);
    for n in 0..=to.len() {
        assert_eq!(read_note(&[&PAYMENT_RECORD], &to[..n]), Note::Payment);
    }
    assert_eq!(read_note(&[&[0xff], &[1, 8]], &[]), Note::Payment);
    for more in [&b"\0"[..], b"Hello", &PAYMENT_RECORD] {
        let want = cannot(CannotRead::Damaged);
        assert_eq!(read_note(&[&PAYMENT_RECORD, more], &[]), want);
        assert_eq!(
            read_note(&[&[&PAYMENT_RECORD[..], more].concat()], &[]),
            want
        );
    }
}

#[test]
fn every_kind_byte_is_known_or_refused() {
    let known = [
        0x01, 0x81, 0x02, 0x82, 0x03, 0x04, 0x05, 0x85, 0x06, 0x07, 0x08,
    ];
    for byte in 0..=0xff {
        let kind = Kind::from_byte(byte);
        assert_eq!(kind.is_some(), known.contains(&byte), "{byte:02X}");
        if let Some(kind) = kind {
            assert_eq!(kind.header(), [0xff, 1, byte]);
            assert_eq!(Kind::of_record(&kind.header()), Ok(kind));
        } else {
            assert_eq!(record_note(&[0xff, 1, byte]), Err(WriteError::NotARecord));
        }
    }
    let pointer = Trailer::CardPointer([0; 32]).to_bytes();
    for not_alone in [&b""[..], b"Hello", &[0xff], &[0xff, 2, 1], &pointer] {
        assert_eq!(record_note(not_alone), Err(WriteError::NotARecord));
    }
}

#[test]
fn the_recipients_have_to_fit_the_record() {
    let note = |n: usize| [&[0xff, 1, 2, n as u8][..], &vec![0; n * 1_168 + 106]].concat();
    let to = people(MAX_RECIPIENTS + 1);
    let to = slices(&to);
    assert_eq!(verdict(&read_note(&[&note(2)], &to[..2])), "private-note");
    for (record, to) in [
        (note(2), &to[..1]),
        (note(2), &to[..3]),
        (note(1), &[]),
        (note(65), &to[..]),
    ] {
        assert_eq!(
            read_note(&[&record], to),
            cannot(CannotRead::WrongRecipients)
        );
    }
    assert_eq!(
        read_note(&[&note(2)], &[to[0], to[0]]),
        cannot(CannotRead::WrongRecipients)
    );
    // With a password the block stands before the count.
    let block = [&[0; 16][..], &[4, 17, 1]].concat();
    let locked = [&[0xff, 1, 0x82][..], &block, &note(1)[3..]].concat();
    let want = Note::ContactNote {
        password: true,
        record: locked.clone(),
    };
    assert_eq!(read_note(&[&locked], &to[..1]), want);
    let short = &locked[..locked.len() - 1];
    assert_eq!(read_note(&[short], &to[..1]), cannot(CannotRead::Damaged));
    // Text may have any number of recipients.
    assert_eq!(read_note(&[b"Hello"], &to), public("Hello"));
}

#[test]
fn an_empty_list_and_an_empty_payload_are_not_a_note() {
    let hash = Trailer::CardHash([7; 32]).to_bytes();
    let lists: [&[&[u8]]; 5] = [
        &[],
        &[b""],
        &[b"", b"Hello"],
        &[b"Hello", b""],
        &[&hash, b""],
    ];
    for payloads in lists {
        assert_eq!(read_note(payloads, &[]), Note::NotANote);
    }
}

/// Every script of the shapes and records, cut at every byte and with every
/// byte changed: an answer each time, and what is read as text is text.
#[test]
fn hostile_bytes_get_an_answer() {
    let all = vectors();
    let mut scripts: Vec<Vec<u8>> = rows(&all, "shapes")
        .iter()
        .flat_map(|row| rows(row, "outputs").iter().map(|o| bytes_of(o, "script")))
        .collect();
    for (group, field) in [("self_notes", "record"), ("private_notes", "record")] {
        scripts.extend(
            rows(&all, group)
                .iter()
                .map(|r| [&[0x6a][..], &bytes_of(r, field)].concat()),
        );
    }
    scripts.sort_unstable();
    scripts.dedup();
    let to = people(2);
    let to = slices(&to);
    let mut read = 0;
    let mut ask = |script: &[u8]| {
        // As a script, and its bytes as a payload.
        let inside = match read_output(script) {
            DataOutput::Payload(p) => p,
            _ => &[],
        };
        for payload in [inside, script, script.get(1..).unwrap_or(&[])] {
            for list in [&[payload][..], &[b"Hi", payload], &[payload, payload]] {
                for n in 0..=to.len() {
                    if let Note::Public { text, .. } = read_note(list, &to[..n]) {
                        assert!(read_text(text.as_bytes()).is_some());
                    }
                    read += 1;
                }
            }
        }
    };
    for script in scripts {
        for i in 0..script.len() {
            ask(&script[..i]);
            for flip in [0x01, 0x80, 0xff] {
                let mut changed = script.clone();
                changed[i] ^= flip;
                ask(&changed);
            }
        }
    }
    assert!(read > 100_000, "only {read}");
}

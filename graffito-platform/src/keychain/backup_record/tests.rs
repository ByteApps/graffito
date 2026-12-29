use super::*;

const VECTORS: &str = include_str!("../../../tests/vectors/backup-records.txt");

fn unhex(text: &str) -> Vec<u8> {
    let text = if text == "-" { "" } else { text };
    assert_eq!(text.len() % 2, 0);
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

fn lines(kind: &str) -> Vec<Vec<&'static str>> {
    let found: Vec<Vec<_>> =
        VECTORS.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').collect()).filter(|l: &Vec<_>| l[0] == kind).collect();
    assert!(found.len() >= 9, "{} {kind} vectors", found.len());
    found
}

/// The id and the record of every kind of key, byte for byte.
#[test]
fn golden_ids_and_records() {
    for l in lines("key") {
        let [_, name, typed, id, record] = l[..] else { panic!("{l:?}") };
        let typed = String::from_utf8(unhex(typed)).unwrap();
        assert_eq!(backup_id(&typed).to_hex(), id, "{name}");
        let (made_id, made) = key_record(&typed).unwrap();
        assert_eq!(made_id.to_hex(), id, "{name}");
        assert!(*made == unhex(record), "the record of {name}");
        assert_eq!(made.capacity(), Vec::<u8>::with_capacity(made.len()).capacity(), "{name}: the buffer was reallocated");
        assert!(BACKUP_ENTRY.len() + made.len() <= BACKUP_MAX_BYTES, "{name}");
        // and back, in the same buffer
        let at = made.as_ptr();
        let (read_id, text) = key_text(made).unwrap();
        assert_eq!((read_id.to_hex().as_str(), text.as_ptr()), (id, at), "{name}");
        assert_eq!(*text, *canonical_key_text(&typed), "{name}");
    }
    assert_eq!(BACKUP_ENTRY, "graffito.identity");
    assert_eq!(*tombstone(), b"graffito-backup-v1\ncleared\n");
}

/// Every kind of record, whole and broken. Kotlin's test reads the same lines.
#[test]
fn golden_peeks() {
    let tokens: std::collections::BTreeMap<_, _> = lines("token").iter().map(|l| (l[1], l[2])).collect();
    for l in lines("record") {
        let [_, name, kind, id, record] = l[..] else { panic!("{l:?}") };
        let record = unhex(record);
        let id = || BackupId::from_hex(id).unwrap();
        let expected = match kind {
            "key" => Peek::Key(id()),
            "cleared" => Peek::Cleared,
            "damaged" => Peek::Damaged(BackupId::from_hex(tokens[name]).unwrap()),
            "foreign" => Peek::Foreign(id()),
            _ => panic!("{kind}"),
        };
        assert!(peek_record(&record) == expected, "{name}");
        // Only a whole record gives its text.
        assert_eq!(key_text(Zeroizing::new(record)).is_some(), kind == "key", "{name}");
    }
}

#[test]
fn a_text_no_record_may_hold_is_refused() {
    let longest = BACKUP_MAX_BYTES - BACKUP_ENTRY.len() - HEADER;
    assert!(key_record(&"x".repeat(longest)).is_some());
    for bad in ["", "  ", "z\u{fc}rich", "a\u{0}b", "a\nb\u{1}", &"x".repeat(longest + 1)] {
        assert!(key_record(bad).is_none(), "{bad:?}");
    }
}

/// An id is one spelling, and shows as nothing.
#[test]
fn ids_have_one_spelling_and_a_silent_debug() {
    let id = backup_id("L4rK1yDtCWekvXuE6oXD9jCYfFNV2cWRpVuPLBcCU2z8TrisoyY1");
    let hex = id.to_hex();
    assert_eq!(BackupId::from_hex(&hex), Some(id));
    for bad in [&hex[1..], &format!("{hex}0"), &hex.to_uppercase(), &format!("+{}", &hex[1..]), "", &"\u{fc}".repeat(16)] {
        assert_eq!(BackupId::from_hex(bad), None, "{bad}");
    }
    for shown in [format!("{id:?}"), format!("{:?}", Peek::Key(id)), format!("{:?}", Peek::Foreign(id))] {
        assert!(shown.contains("BackupId(..)") && !shown.contains(&hex) && !shown.contains(&hex[..4]), "{shown}");
    }
}

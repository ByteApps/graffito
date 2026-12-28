use super::*;
use crate::keychain::backup_id;
use serde_json::json;

fn full() -> BackupFields {
    let id = |n: u8| Some(backup_id(&format!("key {n}")));
    BackupFields {
        key_backup_id: id(1),
        key_cloud_backup: Some(true),
        key_backup_written_here: id(2),
        key_backup_removed: vec![id(3).unwrap(), id(4).unwrap()],
        key_backup_replacing: id(5),
        key_backup_cleared_here: id(6),
        key_backup_suspended_off: id(7),
        key_backup_unsettled: Some(Unsettled::Clear(id(8).unwrap())),
        key_backup_ask: id(9),
    }
}

fn saved(fields: &BackupFields) -> Map<String, Value> {
    let mut config = Map::new();
    fields.save_into(&mut config);
    config
}

/// All nine come back as they were, next to other settings, and again after a save
/// that changed one of those.
#[test]
fn nine_fields_survive_other_saves() {
    for fields in [
        full(),
        BackupFields { key_cloud_backup: Some(false), key_backup_unsettled: full().key_backup_id.map(Unsettled::Write), ..full() },
    ] {
        let mut config = saved(&fields);
        assert_eq!(config.len(), 9);
        config.insert("network".into(), json!("mainnet"));
        let read = BackupFields::load(&serde_json::from_str(&Value::Object(config).to_string()).unwrap());
        assert_eq!(read, fields);
        assert_eq!(BackupFields::load(&Value::Object(saved(&read))), fields);
    }
}

/// The names and values on disk.
#[test]
fn golden_config() {
    let all = Value::Object(saved(&full()));
    let hex = |n: u8| backup_id(&format!("key {n}")).to_hex();
    assert_eq!(
        all,
        json!({
            "key_backup_id": hex(1), "key_cloud_backup": true, "key_backup_written_here": hex(2),
            "key_backup_removed": [hex(3), hex(4)], "key_backup_replacing": hex(5), "key_backup_cleared_here": hex(6),
            "key_backup_suspended_off": hex(7), "key_backup_unsettled": format!("clear:{}", hex(8)), "key_backup_ask": hex(9),
        })
    );
}

/// A payload that still has the old fields loses the ones that were cleared, each on
/// its own, and nothing else.
#[test]
fn a_cleared_field_leaves_the_config() {
    let mut config = saved(&full());
    config.insert("network".into(), json!("mainnet"));
    for name in saved(&full()).keys() {
        let mut one = Value::Object(saved(&full()));
        one.as_object_mut().unwrap().remove(name);
        let mut after = config.clone();
        BackupFields::load(&one).save_into(&mut after);
        assert!(!after.contains_key(name), "{name}");
        assert_eq!(after.len(), config.len() - 1, "{name}");
    }
    BackupFields::default().save_into(&mut config);
    assert_eq!(Value::Object(config), json!({"network": "mainnet"}));
}

/// No choice is never saved as "off", and a config without the fields gets none.
#[test]
fn what_is_missing_stays_missing() {
    let none = BackupFields::load(&json!({"network": "mainnet"}));
    assert_eq!(none, BackupFields::default());
    assert!(saved(&none).is_empty());
    let unchosen = BackupFields { key_cloud_backup: None, ..full() };
    assert!(!saved(&unchosen).contains_key("key_cloud_backup"));
    // Values of another type or spelling count as absent, and do not take others along.
    let odd = json!({
        "key_backup_id": 7, "key_cloud_backup": "true", "key_backup_removed": ["zz", backup_id("a").to_hex(), 1],
        "key_backup_unsettled": "store:00", "key_backup_ask": backup_id("b").to_hex(),
    });
    let read = BackupFields::load(&odd);
    let expected =
        BackupFields { key_backup_removed: vec![backup_id("a")], key_backup_ask: Some(backup_id("b")), ..Default::default() };
    assert_eq!(read, expected);
    assert_eq!(BackupFields::load(&Value::Null), BackupFields::default());
}

#[test]
fn a_debug_shows_no_id() {
    let shown = format!("{:?}", full());
    for n in 1..10 {
        assert!(!shown.contains(&backup_id(&format!("key {n}")).to_hex()[..6]), "{shown}");
    }
}

/// What was published while a refresh ran is newer than what it found.
#[test]
fn a_refresh_never_writes_over_a_newer_stamp() {
    let stamps = Stamps::new();
    assert_eq!(stamps.get("a"), BackupStamp::UNASKED);
    assert!(!stamps.get("a").fresh);
    let with = |state| BackupStamp { availability: CloudAvailability::Available, state, fresh: true };
    let slow = stamps.refresh("a", |before| {
        assert_eq!(before, BackupStamp::UNASKED);
        stamps.publish("a", with(BackupEntryState::None));
        with(BackupEntryState::Synced)
    });
    assert_eq!((slow, stamps.get("a")), (with(BackupEntryState::None), with(BackupEntryState::None)));
    assert_eq!(stamps.refresh("a", |_| with(BackupEntryState::Synced)), with(BackupEntryState::Synced));
    assert_eq!(stamps.get("a"), with(BackupEntryState::Synced));
    assert_eq!(stamps.get("b"), BackupStamp::UNASKED);
}

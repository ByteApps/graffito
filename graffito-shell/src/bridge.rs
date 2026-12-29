//! UniFFI wire forms of the shell types that cannot derive directly (the
//! `uniffi` feature only; see `docs/plans/native-ui-contracts.md`).
//!
//! `Secret`, `SecretList`, `SecretQrMatrix` and `QrMatrix` have private
//! fields (wipe-on-drop, QR size invariant), so each crosses as a UniFFI
//! custom type over a plain record. The generated Swift and Kotlin therefore
//! carry the secret-ness in the TYPE: `Secret` is a `SecretText`, never a bare
//! `String`, and a secret QR is a `SecretQrData`, never a `QrMatrixData`.
//!
//! What is wiped. Lifting (foreign to Rust) moves the received `String` into
//! the zeroizing `Secret` with no further Rust copy, and the lifted
//! `RustBuffer` is a copy owned by the foreign runtime's call. Lowering
//! (Rust to foreign) must build one temporary `String` per secret for the
//! wire record; the encoder consumes and frees it without wiping. These, the
//! serialised `RustBuffer` handed to Swift/Kotlin, and the foreign `String` /
//! `List<String>` built from it can NOT be wiped from Rust and live until the
//! foreign runtime collects them. The `Secret` values held in the Rust views
//! themselves are wiped on drop as before.

use crate::qr::{QrMatrix, SecretQrMatrix};
use crate::secret::{Secret, SecretList};

/// Wire form of [`Secret`].
#[derive(uniffi::Record)]
pub struct SecretText {
    pub value: String,
}

/// Wire form of [`SecretList`].
#[derive(uniffi::Record)]
pub struct SecretTextList {
    pub items: Vec<SecretText>,
}

/// Wire form of [`QrMatrix`]: `modules.len() == width * width`, row-major,
/// `true` = dark. No quiet zone. Empty (`width == 0`) means "no image".
#[derive(uniffi::Record)]
pub struct QrMatrixData {
    pub width: u32,
    pub modules: Vec<bool>,
}

/// Wire form of [`SecretQrMatrix`]; same layout as [`QrMatrixData`], but a
/// different type so a front end can tell a secret QR from a public one.
#[derive(uniffi::Record)]
pub struct SecretQrData {
    pub width: u32,
    pub modules: Vec<bool>,
}

uniffi::custom_type!(Secret, SecretText, {
    lower: |s| SecretText { value: s.as_str().to_owned() },
    try_lift: |t| Ok(Secret::from(t.value)),
});

uniffi::custom_type!(SecretList, SecretTextList, {
    lower: |l| SecretTextList {
        items: l.iter().map(|s| SecretText { value: s.as_str().to_owned() }).collect(),
    },
    try_lift: |t| Ok(t.items.into_iter().map(|s| s.value).collect()),
});

uniffi::custom_type!(QrMatrix, QrMatrixData, {
    lower: |q| QrMatrixData { width: q.width(), modules: q.modules().to_vec() },
    try_lift: |d| {
        // An inconsistent matrix is refused instead of silently emptied.
        if (d.width as usize) * (d.width as usize) != d.modules.len() {
            return Err(::uniffi::deps::anyhow::anyhow!("QrMatrixData: modules != width*width"));
        }
        Ok(QrMatrix::new(d.width, d.modules))
    },
});

uniffi::custom_type!(SecretQrMatrix, SecretQrData, {
    lower: |q| SecretQrData { width: q.width(), modules: q.modules().to_vec() },
    try_lift: |d| {
        if (d.width as usize) * (d.width as usize) != d.modules.len() {
            return Err(::uniffi::deps::anyhow::anyhow!("SecretQrData: modules != width*width"));
        }
        Ok(SecretQrMatrix::new(d.width, d.modules))
    },
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fixture, fixture_names, Action, ComposeAction, ImportKeyAction, QuizAction, SettingsAction, UiAction};
    use uniffi::{Lift, Lower};

    /// Lower to the wire buffer and lift back: must be the identical value.
    fn rt<T>(v: &T)
    where
        T: Lower<crate::UniFfiTag, FfiType = uniffi::RustBuffer> + Lift<crate::UniFfiTag, FfiType = uniffi::RustBuffer> + Clone + PartialEq + std::fmt::Debug,
    {
        let lowered = <T as Lower<crate::UniFfiTag>>::lower(v.clone());
        let back = <T as Lift<crate::UniFfiTag>>::try_lift(lowered).expect("lift");
        assert_eq!(&back, v);
    }

    #[test]
    fn every_view_of_every_fixture_survives_the_wire() {
        for name in fixture_names() {
            let v = fixture(name).unwrap();
            rt(&v.ui);
            rt(&v.modals);
            rt(&v.info);
            rt(&v.terms);
            rt(&v.settings);
            rt(&v.backup_words);
            rt(&v.import_key);
            rt(&v.quiz);
            rt(&v.home);
            rt(&v.note);
            rt(&v.compose);
            rt(&v.change);
            rt(&v.pay_from);
            rt(&v.sweep);
            rt(&v.funding_wallet_screen);
            rt(&v.export_psbt);
            rt(&v.confirm);
            rt(&v.coins);
            rt(&v.account_picker);
            rt(&v.public_keys);
            rt(&v.private_keys);
            rt(&v.quantum_keys);
            rt(&v.activity);
            rt(&v.onboarding);
            rt(&v.dice);
            rt(&v.entropy_source);
            rt(&v.contacts);
            rt(&v.funding_wallets);
            rt(&v.import_signed_psbt);
            rt(&v.notebooks);
            rt(&v.nbk_list);
            rt(&v.nbk);
            rt(&v.nbk_add_bitcoin);
            rt(&v.nbk_write);
            rt(&v.nbk_review);
            rt(&v.nbk_sent);
            rt(&v.nbk_faster);
            rt(&*v.nbk_own_card);
            rt(&*v.nbk_record_card);
            rt(&*v.nbk_card_settings);
            rt(&v.nbk_contacts);
            rt(&*v.nbk_add_contact);
            rt(&*v.nbk_contact);
            rt(&v.nbk_compare);
            rt(&*v.nbk_note_page);
            rt(&*v.nbk_close);
            rt(&*v.nbk_step_review);
            rt(&v.nbk_bitcoin);
            rt(&*v.nbk_received_sats);
            rt(&v.nbk_phrase);
        }
    }

    #[test]
    fn secrets_and_qr_cross_as_their_own_wire_types() {
        rt(&Secret::from("abandon ability able"));
        rt(&Secret::default());
        rt(&SecretList::from(vec!["a".to_string(), "b".to_string()]));
        rt(&crate::qr_matrix("https://example.invalid"));
        rt(&crate::secret_qr_matrix("abandon ability able"));
        rt(&crate::QrMatrix::default());
        // The metadata names the wire records, never a bare String.
        let l = <Secret as Lower<crate::UniFfiTag>>::lower(Secret::from("x"));
        let back = <SecretText as Lift<crate::UniFfiTag>>::try_lift(l).unwrap();
        assert_eq!(back.value, "x");
    }

    #[test]
    fn inconsistent_qr_is_refused_not_emptied() {
        let bad = QrMatrixData { width: 3, modules: vec![true; 5] };
        let buf = <QrMatrixData as Lower<crate::UniFfiTag>>::lower(bad);
        assert!(<QrMatrix as Lift<crate::UniFfiTag>>::try_lift(buf).is_err());
    }

    #[test]
    fn actions_survive_the_wire() {
        for a in [
            Action::Ui(UiAction::NavBack),
            Action::Ui(UiAction::CopyText("backup-words".into(), "abandon ability".into())),
            Action::Ui(UiAction::ActRetry("r".into(), true)),
            Action::Ui(UiAction::DiceRoll(-3)),
            Action::Settings(SettingsAction::SetNodeCoreCreds("user".into(), "pw".into())),
            Action::Settings(SettingsAction::SetLocktime("a".into(), "b".into())),
            Action::Compose(ComposeAction::PqPassphraseChanged("pass".into())),
            Action::ImportKey(ImportKeyAction::ImportConfirm("xprv".into())),
            Action::Quiz(QuizAction::QuizSubmit("word".into())),
            Action::Ui(UiAction::ImportQuestionAccept(crate::ImportQuestion::ReplaceKey)),
            Action::Ui(UiAction::ImportQuestionCancel),
            Action::Ui(UiAction::RefreshCloudBackup),
            Action::Ui(UiAction::ConfirmReplaceCloudBackup),
            Action::Ui(UiAction::RemoveOtherCloudBackup),
            Action::Ui(UiAction::ConfirmRemoveOtherCloudBackup),
            Action::Ui(UiAction::AnswerCloudBackupAsk(crate::CloudBackupAskAnswer::BackUp)),
            Action::Ui(UiAction::AnswerCloudBackupAsk(crate::CloudBackupAskAnswer::NoThanks)),
            Action::Ui(UiAction::AnswerCloudBackupAsk(crate::CloudBackupAskAnswer::Dismissed)),
            Action::Ui(UiAction::KeepCloudBackupOff),
            Action::Ui(UiAction::CancelCloudBackupQuestion),
            Action::Ui(UiAction::ConfirmRestore("signet".into(), "2".into())),
            Action::Ui(UiAction::CancelRestore),
            Action::Nbk(crate::NbkAction::Open(7)),
            Action::Nbk(crate::NbkAction::NoteText("A note.".into())),
            Action::Nbk(crate::NbkAction::NotePassword("a password".into())),
            Action::Nbk(crate::NbkAction::RecipientSats("a".into(), 294)),
            Action::Nbk(crate::NbkAction::SetReaders(crate::NbkReaders::Contacts)),
            Action::Nbk(crate::NbkAction::Answer("a".into(), crate::NbkAsk::PayAgain, crate::NbkAnswer::PayAgain)),
            Action::Nbk(crate::NbkAction::RecordCard(crate::NbkWhichCard::Again, crate::NbkCardForm::Whole)),
            Action::Nbk(crate::NbkAction::CardText("a card".into())),
            Action::Nbk(crate::NbkAction::AddContactCard(Some(3))),
            Action::Nbk(crate::NbkAction::AnswerCard(1, crate::NbkCardAsk::GoneCards, vec!["a".into()], crate::NbkCardAnswer::AllTheSame)),
            Action::Nbk(crate::NbkAction::WordsSaid(1, "a".into(), crate::NbkWordsSaid::Differ)),
            Action::Nbk(crate::NbkAction::SendStep("a".into())),
            Action::Nbk(crate::NbkAction::Archive(7, true)),
            Action::Nbk(crate::NbkAction::ToldOfLost(vec!["a".into(), "b".into()])),
            Action::Nbk(crate::NbkAction::LetGoMissing(vec!["a".into()], Vec::new())),
            Action::Onboarding(crate::OnboardingAction::DoorCreateDiceMixed),
            Action::Dice(crate::DiceAction::DiceUseOnly),
            Action::Dice(crate::DiceAction::DiceUseMixed),
        ] {
            rt(&a);
        }
    }

    #[test]
    fn secret_debug_stays_redacted_through_the_wire() {
        let l = <Secret as Lower<crate::UniFfiTag>>::lower(Secret::from("hunter2hunter2"));
        let back = <Secret as Lift<crate::UniFfiTag>>::try_lift(l).unwrap();
        assert!(!format!("{back:?}").contains("hunter2"));
    }
}

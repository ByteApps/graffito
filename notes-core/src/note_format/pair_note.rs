//! The note under a pair key, kinds `05` and `85` (8.10): the key that a first note to a
//! contact carries, sealing and opening later notes with it, and when a writer may use it.
//!
//! A [`ReceivedSetup`] and a [`SentSetup`] are what the two sides keep of a first note.
//! Nothing here asks a server or stores anything.

use core::cmp::Reverse;

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::card::{Card, CardHash};
use super::coins::{Facts, FirstInput};
use super::contact::Standing;
use super::contact_note::{open_sent_note, OpenError, SealedNote, SentNote, SentNoteKey};
use super::inner::{Content, SenderCard, END_OF_ITEMS};
use super::kdf::kdf;
use super::own_cards::AllCardKeys;
use super::parse::{Outpoint, ParsedTx, Txid};
use super::password::{Costs, PasswordBlock, PASSWORD_BLOCK_LEN, SALT_LEN};
use super::read::{pair_note_parts, CannotRead, Note, PairNoteParts, AEAD_TAG_LEN, CHECK_LEN};
use super::record::{Kind, HEADER_LEN};
use super::sealing::{body_key, context, random_bytes, same, Draws};
use super::self_note::{with_costs, PrivateText, SealError};
use super::sender::{KnownCard, OtherNotebook, PairSender, ReceivedNote};
use super::shape::{classify, shape, Class, Shape};
use super::text::{clean_text, read_text};
use super::walk::SETTLED;
use super::{BuildError, WriteError, MAX_PAYLOAD_BYTES};
use crate::crypt::{open_aad, seal_with_nonce_aad, NONCE_LEN};
use crate::pq::PwCost;
use crate::Network;

/// So many blocks after the first note a writer makes a new one: about a year.
pub const RENEW_AFTER: u32 = 52_560;

/// `P` with the place it belongs to: the first input of its setup note, and the one
/// output that the setup note and all notes under the key pay. Wiped on drop. No `Debug`
/// and no `Clone`.
#[derive(Zeroize, ZeroizeOnDrop)]
pub(super) struct PairKey {
    pub(super) secret: [u8; 32],
    #[zeroize(skip)]
    pub(super) network: Network,
    #[zeroize(skip)]
    pub(super) setup: Outpoint,
    #[zeroize(skip)]
    pub(super) recipient: Vec<u8>,
}

impl PairKey {
    /// `None` if `content`, the opened `note`, has no item `03`.
    fn of(note: &SealedNote, content: &Content, network: Network) -> Option<Self> {
        let [recipient] = note.recipients.as_slice() else {
            return None;
        };
        Some(PairKey {
            secret: *content.pair_key()?,
            network,
            setup: note.first_input,
            recipient: recipient.clone(),
        })
    }

    fn context(&self, kind: Kind, first_input: &Outpoint) -> Option<[u8; 32]> {
        context(kind, self.network, first_input, &[&self.recipient])
    }

    /// `S`, the secret of one note.
    pub(super) fn note_secret(&self, ctx: &[u8; 32]) -> Zeroizing<[u8; 32]> {
        kdf("pair-note", &[&self.secret], &[b"key", &self.setup, ctx])
    }

    /// `check`: names the key to whoever has it, without a run of Argon2.
    pub(super) fn check(&self, ctx: &[u8; 32]) -> Zeroizing<[u8; CHECK_LEN]> {
        let long = kdf("pair-note", &[&self.secret], &[b"check", &self.setup, ctx]);
        Zeroizing::new(*long.first_chunk().expect("a check is shorter"))
    }
}

/// A first note that somebody else wrote to this notebook, opened, with the pair key in
/// it. Keep every one for good, or make them again from the chain. Wiped on drop. No
/// `Debug` and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::pair_note::ReceivedSetup>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct ReceivedSetup {
    pub(super) key: PairKey,
    pub(super) note: ReceivedNote,
}

impl ReceivedSetup {
    /// `note` is what [`super::contact_note::open_received_note`] gave for `tx`, with
    /// `cards`. `None` if it brings no pair key, if it is not the note of `tx`, and for a
    /// note of the notebook itself (4.4): a key that it made opens nothing that others
    /// write. [`BuildError::MissingTransaction`] if it cannot be told whose it is.
    pub fn of(
        tx: &ParsedTx,
        note: ReceivedNote,
        cards: &AllCardKeys,
        facts: &Facts<'_>,
    ) -> Result<Option<Self>, BuildError> {
        let Some(sealed) = SealedNote::of(tx) else {
            return Ok(None);
        };
        let is_of_tx = sealed.context(cards.network()) == Some(note.ctx);
        if !is_of_tx || facts.is_own_transaction(tx)? {
            return Ok(None);
        }
        let key = PairKey::of(&sealed, note.content(), cards.network());
        Ok(key.map(|key| ReceivedSetup { key, note }))
    }

    /// The first note itself.
    pub fn note(&self) -> &ReceivedNote {
        &self.note
    }

    /// Whether both bring one pair key: two versions of one first note to one card, of which
    /// the writer replaced one by the other.
    pub fn same_key(&self, other: &Self) -> bool {
        let (a, b) = (&self.key, &other.key);
        a.setup == b.setup
            && a.network == b.network
            && a.recipient == b.recipient
            && same(&a.secret, &b.secret)
    }
}

/// A first note that this notebook wrote, opened again, with the pair key in it. After a
/// restore it comes from the phrase and the chain. Wiped on drop. No `Debug` and no
/// `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::pair_note::SentSetup>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct SentSetup {
    pub(super) key: PairKey,
    #[zeroize(skip)]
    pub(super) txid: Txid,
    /// The own card that the note names, 32 zero bytes for none.
    #[zeroize(skip)]
    pub(super) sender_card: CardHash,
}

impl SentSetup {
    /// Opens the note of `tx` as [`open_sent_note`] does. `None` if `tx` has no private
    /// note to contacts, or one without a pair key, as every one with a password.
    pub fn open(
        tx: &ParsedTx,
        key: &SentNoteKey,
        facts: &Facts<'_>,
    ) -> Result<Option<Self>, SetupError> {
        let Some(note) = SentNote::of(tx, facts).map_err(SetupError::Facts)? else {
            return Ok(None);
        };
        if note.0.has_password() {
            return Ok(None);
        }
        let content = open_sent_note(&note, key, None).map_err(SetupError::Open)?;
        let pair = PairKey::of(&note.0, &content, key.network);
        Ok(pair.map(|key| SentSetup {
            key,
            txid: tx.txid(),
            sender_card: content.claimed_card().copied().unwrap_or_default(),
        }))
    }

    /// Its transaction.
    pub fn transaction(&self) -> &Txid {
        &self.txid
    }
}

/// Why [`SentSetup::open`] gave no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupError {
    /// It cannot be told whose note it is.
    Facts(BuildError),
    Open(OpenError),
}

impl core::fmt::Display for SetupError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SetupError::Facts(e) => e.fmt(f),
            SetupError::Open(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for SetupError {}

// --- opening ---

/// A note under a pair key with what its transaction says of it. Outside this module only
/// [`Self::of`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedPairNote {
    pub(super) first_input: Outpoint,
    /// The script of the one recipient output.
    pub(super) recipient: Vec<u8>,
    pub(super) record: Vec<u8>,
}

impl SealedPairNote {
    /// `None` if the transaction carries no note under a pair key that this version can
    /// read.
    pub fn of(tx: &ParsedTx) -> Option<Self> {
        let Class::Step {
            note: Note::PairNote { record, .. },
            ..
        } = classify(tx)
        else {
            return None;
        };
        let Shape::WithChange {
            recipients: [recipient],
            ..
        } = shape(tx)
        else {
            return None;
        };
        Some(SealedPairNote {
            first_input: tx.inputs()[0].spends,
            recipient: recipient.script_pubkey.clone(),
            record,
        })
    }
}

/// A note under a pair key that the notebook itself wrote (4.4). Outside this module only
/// [`Self::of`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentPairNote(pub(super) SealedPairNote);

impl SentPairNote {
    /// As [`SentNote::of`].
    pub fn of(tx: &ParsedTx, facts: &Facts<'_>) -> Result<Option<Self>, BuildError> {
        let Some(note) = SealedPairNote::of(tx) else {
            return Ok(None);
        };
        Ok(facts.is_own_transaction(tx)?.then_some(SentPairNote(note)))
    }
}

/// An opened note under a pair key.
///
/// It does not give out the first note that brought the key: the sender of that one would
/// count by its tag alone (9.6). This compiles:
///
/// ```
/// use notes_core::note_format::pair_note::ReceivedPairNote;
/// fn text<'a>(note: &'a ReceivedPairNote<'_>) -> &'a str {
///     note.text()
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0616
/// use notes_core::note_format::pair_note::{ReceivedPairNote, ReceivedSetup};
/// fn first<'a>(note: &'a ReceivedPairNote<'_>) -> &'a ReceivedSetup {
///     note.setup
/// }
/// ```
pub struct ReceivedPairNote<'s> {
    text: PrivateText,
    pub(super) setup: &'s ReceivedSetup,
}

impl ReceivedPairNote<'_> {
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// What the tag of the first note says, judged at the place of THIS note: `standing` is
    /// that of this note. Alone it does not say who the note is from (8.10), see
    /// [`PairSender::shown`]. Else as [`ReceivedNote::sender`].
    pub fn sender(
        &self,
        cards: &AllCardKeys,
        known: &[KnownCard],
        standing: Standing,
    ) -> Result<PairSender, OtherNotebook> {
        let sender = self.setup.note.sender(cards, known, standing)?;
        Ok(PairSender(sender))
    }
}

/// Opens a received note under a pair key. `setups` are all first notes that the notebook
/// received; those that pay another output are not tried.
///
/// [`OpenError::NoKeyFits`] if the first note has not come yet: asked again with every new
/// one. Argon2 runs only when a key fits.
pub fn open_received_pair_note<'s>(
    note: &SealedPairNote,
    setups: &'s [ReceivedSetup],
    password: Option<&str>,
) -> Result<ReceivedPairNote<'s>, OpenError> {
    let (setup, text) = open(note, setups, |setup| &setup.key, password)?;
    Ok(ReceivedPairNote { text, setup })
}

/// [`ReceivedPairNote::sender`] of a note that was opened before with the key of `setup`, asked
/// again without its password. `None` if that key does not fit. That it fits is no proof that
/// the note opens (8.10), so this is not asked for a note that did not.
pub fn sender_again(
    note: &SealedPairNote,
    setup: &ReceivedSetup,
    cards: &AllCardKeys,
    known: &[KnownCard],
    standing: Standing,
) -> Result<Option<PairSender>, OtherNotebook> {
    let Ok(parts) = pair_note_parts(&note.record, &[&note.recipient]) else {
        return Ok(None);
    };
    if fits(&parts, note, &setup.key).is_none() {
        return Ok(None);
    }
    let sender = setup.note.sender(cards, known, standing)?;
    Ok(Some(PairSender(sender)))
}

/// Opens a note under a pair key that the notebook itself wrote. `setups` are all first
/// notes that it sent.
pub fn open_sent_pair_note(
    SentPairNote(note): &SentPairNote,
    setups: &[SentSetup],
    password: Option<&str>,
) -> Result<PrivateText, OpenError> {
    open(note, setups, |setup| &setup.key, password).map(|(_, text)| text)
}

/// The first of `setups` whose key fits, and the text.
fn open<'s, T>(
    note: &SealedPairNote,
    setups: &'s [T],
    key_of: impl Fn(&T) -> &PairKey,
    password: Option<&str>,
) -> Result<(&'s T, PrivateText), OpenError> {
    let parts = pair_note_parts(&note.record, &[&note.recipient]).map_err(OpenError::CannotRead)?;
    for setup in setups {
        let key = key_of(setup);
        if let Some(ctx) = fits(&parts, note, key) {
            return Ok((setup, open_with(&parts, key, &ctx, password)?));
        }
    }
    Err(OpenError::NoKeyFits)
}

/// `ctx`, if `key` is the one that the note names, and its first note paid the same output.
fn fits(parts: &PairNoteParts<'_>, note: &SealedPairNote, key: &PairKey) -> Option<[u8; 32]> {
    if key.recipient != note.recipient {
        return None;
    }
    let ctx = key.context(parts.kind, &note.first_input)?;
    same(&*key.check(&ctx), parts.check).then_some(ctx)
}

/// Opens the body with the key that fits.
fn open_with(
    parts: &PairNoteParts<'_>,
    key: &PairKey,
    ctx: &[u8; 32],
    password: Option<&str>,
) -> Result<PrivateText, OpenError> {
    let password_key = match &parts.block {
        Some(block) => {
            let password = password
                .filter(|p| !p.is_empty())
                .ok_or(OpenError::PasswordNeeded)?;
            Some(block.key(password).ok_or(OpenError::OutOfMemory)?)
        }
        None => None,
    };
    let body_key = body_key(&key.note_secret(ctx), password_key.as_deref(), ctx);
    let aad = [ctx, parts.head].concat();
    let plain = open_aad(&body_key, &aad, parts.sealed)
        .map(Zeroizing::new)
        .map_err(|_| match parts.block {
            Some(_) => OpenError::WrongPassword,
            None => OpenError::CannotRead(CannotRead::Body),
        })?;
    // No items and no card of the sender: those are in the first note.
    let Some((&END_OF_ITEMS, text)) = plain.split_first() else {
        return Err(OpenError::CannotRead(CannotRead::Inner));
    };
    let text = read_text(text).ok_or(OpenError::CannotRead(CannotRead::Text))?;
    Ok(PrivateText(text.to_owned()))
}

// --- writing ---

/// An own first note and where it stands.
#[derive(Clone, Copy)]
pub struct PlacedSetup<'a> {
    pub setup: &'a SentSetup,
    pub standing: Standing,
}

/// A pair key that may be used for one note, with input 0 of that note. Only
/// [`usable_pair_key`] makes one, after its checks.
pub struct UsablePairKey<'a> {
    first: FirstInput,
    pub(super) key: &'a PairKey,
}

impl UsablePairKey<'_> {
    pub(super) fn first(&self) -> FirstInput {
        self.first
    }

    pub(super) fn recipient(&self) -> &[u8] {
        &self.key.recipient
    }

    #[cfg(test)]
    pub(super) fn for_test(first: FirstInput, setup: &SentSetup) -> UsablePairKey<'_> {
        UsablePairKey {
            first,
            key: &setup.key,
        }
    }
}

/// The pair key for a note from `first` to the holder of `to`, or `None`: then the note
/// is a new first one, [`super::build::Draft::setup_note`], or with a password a
/// [`super::build::Draft::contact_note`].
///
/// `setups` are the own first notes that are opened, in any order. `from` names the
/// present card, as for any private note. `tip` is the height of the newest block.
///
/// A key is used only if
/// - the note goes on with the chain of the present card, seen over all steps back to it.
///   Else no contact can prove that the note is from this notebook (8.10);
/// - its first note was sealed to the keys in `to` and paid the mailbox in `to`;
/// - its first note names the present card in the present record;
/// - its first note can no longer get lost without this one: it is an ancestor of the
///   note, or has [`SETTLED`] confirmations. Else a replaced first note would leave a
///   note that nobody can open again;
/// - fewer than [`RENEW_AFTER`] blocks came after it.
///
/// Of several, the latest in the order of 9.7.
pub fn usable_pair_key<'a>(
    first: FirstInput,
    key: &SentNoteKey,
    to: &Card,
    from: &SenderCard<'_>,
    setups: &[PlacedSetup<'a>],
    tip: u32,
    facts: &Facts<'_>,
) -> Option<UsablePairKey<'a>> {
    let mailbox = to.mailbox_script();
    let fits = |placed: &&PlacedSetup<'_>| {
        let SentSetup {
            key: pair,
            sender_card,
            ..
        } = placed.setup;
        pair.recipient == mailbox
            && *sender_card == from.hash
            && same(&*key.pair_key(&pair.setup, to), &pair.secret)
    };
    let fitting: Vec<_> = setups.iter().filter(fits).collect();
    if fitting.is_empty() {
        return None;
    }
    let line = facts.steps_since(from.origin.as_ref(), &first.coin.outpoint)?;
    let places: Vec<_> = fitting
        .iter()
        .map(|placed| SetupPlace {
            standing: placed.standing,
            before: line.iter().position(|id| *id == placed.setup.txid),
        })
        .collect();
    let latest = latest_usable(&places, tip)?;
    Some(UsablePairKey {
        first,
        key: &fitting[latest].setup.key,
    })
}

/// Where a first note stands for the note that is written now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SetupPlace {
    pub(super) standing: Standing,
    /// If it is an ancestor of the note: how many transactions lie between them.
    pub(super) before: Option<usize>,
}

/// The place in `setups` of the one to use.
pub(super) fn latest_usable(setups: &[SetupPlace], tip: u32) -> Option<usize> {
    let is_usable = |setup: &SetupPlace| match setup.standing {
        // How many blocks came after its own.
        Standing::InBlock { height, .. } => tip.checked_sub(height).is_some_and(|after| {
            (setup.before.is_some() || after + 1 >= SETTLED) && after < RENEW_AFTER
        }),
        Standing::Waiting => setup.before.is_some(),
    };
    // Those that wait are all ancestors, so the nearest one is the latest (9.7).
    let order = |setup: &SetupPlace| (setup.standing, setup.before.map(Reverse));
    let usable = setups.iter().enumerate().filter(|(_, s)| is_usable(s));
    usable.max_by_key(|(_, s)| order(s)).map(|(i, _)| i)
}

/// Seals `text` into a whole record of kind `05`, or `85` with a password. Only
/// [`super::build::Draft::pair_note`] calls this.
pub(super) fn seal_pair_note(
    pair: &UsablePairKey<'_>,
    key: &SentNoteKey,
    text: &str,
    password: Option<(&str, PwCost)>,
) -> Result<Vec<u8>, SealError> {
    let password = with_costs(password)?;
    seal_with(pair, key, text, password, random_bytes)
}

/// [`seal_pair_note`] with the costs and the source of random bytes as arguments. `fill`
/// is asked for the 32 bytes `fresh`, then for the salt.
pub(super) fn seal_with(
    pair: &UsablePairKey<'_>,
    key: &SentNoteKey,
    text: &str,
    password: Option<(&str, Costs)>,
    mut fill: impl FnMut(&mut [u8]) -> Result<(), SealError>,
) -> Result<Vec<u8>, SealError> {
    let too_long = SealError::Text(WriteError::TooLong);
    let text = Zeroizing::new(clean_text(text).map_err(SealError::Text)?);
    if password.is_some_and(|(password, _)| password.is_empty()) {
        return Err(SealError::EmptyPassword);
    }
    if pair.key.network != key.network {
        return Err(SealError::OtherNetwork);
    }
    let kind = Kind::PairNote {
        password: password.is_some(),
    };
    let head_len = HEADER_LEN + password.map_or(0, |_| PASSWORD_BLOCK_LEN) + CHECK_LEN;
    if head_len + NONCE_LEN + 1 + text.len() + AEAD_TAG_LEN > MAX_PAYLOAD_BYTES {
        return Err(too_long);
    }
    let first_input = &pair.first.coin.outpoint;
    let ctx = pair.key.context(kind, first_input).ok_or(too_long)?;
    let mut plain = Zeroizing::new(Vec::with_capacity(1 + text.len()));
    plain.push(END_OF_ITEMS);
    plain.extend_from_slice(text.as_bytes());

    let mut fresh = Zeroizing::new([0; 32]);
    fill(&mut *fresh)?;
    let mut record = kind.header().to_vec();
    let mut password_key = None;
    if let Some((password, costs)) = password {
        let mut salt = [0; SALT_LEN];
        fill(&mut salt)?;
        let block = PasswordBlock { salt, costs };
        record.extend_from_slice(&block.to_bytes());
        password_key = Some(block.key(password).ok_or(SealError::OutOfMemory)?);
    }
    record.extend_from_slice(&*pair.key.check(&ctx));

    let secret = pair.key.note_secret(&ctx);
    let body_key = body_key(&secret, password_key.as_deref(), &ctx);
    let nonce = Draws::new(&key.secret, &fresh, &ctx, &[], &plain).nonce();
    let aad = [&ctx, record.as_slice()].concat();
    let sealed = seal_with_nonce_aad(&body_key, &aad, &nonce, &plain).map_err(|_| too_long)?;
    record.extend_from_slice(&sealed);
    Ok(record)
}

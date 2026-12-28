//! The private note to contacts, kinds `02` and `82`: how it is sealed (8.6) and how a
//! recipient and the sender open it (8.7).

use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::card::Card;
use super::coins::Facts;
use super::inner::{Content, RecipientKeys, SenderCard, Tagged, TAG_LEN};
use super::kdf::kdf;
use super::own_cards::{numbers_to_try, AllCardKeys, CardKeys};
use super::parse::{Outpoint, ParsedTx};
use super::password::{Costs, PasswordBlock, PASSWORD_BLOCK_LEN, SALT_LEN};
use super::paths::{network_byte, note_keys, COPY_KEY};
use super::read::{
    contact_note_parts, CannotRead, ContactNoteParts, Note, AEAD_TAG_LEN, COMMITMENT_LEN,
    MAX_RECIPIENTS, WRAP_LEN,
};
use super::record::{Kind, HEADER_LEN};
use super::sealing::{body_key, commitment, context, random_bytes, same, Draws};
use super::self_note::{with_costs, SealError};
use super::sender::{ReceivedNote, Receiver};
use super::shape::{classify, shape, Class, Shape};
use super::text::clean_text;
use super::xwing::{encaps, EncapsSeed, SharedSecret, CIPHERTEXT_LEN, RECEIVE_KEY_LEN, X25519_LEN};
use super::{BuildError, WriteError, MAX_PAYLOAD_BYTES};
use crate::bip32::Xprv;
use crate::crypt::{open_aad, seal_with_nonce_aad, NONCE_LEN};
use crate::pq::PwCost;
use crate::{Error, Network};

/// Seals the notes that one notebook writes to contacts, and opens them again
/// (`copy_secret`). Wiped on drop. No `Debug` and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::contact_note::SentNoteKey>();
/// ```
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SentNoteKey {
    #[zeroize(skip)]
    pub(super) network: Network,
    pub(super) secret: [u8; 32],
}

impl SentNoteKey {
    /// From the BIP-32 master of the phrase. `notebook` counts from 0.
    pub fn from_master(master: &Xprv, network: Network, notebook: u32) -> Result<Self, Error> {
        let child = note_keys(master, network, notebook)?.derive_hardened(COPY_KEY)?;
        Ok(SentNoteKey {
            network,
            secret: *kdf("copy-key", &[&child.key], &[b"copy-secret"]),
        })
    }

    /// `P` of a setup note with this input 0 to the holder of `to` (8.10).
    pub(super) fn pair_key(&self, setup: &Outpoint, to: &Card) -> Zeroizing<[u8; 32]> {
        let network = [network_byte(self.network)];
        let info: [&[u8]; 4] = [&network, setup, to.receive_key(), to.proof_key()];
        kdf("pair-key", &[&self.secret], &info)
    }

    /// `K` (8.6, step 5).
    pub(super) fn note_key(&self, ctx: &[u8; 32], kem_hash: &[u8; 32]) -> Zeroizing<[u8; 32]> {
        kdf("note-key", &[&self.secret], &[ctx, kem_hash])
    }
}

/// Why a private note to contacts was not opened. Whoever is not a recipient sees only
/// that it is private.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// Not a note this version can read, or a damaged one.
    CannotRead(CannotRead),
    /// None of the 256 cards of the notebook fits.
    NoKeyFits,
    /// A key fits, the note has a password as well, and none was given.
    PasswordNeeded,
    /// A key fits and the password does not. A damaged note shows as this too.
    WrongPassword,
    /// Not enough memory for the password. The note stays locked.
    OutOfMemory,
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            OpenError::CannotRead(_) => "a note this version cannot read",
            OpenError::NoKeyFits => "the note could not be opened",
            OpenError::PasswordNeeded => "this note needs a password",
            OpenError::WrongPassword => "wrong password",
            OpenError::OutOfMemory => "not enough memory for the password",
        })
    }
}

impl std::error::Error for OpenError {}

/// A note to contacts with what its transaction says of it. Outside this module only
/// [`Self::of`] makes one, so a record is never opened with another input 0 or other
/// recipients than its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedNote {
    pub(super) first_input: Outpoint,
    /// The scripts of the recipient outputs, in order.
    pub(super) recipients: Vec<Vec<u8>>,
    pub(super) record: Vec<u8>,
}

impl SealedNote {
    /// `None` if the transaction carries no private note to contacts that this version
    /// can read.
    pub fn of(tx: &ParsedTx) -> Option<Self> {
        let Class::Step {
            note: Note::ContactNote { record, .. },
            ..
        } = classify(tx)
        else {
            return None;
        };
        let Shape::WithChange { recipients, .. } = shape(tx) else {
            return None;
        };
        Some(SealedNote {
            first_input: tx.inputs()[0].spends,
            recipients: recipients.iter().map(|r| r.script_pubkey.clone()).collect(),
            record,
        })
    }

    pub(super) fn has_password(&self) -> bool {
        self.record.get(2) == Some(&Kind::ContactNote { password: true }.byte())
    }

    /// `ctx`, if the record can be read.
    pub(super) fn context(&self, network: Network) -> Option<[u8; 32]> {
        self.read(network).ok().map(|opening| opening.ctx)
    }

    /// The parts, `ctx` and `kem_hash` (8.7, steps 1 and 2).
    fn read(&self, network: Network) -> Result<Opening<'_>, OpenError> {
        let scripts: Vec<&[u8]> = self.recipients.iter().map(Vec::as_slice).collect();
        let parts = contact_note_parts(&self.record, &scripts).map_err(OpenError::CannotRead)?;
        let ctx = context(parts.kind, network, &self.first_input, &scripts)
            .ok_or(OpenError::CannotRead(CannotRead::WrongRecipients))?;
        let kem_hash = kem_hash(parts.entries.iter().map(|e| e.ciphertext));
        Ok(Opening {
            parts,
            network,
            ctx,
            kem_hash,
        })
    }
}

/// A private note that the notebook itself wrote: input 0 of its transaction spends an own
/// coin (4.4). Outside this module only [`Self::of`] makes one, so that a foreign note
/// never makes Argon2 run for [`open_sent_note`].
///
/// ```
/// use notes_core::note_format::contact_note::{open_sent_note, SentNote, SentNoteKey};
/// fn open(note: &SentNote, key: &SentNoteKey) {
///     let _ = open_sent_note(note, key, None);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use notes_core::note_format::contact_note::{open_sent_note, SealedNote, SentNoteKey};
/// fn open(note: &SealedNote, key: &SentNoteKey) {
///     let _ = open_sent_note(note, key, None);
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentNote(pub(super) SealedNote);

impl SentNote {
    /// `None` as for [`SealedNote::of`], and for a note of somebody else.
    /// [`BuildError::MissingTransaction`] if it cannot be told whose it is. That input 0 is
    /// signed (9.2) is not looked at here.
    pub fn of(tx: &ParsedTx, facts: &Facts<'_>) -> Result<Option<Self>, BuildError> {
        let Some(note) = SealedNote::of(tx) else {
            return Ok(None);
        };
        Ok(facts.is_own_transaction(tx)?.then_some(SentNote(note)))
    }
}

/// A note that is being opened.
struct Opening<'a> {
    parts: ContactNoteParts<'a>,
    network: Network,
    ctx: [u8; 32],
    kem_hash: [u8; 32],
}

impl Opening<'_> {
    /// `K`, if `shared` is the secret that the entry of recipient `index` was sealed with
    /// (8.7, step 3).
    fn note_key(&self, index: usize, shared: &SharedSecret) -> Option<Zeroizing<[u8; 32]>> {
        let bind = Bind::new(&self.ctx, &self.kem_hash, index)?;
        bind.open(shared, self.parts.entries.get(index)?.wrap)
    }

    /// Steps 4 to 6. `k` is `K`.
    fn open(&self, k: &[u8; 32], password: Option<&str>) -> Result<Content, OpenError> {
        let password_key = match &self.parts.block {
            Some(block) => {
                let password = password
                    .filter(|p| !p.is_empty())
                    .ok_or(OpenError::PasswordNeeded)?;
                Some(block.key(password).ok_or(OpenError::OutOfMemory)?)
            }
            None => None,
        };
        let password_key = password_key.as_deref();
        if !same(
            &*commitment(k, password_key, &self.ctx),
            self.parts.commitment,
        ) {
            return Err(match self.parts.block {
                Some(_) => OpenError::WrongPassword,
                None => OpenError::CannotRead(CannotRead::Body),
            });
        }
        let body_key = body_key(k, password_key, &self.ctx);
        let aad = [&self.ctx, self.parts.head].concat();
        let inner = open_aad(&body_key, &aad, self.parts.sealed)
            .map(Zeroizing::new)
            .map_err(|_| OpenError::CannotRead(CannotRead::Body))?;
        let password = self.parts.block.is_some();
        Content::read(inner, self.network, self.parts.entries.len(), password)
            .map_err(OpenError::CannotRead)
    }
}

/// Opens a received note (8.7) with the cards of the notebook, in the order of
/// [`numbers_to_try`]. `own_records` is the number of own card records (3.3). `is_mine`
/// says whether a script is one of the receive addresses of the notebook, not only of
/// its mailboxes (4.4).
///
/// Up to 256 key pairs are made, and each is tried on every own output: up to 256 times
/// the own outputs decapsulations, 16,384 for a note with 64 of them. There is no cap, so
/// not on the thread that draws the screen. A password for a note without one is not
/// looked at, and Argon2 runs only when a key fits.
pub fn open_received_note(
    note: &SealedNote,
    cards: &AllCardKeys,
    own_records: usize,
    is_mine: &dyn Fn(&[u8]) -> bool,
    password: Option<&str>,
) -> Result<ReceivedNote, OpenError> {
    count_open_received_note(note, cards, own_records, is_mine, password, &mut 0)
}

/// [`open_received_note`]. `tries` goes up by one for each card tried on an own output, whatever
/// comes of it: for a caller that limits its work.
pub fn count_open_received_note(
    note: &SealedNote,
    cards: &AllCardKeys,
    own_records: usize,
    is_mine: &dyn Fn(&[u8]) -> bool,
    password: Option<&str>,
    tries: &mut usize,
) -> Result<ReceivedNote, OpenError> {
    let numbers = numbers_to_try(own_records);
    try_numbers(note, cards, numbers, is_mine, password, tries)
}

/// [`count_open_received_note`] with the card numbers to try.
pub(super) fn try_numbers(
    note: &SealedNote,
    cards: &AllCardKeys,
    numbers: impl IntoIterator<Item = u8>,
    is_mine: &dyn Fn(&[u8]) -> bool,
    password: Option<&str>,
    tries: &mut usize,
) -> Result<ReceivedNote, OpenError> {
    let opening = note.read(cards.network())?;
    let mine = |i: &usize| is_mine(&note.recipients[*i]);
    let mine: Vec<usize> = (0..note.recipients.len()).filter(mine).collect();
    if mine.is_empty() {
        return Err(OpenError::NoKeyFits);
    }
    for number in numbers {
        // Has no keys with a chance of 1 in 2^127. Then there is no such card either.
        let Ok(keys) = cards.of_card(number) else {
            continue;
        };
        if let Some((index, k)) = fitting(&opening, &mine, &keys, tries) {
            let content = opening.open(&k, password)?;
            return Ok(ReceivedNote {
                content,
                receiver: Receiver::new(number, index, &keys),
                ctx: opening.ctx,
                commitment: *opening.parts.commitment,
            });
        }
    }
    Err(OpenError::NoKeyFits)
}

/// The first of `mine` that `keys` open, with its `K`.
fn fitting(
    opening: &Opening<'_>,
    mine: &[usize],
    keys: &CardKeys,
    tries: &mut usize,
) -> Option<(usize, Zeroizing<[u8; 32]>)> {
    let receive = keys.receive.expand();
    mine.iter().find_map(|index| {
        *tries += 1;
        let shared = receive.decaps(opening.parts.entries[*index].ciphertext)?;
        Some((*index, opening.note_key(*index, &shared)?))
    })
}

/// Opens a note that the notebook itself wrote (8.7, last paragraph). It does not say who
/// the recipients were, only their addresses.
///
/// With the key of another notebook, and for a note whose entries are damaged, this is
/// [`OpenError::CannotRead`], or [`OpenError::WrongPassword`] if the note has a password.
pub fn open_sent_note(
    SentNote(note): &SentNote,
    key: &SentNoteKey,
    password: Option<&str>,
) -> Result<Content, OpenError> {
    let opening = note.read(key.network)?;
    let k = key.note_key(&opening.ctx, &opening.kem_hash);
    opening.open(&k, password)
}

/// `bind_i`: the place of one wrap (8.6, step 6).
struct Bind([u8; 65]);

impl Bind {
    fn new(ctx: &[u8; 32], kem_hash: &[u8; 32], index: usize) -> Option<Self> {
        let mut bind = [0; 65];
        bind[..32].copy_from_slice(ctx);
        bind[32..64].copy_from_slice(kem_hash);
        bind[64] = index.try_into().ok()?;
        Some(Bind(bind))
    }

    fn key(&self, shared: &SharedSecret) -> Zeroizing<[u8; 32]> {
        kdf("wrap", &[&**shared], &[&self.0])
    }

    /// `wrap_i`. The nonce is zero, because the key seals this one value only.
    fn seal(&self, shared: &SharedSecret, k: &[u8; 32]) -> Option<Vec<u8>> {
        let key = self.key(shared);
        let mut wrap = seal_with_nonce_aad(&key, &self.0, &[0; NONCE_LEN], k).ok()?;
        wrap.drain(..NONCE_LEN);
        Some(wrap)
    }

    /// `K`, if the tag is right.
    fn open(&self, shared: &SharedSecret, wrap: &[u8; WRAP_LEN]) -> Option<Zeroizing<[u8; 32]>> {
        let sealed = [&[0; NONCE_LEN][..], wrap].concat();
        let plain = Zeroizing::new(open_aad(&self.key(shared), &self.0, &sealed).ok()?);
        let mut k = Zeroizing::new([0; 32]);
        k.copy_from_slice(plain.get(..32)?);
        Some(k)
    }
}

fn kem_hash<'a>(ciphertexts: impl Iterator<Item = &'a [u8; CIPHERTEXT_LEN]>) -> [u8; 32] {
    let mut hash = Sha256::new();
    for ciphertext in ciphertexts {
        hash.update(ciphertext);
    }
    hash.finalize().into()
}

/// Seals `text` into a whole record of kind `02`, or `82` with a password, for the
/// holders of `to` in this order. The transaction pays their mailboxes in the same order,
/// so only [`super::build::Draft::contact_note`] calls this.
pub(super) fn seal_contact_note(
    key: &SentNoteKey,
    first_input: &Outpoint,
    to: &[&Card],
    from: &SenderCard<'_>,
    text: &str,
    password: Option<(&str, PwCost)>,
) -> Result<Vec<u8>, SealError> {
    let password = with_costs(password)?;
    seal_with(key, first_input, to, from, text, password, random_bytes)
}

/// [`seal_contact_note`] for one recipient, with the key for later notes to it in item
/// `03` (8.10).
pub(super) fn seal_setup_note(
    key: &SentNoteKey,
    first_input: &Outpoint,
    to: &Card,
    from: &SenderCard<'_>,
    text: &str,
) -> Result<Vec<u8>, SealError> {
    let from = from.with_pair_key(&key.pair_key(first_input, to));
    seal_contact_note(key, first_input, &[to], &from, text, None)
}

/// [`seal_contact_note`] with the costs and the source of random bytes as arguments.
/// `fill` is asked for the 32 bytes `fresh`, then for the salt.
pub(super) fn seal_with(
    key: &SentNoteKey,
    first_input: &Outpoint,
    to: &[&Card],
    from: &SenderCard<'_>,
    text: &str,
    password: Option<(&str, Costs)>,
    mut fill: impl FnMut(&mut [u8]) -> Result<(), SealError>,
) -> Result<Vec<u8>, SealError> {
    let too_long = SealError::Text(WriteError::TooLong);
    let text = Zeroizing::new(clean_text(text).map_err(SealError::Text)?);
    if password.is_some_and(|(password, _)| password.is_empty()) {
        return Err(SealError::EmptyPassword);
    }
    let networks = to.iter().map(|card| card.network()).chain([from.network]);
    if networks.into_iter().any(|network| network != key.network) {
        return Err(SealError::OtherNetwork);
    }
    let mailboxes: Vec<Vec<u8>> = to.iter().map(|card| card.mailbox_script()).collect();
    let twice = |i: usize| mailboxes[..i].contains(&mailboxes[i]);
    if to.is_empty() || to.len() > MAX_RECIPIENTS || (0..to.len()).any(twice) {
        return Err(SealError::Recipients);
    }
    let kind = Kind::ContactNote {
        password: password.is_some(),
    };
    let scripts: Vec<&[u8]> = mailboxes.iter().map(Vec::as_slice).collect();
    let ctx = context(kind, key.network, first_input, &scripts).ok_or(SealError::Recipients)?;

    // The proof keys stand where the tags will be, which need what is drawn (8.11).
    let proof_keys: Option<Vec<u8>> = from
        .proof
        .map(|_| to.iter().flat_map(|card| *card.proof_key()).collect());
    let plain = from.inner(proof_keys.as_deref(), &text);
    let head_len = HEADER_LEN
        + password.map_or(0, |_| PASSWORD_BLOCK_LEN)
        + 1
        + to.len() * (CIPHERTEXT_LEN + WRAP_LEN)
        + COMMITMENT_LEN;
    // A tag is shorter than a proof key.
    let inner_len = plain.len() - proof_keys.map_or(0, |_| to.len() * (X25519_LEN - TAG_LEN));
    if head_len + NONCE_LEN + inner_len + AEAD_TAG_LEN > MAX_PAYLOAD_BYTES {
        return Err(too_long);
    }

    let mut fresh = Zeroizing::new([0; 32]);
    fill(&mut *fresh)?;
    let receive_keys: Vec<&[u8; RECEIVE_KEY_LEN]> = to.iter().map(|c| c.receive_key()).collect();
    let draws = Draws::new(&key.secret, &fresh, &ctx, &receive_keys, &plain);
    let mut shared: Vec<SharedSecret> = Vec::with_capacity(to.len());
    let mut ciphertexts = Vec::with_capacity(to.len());
    for (i, receive_key) in (0u8..).zip(&receive_keys) {
        let sealed = encaps(receive_key, EncapsSeed::drawn(&draws, i));
        let (secret, ciphertext) = sealed.ok_or(SealError::Recipients)?;
        shared.push(secret);
        ciphertexts.push(ciphertext);
    }
    let kem_hash = kem_hash(ciphertexts.iter());
    let k = key.note_key(&ctx, &kem_hash);

    let mut record = Vec::with_capacity(head_len + NONCE_LEN + inner_len + AEAD_TAG_LEN);
    record.extend_from_slice(&kind.header());
    let mut password_key = None;
    if let Some((password, costs)) = password {
        let mut salt = [0; SALT_LEN];
        fill(&mut salt)?;
        let block = PasswordBlock { salt, costs };
        record.extend_from_slice(&block.to_bytes());
        password_key = Some(block.key(password).ok_or(SealError::OutOfMemory)?);
    }
    let password_key = password_key.as_deref();
    record.push(to.len().try_into().map_err(|_| SealError::Recipients)?);
    for (i, (secret, ciphertext)) in shared.iter().zip(&ciphertexts).enumerate() {
        let bind = Bind::new(&ctx, &kem_hash, i).ok_or(SealError::Recipients)?;
        record.extend_from_slice(ciphertext);
        record.extend_from_slice(&bind.seal(secret, &k).ok_or(too_long)?);
    }
    let commitment = commitment(&k, password_key, &ctx);
    record.extend_from_slice(&*commitment);

    let inner = match from.proof {
        Some(proof) => {
            let tagged = Tagged {
                sender_card: &from.hash,
                ctx: &ctx,
                commitment: &commitment,
                rest: &[&from.items, &[0], text.as_bytes()],
            };
            let mut tags = Zeroizing::new(Vec::with_capacity(to.len() * TAG_LEN));
            for card in to {
                let keys = RecipientKeys {
                    receive: *card.receive_key(),
                    proof: *card.proof_key(),
                };
                let tag = tagged.tag(proof, card.proof_key(), &keys);
                tags.extend_from_slice(&*tag.ok_or(SealError::Recipients)?);
            }
            from.inner(Some(&tags), &text)
        }
        None => plain.clone(),
    };
    let aad = [&ctx, record.as_slice()].concat();
    let body_key = body_key(&k, password_key, &ctx);
    let sealed = seal_with_nonce_aad(&body_key, &aad, &draws.nonce(), &inner);
    record.extend_from_slice(&sealed.map_err(|_| too_long)?);

    let note = SealedNote {
        first_input: *first_input,
        recipients: mailboxes,
        record,
    };
    check_sealed(&note, key, &shared, &inner, password.map(|(p, _)| p))?;
    Ok(note.record)
}

/// The check of the finished record (8.6, step 10), from its bytes: every wrap opens with
/// the secret that is still held and gives `K`, and the sender can open the note.
pub(super) fn check_sealed(
    note: &SealedNote,
    key: &SentNoteKey,
    shared: &[SharedSecret],
    inner: &[u8],
    password: Option<&str>,
) -> Result<(), SealError> {
    let opening = note.read(key.network).map_err(|_| SealError::Check)?;
    let k = key.note_key(&opening.ctx, &opening.kem_hash);
    let gives_k = |(i, secret)| {
        opening
            .note_key(i, secret)
            .is_some_and(|got| same(&*got, &*k))
    };
    if shared.len() != opening.parts.entries.len() || !shared.iter().enumerate().all(gives_k) {
        return Err(SealError::Check);
    }
    match opening.open(&k, password) {
        Ok(content) if *content.inner == inner => Ok(()),
        Err(OpenError::OutOfMemory) => Err(SealError::OutOfMemory),
        _ => Err(SealError::Check),
    }
}

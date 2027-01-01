//! The contacts of one phrase on one network: a file of [`Files`].
//!
//! It decides for whom a private note is sealed and who counts as compared, so it is
//! authenticated as a whole like a book: with the [`BookKey`] of notebook 0, and the kind
//! `nbk-cards`, which no book has.
//!
//! An OLDER copy of the file passes: it was right once, and nothing in it or beside it says that a
//! newer one was written. Whoever can write to the folder of this app can put one back. Then the
//! contacts are those of that day. Somebody who was removed is there again. A card that was replaced
//! since is in use, and counts as compared if it did then. What was found later is forgotten: that a
//! next card was not accepted, that a chain is over, and that a card is not in its transaction. The next
//! refresh finds these again, if the server shows them. Nobody gets in who was never accepted, and no card that the owner never had.
//!
//! Each contact is written with its cards and its [`Trust`], all contacts in one write: one is
//! wrong without the other. Before that, the reader of the next start reads those bytes.
//!
//! A file that cannot be read is set aside, and then nobody is a contact: no part of it is used.

use std::collections::{BTreeMap, BTreeSet};

use notes_core::note_format::card::CardHash;
use notes_core::note_format::contact::PlacedCard;
use notes_core::Network;
use serde::{Deserialize, Serialize};

use super::{frame_of, open_frame_of, Bad, Files, Read, Slot, StoreError};
use crate::identity::KeyMaterial;
use crate::notebook_cards::{Asks, For, Late, Trust};
use crate::notebook_keys::BookKey;
use crate::notebook_state::{Contact, HeldCard};
use crate::Error;

pub const CONTACTS_VERSION: u64 = 1;
/// In characters, as a card can have at most 32 bytes of a name.
pub const MAX_CONTACT_NAME: usize = 40;

const MARK: &str = "graffito-contacts ";
const KIND: &str = "nbk-cards";

/// What authenticates the file. Wiped on drop, never saved. No `Debug`, no `Clone`.
pub struct ContactsKey(Box<BookKey>);

impl ContactsKey {
    pub fn from_key(material: &KeyMaterial, network: Network) -> Result<Self, Error> {
        Ok(ContactsKey(Box::new(BookKey::from_key(material, network, 0)?)))
    }
}

/// Everybody whose card was accepted, and what the owner said of the own cards. No `Debug`.
#[derive(Clone, Default)]
pub struct Contacts {
    all: Vec<Contact>,
    names: BTreeMap<u32, String>,
    /// No number is given twice, also not after a contact was removed.
    next: u32,
    /// Own cards that a restore found, and of which the owner said "It is my card".
    mine: BTreeSet<CardHash>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    network: String,
    phrase: String,
    next: u32,
    contacts: Vec<SavedContact>,
    mine: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedContact {
    number: u32,
    name: String,
    cards: Vec<SavedCard>,
    trust: Trust,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedCard {
    /// The card file of `notes_core::note_format::hand_over`, in hex.
    card: String,
    by_hand: bool,
}

/// On one line, without spaces at its ends and not too long. `None`: that cannot be a name.
pub fn clean_contact_name(typed: &str) -> Option<String> {
    let name = typed.trim();
    // Also what turns the direction of a text around: a name could then read like another one.
    let hidden = |c: char| c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let good = !name.is_empty() && name.chars().count() <= MAX_CONTACT_NAME && !name.contains(hidden);
    good.then(|| name.to_owned())
}

impl Contacts {
    /// In the order in which they were added, all of them: an engine that judges a card against
    /// fewer would not see who has it.
    pub fn all(&self) -> &[Contact] {
        &self.all
    }

    pub fn get(&self, number: u32) -> Option<&Contact> {
        self.all.iter().find(|contact| contact.number == number)
    }

    pub fn name(&self, number: u32) -> Option<&str> {
        self.names.get(&number).map(String::as_str)
    }

    /// For [`For::NewContact`].
    pub fn next_number(&self) -> u32 {
        self.next
    }

    /// The owner accepted this card, under this name. `compared`: and said that all eight words
    /// match. Nothing changes after an error.
    pub fn accept(&mut self, asks: Asks, name: &str, compared: bool) -> Result<u32, Late> {
        let (For::Contact(number) | For::NewContact(number)) = asks.whose();
        let (card, name) = (asks.card_hash(), clean_contact_name(name).ok_or(Late)?);
        let mut all = self.all.clone();
        asks.by_hand(&mut all)?;
        let contact = all.iter_mut().find(|contact| contact.number == number).ok_or(Late)?;
        if compared {
            contact.code_was_compared(&card)?;
        }
        self.all = all;
        self.names.insert(number, name);
        self.next = self.next.max(number.checked_add(1).ok_or(Late)?);
        Ok(number)
    }

    /// `card`: the one whose words the owner saw.
    pub fn code_was_compared(&mut self, number: u32, card: &CardHash) -> Result<(), Late> {
        self.all.iter_mut().find(|contact| contact.number == number).ok_or(Late)?.code_was_compared(card)
    }

    pub fn rename(&mut self, number: u32, name: &str) -> Result<(), Late> {
        let there = self.names.get_mut(&number).ok_or(Late)?;
        *there = clean_contact_name(name).ok_or(Late)?;
        Ok(())
    }

    pub fn remove(&mut self, number: u32) {
        self.all.retain(|contact| contact.number != number);
        self.names.remove(&number);
    }

    /// What a refresh or a look at a card changes: cards and trust, never who is there.
    pub fn change<R>(&mut self, change: impl FnOnce(&mut [Contact]) -> Result<R, Late>) -> Result<R, Late> {
        let mut all = self.all.clone();
        let done = change(&mut all)?;
        self.all = all;
        Ok(done)
    }

    /// The own cards that a restore found and the owner called theirs.
    pub fn mine(&self) -> &BTreeSet<CardHash> {
        &self.mine
    }

    pub fn set_mine(&mut self, card: CardHash) {
        self.mine.insert(card);
    }

    fn saved(&self, network: Network, phrase: &str) -> Saved {
        let contact = |contact: &Contact| SavedContact {
            number: contact.number,
            name: self.names.get(&contact.number).cloned().unwrap_or_default(),
            cards: contact
                .cards
                .iter()
                .map(|held| SavedCard { card: hex::encode(held.card.to_file()), by_hand: held.by_hand })
                .collect(),
            trust: contact.trust.clone(),
        };
        Saved {
            network: network.as_str().into(),
            phrase: phrase.into(),
            next: self.next,
            contacts: self.all.iter().map(contact).collect(),
            mine: self.mine.iter().map(hex::encode).collect(),
        }
    }

    fn to_json(&self, network: Network, phrase: &str) -> Result<String, StoreError> {
        serde_json::to_string(&self.saved(network, phrase)).map_err(|_| StoreError::Refused("the contacts cannot be saved"))
    }

    fn from_json(text: &str, network: Network, phrase: &str) -> Option<Self> {
        let saved: Saved = serde_json::from_str(text).ok()?;
        if (saved.network.as_str(), saved.phrase.as_str()) != (network.as_str(), phrase) {
            return None;
        }
        let mut contacts = Contacts { next: saved.next, ..Contacts::default() };
        for contact in saved.contacts {
            let read = |saved: &SavedCard| {
                let card = PlacedCard::from_file(&hex::decode(&saved.card).ok()?, network).ok()?;
                Some(HeldCard { card, by_hand: saved.by_hand })
            };
            let cards = contact.cards.iter().map(read).collect::<Option<Vec<_>>>()?;
            // The name that a clean one gives, or none that this app would have written.
            let name = clean_contact_name(&contact.name).filter(|name| *name == contact.name)?;
            let is_new = contacts.names.insert(contact.number, name).is_none();
            if cards.is_empty() || contact.number >= saved.next || !is_new {
                return None;
            }
            contacts.all.push(Contact { number: contact.number, cards, trust: contact.trust });
        }
        for card in saved.mine {
            contacts.mine.insert(hex::decode(card).ok()?.try_into().ok()?);
        }
        Some(contacts)
    }

    /// Whether both would be the same file.
    pub fn is_same(&self, other: &Contacts) -> bool {
        let text = |of: &Contacts| of.to_json(Network::Mainnet, "").ok();
        text(self) == text(other)
    }
}

impl Files {
    pub fn read_contacts(&self, key: &ContactsKey) -> Result<Read<Contacts>, StoreError> {
        self.is_key(key)?;
        self.read(self.slot(KIND, None), |bytes| {
            let (version, body) = open_frame_of(MARK, KIND, &key.0, bytes).ok_or(Bad::Unreadable)?;
            if version > CONTACTS_VERSION {
                return Err(Bad::Newer);
            }
            Contacts::from_json(body, self.network, &self.phrase).ok_or(Bad::Unreadable)
        })
    }

    pub fn write_contacts(&self, key: &ContactsKey, slot: &mut Slot<Contacts>, contacts: &Contacts) -> Result<(), StoreError> {
        self.is_key(key)?;
        if slot.path != self.slot::<Contacts>(KIND, None).path {
            return Err(StoreError::Refused("not the file of these contacts"));
        }
        let body = contacts.to_json(self.network, &self.phrase)?;
        let again = Contacts::from_json(&body, self.network, &self.phrase);
        if again.is_none_or(|again| !again.is_same(contacts)) {
            return Err(StoreError::Refused("these contacts could not be read again"));
        }
        self.write(slot, &frame_of(MARK, KIND, &key.0, CONTACTS_VERSION, &body))
    }

    fn is_key(&self, key: &ContactsKey) -> Result<(), StoreError> {
        let ours = key.0.is_of(self.network, &self.phrase);
        ours.then_some(()).ok_or(StoreError::Refused("the contacts of another phrase or network"))
    }
}

#[cfg(test)]
#[path = "notebook_contacts_tests.rs"]
mod tests;

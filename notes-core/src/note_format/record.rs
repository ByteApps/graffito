//! Record headers (6.1) and the records that are complete without keys
//! (6.2, 6.3).

use super::read::CannotRead;

/// The first byte of a record. It never occurs in UTF-8.
pub const MARKER: u8 = 0xff;
/// The record version this module reads and writes.
pub const RECORD_VERSION: u8 = 1;
/// Marker, version, kind.
pub const HEADER_LEN: usize = 3;
/// The end of a notebook (6.3): a header and nothing else.
pub const END_RECORD: [u8; HEADER_LEN] = Kind::End.header();
/// A payment that keeps the chain (4.6): a header and nothing else.
pub const PAYMENT_RECORD: [u8; HEADER_LEN] = Kind::Payment.header();

/// Bit 7 of the kind byte: a password block follows.
const PASSWORD: u8 = 0x80;
/// Header and 32 bytes: a card hash or a card pointer.
const HASH_RECORD_LEN: usize = HEADER_LEN + 32;

/// The kinds of 6.1 that this version knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    SelfNote {
        password: bool,
    },
    ContactNote {
        password: bool,
    },
    /// A note under a pair key (8.10).
    PairNote {
        password: bool,
    },
    Card,
    CardPointer,
    CardHash,
    End,
    Payment,
}

impl Kind {
    pub const fn byte(self) -> u8 {
        match self {
            Kind::SelfNote { password: false } => 0x01,
            Kind::SelfNote { password: true } => 0x01 | PASSWORD,
            Kind::ContactNote { password: false } => 0x02,
            Kind::ContactNote { password: true } => 0x02 | PASSWORD,
            Kind::PairNote { password: false } => 0x05,
            Kind::PairNote { password: true } => 0x05 | PASSWORD,
            Kind::Card => 0x03,
            Kind::CardPointer => 0x04,
            Kind::CardHash => 0x06,
            Kind::End => 0x07,
            Kind::Payment => 0x08,
        }
    }

    pub const fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0x01 => Kind::SelfNote { password: false },
            0x81 => Kind::SelfNote { password: true },
            0x02 => Kind::ContactNote { password: false },
            0x82 => Kind::ContactNote { password: true },
            0x05 => Kind::PairNote { password: false },
            0x85 => Kind::PairNote { password: true },
            0x03 => Kind::Card,
            0x04 => Kind::CardPointer,
            0x06 => Kind::CardHash,
            0x07 => Kind::End,
            0x08 => Kind::Payment,
            _ => return None,
        })
    }

    /// The first three bytes of a record of this kind.
    pub const fn header(self) -> [u8; HEADER_LEN] {
        [MARKER, RECORD_VERSION, self.byte()]
    }

    /// The kind of a record, from its header (6.4, step 3 and the first part
    /// of step 4).
    pub fn of_record(record: &[u8]) -> Result<Self, CannotRead> {
        match *record {
            [MARKER, version, ..] if version != RECORD_VERSION => {
                Err(CannotRead::OtherVersion(version))
            }
            [MARKER, _, kind, ..] => Kind::from_byte(kind).ok_or(CannotRead::UnknownKind(kind)),
            _ => Err(CannotRead::Damaged),
        }
    }
}

/// The record that may follow a public text (6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trailer {
    /// The transaction that carries the sender's card, in internal byte order.
    /// A hint that proves nothing.
    CardPointer([u8; 32]),
    CardHash([u8; 32]),
}

impl Trailer {
    pub fn to_bytes(self) -> [u8; HASH_RECORD_LEN] {
        let (kind, value) = match self {
            Trailer::CardPointer(txid) => (Kind::CardPointer, txid),
            Trailer::CardHash(hash) => (Kind::CardHash, hash),
        };
        let mut record = [0; HASH_RECORD_LEN];
        record[..HEADER_LEN].copy_from_slice(&kind.header());
        record[HEADER_LEN..].copy_from_slice(&value);
        record
    }
}

//! Coins of a notebook: which one may be input 0 of a transaction with data
//! outputs (4.2), where a chain stands (9.7), and which coins stay (4.6).
//!
//! Nothing here asks a server. What the chain says comes in, and what is
//! missing is an error, never a guess.

use super::build::{emptied, FeeRate};
use super::kdf::tagged_hash;
use super::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use super::read::Note;
use super::record::Trailer;
use super::shape::{classify, passes_on_to, Class};
use super::BuildError;

/// How many steps [`as_input_0`] goes back at a time (4.2).
pub const STEPS_BACK: usize = 200;
/// The receive chain of a notebook: mailboxes and top-ups (3.1).
const RECEIVE: u32 = 0;

/// Where in the notebook's account an address lies: `…/chain/index` (3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub chain: u32,
    pub index: u32,
}

/// An unspent coin of the notebook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coin {
    pub outpoint: Outpoint,
    pub sats: u64,
    pub place: Place,
    /// Whether the transaction that made it is in a block.
    pub confirmed: bool,
}

/// The contact cards of a notebook, which decide what a mailbox is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cards {
    /// The notebook has no BIP-32 master (3.1): no cards, no mailboxes.
    Never,
    /// The number of the card that is made next. Mailboxes of later cards count
    /// already.
    Next(u8),
    /// Card 255 is made, and no other can follow.
    AllMade,
}

impl Cards {
    /// Whether coins at this place are coins of a mailbox (4.6): every even
    /// receive index, also that of a card not made yet.
    pub fn is_mailbox(self, place: Place) -> bool {
        self != Cards::Never && place.chain == RECEIVE && place.index.is_multiple_of(2)
    }

    /// Whether the emptying step before the next card spends this coin.
    pub(super) fn empties_now(self, place: Place) -> bool {
        matches!(self, Cards::Next(card) if place.index <= 2 * u32::from(card))
            && self.is_mailbox(place)
    }
}

/// What the chain and the app's own records say. Transactions are the ones
/// fetched for an id, or a stored copy.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    /// The transaction with this id. `None`: it could not be fetched.
    pub transaction: &'a dyn Fn(&Txid) -> Option<&'a ParsedTx>,
    /// Whether a script is an address of the notebook, of either chain.
    pub is_own: &'a dyn Fn(&[u8]) -> bool,
    /// The hashes of the cards this app made and recorded itself (7.6). Only cards
    /// that pass 7.4: the walk back takes a card for good when its hash is here.
    pub cards_written: &'a [[u8; 32]],
    /// Steps for which an earlier walk ended well.
    pub checked: &'a [Txid],
}

impl<'a> Facts<'a> {
    fn fetch(&self, spent: &Outpoint) -> Result<&'a ParsedTx, BuildError> {
        let (txid, _) = split_outpoint(spent);
        let tx = (self.transaction)(&txid).ok_or(BuildError::MissingTransaction(txid))?;
        // Also false for a transaction with another id than the one asked for.
        tx.output_at(spent)
            .map(|_| tx)
            .ok_or(BuildError::NotThatTransaction)
    }

    /// Whether input 0 spends a coin of the notebook (4.4).
    fn is_own_transaction(&self, tx: &ParsedTx) -> Result<bool, BuildError> {
        let spent = &tx.inputs()[0].spends;
        let output = self.fetch(spent)?.output_at(spent);
        Ok(output.is_some_and(|o| (self.is_own)(&o.script_pubkey)))
    }

    fn wrote_the_card_of(&self, tx: &ParsedTx) -> bool {
        // A card is not checked here (7.4): one whose hash is in the list is the card
        // this app made, byte for byte, and that one passed.
        let hash = match classify(tx) {
            Class::Step { note, .. } => match note {
                Note::CardHash(hash) => hash,
                Note::Public {
                    trailer: Some(Trailer::CardHash(hash)),
                    ..
                } => hash,
                Note::UncheckedCard(card) => {
                    tagged_hash("card-hash", &[&card, &tx.inputs()[0].spends])
                }
                _ => return false,
            },
            _ => return false,
        };
        self.cards_written.contains(&hash)
    }
}

/// What a coin of the notebook does as input 0 of a transaction with data
/// outputs (4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsInput0 {
    StartsAChain,
    Continues,
    /// It is the change of somebody else's step, or of own steps that lead back to
    /// one. It MUST NOT be input 0.
    NotAllowed,
    /// No answer within the steps, and nothing is written before there is one. Ask
    /// for this coin next: `NotAllowed` there is the answer here too, and both other
    /// answers mean [`AsInput0::Continues`] here. Keep a good answer in
    /// [`Facts::checked`].
    AskNext(Outpoint),
}

/// Goes back from `coin` over own steps, at most `steps` (4.2, "The walk back").
/// [`STEPS_BACK`] is the number for a caller.
pub fn as_input_0(
    coin: &Outpoint,
    facts: &Facts<'_>,
    steps: usize,
) -> Result<AsInput0, BuildError> {
    let mut at = *coin;
    let mut answer = AsInput0::StartsAChain;
    for _ in 0..steps {
        let made_by = facts.fetch(&at)?;
        if passes_on_to(made_by) != Some(at) {
            return Ok(answer);
        }
        // Before the app's own lists: a stranger can copy a card hash.
        if !facts.is_own_transaction(made_by)? {
            return Ok(AsInput0::NotAllowed);
        }
        answer = AsInput0::Continues;
        if facts.checked.contains(&made_by.txid()) || facts.wrote_the_card_of(made_by) {
            return Ok(answer);
        }
        at = made_by.inputs()[0].spends;
    }
    Ok(AsInput0::AskNext(at))
}

/// A transaction that is said to spend a coin.
#[derive(Debug, Clone, Copy)]
pub struct Spend<'a> {
    pub tx: &'a ParsedTx,
    /// Whether the input that spends the coin passes 9.2. If not, the spend is
    /// left out, as if it had not been named.
    pub signed: bool,
    pub confirmed: bool,
}

/// Where a chain stands (9.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainState {
    /// The newest coin of the chain.
    Open(Outpoint),
    Ended,
    /// The newest coin was spent by what is no step, or not as input 0.
    Broken,
    /// The last change does not pay the notebook.
    PassedOn,
}

/// Follows an own chain from one of its steps to the end (9.7), over waiting
/// transactions too. `spends` are all known spends of a coin; `None` means that
/// the source gave no answer, which is not the same as no spend.
///
/// Two spends in blocks contradict each other. For two that wait and none in a
/// block the format has no rule, so that is an error as well. A transaction that
/// the app replaced itself is therefore left out by the caller.
pub fn newest_coin<'a>(
    step: &'a ParsedTx,
    is_own: &dyn Fn(&[u8]) -> bool,
    spends: &dyn Fn(&Outpoint) -> Option<Vec<Spend<'a>>>,
) -> Result<ChainState, BuildError> {
    let mut tx = step;
    let mut class = classify(tx);
    if !class.is_step() {
        return Err(BuildError::NotAStep);
    }
    loop {
        let change = match class {
            Class::Step { change, .. } => change,
            Class::End { .. } => return Ok(ChainState::Ended),
            Class::Payment | Class::NotANote => return Ok(ChainState::Broken),
        };
        let coin = tx.outpoint(change).ok_or(BuildError::NotThatTransaction)?;
        if !is_own(&tx.outputs()[change].script_pubkey) {
            return Ok(ChainState::PassedOn);
        }
        let mut found = spends(&coin).ok_or(BuildError::NoAnswer)?;
        found.retain(|s| s.signed);
        if found.iter().any(|s| s.confirmed) {
            found.retain(|s| s.confirmed);
        }
        tx = match found.as_slice() {
            [] => return Ok(ChainState::Open(coin)),
            [one] => one.tx,
            _ => return Err(BuildError::SeveralSpends),
        };
        match tx.inputs().iter().position(|i| i.spends == coin) {
            Some(0) => class = classify(tx),
            Some(_) => return Ok(ChainState::Broken),
            None => return Err(BuildError::NotThatTransaction),
        }
    }
}

/// Whether the notebook has a chain that goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenChain {
    /// Its newest coin. Of two open chains, the one of 9.7.
    At(Outpoint),
    /// The app looked and there is none.
    None,
}

/// A coin that may be input 0 of a transaction with data outputs. Only
/// [`note_input`] and [`end_input`] make one, after the checks of 4.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstInput {
    pub(super) coin: Coin,
    continues: bool,
}

impl FirstInput {
    /// Input 0 of a step that was made already, for its replacement only.
    pub(super) fn of_own_step(coin: Coin) -> Self {
        FirstInput {
            coin,
            continues: false,
        }
    }

    #[cfg(test)]
    pub(super) fn for_test(coin: Coin, continues: bool) -> Self {
        FirstInput { coin, continues }
    }

    pub fn coin(&self) -> &Coin {
        &self.coin
    }

    /// Whether it goes on with a chain. Otherwise it starts one.
    pub fn continues(&self) -> bool {
        self.continues
    }
}

/// What a note starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteInput {
    Use(FirstInput),
    /// No coin may be input 0. This one becomes free when it is paid to the
    /// notebook first, with [`super::build::pay_to_notebook`].
    PayToNotebookFirst(Coin),
    /// All coins are coins of mailboxes: first [`super::build::empty_mailboxes`],
    /// then the next card.
    EmptyMailboxFirst,
    /// The coins lie on mailboxes and cannot be moved now.
    AddMoneyFirst,
    NoCoin,
}

/// The coin for input 0 of a note or of a payment with the record (4.2). `coins`
/// are all coins of the notebook; the fee rate says whether those of mailboxes
/// can be moved.
pub fn note_input(
    chain: OpenChain,
    coins: &[Coin],
    cards: Cards,
    fee_rate: FeeRate,
    facts: &Facts<'_>,
) -> Result<NoteInput, BuildError> {
    all_different(coins)?;
    if let OpenChain::At(newest) = chain {
        let coin = find(coins, &newest)?;
        return match as_input_0(&newest, facts, STEPS_BACK)? {
            AsInput0::Continues => Ok(NoteInput::Use(FirstInput {
                coin,
                continues: true,
            })),
            AsInput0::AskNext(coin) => Err(BuildError::AskNext(coin)),
            AsInput0::StartsAChain | AsInput0::NotAllowed => Err(BuildError::NotAnOwnChain),
        };
    }
    let mut free: Vec<Coin> = coins.to_vec();
    free.retain(|c| !cards.is_mailbox(c.place));
    if free.is_empty() && !coins.is_empty() {
        let moves = emptied(coins, cards, fee_rate)?.is_some();
        return Ok(if moves {
            NoteInput::EmptyMailboxFirst
        } else {
            NoteInput::AddMoneyFirst
        });
    }
    largest_first(&mut free);
    // Every coin is asked for before one is taken: a missing fact about any of
    // them stops the choice.
    let mut allowed = None;
    for coin in &free {
        match as_input_0(&coin.outpoint, facts, STEPS_BACK)? {
            AsInput0::StartsAChain => allowed.get_or_insert(FirstInput {
                coin: *coin,
                continues: false,
            }),
            AsInput0::NotAllowed => continue,
            // Not spent, so its chain is open, against what the caller said.
            AsInput0::Continues => return Err(BuildError::ChainIsOpen(coin.outpoint)),
            AsInput0::AskNext(coin) => return Err(BuildError::AskNext(coin)),
        };
    }
    Ok(match (allowed, free.first()) {
        (Some(first), _) => NoteInput::Use(first),
        (None, Some(largest)) => NoteInput::PayToNotebookFirst(*largest),
        (None, None) => NoteInput::NoCoin,
    })
}

/// The coin for input 0 of the end (6.3). As [`note_input`], but all money
/// leaves, so with nothing else a coin of a mailbox may stand first.
pub fn end_input(
    chain: OpenChain,
    coins: &[Coin],
    cards: Cards,
    fee_rate: FeeRate,
    facts: &Facts<'_>,
) -> Result<NoteInput, BuildError> {
    match note_input(chain, coins, cards, fee_rate, facts)? {
        NoteInput::EmptyMailboxFirst | NoteInput::AddMoneyFirst => {
            note_input(chain, coins, Cards::Never, fee_rate, facts)
        }
        found => Ok(found),
    }
}

/// The order of 4.2 and 4.6: the largest first, equal ones by the bytes of the
/// outpoint.
pub(super) fn largest_first(coins: &mut [Coin]) {
    coins.sort_unstable_by(|a, b| b.sats.cmp(&a.sats).then(a.outpoint.cmp(&b.outpoint)));
}

pub(super) fn find(coins: &[Coin], outpoint: &Outpoint) -> Result<Coin, BuildError> {
    let coin = coins.iter().find(|c| c.outpoint == *outpoint);
    coin.copied().ok_or(BuildError::UnknownCoin)
}

pub(super) fn all_different(coins: &[Coin]) -> Result<(), BuildError> {
    let mut seen = std::collections::HashSet::new();
    if coins.iter().all(|c| seen.insert(c.outpoint)) {
        Ok(())
    } else {
        Err(BuildError::SameCoinTwice)
    }
}

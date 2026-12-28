//! Coins of a notebook: which one may be input 0 of a transaction with data
//! outputs (4.2), where a chain stands (9.7), and which coins stay (4.6).
//!
//! Nothing here asks a server. What the chain says comes in, and what is
//! missing is an error, never a guess.

use super::build::{emptying, FeeRate};
use super::card_record::WrittenCards;
use super::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use super::shape::{classify, passes_on_to, Class};
use super::signed::Signed;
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

impl Place {
    /// Whether strangers are given such an address. All others get the notebook's own
    /// change and what it moves.
    pub(super) fn is_received(self) -> bool {
        self.chain == RECEIVE
    }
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
        self != Cards::Never && place.is_received() && place.index.is_multiple_of(2)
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
    /// The cards this app made and recorded itself (7.6).
    pub cards_written: &'a WrittenCards,
    /// Steps for which an earlier walk ended well.
    pub checked: &'a [Txid],
    /// Steps for which one ended badly: their change is [`AsInput0::NotAllowed`].
    /// Without them a coin with a long walk would stop every choice.
    pub not_allowed: &'a [Txid],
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
    pub(super) fn is_own_transaction(&self, tx: &ParsedTx) -> Result<bool, BuildError> {
        let spent = &tx.inputs()[0].spends;
        let output = self.fetch(spent)?.output_at(spent);
        Ok(output.is_some_and(|o| (self.is_own)(&o.script_pubkey)))
    }

    /// The steps behind input 0, from the one whose change `coin` is back to the one that
    /// spends `origin`, which carries the card with that origin (7.2). `None` if they do
    /// not lead there or one is missing: then `coin` is not known to go on with the chain
    /// of that card.
    ///
    /// Without an origin: as far back as they lead.
    pub(super) fn steps_since(
        &self,
        origin: Option<&Outpoint>,
        coin: &Outpoint,
    ) -> Option<Vec<Txid>> {
        let mut steps = Vec::new();
        let mut at = *coin;
        while let Ok(tx) = self.fetch(&at) {
            if passes_on_to(tx) != Some(at) {
                break;
            }
            steps.push(tx.txid());
            at = tx.inputs()[0].spends;
            if origin == Some(&at) {
                return Some(steps);
            }
        }
        origin.is_none().then_some(steps)
    }

    /// Whether somebody else can still replace the payment of this coin: it is not in a
    /// block, and an input 0 that is no coin of the notebook made it.
    pub(super) fn waits_on_others(&self, coin: &Coin) -> Result<bool, BuildError> {
        if coin.confirmed {
            return Ok(false);
        }
        Ok(!self.is_own_transaction(self.fetch(&coin.outpoint)?)?)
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
    /// answers mean [`AsInput0::Continues`] here. Keep the answer for the transaction
    /// that made the coin asked for first, in [`Facts::checked`] or
    /// [`Facts::not_allowed`]: one kept for a step further back is not reached again.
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
        if facts.not_allowed.contains(&made_by.txid()) {
            return Ok(AsInput0::NotAllowed);
        }
        answer = AsInput0::Continues;
        if facts.checked.contains(&made_by.txid()) || facts.cards_written.wrote_the_card_of(made_by)
        {
            return Ok(answer);
        }
        at = made_by.inputs()[0].spends;
    }
    Ok(AsInput0::AskNext(at))
}

/// A transaction that is said to spend a coin. One that does not pass 9.2 at the input
/// that spends the coin is left out, as if it had not been named.
#[derive(Debug, Clone, Copy)]
pub struct Spend<'a> {
    pub tx: &'a Signed,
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
/// Two spends in blocks contradict each other, and so do two that wait with none in
/// a block: [`BuildError::SeveralSpends`], and no answer until one is in a block. A
/// transaction that the app replaced itself is left out by the caller.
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
        if found.iter().any(|s| s.confirmed) {
            found.retain(|s| s.confirmed);
        }
        tx = match found.as_slice() {
            [] => return Ok(ChainState::Open(coin)),
            [one] if *one.tx.spends() != coin => return Err(BuildError::NotThatTransaction),
            [one] => {
                if one.tx.input() != 0 {
                    return Ok(ChainState::Broken);
                }
                one.tx.tx()
            }
            _ => return Err(BuildError::SeveralSpends),
        };
        class = classify(tx);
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
/// [`note_input`] and [`replacement_input`] make one, after the checks of 4.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstInput {
    pub(super) coin: Coin,
    continues: bool,
    waits_on_others: bool,
}

impl FirstInput {
    #[cfg(test)]
    pub(super) fn for_test(coin: Coin, continues: bool) -> Self {
        FirstInput {
            coin,
            continues,
            waits_on_others: false,
        }
    }

    pub fn coin(&self) -> &Coin {
        &self.coin
    }

    /// Whether it goes on with a chain. Otherwise it starts one.
    pub fn continues(&self) -> bool {
        self.continues
    }

    /// Whether the coin waits on a payment of somebody else, who can replace it: then
    /// the note is gone too. There was no other coin.
    ///
    /// This looks at the coin's own transaction only. A coin that a waiting transaction
    /// of the notebook made can still rest on somebody else's payment. So the app warns
    /// whenever [`Self::coin`] is not in a block, and more strongly if this is true.
    pub fn waits_on_others(&self) -> bool {
        self.waits_on_others
    }
}

/// Input 0 of an end (6.3), from [`end_input`]. All money leaves with it, so it
/// may be a coin of a mailbox. That is why no note takes it. This compiles:
///
/// ```
/// use notes_core::note_format::{
///     build::Draft, coins::FirstInput, own_cards::OwnCard, self_note::SelfNoteKey,
/// };
/// fn note(first: FirstInput, card: &OwnCard, key: &SelfNoteKey) {
///     let _ = Draft::card_hash(first, card);
///     let _ = Draft::card(first, card);
///     let _ = Draft::public(first, vec![], "Hi", None);
///     let _ = Draft::self_note(first, key, "Hi", None);
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{build::Draft, coins::LastInput, own_cards::OwnCard};
/// fn note(first: LastInput, card: &OwnCard) {
///     let _ = Draft::card_hash(first, card);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{build::Draft, coins::LastInput, own_cards::OwnCard};
/// fn note(first: LastInput, card: &OwnCard) {
///     let _ = Draft::card(first, card);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{build::Draft, coins::LastInput};
/// fn note(first: LastInput) {
///     let _ = Draft::public(first, vec![], "Hi", None);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{build::Draft, coins::LastInput, self_note::SelfNoteKey};
/// fn note(first: LastInput, key: &SelfNoteKey) {
///     let _ = Draft::self_note(first, key, "Hi", None);
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastInput(FirstInput);

impl LastInput {
    #[cfg(test)]
    pub(super) fn for_test(coin: Coin, continues: bool) -> Self {
        LastInput(FirstInput::for_test(coin, continues))
    }

    pub fn coin(&self) -> &Coin {
        self.0.coin()
    }

    /// Whether it is the newest coin of an open chain.
    pub fn continues(&self) -> bool {
        self.0.continues()
    }

    /// As [`FirstInput::waits_on_others`].
    pub fn waits_on_others(&self) -> bool {
        self.0.waits_on_others()
    }
}

/// What an end starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndInput {
    Use(LastInput),
    /// As [`NoteInput::PayToNotebookFirst`].
    PayToNotebookFirst(Coin),
    NoCoin,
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
    /// The coins lie on mailboxes and cannot be moved now: too small, not in a block
    /// yet, or of a later card.
    AddMoneyFirst,
    NoCoin,
}

/// The coin for input 0 of a note or of a payment with the record (4.2). `coins`
/// are all coins of the notebook; the fee rate says whether those of mailboxes
/// can be moved. A coin that waits on somebody else starts a chain only if no other
/// can.
pub fn note_input(
    chain: OpenChain,
    coins: &[Coin],
    cards: Cards,
    fee_rate: FeeRate,
    facts: &Facts<'_>,
) -> Result<NoteInput, BuildError> {
    all_different(coins)?;
    if let OpenChain::At(newest) = chain {
        return own_newest(&newest, coins, facts).map(NoteInput::Use);
    }
    let mut free: Vec<Coin> = coins.to_vec();
    free.retain(|c| !cards.is_mailbox(c.place));
    if free.is_empty() && !coins.is_empty() {
        let (moved, _) = emptying(coins, cards, fee_rate)?;
        if moved.is_empty() {
            return Ok(NoteInput::AddMoneyFirst);
        }
        none_continues(moved.iter().flatten(), facts)?;
        return Ok(NoteInput::EmptyMailboxFirst);
    }
    largest_first(&mut free);
    let (mut sure, mut unsure) = (Vec::new(), Vec::new());
    for coin in free {
        if facts.waits_on_others(&coin)? {
            unsure.push(coin);
        } else {
            sure.push(coin);
        }
    }
    let sure_ones = sure.len();
    let free = [sure, unsure].concat();
    // Every coin is asked for before one is taken: a missing fact about any of
    // them stops the choice.
    let mut allowed = None;
    for (i, coin) in free.iter().enumerate() {
        if starts_a_chain(coin, facts)? {
            allowed.get_or_insert(FirstInput {
                coin: *coin,
                continues: false,
                waits_on_others: i >= sure_ones,
            });
        }
    }
    Ok(match (allowed, free.first()) {
        (Some(first), _) => NoteInput::Use(first),
        (None, Some(largest)) => NoteInput::PayToNotebookFirst(*largest),
        (None, None) => NoteInput::NoCoin,
    })
}

/// [`as_input_0`] with an answer, or an error that names the held coin.
fn answered(coin: &Outpoint, facts: &Facts<'_>) -> Result<AsInput0, BuildError> {
    match as_input_0(coin, facts, STEPS_BACK)? {
        AsInput0::AskNext(next) => Err(BuildError::AskNext { coin: *coin, next }),
        answer => Ok(answer),
    }
}

/// What was named as the newest coin, if it goes on with an own chain.
fn own_newest(
    newest: &Outpoint,
    coins: &[Coin],
    facts: &Facts<'_>,
) -> Result<FirstInput, BuildError> {
    let coin = find(coins, newest)?;
    match answered(newest, facts)? {
        AsInput0::Continues => Ok(FirstInput {
            coin,
            continues: true,
            waits_on_others: false,
        }),
        _ => Err(BuildError::NotAnOwnChain),
    }
}

/// Whether a coin may start a chain, when the caller says that none is open.
fn starts_a_chain(coin: &Coin, facts: &Facts<'_>) -> Result<bool, BuildError> {
    match answered(&coin.outpoint, facts)? {
        // Not spent, so its chain is open, against what the caller said.
        AsInput0::Continues => Err(BuildError::ChainIsOpen(coin.outpoint)),
        answer => Ok(answer == AsInput0::StartsAChain),
    }
}

/// The same for coins that are only spent: they may be any but the newest of a chain.
pub(super) fn none_continues<'c>(
    coins: impl IntoIterator<Item = &'c Coin>,
    facts: &Facts<'_>,
) -> Result<(), BuildError> {
    coins
        .into_iter()
        .try_for_each(|coin| starts_a_chain(coin, facts).map(|_| ()))
}

/// Input 0 of a waiting step of this app, for its replacement with
/// [`super::build::Draft::to_replace`]. The rules are those of [`note_input`], asked
/// again for the coin the step spent: it starts a chain or continues one.
///
/// `step` is the stored bytes of a transaction that this app signed, NEVER data of
/// a server: what is made from it is signed again, with its text and its recipients.
/// That it is the app's own cannot be seen here. [`BuildError::NotReplaceable`] if
/// its input 0 is no coin of the notebook or may not be input 0, also if it lies on
/// a mailbox and starts a chain. The newest coin of a chain may lie on one
/// (another wallet can put it there), and 4.1 wants it as input 0 all the same.
pub fn replacement_input(
    step: &ParsedTx,
    coins: &[Coin],
    cards: Cards,
    facts: &Facts<'_>,
) -> Result<FirstInput, BuildError> {
    let coin = find(coins, &step.inputs()[0].spends)?;
    let answer = answered(&coin.outpoint, facts)?;
    let allowed = match answer {
        AsInput0::Continues => true,
        AsInput0::StartsAChain => !cards.is_mailbox(coin.place),
        _ => false,
    };
    if !allowed || !facts.is_own_transaction(step)? {
        return Err(BuildError::NotReplaceable);
    }
    Ok(FirstInput {
        coin,
        continues: answer == AsInput0::Continues,
        waits_on_others: facts.waits_on_others(&coin)?,
    })
}

/// The chain that a payment must not break (4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PaymentChain {
    /// There is no open chain.
    None,
    /// An open chain that nobody can follow: its newest coin is spent without a
    /// record.
    WithoutCard(FirstInput),
    WithCard(FirstInput),
}

/// Holds what the caller says of the chain (9.7) against the coins that the payment
/// may take: none of them continues a chain if there is none.
pub(super) fn payment_chain<'c>(
    chain: OpenChain,
    has_card: bool,
    coins: &[Coin],
    may_take: impl Iterator<Item = &'c Coin>,
    facts: &Facts<'_>,
) -> Result<PaymentChain, BuildError> {
    if let OpenChain::At(newest) = chain {
        let first = own_newest(&newest, coins, facts)?;
        return Ok(if has_card {
            PaymentChain::WithCard(first)
        } else {
            PaymentChain::WithoutCard(first)
        });
    }
    none_continues(may_take, facts)?;
    Ok(PaymentChain::None)
}

/// The coin for input 0 of the end (6.3). As [`note_input`], but all money leaves: if
/// that gives no coin to use at once, or one that waits on somebody else, a coin of a
/// mailbox may stand first as well. With many coins,
/// [`super::build::join_before_end`] comes next, then this again.
pub fn end_input(
    chain: OpenChain,
    coins: &[Coin],
    cards: Cards,
    fee_rate: FeeRate,
    facts: &Facts<'_>,
) -> Result<EndInput, BuildError> {
    let is_sure = |found: &NoteInput| matches!(found, NoteInput::Use(f) if !f.waits_on_others);
    let mut found = note_input(chain, coins, cards, fee_rate, facts)?;
    if !is_sure(&found) {
        let any = note_input(chain, coins, Cards::Never, fee_rate, facts)?;
        let has_coin = matches!(found, NoteInput::Use(_) | NoteInput::PayToNotebookFirst(_));
        if is_sure(&any) || !has_coin {
            found = any;
        }
    }
    Ok(match found {
        NoteInput::Use(first) => EndInput::Use(LastInput(first)),
        NoteInput::PayToNotebookFirst(coin) => EndInput::PayToNotebookFirst(coin),
        // Without cards there is no mailbox, so the first two do not come back.
        NoteInput::EmptyMailboxFirst | NoteInput::AddMoneyFirst | NoteInput::NoCoin => {
            EndInput::NoCoin
        }
    })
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

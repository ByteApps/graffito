//! User-facing wording for the status and error lines that both front ends
//! (the Slint app and the native apps) show from the shared shell. One place,
//! no dependencies, so the fixture builds the same text the real code does.

pub mod notebooks;
pub mod notebooks_cards;
pub mod notebooks_write;

/// Group digits with thousands separators: 4603 -> "4,603".
pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c as char);
    }
    out
}

/// `ui.status` when a tap needs the seed and it is not in memory.
pub const UNLOCK_NEEDED: &str = "Unlock needed";

/// The reason the system prompt gives when a tap needs the seed.
pub const UNLOCK_REASON: &str = "Unlock your wallet";

/// `ui.status` on Welcome after the wallet was erased: empty when both keys are
/// gone, else which one is not known to be.
pub fn erase_incomplete(seed_gone: bool, quantum_gone: bool) -> &'static str {
    match (seed_gone, quantum_gone) {
        (true, true) => "",
        (false, true) => "Your wallet key could not be deleted. It may still be saved on this device.",
        (true, false) => "Your quantum key could not be deleted. It may still be saved on this device, and a new wallet would use it. You can remove it in Quantum keys.",
        (false, false) => "Your wallet key and your quantum key could not be deleted. They may still be saved on this device.",
    }
}

/// After those, or alone: the backup record was left where it is, because the saved key
/// did not open for the look before the erase, or is not the one the record is for.
pub const ERASE_LEFT_BACKUP: &str = "Graffito couldn't check your saved key, so if this phone's Google backup holds a copy of it, that copy was left there.";

/// Behind both, or alone: a file with the notes of this wallet is left, or the folder could
/// not be read. They have the text of private notes.
pub const NOTE_FILES_LEFT: &str = "Graffito could not make sure that your saved notes are deleted. Their text may still be saved on this device.";

/// Behind all of them, or alone: a file of the new notebooks is left, or the folder could
/// not be read, and then it is not known whether there was one.
pub const NOTEBOOK_FILES_LEFT: &str = "Graffito could not make sure that all notebook files are deleted. Some may still be saved on this device.";

/// All that an erase left, or may have left.
#[derive(Clone, Copy, Default)]
pub struct ErasedLeft {
    pub seed: bool,
    pub quantum: bool,
    /// [`ERASE_LEFT_BACKUP`]
    pub backup: bool,
    /// [`NOTE_FILES_LEFT`]
    pub notes: bool,
    /// [`NOTEBOOK_FILES_LEFT`]
    pub notebooks: bool,
}

impl ErasedLeft {
    /// Every one of them, one text behind the other. Empty when everything is gone.
    pub fn said(self) -> String {
        let ErasedLeft { seed, quantum, backup, notes, notebooks } = self;
        let mut lines = vec![erase_incomplete(!seed, !quantum)];
        lines.extend(backup.then_some(ERASE_LEFT_BACKUP));
        lines.extend(notes.then_some(NOTE_FILES_LEFT));
        lines.extend(notebooks.then_some(NOTEBOOK_FILES_LEFT));
        lines.retain(|line| !line.is_empty());
        lines.join(" ")
    }
}

/// Whether `status` is what [`ErasedLeft::said`] says when something is left.
pub fn is_erase_incomplete(status: &str) -> bool {
    let left = |n: u8| ErasedLeft { seed: n & 1 != 0, quantum: n & 2 != 0, backup: n & 4 != 0, notes: n & 8 != 0, notebooks: n & 16 != 0 };
    !status.is_empty() && (0..32).any(|n| left(n).said() == status)
}

/// The same about the quantum key, once a new wallet is open.
pub const QUANTUM_KEY_LEFT: &str = "The quantum key of the wallet you erased could not be deleted. It may still be saved on this device, and this wallet would use it. You can remove it in Quantum keys.";

/// Quantum keys, after a Remove that did not work.
pub const QUANTUM_KEY_NOT_REMOVED: &str = "Your quantum key could not be removed. It may still be saved on this device. Try again.";

/// `ui.status` while that prompt is up; the tap goes on after it.
pub const UNLOCK_WAITING: &str = "Unlock your wallet to continue";

/// `ui.status` when the prompt was cancelled, or the user left the screen.
pub const UNLOCK_CANCELLED: &str = "Not unlocked, so nothing was changed.";

/// The reason the system prompt gives before "Ask to unlock" is turned off.
pub const ASK_TO_UNLOCK_OFF_REASON: &str = "Turn off asking to unlock";

/// `ui.status` when that prompt was not passed.
pub const ASK_TO_UNLOCK_KEPT: &str = "Not confirmed, so Graffito still asks to unlock.";

/// `ui.status` when the choice could not be written.
pub const ASK_TO_UNLOCK_UNSAVED: &str = "Could not save this setting, so nothing was changed.";

/// The system prompt's reason before a new key replaces the saved one.
pub const REPLACE_KEY_REASON: &str = "Replace your saved key";

/// The system prompt's reason before Settings erases the wallet.
pub const ERASE_KEYS_REASON: &str = "Remove your keys";

/// That check was not passed, or not taken any more: nothing was written.
pub const KEY_NOT_REPLACED: &str = "Not confirmed, so your saved key was not replaced.";

/// The check before an erase was not passed: nothing was deleted.
pub const KEYS_NOT_ERASED: &str = "Not confirmed, so your keys were not removed.";

/// The system prompt's reasons before the saved quantum key is replaced or
/// removed.
pub const REPLACE_QUANTUM_REASON: &str = "Replace your quantum key";
pub const REMOVE_QUANTUM_REASON: &str = "Remove your quantum key";

/// That check was not passed, or not taken any more: the quantum key stays.
pub const QUANTUM_REPLACE_NOT_CONFIRMED: &str = "Not confirmed, so your quantum key was not replaced.";
pub const QUANTUM_REMOVE_NOT_CONFIRMED: &str = "Not confirmed, so your quantum key was not removed.";

/// A new key without an answer to "Replace the saved key?", whether or not the
/// saved one can still be opened.
pub const SAVED_KEY_STAYS: &str = "Not saved: this phone still has its old key. Try again to replace it.";

/// The import screen's notice when Paste found no text.
pub const IMPORT_CLIPBOARD_EMPTY: &str = "Nothing to paste. Copy your recovery phrase or key first.";

/// The import screen's notice when the chosen file could not be read. The
/// error's own text is not shown.
pub const IMPORT_FILE_UNREADABLE: &str = "Couldn't read that file.";

/// The import screen's notice when a key scan read a QR code that holds no key
/// text (empty, or binary that is not a compact SeedQR). The field keeps what it
/// had; nothing scanned is written into it.
pub const IMPORT_SCAN_UNREADABLE: &str = "That QR code doesn't hold a key.";

/// The dice screen, dice only: one number comes up too often.
pub const DICE_ONE_NUMBER: &str = "One number is coming up more than 30% of the time — if that's a real die, keep rolling.";

/// The dice screen, dice only: the rolls hold a repeat or a run.
pub const DICE_PATTERN: &str = "Your rolls contain a repeat or a run. Real dice sometimes do this. If you tapped without rolling, start over.";

/// The question before an import of a published example phrase.
pub const IMPORT_PUBLISHED_TITLE: &str = "This phrase is public";
pub const IMPORT_PUBLISHED_TEXT: &str = "It is a published example. Anyone can read its notes and take its funds, usually within seconds.";

/// The question before an import of a phrase with many repeated words.
pub const IMPORT_REPEATED_TITLE: &str = "Many repeated words";
pub const IMPORT_REPEATED_TEXT: &str = "A phrase made by an app rarely repeats words this often. If you made it up or someone gave it to you, do not use it.";

/// `ui.status` when the key store has no key for the open wallet.
pub const UNLOCK_NO_KEY: &str = "Could not unlock: no saved key was found.";

/// `ui.status` when the saved key is not the open wallet's.
pub const UNLOCK_OTHER_WALLET: &str = "Could not unlock: the saved key belongs to another wallet.";

/// `ui.status` when the saved key could not be read for a tap, at launch or from
/// Welcome's door. It says nothing about whether the key is still there.
pub const SAVED_KEY_UNREAD: &str = "Could not unlock: your saved key could not be read. Try again.";

/// The same for Settings, Private keys.
pub const SAVED_KEY_UNREAD_REVEAL: &str = "Your saved key could not be read, so it can't be shown. Try again.";

/// Settings, Private keys, when there is no saved key (a session from `APP_KEY`).
pub const NO_KEY_TO_REVEAL: &str = "No saved key was found on this device, so there is nothing to show.";

/// Settings, Private keys, when the saved key was read and its forms could not
/// be made from it. The error may hold key text, so nobody gets it.
pub const KEY_NOT_SHOWN: &str = "Your saved key was read, but it can't be shown.";

/// `ui.status` when the saved key was read, at launch or from Welcome's door,
/// and no wallet opens from it.
pub const SAVED_KEY_UNUSABLE: &str =
    "Could not unlock: your saved key was read, but it can't be used. You can import your recovery phrase or key instead.";

/// Any other place that opens a wallet, notebook or account from a key, when
/// that fails. The error may hold key text, so nobody gets it.
pub const KEY_NOT_OPENED: &str = "Your key could not be opened. Try again.";

/// Speed up of a transaction that several notebooks signed, when the key is an
/// account public key.
pub const WATCH_ONLY_NO_SPEED_UP: &str = "Your key is watch-only, so it can't speed up this transaction.";

/// Settings, when the open key does not fit the network that was chosen.
pub const NETWORK_NOT_CHANGED: &str = "Your key can't be used on that network, so the network was not changed.";

/// The end of the quiz and Confirm on the import screen, when the new key could
/// not be written to the key store. What the store holds then is not known: a
/// late step may have failed, and the next launch then recovers the key.
pub const KEY_NOT_SAVED: &str = "Saving your key did not finish, so it may or may not be saved. Try again.";

/// [`KEY_NOT_SAVED`], when the key store refused because the phone is locked.
pub const KEY_NOT_SAVED_LOCKED: &str =
    "Your key could not be saved because the phone is locked. Unlock your phone, then try again.";

/// `ui.status` when the key could not be written again for the iCloud switch.
/// The write may have stopped half way, so neither state is claimed.
pub const ICLOUD_BACKUP_FAILED: &str = "Changing the iCloud backup did not finish, so it may be on or off now. Make sure you have your recovery phrase or key backup, then try again.";

/// The same, when the key store refused because the phone is locked.
pub const ICLOUD_BACKUP_LOCKED: &str =
    "The iCloud backup could not be changed because the phone is locked. Unlock your phone, then try again.";

/// `ui.status` when Sign needs the imported quantum key and cannot read it.
pub const QUANTUM_KEY_UNREAD: &str = "Could not read your quantum key, so nothing was signed.";

/// The same, and Compose's explanation, for a key that was there before and is
/// not found any more. The next Sign goes on without it.
pub const QUANTUM_KEY_GONE: &str = "Your quantum key is no longer saved on this device, so nothing was signed. If you sign again, the note goes without quantum protection.";

/// The same, and Compose's explanation, for a key that can never be opened again.
pub const QUANTUM_KEY_LOST: &str = "Your saved quantum key can no longer be opened. Remove it in Quantum keys, or turn quantum protection off for this note.";

/// The Compose card, and the key's own line in Quantum keys, for such a key.
pub const QUANTUM_KEY_LOST_CARD: &str = "Quantum key can't be opened";

/// Quantum keys, for such a key.
pub const QUANTUM_KEY_LOST_REMOVE: &str = "Your saved quantum key can no longer be opened. You can remove it here.";

/// Quantum keys, when the saved key could not be read.
pub const QUANTUM_KEY_UNREAD_REPLACE: &str = "Could not read your saved quantum key. A new one would replace it.";

/// Quantum keys, when the text to import is no key that can be used. What the
/// parser says about it is not shown.
pub const QUANTUM_KEY_NOT_A_KEY: &str = "This isn't a quantum key Graffito can read.";

/// Quantum keys, when Paste found no text.
pub const QUANTUM_KEY_CLIPBOARD_EMPTY: &str = "Nothing to paste. Copy your quantum key first.";

/// Quantum keys, and a contact's quantum key, when the chosen file could not be
/// read. The error's own text is not shown.
pub const QUANTUM_KEY_FILE_UNREADABLE: &str = "That file could not be read. Choose another file.";

/// Quantum keys, when a new key could not be written to the key store.
pub const QUANTUM_KEY_NOT_SAVED: &str = "Your quantum key could not be saved. Try again.";

/// [`QUANTUM_KEY_NOT_SAVED`], when the key store refused because the phone is locked.
pub const QUANTUM_KEY_NOT_SAVED_LOCKED: &str =
    "Your quantum key could not be saved because the phone is locked. Unlock your phone, then try again.";

/// `ui.status` while a tap on Sign waits for the imported quantum key.
pub const QUANTUM_KEY_READING: &str = "Reading your quantum key…";

/// Compose, card and explanation, while it is not known whether there is one.
pub const QUANTUM_KEY_CHECKING: &str = "Checking your quantum key…";

/// What losing the quantum key means for a note that uses it. A wallet made from
/// a single key has no recovery phrase, so both are named.
macro_rules! quantum_loss {
    () => {
        "If you lose your quantum key and its backup, you can't read this note, even with your recovery phrase or wallet key."
    };
}

/// The explanation while it is not known, when protection is on.
pub const QUANTUM_KEY_CHECKING_ON: &str = concat!("Checking your quantum key… ", quantum_loss!());

/// The explanation when protection is off and nothing was asked: nothing is
/// being checked then.
pub const QUANTUM_KEY_CHECKED_WHEN_ON: &str = "Your quantum key is checked when you turn this on.";

/// The explanation when protection is off and the key is there or could not be
/// read: this note does not depend on it.
pub const QUANTUM_KEY_NOT_USED: &str = "This note doesn't use your quantum key.";

/// The Compose card when the key store gave no answer that can be trusted.
pub const QUANTUM_KEY_UNREAD_CARD: &str = "Quantum key couldn't be read";

/// Its explanation.
pub const QUANTUM_KEY_UNREAD_RETRY: &str = concat!("Couldn't read your quantum key. It is tried again when you sign. ", quantum_loss!());

/// The explanation when the key is in memory.
pub const QUANTUM_KEY_READY: &str = quantum_loss!();

/// Its explanation, when the key is saved and not read yet.
pub const QUANTUM_KEY_SAVED: &str = concat!("Your quantum key is saved. It is read when you sign. ", quantum_loss!());

/// `ui.status` when the prompt for the saved key was cancelled or not answered,
/// at launch or from Welcome's door. Only for a key that was found before the
/// prompt, or was read and then dropped because the app was away.
pub const NOT_UNLOCKED: &str = "Not unlocked. Your key is still saved on this device.";

/// `ui.status` when a create arrives while the boot check of the saved wallet
/// has not answered (Welcome is greyed out then; the tap is refused, not held).
pub const BOOT_CHECK_PENDING_STATUS: &str = "Still checking for a saved key. Try again in a moment.";

/// `ui.status` when a Welcome action arrives while Welcome is busy with an
/// accepted one (a restore's keychain read): refused and answered, never held.
pub const WELCOME_BUSY_STATUS: &str = "Still working on the last step. Try again in a moment.";

/// `ui.status` when a send of all funds finds no coins.
pub const NOTHING_TO_SEND: &str = "There are no coins to send. Add funds, or refresh the Wallet tab.";

/// `ui.status` when combining across notebooks finds fewer than two coins.
pub const COMBINE_NEEDS_TWO_WALLET: &str = "Combining needs at least 2 coins in your notebooks. Refresh, or add funds first.";

/// The same for one notebook.
pub const COMBINE_NEEDS_TWO_NOTEBOOK: &str = "Combining needs at least 2 coins in this notebook. Refresh, or add funds first.";

/// The same for the spending wallet.
pub const COMBINE_NEEDS_TWO_SPENDING: &str = "Combining needs at least 2 coins in your spending wallet. Refresh, or add funds first.";

/// The cost line of a send whose fee an external wallet without coins would
/// pay. Android knows by the start, "balance ", that the send cannot work.
pub const EXTERNAL_WALLET_EMPTY: &str = "balance of the external wallet is 0 sats. Add funds to it or choose another one.";

/// `ui.status` after the notebooks' coins were combined, when the open
/// notebook's file could not be read again: the list shows it as it was.
pub const COMBINED_NOT_REFRESHED: &str =
    "The transaction that combines your coins was sent, but the list could not be refreshed.";

/// `ui.status` while a notebook or wallet scan runs.
pub const SYNCING: &str = "syncing…";

/// The same for the spending wallet.
pub const SCANNING_SPENDING: &str = "scanning spending wallet…";

/// `ui.status` after a scan that found nothing new.
pub const UP_TO_DATE: &str = "Up to date";

/// `ui.status` after a failed scan, on the screens with a refresh button.
pub const SYNC_FAILED: &str = "couldn't reach the network — tap refresh to retry";

/// The same on Settings, which has no refresh button.
pub const SYNC_FAILED_SETTINGS: &str = "Couldn't reach the network. Check your connection or your node in Settings.";

/// The same after a scan of the spending wallet that went well: nothing.
pub const SPENDING_SCANNED: &str = "";

const SPENDING_SCAN_FAILED: &str = "Couldn't update your spending wallet: ";

/// A new contact while the list holds [`crate::app::CONTACTS_CAP`]. The list on screen is one network's, the limit counts them all.
pub const CONTACTS_FULL: &str = "Your contacts are full: 100 across all networks. Remove one first.";

/// Sign while no coin is chosen.
pub const NO_COINS_SELECTED: &str = "no coins selected";

/// Sign with an external wallet, after a rescan found none of the chosen coins.
pub const CHOSEN_COINS_GONE: &str = "The coins you chose are gone. Choose coins in Pay from.";

/// Compose and Sign, when the chosen coins are from two external wallets: one
/// file is signed by one wallet.
pub const ONE_EXTERNAL_WALLET: &str = "Only one external wallet can pay for a note. Choose coins from only one of them.";

/// Compose and Sign with an external wallet, when coins of the notebook or the
/// spending wallet are chosen too.
pub const EXTERNAL_COINS_ONLY: &str = "Coins outside the external wallet are chosen too. To sign with that wallet, choose only its coins in Pay from.";

/// Compose and Sign, when the note does not fit in one transaction.
pub const NOTE_TOO_LARGE: &str = "Note too large to broadcast";

/// Sign with an external wallet, when Change names a place it cannot pay.
pub const EXTERNAL_CHANGE: &str = "The change of an external wallet goes back to that wallet or to an address you enter. Choose one of the two in Change.";

/// Sign, when Change is set to a custom address and none is typed.
pub const CHANGE_ADDRESS_EMPTY: &str = "Enter the change address, or choose another place in Change.";

/// Sign with the notebook or the spending wallet alone, when Change names
/// another place than an address.
pub const OWN_CHANGE: &str = "The change goes back to the notebook or wallet that pays, or to an address you enter. Choose one of the two in Change.";

/// Sign of a watch-only notebook's note with a custom change address.
pub const WATCH_CHANGE: &str = "The change of a watch-only notebook goes back to that notebook. Choose it in Change.";

/// Sign of a note with a passphrase or quantum protection that anything but the
/// notebook alone pays for: another wallet, or the notebook together with one.
pub const LAYERS_NEED_NOTEBOOK: &str = "Pay only from the notebook to use a passphrase or quantum protection, or turn them off for this note.";

/// Compose and Sign, when the chosen coins of an external wallet are too few.
pub fn external_coins_short(sats: &str) -> String {
    format!("The chosen coins are {sats} sats short for this note. Choose more coins in Pay from.")
}

/// `ui.status` after a failed scan of the spending wallet; `why` is one of the
/// lines below, or the node's rescan message. No server text is shown.
pub fn spending_scan_failed(why: &str) -> String {
    format!("{SPENDING_SCAN_FAILED}{why}")
}

/// [`spending_scan_failed`] for a server that was not reached.
pub const SPENDING_OFFLINE: &str = "the server can't be reached. Check your connection or your node in Settings.";

/// The same for a Bitcoin node that refused the user name and password.
pub const SPENDING_LOGIN_REFUSED: &str = "the node didn't accept the user name and password. Check them in Settings.";

/// The same for a node address that does not parse.
pub const SPENDING_ADDRESS_INVALID: &str = "the node address isn't valid. Check it in Settings.";

/// The same for a server that answered with any other error.
pub const SPENDING_SERVER_ERROR: &str = "the server answered with an error. Try again later.";

/// The same for an error of another kind.
pub const SPENDING_NOT_FINISHED: &str = "the scan did not finish. Try again later.";

const NOTES_SCAN_FAILED: &str = "Couldn't refresh your notes: ";

/// `ui.status` after a scan of the notebooks that failed although the node
/// answered (it refused the login, or rescans its wallet); [`SYNC_FAILED`] is
/// for one not reached.
pub fn notes_scan_failed(why: &str) -> String {
    format!("{NOTES_SCAN_FAILED}{why}")
}

/// [`notes_scan_failed`] for a server that turns requests away for now. Nothing
/// retries by then. Settings has no refresh button, so none is named.
pub const NOTES_SERVER_BUSY: &str = "the server is busy. Wait a moment and try again.";

const APPLY_FAILED: &str = "Couldn't update your notes: ";

/// `ui.status` when a scan's results could not be used. `why` holds no URL or
/// login (`app::util::without_addresses`).
pub fn apply_failed(why: &str) -> String {
    format!("{APPLY_FAILED}{why}")
}

/// `ui.status` after a refresh without the seed in memory, when notes came in
/// that need it. It counts as a failure of the scan: it stays until a good one.
pub const NOTES_NEED_UNLOCK: &str = "Unlock needed to read new notes. Open their notebook.";

/// Whether `status` says that a scan runs or went well.
pub fn is_sync_progress(status: &str) -> bool {
    status == SYNCING || status == SCANNING_SPENDING || status.starts_with(UP_TO_DATE)
}

/// Whether `status` says that a scan failed.
pub fn is_sync_failure(status: &str) -> bool {
    status == SYNC_FAILED
        || status == SYNC_FAILED_SETTINGS
        || status.starts_with(SPENDING_SCAN_FAILED)
        || status.starts_with(NOTES_SCAN_FAILED)
        || status.starts_with(APPLY_FAILED)
        || status == NOTES_NEED_UNLOCK
}

/// Whether `status` says that a scan of the notebooks failed.
pub fn is_notes_sync_failure(status: &str) -> bool {
    is_sync_failure(status) && !status.starts_with(SPENDING_SCAN_FAILED)
}

/// Whether the scan that ends with `status` makes the failure `shown` out of
/// date: both are about the spending wallet, or both about notebooks.
pub fn ends_sync_failure(status: &str, shown: &str) -> bool {
    let shown_spending = shown.starts_with(SPENDING_SCAN_FAILED);
    is_sync_failure(shown)
        && ((status == SPENDING_SCANNED && shown_spending) || (status.starts_with(UP_TO_DATE) && !shown_spending))
}

/// `ui.status` after a scan: "Up to date · 1 note".
pub fn up_to_date(notes: usize) -> String {
    format!("{UP_TO_DATE} \u{b7} {} note{}", commas(notes as u64), if notes == 1 { "" } else { "s" })
}

/// Review's headline for combining `coins` coins held by `sources` notebooks
/// into the notebook called `dest`; `dest_is_source`: it holds some of them.
/// The privacy sentence appears only when the transaction ties two or more
/// addresses together.
pub fn combine_review(coins: usize, dest: &str, sources: usize, dest_is_source: bool) -> String {
    let head = format!("Combine {} coins into one in {dest}.", commas(coins as u64));
    match sources {
        0 | 1 if dest_is_source => head,
        0 | 1 => format!("{head} Their address becomes publicly linked to this notebook."),
        _ => format!("{head} Their addresses become publicly linked."),
    }
}

/// Toast when a front end asks to copy the recovery phrase, which is refused.
pub const PHRASE_NOT_COPIED: &str = "Write the recovery phrase on paper. It can't be copied.";

/// Node health: the node did not answer (the cause goes to the log, not here).
pub const NODE_UNREACHABLE: &str = "Couldn't reach the node. Check the address and that the node is running.";

/// The node address does not parse, so nothing was sent.
pub const NODE_ADDRESS_INVALID: &str = "The node address isn't valid.";

/// Node health: an Electrum server was reached, and answered with an error.
pub const SERVER_ANSWERED_ERROR: &str = "The server answered with an error. It may not support this app.";

/// Node health: the node answered but refused the RPC user name and password.
pub const NODE_CREDENTIALS_REJECTED: &str = "The node didn't accept this user name and password. Check them and try again.";

/// Node health: the node was changed, and the login of the old one was removed.
pub const NODE_NEEDS_ITS_OWN_LOGIN: &str = "This node needs its own login.";

/// Caveat on a working Bitcoin Core connection: no `txindex`.
pub const CAVEAT_NO_TXINDEX: &str = "Senders of notes from outside the app won't show. Turn on txindex on your node to fix this.";

/// Status of a working Bitcoin Core connection.
pub fn core_connected(tip_height: u64) -> String {
    format!("Connected \u{b7} block {}", commas(tip_height))
}

/// Status of a working Electrum connection. `server_version` is what the
/// server reports ("electrs/0.10.9", "electrs 0.10.9"); only the version
/// number is shown.
pub fn electrum_connected(server_version: &str, tip_height: u64) -> String {
    let v = server_version.split(['/', ' ']).filter(|p| !p.is_empty()).last().unwrap_or(server_version);
    format!("Connected \u{b7} Electrum server {v} \u{b7} block {}", commas(tip_height))
}

/// The node refused a broadcast because the fee is below its minimum.
pub const NODE_FEE_TOO_LOW: &str = "Your node turned this note down because the fee is too low. Go back and choose a higher fee.";

/// The same for a note that is saved but not sent, in the list that shows it.
/// Not every note can be sped up, so it names both ways out.
pub const NODE_FEE_TOO_LOW_SAVED: &str =
    "Your node turned this note down because the fee is too low. The note is saved. If it has Speed up, use that to raise the fee. If not, write it again with a higher fee.";

/// The same for "Send again" in Activity, which has no form to go back to.
pub fn node_fee_too_low_resend(is_note: bool) -> String {
    let (thing, again) = if is_note { ("note", "write it again") } else { ("transaction", "make it again") };
    format!("Your node turned this {thing} down because the fee is too low. If it has Speed up, use that to raise the fee. If not, {again} with a higher fee.")
}

/// The same for a "Speed up" whose new fee is still too low.
pub fn node_fee_too_low_speed_up(is_note: bool) -> String {
    let thing = if is_note { "note" } else { "transaction" };
    format!("Your node turned this {thing} down because the fee is too low. Use Speed up again with a higher fee.")
}

/// Review of a transaction signed on another device: the file names other
/// amounts or addresses for its coins than the transaction this app built.
pub const SIGNED_COINS_DIFFER: &str = "The coins in this signed file don't match the transaction you exported, so it can't be checked. Export the transaction again and sign that file.";

/// The same when the app itself has no amount for one of the coins.
pub const SIGNED_COIN_UNKNOWN: &str = "The amount of a coin in this transaction is missing, so its fee can't be shown. Make the transaction again.";

/// The sweep form's problem line for combining fewer than two coins. The
/// Android app knows a problem line by its start ("nothing to").
pub const COMBINE_NOTHING: &str = "nothing to combine — needs at least 2 coins";

/// A saved, unsent note whose coins another transaction has spent.
pub const NOTE_COINS_SPENT_SAVED: &str =
    "Its coins are already spent, so this note can't be sent. Write it again to publish it.";

/// Advice for a saved, unsent note when sending the same bytes again can work.
pub const NOTE_SAVED_SEND_AGAIN: &str = "The note is saved. Send it again from this list.";

/// Gift amount under the dust floor.
pub fn gift_below_dust(dust_sats: u64) -> String {
    let n = commas(dust_sats);
    format!("A gift must be at least {n} sats. Enter {n} or more.")
}

/// An address that does not parse for the active network.
pub fn invalid_address(network: &str) -> String {
    format!("This isn't a {network} address. Check it and try again.")
}

/// The phone's key store lost the key that wraps the saved wallet key (the
/// blob is still there but cannot be opened). Title of the persistent
/// key-lost card on Welcome (`OnboardingView::key_lost_title`), and the
/// status line of a reveal that hits the same state. Worded for every import
/// kind, not only recovery phrases. Step 0 of
/// plans/PLAN-graffito-android-keystore-hardening.md.
pub const KEYSTORE_KEY_LOST_TITLE: &str = "Your saved key can't be opened on this phone";

/// The key-lost card's explanation (`OnboardingView::key_lost_body`).
pub const KEYSTORE_KEY_LOST_BODY: &str = "Your phone's key store no longer has what unlocks your saved key. Restore it from your recovery phrase or key backup (WIF, xprv or hex). Nothing has been deleted. Restoring or creating a key replaces the saved key.";

/// The question before a create or an import while the saved key can no longer
/// be opened (`OnboardingView::key_lost_replace_warning`): the new key is saved
/// over the old wallet file. It can be the same key again, from its backup.
pub const KEYSTORE_KEY_LOST_REPLACE_WARNING: &str = "If you replace the saved key on this phone with a different one, the old key can only come back from its recovery phrase or key backup.";

/// The title of the confirmation before any create while a saved wallet is
/// on this phone (`OnboardingView::create_replace_title`), key-lost or not.
pub const SAVED_WALLET_REPLACE_TITLE: &str = "Replace the saved key?";

/// The confirmation's warning when this phone has a saved wallet that is not
/// known to be lost (`OnboardingView::create_replace_warning`): a relaunch
/// with auto-unlock off, or before the boot unlock has answered. A create or
/// an import saves its key over it.
pub const SAVED_WALLET_REPLACE_WARNING: &str = "This phone already has a saved key. If you replace it with a different one, the old key can only come back from its recovery phrase or key backup.";

/// `SettingsView::key_storage_line`, by the level Android reports for the
/// saved key. Worded as a report: the app does not verify it.
pub const KEY_STORAGE_STRONGBOX: &str = "This device reports the key is kept in its secure chip.";
pub const KEY_STORAGE_TEE: &str = "This device reports the key is kept in secure hardware.";
pub const KEY_STORAGE_UNKNOWN_SECURE: &str = "This device reports the key is kept in secure hardware.";

/// `SettingsView::{key_warning_title, key_warning_body}` on Android. The Slint
/// card in `ui/screens/settings.slint` has its own copy of these four texts;
/// `the_warning_words_match_the_slint_card` compares them.
pub const KEY_WARNING_TITLE_ANDROID: &str = "Key has less protection on this device";
pub const KEY_WARNING_BODY_ANDROID: &str = "This device reports that your key isn't kept in secure hardware. Someone who takes full control of the device could copy the key. Reinstalling won't change this, so consider keeping only small amounts in this app.";

/// The same on Apple, where the state means something else.
pub const KEY_WARNING_TITLE_APPLE: &str = "Key not protected by this device";
pub const KEY_WARNING_BODY_APPLE: &str = "Your key is stored without the operating system's Face ID / Touch ID lock, so the app is guarding it on its own. This normally means an unsigned development build. If you see this in an App Store build, move your funds using your recovery phrase and reinstall.";

// Android's Google backup of the key (docs/plans/android-cloud-backup.md, section 6). Only a build with the `block-store` feature shows these.
// Each is the plan's text; design review may still change the wording.

/// When Google may get the copy as plain text, in every text that turns the backup on. It
/// names both cases: no screen lock any more, and a check that says no for a while.
macro_rules! google_risk {
    () => {
        "If you remove this phone's screen lock, or while Google backup isn't ready, Google may get the copy without end-to-end encryption. If you remove the lock, open Graffito soon after, so that it can remove the copy."
    };
}

/// The switch's label.
pub const GOOGLE_BACKUP_SWITCH: &str = "Back up to your Google Account";

/// All three places, until the first probe answers.
pub const GOOGLE_CHECKING: &str = "Checking Google backup…";

pub const GOOGLE_ON_FIRST_RUN: &str = concat!("Your key goes with this phone's Google backup, locked with your screen lock. To get it back on a new phone you'll need the same Google Account and this phone's screen lock. ", google_risk!());

pub const GOOGLE_ON_SETTINGS: &str = "Saved at this phone's next Google backup. Graffito can't see when that happens.";

pub const GOOGLE_ON_SETTINGS_DETAIL: &str = concat!("To get your key back on a new phone you'll need the same Google Account and this phone's screen lock. Uninstalling Graffito doesn't remove the copy in this phone's Google backup: turn Google backup off first, and wait until it says the copy was removed.\n\n", google_risk!());

/// In its place while the phone has no screen lock and the copy is being removed for that: the
/// backup is off already, so nothing asks to turn it off.
pub const GOOGLE_ON_NO_LOCK_DETAIL: &str = concat!("Uninstalling Graffito doesn't remove the copy in this phone's Google backup: wait until Graffito says the copy was removed. The online copy goes with the phone's next backup after that. Once Google backup is on again, you'll need the same Google Account and this phone's screen lock to get your key back on a new phone.\n\n", google_risk!());

/// The same where the copy stays ([`GOOGLE_NOT_READY_COPY_KEPT`]), because the saved key
/// doesn't open: nothing says to wait for a removal.
pub const GOOGLE_ON_NO_LOCK_KEPT_DETAIL: &str = concat!("Uninstalling Graffito doesn't remove the copy in this phone's Google backup, and Graffito can't remove it while the key saved on this phone can't be opened. Once Google backup is on again, you'll need the same Google Account and this phone's screen lock to get your key back on a new phone.\n\n", google_risk!());

/// In its place while the choice is on, the switch shows off and no copy was seen there: it
/// can be moved, or the phone has no screen lock. Nothing speaks of a copy, or of turning the
/// backup off.
pub const GOOGLE_ON_NOT_THERE_DETAIL: &str = concat!("Graffito hasn't seen your key in this phone's Google backup yet. The switch shows on once it has. If you uninstall Graffito before that, a copy may still end up there. To get your key back on a new phone you'll need the same Google Account and this phone's screen lock.\n\n", google_risk!());

/// The same once a copy of this key was removed on this phone, for the screen lock or by hand:
/// Graffito has seen one there.
pub const GOOGLE_ON_REMOVED_BEFORE_DETAIL: &str = concat!("Your key's copy was removed from this phone's Google backup, and Graffito hasn't seen a new one there yet. The switch shows on once it has. The copy online goes the next time this phone backs up. If you uninstall Graffito before the switch shows on, a copy may still end up there. To get your key back on a new phone you'll need the same Google Account and this phone's screen lock.\n\n", google_risk!());

pub const GOOGLE_INFO_TITLE: &str = "Google backup";

pub const GOOGLE_OFF_NEVER: &str = "Your key stays only on this phone. Keep your recovery phrase or key backup safe.";

pub const GOOGLE_REMOVING: &str = "Removing your key's copy from this phone's Google backup… Keep Graffito installed until this finishes.";

pub const GOOGLE_REMOVED: &str = "Your key's copy was removed from this phone's Google backup. The copy online goes the next time this phone backs up. Keep your recovery phrase or key backup safe.";

pub const GOOGLE_DIFFERENT_KEY: &str = "This phone's Google backup holds a different key. Remove it only if you still have that key's recovery phrase or key backup.";

/// Only with the intent on and the check `Available`, while a `Write` is unsettled.
pub const GOOGLE_SAVING: &str = "Saving your key to this phone's Google backup…";

/// The switch is on and stores went out, but none was seen to land. In Settings and as a toast.
pub const GOOGLE_NOT_KNOWN: &str = "Graffito doesn't know yet whether your key was saved to this phone's Google backup. It tries again the next time it starts.";
/// The switch is on for a new key and the entry holds another one: first-run pages.
pub const GOOGLE_FIRST_RUN_OTHER_KEY: &str = "This phone's Google backup holds a different key, so this one isn't backed up yet. After you finish here, you can remove or replace that key in Settings.";
/// The same where this build cannot read the record: whose it is, is not known.
pub const GOOGLE_FIRST_RUN_UNREADABLE: &str = "This phone's Google backup holds a copy Graffito can't read, so this key isn't backed up yet. After you finish here, you can remove or replace that copy in Settings.";
/// The first of the two as a toast, once the new key is open.
pub const GOOGLE_NOT_BACKED_UP: &str = "Not backed up: this phone's Google backup holds a different key. See Settings.";

/// And the second.
pub const GOOGLE_NOT_BACKED_UP_UNREADABLE: &str = "Not backed up: this phone's Google backup holds a copy Graffito can't read. See Settings.";

/// In place of [`GOOGLE_DIFFERENT_KEY`] for a record this build cannot read: damaged or of
/// a later format, and perhaps of this very key.
pub const GOOGLE_UNREADABLE: &str = "This phone's Google backup holds a copy Graffito can't read. Remove it only if you still have its recovery phrase or key backup.";

/// The switch is on, and the saved key did not open for the write.
pub const GOOGLE_KEY_NOT_OPEN: &str = "Your key isn't being saved to this phone's Google backup, because the key saved on this phone couldn't be opened. Graffito tries again the next time it starts.";

pub const GOOGLE_COPY_FROM_BEFORE: &str = "This phone's Google backup still holds a copy of this key. Turn this on to keep it backed up, or tap Keep Google backup off to remove it.";

pub const GOOGLE_NOTHING_FOUND: &str = "Google backup is off for this key. Turn it on to back it up. Keep your recovery phrase or key backup safe.";

pub const GOOGLE_NO_LOCK_FIRST_RUN: &str = "Google backup is off: this phone has no screen lock. Set a PIN, pattern or password now, or turn it on later in Settings.";

pub const GOOGLE_NO_LOCK_SETTINGS: &str = "Google backup is off: this phone has no screen lock. Set a PIN, pattern or password to back up your key.";

pub const GOOGLE_NOT_READY: &str = "Google backup isn't ready yet. Lock this phone, then unlock it with your PIN, pattern or password. If this message stays, check that Google backup is on in the phone's settings.";

/// Settings adds this after [`GOOGLE_NOT_READY`], [`GOOGLE_KEY_NOT_OPEN`], or [`GOOGLE_NO_LOCK_SETTINGS`] when
/// the saved key did not open, with a key record for this id.
pub const GOOGLE_NOT_READY_COPY_KEPT: &str = "Graffito leaves your key's copy there as it is.";

pub const GOOGLE_NO_PLAY_SERVICES_INTENT_ON: &str = "Graffito can't reach Google backup: Google Play services is missing, turned off or out of date on this phone. Graffito leaves your key's copy there as it is.";

pub const GOOGLE_NO_PLAY_SERVICES: &str = "Google backup is off: it needs Google Play services, which is missing, turned off or out of date on this phone.";

pub const GOOGLE_CHECK_FAILED_FIRST_RUN: &str = "Couldn't check Google backup. You can turn it on later in Settings.";

pub const GOOGLE_CHECK_FAILED_SETTINGS: &str = "Couldn't check Google backup. Graffito checks again when you reopen it.";

pub const GOOGLE_REMOVING_NO_LOCK: &str = "Google backup is off: this phone has no screen lock, so your key's copy in this phone's Google backup is being removed. Set a screen lock and it turns back on.";

/// Once the tombstone is read back.
pub const GOOGLE_REMOVED_NO_LOCK: &str = "Google backup is off: this phone has no screen lock, so your key's copy in this phone's Google backup was removed. Set a screen lock and it turns back on.";

pub const GOOGLE_NO_LOCK_SNACKBAR: &str = "Google backup turned off: no screen lock";

pub const SET_SCREEN_LOCK: &str = "Set screen lock";

pub const KEEP_GOOGLE_BACKUP_OFF: &str = "Keep Google backup off";

pub const REMOVE_IT: &str = "Remove it";

pub const GOOGLE_BACK_ON: &str = "Google backup is on again.";

pub const GOOGLE_TURN_ON_FAILED: &str = "Couldn't turn on Google backup. Your key is still saved on this phone.";

/// Turning it off, or removing another key's copy, could not be saved: nothing changed.
pub const GOOGLE_CHOICE_NOT_SAVED: &str = "Couldn't save that, so nothing changed. Try again.";

/// On the import page, for a key whose backup was turned off here before.
pub const GOOGLE_TURNED_OFF_EARLIER: &str = "You turned Google backup off for this key earlier. Turn it on to back the key up.";

pub const GOOGLE_ASK_TITLE: &str = "Back up your key to your Google Account?";

pub const GOOGLE_ASK_BODY: &str = concat!("Your key will go with this phone's Google backup, locked with your screen lock. Your recovery phrase or key backup stays your main backup, so keep it safe. ", google_risk!(), " You can change this in Settings at any time.");

/// The body when the last read found a key record for this key. What the other answer
/// removes comes first: at the largest font the end of the text is out of sight.
pub const GOOGLE_ASK_BODY_COPY_THERE: &str = concat!("No thanks removes the copy that is already there.\n\nYour key will go with this phone's Google backup, locked with your screen lock. Your recovery phrase or key backup stays your main backup, so keep it safe. ", google_risk!(), " You can change this in Settings at any time.");

pub const GOOGLE_ASK_YES: &str = "Back up";

pub const GOOGLE_ASK_NO: &str = "No thanks";

pub const GOOGLE_REPLACE_TITLE: &str = "Replace the key in Google backup?";

pub const GOOGLE_REPLACE_BODY: &str = "This phone's Google backup holds a different key, or a copy Graffito can't read. Backing up this key removes that one from this phone's Google backup. Make sure you still have its recovery phrase or key backup.";

pub const GOOGLE_REPLACE_CONFIRM: &str = "Replace key";

pub const SAVED_KEY_FROM_BACKUP_NOTE: &str = "A saved key was found in your backup.";

/// After it, where the restore turns the backup on. Short, so that the door under it stays
/// in sight at the largest font: Settings has the rest ([`GOOGLE_ON_SETTINGS_DETAIL`]).
pub const RESTORE_KEEPS_BACKUP: &str = "If you restore it, its Google backup stays on. See Settings for what that means.";

/// `OnboardingView::saved_key_note` about a key in the backup. `keeps_on`: restoring it
/// turns the backup on for this phone, and no later text says so.
pub fn saved_key_from_backup_note(keeps_on: bool) -> String {
    let more = if keeps_on { [" ", RESTORE_KEEPS_BACKUP] } else { ["", ""] };
    format!("{SAVED_KEY_FROM_BACKUP_NOTE}{}{}", more[0], more[1])
}

pub const SAVED_KEY_BACKUP_NO_LOCK: &str = "Set a screen lock (PIN, pattern or password) to continue.";

pub const SAVED_KEY_BACKUP_DAMAGED: &str = "Couldn't open the saved key from your backup. Tap \"I already have a key\" and enter your recovery phrase or key backup.";

/// Create or import while only a backup exists.
pub const SAVED_KEY_BACKUP_REPLACE_WARNING: &str = "Your backup holds a saved key. A new key replaces it in this phone's backup too. After that, this phone can only bring the old key back from its recovery phrase or key backup.";

/// The last paragraph where a new key replaces the one saved on this phone: that one's
/// copy is not removed with it.
pub const SAVED_WALLET_COPY_STAYS: &str = "If this phone's Google backup holds a copy of the old key, that copy stays there. You can remove it in Settings afterwards.";

/// Its own first paragraph on a phone with no screen lock.
pub const SAVED_KEY_BACKUP_REPLACE_NO_LOCK: &str = "To keep the saved key instead, tap Cancel and set a screen lock.";

/// "Use a different key…" says this where a copy may be in the backup
/// (`UiView::cloud_backup_copy_may_be_there`). It promises no removal: some copies stay.
pub const USE_DIFFERENT_KEY_GOOGLE_ADDS: &str = "Keep Graffito installed until Welcome no longer says it's removing the key. Graffito removes this key's copy from this phone's Google backup if it can; the online copy goes with the phone's next backup. A copy Graffito can't read stays, and so does the copy of a saved key that doesn't open.\n\nYour notes and funds stay on the chain. Import the same key to get them back.";

/// Whether `status` says that a confirmed erase failed before it removed anything
/// (`UiView::status_erase_failed`): not one that still checks, nor one that the owner did not
/// confirm.
pub fn is_failed_erase(status: &str) -> bool {
    [ERASE_CHECK_TOO_LONG, ERASE_NOT_STARTED].contains(&status)
}

/// `ui.status` while a confirmed erase looks at the saved key.
pub const ERASE_CHECKING: &str = "Graffito is checking your saved key before it removes it…";

/// That took too long, so the erase ended there.
pub const ERASE_CHECK_TOO_LONG: &str = "Checking your saved key took too long, so nothing was removed. Try again.";

/// The erase stops before it deletes anything: what it must remember was not saved.
pub const ERASE_NOT_STARTED: &str = "Couldn't save the change, so nothing was removed. Try again.";

pub const GOOGLE_REMOVING_PREVIOUS: &str = "Removing the previous key from this phone's Google backup…";

/// The question of "Remove it" (section 3).
pub const GOOGLE_REMOVE_OTHER_QUESTION: &str = "Remove that copy from this phone's Google backup? Make sure you still have its recovery phrase or key backup.";

// The restore from the backup: what Confirm says when it does not open the key.

/// While it still waits: the account is not one that can be derived.
pub const RESTORE_ACCOUNT_REFUSED: &str = "That account number doesn't work. Enter a whole number. If you never chose an account, it is 0.";

/// While it still waits: the key was made for mainnet and a test network was
/// chosen, or the other way round.
pub const RESTORE_NETWORK_REFUSED: &str = "This key doesn't work on that network. Choose another one.";

/// `ui.status`: the key no longer waits (the time limit, or the app was away).
pub const RESTORE_ENDED: &str = "Nothing was restored: it took too long, or you left Graffito. Tap Continue with saved key to start again.";

/// `ui.status`, on Android: it is in the key store, and only the notebooks did not open.
pub const RESTORE_STORED_NOT_OPENED: &str = "Your key is saved on this phone, but it could not be opened. Tap Continue with saved key to try again.";

/// The same elsewhere: a created or imported key can end there on a Mac as well.
pub const STORED_NOT_OPENED_DEVICE: &str = "Your key is saved on this device, but it could not be opened. Tap Continue with saved key to try again.";

pub const fn stored_not_opened() -> &'static str {
    if cfg!(target_os = "android") { RESTORE_STORED_NOT_OPENED } else { STORED_NOT_OPENED_DEVICE }
}

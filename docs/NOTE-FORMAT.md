# Note format and sealing

Status: **DRAFT, record version 01, waiting for the key and encryption review.** What is built is pure code in
`notes-core/src/note_format/`, without a network, a store or a screen, and no app calls it yet. The checks and walks of 9.2
to 9.4 are not built. The values become frozen when the first note is confirmed on mainnet. From then on
a salt, a label, a path or a layout is never changed; a change gets a new record version or a new kind.

This document says how a notebook writes notes into Bitcoin transactions, how private notes are sealed, and what a
reader checks. Two people who follow it build programs that make the same bytes from the same inputs. The vectors are in
[note-format-vectors.json](note-format-vectors.json); `python3 scripts/note-format/check.py` recomputes all of them with
a second implementation that uses only the Python standard library.

MUST, MUST NOT and SHOULD are used as in [BCP 14](https://www.rfc-editor.org/info/bcp14), only in capitals. *Writer* is
the program that makes a note, *reader* the one that shows it, *owner* the person with the recovery phrase.

Open points are marked **OPEN** and collected in section 11.

## 1. Goals, limits

### 1.1 What the format is for

1. A public note is plain text on the chain. A block explorer shows the text and nothing else. By itself its transaction
   looks like any transaction with a text.
2. A private note can be read only with a recipient's recovery phrase, or with the sender's.
3. That holds against someone who records the chain now and can break elliptic curves later. No key that opens a note is
   ever on the chain, in an extended public key or in a PSBT.
4. The recovery phrase and the chain are enough to find and read every note again, sent ones included.
5. A sealed note works only in the transaction it was made for, with the recipients it was made for.
6. A reader can prove that a note was written by the notebook that a contact card belongs to. One case is excepted, in
   which another wallet has given the notebook's chain away (1.3). An owner can close it for private notes with the
   **sender proof** (7.8), which is on from the first card and can be turned off.
7. All recipients of one private note see the same text.

### 1.2 What it does not do

- **No forward secrecy.** The phrase opens old notes after a restore, so a stolen phrase does too. A new card (7.6) does
  not change that.
- **It does not hide who writes to whom,** when, how long the note is, or how many recipients it has. The same mailbox
  is used for many notes.
- **It hides a public note only as long as nothing leads to it.** No field says that a transaction belongs to a
  notebook, so nobody can list the notes of all notebooks by looking for a mark. What still shows:
  - every record starts with `FF 01`: private notes, cards, card hashes, end records and the payment record (6.1);
  - from any such transaction, and from any address of the notebook that is known, the change leads to the ones before
    and after it, public notes included. Whoever has a card can follow the whole chain; that is what the card is for;
  - the layout: a P2WPKH change right before outputs of at most 80 bytes. Other programs do this too, so it is a guess.
- **It does not tell a note from a text another program wrote.** A transaction with a text and the right layout is read
  as a public note, whoever made it.
- **It does not prove who a person is.** A card proves that its keys belong to one notebook. Only comparing the short code
  (7.5) ties it to a person.
- **A note is not deniable.** It sits in a transaction only its sender could have signed. The sender proof adds nothing to
  that: each recipient could have made its own tag, so a tag convinces that recipient and nobody else (8.5).

### 1.3 Known limits

- **Someone who has the notebook's spending key but not the phrase** can spend its money, write notes in its name,
  public ones and, without the sender proof, private ones to its contacts, and break or end its chain. That person
  cannot read private notes, and cannot make a contact send later ones to another key or another mailbox without the
  contact being asked. What stays open is listed in 7.6: above all the name in a new card.
- **Another wallet with the same phrase can give the notebook's identity away.** Notebooks are numbered from account 0,
  and account 0 is the one an ordinary wallet opens first when it is given the phrase. So such a wallet works with the
  coins of the first notebook. If that wallet spends the newest coin
  of the chain and adds a text of a third party (a swap service that asks for a memo, for example), the transaction
  looks like a note: the memo shows as a public note of the owner. If the output right before the text is the payee's,
  and it is P2WPKH, the chain goes on at **the payee**. From then on the payee's transactions with a text count for
  every contact as public notes of the owner. **Without the sender proof, the payee can also send private notes that show
  as the owner's;** that is the price of turning it off. With it (7.8) the owner's contacts see "sender cannot be checked"
  on such private notes. Public notes have no such proof. Somebody who asks for such a payment can intend exactly this.
  The payee **cannot read** private notes, old or
  later ones, and cannot make a contact seal to another key or send to another mailbox without being asked (7.6). It
  cannot be undone: the owner's app sees it (9.7), but a contact learns of it only from the owner, who starts a new
  chain and hands over a new card. This is the price for a chain that carries no mark. It does not happen if the memo is
  not valid text, if the payment has no data output, if the wallet puts its own change right before the text, if an
  output follows the text and there is only one input, or if the newest coin is not input 0: the chain then breaks or
  stays with the owner. **The app SHOULD tell the owner not to make payments with a text from another wallet with the
  same phrase.**
- **An owner can sign away the notebook.** A transaction with data outputs that spends the newest coin of the chain as
  input 0 is the owner's next step, whoever built it: its text counts as the owner's, and the chain goes on at its
  change output, also when that is somebody else's address. A signature on such a PSBT from a foreign program does the
  same. So the app checks the transaction: before the notebook's key signs input 0, the unsigned transaction MUST be
  byte for byte the one the app built, with the change at the next address of the note chain. That holds also for a PSBT
  that comes back from an outside payer. If an external signer holds the notebook's key, the app makes the same check
  before it hands the PSBT over, and again before it broadcasts. An outside payer who signs only its own inputs is not
  meant. An external signer cannot be made to check this itself.
- **A chain that is broken stays broken.** Every contact has to take the owner's new card by hand and compare a new short
  code. The same holds after card 255, which has no successor. Private notes with the sender proof can still be checked
  with the card the contact has.
- **The sender proof can be forced on a contact, not off.** This concerns an owner who turned it off. Whoever can write on the chain can record the owner's public
  card with the promise of 7.8 although the owner never made it. The owner's notes then show as "sender cannot be checked"
  until the owner turns the proof on. The owner's app sees the record (7.6). The same person could as well break the chain.
- **The sender proof rests on X25519.** Whoever can break elliptic curves can make tags, from the public keys in two
  cards. It does not help that person to read anything. Whoever has the *recipient's* phrase can make tags of any
  sender for that one recipient.
- **A chain server can hide things.** It can leave out a note, a new card or an end record, claim that a signed
  transaction is confirmed, or give no answer. Without keys it cannot invent a step of a chain, nor a break (9.5). It
  learns which notebooks a reader follows.
- **A dishonest sender can make a note unreadable** for one recipient. It cannot show that recipient a different text.
- **A recipient can pass the text on.** Nothing proves to a third person what a sealed note said.
- **A person can copy the receive key of someone's card into a card of their own.** Notes to the copy are readable by the
  owner of the key and not by the copier. The copy has another short code.
- **The key for later notes opens a whole direction.** The first private note to a contact carries it (8.10). Whoever opens
  that note, or gets the key, reads every note under it. Such a person cannot write one that shows as the contact's
  without writing on the contact's chain too. 8.10 says exactly what is possible.
- **Random numbers.** If the generator repeats itself or can be predicted while a note is sealed, the note stays private
  while the phrase is secret, because the phrase goes into every value drawn (8.11). This does not help a phrase that
  was itself made with a bad generator.

## 2. Notation

### 2.1 Bytes

- `||` joins byte strings. `u8`, `u16` are unsigned integers of 1 and 2 bytes, **big-endian**.
- Bytes in hex have no prefix: `FF 01`. Text in quotes is ASCII without a closing zero byte.
- `outpoint` is 36 bytes exactly as in a transaction input: the 32-byte transaction id in internal byte order (the order
  the hash function returns, reversed compared with explorers), then the output index as 4 bytes little-endian.
- `txid` is always in internal byte order.
- `script` is an output script without its length.

### 2.2 Functions

| Name | Definition |
|---|---|
| `H(tag, data)` | SHA-256(`"graffito/r1/"` \|\| tag \|\| `00` \|\| data) |
| `KDF(tag, ikm, info)` | HKDF-SHA256 ([RFC 5869](https://www.rfc-editor.org/rfc/rfc5869)), salt = `"graffito/r1/"` \|\| tag, input key `ikm`, `info`, output 32 bytes |
| `AEAD(key, nonce, aad, text)` | XChaCha20-Poly1305 ([draft-irtf-cfrg-xchacha-03](https://datatracker.ietf.org/doc/html/draft-irtf-cfrg-xchacha-03)), 24-byte nonce; ciphertext then 16-byte tag |
| `X-Wing` | [draft-connolly-cfrg-xwing-kem-11](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem-11), see 8.9 |
| `Argon2id` | [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106), version 0x13, no secret, no associated data, output 32 bytes |

All tags:

| Used with `H` | Used with `KDF` |
|---|---|
| `card-hash`, `next-card`, `short-code`, `ctx`, `draw-for` | `card-key`, `self-key`, `copy-key`, `draw`, `note-key`, `wrap`, `body`, `proof-key`, `sender-proof`, `pair-key`, `pair-note` |

### 2.3 Networks

One byte: `00` mainnet, `01` testnet4, `02` signet, `03` regtest. Never renumbered, only added to.

## 3. Keys

### 3.1 Paths

`net` is the number of 2.3. `coin` is 0 on mainnet and 1 elsewhere. `n` is the notebook, from 0.

| What | Path | Visible |
|---|---|---|
| Notebook account | `m/84'/coin'/n'` ([BIP-84](https://github.com/bitcoin/bips/blob/master/bip-0084.mediawiki), P2WPKH) | addresses; a public key once its coin is spent |
| Note chain | `…/1/i`: each transaction leaves its change at the next free `i` | yes |
| Mailbox of card `g` | `…/0/i` with `i` = 2 × `g`, so `…/0/0` for the first card | yes |
| Top-ups | `…/0/i` with odd `i`, the next free one | yes |
| Card key `g` | `m/20561'/1'/net'/n'/0'/g'`, `g` = 0..255 | never |
| Self-note key | `m/20561'/1'/net'/n'/1'` | never |
| Copy key | `m/20561'/1'/net'/n'/2'` | never |
| Proof key of card `g` | `m/20561'/1'/net'/n'/3'/g'`, `g` = 0..255 | never |

Branches `20561'/0'` and `20561'/2'` belong to other keys and MUST NOT be used for this format. Every level under
`20561'` is hardened, so an extended public key or a PSBT gives no information about these keys.

**The next free index** is the lowest one, among those the row allows, whose address no transaction has ever paid, waiting
ones included. So holes are filled, and a top-up address that was shown but never paid is shown again. An index more than
20 past the last confirmed one of its branch is **not handed out**: an ordinary wallet that restores the phrase would not
look that far. "The last confirmed one" is the highest index with a confirmed transaction that a scan with a gap of 20
finds (−1 if none, so the first 20 indexes can wait at the same time). If no index within that reach is free, the lowest
one there that the row allows and whose payment is gone (replaced, or dropped by the network) is given again, and the
app says that the address was given before; never a confirmed one, one with a payment that waits, one a transaction
still being built has taken, or, for a top-up, a mailbox. Only if there is none either does the writer wait for a
confirmation, and says so. A dropped transaction can come back; its address is then paid twice, and both coins are
found again from the phrase.

The place of a mailbox is fixed, because the card before it commits to it (7.3). It does not move when the address has a
history already, for example from an ordinary wallet with the same phrase; the note is found all the same. Such a wallet
may also offer a mailbox address as its next receive address. No note is lost by that. It does cost privacy: `…/0/0` is
the first receive address of that wallet, so the history of both is linked, and the wallet spends mailbox coins like any
others.

**Within the gap.** An ordinary wallet looks 20 addresses past the last used one it has found. Let `u` be the highest
used receive index that such a scan finds (−1 if none). Before a writer makes card `g`, it checks whether 2 × `g` is
more than `u` + 20. If so, the scan would stop before the new mailbox, and the writer MUST first pay the mailbox of the
card before, index 2 × (`g` − 1), once itself, with a payment by 4.6 of at least 294 sats. The card MUST NOT be handed
over before that payment is confirmed. That address is still within reach, because the same check was made for that
card. Paying the new mailbox itself would not help: the scan never gets there. The payment has 141 vB (155 from the
newest coin of the chain) and is needed once for about ten new cards in a row without a single note or top-up. So the
scan of an ordinary BIP-84 wallet reaches every mailbox. The app's own restore does not depend on it (3.3, step 1).

A notebook without a BIP-32 master (an account key, a single key, or watch-only) has no card, self-note or copy key. It
can write and read public notes only. It has no mailboxes either: every index of `…/0/i` is an ordinary receive address,
for top-ups too.

### 3.2 From the child key to the secret

`child` is the 32-byte private key at the path.

```
card_seed(g) = KDF("card-key", child(…/0'/g'), "xwing-seed")
self_secret  = KDF("self-key", child(…/1'),    "self-secret")
copy_secret  = KDF("copy-key", child(…/2'),    "copy-secret")
proof_secret(g) = KDF("proof-key", child(…/3'/g'), "x25519")
```

`card_seed(g)` is the 32-byte X-Wing decapsulation key. Its public key is `pk(g)`, 1,216 bytes.
`proof_secret(g)` is an X25519 private key; its public key `proof(g)` = X25519(`proof_secret(g)`, 9) has 32 bytes. It is
used for the sender proof (8.5) and nothing else. The X25519 half of `pk(g)` is not used for it: then a card with an
X25519 value out of somebody's note as its key would make a sender compute with the secret that opens notes.

### 3.3 Reading everything again from the phrase

1. For `n` = 0, 1, 2, …: find the used addresses of both chains, with a gap of 20. Stop after two notebooks without any
   history. In every notebook that has one, also ask for the mailbox of each card number (index 2 × `g`, `g` = 0..255)
   directly, whatever the gap scan found.
2. Classify each transaction (4.4, 6.4).
3. Private self-notes open with `self_secret`, sent notes with `copy_secret`, received notes with `card_seed(g)`.
   For received notes, first try the *counted* card numbers: from `c` down to 0, where `c` is the number of readable card
   and card-hash records in the notebook's own chain, at most 255. **If none of them opens the note, try all other
   numbers up to 255, the lowest first.** Only then is the result "no key fits". It can be stored for the note.
4. Notes of kind 05 and 85 open last, with the keys out of the setup notes that step 3 opened (8.10): sent notes with those
   of the sent ones, received notes with those of the received ones. "No key fits" is not final for them: a setup note
   that is found later can bring the key.

**A new notebook is not created after two in a row without confirmed history,** wherever in the list those two are, since
step 1 stops there and would never find it. The app says that one of the empty notebooks can be used. With confirmed
history in at least one of every two neighbours, each notebook is found.

The notebook's **own chain** is, for this count and wherever the owner's app looks at its own records, all own transactions
(4.4) of the account together that are steps (4.2), of every chain, also the broken and ended ones. Card numbers run on
over all of them and never start again. Each of them passes 9.2 for input 0, also one that is said to be in a block: a source
without keys could otherwise add a record of its own. The count is only a shortcut: a server may have left out a record, and someone
with the spending key may have added some.

Not on the chain, so not restored: names of notebooks and contacts, drafts, cards of other people that were never put on
the chain, the name and the promise (7.8) of an own card that is only recorded by its hash, unless the test in 7.8 finds
them, and the own offline cards (their keys come back, so the notes open, and the tags in them can be checked). A sent
note then shows an address instead of a name.

## 4. The transaction

### 4.1 Layout

```
input 0       the newest coin of the chain (or, for a new chain, a coin of the notebook that 4.2 allows)
inputs 1..    more coins: top-ups, or coins of an outside paying wallet
outputs       recipients    zero or more
              change        exactly one, P2WPKH, the next free address of the note chain
              data          one or more OP_RETURN outputs, next to each other
              payer change  at most one, only when there are at least two inputs
```

This is a transaction with data outputs. A payment without a text is in 4.6. Rules for a writer:

- Input 0 MUST spend a P2WPKH coin of the notebook and MUST be signed with SIGHASH_ALL (`01`). As long as the chain is
  open (9.7), it MUST be the chain's newest coin.
- The change MUST be at least 294 sats. A transaction without a change output MUST NOT be made, except to end the
  notebook (6.3).
- To a contact with a card, the recipient output MUST pay the mailbox in the card: script `00 14` || mailbox. Any other
  person is paid at the address they gave; such a note can only be public.
- The transaction version is 2. The lock time is free.
- An own note always spends a coin of the notebook as input 0. An outside wallet only adds inputs.

### 4.2 Steps, and where a chain starts

**Sequence number.** A writer gives input 0, and every other input it adds, the sequence number `FFFFFFFD`. Common wallets
use it, it is no relative lock time ([BIP-68](https://github.com/bitcoin/bips/blob/master/bip-0068.mediawiki)), and the
fee can be raised ([BIP-125](https://github.com/bitcoin/bips/blob/master/bip-0125.mediawiki)). A reader does not look at
it. Nothing in a transaction says that it follows this document.

**Step.** A transaction is a *step* of a chain exactly when it has at least one data output, a valid shape (4.4), and is
not "not a note" by 6.4. **The size is looked at first** (6.4, step 1): with more than 100,000 bytes of payload it is
"cannot read" whatever the bytes are, text or not, and so it is a step. A step passes the chain on to its change. A
transaction that is no step never does. So an ordinary payment can break a chain, but cannot give it to its payee.

**Where a chain starts.** No reader can see it from the transactions alone: when somebody puts an address of mine where
this format expects the change, and I write with that coin, it looks as if they had written on. Therefore:

- *For a contact* the chain starts at the transaction that carries the card. The card fixes it through `origin` (7.2), and
  the reader goes forward from there (9.3). What lies before it does not count.
- *For a writer:* before a transaction with data outputs is built, the app fetches the transaction that made the coin for
  input 0 and hashes it (a stored copy will do if its hash is the id). If it cannot be fetched, nothing is written.

| The transaction that made the coin | The coin as input 0 |
|---|---|
| is a step, the coin is its change, it is an own one (4.4), and the walk back below ends well | continues that chain |
| is a step, the coin is its change, and it is **not** an own one, or the walk back meets such a step | **MUST NOT be used** as input 0 of a transaction with data outputs |
| anything else: no step, an end record, or another output than the change | starts a new chain |

**The walk back.** An own step alone does not show that the chain is an own one: another wallet with the same phrase may
have written with a coin of the second row. So the app goes back over own steps, from input 0 to the transaction that made
its coin, and asks the same question there. It ends *well* at a coin of the third row (there the chain started), or at an
own step whose card or card-hash record the app wrote itself, by the list of 7.6. It ends *badly* at a step that is not an
own one. If a transaction is missing, nothing is written. The app goes at most **200** steps at a time; if that is not
enough, it goes on from there, and writes nothing before it has an answer. An answer, good or bad, is stored for the
transaction that made the coin and holds for every step that is added to it, so each chain is walked once.

A coin of the second row is free after the app has paid it to the notebook itself without data outputs: that transaction
is no step, the giver's chain breaks there, and its output starts a new chain. It costs 110 vB. The coin can also be
used at once in a payment (4.6), or as a further input behind an allowed input 0; both break the giver's chain too. For
a new chain the writer takes the largest allowed coin that is not a coin of a mailbox (4.6), of equal ones the one with
the smaller outpoint, compared as bytes; only if it has no allowed one does it pay the largest other one to itself. In
both cases a coin comes first if it is in a block or an own transaction made it (its input 0 spends a coin of the notebook).
A waiting coin from somebody else is taken only if there is no other allowed one, as for a first note right after a top-up:
he can still replace his payment, and the note would disappear with it. A coin that a waiting own transaction made can still
rest on somebody else's payment further back. So the app warns whenever input 0 is not in a block, and more strongly if
somebody else made the coin. With coins of a mailbox only, it empties the mailbox first and makes the next card (4.6). If
even that step has no coin, because all lie on mailboxes of cards after the next one, are too small to move or are not in a
block yet (4.6), nothing is written: the owner waits for a block, adds money, or sends all of it away. An owner who wants a new chain although the old one is open pays the newest coin to the notebook itself.

What this covers: the first transaction of a notebook (its coin is a top-up, so the first card starts the chain); a coin
from the change position of a stranger's note, also when it was paid to a mailbox (second row); and an
ordinary note to a mailbox (the mailbox is a recipient output, third row; the coin itself stays there by 4.6).

What stays open:

- **A reader cannot check that a writer kept the rule.** If a program breaks it, the contacts *of the giver* see the
  notes of the receiver as the giver's, and the backward walk (9.4) from such a note finds the giver's card. The
  receiver's own card, and what is proven from it, are not touched. The giver gave the name away; the receiver's private
  notes still name their own card, or none, as sender (9.6).

### 4.3 Data outputs

A data output has the value 0 and the script `6A` followed by **one** push of at least one byte, in the shortest form:

| Bytes | Push |
|---|---|
| 1..75 | length as one byte |
| 76..255 | `4C`, length as one byte |
| 256..65,535 | `4D`, length as two bytes little-endian |
| more | `4E`, length as four bytes little-endian |

A single byte 1..16 is also pushed as `01 xx`, not as a number opcode. The pushed bytes are the *payload*.

### 4.4 Shape: what a reader checks first

In this order. "Not a note" means: show an ordinary payment, never a text.

1. No output script starts with `6A`: an ordinary **payment**. It is no step (4.2) and has no change in the sense of this
   document. Nothing below applies.
2. The `6A` outputs are next to each other, each has value 0 and one shortest-form push. Otherwise: not a note.
3. The first payload starts with `FF 01 07`: end of the notebook (6.3). At least one output comes before the data
   outputs, and no output that is not a data output comes after. There is **no change**. Otherwise: not a note.
   Further bytes in this payload, or further data outputs behind it, make the record "cannot read" (6.4, step 5), but the
   chain ends all the same (9.3).
4. At most one output follows the data outputs, and only if there are two or more inputs. Otherwise: not a note.
5. The output right before the first data output is the **change**. It exists and is P2WPKH. Otherwise: not a note.
6. All outputs before the change are the **recipients**, in order.

These rules, with the exception in step 3, hold for every later record version and kind as well. A reader can therefore
follow a chain across records it does not know.

Whose note it is: *own*, if input 0 spends a coin of the notebook; *received*, if a recipient output pays a receive
address of the notebook and the note is not an own one. All receive addresses count, not only the mailbox. An output in
the change position is no recipient output: if it pays the notebook and the transaction is not an own one, that is
ordinary income, and 4.2 says how the coin may be used.

### 4.5 80 bytes per output

A writer MUST put at most **80 bytes** of payload into one data output and use as many outputs as needed. The 80 bytes
include the header of a record. One large output is not used, although it would be cheaper (12 vB per output saved, less
the longer push).
Reasons, from tests with external signers in both forms (the signer owns the notebook; the signer is the outside payer) and
from reading the source of a third:

- two signers signed 1, 2, 5, 17 and 35 outputs of 80 bytes and the output of 3 bytes of 4.6, in both forms, with the
  sequence number `FFFFFFFD` in every input;
- one of them shows data of more than 160 bytes only in part, so one long output cannot be read before signing;
- the third accepts at most 80 bytes per output.

One signer warns, when there is more than one data output, that some nodes may not relay the transaction. That is true of
nodes with an older or stricter relay policy.

A record is cut into pieces of exactly 80 bytes; the last piece has the rest. Text is cut by 5.3. A reader joins the
payloads whatever their lengths are and does not refuse a longer one.

### 4.6 Paying without a text

A payment that spends the chain's newest coin without data outputs breaks the chain, at whatever input the coin stands.
So the app pays from other coins when it can, and otherwise adds a record. It decides in this order, and the same coins
always give the same payment:

1. **Other coins.** Take the confirmed coins of the notebook without the chain's newest one. Sort by value, the largest
   first, equal ones by outpoint, compared as bytes, the smaller first. Take the fewest from the front that cover the
   amount and the fee. If they do, pay from them, **with no data output**. What is left goes to the next free address of
   the note chain; less than 294 sats go to the fee. The newest coin is not touched, and the chain does not notice.
2. **The newest coin, with the payment record.** Otherwise input 0 is the newest coin, then follow as many of the coins
   of step 1, in that order, as are needed. The layout is that of 4.1: the payee, the change, one data output with the
   record `FF 01 08` (6.1). The change is at least 294 sats. This is a step: the chain goes on at the change.
3. If that is not enough either, the app does not pay. It offers a smaller amount, or to close the notebook (6.3).

**At most 1,000 inputs.** A writer gives no transaction of this format more, whether it carries a note, a payment, or moves
coins. A stranger can pay thousands of small coins to a published mailbox, and this keeps every transaction that spends
them below the size that nodes relay. A reader does not count. If step 1 would need more, the other coins do not do, and
step 2 follows.

**Coins of a mailbox** (`…/0/i` with even `i`, 3.1) are not other coins: a payment never takes them, in step 1 or 2.
**Every even `i` counts,** also when that card is not made yet: another wallet with the same phrase may have received
money there. A notebook that cannot have cards (3.1) has no mailboxes, and all its coins are ordinary ones. Coins of a
mailbox leave in two ways only:

- by the **emptying step**, one or more transactions without data outputs, each to its own next note address of the
  notebook, which are followed by a new card. Before card `g` it takes the coins of the mailboxes of the cards 0 to `g` that
  are in a block and pay for themselves, the largest first (in the order of step 1 above), up to 1,000 in each transaction.
  Those of later cards stay until their card is made;
- when all money of the notebook is sent away (6.3).

**A coin pays for itself** if it brings more than its input costs: more sats than the fee for 68 vB. Any other coin stays
where it is, so small coins from a stranger never hold back a real one beside them. A transaction that moves coins (one of
the emptying step, or a join before the end, 6.3) is made only if what it leaves pays for itself too and is at least 294
sats. The card is made without the coins that stay.

The app counts all these coins in the balance, says why a payment does not use them, and says how much stays because it is
too small or not in a block yet. If it finds no open chain, it still asks 4.2 about every coin it would move, and moves
nothing if one of them continues a chain or a transaction is missing.
If the chain's newest coin lies on one of the mailboxes to be emptied (another wallet with the same phrase can put it
there), the app moves nothing until a note or a payment has moved that coin on.

**A mailbox coin spent elsewhere.** A watch-only copy (3.1) or another wallet with the same phrase can spend such a coin,
and the app cannot prevent it. If the app sees a coin of the present card's mailbox spent by a transaction it did not
make, it tells the owner and offers a new card: the public key of the mailbox is known from then on.

Known: emptying a mailbox before its card is made shows the public key of that address and links it to the notebook before
the first note arrives. Known: an even index above 510 belongs to no card, so its coins leave only with all the money.
After card 255 no card follows, so there is no emptying step any more, and all coins of mailboxes leave only with all the
money.

The record is not needed as long as the notebook has no own card or card-hash record (3.3), since nobody can follow the
chain then. Step 2 is then an ordinary payment without data, and less than 294 sats of change go to the fee.

A payment by step 1 looks like any other. A payment with the record shows that a notebook of this format made it. Both
link the coins they spend, as in every wallet. A transaction that carries a text is a note, not a payment.

**Raising the fee.** The replacement keeps **all** coins of the payment it replaces. If it kept none, both could be
confirmed, and the payee would be paid twice. Further coins are added in the order of step 1. If they are not enough and
the newest coin is needed, it becomes input 0 and the record is added (step 2). Not while that coin waits: nodes need not
take a replacement with a further waiting coin (BIP-125, rule 2). A payment that has the record keeps it, and its input 0
(8.11). The payee, the amount and the change address stay. The fee is higher than the old one by what nodes ask for the new
size, also when the payment has no change any more and is smaller.

A transaction that moves coins (the emptying step, a join before the end, or a coin that the app pays to the notebook, 4.2)
is replaced by one with **exactly** the same coins and the same address. Only the amount gets smaller, and what is left
still pays for itself. Coins are never chosen again for it: another choice could leave out all of the old ones, and both
would be confirmed.

A transaction that another one spends from is not replaced, and an end is not either: what its last payout gets would no
longer be what the owner confirmed.

## 5. Public text

### 5.1 Recognition

If the first payload does not start with `FF`, the note is public. `FF` never occurs in UTF-8, so no text can be taken for
a record and nothing is escaped.

The payloads from the first up to, not including, the first one that starts with `FF` are text. **Each of them on its own**
MUST be valid text by 5.2. If one is not: not a note, nothing is shown, nothing is joined around it. The text is the
payloads joined in order, with nothing added. What follows from the first `FF` on is one record (6.2).

### 5.2 Valid text

- UTF-8 by [RFC 3629](https://www.rfc-editor.org/rfc/rfc3629): no overlong forms, no surrogates, nothing above U+10FFFF.
- At least one character.
- No control characters: none of U+0000 to U+001F except U+000A (line feed) and U+0009 (tab), and none of U+007F to
  U+009F.

A writer changes CR LF and a single CR to LF. It does not normalize or trim. The same rules hold for the text of private
notes. Display: text is shown as text only, and characters that change the reading direction are shown as marks.

### 5.3 Splitting text

For a text of `b` bytes and the limit `L` = 80:

1. If `b` ≤ `L`, everything goes into one output. Done.
2. Look at each cut position `p` from `L` down to `L` − 16 that lies between two characters. Let `a` be the character
   before `p` and `c` the one after it.
3. Take the largest `p` for which `a` is a line feed; if there is none, the largest for which `a` is a space (U+0020); if
   none, the largest that does not join; if none, the largest.
4. The first `p` bytes are one output. Go on with the rest at step 1.

A position *joins* if `a` is U+200D, or both `a` and `c` are in U+1F1E6..1F1FF, or `c` is in one of: U+0300..036F,
1AB0..1AFF, 1DC0..1DFF, 200D, 20D0..20FF, FE00..FE0F, FE20..FE2F, 1F3FB..1F3FF, E0020..E007F, E0100..E01EF. The list is
closed, so that the result does not depend on a Unicode version. It only decides how an explorer shows the pieces; a
reader never needs it.

## 6. Records

### 6.1 Header and kinds

A record is the joined payloads from the first one that starts with `FF`. It has no length field; the transaction ends it.

```
FF         marker
01         record version
kind       1 byte
…          as defined per kind
```

| Kind | What | Recipients | After text? | Section |
|---|---|---|---|---|
| `01`, `81` | private self-note; `81` with a password | none | no | 8.4 |
| `02`, `82` | private note to contacts; `82` with a password | 1 to 64 | no | 8.6 |
| `03` | contact card | none | no | 7.1 |
| `04` | card pointer | any | only | 6.2 |
| `05`, `85` | private note under the key of an earlier note; `85` with a password | 1 | no | 8.10 |
| `06` | card hash | none, or any after text | yes | 6.2 |
| `07` | end of notebook | see 6.3 | no | 6.3 |
| `08` | payment that keeps the chain | any | no | 4.6 |

Bit 7 of the kind means "password block follows". It is not allowed on any other kind.

### 6.2 Card hash and card pointer

```
06:  FF 01 06 || card_hash (32)     exactly 35 bytes. The hash of 7.2: "this card belongs to this notebook"
04:  FF 01 04 || txid (32)          exactly 35 bytes. The transaction that carries the sender's card (kind 03 or 06)
```

`08` is `FF 01 08`, exactly 3 bytes. It is shown as an ordinary payment, for the owner and for the payee.

`06` alone, without recipients, is a transaction of its own; behind a public text it saves that transaction. `04` helps a
stranger to find the sender's card. It is a hint and proves nothing: the reader runs 9.3 from the card named there.

### 6.3 End of notebook

```
FF 01 07    exactly 3 bytes, as the only data output
```

That is what a writer makes; what a reader does with more bytes or more data outputs is in 4.4, step 3.
All other outputs come before it and are payouts; none is a change. The chain ends. A writer MUST use this record when it
sends all money away. After it, the notebook can start a new chain, and its owner hands out the card again.

**Which coins.** The end spends input 0 (4.2), whatever it brings, and every other coin that is in a block and pays for
itself (4.6). The others stay behind, and the app says how much that is. So very small coins, those that cost more than
they bring, may stay in a notebook that is closed.

**Coins that are not in a block.** Input 0 is chosen as in 4.2. If that gives no coin that can be used at once, or only
one that waits on somebody else, the app chooses again with the coins of mailboxes among the others, and takes what it
finds if that waits on nobody else, or if there was no coin before. So no coin is paid to the notebook first when one of a
mailbox can stand first: if it is in a block, the end spends it as a further input. Any other waiting coin of the receive
chain stays behind, and so does one of the note chain that somebody else paid: he can still replace it, and he must not be
able to hold up the end. A waiting coin of the note chain that an own transaction made (4.2), also a small one, makes the
end wait until it is in a block: it is the notebook's own change or a join. Only the chain's newest coin as input 0 does
not. If the transaction that made such a coin, or the one before it, is missing, there is no end. The app says that some
money is still on its way. The owner waits for it, or leaves behind what somebody else paid.

**More coins than fit.** The end has at most 1,000 inputs (4.6). If more coins than that go along, the app first joins
coins: as in the emptying step, the largest first, up to 1,000 in each transaction, without data outputs, each to its own
next note address of the notebook, until the rest fits. Coins of a mailbox may be joined too, because all money leaves. The
chain's newest coin MUST NOT be joined, and a coin that is not in a block is not. What the joins leave lies on the note
chain, so the end waits until all of them are in blocks. Common nodes would refuse it before: they take no transaction that
has more than 101,000 vB together with the waiting ones before it. If too many coins are left because a join would leave too
little (4.6), the end takes the largest and the others stay behind as well.

A confirmed spend that is no step breaks the chain (9.3), and nobody can tell whether the owner meant it. The end record
says that the owner did.

**Coins that a waiting transaction spends.** A payment without a change, or a transaction of another wallet with the same
phrase, leaves no coin that the end could wait for. The end does not wait for it: it might never get into a block. If it is
dropped, its coins are back in the closed notebook. So the app names each such coin before the end and before a join, apart
from the sum of what stays. It leaves out those that a waiting transaction spends which the end itself is built on: they
cannot come back once the end is in a block.

### 6.4 Order of checks and results

After 4.4, for every transaction with data outputs:

1. All payloads together are more than 100,000 bytes: **cannot read**. This holds for public text too, comes before any
   look at the text, and the transaction is a step (4.2).
2. The text check of 5.1. If there is no record, the note is public and nothing below applies.

For the record:

3. Fewer than 3 bytes, or the version is not `01`: cannot read.
4. The kind is unknown, not allowed after text, or has the wrong number of recipients (table in 6.1): cannot read.
5. Kinds `04`, `06`, `07`, `08`: exact length. Kind `03`: 7.4. Otherwise cannot read.
   Kind `07` counts only when 4.4, step 3, found it in the first payload; otherwise cannot read.
6. Password block present: its three cost bytes are in range (8.2). Otherwise cannot read. **This comes before any
   Argon2 call.**
7. Kinds `01`, `02`, `05`: length and count (8.4, 8.7, 8.10). Otherwise cannot read.

After opening: if the tag of the AEAD is right and the text breaks 5.2, or the inner part breaks 8.5, the result is **cannot
read**, never "wrong password". The password was right.

For kind `01`, so without a password, a wrong tag of the AEAD is `cannot-read` in the vectors; the owner's app may word
it "could not be opened", which is the same outcome for the vectors.

A cannot-read result after a public text covers the whole note: the text alone is not shown as if it were complete.

| Result | Shown as |
|---|---|
| not a note | an ordinary payment |
| cannot read | "A note this version cannot read". Never as text, never silently dropped |
| private note, no key fits | "A private note", for a watcher; "could not be opened" for a recipient |
| needs password / wrong password | the password field. A damaged note with a password can also show as wrong password |
| not enough memory for Argon2 | its own message; the note stays locked |

A program MUST NOT send a note as public because sealing failed.

### 6.5 Sizes a writer keeps

- The transaction has at most 100,000 vB and its data scripts at most 100,000 bytes, the relay limits of common nodes.
- A private note has at most 64 recipients. With 100 characters that is 89,483 vB,
  without the sender proof 88,312 vB.

## 7. Contact card

### 7.1 Bytes

```
network        1       2.3
number g       1       0..255
mailbox        20      hash of the P2WPKH address for notes
receive key    1,216   pk(g)
proof key      32      proof(g), 3.2
next           32      commitment to the next card, 7.3
name length    1       bits 0..6: 0..32. Bit 7: the promise of 7.8, set from the first card on
name           0..32   UTF-8, 5.2, without line feed and tab
```

1,303 bytes plus the name. Together these bytes are `card`. On the chain: `FF 01 03 || card`.
**The proof key is in every card, also without the promise:** a sender needs the key of each recipient to make its tag, so
a card without one would keep other people's proofs from its owner. It costs 32 bytes, 64 sats at 2 sat/vB, once per card.
There is no extended public key and no signing key in it. The name is what the owner chose; it is not proven by anything.

### 7.2 Card hash

```
origin    = outpoint spent by input 0 of the transaction that carries the card (kind 03) or its hash (kind 06)
card_hash = H("card-hash", card || origin)
```

`origin` ties the card to one transaction: only one confirmed transaction can ever spend that outpoint, and only the
notebook's owner can sign it. If someone copies a card or a card hash into their own chain, the origin is different and
the hash does not fit. In kind 03 the origin is not repeated in the record; the reader takes it from the transaction.

This one hash is used everywhere a card is named, except in the pointers of 6.2 and 7.7, which hold a transaction id.

### 7.3 Commitment to the next card

```
c(256) = 32 zero bytes
c(g)   = H("next-card", network || u8(g) || mailbox(g) || pk(g) || proof(g) || c(g+1))     for g = 255 down to 0
next   = c(g+1)                                                                in card g
```

`mailbox(g)` is the hash in the P2WPKH address at `…/0/(2g)` (3.1). The hashed bytes are exactly the first 1,302 bytes of
card `g`: everything but the promise and the name. The promise cannot be in it, because card `g` − 1 is made before the
owner decides about it; 7.8 says what holds instead.

So card 0 fixes the receive keys, the proof keys and the mailboxes of all 255 later cards. All of it follows from the
phrase. The commitment says nothing about the next card before that card is shown: `pk(g+1)` is in no public place until
then, and without it the hash cannot be tried out, also not by someone who knows the account's extended public key and
with it every mailbox.

It takes 256 key generations and 256 addresses once. A program may store the values `c(g)`. **That store is sensitive,**
as are receive keys, proof keys and mailboxes of cards that are not published: together they let someone with the
spending key publish the next card before its owner does. They are kept like the secrets of 8.12, not in a plain file, a
log or a backup, and they can always be computed again.

The hash of the next receive key alone would not be enough: as soon as card 1 is visible its key is public, and someone
with the spending key could publish card 1 again with that genuine key and a commitment to a key of their own, and take
over with card 2.

### 7.4 Checks

A reader MUST check each card before it stores it or seals to it, whatever way it came:

1. The length is 1,303 plus the name length (bits 0..6 of its byte), the name length is at most 32, and nothing follows.
2. The network is the reader's.
3. Bytes 0..1183 of the receive key pass the encapsulation key check of
   [FIPS 203](https://doi.org/10.6028/NIST.FIPS.203), section 7.2: the length (type check), and decoding and encoding the
   first 1,152 bytes again gives the same bytes (modulus check).
4. Bytes 1184..1215 of the receive key, its X25519 key, read as a little-endian number, are smaller than 2^255 − 19. The
   same holds for the proof key.
5. X25519(32 zero bytes, that key) is not 32 zero bytes, for both. (The scalar is clamped to 2^254, so the result is
   zero exactly for points of small order.)
6. `next` is 32 zero bytes exactly when `g` is 255.
7. The name is empty or valid by 7.1.

Checks 4 and 5 are rules of this format. [RFC 7748](https://www.rfc-editor.org/rfc/rfc7748), section 5, tells X25519
itself to accept larger numbers, and section 6.1 makes the zero check optional. Here a card key that no honest program
makes is refused. A program runs the same checks on its own new card.

A card that fails is refused as a whole. Checks 1 to 7 say that a card is well formed, not whose it is (7.5, 9.3).

### 7.5 Short code

```
v    = first 11 bytes (88 bits) of H("short-code", card_hash)
code = 8 numbers of 11 bits, the highest bits first; each is a word of the BIP-39 English list, counted from 0
```

Two people compare the eight words in person or by phone. To find a second card with the same code takes about 2^88
hashes. Whoever is content to hit any one of `N` cards needs 2^88 / `N`, that is 88 − log2(`N`) bits: 68 bits with a
million cards. All eight words MUST be shown. The screen MUST name them "card code" and say that they are not a recovery
phrase. A contact that was not compared carries a mark.

### 7.6 Replacing a card

**Which records count.** A card record (kind 03) or a card-hash record (kind 06) counts only if the whole transaction can
be read by 6.4: kind 03 alone and without recipients, kind 06 alone and without recipients or behind a public text. That
holds for contacts (here, 7.7, 7.8, 9.3, 9.4) and for the owner's own list (3.3, 4.2, 7.8, 9.7) alike, so nobody can show
the contacts a card record that the owner's app does not report. One that cannot be read is no card record: it brings no card and no
promise, starts no proof and takes no place in condition 4. The chain goes on over it (9.3), and it is shown as "a note
this version cannot read".

**Later versions keep to this.** A later version MUST NOT write or accept a kind 03 or 06 record of record version 01 in a
layout that this document calls "cannot read": two versions would then hold different cards of one contact. A new layout
takes a new kind or a new record version. A reader of this version keeps the card it has until a record comes that it
can read.

A reader that holds card `g` accepts a new card without asking only if **all** of this holds:

1. The new card passes 7.4 and its number is exactly `g` + 1.
2. `H("next-card", first 1,302 bytes of the new card)` equals `next` of the old card. The card *opens the commitment*.
3. The transaction that carries the new card (kind 03), or its hash (kind 06), is **proven** to lie on the chain of the old
   card (9.3).
4. It is the **first** card or card-hash record after the old card's transaction on that walk that opens the commitment.
   *The old card* is the last one the reader took over on the way, by this section or by 7.8, and *its transaction* is
   that record: the reader first takes over everything before the new card, in order, and then judges the new card from
   there, in all five conditions. The reader looks at every such record in between:
   - kind 03 that does not open the commitment: skipped;
   - kind 03 that opens it, but has no promise while one is in force (condition 5): skipped, since it could not be accepted;
   - any other kind 03 that opens it: the place is taken, the new card is refused here;
   - kind 06 with the hash of the old card itself, with the promise or without, computed with the `origin` of that
     transaction: the old card recorded again, skipped here (7.8 looks at it);
   - any other kind 06: the reader cannot see which card is behind it, so the place may be taken, and the new card is
     refused here;
   - a record that cannot be read: skipped. No reader of this version can accept it, so no place is taken, and skipping
     it cannot bring in another key or mailbox, because condition 2 fixes them.
5. If the promise of 7.8 is in force for the contact, the new card has it too.

**Against the other cards.** `next` is only a hash that its owner chose, so the five conditions do not say that mailbox and
keys are that owner's. A card that comes in passes these checks too, whether it is handed over or taken over without
asking (here and in 7.8):

- it has no mailbox, address or key of the reader's own notebook;
- it has no mailbox and no key of a card that another contact has or had;
- without asking also: it has no mailbox and no key of the next card on another contact's chain, also if that one was
  refused (then neither gets it), no card that another contact has or gets names it as `next`, as the newest one or on the
  way (7.8 brings the same keys and is free of both), and it has no mailbox and no key of another card that this contact had.

The reader checks the cards in order. From the first that fails on it takes none, and it says that the contact's next card
was not accepted. The card before it stays in use. This is remembered: nothing is taken over for that contact again before a
person accepts a card by hand, also when the reason is gone. The answer does not depend on the order of the contacts.

A contact can have copied the mailbox or a key from a person who is no contact yet, so that this person's card is refused:
the way out is that the reader removes that contact and then looks at the card again.

Then new notes go to the new mailbox and the new key, and "compared" carries over from the old card. If several cards
followed each other, they are checked one after the other. If condition 3 gives *waiting for confirmation* or *not checked
yet*, the old card stays in use until there is an answer.

**The name the reader stored for the contact never changes by itself.** If the new card has another name, the app may show
it as a proposal, with the old one beside it.

In every other case it is a **stranger's card**: the app always asks, never replaces the contact by itself, and shows the
new short code. That holds when the name is the same, when a number is missing, and for a second card with a number the
chain already has, whether it is found on the chain or handed over as a file or link.

What this gives: whoever can only spend the coins of a notebook cannot get later private notes sealed to another key, nor
sent to another mailbox, unless the contact accepts a stranger's card when asked. Card `g` + 1 cannot be made at all before
the owner has shown it.

What stays open for that person:

- **The name.** As soon as card `g` + 1 is visible, also while its transaction waits for confirmation, that person can
  put the same key, mailbox and `next` with another name into a transaction of their own. If theirs is confirmed first,
  it is the successor. Notes still reach the owner, and the contact keeps its stored name.
- **The moment, and whether it works at all.** They can break or end the chain, or put a card hash in the way. Then every
  contact is asked.
- **A hash in the way does not block for ever.** A record that gives the held card the promise (7.8) is taken over in spite
  of a hash before it that the reader cannot open, and the next card is judged from there. This person can write such a
  record too. What they gain is the promise the owner did not make, and a card `g` + 1 under another name that no contact
  is asked about; the key and the mailbox are still the owner's (condition 2).
- **The first card,** for someone who does not compare the short code.
- It does not help when the phrase itself is known.

Somebody who got the chain through another wallet (1.3) has the same means, and no more: later notes keep going to the
owner's key and mailbox.

- With the promise in force, none of these people can write a private note that shows as the owner's, nor take the promise
  away from a contact who has it. They can stop a promise from arriving, as they can stop a card: by breaking the chain,
  or by recording card `g` + 1 without the promise before the owner's own record with it is confirmed. In the second case
  the owner's app sees a card it did not make, and records its card with the promise again (as kind 03 if the
  other one has another name). A contact who had no promise takes it by 7.8, one who had it takes it by condition 4.

**The owner's app watches its own chain** (3.3) for card and card-hash records. It keeps the card hash of each one it
wrote. Any other is shown to the owner as "a card you did not make here", with its name if it has one: someone else may
have the spending key. After a restore this list is gone. A kind 03 record then counts as its own only if its first
1,302 bytes are the ones the phrase gives for that number, and the owner is shown the name. A kind 06 record counts as
its own if the test in 7.8 finds its card, and the owner is shown that card with its name and promise, since someone
with the spending key can record the hash of a card that is known. Otherwise it cannot be checked, and the owner is asked
once.

The owner keeps watching old mailboxes, and old card keys can always be derived again.

### 7.7 Handing a card over

**On the chain** (kind 03). The pointer is `graffito:card/` and the
[bech32m](https://github.com/bitcoin/bips/blob/master/bip-0350.mediawiki) form with the prefix `gcard` of
network (1) || txid (32), 65 characters after the slash. The 264 bits are cut into groups of 5, the highest bits first, and
one zero bit is added at the end; a reader refuses a pointer in which that bit is not zero. It also refuses another
prefix, another length or a wrong checksum. The reader fetches the transaction, hashes it itself, compares it
with the id, and takes the card and its origin from it, if the record counts by 7.6. Otherwise it refuses the pointer.

**Offline.** The card itself is not published. Its hash is (kind 06), so that the card cannot name a chain that is not
its owner's.

```
card file = "GFC1" || card || origin (36) || txid of the transaction with the hash (32)
card link = "graffito:card/f/" || base64url(card file), without padding
```

The card file goes as a file, a link (about 1,860 characters) or an animated QR code. The reader checks 7.4, computes
`card_hash`, and looks at the transaction: its input 0 spends `origin`, and it carries exactly this hash (kind 06), or this
card itself (kind 03), in a record that counts by 7.6. If the transaction is there and this does not hold, the reader refuses the file. Until it has looked, a new contact's card is usable for writing (a card that replaces another one waits for 7.6), but nothing from its
chain counts as proven. The txid is only a place to look; it is not in the hash.

"Free" means free apart from this record: 46 vB behind a public note, 156 vB as a transaction of its own; 92 or 312 sats
at 2 sat/vB, once per card.

A writer SHOULD hand out a card only after its transaction is confirmed. If an earlier unconfirmed transaction of the
chain is replaced, the origin changes, and the card needs a new record.

### 7.8 The sender proof: a promise in the card

**On from the first card.** The product owner decided this: every card has bit 7 set, the first one too, unless the owner of
the notebook turned the proof off before the card was made.
**Off,** private notes rest on the chain proof (9.3) alone, and no byte of a note is spent on this. Before the app turns
it off it says what is lost: if the phrase is also used in another wallet, private notes of somebody else can show as the
owner's (1.3), and every contact needs a new card. **On,** the owner promises that every private
note of kind 02 or 82 from now on carries a tag for each recipient (8.5), and the card says so in bit 7 of the name
length. The promise is what gives the tag its worth: without it, somebody who writes in the owner's name would just leave
the tag out.

**Turning it on again,** after it was off. The app records the *present* card again, now with bit 7 set: a card-hash
record (46 vB behind a public note, 156 vB alone), or the card itself. No new number, mailbox or key. Each private note of
kind 02 or 82 after that record MUST carry the tags, and `sender_card` is the hash of the new record. A note of kind 05 or
85 has no tag of its own; the tag of its setup note counts for it (8.10).

**A reader takes the promise over without asking** when a step on the chain after the card it holds, proven by 9.3, has
a record that counts by 7.6 and is

- kind 06 with `card_hash` of the held card with bit 7 set, computed with the `origin` of that step. The reader knows
  every byte of it, so this works too for a card that was only handed over; or
- kind 03 with a card that passes 7.4, has the same first 1,302 bytes as the held one, and has bit 7 set.

The held card is then the one with the promise, and "compared" stays, if the checks against the other cards in 7.6 pass. A card `g` + 1 accepted by 7.6 can bring the promise
as well. To take these over in order, a reader looks at every record on its way.

**In force at a note.** For each contact the reader keeps the cards it took over, with their transactions. The promise is
in force at a note when the last of them that stands at the note or before it on the walk has bit 7 set; if the walk does
not reach the note, the last one it has. So notes from before the promise stay as they were.

**It never goes away by itself.** A record of the same card without bit 7 changes nothing, and a card `g` + 1 without it
is a stranger's card (7.6, condition 5). The same holds for a missing `sender_card`, for one that names an older card
without the promise, and for a note without tags: what counts is what the reader has taken over, never what the note
says.

**Turning it off.** The app records the present card without bit 7 and the owner hands it over again. Each contact is
asked and compares a new short code. Until then that contact sees "sender cannot be checked" on the owner's notes.

| The contact | sees after the owner turned it on again |
|---|---|
| follows the chain | nothing changes in the list; its card takes the promise on the next check |
| has not checked the chain so far | the notes as before; the record lies before them, so no note is judged without it |
| holds an older card than the one with the promise, and a hash of a card it does not know lies between (7.6) | the notes as without the proof, until the owner hands over the new card |
| has a card from before a break of the chain | needs the new card in any case (9.6) |
| has a card whose chain was given away before (1.3) | **is not protected.** The promise stands on the owner's new chain, which that contact does not follow, and whoever has the old one can still write private notes that show as the owner's, until the contact takes the new card |

So the proof protects a contact from the moment its card has the promise: from the first card, unless the owner had turned it
off. It is a precaution, not a repair.

After a restore from the phrase the setting is on if any own card record has bit 7, whichever is the newest: contacts may
hold that promise, and a tag that nobody asked for costs 19 bytes and harms nothing. **A restore never turns it off:**
whoever holds the spending key can record the owner's public card without the bit, so such a record does not say what the
owner chose. An owner who had turned it off is asked once, and can turn it off again as above. A kind 03 record counts
only if its card is one of the phrase (7.6), and shows the bit. **Every own kind 06 record is tested,** also when there are kind 03 records: for
each counted card number (3.3) the app builds the card from the phrase, once with bit 7 clear and once with it set,
computes `card_hash` with the `origin` of that record, and compares. It does so with an empty name, with each name in an
own kind 03 record (7.6), and, if the owner types the name the card had, with that one. It MAY test all 256 numbers
instead, whose cards 7.3 makes in any case; then a record that a server hides does not change the count.

- An own kind 03 record has bit 7, or a kind 06 record fits a card with it: the setting is on.
- There is no own kind 03 record and no kind 06 record at all: the setting is on, as for a new notebook. A kind 03 record
  with a card of another phrase changes nothing.
- Otherwise the app asks the owner. The answer set beforehand is **on**, the safe one.

If nothing fits, the app does not know which card the old record stands for, and cannot name it as `sender_card`. It then
records the card again, with bit 7 by the setting, and the owner hands it over. Until a contact who holds the promise has
that card, it sees "sender cannot be checked".

What the setting tells others: the card says it to everyone who has the card. A private note of kind 02 or 82 is
3 + 16 × recipients bytes longer.

## 8. Sealing

### 8.1 Context

`ctx` binds a record to its place. It is the hash of exactly these fields:

| Field | Bytes | |
|---|---|---|
| `FF 01` | 2 | marker and version |
| kind | 1 | the byte in the record, password bit included |
| network | 1 | 2.3 |
| first input | 36 | outpoint of input 0 |
| count | 1 | number of recipients, 0 for a self-note |
| per recipient: length, script | 2 + length | in output order, length as u16 |

```
ctx = H("ctx", fields)      32 bytes
```

Outputs' amounts, the change, further inputs and the fee are not in it, so a fee can be raised without sealing again
(8.11).

### 8.2 Password block

```
salt 16 || t 1 || m 1 || p 1        19 bytes, right after the kind byte
pw_key = Argon2id(password, salt, passes t, memory 2^m KiB, lanes p)
```

- The password is the UTF-8 bytes as entered, at least one. It is **not** normalized; a writer SHOULD offer generated
  passwords in plain ASCII.
- A writer uses one of: `t`=3 `m`=16; `t`=4 `m`=17 (the default); `t`=6 `m`=18. Always `p`=1.
- A reader accepts `t` 1..16, `m` 10..18, `p`=1 and refuses everything else before it allocates memory. At most 256 MiB
  are ever used.
- The salt is new random bytes for each sealing.

The password is one more secret on top of the key, not in place of it. `pw_key` is the empty string without a password.

### 8.3 Body key

`S` is the 32-byte secret of the record: `self_secret` for a self-note, `K` for a note to contacts, and
the `S` of 8.10 for a note under a pair key, which has no commitment.

```
body_key   = KDF("body", S || pw_key, "key"    || ctx)
commitment = KDF("body", S || pw_key, "commit" || ctx)
```

### 8.4 Private self-note (kinds 01 and 81)

```
head   = FF 01 kind || [password block]
record = head || nonce (24) || AEAD(body_key, nonce, ctx || head, text)
```

43 bytes more than the text, 62 with a password. The nonce comes from 8.11, with `self_secret`. A reader refuses fewer
than 44 (63) bytes. The text is checked by 5.2 after opening. There is no commitment: the only reader is the writer.
There is no ML-KEM layer either: `self_secret` cannot be computed from anything on the chain, so there is no
elliptic-curve step to protect.

### 8.5 Inside a note to contacts

```
inner = sender_card (32) || items || 00 || text
item  = type (1) || length (u16) || value
```

`sender_card` is the `card_hash` (7.2) of the sender's present card, or 32 zero bytes if the notebook has not written one.
A writer whose notebook has a card MUST name the present one. That is the last card or card hash the app has written (7.6),
also while its transaction waits: the next note of the chain spends its change, so that note is confirmed only after it.
If the transaction can never get into a block, the card written before it is the present one again. The other card then
needs a new record before it is handed out again (7.7), and a contact who got it meanwhile sees "sender cannot be checked"
until then (7.8). If the app does not know the newest own card (after a restore, 7.8), it names neither an older one nor
none: it records a card again before it seals a note to contacts.

| Type | Value | When |
|---|---|---|
| `01` | txid (32) of the transaction with the sender's card or card hash | the recipient may not know the card, and it is on the chain |
| `02` | card \|\| origin (36) \|\| txid (32) | the recipient may not know the card, and it is not on the chain |
| `03` | `P` (32), the key for later notes to this contact (8.10) | only in kind 02, with one recipient: a setup note |
| `04` | tag(0) \|\| … \|\| tag(count−1), 16 bytes each, in the order of the recipients | the sender's card has the promise of 7.8 |

Items are in rising order of type, each at most once. A reader refuses any other type, a wrong length, a missing `00`, a
card that fails 7.4, a card in item `02` whose hash is not `sender_card`, item `03` in kind 82 or in a note to more than one
recipient, or item `04` with a zero `sender_card`: cannot read.
**A wrong tag is not among these:** it changes who the note is said to be from, never whether it can be read.

**The tag of recipient `i`.** `g` is the number of the card that `sender_card` names, `pk_i` and `proof_i` are the keys
in the recipient's card, and `rest` is `items || 00 || text` without item `04`.

```
dh_i   = X25519(proof_secret(g) of the sender, proof_i)
         the recipient: X25519(proof_secret of its own card, proof key in the sender's card)
tag(i) = first 16 bytes of KDF("sender-proof", dh_i, sender_card || pk_i || proof_i || ctx || commitment || rest)
```

A `dh_i` of 32 zero bytes is refused; with keys that pass 7.4 it does not occur. The key extracted inside HKDF is the MAC
key, and the expansion is the MAC (HMAC-SHA256). All parts before `rest` have a fixed length.

- **`sender_card` and the keys of the recipient** tie the tag to both sides and to the direction. For the recipient the
  keys stand and not its card hash: the hash changes with the name, the promise and each new record, and the recipient
  may no longer know under which one it was known. The keys follow from the phrase. The mailbox is in `ctx`.
- **`ctx` and the commitment** (8.3) tie it to this transaction, its recipients, the password and `K`.
- **`rest`** is needed although the commitment fixes `K`: every recipient knows `K`, and one who also had the spending
  key could put another text under the same `K` with the old tags.

**What a right tag proves, and to whom.** To the recipient: whoever has the phrase behind the sender's card made exactly
this text for exactly this first input and these recipients, provided the recipient's own secret is not known to others.
To anyone else: nothing, because the recipient can compute the same tag. It says nothing about amounts and other
outputs, and nothing about a person (7.5). **In a note to several,** each recipient sees all tags but can check only its
own; the others look random to it. They show only what the outputs show already. A dishonest sender can give one
recipient a right tag and another a wrong one.

### 8.6 Private note to contacts (kinds 02 and 82)

```
head   = FF 01 kind || [password block] || count (1) || entry(0) … entry(count−1) || commitment (32)
entry  = kem_ct (1,120) || wrap (48)
record = head || nonce (24) || AEAD(body_key, nonce, ctx || head, inner)
```

The writer, in this order:

1. Refuse if two recipients have the same script, if there are none or more than 64, or if a card fails 7.4.
2. Compute `ctx`.
3. Draw 32 new random bytes and compute `nonce` and `eseed_i` by 8.11, with `copy_secret`. For each recipient `i`:
   `(ss_i, kem_ct_i) = X-Wing.EncapsulateDerand(pk_i, eseed_i)`.
4. `kem_hash = SHA-256(kem_ct_0 || kem_ct_1 || …)`
5. `K = KDF("note-key", copy_secret, ctx || kem_hash)`
6. For each recipient: `bind_i = ctx || kem_hash || u8(i)`, `wk_i = KDF("wrap", ss_i, bind_i)`,
   `wrap_i = AEAD(wk_i, 24 zero bytes, bind_i, K)`
7. `body_key` and `commitment` by 8.3 with `S` = `K`.
8. If the sender's card has the promise (7.8): the tags by 8.5, and item `04` into `inner`. A sender whose card has no
   promise makes no item `04`.
9. The record, with the nonce of step 3.
10. Check the finished record, and do not send it if anything is wrong. Read `count`, the entries and the commitment back
    from its bytes; **open each `wrap_i` with the `ss_i` still held from step 3 and compare the result with `K`**; then
    open the record as the sender (8.7) and compare `inner`. Opening as the sender alone never looks at a wrap, so it
    does not notice one that a recipient cannot open. What this check cannot show is that a recipient gets the same
    `ss_i` from `kem_ct_i`.

Why this is so:

- **`K` covers `kem_hash`.** A second note with the same first input and the same recipients gets other `eseed_i`, so a new
  `K`. A note sealed first to a wrong card and then corrected therefore shares no key with the first one.
- **The zero nonce of the wrap is safe** because `wk_i` seals one value only. If all `eseed_i` ever repeated in the same
  context, `kem_hash` and `K` would repeat too, and the wrap would be the same bytes, not a second text under one key.
- **The whole head is in the aad of the body,** with the password block, all entries and the commitment.

### 8.7 Opening

A recipient knows `i` from the outputs: the recipient outputs that pay one of its receive addresses.

1. The checks of 6.4. `count` is 1..64, equals the number of recipient outputs, and all recipient scripts are different.
   The record has at least head + 24 + 34 + 16 bytes. Otherwise cannot read.
2. Compute `ctx` and `kem_hash`.
3. For each own `i` and each own `card_seed(g)`: decapsulate. If the X25519 result is all zero, this key does not fit.
   Compute `wk_i` and open `wrap_i`. If the tag is wrong, this key does not fit. ML-KEM reports no error for a foreign or
   damaged ciphertext, so the tag is what tells. If no key fits: could not be opened.
4. Compute `body_key` and `commitment`, with the password if there is one. **Compare the commitment with the record before
   opening the body.** If different: wrong password, or without a password cannot read.
5. Open the body. If the tag is wrong: cannot read.
6. Check `inner` (8.5) and the text (5.2). If it fails: cannot read, also with a password. Only then show something.
7. **Who it is from.** Without item `04`: *no tag*. Otherwise look for `sender_card` among the cards of the contacts,
   those that were replaced included. Not there: *card not known*. Otherwise compute the tag for the own `i` with the
   `proof_secret(g)` of the card number that opened the note in step 3, and compare: *right tag* or *wrong tag*. 9.6 says
   what is shown. A right tag for a card that the user replaced **by hand** (a stranger's card, 7.6) counts only for a
   note that stands before the transaction of the card taken instead; for a later note, and for a waiting one, the result
   is *card replaced*. **This limit holds for every card of the contact held before the one taken by hand,** also for
   those replaced without asking before that: the old phrase has the keys of them all. With several cards taken by hand
   after it, the note has to stand before **every** one of them: one that still waits takes no limit away. The two can lie on different chains, so *before* is the order of 9.7: the
   lower block, in one block the earlier place, and a waiting transaction comes after all blocks. The transaction of the
   card is the one with the card or its hash. The old phrase may be the reason for the new card. A card replaced without
   asking has no limit as long as the user takes none by hand after it. The result is not final: it is made again when the
   contact gets a new card, when a card is taken as a contact, and when one of the two transactions gets into a block or
   changes its place.

These steps are for kinds 02 and 82. Kinds 05 and 85 are opened by 8.10. They have no tag of their own: they take the
result of step 7 from their setup note, and when that is made again, so is theirs. **For them a right tag is not enough;**
the chain has to lead to the note as well (8.10, 9.6).

A reader keeps the hash and the proof key of every card it ever accepted for a contact, so that notes from before a
replacement can be checked. If the sender's present card has not reached the reader yet, the result is *card not known*,
not *wrong tag*.

The sender opens a note as its own only if its transaction is an own one (4.4); otherwise a foreign note with a password
would make Argon2 run. It skips steps 3 and 7 and computes `K` as in 8.6, step 5. It does not get back who the recipient
was, only the address.

### 8.8 One text for all recipients

**Decision: every note of kind 02 or 82 carries a commitment of 32 bytes.** Without it a dishonest sender could wrap
different keys for different recipients and build one ciphertext that opens to two texts, because Poly1305 does not fix
the key. The commitment is a SHA-256 based value over the final key, so two different keys (or two passwords) with the
same commitment cannot be found in practice, and one key opens one text. It costs about 37 vB with the
output framing, 74 sats at 2 sat/vB, 2% of a private note.
It is there with one recipient too, so that there is one layout and a sender and a recipient cannot disagree about what a
note said. Self-notes have none, and a note under a pair key has none either: it has one recipient, whose copy and the
sender's are opened with the same `P`.

It is not a proof towards others: a recipient cannot show a third person what the note said without giving away `K`.

### 8.9 X-Wing: revision, checks, library

- **Pinned:** [draft-connolly-cfrg-xwing-kem-11](https://www.ietf.org/archive/id/draft-connolly-cfrg-xwing-kem-11.txt)
  of 23 September 2026, SHA-256 of the text file
  `1353f61f0d706199d86b6802eab83cabbb5195b2d99fb35bca20f5e4f83db786`. It is an individual draft, not an RFC. A later
  revision, or the RFC, changes nothing here, even if it computes something different. The test vectors of the draft
  (appendix C) are the same in revisions 06 to 11, compared as text; `check.py` recomputes all three.
- Sizes: decapsulation key 32, public key 1,216 (ML-KEM-768 key 1,184, then X25519 key 32), ciphertext 1,120 (1,088, then
  32), shared secret 32. In `EncapsulateDerand` the first 32 random bytes go to ML-KEM, the last 32 to X25519.
- **Encapsulation** runs the key check of FIPS 203 section 7.2 (7.4), which the draft demands as well.
  **Decapsulation**: the ciphertext length is fixed by the layout (FIPS 203 section 7.3, check 1). The key checks 2 and 3
  of that section need not run, because the ML-KEM key is always made new from the seed. It MUST NOT be stored in expanded
  form.
- **All-zero X25519 result: refused,** when sealing and when opening. The draft does not say what to do; RFC 7748 section
  6.1 leaves it open. Programs differ on this, and the research group has asked for one fixed behaviour in its
  [related hybrid KEM drafts](https://mailarchive.ietf.org/arch/msg/cfrg/v9fEHQj3QTUpdu72AzjyyrY4j2g/). So this document
  fixes it for itself.
- **Library: decided, own code.** The app uses its own few lines over `ml-kem` 0.3 and `x25519-dalek` 3
  (`notes-core/src/note_format/xwing.rs`), not the crate [`x-wing`](https://crates.io/crates/x-wing) 0.1.1 (RustCrypto,
  1 October 2026): its README says that it was never audited, and the all-zero result, the draw of 8.11 and the wiping of
  8.12 are ours to get right in any case. What checks the lines: the three test vectors of the draft, and `check.py`, a
  second implementation, which made the private notes of the vectors here.

### 8.10 Pair keys: later notes to the same contact (kinds 05 and 85)

A private note to one contact can carry a key `P` for later notes in the same direction. It is then a *setup note*. A
later note needs no X-Wing ciphertext and no items.

```
P       = KDF("pair-key", copy_secret, network || first input of the setup note (36) || pk_r || proof_r)
item 03 = P (32)        only in kind 02 with one recipient (8.5)

S       = KDF("pair-note", P, "key"   || first input of the setup note (36) || ctx)
check   = first 8 bytes of KDF("pair-note", P, "check" || first input of the setup note (36) || ctx)
head    = FF 01 kind || [password block] || check (8)
record  = head || nonce (24) || AEAD(body_key, nonce, ctx || head, 00 || text)
```

`pk_r` and `proof_r` are the receive key and the proof key in the recipient's card. `ctx` (8.1) has kind 05 or 85 and one
recipient. `body_key` is that of 8.3 with this `S`. The nonce is drawn by 8.11.

A note under a pair key has **no items and no `sender_card`**: `00` comes first, and anything before it is cannot read. So
it brings no new `P`; that always takes a note of kind 02. A record has at least 53 bytes, 72 with a password.

Why this is so:

- **`P` is a value that only the writer can compute.** The recipient takes it as it comes and cannot check how it was made.
  That is why the setup outpoint is in `S` and `check` again, where both sides put it in themselves. The mailbox is there
  too, in `ctx`.
- **A new setup note makes a new `P`,** also with the same two cards, because its first input is another one. A setup note
  that is replaced by one to another card has the same first input; then the keys of the card make the difference.
- **A note with a password brings no `P`.** Otherwise whoever had not typed that password yet could not open the later
  notes either, not even those without one. A note of kind 85 uses the `P` of a setup note without a password. If there
  is none, a note with a password is a whole note of kind 82.
- **`check` tells which `P` fits, at the cost of two HMACs for each, before Argon2.** Without it everybody could make a
  reader run Argon2 by paying its mailbox, and a `P` that does not fit would look like a wrong password. It is no
  proof: the AEAD is. It says nothing to somebody who has no `P`.

**The reader:**

1. The checks of 6.4. One recipient, and the shortest length. Otherwise cannot read.
2. It keeps the `P` of every setup note it opened, for ever, with the first input of the setup note, the script that note
   paid, the number `g` of the own card that opened it, and its sender result (8.7, step 7). It never drops one because of
   its age. It MUST NOT keep one from a transaction of its own (4.4) for notes that come in.
3. For a note that comes in, it takes only the `P` whose setup note paid **the same script**. For each it computes `check`
   and compares in constant time. If none fits: could not be opened, and no password is asked for. The first one that fits
   is used, and no other is tried after it. Making another `P` whose `check` fits too costs about 2^64 tries for each note,
   and only makes that note unreadable.
4. With a password, Argon2 runs now. A wrong tag of the AEAD is wrong password, or without a password cannot read. The
   body has to begin with `00` and the text to pass 5.2; otherwise cannot read.
5. A note that could not be opened is tried again whenever a new `P` arrives: it can come before its setup note.

**Who it is from** takes two things together:

- **the setup note:** its `sender_card` and its tag, by 8.7, step 7. Only *card replaced* is judged at the place of **this**
  note; and
- **the chain to this note** (9.3), from the card that the setup note names.

A right tag alone says only who made `P`, not who used it. So a note under a pair key shows as from the contact only if
the setup note has a right tag **and** the walk proves this note. The walk has to start at the card that the setup note
names, or take that card over on the way (7.6, 7.8). That its hash was recorded somewhere on the walk is not enough:
everybody can record any hash on a chain of their own. If the chain does not lead to the note, it shows what a note
without a tag shows there. If the setup note has no tag, 9.6 applies as to any note without one, with the chain and the
promise of this note.

A reader who takes another card by hand keeps the old one with its origin and its transaction. Notes from before the new
card are still proven from the old one.

**The sender** finds `P` again by opening the setup note as its own (8.7), so the phrase and the chain are enough. It opens
its own notes of kind 05 with the `P` of its own setup notes, in the same way. The two directions of a conversation have
two keys.

**The writer** uses a `P` only if all of this holds, and otherwise makes a new setup note:

- The setup note was made with the receive key, the proof key and the mailbox of the contact's present card.
- Its `sender_card` is the hash that a note of kind 02 would name now (8.5). So a new card number, a promise that was made
  after it, and a card that was recorded again each lead to a new setup note.
- This note goes on with the chain of that card: from input 0 back, each transaction is a step whose change the next one
  spends, up to the one with the record of the card. The app follows the whole way in its own copies, however long it is;
  if one is missing, it uses no `P`. Without this rule the first note of a new chain, before the card is recorded again,
  would be an honest one that no contact can prove. A notebook that has no card has no such chain, and its notes show no
  sender in any case.
- The setup note is an ancestor of this note, or has 6 confirmations. An ancestor is one that lies on the way back from
  this note over input 0. Otherwise the setup note could be replaced while this note gets into a block, and then nobody
  could open this note again, not even with the phrase.
- Fewer than 52,560 blocks came after the block of the setup note, about a year.

Of several, it takes the latest in the order of 9.7. A reader checks none of these five: it opens whatever fits.

So the notes of a writer who keeps these rules always lie on the chain of the card they need. A contact still sees "cannot be
checked" on an honest one while it waits for a block (a note of kind 02 with a right tag shows its sender at once), while the
walk is not finished, or when the source leaves something out. The first two pass.

**What somebody who has `P` can do, and what not.** These have it: whoever has the phrase of one of the two sides, whoever
has opened the setup note, and whoever got `P` in another way.

- They **can read every note under this `P`,** earlier and later ones. For a note with a password they still need the
  password, but they can try guesses as fast as Argon2 lets them. A new setup note closes the later notes to
  somebody who has only the old `P` or the old setup note. It does not help against whoever has the phrase of one of the
  two sides: that person opens the new setup note as well.
- They **can write a note under this `P`** to the same mailbox, in a transaction of their own, and the contact can open it.
  **It does not show as from the sender,** also when the setup note has a right tag, and also after the renewal: it is not on
  the sender's chain, so the reader sees "Says it is from … The sender cannot be checked".
- They **cannot write one that shows as the sender's, unless they can also write on the sender's chain:** with the spending
  key of the notebook, or because the chain was given to them (1.3). Then `P` stands in for the phrase: with a right tag in
  the setup note, their note under `P` shows as from the sender until the contact takes another card by hand. Without `P`
  the sender proof would have stopped them.
- With `P` alone they **cannot** open a note of kind 02 or 82, a note in the other direction, or one to anybody else; compute
  `copy_secret`, another `P` or a tag; make a public note of the sender, a step of its chain or a card; spend a coin; change
  a note that is there; or put their own `P` in the place of this one.

The app has to tell the user, in plain words: "Later notes to this contact are cheaper because they reuse one key from your
first note. If someone else gets that key or opens that first note, they can read all notes to this contact until the key is
renewed. Renewing does not help if they have your recovery phrase or your contact's."

**What an observer sees:** `FF 01 05` says that an earlier note to the same mailbox carried a key. How often a key is renewed
can be seen too. **Post-quantum:** a later note uses only symmetric functions, so it is as safe as the X-Wing ciphertext of
its setup note. One opened setup note opens all of them.

### 8.11 Drawing nonces and seeds; raising the fee, replacing a note

Nonces and the 64 bytes for X-Wing are not taken from the generator as they come. `S0` is `self_secret` for a self-note and
`copy_secret` for a note to contacts, also under a pair key. `plain` is the text (8.4), `inner` (8.5) or `00 || text`
(8.10). With item `04`, whose tags need `K` and so the result of the draw, `plain` is `inner` with `proof_0 || … ||
proof_(count−1)` as the value of that item (32 bytes each, and the length says so).

```
fresh     = 32 new random bytes for each sealing
what      = H("draw-for", pk_0 || … || pk_(count−1) || plain)       no keys for a self-note and for kind 05
draw(l)   = KDF("draw", S0 || fresh, l || ctx || what)

nonce     = first 24 bytes of draw("nonce")
eseed_i   = draw("kem" || u8(i)) || draw("dh" || u8(i))              ML-KEM part, X25519 part
```

- **A repeated generator output cannot give one (key, nonce) two texts.** This matters most for a self-note, whose
  `body_key` depends on nothing random: with the same first input and the same `fresh`, another text gives another
  nonce. In a note to contacts it also gives other `eseed_i`, and so another `K`.
- **The receive keys are in `what`** because opening an ML-KEM ciphertext gives its holder the 32 bytes that made it. If
  a note went first to a wrong card, the holder of that card must not know the bytes of the corrected one.
- **The proof keys are in `plain`** because the tags depend on them: with the same `fresh`, a card with another proof
  key would otherwise give other tags, and so another `inner`, under the same key and nonce. Everything else the tags
  depend on is in `S0`, `ctx`, `what` or the password.
- A new password with everything else the same changes `body_key`, so the nonce may be the same.
- `S0` keeps the values secret when `fresh` can be guessed. `what` and `fresh` are not stored and not shown: the record does
  not need them.
- The password salt (8.2) stays 16 plain random bytes. A repeated salt gives no key and nonce two texts.

A reader cannot tell how a nonce was made. A writer MUST make it this way.

Fees and replacements:

- **Same input 0, same recipients in the same order, same text: the record bytes are used again unchanged.** Only the change
  amount, further inputs and the payer's change may differ. Nothing is drawn or sealed again.
- **Anything else is a new note:** other text, other recipients, another password. Seal from the start with new random
  bytes (`fresh`).
- **If an earlier transaction of the chain is replaced,** every later one gets another input 0. Each of them MUST be sealed
  again, and the old bytes MUST NOT be used. Raise the fee of the newest transaction instead; it pays for the ones before.
- A replacement keeps input 0 and the shape. A step is never replaced by a transaction without data outputs. If the
  change would fall below 294 sats, add a coin.

### 8.12 Random bytes and secrets in memory

- Random: 32 bytes per sealing (`fresh`, 8.11), 16 bytes per password salt. They come straight from the operating system's
  generator and go into functions that take them as an argument. No library draws its own.
- If the generator returns an error, sealing stops.
- Wiped after use, on every way out, errors included, and never in logs or error texts:
  - the phrase, the BIP-39 seed, the BIP-32 master and every private key and chain code on the way to `child`; `child`;
  - `card_seed`, `self_secret`, `copy_secret`, `proof_secret`;
  - the expanded X-Wing key: ML-KEM `d`, `z` and decapsulation key, the X25519 private key;
  - `fresh`, `what`, every `draw`, `eseed_i`; the two halves of `ss_i` (ML-KEM and X25519) and `ss_i`; `wk_i`;
  - `dh_i` of the sender proof (8.5);
  - the password, the memory of Argon2, `pw_key`;
  - `K`, `body_key`, `P` and the `S` of 8.10; the extracted key inside each HKDF, and the joined inputs `S || pw_key` and
    `S0 || fresh`;
  - the text and `inner` of a private note, when the screen or the sealing no longer needs them.
- The cards not yet published (`c(g)`, their receive keys, proof keys and mailboxes, 7.3) are sensitive too. They may be
  kept, but only like a secret.
- Tags, those of the sender proof too, the commitment, the `check` of 8.10 and the opened `K` of 8.6, step 10, are compared
  in constant time.

## 9. The chain, and what "proven" means

### 9.1 Idea

The sender's card sits in a transaction of their notebook. From there the change of each step (4.2) leads to the next.
Only the holder of the key of a change can sign the next step, and the app always leaves the change to the notebook. A
note on that path was signed by whoever controls the notebook of the card, except when another wallet with the same
phrase gave the chain away (1.3). No signature and no bytes in the note are needed.

**The chain proof and the sender proof answer different questions.** The chain proof (9.3) says: this transaction was
signed by whoever controls the chain that starts at the card. It holds for public and private notes, and new cards need
it (7.6). It is lost when the chain breaks, and goes to somebody else when the chain does. A right tag (8.5) says: this
private note was made with the phrase behind the card. It needs no chain, so it still holds after a break, and it does
not go along when the chain is given away. A note under a pair key (8.10) needs both. It says nothing about public notes,
does not mend a chain, and does not make a new card a successor.

### 9.2 Checking one transaction

1. Hash the raw bytes without the witness: the result is the id that was asked for.
2. Fetch the transaction that input 0 spends, hash it as well, and take the amount and the script of that output. The
   script is P2WPKH.
3. The witness of input 0 has two parts: a signature whose last byte is `01` (SIGHASH_ALL), and a 33-byte public key whose
   hash is in the script. The input's own script is empty: the signature does not cover it but the id does, so otherwise
   a second transaction with the same signature could be made without a key. Any other last byte is refused, since others could then change the outputs.
4. The signature is strict DER ([BIP-66](https://github.com/bitcoin/bips/blob/master/bip-0066.mediawiki)); a high S is
   accepted, since blocks allow it and anyone can flip it without changing the id. It is valid for the [BIP-143](https://github.com/bitcoin/bips/blob/master/bip-0143.mediawiki) hash of input 0.

The same steps with another input `j` in place of input 0 are "9.2 for input `j`". It is needed when a coin of the chain is
spent elsewhere than in input 0.

### 9.3 Forward walk: the proof

Given a card with its origin, the transaction `T` that carries it, and a note transaction `N`:

1. `T` is a step (4.2), its input 0 spends `origin`, and its record counts by 7.6 and is this card (kind 03) or this
   card's hash (kind 06). Otherwise: not proven.
2. Check the transaction by 9.2. If it fails: **not proven**.
3. It is in a block. If not: **waiting for confirmation**.
4. If it is `N`: **proven**.
5. If it has no change (end record): **chain ended**.
6. Ask for the transactions that spend the change. There can be several claimed ones. For each, let `j` be the input that
   spends the change, and check 9.2 for input `j`. **One that fails is left out, as if it had not been named.**
   - None is left: **not proven**.
   - Some are left, none of them in a block: **waiting for confirmation**.
   - More than one is said to be in a block: **not proven**. A coin is spent once, so the source contradicts itself. The app
     says so, and stores nothing from this answer.
   - Exactly one is in a block: this one decides, whatever unconfirmed ones there are. If its block is
     neither a higher one than that of the transaction whose change it spends nor the same, the source contradicts itself
     as well: not proven, and nothing is stored. Blocks that were replaced between two questions can look like that too;
     the next check starts at the card and settles it.
7. If `j` is 0 and that transaction is a step (4.2), the chain goes on, also when its record cannot be read. Otherwise:
   **chain broken**. So a payment without data outputs breaks the chain; it does not end it, because the reader cannot
   tell whether the owner meant it. It is never followed to one of its outputs.
8. Go to 4 with that transaction; 9.2 and the block are already checked.

So nothing unconfirmed and nothing unsigned ever breaks, ends or continues a chain. A spend whose signature ends in
another byte than `01` is not accepted as a break either: the result is not proven, and the contact is told nothing wrong.

At most **200** steps per check; then **not checked yet**, and the walk can go on later. The reader keeps the last proven
transaction and its block for each contact and starts from there.

Every stored result (proven, broken, ended, and the place where the walk stopped) belongs to the chain source that gave
it. When the user changes the source, all of them are dropped and the walk starts again at the card.

**Proven means exactly:** every transaction from the card's to the note's passed 9.2, is confirmed, is a step, and
spends the change of the one before as input 0. Nothing else counts, in particular not `sender_card`, not a name, not a
pointer. It is a result about the chain. Whether a private note is shown as the contact's is decided by 9.6.

*Confirmed* means that the reader's own chain source reports the transaction in a block of the best chain. The result is
bound to that block. While the block has fewer than 6 confirmations it is asked for again, and if the block is gone the
result is gone. The same holds for *broken* and *ended*.

Where the source offers a merkle proof, a reader SHOULD ask for it and check it for every step. **What that means depends on
the header.** If the reader takes the header from the same source and does not validate it, the proof only shows that
the source is consistent with itself: it could have made up the header too. It is worth something against a mistake, and
it leaves evidence. Only a reader that validates the headers (each one links to the one before, meets its proof of work,
and the chain is the one with the most work, from a known block on) knows that a false confirmation would have cost the
work of a block.

### 9.4 Backward walk: only a hint

For a note from an unknown sender: from `N`, go to the transaction that input 0 spends, but **only if that is a step
(4.2) and input 0 spends exactly its change output**. Stop at the first transaction with a card or card-hash record that
counts by 7.6, where the condition does not hold (the start of the chain, or an end record before it), when a
transaction is missing, or after **50** steps. A card found that way is a candidate. The reader then runs 9.3 from it,
and its owner is still a stranger until the short code is compared. With kind 06 the reader learns only that a card
exists. The walk can run into the chain of somebody who gave the writer the first coin, if the writer's program broke
the rule of 4.2.

### 9.5 What stays trusted

A server without keys cannot make up a step, a break or an end: each one needs a signature by a key that was hidden behind a
hash until then. What it can do:

- hold back a transaction. The result is then *not proven*, or an older state;
- show one that the owner signed but that was later replaced, and claim that it is confirmed. That can be a step, a
  break or an end;
- claim that two of them are confirmed. The result is *not proven*.

A server that lies about confirmation, together with someone who can compute private keys from public keys, could forge
any of them: the public key is visible as soon as the real spend is. The merkle check of 9.3 closes that only for a
reader that validates the block headers. Without them it stays open.

The walk needs an answer to "who spent this output". A source without it shows **not checked yet**, never proven.

### 9.6 What the reader shows

**Private notes to contacts,** by the chain (9.3), the tag (8.7, step 7) and the promise in force for the contact of the
chain (7.8). The first row that fits:

| Chain | Tag | Promise | Shown |
|---|---|---|---|
| any | right, kind 02 or 82 | any | from the contact whose card is named, also when the chain is broken or is somebody else's |
| proven from the card named | right, in the setup note of kind 05 or 85 | any | from the contact whose card is named |
| proven | none, or card not known | no | from the contact of the chain; the price of 1.3 |
| proven | any other | any | "Sent from [contact]'s notebook. The sender cannot be checked" |
| not proven | any other, `sender_card` is a card of a contact | any | "Says it is from … The sender cannot be checked" |
| not proven | any other | any | unknown sender |

"Cannot be checked" is never "forged" or "false". The owner may use an older program, may have turned the proof off or may
have restored the notebook. The text is shown in every case. While the transaction is not in a block, the note is shown as
waiting, with a right tag too: a tag does not say that a note was sent. A note under a pair key is shown so as well while its
setup note is in no block.

**After a card taken by hand** (a stranger's card, 7.6) the old chain proves only what stands before the transaction of that
card, and of every further one taken by hand, in the order of 8.7, step 7: public notes too, and private ones that the chain alone shows. A later note on the old
chain is not proven. The new card has its own walk.

**A chain or a card that fits two contacts** names neither. If the walks from the cards of two contacts both prove the note,
or if both have the card that it names, the note is not said to be from one of them. It is shown as from an unknown sender,
with the reason that it fits more than one contact. Only a right tag for a card that one of them alone has still names that
one. The order in which the app keeps its contacts never decides.

For kinds 05 and 85 the tag is that of the setup note, and *proven from the card named* means: the walk proves this note, and
it starts at the card that the setup note names or takes it over on the way. Any other right tag counts there as *any other*.

**All notes:**

| Case | Shown |
|---|---|
| proven, for a contact's card, and public | from that contact |
| private note, shown by the chain alone, whose `sender_card` is not zero and is no card on the proven chain | from the proven contact, with a warning; the named card is not used for a reply |
| waiting, not checked | the same, with the reason |
| the source names two confirmed spenders | "Not proven. The server's answers do not fit together" |
| broken (confirmed and signed, 9.3), also by a payment without the record | private notes of kind 02 or 82 with a right tag, and all notes proven before the break: as above. Otherwise "New notes from this notebook cannot be checked. Ask for the new card", no accusation: the owner may just have paid from another wallet. The contact stays; new notes are not proven until the owner hands over a new card, which is a stranger's card (7.6): the app asks, and a new short code has to be compared |
| ended (confirmed and signed) | "This notebook was closed" |
| unknown sender, also a text that another program wrote | a separate list, not in the notebook |

### 9.7 What the owner's app looks at

After each scan, and before each transaction, the app follows each of its own chains to the end: those for which the walk
back of 4.2 ends well. It takes unconfirmed spends into account as well, since they are its own.

**Two spends of one coin.** One in a block decides over those that wait. If two wait and none is in a block, they contradict
each other: there is no answer, and nothing is written, until one is in a block or the app has left out a transaction that it
replaced itself. Two that are both said to be in blocks give no answer either (9.3).

**Which chain goes on.** A notebook can have two open chains, for example when a second device wrote before it knew of
the first one. Then the one goes on whose last own card or card-hash record is the latest, because that is the card the
contacts were given last. *Latest* is the higher block, in one block the later place; a waiting transaction comes after
all blocks. Of two waiting ones, the one that spends an output of the other, directly or through further waiting ones, is
the later; if neither does, the one with the larger id, compared as bytes. With more than two, the order is built from
the end: among those that no remaining one must follow, the largest id is the last. A chain without such a record goes on only
if no open chain has one, and among several of them the latest last step decides. Only open chains take part, and if
there is none, the next note starts a new chain. Once everything is in blocks this depends on nothing but the chain, so
every device and every restore finds the same one. While a transaction waits, a device that has not seen it can choose
differently. The newest coin of the other chain becomes an ordinary other coin (4.6); when it is spent, that chain
breaks. The state the app tells the owner is that of the chain with the latest record, open or not.

**A chain that the scan does not have.** A server can hide steps and still show a coin that starts a chain. So the app starts
no first chain if its own list has a card (7.6) or its journal has a transaction whose input 0 it cannot find. If a card
of the list is missing in the scan, and no other transaction took its place, there is no answer: nothing is written, and the
notebook is searched again.

*Final* is a block with 6 confirmations. The app remembers its latest own step that was final, with or without a card, and
every own card that was. An older step never takes the place of a later one. As long as one of these is missing in a scan,
there is no answer, whatever the scan has in its place. After a restore the app takes them from the scan of the restore.
Only the owner can end that: after a search of the whole notebook on a server the owner chose, the app names the missing
steps and cards, says that contacts may need a new card, and forgets exactly these if the owner agrees. It never does so
by itself, on a change of the server or after some time: a server that hides steps would get its second chain that way.

A card that was never final can be lost: its transaction only waited, or its block was replaced. If it is not in the
journal, and a search of the **whole** notebook finds neither its transaction nor one that spends from it, the app makes its
list without it and goes on. A quick look at a few addresses is not enough. The app tells the owner which card is gone, and
that it may still arrive. It keeps the name, so that it knows the card again.

| State | Meaning | The app |
|---|---|---|
| open | the last step's change pays the notebook and is not spent | that is the *newest coin* |
| ended | an end record | the next note starts a new chain |
| broken | the newest coin was spent by a transaction that is no step, or not as input 0 | says that another wallet used the coin. The next note starts a new chain. Contacts need the new card |
| passed on | the change of the last step does not pay the notebook (1.3) | **says so at once.** While that transaction is unconfirmed, the owner can still replace it. Afterwards: a new chain, a new card, and the owner has to tell every contact to stop trusting the old one, whose notes are now somebody else's |

## 10. Sizes and costs

From `check.py --costs`: one P2WPKH input with a 72-byte signature, P2WPKH outputs, outputs of 80 bytes. The size model
gives the 202 vB, 1,674 vB and 1,425 vB that a node reported for one and seventeen outputs of 80 bytes and for one of 1,300.

| What | Payload bytes | Data outputs | vB | Fee at 2 sat/vB | Sent to recipients (294 each) |
|---|---|---|---|---|---|
| Public note, 100 characters, no recipient | 100 | 2 | 233 | 466 | 0 |
| The same to one person | 100 | 2 | 264 | 528 | 294 |
| Private self-note, 100 characters | 143 | 2 | 276 | 552 | 0 |
| The same with a password | 162 | 3 | 307 | 614 | 0 |
| Private note to 1 contact, 100 characters | 1,396 | 18 | 1,752 | 3,504 | 294 |
| The same with a password | 1,415 | 18 | 1,771 | 3,542 | 294 |
| Private note to 2 contacts | 2,580 | 33 | 3,147 | 6,294 | 588 |
| Private note to 5 contacts | 6,132 | 77 | 7,320 | 14,640 | 1,470 |
| Private note to 64 contacts (the limit) | 75,988 | 950 | 89,483 | 178,966 | 18,816 |
| Private note to 1 contact, without the sender proof | 1,377 | 18 | 1,733 | 3,466 | 294 |
| Private note to 5 contacts, without the sender proof | 6,049 | 76 | 7,225 | 14,450 | 1,470 |
| Private note to 64 contacts, without the sender proof | 74,961 | 938 | 88,312 | 176,624 | 18,816 |
| Setup note: the first to a contact, with the pair key | 1,431 | 18 | 1,787 | 3,574 | 294 |
| First private note with the full card inside (name of 10 bytes) | 2,780 | 35 | 3,340 | 6,680 | 294 |
| Card on chain (name of 10 bytes) | 1,316 | 17 | 1,629 | 3,258 | 0 |
| Card-hash record, own transaction; also the promise of 7.8 | 35 | 1 | 156 | 312 | 0 |
| Card-hash record or card pointer behind a public note, added | 35 | 1 | 46 | 92 | 0 |
| End of notebook, all to one address | 3 | 1 | 124 | 248 | 0 |
| Payment from the chain's newest coin, with the record of 3 bytes | 3 | 1 | 155 | 310 | 294 |
| Payment from other coins, one input, no record | 0 | 0 | 141 | 282 | 294 |
| Coin paid to the notebook itself before it starts a chain (4.2) | 0 | 0 | 110 | 220 | 0 |
| Note under the pair key (8.10), 100 characters | 152 | 2 | 316 | 632 | 294 |
| Note under the pair key with a password | 171 | 3 | 347 | 694 | 294 |

Private notes have the sender proof (7.8) where the row does not say otherwise.

Parts of a private note to one contact, 1,296 bytes plus the text: header and count 4, X-Wing ciphertext 1,120, wrap 48,
commitment 32, nonce 24, tag 16, `sender_card` and end of items 33, the sender proof 19. The proof is 3 bytes and
16 for each recipient: 19 vB, 38 sats at 2 sat/vB, with one. The key for later notes adds 35 bytes: 35 vB, 70 sats. Each
output of 80 bytes adds 12 vB of its own.

The payment record adds 14 vB, 28 sats at 2 sat/vB. Each further input adds 68 vB, so paying from several other coins
(4.6, step 1) can cost more than one payment from the newest coin with the record; that is the price for not showing the
record.

## 11. Open points

| | What | Decided by |
|---|---|---|
| O1 | The third signer of 4.5: its limit was only read in its source, nothing was signed with it. The two others are done: they signed 1, 2, 5, 17 and 35 outputs of 80 bytes and the output of 3 bytes (4.6), all with the sequence number `FFFFFFFD`, in both forms | signer test |
| O2 | Whether 256 key generations and 256 addresses (7.3), and the search over 256 cards after a restore (3.3), are fast enough on the slowest supported phone. If not, fewer card numbers | measurement |
| O3 | **Closed:** own code for X-Wing over `ml-kem` and `x25519-dalek`, not the crate `x-wing` (8.9) | decided when it was built |
| O4 | The name of the setting of 7.8 and its place in the app | design |
| O5 | **Closed:** a pair key does not stay in use when the sender records the same card again. The writer makes a new setup note (8.10) | product owner |

## 12. Test vectors

`python3 scripts/note-format/check.py` prints one `PASS` or `FAIL` line. It first checks its own primitives against the
published vectors of each standard (named in `primitives.py`), then recomputes
[note-format-vectors.json](note-format-vectors.json) and compares.

| Group | Section |
|---|---|
| `keys`, `proof_keys`, `card_commitments`, `own_payment_before_a_card` | 3, 7.3 |
| `own_card_records`, `received_after_restore` | 3.3, 7.6 |
| `next_index`, `next_notebook` | 3.1, 3.3 |
| `coin_as_input_0`, `first_coin_of_a_chain` (`waiting` are the coins not in a block), `newest_coin`, `two_open_chains` | 4.2, 9.7 |
| `end_with_waiting_coins`: input 0 is the chain's newest coin. `first_coin_of_an_end` | 6.3 |
| `oversized_step`: stored without the long run of equal bytes. The transaction is `raw_start`, then `fill` repeated `fill_count` times, then `raw_end`, witness included; before it stand `funding`, `t0 card hash` and `t1 public note` of `chain` | 4.2, 6.4 |
| `payments_without_text`, `mailbox_coins`, `many_coins` (as numbers: how many coins, and the sats of each; `first` is an input 0 that starts a chain, until a join takes its place, and `received_and_waiting` are not in a block) | 4.6, 6.3 |
| `card`, `card_shared`, `card_checks`, `x25519_keys_refused`, `card_commitment_checks`, `card_replacement`, `promise`, `card_hash_after_restore` | 7 |
| `card_records_that_count`: every layout, for the contact and for the owner. `handed_over` is the result when the card of the row is given to the contact, `walk_back_ends_here` when the app wrote that hash and goes back one step | 7.6, 7.8, 9.3, 9.4, 4.2 |
| `text_accepted`, `text_refused`, `split_text` (small limits test the rule), `op_return_scripts` | 4.3, 5 |
| `shapes`, `limits` | 4.4, 6.4 |
| `contexts`, `self_notes`, `private_notes`, `different_key_for_one_recipient`, `all_zero_x25519_key_well_wrapped`, `inner_checks`, `self_note_with_control_character`, `self_note_with_password_and_bad_text`, `repeated_random`, `writer_check` | 8 |
| `sender_proof`: for each note the chain, the tag, the promise and what is shown, with the setting on and off, with several recipients, and the attempts to get around it | 7.8, 8.5, 8.7, 9.6 |
| `pair_notes`: setup notes and notes under their key, as signed transactions; what is refused; which key a writer uses (`place` is [block, place in the block] or null while waiting, `before` the number of transactions between the setup note and the new note, or null if it is no ancestor); the steps from a coin back to the card, without which a writer uses no key; and who such a note is from | 8.5, 8.10, 8.11, 9.6 |
| `card_replaced_by_hand`: places are [block, place in the block], or null while waiting. `cards_before_one_taken_by_hand`: five cards of one contact in the order in which they were taken, and notes that name each of them | 8.7 |
| `chain`: signed transactions, forward and backward walks. Two rows show the known limit of 1.3, and two what happens when a writer breaks the rule of 4.2 | 9 |
| `sizes` | 10 |

`random` (the `fresh` of 8.11) and the salts are fixed stand-ins for random bytes; `nonce` and `eseeds` are computed
from them. Passwords use small Argon2 costs that a reader accepts and a writer never uses. Missing: a merkle
proof, and dropping stored results when the chain source changes (9.3).

## 13. Requirements of the security review, and where they are met

| Requirement | Where | How |
|---|---|---|
| R1 A card can be replaced only by its owner | 7.3, 7.6 | **Met for the receive key, the proof key and the mailbox:** a commitment over all later ones, and the first record on the chain that opens it. **Not met for the name:** someone with the spending key can put the card the owner has just shown on the chain first, under another name; the stored name of a contact therefore never changes by itself. They can also stop the replacement. The promise of 7.8 is not in the commitment; it can be added by anyone who writes on the chain and never removed without asking the contact. Any other card is a stranger's and is asked about |
| R2a The change, and with it the identity, never passes to a payee | 1.3, 4.2, 4.4, 4.6, 6.3, 9.3, 9.7 | **Met for everything the app makes, and for every payment without a text:** only a step passes the chain on, an end record has no change, any other confirmed and signed spend breaks the chain. **Not met** when another wallet with the same phrase spends the newest coin with a text and the payee stands right before it. Decided by the product owner; private notes stay unreadable to that payee, and with the sender proof (7.8, on from the first card) that payee cannot write private notes as the owner, unless it also has the `P` of a setup note (8.10) |
| R2b The backward walk enters only through the change output | 9.4, 4.2 | output index compared; a hint only. Its start is right only if the writer kept the rule of 4.2; a reader cannot check that |
| R2c A server cannot invent steps | 9.2, 9.3, 9.5 | **Met for a server without keys,** for steps, breaks and ends: ids hashed, the signature on the spending input checked, SIGHASH_ALL only, only a confirmed spender decides. **Not met** for false claims of confirmation: it can show a replaced transaction the owner did sign, unless the reader validates block headers. It can always hide things |
| R2d Proven only when confirmed | 9.3 | definition, with reorganisations |
| R3a `K` covers all ML-KEM ciphertexts | 8.6 | `kem_hash` in `K`, `wk_i` and the wrap's aad |
| R3b A fee bump reuses the record bytes | 8.11 | with the cases in which it must not |
| R4 Short code of at least 8 words from the card's hash | 7.5 | 8 words, 88 bits |
| R5 An offline card cannot name a foreign notebook; `sender_card` is the hash | 7.2, 7.7, 6.2 | card hash in the own chain (46 or 156 vB), bound to its transaction by `origin` |
| R6 Context: kind with password bit, network, length-prefixed scripts, fixed-width index; password block in the aad; all salts; aad of kind 05; AEAD of the wrap | 8.1, 8.6, 2.2, 8.10 | field table, tag table |
| R7 Pair key bound to the setup note's outpoint and the two cards | 8.10 | **Met for the outpoint and the mailbox:** both sides put them into `S` and `check` themselves. The recipient's keys go into `P`, which only the writer can check. Not to the card hash: it changes with the name, the promise and each new record, and a recipient may not know its own |
| R8 Card keys checked; X-Wing revision and vectors pinned | 7.4, 8.9, 12 | FIPS 203 7.2, small-order points, revision 11 |
| R9 Different texts for recipients of one note | 8.8 | commitment to the final key |
| R10 A leaked `P` opens a whole direction | 8.10 | **Not solved for reading, only limited** by a new key once a year, which helps if only `P` or the setup note leaked, not a phrase. **Met for writing:** a note under `P` shows as the sender's only if it is also proven on the sender's chain |

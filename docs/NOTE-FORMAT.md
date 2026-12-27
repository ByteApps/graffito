# Note format and sealing

Status: **DRAFT, record version 01, waiting for the key and encryption review. Nothing here is built.** The values become
frozen when the first note is confirmed on mainnet. From then on a salt, a label, a path or a layout is never changed; a
change gets a new record version or a new kind.

This document says how a notebook writes notes into Bitcoin transactions, how private notes are sealed, and what a
reader checks. Two people who follow it build programs that make the same bytes from the same inputs. The vectors are in
[note-format-vectors.json](note-format-vectors.json); `python3 scripts/note-format/check.py` recomputes all of them with
a second implementation that uses only the Python standard library.

MUST, MUST NOT and SHOULD are used as in [BCP 14](https://www.rfc-editor.org/info/bcp14), only in capitals. *Writer* is
the program that makes a note, *reader* the one that shows it, *owner* the person with the recovery phrase.

Open points are marked **OPEN** and collected in section 11.

## 1. Goals, limits

### 1.1 What the format is for

1. A public note is plain text on the chain. A block explorer shows the text and nothing else.
2. A private note can be read only with a recipient's recovery phrase, or with the sender's.
3. That holds against someone who records the chain now and can break elliptic curves later. No key that opens a note is
   ever on the chain, in an extended public key or in a PSBT.
4. The recovery phrase and the chain are enough to find and read every note again, sent ones included.
5. A sealed note works only in the transaction it was made for, with the recipients it was made for.
6. A reader can prove that a note was written by the notebook that a contact card belongs to.
7. All recipients of one private note see the same text.

### 1.2 What it does not do

- **No forward secrecy.** The phrase opens old notes after a restore, so a stolen phrase does too. A new card (7.6) does
  not change that.
- **It does not hide who writes to whom,** when, how long the note is, or how many recipients it has. The same mailbox
  is used for many notes.
- **It does not hide that a transaction is a note.** The tag of 4.2 makes every transaction of a notebook recognizable.
- **It does not prove who a person is.** A card proves that its keys belong to one notebook. Only comparing the short code
  (7.5) ties it to a person.
- **A note is not deniable.** It sits in a transaction only its sender could have signed.

### 1.3 Known limits

- **Someone who has the notebook's spending key but not the phrase** can spend its money, write public notes in its name
  and publish a card with a different mailbox. Private notes then go to the wrong address and the owner does not find
  them. That person still cannot read them (7.6).
- **A chain server can hide things.** It can leave out a note, a new card or an end record, claim that a transaction is
  confirmed, or give no answer. It cannot invent a step of a chain (9.5). It learns which notebooks a reader follows.
- **A dishonest sender can make a note unreadable** for one recipient. It cannot show that recipient a different text.
- **A recipient can pass the text on.** Nothing proves to a third person what a sealed note said.
- **A person can copy the receive key of someone's card into a card of their own.** Notes to the copy are readable by the
  owner of the key and not by the copier. The copy has another short code.
- If the random generator of the device returns predictable bytes, notes sealed with it are not private.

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
| `card-hash`, `next-card`, `short-code`, `ctx` | `card-key`, `self-key`, `copy-key`, `note-key`, `wrap`, `body`; reserved for stage 2: `pair-key`, `pair-note` |

### 2.3 Networks

One byte: `00` mainnet, `01` testnet4, `02` signet, `03` regtest. Never renumbered, only added to.

## 3. Keys

### 3.1 Paths

`net` is the number of 2.3. `coin` is 0 on mainnet and 1 elsewhere. `n` is the notebook, from 0.

| What | Path | Visible |
|---|---|---|
| Notebook account | `m/84'/coin'/n'` ([BIP-84](https://github.com/bitcoin/bips/blob/master/bip-0084.mediawiki), P2WPKH) | addresses; a public key once its coin is spent |
| Note chain | `…/1/i`: each transaction leaves its change at the next unused `i` | yes |
| Top-ups | `…/0/i`, `i` ≥ 1, the next unused one | yes |
| Mailbox | `…/0/0`; if that address already has a history when the notebook is made, the next unused receive address. A later card names a new one | yes |
| Card key `g` | `m/20561'/1'/net'/n'/0'/g'`, `g` = 0..255 | never |
| Self-note key | `m/20561'/1'/net'/n'/1'` | never |
| Copy key | `m/20561'/1'/net'/n'/2'` | never |

Branch `20561'/0'` belongs to another key and MUST NOT be used for this format. Every level under `20561'` is hardened, so
an extended public key or a PSBT gives no information about these keys.

A notebook without a BIP-32 master (an account key, a single key, or watch-only) has no card, self-note or copy key. It
can write and read public notes only.

### 3.2 From the child key to the secret

`child` is the 32-byte private key at the path.

```
card_seed(g) = KDF("card-key", child(…/0'/g'), "xwing-seed")
self_secret  = KDF("self-key", child(…/1'),    "self-secret")
copy_secret  = KDF("copy-key", child(…/2'),    "copy-secret")
```

`card_seed(g)` is the 32-byte X-Wing decapsulation key. Its public key is `pk(g)`, 1,216 bytes.

### 3.3 Reading everything again from the phrase

1. For `n` = 0, 1, 2, …: find the used addresses of both chains, with a gap of 20. Stop after two notebooks without any
   history.
2. Classify each transaction (4.4, 6.4).
3. Private self-notes open with `self_secret`, sent notes with `copy_secret`, received notes with `card_seed(g)`.
   For received notes try `g` from 0 up to and including the number of card and card-hash records in the notebook's own
   chain, the newest first.

Not on the chain, so not restored: names of notebooks and contacts, drafts, cards of other people that were never put on
the chain, and the own offline cards (their keys come back, so the notes open). A sent note then shows an address instead
of a name.

## 4. The transaction

### 4.1 Layout

```
input 0       the coin the previous transaction of this notebook left (or, for a new chain, any coin of the notebook)
inputs 1..    more coins: top-ups, or coins of an outside paying wallet
outputs       recipients    zero or more
              change        exactly one, P2WPKH, the next unused address of the note chain
              data          zero or more OP_RETURN outputs, next to each other
              payer change  at most one, only when there are data outputs and at least two inputs
```

Rules for a writer:

- Input 0 MUST spend a P2WPKH coin of the notebook and MUST be signed with SIGHASH_ALL (`01`).
- The change MUST be at least 294 sats. A transaction without a change output MUST NOT be made, except to end the
  notebook (6.3).
- To a contact with a card, the recipient output MUST pay the mailbox in the card: script `00 14` || mailbox. Any other
  person is paid at the address they gave; such a note can only be public.
- The transaction version is 2. The lock time is free.
- An own note always spends a coin of the notebook as input 0. An outside wallet only adds inputs.

### 4.2 The tag

The sequence number of input 0 says that the transaction follows this document:

| Sequence | Name | Meaning |
|---|---|---|
| `A7474E02` | CONTINUE | input 0 spends the change of the previous transaction of this chain |
| `A7474E01` | START | a new chain begins here; what came before is not part of it |

(As numbers; in the transaction they are little-endian.) A writer MUST use CONTINUE exactly when input 0 spends the change
output of its own previous tagged transaction, and START otherwise: for the first transaction, and after another wallet
has spent the coin.

Why a tag: without it, the position of the change would have to be guessed for every spend of the coin. If the phrase is
also used in an ordinary wallet, that wallet puts a payee where this format expects the change, and the payee would
inherit the notebook's identity. START stops the same mistake in the other direction: someone can pay a tagged change
into my address, and their chain must not run on into mine. The tag costs no bytes and is covered by the signature. Bit 31
is set, so it is not a relative lock time ([BIP-68](https://github.com/bitcoin/bips/blob/master/bip-0068.mediawiki)); the
value is below `FFFFFFFE`, so the transaction stays replaceable
([BIP-125](https://github.com/bitcoin/bips/blob/master/bip-0125.mediawiki)).

**OPEN (O1):** each supported signer must be tested with these two values.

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

1. Sequence of input 0 is START or CONTINUE. Otherwise: **not a note**.
2. No output script starts with `6A`: it is a **payment** of the notebook. The change is the last output. If that is not
   P2WPKH: not a note.
3. The `6A` outputs are next to each other, each has value 0 and one shortest-form push. Otherwise: not a note.
4. The first payload starts with `FF 01 07`: end of the notebook (6.3). At least one output comes before, none after.
   There is **no change**. Otherwise: not a note.
5. At most one output follows the data outputs, and only if there are two or more inputs. Otherwise: not a note.
6. The output right before the first data output is the **change**. It exists and is P2WPKH. Otherwise: not a note.
7. All outputs before the change are the **recipients**, in order.

These rules, with the exception in step 4, hold for every later record version and kind as well. A reader can therefore
follow a chain across records it does not know.

Whose note it is: *own*, if input 0 spends a coin of the notebook; *received*, if a recipient output pays a receive
address of the notebook and the note is not an own one. All receive addresses count, not only the mailbox.

### 4.5 80 bytes per output

A writer MUST put at most **80 bytes** of payload into one data output and use as many outputs as needed. The 80 bytes
include the header of a record. One large output is not used, although it would be cheaper (12 vB per output saved, less
the longer push).
Reasons, from tests with external signers in both forms (the signer owns the notebook; the signer is the outside payer) and
from reading the source of a third:

- two signers signed 1, 2, 5 and 17 outputs of 80 bytes;
- one of them shows data of more than 160 bytes only in part, so one long output cannot be read before signing;
- the third accepts at most 80 bytes per output.

One signer warns, when there is more than one data output, that some nodes may not relay the transaction. That is true of
nodes with an older or stricter relay policy.

A record is cut into pieces of exactly 80 bytes; the last piece has the rest. Text is cut by 5.3. A reader joins the
payloads whatever their lengths are and does not refuse a longer one.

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
| `05`, `85` | note under a pair key, **stage 2, not yet** | 1 | no | 8.10 |
| `06` | card hash | none, or any after text | yes | 6.2 |
| `07` | end of notebook | see 6.3 | no | 6.3 |

Bit 7 of the kind means "password block follows". It is not allowed on any other kind.

### 6.2 Card hash and card pointer

```
06:  FF 01 06 || card_hash (32)     exactly 35 bytes. The hash of 7.2: "this card belongs to this notebook"
04:  FF 01 04 || txid (32)          exactly 35 bytes. The transaction that carries the sender's card (kind 03 or 06)
```

`06` alone, without recipients, is a transaction of its own; behind a public text it saves that transaction. `04` helps a
stranger to find the sender's card. It is a hint and proves nothing: the reader runs 9.3 from the card named there.

### 6.3 End of notebook

```
FF 01 07    exactly 3 bytes, as the only data output
```

All other outputs come before it and are payouts; none is a change. The chain ends. A writer MUST use this record when it
sends all money away. After it, the notebook can start a new chain, and its owner hands out the card again.

A spend by another wallet carries no tag and ends the chain as well (9.3). The end record only tells the reader that the
owner meant it.

### 6.4 Order of checks and results

After 4.4, for every transaction with data outputs:

1. All payloads together are more than 100,000 bytes: **cannot read**. This holds for public text too.
2. The text check of 5.1. If there is no record, the note is public and nothing below applies.

For the record:

3. Fewer than 3 bytes, or the version is not `01`: cannot read.
4. The kind is unknown, not allowed after text, or has the wrong number of recipients (table in 6.1): cannot read.
5. Kinds `04`, `06`, `07`: exact length. Kind `03`: 7.4. Otherwise cannot read.
   Kind `07` counts only when 4.4, step 4, found it in the first payload; otherwise cannot read.
6. Password block present: its three cost bytes are in range (8.2). Otherwise cannot read. **This comes before any
   Argon2 call.**
7. Kinds `01`, `02`: length and count (8.4, 8.7). Otherwise cannot read.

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
- A private note has at most 64 recipients. With 100 characters that is 88,312 vB.

## 7. Contact card

### 7.1 Bytes

```
network        1       2.3
number g       1       0..255
mailbox        20      hash of the P2WPKH address for notes
receive key    1,216   pk(g)
next           32      commitment to the next card, 7.3
name length    1       0..32
name           0..32   UTF-8, 5.2, without line feed and tab
```

1,271 bytes plus the name. Together these bytes are `card`. On the chain: `FF 01 03 || card`.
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
c(g)   = H("next-card", network || u8(g) || pk(g) || c(g+1))        for g = 255 down to 0
next   = c(g+1)                                                     in card g
```

So card 0 fixes the receive keys of all 255 later cards. All of it follows from the phrase. It takes 256 key generations
once; the results are not secret and can be stored. The hash of the next receive key alone would not be enough: as soon as
card 1 is visible its key is public, and someone with the spending key could publish card 1 again with that genuine key and
a commitment to a key of their own, and take over with card 2.

### 7.4 Checks

A reader MUST check each card before it stores it or seals to it, whatever way it came:

1. The length is 1,271 plus the name length, the name length is at most 32, and nothing follows.
2. The network is the reader's.
3. Bytes 0..1183 of the receive key pass the encapsulation key check of
   [FIPS 203](https://doi.org/10.6028/NIST.FIPS.203), section 7.2: the length (type check), and decoding and encoding the
   first 1,152 bytes again gives the same bytes (modulus check).
4. Bytes 1184..1215, the X25519 key, read as a little-endian number, are smaller than 2^255 − 19.
5. X25519(32 zero bytes, that key) is not 32 zero bytes. (The scalar is clamped to 2^254, so the result is zero exactly
   for points of small order.)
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
hashes. All eight words MUST be shown. The screen MUST name them "card code" and say that they are not a recovery phrase.
A contact that was not compared carries a mark.

### 7.6 Replacing a card

A reader that holds card `g` accepts a new card without asking only if **all** of this holds:

1. The new card passes 7.4 and its number is exactly `g` + 1.
2. `H("next-card", network || u8(g+1) || new pk || new next)` equals `next` of the old card.
3. The transaction that carries the new card (kind 03), or its hash (kind 06), is proven to lie on the chain of the old
   card (9.3).

Then new notes go to the new mailbox and the new key. "Compared" carries over from the old card. If several cards
followed each other, they are checked one after the other.

In every other case it is a **stranger's card**, also when the name is the same or one number is missing: the app always
asks, never replaces the contact by itself, and shows the new short code.

What this gives: whoever can only spend the coins of a notebook cannot get later private notes sealed to a key of their
own. What it does not give: the mailbox and the name are not fixed in advance, so that person can redirect the output that
carries the note, and the owner does not see it. It also does not help when the phrase itself is known.

The owner keeps watching old mailboxes, and old card keys can always be derived again.

### 7.7 Handing a card over

**On the chain** (kind 03). The pointer is `graffito:card/` and the
[bech32m](https://github.com/bitcoin/bips/blob/master/bip-0350.mediawiki) form with the prefix `gcard` of
network (1) || txid (32), 65 characters after the slash. The 264 bits are cut into groups of 5, the highest bits first, and
one zero bit is added at the end; a reader refuses a pointer in which that bit is not zero. It also refuses another
prefix, another length or a wrong checksum. The reader fetches the transaction, hashes it itself, compares it
with the id, and takes the card and its origin from it.

**Offline.** The card itself is not published. Its hash is (kind 06), so that the card cannot name a chain that is not
its owner's.

```
card file = "GFC1" || card || origin (36) || txid of the transaction with the hash (32)
card link = "graffito:card/f/" || base64url(card file), without padding
```

The card file goes as a file, a link (about 1,820 characters) or an animated QR code. The reader checks 7.4, computes
`card_hash`, and looks at the transaction: its input 0 spends `origin`, and it carries exactly this hash. Until that is
done, the card is usable for writing but nothing from its chain counts as proven. The txid is only a place to look; it is
not in the hash.

"Free" means free apart from this record: 46 vB behind a public note, 156 vB as a transaction of its own; 92 or 312 sats
at 2 sat/vB, once per card.

A writer SHOULD hand out a card only after its transaction is confirmed. If an earlier unconfirmed transaction of the
chain is replaced, the origin changes, and the card needs a new record.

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

`S` is the 32-byte secret of the record: `self_secret` for a self-note, `K` for a note to contacts.

```
body_key   = KDF("body", S || pw_key, "key"    || ctx)
commitment = KDF("body", S || pw_key, "commit" || ctx)
```

### 8.4 Private self-note (kinds 01 and 81)

```
head   = FF 01 kind || [password block]
record = head || nonce (24) || AEAD(body_key, nonce, ctx || head, text)
```

43 bytes more than the text, 62 with a password. The nonce is random. A reader refuses fewer than 44 (63) bytes. The text
is checked by 5.2 after opening. There is no commitment: the only reader is the writer. There is no ML-KEM layer either:
`self_secret` cannot be computed from anything on the chain, so there is no elliptic-curve step to protect.

### 8.5 Inside a note to contacts

```
inner = sender_card (32) || items || 00 || text
item  = type (1) || length (u16) || value
```

`sender_card` is the `card_hash` (7.2) of the sender's present card, or 32 zero bytes.

| Type | Value | When |
|---|---|---|
| `01` | txid (32) of the transaction with the sender's card or card hash | the recipient may not know the card, and it is on the chain |
| `02` | card \|\| origin (36) \|\| txid (32) | the recipient may not know the card, and it is not on the chain |
| `03` | reserved, stage 2 (8.10) | |

Items are in rising order of type, each at most once. A reader refuses any other type, a wrong length, a missing `00`, a
card that fails 7.4, or a card in item `02` whose hash is not `sender_card`: cannot read.

### 8.6 Private note to contacts (kinds 02 and 82)

```
head   = FF 01 kind || [password block] || count (1) || entry(0) … entry(count−1) || commitment (32)
entry  = kem_ct (1,120) || wrap (48)
record = head || nonce (24) || AEAD(body_key, nonce, ctx || head, inner)
```

The writer, in this order:

1. Refuse if two recipients have the same script, if there are none or more than 64, or if a card fails 7.4.
2. Compute `ctx`.
3. For each recipient `i`: 64 new random bytes, then `(ss_i, kem_ct_i) = X-Wing.EncapsulateDerand(pk_i, random)`.
4. `kem_hash = SHA-256(kem_ct_0 || kem_ct_1 || …)`
5. `K = KDF("note-key", copy_secret, ctx || kem_hash)`
6. For each recipient: `bind_i = ctx || kem_hash || u8(i)`, `wk_i = KDF("wrap", ss_i, bind_i)`,
   `wrap_i = AEAD(wk_i, 24 zero bytes, bind_i, K)`
7. `body_key` and `commitment` by 8.3 with `S` = `K`.
8. A new random nonce, then the record.
9. Open the finished record as the sender (8.7) and compare. If that fails, do not send.

Why this is so:

- **`K` covers `kem_hash`.** A second note with the same first input and the same recipients gets new random bytes, so a new
  `K`. A note sealed first to a wrong card and then corrected therefore shares no key with the first one.
- **The zero nonce of the wrap is safe** because `wk_i` seals one value only. If the random bytes ever repeated in the same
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
6. Check `inner` (8.5) and the text (5.2). Only then show something.

The sender skips step 3 and computes `K` as in 8.6, step 5. It does not get back who the recipient was, only the address.

### 8.8 One text for all recipients

**Decision: every note to contacts carries a commitment of 32 bytes.** Without it a dishonest sender could wrap different
keys for different recipients and build one ciphertext that opens to two texts, because Poly1305 does not fix the key. The
commitment is a SHA-256 based value over the final key, so two different keys (or two passwords) with the same commitment
cannot be found in practice, and one key opens one text. It costs about 37 vB with the
output framing, 74 sats at 2 sat/vB, 2% of a private note.
It is there with one recipient too, so that there is one layout and a sender and a recipient cannot disagree about what a
note said. Self-notes have none.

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
- **Library:** the crate [`x-wing`](https://crates.io/crates/x-wing) 0.1.1 (RustCrypto, 1 October 2026) is maintained and
  fits: it needs `ml-kem` 0.3, `x25519-dalek` 3, `sha3` 0.12, `shake` 0.1 and `kem` 0.3, and resolves to the versions that
  are already in `Cargo.lock`. Its README names revision 06 and says that it was never audited. The type to use is
  `DecapsulationKeyRejectNonContrib`; the plain one accepts an all-zero result. For sealing, the zero check has to be made
  by us (7.4 covers it). It is not added here; whether to use it or to write the few lines over `ml-kem` and
  `x25519-dalek` is a decision for the pull request that builds this.

### 8.10 Stage 2, not yet: pair keys (kinds 05 and 85)

**Not to be built from this text.** It is not reviewed, has no vectors, and is here so that the numbers stay free. A
reader of version 01 shows kind 05 and item 03 as "cannot read".

The first note to a contact, with exactly one recipient, would carry a key for later notes in that direction:

```
P      = KDF("pair-key", copy_secret, network || first input of this note (36) || sender card_hash || recipient card_hash)
item 03 = P (32) || recipient card_hash (32)

later:   S = KDF("pair-note", P, ctx)          ctx with kind 05 or 85 and count 1
head   = FF 01 kind || [password block]
record = head || nonce (24) || AEAD(body_key, nonce, ctx || head, items || 00 || text)
```

- The first input of the setup note makes `P` new at each renewal (once a year), also when both cards stay the same.
- `P` is used only after the setup note is confirmed, and only while both cards are the ones it names.
- The sender finds `P` again by opening the setup note. Two directions have two keys.
- **A leaked `P` opens every note of that direction that uses it,** up to the next renewal.

### 8.11 Raising the fee, replacing a note

- **Same input 0, same recipients in the same order, same text: the record bytes are used again unchanged.** Only the change
  amount, further inputs and the payer's change may differ. Nothing is drawn or sealed again.
- **Anything else is a new note:** other text, other recipients, another password. Seal from the start with new random
  bytes.
- **If an earlier transaction of the chain is replaced,** every later one gets another input 0. Each of them MUST be sealed
  again, and the old bytes MUST NOT be used. Raise the fee of the newest transaction instead; it pays for the ones before.
- A replacement keeps the tag and the shape. If the change would fall below 294 sats, add a coin.

### 8.12 Random bytes and secrets in memory

- Random: 64 bytes per recipient, 24 bytes per nonce, 16 bytes per password salt. They come straight from the operating
  system's generator and go into functions that take them as an argument. No library draws its own.
- If the generator returns an error, sealing stops.
- `child`, `card_seed`, `self_secret`, `copy_secret`, `K`, `ss_i`, `wk_i`, `pw_key`, `body_key` and `P` are wiped after use
  and never appear in logs or error texts. Tags and the commitment are compared in constant time.

## 9. The chain, and what "proven" means

### 9.1 Idea

The sender's card sits in a transaction of their notebook. From there the change of each transaction leads to the next.
Only the owner of the notebook can sign a step. A note on that path was written by whoever controls the notebook of the
card. No signature and no bytes in the note are needed.

### 9.2 Checking one transaction

1. Hash the raw bytes without the witness: the result is the id that was asked for.
2. Fetch the transaction that input 0 spends, hash it as well, and take the amount and the script of that output. The
   script is P2WPKH.
3. The witness of input 0 has two parts: a signature whose last byte is `01` (SIGHASH_ALL), and a 33-byte public key whose
   hash is in the script. Any other last byte is refused, since others could then change the outputs.
4. The signature is valid for the [BIP-143](https://github.com/bitcoin/bips/blob/master/bip-0143.mediawiki) hash of input 0.

### 9.3 Forward walk: the proof

Given a card with its origin, the transaction `T` that carries it, and a note transaction `N`:

1. `T` has a valid shape (4.4), its input 0 spends `origin`, and its record is this card (kind 03) or this card's hash
   (kind 06). Otherwise: not proven.
2. Check the transaction by 9.2. If it fails: **not proven**.
3. It is in a block. If not: **waiting for confirmation**.
4. If it is `N`: **proven**.
5. If it has no change (end record): **chain ended**.
6. Find the transaction that spends the change. If there is none: not proven.
7. The change is spent by input 0, the shape is valid and the tag is CONTINUE. If not: **chain broken**. A spend of input 0
   is reported as broken only after 9.2 holds for it.
8. Go to 2 with that transaction.

At most **200** steps per check; then **not checked yet**, and the walk can go on later. The reader keeps the last proven
transaction and its block for each contact and starts from there.

**Proven means exactly:** every transaction from the card's to the note's passed 9.2, is confirmed, and is linked by change
outputs with the tag CONTINUE. Nothing else counts, in particular not `sender_card`, not a name, not a pointer.

*Confirmed* means that the reader's own chain source reports the transaction in a block of the best chain. The result is
bound to that block. While the block has fewer than 6 confirmations it is asked for again, and if the block is gone the
result is gone. A reader MAY check a merkle proof against block headers.

### 9.4 Backward walk: only a hint

For a note from an unknown sender: from `N`, as long as the tag is CONTINUE, go to the transaction that input 0 spends, but
**only if input 0 spends exactly its change output**. Stop at the first transaction whose record starts with
`FF 01 03` or `FF 01 06`, at START, at an untagged transaction, at an end record, or after **50** steps. A card found that way is a candidate. The reader then runs
9.3 from it, and its owner is still a stranger until the short code is compared. With kind 06 the reader learns only that
a card exists.

### 9.5 What stays trusted

A server cannot make a step up: each one needs a signature by a key that was hidden behind a hash until then. It can hold
back a transaction, or show one that the owner signed but that was later replaced, and claim that it is confirmed. A
server that lies about confirmation, together with someone who can compute private keys from public keys, could forge a
step. The merkle check of 9.3 closes that.

The walk needs an answer to "who spent this output". A source without it shows **not checked yet**, never proven.

### 9.6 What the reader shows

| Case | Shown |
|---|---|
| proven, for a contact's card | from that contact |
| private note whose `sender_card` is not zero and is no card on the proven chain | from the proven contact, with a warning; the named card is not used for a reply |
| not proven, and `sender_card` names a contact | "Says it is from … Not proven." |
| waiting, not checked | the same, with the reason |
| broken | the contact stays; new notes are not proven until its card is handed over again |
| ended | "This notebook was closed" |
| unknown sender | a separate list, not in the notebook |

## 10. Sizes and costs

From `check.py --costs`: one P2WPKH input with a 72-byte signature, P2WPKH outputs, outputs of 80 bytes. The size model
gives the 202 vB, 1,674 vB and 1,425 vB that a node reported for one and seventeen outputs of 80 bytes and for one of 1,300.

| What | Payload bytes | Data outputs | vB | Fee at 2 sat/vB | Sent to recipients (294 each) |
|---|---|---|---|---|---|
| Public note, 100 characters, no recipient | 100 | 2 | 233 | 466 | 0 |
| The same to one person | 100 | 2 | 264 | 528 | 294 |
| Private self-note, 100 characters | 143 | 2 | 276 | 552 | 0 |
| The same with a password | 162 | 3 | 307 | 614 | 0 |
| Private note to 1 contact, 100 characters | 1,377 | 18 | 1,733 | 3,466 | 294 |
| The same with a password | 1,396 | 18 | 1,752 | 3,504 | 294 |
| Private note to 2 contacts | 2,545 | 32 | 3,100 | 6,200 | 588 |
| Private note to 5 contacts | 6,049 | 76 | 7,225 | 14,450 | 1,470 |
| Private note to 64 contacts (the limit) | 74,961 | 938 | 88,312 | 176,624 | 18,816 |
| First private note with the full card inside (name of 10 bytes) | 2,729 | 35 | 3,289 | 6,578 | 294 |
| Card on chain (name of 10 bytes) | 1,284 | 17 | 1,597 | 3,194 | 0 |
| Card-hash record, own transaction | 35 | 1 | 156 | 312 | 0 |
| Card-hash record or card pointer behind a public note, added | 35 | 1 | 46 | 92 | 0 |
| End of notebook, all to one address | 3 | 1 | 124 | 248 | 0 |
| Stage 2, note under a pair key, 100 characters | 144 | 2 | 308 | 616 | 294 |

Parts of a private note to one contact, 1,277 bytes plus the text: header and count 4, X-Wing ciphertext 1,120, wrap 48,
commitment 32, nonce 24, tag 16, `sender_card` and end of items 33. Each output of 80 bytes adds 12 vB of its own.

## 11. Open points

| | What | Decided by |
|---|---|---|
| O1 | The tag values of 4.2 with every supported signer. If a signer refuses them, the tag moves into a record of 3 bytes behind the note, which explorers would show as one more line. **The proof of section 9 does not work without a tag.** | signer test |
| O2 | Whether 256 key generations (7.3) are fast enough on the slowest supported phone. If not, fewer card numbers | measurement |
| O3 | Library or own code for X-Wing (8.9) | the pull request that builds it |

## 12. Test vectors

`python3 scripts/note-format/check.py` prints one `PASS` or `FAIL` line. It first checks its own primitives against the
published vectors of each standard (named in `primitives.py`), then recomputes
[note-format-vectors.json](note-format-vectors.json) and compares.

| Group | Section |
|---|---|
| `keys`, `card_commitments` | 3, 7.3 |
| `card`, `card_shared`, `card_checks`, `x25519_keys_refused`, `card_replacement` | 7 |
| `text_accepted`, `text_refused`, `split_text` (small limits test the rule), `op_return_scripts` | 4.3, 5 |
| `shapes`, `limits` | 4.4, 6.4 |
| `contexts`, `self_notes`, `private_notes`, `different_key_for_one_recipient`, `all_zero_x25519_key_well_wrapped`, `inner_checks`, `self_note_with_control_character` | 8 |
| `chain`: signed transactions, forward and backward walks | 9 |
| `sizes` | 10 |

In `private_notes`, `eseed`, `nonce` and the salt are fixed stand-ins for random bytes. Passwords use small Argon2 costs
that a reader accepts and a writer never uses. Missing: stage 2 (8.10), and a merkle proof.

## 13. Requirements of the security review, and where they are met

| Requirement | Where | How |
|---|---|---|
| R1 A card can be replaced only by its owner | 7.3, 7.6 | commitment over all later receive keys; anything else is a stranger's card and is asked about |
| R2a The change, and with it the identity, never passes to a payee | 4.2, 4.4, 6.3, 9.3 | tag; end record without change; an untagged spend ends the chain |
| R2b The backward walk enters only through the change output | 9.4, 4.2 | output index compared; START stops it; a hint only |
| R2c A server cannot invent steps | 9.2, 9.5 | ids hashed, signature of input 0 checked, SIGHASH_ALL only |
| R2d Proven only when confirmed | 9.3 | definition, with reorganisations |
| R3a `K` covers all ML-KEM ciphertexts | 8.6 | `kem_hash` in `K`, `wk_i` and the wrap's aad |
| R3b A fee bump reuses the record bytes | 8.11 | with the cases in which it must not |
| R4 Short code of at least 8 words from the card's hash | 7.5 | 8 words, 88 bits |
| R5 An offline card cannot name a foreign notebook; `sender_card` is the hash | 7.2, 7.7, 6.2 | card hash in the own chain (46 or 156 vB), bound to its transaction by `origin` |
| R6 Context: kind with password bit, network, length-prefixed scripts, fixed-width index; password block in the aad; all salts; aad of kind 05; AEAD of the wrap | 8.1, 8.6, 2.2, 8.10 | field table, tag table |
| R7 Pair key bound to the setup note's outpoint and the card hash | 8.10 | in `P`; stage 2 |
| R8 Card keys checked; X-Wing revision and vectors pinned | 7.4, 8.9, 12 | FIPS 203 7.2, small-order points, revision 11 |
| R9 Different texts for recipients of one note | 8.8 | commitment to the final key |
| R10 A leaked `P` opens a whole direction | 8.10 | stated |

#!/usr/bin/env python3
"""Recompute docs/note-format-vectors.json from docs/NOTE-FORMAT.md.

A second, small implementation of the note format in the Python standard
library, separate from the app. The section numbers in the comments are those
of NOTE-FORMAT.md. Every key here is made from a fixed public seed.

  check.py            compare, print one PASS or FAIL line, exit 0 or 1
  check.py --write    write the vectors file again (after a change of the format)
  check.py --costs    print the size table of the document
"""
import base64
import collections
import functools
import hashlib
import json
import os
import struct
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from primitives import (HARD, X25519_BASE, Refused, argon2id, bech32m, bip32, ec_public, ecdsa_sign,  # noqa: E402
                        ecdsa_verify, hash160, hkdf, mlkem_check_ek, mlkem_encaps, self_test, sha256, x25519, xchacha_open,
                        xchacha_seal, xwing_decaps, xwing_encaps, xwing_public)

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# The same signatures and keys are asked for many times. All of these are pure functions.
bip32_at = functools.cache(lambda seed, path: bip32(seed, list(path)))
argon2id, ecdsa_verify, x25519, xwing_public = map(functools.cache, (argon2id, ecdsa_verify, x25519, xwing_public))
VECTORS = os.path.join(ROOT, "docs", "note-format-vectors.json")

# 4.2, 6.1
SEQUENCE = 0xFFFFFFFD
DUST = 294  # 4.1
MAX_OUTPUT_BYTES = 80  # 4.5
MAX_PAYLOAD = 100_000  # 6.4
SELF, NOTE, CARD, POINTER, PAIR_NOTE, CARD_HASH, END, PAYMENT = 1, 2, 3, 4, 5, 6, 7, 8
PW = 0x80
MAX_RECIPIENTS = 64
REGTEST = 3
COIN = {0: 0, 1: 1, 2: 1, 3: 1}
ENTRY = 1120 + 48
TAG = 16  # 8.5
# 7.1: where the receive key, the proof key, the next commitment and the name length start in a card
RECEIVE_KEY, PROOF_KEY, NEXT, NAME = 22, 1238, 1270, 1302
PROMISE = 0x80  # 7.1, in the byte of the name length
CARD_TX, CARD_FILE, PAIR_KEY, TAGS = 1, 2, 3, 4  # 8.5
CHECK = 8  # 8.10
SETTLED, RENEW_AFTER = 6, 52_560  # 8.10, in blocks

# 8.6: what the sender takes from a recipient's card
Recipient = collections.namedtuple("Recipient", "script pk proof_key")
# 8.10: P, and what it is bound to: the first input of its setup note and the one script that this note pays
PairKey = collections.namedtuple("PairKey", "p setup script")


class Unreadable(Exception):
    """str() is the verdict: cannot-read, wrong-password, not-for-this-key."""


def tagged(tag, data):  # 2.2
    return sha256(b"graffito/r1/" + tag + b"\x00" + data)


def salted(tag, ikm, info):  # 2.2
    return hkdf(b"graffito/r1/" + tag, ikm, info, 32)


# --- 3 keys ---

class Notebook:
    def __init__(self, seed, net, n):
        self.seed, self.net, self.n = seed, net, n
        self.self_secret = salted(b"self-key", self.branch(1), b"self-secret")
        self.copy_secret = salted(b"copy-key", self.branch(2), b"copy-secret")

    def branch(self, *rest):
        return bip32_at(self.seed, tuple(x | HARD for x in (20561, 1, self.net, self.n, *rest)))

    def card_seed(self, g):
        return salted(b"card-key", self.branch(0, g), b"xwing-seed")

    def proof_secret(self, g):
        return salted(b"proof-key", self.branch(3, g), b"x25519")

    def proof_key(self, g):
        return x25519(self.proof_secret(g), X25519_BASE)

    def coin_key(self, chain, i):
        return bip32_at(self.seed, (84 | HARD, COIN[self.net] | HARD, self.n | HARD, chain, i))

    def script(self, chain, i):
        return b"\x00\x14" + hash160(ec_public(self.coin_key(chain, i)))

    def mailbox(self, g):  # 3.1
        return self.script(0, 2 * g)[2:]

    def commitments(self):  # 7.3: c[0] .. c[256]
        c = [bytes(32)]
        for g in range(255, -1, -1):
            c.append(commitment(card_bytes(self.net, g, self.mailbox(g), xwing_public(self.card_seed(g)), self.proof_key(g), c[-1],
                                           "")))
        return c[::-1]


def last_found(used):
    """The highest used receive index an ordinary wallet finds with a gap of 20, -1 for none. It looks up to 20 further."""
    u = -1
    while more := [i for i in used if u < i <= u + 20]:
        u = max(more)
    return u


def payment_before(g, used):
    """3.1: the receive index the owner pays once before making card g, or None."""
    return 2 * (g - 1) if 2 * g > last_found(used) + 20 else None


def next_index(used, confirmed, first=0, step=1):
    """3.1: the lowest free index, or None when it is more than 20 past the last confirmed one. used: with any history,
    waiting transactions included. Top-ups take the odd ones: first 1, step 2."""
    i = first
    while i in used:
        i += step
    return i if i <= last_found(confirmed) + 20 else None


def restored(history):
    """3.3, step 1: the notebooks a restore finds. history: for each notebook, whether it has one."""
    found, empty = [], 0
    for n, has in enumerate(history):
        empty = 0 if has else empty + 1
        found += [n] * has
        if empty == 2:
            break
    return found


def may_create(confirmed):
    """3.3: whether one more notebook may be made. confirmed: for each notebook so far, whether it has confirmed history."""
    return not any(not x and not y for x, y in zip(confirmed, confirmed[1:]))


# --- 4 transactions ---

def varint(n):
    if n < 0xFD:
        return bytes([n])
    return b"\xfd" + struct.pack("<H", n) if n < 0x10000 else b"\xfe" + struct.pack("<I", n)


def push(data):  # 4.3
    n = len(data)
    if n <= 75:
        return bytes([n]) + data
    if n <= 0xFF:
        return b"\x4c" + bytes([n]) + data
    return (b"\x4d" + struct.pack("<H", n) if n <= 0xFFFF else b"\x4e" + struct.pack("<I", n)) + data


def op_return(data):
    return b"\x6a" + push(data)


def op_return_payload(script):
    """The one pushed byte string, or None."""
    body = script[1:]
    for head in (1, 2, 3, 5):
        data = body[head:]
        if data and push(data) == body:
            return data
    return None


def outpoint(txid, vout):
    return txid + struct.pack("<I", vout)


class Tx:
    """inputs: [outpoint, sequence, witness list]; outputs: (sats, script)."""

    def __init__(self, inputs, outputs, locktime=0):
        self.inputs, self.outputs, self.locktime = [[*i, []] if len(i) == 2 else i for i in inputs], outputs, locktime

    def raw(self, witness=True):
        b = struct.pack("<I", 2) + (b"\x00\x01" if witness else b"") + varint(len(self.inputs))
        b += b"".join(op + b"\x00" + struct.pack("<I", seq) for op, seq, _ in self.inputs)
        b += varint(len(self.outputs)) + b"".join(struct.pack("<q", v) + varint(len(s)) + s for v, s in self.outputs)
        if witness:
            for _, _, w in self.inputs:
                b += varint(len(w)) + b"".join(varint(len(x)) + x for x in w)
        return b + struct.pack("<I", self.locktime)

    @property
    def txid(self):
        return sha256(sha256(self.raw(False)))

    def digest(self, i, spk, sats):
        return sha256(sha256(self.preimage(i, spk, sats)))

    def preimage(self, i, spk, sats):  # BIP-143, SIGHASH_ALL
        def dd(b):
            return sha256(sha256(b))
        op, seq, _ = self.inputs[i]
        return (struct.pack("<I", 2) + dd(b"".join(x[0] for x in self.inputs)) +
                  dd(b"".join(struct.pack("<I", x[1]) for x in self.inputs)) + op +
                  b"\x19\x76\xa9\x14" + spk[2:] + b"\x88\xac" + struct.pack("<qI", sats, seq) +
                  dd(b"".join(struct.pack("<q", v) + varint(len(s)) + s for v, s in self.outputs)) +
                  struct.pack("<II", self.locktime, 1))

    def sign(self, i, key, sats):
        pub = ec_public(key)
        self.inputs[i][2] = [ecdsa_sign(key, self.digest(i, b"\x00\x14" + hash160(pub), sats)) + b"\x01", pub]
        return self


def is_p2wpkh(s):
    return len(s) == 22 and s[:2] == b"\x00\x14"


def shape(tx):
    """4.4. {change (index or None), recipients, payloads}, or None for a transaction that cannot be a note."""
    outs = tx.outputs
    rets = [i for i, (_, s) in enumerate(outs) if s[:1] == b"\x6a"]
    if not rets:
        return {"change": None, "recipients": outs, "payloads": []}
    first, last = rets[0], rets[-1]
    payloads = [op_return_payload(outs[i][1]) for i in rets]
    after = len(outs) - 1 - last
    if rets != list(range(first, last + 1)) or None in payloads or any(outs[i][0] for i in rets):
        return None
    if payloads[0][:3] == bytes([0xFF, 1, END]):
        return None if after or not first else {"change": None, "recipients": outs[:first], "payloads": payloads}
    if after > (1 if len(tx.inputs) > 1 else 0):
        return None
    if not first or not is_p2wpkh(outs[first - 1][1]):
        return None
    return {"change": first - 1, "recipients": outs[:first - 1], "payloads": payloads}


def record_at(payloads):
    """5.1: the number of text payloads; the record starts there."""
    return next((i for i, x in enumerate(payloads) if x[0] == 0xFF), len(payloads))


def is_step(tx):
    """4.2: only a transaction with data outputs, and not one that is "not a note", is a step of a chain."""
    s = shape(tx)
    if s is None or not s["payloads"]:
        return False
    p = s["payloads"]
    return sum(map(len, p)) > MAX_PAYLOAD or all(text_ok(x) for x in p[:record_at(p)])


# --- 5 public text ---

def text_ok(b):
    try:
        s = b.decode("utf-8")
    except UnicodeDecodeError:
        return False
    return bool(s) and not any(ord(c) < 32 and c not in "\n\t" or 0x7F <= ord(c) < 0xA0 for c in s)


JOINING = ((0x300, 0x36F), (0x1AB0, 0x1AFF), (0x1DC0, 0x1DFF), (0x200D, 0x200D), (0x20D0, 0x20FF), (0xFE00, 0xFE0F),
           (0xFE20, 0xFE2F), (0x1F3FB, 0x1F3FF), (0xE0020, 0xE007F), (0xE0100, 0xE01EF))


def split_text(text, limit):  # 5.3
    b, out = text.encode(), []
    assert limit >= 20
    while len(b) > limit:
        best = {}
        for p in range(limit, limit - 17, -1):
            if b[p] & 0xC0 == 0x80:
                continue
            a, c = ord(b[:p].decode()[-1]), ord(b[p:p + 4].decode(errors="ignore")[0])
            flags = all(0x1F1E6 <= x <= 0x1F1FF for x in (a, c))
            joined = a == 0x200D or flags or any(lo <= c <= hi for lo, hi in JOINING)
            rank = 0 if a == 10 else 1 if a == 32 else 3 if joined else 2
            best.setdefault(rank, p)
        p = best[min(best)]
        out.append(b[:p])
        b = b[p:]
    return out + [b]


def split_record(b, limit):  # 4.5
    return [b[i:i + limit] for i in range(0, len(b), limit)]


# --- 7 cards ---

def commitment(card):  # 7.3: everything but the name
    return tagged(b"next-card", card[:NAME])


def card_bytes(net, g, mailbox, pk, proof_key, following, name, promise=False):  # 7.1
    n = name.encode()
    return bytes([net, g]) + mailbox + pk + proof_key + following + bytes([len(n) | PROMISE * promise]) + n


def promises(card):
    """7.1: the owner always adds the sender proof."""
    return bool(card[NAME] & PROMISE)


def with_promise(card, on=True):
    return card[:NAME] + bytes([card[NAME] & ~PROMISE | PROMISE * on]) + card[NAME + 1:]


def card_hash(card, origin):  # 7.2
    return tagged(b"card-hash", card + origin)


def short_code(h):  # 7.5
    v = int.from_bytes(tagged(b"short-code", h)[:11], "big")
    return [v >> (11 * (7 - i)) & 2047 for i in range(8)]


def x25519_key_ok(u):  # 7.4
    v = int.from_bytes(u, "little")
    return v < 2**255 - 19 and x25519(bytes(32), u) != bytes(32)


def parse_card(b, net):
    """7.4. The card as a dict; raises Unreadable."""
    if len(b) < NAME + 1 or len(b) != NAME + 1 + (b[NAME] & 0x7F) or b[NAME] & 0x7F > 32:
        raise Unreadable("cannot-read")
    c = {"g": b[1], "mailbox": b[2:22], "pk": b[RECEIVE_KEY:PROOF_KEY], "proof_key": b[PROOF_KEY:NEXT], "next": b[NEXT:NAME],
         "name": b[NAME + 1:]}
    if (b[0] != net or not mlkem_check_ek(c["pk"][:1184]) or not x25519_key_ok(c["pk"][1184:]) or
            not x25519_key_ok(c["proof_key"]) or (c["g"] == 255) != (c["next"] == bytes(32)) or
            c["name"] and not (text_ok(c["name"]) and b"\n" not in c["name"] and b"\t" not in c["name"])):
        raise Unreadable("cannot-read")
    return c


def opens_commitment(old, new, net):
    """7.6, conditions 1 and 2, on the bytes of two cards."""
    try:
        return parse_card(new, net)["g"] == parse_card(old, net)["g"] + 1 and commitment(new) == parse_card(old, net)["next"]
    except Unreadable:
        return False


# --- 8 sealing ---

def context(kind, net, first_input, scripts):  # 8.1
    b = bytes([0xFF, 1, kind, net]) + first_input + bytes([len(scripts)])
    return tagged(b"ctx", b + b"".join(struct.pack(">H", len(s)) + s for s in scripts))


def pw_block(salt, t, m_log2):  # 8.2
    return salt + bytes([t, m_log2, 1])


def pw_ok(rec):
    """The cost check of a record with a password block, before anything expensive."""
    t, m_log2, p = rec[19:22]
    return 1 <= t <= 16 and 10 <= m_log2 <= 18 and p == 1


def pw_key(block, password):
    t, m_log2, p = block[16:]
    if password is None:
        raise Unreadable("needs-password")
    return argon2id(password.encode(), block[:16], t, 1 << m_log2, p, 32)


def body_keys(secret, pwk, ctx):  # 8.3
    return salted(b"body", secret + pwk, b"key" + ctx), salted(b"body", secret + pwk, b"commit" + ctx)


def draws(secret, fresh, ctx, card_keys, plain):  # 8.11
    """(nonce, the 64 bytes for each recipient). fresh: 32 random bytes. plain: the inner part; with the
    sender proof the proof keys of the recipients stand in it where the tags will be, which need the result."""
    what = tagged(b"draw-for", b"".join(card_keys) + plain)

    def draw(label):
        return salted(b"draw", secret + fresh, label + ctx + what)
    return draw(b"nonce")[:24], [draw(b"kem" + bytes([i])) + draw(b"dh" + bytes([i])) for i in range(len(card_keys))]


def seal_self(nb, first_input, text, fresh, block=b"", password=None):  # 8.4
    kind = SELF | (PW if block else 0)
    ctx = context(kind, nb.net, first_input, [])
    nonce, _ = draws(nb.self_secret, fresh, ctx, [], text.encode())
    key, _ = body_keys(nb.self_secret, pw_key(block, password) if block else b"", ctx)
    head = bytes([0xFF, 1, kind]) + block
    return head + nonce + xchacha_seal(key, nonce, ctx + head, text.encode())


def open_self(nb, first_input, rec, password=None):
    pw = 19 if rec[2] & PW else 0
    if len(rec) < 3 + pw + 24 + 1 + 16 or pw and not pw_ok(rec):
        raise Unreadable("cannot-read")
    head, ctx = rec[:3 + pw], context(rec[2], nb.net, first_input, [])
    key, _ = body_keys(nb.self_secret, pw_key(head[3:], password) if pw else b"", ctx)
    nonce, sealed = rec[len(head):][:24], rec[len(head) + 24:]
    text = xchacha_open(key, nonce, ctx + head, sealed)
    if text is None:
        raise Unreadable("wrong-password" if pw else "cannot-read")
    if not text_ok(text):
        raise Unreadable("cannot-read")
    return text.decode()


def proof_tag(secret, their_key, sender_card, recipient_keys, ctx, commit, rest):  # 8.5
    """The same for both sides: secret is the own proof secret, their_key the proof key in the other card.
    recipient_keys: receive key || proof key of the recipient."""
    ss = x25519(secret, their_key)
    if ss == bytes(32):
        raise Refused("X25519 result is all zero")
    return salted(b"sender-proof", ss, sender_card + recipient_keys + ctx + commit + rest)[:TAG]


def inner(sender_card, items, text):  # 8.5
    return (sender_card + b"".join(bytes([t]) + struct.pack(">H", len(v)) + v for t, v in items) + b"\x00" +
            text.encode())


def parse_inner(b, net, count, password=False):
    out, i, before = {"sender_card": b[:32].hex(), "items": []}, 32, 0
    while True:
        t = b[i] if i < len(b) else 255
        if t == 0:
            break
        n = int.from_bytes(b[i + 1:i + 3], "big")
        v = b[i + 3:i + 3 + n]
        if (t <= before or t not in (CARD_TX, CARD_FILE, PAIR_KEY, TAGS) or len(v) != n or t == CARD_TX and n != 32 or
                t == CARD_FILE and n < NAME + 1 + 68 or t == PAIR_KEY and (n != 32 or count != 1 or password) or t == TAGS and (n != TAG * count or b[:32] == bytes(32))):
            raise Unreadable("cannot-read")
        if t == CARD_FILE:
            parse_card(v[:-68], net)
            if card_hash(v[:-68], v[-68:-32]) != b[:32]:
                raise Unreadable("cannot-read")
        out["items"].append([t, v.hex()])
        before, i = t, i + 3 + n
    if not text_ok(b[i + 1:]):
        raise Unreadable("cannot-read")
    out["text"] = b[i + 1:].decode()
    return out


def seal_note(nb, first_input, to, plain, fresh, block=b"", password=None, forge=None, kems=None, proof=None, tags=None):  # 8.6
    """to: Recipients. plain: the inner part. With the sender proof, proof is the number of the sender's card and plain
    the arguments of inner(). Dishonest senders: forge wraps this K for recipient 1 instead, kems replaces the
    encapsulations, tags the tags."""
    drawn = plain
    if proof is not None:
        sender_card, items, text = plain
        drawn = inner(sender_card, [*items, (TAGS, b"".join(x.proof_key for x in to))], text)
    kind = NOTE | (PW if block else 0)
    ctx = context(kind, nb.net, first_input, [x.script for x in to])
    nonce, eseeds = draws(nb.copy_secret, fresh, ctx, [x.pk for x in to], drawn)
    honest = not (forge or kems)
    kems = kems or [xwing_encaps(x.pk, es) for x, es in zip(to, eseeds)]
    kem_hash = sha256(b"".join(ct for _, ct in kems))
    k = salted(b"note-key", nb.copy_secret, ctx + kem_hash)
    entries = b""
    wrap_keys = []
    for i, (ss, ct) in enumerate(kems):
        bind = ctx + kem_hash + bytes([i])
        wrap_keys.append(salted(b"wrap", ss, bind))
        entries += ct + xchacha_seal(wrap_keys[-1], bytes(24), bind, forge if forge and i == 1 else k)
    pwk = pw_key(block, password) if block else b""
    key, commit = body_keys(k, pwk, ctx)
    if proof is not None:
        rest = inner(*plain)[32:]
        tags = tags or [proof_tag(nb.proof_secret(proof), x.proof_key, sender_card, x.pk + x.proof_key, ctx, commit, rest) for x in to]
        plain = inner(sender_card, [*items, (TAGS, b"".join(tags))], text)
    head = bytes([0xFF, 1, kind]) + block + bytes([len(to)]) + entries + commit
    rec = head + nonce + xchacha_seal(key, nonce, ctx + head, plain)
    if honest and writer_check(nb, first_input, [x.script for x in to], rec, [ss for ss, _ in kems], plain, password) != "ok":
        raise SystemExit("FAIL the writer's own check of a new record")
    mid = {"nonce": nonce.hex(), "eseeds": [e.hex() for e in eseeds],
           "ctx": ctx.hex(), "kem_hash": kem_hash.hex(), "K": k.hex(),
           "shared_secrets": [ss.hex() for ss, _ in kems], "wrap_keys": [w.hex() for w in wrap_keys],
           "password_key": pwk.hex(), "body_key": key.hex(), "commitment": commit.hex()}
    if proof is not None:
        mid.update(tags=[t.hex() for t in tags], inner=plain.hex())
    return rec, mid


def writer_check(nb, first_input, scripts, rec, shared, plain, password=None):  # 8.6, step 10
    """shared: the ss_i the writer still holds. The sender's own way of opening never looks at a wrap."""
    at = 4 + (19 if rec[2] & PW else 0)
    entries = [rec[at + i * ENTRY:at + (i + 1) * ENTRY] for i in range(len(scripts))]
    ctx, kem_hash = context(rec[2], nb.net, first_input, scripts), sha256(b"".join(e[:1120] for e in entries))
    k = salted(b"note-key", nb.copy_secret, ctx + kem_hash)
    for i, ss in enumerate(shared):
        bind = ctx + kem_hash + bytes([i])
        if xchacha_open(salted(b"wrap", ss, bind), bytes(24), bind, entries[i][1120:]) != k:
            return f"wrap {i} does not give K"
    want = verdict(parse_inner, plain, nb.net, len(scripts), bool(rec[2] & PW))  # a verdict only for the test records whose inner part is bad
    got = verdict(open_note, nb.net, first_input, scripts, rec, password, copy_secret=nb.copy_secret)
    return "ok" if got == want else "the body does not open"


def open_note(net, first_input, scripts, rec, password=None, copy_secret=None, mine=None, found=None):  # 8.7
    """mine: (own script, own card seeds) for a recipient; copy_secret for the sender. found: a dict that takes what
    sender_of needs."""
    pw = 19 if rec[2] & PW else 0
    if len(rec) < 4 + pw or pw and not pw_ok(rec):
        raise Unreadable("cannot-read")
    n, at = rec[3 + pw], 4 + pw
    end = at + n * ENTRY + 32
    if not 1 <= n <= MAX_RECIPIENTS or n != len(scripts) or len(set(scripts)) != n or len(rec) < end + 24 + 34 + 16:
        raise Unreadable("cannot-read")
    ctx = context(rec[2], net, first_input, scripts)
    entries = [rec[at + i * ENTRY:at + (i + 1) * ENTRY] for i in range(n)]
    kem_hash = sha256(b"".join(e[:1120] for e in entries))
    k = None
    if copy_secret:
        k = salted(b"note-key", copy_secret, ctx + kem_hash)
    else:
        for i in (i for i, s in enumerate(scripts) if s == mine[0]):
            for seed in mine[1]:
                bind = ctx + kem_hash + bytes([i])
                try:
                    ss = xwing_decaps(seed, entries[i][:1120])
                except Refused:
                    continue
                if k is None:
                    k = xchacha_open(salted(b"wrap", ss, bind), bytes(24), bind, entries[i][1120:])
                    at_index = i
    if k is None:
        raise Unreadable("not-for-this-key")
    key, commit = body_keys(k, pw_key(rec[3:22], password) if pw else b"", ctx)
    if commit != rec[end - 32:end]:
        raise Unreadable("wrong-password" if pw else "cannot-read")
    plain = xchacha_open(key, rec[end:end + 24], ctx + rec[:end], rec[end + 24:])
    if plain is None:
        raise Unreadable("cannot-read")
    out = parse_inner(plain, net, n, bool(rec[2] & PW))
    if found is not None:
        found.update(i=at_index, ctx=ctx, commit=commit,
                     rest=inner(b"", [(t, bytes.fromhex(x)) for t, x in out["items"] if t != TAGS], out["text"]))
    return out


def pair_key(nb, setup, to):  # 8.10
    """P of a setup note with this first input to this recipient. Only the writer can compute it; others read it there."""
    return PairKey(salted(b"pair-key", nb.copy_secret, bytes([nb.net]) + setup + to.pk + to.proof_key), setup, to.script)


def key_in(opened, first_input, scripts):
    """8.10: the pair key that an opened note brings, or None. For both sides."""
    return next((PairKey(bytes.fromhex(x), first_input, scripts[0]) for t, x in opened["items"] if t == PAIR_KEY), None)


def pair_secrets(key, ctx):  # 8.10: S and check
    return (salted(b"pair-note", key.p, b"key" + key.setup + ctx), salted(b"pair-note", key.p, b"check" + key.setup + ctx)[:CHECK])


def seal_pair(nb, key, first_input, text, fresh, block=b"", password=None, plain=None):  # 8.10
    """plain: another body than 00 || text, for the tests of a reader."""
    kind = PAIR_NOTE | (PW if block else 0)
    ctx = context(kind, nb.net, first_input, [key.script])
    plain = b"\x00" + text.encode() if plain is None else plain
    nonce, _ = draws(nb.copy_secret, fresh, ctx, [], plain)
    secret, check = pair_secrets(key, ctx)
    pwk = pw_key(block, password) if block else b""
    body, _ = body_keys(secret, pwk, ctx)
    head = bytes([0xFF, 1, kind]) + block + check
    return head + nonce + xchacha_seal(body, nonce, ctx + head, plain), {
        "ctx": ctx.hex(), "S": secret.hex(), "check": check.hex(), "password_key": pwk.hex(), "body_key": body.hex(), "nonce": nonce.hex()}


def open_pair(net, first_input, scripts, rec, keys, password=None):  # 8.10
    """(which of the keys, the text). keys: those of the received setup notes for a recipient, of the sent ones for the sender."""
    pw = 19 if rec[2] & PW else 0
    if len(scripts) != 1 or pw and (len(rec) < 22 or not pw_ok(rec)) or len(rec) < 3 + pw + CHECK + 24 + 2 + 16:
        raise Unreadable("cannot-read")
    end = 3 + pw + CHECK
    ctx = context(rec[2], net, first_input, scripts)
    fits = [i for i, key in enumerate(keys) if key.script == scripts[0] and pair_secrets(key, ctx)[1] == rec[end - CHECK:end]]
    if not fits:
        raise Unreadable("not-for-this-key")  # before the password: Argon2 never runs for a stranger's note
    body, _ = body_keys(pair_secrets(keys[fits[0]], ctx)[0], pw_key(rec[3:22], password) if pw else b"", ctx)
    plain = xchacha_open(body, rec[end:end + 24], ctx + rec[:end], rec[end + 24:])
    if plain is None:
        raise Unreadable("wrong-password" if pw else "cannot-read")
    if plain[0] != 0 or not text_ok(plain[1:]):
        raise Unreadable("cannot-read")
    return fits[0], plain[1:].decode()


def pair_key_to_use(setups, tip):  # 8.10
    """The place in setups of the one a writer uses, or None: then it makes a new one. A setup note is (its place in the
    blocks as [block, place], None while it waits; how many transactions lie between it and the new note on the way back
    over input 0, None if it is not on it). Setup notes to other keys or with another sender card are left out before."""
    usable = []
    for i, (place, before) in enumerate(setups):
        if place is None:
            if before is not None:  # waiting ones all lie on one line, so the nearest is the latest
                usable.append(((1, -before), i))
        elif 0 <= tip - place[0] < RENEW_AFTER and (before is not None or tip - place[0] + 1 >= SETTLED):
            usable.append(((0, place), i))
    return max(usable)[1] if usable else None


def steps_since(view, op, origin):  # 8.10
    """The steps behind this coin back to the one with the card of this origin. None: they do not lead there, or one is
    missing. Without an origin: as far as they lead."""
    steps = []
    while op[:32] in view.txs and passes_on(view.txs[op[:32]], op):
        steps.append(op[:32])
        op = view.txs[op[:32]].inputs[0][0]
        if op == origin:
            return steps
    return None if origin else steps


def received_keys(view, scripts, nb, txs):
    """8.10: the pair keys a reader keeps: from setup notes to its mailbox of card 0 that are not its own."""
    keys = []
    for tx in txs:
        to = [s for _, s in shape(tx)["recipients"]]
        if is_own(view, scripts, tx) is False:
            opened = open_note(nb.net, tx.inputs[0][0], to, b"".join(shape(tx)["payloads"]), mine=(nb.script(0, 0), [nb.card_seed(0)]))
            keys.append(key_in(opened, tx.inputs[0][0], to))
    return [k for k in keys if k]


def still_counts(note, card):
    """8.7, step 7: whether a right tag still counts after the user took another card by hand. The places of the note and of
    that card in the order of 9.7, None while waiting."""
    return note is not None and (card is None or note < card)


def card_still_counts(cards, i, note):
    """8.7, step 7: the same for card i of a contact, in the order in which the cards were taken. The note has to stand before
    every card after it that was taken by hand, also if card i was replaced without asking before that."""
    return all(still_counts(note, c["at"]) for c in cards[i + 1:] if c["by_hand"])


def replaced_before(view, by_hand, note):
    """8.7, step 7: the cards that no longer count at this note. by_hand: {old card hash: id of the transaction of the
    earliest card that the user took by hand after it}."""
    return {h for h, txid in by_hand.items() if not still_counts(view.confirmed.get(note), view.confirmed.get(txid))}


def sender_of(nb, g, cards, opened, found, too_old=()):
    """8.7, step 7: what the tag says. g: the own card number that opened the note. cards: {card hash: proof key} of the
    contacts, replaced cards included. too_old: those of them that replaced_before names."""
    tags = b"".join(bytes.fromhex(x) for t, x in opened["items"] if t == TAGS)
    named = bytes.fromhex(opened["sender_card"])
    if not tags:
        return "no-tag"
    if named not in cards:
        return "card-not-known"
    try:
        tag = proof_tag(nb.proof_secret(g), cards[named], named, xwing_public(nb.card_seed(g)) + nb.proof_key(g),
                        found["ctx"], found["commit"], found["rest"])
    except Refused:
        return "wrong-tag"
    if tag != tags[TAG * found["i"]:][:TAG]:
        return "wrong-tag"
    return "card-replaced" if named in too_old else "right-tag"


def shown(chain, tag, promised, named, held_on_the_way=None):
    """9.6 for a private note. chain: the verdict of 9.3 from a contact's card. promised: whether that contact's promise
    is in force at the note (7.8). named: sender_card is a card of a contact. held_on_the_way: only for a note under a
    pair key, whether sender_card is a card that the reader held on the way from the contact's card to the note."""
    if tag == "right-tag" and (held_on_the_way is None or chain == "proven" and held_on_the_way):
        return "from the contact whose card is named"
    if chain == "proven" and not promised and tag in ("no-tag", "card-not-known"):
        return "from the contact of the chain"
    if chain == "proven":
        return "on the contact's chain, sender cannot be checked"
    return "says it is from the contact, sender cannot be checked" if named else "unknown sender"


def open_received(nb, count, first_input, scripts, rec, mine, found=None):  # 3.3
    """(card number, opened note). count: the card records of the notebook's own chain."""
    counted = list(range(min(count, 255), -1, -1))
    for g in counted + [g for g in range(256) if g not in counted]:
        try:
            return g, open_note(nb.net, first_input, scripts, rec, mine=(mine, [nb.card_seed(g)]), found=found)
        except Unreadable as e:
            if str(e) != "not-for-this-key":
                raise
    raise Unreadable("not-for-this-key")


# --- 6 what a transaction is, without any key ---

def classify(tx, net):
    s = shape(tx)
    if s is None:
        return "not-a-note"
    if not s["payloads"]:
        return "payment"
    p = s["payloads"]
    n = record_at(p)
    rec, to = b"".join(p[n:]), len(s["recipients"])
    if sum(map(len, p)) > MAX_PAYLOAD:
        return "cannot-read"
    if not is_step(tx):
        return "not-a-note"
    if not rec:
        return "public-note"
    if len(rec) < 3 or rec[1] != 1:
        return "cannot-read"
    kind = rec[2]
    if n:
        return "public-note" if kind in (POINTER, CARD_HASH) and len(rec) == 35 else "cannot-read"
    if s["change"] is None:
        return "end" if len(rec) == 3 else "cannot-read"
    if kind == PAYMENT and len(rec) == 3:
        return "payment-that-keeps-the-chain"
    if kind == CARD_HASH and len(rec) == 35 and not to:
        return "card-hash"
    if kind == CARD and not to:
        try:
            parse_card(rec[3:], net)
            return "card"
        except Unreadable:
            return "cannot-read"
    pw = 19 if kind & PW else 0
    if pw and (len(rec) < 22 or not pw_ok(rec)):
        return "cannot-read"
    if kind & 0x7F == SELF and not to and len(rec) >= 44 + pw:
        return "private-self-note"
    if kind & 0x7F == PAIR_NOTE and to == 1 and len(rec) >= 53 + pw:
        return "private-note"
    if kind & 0x7F == NOTE:
        c = rec[3 + pw] if len(rec) > 3 + pw else 0
        distinct = len({x for _, x in s["recipients"]}) == to
        if 1 <= c <= MAX_RECIPIENTS and c == to and distinct and len(rec) >= 4 + pw + c * ENTRY + 32 + 24 + 34 + 16:
            return "private-note"
    return "cannot-read"


# --- 9 the chain ---

class View:
    """What a chain server returned. Nothing in it is trusted. confirmed: in the order of the blocks."""

    def __init__(self, txs, confirmed, net=REGTEST):
        self.net = net
        self.txs, self.confirmed = {t.txid: t for t in txs}, {t.txid: i for i, t in enumerate(confirmed)}

    def spenders(self, op):
        return [t for t in self.txs.values() if any(i[0] == op for i in t.inputs)]


def signature_ok(view, tx, n=0):  # 9.2, for input n
    op, _, wit = tx.inputs[n]
    prev = view.txs.get(op[:32])
    vout = struct.unpack("<I", op[32:])[0]
    if prev is None or vout >= len(prev.outputs):
        return False
    sats, spk = prev.outputs[vout]
    return (is_p2wpkh(spk) and len(wit) == 2 and wit[0][-1:] == b"\x01" and hash160(wit[1]) == spk[2:] and
            ecdsa_verify(wit[1], tx.digest(n, spk, sats), wit[0][:-1]))


def card_record(tx, net):
    """7.6: the card or card-hash record of a transaction, or nothing. The one place that takes such a record from a
    transaction, for contacts and for the owner: what classify cannot read never counts."""
    if classify(tx, net) not in ("card", "card-hash", "public-note"):
        return b""
    p = shape(tx)["payloads"]
    rec = b"".join(p[record_at(p):])
    return rec if rec[:3] in (b"\xff\x01\x03", b"\xff\x01\x06") else b""


def record_hash(tx, net):
    """The card hash of a card or card-hash record, or None."""
    rec = card_record(tx, net)
    return None if not rec else rec[3:35] if rec[2] == CARD_HASH else card_hash(rec[3:], tx.inputs[0][0])


def next_step(view, op):
    """9.3, steps 6 and 7: (verdict, transaction). Only a confirmed spender with a valid signature decides."""
    claimed = [(t, next(n for n, i in enumerate(t.inputs) if i[0] == op)) for t in view.spenders(op)]
    signed = [(t, n) for t, n in claimed if signature_ok(view, t, n)]
    if not signed:
        return "not-proven", None
    confirmed = [(t, n) for t, n in signed if t.txid in view.confirmed]
    if not confirmed:
        return "waiting-for-confirmation", None
    if len(confirmed) > 1:
        return "not-proven", None
    tx, n = confirmed[0]
    return ("next" if n == 0 and is_step(tx) else "chain-broken"), tx


def walk_path(view, card, origin, carrier, target, steps=200):  # 9.3
    """(verdict, the proven transactions from the carrier on)."""
    tx = view.txs.get(carrier)
    if (tx is None or not is_step(tx) or tx.inputs[0][0] != origin or
            card_record(tx, view.net) not in (b"\xff\x01\x03" + card, b"\xff\x01\x06" + card_hash(card, origin)) or
            not signature_ok(view, tx)):
        return "not-proven", []
    if tx.txid not in view.confirmed:
        return "waiting-for-confirmation", []
    path = [tx]
    while True:
        if tx.txid == target:
            return "proven", path
        change = shape(tx)["change"]
        if change is None:
            return "chain-ended", path
        if len(path) > steps:
            return "not-checked", path
        result, tx = next_step(view, outpoint(tx.txid, change))
        if result != "next":
            return result, path
        path.append(tx)


def walk(*args):
    return walk_path(*args)[0]


def replace_card(view, contact, new, net):  # 7.6
    """(result, contact). A card is (bytes, origin, carrier txid); a contact is a card and the stored name. The new card is
    held against the last card taken over before it, so this never differs from contact_at."""
    result, path = walk_path(view, *contact["card"], new[2])
    now, start = follow(contact, path[:-1] if result == "proven" else path, net)
    if not opens_commitment(now["card"][0], new[0], net):
        return "stranger", contact
    if result in ("waiting-for-confirmation", "not-checked"):
        return result, contact
    if result != "proven" or not takes_place(now["card"][0], new, path[start:], net):
        return "stranger", contact
    return "replaced", {"card": new, "name": contact["name"]}


def takes_place(old, new, path, net):
    """7.6, conditions 3 to 5, for a card that opens the commitment. path: from the last record taken over to the new card."""
    if not carries(path[-1], *new[:2], net):
        return False
    for tx in path[1:-1]:
        rec = card_record(tx, net)  # one that cannot be read takes no place
        if rec[:3] == b"\xff\x01\x06" and rec[3:] in (card_hash(with_promise(old, x), tx.inputs[0][0]) for x in (0, 1)):
            continue  # the card the reader holds, recorded again
        if rec[:3] == b"\xff\x01\x03" and promises(old) and not promises(rec[3:]):
            continue  # it could not be accepted (condition 5), so it takes no place
        if rec[:3] == b"\xff\x01\x06" or rec[:3] == b"\xff\x01\x03" and opens_commitment(old, rec[3:], net):
            return False  # the place of the successor is taken, or may be
    return promises(new[0]) or not promises(old)  # the promise never goes away without a question (7.8)


def carries(tx, card, origin, net):  # 7.6, condition 3; 7.7
    """tx spends origin first, and its record is the card itself or its hash."""
    return tx.inputs[0][0] == origin and card_record(tx, net) in (
        b"\xff\x01\x03" + card, b"\xff\x01\x06" + card_hash(card, origin))


def follow(contact, path, net):
    """7.6, 7.8: what a reader takes over on proven steps: (the contact after them, the place of its card in path)."""
    start = 0
    for i, tx in enumerate(path[1:], 1):
        rec, card = card_record(tx, net), contact["card"][0]
        new = (rec[3:], tx.inputs[0][0], tx.txid)
        if adds_promise(card, tx, net):
            new = (new[0] if rec[2] == CARD else with_promise(card), *new[1:])
        elif rec[:3] != b"\xff\x01\x03" or not opens_commitment(card, new[0], net) or not takes_place(card, new, path[start:i + 1], net):
            continue
        contact, start = {"card": new, "name": contact["name"]}, i
    return contact, start


def adds_promise(card, tx, net):
    """7.8: this step records the same card, with the promise."""
    rec = card_record(tx, net)
    return (rec == b"\xff\x01\x06" + card_hash(with_promise(card), tx.inputs[0][0]) or
            rec[:3] == b"\xff\x01\x03" and rec[3:3 + NAME] == card[:NAME] and promises(rec[3:]))


def contact_at(view, contact, target, net):
    """7.8: (verdict of 9.3, the contact as it is at target). The reader takes over what it meets on the way."""
    result, path = walk_path(view, *contact["card"], target)
    return result, follow(contact, path, net)[0]


def is_own(view, scripts, tx):
    """4.4: input 0 spends a coin of the notebook, read from the chain. None: that transaction is missing."""
    prev, vout = view.txs.get(tx.inputs[0][0][:32]), struct.unpack("<I", tx.inputs[0][0][32:])[0]
    return None if prev is None else vout < len(prev.outputs) and prev.outputs[vout][1] in scripts


def waits_on_others(view, scripts, op, waiting):
    """4.2: whether somebody else can still replace the payment of this coin. None: a transaction is missing."""
    if op not in waiting:
        return False
    tx = view.txs.get(op[:32])
    own = tx and is_own(view, scripts, tx)
    return None if own is None else not own


def passes_on(tx, op):
    """4.2: op is the change of tx, and tx is a step."""
    return is_step(tx) and shape(tx)["change"] is not None and op == outpoint(tx.txid, shape(tx)["change"])


def as_input_0(view, scripts, op, written=(), checked=(), steps=200):
    """4.2: what a coin of the notebook does as input 0 of a transaction with data outputs. written: the card hashes the
    app recorded itself. checked: ids of steps whose chain was found to be the notebook's own before."""
    result = "starts-a-chain"
    for _ in range(steps):
        prev = view.txs.get(op[:32])
        if prev is None:
            return "do-not-write"
        if not passes_on(prev, op):
            return result
        own = is_own(view, scripts, prev)
        if own is None:
            return "do-not-write"
        if not own:
            return "not-as-input-0"
        own = record_hash(prev, view.net)
        if prev.txid in checked or own is not None and own in written:
            return "continues"
        result, op = "continues", prev.inputs[0][0]
    return "not-checked"


MAX_INPUTS = 1000  # 4.6: of a transaction this format makes
INPUT_VSIZE = 68  # 10: what a further input adds


def is_mailbox(chain, i, can_have_cards=True):
    """4.6: the even receive indexes, also those of cards not made yet. None in a notebook without a BIP-32 master (3.1)."""
    return can_have_cards and chain == 0 and i % 2 == 0


def largest_first(coins):
    """4.6, step 1. Coins are (sats, outpoint)."""
    return sorted(coins, key=lambda c: (-c[0], c[1]))


def pays_for_itself(coin, rate):
    """4.6: whether a coin brings more than its input costs."""
    return coin[0] > rate * INPUT_VSIZE


def moved(coins, rate):
    """4.6: what one transaction to the notebook's own next address leaves of these coins, or None: it is not made."""
    left = sum(c[0] for c in coins) - rate * vsize(0, [], len(coins))
    return left if coins and left >= DUST and pays_for_itself((left,), rate) else None


def emptying(coins, rate):
    """4.6: the coins of each transaction of the emptying step, and those that stay. All are in blocks."""
    small = [c for c in coins if not pays_for_itself(c, rate)]
    coins, made = largest_first(c for c in coins if pays_for_itself(c, rate)), []
    while moved(coins[:MAX_INPUTS], rate) is not None:
        made.append(coins[:MAX_INPUTS])
        coins = coins[MAX_INPUTS:]
    return made, coins + small


def emptied(coins, g, rate):
    """4.6: the coins the emptying step before card g spends, none if they are too small to move. coins: {(chain, index):
    (sats, outpoint)}."""
    used = [c for (chain, i), c in coins.items() if is_mailbox(chain, i) and i <= 2 * g]
    stay = emptying(used, rate)[1]
    return [c for c in used if c not in stay]


def before_end(coins, first, continues, rate, own_waiting=(), others_waiting=()):
    """6.3: what sends all money away needs next: ("join", coins), ("wait", None) or ("end", (coins, those that stay)).
    first: input 0, one of the coins; continues: whether it is the chain's newest coin. The last two are coins that are
    not in a block: those of the note chain that own transactions made, and all others."""
    apart = continues or not pays_for_itself(first, rate)  # input 0 has a place of its own
    worth = largest_first(c for c in coins if pays_for_itself(c, rate) and (c == first or c not in others_waiting)
                          and not (apart and c == first))
    if len(worth) > MAX_INPUTS - apart:
        ready = [c for c in worth if c not in own_waiting and c not in others_waiting][:MAX_INPUTS]
        if len(ready) > 1 and moved(ready, rate) is not None:
            return "join", ready
    if any(not (continues and c == first) for c in own_waiting):
        return "wait", None
    used = [first] + [c for c in worth if c != first][:MAX_INPUTS - 1]
    gone = set(used)
    return "end", (used, [c for c in coins if c not in gone])


def first_coin(view, scripts, coins, mailboxes=(), later=(), waiting=()):
    """4.2: (what to do, coin) for a new chain. Coins are (sats, outpoint). mailboxes: scripts whose coins stay (4.6).
    later: those of cards after the next one. waiting: outpoints that are not in a block."""
    def script(op):
        prev = view.txs.get(op[:32])
        return prev and prev.outputs[struct.unpack("<I", op[32:])[0]][1]
    kept = [c for c in coins if script(c[1]) not in mailboxes]
    if coins and not kept:
        return "add-money-first" if all(script(c[1]) in later for c in coins) else "empty-the-mailbox-first", None
    unsure = {c[1]: waits_on_others(view, scripts, c[1], waiting) for c in kept}
    if None in unsure.values():
        return "do-not-write", None
    coins = sorted(kept, key=lambda c: (unsure[c[1]], -c[0], c[1]))
    use = {c[1]: as_input_0(view, scripts, c[1]) for c in coins}
    if {"do-not-write", "not-checked"} & set(use.values()):
        return "do-not-write", None
    for op, result in use.items():
        if result != "not-as-input-0":
            return "write", op
    return ("pay-it-to-the-notebook-first", coins[0][1]) if coins else ("no-coin", None)


def first_coin_of_an_end(view, scripts, coins, mailboxes=(), waiting=()):
    """6.3: as first_coin. If that gives no coin to use at once, or one that waits on somebody else, a coin of a mailbox may
    stand first as well."""
    def sure(found):
        return found[0] == "write" and not waits_on_others(view, scripts, found[1], waiting)
    found = first_coin(view, scripts, coins, mailboxes, (), waiting)
    if found[0] == "do-not-write" or sure(found):
        return found
    second = first_coin(view, scripts, coins, waiting=waiting)
    return second if second[0] == "do-not-write" or sure(second) or found[1] is None else found


def newest_coin(view, scripts, tx):
    """9.7: where the chain of an own transaction stands: (state, the coin or None). "contradictory" is no answer."""
    while (change := shape(tx)["change"]) is not None:
        if tx.outputs[change][1] not in scripts:
            return "passed-on", None
        op = outpoint(tx.txid, change)
        spends = [t for t in view.spenders(op) if any(i[0] == op and signature_ok(view, t, n) for n, i in enumerate(t.inputs))]
        if not spends:
            return "open", op
        spends = [t for t in spends if t.txid in view.confirmed] or spends
        if len(spends) > 1:
            return "contradictory", None
        tx = spends[0]
        if tx.inputs[0][0] != op or not is_step(tx):
            return "broken", None
    return "ended", None


def chain_that_goes_on(view, scripts, net):
    """9.7: the newest coin of the open own chain whose last own card or card-hash record is the latest, or None. No answer
    about an own chain is none about the notebook: "contradictory"."""
    cards = {t.txid for t in own_card_records(view, scripts, net)}

    def place(tx):  # in a block before waiting; the id decides between waiting ones
        return view.confirmed.get(tx.txid, len(view.confirmed)), tx.txid
    best = None
    for last in view.txs.values():
        if not is_step(last) or not is_own(view, scripts, last) or shape(last)["change"] is None:
            continue
        state, op = newest_coin(view, scripts, last)
        if state == "contradictory" and as_input_0(view, scripts, outpoint(last.txid, shape(last)["change"])) == "continues":
            return state
        if state != "open" or op[:32] != last.txid or as_input_0(view, scripts, op) != "continues":
            continue
        tx = last
        while tx.txid not in cards and passes_on(view.txs[tx.inputs[0][0][:32]], tx.inputs[0][0]):
            tx = view.txs[tx.inputs[0][0][:32]]
        rank = (1, place(tx)) if tx.txid in cards else (0, place(last))
        best = max(best or (rank, op), (rank, op))
    return best and best[1]


def payment_plan(amount, rate, newest, others, card, keep=(), mailbox=()):
    """4.6: a payment without a text. Coins are (sats, outpoint). card: the notebook has a card or card-hash record.
    keep: the coins of the payment this one replaces. mailbox: coins that a payment never takes.
    {inputs, record, change} or None when the notebook cannot pay and go on."""
    keep = list(keep)
    more_coins = largest_first(c for c in others if c not in keep and c not in mailbox)

    def fill(coins, more, data, must_have_change):
        for extra in range(min(len(more), MAX_INPUTS - len(coins)) + 1):
            used = coins + more[:extra]
            left = sum(c[0] for c in used) - amount
            if left < 0:
                continue
            change = left - rate * vsize(1, data, len(used))
            if used and (change >= DUST or not must_have_change and left >= rate * vsize(1, data, len(used), change=0)):
                return {"inputs": [c[1] for c in used], "record": bool(data), "change": change if change >= DUST else None}
        return None
    plan = None if newest in keep else fill(keep, more_coins, [], False)
    if plan or newest is None:
        return plan
    return fill([newest] + [c for c in keep if c != newest], more_coins, [bytes([0xFF, 1, PAYMENT])] if card else [], card)


def own_card_records(view, scripts, net):  # 3.3
    return [t for t in view.txs.values() if card_record(t, net) and
            is_own(view, scripts, t)]


def find_card(cards, h, origin, names):
    """7.8, after a restore: (number, name, promise) of the own card behind a card-hash record, or None. cards: the cards of
    the phrase for the counted numbers, without a name. names: the empty one, those of published_names, and a typed one."""
    for g, card in cards.items():
        for name in names:
            for promise in (False, True):
                n = name.encode()
                if card_hash(card[:NAME] + bytes([len(n) | PROMISE * promise]) + n, origin) == h:
                    return g, name, promise
    return None


def of_the_phrase(cards, published):
    """7.6, after a restore: the cards of kind 03 records that count, those whose first 1,302 bytes the phrase gives."""
    return [c for c in published if any(c[:NAME] == x[:NAME] for x in cards.values())]


def published_names(cards, published):
    """7.8: the names in the own kind 03 records."""
    return [c[NAME + 1:].decode() for c in of_the_phrase(cards, published)]


def proof_setting(found, own=()):
    """7.8: the setting after a restore, by what find_card gave for each kind 06 record, and the cards of_the_phrase of kind
    03. Without any own card record it is on, the default. It is never off: a card without the promise may be recorded by
    anybody with the spending key."""
    promised = any(f and f[2] for f in found) or any(map(promises, own))
    return "on" if promised or not (found or own) else "ask, on is preset"


def not_written_here(view, scripts, net, written):  # 7.6
    """Own card records the app did not write. written: the card hashes it did."""
    return [t for t in own_card_records(view, scripts, net) if record_hash(t, net) not in written]


def card_before(view, target, steps=50):  # 9.4
    """(result, txid of the nearest earlier transaction with a card record). A hint; walk() proves it."""
    tx = view.txs[target]
    for _ in range(steps + 1):
        if card_record(tx, view.net):
            return "found", tx.txid
        op = tx.inputs[0][0]
        prev = view.txs.get(op[:32])
        if prev is None:
            return "not-checked", None
        if not passes_on(prev, op):
            return "start-of-chain", None
        tx = prev
    return "not-checked", None


# --- 10 sizes ---

def vsize(recipients, payloads, inputs=1, change=1):
    """A note with P2WPKH inputs (72-byte signatures) and P2WPKH outputs."""
    tx = Tx([[bytes(36), SEQUENCE, [bytes(72), bytes(33)]]] * inputs,
            [(0, b"\x00\x14" + bytes(20))] * (recipients + change) + [(0, op_return(p)) for p in payloads])
    full, base = len(tx.raw()), len(tx.raw(False))
    return (3 * base + full + 3) // 4


def costs():
    def cuts(n):
        return [bytes(min(MAX_OUTPUT_BYTES, n - i)) for i in range(0, n, MAX_OUTPUT_BYTES)]
    bare = 4 + 32 + 24 + 16 + 33 + 100

    def note(people):  # with the sender proof, which is on by default (7.8)
        return bare + 3 + people * (ENTRY + TAG)
    whole_card = NAME + 1 + 10
    rows = [
        ("Public note, 100 characters, no recipient", 0, 100),
        ("The same to one person", 1, 100),
        ("Private self-note, 100 characters", 0, 143),
        ("The same with a password", 0, 162),
        ("Private note to 1 contact, 100 characters", 1, note(1)),
        ("The same with a password", 1, note(1) + 19),
        ("Private note to 2 contacts", 2, note(2)),
        ("Private note to 5 contacts", 5, note(5)),
        ("Private note to 64 contacts (the limit)", 64, note(64)),
        ("Private note to 1 contact, without the sender proof", 1, bare + ENTRY),
        ("Private note to 5 contacts, without the sender proof", 5, bare + 5 * ENTRY),
        ("Private note to 64 contacts, without the sender proof", 64, bare + 64 * ENTRY),
        ("Setup note: the first to a contact, with the pair key", 1, note(1) + 3 + 32),
        ("First private note with the full card inside (name of 10 bytes)", 1, note(1) + 3 + whole_card + 68),
        ("Card on chain (name of 10 bytes)", 0, 3 + whole_card),
        ("Card-hash record, own transaction; also the promise of 7.8", 0, 35),
        ("Card-hash record or card pointer behind a public note, added", None, 35),
        ("End of notebook, all to one address", 0, 3),
        ("Payment from the chain's newest coin, with the record of 3 bytes", 1, 3),
        ("Payment from other coins, one input, no record", 1, 0),
        ("Coin paid to the notebook itself before it starts a chain (4.2)", None, 0),
        ("Note under the pair key (8.10), 100 characters", 1, 3 + CHECK + 24 + 16 + 1 + 100),
        ("Note under the pair key with a password", 1, 3 + 19 + CHECK + 24 + 16 + 1 + 100),
    ]
    out = []
    for name, to, size in rows:
        if to is not None:
            n = vsize(to, cuts(size))
        else:
            n = vsize(0, [bytes(80), bytes(size)]) - vsize(0, [bytes(80)]) if size else vsize(0, [])
        out.append({"what": name, "bytes": size, "outputs": len(cuts(size)), "vbytes": n, "fee_sats_at_2": 2 * n,
                    "sent_to_recipients_sats": 294 * (to or 0)})
    return out


# --- the vectors ---

def words(indices):
    with open(os.path.join(ROOT, "notes-core", "src", "english.txt")) as f:
        w = f.read().split()
    return " ".join(w[i] for i in indices)


def verdict(fn, *a, **kw):
    try:
        return fn(*a, **kw)
    except Unreadable as e:
        return str(e)


def tx_json(tx):
    return {"outputs": [{"sats": v, "script": s.hex()} for v, s in tx.outputs], "inputs": len(tx.inputs),
            "first_input_sequence": f"{tx.inputs[0][1]:08x}"}


def flip(b, i):
    return b[:i] + bytes([b[i] ^ 1]) + b[i + 1:]


def build():
    seeds = {"A": bytes(range(16)), "B": bytes(range(16, 32)), "C": bytes(range(32, 48))}
    a, b, c = (Notebook(seeds[x], REGTEST, 0) for x in "ABC")
    v = {"about": "Test vectors for docs/NOTE-FORMAT.md. Check: python3 scripts/note-format/check.py. All bytes are hex; "
                  "txids are in the byte order used inside transactions. Seeds are public test values. "
                  "Network is regtest (id 3) unless a row says otherwise.",
         "status": "DRAFT, not frozen",
         "missing": ["a merkle proof of confirmation",
                     "dropping stored results when the chain source changes"]}

    v["keys"] = [{
        "bip32_seed": nb.seed.hex(), "network": nb.net, "notebook": nb.n,
        "card_child_keys": {str(g): nb.branch(0, g).hex() for g in (0, 1, 255)},
        "card_seeds": {str(g): nb.card_seed(g).hex() for g in (0, 1, 255)},
        "card_public_key_sha256": {str(g): sha256(xwing_public(nb.card_seed(g))).hex() for g in (0, 1, 255)},
        "self_child_key": nb.branch(1).hex(), "self_secret": nb.self_secret.hex(),
        "copy_child_key": nb.branch(2).hex(), "copy_secret": nb.copy_secret.hex(),
        "script_0_0": nb.script(0, 0).hex(), "script_1_0": nb.script(1, 0).hex(),
        "mailboxes": {str(g): nb.mailbox(g).hex() for g in (0, 1, 255)},
    } for nb in (a, b, c, Notebook(seeds["A"], REGTEST, 2), Notebook(seeds["A"], 0, 0))]

    v["proof_keys"] = [{"notebook": f"keys[{n}]", "child_keys": {str(g): nb.branch(3, g).hex() for g in (0, 1, 255)},
                        "proof_secrets": {str(g): nb.proof_secret(g).hex() for g in (0, 1, 255)},
                        "proof_keys": {str(g): nb.proof_key(g).hex() for g in (0, 1, 255)}} for n, nb in enumerate((a, b, c))]

    # Cards
    com = a.commitments()
    v["card_commitments"] = {"notebook": "keys[0]", **{f"c_{g}": com[g].hex() for g in (0, 1, 2, 3, 254, 255, 256)}}

    # One card after the other, and nobody ever writes or pays (3.1); then single cases
    def gap_row(g, used):
        pay = payment_before(g, used)
        after = used + [pay] * (pay is not None)
        return {"card": g, "used_receive_indexes": used, "pay_index": pay,
                "scan_reaches_mailbox": 2 * g <= last_found(after) + 20}, after
    rows, used = [], []
    for g in range(1, 256):
        row, used = gap_row(g, used)
        rows.append(row)
    v["own_payment_before_a_card"] = {
        "idle_cards_1_to_255": {"payments": [[x["card"], x["pay_index"]] for x in rows if x["pay_index"] is not None],
                                "every_mailbox_reached": all(x["scan_reaches_mailbox"] for x in rows)},
        "single": [gap_row(g, u)[0] for g, u in ((9, []), (10, []), (10, [0]), (11, [1]), (11, [2]), (11, [1, 60]))]}

    def card(nb, g, following, name, mailbox=None, promise=False):
        return card_bytes(nb.net, g, mailbox or nb.mailbox(g), xwing_public(nb.card_seed(g)), nb.proof_key(g), following, name,
                          promise)

    def recipient(nb, g=0):
        return Recipient(nb.script(0, 2 * g), xwing_public(nb.card_seed(g)), nb.proof_key(g))

    funding = Tx([[bytes(32) + struct.pack("<I", 0), SEQUENCE]], [(100_000, a.script(0, 1))])
    origin = outpoint(funding.txid, 0)
    card0, card1 = card(a, 0, com[1], "Ana"), card(a, 1, com[2], "Ana")
    h0 = card_hash(card0, origin)
    code = short_code(h0)
    v["card"] = {"card": card0.hex(), "origin": origin.hex(), "card_hash": h0.hex(), "short_code_numbers": code,
                 "short_code": words(code), "on_chain_record": (b"\xff\x01\x03" + card0).hex(),
                 "card_hash_record": (b"\xff\x01\x06" + h0).hex(),
                 "with_the_promise": with_promise(card0).hex(),
                 "card_hash_with_the_promise": card_hash(with_promise(card0), origin).hex()}

    # Text
    good = ["Hello", "a\tb\nc", "Gr\u00fc\u00dfe, \u4f60\u597d \U0001f44b\U0001f3fd", " ", "PNTE100 is just text",
            "\ufeffstarts with U+FEFF", "\u202eshown as a mark"]
    bad = {"empty": b"", "record marker": b"\xffabc", "cut character": b"\xe4\xbd", "continuation byte first": b"\xa0abc",
           "overlong": b"\xc0\x80", "surrogate": b"\xed\xa0\x80", "above U+10FFFF": b"\xf4\x90\x80\x80",
           "carriage return": b"a\r\nb", "NUL": b"a\x00", "DEL": b"a\x7f", "C1 control": b"a\xc2\x85b"}
    v["text_accepted"] = [{"utf8": s.encode().hex(), "ok": text_ok(s.encode())} for s in good]
    v["text_refused"] = [{"why": k, "bytes": x.hex(), "ok": text_ok(x)} for k, x in bad.items()]
    lines = "first line of the note\nsecond"
    family = "\U0001f468\u200d\U0001f469\u200d\U0001f467"
    splits = [("fits", "x" * 80, 80), ("one byte more", "x" * 81, 80), ("line break wins over a later space", lines + " line", 30),
              ("space", "the quick brown fox jumps over", 24), ("space too far back", "a " + "b" * 30, 24),
              ("four-byte characters", "\U0001f600" * 11, 30), ("letter and accent", "x" * 23 + "e\u0301" + "y" * 5, 24),
              ("emoji sequence longer than the window", "ab" + family * 2, 20), ("flag", "x" * 20 + "\U0001f1e8\U0001f1ed!", 24),
              ("several outputs", "word " * 60, 80)]
    v["split_text"] = [{"what": n, "text": t, "max_output_bytes": m, "outputs": [x.hex() for x in split_text(t, m)]}
                       for n, t, m in splits]
    for (_, t, m), row in zip(splits, v["split_text"]):
        parts = [bytes.fromhex(x) for x in row["outputs"]]
        assert b"".join(parts) == t.encode() and all(text_ok(x) and len(x) <= m for x in parts)
    v["op_return_scripts"] = [{"payload_bytes": n, "script_prefix": op_return(bytes(n))[:-n].hex()}
                              for n in (1, 75, 76, 80, 255, 256, 65535, 65536)]

    # Context
    v["contexts"] = [{"kind": k, "network": n, "first_input": op.hex(), "recipient_scripts": [s.hex() for s in ss],
                      "ctx": context(k, n, op, ss).hex()} for k, n, op, ss in (
        (SELF, 3, origin, []), (SELF | PW, 3, origin, []), (NOTE, 3, origin, [b.script(0, 0)]),
        (NOTE, 0, origin, [b.script(0, 0)]), (NOTE, 3, origin, [b.script(0, 0), c.script(0, 0)]),
        (NOTE, 3, origin, [c.script(0, 0), b.script(0, 0)]))]

    # Sealed records
    def det(label, n):
        """Fixed stand-ins for random bytes."""
        return b"".join(sha256(label.encode() + bytes([i])) for i in range(n // 32 + 1))[:n]
    block, password = pw_block(det("salt", 16), 1, 10), "correct horse battery staple"
    op = outpoint(det("some txid", 32), 1)
    text = "Meet at noon. \u2615"
    v["self_notes"] = []
    for blk in (b"", block):
        fresh = det("self random", 32)
        rec = seal_self(a, op, text, fresh, blk, password)
        assert open_self(a, op, rec, password) == text
        ctx = context(rec[2], REGTEST, op, [])
        pwk = pw_key(blk, password) if blk else b""
        v["self_notes"].append({
            "self_secret": a.self_secret.hex(), "first_input": op.hex(), "text": text, "random": fresh.hex(),
            "nonce": rec[3 + len(blk):][:24].hex(), "password": password if blk else None, "password_block": blk.hex(), "password_key": pwk.hex(),
            "ctx": ctx.hex(), "body_key": body_keys(a.self_secret, pwk, ctx)[0].hex(), "record": rec.hex(),
            "refused": {
                "other first input": verdict(open_self, a, flip(op, 0), rec, password),
                "other notebook": verdict(open_self, b, op, rec, password),
                "last bit of the tag": verdict(open_self, a, op, flip(rec, len(rec) - 1), password),
                "cut to 43 bytes": verdict(open_self, a, op, rec[:43], password),
                "wrong password": verdict(open_self, a, op, rec, "wrong") if blk else None,
                "17 passes": verdict(open_self, a, op, rec[:19] + b"\x11" + rec[20:], password) if blk else None}})

    to_b, to_c = recipient(b), recipient(c)
    pkb = to_b.pk
    sb, sc = b.script(0, 0), c.script(0, 0)
    carrier = det("carrier txid", 32)
    offline = card0 + origin + carrier
    cases = [("one contact", [to_b], inner(h0, [], text), b""),
             ("two contacts, card transaction named", [to_b, to_c],
              inner(h0, [(1, carrier)], text), b""),
             ("one contact, password", [to_b], inner(bytes(32), [], text), block),
             ("one contact, full card inside", [to_b], inner(h0, [(2, offline)], text), b"")]
    v["private_notes"] = []
    for name, to, plain, blk in cases:
        rec, mid = seal_note(a, op, to, plain, det("note random", 32), blk, password)
        scripts = [x.script for x in to]
        me = (sb, [b.card_seed(1), b.card_seed(0)])

        def read(r=rec, o=op, s=scripts, pw=password, **kw):
            return verdict(open_note, REGTEST, o, s, r, pw, **(kw or {"mine": me}))
        opened = read()
        assert opened == read(copy_secret=a.copy_secret) == parse_inner(plain, REGTEST, len(to)), name
        first = 4 + len(blk)
        bads = {"other first input": read(o=flip(op, 0)), "other recipient script": read(s=[sc] + scripts[1:]),
                "second recipient missing" if len(to) > 1 else "one recipient too many":
                    read(s=scripts[:1] if len(to) > 1 else scripts + [sc]),
                "reader without the card key": read(mine=(sb, [b.card_seed(1)])),
                "bit in the ML-KEM ciphertext": read(flip(rec, first)),
                "bit in the X25519 key": read(flip(rec, first + 1088)),
                "X25519 key all zero": read(rec[:first + 1088] + bytes(32) + rec[first + 1120:]),
                "bit in the wrap": read(flip(rec, first + 1120)),
                "bit in the commitment": read(flip(rec, first + len(to) * ENTRY)),
                "bit in the nonce": read(flip(rec, first + len(to) * ENTRY + 32)),
                "bit in the tag": read(flip(rec, len(rec) - 1)), "cut by one byte": read(rec[:-1]),
                "read by the sender, bit in the second byte of the ML-KEM ciphertext":
                    read(flip(rec, first + 1), copy_secret=a.copy_secret)}
        if blk:
            bads["wrong password"] = read(pw="wrong")
            bads["no password"] = read(pw=None)
            bads["17 passes"] = read(flip(flip(rec, 3 + 16), 3 + 16)[:19] + b"\x11" + rec[20:])
            bads["2^19 KiB"] = read(rec[:20] + b"\x13" + rec[21:])
            bads["2 lanes"] = read(rec[:21] + b"\x02" + rec[22:])
        v["private_notes"].append({
            "what": name, "copy_secret": a.copy_secret.hex(), "first_input": op.hex(),
            "recipients": [{"script": r.script.hex(), "card_seed": x.card_seed(0).hex()}
                           for r, x in zip(to, (b, c))],
            "inner": plain.hex(), "random": det("note random", 32).hex(), "password": password if blk else None,
            "password_block": blk.hex(), **mid, "record": rec.hex(), "opened": opened, "refused": bads})

    # The generator returns the same bytes again (8.11). Only what is named here may be the same in both records.
    fresh = det("repeated random", 32)

    def parts(rec, mid):
        return {"record": rec.hex(), "nonce": mid["nonce"], "eseeds": mid["eseeds"], "body_key": mid["body_key"]}

    def self_parts(t, blk=b"", pw=None, nb=a):
        rec = seal_self(nb, op, t, fresh, blk, pw)
        key, _ = body_keys(nb.self_secret, pw_key(blk, pw) if blk else b"", context(rec[2], REGTEST, op, []))
        return parts(rec, {"nonce": rec[3 + len(blk):][:24].hex(), "eseeds": [], "body_key": key.hex()})
    wrong_card = to_b._replace(pk=xwing_public(c.card_seed(1)))
    both = parts(*seal_note(a, op, [to_b, to_c], inner(h0, [], "Yes"), fresh))
    pairs = {"self-note, two texts": (self_parts("Yes"), self_parts("No")),
             "self-note, two notebooks": (self_parts("Yes"), self_parts("Yes", nb=b)),
             "self-note, two passwords": (self_parts("Yes", block, "one"), self_parts("Yes", block, "two")),
             "note to a contact, two texts": [
                 parts(*seal_note(a, op, [to_b], inner(h0, [], t), fresh)) for t in ("Yes", "No")],
             "note to a contact, first to a wrong card": [
                 parts(*seal_note(a, op, [k], inner(h0, [], "Yes"), fresh)) for k in (wrong_card, to_b)],
             "with the sender proof, two texts": [
                 parts(*seal_note(a, op, [to_b], (h0, [], t), fresh, proof=0)) for t in ("Yes", "No")],
             "with the sender proof, first to a card with another proof key": [
                 parts(*seal_note(a, op, [k], (h0, [], "Yes"), fresh, proof=0)) for k in (to_b._replace(proof_key=c.proof_key(1)), to_b)],
             "without the sender proof and with it": [
                 parts(*seal_note(a, op, [to_b], inner(h0, [], "Yes"), fresh)),
                 parts(*seal_note(a, op, [to_b], (h0, [], "Yes"), fresh, proof=0))],
             "two recipients of one note": [{**both, "eseeds": [e]} for e in both["eseeds"]],
             "the same note again": [
                 parts(*seal_note(a, op, [to_b], inner(h0, [], "Yes"), fresh)) for _ in range(2)]}
    v["repeated_random"] = {"random": fresh.hex(), "first_input": op.hex(), "pairs": [
        {"what": k, "first": x, "second": y,
         "same_key_and_nonce": (x["body_key"], x["nonce"]) == (y["body_key"], y["nonce"]), "same_record": x["record"] == y["record"],
         "same_nonce": x["nonce"] == y["nonce"], "same_eseed": bool(x["eseeds"]) and x["eseeds"] == y["eseeds"]} for k, (x, y) in pairs.items()]}
    for row in v["repeated_random"]["pairs"]:  # one key and nonce never seal two texts
        assert not row["same_key_and_nonce"] or row["same_record"], row["what"]

    # The writer's check of a finished record (8.6, step 10). A wrap that went wrong before the body was sealed
    # is invisible to the sender's own opening.
    good, mid = seal_note(a, op, cases[1][1], cases[1][2], det("note random", 32))
    shared = [bytes.fromhex(x) for x in mid["shared_secrets"]]
    wrong, _ = seal_note(a, op, cases[1][1], cases[1][2], det("note random", 32), forge=det("other K", 32))
    v["writer_check"] = [{"what": n, "record_sha256": sha256(x).hex(),
                          "result": writer_check(a, op, [sb, sc], x, shared, cases[1][2]),
                          "opens_for_the_sender": isinstance(
                              verdict(open_note, REGTEST, op, [sb, sc], x, copy_secret=a.copy_secret), dict)}
                         for n, x in (("good", good), ("another K in the second wrap", wrong),
                                      ("bit in the tag", flip(good, len(good) - 1)))]

    # A dishonest sender gives the second recipient another key (8.8)
    to = cases[1][1]
    rec, _ = seal_note(a, op, to, cases[1][2], det("note random", 32), forge=det("other K", 32))
    v["different_key_for_one_recipient"] = {
        "record": rec.hex(), "first_input": op.hex(),
        "recipient_0": verdict(open_note, REGTEST, op, [sb, sc], rec, mine=(sb, [b.card_seed(0)]))["text"],
        "recipient_1": verdict(open_note, REGTEST, op, [sb, sc], rec, mine=(sc, [c.card_seed(0)]))}

    # A dishonest sender uses an all-zero X25519 key and wraps K correctly for the result (8.9)
    ss_m, ct_m = mlkem_encaps(pkb[:1184], det("m", 32))
    zero = bytes(32)
    ss = hashlib.sha3_256(ss_m + zero + zero + pkb[1184:] + bytes.fromhex("5c2e2f2f5e5c")).digest()
    rec, _ = seal_note(a, op, [to_b], cases[0][2], det("note random", 32), kems=[(ss, ct_m + zero)])
    v["all_zero_x25519_key_well_wrapped"] = {
        "record": rec.hex(), "first_input": op.hex(), "recipient_script": sb.hex(), "card_seed": b.card_seed(0).hex(),
        "result": verdict(open_note, REGTEST, op, [sb], rec, mine=(sb, [b.card_seed(0)]))}

    # The inner layout (8.5); each of these is sealed correctly, so only this check can refuse it
    item1, item2 = (1, carrier), (2, offline)
    bad_card = card0[:PROOF_KEY - 32] + bytes(32) + card0[PROOF_KEY:]
    inners = {"no items": inner(h0, [], "x"), "items 01 and 02": inner(h0, [item1, item2], "x"),
              "items in the wrong order": inner(h0, [item2, item1], "x"), "item twice": inner(h0, [item1, item1], "x"),
              "item 03, not yet": inner(h0, [(3, bytes(64))], "x"), "item 01 of 31 bytes": inner(h0, [(1, bytes(31))], "x"),
              "item longer than the data": h0 + b"\x01\x00\x20" + bytes(31), "no end of items": h0 + b"\x01\x00\x20" + bytes(32),
              "card with another hash than sender_card": inner(bytes(32), [item2], "x"),
              "card with a bad key": inner(card_hash(bad_card, origin), [(2, bad_card + origin + carrier)], "x"),
              "sender proof for one recipient": inner(h0, [(TAGS, bytes(16))], "x"),
              "sender proof of 15 bytes": inner(h0, [(TAGS, bytes(15))], "x"),
              "sender proof for two recipients": inner(h0, [(TAGS, bytes(32))], "x"),
              "sender proof without a sender card": inner(bytes(32), [(TAGS, bytes(16))], "x"),
              "items 01, 02 and 04": inner(h0, [item1, item2, (TAGS, bytes(16))], "x"),
              "no text": inner(h0, [], ""), "text with a control character": inner(h0, [], "a\r"),
              "text not UTF-8": inner(h0, [], "") + b"\xff"}
    v["inner_checks"] = []
    for name, plain in inners.items():
        rec, _ = seal_note(a, op, cases[0][1], plain, det("note random", 32))
        res = verdict(open_note, REGTEST, op, [sb], rec, mine=(sb, [b.card_seed(0)]))
        v["inner_checks"].append({"what": name, "inner": plain.hex(), "result": res if isinstance(res, str) else "opened"})
    key_a = body_keys(a.self_secret, b"", context(SELF, REGTEST, op, []))[0]
    head = b"\xff\x01\x01"
    rec = head + bytes(24) + xchacha_seal(key_a, bytes(24), context(SELF, REGTEST, op, []) + head, b"a\r")
    v["self_note_with_control_character"] = {"record": rec.hex(), "first_input": op.hex(), "result": verdict(open_self, a, op, rec)}

    # The tag of the AEAD is right, the text is not (6.4, 8.7): never "wrong password"
    v["self_note_with_password_and_bad_text"] = []
    for name, bad_text in (("control character", b"a\r"), ("not UTF-8", b"\xe4\xbd")):
        ctx, head = context(SELF | PW, REGTEST, op, []), b"\xff\x01\x81" + block
        rec = head + bytes(24) + xchacha_seal(body_keys(a.self_secret, pw_key(block, password), ctx)[0], bytes(24), ctx + head, bad_text)
        v["self_note_with_password_and_bad_text"].append({
            "what": name, "record": rec.hex(), "first_input": op.hex(), "password": password,
            "result": verdict(open_self, a, op, rec, password), "with_another_password": verdict(open_self, a, op, rec, "wrong")})

    # Limits; the long inputs are described, not stored
    def shaped(record, n):
        outs = [(294, b"\x00\x14" + i.to_bytes(20, "big")) for i in range(n)] + [(1000, a.script(1, 0))]
        return classify(Tx([[op, SEQUENCE]], outs + [(0, op_return(x)) for x in split_record(record, 80)]), REGTEST)

    def note_of(n, count, extra=74 + 32):
        return shaped(b"\xff\x01\x02" + bytes([count]) + bytes(count * ENTRY + extra), n)

    def pw_of(t, m, p, kind=0x81):
        return shaped(bytes([0xFF, 1, kind]) + bytes(16) + bytes([t, m, p]) + bytes(41), 0)
    v["limits"] = {
        "private note record of zero bytes, 64 recipients": note_of(64, 64), "65 recipients": note_of(65, 65),
        "count 0": note_of(1, 0), "1 recipient, one byte short": note_of(1, 1, 73 + 32),
        "text of 100,000 letters": shaped(b"x" * 100_000, 0), "text of 100,001 letters": shaped(b"x" * 100_001, 0),
        "password block, t 1, m 10, p 1": pw_of(1, 10, 1), "t 16, m 18": pw_of(16, 18, 1), "t 0": pw_of(0, 16, 1),
        "t 17": pw_of(17, 16, 1), "m 9": pw_of(3, 9, 1), "m 19": pw_of(3, 19, 1), "p 0": pw_of(3, 16, 0), "p 2": pw_of(3, 16, 2),
        "kind 81 without a full password block": shaped(b"\xff\x01\x81" + bytes(5), 0),
        "kind 83": pw_of(3, 16, 1, 0x83), "self-note record of 43 bytes": shaped(b"\xff\x01\x01" + bytes(40), 0),
        "self-note record of 44 bytes": shaped(b"\xff\x01\x01" + bytes(41), 0),
        "card hash of 34 bytes": shaped(b"\xff\x01\x06" + bytes(31), 0),
        "card pointer without text": shaped(b"\xff\x01\x04" + bytes(32), 0),
        "card hash with a recipient": shaped(b"\xff\x01\x06" + bytes(32), 1),
        "card with a recipient": shaped(b"\xff\x01\x03" + card0, 1)}

    # Key checks (7.4)
    p = 2**255 - 19
    order8 = 325606250916557431795983626356110631294008115727848805560023387167927233504
    order8b = 39382357235489614581723060781553021112529911719440698176882885853963445705823
    points = {"0": 0, "1": 1, "order 8, first": order8, "order 8, second": order8b, "p-1": p - 1, "p": p, "p+1": p + 1,
              "p+9, a second encoding of the base point": p + 9, "base point with the high bit": 9 + 2**255}
    v["x25519_keys_refused"] = [{"why": k, "key": u.to_bytes(32, "little").hex(), "ok": x25519_key_ok(u.to_bytes(32, "little")),
                                 "gives_all_zero": x25519(bytes(32), u.to_bytes(32, "little")) == bytes(32)}
                                for k, u in points.items()]
    over = (int.from_bytes(pkb[:3], "little") & ~0xFFF | 3329).to_bytes(3, "little") + pkb[3:]
    v["card_checks"] = {
        "card 0": isinstance(verdict(parse_card, card0, REGTEST), dict),
        "ML-KEM coefficient 3329": verdict(parse_card, card0[:RECEIVE_KEY] + over + card0[RECEIVE_KEY + len(over):], REGTEST),
        "low-order X25519 key": verdict(parse_card, bad_card, REGTEST),
        "low-order proof key": verdict(parse_card, card0[:PROOF_KEY] + bytes(32) + card0[NEXT:], REGTEST),
        "proof key p+9": verdict(parse_card, card0[:PROOF_KEY] + (2**255 - 10).to_bytes(32, "little") + card0[NEXT:], REGTEST),
        "with the promise": isinstance(verdict(parse_card, with_promise(card0), REGTEST), dict),
        "name length byte 40": verdict(parse_card, card0[:NAME] + b"\x40" + b"a" * 64, REGTEST),
        "name of 33 bytes": verdict(parse_card, card0[:NAME] + b"\x21" + b"a" * 33, REGTEST),
        "name not UTF-8": verdict(parse_card, card0[:NAME] + b"\x01\xff", REGTEST),
        "name with a tab": verdict(parse_card, card0[:NAME] + b"\x01\t", REGTEST),
        "cut before the name length": verdict(parse_card, card0[:NAME], REGTEST),
        "no name": isinstance(verdict(parse_card, card0[:NAME] + b"\x00", REGTEST), dict),
        "card 255 with a next commitment": verdict(parse_card, card0[:1] + b"\xff" + card0[2:], REGTEST),
        "card 255 without": isinstance(verdict(parse_card, card(a, 255, bytes(32), "Ana"), REGTEST), dict),
        "other network": verdict(parse_card, card0, 0), "one byte too long": verdict(parse_card, card0 + b"a", REGTEST),
        "name with a line break": verdict(parse_card, card0[:NAME] + b"\x01\n", REGTEST),
        "no next-card commitment": verdict(parse_card, card0[:NEXT] + bytes(32) + card0[NAME:], REGTEST)}
    thief = Notebook(seeds["C"], REGTEST, 0)
    tests = {"the real card 1": card1,
             "card 1 with another person's key": card(thief, 1, com[2], "Ana", a.mailbox(1)),
             "card 1 with the real key and another person's next commitment": card(a, 1, det("own hash", 32), "Ana"),
             "card 1 with the real key and another person's proof key":
                 card1[:PROOF_KEY] + thief.proof_key(1) + card1[NEXT:],
             "the real card 1 with the promise": with_promise(card1),
             "card 2 instead of card 1": card(a, 2, com[3], "Ana"),
             "the real card 1 with another mailbox": card(a, 1, com[2], "Ana", thief.mailbox(0)),
             "the real card 1 with another name (the one open field, see 7.6)": card(a, 1, com[2], "Eve")}
    v["card_commitment_checks"] = [{"what": k, "card": x.hex(), "opens_the_commitment": opens_commitment(card0, x, REGTEST)}
                             for k, x in tests.items()]

    # Shapes (4.4, 6)
    chg, ret = (1000, a.script(1, 0)), lambda x: (0, op_return(x))
    pay, foreign = (294, sb), (5000, b"\x51\x20" + det("taproot", 32))
    one, two = [[op, SEQUENCE]], [[op, SEQUENCE], [outpoint(det("x", 32), 0), SEQUENCE]]
    hello, ptr = b"Hello", b"\xff\x01\x04" + carrier
    self_rec, note_rec = (bytes.fromhex(v[k][0]["record"]) for k in ("self_notes", "private_notes"))
    shapes = [
        ("public self-note", Tx(one, [chg, ret(hello)])), ("public note to two people", Tx(one, [pay, foreign, chg, ret(hello)])),
        ("text in two outputs", Tx(one, [chg, ret(hello), ret(b" world")])),
        ("text and card pointer", Tx(one, [pay, chg, ret(hello), ret(ptr)])),
        ("text and card hash", Tx(one, [chg, ret(hello), ret(b"\xff\x01\x06" + h0)])),
        ("text and a card pointer cut short", Tx(one, [pay, chg, ret(hello), ret(ptr[:-1])])),
        ("text and 35 bytes of an unknown kind", Tx(one, [pay, chg, ret(hello), ret(b"\xff\x01\x09" + carrier)])),
        ("text and a kind that may not follow text", Tx(one, [chg, ret(hello), ret(self_rec)])),
        ("change of an outside payer", Tx(two, [pay, chg, ret(hello), foreign])),
        ("output after the data, one input", Tx(one, [pay, chg, ret(hello), foreign])),
        ("two outputs after the data", Tx(two, [chg, ret(hello), foreign, foreign])),
        ("another sequence number in input 0", Tx([[op, 0xFFFFFFFF]], [chg, ret(hello)])),
        ("another sequence number in input 0, payment", Tx([[op, 0]], [foreign, chg])),
        ("no change", Tx(one, [ret(hello)])), ("change is not P2WPKH", Tx(one, [pay, foreign, ret(hello)])),
        ("empty push", Tx(one, [chg, (0, b"\x6a\x00")])),
        ("change is P2WSH", Tx(one, [(1000, b"\x00\x20" + bytes(32)), ret(hello)])),
        ("change is another witness version with 20 bytes", Tx(one, [(1000, b"\x51\x14" + bytes(20)), ret(hello)])),
        ("change script with an extra byte", Tx(one, [(1000, a.script(1, 0) + b"\x00"), ret(hello)])),
        ("data outputs not together", Tx(two, [chg, ret(hello), foreign, ret(hello)])),
        ("two pushes in one output", Tx(one, [chg, (0, op_return(hello) + push(hello))])),
        ("push not minimal", Tx(one, [chg, (0, b"\x6a\x4c\x05" + hello)])),
        ("data output with money", Tx(one, [chg, (1, op_return(hello))])),
        ("not UTF-8", Tx(one, [chg, ret(b"\xe4\xbd")])), ("payment", Tx(one, [foreign, chg])),
        ("payment, the last output is not P2WPKH", Tx(one, [chg, foreign])), ("self-note", Tx(one, [chg, ret(self_rec)])),
        ("self-note record with a recipient", Tx(one, [pay, chg, ret(self_rec)])),
        ("private note", Tx(one, [pay, chg, *map(ret, split_record(note_rec, 80))])),
        ("private note, count differs from the outputs", Tx(one, [pay, foreign, chg, ret(note_rec)])),
        ("card", Tx(one, [chg, *map(ret, split_record(b"\xff\x01\x03" + card0, 80))])), ("card hash", Tx(one, [chg, ret(b"\xff\x01\x06" + h0)])),
        ("end record cut inside its first three bytes", Tx(one, [foreign, chg, ret(b"\xff"), ret(b"\x01\x07")])),
        ("private note, the same recipient twice", Tx(one, [pay, pay, chg, *map(ret, split_record(
            bytes.fromhex(v["private_notes"][1]["record"]), MAX_OUTPUT_BYTES))])),
        ("end without a payout", Tx(one, [ret(b"\xff\x01\x07")])),
        ("end with an output after it", Tx(two, [foreign, ret(b"\xff\x01\x07"), foreign])),
        ("end with a second data output", Tx(one, [foreign, ret(b"\xff\x01\x07"), ret(b"x")])),
        ("payment that keeps the chain", Tx(one, [foreign, chg, ret(b"\xff\x01\x08")])),
        ("the same without a payee", Tx(one, [chg, ret(b"\xff\x01\x08")])),
        ("the same, one byte too long", Tx(one, [foreign, chg, ret(b"\xff\x01\x08\x00")])),
        ("the same after a text", Tx(one, [foreign, chg, ret(hello), ret(b"\xff\x01\x08")])),
        ("end", Tx(one, [foreign, ret(b"\xff\x01\x07")])), ("end with an extra byte", Tx(one, [foreign, ret(b"\xff\x01\x07\x00")])),
        ("kind 05, not yet", Tx(one, [pay, chg, ret(b"\xff\x01\x05" + bytes(60))])),
        ("record version 02", Tx(one, [chg, ret(b"\xff\x02\x01" + bytes(60))])), ("marker alone", Tx(one, [chg, ret(b"\xff")])),
        ("payment that keeps the chain, its record cut in two", Tx(one, [foreign, chg, ret(b"\xff"), ret(b"\x01\x08")]))]
    v["shapes"] = [{"what": n, **tx_json(t), "verdict": classify(t, REGTEST)} for n, t in shapes]

    # A signed chain (9)
    def spend(prev, key, outputs, vout=None):
        """Spends the change, or the output given."""
        vout = (shape(prev)["change"] or 0) if vout is None else vout
        return Tx([[outpoint(prev.txid, vout), SEQUENCE]], outputs).sign(0, key, prev.outputs[vout][0])
    ch = lambda i, sats: (sats, a.script(1, i))  # noqa: E731
    key = lambda i: a.coin_key(1, i)  # noqa: E731
    t0 = spend(funding, a.coin_key(0, 1), [ch(0, 99_000), ret(b"\xff\x01\x06" + h0)])
    t1 = spend(t0, key(0), [pay, ch(1, 98_000), ret(b"Hello Bo")])
    t2 = spend(t1, key(1), [foreign, ch(2, 92_000), ret(b"\xff\x01\x08")])
    op3 = outpoint(t2.txid, 1)
    rec3, _ = seal_note(a, op3, [to_b], inner(h0, [], "Only for Bo"), det("random 3", 32))
    t3 = spend(t2, key(2), [pay, ch(3, 85_000), *map(ret, split_record(rec3, MAX_OUTPUT_BYTES))])
    t4 = spend(t3, key(3), [(84_000, foreign[1]), ret(b"\xff\x01\x07")])
    end2 = spend(t3, key(3), [(84_000, foreign[1]), ret(b"\xff\x01\x07"), ret(b"x")])
    long_step, long_note = (spend(t1, key(1), [ch(2, 97_000), ret(b"\xa0" * n)]) for n in (MAX_PAYLOAD + 1, MAX_PAYLOAD))
    unknown = spend(t1, key(1), [ch(2, 97_000), ret(b"\xff\x01\x70" + bytes(9))])
    # Another wallet with the same phrase spends the chain's newest coin. It pays 90,000 to B: without data; with a memo
    # between the outputs; with a memo behind them, so that B is in the change position; the same with a memo of bytes
    plain = spend(t1, key(1), [(90_000, sb), ch(9, 7_000)])
    other = spend(t1, key(1), [(90_000, sb), ret(b"memo"), ch(9, 7_000)])
    swap = spend(t1, key(1), [ch(9, 7_000), (90_000, sb), ret(b"swap 1234")])
    binary = spend(t1, key(1), [ch(9, 7_000), (90_000, sb), ret(b"\x80\x01\x02")])
    after_plain, after_other, after_swap, after_binary = (
        spend(t, b.coin_key(0, 0), [(80_000, b.script(1, 0)), ret(b"I am Ana")], vout=n)
        for t, n in ((plain, 0), (other, 0), (swap, 1), (binary, 1)))
    invented = spend(t0, b.coin_key(0, 0), [ch(1, 98_000), ret(b"never written")])
    # A pays its newest coin to itself without data, then writes: a new chain
    to_self = spend(t1, key(1), [ch(2, 97_500)])
    restart = spend(to_self, key(2), [ch(3, 97_000), ret(b"new chain")])
    copied = spend(Tx([[bytes(36), SEQUENCE]], [(50_000, b.script(0, 0))]), b.coin_key(0, 0),
                   [(49_000, b.script(1, 0)), ret(b"\xff\x01\x06" + h0)], vout=0)
    # B has a card and puts an address of A where the change belongs. A uses that coin directly (the writer's rule of
    # 4.2 forbids it), or pays it to itself first, or takes it as a second input
    b_fund = Tx([[bytes(36), SEQUENCE]], [(50_000, b.script(0, 0))])
    b_origin = outpoint(b_fund.txid, 0)
    card_b = card(b, 0, det("next card of B", 32), "Bo")
    b_card = spend(b_fund, b.coin_key(0, 0), [(49_000, a.script(0, 5)), ret(b"\xff\x01\x06" + card_hash(card_b, b_origin))], vout=0)
    a_direct = spend(b_card, a.coin_key(0, 5), [ch(20, 48_000), ret(b"by A")])
    a_self = spend(b_card, a.coin_key(0, 5), [ch(20, 48_700)])
    a_clean = spend(a_self, key(20), [ch(19, 48_000), ret(b"by A")], vout=0)
    a_second = Tx([[outpoint(funding.txid, 0), SEQUENCE], [outpoint(b_card.txid, 0), SEQUENCE]], [ch(20, 140_000), ret(b"by A")])
    a_second.sign(0, a.coin_key(0, 1), 100_000).sign(1, a.coin_key(0, 5), 49_000)
    # The same with A's mailbox in the change position; and an ordinary note of B to A's mailbox, whose coin A then uses
    b_box = spend(b_fund, b.coin_key(0, 0), [(49_000, a.script(0, 0)), ret(b"\xff\x01\x06" + card_hash(card_b, b_origin))], vout=0)
    b_note = spend(b_fund, b.coin_key(0, 0), [(600, a.script(0, 0)), (48_000, b.script(1, 0)), ret(b"Hello Ana"),
                                               ret(b"\xff\x01\x06" + card_hash(card_b, b_origin))], vout=0)
    a_box = spend(b_note, a.coin_key(0, 0), [ch(20, 300), ret(b"by A")], vout=0)
    # B continues from the 294 sats it received, not from its own change
    b_received = spend(t1, b.coin_key(0, 0), [(290, b.script(1, 0)), ret(b"by B")], vout=0)
    # A valid SIGHASH_NONE signature (outputs open to change), and a SIGHASH_ALL one with another last byte
    none, relabelled = (spend(t0, key(0), [ch(1, 98_000), ret(b"outputs not signed")]) for _ in range(2))
    pre = none.preimage(0, t0.outputs[0][1], t0.outputs[0][0])
    pre = pre[:36] + bytes(32) + pre[68:-40] + bytes(32) + none.locktime.to_bytes(4, "little") + struct.pack("<I", 2)
    none.inputs[0][2][0] = ecdsa_sign(key(0), sha256(sha256(pre))) + b"\x02"
    relabelled.inputs[0][2][0] = relabelled.inputs[0][2][0][:-1] + b"\x02"
    # Card 1 replaces card 0 on the chain, kind 03
    t2c = spend(t1, key(1), [ch(2, 95_000), *map(ret, split_record(b"\xff\x01\x03" + card1, 80))])
    t3c = spend(t2c, key(2), [ch(3, 94_000), ret(b"after card 1")])
    # Steps a server might make up: outputs changed after signing; another key, but signed for the right coin
    changed = spend(t0, key(0), [ch(1, 98_000), ret(b"signed")])
    changed.outputs[1] = ret(b"changed")
    other_key = Tx([[outpoint(t0.txid, 0), SEQUENCE]], [ch(1, 98_000), ret(b"other key")])
    other_key.inputs[0][2] = [ecdsa_sign(b.coin_key(0, 0), other_key.digest(0, a.script(1, 0), t0.outputs[0][0])) + b"\x01",
                              ec_public(b.coin_key(0, 0))]
    fake_break = Tx([[outpoint(t0.txid, 0), SEQUENCE]], [ch(1, 98_000)])
    fake_t0 = Tx([[origin, SEQUENCE]], t0.outputs)
    second_input = Tx([[outpoint(t4.txid, 0), SEQUENCE], [outpoint(t0.txid, 0), SEQUENCE]], [ch(1, 98_000), ret(b"x")])
    second_signed = Tx([[outpoint(t4.txid, 0), SEQUENCE], [outpoint(t0.txid, 0), SEQUENCE]],
                       [ch(1, 98_000), ret(b"x")]).sign(1, key(0), t0.outputs[0][0])
    after_end = Tx([[outpoint(t4.txid, 0), SEQUENCE]], [ch(6, 1000), ret(b"after the end")])
    chain = [funding, t0, t1, t2, t3, t4]
    v["chain"] = {
        "card": "card.card", "origin": origin.hex(),
        "transactions": {n: t.raw().hex() for n, t in (
            ("funding", funding), ("t0 card hash", t0), ("t1 public note", t1), ("t2 payment", t2), ("t3 private note", t3),
            ("t4 end", t4), ("t4 end, then another data output", end2), ("t2 of an unknown kind", unknown),
            ("another wallet pays B, no data", plain), ("B after that", after_plain),
            ("another wallet pays B, memo between the outputs", other), ("B after this memo", after_other),
            ("another wallet pays B, memo last", swap), ("B after the memo in last place", after_swap),
            ("another wallet pays B, memo of bytes last", binary), ("B after the memo of bytes", after_binary),
            ("invented step after t0", invented), ("t1 change paid to A itself, no data", to_self),
            ("A writes after that", restart), ("card hash copied", copied), ("B gives its change to A", b_card),
            ("A writes with that coin at once", a_direct), ("A pays that coin to itself", a_self),
            ("A writes after paying itself", a_clean), ("A writes with that coin as second input", a_second),
            ("B gives its change to A's mailbox", b_box), ("B writes to A", b_note), ("A writes with the coin of B's note, which 4.6 forbids", a_box),
            ("B continues from a received output", b_received),
            ("t2 card 1, kind 03", t2c), ("t3 after card 1", t3c), ("outputs changed after signing", changed),
            ("signed by another key", other_key), ("made-up spend without data", fake_break), ("t0 without a signature", fake_t0),
            ("change spent as second input", second_input), ("the same, signed", second_signed), ("spends an output of the end", after_end),
            ("signed with SIGHASH_NONE", none), ("last signature byte changed", relabelled))},
        "walks": [{"what": n, "verdict": walk(View(txs, conf), card0, origin, start.txid, end.txid, lim)}
                  for n, txs, conf, start, end, lim in (
                      ("t3, all confirmed", chain, chain, t0, t3, 200), ("t0 itself", chain, chain, t0, t0, 200),
                      ("t3 not confirmed", chain, chain[:4], t0, t3, 200), ("limit of 2 steps", chain, chain, t0, t3, 2),
                      ("past the end record", chain, chain, t0, funding, 200),
                      ("t4, the end record", chain, chain, t0, t4, 200),
                      ("past an end record with another data output behind it", [*chain[:-1], end2], [*chain[:-1], end2], t0, funding, 200),
                      ("behind a step of an unknown kind", [funding, t0, t1, unknown], [funding, t0, t1, unknown], t0, unknown, 200),
                      *((n, [funding, t0, t1, *txs], [funding, t0, t1, *txs], t0, txs[-1], 200) for n, *txs in (
                          ("payee of another wallet, no data", plain, after_plain),
                          ("payee of another wallet, memo between the outputs", other, after_other),
                          ("payee of another wallet, memo of bytes last", binary, after_binary),
                          ("the memo of another wallet, in last place (known limit, 1.3)", swap),
                          ("the payee behind that memo (known limit, 1.3)", swap, after_swap))),
                      ("step invented by a server", [funding, t0, invented], [funding, t0, invented], t0, invented, 200),
                      ("signed with SIGHASH_NONE", [funding, t0, none], [funding, t0, none], t0, none, 200),
                      ("last signature byte changed", [funding, t0, relabelled], [funding, t0, relabelled], t0, relabelled, 200),
                      ("new chain after a payment to oneself", [funding, t0, t1, to_self, restart], [funding, t0, t1, to_self, restart], t0, restart, 200),
                      ("signed spend as second input, not confirmed", [funding, t0, second_signed], [funding, t0], t0, t1, 200),
                      ("another wallet's spend, not confirmed", [funding, t0, t1, other], [funding, t0, t1], t0, t3, 200),
                      ("another wallet's spend, not confirmed, beside the confirmed step", [funding, t0, t1, other, t2, t3],
                       [funding, t0, t1, t2, t3], t0, t3, 200),
                      ("unsigned spends said to be confirmed, beside the real step", [funding, t0, second_input, fake_break, t1],
                       [funding, t0, second_input, fake_break, t1], t0, t1, 200),
                      ("two signed spends of one change, both said to be confirmed, the step first", [funding, t0, t1, t2, other],
                       [funding, t0, t1, t2, other], t0, t2, 200),
                      ("two signed spends of one change, both said to be confirmed, the break first", [funding, t0, t1, other, t2],
                       [funding, t0, t1, other, t2], t0, t2, 200),
                      ("hash record copied into another chain", [funding, copied], [funding, copied], copied, copied, 200))],
        "more_walks": [{"what": n, "verdict": walk(View(txs, txs), cd, o, start.txid, end.txid)}
                       for n, txs, cd, o, start, end in (
                           ("card 1 lies on the chain of card 0", [funding, t0, t1, t2c], card0, origin, t0, t2c),
                           ("from card 1, kind 03", [t1, t2c, t3c], card1, outpoint(t1.txid, 1), t2c, t3c),
                           ("card 1 with another origin", [t1, t2c, t3c], card1, origin, t2c, t3c),
                           ("another name in the card", chain, card0[:-1] + b"b", origin, t0, t3),
                           ("the carrier is missing", [funding], card0, origin, t0, t3),
                           ("the coin of the carrier is missing", chain[1:], card0, origin, t0, t3),
                           ("the spender is missing", [funding, t0], card0, origin, t0, t3),
                           ("outputs changed after signing", [funding, t0, changed], card0, origin, t0, changed),
                           ("signed by another key", [funding, t0, other_key], card0, origin, t0, other_key),
                           ("made-up spend without data", [funding, t0, fake_break], card0, origin, t0, fake_break),
                           ("t0 without a signature", [funding, fake_t0], card0, origin, fake_t0, fake_t0),
                           ("change spent as second input, not signed", [funding, t0, second_input], card0, origin, t0, second_input),
                           ("change spent as second input, signed", [funding, t0, second_signed], card0, origin, t0, second_signed),
                           ("carrier is no step", [t1, other], card0, outpoint(t1.txid, 1), other, other),
                           ("from B's card: A's note on B's change, if A breaks the writer's rule", [b_fund, b_card, a_direct],
                            card_b, b_origin, b_card, a_direct),
                           ("from B's card: A paid that coin to itself first", [b_fund, b_card, a_self, a_clean],
                            card_b, b_origin, b_card, a_clean),
                           ("from B's card: A took that coin as second input", [funding, b_fund, b_card, a_second],
                            card_b, b_origin, b_card, a_second),
                           ("from B's card: A's note on the coin of B's note, which 4.6 forbids", [b_fund, b_note, a_box],
                            card_b, b_origin, b_note, a_box))],
        "backward": [{"what": n, "result": res, "card_txid": x.hex() if x else None} for n, (res, x) in (
            ("from t3", card_before(View(chain, chain), t3.txid)),
            ("from t3, 2 steps", card_before(View(chain, chain), t3.txid, 2)),
            ("A's note on B's change, if A breaks the writer's rule", card_before(View([b_fund, b_card, a_direct], []), a_direct.txid)),
            ("A paid that coin to itself first", card_before(View([b_fund, b_card, a_self, a_clean], []), a_clean.txid)),
            ("A's note on the coin of B's note, which 4.6 forbids", card_before(View([b_fund, b_note, a_box], []), a_box.txid)),
            ("spends an output of the end", card_before(View([*chain, after_end], []), after_end.txid)),
            ("previous transaction missing", card_before(View([t1], []), t1.txid)),
            ("B's note on a received output", card_before(View([funding, t0, t1, b_received], []), b_received.txid)))]}
    v["oversized_step"] = [{"what": f"t1, then one data output of {n:,} bytes A0", "txid": t.txid.hex(), "verdict": classify(t, REGTEST),
                            "walk_to_the_next_transaction": walk(View(txs, txs), card0, origin, t0.txid, txs[-1].txid),
                            "raw_start": start.hex(), "fill": "a0", "fill_count": n, "raw_end": end.hex(),
                            "raw_sha256": sha256(t.raw()).hex(), "next_transaction": txs[-1].raw().hex()}
                           for n, t in ((MAX_PAYLOAD + 1, long_step), (MAX_PAYLOAD, long_note))
                           for start, _, end in [t.raw().partition(b"\xa0" * n)]
                           for txs in [[funding, t0, t1, t, spend(t, key(2), [ch(3, 96_000), ret(b"after it")])]]]
    for row in v["oversized_step"]:  # what is stored is enough to build it
        whole = b"".join((bytes.fromhex(row["raw_start"]), bytes.fromhex(row["fill"]) * row["fill_count"], bytes.fromhex(row["raw_end"])))
        assert sha256(whole).hex() == row["raw_sha256"]
        no_witness = whole[:4] + whole[6:-len(row["raw_end"]) // 2] + whole[-4:]
        assert sha256(sha256(no_witness)).hex() == row["txid"]
    # Replacing a card (7.6). t1 is followed by one of these.
    def on_chain(prev, i, rec):
        return spend(prev, key(i), [ch(i + 1, prev.outputs[shape(prev)["change"]][0] - 4000),
                                              *map(ret, split_record(rec, 80))])

    def full(prev, i, cd):
        tx = on_chain(prev, i, b"\xff\x01\x03" + cd)
        return tx, (cd, tx.inputs[0][0], tx.txid)

    def hashed(prev, i, cd):
        tx = on_chain(prev, i, b"\xff\x01\x06" + card_hash(cd, outpoint(prev.txid, shape(prev)["change"])))
        return tx, (cd, tx.inputs[0][0], tx.txid)
    eve, thief1 = card(a, 1, com[2], "Eve"), card(thief, 1, com[2], "Ana")
    real, real_card = full(t1, 1, card1)
    late, late_card = full(real, 2, eve)
    late_hash, late_link = hashed(real, 2, eve)
    junk, _ = full(t1, 1, thief1)
    after_junk, after_junk_card = full(junk, 2, card1)
    real_hash, real_link = hashed(t1, 1, card1)
    after_hash, after_hash_card = full(real_hash, 2, eve)
    again0, _ = hashed(t1, 1, card0)
    after_again, after_again_card = full(again0, 2, card1)
    eve_first, eve_first_card = full(t1, 1, eve)
    promised1, promised1_card = full(t1, 1, with_promise(card1))
    promise0, _ = hashed(t1, 1, with_promise(card0))
    after_promise, after_promise_card = full(promise0, 2, card1)
    after_promise2, after_promise2_card = full(promise0, 2, with_promise(card1))
    # The card is held against the last one taken over: the same card with the promise, under another name, or the next card
    bea0, bea1 = with_promise(card(a, 0, com[1], "Bea")), with_promise(card1)
    bea_whole, _ = full(t1, 1, bea0)
    bea_again, _ = hashed(bea_whole, 2, bea0)
    after_bea, after_bea_card = hashed(bea_again, 3, bea1)
    unknown, _ = hashed(t1, 1, eve)
    promise_late, _ = hashed(unknown, 2, with_promise(card0))
    after_late, after_late_card = hashed(promise_late, 3, bea1)
    unknown_late, _ = hashed(promise0, 2, eve)
    after_unknown, after_unknown_card = full(unknown_late, 3, bea1)
    second, second_card = full(real, 2, card(a, 2, com[3], "Ana"))
    c_fund = Tx([[bytes(36), SEQUENCE]], [(50_000, thief.script(0, 1))])
    elsewhere = spend(c_fund, thief.coin_key(0, 1), [(49_000, thief.script(1, 0)),
                                                                  *map(ret, split_record(b"\xff\x01\x03" + card1, 80))],
                      vout=0)
    base, contact = [funding, t0, t1], {"card": (card0, origin, t0.txid), "name": "Ana from work"}
    rows = [("card 1 on the chain", [real], True, real_card), ("card 1 on the chain, not confirmed", [real], False, real_card),
            ("card 1 as a file, its hash on the chain", [real_hash], True, real_link),
            ("a later card 1 with another name", [real, late], True, late_card),
            ("the same, handed over as a link", [real, late_hash], True, late_link),
            ("card 1 behind a card that does not open the commitment", [junk, after_junk], True, after_junk_card),
            ("card 1 behind a second hash of card 0", [again0, after_again], True, after_again_card),
            ("card 1 with another name behind a card hash the reader cannot open", [real_hash, after_hash], True, after_hash_card),
            ("the first card 1 has another name", [eve_first], True, eve_first_card),
            ("card 1 now with the promise", [promised1], True, promised1_card),
            ("card 1 without the promise, behind the promise for card 0", [promise0, after_promise], True, after_promise_card),
            ("card 1 with the promise, behind the promise for card 0", [promise0, after_promise2], True, after_promise2_card),
            ("card 1 on another notebook's chain", [c_fund, elsewhere], True, (card1, elsewhere.inputs[0][0], elsewhere.txid)),
            ("card 1 behind card 0 with the promise and another name, and the hash of that card", [bea_whole, bea_again, after_bea],
             True, after_bea_card),
            ("card 1 behind a hash the reader cannot open and then the promise for card 0", [unknown, promise_late, after_late],
             True, after_late_card),
            ("card 1 behind the promise for card 0 and then a hash the reader cannot open", [promise0, unknown_late, after_unknown],
             True, after_unknown_card),
            ("card 2 behind card 1, which the reader takes over first", [real, second], True, second_card)]
    v["card_replacement"] = {"contact": {"card": "card.card", "origin": origin.hex(), "carrier": t0.txid.hex(),
                                         "name": contact["name"]},
                             "chain_before": [t.raw().hex() for t in base], "rows": []}
    for n, more, conf, new in rows:
        result, after = replace_card(View(base + more, base + (more if conf else [])), contact, new, REGTEST)
        v["card_replacement"]["rows"].append({
            "what": n, "transactions": [t.raw().hex() for t in more], "confirmed": conf, "card": new[0].hex(),
            "origin": new[1].hex(), "carrier": new[2].hex(), "result": result, "contact_has_the_new_card": after["card"] == new,
            "contact_name": after["name"]})

    # The promise (7.8): what a contact with card 0 holds after the walk
    v["promise"] = []
    swapped = card0[:PROOF_KEY] + thief.proof_key(0) + card0[NEXT:]
    for n, start, make in (
            ("card hash of card 0 with the promise", card0, [(hashed, with_promise(card0))]),
            ("card 0 with the promise", card0, [(full, with_promise(card0))]),
            ("card 0 with the promise and another person's proof key", card0, [(full, with_promise(swapped))]),
            ("the promise and then card 0 without it", card0, [(hashed, with_promise(card0)), (full, card0)]),
            ("the contact holds the promise; the hash of card 0 without it", with_promise(card0), [(hashed, card0)]),
            ("the contact holds the promise; card 1 without it", with_promise(card0), [(full, card1)]),
            ("the contact holds the promise; card 1 with it", with_promise(card0), [(full, with_promise(card1))]),
            ("card 1 of the owner, first recorded by somebody else without the promise, then again with it", card0,
             [(full, card1), (hashed, with_promise(card1))]),
            ("the contact holds the promise; card 1 recorded by somebody else without it, then by the owner with it", with_promise(card0),
             [(full, card1), (full, with_promise(card1))]),
            ("the hash of a card the reader does not know", card0, [(hashed, with_promise(card1))])):
        first = t0 if start == card0 else spend(funding, a.coin_key(0, 1), [
            ch(0, 99_000), ret(b"\xff\x01\x06" + card_hash(start, origin))])
        txs, i = [funding, first], 0
        for fn, cd in make:
            txs.append(fn(txs[-1], i, cd)[0])
            i += 1
        result, after = contact_at(View(txs, txs), {"card": (start, origin, first.txid), "name": "Ana"}, txs[-1].txid, REGTEST)
        v["promise"].append({"what": n, "transactions": [t.raw().hex() for t in txs], "card_before": start.hex(), "walk": result,
                             "card_after": after["card"][0].hex(), "promise": promises(after["card"][0])})

    # Who wrote a private note (8.5, 8.7, 9.6). C reads; its card is number 0 and without the promise
    on0, h_on = with_promise(card0), card_hash(with_promise(card0), origin)
    t0_on = spend(funding, a.coin_key(0, 1), [ch(0, 99_000), ret(b"\xff\x01\x06" + h_on)])
    h_b = card_hash(card_b, b_origin)

    def note_tx(prev, vout, nb, coin_key, change, to, said, **kw):
        """(transaction, record) of a private note on that coin."""
        o, blk = outpoint(prev.txid, vout), kw.pop("block", b"")
        rec, m = seal_note(nb, o, to, said, det("sender proof", 32), blk, password, **kw)
        outs = [(294, x.script) for x in to] + [change, *map(ret, split_record(rec, MAX_OUTPUT_BYTES))]
        return Tx([[o, SEQUENCE]], outs).sign(0, coin_key, prev.outputs[vout][0]), rec, m
    v["sender_proof"] = {"reader": "keys[2], card 0",
                         "contact": {"card_without": card0.hex(), "card_with": on0.hex(), "origin": origin.hex()},
                         "rows": []}

    def proof_row(name, base, start, note, to, more=(), cards=None, by_hand=None, later=()):
        """base: the transactions so far. start: the contact's card. note: (transaction, record, values). later: behind it."""
        tx, rec, m = note
        txs = [*base, *more, tx, *later]
        contact = {"card": (start, origin, base[1].txid), "name": "Ana"}
        result, after = contact_at(View(txs, txs), contact, tx.txid, REGTEST)
        known = {h: a.proof_key(0) for h in {card_hash(start, origin), card_hash(after["card"][0], after["card"][1])}}
        known.update(cards or {})
        found, scripts = {}, [x.script for x in to]
        opened = open_note(REGTEST, tx.inputs[0][0], scripts, rec, password, mine=(sc, [c.card_seed(0)]), found=found)
        tag = sender_of(c, 0, known, opened, found, replaced_before(View(txs, txs), by_hand or {}, tx.txid))
        promised = promises(after["card"][0])
        v["sender_proof"]["rows"].append({
            "what": name, "first_input": tx.inputs[0][0].hex(), "recipient_scripts": [s.hex() for s in scripts], "record": rec.hex(),
            "opened": opened, "known_cards": {h.hex(): k.hex() for h, k in sorted(known.items())}, "values": m,
            "replaced_by_hand": {h.hex(): x.hex() for h, x in (by_hand or {}).items()},
            "blocks": [t.txid.hex() for t in txs], "chain": result, "promise_in_force": promised, "tag": tag,
            "shown": shown(result, tag, promised, bytes.fromhex(opened["sender_card"]) in known)})

    def step1(first):
        return spend(first, key(0), [pay, ch(1, 98_000), ret(b"Hello Bo")])
    off, on = [funding, t0, step1(t0)], [funding, t0_on, step1(t0_on)]
    # Another wallet gives the chain to B, who then writes to C (1.3)
    gift_off, gift_on = (spend(x[2], key(1), [ch(9, 7_000), (90_000, sb), ret(b"swap 1234")]) for x in (off, on))
    break_off, break_on = (spend(x[2], key(1), [(90_000, sb), ch(9, 7_000)]) for x in (off, on))
    b_key, b_change, a_change = b.coin_key(0, 0), (80_000, b.script(1, 0)), ch(2, 90_000)

    def by_a(prev, said, **kw):
        return note_tx(prev, shape(prev)["change"], a, key(1), a_change, kw.pop("to", [to_c]), said, **kw)

    def by_b(prev, said, **kw):
        return note_tx(prev, 1, b, b_key, b_change, [to_c], said, **kw)
    text_a, text_b = "From Ana", "I am Ana"
    fund_9 = Tx([[bytes(32) + struct.pack("<I", 9), SEQUENCE]], [(100_000, a.script(0, 9)), (100_000, sb)])
    genuine = by_a(on[2], (h_on, [], text_a), proof=0)
    proof_row("without the promise, on the chain", off, card0, by_a(off[2], inner(h0, [], text_a)), [to_c])
    proof_row("with the promise, on the chain", on, on0, genuine, [to_c])
    proof_row("the same with a password", on, on0, by_a(on[2], (h_on, [], text_a), proof=0, block=block), [to_c])
    proof_row("two recipients, C is the second", on, on0, by_a(on[2], (h_on, [], text_a), proof=0, to=[to_b, to_c]), [to_b, to_c])
    proof_row("with the promise, the tag left out", on, on0, by_a(on[2], inner(h_on, [], text_a)), [to_c])
    broken = note_tx(fund_9, 0, a, a.coin_key(0, 9), a_change, [to_c], (h_on, [], text_a), proof=0)
    proof_row("with the promise, after the chain broke", on, on0, broken, [to_c], more=[break_on, fund_9])
    proof_row("without the promise, after the chain broke", off, card0, note_tx(
        fund_9, 0, a, a.coin_key(0, 9), a_change, [to_c], inner(h0, [], text_a)), [to_c], more=[break_off, fund_9])
    # B has the chain. Without the promise its note passes for one of Ana: the price of leaving it off (1.3)
    proof_row("B has the chain, no promise (known limit, 1.3)", off, card0,
              by_b(gift_off, inner(h0, [], text_b)), [to_c], more=[gift_off])
    proof_row("B has the chain, no promise, but a tag that is wrong", off, card0, by_b(gift_off, (h0, [], text_b), proof=0), [to_c],
              more=[gift_off])
    for name, said, kw in (
            ("no tag", inner(h_on, [], text_b), {}), ("no tag and no sender card", inner(bytes(32), [], text_b), {}),
            ("the hash of Ana's card without the promise", inner(h0, [], text_b), {}),
            ("a tag made with B's own secret", (h_on, [], text_b), {"proof": 0}),
            ("the tag of a real note", (h_on, [], text_a), {"proof": 0, "tags": [bytes.fromhex(genuine[2]["tags"][0])]}),
            ("a sender card nobody knows", (det("no card", 32), [], text_b), {"proof": 0})):
        proof_row("B has the chain, promise: " + name, on, on0, by_b(gift_on, said, **kw), [to_c], more=[gift_on])
    proof_row("B has the chain and names its own card, with its own tag", on, on0, by_b(gift_on, (h_b, [], "I am Bo"), proof=0), [to_c],
              more=[gift_on], cards={h_b: b.proof_key(0)})
    proof_row("not on the chain, says it is from Ana", on, on0, note_tx(
        fund_9, 1, b, b_key, b_change, [to_c], inner(h_on, [], text_b)), [to_c], more=[fund_9])
    proof_row("not on the chain, names no card", on, on0, note_tx(
        fund_9, 1, b, b_key, b_change, [to_c], inner(bytes(32), [], text_b)), [to_c], more=[fund_9])
    # The user took another card of Ana by hand. Its transaction is fund_9's here: only its place counts
    for where, more, later in (("after", [break_on, fund_9], []), ("before", [], [fund_9])):
        proof_row(f"the card in the note was replaced by hand, the note lies {where} that", on, on0,
                  broken if where == "after" else genuine, [to_c], more=more, later=later,
                  by_hand={h_on: (more or later)[0].txid})
    # A contact with the older card: the promise lies between, or could not be read
    promise_tx = spend(off[2], key(1), [ch(2, 97_000), ret(b"\xff\x01\x06" + card_hash(on0, outpoint(off[2].txid, 1)))])
    h_later = card_hash(on0, outpoint(off[2].txid, 1))
    late_note = note_tx(promise_tx, 0, a, key(2), ch(3, 90_000), [to_c], (h_later, [], text_a), proof=0)
    late_bare = note_tx(promise_tx, 0, a, key(2), ch(3, 90_000), [to_c], inner(h0, [], text_b))
    proof_row("the contact had the card without the promise, which was added before the note", off, card0,
              late_note, [to_c], more=[promise_tx])
    proof_row("the same, the tag left out and the older card named", off, card0, late_bare, [to_c], more=[promise_tx])
    proof_row("a note before the promise was added", off, card0, by_a(off[2], inner(h0, [], text_a)), [to_c])
    h1_on = card_hash(with_promise(card1), outpoint(off[2].txid, 1))
    hidden = spend(off[2], key(1), [ch(2, 97_000), ret(b"\xff\x01\x06" + h1_on)])
    proof_row("the new card was not published, the contact has only its hash", off, card0, note_tx(
        hidden, 0, a, key(2), ch(3, 90_000), [to_c], (h1_on, [], text_a), proof=1), [to_c], more=[hidden])
    # Somebody with the spending key, and with K from being a recipient, puts another text under the same K and tags
    real_rec, m = by_a(on[2], (h_on, [], text_a), proof=0, to=[to_b, to_c])[1:]
    o_same = outpoint(on[2].txid, 1)
    cut = 4 + 2 * ENTRY + 32
    other_text = inner(h_on, [(TAGS, b"".join(map(bytes.fromhex, m["tags"])))], "Another text")
    forged = real_rec[:cut] + bytes(24) + xchacha_seal(
        bytes.fromhex(m["body_key"]), bytes(24), bytes.fromhex(m["ctx"]) + real_rec[:cut], other_text)
    forged_tx = Tx([[o_same, SEQUENCE]], [
        (294, sb), (294, sc), a_change, *map(ret, split_record(forged, 80))]).sign(0, key(1), on[2].outputs[1][0])
    proof_row("another text under the same key and tags", on, on0, (forged_tx, forged, m), [to_b, to_c])
    turned = [bytes.fromhex(x) for x in m["tags"][::-1]]
    proof_row("the tags of the two recipients exchanged", on, on0, by_a(on[2], (h_on, [], text_a), proof=0, to=[to_b, to_c], tags=turned),
              [to_b, to_c])
    # C can make the same tag itself, so it shows nothing to anybody else (1.2)
    v["sender_proof"]["tag_made_by_the_recipient"] = proof_tag(
        c.proof_secret(0), a.proof_key(0), h_on, to_c.pk + to_c.proof_key, *(bytes.fromhex(genuine[2][x]) for x in ("ctx", "commitment")),
        inner(b"", [], text_a)).hex()
    assert v["sender_proof"]["tag_made_by_the_recipient"] == genuine[2]["tags"][0]
    try:
        zero_result = proof_tag(a.proof_secret(0), bytes(32), h_on, to_c.pk + bytes(32), bytes(32), bytes(32), b"").hex()
    except Refused:
        zero_result = "refused"
    v["sender_proof"]["proof_key_of_small_order"] = zero_result

    # What the owner's app decides from the chain (3.3, 4.2, 7.6)
    fund2 = Tx([[bytes(32) + struct.pack("<I", 1), SEQUENCE]], [(60_000, a.script(0, 3))])
    card2 = card(a, 2, com[3], "Ana")
    again = spend(fund2, a.coin_key(0, 3), [
        ch(5, 59_000), ret(b"\xff\x01\x06" + card_hash(card2, outpoint(fund2.txid, 0)))], vout=0)
    mine = {a.script(k, i) for k in (0, 1) for i in range(21)}
    view = View([funding, t0, t1, real, fund2, again, copied, b_fund, b_card, b_box, b_note, t4, t3, t2], [])
    names = {funding.txid: "funding", t0.txid: "t0", real.txid: "card 1", again.txid: "card 2 in a second chain"}
    v["own_card_records"] = {"transactions": [t.raw().hex() for t in (funding, t0, t1, real, fund2, again, copied)],
                             "counted": [names.get(t.txid, "not own") for t in own_card_records(view, mine, REGTEST)],
                             "not_written_by_this_app": [names.get(t.txid, "not own") for t in not_written_here(
                                 view, mine, REGTEST, {h0, card_hash(card2, outpoint(fund2.txid, 0))})]}
    v["coin_as_input_0"] = [{"what": n, "spends": o.hex(), "result": as_input_0(view, mine, o)} for n, o in (
        ("a top-up", outpoint(funding.txid, 0)), ("the change of the previous own note", outpoint(t0.txid, 0)),
        ("the change position of B's transaction, paid to me", outpoint(b_card.txid, 0)),
        ("the same, paid to my mailbox", outpoint(b_box.txid, 0)),
        ("my mailbox as recipient of B's note (that coin stays, 4.6)", outpoint(b_note.txid, 0)),
        ("an output of the end record", outpoint(t4.txid, 0)), ("previous transaction unknown", bytes(36)))]
    v["coin_as_input_0"].append({"what": "that coin after I paid it to myself", "spends": outpoint(a_self.txid, 0).hex(),
                                 "result": as_input_0(View([b_fund, b_card, a_self], []), mine, outpoint(a_self.txid, 0))})
    # The walk back over own steps. Another wallet with the phrase wrote with B's coin; B copied my card hash
    b_copy = spend(b_fund, b.coin_key(0, 0), [(49_000, a.script(0, 5)), ret(b"\xff\x01\x06" + h0)], vout=0)
    own_txs, h_real = [funding, t0, t1, real], card_hash(card1, real.inputs[0][0])
    a_direct2 = spend(a_direct, key(20), [ch(19, 47_000), ret(b"by A again")])
    for n, txs, tx, written, checked, steps in (
            ("the change of an own note on B's change", [b_fund, b_card, a_direct], a_direct, (), (), 200),
            ("one own note later", [b_fund, b_card, a_direct, a_direct2], a_direct2, (), (), 200),
            ("own steps back to a top-up", own_txs, real, (), (), 200), ("the same, at most 2 steps", own_txs, real, (), (), 2),
            ("at most 1 step, a card record this app wrote", own_txs, real, (h_real,), (), 1),
            ("at most 1 step, that transaction was checked before", own_txs, real, (), (real.txid,), 1),
            ("an earlier transaction is missing", [t0, t1, real], real, (), (), 200),
            ("B's transaction with a copy of my card hash, the change paid to me", [b_fund, b_copy], b_copy, (h0,), (), 200)):
        coin = outpoint(tx.txid, shape(tx)["change"])
        v["coin_as_input_0"].append({"what": n, "spends": coin.hex(), "transactions": [t.raw().hex() for t in txs],
                                     "at_most_steps": steps,
                                     "card_hashes_written": [h.hex() for h in written], "checked_before": [t.hex() for t in checked],
                                     "result": as_input_0(View(txs, []), mine, coin, written, checked, steps)})
    v["first_coin_of_a_chain"] = []
    boxes = {b"\x00\x14" + a.mailbox(g) for g in range(3)}
    for n, coins in (("B's coin is larger", [(49_000, outpoint(b_card.txid, 0)), (700, outpoint(t4.txid, 0))]),
                     ("only a coin of the mailbox (4.6)", [(600, outpoint(b_note.txid, 0))]),
                     ("the largest allowed one", [(600, outpoint(b_note.txid, 0)), (60_000, outpoint(fund2.txid, 0))]),
                     ("only coins from B's change position", [(49_000, outpoint(b_card.txid, 0))]), ("no coin", []),
                     ("a previous transaction is unknown", [(60_000, outpoint(fund2.txid, 0)), (500, bytes(36))])):
        what, coin = first_coin(view, mine, coins, boxes)
        v["first_coin_of_a_chain"].append({"what": n, "coins": [[x, o.hex()] for x, o in coins], "result": what,
                                           "coin": coin.hex() if coin else None})
    # Coins that are not in a block (4.2, 6.3). B pays me on both chains; the last one is my own payment to myself
    b_pays = spend(b_fund, b.coin_key(0, 0), [(30_000, a.script(0, 9)), (294, a.script(1, 19)), (19_000, b.script(1, 0))], vout=0)
    txs = [b_fund, b_card, b_pays, a_self, fund2, t0, t4]
    view1, by_b, by_b1 = View(txs, []), (30_000, outpoint(b_pays.txid, 0)), (294, outpoint(b_pays.txid, 1))
    by_me, small, no_parent = (48_700, outpoint(a_self.txid, 0)), (700, outpoint(t4.txid, 0)), (60_000, outpoint(fund2.txid, 0))
    for n, coins, waiting in (
            ("the larger coin waits on B", [by_b, small], [by_b]), ("only a coin that waits on B", [by_b], [by_b]),
            ("the larger coin waits, and I made it myself", [by_me, small], [by_me]), ("the larger coin of B is in a block", [by_b, small], []),
            ("it is not known who made a waiting coin", [no_parent, small], [no_parent])):
        ops = [o for _, o in waiting]
        what, coin = first_coin(view1, mine, coins, boxes, waiting=ops)
        v["first_coin_of_a_chain"].append({"what": n, "transactions": [t.raw().hex() for t in txs],
                                           "coins": [[x, o.hex()] for x, o in coins], "waiting": [o.hex() for o in ops], "result": what,
                                           "coin": coin.hex() if coin else None,
                                           "waits_on_somebody_else": bool(coin and waits_on_others(view1, mine, coin, ops))})
    in_box = Tx([[bytes(36), SEQUENCE]], [(600, a.script(0, 0))])
    txs2, to_me, held = [b_fund, b_card, in_box], (49_000, outpoint(b_card.txid, 0)), (600, outpoint(in_box.txid, 0))
    what, coin = first_coin_of_an_end(View(txs2, []), mine, [to_me, held], boxes, [to_me[1]])
    v["first_coin_of_an_end"] = [{
        "what": "B's coin waits and may not be input 0, the coin of the mailbox is in a block", "transactions": [t.raw().hex() for t in txs2],
        "coins": [[x, o.hex()] for x, o in (to_me, held)], "waiting": [to_me[1].hex()], "result": what, "coin": coin.hex()}]
    what, coin = first_coin_of_an_end(View(txs2, []), mine, [to_me, held], boxes)
    used, stay = before_end([to_me, held], next(c for c in (to_me, held) if c[1] == coin), False, 2)[1]
    v["first_coin_of_an_end"].append({
        "what": "the same, but B's coin is in a block: it goes along behind", "transactions": [t.raw().hex() for t in txs2],
        "coins": [[x, o.hex()] for x, o in (to_me, held)], "waiting": [], "result": what, "coin": coin.hex(),
        "spent_at_2_sats_per_vbyte": [o.hex() for _, o in used], "stays": sum(x for x, _ in stay)})
    v["end_with_waiting_coins"] = []
    newest = (t0.outputs[shape(t0)["change"]][0], outpoint(t0.txid, shape(t0)["change"]))
    for n, more in (("B paid the note chain", [by_b1]), ("B paid both chains", [by_b, by_b1]), ("my own payment to myself", [by_me]),
                    ("both", [by_b1, by_me])):
        unsure = {c: waits_on_others(view1, mine, c[1], [c[1]]) for c in more}
        what, end = before_end([newest, *more], newest, True, 2, [c for c in more if not unsure[c]], [c for c in more if unsure[c]])
        v["end_with_waiting_coins"].append({
            "what": n, "transactions": [t.raw().hex() for t in txs], "newest": [newest[0], newest[1].hex()], "sats_per_vbyte": 2,
            "waiting": [[x, o.hex()] for x, o in more], "result": what,
            "spent": end and [o.hex() for _, o in end[0]], "stays": end and sum(x for x, _ in end[1])})
    v["newest_coin"] = []
    for n, txs in (("nothing spent t1's change", []), ("a payment with the record", [t2]), ("a payment without it", [plain]),
                   ("the end record", [t2, t3, t4]), ("a memo in last place", [swap]), ("a memo between the outputs", [other]),
                   ("a payment with the record and one without it, both waiting", [t2, plain])):
        state, coin = newest_coin(View([funding, t0, t1, *txs], []), mine, t0)
        v["newest_coin"].append({"what": n, "state": state, "coin": coin.hex() if coin else None})
    for block, state in ((t2, "open"), (plain, "broken")):  # one in a block decides
        assert newest_coin(View([funding, t0, t1, t2, plain], [block]), mine, t0)[0] == state
    assert newest_coin(View([funding, t0, t1, t2, plain], [t2, plain]), mine, t0)[0] == "contradictory"
    assert chain_that_goes_on(View([funding, t0, t1, t2, plain], [funding, t0, t1]), mine, REGTEST) == "contradictory"

    # Two open chains of one notebook (9.7). The transactions stand in the order of the blocks
    fund3 = Tx([[bytes(32) + struct.pack("<I", 2), SEQUENCE]], [(70_000, a.script(0, 7))])
    bare = spend(fund3, a.coin_key(0, 7), [ch(12, 69_000), ret(b"no card here")], vout=0)
    again2 = spend(again, key(5), [ch(6, 58_000), ret(b"later note")])
    early = [funding, fund2, fund3]
    names = {outpoint(t.txid, shape(t)["change"]): n for t, n in ((t0, "t0"), (t1, "t1"), (again, "again"), (again2, "again2"),
             (bare, "bare"),
                                                                 (a_direct, "a_direct"))}
    v["two_open_chains"] = {"transactions": {n: t.raw().hex() for n, t in (
        ("funding", funding), ("fund2", fund2), ("fund3", fund3), ("t0", t0), ("t1", t1), ("again", again), ("again2", again2),
        ("bare", bare), ("plain", plain), ("b_fund", b_fund), ("b_card", b_card), ("a_direct", a_direct))}, "rows": []}
    by_tx = {t.txid: n for n, t in (("t0", t0), ("t1", t1), ("again", again), ("again2", again2), ("bare", bare), ("plain", plain),
                                    ("b_card", b_card), ("a_direct", a_direct))}
    for n, blocks, waiting in (
            ("the card of the second chain is later", [t0, t1, again], []), ("the card of the first chain is later", [again, t0, t1], []),
            ("a later note in the chain with the older card", [again, t0, again2], []),
            ("a later chain without a card", [t0, t1, bare], []), ("the card of the second chain waits", [t0, t1], [again]),
            ("the chain with the later card is broken", [again, t0, t1, plain], []),
            ("a later note on B's change is no own chain", [t0, t1, b_card, a_direct], []), ("only that one", [b_card, a_direct], [])):
        for order in (1, -1):  # the order in which the server names them does not matter
            view2 = View([*early, b_fund, *blocks, *waiting][::order], [*early, b_fund, *blocks])
            coin = chain_that_goes_on(view2, mine, REGTEST)
            if order == 1:
                v["two_open_chains"]["rows"].append({"what": n, "in_blocks": [by_tx[t.txid] for t in blocks],
                                                     "waiting": [by_tx[t.txid] for t in waiting],
                                                     "goes_on_at_the_change_of": names.get(coin)})
            assert names.get(coin) == v["two_open_chains"]["rows"][-1]["goes_on_at_the_change_of"], n

    # Payments without a text (4.6). Coins: the newest one of the chain and others, each with a made-up outpoint
    def coin(name, sats):
        return sats, outpoint(det(name, 32), 0)
    n1, big, mid, small = coin("newest", 50_000), coin("big", 20_000), coin("middle", 9_000), coin("small", 294)
    twins = [coin("twin 1", 9_000), coin("twin 2", 9_000)]
    box = coin("mailbox", 30_000)
    names = {c[1]: n for c, n in ((box, "30000, mailbox"), (n1, "newest"), (big, "20000"), (mid, "9000"), (small, "294"), (twins[0], "9000, twin 1"),
                                  (twins[1], "9000, twin 2"))}
    v["payments_without_text"] = {"coins": {n: o.hex() for o, n in names.items()}, "rows": []}
    for n, amount, rate, newest, others, has_card, *keep in (
            ("another coin is enough", 10_000, 2, n1, [mid, big], True),
            ("a coin of the mailbox stays", 10_000, 2, n1, [box, big], True),
            ("a coin of the mailbox stays, also behind the newest coin", 60_000, 2, n1, [box, big], True),
            ("two other coins are enough", 25_000, 2, n1, [small, mid, big], True),
            ("another coin leaves a change of 294", 20_000 - 294 - 282, 2, n1, [big], True),
            ("one sat more: no change, the rest is fee", 20_000 - 293 - 282, 2, n1, [big], True),
            ("another coin is enough to the sat, no change", 20_000 - 220, 2, n1, [big], True),
            ("one sat more: the newest coin", 20_000 - 219, 2, n1, [big], True),
            ("equal amounts go by outpoint", 5_000, 2, n1, twins, True),
            ("equal amounts, listed the other way round", 5_000, 2, n1, twins[::-1], True),
            ("a coin that costs more than it brings", 100, 5, n1, [small], True),
            ("the newest coin and another", 55_000, 2, n1, [mid, big], True),
            ("the newest coin leaves a change of 294", 50_000 - 294 - 310, 2, n1, [], True),
            ("one sat more: pay less, or close the notebook", 50_000 - 293 - 310, 2, n1, [], True),
            ("no card yet: the newest coin without a record", 40_000, 2, n1, [], False),
            ("no card yet, no change", 50_000 - 220, 2, n1, [], False),
            ("not enough money", 90_000, 2, n1, [mid, big], True),
            ("fee raised, one more coin", 19_500, 6, n1, [mid, big], True, big),
            ("fee raised, a larger coin has come in", 8_000, 6, n1, [mid, big], True, mid),
            ("fee raised, the newest coin is needed", 8_000, 12, n1, [mid], True, mid),
            ("fee raised, the newest coin was already in", 5_000, 6, n1, [big], True, n1)):
        plan = payment_plan(amount, rate, newest, others, has_card, keep, [box])
        if plan:
            assert n1[1] not in plan["inputs"] or not has_card or plan["inputs"][0] == n1[1] and plan["record"] and plan["change"]
            plan = {**plan, "inputs": [names[o] for o in plan["inputs"]]}
        v["payments_without_text"]["rows"].append({"what": n, "amount": amount, "sats_per_vbyte": rate, "newest": names[newest[1]],
                                                   "others": [names[c[1]] for c in others], "notebook_has_a_card": has_card, "replaces_a_payment_from": [names[c[1]] for c in keep],
                                                   "payment": plan})

    # Coins on mailboxes (4.6), as another wallet with the same phrase may leave them. Cards 1 and 2 are not made yet
    held = {(0, 0): 9_000, (0, 2): 8_000, (0, 3): 12_000, (0, 4): 40_000, (1, 6): 11_000}
    paid_in = Tx([[bytes(32) + struct.pack("<I", 3), SEQUENCE]], [(x, a.script(*at)) for at, x in held.items()])
    held = {at: (x, outpoint(paid_in.txid, n)) for n, (at, x) in enumerate(held.items())}
    names = {c[1]: f"{chain}/{i}" for (chain, i), c in held.items()}
    boxes = {a.script(*at) for at in held if is_mailbox(*at)}
    v["mailbox_coins"] = {"notebook": "keys[0]", "transaction": paid_in.raw().hex(), "coins": list(names.values()),
                          "last_card": 0, "balance": sum(c[0] for c in held.values()),
                          "payments": [], "emptied_before_card": {
                              str(g): [names[c[1]] for c in emptied(held, g, 2)] for g in (1, 2)},
                          "emptied_before_card_1_at_100_sats_per_vbyte": [names[c[1]] for c in emptied(held, 1, 100)], "first_coin_of_a_chain": []}
    for amount, cards in ((10_000, True), (20_000, True), (30_000, True), (30_000, False)):
        plan = payment_plan(amount, 2, None, list(held.values()), cards, mailbox=[c for at, c in held.items() if is_mailbox(*at, cards)])
        v["mailbox_coins"]["payments"].append({"amount": amount, "sats_per_vbyte": 2, "notebook_can_have_cards": cards,
                                               "payment": plan and {**plan, "inputs": [names[o] for o in plan["inputs"]]}})
    for only in (list(held), [(0, 0), (0, 4)], [(0, 2)], [(0, 4)]):  # the next card is 1
        what, op1 = first_coin(View([paid_in], []), mine, [held[at] for at in only], boxes, {a.script(0, 4)})
        v["mailbox_coins"]["first_coin_of_a_chain"].append({"coins": [names[held[at][1]] for at in only], "result": what,
                                                            "coin": names.get(op1)})

    # More coins than one transaction takes (4.6, 6.3), as numbers: [how many, sats of each]. All are in blocks
    def many(groups):
        coins = []
        for count, sats in groups:
            coins += [(sats, outpoint(struct.pack("<I", len(coins) + i) + bytes(28), 0)) for i in range(count)]
        return coins
    v["many_coins"] = {"most_inputs": MAX_INPUTS, "emptying": [], "end": [], "payments": []}
    for n, groups, rate in (
            ("1,000 coins", [[1000, 294]], 2), ("1,001 coins, the last one too small alone", [[1001, 294]], 2),
            ("1,001 coins, the last one large enough", [[1001, 600]], 2),
            ("the largest go first", [[1000, 294], [500, 5_000]], 2), ("nothing pays for itself", [[1500, 294]], 5),
            ("small coins do not hold back a real one", [[1, 10_000], [999, 294]], 10),
            ("coins that pay for themselves, but not for the transaction", [[1, 700], [1, 294]], 5),
            ("what is left would not pay for itself", [[1, 890]], 5)):
        made, stay = emptying(many(groups), rate)
        v["many_coins"]["emptying"].append({
            "what": n, "coins": groups, "sats_per_vbyte": rate, "stays": sum(c[0] for c in stay),
            "transactions": [{"inputs": len(t), "change": moved(t, rate)} for t in made]})
    for n, groups, newest, rate, *more in (
            ("1,000 coins with the newest one", [[999, 294]], 50_000, 2), ("1,001 coins with the newest one", [[1000, 294]], 50_000, 2),
            ("1,000 coins, no open chain", [[1000, 294]], None, 2), ("1,001 coins, no open chain", [[1001, 294]], None, 2),
            ("two joins", [[2500, 294]], 50_000, 2), ("some too small for a join", [[1200, 600], [1500, 294]], 50_000, 5),
            ("too small coins are no reason to join", [[1500, 294], [3, 9_000]], 50_000, 5),
            ("an input costs what the coin has", [[1, 340], [1, 341]], 50_000, 5),
            ("a join would leave nothing worth moving", [[1200, 1_225]], 50_000, 18),
            ("1,000 coins and small ones, no open chain", [[1000, 1_000], [5, 294]], None, 5),
            ("999 coins behind an input 0 that costs more than it has, and received ones that wait", [[999, 1_000]], None, 5,
             {"first": 200, "received_and_waiting": [[3, 9_000]]}),
            ("1,000 coins behind such an input 0: after the join, that is input 0", [[1000, 1_000]], None, 5,
             {"first": 200, "received_and_waiting": [[3, 9_000]]})):
        more = more[0] if more else {}
        new = newest and (newest, bytes(35) + b"\x01")
        small = "first" in more and (more["first"], bytes(35) + b"\x03")
        late = [(sats, op[:35] + b"\x04") for sats, op in many(more.get("received_and_waiting", []))]
        coins, joins, waiting = many(groups) + [c for c in (new, small) if c] + late, [], []

        def next_step(own_waiting):
            first = new or not joins and small or largest_first(coins)[0]
            return before_end(coins, first, bool(new), rate, own_waiting, late)
        while (step := next_step(waiting))[0] == "join":
            joins.append(step[1])
            waiting.append((moved(step[1], rate), bytes([len(joins)]) + bytes(34) + b"\x02"))
            gone = set(step[1])
            coins = [c for c in coins if c not in gone] + waiting[-1:]
        assert step[0] == ("wait" if joins else "end"), n
        again = next_step(())  # when the joins are in blocks
        assert again[0] == "end", n
        used, stay = again[1]
        v["many_coins"]["end"].append({
            "what": n, "newest": newest, "coins": groups, "sats_per_vbyte": rate, **more,
            "joins": [{"inputs": len(j), "change": moved(j, rate)} for j in joins],
            "end": {"inputs": len(used), "payout": sum(c[0] for c in used) - rate * vsize(0, [bytes([0xFF, 1, END])], len(used))},
            "stays": sum(c[0] for c in stay)})
    for n, amount, newest, groups in (
            ("1,000 other coins are enough", 157_800, 200_000, [[1100, 294]]),
            ("1,001 would be needed: the newest coin", 158_000, 200_000, [[1100, 294]]),
            ("the newest coin and 999 others are not enough", 400_000, 200_000, [[1100, 294]])):
        plan = payment_plan(amount, 2, (newest, bytes(35) + b"\x01"), many(groups), True)
        v["many_coins"]["payments"].append({"what": n, "amount": amount, "newest": newest, "others": groups, "sats_per_vbyte": 2,
                                            "payment": plan and {**plan, "inputs": len(plan["inputs"])}})

    # A card replaced by hand, and a note with a right tag for it (8.7, step 7)
    v["card_replaced_by_hand"] = [{"what": n, "note": note, "new_card": new, "tag": "right-tag" if still_counts(note, new) else "card-replaced"}
                                  for n, note, new in (
        ("the note is in a lower block, at a higher place", [100, 7], [101, 2]), ("the note is in a higher block, at a lower place", [101, 2], [100, 7]),
        ("one block, the note first", [100, 2], [100, 7]), ("one block, the card first", [100, 7], [100, 2]),
        ("the card waits", [100, 7], None), ("the note waits", None, [100, 7]), ("both wait", None, None))]
    # Five cards of one contact, 0, 2 and 4 taken by hand, and notes with a right tag that name each of them
    v["cards_before_one_taken_by_hand"] = []
    for n, places in (("each card later than the one before", [[200, 1], [202, 1], [210, 5], [212, 1], [220, 5]]),
                      ("card 2 waits, card 4 is in a block", [[200, 1], [202, 1], None, None, [220, 5]]),
                      ("card 4 is in a lower block than card 2", [[200, 1], [202, 1], [210, 5], [212, 1], [204, 5]])):
        held = [{"by_hand": i % 2 == 0, "at": at} for i, at in enumerate(places)]
        v["cards_before_one_taken_by_hand"].append({"what": n, "cards": held, "notes": [
            {"names": i, "at": at, "tag": "right-tag" if card_still_counts(held, i, at) else "card-replaced"}
            for i in range(5) for at in ([203, 1], [205, 1], [210, 2], [210, 9], [215, 1], [225, 1], None)]})

    # Own card-hash records after a restore: which card is it, and with the promise (7.8)
    o0, o1 = origin, outpoint(t0.txid, 0)
    plain0, plain1, plain2 = (card(a, g, com[g + 1], "") for g in range(3))
    foreign = card(thief, 0, com[1], "Ana")
    v["card_hash_after_restore"] = {"notebook": "keys[0]", "rows": []}
    for n, recs, typed, *published in (
            ("card 0 as kind 03 without the promise, then its hash with it", [(with_promise(card0), o1)], None, card0),
            ("no name", [(plain0, o0)], None), ("no name, the promise", [(with_promise(plain0), o0)], None),
            ("no name, first without the promise, then with it", [(plain0, o0), (with_promise(plain0), o1)], None),
            ("card 1, no name", [(plain0, o0), (plain1, o1)], None),
            ("a name nobody typed", [(card0, o0)], None), ("the name typed", [(card0, o0)], "Ana"),
            ("the name typed, the promise", [(with_promise(card0), o0)], "Ana"), ("another name typed", [(with_promise(card0), o0)], "Anna"),
            ("only the first fits", [(plain0, o0), (with_promise(card0), o1)], None),
            ("card 0 as kind 03 without the promise", [], None, card0),
            ("a card of another phrase as kind 03", [], None, foreign),
            ("a card of another phrase with the promise as kind 03, and a hash", [(plain0, o0)], None, with_promise(foreign))):
        counted = {g: (plain0, plain1, plain2)[g] for g in range(len(recs) + len(published), -1, -1)}
        found = [find_card(counted, card_hash(cd, o), o, ["", *published_names(counted, published)] + [typed] * (typed is not None))
                 for cd, o in recs]
        v["card_hash_after_restore"]["rows"].append({
            "what": n, "records": [{"card_hash": card_hash(cd, o).hex(), "origin": o.hex()} for cd, o in recs], "typed_name": typed,
            "cards_of_kind_03": [{"card": c.hex(), "own": c in of_the_phrase(counted, published)} for c in published],
            "found": [f and {"card": f[0], "name": f[1], "promise": f[2]} for f in found], "setting": proof_setting(found, of_the_phrase(counted, published))})
    assert proof_setting([]) == "on"  # no own card record at all: the default
    assert find_card({0: plain0}, card_hash(plain0, o0), o1, [""]) is None  # another transaction's origin does not fit

    # Card records in a layout that cannot be read (6.1, 6.4) count for nobody (7.6, 7.8, 9.3, 9.4); the last ones do.
    # Each stands on t1; behind it the owner records card 1
    v["card_records_that_count"] = {"notebook": "keys[0]", "chain_before": ["funding", "t0 card hash", "t1 public note"], "rows": []}
    before, coin1, other_box = [funding, t0, t1], outpoint(t1.txid, 1), (294, sb)
    for whose, cd in (("card 0 with the promise", with_promise(card0)), ("card 1", card1)):
        full_rec, hash_rec = b"\xff\x01\x03" + cd, b"\xff\x01\x06" + card_hash(cd, coin1)
        for n, to, text, rec, known in (
                ("cut after the first 1,302 bytes", [], [], full_rec[:3 + NAME], cd[:NAME]), ("behind a text", [], [b"Hello"], full_rec, cd),
                ("with a recipient", [other_box], [], full_rec, cd), ("its hash, with a recipient and no text", [other_box], [], hash_rec, cd),
                ("its hash, one byte too long", [], [], hash_rec + b"\0", cd),
                ("whole", [], [], full_rec, cd), ("its hash", [], [], hash_rec, cd),
                ("its hash behind a text, with a recipient", [other_box], [b"Hello"], hash_rec, cd)):
            tx = spend(t1, key(1), [*to, ch(2, 94_000), *map(ret, text + split_record(rec, 80))])
            own1, own1_card = full(tx, 2, card1)
            view1, held0 = View([*before, tx, own1], [*before, tx, own1]), {"card": (card0, origin, t0.txid), "name": "Ana"}
            carried = (known, coin1, tx.txid)
            walked, after = contact_at(view1, held0, tx.txid, REGTEST)
            v["card_records_that_count"]["rows"].append({
                "what": f"{whose}: {n}", "transaction": tx.raw().hex(), "card": known.hex(), "verdict": classify(tx, REGTEST),
                "contact": {"walk_from_card_0": walked, "card_after": {card0: "card 0", with_promise(card0): "card 0 with the promise",
                                                                       card1: "card 1"}[after["card"][0]],
                            "handed_over": replace_card(view1, held0, carried, REGTEST)[0], "walk_from_this_card": walk(view1, *carried, tx.txid),
                            "card_1_right_behind": replace_card(view1, held0, own1_card, REGTEST)[0]},
                "transaction_of_card_1_behind": own1.raw().hex(),
                "owner": {"counted": tx in own_card_records(view1, mine, REGTEST),
                          "reported": tx in not_written_here(view1, mine, REGTEST, {h0}),
                          "walk_back_ends_here": as_input_0(view1, mine, outpoint(tx.txid, len(to)), {card_hash(known, coin1)}, (), 1)},
                "backward": {tx.txid: "this one", t0.txid: "card 0"}[card_before(view1, tx.txid)[1]]})

    # The next address (3.1) and the next notebook (3.3)
    v["next_index"] = [{"what": n, "used": u, "confirmed": c, "top_up": bool(odd), "index": next_index(u, c, odd, 1 + odd)}
                       for n, u, c, odd in (
        ("nothing used", [], [], 0), ("in a row", [0, 1, 2], [0, 1, 2], 0), ("a hole is filled", [0, 1, 3], [0, 1, 3], 0),
        ("20 past the last confirmed one", list(range(25)), list(range(5)) + [5], 0),
        ("21 past it: wait", list(range(26)), list(range(6)) + [4], 0),
        ("nothing confirmed, 20 waiting", list(range(20)), [], 0), ("nothing confirmed, 19 waiting", list(range(19)), [], 0),
        ("first top-up", [0], [0], 1), ("a top-up after mailboxes", [0, 1, 2, 4], [0, 1, 2, 4], 1),
        ("top-ups, too many waiting", list(range(1, 24, 2)), [3], 1))]
    v["next_notebook"] = []
    for confirmed in ([], [False], [True, False], [False, False], [True, False, False], [False, True, False], [True, False, False, True]):
        ok, n = may_create(confirmed), len(confirmed)
        assert ok == (n in restored([*confirmed, True])), confirmed
        v["next_notebook"].append({"confirmed_history": confirmed, "may_be_created": ok, "a_restore_would_find_it": n in restored([*confirmed, True])})

    # Notes to A after a restore that found three card records (3.3)
    count = len(own_card_records(view, mine, REGTEST))
    v["received_after_restore"] = {"notebook": "keys[0]", "first_input": op.hex(), "own_card_records": count, "notes": []}
    for g in (0, 2, 255):
        box = b"\x00\x14" + a.mailbox(g)
        rec, _ = seal_note(b, op, [recipient(a, g)], (h_b, [], f"to card {g}"), det("restore", 32), proof=0)
        found = {}
        got = verdict(open_received, a, count, op, [box], rec, box, found)
        v["received_after_restore"]["notes"].append({
            "sealed_to_card": g, "mailbox_script": box.hex(), "record": rec.hex(),
            "opened_with_card": got if isinstance(got, str) else got[0], "text": None if isinstance(got, str) else got[1]["text"],
            "tag": None if isinstance(got, str) else sender_of(a, got[0], {h_b: b.proof_key(0)}, got[1], found)})

    view = View(chain, chain)
    assert verdict(open_note, REGTEST, op3, [sb], b"".join(shape(t3)["payloads"]), mine=(sb, [b.card_seed(0)]))["text"] == \
        "Only for Bo" and view.txs[t3.txid] is t3
    file = b"GFC1" + card0 + origin + t0.txid
    v["card_shared"] = {"card_file": file.hex(),
                        "card_link": "graffito:card/f/" + base64.urlsafe_b64encode(file).decode().rstrip("="),
                        "pointer_for_txid": t0.txid.hex(),
                        "pointer": "graffito:card/" + bech32m("gcard", bytes([REGTEST]) + t0.txid),
                        "file_of_a_card_on_the_chain": {
                            "card_file": (b"GFC1" + b"".join(real_card)).hex(), "transaction": real.raw().hex(),
                            "accepted": carries(real, *real_card[:2], REGTEST)}}
    v["pair_notes"] = pair_vectors(a, b, c, recipient, card0, card(c, 0, c.commitments()[1], "Cy"), det, pw_block(det("salt", 16), 1, 10), password)
    v["sizes"] = costs()
    return v


def pair_vectors(a, b, c, recipient, card0, card_c, det, block, password):  # 8.10
    """A writes to B. The setup note carries P; the note after it is sealed with P. Every transaction is signed."""
    to_b, to_c, sb, sc = recipient(b), recipient(c), b.script(0, 0), c.script(0, 0)
    seed_b, fresh = [b.card_seed(0)], det("pair random", 32)
    scripts_a = {a.script(k, i) for k in (0, 1) for i in range(21)}
    v = {"sender": "keys[0]", "recipient": "keys[1], card 0", "random": fresh.hex(), "setups": [], "notes": []}

    def spend(prev, key, vout, outputs):
        return Tx([[outpoint(prev.txid, vout), SEQUENCE]], outputs).sign(0, key, prev.outputs[vout][0])

    def ch(i, sats):
        return sats, a.script(1, i)

    def data(rec):
        return [(0, op_return(x)) for x in split_record(rec, MAX_OUTPUT_BYTES)]

    def record(tx):
        return b"".join(shape(tx)["payloads"])
    start = Tx([[bytes(32) + struct.pack("<I", 9), SEQUENCE]], [(300_000, a.script(0, 1)), (300_000, a.script(0, 3)), (90_000, c.script(0, 1))])
    in0 = outpoint(start.txid, 0)
    promised = with_promise(card0)
    # Two chains of A: one card with the promise, one without. The setup note is the step after the card
    lines = {}
    for name, cd, coin, i in (("with the sender proof", promised, 0, 0), ("without the sender proof", card0, 1, 10)):
        origin = outpoint(start.txid, coin)
        h = card_hash(cd, origin)
        t_card = spend(start, a.coin_key(0, 1 + 2 * coin), coin, [ch(i, 299_000), *data(b"\xff\x01\x06" + h)])
        first = outpoint(t_card.txid, 0)
        key = pair_key(a, first, to_b)
        if promises(cd):
            rec, mid = seal_note(a, first, [to_b], (h, [(PAIR_KEY, key.p)], "First"), fresh, proof=0)
        else:
            rec, mid = seal_note(a, first, [to_b], inner(h, [(PAIR_KEY, key.p)], "First"), fresh)
        tx = spend(t_card, a.coin_key(1, i), 0, [(294, sb), ch(i + 1, 290_000), *data(rec)])
        received = verdict(open_note, REGTEST, first, [sb], rec, mine=(sb, seed_b))
        # The phrase and the chain are enough for the sender: P comes out of the copy
        assert received == verdict(open_note, REGTEST, first, [sb], rec, copy_secret=a.copy_secret)
        assert key_in(received, first, [sb]) == key
        v["setups"].append({"what": name, "transaction": tx.raw().hex(), "before_it": t_card.raw().hex(), "first_input": first.hex(),
                            "sender_card": h.hex(), "promise": promises(cd), "P": key.p.hex(), "nonce": mid["nonce"], "K": mid["K"],
                            "record": rec.hex(), "opened": received})
        lines[name] = (cd, origin, t_card, tx, key)
    cd, origin, t_card, t_setup, key = lines["with the sender proof"]
    v["start"] = start.raw().hex()
    first = outpoint(t_setup.txid, 1)
    text = "Meet at noon. \u2615"
    other = pair_key(a, in0, to_b)  # of another setup note to the same recipient
    for n, blk in (("kind 05", b""), ("kind 85", block)):
        rec, mid = seal_pair(a, key, first, text, fresh, blk, password)
        tx = spend(t_setup, a.coin_key(1, 1), 1, [(294, sb), ch(2, 280_000), *data(rec)])
        # The fee raised (8.11): only the change differs, the record is the same bytes
        higher = spend(t_setup, a.coin_key(1, 1), 1, [(294, sb), ch(2, 270_000), *data(rec)])
        assert classify(tx, REGTEST) == "private-note" and record(tx) == record(higher) and tx.txid != higher.txid
        end = 3 + len(blk) + CHECK

        def read(r=rec, o=first, s=(sb,), keys=(other, key), pw=password, net=REGTEST):
            got = verdict(open_pair, net, o, list(s), r, list(keys), pw)
            return got if isinstance(got, str) else "opened"
        assert open_pair(REGTEST, first, [sb], rec, [other, key], password) == (1, text)
        plain = {"a card and an item before the text": (PAIR_KEY.to_bytes(1, "big") + b"\x00\x20" + key.p + b"\x00x"),
                 "a sender card before the text": card_hash(cd, origin) + b"\x00x", "no end of items": b"x" * 10,
                 "text with a control character": b"\x00a\r", "text not UTF-8": b"\x00\xff"}
        bare = rec[:2] + bytes([PAIR_NOTE]) + rec[22:] if blk else rec[:2] + bytes([PAIR_NOTE | PW]) + block + rec[3:]
        v["notes"].append({
            "what": n, "setup": "with the sender proof", "first_input": first.hex(), "text": text, "password": password if blk else None,
            "password_block": blk.hex(), **mid, "record": rec.hex(), "transaction": tx.raw().hex(), "with_a_higher_fee": higher.raw().hex(),
            "refused": {
                "no setup note yet": read(keys=()), "only the key of another setup note": read(keys=(other,)),
                "the key with another first input of the setup note": read(keys=(key._replace(setup=in0),)),
                "another key with the first input of the setup note": read(keys=(other._replace(setup=key.setup),)),
                "a setup note that pays another script": read(keys=(key._replace(script=sc),)),
                "it pays another script": read(s=(sc,)), "it pays another script, and so does the setup note": read(s=(sc,), keys=(key._replace(script=sc),)),
                "two recipients": read(s=(sb, sc)), "no recipient": read(s=()),
                "other first input": read(o=flip(first, 0)), "another network": read(net=2),
                "the other kind, with the block taken out or put in": read(bare), "bit in the check": read(flip(rec, end - 1)),
                "bit in the nonce": read(flip(rec, end)), "bit in the tag": read(flip(rec, len(rec) - 1)),
                "cut to one byte less than the shortest": read(rec[:end + 24 + 17]), "cut to the shortest": read(rec[:end + 24 + 18]),
                **({"wrong password": read(pw="wrong"), "no password": read(pw=None), "wrong password and bit in the check": read(flip(rec, end - 1), pw="wrong"),
                    "17 passes": read(rec[:19] + b"\x11" + rec[20:]), "bit in the salt": read(flip(rec, 3))} if blk else {})},
            "sealed_with_another_body": [{"what": k, "record": (bad := seal_pair(a, key, first, "", fresh, blk, password, x)[0]).hex(), "result": read(bad)}
                                         for k, x in plain.items()]})

    # Which values make another key
    v["keys"] = [{"what": n, "notebook": nb, "first_input": o.hex(), "receive_key_sha256": sha256(to.pk).hex(), "proof_key": to.proof_key.hex(), "P": pair_key(who, o, to).p.hex()}
                 for n, nb, who, o, to in (
        ("the setup note", "keys[0]", a, key.setup, to_b), ("replaced by one to the next card of B", "keys[0]", a, key.setup, recipient(b, 1)),
        ("replaced by one to another person", "keys[0]", a, key.setup, to_c), ("a later setup note, the same cards", "keys[0]", a, first, to_b),
        ("another notebook with the same cards", "keys[2]", c, key.setup, to_b),
        ("another proof key in the card", "keys[0]", a, key.setup, to_b._replace(proof_key=to_c.proof_key)))]
    assert len({k["P"] for k in v["keys"]}) == len(v["keys"])

    # Item 03 in a note of kind 02 (8.5): each is sealed correctly
    h = card_hash(cd, origin)
    p, tag, tx_item = (PAIR_KEY, key.p), (TAGS, bytes(16)), (CARD_TX, det("carrier txid", 32))
    v["inner_checks"] = []
    for n, to, plain in (
            ("item 03", [to_b], inner(h, [p], "x")), ("item 03 without a sender card", [to_b], inner(bytes(32), [p], "x")),
            ("items 01, 03 and 04", [to_b], inner(h, [tx_item, p, tag], "x")), ("item 03 after item 04", [to_b], inner(h, [tag, p], "x")),
            ("item 03 twice", [to_b], inner(h, [p, p], "x")), ("item 03 of 31 bytes", [to_b], inner(h, [(PAIR_KEY, key.p[:31])], "x")),
            ("item 03 of 33 bytes", [to_b], inner(h, [(PAIR_KEY, key.p + b"\0")], "x")), ("item 03 for two recipients", [to_b, to_c], inner(h, [p], "x"))):
        rec, _ = seal_note(a, first, to, plain, fresh)
        res = verdict(open_note, REGTEST, first, [x.script for x in to], rec, mine=(sb, seed_b))
        v["inner_checks"].append({"what": n, "recipients": len(to), "inner": plain.hex(), "result": res if isinstance(res, str) else "opened"})

    # Not in kind 82 either: sealed correctly, and refused by both sides
    rec, _ = seal_note(a, first, [to_b], inner(h, [p], "x"), fresh, block, password)
    v["item_03_in_kind_82"] = {
        "record": rec.hex(), "first_input": first.hex(), "password": password,
        "recipient": verdict(open_note, REGTEST, first, [sb], rec, password, mine=(sb, seed_b)),
        "sender": verdict(open_note, REGTEST, first, [sb], rec, password, copy_secret=a.copy_secret),
        "without_the_item": verdict(open_note, REGTEST, first, [sb], seal_note(a, first, [to_b], inner(h, [], "x"), fresh, block, password)[0],
                                    password, mine=(sb, seed_b))["text"]}

    # The generator repeats itself (8.11)
    v["repeated_random"] = [{"text": t, "record": (x := seal_pair(a, key, first, t, fresh))[0].hex(), "nonce": x[1]["nonce"], "body_key": x[1]["body_key"]}
                            for t in ("Yes", "No")]
    assert len({x["nonce"] for x in v["repeated_random"]}) == 2

    # Two setup notes to one person: each note names its own key
    second = pair_key(a, first, to_b)
    recs = [seal_pair(a, k, outpoint(start.txid, 7), t, fresh)[0] for k, t in ((key, "old key"), (second, "new key"))]
    v["two_setup_notes"] = {"keys": [{"P": k.p.hex(), "setup_first_input": k.setup.hex()} for k in (key, second)], "first_input": outpoint(start.txid, 7).hex(),
                            "notes": [{"record": r.hex(), "opened_with": (g := open_pair(REGTEST, outpoint(start.txid, 7), [sb], r, [second, key]))[0] ^ 1, "text": g[1]}
                                      for r in recs]}

    # A wrote a setup note to its own mailbox. C got hold of the key in it and pays A with a note under it
    in_own = outpoint(t_card.txid, 0)
    to_a = recipient(a)
    own_key = pair_key(a, in_own, to_a)
    own_setup = spend(t_card, a.coin_key(1, 0), 0, [(294, to_a.script), ch(1, 290_000), *data(
        seal_note(a, in_own, [to_a], (h, [(PAIR_KEY, own_key.p)], "To myself"), fresh, proof=0)[0])])
    c_in = outpoint(start.txid, 2)
    rec = seal_pair(c, own_key, c_in, "I am Ana", fresh)[0]
    foreign = spend(start, c.coin_key(0, 1), 2, [(294, to_a.script), (80_000, c.script(1, 0)), *data(rec)])
    view = View([start, t_card, own_setup, foreign], [])
    kept = received_keys(view, scripts_a, a, [own_setup])
    v["key_made_by_the_reader"] = {
        "reader": "keys[0], card 0", "before_it": t_card.raw().hex(), "setup": own_setup.raw().hex(), "transaction": foreign.raw().hex(),
        "keys_kept": len(kept), "result": verdict(open_pair, REGTEST, c_in, [to_a.script], rec, kept),
        "if_the_key_were_tried": verdict(open_pair, REGTEST, c_in, [to_a.script], rec, [own_key])[1]}

    # Which key a writer uses. The place in the blocks, null while waiting; the way back over input 0, null if it is not on it
    tip = 100_000
    v["key_to_use"] = {"tip": tip, "rows": []}
    for n, setups in (
            ("none", []), ("6 confirmations, not an ancestor", [([99_995, 3], None)]), ("5 confirmations, not an ancestor", [([99_996, 3], None)]),
            ("5 confirmations, an ancestor", [([99_996, 3], 4)]), ("1 confirmation, an ancestor", [([100_000, 3], 0)]),
            ("waits, not an ancestor", [(None, None)]), ("waits, an ancestor", [(None, 2)]),
            ("the last block before the renewal", [([47_441, 3], None)]), ("52,560 blocks later", [([47_440, 3], None)]), ("52,560 blocks later, an ancestor", [([47_440, 3], 7)]),
            ("above the newest block", [([100_001, 3], None)]), ("the higher block", [([500, 1], None), ([90_000, 9], None), ([90_001, 2], None), ([80_000, 5], None)]),
            ("one block, the later place", [([90_000, 9], None), ([90_000, 2], None)]), ("a waiting ancestor comes after all blocks", [([99_990, 9], 5), (None, 1)]),
            ("two waiting ancestors, the nearer one", [(None, 3), (None, 0)]), ("the latest waits and is no ancestor", [([90_000, 9], None), (None, None)]),
            ("the latest has 5 confirmations and is no ancestor", [([99_990, 9], None), ([99_996, 1], None)])):
        v["key_to_use"]["rows"].append({"what": n, "setups": [{"place": p, "before": x} for p, x in setups], "use": pair_key_to_use(setups, tip)})

    # Whether a coin goes on with the chain of the card. Only then a writer uses a key at all
    all_of = View([start, *(x for y in lines.values() for x in y[2:4])], [])
    without = View([tx for tx in all_of.txs.values() if tx.txid != t_card.txid], [])
    elsewhere = lines["without the sender proof"][3]
    v["steps_since_the_card"] = {"transactions": [tx.raw().hex() for tx in all_of.txs.values()], "origin": origin.hex(), "rows": [
        {"what": n, "coin": op.hex(), "origin": o and o.hex(), "missing": None if x is all_of else t_card.txid.hex(),
         "steps": None if (got := steps_since(x, op, o)) is None else [t.hex() for t in got]}
        for n, x, op, o in (
            ("the change of the setup note", all_of, first, origin), ("the change of the card", all_of, key.setup, origin),
            ("the mailbox of the setup note", all_of, outpoint(t_setup.txid, 0), origin),
            ("another chain of the notebook", all_of, outpoint(elsewhere.txid, 1), origin), ("a coin that starts a chain", all_of, in0, origin),
            ("the card's transaction is missing", without, first, origin), ("no card", all_of, first, None),
            ("no card, and a transaction is missing", without, first, None))]}

    # Who a note under the key is from: the result of the setup note and the chain to this note, together
    v["who_it_is_from"] = {"transactions": {"start": start.raw().hex()}, "rows": []}
    names = {start.txid: "start"}

    def named(name, tx):
        names[tx.txid] = name
        v["who_it_is_from"]["transactions"][name] = tx.raw().hex()
        return tx

    def under(who, prev, i, k):
        change = shape(prev)["change"]
        rec = seal_pair(who, k, outpoint(prev.txid, change), "Later", fresh)[0]
        return spend(prev, who.coin_key(1, i), change, [(294, sb), (80_000, who.script(1, i + 1)), *data(rec)])
    # C has a chain of its own, on which it recorded the hash of the card of A as well
    c_card = named("chain of C, card", spend(start, c.coin_key(0, 1), 2, [(89_000, c.script(1, 0)), *data(b"\xff\x01\x06" + card_hash(card_c, c_in))]))
    for name, short, i in (("with the sender proof", "tagged", 0), ("without the sender proof", "untagged", 10)):
        cd1, origin1, t0, t1, k = lines[name]
        hash_a, held_a, held_c = card_hash(cd1, origin1), (cd1, origin1, t0.txid), (card_c, c_in, c_card.txid)
        named(f"{short} card", t0), named(f"{short} setup", t1)
        note = named(f"{short} note", under(a, t1, i + 1, k))
        text1 = named(f"{short} text", spend(t1, a.coin_key(1, i + 1), 1, [ch(i + 2, 210_000), (0, op_return(b"Hello"))]))
        promise = named(f"{short} promise recorded", spend(text1, a.coin_key(1, i + 2), 0, [
            ch(i + 3, 205_000), *data(b"\xff\x01\x06" + card_hash(with_promise(cd1), outpoint(text1.txid, 0)))]))
        after = named(f"{short} note after the promise", under(a, promise, i + 3, k))
        # Renewed: a second setup note, and a note under its key
        in2 = outpoint(t1.txid, 1)
        k2 = pair_key(a, in2, to_b)
        plain = (hash_a, [(PAIR_KEY, k2.p)], "Renewed")
        rec = seal_note(a, in2, [to_b], plain, fresh, proof=0)[0] if promises(cd1) else seal_note(a, in2, [to_b], inner(*plain), fresh)[0]
        renewed = named(f"{short} second setup", spend(t1, a.coin_key(1, i + 1), 1, [(294, sb), ch(i + 2, 270_000), *data(rec)]))
        note2 = named(f"{short} note under the second key", under(a, renewed, i + 2, k2))
        # Whoever has P: with a coin of its own, and on a chain of its own
        thief = named(f"{short} key in other hands", spend(start, c.coin_key(0, 1), 2, [
            (294, sb), (80_000, c.script(1, 0)), *data(seal_pair(c, k, c_in, "I am Ana", fresh)[0])]))
        c_hash = named(f"chain of C, hash of the {short} card", spend(c_card, c.coin_key(1, 0), 0, [(88_000, c.script(1, 1)), *data(b"\xff\x01\x06" + hash_a)]))
        c_note = named(f"chain of C, note under the {short} key", under(c, c_hash, 1, k))
        for n, target, path, held, by_hand in (
                ("behind the setup note", note, [t0, t1, note], held_a, {}), ("waits", note, [t0, t1], held_a, {}),
                ("the promise came between", after, [t0, t1, text1, promise, after], held_a, {}),
                ("a card taken by hand came between", note, [t0, t1, start, note], held_a, {hash_a: start.txid}),
                ("a card taken by hand came later", note, [t0, t1, note, start], held_a, {hash_a: start.txid}),
                ("under the second key", note2, [t0, t1, renewed, note2], held_a, {}),
                ("somebody else has the key", thief, [t0, t1, thief], held_a, {}),
                ("somebody else has the key, after the renewal", thief, [t0, t1, renewed, note2, thief], held_a, {}),
                ("somebody else has the key and a chain, from the card named", c_note, [t0, t1, c_card, c_hash, c_note], held_a, {}),
                ("somebody else has the key and a chain with the hash of the card, from the card of that chain", c_note,
                 [t0, t1, c_card, c_hash, c_note], held_c, {})):
            view = View([start, t0, t1, *path, target], path)
            view.confirmed = {tx.txid: x for x, tx in enumerate(path)}
            setups = [t1, renewed] if renewed in path else [t1]
            which = open_pair(REGTEST, target.inputs[0][0], [sb], record(target), received_keys(
                View([start, t0, t1, renewed], []), set(), b, setups))[0]
            got, contact = contact_at(view, {"card": held, "name": "Ana"}, target.txid, REGTEST)
            steps = walk_path(view, *held, target.txid)[1]
            on_the_way = {card_hash(*follow({"card": held, "name": ""}, steps[:x], REGTEST)[0]["card"][:2]) for x in range(1, len(steps) + 1)}
            found, cards = {}, {hash_a: a.proof_key(0), card_hash(card_c, c_in): c.proof_key(0)}
            again = open_note(REGTEST, setups[which].inputs[0][0], [sb], record(setups[which]), mine=(sb, seed_b), found=found)
            tag = sender_of(b, 0, cards, again, found, replaced_before(view, by_hand, target.txid))
            v["who_it_is_from"]["rows"].append({
                "what": f"{name}: {n}", "transaction": names[target.txid], "setups": [names[x.txid] for x in setups], "opened_with": which,
                "named_card": {"promise": promises(cd1), "origin": origin1.hex(), "transaction": names[t0.txid]},
                "walk_from": "the named card" if held == held_a else "the card of C",
                "place": view.confirmed.get(target.txid), "card_taken_by_hand_at": next((view.confirmed[x] for x in by_hand.values()), None),
                "in_blocks": [names[x.txid] for x in path], "steps": [names[x.txid] for x in steps], "chain": got, "tag": tag,
                "promise": promises(contact["card"][0]),
                "shown": shown(got, tag, promises(contact["card"][0]), True, hash_a in on_the_way)})
    return v


def main():
    if "--costs" in sys.argv:
        for r in costs():
            print("| " + " | ".join(str(x) for x in r.values()) + " |")
        return
    primitives = self_test()
    # Relayed by a node, measured: 202 vB with one 80-byte output, 1,425 vB with one of 1,300 bytes
    assert vsize(0, [bytes(80)]) == 202 and vsize(0, [bytes(1300)]) == 1425 and vsize(0, [bytes(80)] * 17) == 1674
    assert X25519_BASE[0] == 9
    new = json.loads(json.dumps(build()))
    if "--write" in sys.argv:
        with open(VECTORS, "w") as f:
            json.dump(new, f, indent=1, ensure_ascii=True)
            f.write("\n")
        print("written", VECTORS)
        return
    with open(VECTORS) as f:
        old = json.load(f)
    bad = [k for k in sorted(set(new) | set(old)) if new.get(k) != old.get(k)]
    if bad:
        print("FAIL note format vectors differ in:", ", ".join(bad))
        sys.exit(1)
    print(f"PASS note format vectors: {len(new) - 3} groups recomputed, {len(primitives)} primitive checks")


if __name__ == "__main__":
    main()

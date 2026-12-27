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
VECTORS = os.path.join(ROOT, "docs", "note-format-vectors.json")

# 4.2, 6.1
START, CONTINUE = 0xA7474E01, 0xA7474E02
MAX_OUTPUT_BYTES = 80  # 4.5
MAX_PAYLOAD = 100_000  # 6.4
SELF, NOTE, CARD, POINTER, CARD_HASH, END = 1, 2, 3, 4, 6, 7
PW = 0x80
MAX_RECIPIENTS = 64
REGTEST = 3
COIN = {0: 0, 1: 1, 2: 1, 3: 1}
ENTRY = 1120 + 48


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
        return bip32(self.seed, [x | HARD for x in (20561, 1, self.net, self.n, *rest)])

    def card_seed(self, g):
        return salted(b"card-key", self.branch(0, g), b"xwing-seed")

    def coin_key(self, chain, i):
        return bip32(self.seed, [84 | HARD, COIN[self.net] | HARD, self.n | HARD, chain, i])

    def script(self, chain, i):
        return b"\x00\x14" + hash160(ec_public(self.coin_key(chain, i)))

    def mailbox(self, g):  # 3.1
        return self.script(0, 2 * g)[2:]

    def commitments(self):  # 7.3: c[0] .. c[256]
        c = [bytes(32)]
        for g in range(255, -1, -1):
            c.append(commitment(card_bytes(self.net, g, self.mailbox(g), xwing_public(self.card_seed(g)), c[-1], "")))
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
    """4.4. {tag, change (index or None), recipients, payloads} or None when the transaction is not ours."""
    seq = tx.inputs[0][1]
    if seq not in (START, CONTINUE):
        return None
    outs = tx.outputs
    rets = [i for i, (_, s) in enumerate(outs) if s[:1] == b"\x6a"]
    out = {"tag": "start" if seq == START else "continue", "payloads": []}
    if not rets:
        change = len(outs) - 1
    else:
        first, last = rets[0], rets[-1]
        payloads = [op_return_payload(outs[i][1]) for i in rets]
        after = len(outs) - 1 - last
        if rets != list(range(first, last + 1)) or None in payloads or any(outs[i][0] for i in rets):
            return None
        out["payloads"], change = payloads, first - 1
        if payloads[0][:3] == bytes([0xFF, 1, END]):
            return None if after or not first else {**out, "change": None, "recipients": outs[:first]}
        if after > (1 if len(tx.inputs) > 1 else 0):
            return None
    if change < 0 or not is_p2wpkh(outs[change][1]):
        return None
    return {**out, "change": change, "recipients": outs[:change]}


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
    return tagged(b"next-card", card[:1270])


def card_bytes(net, g, mailbox, pk, following, name):  # 7.1
    n = name.encode()
    return bytes([net, g]) + mailbox + pk + following + bytes([len(n)]) + n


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
    if len(b) < 1271 or len(b) != 1271 + b[1270] or b[1270] > 32:
        raise Unreadable("cannot-read")
    c = {"g": b[1], "mailbox": b[2:22], "pk": b[22:1238], "next": b[1238:1270], "name": b[1271:]}
    if (b[0] != net or not mlkem_check_ek(c["pk"][:1184]) or not x25519_key_ok(c["pk"][1184:]) or
            (c["g"] == 255) != (c["next"] == bytes(32)) or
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
    """(nonce, the 64 bytes for each recipient). fresh: 32 random bytes."""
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


def inner(sender_card, items, text):  # 8.5
    return (sender_card + b"".join(bytes([t]) + struct.pack(">H", len(v)) + v for t, v in items) + b"\x00" +
            text.encode())


def parse_inner(b, net):
    out, i, before = {"sender_card": b[:32].hex(), "items": []}, 32, 0
    while True:
        t = b[i] if i < len(b) else 255
        if t == 0:
            break
        n = int.from_bytes(b[i + 1:i + 3], "big")
        v = b[i + 3:i + 3 + n]
        if t <= before or t not in (1, 2) or len(v) != n or t == 1 and n != 32 or t == 2 and n < 1271 + 68:
            raise Unreadable("cannot-read")
        if t == 2:
            parse_card(v[:-68], net)
            if card_hash(v[:-68], v[-68:-32]) != b[:32]:
                raise Unreadable("cannot-read")
        out["items"].append([t, v.hex()])
        before, i = t, i + 3 + n
    if not text_ok(b[i + 1:]):
        raise Unreadable("cannot-read")
    out["text"] = b[i + 1:].decode()
    return out


def seal_note(nb, first_input, to, plain, fresh, block=b"", password=None, forge=None, kems=None):  # 8.6
    """to: [(recipient script, card public key)]. Dishonest senders: forge wraps this K for recipient 1
    instead, kems replaces the encapsulations."""
    kind = NOTE | (PW if block else 0)
    ctx = context(kind, nb.net, first_input, [s for s, _ in to])
    nonce, eseeds = draws(nb.copy_secret, fresh, ctx, [pk for _, pk in to], plain)
    honest = not (forge or kems)
    kems = kems or [xwing_encaps(pk, es) for (_, pk), es in zip(to, eseeds)]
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
    head = bytes([0xFF, 1, kind]) + block + bytes([len(to)]) + entries + commit
    rec = head + nonce + xchacha_seal(key, nonce, ctx + head, plain)
    if honest and writer_check(nb, first_input, [s for s, _ in to], rec, [ss for ss, _ in kems], plain, password) != "ok":
        raise SystemExit("FAIL the writer's own check of a new record")
    return rec, {"nonce": nonce.hex(), "eseeds": [e.hex() for e in eseeds],
                 "ctx": ctx.hex(), "kem_hash": kem_hash.hex(), "K": k.hex(),
                 "shared_secrets": [ss.hex() for ss, _ in kems], "wrap_keys": [w.hex() for w in wrap_keys],
                 "password_key": pwk.hex(), "body_key": key.hex(), "commitment": commit.hex()}


def writer_check(nb, first_input, scripts, rec, shared, plain, password=None):  # 8.6, step 9
    """shared: the ss_i the writer still holds. The sender's own way of opening never looks at a wrap."""
    at = 4 + (19 if rec[2] & PW else 0)
    entries = [rec[at + i * ENTRY:at + (i + 1) * ENTRY] for i in range(len(scripts))]
    ctx, kem_hash = context(rec[2], nb.net, first_input, scripts), sha256(b"".join(e[:1120] for e in entries))
    k = salted(b"note-key", nb.copy_secret, ctx + kem_hash)
    for i, ss in enumerate(shared):
        bind = ctx + kem_hash + bytes([i])
        if xchacha_open(salted(b"wrap", ss, bind), bytes(24), bind, entries[i][1120:]) != k:
            return f"wrap {i} does not give K"
    want = verdict(parse_inner, plain, nb.net)  # a verdict only for the test records whose inner part is bad
    got = verdict(open_note, nb.net, first_input, scripts, rec, password, copy_secret=nb.copy_secret)
    return "ok" if got == want else "the body does not open"


def open_note(net, first_input, scripts, rec, password=None, copy_secret=None, mine=None):  # 8.7
    """mine: (own script, own card seeds) for a recipient; copy_secret for the sender."""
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
    if k is None:
        raise Unreadable("not-for-this-key")
    key, commit = body_keys(k, pw_key(rec[3:22], password) if pw else b"", ctx)
    if commit != rec[end - 32:end]:
        raise Unreadable("wrong-password" if pw else "cannot-read")
    plain = xchacha_open(key, rec[end:end + 24], ctx + rec[:end], rec[end + 24:])
    if plain is None:
        raise Unreadable("cannot-read")
    return parse_inner(plain, net)


def open_received(nb, count, first_input, scripts, rec, mine):  # 3.3
    """(card number, opened note). count: the card records of the notebook's own chain."""
    counted = list(range(min(count, 255), -1, -1))
    for g in counted + [g for g in range(256) if g not in counted]:
        try:
            return g, open_note(nb.net, first_input, scripts, rec, mine=(mine, [nb.card_seed(g)]))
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
    n = next((i for i, x in enumerate(p) if x[0] == 0xFF), len(p))
    rec, to = b"".join(p[n:]), len(s["recipients"])
    if sum(map(len, p)) > MAX_PAYLOAD:
        return "cannot-read"
    if n and not all(text_ok(x) for x in p[:n]):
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
    if kind & 0x7F == NOTE:
        c = rec[3 + pw] if len(rec) > 3 + pw else 0
        distinct = len({x for _, x in s["recipients"]}) == to
        if 1 <= c <= MAX_RECIPIENTS and c == to and distinct and len(rec) >= 4 + pw + c * ENTRY + 32 + 24 + 34 + 16:
            return "private-note"
    return "cannot-read"


# --- 9 the chain ---

class View:
    """What a chain server returned. Nothing in it is trusted."""

    def __init__(self, txs, confirmed):
        self.txs, self.confirmed = {t.txid: t for t in txs}, {t.txid for t in confirmed}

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


def record(tx):
    """The joined payloads from the first FF on, or nothing."""
    p = (shape(tx) or {"payloads": []})["payloads"]
    return b"".join(p[next((i for i, x in enumerate(p) if x[0] == 0xFF), len(p)):])


def is_card_record(tx):
    return record(tx)[:3] in (b"\xff\x01\x03", b"\xff\x01\x06")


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
    s = shape(tx)
    return ("chain-broken" if n or s is None or s["tag"] != "continue" else "next"), tx


def walk_path(view, card, origin, carrier, target, steps=200):  # 9.3
    """(verdict, the proven transactions from the carrier on)."""
    tx = view.txs.get(carrier)
    if (tx is None or shape(tx) is None or tx.inputs[0][0] != origin or
            record(tx) not in (b"\xff\x01\x03" + card, b"\xff\x01\x06" + card_hash(card, origin)) or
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
    """(result, contact). A card is (bytes, origin, carrier txid); a contact is a card and the stored name."""
    old = contact["card"]
    if not opens_commitment(old[0], new[0], net):
        return "stranger", contact
    result, path = walk_path(view, *old, new[2])
    if result in ("waiting-for-confirmation", "not-checked"):
        return result, contact
    last = path[-1] if path else None
    if (result != "proven" or last.inputs[0][0] != new[1] or
            record(last) not in (b"\xff\x01\x03" + new[0], b"\xff\x01\x06" + card_hash(new[0], new[1]))):
        return "stranger", contact
    for tx in path[1:-1]:
        rec = record(tx)
        if rec[:35] == b"\xff\x01\x06" + card_hash(old[0], tx.inputs[0][0]):
            continue  # the card the reader holds, recorded again
        if rec[:3] == b"\xff\x01\x06" or rec[:3] == b"\xff\x01\x03" and opens_commitment(old[0], rec[3:], net):
            return "stranger", contact  # the place of the successor is taken, or may be
    return "replaced", {"card": new, "name": contact["name"]}


def is_own(view, scripts, tx):
    """4.4: input 0 spends a coin of the notebook, read from the chain."""
    prev, vout = view.txs.get(tx.inputs[0][0][:32]), struct.unpack("<I", tx.inputs[0][0][32:])[0]
    return prev is not None and vout < len(prev.outputs) and prev.outputs[vout][1] in scripts


def tag_for(view, scripts, op):  # 4.2
    prev = view.txs.get(op[:32])
    if prev is None:
        return "do-not-write"
    s = shape(prev)
    own = s is not None and s["change"] is not None and is_own(view, scripts, prev)
    return "continue" if own and op == outpoint(prev.txid, s["change"]) else "start"


def own_card_records(view, scripts, net):  # 3.3
    return [t for t in view.txs.values() if is_card_record(t) and classify(t, net) in ("card", "card-hash", "public-note") and
            is_own(view, scripts, t)]


def not_written_here(view, scripts, net, written):  # 7.6
    """Own card records the app did not write. written: the card hashes it did."""
    def h(t):
        rec = record(t)
        return rec[3:] if rec[2] == CARD_HASH else card_hash(rec[3:], t.inputs[0][0])
    return [t for t in own_card_records(view, scripts, net) if h(t) not in written]


def card_before(view, target, steps=50):  # 9.4
    """(result, txid of the nearest earlier transaction with a card record). A hint; walk() proves it."""
    tx = view.txs[target]
    for _ in range(steps + 1):
        if is_card_record(tx):
            return "found", tx.txid
        if shape(tx)["tag"] == "start":
            return "start-of-chain", None
        op = tx.inputs[0][0]
        prev = view.txs.get(op[:32])
        s = shape(prev) if prev else None
        if s is None or s["change"] is None or op != outpoint(prev.txid, s["change"]):
            return "not-the-change", None
        tx = prev
    return "not-checked", None


# --- 10 sizes ---

def vsize(recipients, payloads, inputs=1):
    """A note with P2WPKH inputs (72-byte signatures) and P2WPKH outputs."""
    tx = Tx([[bytes(36), CONTINUE, [bytes(72), bytes(33)]]] * inputs,
            [(0, b"\x00\x14" + bytes(20))] * (recipients + 1) + [(0, op_return(p)) for p in payloads])
    full, base = len(tx.raw()), len(tx.raw(False))
    return (3 * base + full + 3) // 4


def costs():
    def cuts(n):
        return [bytes(min(MAX_OUTPUT_BYTES, n - i)) for i in range(0, n, MAX_OUTPUT_BYTES)]
    note = 4 + 32 + 24 + 16 + 33 + 100
    rows = [
        ("Public note, 100 characters, no recipient", 0, 100),
        ("The same to one person", 1, 100),
        ("Private self-note, 100 characters", 0, 143),
        ("The same with a password", 0, 162),
        ("Private note to 1 contact, 100 characters", 1, note + ENTRY),
        ("The same with a password", 1, note + ENTRY + 19),
        ("Private note to 2 contacts", 2, note + 2 * ENTRY),
        ("Private note to 5 contacts", 5, note + 5 * ENTRY),
        ("Private note to 64 contacts (the limit)", 64, note + 64 * ENTRY),
        ("First private note with the full card inside (name of 10 bytes)", 1, note + ENTRY + 3 + 1281 + 68),
        ("Card on chain (name of 10 bytes)", 0, 1284),
        ("Card-hash record, own transaction", 0, 35),
        ("Card-hash record or card pointer behind a public note, added", None, 35),
        ("End of notebook, all to one address", 0, 3),
        ("Stage 2, note under a pair key, 100 characters", 1, 144),
    ]
    out = []
    for name, to, size in rows:
        n = vsize(to, cuts(size)) if to is not None else vsize(0, [bytes(80), bytes(size)]) - vsize(0, [bytes(80)])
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
         "missing": ["stage 2 (pair keys, kind 05)", "a merkle proof of confirmation",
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

    def card(nb, g, following, name, mailbox=None):
        return card_bytes(nb.net, g, mailbox or nb.mailbox(g), xwing_public(nb.card_seed(g)), following, name)

    funding = Tx([[bytes(32) + struct.pack("<I", 0), 0xFFFFFFFD]], [(100_000, a.script(0, 1))])
    origin = outpoint(funding.txid, 0)
    card0, card1 = card(a, 0, com[1], "Ana"), card(a, 1, com[2], "Ana")
    h0 = card_hash(card0, origin)
    code = short_code(h0)
    v["card"] = {"card": card0.hex(), "origin": origin.hex(), "card_hash": h0.hex(), "short_code_numbers": code,
                 "short_code": words(code), "on_chain_record": (b"\xff\x01\x03" + card0).hex(),
                 "card_hash_record": (b"\xff\x01\x06" + h0).hex()}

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

    pkb, pkc = xwing_public(b.card_seed(0)), xwing_public(c.card_seed(0))
    sb, sc = b.script(0, 0), c.script(0, 0)
    carrier = det("carrier txid", 32)
    offline = card0 + origin + carrier
    cases = [("one contact", [(sb, pkb)], inner(h0, [], text), b""),
             ("two contacts, card transaction named", [(sb, pkb), (sc, pkc)],
              inner(h0, [(1, carrier)], text), b""),
             ("one contact, password", [(sb, pkb)], inner(bytes(32), [], text), block),
             ("one contact, full card inside", [(sb, pkb)], inner(h0, [(2, offline)], text), b"")]
    v["private_notes"] = []
    for name, to, plain, blk in cases:
        rec, mid = seal_note(a, op, to, plain, det("note random", 32), blk, password)
        scripts = [s for s, _ in to]
        me = (sb, [b.card_seed(1), b.card_seed(0)])

        def read(r=rec, o=op, s=scripts, pw=password, **kw):
            return verdict(open_note, REGTEST, o, s, r, pw, **(kw or {"mine": me}))
        opened = read()
        assert opened == read(copy_secret=a.copy_secret) == parse_inner(plain, REGTEST), name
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
            "recipients": [{"script": s.hex(), "card_seed": x.card_seed(0).hex()}
                           for (s, _), x in zip(to, (b, c))],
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
    pk_wrong = xwing_public(c.card_seed(1))
    both = parts(*seal_note(a, op, [(sb, pkb), (sc, pkc)], inner(h0, [], "Yes"), fresh))
    pairs = {"self-note, two texts": (self_parts("Yes"), self_parts("No")),
             "self-note, two notebooks": (self_parts("Yes"), self_parts("Yes", nb=b)),
             "self-note, two passwords": (self_parts("Yes", block, "one"), self_parts("Yes", block, "two")),
             "note to a contact, two texts": [
                 parts(*seal_note(a, op, [(sb, pkb)], inner(h0, [], t), fresh)) for t in ("Yes", "No")],
             "note to a contact, first to a wrong card": [
                 parts(*seal_note(a, op, [(sb, k)], inner(h0, [], "Yes"), fresh)) for k in (pk_wrong, pkb)],
             "two recipients of one note": [{**both, "eseeds": [e]} for e in both["eseeds"]],
             "the same note again": [
                 parts(*seal_note(a, op, [(sb, pkb)], inner(h0, [], "Yes"), fresh)) for _ in range(2)]}
    v["repeated_random"] = {"random": fresh.hex(), "first_input": op.hex(), "pairs": [
        {"what": k, "first": x, "second": y,
         "same_key_and_nonce": (x["body_key"], x["nonce"]) == (y["body_key"], y["nonce"]), "same_record": x["record"] == y["record"],
         "same_nonce": x["nonce"] == y["nonce"], "same_eseed": bool(x["eseeds"]) and x["eseeds"] == y["eseeds"]} for k, (x, y) in pairs.items()]}
    for row in v["repeated_random"]["pairs"]:  # one key and nonce never seal two texts
        assert not row["same_key_and_nonce"] or row["same_record"], row["what"]

    # The writer's check of a finished record (8.6, step 9). A wrap that went wrong before the body was sealed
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
    rec, _ = seal_note(a, op, [(sb, pkb)], cases[0][2], det("note random", 32), kems=[(ss, ct_m + zero)])
    v["all_zero_x25519_key_well_wrapped"] = {
        "record": rec.hex(), "first_input": op.hex(), "recipient_script": sb.hex(), "card_seed": b.card_seed(0).hex(),
        "result": verdict(open_note, REGTEST, op, [sb], rec, mine=(sb, [b.card_seed(0)]))}

    # The inner layout (8.5); each of these is sealed correctly, so only this check can refuse it
    item1, item2 = (1, carrier), (2, offline)
    inners = {"no items": inner(h0, [], "x"), "items 01 and 02": inner(h0, [item1, item2], "x"),
              "items in the wrong order": inner(h0, [item2, item1], "x"), "item twice": inner(h0, [item1, item1], "x"),
              "item 03, not yet": inner(h0, [(3, bytes(64))], "x"), "item 01 of 31 bytes": inner(h0, [(1, bytes(31))], "x"),
              "item longer than the data": h0 + b"\x01\x00\x20" + bytes(31), "no end of items": h0 + b"\x01\x00\x20" + bytes(32),
              "card with another hash than sender_card": inner(bytes(32), [item2], "x"),
              "card with a bad key": inner(card_hash(card0[:1206] + bytes(32) + card0[1238:], origin),
                                           [(2, card0[:1206] + bytes(32) + card0[1238:] + origin + carrier)], "x"),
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

    # Limits; the long inputs are described, not stored
    def shaped(record, n):
        outs = [(294, b"\x00\x14" + i.to_bytes(20, "big")) for i in range(n)] + [(1000, a.script(1, 0))]
        return classify(Tx([[op, CONTINUE]], outs + [(0, op_return(x)) for x in split_record(record, 80)]), REGTEST)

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
        "ML-KEM coefficient 3329": verdict(parse_card, card0[:22] + over + card0[1238:], REGTEST),
        "low-order X25519 key": verdict(parse_card, card0[:1206] + bytes(32) + card0[1238:], REGTEST),
        "name of 33 bytes": verdict(parse_card, card0[:1270] + b"\x21" + b"a" * 33, REGTEST),
        "name not UTF-8": verdict(parse_card, card0[:1270] + b"\x01\xff", REGTEST),
        "name with a tab": verdict(parse_card, card0[:1270] + b"\x01\t", REGTEST),
        "cut before the name length": verdict(parse_card, card0[:1270], REGTEST),
        "no name": isinstance(verdict(parse_card, card0[:1270] + b"\x00", REGTEST), dict),
        "card 255 with a next commitment": verdict(parse_card, card0[:1] + b"\xff" + card0[2:], REGTEST),
        "card 255 without": isinstance(verdict(parse_card, card(a, 255, bytes(32), "Ana"), REGTEST), dict),
        "other network": verdict(parse_card, card0, 0), "one byte too long": verdict(parse_card, card0 + b"a", REGTEST),
        "name with a line break": verdict(parse_card, card0[:1270] + b"\x01\n", REGTEST),
        "no next-card commitment": verdict(parse_card, card0[:1238] + bytes(32) + card0[1270:], REGTEST)}
    thief = Notebook(seeds["C"], REGTEST, 0)
    tests = {"the real card 1": card1,
             "card 1 with another person's key": card(thief, 1, com[2], "Ana", a.mailbox(1)),
             "card 1 with the real key and another person's next commitment": card(a, 1, det("own hash", 32), "Ana"),
             "card 2 instead of card 1": card(a, 2, com[3], "Ana"),
             "the real card 1 with another mailbox": card(a, 1, com[2], "Ana", thief.mailbox(0)),
             "the real card 1 with another name (the one open field, see 7.6)": card(a, 1, com[2], "Eve")}
    v["card_commitment_checks"] = [{"what": k, "card": x.hex(), "opens_the_commitment": opens_commitment(card0, x, REGTEST)}
                             for k, x in tests.items()]

    # Shapes (4.4, 6)
    chg, ret = (1000, a.script(1, 0)), lambda x: (0, op_return(x))
    pay, foreign = (294, sb), (5000, b"\x51\x20" + det("taproot", 32))
    one, two = [[op, CONTINUE]], [[op, CONTINUE], [outpoint(det("x", 32), 0), 0xFFFFFFFD]]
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
        ("no tag", Tx([[op, 0xFFFFFFFD]], [chg, ret(hello)])),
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
        ("payment, change is not P2WPKH", Tx(one, [chg, foreign])), ("self-note", Tx(one, [chg, ret(self_rec)])),
        ("self-note record with a recipient", Tx(one, [pay, chg, ret(self_rec)])),
        ("private note", Tx(one, [pay, chg, *map(ret, split_record(note_rec, 80))])),
        ("private note, count differs from the outputs", Tx(one, [pay, foreign, chg, ret(note_rec)])),
        ("card", Tx(one, [chg, *map(ret, split_record(b"\xff\x01\x03" + card0, 80))])), ("card hash", Tx(one, [chg, ret(b"\xff\x01\x06" + h0)])),
        ("end record cut inside its first three bytes", Tx(one, [foreign, chg, ret(b"\xff"), ret(b"\x01\x07")])),
        ("private note, the same recipient twice", Tx(one, [pay, pay, chg, *map(ret, split_record(
            bytes.fromhex(v["private_notes"][1]["record"]), MAX_OUTPUT_BYTES))])),
        ("end without a payout", Tx(one, [ret(b"\xff\x01\x07")])),
        ("end with an output after it", Tx(two, [foreign, ret(b"\xff\x01\x07"), foreign])),
        ("end", Tx(one, [foreign, ret(b"\xff\x01\x07")])), ("end with an extra byte", Tx(one, [foreign, ret(b"\xff\x01\x07\x00")])),
        ("kind 05, not yet", Tx(one, [pay, chg, ret(b"\xff\x01\x05" + bytes(60))])),
        ("record version 02", Tx(one, [chg, ret(b"\xff\x02\x01" + bytes(60))])), ("marker alone", Tx(one, [chg, ret(b"\xff")]))]
    v["shapes"] = [{"what": n, **tx_json(t), "verdict": classify(t, REGTEST)} for n, t in shapes]

    # A signed chain (9)
    def spend(prev, tag, key, outputs, **kw):
        vout = kw.get("vout", shape(prev)["change"] if shape(prev) else 0)
        return Tx([[outpoint(prev.txid, vout), tag]], outputs).sign(0, key, prev.outputs[vout][0])
    ch = lambda i, sats: (sats, a.script(1, i))  # noqa: E731
    key = lambda i: a.coin_key(1, i)  # noqa: E731
    t0 = spend(funding, START, a.coin_key(0, 1), [ch(0, 99_000), ret(b"\xff\x01\x06" + h0)])
    t1 = spend(t0, CONTINUE, key(0), [pay, ch(1, 98_000), ret(b"Hello Bo")])
    t2 = spend(t1, CONTINUE, key(1), [foreign, ch(2, 92_000)])
    op3 = outpoint(t2.txid, 1)
    rec3, _ = seal_note(a, op3, [(sb, pkb)], inner(h0, [], "Only for Bo"), det("random 3", 32))
    t3 = spend(t2, CONTINUE, key(2), [pay, ch(3, 85_000), *map(ret, split_record(rec3, MAX_OUTPUT_BYTES))])
    t4 = spend(t3, CONTINUE, key(3), [(84_000, foreign[1]), ret(b"\xff\x01\x07")])
    # Another wallet with the same phrase pays a service that asks for a memo
    other = spend(t1, 0xFFFFFFFD, key(1), [(90_000, sb), ret(b"memo"), ch(9, 7_000)])
    after_other = spend(other, CONTINUE, b.coin_key(0, 0), [(80_000, b.script(1, 0)), ret(b"I am Ana")], vout=0)
    invented = spend(t0, CONTINUE, b.coin_key(0, 0), [ch(1, 98_000), ret(b"never written")])
    restart = spend(t1, START, key(1), [ch(2, 97_000), ret(b"new chain")])
    copied = spend(Tx([[bytes(36), 0xFFFFFFFD]], [(50_000, b.script(0, 0))]), START, b.coin_key(0, 0),
                   [(49_000, b.script(1, 0)), ret(b"\xff\x01\x06" + h0)], vout=0)
    # B writes a tagged transaction whose change is an address of A; A starts a chain with that coin
    b_fund = Tx([[bytes(36), 0xFFFFFFFD]], [(50_000, b.script(0, 0))])
    b_card = spend(b_fund, START, b.coin_key(0, 0), [(49_000, a.script(0, 5)), ret(b"\xff\x01\x06" + det("card of B", 32))],
                   vout=0)
    a_start = spend(b_card, START, a.coin_key(0, 5), [ch(20, 48_000), ret(b"by A")])
    # B continues from the 294 sats it received, not from its own change
    b_received = spend(t1, CONTINUE, b.coin_key(0, 0), [(290, b.script(1, 0)), ret(b"by B")], vout=0)
    # A valid SIGHASH_NONE signature (outputs open to change), and a SIGHASH_ALL one with another last byte
    none, relabelled = (spend(t0, CONTINUE, key(0), [ch(1, 98_000), ret(b"outputs not signed")]) for _ in range(2))
    pre = none.preimage(0, t0.outputs[0][1], t0.outputs[0][0])
    pre = pre[:36] + bytes(32) + pre[68:-40] + bytes(32) + none.locktime.to_bytes(4, "little") + struct.pack("<I", 2)
    none.inputs[0][2][0] = ecdsa_sign(key(0), sha256(sha256(pre))) + b"\x02"
    relabelled.inputs[0][2][0] = relabelled.inputs[0][2][0][:-1] + b"\x02"
    # Card 1 replaces card 0 on the chain, kind 03
    t2c = spend(t1, CONTINUE, key(1), [ch(2, 95_000), *map(ret, split_record(b"\xff\x01\x03" + card1, 80))])
    t3c = spend(t2c, CONTINUE, key(2), [ch(3, 94_000), ret(b"after card 1")])
    # Steps a server might make up: outputs changed after signing; another key, but signed for the right coin
    changed = spend(t0, CONTINUE, key(0), [ch(1, 98_000), ret(b"signed")])
    changed.outputs[1] = ret(b"changed")
    other_key = Tx([[outpoint(t0.txid, 0), CONTINUE]], [ch(1, 98_000), ret(b"other key")])
    other_key.inputs[0][2] = [ecdsa_sign(b.coin_key(0, 0), other_key.digest(0, a.script(1, 0), t0.outputs[0][0])) + b"\x01",
                              ec_public(b.coin_key(0, 0))]
    fake_break = Tx([[outpoint(t0.txid, 0), 0xFFFFFFFD]], [ch(1, 98_000)])
    fake_t0 = Tx([[origin, START]], t0.outputs)
    second_input = Tx([[outpoint(t4.txid, 0), CONTINUE], [outpoint(t0.txid, 0), 0xFFFFFFFD]], [ch(1, 98_000), ret(b"x")])
    second_signed = Tx([[outpoint(t4.txid, 0), CONTINUE], [outpoint(t0.txid, 0), 0xFFFFFFFD]],
                       [ch(1, 98_000), ret(b"x")]).sign(1, key(0), t0.outputs[0][0])
    after_end = Tx([[outpoint(t4.txid, 0), CONTINUE]], [ch(6, 1000), ret(b"after the end")])
    chain = [funding, t0, t1, t2, t3, t4]
    v["chain"] = {
        "card": "card.card", "origin": origin.hex(),
        "transactions": {n: t.raw().hex() for n, t in (
            ("funding", funding), ("t0 card hash", t0), ("t1 public note", t1), ("t2 payment", t2), ("t3 private note", t3),
            ("t4 end", t4), ("other wallet spends t1", other), ("payee continues", after_other),
            ("invented step after t0", invented), ("t1 change spent with START", restart), ("card hash copied", copied), ("B gives its change to A", b_card),
            ("A starts with that coin", a_start), ("B continues from a received output", b_received),
            ("t2 card 1, kind 03", t2c), ("t3 after card 1", t3c), ("outputs changed after signing", changed),
            ("signed by another key", other_key), ("made-up spend without a tag", fake_break), ("t0 without a signature", fake_t0),
            ("change spent as second input", second_input), ("the same, signed", second_signed), ("spends an output of the end", after_end),
            ("signed with SIGHASH_NONE", none), ("last signature byte changed", relabelled))},
        "walks": [{"what": n, "verdict": walk(View(txs, conf), card0, origin, start.txid, end.txid, lim)}
                  for n, txs, conf, start, end, lim in (
                      ("t3, all confirmed", chain, chain, t0, t3, 200), ("t0 itself", chain, chain, t0, t0, 200),
                      ("t3 not confirmed", chain, chain[:4], t0, t3, 200), ("limit of 2 steps", chain, chain, t0, t3, 2),
                      ("past the end record", chain, chain, t0, funding, 200),
                      ("payee of another wallet's spend", [funding, t0, t1, other, after_other],
                       [funding, t0, t1, other, after_other], t0, after_other, 200),
                      ("step invented by a server", [funding, t0, invented], [funding, t0, invented], t0, invented, 200),
                      ("signed with SIGHASH_NONE", [funding, t0, none], [funding, t0, none], t0, none, 200),
                      ("last signature byte changed", [funding, t0, relabelled], [funding, t0, relabelled], t0, relabelled, 200),
                      ("new chain on the same coin", [funding, t0, t1, restart], [funding, t0, t1, restart], t0, restart, 200),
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
                           ("made-up spend without a tag", [funding, t0, fake_break], card0, origin, t0, fake_break),
                           ("t0 without a signature", [funding, fake_t0], card0, origin, fake_t0, fake_t0),
                           ("change spent as second input, not signed", [funding, t0, second_input], card0, origin, t0, second_input),
                           ("change spent as second input, signed", [funding, t0, second_signed], card0, origin, t0, second_signed),
                           ("carrier has no tag", [t1, other], card0, outpoint(t1.txid, 1), other, other))],
        "backward": [{"what": n, "result": res, "card_txid": x.hex() if x else None} for n, (res, x) in (
            ("from t3", card_before(View(chain, chain), t3.txid)),
            ("from t3, 2 steps", card_before(View(chain, chain), t3.txid, 2)),
            ("A's first note on a coin from B", card_before(View([b_fund, b_card, a_start], []), a_start.txid)),
            ("spends an output of the end", card_before(View([*chain, after_end], []), after_end.txid)),
            ("previous transaction missing", card_before(View([t1], []), t1.txid)),
            ("B's note on a received output", card_before(View([funding, t0, t1, b_received], []), b_received.txid)))]}
    # Replacing a card (7.6). t1 is followed by one of these.
    def on_chain(prev, i, rec):
        return spend(prev, CONTINUE, key(i), [ch(i + 1, prev.outputs[shape(prev)["change"]][0] - 4000),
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
    c_fund = Tx([[bytes(36), 0xFFFFFFFD]], [(50_000, thief.script(0, 1))])
    elsewhere = spend(c_fund, START, thief.coin_key(0, 1), [(49_000, thief.script(1, 0)),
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
            ("card 1 on another notebook's chain", [c_fund, elsewhere], True, (card1, elsewhere.inputs[0][0], elsewhere.txid))]
    v["card_replacement"] = {"contact": {"card": "card.card", "origin": origin.hex(), "carrier": t0.txid.hex(),
                                         "name": contact["name"]},
                             "chain_before": [t.raw().hex() for t in base], "rows": []}
    for n, more, conf, new in rows:
        result, after = replace_card(View(base + more, base + (more if conf else [])), contact, new, REGTEST)
        v["card_replacement"]["rows"].append({
            "what": n, "transactions": [t.raw().hex() for t in more], "confirmed": conf, "card": new[0].hex(),
            "origin": new[1].hex(), "carrier": new[2].hex(), "result": result, "contact_has_the_new_card": after["card"] == new,
            "contact_name": after["name"]})

    # What the owner's app decides from the chain (3.3, 4.2, 7.6)
    fund2 = Tx([[bytes(32) + struct.pack("<I", 1), 0xFFFFFFFD]], [(60_000, a.script(0, 3))])
    card2 = card(a, 2, com[3], "Ana")
    again = spend(fund2, START, a.coin_key(0, 3), [
        ch(5, 59_000), ret(b"\xff\x01\x06" + card_hash(card2, outpoint(fund2.txid, 0)))], vout=0)
    mine = {a.script(k, i) for k in (0, 1) for i in range(21)}
    view = View([funding, t0, t1, real, fund2, again, copied, b_fund, b_card, a_start, t4, t3, t2], [])
    names = {funding.txid: "funding", t0.txid: "t0", real.txid: "card 1", again.txid: "card 2 in a second chain"}
    v["own_card_records"] = {"transactions": [t.raw().hex() for t in (funding, t0, t1, real, fund2, again, copied)],
                             "counted": [names.get(t.txid, "not own") for t in own_card_records(view, mine, REGTEST)],
                             "not_written_by_this_app": [names.get(t.txid, "not own") for t in not_written_here(
                                 view, mine, REGTEST, {h0, card_hash(card2, outpoint(fund2.txid, 0))})]}
    v["tag_for_the_next_note"] = [{"what": n, "spends": o.hex(), "tag": tag_for(view, mine, o)} for n, o in (
        ("a top-up", outpoint(funding.txid, 0)), ("the change of the previous own note", outpoint(t0.txid, 0)),
        ("change of another notebook's tagged transaction, paid to me", outpoint(b_card.txid, 0)),
        ("an output of the end record", outpoint(t4.txid, 0)), ("previous transaction unknown", bytes(36)))]

    # Notes to A after a restore that found three card records (3.3)
    count = len(own_card_records(view, mine, REGTEST))
    v["received_after_restore"] = {"notebook": "keys[0]", "first_input": op.hex(), "own_card_records": count, "notes": []}
    for g in (0, 2, 255):
        box = b"\x00\x14" + a.mailbox(g)
        rec, _ = seal_note(b, op, [(box, xwing_public(a.card_seed(g)))], inner(bytes(32), [], f"to card {g}"), det("restore", 32))
        got = verdict(open_received, a, count, op, [box], rec, box)
        v["received_after_restore"]["notes"].append({
            "sealed_to_card": g, "mailbox_script": box.hex(), "record": rec.hex(),
            "opened_with_card": got if isinstance(got, str) else got[0], "text": None if isinstance(got, str) else got[1]["text"]})

    view = View(chain, chain)
    assert verdict(open_note, REGTEST, op3, [sb], b"".join(shape(t3)["payloads"]), mine=(sb, [b.card_seed(0)]))["text"] == \
        "Only for Bo" and view.txs[t3.txid] is t3
    file = b"GFC1" + card0 + origin + t0.txid
    v["card_shared"] = {"card_file": file.hex(),
                        "card_link": "graffito:card/f/" + base64.urlsafe_b64encode(file).decode().rstrip("="),
                        "pointer_for_txid": t0.txid.hex(),
                        "pointer": "graffito:card/" + bech32m("gcard", bytes([REGTEST]) + t0.txid)}
    v["sizes"] = costs()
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

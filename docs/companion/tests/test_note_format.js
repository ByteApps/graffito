#!/usr/bin/env node
// note-format.js against docs/note-format-vectors.json (what needs no key),
// plus the ways a server can lie. No network, no browser.
// Run: node tests/test_note_format.js
"use strict";
const assert = require("assert/strict");
const fs = require("fs");
const path = require("path");
const vm = require("vm");
const NF = require("../note-format.js");

const V = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "..", "note-format-vectors.json"), "utf8"));
const REGTEST = NF.NETWORKS.regtest;
const bytes = (h) => Uint8Array.from(Buffer.from(h, "hex"));
const hex = (b) => Buffer.from(b).toString("hex");
const utf8 = (s) => Buffer.from(s, "utf8").toString("hex");
const display = (internal) => hex(bytes(internal).slice(0, 32).reverse());

let checks = 0;
function eq(actual, expected, what) {
  assert.deepEqual(actual, expected, what);
  checks++;
}

// A data script for a payload, as 4.3 writes it.
function opReturn(payload) {
  const n = payload.length / 2;
  const le = (v, k) => hex(Uint8Array.from({ length: k }, (_, i) => (v >>> (8 * i)) & 255));
  const push = n <= 75 ? le(n, 1) : n <= 255 ? "4c" + le(n, 1) : n <= 65535 ? "4d" + le(n, 2) : "4e" + le(n, 4);
  return "6a" + push + payload;
}
const CHANGE = { value: 1000, scriptpubkey: "0014" + "11".repeat(20) };
const PAY = (i) => ({ value: 294, scriptpubkey: "0014" + i.toString(16).padStart(40, "0") });
const vin = (n = 1) => Array.from({ length: n }, (_, i) => ({ txid: "22".repeat(32), vout: i }));
const data = (payload) => ({ value: 0, scriptpubkey: opReturn(payload) });
function shaped(record, recipients) {
  const out = [];
  for (let i = 0; i < recipients; i++) out.push(PAY(i));
  out.push(CHANGE);
  for (let i = 0; i < record.length; i += 160) out.push(data(record.slice(i, i + 160)));
  return NF.classify({ vin: vin(), vout: out }, REGTEST);
}
const verdict = (tx) => NF.classify(tx, REGTEST).verdict;

async function main() {
  /* ---------------------------------------------------------- hashes */
  const crypto = require("crypto");
  for (const n of [0, 1, 55, 56, 63, 64, 65, 1000]) {
    const d = crypto.randomBytes(n);
    eq(hex(NF.sha256(d)), crypto.createHash("sha256").update(d).digest("hex"), "sha256 " + n);
  }
  eq(hex(NF.ripemd160(Buffer.from("abc"))), "8eb208f7e05d987a9b044a8e98c6b087f15a0bfc", "ripemd160 abc");
  // The RIPEMD-160 paper's own vector for a long input (two blocks).
  eq(hex(NF.ripemd160(Buffer.from("1234567890".repeat(8)))), "9b752e45573d4b39f4dbd3323cab82bf63326bfb", "ripemd160 long");

  /* ------------------------------------------------------------ text */
  for (const r of V.text_accepted) eq(NF.readText(bytes(r.utf8)) !== null, r.ok, r.utf8);
  for (const r of V.text_accepted) eq(utf8(NF.readText(bytes(r.utf8))), r.utf8, "bytes kept " + r.utf8);
  for (const r of V.text_refused) eq(NF.readText(bytes(r.bytes)) !== null, r.ok, r.why);
  // The writer's cuts, read back: each piece is valid alone and they join.
  for (const r of V.split_text) {
    const info = NF.classify({ vin: vin(), vout: [CHANGE, ...r.outputs.map(data)] }, REGTEST);
    eq([info.verdict, info.text], ["public-note", r.text], r.what);
  }
  for (const r of V.op_return_scripts) {
    const script = bytes(r.script_prefix + "00".repeat(r.payload_bytes));
    eq(NF.readPush(script).length, r.payload_bytes, "push of " + r.payload_bytes);
    eq(NF.readPush(script.subarray(0, script.length - 1)), null, "cut push " + r.payload_bytes);
  }

  /* ---------------------------------------------------------- shapes */
  for (const r of V.shapes) {
    const tx = { vin: vin(r.inputs), vout: r.outputs.map((o) => ({ value: o.sats, scriptpubkey: o.script })) };
    eq(verdict(tx), r.verdict, r.what);
  }

  /* ---------------------------------------------------------- limits */
  const card0 = V.card.card;
  const note = (recipients, count, extra = 74 + 32) =>
    shaped("ff0102" + hex([count]) + "00".repeat(count * 1168 + extra), recipients).verdict;
  const pw = (t, m, p, kind = "81") => shaped("ff01" + kind + "00".repeat(16) + hex([t, m, p]) + "00".repeat(41), 0).verdict;
  const zeros = (head, n, recipients = 0) => shaped(head + "00".repeat(n), recipients).verdict;
  const limits = {
    "private note record of zero bytes, 64 recipients": () => note(64, 64),
    "65 recipients": () => note(65, 65),
    "count 0": () => note(1, 0),
    "1 recipient, one byte short": () => note(1, 1, 73 + 32),
    "text of 100,000 letters": () => shaped("78".repeat(100000), 0).verdict,
    "text of 100,001 letters": () => shaped("78".repeat(100001), 0).verdict,
    "password block, t 1, m 10, p 1": () => pw(1, 10, 1),
    "t 16, m 18": () => pw(16, 18, 1),
    "t 0": () => pw(0, 16, 1),
    "t 17": () => pw(17, 16, 1),
    "m 9": () => pw(3, 9, 1),
    "m 19": () => pw(3, 19, 1),
    "p 0": () => pw(3, 16, 0),
    "p 2": () => pw(3, 16, 2),
    "kind 81 without a full password block": () => zeros("ff0181", 5),
    "kind 83": () => pw(3, 16, 1, "83"),
    "self-note record of 43 bytes": () => zeros("ff0101", 40),
    "self-note record of 44 bytes": () => zeros("ff0101", 41),
    "card hash of 34 bytes": () => zeros("ff0106", 31),
    "card pointer without text": () => zeros("ff0104", 32),
    "card hash with a recipient": () => zeros("ff0106", 32, 1),
    "card with a recipient": () => shaped("ff0103" + card0, 1).verdict,
  };
  eq(Object.keys(limits).sort(), Object.keys(V.limits).sort(), "every limit is built");
  for (const [name, expected] of Object.entries(V.limits)) eq(limits[name](), expected, name);

  /* --------------------------------------------- sealed records, unopened */
  for (const r of V.self_notes) eq(shaped(r.record, 0).verdict, "private-self-note", "self note");
  for (const r of V.private_notes) {
    const info = shaped(r.record, r.recipients.length);
    eq([info.verdict, info.recipients, info.size, info.password],
      ["private-note", r.recipients.length, r.record.length / 2, r.password !== null], r.what);
    eq(info.text, undefined, "nothing of a private note is read");
  }
  for (const r of V.pair_notes.notes) {
    if (r.record) eq([shaped(r.record, 1).verdict, shaped(r.record, 1).earlierKey], ["private-note", true], r.what);
  }

  // A record behind a text has its exact length: one byte more or less.
  for (const kind of ["ff0104", "ff0106"]) {
    for (const [n, expected] of [[31, "cannot-read"], [32, "public-note"], [33, "cannot-read"]]) {
      const tx = { vin: vin(), vout: [CHANGE, data(utf8("hi")), data(kind + "00".repeat(n))] };
      eq(verdict(tx), expected, `${kind} with ${n} bytes`);
    }
  }

  // A reader does not refuse a payload over 80 bytes (4.5).
  const long = NF.classify({ vin: vin(), vout: [CHANGE, data("78".repeat(200))] }, REGTEST);
  eq([long.verdict, long.text.length], ["public-note", 200], "one output of 200 bytes");

  /* ----------------------------------------------------------- cards */
  for (const r of V.x25519_keys_refused) eq(NF.x25519KeyOk(bytes(r.key)), r.ok, r.why);
  const card = bytes(card0);
  const at = (from, patch, rest) => {
    const out = [...card.subarray(0, from), ...patch];
    return Uint8Array.from(rest === undefined ? [...out, ...card.subarray(from + patch.length)] : [...out, ...rest]);
  };
  const [RECEIVE, PROOF, NEXT, NAME] = [22, 1238, 1270, 1302];
  const coefficient = ((card[22] | (card[23] << 8) | (card[24] << 16)) & ~0xfff) | 3329;
  const low = bytes(V.x25519_keys_refused.find((r) => r.why === "order 8, first").key);
  const card255 = at(1, [255]);
  card255.fill(0, NEXT, NAME);
  const big = (2n ** 255n - 10n).toString(16).match(/../g).reverse().map((h) => parseInt(h, 16));
  const cardChecks = {
    "card 0": [card],
    "ML-KEM coefficient 3329": [at(RECEIVE, [coefficient & 255, (coefficient >> 8) & 255, (coefficient >> 16) & 255])],
    "low-order X25519 key": [at(RECEIVE + 1184, low)],
    "low-order proof key": [at(PROOF, new Array(32).fill(0))],
    "proof key p+9": [at(PROOF, big)],
    "with the promise": [at(NAME, [card[NAME] | 0x80])],
    "name length byte 40": [at(NAME, [0x40], new Array(64).fill(97))],
    "name of 33 bytes": [at(NAME, [0x21], new Array(33).fill(97))],
    "name not UTF-8": [at(NAME, [1], [0xff])],
    "name with a tab": [at(NAME, [1], [9])],
    "cut before the name length": [card.subarray(0, NAME)],
    "no name": [at(NAME, [0], [])],
    "card 255 with a next commitment": [at(1, [255])],
    "card 255 without": [card255],
    "other network": [card, 0],
    "one byte too long": [Uint8Array.from([...card, 97])],
    "name with a line break": [at(NAME, [1], [10])],
    "no next-card commitment": [at(NEXT, new Array(32).fill(0))],
  };
  eq(Object.keys(cardChecks).sort(), Object.keys(V.card_checks).sort(), "every card check is built");
  for (const [name, expected] of Object.entries(V.card_checks)) {
    const [c, net] = cardChecks[name];
    eq(NF.readCard(c, net === undefined ? REGTEST : net) ? true : "cannot-read", expected, name);
  }
  eq(hex(NF.cardHash(card, bytes(V.card.origin))), V.card.card_hash, "card hash");

  for (const r of V.card_records_that_count.rows) {
    eq(verdict(NF.parseTx(r.transaction)), r.verdict, r.what);
  }

  /* ----------------------------------------------------------- walks */
  const C = V.chain;
  const T = {};
  for (const [name, raw] of Object.entries(C.transactions)) T[name] = { raw, ...NF.parseTx(raw) };
  const t = (...names) => names.map((n) => (assert.ok(T[n], n), T[n]));
  const source = (txs, confirmed) => ({
    rawTx: async (id) => (txs.find((x) => x.txid === id) || { raw: null }).raw,
    status: async (id) => {
      const height = confirmed.findIndex((x) => x.txid === id);
      return height < 0 ? { confirmed: false } : { confirmed: true, height };
    },
    spenders: async (id, vout) => txs.filter((x) => x.vin.some((i) => i.txid === id && i.vout === vout)).map((x) => x.txid),
  });
  const card1 = bytes(V.card_commitment_checks[0].card);
  const origin = bytes(C.origin);

  const [funding, t0, t1, t2, t3, t4] = t("funding", "t0 card hash", "t1 public note", "t2 payment", "t3 private note", "t4 end");
  eq(t1.vin[0].txid, t0.txid, "t1 spends t0, by the computed id");
  const chain = [funding, t0, t1, t2, t3, t4];
  const start = [funding, t0, t1];
  const [plain, other, swap, binary, unknown, invented, none, relabelled, toSelf, restart, secondSigned, copied] = t(
    "another wallet pays B, no data", "another wallet pays B, memo between the outputs", "another wallet pays B, memo last",
    "another wallet pays B, memo of bytes last", "t2 of an unknown kind", "invented step after t0", "signed with SIGHASH_NONE",
    "last signature byte changed", "t1 change paid to A itself, no data", "A writes after that", "the same, signed",
    "card hash copied");
  const [end2, afterPlain, afterOther, afterSwap, afterBinary, secondInput, fakeBreak] = t(
    "t4 end, then another data output", "B after that", "B after this memo", "B after the memo in last place",
    "B after the memo of bytes", "change spent as second input", "made-up spend without data");
  const same = (txs, from, to) => [txs, txs, from, to];
  const after = (...txs) => same([...start, ...txs], t0, txs[txs.length - 1]);
  // [transactions, confirmed (in block order), from, to, limit]
  const walks = {
    "t3, all confirmed": [chain, chain, t0, t3],
    "t0 itself": [chain, chain, t0, t0],
    "t3 not confirmed": [chain, chain.slice(0, 4), t0, t3],
    "limit of 2 steps": [chain, chain, t0, t3, 2],
    "past the end record": [chain, chain, t0, funding],
    "t4, the end record": [chain, chain, t0, t4],
    "past an end record with another data output behind it": same([...chain.slice(0, -1), end2], t0, funding),
    "behind a step of an unknown kind": after(unknown),
    "payee of another wallet, no data": after(plain, afterPlain),
    "payee of another wallet, memo between the outputs": after(other, afterOther),
    "payee of another wallet, memo of bytes last": after(binary, afterBinary),
    "the memo of another wallet, in last place (known limit, 1.3)": after(swap),
    "the payee behind that memo (known limit, 1.3)": after(swap, afterSwap),
    "step invented by a server": same([funding, t0, invented], t0, invented),
    "signed with SIGHASH_NONE": same([funding, t0, none], t0, none),
    "last signature byte changed": same([funding, t0, relabelled], t0, relabelled),
    "new chain after a payment to oneself": same([...start, toSelf, restart], t0, restart),
    "signed spend as second input, not confirmed": [[funding, t0, secondSigned], [funding, t0], t0, t1],
    "another wallet's spend, not confirmed": [[...start, other], start, t0, t3],
    "another wallet's spend, not confirmed, beside the confirmed step":
      [[...start, other, t2, t3], [...start, t2, t3], t0, t3],
    "unsigned spends said to be confirmed, beside the real step": same([funding, t0, secondInput, fakeBreak, t1], t0, t1),
    "two signed spends of one change, both said to be confirmed, the step first": same([...start, t2, other], t0, t2),
    "two signed spends of one change, both said to be confirmed, the break first": same([...start, other, t2], t0, t2),
    "hash record copied into another chain": same([funding, copied], copied, copied),
  };
  // What the page's words are for the reader's, and where it cannot agree.
  const word = (v) => (v === "proven" ? "server-says" : v);
  const differs = {
    // The server contradicts itself: the Rust reader says so too.
    "two signed spends of one change, both said to be confirmed, the step first": "source-contradicts",
    "two signed spends of one change, both said to be confirmed, the break first": "source-contradicts",
    // Only the signature shows it, and no signature is verified here.
    "outputs changed after signing": "server-says",
  };
  eq(Object.keys(walks).sort(), C.walks.map((w) => w.what).sort(), "every walk is built");
  for (const w of C.walks) {
    const [txs, confirmed, from, to, steps] = walks[w.what];
    const got = await NF.follow(source(txs, confirmed), from.txid,
      { network: REGTEST, target: to.txid, card, origin, steps });
    eq(got.end, differs[w.what] || word(w.verdict), w.what);
  }

  const [t2c, t3c, changed, otherKey, fakeT0, bCard, aDirect, aSelf, aClean, aSecond, bNote, aBox] = t(
    "t2 card 1, kind 03", "t3 after card 1", "outputs changed after signing", "signed by another key", "t0 without a signature",
    "B gives its change to A", "A writes with that coin at once", "A pays that coin to itself",
    "A writes after paying itself", "A writes with that coin as second input", "B writes to A",
    "A writes with the coin of B's note, which 4.6 forbids");
  // [transactions, card, origin, from, to]. card null: the vectors hold only the
  // hash of B's card, so these start at its carrier without the card check.
  const t1Change = bytes(hex(bytes(t1.txid).reverse()) + "01000000");
  const more = {
    "card 1 lies on the chain of card 0": [[...start, t2c], card, origin, t0, t2c],
    "from card 1, kind 03": [[t1, t2c, t3c], card1, t1Change, t2c, t3c],
    "card 1 with another origin": [[t1, t2c, t3c], card1, origin, t2c, t3c],
    "another name in the card": [chain, Uint8Array.from([...card.subarray(0, -1), 98]), origin, t0, t3],
    "the carrier is missing": [[funding], card, origin, t0, t3],
    "the coin of the carrier is missing": [chain.slice(1), card, origin, t0, t3],
    "the spender is missing": [[funding, t0], card, origin, t0, t3],
    "outputs changed after signing": [[funding, t0, changed], card, origin, t0, changed],
    "signed by another key": [[funding, t0, otherKey], card, origin, t0, otherKey],
    "made-up spend without data": [[funding, t0, fakeBreak], card, origin, t0, fakeBreak],
    "t0 without a signature": [[funding, fakeT0], card, origin, fakeT0, fakeT0],
    "change spent as second input, not signed": [[funding, t0, secondInput], card, origin, t0, secondInput],
    "change spent as second input, signed": [[funding, t0, secondSigned], card, origin, t0, secondSigned],
    "carrier is no step": [[t1, other], card, t1Change, other, other],
  };
  // B's funding transaction is not among the stored ones: it is rebuilt from the
  // vectors' two_open_chains, which hold the same one.
  const bRaw = V.two_open_chains.transactions.b_fund;
  const bf = { raw: bRaw, ...NF.parseTx(bRaw) };
  eq(bf.txid, bCard.vin[0].txid, "B's funding transaction");
  Object.assign(more, {
    "from B's card: A's note on B's change, if A breaks the writer's rule": [[bf, bCard, aDirect], null, null, bCard, aDirect],
    "from B's card: A paid that coin to itself first": [[bf, bCard, aSelf, aClean], null, null, bCard, aClean],
    "from B's card: A took that coin as second input": [[funding, bf, bCard, aSecond], null, null, bCard, aSecond],
    "from B's card: A's note on the coin of B's note, which 4.6 forbids": [[bf, bNote, aBox], null, null, bNote, aBox],
  });
  eq(Object.keys(more).sort(), C.more_walks.map((w) => w.what).sort(), "every further walk is built");
  for (const w of C.more_walks) {
    const [txs, c, o, from, to] = more[w.what];
    const got = await NF.follow(source(txs, txs), from.txid, { network: REGTEST, target: to.txid, card: c, origin: o });
    eq(got.end, differs[w.what] || word(w.verdict), w.what);
  }
  // Not here: chain.backward (9.4) is a hint for an app; the pages do not walk back.

  for (const r of V.oversized_step) {
    const raw = r.raw_start + r.fill.repeat(r.fill_count) + r.raw_end;
    const big = { raw, ...NF.parseTx(raw) };
    eq(big.txid, display(r.txid), "id of " + r.what);
    eq(verdict(big), r.verdict, r.what);
    const next = { raw: r.next_transaction, ...NF.parseTx(r.next_transaction) };
    const txs = [funding, t0, t1, big, next];
    const got = await NF.follow(source(txs, txs), t0.txid, { network: REGTEST, target: next.txid, card, origin });
    eq(got.end, word(r.walk_to_the_next_transaction), "walk past " + r.what);
  }

  /* ------------------------------------------- what a page does itself */
  const follow = (src, from = t0) => NF.follow(src, from.txid, { network: REGTEST });
  let got = await follow(source(chain, chain));
  eq([got.end, got.steps.map((s) => s.info.verdict)],
    ["chain-ended", ["card-hash", "public-note", "payment-that-keeps-the-chain", "private-note", "end"]], "the whole chain");
  eq((await follow(source([funding, t0, t1], [funding, t0, t1]))).end, "server-says", "the newest step");
  eq((await follow(source([funding, t0], []))).end, "waiting-for-confirmation", "unconfirmed start");
  const silent = source(chain, chain);
  silent.spenders = async () => { throw new Error("no outspend"); };
  got = await follow(silent);
  eq([got.end, got.why], ["not-checked", "no-answer"], "no answer");
  const last = " This page does not check signatures or blocks.";
  eq(NF.walkSentence(got), "The server did not answer." + last, "words: no answer");
  eq(NF.walkRetry(got), true, "no answer can be tried again");
  got = await NF.follow(source(chain, chain), t0.txid, { network: REGTEST, steps: 2 });
  eq([got.end, got.why, got.limit], ["not-checked", "limit", 2], "the step limit");
  eq(NF.walkSentence({ end: "not-checked", why: "limit", limit: 200 }), "Stopped after 200 steps." + last, "words: limit");
  eq(NF.walkRetry(got), true, "the limit keeps the button");
  const crowd = source(chain, chain);
  crowd.spenders = async () => Array.from({ length: 101 }, (_, i) => i.toString(16).padStart(64, "0"));
  got = await follow(crowd);
  eq([got.end, got.why], ["not-checked", "spenders"], "too many spenders");
  eq(NF.walkSentence(got), "Stopped: the server's answer was too long to check." + last, "words: spenders");
  for (const [end, words] of [["server-says", "As the server says, this is the latest step so far."],
    ["chain-broken", "As the server says, the notebook does not continue past here."]]) {
    eq(NF.walkSentence({ end }), words + last, end);
    eq(NF.walkRetry({ end }), false, "no second try: " + end);
  }
  eq(NF.sentence(NF.classify(t2, REGTEST)), "A payment from this notebook, with no note in it.", "words: payment");
  eq(NF.sentence({ verdict: "private-self-note", recipients: 0, size: 90 }), "Private note to self, 90 bytes.", "words: to self");
  eq([NF.countsLine(5, 1), NF.countsLine(1, 2), NF.countsLine(0, 0), NF.countsLine(2, null)],
    ["5 notes · 1 payment without a note, not shown", "1 note · 2 payments without a note, not shown", "0 notes", "2 notes"],
    "the counts line");

  /* ----------------------------------------------- an address in a link */
  // The examples of BIP-173 and BIP-350.
  const P2WPKH = "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4";
  const script = "0014751e76e8199196d454941c45d1b3a323f1433bd6";
  eq(NF.addressScript(P2WPKH, 0), script, "bech32");
  eq(NF.addressScript(P2WPKH.toUpperCase(), 0), script, "upper case");
  eq(NF.addressScript("bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0", 0),
    "512079be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798", "bech32m");
  for (const [bad, network] of [[P2WPKH, 1], [P2WPKH.slice(0, -1) + "5", 0], ["B" + P2WPKH.slice(1), 0], ["me", 0]]) {
    eq(NF.addressScript(bad, network), null, "no script: " + bad);
  }
  const paying = { vout: [{ value: 1, scriptpubkey: script }] };
  const server = (from, to) => ({ vin: [{ prevout: { scriptpubkey_address: from } }], vout: [{ scriptpubkey_address: to }] });
  eq(NF.atAddress(paying, server("x", null), P2WPKH, 0), true, "pays, by the bytes");
  eq(NF.atAddress({ vout: [CHANGE] }, server("x", P2WPKH), P2WPKH, 0), false, "the server's word for an output is not taken");
  eq(NF.atAddress({ vout: [CHANGE] }, server(P2WPKH, null), P2WPKH, 0), true, "spends from it");
  eq(NF.atAddress({ vout: [CHANGE] }, server(P2WPKH, null), P2WPKH.toUpperCase(), 0), true, "spends from it, written in capitals");
  eq(NF.atAddress({ vout: [CHANGE] }, server("x", "1Legacy"), "1Legacy", 0), true, "no segwit address: the server's outputs");
  eq(NF.atAddress({ vout: [CHANGE] }, server("x", "y"), "1Legacy", 0), false, "somebody else's");


  /* ----------------------------------------------- a server that lies */
  // Another transaction under the id that was asked for, the first time it is
  // asked. Both are real, signed transactions that the server has.
  const swapped = (asked, given) => {
    const s = source([...chain, plain, other, toSelf], chain);
    const real = s.rawTx;
    let done = false;
    // Like esplora, it names one spender: the real one.
    s.spenders = source(chain, chain).spenders;
    s.rawTx = (id) => {
      if (id !== asked.txid || done) return real(id);
      done = true;
      return given.raw;
    };
    return s;
  };
  got = await follow(swapped(t0, t1));
  eq([got.end, got.steps.length], ["not-proven", 0], "another start");
  eq((await follow(swapped(funding, t4))).end, "not-proven", "another coin");
  for (const given of [plain, other, toSelf]) {
    got = await follow(swapped(t2, given));
    eq([got.end, got.steps.length], ["not-proven", 2], "another spender");
  }
  // The same spender under a second name is not a second spender.
  const alias = source([...chain, { ...t2, txid: "33".repeat(32) }], chain);
  eq((await follow(alias)).end, "chain-ended", "a name that the bytes do not hash to");
  // A loop: the server names an earlier step as the spender.
  const loop = source(chain, chain);
  loop.spenders = async (id) => [id === t0.txid ? t1.txid : t0.txid];
  got = await follow(loop);
  eq([got.end, got.steps.length], ["not-proven", 2], "a loop");
  // A signed transaction that the server names for a coin it does not spend:
  // t1 with its input pointed at output 1 of t0.
  assert.equal(t1.raw.slice(78, 80), "00");
  const elsewhere = t1.raw.slice(0, 78) + "01" + t1.raw.slice(80);
  const wrong = { raw: elsewhere, ...NF.parseTx(elsewhere) };
  const named = source([funding, t0, wrong], [funding, t0, wrong]);
  named.spenders = async () => [wrong.txid];
  got = await follow(named);
  eq([got.end, got.steps.length], ["not-proven", 1], "a spender of another output");
  // The look-up of one transaction holds the bytes against the id.
  eq((await NF.fetched(source(chain, chain), t1.txid)).txid, t1.txid, "look-up");
  eq(await NF.fetched({ rawTx: async () => t2.raw }, t1.txid), null, "look-up given another");
  eq(await NF.fetched({ rawTx: async () => "zz" }, t1.txid), null, "look-up given no transaction");

  // The promise rows (7.8): their walk, from the card the contact holds.
  for (const r of V.promise) {
    const txs = r.transactions.map((raw) => ({ raw, ...NF.parseTx(raw) }));
    const held = bytes(r.card_before);
    const from = txs[1];
    const at = bytes(from.vin[0].txid).reverse();
    const out = await NF.follow(source(txs, txs), from.txid, {
      network: REGTEST, target: txs[txs.length - 1].txid, card: held,
      origin: Uint8Array.from([...at, from.vin[0].vout, 0, 0, 0]),
    });
    eq(out.end, word(r.walk), r.what);
  }

  // A block below that of the step it spends.
  eq((await follow(source(chain, [funding, t1, t0]))).end, "source-contradicts", "heights");

  // The esplora endpoints: the answer's shape is checked.
  const answers = {
    [`/tx/${t0.txid}`]: { txid: t0.txid, status: { confirmed: true, block_height: 5 } },
    [`/tx/${t1.txid}`]: { txid: t2.txid, status: { confirmed: true, block_height: 5 } },
    [`/tx/${t0.txid}/outspend/0`]: { spent: true, txid: t1.txid },
    [`/tx/${t1.txid}/outspend/1`]: { spent: false },
    [`/tx/${t2.txid}/outspend/1`]: { txid: t2.txid },
  };
  const es = NF.esploraSource("", async (url) => ({
    ok: url in answers, status: url in answers ? 200 : 404, text: async () => JSON.stringify(answers[url]),
  }));
  eq(await es.status(t0.txid), { confirmed: true, height: 5 }, "status");
  await assert.rejects(es.status(t1.txid)); checks++;
  eq(await es.spenders(t0.txid, 0), [t1.txid], "spent");
  eq(await es.spenders(t1.txid, 1), [], "unspent");
  await assert.rejects(es.spenders(t2.txid, 1)); checks++;
  await assert.rejects(es.spenders(t3.txid, 1)); checks++;
  eq(await es.rawTx(t3.txid), null, "not there");

  /* ------------------------------------------------- text in the page */
  eq(NF.markText("a\u202eb\u2066"), [{ text: "a" }, { mark: "U+202E" }, { text: "b" }, { mark: "U+2066" }], "marks");

  // A document whose elements cannot take HTML.
  const element = (tag) => {
    const e = { tag, children: [], attrs: {}, textContent: "", className: "", classList: { add() {} } };
    e.setAttribute = (name, value) => { e.attrs[name] = value; };
    e.appendChild = (c) => e.children.push(c);
    Object.defineProperty(e, "innerHTML", { set() { throw new Error("HTML"); } });
    return e;
  };
  global.document = { createElement: element, createTextNode: (s) => ({ textContent: s, children: [] }) };
  const all = (e) => e.textContent + e.children.map(all).join("");
  const tags = (e) => [e.tag, ...e.children.flatMap(tags)];
  const evil = "<script>alert(1)</script>\u202e<img src=x onerror=alert(2)>";
  const info = NF.classify({ vin: vin(), vout: [CHANGE, data(utf8(evil))] }, REGTEST);
  const built = NF.buildCard({ txid: t1.txid, info, height: 1 }, null, null);
  assert.ok(all(built).includes("<script>alert(1)</script>[U+202E]<img src=x onerror=alert(2)>")); checks++;
  assert.ok(!all(built).includes("\u202e")); checks++;
  const find = (e, test) => (test(e) ? [e] : e.children.flatMap((c) => find(c, test)));
  const said = "Hidden text-direction character U+202E, shown instead of applied";
  eq(find(built, (e) => e.className === "mark")[0].attrs, { role: "img", title: said, "aria-label": said }, "mark is named");
  const headOf = (tx, height = 1) => find(NF.buildCard({ txid: tx.txid, info: NF.classify(tx, REGTEST), height }, null, null),
    (e) => e.className === "note-head")[0].children.map((c) => c.textContent);
  eq(headOf(t2), [`payment ${t2.txid.slice(0, 8)}`], "the head of a payment");
  eq(headOf(t0), [`note ${t0.txid.slice(0, 8)}`, "card record"], "the head of a card record");
  assert.ok(!tags(built).includes("script") && !tags(built).includes("img")); checks++;
  const sealed = NF.buildCard({ txid: t3.txid, info: NF.classify(t3, REGTEST), height: null }, null, null);
  assert.ok(all(sealed).includes("Private note, 1 recipient,")); checks++;
  delete global.document;

  /* -------------------------------------- the old reader still comes first */
  const ctx = { fetch: null, TextDecoder, console, BigInt };
  vm.createContext(ctx);
  for (const file of ["note-format.js", "chain-scan.js"]) {
    vm.runInContext(fs.readFileSync(path.join(__dirname, "..", file), "utf8"), ctx);
  }
  const list = (payload, extra = {}) => vm.runInContext(
    `noteFromTx(${JSON.stringify({
      txid: "44".repeat(32), status: { confirmed: false }, ...extra,
      vin: [{ txid: "22".repeat(32), vout: 0, prevout: { scriptpubkey_address: "me" } }],
      vout: [CHANGE, { ...data(payload), scriptpubkey_type: "op_return" }],
    })}, "me", new Set(["me"]), null, 3)`, ctx);
  eq([list(utf8("hello")).note.info.text, list(utf8("hello")).accepted], ["hello", "own"], "a new note is listed");
  eq(list(utf8("PNTE100 hi")).note.info, undefined, "a PNTE header is read the old way");
  eq(list("ff0108").note, null, "a payment that keeps the chain is no note");

  // The pill is about the viewed address.
  const pill = (from, mine) => vm.runInContext(
    `sentPill(noteFromTx(${JSON.stringify({
      txid: "44".repeat(32), status: { confirmed: false },
      vin: [{ txid: "22".repeat(32), vout: 0, prevout: { scriptpubkey_address: from } }],
      vout: [CHANGE, { ...data(utf8("hi")), scriptpubkey_type: "op_return" },].map((o, i) =>
        (i ? o : { ...o, scriptpubkey_address: "me" })),
    })}, "me", new Set(${JSON.stringify(mine)}), null, 3).note)`, ctx);
  eq([pill("me", ["me"]), pill("wallet", ["me", "wallet"]), pill("x", ["me"])],
    ["sent from this address", "sent from your other wallet", "pays this address"], "the pill");
  eq(vm.runInContext(`sentPill({ received: false })`, ctx), "sent from this address", "a saved record without `sent`");

  // A run that tested nothing fails.
  const FLOOR = 320;
  assert.ok(checks >= FLOOR, `${checks} checks, floor ${FLOOR}`);
  console.log(`NOTE FORMAT TESTS PASSED: ${checks} checks (floor ${FLOOR})`);
}

main().catch((e) => { console.error(e); process.exit(1); });

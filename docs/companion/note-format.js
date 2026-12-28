// Reader of the note format of docs/NOTE-FORMAT.md, for viewer.html and
// note.html (and node, for the tests). It opens nothing private: it says what
// a transaction is (4.4 to 6.4) and follows a notebook over its change
// outputs (4.2, 9.2, 9.3). The Rust reader it agrees with is
// notes-core/src/note_format/.
//
// WHAT A PAGE TAKES FROM THE SERVER ON TRUST. No signature is verified here
// (that takes secp256k1, and this page has no library for it), and no block
// header or merkle proof is looked at. So nothing below is ever "proven"; the
// best result of a walk is "server-says".
//   Checked: the bytes of each transaction in a walk and of a looked-up note
//   hash to the id that was asked for; a named spender really spends the
//   change that was asked about; input 0 of the start and the spending input of
//   each step have the form of a P2WPKH spend with SIGHASH_ALL, and their
//   public key hashes to the coin's script. These are form checks. Somebody who
//   has seen the public key can pass all of them without the private key.
//   Trusted: that the signature is valid, that a transaction is in a block and
//   at which height, who spends an output (also that nothing does), and that
//   nothing was held back.
// The address list of viewer.html takes even the bytes from the server.
//
// All note text is chain data that anybody can write: it goes into the page as
// text nodes only, never as HTML.
"use strict";

const NoteFormat = (function () {
  const MAX_PAYLOAD = 100000; // 6.4
  const MAX_RECIPIENTS = 64;
  const MAX_TX_BYTES = 4000000;
  const STEPS = 200; // 9.3
  const MAX_SPENDERS = 100;
  const NETWORKS = { mainnet: 0, testnet4: 1, signet: 2, regtest: 3 };

  /* -------------------------------------------------------------- bytes */
  function bytes(hex) {
    if (typeof hex !== "string" || hex.length % 2 || /[^0-9a-fA-F]/.test(hex)) throw new Error("not hex");
    const out = new Uint8Array(hex.length / 2);
    for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.substr(2 * i, 2), 16);
    return out;
  }
  const hex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  const reversedHex = (b) => hex(Uint8Array.from(b).reverse());
  function concat(parts) {
    const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const p of parts) { out.set(p, at); at += p.length; }
    return out;
  }

  /* ------------------------------------------- SHA-256 and RIPEMD-160 */
  const primes = [];
  for (let n = 2; primes.length < 64; n++) if (primes.every((p) => n % p)) primes.push(n);
  const fraction = (x) => ((x - Math.floor(x)) * 4294967296) >>> 0;
  const SHA_H = primes.slice(0, 8).map((p) => fraction(Math.sqrt(p)));
  const SHA_K = primes.map((p) => fraction(Math.cbrt(p)));
  const rotr = (x, n) => (x >>> n) | (x << (32 - n));
  const rotl = (x, n) => (x << n) | (x >>> (32 - n));

  // The padding both hashes use; only the byte order of the length differs.
  function padded(data, little) {
    const out = new Uint8Array((Math.floor((data.length + 8) / 64) + 1) * 64);
    out.set(data);
    out[data.length] = 0x80;
    const view = new DataView(out.buffer);
    const bits = data.length * 8;
    view.setUint32(out.length - (little ? 8 : 4), bits >>> 0, little);
    view.setUint32(out.length - (little ? 4 : 8), Math.floor(bits / 4294967296), little);
    return view;
  }

  function sha256(data) {
    const view = padded(data, false);
    const h = SHA_H.slice();
    const w = new Array(64);
    for (let block = 0; block < view.byteLength; block += 64) {
      for (let i = 0; i < 64; i++) {
        if (i < 16) w[i] = view.getUint32(block + 4 * i);
        else {
          const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
          const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
          w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
        }
      }
      let [a, b, c, d, e, f, g, k] = h;
      for (let i = 0; i < 64; i++) {
        const t1 = (k + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + SHA_K[i] + w[i]) >>> 0;
        const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) >>> 0;
        k = g; g = f; f = e; e = (d + t1) >>> 0; d = c; c = b; b = a; a = (t1 + t2) >>> 0;
      }
      [a, b, c, d, e, f, g, k].forEach((v, i) => { h[i] = (h[i] + v) >>> 0; });
    }
    const out = new Uint8Array(32);
    const o = new DataView(out.buffer);
    h.forEach((v, i) => o.setUint32(4 * i, v));
    return out;
  }

  const RMD_R = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 7, 4, 13, 1, 10, 6, 15, 3, 12, 0, 9, 5, 2, 14, 11, 8,
    3, 10, 14, 4, 9, 15, 8, 1, 2, 7, 0, 6, 13, 11, 5, 12, 1, 9, 11, 10, 0, 8, 12, 4, 13, 3, 7, 15, 14, 5, 6, 2,
    4, 0, 5, 9, 7, 12, 2, 10, 14, 1, 3, 8, 11, 6, 15, 13];
  const RMD_RR = [
    5, 14, 7, 0, 9, 2, 11, 4, 13, 6, 15, 8, 1, 10, 3, 12, 6, 11, 3, 7, 0, 13, 5, 10, 14, 15, 8, 12, 4, 9, 1, 2,
    15, 5, 1, 3, 7, 14, 6, 9, 11, 8, 12, 2, 10, 0, 4, 13, 8, 6, 4, 1, 3, 11, 15, 0, 5, 12, 2, 13, 9, 7, 10, 14,
    12, 15, 10, 4, 1, 5, 8, 7, 6, 2, 13, 14, 0, 3, 9, 11];
  const RMD_S = [
    11, 14, 15, 12, 5, 8, 7, 9, 11, 13, 14, 15, 6, 7, 9, 8, 7, 6, 8, 13, 11, 9, 7, 15, 7, 12, 15, 9, 11, 7, 13, 12,
    11, 13, 6, 7, 14, 9, 13, 15, 14, 8, 13, 6, 5, 12, 7, 5, 11, 12, 14, 15, 14, 15, 9, 8, 9, 14, 5, 6, 8, 6, 5, 12,
    9, 15, 5, 11, 6, 8, 13, 12, 5, 12, 13, 14, 11, 8, 5, 6];
  const RMD_SS = [
    8, 9, 9, 11, 13, 15, 15, 5, 7, 7, 8, 11, 14, 14, 12, 6, 9, 13, 15, 7, 12, 8, 9, 11, 7, 7, 12, 7, 6, 15, 13, 11,
    9, 7, 15, 11, 8, 6, 6, 14, 12, 13, 5, 14, 13, 13, 7, 5, 15, 5, 8, 11, 14, 14, 6, 14, 6, 9, 12, 9, 12, 5, 15, 8,
    8, 5, 12, 9, 12, 5, 14, 6, 8, 13, 6, 5, 15, 13, 11, 11];

  function ripemd160(data) {
    const view = padded(data, true);
    const h = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    const f = [(x, y, z) => x ^ y ^ z, (x, y, z) => (x & y) | (~x & z), (x, y, z) => (x | ~y) ^ z,
      (x, y, z) => (x & z) | (y & ~z), (x, y, z) => x ^ (y | ~z)];
    const k = [0, 0x5a827999, 0x6ed9eba1, 0x8f1bbcdc, 0xa953fd4e];
    const kk = [0x50a28be6, 0x5c4dd124, 0x6d703ef3, 0x7a6d76e9, 0];
    for (let block = 0; block < view.byteLength; block += 64) {
      const x = Array.from({ length: 16 }, (_, i) => view.getUint32(block + 4 * i, true));
      let [a, b, c, d, e] = h;
      let [aa, bb, cc, dd, ee] = h;
      for (let j = 0; j < 80; j++) {
        const r = j >> 4;
        let t = (rotl((a + f[r](b, c, d) + x[RMD_R[j]] + k[r]) >>> 0, RMD_S[j]) + e) >>> 0;
        a = e; e = d; d = rotl(c, 10) >>> 0; c = b; b = t;
        t = (rotl((aa + f[4 - r](bb, cc, dd) + x[RMD_RR[j]] + kk[r]) >>> 0, RMD_SS[j]) + ee) >>> 0;
        aa = ee; ee = dd; dd = rotl(cc, 10) >>> 0; cc = bb; bb = t;
      }
      const t = (h[1] + c + dd) >>> 0;
      h[1] = (h[2] + d + ee) >>> 0;
      h[2] = (h[3] + e + aa) >>> 0;
      h[3] = (h[4] + a + bb) >>> 0;
      h[4] = (h[0] + b + cc) >>> 0;
      h[0] = t;
    }
    const out = new Uint8Array(20);
    const o = new DataView(out.buffer);
    h.forEach((v, i) => o.setUint32(4 * i, v, true));
    return out;
  }

  const hash160 = (b) => ripemd160(sha256(b));
  const ascii = (s) => Uint8Array.from(s, (c) => c.charCodeAt(0));

  /* ------------------------------------------------- transaction bytes */
  // The raw transaction in the shape of an esplora one, with the id computed
  // from the bytes (display order).
  function parseTx(rawHex) {
    const raw = bytes(rawHex.trim());
    if (raw.length > MAX_TX_BYTES) throw new Error("transaction too large");
    const view = new DataView(raw.buffer);
    let at = 0;
    const take = (n) => {
      if (n > raw.length - at) throw new Error("transaction cut short");
      at += n;
      return raw.subarray(at - n, at);
    };
    const u32 = () => { take(4); return view.getUint32(at - 4, true); };
    const u64 = () => { const low = u32(); return u32() * 4294967296 + low; };
    const count = () => {
      const first = take(1)[0];
      if (first < 0xfd) return first;
      const n = first === 0xfd ? take(2)[0] + 256 * raw[at - 1] : first === 0xfe ? u32() : u64();
      if (n < (first === 0xfd ? 0xfd : first === 0xfe ? 0x10000 : 0x100000000)) throw new Error("count not shortest");
      return n;
    };
    const sized = () => take(count());

    take(4);
    let body = 4;
    let nIn = count();
    const segwit = nIn === 0;
    if (segwit) {
      if (take(1)[0] !== 1) throw new Error("unsupported segwit flag");
      body = 6;
      nIn = count();
    }
    if (!nIn) throw new Error("a transaction without inputs");
    const vin = [];
    for (let i = 0; i < nIn; i++) {
      const txid = reversedHex(take(32));
      vin.push({ txid, vout: u32(), scriptsig: hex(sized()), sequence: u32(), witness: [] });
    }
    const vout = [];
    for (let i = 0, n = count(); i < n; i++) vout.push({ value: u64(), scriptpubkey: hex(sized()) });
    const end = at;
    if (segwit) {
      for (const input of vin) for (let i = 0, n = count(); i < n; i++) input.witness.push(hex(sized()));
    }
    const lock = take(4);
    if (at !== raw.length) throw new Error("trailing bytes after transaction");
    const hashed = concat([raw.subarray(0, 4), raw.subarray(body, end), lock]);
    return { txid: reversedHex(sha256(sha256(hashed))), vin, vout };
  }

  /* -------------------------------------------- outputs and text (4, 5) */
  // The pushed bytes of a script that starts with 6A, or null if what follows
  // is not one shortest-form push of at least one byte (4.3).
  function readPush(script) {
    const n = script[1];
    let len, from;
    if (n >= 1 && n <= 75) { len = n; from = 2; }
    else if (n === 0x4c && script[2] > 75) { len = script[2]; from = 3; }
    else if (n === 0x4d) { len = script[2] + 256 * script[3]; from = 4; if (!(len > 0xff)) return null; }
    else if (n === 0x4e) {
      len = script[2] + 256 * script[3] + 65536 * script[4] + 16777216 * script[5];
      from = 6;
      if (!(len > 0xffff)) return null;
    } else return null;
    return script.length - from === len ? script.subarray(from) : null;
  }

  const isP2wpkh = (script) => script.length === 44 && script.toLowerCase().startsWith("0014");

  // The bytes as text if they are valid text by 5.2, else null.
  function readText(b) {
    let text;
    try { text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(b); }
    catch { return null; }
    return text && !/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/.test(text) ? text : null;
  }

  /* --------------------------------------------------------- card (7.4) */
  const P = 2n ** 255n - 19n;
  // Every u below p whose X25519 with a clamped scalar is zero: the points of
  // small order, on the curve and on its twist.
  const SMALL_ORDER = [0n, 1n, P - 1n,
    325606250916557431795983626356110631294008115727848805560023387167927233504n,
    39382357235489614581723060781553021112529911719440698176882885853963445705823n];

  function x25519KeyOk(key) {
    const u = BigInt("0x" + reversedHex(key));
    return u < P && !SMALL_ORDER.includes(u);
  }

  // Layout 7.1: network 0, number 1, mailbox 2, receive key 22, proof key 1238,
  // next 1270, name length 1302, name.
  const NAME_AT = 1302;
  // {number, name, promise} of a well-formed card of this network, else null.
  function readCard(card, network) {
    if (card.length < NAME_AT + 1) return null;
    const len = card[NAME_AT] & 0x7f;
    if (len > 32 || card.length !== NAME_AT + 1 + len || card[0] !== network) return null;
    // ML-KEM modulus check: every 12-bit coefficient is below q.
    for (let i = 22; i < 22 + 1152; i += 3) {
      if ((card[i] | ((card[i + 1] & 0x0f) << 8)) >= 3329 || ((card[i + 1] >> 4) | (card[i + 2] << 4)) >= 3329) return null;
    }
    if (!x25519KeyOk(card.subarray(22 + 1184, 1238)) || !x25519KeyOk(card.subarray(1238, 1270))) return null;
    const noNext = card.subarray(1270, NAME_AT).every((x) => x === 0);
    if ((card[1] === 255) !== noNext) return null;
    let name = "";
    if (len) {
      name = readText(card.subarray(NAME_AT + 1));
      if (name === null || /[\n\t]/.test(name)) return null;
    }
    return { number: card[1], name, promise: (card[NAME_AT] & 0x80) !== 0 };
  }

  // 7.2. origin: the 36 bytes of the outpoint as they stand in the input.
  const cardHash = (card, origin) => sha256(concat([ascii("graffito/r1/card-hash\0"), card, origin]));

  function originOf(tx) {
    const at = bytes(tx.vin[0].txid).reverse();
    const vout = tx.vin[0].vout;
    return concat([at, Uint8Array.of(vout & 255, (vout >>> 8) & 255, (vout >>> 16) & 255, (vout >>> 24) & 255)]);
  }

  /* -------------------------------------------- what a transaction is */
  // tx: an esplora transaction ({vin:[{txid,vout}], vout:[{scriptpubkey,value}]}).
  // network: 0 to 3 (2.3). The verdict words are those of the test vectors:
  // payment, not-a-note, public-note, card, card-hash, private-self-note,
  // private-note, payment-that-keeps-the-chain, end, cannot-read.
  // With `step` the transaction is a step of a chain (4.2); `change` is the
  // index of its change output, null for an end.
  function classify(tx, network) {
    const result = (verdict, more) => Object.assign({ verdict, step: false, change: null }, more);
    const outs = tx.vout;
    const isData = (o) => o.scriptpubkey.toLowerCase().startsWith("6a");
    const first = outs.findIndex(isData);
    if (first < 0) return result("payment");
    let last = first;
    while (last + 1 < outs.length && isData(outs[last + 1])) last++;
    if (outs.slice(last + 1).some(isData)) return result("not-a-note");
    const payloads = [];
    for (let i = first; i <= last; i++) {
      const p = readPush(bytes(outs[i].scriptpubkey));
      if (!p || outs[i].value !== 0) return result("not-a-note");
      payloads.push(p);
    }
    const after = outs.length - 1 - last;
    const head = payloads[0];
    const ends = head.length >= 3 && head[0] === 0xff && head[1] === 1 && head[2] === 7;
    let change = null;
    let recipients;
    if (ends) {
      if (!first || after) return result("not-a-note");
      recipients = outs.slice(0, first);
    } else {
      if (after > (tx.vin.length > 1 ? 1 : 0)) return result("not-a-note");
      if (!first || !isP2wpkh(outs[first - 1].scriptpubkey)) return result("not-a-note");
      change = first - 1;
      recipients = outs.slice(0, change);
    }

    const size = payloads.reduce((n, p) => n + p.length, 0);
    const step = (verdict, more) =>
      result(verdict, Object.assign({ step: true, change, recipients: recipients.length, size }, more));
    const cannot = () => step("cannot-read");
    if (size > MAX_PAYLOAD) return cannot(); // 6.4 step 1, before any look at the bytes

    let texts = 0;
    while (texts < payloads.length && payloads[texts][0] !== 0xff) texts++;
    let text = "";
    for (const p of payloads.slice(0, texts)) {
      const piece = readText(p); // each output on its own (5.1)
      if (piece === null) return result("not-a-note");
      text += piece;
    }
    const rec = concat(payloads.slice(texts));
    if (!rec.length) return step("public-note", { text });
    if (rec.length < 3 || rec[1] !== 1) return cannot();
    const kind = rec[2];
    if (texts) {
      if (rec.length !== 35) return cannot();
      if (kind === 4) return step("public-note", { text, pointerTxid: reversedHex(rec.subarray(3)) });
      if (kind === 6) return step("public-note", { text, cardHash: hex(rec.subarray(3)) });
      return cannot();
    }
    const to = recipients.length;
    if (kind === 7) return rec.length === 3 && head.length === 3 ? step("end") : cannot();
    if (kind === 8) return rec.length === 3 ? step("payment-that-keeps-the-chain") : cannot();
    if (kind === 6) return rec.length === 35 && !to ? step("card-hash", { cardHash: hex(rec.subarray(3)) }) : cannot();
    if (kind === 3) {
      const card = !to && readCard(rec.subarray(3), network);
      return card ? step("card", { card }) : cannot();
    }

    const password = (kind & 0x80) !== 0;
    const base = kind & 0x7f;
    if (base !== 1 && base !== 2 && base !== 5) return cannot();
    const pw = password ? 19 : 0;
    if (password) {
      // 8.2: the cost bytes, before anybody would call Argon2.
      const [t, m, p] = [rec[19], rec[20], rec[21]];
      if (rec.length < 22 || t < 1 || t > 16 || m < 10 || m > 18 || p !== 1) return cannot();
    }
    const sealed = { password };
    if (base === 1) return !to && rec.length >= 44 + pw ? step("private-self-note", sealed) : cannot();
    if (base === 5) return to === 1 && rec.length >= 53 + pw ? step("private-note", Object.assign(sealed, { earlierKey: true })) : cannot();
    const n = rec[3 + pw];
    const distinct = new Set(recipients.map((o) => o.scriptpubkey.toLowerCase())).size === to;
    const least = 4 + pw + n * (1120 + 48) + 32 + 24 + (32 + 1 + 1) + 16;
    return n >= 1 && n <= MAX_RECIPIENTS && n === to && distinct && rec.length >= least
      ? step("private-note", sealed) : cannot();
  }

  /* -------------------------------------------- following a chain (9.3) */
  // The record of a step that counts as a card (7.6): {kind, value} or null.
  function carriesCard(tx, info, card, origin) {
    if (!["card", "card-hash", "public-note"].includes(info.verdict)) return false;
    const data = concat(tx.vout.filter((o) => o.scriptpubkey.toLowerCase().startsWith("6a"))
      .map((o) => readPush(bytes(o.scriptpubkey))));
    const rec = hex(data.subarray(Math.max(0, data.indexOf(0xff))));
    return rec === "ff0103" + hex(card) || rec === "ff0106" + hex(cardHash(card, origin));
  }

  // The form of 9.2, steps 3 and 4, without the signature itself.
  function looksSigned(input, coinScript) {
    if (!coinScript || !isP2wpkh(coinScript) || input.scriptsig !== "" || input.witness.length !== 2) return false;
    const [sig, key] = input.witness;
    return sig.endsWith("01") && key.length === 66 && hex(hash160(bytes(key))) === coinScript.slice(4).toLowerCase();
  }

  // The transaction with this id, or null if what the server has is not it.
  // Throws when there is no answer.
  async function fetched(source, txid) {
    const raw = await source.rawTx(txid);
    if (raw === null) return null;
    let tx;
    try { tx = parseTx(raw); } catch { return null; }
    return tx.txid === txid ? tx : null;
  }

  // Follows the chain forward from `start` (a txid in display order).
  // source: {rawTx(txid) -> hex|null, status(txid) -> {confirmed, height},
  //          spenders(txid, vout) -> [txid]}; each throws when it has no answer.
  // opts: network (0 to 3); steps (limit); target (stop at this txid); card and
  // origin (bytes: the start must carry this card, 9.3 step 1).
  // Returns {end, steps: [{txid, height, info}]}. end: server-says (as the
  // server says, the chain goes this far, or reaches the target),
  // chain-ended, chain-broken, waiting-for-confirmation, not-checked (then also
  // `why`: no-answer, limit or spenders, and `limit`, the number of steps),
  // not-proven, source-contradicts. Never "proven": see the head of this file.
  async function follow(source, start, opts) {
    const limit = opts.steps === undefined ? STEPS : opts.steps;
    const steps = [];
    // `why` says which of three things ended a "not-checked" walk.
    const stop = (end, why) => (why ? { end, steps, why, limit } : { end, steps });
    try {
      const tx = await fetched(source, start);
      if (!tx) return stop("not-proven");
      const info = classify(tx, opts.network);
      if (!info.step) return stop("not-proven");
      if (opts.card) {
        if (hex(originOf(tx)) !== hex(opts.origin) || !carriesCard(tx, info, opts.card, opts.origin)) return stop("not-proven");
      }
      const before = await fetched(source, tx.vin[0].txid);
      const coin = before && before.vout[tx.vin[0].vout];
      if (!coin || !looksSigned(tx.vin[0], coin.scriptpubkey)) return stop("not-proven");
      const status = await source.status(start);
      if (!status.confirmed) return stop("waiting-for-confirmation");

      let last = { txid: tx.txid, height: status.height, info, tx };
      for (;;) {
        steps.push({ txid: last.txid, height: last.height, info: last.info });
        if (last.txid === opts.target) return stop("server-says");
        const change = last.info.change;
        if (change === null) return stop("chain-ended");
        if (steps.length > limit) return stop("not-checked", "limit");

        const named = [...new Set(await source.spenders(last.txid, change))].sort();
        if (named.length > MAX_SPENDERS) return stop("not-checked", "spenders");
        if (!named.length) return stop(opts.target ? "not-proven" : "server-says");
        let waiting = false;
        let decides = null;
        for (const txid of named) {
          const spender = await fetched(source, txid);
          // The input is looked for here; the server's word for it is not taken.
          const at = spender ? spender.vin.findIndex((i) => i.txid === last.txid && i.vout === change) : -1;
          if (at < 0 || !looksSigned(spender.vin[at], last.tx.vout[change].scriptpubkey)) continue;
          const s = await source.status(txid);
          if (!s.confirmed) { waiting = true; continue; }
          if (decides || s.height < last.height) return stop("source-contradicts");
          decides = { txid, height: s.height, tx: spender, at };
        }
        if (!decides) return stop(waiting ? "waiting-for-confirmation" : "not-proven");
        const next = classify(decides.tx, opts.network);
        if (decides.at !== 0 || !next.step) return stop("chain-broken");
        last = { txid: decides.txid, height: decides.height, info: next, tx: decides.tx };
      }
    } catch {
      return stop("not-checked", "no-answer");
    }
  }

  // The source over esplora's endpoints. A server without /outspend (the local
  // regtest shim of server.py) gives "not checked".
  function esploraSource(base, fetchImpl) {
    const get = async (path) => {
      const resp = await (fetchImpl || fetch)(base + path);
      if (resp.status === 404) return null;
      if (!resp.ok) throw new Error("server error " + resp.status);
      return resp.text();
    };
    const json = async (path) => {
      const text = await get(path);
      if (text === null) throw new Error("not there");
      return JSON.parse(text);
    };
    return {
      rawTx: (txid) => get(`/tx/${txid}/hex`),
      async status(txid) {
        const t = await json(`/tx/${txid}`);
        if (t.txid !== txid || !t.status || typeof t.status.confirmed !== "boolean") throw new Error("not that transaction");
        if (!t.status.confirmed) return { confirmed: false };
        if (!Number.isInteger(t.status.block_height)) throw new Error("no height");
        return { confirmed: true, height: t.status.block_height };
      },
      async spenders(txid, vout) {
        const o = await json(`/tx/${txid}/outspend/${vout}`);
        if (o.spent === false) return [];
        if (o.spent === true && /^[0-9a-f]{64}$/.test(o.txid)) return [o.txid];
        throw new Error("no answer about the spender");
      },
    };
  }

  /* ------------------------------------------------ an address in a link */
  const HRP = ["bc", "tb", "tb", "bcrt"]; // by network number
  const BECH32 = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";

  // The script of a segwit address of this network (BIP-173, BIP-350) as hex, or
  // null for every other string.
  function addressScript(address, network) {
    const s = address.toLowerCase();
    const hrp = HRP[network];
    if ((s !== address && address.toUpperCase() !== address) || s.length > 90 || !s.startsWith(hrp + "1")) return null;
    const data = Array.from(s.slice(hrp.length + 1), (c) => BECH32.indexOf(c));
    if (data.length < 7 || data.includes(-1)) return null;
    let check = 1;
    const codes = Array.from(hrp, (c) => c.charCodeAt(0));
    for (const v of [...codes.map((c) => c >> 5), 0, ...codes.map((c) => c & 31), ...data]) {
      const top = check >>> 25;
      check = ((check & 0x1ffffff) << 5) ^ v;
      [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3].forEach((g, i) => { if ((top >>> i) & 1) check ^= g; });
    }
    const version = data[0];
    if (version > 16 || check !== (version ? 0x2bc830a3 : 1)) return null;
    let bits = 0, value = 0;
    const program = [];
    for (const v of data.slice(1, -6)) {
      value = ((value << 5) | v) & 0xfff;
      bits += 5;
      if (bits >= 8) { bits -= 8; program.push((value >> bits) & 255); }
    }
    if (bits >= 5 || value & ((1 << bits) - 1)) return null;
    const n = program.length;
    if (n < 2 || n > 40 || (!version && n !== 20 && n !== 32)) return null;
    return hex(Uint8Array.of(version ? 0x50 + version : 0, n, ...program));
  }

  // Whether the transaction pays the address or spends from it. tx: parsed from
  // the bytes; server: the server's JSON of it, whose word is taken for what an
  // input spends, and for the outputs if the address is no segwit address.
  function atAddress(tx, server, address, network) {
    const script = addressScript(address, network);
    const pays = script === null
      ? server.vout.some((o) => o.scriptpubkey_address === address)
      : tx.vout.some((o) => o.scriptpubkey.toLowerCase() === script);
    // A segwit address may be written in capitals, as in a QR code; servers use small letters.
    const written = script === null ? address : address.toLowerCase();
    return pays || server.vin.some((i) => !!i.prevout && i.prevout.scriptpubkey_address === written);
  }

  /* ----------------------------------------------------------- the page */
  // Text as a list of pieces: {text} as it stands, {mark} for a character that
  // changes the reading direction (5.2), which is never put in the page itself.
  function markText(text) {
    return text.split(/([\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069])/).map((piece, i) =>
      i % 2 ? { mark: "U+" + piece.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0") } : { text: piece })
      .filter((p) => p.mark || p.text);
  }

  function el(tag, className, text) {
    const e = document.createElement(tag);
    if (className) e.className = className;
    if (text !== undefined) e.textContent = text;
    return e;
  }

  function appendMarked(parent, text) {
    for (const p of markText(text)) {
      if (!p.mark) { parent.appendChild(document.createTextNode(p.text)); continue; }
      const mark = el("span", "mark", `[${p.mark}]`);
      const words = `Hidden text-direction character ${p.mark}, shown instead of applied`;
      for (const [name, value] of [["role", "img"], ["title", words], ["aria-label", words]]) mark.setAttribute(name, value);
      parent.appendChild(mark);
    }
  }

  const LABEL = {
    "public-note": "public", "private-note": "private", "private-self-note": "private", card: "contact card",
    "card-hash": "card record", end: "closed", "cannot-read": "unreadable", "payment-that-keeps-the-chain": "payment",
    payment: "payment", "not-a-note": "payment",
  };

  // Whether a list of notes shows it. A payment, also one that keeps the chain,
  // is not a note.
  const isNote = (info) => !["payment", "not-a-note", "payment-that-keeps-the-chain"].includes(info.verdict);

  // Of a private note a page says only that, the recipients and the size.
  function sentence(info) {
    const n = info.recipients;
    switch (info.verdict) {
      case "private-self-note":
        return `Private note to self, ${info.size} bytes.`;
      case "private-note":
        return `Private note, ${n} recipient${n === 1 ? "" : "s"}, ${info.size} bytes.`;
      case "card":
        return `A contact card, number ${info.card.number}. The name in it is chosen by whoever made it.`;
      case "card-hash": return "A record that a contact card belongs to this notebook.";
      case "end": return "This notebook was closed.";
      case "cannot-read": return "A note this version cannot read.";
      case "payment-that-keeps-the-chain": return "A payment from this notebook, with no note in it.";
      default: return "An ordinary payment.";
    }
  }

  // One transaction as a .note card. n: {txid, info, height (null: not in a
  // block), pills: [text]}. explorer and permalinkHref may be null.
  function buildCard(n, explorer, permalinkHref) {
    const info = n.info;
    const card = el("div", "note");
    const head = el("div", "note-head");
    const payment = LABEL[info.verdict] === "payment";
    head.appendChild(el("span", "", `${payment ? "payment" : "note"} ${n.txid.slice(0, 8)}`));
    const kind = payment ? [] : [LABEL[info.verdict]];
    for (const p of [...kind, ...(n.pills || []), ...(n.height == null ? ["unconfirmed"] : [])]) {
      head.appendChild(el("span", "pill", p));
    }
    if (permalinkHref) {
      const a = el("a", "permalink", "permalink");
      a.href = permalinkHref;
      head.appendChild(a);
    }
    card.appendChild(head);

    const body = el("div", "note-body");
    body.dir = "ltr";
    if (info.verdict === "public-note") appendMarked(body, info.text);
    else {
      body.className = "note-body dim";
      body.textContent = sentence(info);
    }
    card.appendChild(body);
    if (info.card && info.card.name) {
      const name = el("div", "note-meta", "name in the card: ");
      appendMarked(name, info.card.name);
      card.appendChild(name);
    }
    if (info.pointerTxid) card.appendChild(el("div", "note-meta", `sender's card said to be in ${info.pointerTxid}`));
    if (info.cardHash) card.appendChild(el("div", "note-meta", `card record ${info.cardHash}`));

    const meta = el("div", "note-meta", n.height == null ? "unconfirmed · " : `height ${n.height} · `);
    const link = el(explorer ? "a" : "code", "", n.txid);
    if (explorer) {
      link.href = `${explorer}/tx/${n.txid}`;
      link.target = "_blank";
      link.rel = "noopener";
    }
    meta.appendChild(link);
    card.appendChild(meta);
    return card;
  }

  const WALK_END = {
    "server-says": "As the server says, this is the latest step so far.",
    "chain-ended": "As the server says, the notebook was closed here.",
    "chain-broken": "As the server says, the notebook does not continue past here.",
    "waiting-for-confirmation": "The next step is not in a block yet.",
    "not-proven": "This notebook cannot be followed: the server's answers do not lead on from here.",
    "source-contradicts": "The server's answers do not fit together.",
  };
  // walk: what follow() returns.
  function walkSentence(walk) {
    const words = walk.end !== "not-checked" ? WALK_END[walk.end]
      : walk.why === "limit" ? `Stopped after ${walk.limit} steps.`
      : walk.why === "spenders" ? "Stopped: the server's answer was too long to check."
      : "The server did not answer.";
    return `${words} This page does not check signatures or blocks.`;
  }
  // Whether a new try can give another result.
  const walkRetry = (walk) => walk.end === "not-checked";

  // The line above the list. hidden: how many transactions of the address are
  // not in it, or null if this load did not look at all of them.
  function countsLine(notes, hidden) {
    const line = `${notes} note${notes === 1 ? "" : "s"}`;
    return hidden ? `${line} · ${hidden} payment${hidden === 1 ? "" : "s"} without a note, not shown` : line;
  }

  return {
    NETWORKS, parseTx, readPush, readText, x25519KeyOk, readCard, cardHash, classify, isNote, follow, esploraSource,
    markText, sentence, fetched, buildCard, walkSentence, walkRetry, countsLine, addressScript, atAddress, sha256, ripemd160,
  };
})();

if (typeof module !== "undefined") module.exports = NoteFormat;

"""Primitives for check.py, Python standard library only.

Slow and NOT constant-time: for test vectors with public inputs, never for real
keys. Written from the standards, not from the app, so that a mistake in one is
not copied into the other. self_test() compares each primitive with published
test vectors.
"""
import functools
import hashlib
import hmac
import struct


def sha256(b):
    return hashlib.sha256(b).digest()


def hkdf(salt, ikm, info, length=32):
    """RFC 5869, HKDF-SHA256, extract then expand."""
    prk = hmac.digest(salt, ikm, "sha256")
    out, t, i = b"", b"", 1
    while len(out) < length:
        t = hmac.digest(prk, t + info + bytes([i]), "sha256")
        out, i = out + t, i + 1
    return out[:length]


# --- XChaCha20-Poly1305 (RFC 8439, draft-irtf-cfrg-xchacha-03) ---

M32 = 0xFFFFFFFF
SIGMA = struct.unpack("<4I", b"expand 32-byte k")


def _rounds(s):
    def quarter(a, b, c, d):
        for x, y, z, r in ((a, b, d, 16), (c, d, b, 12), (a, b, d, 8), (c, d, b, 7)):
            s[x] = (s[x] + s[y]) & M32
            v = s[z] ^ s[x]
            s[z] = ((v << r) | (v >> (32 - r))) & M32
    for _ in range(10):
        for q in ((0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15),
                  (0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14)):
            quarter(*q)
    return s


def hchacha20(key, nonce16):
    s = _rounds([*SIGMA, *struct.unpack("<8I", key), *struct.unpack("<4I", nonce16)])
    return struct.pack("<8I", *s[0:4], *s[12:16])


def _chacha20(key, nonce12, counter, data):
    out = bytearray()
    for off in range(0, len(data), 64):
        init = [*SIGMA, *struct.unpack("<8I", key), counter + off // 64, *struct.unpack("<3I", nonce12)]
        s = _rounds(init[:])
        block = struct.pack("<16I", *((a + b) & M32 for a, b in zip(s, init)))
        out += bytes(x ^ y for x, y in zip(data[off:off + 64], block))
    return bytes(out)


def _poly1305(key, msg):
    r = int.from_bytes(key[:16], "little") & 0x0FFFFFFC0FFFFFFC0FFFFFFC0FFFFFFF
    acc = 0
    for i in range(0, len(msg), 16):
        acc = (acc + int.from_bytes(msg[i:i + 16] + b"\x01", "little")) * r % (2**130 - 5)
    return ((acc + int.from_bytes(key[16:], "little")) % 2**128).to_bytes(16, "little")


def _xc_tag(sub, n12, aad, ct):
    def pad(b):
        return b + bytes(-len(b) % 16)
    return _poly1305(_chacha20(sub, n12, 0, bytes(32)), pad(aad) + pad(ct) + struct.pack("<QQ", len(aad), len(ct)))


def xchacha_seal(key, nonce24, aad, plaintext):
    sub, n12 = hchacha20(key, nonce24[:16]), bytes(4) + nonce24[16:]
    ct = _chacha20(sub, n12, 1, plaintext)
    return ct + _xc_tag(sub, n12, aad, ct)


def xchacha_open(key, nonce24, aad, sealed):
    """The plaintext, or None when the tag is wrong."""
    sub, n12 = hchacha20(key, nonce24[:16]), bytes(4) + nonce24[16:]
    ct, tag = sealed[:-16], sealed[-16:]
    return _chacha20(sub, n12, 1, ct) if hmac.compare_digest(tag, _xc_tag(sub, n12, aad, ct)) else None


# --- X25519 (RFC 7748) ---

P25519 = 2**255 - 19


def x25519(k, u):
    k = bytearray(k)
    k[0] &= 248
    k[31] = (k[31] & 127) | 64
    k = int.from_bytes(k, "little")
    x1 = (int.from_bytes(u, "little") & (2**255 - 1)) % P25519
    x2, z2, x3, z3, swap, p = 1, 0, x1, 1, 0, P25519
    for t in range(254, -1, -1):
        bit = (k >> t) & 1
        if swap ^ bit:
            x2, x3, z2, z3 = x3, x2, z3, z2
        swap = bit
        a, b, c, d = x2 + z2, x2 - z2, x3 + z3, x3 - z3
        aa, bb, da, cb = a * a % p, b * b % p, d * a % p, c * b % p
        e = aa - bb
        x3, z3 = (da + cb) ** 2 % p, x1 * (da - cb) ** 2 % p
        x2, z2 = aa * bb % p, e * (aa + 121665 * e) % p
    if swap:
        x2, z2 = x3, z3
    return (x2 * pow(z2, p - 2, p) % p).to_bytes(32, "little")


X25519_BASE = b"\x09" + bytes(31)

# --- ML-KEM-768 (FIPS 203); comments name the algorithm in the standard ---

Q, K, ETA, DU, DV = 3329, 3, 2, 10, 4


def _bitrev7(i):
    return int(f"{i:07b}"[::-1], 2)


ZETAS = [pow(17, _bitrev7(i), Q) for i in range(128)]
GAMMAS = [pow(17, 2 * _bitrev7(i) + 1, Q) for i in range(128)]


def _encode(f, d):  # Algorithm 5
    return sum(c << (d * i) for i, c in enumerate(f)).to_bytes(32 * d, "little")


def _decode(b, d):  # Algorithm 6
    v = int.from_bytes(b, "little")
    f = [(v >> (d * i)) & ((1 << d) - 1) for i in range(256)]
    return [c % Q for c in f] if d == 12 else f


def _compress(f, d):
    return [(((c << d) + Q // 2) // Q) % (1 << d) for c in f]


def _decompress(f, d):
    return [(c * Q + (1 << (d - 1))) >> d for c in f]


def _sample_ntt(seed):  # Algorithm 7
    buf, f, i = hashlib.shake_128(seed).digest(3 * 1024), [], 0
    while len(f) < 256:
        a, b, c = buf[i:i + 3]
        i += 3
        for d in (a + 256 * (b % 16), b // 16 + 16 * c):
            if d < Q and len(f) < 256:
                f.append(d)
    return f


def _cbd(seed, n):  # Algorithm 8, eta = 2
    v = int.from_bytes(hashlib.shake_256(seed + bytes([n])).digest(64 * ETA), "little")
    def bits(i):
        return (v >> i & 1) + (v >> (i + 1) & 1)
    return [(bits(4 * i) - bits(4 * i + 2)) % Q for i in range(256)]


def _ntt(f):  # Algorithm 9
    f, i, ln = f[:], 1, 128
    while ln >= 2:
        for s in range(0, 256, 2 * ln):
            z, i = ZETAS[i], i + 1
            for j in range(s, s + ln):
                t = z * f[j + ln] % Q
                f[j + ln], f[j] = (f[j] - t) % Q, (f[j] + t) % Q
        ln //= 2
    return f


def _intt(f):  # Algorithm 10
    f, i, ln = f[:], 127, 2
    while ln <= 128:
        for s in range(0, 256, 2 * ln):
            z, i = ZETAS[i], i - 1
            for j in range(s, s + ln):
                t = f[j]
                f[j], f[j + ln] = (t + f[j + ln]) % Q, z * (f[j + ln] - t) % Q
        ln *= 2
    return [c * 3303 % Q for c in f]


def _mul(f, g):  # Algorithms 11 and 12
    h = []
    for i in range(128):
        a0, a1, b0, b1 = f[2 * i], f[2 * i + 1], g[2 * i], g[2 * i + 1]
        h += [(a0 * b0 + a1 * b1 * GAMMAS[i]) % Q, (a0 * b1 + a1 * b0) % Q]
    return h


def _add(*fs):
    return [sum(c) % Q for c in zip(*fs)]


def _matrix(rho):
    return [[_sample_ntt(rho + bytes([j, i])) for j in range(K)] for i in range(K)]


def mlkem_keygen(d, z):  # Algorithms 13 and 16
    g = hashlib.sha3_512(d + bytes([K])).digest()
    rho, sigma = g[:32], g[32:]
    a = _matrix(rho)
    s = [_ntt(_cbd(sigma, i)) for i in range(K)]
    e = [_ntt(_cbd(sigma, K + i)) for i in range(K)]
    t = [_add(*(_mul(a[i][j], s[j]) for j in range(K)), e[i]) for i in range(K)]
    ek = b"".join(_encode(p, 12) for p in t) + rho
    return ek, b"".join(_encode(p, 12) for p in s) + ek + hashlib.sha3_256(ek).digest() + z


def _pke_encrypt(ek, m, r):  # Algorithm 14
    t = [_decode(ek[384 * i:384 * (i + 1)], 12) for i in range(K)]
    a = _matrix(ek[384 * K:])
    y = [_ntt(_cbd(r, i)) for i in range(K)]
    e1 = [_cbd(r, K + i) for i in range(K)]
    u = [_add(_intt(_add(*(_mul(a[j][i], y[j]) for j in range(K)))), e1[i]) for i in range(K)]
    v = _add(_intt(_add(*(_mul(t[i], y[i]) for i in range(K)))), _cbd(r, 2 * K), _decompress(_decode(m, 1), 1))
    return b"".join(_encode(_compress(p, DU), DU) for p in u) + _encode(_compress(v, DV), DV)


def mlkem_check_ek(ek):
    """FIPS 203 section 7.2: type check and modulus check."""
    return len(ek) == 384 * K + 32 and all(
        _encode(_decode(ek[384 * i:384 * (i + 1)], 12), 12) == ek[384 * i:384 * (i + 1)] for i in range(K))


def mlkem_encaps(ek, m):  # Algorithm 17
    g = hashlib.sha3_512(m + hashlib.sha3_256(ek).digest()).digest()
    return g[:32], _pke_encrypt(ek, m, g[32:])


def mlkem_decaps(dk, c):  # Algorithms 15 and 18
    s, ek, h, z = dk[:384 * K], dk[384 * K:768 * K + 32], dk[768 * K + 32:768 * K + 64], dk[768 * K + 64:]
    u = [_decompress(_decode(c[32 * DU * i:32 * DU * (i + 1)], DU), DU) for i in range(K)]
    v = _decompress(_decode(c[32 * DU * K:], DV), DV)
    sh = [_decode(s[384 * i:384 * (i + 1)], 12) for i in range(K)]
    w = _intt(_add(*(_mul(sh[i], _ntt(u[i])) for i in range(K))))
    m = _encode(_compress([(a - b) % Q for a, b in zip(v, w)], 1), 1)
    g = hashlib.sha3_512(m + h).digest()
    if c == _pke_encrypt(ek, m, g[32:]):
        return g[:32]
    return hashlib.shake_256(z + c).digest(32)


# --- X-Wing (draft-connolly-cfrg-xwing-kem-11) ---

class Refused(Exception):
    """An input the format tells a program to refuse."""


@functools.lru_cache(maxsize=None)
def _xw_expand(sk):
    e = hashlib.shake_256(sk).digest(96)
    ek, dk = mlkem_keygen(e[:32], e[32:64])
    return dk, e[64:], ek, x25519(e[64:], X25519_BASE)


def _xw_combine(ss_m, ss_x, ct_x, pk_x):
    if ss_x == bytes(32):  # this format's own rule; the draft leaves it open
        raise Refused("X25519 result is all zero")
    return hashlib.sha3_256(ss_m + ss_x + ct_x + pk_x + bytes.fromhex("5c2e2f2f5e5c")).digest()


def xwing_public(sk):
    _, _, ek, pk_x = _xw_expand(sk)
    return ek + pk_x


def xwing_encaps(pk, eseed):
    """(shared secret, ciphertext). eseed: 32 bytes for ML-KEM, then 32 for X25519."""
    if not mlkem_check_ek(pk[:1184]):
        raise Refused("ML-KEM key check")
    ct_x = x25519(eseed[32:], X25519_BASE)
    ss_m, ct_m = mlkem_encaps(pk[:1184], eseed[:32])
    return _xw_combine(ss_m, x25519(eseed[32:], pk[1184:]), ct_x, pk[1184:]), ct_m + ct_x


def xwing_decaps(sk, ct):
    dk, sk_x, _, pk_x = _xw_expand(sk)
    return _xw_combine(mlkem_decaps(dk, ct[:1088]), x25519(sk_x, ct[1088:]), ct[1088:], pk_x)


# --- Argon2id version 0x13 (RFC 9106) ---

M64 = 2**64 - 1


def _blake_long(data, n):
    first = struct.pack("<I", n) + data
    if n <= 64:
        return hashlib.blake2b(first, digest_size=n).digest()
    v = hashlib.blake2b(first).digest()
    out = v[:32]
    while n - len(out) > 64:
        v = hashlib.blake2b(v).digest()
        out += v[:32]
    return out + hashlib.blake2b(v, digest_size=n - len(out)).digest()


def _gb(v, a, b, c, d):
    va, vb, vc, vd = v[a], v[b], v[c], v[d]
    for r1, r2 in ((32, 24), (16, 63)):
        va = (va + vb + 2 * (va & M32) * (vb & M32)) & M64
        vd ^= va
        vd = (vd >> r1 | vd << (64 - r1)) & M64
        vc = (vc + vd + 2 * (vc & M32) * (vd & M32)) & M64
        vb ^= vc
        vb = (vb >> r2 | vb << (64 - r2)) & M64
    v[a], v[b], v[c], v[d] = va, vb, vc, vd


_P = ((0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15),
      (0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14))
_ROWS = [[tuple(16 * r + i for i in q) for q in _P] for r in range(8)]
_COLS = [[tuple(16 * (i // 2) + 2 * c + i % 2 for i in q) for q in _P] for c in range(8)]


def _g(x, y):
    r = [a ^ b for a, b in zip(x, y)]
    z = r[:]
    for group in _ROWS + _COLS:
        for q in group:
            _gb(z, *q)
    return [a ^ b for a, b in zip(z, r)]


def argon2id(password, salt, t, m, p, n, secret=b"", ad=b""):
    """m in KiB."""
    def le(x):
        return struct.pack("<I", x)
    h0 = hashlib.blake2b(b"".join([le(p), le(n), le(m), le(t), le(19), le(2)] +
                                  [le(len(x)) + x for x in (password, salt, secret, ad)])).digest()
    seg = m // (4 * p)
    q, total = 4 * seg, 4 * seg * p
    mem = [[None] * q for _ in range(p)]
    for lane in range(p):
        for j in (0, 1):
            mem[lane][j] = list(struct.unpack("<128Q", _blake_long(h0 + le(j) + le(lane), 1024)))
    zero = [0] * 128
    for r in range(t):
        for sl in range(4):
            for lane in range(p):
                independent, addr = r == 0 and sl < 2, None
                for idx in range(2 if r == 0 and sl == 0 else 0, seg):
                    j = sl * seg + idx
                    prev = mem[lane][(j - 1) % q]
                    if independent:
                        if addr is None or idx % 128 == 0:
                            z = [r, lane, sl, total, t, 2, idx // 128 + 1] + [0] * 121
                            addr = _g(zero, _g(zero, z))
                        rnd = addr[idx % 128]
                    else:
                        rnd = prev[0]
                    ref = lane if r == 0 and sl == 0 else (rnd >> 32) % p
                    done = sl * seg if r == 0 else 3 * seg
                    area = done + idx - 1 if ref == lane else done - (idx == 0)
                    x = (rnd & M32) ** 2 >> 32
                    z = area - 1 - (area * x >> 32)
                    start = 0 if r == 0 else (sl + 1) * seg
                    new = _g(prev, mem[ref][(start + z) % q])
                    old = mem[lane][j]
                    mem[lane][j] = new if r == 0 else [a ^ b for a, b in zip(new, old)]
    last = mem[0][-1]
    for lane in range(1, p):
        last = [a ^ b for a, b in zip(last, mem[lane][-1])]
    return _blake_long(struct.pack("<128Q", *last), n)


# --- secp256k1, BIP-32, ECDSA with SIGHASH_ALL, bech32m ---

SP = 2**256 - 2**32 - 977
SN = 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141
SG = (0x79BE667EF9DCBBAC55A06295CE870B07029BFCDB2DCE28D959F2815B16F81798,
      0x483ADA7726A3C4655DA4FBFC0E1108A8FD17B448A68554199C47D08FFB10D4B8)
HARD = 0x80000000


def _padd(a, b):
    if a is None or b is None:
        return a or b
    if a[0] == b[0]:
        if (a[1] + b[1]) % SP == 0:
            return None
        m = 3 * a[0] * a[0] * pow(2 * a[1], -1, SP)
    else:
        m = (b[1] - a[1]) * pow(b[0] - a[0], -1, SP)
    x = (m * m - a[0] - b[0]) % SP
    return x, (m * (a[0] - x) - a[1]) % SP


@functools.lru_cache(maxsize=1024)
def _double(a):
    return _padd(a, a)


def _pmul(k, pt=SG):
    out = None
    while k:
        if k & 1:
            out = _padd(out, pt)
        pt, k = _double(pt), k >> 1
    return out


@functools.lru_cache(maxsize=None)
def ec_public(key):
    x, y = _pmul(int.from_bytes(key, "big"))
    return bytes([2 + y % 2]) + x.to_bytes(32, "big")


def ripemd160(msg):
    """Written out because some OpenSSL builds of Python lack it."""
    order = [list(range(16))]
    perm = (7, 4, 13, 1, 10, 6, 15, 3, 12, 0, 9, 5, 2, 14, 11, 8)
    for _ in range(4):
        order.append([perm[i] for i in order[-1]])
    right = [[(9 * i + 5) % 16 for i in range(16)]]
    for _ in range(4):
        right.append([perm[i] for i in right[-1]])
    shifts = ((11, 14, 15, 12, 5, 8, 7, 9, 11, 13, 14, 15, 6, 7, 9, 8), (12, 13, 11, 15, 6, 9, 9, 7, 12, 15, 11, 13, 7, 8, 7, 7),
              (13, 15, 14, 11, 7, 7, 6, 8, 13, 14, 13, 12, 5, 5, 6, 9), (14, 11, 12, 14, 8, 6, 5, 5, 15, 12, 15, 14, 9, 9, 8, 6),
              (15, 12, 13, 13, 9, 5, 8, 6, 14, 11, 12, 11, 8, 6, 5, 5))
    f = (lambda x, y, z: x ^ y ^ z, lambda x, y, z: x & y | ~x & z, lambda x, y, z: (x | ~y) ^ z,
         lambda x, y, z: x & z | y & ~z, lambda x, y, z: x ^ (y | ~z))
    kl, kr = (0, 0x5A827999, 0x6ED9EBA1, 0x8F1BBCDC, 0xA953FD4E), (0x50A28BE6, 0x5C4DD124, 0x6D703EF3, 0x7A6D76E9, 0)
    h = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0]
    data = msg + b"\x80" + bytes(-(len(msg) + 9) % 64) + struct.pack("<Q", 8 * len(msg))
    for off in range(0, len(data), 64):
        x, res = struct.unpack("<16I", data[off:off + 64]), []
        for words, k, fs in ((order, kl, f), (right, kr, f[::-1])):
            a, b, c, d, e = h
            for r in range(5):
                for w in words[r]:
                    s = shifts[r][w]
                    v = (a + fs[r](b, c, d) + x[w] + k[r]) & M32
                    a, e, d, c, b = e, d, (c << 10 | c >> 22) & M32, b, ((v << s | v >> (32 - s)) + e) & M32
            res.append((a, b, c, d, e))
        lf, rt = res
        h = [(h[(i + 1) % 5] + lf[(i + 2) % 5] + rt[(i + 3) % 5]) & M32 for i in range(5)]
    return struct.pack("<5I", *h)


def hash160(b):
    return ripemd160(sha256(b))


def bip32(seed, path):
    """Private child key at path, a list of child numbers."""
    i = hmac.digest(b"Bitcoin seed", seed, "sha512")
    for n in path:
        data = (b"\x00" + i[:32] if n & HARD else ec_public(i[:32])) + n.to_bytes(4, "big")
        d = hmac.digest(i[32:], data, "sha512")
        i = ((int.from_bytes(d[:32], "big") + int.from_bytes(i[:32], "big")) % SN).to_bytes(32, "big") + d[32:]
    return i[:32]


def ecdsa_sign(key, digest):
    """RFC 6979 nonce, low S, DER."""
    z = (int.from_bytes(digest, "big") % SN).to_bytes(32, "big")
    k, v = bytes(32), b"\x01" * 32
    for sep in (b"\x00", b"\x01"):
        k = hmac.digest(k, v + sep + key + z, "sha256")
        v = hmac.digest(k, v, "sha256")
    v = hmac.digest(k, v, "sha256")
    n = int.from_bytes(v, "big")  # out of range with chance 2^-128: not handled
    r = _pmul(n)[0] % SN
    s = pow(n, -1, SN) * (int.from_bytes(z, "big") + r * int.from_bytes(key, "big")) % SN
    s = min(s, SN - s)
    def integer(x):
        b = x.to_bytes(x.bit_length() // 8 + 1, "big")
        return b"\x02" + bytes([len(b)]) + b
    body = integer(r) + integer(s)
    return b"\x30" + bytes([len(body)]) + body


def ecdsa_verify(pub, digest, der):
    try:
        if der[0] != 0x30 or der[1] != len(der) - 2 or der[2] != 2:
            return False
        n = der[3]
        r, s = int.from_bytes(der[4:4 + n], "big"), int.from_bytes(der[6 + n:], "big")
        if der[4 + n] != 2 or der[5 + n] != len(der) - 6 - n:
            return False
    except IndexError:
        return False
    x = int.from_bytes(pub[1:], "big")
    y = pow(x**3 + 7, (SP + 1) // 4, SP)
    if len(pub) != 33 or pub[0] not in (2, 3) or (y * y - x**3 - 7) % SP or not (0 < r < SN and 0 < s < SN):
        return False
    pt = (x, y if y % 2 == pub[0] % 2 else SP - y)
    w = pow(s, -1, SN)
    got = _padd(_pmul(int.from_bytes(digest, "big") * w % SN), _pmul(r * w % SN, pt))
    return got is not None and got[0] % SN == r


B32 = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"


def _b32_poly(values):
    chk = 1
    for v in values:
        top, chk = chk >> 25, (chk & 0x1FFFFFF) << 5 ^ v
        for i, g in enumerate((0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3)):
            chk ^= g if top >> i & 1 else 0
    return chk


def _hrp(h):
    return [ord(c) >> 5 for c in h] + [0] + [ord(c) & 31 for c in h]


def bech32m(hrp, data):
    v = int.from_bytes(data, "big") << (-len(data) * 8 % 5)
    n = -(-len(data) * 8 // 5)
    d = [v >> (5 * (n - 1 - i)) & 31 for i in range(n)]
    c = _b32_poly(_hrp(hrp) + d + [0] * 6) ^ 0x2BC830A3
    return hrp + "1" + "".join(B32[x] for x in d + [c >> 5 * (5 - i) & 31 for i in range(6)])


def self_test():
    """Published test vectors. Returns the names of the primitives checked."""
    h = bytes.fromhex
    checks = {
        "HKDF-SHA256 (RFC 5869 A.1)": hkdf(bytes(range(13)), b"\x0b" * 22, h("f0f1f2f3f4f5f6f7f8f9"), 42).hex() ==
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865",
        "HChaCha20 (xchacha-03 2.2.1)": hchacha20(bytes(range(32)), h("000000090000004a0000000031415927")) ==
        struct.pack("<8I", 0x423B4182, 0xFE7BB227, 0x50420ED3, 0x737D878A,
                    0xD5E4F9A0, 0x53A8748A, 0x13C42EC1, 0xDCECD326),
        "X25519 (RFC 7748 5.2)": x25519(h("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4"),
                                        h("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c")).hex() ==
        "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552",
        "Argon2id (RFC 9106 5.3)": argon2id(b"\x01" * 32, b"\x02" * 16, 3, 32, 4, 32, b"\x03" * 8, b"\x04" * 12).hex() ==
        "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659",
        "BIP-32 and secp256k1 (BIP-84 vector, m/84'/0'/0'/0/0)": ec_public(bip32(
            hashlib.pbkdf2_hmac("sha512", b"abandon " * 11 + b"about", b"mnemonic", 2048),
            [84 | HARD, HARD, HARD, 0, 0])).hex() ==
        "0330d54fd0dd420a6e5f8d3624f5f3482cae350f79d5f0753bf5beef9c2d91af3c",
        "RIPEMD-160 with SHA-256 (BIP-143, key and P2WPKH script)": hash160(
            h("025476c2e83188368da1ff3e292e7acafcdb3566bb0ad253f62fc70f07aeee6357")).hex() ==
        "1d0f172a0ecb48aee1be1f2687d2963ae33f71a1",
        "bech32m (BIP-350)": bech32m("a", b"") == "a1lqfn3a",
        "ECDSA (BIP-143, native P2WPKH)": ecdsa_sign(
            h("619c335025c7f4012e556c2a58b2506e30b8511b53ade95ea316fd8c3286feb9"),
            h("c37af31116d1b27caf68aae9e3ac82f1477929014d5b917657d0eb49478cb670")).hex() ==
        "304402203609e17b84f6a7d30c80bfa610b5b4542f32a8a0d5447a12fb1366d7f01cc44a"
        "0220573a954c4518331561406f90300e8f3358f51928d43c212a8caed02de67eebee",
        "ECDSA verify": ecdsa_verify(
            h("025476c2e83188368da1ff3e292e7acafcdb3566bb0ad253f62fc70f07aeee6357"),
            h("c37af31116d1b27caf68aae9e3ac82f1477929014d5b917657d0eb49478cb670"),
            h("304402203609e17b84f6a7d30c80bfa610b5b4542f32a8a0d5447a12fb1366d7f01cc44a"
              "0220573a954c4518331561406f90300e8f3358f51928d43c212a8caed02de67eebee")),
    }
    pt = (b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, "
          b"sunscreen would be it.")
    key, iv, aad = bytes(range(0x80, 0xA0)), bytes(range(0x40, 0x58)), h("50515253c0c1c2c3c4c5c6c7")
    sealed = xchacha_seal(key, iv, aad, pt)
    checks["XChaCha20-Poly1305 (xchacha-03 A.3.1)"] = (
        sealed[:16].hex() == "bd6d179d3e83d43b9576579493c0e939" and
        sealed[-16:].hex() == "c0875924c1c7987947deafd8780acf49" and xchacha_open(key, iv, aad, sealed) == pt)
    # draft-connolly-cfrg-xwing-kem-11, appendix C: (sk, eseed, SHA-256(pk), SHA-256(ct), ss)
    for n, (sk, eseed, pk_h, ct_h, ss) in enumerate(XWING_KAT, 1):
        pk = xwing_public(h(sk))
        got, ct = xwing_encaps(pk, h(eseed))
        checks[f"X-Wing with ML-KEM-768 (xwing-kem-11 C, vector {n})"] = (
            sha256(pk).hex() == pk_h and sha256(ct).hex() == ct_h and got.hex() == ss and
            xwing_decaps(h(sk), ct) == got)
    bad = [name for name, ok in checks.items() if not ok]
    if bad:
        raise SystemExit("FAIL primitive self-test: " + "; ".join(bad))
    return list(checks)


XWING_KAT = (
    ("7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26",
     "3cb1eea988004b93103cfb0aeefd2a686e01fa4a58e8a3639ca8a1e3f9ae57e2"
     "35b8cc873c23dc62b8d260169afa2f75ab916a58d974918835d25e6a435085b2",
     "2e816deebcd76c5c80d0cd2d174478871658e8e2ff42bc9d4a6e486372e856bb",
     "17cd532d657e44c897ca6583e548a5424fc70bf54f99515a4d2bcf99e3469f33",
     "d2df0522128f09dd8e2c92b1e905c793d8f57a54c3da25861f10bf4ca613e384"),
    ("badfd6dfaac359a5efbb7bcc4b59d538df9a04302e10c8bc1cbf1a0b3a5120ea",
     "17cda7cfad765f5623474d368ccca8af0007cd9f5e4c849f167a580b14aabdef"
     "aee7eef47cb0fca9767be1fda69419dfb927e9df07348b196691abaeb580b32d",
     "c42ba5f8430d7d2c83739338203819f090e8303ce9c8b02107c272bfa5376916",
     "1661ea86d608a1924ba30840cb0a65f13ae051e3aec9cf0f064efc0bc92f2154",
     "f2e86241c64d60f6649fbc6c5b7d17180b780a3f34355e64a85749949c45f150"),
    ("ef58538b8d23f87732ea63b02b4fa0f4873360e2841928cd60dd4cee8cc0d4c9",
     "22a96188d032675c8ac850933c7aff1533b94c834adbb69c6115bad4692d8619"
     "f90b0cdf8a7b9c264029ac185b70b83f2801f2f4b3f70c593ea3aeeb613a7f1b",
     "6b080d6b84f095342092fa7a22423e58bd681397ad0ef00eac92bd254db4fa95",
     "d3ca5578500344b5896cffc4fd740c9311946b82951df155e6fd86a7966b43c6",
     "953f7f4e8c5b5049bdc771d1dffada0dd961477d1a2ae0988baa7ea6898d893f"),
)

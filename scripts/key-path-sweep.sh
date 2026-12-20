#!/usr/bin/env bash
# Sweep the whole tree (Rust, Kotlin, Java, Swift, Slint) for key and
# encryption terms and print every file that is neither on the key list
# (scripts/key-paths.txt) nor named in "Swept and deliberately not listed"
# (docs/REVIEW.md, section 4). Exit 1 when any file is printed.
# `check-key-review.py --lint` runs this, so a new file that touches a
# secret fails CI until it is listed or given a one-line reason.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
TERMS='secureWindow|securePolicy|FLAG_SECURE|privacySensitive|set_window_secure|set_secure_screen|excludeFromAutofill|NSWindowSharingNone|isSecureTextEntry|SecureField|SecItem|KeyStore|Cipher|kSecAttr|setUserAuthenticationRequired|keychain::|store_secret|load_secret|delete_secret|derive_spending_key|tweaked_seckey|secret_key|SecretKey|seckey|[Mm]nemonic|[Ss]eed|xprv|\b[Ww]if\b|_[Ww]if\b|[a-z][Ww]if[A-Z_]|[Pp]assphrase|[Mm]l_?[Kk]em|MLKEM|ML-KEM'
files=$(git ls-files -z -- '*.rs' '*.kt' '*.java' '*.swift' '*.slint' | tr '\0' '\n' | grep -vE '(^|/)(vendor|build|target)/|/uniffi/|GraffitoKit/Sources/graffito_' || true)
[ -n "$files" ] || { echo "key-path-sweep: no source files found" >&2; exit 2; }
hits=$(printf '%s\n' "$files" | tr '\n' '\0' | xargs -0 grep -lE "$TERMS" 2>/dev/null || true)
python3 -I - "$hits" <<'PY'
import fnmatch, re, sys
hits = [h for h in sys.argv[1].split("\n") if h]
pats = [l.strip() for l in open("scripts/key-paths.txt") if l.strip() and not l.startswith("#")]
def listed(p):
    return any(p == x or (x.endswith("/") and p.startswith(x)) for x in pats)
rev = open("docs/REVIEW.md").read()
a = rev.index("### Swept and deliberately not listed")
z = rev.index("\n## ", a)
skip = []
for line in rev[a:z].splitlines():
    if line.startswith("- "):
        skip += [t for t in re.findall(r"`([^`\s]+)`", line) if "/" in t]
def skipped(p):
    return any(fnmatch.fnmatchcase(p, s) or (s.endswith("/") and p.startswith(s)) for s in skip)
bad = [h for h in hits if not listed(h) and not skipped(h)]
unused = [s for s in skip if not any(fnmatch.fnmatchcase(h, s) or (s.endswith("/") and h.startswith(s)) for h in hits)]
for h in bad:
    print("unlisted key-term hit: " + h)
for s in unused:
    print("not-listed pattern matches no hit (stale): " + s)
n_listed = sum(1 for h in hits if listed(h))
print("key-path-sweep: %d hit files, %d listed, %d deliberately not listed, %d unaccounted" % (
    len(hits), n_listed, sum(1 for h in hits if not listed(h) and skipped(h)), len(bad)), file=sys.stderr)
sys.exit(1 if bad or unused else 0)
PY

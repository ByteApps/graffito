#!/usr/bin/env python3
"""Static twin of IdentifiersTest: test tags in the native Android app come only from the generated list.

IdentifiersTest runs on the emulator, so a stray tag literal used to fail only after a full Android build and
~40 minutes of instrumentation (it caught `settings.node-health-caveat` in #102). This runs the same two text
checks in under a second, before anything builds:

1. every `const val X = "..."` in Ids.kt is a known identifier;
2. no string literal in the app sources that looks like an identifier (a known prefix, then dot-separated parts)
   is outside the list.

Known = graffito-shell/tests/snapshots/ids.txt, with `<n>` (digits) and `<key>` ([A-Za-z0-9_-]+) template parts,
the same rule as Flows.isKnown in FlowSpec.kt. The emulator test stays: it also checks every route's screen id.
Exit 1 with the offending lines; `--self-test` proves the checker fails on a planted literal and a planted constant.
"""
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
IDS_TXT = ROOT / "graffito-shell/tests/snapshots/ids.txt"
SRC = ROOT / "android/native/app/src/main/java"
IDS_KT = SRC / "com/byteapps/graffito/Ids.kt"
LITERAL = re.compile(r'"([a-z][a-z0-9-]*(?:\.[a-z0-9<>-]+)+)"')
CONST = re.compile(r'^\s*const val [A-Z0-9_]+\s*=\s*"([^"]+)"')


def known_ids():
    return [l.strip() for l in IDS_TXT.read_text().splitlines() if l.strip()]


def is_known(known, ident):
    if ident in known:
        return True
    ip = ident.split(".")
    for pattern in (k for k in known if "<" in k):
        pp = pattern.split(".")
        if len(pp) != len(ip):
            continue
        ok = True
        for p, i in zip(pp, ip):
            if p == "<n>":
                ok = bool(i) and i.isdigit()
            elif p == "<key>":
                ok = bool(re.fullmatch(r"[A-Za-z0-9_-]+", i))
            else:
                ok = p == i
            if not ok:
                break
        if ok:
            return True
    return False


def check(src: pathlib.Path, ids_kt: pathlib.Path, known):
    bad = []
    prefixes = {k.split(".")[0] for k in known}
    constants = 0
    for line in ids_kt.read_text().splitlines():
        m = CONST.match(line)
        if m:
            constants += 1
            if not is_known(known, m.group(1)):
                bad.append(f"Ids.kt: constant \"{m.group(1)}\" is not a generated identifier")
    seen = 0
    for f in sorted(src.rglob("*.kt")):
        if "/uniffi/" in str(f):
            continue
        for n, line in enumerate(f.read_text().splitlines(), 1):
            t = line.strip()
            if t.startswith("//") or t.startswith("*") or t.startswith("/*"):
                continue
            for m in LITERAL.finditer(line):
                s = m.group(1)
                if s.split(".")[0] not in prefixes:
                    continue
                seen += 1
                if not is_known(known, s):
                    bad.append(f"{f.relative_to(src)}:{n}: \"{s}\" is not a generated identifier")
    if seen < constants:
        bad.append(f"scan found {seen} identifier literals but Ids.kt has {constants} constants: the scan is broken")
    return bad, seen, constants


def self_test(known):
    with tempfile.TemporaryDirectory() as d:
        src = pathlib.Path(d) / "java"
        pkg = src / "com/byteapps/graffito"
        pkg.mkdir(parents=True)
        good = known[0] if "<" not in known[0] else next(k for k in known if "<" not in k)
        (pkg / "Ids.kt").write_text(f'object Ids {{\n    const val A = "{good}"\n}}\n')
        (pkg / "Screen.kt").write_text(f'val t = "{good}"\n')
        bad, _, _ = check(src, pkg / "Ids.kt", known)
        assert not bad, f"clean sources flagged: {bad}"
        prefix = good.split(".")[0]
        (pkg / "Screen.kt").write_text(f'val t = "{good}"\nval u = "{prefix}.not-a-real-id"\n')
        bad, _, _ = check(src, pkg / "Ids.kt", known)
        assert any("not-a-real-id" in b for b in bad), f"planted literal missed: {bad}"
        (pkg / "Screen.kt").write_text(f'val t = "{good}"\n')
        (pkg / "Ids.kt").write_text(f'object Ids {{\n    const val A = "{good}"\n    const val B = "{prefix}.made-up"\n}}\n')
        bad, _, _ = check(src, pkg / "Ids.kt", known)
        assert any("made-up" in b for b in bad), f"planted constant missed: {bad}"
    print("check-android-ids self-test: ok (clean passes, planted literal and planted constant fail)")


def main():
    known = known_ids()
    if "--self-test" in sys.argv:
        self_test(known)
        return 0
    bad, seen, constants = check(SRC, IDS_KT, known)
    if bad:
        print("check-android-ids: FAIL")
        for b in bad:
            print("  " + b)
        print("Register a new identifier in graffito-shell/src/ids.rs (then UPDATE_SNAPSHOTS=1 for ids.txt) and use the Ids constant.")
        return 1
    print(f"check-android-ids: ok ({constants} constants, {seen} identifier literals, all generated)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

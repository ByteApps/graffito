#!/usr/bin/env python3
"""Every driver id an Apple UI test looks for is still set somewhere in the Apple app.

The Apple UI suites (apple/GraffitoUITests, scripts/tests/mac_*.py) run only on this Mac, not in CI, so a renamed
id fails there an hour later or not at all. Two branches merged cleanly while one renamed `onboarding.door-create`
and the other added a test that tapped it; the test failed only after a full simulator run (#137). This checks in
under a second:

    every known identifier (graffito-shell/tests/snapshots/ids.txt) quoted in a UI test source also appears as a
    string literal in apple/Graffito.

Exceptions: `screen.<route>` ids, which the app builds from the route name, and the ids in ABSENT, which tests
look up only to assert that they are gone. Exit 1 with the offending lines; `--self-test` proves the checker fails
on a planted stale id.
"""
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
IDS_TXT = ROOT / "graffito-shell/tests/snapshots/ids.txt"
LITERAL = re.compile(r'"([a-z][a-z0-9-]*(?:\.[a-z0-9-]+)+)"')

# Looked up only to assert absence: the recovery-phrase screen has no Copy and no regenerate (docs/DESIGN.md).
ABSENT = {"ui.copy-text", "backup-words.regenerate-words"}


def test_sources(root):
    return sorted((root / "apple/GraffitoUITests").rglob("*.swift")) + sorted((root / "scripts/tests").glob("mac_*.py"))


def check(root):
    known = {l.strip() for l in (root / IDS_TXT.relative_to(ROOT)).read_text().splitlines() if l.strip()}
    app = "\n".join(p.read_text() for p in sorted((root / "apple/Graffito").rglob("*.swift")))
    set_in_app = set(LITERAL.findall(app))
    bad = []
    for path in test_sources(root):
        for n, line in enumerate(path.read_text().splitlines(), 1):
            for ident in LITERAL.findall(line):
                if ident in known and ident not in set_in_app and ident not in ABSENT and not ident.startswith("screen."):
                    bad.append(f"{path.relative_to(root)}:{n}: `{ident}` is not set anywhere in apple/Graffito")
    return bad


def self_test():
    with tempfile.TemporaryDirectory() as tmp:
        t = pathlib.Path(tmp)
        (t / "graffito-shell/tests/snapshots").mkdir(parents=True)
        (t / "graffito-shell/tests/snapshots/ids.txt").write_text("onboarding.door-create\nonboarding.door-create-device\nui.copy-text\nscreen.terms\n")
        (t / "apple/Graffito").mkdir(parents=True)
        (t / "apple/Graffito/A.swift").write_text('x.driverID("onboarding.door-create-device")\n')
        (t / "apple/GraffitoUITests").mkdir(parents=True)
        (t / "scripts/tests").mkdir(parents=True)
        ok = 'tapID(app, "onboarding.door-create-device"); id(app, "ui.copy-text"); id(app, "screen.terms")\n'
        (t / "apple/GraffitoUITests/T.swift").write_text(ok)
        if check(t):
            print("self-test FAIL: a clean tree was flagged:", check(t))
            return 1
        (t / "apple/GraffitoUITests/T.swift").write_text(ok + 'tapID(app, "onboarding.door-create")\n')
        if len(check(t)) != 1:
            print("self-test FAIL: the planted stale id was not caught")
            return 1
    print("check-apple-test-ids self-test: ok")
    return 0


def main():
    if "--self-test" in sys.argv:
        return self_test()
    bad = check(ROOT)
    for b in bad:
        print(f"::error::{b}")
    if bad:
        print(f"check-apple-test-ids: FAIL ({len(bad)})")
        return 1
    print("check-apple-test-ids: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())

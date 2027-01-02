#!/usr/bin/env python3
"""Split the native Android instrumentation suite into CI shards, by class.

    android-test-shard.py --index 0      # this shard's classes, comma-separated FQCNs
    android-test-shard.py --plan         # every shard with its classes and weight
    android-test-shard.py --check DIR               # every class has results under DIR (JUnit XML)
    android-test-shard.py --self-test

The number of shards is the length of the `shard: [...]` matrix list in
.github/workflows/ci.yml, its one place; --shards N tries another number.

Whole classes go to one shard, never single methods: the runner's own numShards
hashes methods, which would split a class's shared state (the real-node classes
fund, broadcast and wait in one test) across emulators.

Shards are balanced greedily (largest first) by each class's run time in
seconds: MEASURED holds the times from a CI run (refresh it with
`--timings DIR` on a run's downloaded JUnit results); a class not in it gets an
estimate (screenshot classes ~80 s a test, real-node classes ~50 s, others
~5 s). The times only balance; --check is what guarantees nothing is left out.
"""
import argparse, glob, os, re, sys
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TEST_DIR = os.path.join(ROOT, "android/native/app/src/androidTest/java/com/byteapps/graffito")
PACKAGE = "com.byteapps.graffito"
WORKFLOW = os.path.join(ROOT, ".github/workflows/ci.yml")

# Seconds per class on CI (API 36 x86_64 emulator), from PR #289's run 53220086778 (2027-01-02).
# The three NbkScreenshots classes were one of 1800 s there; theirs are that by three, and more for the pages added since.
# The plan refuses to run when this covers less than MIN_MEASURED of the classes.
MIN_MEASURED = 0.8
MEASURED = {
    "AskToUnlockRealModeTest": 55,
    "AuthPromptTest": 27,
    "CameraPreviewDisposeTest": 12,
    "EraseRealModeTest": 62,
    "FlowSpecTest": 1,
    "GateSelfTest": 53,
    "GoogleBackupLargeFontTest": 160,
    "GoogleBackupScreensTest": 198,
    "GoogleBackupScreenshotsTest": 595,
    "IdentifiersTest": 1,
    "ImportReplaceScreensTest": 37,
    "KeyboardFlagsTest": 67,
    "KeyboardInsetsTest": 71,
    "KeystoreFaultClassifierTest": 1,
    "KeystoreKeyLostTest": 17,
    "KeystoreLevelRealModeTest": 21,
    "KeystoreLevelTest": 67,
    "LargeFontSenderSheetTest": 22,
    "LeavingTheAppRealModeTest": 254,
    "NativeFlowTest": 15,
    "NativeScreensTest": 41,
    "NbkAddBitcoinScreenTest": 62,
    "NbkCardScreensTest": 232,
    "NbkCloseScreensTest": 260,  # not measured yet: as the other pages
    "NbkContactScreensTest": 257,
    "NbkListScreenTest": 150,
    "NbkNoteScreenTest": 255,
    "NbkNotebookScreenTest": 275,
    "NbkReviewScreenTest": 224,
    "NbkRootTest": 170,
    "NbkScreenshotsDarkTest": 700,
    "NbkScreenshotsLargeFontTest": 800,
    "NbkScreenshotsLightTest": 700,
    "NbkWriteScreenTest": 304,
    "OnboardingRealModeTest": 58,
    "OnboardingScreenshotsTest": 824,
    "PayFromRealModeTest": 113,
    "ReadPathScreensTest": 31,
    "RealEnvSafetyTest": 1,
    "RealModeFlowTest": 65,
    "RealModeNativeFlowTest": 93,
    "ReplaceKeyRealModeTest": 136,
    "ReviewRoundOneTest": 30,
    "ReviewRoundTwoTest": 2,
    "SavedWalletCreateGuardTest": 21,
    "ScannerScreensTest": 155,
    "ScannerWindowTest": 25,
    "ScreenshotSettingRealModeTest": 16,
    "ScreenshotSettingTest": 71,
    "ScreenshotsTest": 31,
    "SecretRedactionTest": 1,
    "ShellContractSmokeTest": 2,
    "StorageTest": 1,
    "TermsAcceptModeTest": 4,
    "TermsAcceptScreenshotsTest": 3,
    "WaveFiveARealModeTest": 48,
    "WaveFiveAScreensTest": 98,
    "WaveFiveAScreenshotsTest": 222,
    "WaveFiveBRealModeTest": 41,
    "WaveFiveBScreensTest": 56,
    "WaveFiveBScreenshotsTest": 155,
    "WaveFourRealModeTest": 34,
    "WaveFourScreensTest": 513,
    "WaveFourScreenshotsTest": 642,
    "WaveOneScreensTest": 137,
    "WaveSixRealModeTest": 148,
    "WaveSixScreensTest": 119,
    "WaveSixScreenshotsTest": 259,
    "WaveThreeRealModeTest": 71,
    "WaveThreeScreensTest": 267,
    "WaveThreeScreenshotsTest": 430,
    "WaveTwoPendingNoteTest": 74,
    "WaveTwoReviewRoundTest": 70,
    "WaveTwoScreensTest": 123,
    "WaveTwoScreenshotsTest": 376,
    "WelcomeBusyTest": 24,
}


def strangers(name, src):
    """The top-level classes with a @Test in `name`.kt that are not `name`: no shard would start them."""
    parts = re.split(r"(?m)^(?:[a-z]+ )*class (\w+)", src)
    return [c for c, body in zip(parts[1::2], parts[2::2]) if c != name and re.search(r"@Test\b", body)]


def classes(test_dir=TEST_DIR):
    """(simple name, weight) for every file that declares a @Test."""
    out = []
    for path in sorted(glob.glob(os.path.join(test_dir, "*.kt"))):
        src = open(path, encoding="utf-8").read()
        tests = len(re.findall(r"@Test\b", src))
        if not tests:
            continue
        name = os.path.splitext(os.path.basename(path))[0]
        if strangers(name, src):
            raise SystemExit(f"::error::{name}.kt: give {', '.join(strangers(name, src))} a file of its own, or it never runs")
        if name in MEASURED:
            weight = MEASURED[name]
        elif "Screenshots" in name:
            weight = 80 * tests
        elif "RealMode" in name:
            weight = 50 * tests
        else:
            weight = 5 * tests
        out.append((name, weight))
    return out


def matrix_shards(text):
    """How many shards the workflow's one `shard: [0, 1, ...]` matrix list starts."""
    lists = re.findall(r"^\s*shard: \[([\d, ]+)\]", text, re.M)
    if len(lists) != 1:
        raise SystemExit(f"::error::expected one 'shard: [...]' matrix list in ci.yml, found {len(lists)}")
    got = [int(x) for x in lists[0].split(",")]
    if got != list(range(len(got))):
        raise SystemExit(f"::error::the shard matrix must count 0, 1, 2, ... without gaps, got {got}")
    return len(got)


def workflow_shards():
    with open(WORKFLOW, encoding="utf-8") as f:
        return matrix_shards(f.read())


def plan(shards, entries):
    bins = [[0, []] for _ in range(shards)]
    for name, weight in sorted(entries, key=lambda e: (-e[1], e[0])):
        b = min(bins, key=lambda x: (x[0], len(x[1])))
        b[0] += weight
        b[1].append(name)
    return bins


def timings(results_dir):
    """Seconds per class in downloaded JUnit results, as a MEASURED table."""
    t = {}
    for f in glob.glob(os.path.join(results_dir, "**", "TEST-*.xml"), recursive=True):
        for tc in ET.parse(f).getroot().iter("testcase"):
            c = (tc.get("classname") or "").rsplit(".", 1)[-1]
            t[c] = t.get(c, 0.0) + float(tc.get("time") or 0)
    print("MEASURED = {")
    for c in sorted(t):
        print(f'    "{c}": {max(1, round(t[c]))},')
    print("}")
    return 0


def check(results_dir, entries, annotate=True):
    seen = set()
    for f in glob.glob(os.path.join(results_dir, "**", "TEST-*.xml"), recursive=True):
        for tc in ET.parse(f).getroot().iter("testcase"):
            seen.add((tc.get("classname") or "").rsplit(".", 1)[-1])
    missing = [n for n, _ in entries if n not in seen]
    if missing:
        print(f"{'::error::' if annotate else ''}no results for {len(missing)} test class(es): {', '.join(missing)}")
        return 1
    print(f"every one of {len(entries)} test classes has results")
    return 0


def self_test():
    import tempfile
    entries = [("A", 50), ("B", 40), ("C", 30), ("D", 20), ("E", 10)]
    bins = plan(2, entries)
    names = sorted(n for _, ns in bins for n in ns)
    assert names == ["A", "B", "C", "D", "E"], names          # every class exactly once
    assert {w for w, _ in bins} == {80, 70}, bins             # greedy balance
    assert plan(3, entries) == plan(3, list(reversed(entries)))  # order-independent
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "TEST-x.xml"), "w") as f:
            f.write('<testsuite><testcase classname="%s.A" name="t"/><testcase classname="%s.B" name="t"/></testsuite>' % (PACKAGE, PACKAGE))
        assert check(d, [("A", 1), ("B", 1)]) == 0
        assert check(d, [("A", 1), ("B", 1), ("C", 1)], annotate=False) == 1  # a class with no results fails
    assert matrix_shards("      matrix:\n        shard: [0, 1, 2]\n") == 3
    for bad in ("", "shard: [0, 2]\n", "shard: [1, 2]\n", "shard: [0]\nshard: [0, 1]\n"):
        try:
            matrix_shards(bad)
        except SystemExit:
            continue
        raise AssertionError(f"accepted {bad!r}")
    one = "class A {\n    @Test fun a() {}\n    class In {}\n}\n"
    assert strangers("A", one + "class Helper {}\n") == []
    assert strangers("A", one + "internal class B {\n    @Test fun b() {}\n}\n") == ["B"]  # was never run (2026-12-28)
    real = classes()
    assert real, "found no test classes"
    assert len({n for n, _ in real}) == len(real)
    shards = workflow_shards()
    planned = sorted(n for _, ns in plan(shards, real) for n in ns)
    assert planned == sorted(n for n, _ in real)  # the real plan: every class exactly once
    print(f"self-test ok ({len(real)} classes in the suite, {shards} shards)")
    return 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--shards", type=int, help="default: the matrix list in ci.yml")
    ap.add_argument("--index", type=int)
    ap.add_argument("--plan", action="store_true")
    ap.add_argument("--check")
    ap.add_argument("--timings")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    if a.timings:
        return timings(a.timings)
    entries = classes()
    if a.check:
        return check(a.check, entries)
    # Gate: the plan must come from measured times. MEASURED shipped empty in
    # #117, every class fell back to a guess, and shards drifted to 19 vs 31
    # minutes unnoticed (2026-12-19). New classes may be missing until the next
    # refresh; most of the suite may not.
    names = [n for n, _ in entries]
    have = sum(1 for n in names if n in MEASURED)
    if names and have / len(names) < MIN_MEASURED:
        print(f"::error::MEASURED covers {have} of {len(names)} test classes (need {MIN_MEASURED:.0%}); "
              "refresh it with --timings on a CI run's JUnit results", file=sys.stderr)
        return 1
    missing = [n for n in names if n not in MEASURED]
    if missing:
        print(f"::warning::not in MEASURED (estimated): {' '.join(missing)}", file=sys.stderr)
    shards = a.shards if a.shards is not None else workflow_shards()
    if shards < 1:
        ap.error("--shards must be at least 1")
    bins = plan(shards, entries)
    if a.plan:
        for i, (w, ns) in enumerate(bins):
            print(f"shard {i}: weight {w}, {len(ns)} classes: {' '.join(sorted(ns))}")
        return 0
    if a.index is None or not 0 <= a.index < shards:
        ap.error("--index must be in 0..shards-1")
    print(",".join(f"{PACKAGE}.{n}" for n in sorted(bins[a.index][1])))
    return 0


if __name__ == "__main__":
    sys.exit(main())

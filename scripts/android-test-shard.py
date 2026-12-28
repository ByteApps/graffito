#!/usr/bin/env python3
"""Split the native Android instrumentation suite into CI shards, by class.

    android-test-shard.py --shards 4 --index 0      # this shard's classes, comma-separated FQCNs
    android-test-shard.py --shards 4 --plan         # every shard with its classes and weight
    android-test-shard.py --check DIR               # every class has results under DIR (JUnit XML)
    android-test-shard.py --self-test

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

# Seconds per class on CI (API 36 x86_64 emulator), from PR #246's run (2026-12-27).
# The plan refuses to run when this covers less than MIN_MEASURED of the classes.
MIN_MEASURED = 0.8
MEASURED = {
    "AskToUnlockRealModeTest": 46,
    "AuthPromptTest": 19,
    "CameraPreviewDisposeTest": 13,
    "EraseRealModeTest": 83,
    "FlowSpecTest": 1,
    "GateSelfTest": 50,
    "IdentifiersTest": 1,
    "ImportReplaceScreensTest": 33,
    "KeyboardFlagsTest": 56,
    "KeyboardInsetsTest": 54,
    "KeystoreFaultClassifierTest": 1,
    "KeystoreKeyLostTest": 16,
    "KeystoreLevelRealModeTest": 16,
    "KeystoreLevelTest": 53,
    "LargeFontSenderSheetTest": 10,
    "LeavingTheAppRealModeTest": 237,
    "NativeFlowTest": 9,
    "NativeScreensTest": 28,
    "OnboardingRealModeTest": 48,
    "OnboardingScreenshotsTest": 722,
    "PayFromRealModeTest": 91,
    "ReadPathScreensTest": 37,
    "RealEnvSafetyTest": 1,
    "RealModeFlowTest": 53,
    "RealModeNativeFlowTest": 69,
    "ReplaceKeyRealModeTest": 165,
    "ReviewRoundOneTest": 22,
    "ReviewRoundTwoTest": 2,
    "SavedWalletCreateGuardTest": 19,
    "ScannerScreensTest": 92,
    "ScannerWindowTest": 20,
    "ScreenshotSettingRealModeTest": 13,
    "ScreenshotSettingTest": 49,
    "ScreenshotsTest": 27,
    "SecretRedactionTest": 1,
    "ShellContractSmokeTest": 1,
    "StorageTest": 1,
    "TermsAcceptModeTest": 2,
    "WaveFiveARealModeTest": 40,
    "WaveFiveAScreensTest": 88,
    "WaveFiveAScreenshotsTest": 215,
    "WaveFiveBRealModeTest": 32,
    "WaveFiveBScreensTest": 46,
    "WaveFiveBScreenshotsTest": 158,
    "WaveFourRealModeTest": 32,
    "WaveFourScreensTest": 316,
    "WaveFourScreenshotsTest": 646,
    "WaveOneScreensTest": 112,
    "WaveSixRealModeTest": 114,
    "WaveSixScreensTest": 82,
    "WaveSixScreenshotsTest": 229,
    "WaveThreeRealModeTest": 79,
    "WaveThreeScreensTest": 296,
    "WaveThreeScreenshotsTest": 413,
    "WaveTwoPendingNoteTest": 78,
    "WaveTwoReviewRoundTest": 47,
    "WaveTwoScreensTest": 89,
    "WaveTwoScreenshotsTest": 374,
    "WelcomeBusyTest": 20,
}


def classes(test_dir=TEST_DIR):
    """(simple name, weight) for every file that declares a @Test."""
    out = []
    for path in sorted(glob.glob(os.path.join(test_dir, "*.kt"))):
        src = open(path, encoding="utf-8").read()
        tests = len(re.findall(r"@Test\b", src))
        if not tests:
            continue
        name = os.path.splitext(os.path.basename(path))[0]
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
    real = classes()
    assert real, "found no test classes"
    assert len({n for n, _ in real}) == len(real)
    print(f"self-test ok ({len(real)} classes in the suite)")
    return 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--shards", type=int, default=4)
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
    bins = plan(a.shards, entries)
    if a.plan:
        for i, (w, ns) in enumerate(bins):
            print(f"shard {i}: weight {w}, {len(ns)} classes: {' '.join(sorted(ns))}")
        return 0
    if a.index is None or not 0 <= a.index < a.shards:
        ap.error("--index must be in 0..shards-1")
    print(",".join(f"{PACKAGE}.{n}" for n in sorted(bins[a.index][1])))
    return 0


if __name__ == "__main__":
    sys.exit(main())

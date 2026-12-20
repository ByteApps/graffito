#!/usr/bin/env python3
"""Print JUnit totals (tests / failures / errors / skipped) for a results dir and
enforce a floor on the test count.

Usage: junit-totals.py RESULTS_DIR [--floor N] [--newer-than FILE] [--label TEXT]

Walks RESULTS_DIR for TEST-*.xml (AGP connected-test results). Prints one line,
appends a markdown line to $GITHUB_STEP_SUMMARY when set, and exits 1 when no
result files exist or the total is below --floor (an empty or partial run must
not pass). It also names every failing or erroring test with the first line of
its message (a `::error` annotation in GitHub Actions, and the step summary) and
exits 1 for them, so `gh run view --log-failed` always shows which tests failed:
a W6 run once failed after 14 minutes with no test named anywhere in the log.
Standard library only.
"""
import argparse, glob, os, sys
import xml.etree.ElementTree as ET


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--floor", type=int, default=0)
    ap.add_argument("--newer-than", default=None, help="ignore result files not newer than this file (stale runs)")
    ap.add_argument("--label", default="Android instrumentation tests")
    a = ap.parse_args()

    cutoff = os.path.getmtime(a.newer_than) if a.newer_than and os.path.exists(a.newer_than) else None
    files = sorted(glob.glob(os.path.join(a.dir, "**", "TEST-*.xml"), recursive=True))
    if cutoff is not None:
        files = [f for f in files if os.path.getmtime(f) >= cutoff]
    t = f = e = s = 0
    failed = []  # (class.name, first message line)
    for path in files:
        root = ET.parse(path).getroot()
        suites = [root] if root.tag == "testsuite" else root.iter("testsuite")
        for su in suites:
            t += int(su.get("tests", 0)); f += int(su.get("failures", 0))
            e += int(su.get("errors", 0)); s += int(su.get("skipped", 0))
            for tc in su.iter("testcase"):
                for bad in list(tc.findall("failure")) + list(tc.findall("error")):
                    msg = (bad.get("message") or bad.text or "").strip().splitlines()
                    failed.append((f"{tc.get('classname', '?')}.{tc.get('name', '?')}", msg[0][:300] if msg else ""))
    line = f"{a.label}: {t} tests, {f} failures, {e} errors, {s} skipped ({len(files)} result files)"
    problems = []
    if not files:
        problems.append(f"no TEST-*.xml under {a.dir}")
    if t < a.floor:
        problems.append(f"{t} tests is below the floor of {a.floor}")
    if failed:
        problems.append(f"{len(failed)} failing test(s)")
    print(line)
    gha = os.environ.get("GITHUB_ACTIONS") == "true"
    for name, msg in failed:
        print(f"::error title=Failed test {name}::{name}: {msg}" if gha else f"FAILED {name}: {msg}")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a") as fh:
            fh.write(f"### {a.label}\n\n| tests | failures | errors | skipped |\n|---|---|---|---|\n| {t} | {f} | {e} | {s} |\n\n")
            for p in problems:
                fh.write(f"**FAIL: {p}**\n\n")
            for name, msg in failed:
                fh.write(f"- `{name}`: {msg}\n")
    for p in problems:
        print(f"FAIL: {p}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())

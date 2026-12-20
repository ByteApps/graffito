#!/usr/bin/env python3
"""DESIGN.md's known-defects list keeps stable labels.

The list was a numbered Markdown list. GitHub renumbers a numbered list from 1 as fixed items are deleted, so the
number a PR or a code comment quoted stopped matching what readers saw. Each defect now carries a label (D and a number)
that is retired when the defect is fixed and never reused. This check fails when the section has a numbered item, a
duplicate label, or a "next unused label" line that is not above every label in use. It cannot see a next label lowered after the highest defect was fixed;
DESIGN.md says that number never goes down.

Usage: check-design-defects.py [path]   |   check-design-defects.py --self-test
"""
import re
import sys

HEAD = "## Known defects against this guide"


def problems(text):
    out = []
    if HEAD not in text:
        return [f"no '{HEAD}' section"]
    sec = text.split(HEAD, 1)[1]
    sec = re.split(r"(?m)^## ", sec, maxsplit=1)[0]
    for line in sec.splitlines():
        if re.match(r"^([-*+] |\s*\d+[.)] )", line) and not re.match(r"^- \*\*D\d+\.\*\* ", line):
            out.append(f"list item without a '- **Dn.** ' label: {line[:60]}")
    labels = [int(n) for n in re.findall(r"(?m)^- \*\*D(\d+)\.\*\* ", sec)]
    dups = sorted({n for n in labels if labels.count(n) > 1})
    if dups:
        out.append("duplicate labels: " + ", ".join(f"D{n}" for n in dups))
    nxt = re.search(r"next unused label: D(\d+)", sec, re.I)
    if not nxt:
        out.append("no 'next unused label: Dn' line")
    elif labels and int(nxt.group(1)) <= max(labels):
        out.append(f"next unused label D{nxt.group(1)} is not above D{max(labels)}: raise it to D{max(labels) + 1}")
    return out


def self_test():
    good = f"{HEAD}\n\nA new defect takes the next unused label: D9.\n\n- **D1.** a\n- **D4.** b\n\n## Next\n1. fine here\n"
    cases = [
        (good, 0),
        (good.replace("- **D4.** b", "2. b"), 1),
        (good.replace("- **D4.** b", "- **D1.** b"), 1),
        (good.replace("D9.", "D4."), 1),
        (good.replace("the next unused label: D9.", "a new label."), 1),
        (good.replace("- **D4.** b", "- b"), 1),
        (good.replace("- **D4.** b", "- **D4** b"), 1),
        (good.replace("- **D4.** b", "* **D4.** b"), 1),
        (good.replace("- **D4.** b", "4) b"), 1),
        (good.replace("- **D4.** b", "  1. b"), 1),
        (good.replace("the next unused label: D9.", "Next unused label: D9."), 0),
        (good.replace("- **D4.** b", "- **D4.** b\n\n    | a | b |\n    |---|---|"), 0),
    ]
    for i, (text, want) in enumerate(cases):
        got = len(problems(text))
        if got != want:
            print(f"self-test case {i}: {got} problems, wanted {want}: {problems(text)}")
            return 1
    print("check-design-defects self-test: ok")
    return 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        sys.exit(self_test())
    path = sys.argv[1] if len(sys.argv) > 1 else "docs/DESIGN.md"
    found = problems(open(path, encoding="utf-8").read())
    for p in found:
        print(f"{path}: {p}")
    sys.exit(1 if found else 0)

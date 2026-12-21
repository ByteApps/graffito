#!/usr/bin/env python3
"""Append one review record to the local review ledger (never committed).

The ledger is JSON Lines, one object per review:
  {"pr":N,"sha":"<full>|null","at":"<iso>","kind":"code-review|key-review|design-review",
   "level":"medium","findings":{"important":n,"nit":n,"blocker":n,"fix":n,"note":n,"pre_existing":n,"other":n},
   "categories":["review-md",...],"policy_cites":n,"verdict":"..."}
`policy_cites` counts findings whose text cites REVIEW.md or CLAUDE.md.

Two ways in:
  sdlc-ledger-append.py --pr 153 --sha <full> --kind key-review --verdict APPROVE
  sdlc-ledger-append.py --pr 153 --sha <full> --kind code-review --level medium --stdin < findings.json
    (stdin is the JSON array a /code-review run prints; each item has "severity", optional "category")

A record is a duplicate, and is skipped, when (pr, sha or at, kind, level, and the verdict for key and design reviews) is already in the ledger.
"""
import argparse
import datetime as dt
import json
import os
import re
import subprocess
import sys
from pathlib import Path

DEFAULT_LEDGER = Path.home() / ".cache/claude-code-review/ByteApps-graffito/ledger.jsonl"
SEVERITIES = ("important", "nit", "blocker", "fix", "note", "pre_existing")
BUCKETS = SEVERITIES + ("other",)  # "other" holds any severity word not listed above
CITE_RE = re.compile(r"\b(REVIEW\.md|CLAUDE\.md)\b")


def now_iso():
    return dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def summarize_findings(items):
    """Counts by severity, the category list and the policy-cite count of a /code-review findings array."""
    counts = {k: 0 for k in BUCKETS}
    cats, cites = [], 0
    for it in items:
        if not isinstance(it, dict):
            continue
        sev = str(it.get("severity", "")).strip().lower().replace("-", "_").replace(" ", "_")
        counts[sev if sev in SEVERITIES else "other"] += 1
        cat = it.get("category")
        if cat:
            cats.append(str(cat))
        text = " ".join(str(it.get(k, "")) for k in ("summary", "failure_scenario"))
        if CITE_RE.search(text) and cat != "review-md":
            cites += 1
    return counts, cats, cites


def parse_findings_array(raw):
    """The findings array in `raw`: the whole text as JSON first, then a decode from each `[` (text before or
    after the array, or a `[` inside a sentence, does not matter). Prefers an array whose items carry a
    "severity". An empty array is a review with no findings only when it is the whole input (or the whole content of a
    ```json fence): a `[]` inside a sentence proves nothing. If the text mentions "severity" but no findings array
    parsed, the array is malformed and the answer is None, never "no findings"."""
    candidates = []
    try:
        whole = json.loads(raw)
        if isinstance(whole, list):
            candidates.append(whole)
    except ValueError:
        pass
    dec = json.JSONDecoder()
    for m in re.finditer(r"\[", raw):
        try:
            val, _ = dec.raw_decode(raw[m.start():])
        except ValueError:
            continue
        if isinstance(val, list):
            candidates.append(val)
    for c in candidates:
        if any(isinstance(x, dict) and "severity" in x for x in c):
            return c
    if re.search(r"[\"']severity[\"']", raw):
        return None  # findings were there but did not parse
    # No findings: the input is `[]`, or a line of its own holds `[]` (bare or inside a ```json fence) next to some prose.
    # A `[]` mid-sentence is not one of those.
    if re.search(r"(?m)^\s*(```(?:json)?\s*)?\[\s*\](\s*```)?\s*$", raw) or re.search(r"```(?:json)?\s*\[\s*\]\s*```", raw):
        return []
    return None


def read_ledger(path):
    out = []
    p = Path(path)
    if p.exists():
        for line in p.read_text().splitlines():
            line = line.strip()
            if line:
                try:
                    out.append(json.loads(line))
                except ValueError:
                    pass
    return out


def dedup_key(rec):
    kind = rec.get("kind")
    # Two verdicts on the same head are two records; code reviews carry no verdict.
    return (rec.get("pr"), rec.get("sha") or rec.get("at"), kind, rec.get("level") or "",
            "" if kind == "code-review" else rec.get("verdict") or "")


def append_record(path, rec):
    """Append rec unless its dedup key is already present. Returns True when written."""
    path = Path(path)
    existing = {dedup_key(r) for r in read_ledger(path)}
    if dedup_key(rec) in existing:
        return False
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "a") as f:
        f.write(json.dumps(rec, sort_keys=True) + "\n")
    return True


def head_sha(pr, repo):
    try:
        out = subprocess.run(["gh", "pr", "view", str(pr), "--repo", repo, "--json", "headRefOid", "--jq", ".headRefOid"],
                             capture_output=True, text=True, timeout=60).stdout.strip()
        return out or None
    except Exception:
        return None


def parse_findings_arg(s):
    out = {}
    for part in filter(None, (s or "").split(",")):
        k, _, v = part.partition("=")
        k = k.strip()
        if k not in BUCKETS:
            raise ValueError("unknown severity %r (use %s)" % (k, ", ".join(BUCKETS)))
        if not v.strip().isdigit():
            raise ValueError("count for %s must be a non-negative integer, got %r" % (k, v))
        out[k] = int(v)
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--pr", type=int, required=True)
    ap.add_argument("--sha", help="full head sha reviewed (required with --stdin; without it and without --at, the PR's current head; with --at and no --sha, none)")
    ap.add_argument("--kind", default="code-review", choices=["code-review", "key-review", "design-review"])
    ap.add_argument("--level", default=None, help="review effort level; default medium for code-review, empty for the other kinds")
    ap.add_argument("--at", help="ISO 8601 time (default now); stored as UTC")
    ap.add_argument("--verdict", default="")
    ap.add_argument("--findings", help="e.g. important=2,nit=1 (ignored with --stdin)")
    ap.add_argument("--category", action="append", default=[], help="repeatable (ignored with --stdin)")
    ap.add_argument("--stdin", action="store_true", help="read a /code-review JSON findings array from stdin")
    ap.add_argument("--repo", default="ByteApps/graffito")
    ap.add_argument("--ledger", default=os.environ.get("SDLC_LEDGER", str(DEFAULT_LEDGER)))
    a = ap.parse_args(argv)
    if a.sha and not re.fullmatch(r"[0-9a-f]{40}", a.sha):
        ap.error("--sha must be the full 40-character lowercase hex commit id, got %r (git rev-parse <ref> prints it)" % a.sha)
    if a.stdin and not a.sha:
        ap.error("--stdin needs --sha: the PR's current head may not be the commit that was reviewed")
    try:
        typed = parse_findings_arg(a.findings)
    except ValueError as e:
        ap.error(str(e))
    at = now_iso()
    if a.at:
        try:
            t = dt.datetime.fromisoformat(a.at.replace("Z", "+00:00"))
        except ValueError:
            ap.error("--at %r is not an ISO 8601 time" % a.at)
        at = (t if t.tzinfo else t.replace(tzinfo=dt.timezone.utc)).astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    # --at without --sha stores no sha (the record is keyed on its time); the PR's current head is never guessed in that case.
    sha = a.sha or (None if a.at else head_sha(a.pr, a.repo))
    if sha and not re.fullmatch(r"[0-9a-f]{40}", sha):
        sha = None  # gh answered with something that is not a commit id
    if not sha and not a.at:
        ap.error("no --sha given and the PR's head could not be read: give --sha, or --at to key the record on its time")
    level = a.level if a.level is not None else ("medium" if a.kind == "code-review" else "")

    cites = 0
    if a.stdin:
        items = parse_findings_array(sys.stdin.read())
        if items is None:
            ap.error("no JSON findings array found on stdin")
        counts, cats, cites = summarize_findings(items)
    else:
        counts = {k: 0 for k in BUCKETS}
        counts.update(typed)
        cats = list(a.category)
    rec = {"pr": a.pr, "sha": sha, "at": at, "kind": a.kind, "level": level,
           "findings": counts, "categories": cats, "policy_cites": cites, "verdict": a.verdict}
    wrote = append_record(a.ledger, rec)
    print(("appended" if wrote else "duplicate, skipped") + f": pr {a.pr} {a.kind} {(sha or 'no-sha')[:8]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

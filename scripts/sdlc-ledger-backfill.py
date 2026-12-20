#!/usr/bin/env python3
"""One-off: backfill the review ledger from Claude Code transcripts (JSONL files given as arguments).

  sdlc-ledger-backfill.py [--dry-run] [--ledger PATH] [--markers DIR] [--repo ByteApps/graffito] FILE.jsonl ...

Finds two kinds of review in a transcript:
  code-review  A `code-review` Skill call whose args hold https://github.com/<repo>/pull/N, and the background agent's
               task-notification that carries a JSON findings array with "severity" fields (an empty array is a
               review with no findings). Args that give only a number are skipped: those runs looked in the wrong repo.
  key-review / design-review
               A "Verdict: APPROVE | APPROVE WITH CHANGES | BLOCK(ED)" in the task-notification of an Agent call whose
               subagent_type is key-crypto-reviewer or design-reviewer, kept only when exactly one PR number (or one
               branch that gh maps to a PR) appears in that agent's prompt. Verdict text anywhere else (tool results,
               user or assistant messages, other agents) is ignored.

The reviewed head sha is not in a transcript. It is taken from the `<pr>-<sha>` marker file whose mtime is nearest the
review time (within 30 minutes of it); otherwise `sha` is null and the record is keyed on its timestamp.
Records are appended through sdlc-ledger-append.py, deduplicated on (pr, sha or at, kind, level, and the verdict for
key and design reviews); --dry-run checks the same against the ledger and reports what it would append. Prints counts only, never
transcript content.
"""
import argparse
import collections
import datetime as dt
import importlib.util
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("sdlc_ledger_append", HERE / "sdlc-ledger-append.py")
ledger = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ledger)

REVIEWERS = {"key-crypto-reviewer": "key-review", "design-reviewer": "design-review"}
LEVEL_RE = re.compile(r"(?<![\w-])(low|medium|high|xhigh|max)(?![\w-])")  # a standalone word, not part of --max-findings
VERDICT_RE = re.compile(r"Verdict\W{0,8}(APPROVE WITH CHANGES|APPROVE|BLOCKED|BLOCK)", re.I)
NOTIF_ID_RE = re.compile(r"<tool-use-id>([\w-]+)</tool-use-id>")
RESULT_RE = re.compile(r"<result>(.*?)</result>", re.S)
BRANCH_RE = re.compile(r"\bagent/[\w.-]+")
MATCH_WINDOW_S = 30 * 60


def rows_of(path):
    with open(path, errors="replace") as f:
        for line in f:
            line = line.strip()
            if line.startswith("{"):
                try:
                    yield json.loads(line)
                except ValueError:
                    pass


def text_of(content):
    if isinstance(content, str):
        return content
    parts = []
    for b in content or []:
        if isinstance(b, dict):
            if b.get("type") == "text":
                parts.append(b.get("text", ""))
            elif b.get("type") == "tool_result":
                c = b.get("content")
                parts.append(c if isinstance(c, str) else text_of(c))
    return "\n".join(parts)


def markers(dirpath):
    out = collections.defaultdict(list)
    d = Path(dirpath)
    if d.is_dir():
        for p in d.iterdir():
            m = re.fullmatch(r"(\d+)-([0-9a-f]{40})", p.name)
            if m:
                out[int(m.group(1))].append((p.stat().st_mtime, m.group(2)))
    return out


def at_key(rec):
    return (rec.get("pr"), rec.get("at"), rec.get("kind"), rec.get("level") or "")


def assign_shas(records, marks, used):
    """Give each code-review record the closest marker of its PR within the window that no other record has taken
    (one marker, one review). `used` holds the shas already taken and is updated."""
    for rec in sorted((x for x in records if x["kind"] == "code-review" and not x["sha"]), key=lambda x: x["at"]):
        t = dt.datetime.fromisoformat(rec["at"].replace("Z", "+00:00")).timestamp()
        free = [m for m in marks.get(rec["pr"], []) if m[1] not in used and abs(m[0] - t) <= MATCH_WINDOW_S]
        if free:
            best = min(free, key=lambda m: abs(m[0] - t))
            rec["sha"] = best[1]
            used.add(best[1])


def pr_from_branch(branch, repo, cache):
    if branch not in cache:
        try:
            out = subprocess.run(["gh", "pr", "list", "--repo", repo, "--state", "all", "--head", branch,
                                  "--json", "number", "--jq", ".[].number"], capture_output=True, text=True, timeout=60).stdout.split()
        except Exception:
            out = []
        cache[branch] = int(out[0]) if len(out) == 1 else None
    return cache[branch]


def prs_in(text, repo, cache):
    # A URL counts only for this repository; a bare number needs a "#" (or "PR #") and is not the start of a date.
    nums = {int(x) for x in re.findall(r"github\.com/%s/pull/(\d+)" % re.escape(repo), text)}
    nums |= {int(x) for x in re.findall(r"(?<![\w&/])#(\d{1,5})\b(?!-)", text)}
    if not nums:
        for b in set(BRANCH_RE.findall(text)):
            n = pr_from_branch(b, repo, cache)
            if n:
                nums.add(n)
    return nums


def scan(path, repo, marks, branch_cache, used=None):
    tool_uses, found, cr_by_id = {}, [], {}
    seen = set()
    for o in rows_of(path):
        msg = o.get("message")
        content = msg.get("content") if isinstance(msg, dict) else None
        if isinstance(content, list):
            for b in content:
                if isinstance(b, dict) and b.get("type") == "tool_use":
                    tool_uses[b["id"]] = b
        if o.get("type") != "user":
            continue
        text = text_of(content)
        at = o.get("timestamp")
        if not text or not at:
            continue
        m = NOTIF_ID_RE.search(text)
        tu = tool_uses.get(m.group(1)) if m else None
        res = RESULT_RE.search(text)
        body = res.group(1) if res else text
        # code-review findings
        if tu and tu["name"] == "Skill" and tu["input"].get("skill") == "code-review" and res:
            args = str(tu["input"].get("args", ""))
            pm = re.search(r"github\.com/%s/pull/(\d+)" % re.escape(repo), args)  # the URL names the repo; a bare number does not
            items = ledger.parse_findings_array(body)
            if pm and items is not None:
                # One review per tool-use id: the agent may notify again after being resumed, and its LAST
                # notification carries the final findings.
                pr = int(pm.group(1))
                counts, cats, cites = ledger.summarize_findings(items)
                lv = LEVEL_RE.search(args)
                cr_by_id[m.group(1)] = {"pr": pr, "sha": None, "at": at, "kind": "code-review",
                                        "level": lv.group(1) if lv else "medium", "findings": counts, "categories": cats,
                                        "policy_cites": cites, "verdict": ""}
            continue
        # reviewer verdicts: only from a reviewer agent's own notification
        kind = REVIEWERS.get(str(tu["input"].get("subagent_type", ""))) if tu and tu["name"] in ("Agent", "Task") else None
        vm = VERDICT_RE.search(body) if kind and res else None
        if vm:
            verdict = vm.group(1).upper()
            verdict = {"BLOCKED": "BLOCK"}.get(verdict, verdict)
            nums = prs_in(str(tu["input"].get("prompt", "")), repo, branch_cache)
            if len(nums) == 1:
                key = (kind, m.group(1), verdict)
                if key not in seen:
                    seen.add(key)
                    pr = nums.pop()
                    # Markers are code-review records; a verdict is keyed on its time, never on a marker's sha.
                    found.append({"pr": pr, "sha": None, "at": at, "kind": kind, "level": "",
                                  "findings": {k: 0 for k in ledger.BUCKETS}, "categories": [], "policy_cites": 0,
                                  "verdict": verdict})
    found += list(cr_by_id.values())
    assign_shas(found, marks, set() if used is None else used)
    return found


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--ledger", default=os.environ.get("SDLC_LEDGER", str(ledger.DEFAULT_LEDGER)))
    ap.add_argument("--markers", help="directory of <pr>-<sha> marker files (default: the ledger's directory)")
    ap.add_argument("--repo", default="ByteApps/graffito")
    ap.add_argument("--dry-run", action="store_true")
    a = ap.parse_args(argv)
    marks = markers(a.markers or Path(a.ledger).parent)
    cache, per = {}, collections.defaultdict(lambda: collections.Counter())
    skipped = 0
    dry_seen = {ledger.dedup_key(x) for x in ledger.read_ledger(a.ledger)} if a.dry_run else set()
    held = ledger.read_ledger(a.ledger)
    used = {x["sha"] for x in held if x.get("sha") and x.get("kind", "code-review") == "code-review"}  # markers already taken by a recorded review
    # A backfilled record is the same review whatever sha it carries: a re-run finds the marker taken, so the record comes
    # back with sha null and must still be recognised by (pr, at, kind, level).
    seen_at = {at_key(x) for x in held}
    for f in a.files:
        n_before = sum(sum(c.values()) for c in per.values())
        for rec in scan(f, a.repo, marks, cache, used):
            if at_key(rec) in seen_at:
                wrote = False
            elif a.dry_run:
                k = ledger.dedup_key(rec)
                wrote = k not in dry_seen
                dry_seen.add(k)
            else:
                wrote = ledger.append_record(a.ledger, rec)
            seen_at.add(at_key(rec))
            if wrote:
                per[rec["pr"]][rec["kind"] + ("" if rec["sha"] else "(sha null)")] += 1
            else:
                skipped += 1
        print("%s: %d new records" % (Path(f).name[:8], sum(sum(c.values()) for c in per.values()) - n_before))
    for pr in sorted(per):
        print("pr %d: %s" % (pr, ", ".join("%s x%d" % kv for kv in sorted(per[pr].items()))))
    print("total %d%s, %d duplicates skipped" % (sum(sum(c.values()) for c in per.values()),
                                                 " (dry run)" if a.dry_run else " appended", skipped))
    return 0


if __name__ == "__main__":
    sys.exit(main())

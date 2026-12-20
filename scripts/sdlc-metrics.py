#!/usr/bin/env python3
"""Health of the AI-assisted development loop: AI-native SDLC playbook indicators plus adapted DORA.

  scripts/sdlc-metrics.py [--since 2026-12-01] [--until <iso>] [--base native-ui] [--json]
  scripts/sdlc-metrics.py --self-test

Sources: `gh` (PRs, workflow runs, jobs, annotations), `git` (the gate list), and two local files that are
never committed, in $HOME/.cache/claude-code-review/ByteApps-graffito/: ledger.jsonl (one record per review,
see scripts/sdlc-ledger-append.py), the empty `<pr>-<sha>` marker files (mtime = review time), and an optional
ci-watch.jsonl, one record per triaged CI failure: {"at","run","pr","outcome","paged":bool}.

Every metric carries its definition, its source and a `kind`: measured, proxy, mixed or not recorded.
"""
import argparse
import datetime as dt
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = "ByteApps/graffito"
LEDGER_DIR = Path.home() / ".cache/claude-code-review/ByteApps-graffito"
INFRA_RE = re.compile(r"not acquired by runner|lost communication", re.I)
POLICY_RE = re.compile(r"\b(REVIEW\.md|CLAUDE\.md)\b")
FIX_RE = re.compile(r"\b(fix(es|ed)?|repair(s|ed)?|hotfix|regress\w*|follow-?up)\b[^\n]{0,60}?#(\d+)", re.I)
MAIN_BUG_RE = re.compile(r"(bug (on|in) `?main`?|`?main`? bug|broke `?main`?|break(s|ing)? `?main`?)", re.I)
PERIOD_DAYS = {"week": 7, "month": 30}
PERIOD_DEFAULT = os.environ.get("SDLC_METRICS_PERIOD", "week")  # the one place the default review period is set
API_CAP = 600  # annotation/job calls per run of this script


# ---- the two seams the self-test swaps -------------------------------------------------------------

def run_gh(args):
    r = subprocess.run(["gh"] + args, capture_output=True, text=True, timeout=180)
    if r.returncode != 0:
        raise RuntimeError("gh %s: %s" % (" ".join(args[:3]), r.stderr.strip()[:200]))
    return r.stdout


def run_git(args):
    r = subprocess.run(["git"] + args, capture_output=True, text=True, timeout=120)
    return r.stdout if r.returncode == 0 else ""


def gh_json(args):
    out = run_gh(args).strip()
    return json.loads(out) if out else []


# ---- small helpers ---------------------------------------------------------------------------------

def ts(s):
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00")) if s else None


def hours(a, b):
    return (b - a).total_seconds() / 3600.0


def pct(vals, p):
    v = sorted(vals)
    if not v:
        return None
    k = (len(v) - 1) * p
    lo = int(k)
    hi = min(lo + 1, len(v) - 1)
    return v[lo] + (v[hi] - v[lo]) * (k - lo)


def med(vals):
    return statistics.median(vals) if vals else None


def mean(vals):
    return sum(vals) / len(vals) if vals else None


def r(x, n=2):
    return None if x is None else round(x, n)


def share(num, den):
    return {"count": num, "of": den, "share": r(num / den, 3) if den else None}


def is_merge_commit(c):
    return c.get("messageHeadline", "").startswith("Merge ")


def commit_time(c):
    return ts(c.get("committedDate") or c.get("authoredDate"))


# ---- collection (everything that touches gh/git) ---------------------------------------------------

def collect(repo, base, since, until, bounds=()):
    raw = {}
    window = "%s..%s" % (since.strftime("%Y-%m-%dT%H:%M:%SZ"), until.strftime("%Y-%m-%dT%H:%M:%SZ"))
    fields = "number,title,body,createdAt,mergedAt,headRefName"
    raw["prs"] = gh_json(["pr", "list", "--repo", repo, "--base", base, "--state", "merged", "--search",
                          "merged:" + window, "--limit", "1000", "--json", fields])
    for p in raw["prs"]:  # commits are fetched per PR: asking for them in the list trips GitHub's node limit
        p["commits"] = gh_json(["pr", "view", str(p["number"]), "--repo", repo, "--json", "commits"]).get("commits", [])
    raw["main_prs"] = gh_json(["pr", "list", "--repo", repo, "--base", "main", "--state", "merged", "--search",
                               "merged:" + window, "--limit", "1000", "--json", "number,mergedAt"])
    out = run_gh(["api", "repos/%s/commits?sha=main&since=%s&until=%s&per_page=100" % (
        repo, since.strftime("%Y-%m-%dT%H:%M:%SZ"), until.strftime("%Y-%m-%dT%H:%M:%SZ")), "--paginate",
        "--jq", ".[] | .commit.committer.date"])
    raw["main_commits"] = [l for l in out.split() if l]
    early = (since - dt.timedelta(days=14)).strftime("%Y-%m-%d")
    raw["runs"] = gh_json(["run", "list", "--repo", repo, "--workflow", "CI", "--created", ">=" + early, "--limit", "1500",
                           "--json", "databaseId,headSha,headBranch,event,conclusion,status,createdAt,updatedAt,attempt"])
    # Attempt-level detail for runs that failed, were cancelled, or were re-run.
    raw["attempts"] = {}   # run id -> {attempt: {"conclusion","updated_at","jobs":[...]}}
    raw["annotations"] = {}  # job id -> [messages]
    calls = 0
    for run in raw["runs"]:
        n = int(run.get("attempt") or 1)
        if not (n > 1 or run.get("conclusion") in ("failure", "cancelled")) or calls > API_CAP:
            continue
        rid = run["databaseId"]
        per = {}
        for k in range(1, n + 1):
            if k < n:
                meta = gh_json(["api", "repos/%s/actions/runs/%s/attempts/%d" % (repo, rid, k)])
                concl, upd = meta.get("conclusion"), meta.get("updated_at")
            else:
                concl, upd = run.get("conclusion"), run.get("updatedAt")
            jobs = gh_json(["api", "repos/%s/actions/runs/%s/attempts/%d/jobs?per_page=100" % (repo, rid, k)]).get("jobs", [])
            calls += 2
            per[k] = {"conclusion": concl, "updated_at": upd, "jobs": jobs}
            for j in jobs:
                if j.get("conclusion") in ("failure", "cancelled") and calls <= API_CAP:
                    a = gh_json(["api", "repos/%s/check-runs/%s/annotations" % (repo, j["id"])])
                    calls += 1
                    raw["annotations"][j["id"]] = [str(x.get("message", "")) for x in a]
        raw["attempts"][rid] = per
    raw["api_cap_hit"] = calls > API_CAP
    # Gate-list snapshots: the tip, and just before each boundary a window can start at.
    raw["gates_at"] = {"tip": gate_entries(base, None)}
    for b in set(bounds) | {since}:
        raw["gates_at"][b.isoformat()] = gate_entries(base, b)
    return raw


def gate_entries(base, when):
    """Gate list at the tip of origin/<base> (when=None), or just before `when`. docs/gates.d/ if present, else REVIEW.md s.6."""
    ref = "origin/" + base
    if not run_git(["rev-parse", "--verify", "-q", ref]).strip():
        ref = base
    if when is not None:
        rev = run_git(["rev-list", "-1", "--before=" + when.strftime("%Y-%m-%dT%H:%M:%SZ"), ref]).strip()
        if not rev:
            return {"format": "none", "entries": []}
    else:
        rev = ref
    files = [f for f in run_git(["ls-tree", "-r", "--name-only", rev, "docs/gates.d"]).split("\n") if f.strip()]
    if files:
        return {"format": "gates.d", "entries": sorted(files)}
    text = run_git(["show", rev + ":docs/REVIEW.md"])
    if not text:
        return {"format": "none", "entries": []}
    m = re.search(r"^## 6\..*?(?=^## 7\.|\Z)", text, re.S | re.M)
    entries = [l[2:90] for l in (m.group(0).splitlines() if m else []) if l.startswith("- ")]
    return {"format": "review-md-s6", "entries": entries}


# ---- local ledger ----------------------------------------------------------------------------------

def load_ledger(ledger_path):
    d = Path(ledger_path).parent
    recs = []
    if Path(ledger_path).exists():
        for line in Path(ledger_path).read_text().splitlines():
            try:
                rec = json.loads(line)
            except ValueError:
                continue
            if isinstance(rec, dict) and "pr" in rec:
                recs.append(rec)
    have = {(x["pr"], x.get("sha"), x.get("kind")) for x in recs}
    if d.is_dir():
        for p in d.iterdir():
            m = re.fullmatch(r"(\d+)-([0-9a-f]{40})", p.name)
            if m and (int(m.group(1)), m.group(2), "code-review") not in have:
                at = dt.datetime.fromtimestamp(p.stat().st_mtime, dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
                recs.append({"pr": int(m.group(1)), "sha": m.group(2), "at": at, "kind": "code-review",
                             "findings": None, "categories": [], "marker": True})
    return recs


def load_ci_watch(ledger_path):
    p = Path(ledger_path).parent / "ci-watch.jsonl"
    out = []
    if p.exists():
        for line in p.read_text().splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                pass
    return out


# ---- metrics ---------------------------------------------------------------------------------------

def metric(mid, name, group, definition, source, kind, value, notes=""):
    return {"id": mid, "name": name, "group": group, "definition": definition, "source": source,
            "kind": kind, "value": value, "notes": notes}


def compute(raw, ledger, ci_watch, since, until, base):
    prs = raw["prs"]
    pr_nums = {p["number"] for p in prs}
    win_runs = [x for x in raw["runs"] if since <= ts(x["createdAt"]) < until]
    days = max((until - since).total_seconds() / 86400.0, 1e-9)
    by_pr_records = {}
    for rec in ledger:
        if rec["pr"] in pr_nums:
            by_pr_records.setdefault(rec["pr"], []).append(rec)
    runs_by_branch = {}
    for run in raw["runs"]:
        if run.get("event") == "pull_request":
            runs_by_branch.setdefault(run["headBranch"], []).append(run)

    info = {}
    for p in prs:
        created, merged = ts(p["createdAt"]), ts(p["mergedAt"])
        commits = p.get("commits") or []
        real = [c for c in commits if not is_merge_commit(c)]
        pruns = sorted((x for x in runs_by_branch.get(p["headRefName"], [])
                        if created - dt.timedelta(minutes=2) <= ts(x["createdAt"]) <= merged + dt.timedelta(minutes=2)),
                       key=lambda x: x["createdAt"])
        recs = sorted(by_pr_records.get(p["number"], []), key=lambda x: x["at"])
        cr = [x for x in recs if x.get("kind", "code-review") == "code-review"]
        info[p["number"]] = {"pr": p, "created": created, "merged": merged, "commits": commits, "real": real,
                             "runs": pruns, "recs": recs, "cr": cr}

    # A1 first-pass merge
    measured, proxy, strict = [], [], []
    for n, i in sorted(info.items()):
        if i["cr"]:
            first = ts(i["cr"][0]["at"])
            after = [c for c in i["real"] if commit_time(c) > first]
            rounds = len({x.get("sha") or x["at"] for x in i["cr"]})
            measured.append(not after or rounds == 1)
            strict.append(not after and rounds == 1)
        elif i["runs"]:
            proxy.append(len({x["headSha"] for x in i["runs"]}) == 1)
    a1 = metric(
        "A1", "Share of changes that merge from the first implementation pass", "playbook",
        "Merged PRs with a review record (ledger or marker): no non-merge commit after the first review marker, OR exactly one "
        "code-review round (distinct reviewed sha). Without any record: the PR's CI only ever saw one head sha (proxy). "
        "`strict` requires both conditions.",
        "ledger.jsonl + marker files, gh PR commits, gh CI runs", "mixed",
        {"measured": share(sum(measured), len(measured)), "strict_measured": share(sum(strict), len(strict)),
         "proxy": share(sum(proxy), len(proxy)),
         "combined": share(sum(measured) + sum(proxy), len(measured) + len(proxy))},
        "Merge commits (headline starts 'Merge ') are not counted as pushes after review. Measured only for PRs reviewed since the ledger began.")

    # A2 rework
    rounds_l, after_open = [], []
    for n, i in sorted(info.items()):
        if i["cr"]:
            rounds_l.append(len({x.get("sha") or x["at"] for x in i["cr"]}))
        after_open.append(len([c for c in i["real"] if commit_time(c) > i["created"]]))
    a2 = metric(
        "A2", "Rework cycles per change", "playbook",
        "Review rounds (distinct code-review shas) per reviewed merged PR, and non-merge commits committed after the PR was opened, per merged PR.",
        "ledger.jsonl + marker files; gh PR commits", "mixed",
        {"review_rounds_mean": r(mean(rounds_l)), "review_rounds_n": len(rounds_l),
         "commits_after_open_mean": r(mean(after_open)), "commits_after_open_median": med(after_open),
         "commits_after_open_n": len(after_open)},
        "Rounds are measured only where a record exists; commits-after-open is measured for every PR.")

    # A3 first-pass CI
    succ = fail = canc = norun = other = 0
    for n, i in sorted(info.items()):
        if not i["runs"]:
            norun += 1
            continue
        first = i["runs"][0]
        concl = first.get("conclusion")
        att = raw["attempts"].get(first["databaseId"], {})
        if int(first.get("attempt") or 1) > 1 and 1 in att:
            concl = att[1]["conclusion"]
        if concl == "success":
            succ += 1
        elif concl == "failure":
            fail += 1
        elif concl == "cancelled":
            canc += 1
        else:
            other += 1
    a3 = metric(
        "A3", "First-pass CI success rate", "playbook",
        "For each merged PR, the conclusion of the first CI run (attempt 1) on its first head. Rate = success / (success + failure); "
        "cancelled runs (superseded by a newer push) are counted separately and left out of the rate.",
        "gh run list (workflow CI) and the attempt endpoints", "measured",
        {"success": succ, "failure": fail, "cancelled": canc, "no_conclusion": other, "no_run_found": norun,
         "rate": r(succ / (succ + fail), 3) if succ + fail else None})

    # A4 / A5 times
    rt = [hours(i["created"], i["merged"]) for i in info.values()]
    a4 = metric("A4", "Review time per PR", "playbook", "PR open to merge, in hours.", "gh PR createdAt/mergedAt", "measured",
                {"median_h": r(med(rt)), "p90_h": r(pct(rt, 0.9)), "n": len(rt)},
                "Includes time waiting on CI and on the maintainer, not only review. p90 is linearly interpolated.")
    ttf, neg = [], 0
    for i in info.values():
        if i["recs"]:
            d = hours(i["created"], ts(i["recs"][0]["at"]))
            if d < 0:
                neg += 1
            else:
                ttf.append(d * 60)
    a5 = metric("A5", "Time to first review", "playbook", "PR open to the first review record of any kind, in minutes.",
                "ledger.jsonl + marker files; gh PR createdAt", "measured",
                {"median_min": r(med(ttf)), "p90_min": r(pct(ttf, 0.9)), "n": len(ttf), "reviewed_before_open_excluded": neg},
                "Only PRs with a record. A review run before the PR was opened has no defined wait and is excluded.")

    # A6 policy cites
    per_pr, cited_total, reviewed = {}, 0, 0
    for n, i in info.items():
        if not i["recs"]:
            continue
        reviewed += 1
        c = 0
        for x in i["recs"]:
            c += list(x.get("categories") or []).count("review-md") + int(x.get("policy_cites") or 0)
        per_pr[n] = c
        cited_total += c
    a6 = metric("A6", "PR review findings that cite the policy", "playbook",
                "Findings with category review-md, or whose text cites REVIEW.md or CLAUDE.md, from the ledger. Should fall toward zero.",
                "ledger.jsonl (categories, policy_cites)", "measured",
                {"total": cited_total, "per_reviewed_pr": r(cited_total / reviewed) if reviewed else None,
                 "reviewed_prs": reviewed, "prs_with_any": sum(1 for v in per_pr.values() if v)},
                "Marker-only PRs have unknown findings and count as reviewed with zero.")

    # A7 gates + repeats
    g_old, g_tip = raw["gates"]["old"], raw["gates"]["tip"]
    if g_old["format"] == "none":
        added = len(g_tip["entries"])
        how = "the gate list did not exist before the window, so every entry at the tip counts"
    elif g_old["format"] == g_tip["format"]:
        added = len([e for e in g_tip["entries"] if e not in set(g_old["entries"])])
        how = "entries present at the tip and absent before the window"
    else:
        added = max(0, len(g_tip["entries"]) - len(g_old["entries"]))
        how = "count delta (the gate list changed format inside the window)"
    cat_prs = {}
    for n, i in info.items():
        for x in i["recs"]:
            for c in set(x.get("categories") or []):
                cat_prs.setdefault(c, set()).add(n)
    repeats = sorted(c for c, s in cat_prs.items() if len(s) >= 2)
    a7 = metric("A7", "Repeat mistakes", "playbook",
                "(a) gate entries added in the window; (b) CRUDE recurrence: review categories that show up in two or more distinct "
                "merged PRs in the window, and findings in the review-md category (a written rule broken again).",
                "git (docs/gates.d or docs/REVIEW.md section 6) and ledger.jsonl", "proxy",
                {"gate_format_tip": g_tip["format"], "gates_added": added, "gates_added_how": how,
                 "gates_at_tip": len(g_tip["entries"]), "repeated_categories": repeats,
                 "review_md_findings": sum(list(x.get("categories") or []).count("review-md")
                                            for i in info.values() for x in i["recs"])},
                "Categories are coarse, so repeated_categories overstates recurrence. A true measure needs a gate id on each finding.")

    # A8 defects
    important = unknown = 0
    for i in info.values():
        for x in i["recs"]:
            if x.get("findings") is None:
                unknown += 1
            else:
                important += int(x["findings"].get("important", 0)) + int(x["findings"].get("blocker", 0))
    escapes = []
    for n, i in sorted(info.items()):
        p = i["pr"]
        text = p["title"] + "\n" + (p.get("body") or "")
        hit = p["title"].startswith("Revert") or MAIN_BUG_RE.search(text)
        for m in FIX_RE.finditer(text):
            if int(m.group(4)) in pr_nums and int(m.group(4)) != n:
                hit = True
        if hit:
            escapes.append(n)
    a8 = metric("A8", "Defects caught before merge vs escaping", "playbook",
                "Caught: findings rated important or blocker in ledger records of merged PRs. Escaped: merged PRs whose title or body says "
                "it fixes a merged PR (#N in this window) or a `main` bug, plus titles starting 'Revert'.",
                "ledger.jsonl; gh PR titles and bodies", "proxy",
                {"caught_before_merge": important, "reviews_with_unknown_findings": unknown, "escaped_fixes": len(escapes),
                 "escaped_prs": escapes},
                "Escapes are a text match, so a fix that never names its origin is missed, and an unrelated 'fixes #N' to a window PR is a false hit.")

    a9v = {"status": "not yet recorded"}
    a9k = "not recorded"
    if ci_watch:
        auto = sum(1 for x in ci_watch if not x.get("paged") and x.get("outcome") != "paged")
        a9v = share(auto, len(ci_watch))
        a9k = "measured"
    a9 = metric("A9", "Share of pipeline failures triaged without paging a human", "playbook",
                "From ci-watch.jsonl: records where no human was paged, over all records.", "ci-watch.jsonl", a9k, a9v,
                "No file means the CI watcher has not recorded anything yet." if not ci_watch else "")

    # DORA
    merges_pd = len(prs) / days
    lead = []
    for i in info.values():
        t = [ts(c.get("authoredDate") or c.get("committedDate")) for c in i["commits"]]
        if t:
            lead.append(hours(min(t), i["merged"]))
    b1 = metric("B1", "Deployment frequency (adapted)", "dora",
                "Merges into %s per day, and separately pushes to main (commits on main) per day. Adapted: %s is an integration branch and "
                "release builds ship from main, so a merge here is an integration, not a deploy." % (base, base),
                "gh PR list; gh commits API for main", "proxy",
                {"merges_per_day": r(merges_pd), "merges": len(prs), "main_commits_per_day": r(len(raw["main_commits"]) / days),
                 "main_commits": len(raw["main_commits"]), "prs_merged_into_main": len(raw["main_prs"]), "window_days": r(days, 1)},
                "Commits on main stand in for pushes.")
    b2 = metric("B2", "Lead time for changes (adapted)", "dora", "Earliest commit authored on the PR branch to merge, in hours.",
                "gh PR commits and mergedAt", "measured",
                {"median_h": r(med(lead)), "p90_h": r(pct(lead, 0.9)), "n": len(lead)},
                "Adapted: merge into the integration branch, not production.")
    b3 = metric("B3", "Change failure rate (adapted)", "dora", "A8 escaped fixes over merges in the window.",
                "same as A8", "proxy", share(len(escapes), len(prs)), "Inherits A8's text-match limits.")

    # TTR
    def ttr_from(events):
        out, red = [], None
        for t, ok in sorted(events):
            if not ok and red is None:
                red = t
            elif ok and red is not None:
                out.append(hours(red, t) * 60)
                red = None
        return out

    pr_ttr = []
    for n, i in info.items():
        ev = []
        for run in i["runs"]:
            att = raw["attempts"].get(run["databaseId"])
            if att:
                for k, a in att.items():
                    if a["conclusion"] in ("success", "failure") and a["updated_at"]:
                        ev.append((ts(a["updated_at"]), a["conclusion"] == "success"))
            elif run.get("conclusion") in ("success", "failure"):
                ev.append((ts(run["updatedAt"]), run["conclusion"] == "success"))
        pr_ttr += ttr_from(ev)
    push_ev = []
    for run in win_runs:
        if run.get("event") == "push" and run.get("headBranch") == base and run.get("conclusion") in ("success", "failure"):
            push_ev.append((ts(run["updatedAt"]), run["conclusion"] == "success"))
    push_ttr = ttr_from(push_ev)
    b4 = metric("B4", "Time to restore (adapted)", "dora",
                "Red CI to the next green, in minutes. First choice: CI on pushes to %s. If none, PR-level: a PR's first failed run (any attempt) "
                "to its next successful one. Adapted: the red state is a failing check, not a production incident." % base,
                "gh runs, attempt endpoints", "measured",
                {"basis": "push to %s" % base if push_ttr else "PR-level", "median_min": r(med(push_ttr or pr_ttr)),
                 "p90_min": r(pct(push_ttr or pr_ttr, 0.9)), "n": len(push_ttr or pr_ttr),
                 "push_n": len(push_ttr), "pr_level_n": len(pr_ttr)},
                "Cancelled runs do not start or end a red period. A failure never followed by a green is not counted.")

    # Harness extras
    sha_runs = {x["headSha"] for x in win_runs if x.get("event") == "pull_request"}
    hist = {}  # sha -> [(time, jobname, ok)]
    inspected = infra = 0
    infra_jobs = []
    win_ids = {x["databaseId"]: x["headSha"] for x in win_runs}
    for rid, per in raw["attempts"].items():
        if rid not in win_ids:
            continue
        sha = win_ids[rid]
        for k, a in per.items():
            for j in a["jobs"]:
                t = ts(j.get("completed_at") or j.get("started_at") or a["updated_at"])
                if j.get("conclusion") in ("success", "failure"):
                    hist.setdefault(sha, []).append((t, j["name"], j["conclusion"] == "success"))
                if j.get("conclusion") in ("failure", "cancelled"):
                    inspected += 1
                    if any(INFRA_RE.search(m) for m in raw["annotations"].get(j["id"], [])):
                        infra += 1
                        infra_jobs.append(j["id"])
    flaked = set()
    for sha, h in hist.items():
        seen_fail = set()
        for t, name, ok in sorted(h):
            if not ok:
                seen_fail.add(name)
            elif name in seen_fail:
                flaked.add((sha, name))
    c1 = metric("C1", "CI flake rate", "harness",
                "Job that failed and then passed on a rerun of the same sha. Rate = head shas with at least one flaked job / head shas "
                "that had a PR CI run in the window.", "gh job lists per run attempt", "measured",
                {"flaked_jobs": len(flaked), "shas_with_flake": len({s for s, _ in flaked}), "shas_with_ci": len(sha_runs),
                 "rate": r(len({s for s, _ in flaked}) / len(sha_runs), 3) if sha_runs else None},
                "Only runs that failed, were cancelled or were re-run have job detail." + (
                    " The API call cap was hit, so this undercounts." if raw.get("api_cap_hit") else ""))
    c2 = metric("C2", "Runner-infrastructure failures", "harness",
                "Failed or cancelled jobs whose annotations mention 'not acquired by Runner' or 'lost communication'.",
                "gh check-run annotations", "measured", {"infra_jobs": infra, "failed_or_cancelled_jobs_inspected": inspected},
                "Annotations only; a runner loss that left no annotation is missed.")
    c3 = metric("C3", "Conflicts", "harness", "PRs that were DIRTY at some point.", "none", "not recorded",
                {"status": "skipped"},
                "GitHub's timeline has no merge-state event, only the current mergeStateStatus, so history cannot be read cheaply.")

    metrics = [a1, a2, a3, a4, a5, a6, a7, a8, a9, b1, b2, b3, b4, c1, c2, c3]
    return {"meta": {"repo": REPO, "base": base, "since": since.isoformat(), "until": until.isoformat(),
                     "merged_prs": len(prs), "ledger_records": len(ledger),
                     "prs_with_review_records": sum(1 for i in info.values() if i["recs"])}, "metrics": metrics}


# ---- periods, trend, review cadence ----------------------------------------------------------------

def windows(period, calendar, now, since=None):
    """((cur_since, cur_until), (prev_since, prev_until)). Rolling: the last 7 or 30 days and the span before it.
    Calendar: the current Monday-based week or month so far, and the previous whole one. An explicit since wins:
    the previous window is the same length, directly before it."""
    if since is not None:
        length = now - since
        return (since, now), (since - length, since)
    if not calendar:
        d = dt.timedelta(days=PERIOD_DAYS[period])
        return (now - d, now), (now - 2 * d, now - d)
    day = now.replace(hour=0, minute=0, second=0, microsecond=0)
    if period == "week":
        start = day - dt.timedelta(days=day.weekday())
        return (start, now), (start - dt.timedelta(days=7), start)
    start = day.replace(day=1)
    pm = (start - dt.timedelta(days=1)).replace(day=1)
    return (start, now), (pm, start)


def slice_raw(raw, since, until):
    """The part of one collection that falls in [since, until). CI runs stay whole: PRs pick theirs by branch."""
    out = dict(raw)
    out["prs"] = [p for p in raw["prs"] if since <= ts(p["mergedAt"]) < until]
    out["main_prs"] = [p for p in raw["main_prs"] if since <= ts(p["mergedAt"]) < until]
    out["main_commits"] = [c for c in raw["main_commits"] if since <= ts(c) < until]
    g = raw["gates_at"]
    out["gates"] = {"old": g[since.isoformat()], "tip": g.get(until.isoformat(), g["tip"])}
    return out


HEADLINES = {  # metric id -> (label, path into value)
    "A1": ("merged first pass share", ("combined", "share")), "A2": ("commits after open, mean", ("commits_after_open_mean",)),
    "A3": ("first-pass CI rate", ("rate",)), "A4": ("median hours", ("median_h",)), "A5": ("median minutes", ("median_min",)),
    "A6": ("policy-citing findings", ("total",)), "A7": ("gates added", ("gates_added",)),
    "A8": ("important found before merge", ("caught_before_merge",)), "A9": ("share", ("share",)),
    "B1": ("merges per day", ("merges_per_day",)), "B2": ("median hours", ("median_h",)), "B3": ("share", ("share",)),
    "B4": ("median minutes", ("median_min",)), "C1": ("rate", ("rate",)), "C2": ("infra-failed jobs", ("infra_jobs",)),
}


def headline(mid, value):
    if mid not in HEADLINES:
        return None, None
    label, path = HEADLINES[mid]
    v = value
    for k in path:
        v = v.get(k) if isinstance(v, dict) else None
    return label, v if isinstance(v, (int, float)) else None


def with_trend(cur, prev):
    pm = {x["id"]: x for x in prev["metrics"]}
    for x in cur["metrics"]:
        label, c = headline(x["id"], x["value"])
        _, p = headline(x["id"], pm[x["id"]]["value"])
        x["previous"] = pm[x["id"]]["value"]
        if label:
            x["headline"] = {"label": label, "current": c, "previous": p,
                             "change": r(c - p, 3) if c is not None and p is not None else None}
    cur["meta"]["previous"] = prev["meta"]
    return cur


def reviews_path(ledger_path):
    return Path(ledger_path).parent / "reviews.jsonl"


def review_status(ledger_path, period, now):
    """(days since the last recorded metrics review or None, due?)"""
    last = None
    p = reviews_path(ledger_path)
    if p.exists():
        for line in p.read_text().splitlines():
            try:
                t = ts(json.loads(line)["reviewed_at"])
            except (ValueError, KeyError, TypeError):
                continue
            last = t if last is None or t > last else last
    if last is None:
        return None, True
    n = (now - last).days
    return n, n >= PERIOD_DAYS[period]


def banner(ledger_path, period, now):
    n, due = review_status(ledger_path, period, now)
    line = "last metrics review: %s (period: %s)" % ("never" if n is None else "%d days ago" % n, period)
    return line + (" - review due" if due else "")


def mark_reviewed(ledger_path, period, now):
    p = reviews_path(ledger_path)
    p.parent.mkdir(parents=True, exist_ok=True)
    with open(p, "a") as f:
        f.write(json.dumps({"reviewed_at": now.strftime("%Y-%m-%dT%H:%M:%SZ"), "period": period}) + "\n")
    return p


# ---- output ----------------------------------------------------------------------------------------

def render_table(rep):
    m = rep["meta"]
    lines = ["SDLC loop health: %s into %s, %s to %s (previous: %s to %s)" % (
             m["repo"], m["base"], m["since"][:10], m["until"][:10], m.get("previous", {}).get("since", "none")[:10], m.get("previous", {}).get("until", "")[:10]),
             "%d merged PRs, %d with review records (%d ledger records)" % (m["merged_prs"], m["prs_with_review_records"], m["ledger_records"]), ""]
    for x in rep["metrics"]:
        lines.append("%s  %s  [%s]" % (x["id"], x["name"], x["kind"]))
        h = x.get("headline")
        if h:
            ch = h["change"]
            lines.append("    trend: %s %s, previous %s, change %s" % (h["label"], h["current"], h["previous"],
                                                                      "n/a" if ch is None else "%+g" % ch))
        for k, v in x["value"].items():
            if isinstance(v, dict) and "of" in v:
                v = "%s/%s = %s" % (v["count"], v["of"], v["share"])
            lines.append("    %-34s %s" % (k, v))
        lines.append("    definition: " + x["definition"])
        lines.append("    source:     " + x["source"])
        if x["notes"]:
            lines.append("    note:       " + x["notes"])
        lines.append("")
    return "\n".join(lines)


# ---- self-test -------------------------------------------------------------------------------------

def self_test():
    for v in [k for k in os.environ if k.startswith("GIT_")]:
        del os.environ[v]
    global run_gh, run_git
    saved = (run_gh, run_git)

    def commit(h, a):
        return {"messageHeadline": h, "authoredDate": a, "committedDate": a}

    prs = [
        {"number": 1, "title": "Feature one", "body": "", "createdAt": "2026-12-02T00:00:00Z", "mergedAt": "2026-12-02T02:00:00Z",
         "headRefName": "b1", "commits": [commit("feat", "2026-12-01T23:00:00Z"), commit("address review", "2026-12-02T00:30:00Z")]},
        {"number": 2, "title": "Fix regression from #1", "body": "", "createdAt": "2026-12-03T00:00:00Z", "mergedAt": "2026-12-03T10:00:00Z",
         "headRefName": "b2", "commits": [commit("fix", "2026-12-02T23:00:00Z")]},
        {"number": 3, "title": "Feature three", "body": "", "createdAt": "2026-12-04T00:00:00Z", "mergedAt": "2026-12-04T04:00:00Z",
         "headRefName": "b3", "commits": [commit("a", "2026-12-03T22:00:00Z"), commit("Merge native-ui into b3", "2026-12-04T01:00:00Z")]},
    ]

    def run(i, sha, br, concl, att, created, updated, ev="pull_request"):
        return {"databaseId": i, "headSha": sha, "headBranch": br, "event": ev, "conclusion": concl, "status": "completed",
                "createdAt": created, "updatedAt": updated, "attempt": att}

    runs = [run(10, "s1", "b1", "failure", 1, "2026-12-02T00:05:00Z", "2026-12-02T00:20:00Z"),
            run(11, "s1b", "b1", "success", 1, "2026-12-02T00:35:00Z", "2026-12-02T00:50:00Z"),
            run(20, "s2", "b2", "success", 1, "2026-12-03T00:05:00Z", "2026-12-03T00:30:00Z"),
            run(30, "s3a", "b3", "cancelled", 1, "2026-12-04T00:05:00Z", "2026-12-04T00:06:00Z"),
            run(31, "s3b", "b3", "success", 2, "2026-12-04T00:10:00Z", "2026-12-04T01:30:00Z")]
    jobs = {
        "10/1": [{"id": 101, "name": "X", "conclusion": "failure", "completed_at": "2026-12-02T00:20:00Z"}],
        "30/1": [{"id": 301, "name": "Y", "conclusion": "cancelled", "completed_at": "2026-12-04T00:06:00Z"}],
        "31/1": [{"id": 311, "name": "A", "conclusion": "failure", "completed_at": "2026-12-04T01:00:00Z"},
                 {"id": 312, "name": "B", "conclusion": "success", "completed_at": "2026-12-04T01:00:00Z"}],
        "31/2": [{"id": 313, "name": "A", "conclusion": "success", "completed_at": "2026-12-04T01:30:00Z"},
                 {"id": 314, "name": "B", "conclusion": "success", "completed_at": "2026-12-04T01:30:00Z"}],
    }
    ann = {101: [], 301: [{"message": "The run was canceled by a user"}], 311: [{"message": "The job was not acquired by Runner of type hosted"}]}

    def fake_gh(args):
        j = " ".join(args)
        if args[:2] == ["pr", "view"]:
            return json.dumps({"commits": next(p for p in prs if str(p["number"]) == args[2])["commits"]})
        if args[:2] == ["pr", "list"]:
            return json.dumps([{k: v for k, v in p.items() if k != "commits"} for p in prs] if "--base native-ui" in j else [{"number": 900, "mergedAt": "2026-12-05T00:00:00Z"}])
        if args[0] == "run":
            return json.dumps(runs)
        if args[0] == "api":
            p = args[1]
            if "/commits?" in p:
                return "2026-12-05T00:00:00Z\n2026-12-06T00:00:00Z\n"
            m = re.search(r"runs/(\d+)/attempts/(\d+)/jobs", p)
            if m:
                return json.dumps({"jobs": jobs["%s/%s" % m.groups()]})
            m = re.search(r"runs/(\d+)/attempts/(\d+)$", p)
            if m:
                return json.dumps({"conclusion": "failure", "updated_at": "2026-12-04T01:00:00Z"})
            m = re.search(r"check-runs/(\d+)/annotations", p)
            if m:
                return json.dumps(ann[int(m.group(1))])
        raise AssertionError("unexpected gh call: " + j)

    review_md = "# R\n## 6. Every failure tightens a gate\n- gate one\n- gate two\n- gate three\n## 7. Next\n- not a gate\n"

    def fake_git(args):
        if args[0] == "rev-parse":
            return "abc\n"
        if args[0] == "rev-list":
            return "old\n"
        if args[0] == "ls-tree":
            return ""
        if args[0] == "show":
            return review_md if args[1].startswith("origin") else "# R\n## 6. Every failure tightens a gate\n- gate one\n## 7. Next\n"
        return ""

    run_gh, run_git = fake_gh, fake_git
    try:
        with tempfile.TemporaryDirectory() as d:
            led = Path(d) / "ledger.jsonl"
            recs = [{"pr": 1, "sha": "s1", "at": "2026-12-02T00:10:00Z", "kind": "code-review", "level": "medium",
                     "findings": {"important": 1, "nit": 0}, "categories": ["review-md", "security"], "policy_cites": 0},
                    {"pr": 2, "sha": None, "at": "2026-12-03T01:00:00Z", "kind": "key-review", "findings": {"important": 2},
                     "categories": ["security"], "policy_cites": 1}]
            led.write_text("\n".join(json.dumps(x) for x in recs) + "\n")
            (Path(d) / "ci-watch.jsonl").write_text("\n".join(json.dumps(x) for x in
                [{"paged": False}, {"paged": False}, {"paged": True}]) + "\n")
            since, until = ts("2026-12-01T00:00:00Z"), ts("2026-12-11T00:00:00Z")
            raw = collect(REPO, "native-ui", dt.datetime(2026, 11, 25, tzinfo=dt.timezone.utc), until, bounds=[since, ts("2026-12-03T00:00:00Z")])
            rep = compute(slice_raw(raw, since, until), load_ledger(led), load_ci_watch(led), since, until, "native-ui")
            M = {x["id"]: x["value"] for x in rep["metrics"]}

            def eq(got, want, what):
                assert got == want, "%s: got %r want %r" % (what, got, want)

            eq(M["A1"]["measured"]["count"], 1, "A1 measured")
            eq(M["A1"]["strict_measured"]["count"], 0, "A1 strict")
            eq((M["A1"]["proxy"]["count"], M["A1"]["proxy"]["of"]), (1, 2), "A1 proxy")
            eq(M["A1"]["combined"]["of"], 3, "A1 combined")
            eq(M["A2"]["review_rounds_mean"], 1.0, "A2 rounds")
            eq(M["A2"]["commits_after_open_mean"], 0.33, "A2 after open")  # PR1 one, PR3's merge commit excluded
            eq((M["A3"]["success"], M["A3"]["failure"], M["A3"]["cancelled"], M["A3"]["rate"]), (1, 1, 1, 0.5), "A3")
            eq((M["A4"]["median_h"], M["A4"]["p90_h"]), (4.0, 8.8), "A4")
            eq((M["A5"]["median_min"], M["A5"]["n"]), (35.0, 2), "A5")
            eq((M["A6"]["total"], M["A6"]["reviewed_prs"]), (2, 2), "A6")
            eq(M["A7"]["gates_added"], 2, "A7 gates")
            eq(M["A7"]["repeated_categories"], ["security"], "A7 repeats")
            eq((M["A8"]["caught_before_merge"], M["A8"]["escaped_prs"]), (3, [2]), "A8")
            eq(M["A9"]["count"], 2, "A9")
            eq((M["B1"]["merges_per_day"], M["B1"]["main_commits"], M["B1"]["prs_merged_into_main"]), (0.3, 2, 1), "B1")
            eq(M["B2"]["median_h"], 6.0, "B2")
            eq((M["B3"]["count"], M["B3"]["share"]), (1, 0.333), "B3")
            eq((M["B4"]["basis"], M["B4"]["n"], M["B4"]["median_min"]), ("PR-level", 2, 30.0), "B4")
            eq((M["C1"]["flaked_jobs"], M["C1"]["shas_with_ci"], M["C1"]["rate"]), (1, 5, 0.2), "C1")
            eq((M["C2"]["infra_jobs"], M["C2"]["failed_or_cancelled_jobs_inspected"]), (1, 3), "C2")
            assert json.loads(json.dumps(rep)) and "A1" in render_table(rep)
            # An absent ci-watch file reports "not yet recorded".
            (Path(d) / "ci-watch.jsonl").unlink()
            rep2 = compute(slice_raw(raw, since, until), load_ledger(led), load_ci_watch(led), since, until, "native-ui")
            eq({x["id"]: x["value"] for x in rep2["metrics"]}["A9"], {"status": "not yet recorded"}, "A9 absent")
            # Markers become code-review records with unknown findings.
            mk = Path(d) / ("3-" + "a" * 40)
            mk.write_text("")
            assert any(x.get("marker") and x["pr"] == 3 for x in load_ledger(led))
            # Periods: rolling and calendar windows, week and month.
            now = ts("2026-12-17T15:00:00Z")  # a Thursday
            fmt = lambda w: tuple(x.strftime("%m-%d") for pair in w for x in pair)
            eq(fmt(windows("week", False, now)), ("12-10", "12-17", "12-03", "12-10"), "rolling week")
            eq(fmt(windows("month", False, now)), ("11-17", "12-17", "10-18", "11-17"), "rolling month")
            eq(fmt(windows("week", True, now)), ("12-14", "12-17", "12-07", "12-14"), "calendar week")
            eq(fmt(windows("month", True, now)), ("12-01", "12-17", "11-01", "12-01"), "calendar month")
            eq(fmt(windows("week", False, now, ts("2026-12-12T00:00:00Z"))), ("12-12", "12-17", "12-06", "12-12"), "since override")
            # Review cadence: never, due at the period length, not due before it.
            eq(review_status(led, "week", now), (None, True), "never reviewed is due")
            assert "never" in banner(led, "week", now) and "review due" in banner(led, "week", now)
            mark_reviewed(led, "week", ts("2026-12-10T15:00:00Z"))
            eq(review_status(led, "week", now), (7, True), "7 days on a week period is due")
            eq(review_status(led, "week", ts("2026-12-16T15:00:00Z")), (6, False), "6 days is not due")
            eq(review_status(led, "month", now), (7, False), "7 days on a month period is not due")
            eq(banner(led, "month", now), "last metrics review: 7 days ago (period: month)", "banner text")
            assert "review due" not in banner(led, "month", now)
            eq(json.loads(reviews_path(led).read_text().splitlines()[0]), {"reviewed_at": "2026-12-10T15:00:00Z", "period": "week"}, "review record")
            # Trend: PR 1 merged in the previous window, PRs 2 and 3 in the current one.
            cur, prev = (ts("2026-12-03T00:00:00Z"), until), (ts("2026-11-25T00:00:00Z"), ts("2026-12-03T00:00:00Z"))
            tr = build_report(raw, load_ledger(led), load_ci_watch(led), cur, prev, "native-ui")
            B1 = next(x for x in tr["metrics"] if x["id"] == "B1")
            eq((B1["headline"]["current"], B1["headline"]["previous"], B1["headline"]["change"]), (0.25, 0.12, 0.13), "trend B1")
            assert "trend: merges per day 0.25, previous 0.12, change +0.13" in render_table(tr)
            eq(PERIOD_DAYS, {"week": 7, "month": 30}, "period lengths")
    finally:
        run_gh, run_git = saved
    print("self-test ok")
    return 0


def build_report(raw, led, ci, cur, prev, base):
    """Current and previous window from one collection, with the change per metric."""
    c = compute(slice_raw(raw, *cur), led, ci, cur[0], cur[1], base)
    p = compute(slice_raw(raw, *prev), led, ci, prev[0], prev[1], base)
    return with_trend(c, p)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--period", choices=sorted(PERIOD_DAYS), default=PERIOD_DEFAULT if PERIOD_DEFAULT in PERIOD_DAYS else "week",
                    help="reporting window: the last 7 (week) or 30 (month) days; default %s, set by SDLC_METRICS_PERIOD" % PERIOD_DEFAULT)
    ap.add_argument("--calendar", action="store_true", help="with --period: the current calendar week (from Monday) or month, UTC")
    ap.add_argument("--since", help="window start, YYYY-MM-DD; overrides --period")
    ap.add_argument("--until", help="window end, YYYY-MM-DD (default: now)")
    ap.add_argument("--base", default="native-ui")
    ap.add_argument("--repo", default=REPO)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--ledger", default=os.environ.get("SDLC_LEDGER", str(LEDGER_DIR / "ledger.jsonl")))
    ap.add_argument("--mark-reviewed", action="store_true", help="record that the metrics were reviewed now, then exit")
    ap.add_argument("--fetch", action="store_true", help="git fetch origin <base> main first, so the gate list is current")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args(argv)
    if a.self_test:
        return self_test()
    now = dt.datetime.now(dt.timezone.utc)
    if a.mark_reviewed:
        print("recorded in", mark_reviewed(a.ledger, a.period, now))
        return 0
    if a.until:
        now = ts(a.until + "T00:00:00Z")
    cur, prev = windows(a.period, a.calendar, now, ts(a.since + "T00:00:00Z") if a.since else None)
    line = banner(a.ledger, a.period, dt.datetime.now(dt.timezone.utc))
    print(line, file=sys.stderr if a.json else sys.stdout)
    if a.fetch:
        run_git(["fetch", "-q", "origin", a.base, "main"])
    raw = collect(a.repo, a.base, prev[0], cur[1], bounds=[cur[0], prev[0]])
    rep = build_report(raw, load_ledger(a.ledger), load_ci_watch(a.ledger), cur, prev, a.base)
    rep["meta"]["repo"] = a.repo
    rep["meta"]["period"] = "since" if a.since else a.period
    rep["meta"]["calendar"] = a.calendar
    rep["meta"]["last_review"] = line
    print(json.dumps(rep, indent=2) if a.json else render_table(rep))
    return 0


if __name__ == "__main__":
    sys.exit(main())

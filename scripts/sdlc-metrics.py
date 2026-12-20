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
import collections
import datetime as dt
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = "ByteApps/graffito"
LEDGER_DIR = Path.home() / ".cache/claude-code-review/ByteApps-graffito"
# The runner-shortage annotation, copied from a real run (scripts/tests/fixtures/ci-watch/shortage-annotations.json).
INFRA_RE = re.compile(r"not acquired by runner", re.I)
POLICY_RE = re.compile(r"\b(REVIEW\.md|CLAUDE\.md)\b")
FIX_RE = re.compile(r"\b(fix(es|ed)?|repair(s|ed)?|hotfix|regress\w*)\b[^\n]{0,60}?#(\d+)", re.I)
FOLLOWUP_RE = re.compile(r"\bfollow-?ups?\b[^\n]{0,60}?#(\d+)", re.I)  # planned work, not an escaped defect: a weak signal only
MAIN_BUG_RE = re.compile(r"(?<![\w-])(bug (on|in) `?main`?|`?main`? bug|broke `?main`?|break(s|ing)? `?main`?)(?![\w-])", re.I)
# A CI run or job that did not pass for a reason of its own: all three are failures, not "other".
FAILED = ("failure", "timed_out", "startup_failure")
PERIOD_DAYS = {"week": 7, "month": 30}
PERIOD_DEFAULT = os.environ.get("SDLC_METRICS_PERIOD", "week")  # the one place the default review period is set
API_CAP = 1500  # job/annotation calls per run of this script; cached detail does not count
CACHE_DIR = LEDGER_DIR / "api-cache"  # per-run job and annotation detail; a finished run never changes
CACHE_TTL_S = 24 * 3600
ROOT = Path(__file__).resolve().parent.parent
RETRIES, RETRY_DELAY = 3, 2.0
MARKER_DUP_S = 30 * 60  # the backfill's window for matching a review to a marker
FAILS = [0]  # gh calls that fell back to their default; a result built from one is not cached
NOTES = []  # things that went wrong or were cut short during collection; reported in meta


# ---- the two seams the self-test swaps -------------------------------------------------------------

def run_gh(args):
    r = subprocess.run(["gh"] + args, capture_output=True, text=True, timeout=180)
    if r.returncode != 0:
        raise RuntimeError("gh %s: %s" % (" ".join(args[:3]), r.stderr.strip()[:200]))
    return r.stdout


def run_git(args):
    """Runs in the repository root, so the script works from any directory."""
    """Output of the git command, "" when it succeeded with no output, None when it failed or could not run."""
    try:
        r = subprocess.run(["git"] + args, capture_output=True, text=True, timeout=120, cwd=str(ROOT))
    except (OSError, subprocess.SubprocessError):
        return None
    return r.stdout if r.returncode == 0 else None


def gh_text(args, default=""):
    """gh output, retried; after the last failure a note is kept and `default` is returned."""
    err = None
    for i in range(RETRIES):
        try:
            return run_gh(args)
        except Exception as e:  # noqa: BLE001 - any failure of the call is retried the same way
            err = e
            if i + 1 < RETRIES:
                time.sleep(RETRY_DELAY * (i + 1))
    FAILS[0] += 1
    NOTES.append("skipped after %d tries: %s" % (RETRIES, str(err)[:160]))
    return default


def gh_json(args, default=None):
    """Parsed gh output. `default` (an empty list unless the caller expects a dict) when the call fails or is empty."""
    default = [] if default is None else default
    out = gh_text(args, None)
    if out is None or not out.strip():
        return default
    try:
        return json.loads(out)
    except ValueError:
        FAILS[0] += 1
        NOTES.append("unparseable gh output for: " + " ".join(args[:3]))
        return default


def gh_paged(args, key=None):
    """All pages of a paginated gh api call, as one list (`key` names the list inside an object page, as "jobs" does).
    None when the call failed or its output could not be read: unknown, never a short list."""
    text = gh_text(args + ["--paginate"], None)
    if text is None:
        return None
    dec, pos, out, text = json.JSONDecoder(), 0, [], text.strip()
    try:
        while pos < len(text):  # gh prints the pages back to back
            val, end = dec.raw_decode(text, pos)
            pos = end
            while pos < len(text) and text[pos].isspace():
                pos += 1
            if isinstance(val, list):
                out.extend(val)
            elif isinstance(val, dict) and key:
                out.extend(val.get(key, []))
            else:
                out.append(val)
    except ValueError:
        FAILS[0] += 1
        NOTES.append("unreadable paginated gh output for: " + " ".join(args[:2])[:100])
        return None
    return out


def gh_list(args):
    """A gh listing as a Python list; None when the call failed or its output is not a list. A failed listing is
    unknown, never an empty one."""
    text = gh_text(args, None)
    if text is None:
        return None
    try:
        val = json.loads(text) if text.strip() else []
    except ValueError:
        val = None
    if not isinstance(val, list):
        FAILS[0] += 1
        NOTES.append("unreadable gh listing: " + " ".join(args[:3]))
        return None
    return val


# ---- small helpers ---------------------------------------------------------------------------------

def ts(s):
    """ISO 8601 to an aware datetime; a time without a zone is read as UTC."""
    if not s:
        return None
    t = dt.datetime.fromisoformat(s.replace("Z", "+00:00"))
    return t if t.tzinfo else t.replace(tzinfo=dt.timezone.utc)


def parse_when(s):
    """A --since/--until value: a date (midnight UTC) or a full ISO time."""
    return ts(s + "T00:00:00Z") if re.fullmatch(r"\d{4}-\d{2}-\d{2}", s) else ts(s)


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
    """When the work was written. authoredDate survives a rebase; committedDate does not, so a rebase would read as rework."""
    return ts(c.get("authoredDate") or c.get("committedDate"))


def commits_after_review(commits, first_rec):
    """Non-merge commits pushed after the first review. Anchored on the reviewed head sha when it is one of the PR's
    commits (immune to rebases and clock skew); otherwise on the commits' authored dates. A reviewed sha that is no
    longer on the PR counts as at least one push after the review (so a pure rebase of a reviewed sha reads as one)."""
    idx = next((k for k, c in enumerate(commits) if first_rec.get("sha") and c.get("oid") == first_rec["sha"]), None)
    if idx is not None:
        return [c for c in commits[idx + 1:] if not is_merge_commit(c)]
    first = ts(first_rec["at"])
    after = [c for c in commits if not is_merge_commit(c) and (commit_time(c) or first) > first]  # no date: not after
    if first_rec.get("sha") and commits and not after:
        # The reviewed head is gone: an amend, fixup or force-push rewrote it. That is at least one round of rework,
        # even though no commit is newer than the review.
        return [{"messageHeadline": "(reviewed head no longer on the PR)"}]
    return after


# ---- collection (everything that touches gh/git) ---------------------------------------------------

RUN_PAGE = 1000


def collect(repo, base, since, until, bounds=()):
    base_ref(base)  # fail before any gh call when the base cannot be resolved
    raw = {}
    del NOTES[:]
    window = "%s..%s" % (since.strftime("%Y-%m-%dT%H:%M:%SZ"), until.strftime("%Y-%m-%dT%H:%M:%SZ"))
    fields = "number,title,body,createdAt,mergedAt,headRefName"
    raw["failed"] = {"prs": False, "main_prs": False, "runs": []}  # listings that could not be read: unknown, not empty
    raw["prs"] = gh_list(["pr", "list", "--repo", repo, "--base", base, "--state", "merged", "--search",
                          "merged:" + window, "--limit", "1000", "--json", fields])
    if raw["prs"] is None:
        raw["prs"], raw["failed"]["prs"] = [], True
        NOTES.append("the merged PR list could not be read: every PR-based metric is unknown")
    raw["all_pr_numbers"] = {p["number"] for p in raw["prs"]}
    for p in raw["prs"]:  # commits are fetched per PR: asking for them in the list trips GitHub's node limit
        p["commits"] = gh_json(["pr", "view", str(p["number"]), "--repo", repo, "--json", "commits"], {}).get("commits", [])
    raw["main_prs"] = gh_list(["pr", "list", "--repo", repo, "--base", "main", "--state", "merged", "--search",
                               "merged:" + window, "--limit", "1000", "--json", "number,mergedAt"])
    if raw["main_prs"] is None:
        raw["main_prs"], raw["failed"]["main_prs"] = [], True
        NOTES.append("the PRs merged into main could not be read: that count is unknown")
    # Pushes to main: first-parent commits only, so a merged branch's own commits are not counted as pushes.
    main_ref = next((r_ for r_ in ("origin/main", "main") if (run_git(["rev-parse", "--verify", "-q", r_]) or "").strip()), None)
    if main_ref:
        out = run_git(["log", "--first-parent", "--format=%cI", main_ref, "--since=" + since.strftime("%Y-%m-%dT%H:%M:%SZ"),
                       "--until=" + until.strftime("%Y-%m-%dT%H:%M:%SZ")])
        if out is None:
            NOTES.append("git log of %s failed: pushes to main not counted" % main_ref)
            out = ""
    else:
        out = ""
        NOTES.append("no local main ref: pushes to main not counted (git fetch origin main)")
    raw["main_commits"] = [l for l in out.split() if l]
    # CI runs, a week of creation dates at a time so no single call hits the list limit. The range starts at the
    # earliest PR open date, since a PR's first run predates the window when the PR was opened before it.
    first = min([ts(p["createdAt"]) for p in raw["prs"]] + [since]) - dt.timedelta(days=1)
    raw["runs"], seen_runs, day = [], set(), first.date()
    while day <= until.date():
        end = min(day + dt.timedelta(days=6), until.date())
        chunk = gh_list(["run", "list", "--repo", repo, "--workflow", "CI", "--created", "%s..%s" % (day, end),
                         "--limit", str(RUN_PAGE), "--json",
                         "databaseId,headSha,headBranch,event,conclusion,status,createdAt,updatedAt,attempt"])
        if chunk is None:
            raw["failed"]["runs"].append("%s..%s" % (day, end))
            NOTES.append("CI runs for %s..%s could not be read: CI metrics are unknown" % (day, end))
            chunk = []
        if len(chunk) >= RUN_PAGE:
            NOTES.append("CI run list truncated at %d runs for %s..%s; metrics from CI undercount" % (RUN_PAGE, day, end))
        for x in chunk:
            if x["databaseId"] not in seen_runs:
                seen_runs.add(x["databaseId"])
                raw["runs"].append(x)
        day = end + dt.timedelta(days=1)
    # Attempt-level detail for runs that failed, were cancelled, or were re-run. Newest runs first, so when the call
    # cap bites it is the oldest detail that goes, never the current window's.
    raw["attempts"] = {}   # run id -> {attempt: {"conclusion","updated_at","jobs":[...]}}
    raw["annotations"] = {}  # job id -> [messages]
    calls = 0
    capped = False
    missing = set()  # failed or cancelled jobs whose annotations were skipped (cap) or could not be fetched
    for run in sorted(raw["runs"], key=lambda x: x["createdAt"], reverse=True):
        n = int(run.get("attempt") or 1)
        if not (n > 1 or run.get("conclusion") in FAILED + ("cancelled",)):
            continue
        rid = run["databaseId"]
        per = {}
        for k in range(1, n + 1):
            final = k == n
            done = run.get("status") == "completed" or not final
            hit = cache_get(repo, rid, k) if done else None  # a cached attempt costs nothing, so it is read before the cap
            if hit is None:
                if calls > API_CAP:
                    capped = True
                    per = None
                    break
                fails0 = FAILS[0]
                if final:
                    concl, upd = run.get("conclusion"), run.get("updatedAt")
                else:
                    meta = gh_json(["api", "repos/%s/actions/runs/%s/attempts/%d" % (repo, rid, k)], {})
                    concl, upd = meta.get("conclusion"), meta.get("updated_at")
                jobs = gh_paged(["api", "repos/%s/actions/runs/%s/attempts/%d/jobs?per_page=100" % (repo, rid, k)], "jobs")
                calls += 2
                if jobs is None:  # the job list is unknown: leave the whole run out rather than treat it as having no jobs
                    NOTES.append("job list of run %s attempt %d unavailable: left out of the CI detail metrics" % (rid, k))
                    per = None
                    break
                ann = {}
                for j in jobs:
                    if j.get("conclusion") in FAILED + ("cancelled",) and calls > API_CAP:
                        capped = True  # annotations skipped: C2 leaves the job out, and the NOTE says so
                        missing.add(j["id"])
                    elif j.get("conclusion") in FAILED + ("cancelled",):
                        f1 = FAILS[0]
                        a_ = gh_paged(["api", "repos/%s/check-runs/%s/annotations?per_page=100" % (repo, j["id"])])
                        calls += 1
                        if a_ is None or FAILS[0] != f1:
                            missing.add(j["id"])  # the fetch failed: unknown, not "no annotations"
                        else:
                            ann[str(j["id"])] = [str(x.get("message", "")) for x in a_]
                hit = {"conclusion": concl, "updated_at": upd, "jobs": jobs, "annotations": ann}
                # Never cache a result that stands in for a failed call or a skipped annotation fetch.
                if done and calls <= API_CAP and FAILS[0] == fails0:
                    cache_put(repo, rid, k, hit)
            per[k] = {"conclusion": hit["conclusion"], "updated_at": hit["updated_at"], "jobs": hit["jobs"]}
            for jid, msgs in hit["annotations"].items():
                raw["annotations"][int(jid)] = msgs
        if per is not None:
            raw["attempts"][rid] = per
    raw["api_cap_hit"] = capped
    raw["annotations_missing"] = missing
    if raw["api_cap_hit"]:
        NOTES.append("API call cap (%d) hit: job and annotation detail is partial" % API_CAP)
    # Gate-list snapshots: the tip, and just before each boundary a window can start at.
    raw["gates_at"] = {"tip": gate_entries(base, None)}
    for b in set(bounds) | {since, until}:
        raw["gates_at"][b.isoformat()] = gate_entries(base, b)
    return raw


def _cache_path(repo, rid, k):
    return CACHE_DIR / ("%s-%s-%d.json" % (repo.replace("/", "_"), rid, k))


def cache_get(repo, rid, k):
    """Cached detail of a finished run attempt, if it is under 24 hours old."""
    p = _cache_path(repo, rid, k)
    try:
        if time.time() - p.stat().st_mtime <= CACHE_TTL_S:
            return json.loads(p.read_text())
    except (OSError, ValueError):
        pass
    return None


def cache_put(repo, rid, k, detail):
    try:
        CACHE_DIR.mkdir(parents=True, exist_ok=True)
        _cache_path(repo, rid, k).write_text(json.dumps(detail))
    except OSError:
        pass


def gate_key(entry):
    """What identifies a gate: its docs/gates.d file name, or for a REVIEW.md bullet the start of its text with case,
    spacing and punctuation ignored, so a reworded tail or a fixed typo is not a new gate."""
    if entry.startswith("docs/gates.d/"):
        return entry
    return re.sub(r"[^a-z0-9]", "", entry.lower())[:40]


def base_ref(base):
    """origin/<base> if it resolves, else <base>; an error when neither does."""
    for ref in ("origin/" + base, base):
        if (run_git(["rev-parse", "--verify", "-q", ref]) or "").strip():
            return ref
    raise SystemExit("sdlc-metrics: cannot resolve base %r in %s (try: git fetch origin %s)" % (base, ROOT, base))


def gate_entries(base, when):
    """Gate list at the tip of origin/<base> (when=None), or just before `when`. docs/gates.d/ if present, else REVIEW.md s.6."""
    ref = base_ref(base)
    if when is not None:
        out = run_git(["rev-list", "-1", "--before=" + when.strftime("%Y-%m-%dT%H:%M:%SZ"), ref])
        if out is None:
            return {"format": "unknown", "entries": [], "why": "git rev-list failed on %s" % ref}
        rev = out.strip()
        if not rev:  # not the same as "the file was absent": there is no commit to look at
            return {"format": "unknown", "entries": [], "why": "no commit on %s before %s (shallow clone?)" % (ref, when.date())}
    else:
        rev = ref
    tree = run_git(["ls-tree", "-r", "--name-only", rev, "docs/gates.d"])
    if tree is None:
        return {"format": "unknown", "entries": [], "why": "git ls-tree failed at %s" % rev[:8]}
    files = sorted(f for f in tree.split("\n") if f.strip() and not Path(f).name.lower().startswith("readme"))
    if files:
        shown = {f: run_git(["show", rev + ":" + f]) for f in files}
        bad = sorted(f for f, t in shown.items() if t is None)
        if bad:  # a gate file git could not read is unknown, not an empty gate
            return {"format": "unknown", "entries": [], "why": "git show failed for %s at %s" % (Path(bad[0]).name, rev[:8])}
        return {"format": "gates.d", "entries": files, "texts": {f: t.strip() for f, t in shown.items()}}
    present = run_git(["ls-tree", "--name-only", rev, "docs/REVIEW.md"])
    if present is None:
        return {"format": "unknown", "entries": [], "why": "git ls-tree failed at %s" % rev[:8]}
    if not present.strip():
        return {"format": "none", "entries": []}  # the file really was not there yet
    text = run_git(["show", rev + ":docs/REVIEW.md"])
    if not text:
        return {"format": "unknown", "entries": [], "why": "docs/REVIEW.md exists at %s but git could not read it" % rev[:8]}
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
            if isinstance(rec, dict) and "pr" in rec and rec.get("at"):
                recs.append(rec)
    have = {(x["pr"], x.get("sha"), x.get("kind")) for x in recs}
    # A sha-less record (from the backfill) and a marker are the same review seen twice when they are within 30
    # minutes, as the backfill matches them; each record absorbs one marker only.
    unsha = collections.defaultdict(list)  # PR -> [time, absorbed] of code-review records that carry no sha
    for x in recs:
        if x.get("kind", "code-review") == "code-review" and not x.get("sha") and x.get("at"):
            unsha[x["pr"]].append([ts(x["at"]), False])
    if d.is_dir():
        mk = []
        for p in d.iterdir():
            m = re.fullmatch(r"(\d+)-([0-9a-f]{40})", p.name)
            if m and (int(m.group(1)), m.group(2), "code-review") not in have:
                mk.append((p.stat().st_mtime, int(m.group(1)), m.group(2)))
        for mtime, pr, sha in sorted(mk):
            mt = dt.datetime.fromtimestamp(mtime, dt.timezone.utc)
            free = [u for u in unsha.get(pr, []) if not u[1] and abs((mt - u[0]).total_seconds()) <= MARKER_DUP_S]
            if free:
                min(free, key=lambda u: abs((mt - u[0]).total_seconds()))[1] = True
                continue
            recs.append({"pr": pr, "sha": sha, "at": mt.strftime("%Y-%m-%dT%H:%M:%SZ"), "kind": "code-review",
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
    known_prs = raw.get("all_pr_numbers") or pr_nums  # every merged PR collected, both windows, for "fixes #N"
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

    # A1 first-pass merge. A PR whose commit list is empty (none returned, or the call failed) is unknown, not clean.
    unknown_commits = sorted(n for n, i in info.items() if not i["commits"])
    measured, proxy = [], []
    for n, i in sorted(info.items()):
        if not i["commits"]:
            continue
        if i["cr"]:
            measured.append(not commits_after_review(i["commits"], i["cr"][0]))
        elif i["runs"]:
            proxy.append(len({x["headSha"] for x in i["runs"]}) == 1)
    a1 = metric(
        "A1", "Share of changes that merge from the first implementation pass", "playbook",
        "Merged PRs with a review record (ledger or marker): no non-merge commit after the first review, anchored on the reviewed "
        "sha when it is on the PR, else on authored dates; a reviewed sha that is gone counts as a push. Without any record: the "
        "PR's CI only ever saw one head sha (proxy). PRs with no commit list are left out.",
        "ledger.jsonl + marker files, gh PR commits, gh CI runs", "mixed",
        {"measured": share(sum(measured), len(measured)), "proxy": share(sum(proxy), len(proxy)),
         "combined": share(sum(measured) + sum(proxy), len(measured) + len(proxy)),
         "left_out_no_commit_list": unknown_commits},
        "Merge commits (headline starts 'Merge ') are not counted as pushes after review. Measured only for PRs reviewed since the ledger began."
        + (" PRs %s have no commit list (a failed gh call?)." % unknown_commits if unknown_commits else ""))

    # A2 rework
    rounds_l, after_open = [], []
    for n, i in sorted(info.items()):
        if i["cr"]:
            rounds_l.append(len({x.get("sha") or x["at"] for x in i["cr"]}))
        if i["commits"]:
            after_open.append(len([c for c in i["real"] if (commit_time(c) or i["created"]) > i["created"]]))
    a2 = metric(
        "A2", "Rework cycles per change", "playbook",
        "Review rounds (distinct code-review shas) per reviewed merged PR, and non-merge commits committed after the PR was opened, per merged PR.",
        "ledger.jsonl + marker files; gh PR commits", "mixed",
        {"review_rounds_mean": r(mean(rounds_l)), "review_rounds_n": len(rounds_l),
         "commits_after_open_mean": r(mean(after_open)), "commits_after_open_median": med(after_open),
         "commits_after_open_n": len(after_open), "left_out_no_commit_list": unknown_commits},
        "Rounds are measured only where a record exists; commits-after-open is measured for every PR with a commit list.")

    # A3 first-pass CI
    succ = fail = canc = norun = other = 0
    for n, i in sorted(info.items()):
        if not i["runs"]:
            norun += 1
            continue
        first = i["runs"][0]
        concl = first.get("conclusion")
        att = raw["attempts"].get(first["databaseId"], {})
        if int(first.get("attempt") or 1) > 1:
            concl = att.get(1, {}).get("conclusion")  # attempt 1's own result; unknown when it could not be fetched
        if concl == "success":
            succ += 1
        elif concl in FAILED:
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
    gate_note = ""
    old_keys = {gate_key(e) for e in g_old["entries"]}
    if "unknown" in (g_old["format"], g_tip["format"]):
        added = None
        how = "unknown"
        gate_note = "NOTE: gate count not computed: " + (g_old.get("why") or g_tip.get("why") or "history unavailable")
        NOTES.append(gate_note[6:])
    elif g_old["format"] == "none":
        added = len(g_tip["entries"])
        how = "the gate list did not exist before the window, so every entry at the tip counts"
    elif g_old["format"] == g_tip["format"]:
        added = len({gate_key(e) for e in g_tip["entries"]} - old_keys)
        how = ("gate files in docs/gates.d present at the tip and absent before the window"
               if g_tip["format"] == "gates.d" else
               "REVIEW.md section 6 bullets at the tip with no match before the window (compared on letters and digits only, first 40)")
    elif g_tip["format"] == "gates.d":
        # The list moved from REVIEW.md bullets to docs/gates.d files: a file whose text matches an old bullet is the same
        # gate, migrated, and is not new.
        texts = g_tip.get("texts", {})
        added = sum(1 for e in g_tip["entries"] if gate_key(texts.get(e, e)) not in old_keys)
        how = "gate files at the tip whose text matches no REVIEW.md section 6 bullet from before the window"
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
                 "gates_at_tip": len(g_tip["entries"]) if g_tip["format"] != "unknown" else None, "repeated_categories": repeats,
                 "review_md_findings": sum(list(x.get("categories") or []).count("review-md")
                                            for i in info.values() for x in i["recs"])},
                "Categories are coarse, so repeated_categories overstates recurrence. A true measure needs a gate id on each finding. " + gate_note)

    # A8 defects
    important = unknown = 0
    for i in info.values():
        for x in i["recs"]:
            if x.get("findings") is None:
                unknown += 1
            else:
                important += int(x["findings"].get("important", 0)) + int(x["findings"].get("blocker", 0))
    escapes, follow_ups = [], []
    for n, i in sorted(info.items()):
        p = i["pr"]
        text = p["title"] + "\n" + (p.get("body") or "")
        hit = p["title"].startswith("Revert") or MAIN_BUG_RE.search(text)
        for m in FIX_RE.finditer(text):
            if int(m.group(4)) in known_prs and int(m.group(4)) != n:
                hit = True
        if hit:
            escapes.append(n)
        elif any(int(m.group(1)) in known_prs and int(m.group(1)) != n for m in FOLLOWUP_RE.finditer(text)):
            follow_ups.append(n)
    a8 = metric("A8", "Defects caught before merge vs escaping", "playbook",
                "Caught: findings rated important or blocker in ledger records of merged PRs. Escaped: merged PRs whose title or body says "
                "it fixes a merged PR (#N in this window) or a `main` bug, plus titles starting 'Revert'. Planned follow-ups (\"follow-up to #N\") are listed apart as a weak signal and not counted.",
                "ledger.jsonl; gh PR titles and bodies", "proxy",
                {"caught_before_merge": important, "reviews_with_unknown_findings": unknown, "escaped_fixes": len(escapes),
                 "escaped_prs": escapes, "planned_follow_ups_weak_signal": follow_ups},
                "Escapes are a text match, so a fix that never names its origin is missed, and an unrelated 'fixes #N' to a window PR is a false hit.")

    def in_window(x):
        try:
            return since <= ts(x["at"]) < until
        except (KeyError, ValueError, TypeError, AttributeError):
            return False
    ci_watch = [x for x in ci_watch if in_window(x)]
    a9v = {"status": "not yet recorded"}
    a9k = "not recorded"
    if ci_watch:
        auto = sum(1 for x in ci_watch if not x.get("paged") and x.get("outcome") != "paged")
        a9v = share(auto, len(ci_watch))
        a9k = "measured"
    a9 = metric("A9", "Share of pipeline failures triaged without paging a human", "playbook",
                "From ci-watch.jsonl: records where no human was paged, over all records.", "ci-watch.jsonl", a9k, a9v,
                "No records in the window (no file, or none dated inside it)." if not ci_watch else "")

    # DORA
    merges_pd = len(prs) / days
    lead = []
    for i in info.values():
        t = [ts(c.get("authoredDate") or c.get("committedDate")) for c in i["commits"]]
        if t:
            lead.append(hours(min(t), i["merged"]))
    b1 = metric("B1", "Deployment frequency (adapted)", "dora",
                "Merges into %s per day, and separately pushes to main (first-parent commits on main) per day. Adapted: %s is an integration branch and "
                "release builds ship from main, so a merge here is an integration, not a deploy." % (base, base),
                "gh PR list; gh commits API for main", "proxy",
                {"merges_per_day": r(merges_pd), "merges": len(prs), "main_commits_per_day": r(len(raw["main_commits"]) / days),
                 "main_commits": len(raw["main_commits"]), "prs_merged_into_main": len(raw["main_prs"]), "window_days": r(days, 1)},
                "First-parent commits on origin/main (or main when there is no origin/main) stand in for pushes; run with --fetch for a current one.")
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

    pr_ttr, b4_unknown = [], []
    for n, i in info.items():
        ev = []
        for run in i["runs"]:
            att = raw["attempts"].get(run["databaseId"])
            if int(run.get("attempt") or 1) > 1 and not att:
                # A re-run whose earlier attempts are unknown: its red-to-green span cannot be told, so it is left out.
                b4_unknown.append(run["databaseId"])
                continue
            if att:
                for k, a in att.items():
                    if a["conclusion"] in ("success",) + FAILED and a["updated_at"]:
                        ev.append((ts(a["updated_at"]), a["conclusion"] == "success"))
            elif run.get("conclusion") in ("success",) + FAILED:
                ev.append((ts(run["updatedAt"]), run["conclusion"] == "success"))
        pr_ttr += ttr_from(ev)
    push_ev = []
    for run in win_runs:
        if run.get("event") == "push" and run.get("headBranch") == base:
            att = raw["attempts"].get(run["databaseId"])
            if int(run.get("attempt") or 1) > 1 and not att:
                b4_unknown.append(run["databaseId"])
                continue
            if att:  # one event per attempt, as for PR runs: a red first attempt then a green re-run is a recovery
                for a_ in att.values():
                    if a_["conclusion"] in ("success",) + FAILED and a_["updated_at"]:
                        push_ev.append((ts(a_["updated_at"]), a_["conclusion"] == "success"))
            elif run.get("conclusion") in ("success",) + FAILED:
                push_ev.append((ts(run["updatedAt"]), run["conclusion"] == "success"))
    push_ttr = ttr_from(push_ev)
    b4 = metric("B4", "Time to restore (adapted)", "dora",
                "Red CI to the next green, in minutes. First choice: CI on pushes to %s. If none, PR-level: a PR's first failed run (any attempt) "
                "to its next successful one. Adapted: the red state is a failing check, not a production incident." % base,
                "gh runs, attempt endpoints", "measured",
                {"basis": "push to %s" % base if push_ttr else "PR-level", "median_min": r(med(push_ttr or pr_ttr)),
                 "p90_min": r(pct(push_ttr or pr_ttr, 0.9)), "n": len(push_ttr or pr_ttr),
                 "push_n": len(push_ttr), "pr_level_n": len(pr_ttr), "runs_left_out_no_attempt_detail": len(b4_unknown)},
                "Cancelled runs do not start or end a red period. A failure never followed by a green is not counted. "
                "Re-run runs (attempt above 1) with no attempt detail are left out." + (
                    " NOTE: %d such runs left out." % len(b4_unknown) if b4_unknown else ""))
    if b4_unknown:
        NOTES.append("B4: %d re-run CI runs have no attempt detail and are left out" % len(b4_unknown))

    # Harness extras
    sha_runs = {x["headSha"] for x in win_runs if x.get("event") == "pull_request"}
    hist = {}  # sha -> [(time, jobname, ok)]
    inspected = infra = unavailable = 0
    infra_jobs = []
    win_ids = {x["databaseId"]: x["headSha"] for x in win_runs}
    pr_ids = {x["databaseId"] for x in win_runs if x.get("event") == "pull_request"}
    for rid, per in raw["attempts"].items():
        if rid not in win_ids:
            continue
        sha = win_ids[rid]
        for k, a in per.items():
            for j in a["jobs"]:
                t = ts(j.get("completed_at") or j.get("started_at") or a["updated_at"])
                if t is not None and j.get("conclusion") in ("success",) + FAILED and rid in pr_ids:  # same population as the denominator
                    hist.setdefault(sha, []).append((t, j["name"], j["conclusion"] == "success"))
                if j.get("conclusion") in FAILED + ("cancelled",) and j["id"] in raw.get("annotations_missing", ()):
                    unavailable += 1  # annotations skipped or failed: neither an infra failure nor a clean one
                elif j.get("conclusion") in FAILED + ("cancelled",):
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
                "Failed or cancelled jobs whose annotations mention 'not acquired by Runner' (the runner-shortage message).",
                "gh check-run annotations", "measured", {"infra_jobs": infra, "failed_or_cancelled_jobs_inspected": inspected,
                                              "annotations_unavailable": unavailable},
                "Annotations only; a runner loss that left no annotation is missed. Jobs whose annotations were skipped at the API "
                "cap or failed to fetch are left out of both counts (%d here)." % unavailable
                + (" WARNING: the API call cap was hit, so C2 undercounts." if raw.get("api_cap_hit") else ""))
    c3 = metric("C3", "Conflicts", "harness", "PRs that were DIRTY at some point.", "none", "not recorded",
                {"status": "skipped"},
                "GitHub's timeline has no merge-state event, only the current mergeStateStatus, so history cannot be read cheaply.")

    metrics = [a1, a2, a3, a4, a5, a6, a7, a8, a9, b1, b2, b3, b4, c1, c2, c3]
    failed = raw.get("failed") or {}

    def unknown(m, why):
        m["value"], m["kind"], m["notes"] = {"status": "unknown", "why": why}, "not recorded", why
        m.pop("headline", None)

    for m in metrics:
        if failed.get("prs") and m["id"] in ("A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "B1", "B2", "B3", "B4"):
            unknown(m, "the merged PR list could not be read")
        elif failed.get("runs") and m["id"] in ("A3", "B4", "C1", "C2"):
            unknown(m, "CI runs for %s could not be read" % ", ".join(failed["runs"]))
        elif failed.get("runs") and m["id"] == "A1":  # the measured part does not need CI runs; the proxy and the total do
            m["value"]["proxy"] = m["value"]["combined"] = {"status": "unknown", "why": "CI runs could not be read"}
            m["notes"] += " The proxy and combined shares are unknown: CI runs for %s could not be read." % ", ".join(failed["runs"])
        elif failed.get("main_prs") and m["id"] == "B1":
            m["value"]["prs_merged_into_main"] = None
            m["notes"] += " PRs merged into main could not be read."
    return {"meta": {"repo": REPO, "base": base, "since": since.isoformat(), "until": until.isoformat(),
                     "merged_prs": len(prs), "ledger_records": len(ledger),
                     "prs_with_review_records": sum(1 for i in info.values() if i["recs"])}, "metrics": metrics}


# ---- periods, trend, review cadence ----------------------------------------------------------------

def windows(period, calendar, now, since=None):
    """((cur_since, cur_until), (prev_since, prev_until)). Rolling: the last 7 or 30 days and the span before it.
    Calendar: the current Monday-based week or month so far, and the same elapsed span of the previous one. An explicit since wins:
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
        prev_start = start - dt.timedelta(days=7)
    else:
        start = day.replace(day=1)
        prev_start = (start - dt.timedelta(days=1)).replace(day=1)
    # The previous period over the same elapsed span, so a Monday is not compared with a whole week.
    return (start, now), (prev_start, min(prev_start + (now - start), start))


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
    for note in m.get("collection_notes", []):
        lines.insert(2, "NOTE: " + note)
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
    global run_gh, run_git, CACHE_DIR, RETRY_DELAY, API_CAP
    saved = (run_gh, run_git, CACHE_DIR)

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
        if args[0] == "rev-list":  # the gate list as it stood before the 3rd was "old"; later snapshots are the tip's
            return "old\n" if args[2][len("--before="):] < "2026-12-04" else "origin-late\n"
        if args[0] == "ls-tree":
            return "docs/REVIEW.md\n" if args[-1] == "docs/REVIEW.md" else ""
        if args[0] == "log":
            return "2026-12-05T00:00:00+00:00\n2026-12-06T00:00:00+00:00\n"
        if args[0] == "show":
            return review_md if args[1].startswith("origin") else "# R\n## 6. Every failure tightens a gate\n- gate one\n## 7. Next\n"
        return ""

    run_gh, run_git = fake_gh, fake_git
    try:
        with tempfile.TemporaryDirectory() as d:
            CACHE_DIR = Path(d) / "api-cache"  # never the real cache
            led = Path(d) / "ledger.jsonl"
            recs = [{"pr": 1, "sha": "s1", "at": "2026-12-02T00:10:00Z", "kind": "code-review", "level": "medium",
                     "findings": {"important": 1, "nit": 0}, "categories": ["review-md", "security"], "policy_cites": 0},
                    {"pr": 2, "sha": None, "at": "2026-12-03T01:00:00Z", "kind": "key-review", "findings": {"important": 2},
                     "categories": ["security"], "policy_cites": 1}]
            led.write_text("\n".join(json.dumps(x) for x in recs) + "\n")
            (Path(d) / "ci-watch.jsonl").write_text("\n".join(json.dumps(x) for x in
                [{"at": "2026-12-02T00:00:00Z", "paged": False}, {"at": "2026-12-03T00:00:00Z", "paged": False},
                 {"at": "2026-12-04T00:00:00Z", "paged": True}]) + "\n")
            since, until = ts("2026-12-01T00:00:00Z"), ts("2026-12-11T00:00:00Z")
            raw = collect(REPO, "native-ui", dt.datetime(2026, 11, 25, tzinfo=dt.timezone.utc), until, bounds=[since, ts("2026-12-03T00:00:00Z")])
            rep = compute(slice_raw(raw, since, until), load_ledger(led), load_ci_watch(led), since, until, "native-ui")
            M = {x["id"]: x["value"] for x in rep["metrics"]}

            def eq(got, want, what):
                assert got == want, "%s: got %r want %r" % (what, got, want)

            # PR 1 had one review round but a fix was committed after it: not a first-pass merge.
            eq((M["A1"]["measured"]["count"], M["A1"]["measured"]["of"]), (0, 1), "A1 measured")
            eq((M["A1"]["proxy"]["count"], M["A1"]["proxy"]["of"]), (1, 2), "A1 proxy")
            eq((M["A1"]["combined"]["count"], M["A1"]["combined"]["of"]), (1, 3), "A1 combined")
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
            eq(fmt(windows("week", True, now)), ("12-14", "12-17", "12-07", "12-10"), "calendar week")
            eq(fmt(windows("month", True, now)), ("12-01", "12-17", "11-01", "11-17"), "calendar month")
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

            # ---- review-round fixes ----
            here = Path(__file__).resolve().parent
            import importlib.util as iu

            def load(name):
                sp = iu.spec_from_file_location(name.replace("-", "_"), here / (name + ".py"))
                mod = iu.module_from_spec(sp)
                sp.loader.exec_module(mod)
                return mod
            app, back = load("sdlc-ledger-append"), load("sdlc-ledger-backfill")

            # 1: a verdict counts only from a reviewer agent's task-notification.
            tr_path = Path(d) / "t.jsonl"

            def tu(i, name, inp):
                return {"type": "assistant", "timestamp": "2026-12-05T10:00:00Z",
                        "message": {"content": [{"type": "tool_use", "id": i, "name": name, "input": inp}]}}

            def note(i, text, ty="user", at="2026-12-05T11:00:00Z"):
                return {"type": ty, "timestamp": at, "message": {"content": "<task-notification>\n<tool-use-id>%s</tool-use-id>\n<result>%s</result>\n</task-notification>" % (i, text)}}
            rows = [
                tu("k1", "Agent", {"subagent_type": "key-crypto-reviewer", "prompt": "Review PR #200 for key code"}),
                note("k1", "Verdict: APPROVE WITH CHANGES. one note"),
                tu("g1", "Agent", {"subagent_type": "general-purpose", "prompt": "Check PR #201 key handling"}),
                note("g1", "Verdict: BLOCK for #201"),
                tu("d1", "Agent", {"subagent_type": "design-reviewer", "prompt": "Look at PR #202 screenshots"}),
                note("d1", "Verdict: BLOCKED (REQUEST CHANGES)"),
                {"type": "user", "timestamp": "2026-12-05T12:00:00Z", "message": {"content": "Verdict: BLOCK, PR #203 key review"}},
                {"type": "user", "timestamp": "2026-12-05T12:01:00Z", "message": {"content": [{"type": "tool_result", "tool_use_id": "x", "content": "Verdict: APPROVE for PR #204"}]}},
                tu("c1", "Skill", {"skill": "code-review", "args": "https://github.com/ByteApps/graffito/pull/205 high"}),
                note("c1", 'Review of [the diff]:\n```json\n[{"summary":"cites REVIEW.md","severity":"important","category":"x"}]\n```'),
                tu("c2", "Skill", {"skill": "code-review", "args": "medium 206"}),
                note("c2", '[{"severity":"nit"}]'),
            ]
            tr_path.write_text("\n".join(json.dumps(x) for x in rows) + "\n")
            got = back.scan(str(tr_path), "ByteApps/graffito", {}, {})
            eq(sorted((x["pr"], x["kind"], x["verdict"]) for x in got),
               [(200, "key-review", "APPROVE WITH CHANGES"), (202, "design-review", "BLOCK"), (205, "code-review", "")], "backfill kinds")
            cr = next(x for x in got if x["pr"] == 205)
            eq((cr["level"], cr["findings"]["important"], cr["policy_cites"]), ("high", 1, 1), "backfill code-review")

            # 2: a marker is not a second review next to a sha-less record from the same time.
            ld = Path(d) / "led2"
            ld.mkdir()
            (ld / "ledger.jsonl").write_text(json.dumps({"pr": 7, "sha": None, "at": "2026-12-05T10:00:00Z", "kind": "code-review",
                                                          "findings": {"important": 0}, "categories": []}) + "\n")
            for name, at in (("b" * 40, "2026-12-05T10:20:00Z"), ("d" * 40, "2026-12-05T10:25:00Z"), ("c" * 40, "2026-12-05T11:30:00Z")):
                f = ld / ("7-" + name)
                f.write_text("")
                os.utime(f, (ts(at).timestamp(), ts(at).timestamp()))
            got = load_ledger(ld / "ledger.jsonl")
            # b (20 min from the record) is the record's marker; d is also within 30 min but the record is taken; c is too far.
            eq(sorted(x.get("sha") or "-" for x in got), ["-", "c" * 40, "d" * 40], "marker dedupe")

            # 3: a rebase (new committer dates, same authored dates) is not rework; a pushed fix is.
            rb = [{"oid": "n1", "messageHeadline": "a", "authoredDate": "2026-12-05T08:00:00Z", "committedDate": "2026-12-05T12:00:00Z"},
                  {"oid": "n2", "messageHeadline": "b", "authoredDate": "2026-12-05T09:00:00Z", "committedDate": "2026-12-05T12:00:00Z"}]
            rec = {"sha": "gone", "at": "2026-12-05T10:00:00Z"}
            eq(len(commits_after_review(rb, dict(rec, sha=None))), 0, "no sha: a rebase is not rework")
            eq(len(commits_after_review(rb, rec)), 1, "item 8: reviewed sha gone (amend or force-push) is one round")
            eq(len(commits_after_review(rb + [{"oid": "n3", "messageHeadline": "c", "authoredDate": "2026-12-05T10:30:00Z", "committedDate": "2026-12-05T10:30:00Z"}], rec)), 1, "fix after review")
            eq([c["oid"] for c in commits_after_review(rb, {"sha": "n1", "at": "2026-12-05T20:00:00Z"})], ["n2"], "anchored on reviewed sha")

            # 4: the findings array is found whatever surrounds it.
            arr = '[{"severity":"nit","summary":"x"}]'
            eq(len(app.parse_findings_array(arr)), 1, "whole input")
            eq(len(app.parse_findings_array("See [1] below:\n" + arr + "\nnote [2]")), 1, "array inside prose")
            eq(app.parse_findings_array("[]"), [], "empty array")
            eq(app.parse_findings_array("no json"), None, "no array")

            # 5: word boundaries on the main-bug match.
            assert MAIN_BUG_RE.search("a bug in main") and MAIN_BUG_RE.search("the `main` bug")
            assert not MAIN_BUG_RE.search("a domain bug") and not MAIN_BUG_RE.search("remain bugs") and not MAIN_BUG_RE.search("bug in maintenance")

            # 8: --stdin needs --sha; validation of --findings.
            for argv in (["--pr", "1", "--stdin", "--ledger", str(Path(d) / "x.jsonl")],
                         ["--pr", "1", "--findings", "bogus=1", "--ledger", str(Path(d) / "x.jsonl")],
                         ["--pr", "1", "--findings", "nit=-1", "--ledger", str(Path(d) / "x.jsonl")]):
                import contextlib, io
                try:
                    with contextlib.redirect_stderr(io.StringIO()):
                        app.main(argv)
                    raise AssertionError("accepted %r" % argv)
                except SystemExit as e:
                    assert e.code == 2, argv
            assert not (Path(d) / "x.jsonl").exists()
            r1 = {"pr": 9, "sha": "s", "at": "t", "kind": "code-review", "level": "medium"}
            assert app.append_record(Path(d) / "dd.jsonl", r1) and not app.append_record(Path(d) / "dd.jsonl", dict(r1))
            assert app.append_record(Path(d) / "dd.jsonl", dict(r1, level="high"))  # 11: level is part of the key

            # 10: runner-shortage detection against real annotation fixtures.
            fx = here / "tests/fixtures/ci-watch"
            for name, want in (("shortage", True), ("superseded", False), ("timeout", False)):
                msgs = [x.get("message", "") for x in json.loads((fx / (name + "-annotations.json")).read_text())]
                eq(any(INFRA_RE.search(m) for m in msgs), want, "infra fixture " + name)
            assert not INFRA_RE.search("lost communication with the server")

            # 14: a failing gh call is retried, then skipped with a note; 15: unknown attempt 1 is no_conclusion.
            global RETRY_DELAY
            old_delay, RETRY_DELAY = RETRY_DELAY, 0
            calls = {"n": 0}

            def flaky(args):
                calls["n"] += 1
                if calls["n"] < 3:
                    raise RuntimeError("boom")
                return '{"ok": 1}'
            run_gh = flaky
            eq(gh_json(["x"], {}), {"ok": 1}, "retry succeeds")

            def dead(args):
                raise RuntimeError("down")
            run_gh = dead
            del NOTES[:]
            eq(gh_json(["api", "y"], {}), {}, "dead call gives the default")
            assert NOTES and "down" in NOTES[0]
            del NOTES[:]
            RETRY_DELAY = old_delay
            run_gh = fake_gh
            r2 = [dict(runs[4])]  # run 31 re-run (attempt 2), its attempt 1 not fetched
            raw3 = dict(slice_raw(raw, since, until), runs=r2 + [x for x in runs if x["headBranch"] != "b3"], attempts={})
            a3 = next(x for x in compute(raw3, load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "A3")["value"]
            eq(a3["no_conclusion"], 1, "A3 unknown attempt 1")

            # ---- second review round ----
            # 1: ci-watch records outside the window are not counted.
            cw = [{"at": "2026-12-02T00:00:00Z", "paged": False}, {"at": "2026-12-03T00:00:00Z", "paged": True},
                  {"at": "2026-11-01T00:00:00Z", "paged": True}, {"at": "2026-12-20T00:00:00Z", "paged": True}, {"paged": True}]
            a9 = next(x for x in compute(slice_raw(raw, since, until), load_ledger(led), cw, since, until, "native-ui")["metrics"] if x["id"] == "A9")
            eq((a9["value"]["count"], a9["value"]["of"]), (1, 2), "A9 window filter")

            # 3: C1 counts pull_request runs only. A push run on the base that flaked must not add a flake.
            push = run(99, "p1", "native-ui", "success", 2, "2026-12-05T00:00:00Z", "2026-12-05T01:00:00Z", ev="push")
            pa = {1: {"conclusion": "failure", "updated_at": "2026-12-05T00:30:00Z",
                      "jobs": [{"id": 991, "name": "P", "conclusion": "failure", "completed_at": "2026-12-05T00:30:00Z"}]},
                  2: {"conclusion": "success", "updated_at": "2026-12-05T01:00:00Z",
                      "jobs": [{"id": 992, "name": "P", "conclusion": "success", "completed_at": "2026-12-05T01:00:00Z"}]}}
            raw5 = dict(slice_raw(raw, since, until), runs=runs + [push], attempts={**raw["attempts"], 99: pa})
            c1 = next(x for x in compute(raw5, load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "C1")["value"]
            eq((c1["flaked_jobs"], c1["shas_with_ci"]), (1, 5), "C1 pull_request only")

            # 7: two verdicts on the same head are two records; the same verdict twice is one.
            vl = Path(d) / "v.jsonl"
            kr = {"pr": 5, "sha": "s", "at": "t", "kind": "key-review", "level": "", "verdict": "BLOCK"}
            assert app.append_record(vl, kr) and not app.append_record(vl, dict(kr))
            assert app.append_record(vl, dict(kr, verdict="APPROVE"))
            eq(len(app.read_ledger(vl)), 2, "verdict in dedup key")

            # 6, 2, 11: level default per kind, the pre_existing and other buckets, --at normalised.
            lp = Path(d) / "l.jsonl"
            app.main(["--pr", "3", "--sha", "a" * 40, "--kind", "key-review", "--verdict", "APPROVE", "--at", "2026-12-05T12:00:00+02:00", "--ledger", str(lp)])
            app.main(["--pr", "3", "--sha", "a" * 40, "--kind", "code-review", "--ledger", str(lp)])
            kr_rec, cr_rec = app.read_ledger(lp)
            eq((kr_rec["level"], cr_rec["level"], kr_rec["at"]), ("", "medium", "2026-12-05T10:00:00Z"), "level default and --at")
            cnt, _, _ = app.summarize_findings([{"severity": "pre-existing"}, {"severity": "weird"}, {"severity": "Important"}])
            eq((cnt["pre_existing"], cnt["other"], cnt["important"]), (1, 1, 1), "severity buckets")
            try:
                with contextlib.redirect_stderr(io.StringIO()):
                    app.main(["--pr", "3", "--at", "yesterday", "--ledger", str(lp)])
                raise AssertionError("accepted a bad --at")
            except SystemExit as e:
                assert e.code == 2

            # 10: an unreadable history is told apart from a file that was not there yet.
            g_none = {"format": "none", "entries": []}
            g_unk = {"format": "unknown", "entries": [], "why": "no commit before the window"}
            gk = dict(slice_raw(raw, since, until), gates={"old": g_unk, "tip": raw["gates_at"]["tip"]})
            del NOTES[:]
            a7 = next(x for x in compute(gk, load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "A7")
            eq(a7["value"]["gates_added"], None, "unknown history gives no count")
            assert NOTES and "gate count not computed" in NOTES[0]
            del NOTES[:]
            gn = dict(slice_raw(raw, since, until), gates={"old": g_none, "tip": raw["gates_at"]["tip"]})
            a7 = next(x for x in compute(gn, load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "A7")
            eq(a7["value"]["gates_added"], len(raw["gates_at"]["tip"]["entries"]), "absent file counts all")

            # 4: the on-disk cache serves a finished run a second time without any gh call.
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-2"
            seen = []

            def spy(args):
                seen.append(args[1] if args[0] == "api" else "")
                return fake_gh(args)
            run_gh = spy
            collect(REPO, "native-ui", since, until)
            first_calls = sum("/attempts/" in x or "check-runs" in x for x in seen)
            del seen[:]
            collect(REPO, "native-ui", since, until)
            eq((first_calls > 0, sum("/attempts/" in x or "check-runs" in x for x in seen)), (True, 0), "cache")
            run_gh, CACHE_DIR = fake_gh, old_cache

            # ---- third review round ----
            # 1: a result built from a failed call is not cached; a clean attempt is.
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-3"
            old_delay, RETRY_DELAY = RETRY_DELAY, 0

            def no_annotations(args):
                if args[0] == "api" and "check-runs" in args[1]:
                    raise RuntimeError("annotations down")
                return fake_gh(args)
            run_gh = no_annotations
            del NOTES[:]
            collect(REPO, "native-ui", since, until)
            cached = sorted(x.name for x in CACHE_DIR.iterdir())
            assert "ByteApps_graffito-31-2.json" in cached, cached  # all jobs passed: nothing to fetch, safe to keep
            assert "ByteApps_graffito-31-1.json" not in cached, cached  # its failed job's annotations could not be read
            assert "ByteApps_graffito-10-1.json" not in cached, cached
            run_gh, CACHE_DIR, RETRY_DELAY = fake_gh, old_cache, old_delay
            del NOTES[:]

            # 2: one round, but a commit after the review, is not first pass; a clean one is.
            two = [{"oid": "a", "messageHeadline": "x", "authoredDate": "2026-12-05T08:00:00Z"},
                   {"oid": "b", "messageHeadline": "y", "authoredDate": "2026-12-05T11:00:00Z"}]
            eq(len(commits_after_review(two, {"sha": "a", "at": "2026-12-05T09:00:00Z"})), 1, "fix after one review")
            eq(len(commits_after_review(two, {"sha": "b", "at": "2026-12-05T12:00:00Z"})), 0, "reviewed the last commit")

            # 3: an empty commit list is unknown, not clean; a commit with no dates does not crash.
            pr_empty = [dict(p_) if p_["number"] != 2 else dict(p_, commits=[]) for p_ in slice_raw(raw, since, until)["prs"]]
            raw6 = dict(slice_raw(raw, since, until), prs=pr_empty)
            m6 = {x["id"]: x for x in compute(raw6, load_ledger(led), [], since, until, "native-ui")["metrics"]}
            eq((m6["A1"]["value"]["combined"]["of"], m6["A1"]["value"]["left_out_no_commit_list"]), (2, [2]), "A1 leaves out no commit list")
            eq((m6["A2"]["value"]["commits_after_open_n"], m6["A2"]["value"]["left_out_no_commit_list"]), (2, [2]), "A2 leaves out no commit list")
            assert "no commit list" in m6["A1"]["notes"]
            eq(len(commits_after_review([{"oid": "z", "messageHeadline": "nodate"}], {"sha": None, "at": "2026-12-05T09:00:00Z"})), 0, "no date")

            # 5: the level is a standalone word.
            eq(back.LEVEL_RE.search("--max-findings 5 https://x/pull/1").group(1) if back.LEVEL_RE.search("--max-findings 5 https://x/pull/1") else None, None, "no level in a flag")
            eq(back.LEVEL_RE.search("xhigh https://x/pull/1").group(1), "xhigh", "level word")
            # 6, 7: naive times are UTC; --until takes a date or a time.
            eq(ts("2026-12-05T10:00:00").utcoffset(), dt.timedelta(0), "naive is UTC")
            eq(parse_when("2026-12-05"), ts("2026-12-05T00:00:00Z"), "date")
            eq(parse_when("2026-12-05T13:30:00+01:00"), ts("2026-12-05T12:30:00Z"), "full time")
            # 8: an unresolvable base stops before any gh call.
            calls_seen = []
            run_gh, run_git = (lambda a: calls_seen.append(a) or "[]"), (lambda a: "")
            try:
                collect(REPO, "nope", since, until)
                raise AssertionError("collect accepted an unknown base")
            except SystemExit:
                pass
            eq(calls_seen, [], "no gh call before the base resolves")
            run_gh, run_git = fake_gh, fake_git
            # 10: no sha and no --at: refused.
            app.head_sha = lambda pr, repo: None
            try:
                with contextlib.redirect_stderr(io.StringIO()):
                    app.main(["--pr", "3", "--ledger", str(Path(d) / "n.jsonl")])
                raise AssertionError("appended with nothing to key on")
            except SystemExit as e:
                assert e.code == 2
            # 11: a reworded bullet is not a new gate; a gates.d file is identified by its path.
            eq(gate_key("A test that SKIPPED itself, locally!"), gate_key("a test that skipped itself locally"), "loose gate key")
            eq(gate_key("docs/gates.d/x.md"), "docs/gates.d/x.md", "gates.d key")
            # ---- fourth review round ----
            # 1: annotation fetches skipped at the cap are reported, and the partial attempt is not cached.
            old_cap, API_CAP = API_CAP, 1
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-4"
            del NOTES[:]
            rawc = collect(REPO, "native-ui", since, until)
            assert rawc["api_cap_hit"] and any("cap" in n_ for n_ in NOTES), NOTES
            eq(sorted(x.name for x in CACHE_DIR.iterdir()) if CACHE_DIR.exists() else [], [], "capped attempts are not cached")
            API_CAP, CACHE_DIR = old_cap, old_cache
            del NOTES[:]
            # 2: a planned follow-up is not an escaped defect, but is listed as a weak signal.
            assert FIX_RE.search("Fixes the crash from #5") and not FIX_RE.search("Follow-up to #5")
            fu = [dict(p_, title="Follow-up to #1", body="") if p_["number"] == 3 else p_ for p_ in slice_raw(raw, since, until)["prs"]]
            a8 = next(x for x in compute(dict(slice_raw(raw, since, until), prs=fu), load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "A8")["value"]
            eq((a8["escaped_prs"], a8["planned_follow_ups_weak_signal"]), ([2], [3]), "follow-up apart")
            # 4: a verdict record never takes a marker's sha.
            tp2 = Path(d) / "t2.jsonl"
            tp2.write_text("\n".join(json.dumps(x) for x in rows) + "\n")
            mk_at = ts("2026-12-05T11:00:00Z").timestamp()
            got2 = back.scan(str(tp2), "ByteApps/graffito", {200: [(mk_at, "e" * 40)], 205: [(mk_at, "f" * 40)]}, {})
            eq(sorted((x["pr"], x["sha"]) for x in got2), [(200, None), (202, None), (205, "f" * 40)], "marker sha for code reviews only")
            # 5: a job with no timestamp anywhere does not reach sorted().
            nt = {"conclusion": "failure", "updated_at": None, "jobs": [{"id": 1, "name": "Z", "conclusion": "failure"}]}
            nt2 = {"conclusion": "success", "updated_at": None, "jobs": [{"id": 2, "name": "Z", "conclusion": "success"}]}
            rawn = dict(slice_raw(raw, since, until), attempts={**raw["attempts"], 31: {1: nt, 2: nt2}})
            compute(rawn, load_ledger(led), [], since, until, "native-ui")

            # ---- fifth review round ----
            # 1: gate files migrated from REVIEW.md bullets match by text and are not new.
            gmig = {"old": {"format": "review-md-s6", "entries": ["A test that skipped itself", "Two verify runs at once"]},
                    "tip": {"format": "gates.d", "entries": ["docs/gates.d/2026-12-19-01-a.md", "docs/gates.d/2026-12-19-02-b.md", "docs/gates.d/2026-12-20-01-c.md"],
                            "texts": {"docs/gates.d/2026-12-19-01-a.md": "A test that skipped itself!", "docs/gates.d/2026-12-19-02-b.md": "Two verify runs at once.",
                                      "docs/gates.d/2026-12-20-01-c.md": "A genuinely new gate"}}}
            a7g = next(x for x in compute(dict(slice_raw(raw, since, until), gates=gmig), load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "A7")
            eq(a7g["value"]["gates_added"], 1, "migrated gates are matched by text")
            # 2: jobs whose annotations are missing are left out of C2 and counted apart.
            rawm = dict(slice_raw(raw, since, until), annotations_missing={311}, api_cap_hit=True)
            c2 = next(x for x in compute(rawm, load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "C2")
            eq((c2["value"]["infra_jobs"], c2["value"]["failed_or_cancelled_jobs_inspected"], c2["value"]["annotations_unavailable"]), (0, 2, 1), "C2 leaves out missing")
            assert "WARNING" in c2["notes"] and "(1 here)" in c2["notes"]
            old_delay, RETRY_DELAY = RETRY_DELAY, 0
            run_gh = no_annotations
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-5"
            rawf = collect(REPO, "native-ui", since, until)
            assert {101, 301, 311} <= rawf["annotations_missing"], rawf["annotations_missing"]
            run_gh, RETRY_DELAY, CACHE_DIR = fake_gh, old_delay, old_cache
            del NOTES[:]
            # 3: a resumed review agent notifies twice; the record keeps the last findings.
            two_rows = [tu("c9", "Skill", {"skill": "code-review", "args": "medium https://github.com/ByteApps/graffito/pull/210"}),
                        note("c9", '[{"severity":"nit"}]', at="2026-12-05T11:00:00Z"),
                        note("c9", '[{"severity":"important"},{"severity":"important"}]', at="2026-12-05T11:30:00Z")]
            t9 = Path(d) / "t9.jsonl"
            t9.write_text("\n".join(json.dumps(x) for x in two_rows) + "\n")
            got9 = back.scan(str(t9), "ByteApps/graffito", {}, {})
            eq([(x["pr"], x["findings"]["important"], x["at"]) for x in got9], [(210, 2, "2026-12-05T11:30:00Z")], "last notification wins")
            # 4: --at without --sha stores no sha, never the current head.
            app.head_sha = lambda pr, repo: "f" * 40
            l4 = Path(d) / "l4.jsonl"
            app.main(["--pr", "4", "--at", "2026-12-05T10:00:00Z", "--ledger", str(l4)])
            eq(app.read_ledger(l4)[0]["sha"], None, "--at without --sha")
            # 5: a git failure is told apart from empty output, and gives an unknown gate list and a NOTE.
            eq(saved[1](["config", "--get", "no.such.key.here"]), None, "failed git is None")
            eq(saved[1](["ls-tree", "--name-only", "HEAD", "no/such/path"]), "", "empty output is empty, not None")
            run_git = lambda args: None if args[0] == "ls-tree" else fake_git(args)
            gk2 = gate_entries("native-ui", None)
            eq(gk2["format"], "unknown", "git failure is unknown")
            run_git = fake_git
            del NOTES[:]
            a7u = next(x for x in compute(dict(slice_raw(raw, since, until), gates={"old": gk2, "tip": gk2}), load_ledger(led), [], since, until, "native-ui")["metrics"] if x["id"] == "A7")
            assert a7u["value"]["gates_added"] is None and NOTES
            del NOTES[:]
            # ---- sixth review round ----
            # 1: a gate file git cannot show makes the list unknown, never an empty gate.
            run_git = lambda args: ("docs/gates.d/2026-12-19-01-a.md\n" if args[0] == "ls-tree" and "-r" in args else None) if args[0] in ("ls-tree", "show") else fake_git(args)
            gs = gate_entries("native-ui", None)
            eq(gs["format"], "unknown", "show failure is unknown")
            assert "git show failed" in gs["why"]
            run_git = fake_git
            # 2: markers match one to one: the second review of a PR does not reuse the first one's marker.
            mk_t = ts("2026-12-05T10:05:00Z").timestamp()
            recs2 = [{"pr": 220, "sha": None, "at": "2026-12-05T10:10:00Z", "kind": "code-review"},
                     {"pr": 220, "sha": None, "at": "2026-12-05T10:00:00Z", "kind": "code-review"}]
            back.assign_shas(recs2, {220: [(mk_t, "m" * 40)]}, set())
            eq(sorted((x["at"][-9:-1], x["sha"]) for x in recs2), [("10:00:00", "m" * 40), ("10:10:00", None)], "one marker, one review")
            recs3 = [dict(x, sha=None) for x in recs2]
            back.assign_shas(recs3, {220: [(mk_t, "m" * 40), (mk_t + 400, "n" * 40)]}, set())
            eq(sorted(x["sha"] for x in recs3), ["m" * 40, "n" * 40], "two markers, two reviews")
            used = {"m" * 40}
            recs4 = [dict(recs2[0], sha=None)]
            back.assign_shas(recs4, {220: [(mk_t, "m" * 40)]}, used)
            eq(recs4[0]["sha"], None, "a marker already in the ledger is taken")
            # 3: PR numbers come from this repository's URLs and "#N" only.
            txt = "see https://github.com/other/repo/pull/99, dated #2026-12-05 and 2026-12-05, PR 301, issue#7, and #200 here"
            eq(back.prs_in(txt, "ByteApps/graffito", {}), {200}, "prs_in")
            eq(back.prs_in("https://github.com/ByteApps/graffito/pull/12", "ByteApps/graffito", {}), {12}, "own URL")
            # ---- seventh review round ----
            # 1: running the backfill twice on the same transcript appends nothing the second time.
            bl = Path(d) / "bf"
            bl.mkdir()
            mk5 = bl / ("205-" + "9" * 40)
            mk5.write_text("")
            os.utime(mk5, (ts("2026-12-05T11:00:00Z").timestamp(),) * 2)
            import contextlib, io
            counts_ = []
            for _ in range(2):
                with contextlib.redirect_stdout(io.StringIO()):
                    back.main(["--ledger", str(bl / "ledger.jsonl"), "--markers", str(bl), str(tr_path)])
                counts_.append(len(app.read_ledger(bl / "ledger.jsonl")))
            assert counts_[0] >= 1, counts_
            eq(counts_[1], counts_[0], "backfill re-run appends nothing")
            eq([x["sha"] for x in app.read_ledger(bl / "ledger.jsonl") if x["pr"] == 205], ["9" * 40], "first run took the marker")
            # 2: pages are joined; a failed or unreadable page is unknown, never a short list.
            run_gh = lambda args: '{"jobs":[{"id":1}]}\n{"jobs":[{"id":2},{"id":3}]}'
            eq([j["id"] for j in gh_paged(["api", "x"], "jobs")], [1, 2, 3], "object pages joined")
            run_gh = lambda args: '[{"message":"a"}][{"message":"b"}]'
            eq(len(gh_paged(["api", "x"])), 2, "array pages joined")
            run_gh = lambda args: '{"jobs": [1'
            del NOTES[:]
            eq(gh_paged(["api", "x"], "jobs"), None, "unreadable page")
            assert NOTES
            old_delay, RETRY_DELAY = RETRY_DELAY, 0
            run_gh = dead
            eq(gh_paged(["api", "x"], "jobs"), None, "failed page")
            def jobs_down(args):
                if args[0] == "api" and "/jobs" in args[1]:
                    raise RuntimeError("jobs down")
                return fake_gh(args)
            run_gh = jobs_down
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-7"
            del NOTES[:]
            rawj = collect(REPO, "native-ui", since, until)
            eq(rawj["attempts"], {}, "runs with unknown job lists are left out")
            assert any("job list" in n_ and "unavailable" in n_ for n_ in NOTES), NOTES
            run_gh, RETRY_DELAY, CACHE_DIR = fake_gh, old_delay, old_cache
            del NOTES[:]
            # ---- eighth review round ----
            # 1: [] counts as "no findings" only when it is the whole input; a malformed findings array is not a clean review.
            eq(app.parse_findings_array("```json\n[]\n```"), [], "fenced empty array")
            eq(app.parse_findings_array('The review returns [] when clean.\n[{"severity":"important","summary":"x"'), None, "malformed array")
            eq(app.parse_findings_array('Nothing found; the tool returns [] here.'), None, "[] in prose")
            tm = Path(d) / "tm.jsonl"
            tm.write_text("\n".join(json.dumps(x) for x in [
                tu("m1", "Skill", {"skill": "code-review", "args": "medium https://github.com/ByteApps/graffito/pull/230"}),
                note("m1", 'returns [] when clean. [{"severity":"important","summary":"cut off'),
                tu("m2", "Skill", {"skill": "code-review", "args": "medium https://github.com/ByteApps/graffito/pull/231"}),
                note("m2", "```json\n[]\n```")]) + "\n")
            eq([(x["pr"], x["findings"]["important"]) for x in back.scan(str(tm), "ByteApps/graffito", {}, {})], [(231, 0)], "malformed review left out")
            # 2: a re-run with no attempt detail is left out of B4 with a NOTE.
            ra = [run(60, "q1", "bq", "failure", 1, "2026-12-06T00:00:00Z", "2026-12-06T00:10:00Z"),
                  run(61, "q2", "bq", "success", 2, "2026-12-06T00:20:00Z", "2026-12-06T00:40:00Z")]
            prq = {"number": 9, "title": "t", "body": "", "createdAt": "2026-12-05T23:00:00Z", "mergedAt": "2026-12-06T01:00:00Z",
                   "headRefName": "bq", "commits": [commit("c", "2026-12-05T22:00:00Z")]}
            rawq = dict(slice_raw(raw, since, until), prs=[prq], runs=ra, attempts={})
            del NOTES[:]
            b4 = next(x for x in compute(rawq, [], [], since, until, "native-ui")["metrics"] if x["id"] == "B4")["value"]
            eq((b4["runs_left_out_no_attempt_detail"], b4["pr_level_n"]), (1, 0), "B4 leaves out re-run without detail")
            assert any("B4" in n_ for n_ in NOTES)
            del NOTES[:]
            # ---- ninth review round ----
            # 1: timed_out and startup_failure are failures, in A3, B4, C1 and C2 and in the detail fetch.
            eq(FAILED, ("failure", "timed_out", "startup_failure"), "FAILED set")
            rt = [run(70, "t1", "bq", "timed_out", 1, "2026-12-06T00:00:00Z", "2026-12-06T01:00:00Z"),
                  run(71, "t2", "bq", "success", 1, "2026-12-06T01:10:00Z", "2026-12-06T01:30:00Z")]
            att_t = {70: {1: {"conclusion": "timed_out", "updated_at": "2026-12-06T01:00:00Z",
                              "jobs": [{"id": 701, "name": "T", "conclusion": "timed_out", "completed_at": "2026-12-06T01:00:00Z"}]}}}
            prt = dict(prq, createdAt="2026-12-05T23:00:00Z", mergedAt="2026-12-06T02:00:00Z")
            rawt = dict(slice_raw(raw, since, until), prs=[prt], runs=rt, attempts=att_t, annotations={701: []})
            mt = {x["id"]: x["value"] for x in compute(rawt, [], [], since, until, "native-ui")["metrics"]}
            eq((mt["A3"]["failure"], mt["A3"]["success"]), (1, 0), "A3 counts timed_out")
            eq(mt["B4"]["pr_level_n"], 1, "B4 sees timed_out then success")
            eq(mt["C2"]["failed_or_cancelled_jobs_inspected"], 1, "C2 inspects timed_out")

            def with_timeout(args):
                if args[0] == "run":
                    return json.dumps(json.loads(fake_gh(args)) + [run(72, "t3", "b9", "timed_out", 1, "2026-12-06T00:00:00Z", "2026-12-06T01:00:00Z")])
                if args[0] == "api" and "runs/72/attempts/1/jobs" in args[1]:
                    return json.dumps({"jobs": [{"id": 721, "name": "T", "conclusion": "timed_out", "completed_at": "2026-12-06T01:00:00Z"}]})
                if args[0] == "api" and "check-runs/721" in args[1]:
                    return "[]"
                return fake_gh(args)
            run_gh = with_timeout
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-9"
            assert 72 in collect(REPO, "native-ui", since, until)["attempts"], "a timed_out run gets its job detail"
            run_gh, CACHE_DIR = fake_gh, old_cache
            # 2: B4 on pushes to the base counts each attempt: red first attempt, green re-run.
            pushr = run(80, "p9", "native-ui", "success", 2, "2026-12-07T00:00:00Z", "2026-12-07T02:00:00Z", ev="push")
            att_p = {80: {1: {"conclusion": "failure", "updated_at": "2026-12-07T01:00:00Z", "jobs": []},
                          2: {"conclusion": "success", "updated_at": "2026-12-07T02:00:00Z", "jobs": []}}}
            rawp = dict(slice_raw(raw, since, until), runs=runs + [pushr], attempts={**raw["attempts"], **att_p})
            b4p = next(x for x in compute(rawp, [], [], since, until, "native-ui")["metrics"] if x["id"] == "B4")["value"]
            eq((b4p["basis"], b4p["push_n"], b4p["median_min"]), ("push to native-ui", 1, 60.0), "B4 push per attempt")
            # 3: a key-review record's sha does not block a marker for a code review.
            ub = Path(d) / "ub"
            ub.mkdir()
            (ub / "ledger.jsonl").write_text(json.dumps({"pr": 205, "sha": "9" * 40, "at": "2026-01-01T00:00:00Z", "kind": "key-review", "level": "", "verdict": "APPROVE"}) + "\n")
            mk9 = ub / ("205-" + "9" * 40)
            mk9.write_text("")
            os.utime(mk9, (ts("2026-12-05T11:00:00Z").timestamp(),) * 2)
            with contextlib.redirect_stdout(io.StringIO()):
                back.main(["--ledger", str(ub / "ledger.jsonl"), "--markers", str(ub), str(tr_path)])
            eq([x["sha"] for x in app.read_ledger(ub / "ledger.jsonl") if x["kind"] == "code-review" and x["pr"] == 205], ["9" * 40], "marker free for code review")
            # 4: a standalone [] line or fence anywhere counts; [] in a sentence does not.
            eq(app.parse_findings_array("No findings.\n\n```json\n[]\n```"), [], "prose then fenced empty")
            eq(app.parse_findings_array("Clean.\n[]\nDone."), [], "bare [] line")
            eq(app.parse_findings_array("It returns [] here."), None, "[] in a sentence")
            # 5: "fixes #N" finds a PR merged outside this window.
            pro = dict(prq, number=95, title="Fix regression from #500", body="")
            rawo = dict(slice_raw(raw, since, until), prs=[pro], all_pr_numbers={95, 500})
            a8o = next(x for x in compute(rawo, [], [], since, until, "native-ui")["metrics"] if x["id"] == "A8")["value"]
            eq(a8o["escaped_prs"], [95], "escape of a PR outside the window")
            # ---- tenth review round ----
            # A failed listing is unknown, never an empty one.
            def lists_down(args):
                if args[0] in ("pr", "run") and args[1] == "list":
                    raise RuntimeError("listing down")
                return fake_gh(args)
            run_gh = lists_down
            old_delay, RETRY_DELAY = RETRY_DELAY, 0
            old_cache, CACHE_DIR = CACHE_DIR, Path(d) / "api-cache-10"
            del NOTES[:]
            rawd = collect(REPO, "native-ui", since, until)
            eq((rawd["failed"]["prs"], rawd["failed"]["main_prs"], bool(rawd["failed"]["runs"])), (True, True, True), "failed listings recorded")
            md = {x["id"]: x for x in compute(slice_raw(rawd, since, until), [], [], since, until, "native-ui")["metrics"]}
            for mid in ("A1", "A3", "A4", "B1", "B3", "B4", "C1", "C2"):
                eq(md[mid]["value"].get("status"), "unknown", mid + " unknown when the PR list failed")
            assert any("PR list could not be read" in n_ for n_ in NOTES), NOTES
            # Only the CI run list failed: the PR metrics stand, the CI ones are unknown, A1 keeps its measured part.
            def runs_down(args):
                if args[0] == "run":
                    raise RuntimeError("runs down")
                return fake_gh(args)
            run_gh = runs_down
            del NOTES[:]
            rawr = collect(REPO, "native-ui", since, until)
            mr = {x["id"]: x for x in compute(slice_raw(rawr, since, until), load_ledger(led), [], since, until, "native-ui")["metrics"]}
            eq([mr[k]["value"].get("status") for k in ("A3", "B4", "C1", "C2")], ["unknown"] * 4, "CI metrics unknown")
            eq(mr["A4"]["value"]["n"], 3, "PR metrics stand")
            eq(mr["A1"]["value"]["proxy"]["status"], "unknown", "A1 proxy unknown")
            assert mr["A1"]["value"]["measured"]["of"] >= 1, mr["A1"]["value"]  # the measured part needs no CI runs
            run_gh, RETRY_DELAY, CACHE_DIR = fake_gh, old_delay, old_cache
            del NOTES[:]
            # ---- eleventh review round ----
            # --sha must be a full lowercase 40-hex commit id.
            for bad in ("abc", "A" * 40, "g" * 40, "a" * 39, "a" * 41, "HEAD", ""):
                if not bad:
                    continue
                try:
                    with contextlib.redirect_stderr(io.StringIO()):
                        app.main(["--pr", "3", "--sha", bad, "--ledger", str(Path(d) / "sha.jsonl")])
                    raise AssertionError("accepted --sha %r" % bad)
                except SystemExit as e:
                    assert e.code == 2, bad
            assert not (Path(d) / "sha.jsonl").exists()
            with contextlib.redirect_stdout(io.StringIO()):
                app.main(["--pr", "3", "--sha", "0123456789abcdef" * 2 + "01234567", "--ledger", str(Path(d) / "sha.jsonl")])
            eq(len(app.read_ledger(Path(d) / "sha.jsonl")[0]["sha"]), 40, "a full sha is stored")
            app.head_sha = lambda pr, repo: "not-a-sha"
            with contextlib.redirect_stdout(io.StringIO()):
                app.main(["--pr", "6", "--at", "2026-12-05T10:00:00Z", "--ledger", str(Path(d) / "sha2.jsonl")])
            eq(app.read_ledger(Path(d) / "sha2.jsonl")[0]["sha"], None, "no sha stored")
            # 12: a record with no time is skipped.
            lt = Path(d) / "lt"
            lt.mkdir()
            (lt / "ledger.jsonl").write_text(json.dumps({"pr": 1, "kind": "code-review"}) + "\n" + json.dumps({"pr": 2, "at": "2026-12-05T10:00:00Z"}) + "\n")
            eq([x["pr"] for x in load_ledger(lt / "ledger.jsonl")], [2], "record without at")
    finally:
        run_gh, run_git, CACHE_DIR = saved
    print("self-test ok")
    return 0


def build_report(raw, led, ci, cur, prev, base):
    """Current and previous window from one collection, with the change per metric."""
    c = compute(slice_raw(raw, *cur), led, ci, cur[0], cur[1], base)
    p = compute(slice_raw(raw, *prev), led, ci, prev[0], prev[1], base)
    return with_trend(c, p)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--period", choices=sorted(PERIOD_DAYS), default=PERIOD_DEFAULT,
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
    if a.period not in PERIOD_DAYS:  # the default came from SDLC_METRICS_PERIOD, which argparse does not check
        ap.error("period %r is not one of %s (set by --period or SDLC_METRICS_PERIOD)" % (a.period, ", ".join(sorted(PERIOD_DAYS))))
    now = dt.datetime.now(dt.timezone.utc)
    if a.mark_reviewed:
        print("recorded in", mark_reviewed(a.ledger, a.period, now))
        return 0
    if a.until:
        now = parse_when(a.until)
    cur, prev = windows(a.period, a.calendar, now, parse_when(a.since) if a.since else None)
    line = banner(a.ledger, a.period, dt.datetime.now(dt.timezone.utc))
    print(line, file=sys.stderr if a.json else sys.stdout)
    if a.fetch:
        run_git(["fetch", "-q", "origin", a.base, "main"])
    raw = collect(a.repo, a.base, prev[0], cur[1], bounds=[cur[0], prev[0], prev[1], cur[1]])
    rep = build_report(raw, load_ledger(a.ledger), load_ci_watch(a.ledger), cur, prev, a.base)
    rep["meta"]["repo"] = a.repo
    rep["meta"]["period"] = "since" if a.since else a.period
    rep["meta"]["calendar"] = a.calendar
    rep["meta"]["collection_notes"] = sorted(set(NOTES))
    rep["meta"]["last_review"] = line
    print(json.dumps(rep, indent=2) if a.json else render_table(rep))
    return 0


if __name__ == "__main__":
    sys.exit(main())

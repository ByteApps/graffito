#!/usr/bin/env python3
"""Fail a PR into native-ui or main that changes key or encryption code without a recorded review.

The review itself (the key-crypto-reviewer agent, docs/REVIEW.md section 4)
happens outside CI. When the reviewer approves a commit, the author adds a
trailer line to a commit made after the review (an empty commit is fine):

    Key-Review: <full 40-hex sha of the reviewed commit>

The rule has no order and no "newest": there must be ONE reviewed commit at
which every key-path file the PR changed matches the PR head (same blob, or
absent for a deletion). Files that each match a different reviewed commit are
not a state anyone reviewed together. The files
come from `git diff --no-renames <merge-base> <head>` filtered by
scripts/key-paths.txt. A reviewed commit is a trailer sha that is a commit of
`<base>..<head>` (reachable from head, not from base): a trailer naming an
older commit cannot approve a deletion or a rollback, and another PR's trailer
that arrived through a merge of the base does not count. A rebase changes
every sha, so after a rebase the old trailers name commits that are no longer
in the range: add a new trailer naming the rebased commit.

GitHub merges the head into the CURRENT base. A key file that changed on the
base side too since the merge base would merge into content nobody reviewed,
(and the base's version is not the PR's) so the check fails it: merge the base into the branch, get the merged content
reviewed, and the merge base moves and the case clears.

The cutover PR itself (head ref native-ui, from this repository, into main) is exempt: docs/REVIEW.md
section 7's security review covers that range.

This cannot prove a review happened. It catches a forgotten one and a stale
one: an edit after the review.

Usage:
  scripts/check-key-review.py [--base origin/native-ui] [--head HEAD] [--repo DIR]
                              [--base-ref main --head-ref native-ui --head-repo O/R --this-repo O/R]
  scripts/check-key-review.py --queue --base <queue base_sha> --head <queue head_sha>
  scripts/check-key-review.py --lint        # key-paths.txt vs docs/REVIEW.md
  scripts/check-key-review.py --self-test   # the checker's own logic
Exit 0 = pass, 1 = fail, 2 = could not run (bad ref, no history).
"""
import argparse
import contextlib
import io
import fnmatch
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
KEY_PATHS_FILE = os.path.join(HERE, "key-paths.txt")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")


class Fatal(Exception):
    pass


# A git hook (pre-push runs host-check) exports GIT_DIR, GIT_INDEX_FILE and
# friends; left in place they point `git -C <scratch repo>` at the real
# repository. Every call names its repository explicitly, so drop them.
_GIT_ENV = {k: v for k, v in os.environ.items()
            if not (k.startswith("GIT_") and k not in ("GIT_SSH", "GIT_SSH_COMMAND", "GIT_ASKPASS"))}
# The PR's objects are untrusted: a refs/replace ref must not rewrite the history the check reads.
_GIT_ENV["GIT_NO_REPLACE_OBJECTS"] = "1"


# The self-test's scratch repositories must not read the developer's git
# config (signing, hooks, templates, aliases): while it runs, every git call
# gets an empty global and system config and no hooks.
_SCRATCH = [False]


def git(repo, *args, check=True):
    env, pre = _GIT_ENV, []
    if _SCRATCH[0]:
        env = dict(_GIT_ENV, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        pre = ["-c", "core.hooksPath="]
    p = subprocess.run(["git", "-C", repo, *pre, *args], capture_output=True, env=env)
    # Paths in a PR can be any bytes: decode losslessly (a bad name then fails closed, never crashes).
    p.stdout = p.stdout.decode("utf-8", errors="surrogateescape")
    p.stderr = p.stderr.decode("utf-8", errors="surrogateescape")
    if check and p.returncode != 0:
        raise Fatal("git %s failed: %s" % (" ".join(args), p.stderr.strip()))
    return p


def load_patterns(path=KEY_PATHS_FILE):
    pats = []
    with open(path) as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#"):
                pats.append(line)
    if not pats:
        raise Fatal("%s lists no paths" % path)
    return pats


def is_key_path(path, patterns):
    """Case-insensitive (macOS and Windows checkouts are), and a `dir/` pattern also matches the bare
    path `dir`, which is what a directory replaced by a symlink or a submodule looks like."""
    path = path.casefold()
    for pat in patterns:
        pat = pat.casefold()
        if pat.endswith("/"):
            if path.startswith(pat) or path == pat[:-1]:
                return True
        elif path == pat or fnmatch.fnmatchcase(path, pat):
            return True
    return False


def blob(repo, ref, path):
    """`<mode> <object id>` of `path` at `ref`, or None when it is absent. The mode is part of the answer:
    a file that becomes a symlink or gains the executable bit keeps its blob id."""
    # Any git error (a corrupt or missing object, a bad ref) is fatal: None is only for "ls-tree worked
    # and the path is not there", never for "git could not tell".
    p = git(repo, "ls-tree", "-z", ref, "--", path)
    for ent in p.stdout.split("\0"):
        meta, _, name = ent.partition("\t")
        if name == path:
            mode, _typ, oid = meta.split()
            return "%s %s" % (mode, oid)
    return None


def reviewed_commits(repo, base, head):
    """(shas of base..head that a Key-Review trailer names, ignored trailer values)."""
    in_range = set(git(repo, "rev-list", "%s..%s" % (base, head)).stdout.split())
    out = git(repo, "log", "--format=%x01%(trailers:key=Key-Review,valueonly)", "%s..%s" % (base, head)).stdout
    good, ignored = [], []
    for rec in out.split("\x01"):
        for v in (x.strip() for x in rec.splitlines()):
            if not v:
                continue
            if SHA_RE.match(v.lower()):
                p = git(repo, "rev-parse", "--verify", "-q", v.lower() + "^{commit}", check=False)
                if p.returncode == 0 and p.stdout.strip() in in_range:
                    good.append(p.stdout.strip())
                    continue
            ignored.append(v)
    return good, ignored


def is_cutover(base_ref, head_ref, head_repo="", this_repo=""):
    """The one PR the gate does not apply to: native-ui into main (REVIEW.md section 7).
    A fork can have a branch called native-ui, so the head must live in this repository."""
    return base_ref == "main" and head_ref == "native-ui" and bool(this_repo) and head_repo == this_repo


def doc_paths(review_text):
    """The paths section 4 of REVIEW.md lists: backticked tokens holding a `/` (or ending in .entitlements)."""
    a = review_text.index("## 4. Key and encryption code")
    a = review_text.index("The paths:", a)
    z = review_text.index("\n\n`scripts/key-paths.txt` is the machine-readable form", a)
    return set(t for t in re.findall(r"`([^`\s]+)`", review_text[a:z]) if "/" in t or t.endswith(".entitlements"))


def docs_agree(review_text, patterns):
    """(in the list but not the doc, in the doc but not the list)."""
    d = doc_paths(review_text)
    return sorted(set(patterns) - d), sorted(d - set(patterns))


def check(repo, base, head, patterns, say=print, base_name=None):
    """Returns True when the change passes."""
    for ref in (base, head):
        if git(repo, "rev-parse", "--verify", "-q", ref + "^{commit}", check=False).returncode != 0:
            raise Fatal("cannot resolve %r (is history fetched? try fetch-depth: 0)" % ref)
    mb_p = git(repo, "merge-base", base, head, check=False)
    if mb_p.returncode != 0:
        raise Fatal("no merge base between %s and %s (shallow checkout?)" % (base, head))
    mb = mb_p.stdout.strip()
    changed = [f for f in git(repo, "diff", "--name-only", "--no-renames", "-z", mb, head).stdout.split("\0") if f]
    key_changed = sorted(f for f in changed if is_key_path(f, patterns))
    if not key_changed:
        say("no key or encryption path changed")
        return True
    say("key or encryption paths changed (%d):" % len(key_changed))
    for f in key_changed:
        say("  " + f)

    # Both sides changed the file (and the base's version is not the PR's): GitHub's merge result is unreviewed.
    both = [f for f in key_changed
            if blob(repo, base, f) != blob(repo, mb, f) and blob(repo, base, f) != blob(repo, head, f)]
    if both:
        name = base_name or base.split("/", 1)[-1]
        for f in both:
            say("FAIL: %s changed %s too; merge %s into the branch and get a review of the result." % (name, f, name))
        return False

    reviewed, ignored = reviewed_commits(repo, base, head)
    for v in ignored:
        say("ignored Key-Review trailer %r: not the full 40-hex sha of a commit of this change (%s..%s)" % (v, base, head))
    if not reviewed:
        say("FAIL: no usable 'Key-Review: <sha>' trailer in the commits of this change.")
        say("Run the key-crypto-reviewer on the change, then add that trailer in a later commit, naming the reviewed commit.")
        return False
    say("reviewed commits: " + ", ".join(sorted(set(r[:12] for r in reviewed))))

    # ONE reviewed commit must match the head for every changed key file (same blob, or absent for a
    # deletion): files that each match some other reviewed commit are not a state anyone reviewed together.
    def misses(r):
        # The files the head changed AND the files the reviewed commit changed: a file that r changed and
        # that was later reverted to the base's content is no longer what was reviewed.
        r_mb = git(repo, "merge-base", base, r).stdout.strip()  # a git error is fatal (exit 2)
        r_changed = [f for f in git(repo, "diff", "--name-only", "--no-renames", "-z", r_mb, r).stdout.split("\0")
                     if f and is_key_path(f, patterns)]
        return sorted(f for f in set(key_changed) | set(r_changed) if blob(repo, head, f) != blob(repo, r, f))
    best = min(sorted(set(reviewed)), key=lambda r: len(misses(r)))
    stale = misses(best)
    if stale:
        say("FAIL: a review of the current content is needed: no single reviewed commit matches every changed key file.")
        say("Closest is %s; these files differ from it:" % best[:12])
        for f in stale:
            say("  " + f)
        return False
    say("key review recorded: every changed key path matches the reviewed commit %s" % best[:12])
    return True


def check_queue(repo, base, head, patterns, say=print, base_name=None):
    """The merge queue's view: `base`..`head` is a chain of merge commits, one per queued PR, each
    merging the PR's tip into the state before it. The full check runs per PR, with that state as the
    base and the PR's tip as the head, so a key file the base changed since the PR's own check fails
    here, where the PR check could not see it. Needs the MERGE method: anything else raises Fatal."""
    for ref in (base, head):
        if git(repo, "rev-parse", "--verify", "-q", ref + "^{commit}", check=False).returncode != 0:
            raise Fatal("cannot resolve %r (is history fetched? try fetch-depth: 0)" % ref)
    chain = git(repo, "rev-list", "--first-parent", "--reverse", "%s..%s" % (base, head)).stdout.split()
    if not chain:
        raise Fatal("%s..%s is empty: nothing is queued" % (base, head))
    base_sha = git(repo, "rev-parse", base + "^{commit}").stdout.strip()
    first = git(repo, "rev-list", "--parents", "-n", "1", chain[0]).stdout.split()[1:2]
    if first != [base_sha]:
        say("FAIL: the first queued commit %s does not have --base %s as its first parent: the queue branch does not start at the base." % (chain[0][:12], base_sha[:12]))
        return False
    ok = True
    for c in chain:
        parents = git(repo, "rev-list", "--parents", "-n", "1", c).stdout.split()[1:]
        if len(parents) != 2:
            say("FAIL: queue commit %s has %d parent(s), not a merge of one PR into the base: the key-review gate needs the MERGE method." % (c[:12], len(parents)))
            ok = False
            continue
        p0, p1 = parents
        say("queued PR tip %s into %s:" % (p1[:12], p0[:12]))
        if not check_merge_result(repo, c, p0, p1, patterns, say):
            ok = False
        if not check(repo, p0, p1, patterns, say=say, base_name=base_name):
            ok = False
    return ok


def check_merge_result(repo, c, p0, p1, patterns, say):
    """The merge commit c of PR tip p1 into p0 must not carry a key-path change the PR did not make and
    the PR check did not see: a rename on the base that moved the PR's edit into a key path, or an
    edit made inside the merge commit itself. Every key path c changes against p0 must be one the PR
    changed, with exactly the PR's content."""
    mb = git(repo, "merge-base", p0, p1, check=False).stdout.strip()
    if not mb:
        say("FAIL: no merge base between %s and %s" % (p0[:12], p1[:12]))
        return False
    def keyset(a, b):
        out = git(repo, "diff", "--name-only", "--no-renames", "-z", a, b).stdout.split("\0")
        return set(f for f in out if f and is_key_path(f, patterns))
    pr_changed = keyset(mb, p1)
    bad = sorted(f for f in keyset(p0, c) if f not in pr_changed or blob(repo, c, f) != blob(repo, p1, f))
    if bad:
        say("FAIL: the merge changes key paths the PR itself did not (a rename or an edit in the merge commit):")
        for f in bad:
            say("  " + f)
        return False
    return True


_EVENT_IF = re.compile(r"^\s*(?:-\s+)?if:\s*\$\{\{\s*github\.event_name\s*==\s*'(?:pull_request_target|merge_group)'\s*\}\}\s*$")
_ANY_IF = re.compile(r"^\s*(?:-\s+)?if:")


def lint_workflow(text):
    """Problems in .github/workflows/key-review.yml: a way for the job to go green without the checker.
    Rules: the only `if:` is an event test (pull_request_target or merge_group); no continue-on-error;
    every `exit 0` carries `# no-checker` (the base has no checker); the checker is invoked for both
    events; checkout is pinned by a full sha and does not persist credentials; the token is read-only."""
    problems = []
    for n, line in enumerate(text.splitlines(), 1):
        if _ANY_IF.match(line) and not _EVENT_IF.match(line):
            problems.append("line %d: an `if:` other than an event test can skip the checker: %s" % (n, line.strip()))
        if "continue-on-error" in line:
            problems.append("line %d: continue-on-error" % n)
        if re.search(r"\bexit\s+0\b", line.split("#", 1)[0]) and "# no-checker" not in line:
            problems.append("line %d: `exit 0` without the `# no-checker` marker: %s" % (n, line.strip()))
    if len(re.findall(r"python3 -I \"\$tmp/check-key-review\.py\"", text)) < 2:
        problems.append("the checker is not run by both the pull request and the merge queue steps")
    if "--queue" not in text:
        problems.append("the merge queue step does not use --queue")
    for m in re.finditer(r"uses:\s*(\S+)", text):
        if not re.fullmatch(r"[\w./-]+@[0-9a-f]{40}", m.group(1)):
            problems.append("action %s is not pinned by a full sha" % m.group(1))
    if "persist-credentials: false" not in text:
        problems.append("checkout must set persist-credentials: false")
    if not re.search(r"^permissions:\s*\n\s+contents:\s*read\s*$", text, re.M):
        problems.append("permissions must be exactly contents: read")
    if "pull_request_target" not in text or "merge_group" not in text:
        problems.append("the workflow must run on pull_request_target and merge_group")
    for ev in ("pull_request_target", "merge_group"):
        n = len(re.findall(r"^\s*(?:-\s+)?if:\s*\$\{\{\s*github\.event_name\s*==\s*'%s'\s*\}\}\s*$" % ev, text, re.M))
        if n != 1:
            problems.append("exactly one `if:` for %s is required, found %d" % (ev, n))
    lines = text.splitlines()
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)(?:-\s+)?run:\s*\|\s*$", line)
        if not m:
            continue
        ind = len(m.group(1))
        body = []
        for nxt in lines[i + 1:]:
            if nxt.strip() and len(nxt) - len(nxt.lstrip()) <= ind:
                break
            body.append(nxt)
        if "GH_TOKEN" in "\n".join(body) and "unset GH_TOKEN" not in "\n".join(body):
            problems.append("line %d: a run block uses GH_TOKEN without `unset GH_TOKEN` before it ends" % (i + 1))
        if "set -euo pipefail" not in "\n".join(body):
            problems.append("line %d: a run block without `set -euo pipefail`" % (i + 1))
        for k, bl in enumerate(body, i + 2):
            for m2 in re.finditer(r"\b(exit|return)\b(?:\s+([^\s;&|)}]+))?", bl.split("#", 1)[0]):
                arg = m2.group(2)
                if arg in ("1", "2") or "# no-checker" in bl:
                    continue
                problems.append("line %d: `%s` in a run block must be `exit 1`, `exit 2` or carry `# no-checker`: %s"
                                % (k, m2.group(0).strip(), bl.strip()))
    for i, line in enumerate(lines):
        if "check-key-review.py\"" in line and "python3" in line:
            j = i
            joined = line
            while lines[j].rstrip().endswith("\\") and j + 1 < len(lines):
                j += 1
                joined += " " + lines[j]
            if "||" in joined:
                problems.append("line %d: `||` on the checker invocation could swallow its failure" % (i + 1))
    if len(re.findall(r"^\s*permissions:", text, re.M)) != 1:
        problems.append("exactly one `permissions:` key is required")
    if "GH_TOKEN" in text and "unset GH_TOKEN" not in text:
        problems.append("GH_TOKEN is set but never unset before the checker runs")
    if "--no-recurse-submodules" not in text:
        problems.append("fetches must pass --no-recurse-submodules")
    return problems


# ---------------------------------------------------------------- sweep

NOT_LISTED_FILE = os.path.join("scripts", "key-paths-not-listed.txt")
SWEEP_EXTS = (".rs", ".kt", ".java", ".swift", ".slint", ".entitlements")
SWEEP_NAMES = ("AndroidManifest.xml",)
# Generated binding code, named exactly so a new generated file shows up instead of hiding in a directory.
GENERATED = (
    "android/native/app/src/main/java/uniffi/graffito_ffi/graffito_ffi.kt",
    "android/native/app/src/main/java/uniffi/graffito_shell/graffito_shell.kt",
    "apple/GraffitoKit/Sources/graffito_ffi.swift",
    "apple/GraffitoKit/Sources/graffito_shell.swift",
)
SWEEP_TERMS = re.compile("|".join([
    # capture protection and field hygiene
    r"secureWindow|securePolicy|FLAG_SECURE|privacySensitive|set_window_secure|set_secure_screen|excludeFromAutofill",
    r"NSWindowSharingNone|isSecureTextEntry|SecureField",
    # keychain and Keystore APIs
    r"SecItem|KeyStore|Cipher|kSecAttr|setUserAuthenticationRequired|keychain::|store_secret|load_secret|delete_secret",
    # key and seed vocabulary
    r"derive_spending_key|tweaked_seckey|secret_key|SecretKey|seckey|[Mm]nemonic|[Ss]eed|xprv|Xpriv|\b[Ww]if\b|_[Ww]if\b",
    r"[a-z][Ww]if[A-Z_]|[Pp]assphrase|[Pp]assword|[Mm]l_?[Kk]em|MLKEM|ML-KEM|[Pp]rivate.?[Kk]ey",
    # encryption
    r"[Ee]ncrypt|[Dd]ecrypt|(?<![A-Za-z-])[Nn]once|HKDF|Argon|ChaCha|\bAES",
    # randomness
    r"[Ee]ntropy|[Dd]ice|getrandom|OsRng|thread_rng|SecureRandom|SecRandom",
    # secret handling
    r"\bSecret\b|zeroize|Zeroiz|[Cc]lipboard",
    # access and storage
    r"[Bb]iometric|LAContext|[Pp]resence|NSFileProtection|[Dd]ata.?[Pp]rotection",
    r"allowBackup|dataExtractionRules|fullBackupContent|keychain-access-groups|isExcludedFromBackup",
    # screenshots and QR scanning (a private key QR goes through the camera)
    r"[Bb]lock.?[Ss]creenshots|AVCaptureSession|AVCaptureMetadataOutput|ProcessCameraProvider|ImageAnalysis|BarcodeScanner",
    # manifests and entitlements
    r"uses-permission|ubiquity-kvstore|com\.apple\.developer|com\.apple\.security",
    # signing
    r"sighash|PSBT|[Pp]sbt|(?<![A-Za-z])sign_",
]))


def load_not_listed(path):
    """[(pattern, reason)]: one `path reason` per line; a missing reason is an error."""
    out = []
    with open(path) as f:
        for n, line in enumerate(f, 1):
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(None, 1)
            if len(parts) < 2:
                raise Fatal("%s line %d: %s has no reason" % (path, n, parts[0]))
            out.append((parts[0], parts[1]))
    return out


def _pat_match(path, pat):
    return path == pat or (pat.endswith("/") and path.startswith(pat)) or fnmatch.fnmatchcase(path, pat)


def sweep(root, say=print, generated=GENERATED):
    """Every tracked source file that uses a key, encryption, randomness, secret-handling, storage or
    signing term must be listed in key-paths.txt or exempted, with a reason, in key-paths-not-listed.txt.
    0 clean, 1 problems, 2 nothing to sweep."""
    pats = load_patterns(os.path.join(root, "scripts", "key-paths.txt"))
    exempt = load_not_listed(os.path.join(root, NOT_LISTED_FILE))
    out = git(root, "ls-files", "-z", check=False)
    if out.returncode != 0:
        raise Fatal("git ls-files failed: %s" % out.stderr.strip())
    files = [f for f in out.stdout.split("\0") if f and f not in generated
             and (f.endswith(SWEEP_EXTS) or os.path.basename(f) in SWEEP_NAMES)]
    if not files:
        say("key-path-sweep: no source files to sweep")
        return 2
    hits = []
    for f in files:
        try:
            with open(os.path.join(root, f), encoding="utf-8", errors="replace") as fh:
                if SWEEP_TERMS.search(fh.read()):
                    hits.append(f)
        except OSError:
            continue
    hitset = set(hits)
    bad = 0
    for h in hits:
        if not is_key_path(h, pats) and not any(_pat_match(h, e[0]) for e in exempt):
            say("unlisted key-term hit: " + h)
            bad += 1
    for e, _ in exempt:
        if not any(_pat_match(h, e) for h in hits):
            say("not-listed entry matches no hit (stale): " + e)
            bad += 1
        elif "*" not in e and not e.endswith("/") and is_key_path(e, pats):
            say("not-listed entry also matches a listed file: " + e)
            bad += 1
    for p in pats:
        covered = [f for f in files if is_key_path(f, [p])]
        if covered and not any(f in hitset for f in covered):
            say("listed but uses no key term (list it only if it matters, or extend the terms): " + p)
            bad += 1
    n_listed = sum(1 for h in hits if is_key_path(h, pats))
    n_exempt = sum(1 for h in hits if not is_key_path(h, pats) and any(_pat_match(h, e[0]) for e in exempt))
    say("key-path-sweep: %d hit files, %d listed, %d exempted with a reason, %d problems"
        % (len(hits), n_listed, n_exempt, bad))
    return 1 if bad else 0



def lint(root, say=print):
    """key-paths.txt against docs/REVIEW.md section 4, and every listed path exists. Returns True when clean."""
    pats = load_patterns(os.path.join(root, "scripts", "key-paths.txt"))
    ok = True
    for p in pats:
        if "*" not in p and not os.path.exists(os.path.join(root, p)):
            say("lint: key-paths.txt lists %s, which does not exist" % p)
            ok = False
    with open(os.path.join(root, "docs", "REVIEW.md")) as f:
        missing, extra = docs_agree(f.read(), pats)
    for p in missing:
        say("lint: %s is in key-paths.txt but not in docs/REVIEW.md section 4" % p)
    for p in extra:
        say("lint: %s is in docs/REVIEW.md section 4 but not in key-paths.txt" % p)
    if missing or extra:
        ok = False
    wf = os.path.join(root, ".github", "workflows", "key-review.yml")
    if os.path.exists(wf):
        with open(wf) as f:
            for prob in lint_workflow(f.read()):
                say("lint: key-review.yml: " + prob)
                ok = False
    else:
        say("lint: .github/workflows/key-review.yml does not exist")
        ok = False
    if not os.path.exists(os.path.join(root, "scripts", "key-path-sweep.sh")):
        say("lint: scripts/key-path-sweep.sh does not exist")
        ok = False
    elif sweep(root, say=lambda m: say("lint: " + m)) != 0:
        say("lint: list each file above in key-paths.txt and docs/REVIEW.md section 4, or give it a reasoned line in scripts/key-paths-not-listed.txt")
        ok = False
    if ok:
        say("lint ok: %d key paths, listed alike in key-paths.txt and docs/REVIEW.md" % len(pats))
    return ok


# ---------------------------------------------------------------- self-test

def run_cases(cases, say=print):
    """Run each case; a git failure inside one is a reported failure, not a traceback."""
    failed = []
    for fn in cases:
        try:
            fn()
        except Fatal as e:
            say("FAIL %s (git failed: %s)" % (fn.__name__, e))
            failed.append(fn.__name__)
    return failed


def self_test():
    pats = ["notes-core/", "app-core/src/seedqr.rs", "*.secret"]
    fails = []

    def expect(name, got, want):
        ok = got == want
        print("%-4s %s" % ("ok" if ok else "FAIL", name))
        if not ok:
            fails.append(name)

    expect("pattern: dir prefix", is_key_path("notes-core/src/a.rs", pats), True)
    expect("pattern: exact file", is_key_path("app-core/src/seedqr.rs", pats), True)
    expect("pattern: glob", is_key_path("x/y/a.secret", pats), True)
    expect("pattern: neighbour not matched", is_key_path("notes-core-extra/a.rs", pats), False)
    expect("pattern: other file not matched", is_key_path("app-core/src/store.rs", pats), False)
    shipped = load_patterns()
    expect("key-paths.txt: loads and covers notes-core", is_key_path("notes-core/src/lib.rs", shipped), True)
    fake = "## 4. Key and encryption code\n\nThe paths:\n\n- `a/b.rs`, `c/`\n\n`scripts/key-paths.txt` is the machine-readable form x\n"
    expect("docs_agree: sees a path missing from the doc", docs_agree(fake, ["a/b.rs", "c/", "d/e.rs"]), (["d/e.rs"], []))
    expect("docs_agree: sees a path missing from the list", docs_agree(fake, ["a/b.rs"]), ([], ["c/"]))

    with tempfile.TemporaryDirectory() as tmp:
        counter = [0]

        def new_repo():
            counter[0] += 1
            r = os.path.join(tmp, "r%d" % counter[0])
            os.mkdir(r)
            git(r, "init", "-q", "-b", "main")
            git(r, "config", "user.email", "t@example.com")
            git(r, "config", "user.name", "t")
            git(r, "config", "commit.gpgsign", "false")
            return r

        def commit(r, files, msg="c", trailer=None):
            for p, text in files.items():
                full = os.path.join(r, p)
                os.makedirs(os.path.dirname(full), exist_ok=True)
                with open(full, "w") as f:
                    f.write(text)
            git(r, "add", "-A")
            if trailer:
                msg += "\n\nKey-Review: " + trailer
            git(r, "commit", "-q", "-m", msg)
            return git(r, "rev-parse", "HEAD").stdout.strip()

        def run(r, base="main", head="HEAD"):
            lines = []
            try:
                return check(r, base, head, pats, say=lines.append), "\n".join(lines)
            except Fatal as e:
                return None, str(e)

        def start(extra=None):
            r = new_repo()
            files = {"README": "x", "notes-core/a.rs": "1", "app/b.rs": "1"}
            files.update(extra or {})
            commit(r, files)
            git(r, "checkout", "-q", "-b", "feat")
            return r

        def mv(r, src, dst, text=None):
            os.makedirs(os.path.dirname(os.path.join(r, dst)), exist_ok=True)
            git(r, "mv", src, dst)
            if text is not None:
                with open(os.path.join(r, dst), "w") as f:
                    f.write(text)
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "move " + src)

        BODY = "".join("line %d of a longer file\n" % i for i in range(40))

        # Each case is a function; a git failure inside one is a reported failure, not a traceback.
        cases = []

        def case(fn):
            cases.append(fn)
            return fn

        @case
        def scratch_ignores_developer_config():
            # A hostile global config (a failing hooks path) and a failing hook in the
            # scratch repository itself must not reach the scratch commits.
            home = os.path.join(tmp, "home")
            hooks = os.path.join(home, "hooks")
            os.makedirs(hooks)
            with open(os.path.join(hooks, "pre-commit"), "w") as f:
                f.write("#!/bin/sh\nexit 1\n")
            os.chmod(os.path.join(hooks, "pre-commit"), 0o755)
            with open(os.path.join(home, ".gitconfig"), "w") as f:
                f.write("[core]\n\thooksPath = %s\n[commit]\n\tgpgsign = true\n[gpg]\n\tprogram = false\n[core]\n\texcludesFile = %s\n" % (hooks, os.path.join(home, "ignore")))
            with open(os.path.join(home, "ignore"), "w") as f:
                f.write("*\n")
            saved = _GIT_ENV.get("HOME")
            _GIT_ENV["HOME"] = home
            try:
                r = start()
                local = os.path.join(r, ".git", "hooks", "pre-commit")
                with open(local, "w") as f:
                    f.write("#!/bin/sh\nexit 1\n")
                os.chmod(local, 0o755)
                commit(r, {"app/b.rs": "2"})
                tracked = git(r, "ls-files").stdout.split()
            finally:
                if saved is None:
                    _GIT_ENV.pop("HOME", None)
                else:
                    _GIT_ENV["HOME"] = saved
            expect("scratch repos ignore the developer's git config and hooks", "app/b.rs" in tracked, True)

        @case
        def no_key_file():
            r = start()
            commit(r, {"app/b.rs": "2"})
            v, out = run(r)
            expect("no key file: pass", (v, "no key or encryption path changed" in out), (True, True))

        @case
        def key_no_trailer():
            r = start()
            commit(r, {"notes-core/a.rs": "2"})
            v, out = run(r)
            expect("key file, no trailer: fail", (v, "notes-core/a.rs" in out), (False, True))

        @case
        def reviewed_then_trailer():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            v, out = run(r)
            expect("reviewed commit, trailer in a later commit: pass", v, True)

        @case
        def empty_trailer_commit():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            git(r, "commit", "-q", "--allow-empty", "-m", "review\n\nKey-Review: " + k)
            v, _ = run(r)
            expect("trailer on an empty commit: pass", v, True)

        @case
        def edit_after_review():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            commit(r, {"notes-core/a.rs": "3"})
            v, out = run(r)
            expect("edit after review: fail, file named", (v, "  notes-core/a.rs" in out, "review of the current content" in out), (False, True, True))

        @case
        def edit_then_revert():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            commit(r, {"notes-core/a.rs": "3"})
            commit(r, {"notes-core/a.rs": "2"})
            v, _ = run(r)
            expect("edit after review, then back to the reviewed content: pass", v, True)

        @case
        def two_side_branches():
            # Two reviewed branches merged: no single reviewed commit holds both files, so the merge needs its own.
            r = start()
            git(r, "checkout", "-q", "-b", "side-a")
            ka = commit(r, {"notes-core/a.rs": "A"})
            commit(r, {"app/a.rs": "a"}, trailer=ka)
            git(r, "checkout", "-q", "feat")
            git(r, "checkout", "-q", "-b", "side-b")
            kb = commit(r, {"notes-core/x.rs": "B"})
            commit(r, {"app/x.rs": "b"}, trailer=kb)
            git(r, "checkout", "-q", "feat")
            git(r, "merge", "-q", "--no-edit", "side-a")
            git(r, "merge", "-q", "--no-edit", "side-b")
            v, out = run(r)
            expect("two reviewed side branches merged, merge itself not reviewed: fail", (v, "no single reviewed commit" in out), (False, True))
            m = git(r, "rev-parse", "HEAD").stdout.strip()
            commit(r, {"app/m.rs": "m"}, trailer=m)
            v, out = run(r)
            expect("two reviewed side branches merged, trailer names the merge: pass", v, True)

        @case
        def two_side_branches_one_unreviewed():
            r = start()
            git(r, "checkout", "-q", "-b", "side-a")
            ka = commit(r, {"notes-core/a.rs": "A"})
            commit(r, {"app/a.rs": "a"}, trailer=ka)
            git(r, "checkout", "-q", "feat")
            git(r, "checkout", "-q", "-b", "side-b")
            commit(r, {"notes-core/x.rs": "B"})
            git(r, "checkout", "-q", "feat")
            git(r, "merge", "-q", "--no-edit", "side-a")
            git(r, "merge", "-q", "--no-edit", "side-b")
            v, out = run(r)
            expect("two side branches merged, one unreviewed: fail naming it", (v, "  notes-core/x.rs" in out), (False, True))

        @case
        def base_merged_back_foreign_trailer():
            # Another PR's key change and trailer reach the base; this PR merges the base back.
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            o = commit(r, {"notes-core/o.rs": "other"})
            commit(r, {"app/o.rs": "o"}, trailer=o)
            git(r, "checkout", "-q", "feat")
            git(r, "merge", "-q", "--no-edit", "main")
            v, out = run(r)
            expect("base merged back with another PR's trailer: own review passes, other PR's file not ours",
                   (v, "notes-core/o.rs" in out), (True, False))

        @case
        def foreign_trailer_does_not_launder():
            # The base carries a trailer for content that this PR copies in without a review of its own.
            r = start()
            git(r, "checkout", "-q", "main")
            o = commit(r, {"notes-core/a.rs": "9"})
            commit(r, {"app/o.rs": "o"}, trailer=o)
            commit(r, {"notes-core/a.rs": "1"}, msg="the other PR is reverted")
            git(r, "checkout", "-q", "feat")
            commit(r, {"notes-core/a.rs": "9"}, msg="this PR's own edit")
            git(r, "merge", "-q", "--no-edit", "main")
            v, out = run(r)
            expect("another PR's trailer does not review this PR's edit: fail", (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def base_moved_on():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            commit(r, {"notes-core/z.rs": "z"}, msg="base moves on")
            git(r, "checkout", "-q", "feat")
            v, out = run(r)
            expect("base moved on in other key files, not merged: pass, diffed from the merge base", (v, "z.rs" in out), (True, False))

        @case
        def rebased_branch():
            # A rebase changes every sha: the trailer names a pre-rebase commit, which is no
            # longer a commit of base..head, so it does not count until a new trailer names the new one.
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            commit(r, {"app/m.rs": "m"}, msg="base moves on")
            git(r, "checkout", "-q", "feat")
            git(r, "rebase", "-q", "main")
            new_k = git(r, "rev-parse", "HEAD~1").stdout.strip()
            v, out = run(r)
            expect("rebased branch, trailer names the pre-rebase sha: fail", (v, new_k != k, "ignored Key-Review trailer" in out), (False, True, True))
            commit(r, {"app/c.rs": "c"}, trailer=new_k)
            v, _ = run(r)
            expect("rebased branch, new trailer names the rebased commit: pass", v, True)

        @case
        def ancient_trailer_cannot_approve_deletion():
            # The first commit has no notes-core/a.rs, so "absent at a reviewed commit" would
            # approve deleting it, if a trailer could name a commit outside base..head.
            r = new_repo()
            first = commit(r, {"README": "x"})
            commit(r, {"notes-core/a.rs": "1", "app/b.rs": "1"})
            git(r, "checkout", "-q", "-b", "feat")
            os.remove(os.path.join(r, "notes-core/a.rs"))
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "delete", "-m", "Key-Review: " + first)
            v, out = run(r)
            expect("trailer naming the repo's first commit does not approve a deletion: fail",
                   (v, "  notes-core/a.rs" in out, "ignored Key-Review trailer" in out), (False, True, True))

        @case
        def mixed_versions():
            # Each file matches SOME reviewed commit, but no one reviewed commit holds both.
            r = start({"notes-core/confirm.rs": "v0", "notes-core/compose.rs": "v0"})
            k1 = commit(r, {"notes-core/confirm.rs": "v1"})
            k2 = commit(r, {"notes-core/confirm.rs": "v0", "notes-core/compose.rs": "v2"})
            commit(r, {"app/b.rs": "2"}, trailer=k1)
            commit(r, {"app/b.rs": "3"}, trailer=k2)
            commit(r, {"notes-core/confirm.rs": "v1"})
            v, out = run(r)
            expect("confirm v1 reviewed with compose v0, compose v2 reviewed with confirm v0: fail",
                   (v, "no single reviewed commit" in out), (False, True))
            k3 = git(r, "rev-parse", "HEAD").stdout.strip()
            commit(r, {"app/b.rs": "4"}, trailer=k3)
            v, _ = run(r)
            expect("the combination itself reviewed: pass", v, True)

        @case
        def base_made_the_same_change():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            commit(r, {"notes-core/a.rs": "2"}, msg="the base lands the same content")
            git(r, "checkout", "-q", "feat")
            v, out = run(r)
            expect("base and PR end with the same content: not a both-sides failure", (v, "changed notes-core/a.rs too" in out), (True, False))

        @case
        def both_sides_changed():
            # GitHub merges the head into the CURRENT base; a key file changed on both sides
            # would merge into content nobody reviewed.
            body_a = BODY.replace("line 3 ", "feat 3 ")
            body_b = BODY.replace("line 30 ", "base 30 ")
            r = start({"notes-core/a.rs": BODY})
            k = commit(r, {"notes-core/a.rs": body_a})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            commit(r, {"notes-core/a.rs": body_b}, msg="base edits the same file")
            git(r, "checkout", "-q", "feat")
            v, out = run(r)
            expect("key file changed on both sides, reviewed on ours: fail, names the file",
                   (v, "main changed notes-core/a.rs too; merge main into the branch" in out), (False, True))
            git(r, "merge", "-q", "--no-edit", "main")
            v, out = run(r)
            expect("base merged in, merged content not reviewed: fail", (v, "review of the current content" in out), (False, True))
            m = git(r, "rev-parse", "HEAD").stdout.strip()
            commit(r, {"app/c.rs": "c"}, trailer=m)
            v, _ = run(r)
            expect("base merged in, trailer names the merged content: pass", v, True)

        @case
        def cutover_exemption():
            expect("cutover: native-ui of this repo into main is exempt", is_cutover("main", "native-ui", "o/r", "o/r"), True)
            expect("cutover: another branch into main is gated", is_cutover("main", "agent/x", "o/r", "o/r"), False)
            expect("cutover: native-ui into another base is gated", is_cutover("native-ui", "native-ui", "o/r", "o/r"), False)
            expect("cutover: a fork's native-ui into main is gated", is_cutover("main", "native-ui", "evil/r", "o/r"), False)
            expect("cutover: unknown repositories are gated", is_cutover("main", "native-ui", "", ""), False)

        @case
        def deleted_after_review():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            os.remove(os.path.join(r, "notes-core/a.rs"))
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "delete")
            v, out = run(r)
            expect("key file deleted after review: fail", (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def deleted_and_reviewed():
            r = start()
            os.remove(os.path.join(r, "notes-core/a.rs"))
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "delete")
            k = git(r, "rev-parse", "HEAD").stdout.strip()
            commit(r, {"app/b.rs": "2"}, trailer=k)
            v, _ = run(r)
            expect("key file deleted in a reviewed commit: pass", v, True)

        @case
        def deleted_unreviewed():
            r = start()
            os.remove(os.path.join(r, "notes-core/a.rs"))
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "delete")
            v, out = run(r)
            expect("key file deleted, no trailer: fail", (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def malformed_trailers():
            r = start()
            commit(r, {"notes-core/a.rs": "2"}, trailer="abc123")
            v, out = run(r)
            expect("short sha in trailer: ignored, fail", (v, "ignored Key-Review trailer" in out), (False, True))
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k[:12])
            v, _ = run(r)
            expect("abbreviated sha of a real commit: ignored, fail", v, False)
            r = start()
            commit(r, {"notes-core/a.rs": "2"}, trailer="0" * 40)
            v, _ = run(r)
            expect("sha that resolves to nothing: ignored, fail", v, False)
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
            v, _ = run(r)
            expect("old 'pass <sha>' form: not a sha, ignored, fail", v, False)

        @case
        def rename_out_of_key_path():
            r = start({"notes-core/a.rs": BODY})
            mv(r, "notes-core/a.rs", "app/a.rs")
            v, out = run(r)
            expect("rename out of notes-core/, no trailer: fail, old path listed",
                   (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def rename_out_with_edits():
            r = start({"notes-core/a.rs": BODY})
            mv(r, "notes-core/a.rs", "app/a.rs", BODY.replace("line 7 ", "edited 7 "))
            v, out = run(r)
            expect("rename out of notes-core/ with edits, no trailer: fail, old path listed",
                   (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def rename_out_after_review():
            r = start({"notes-core/a.rs": BODY})
            k = commit(r, {"notes-core/a.rs": BODY + "more\n"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            mv(r, "notes-core/a.rs", "app/a.rs")
            v, _ = run(r)
            expect("rename out of notes-core/ after review: fail", v, False)

        @case
        def rename_into_key_path():
            r = start({"app/b.rs": BODY})
            mv(r, "app/b.rs", "notes-core/b.rs")
            v, out = run(r)
            expect("rename into notes-core/, no trailer: fail, new path listed",
                   (v, "  notes-core/b.rs" in out), (False, True))

        @case
        def partial_revert():
            # K changes a.rs and x.rs; a later commit puts x.rs back to the base's content. K's review
            # covered the pair, so the head (a.rs changed, x.rs not) is not what was reviewed.
            r = start({"notes-core/x.rs": "x0"})
            k = commit(r, {"notes-core/a.rs": "2", "notes-core/x.rs": "x1"})
            commit(r, {"notes-core/x.rs": "x0"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            v, out = run(r)
            expect("reviewed commit changed x.rs, later reverted to base: fail, names x.rs",
                   (v, "  notes-core/x.rs" in out), (False, True))

        @case
        def mode_change_same_object():
            # A symlink whose target text equals the file's content has the same blob id and a different mode.
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            os.remove(os.path.join(r, "notes-core/a.rs"))
            os.symlink("2", os.path.join(r, "notes-core/a.rs"))
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "make it a symlink")
            same = git(r, "rev-parse", "HEAD:notes-core/a.rs").stdout.strip() == git(r, "rev-parse", "%s:notes-core/a.rs" % k).stdout.strip()
            v, out = run(r)
            expect("file becomes a symlink with the same object id: fail", (v, same), (False, True))

        @case
        def directory_becomes_symlink():
            r = start()
            git(r, "rm", "-rq", "notes-core")
            os.symlink("app", os.path.join(r, "notes-core"))
            git(r, "add", "-A")
            git(r, "commit", "-q", "-m", "notes-core is a symlink now")
            v, out = run(r)
            expect("directory replaced by a symlink: fail, the bare path is listed",
                   (v, "\n  notes-core\n" in out + "\n"), (False, True))

        @case
        def path_matching():
            expect("pattern: bare directory path matches `dir/`", is_key_path("notes-core", pats), True)
            expect("pattern: a longer name is not the bare directory", is_key_path("notes-core2", pats), False)
            expect("pattern: case-insensitive file", is_key_path("App-Core/src/SeedQR.rs", pats), True)
            expect("pattern: case-insensitive directory", is_key_path("Notes-Core/src/a.rs", pats), True)
            shipped = load_patterns()
            expect("shipped list: apple/Graffito/Redactedsecret.swift is gated",
                   is_key_path("apple/Graffito/Redactedsecret.swift", shipped), True)

        @case
        def main_level():
            # The command line itself: a PR into main from any branch but native-ui is gated; the
            # cutover is exempt; a git failure exits 2.
            r = start()
            commit(r, {"notes-core/a.rs": "2"})
            base = ["--repo", r, "--base", "main", "--head", "HEAD"]
            def run_main(extra):
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    code = main(base + extra)
                return code, buf.getvalue()
            code, out = run_main(["--base-ref", "main", "--head-ref", "agent/x", "--head-repo", "o/r", "--this-repo", "o/r"])
            expect("main(): PR into main from another branch is gated (exit 1)", (code, "notes-core/a.rs" in out), (1, True))
            code, out = run_main(["--base-ref", "main", "--head-ref", "native-ui", "--head-repo", "evil/r", "--this-repo", "o/r"])
            expect("main(): a fork's native-ui into main is gated (exit 1)", code, 1)
            code, out = run_main(["--base-ref", "main", "--head-ref", "native-ui", "--head-repo", "o/r", "--this-repo", "o/r"])
            expect("main(): the cutover PR is exempt (exit 0)", (code, "section 7" in out), (0, True))
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                code = main(["--repo", r, "--base", "nope", "--head", "HEAD", "--base-ref", "main"])
            expect("main(): a git failure exits 2", code, 2)

        def run_queue(r, base, head="HEAD"):
            lines = []
            try:
                return check_queue(r, base, head, pats, say=lines.append), "\n".join(lines)
            except Fatal as e:
                return None, str(e)

        def queue_with(r, *branches):
            """A merge queue branch off main: each PR branch merged in with a merge commit."""
            git(r, "checkout", "-q", "main")
            git(r, "checkout", "-q", "-b", "queue")
            for b in branches:
                git(r, "merge", "-q", "--no-ff", "-m", "queue merge " + b, b)
            return git(r, "rev-parse", "main").stdout.strip()

        @case
        def queue_reviewed_pr():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            v, out = run_queue(r, queue_with(r, "feat"))
            expect("queue: a reviewed PR passes", v, True)

        @case
        def queue_two_prs():
            r = start({"notes-core/x.rs": "x0"})
            ka = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=ka)
            git(r, "checkout", "-q", "main")
            git(r, "checkout", "-q", "-b", "feat2")
            kx = commit(r, {"notes-core/x.rs": "x1"})
            commit(r, {"app/c.rs": "2"}, trailer=kx)
            v, out = run_queue(r, queue_with(r, "feat", "feat2"))
            expect("queue: two reviewed PRs on different files pass", v, True)

        @case
        def queue_unreviewed_pr():
            r = start()
            commit(r, {"notes-core/a.rs": "2"})
            v, out = run_queue(r, queue_with(r, "feat"))
            expect("queue: an unreviewed key change fails", (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def queue_same_file_changed_by_base():
            # The PR was reviewed against an older main; main has since changed the same file elsewhere in it,
            # and the queue's merge combines the two into content nobody reviewed.
            body_a = BODY.replace("line 3 ", "feat 3 ")
            body_b = BODY.replace("line 30 ", "base 30 ")
            r = start({"notes-core/a.rs": BODY})
            k = commit(r, {"notes-core/a.rs": body_a})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            commit(r, {"notes-core/a.rs": body_b}, msg="main edits the same file")
            v, out = run_queue(r, queue_with(r, "feat"))
            expect("queue: the base changed the same key file since the PR was reviewed: fail",
                   (v, "changed notes-core/a.rs too" in out), (False, True))

        @case
        def queue_two_prs_same_file():
            # PR 2 changes the file PR 1 already put in the queue: PR 2 sees PR 1's version as its base.
            body_a = BODY.replace("line 3 ", "one 3 ")
            body_b = BODY.replace("line 30 ", "two 30 ")
            r = start({"notes-core/a.rs": BODY})
            k1 = commit(r, {"notes-core/a.rs": body_a})
            commit(r, {"app/b.rs": "2"}, trailer=k1)
            git(r, "checkout", "-q", "main")
            git(r, "checkout", "-q", "-b", "feat2")
            k2 = commit(r, {"notes-core/a.rs": body_b})
            commit(r, {"app/c.rs": "2"}, trailer=k2)
            v, out = run_queue(r, queue_with(r, "feat", "feat2"))
            expect("queue: two PRs reviewed separately on the same file: fail",
                   (v, "changed notes-core/a.rs too" in out), (False, True))

        @case
        def queue_not_merge_method():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            git(r, "checkout", "-q", "-b", "queue")
            git(r, "merge", "-q", "--ff-only", "feat")
            v, out = run_queue(r, "main")
            expect("queue: a fast-forwarded (non-merge) chain fails cleanly, not a pass", (v, "MERGE method" in out), (False, True))

        @case
        def queue_base_must_start_the_chain():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            queue_with(r, "feat")
            feat_tip = git(r, "rev-parse", "feat").stdout.strip()
            v, out = run_queue(r, feat_tip, "queue")
            expect("queue: --base that is not the first queued commit's first parent: fail",
                   (v, "first parent" in out), (False, True))

        @case
        def queue_main_level():
            r = start()
            commit(r, {"notes-core/a.rs": "2"})
            base = queue_with(r, "feat")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                code = main(["--repo", r, "--queue", "--base", base, "--head", "queue", "--base-ref", "native-ui"])
            expect("main(--queue): an unreviewed PR exits 1", code, 1)

        @case
        def queue_rename_carries_edit_into_key_path():
            # The base moves app/x.rs into notes-core/; the PR edited app/x.rs (not a key path, so the PR
            # check passes). The queue's merge applies the edit to notes-core/x.rs: an unreviewed key change.
            r = start({"app/x.rs": BODY})
            commit(r, {"app/x.rs": BODY.replace("line 5 ", "pr edit 5 ")})
            git(r, "checkout", "-q", "main")
            mv(r, "app/x.rs", "notes-core/x.rs")
            v, out = run(r)
            expect("PR mode alone cannot see the rename (the PR changes no key path): pass", v, True)
            v, out = run_queue(r, queue_with(r, "feat"))
            expect("queue: a base rename carrying a PR edit into a key path: fail, the path is named",
                   (v, "  notes-core/x.rs" in out, "did not" in out), (False, True, True))

        @case
        def queue_evil_merge():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            git(r, "checkout", "-q", "-b", "queue")
            git(r, "merge", "-q", "--no-ff", "--no-commit", "feat")
            commit(r, {"notes-core/other.rs": "smuggled"}, msg="queue merge feat")
            v, out = run_queue(r, "main")
            expect("queue: a key file edited inside the merge commit: fail, the path is named",
                   (v, "  notes-core/other.rs" in out), (False, True))

        @case
        def queue_evil_merge_edits_pr_file():
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            git(r, "checkout", "-q", "main")
            git(r, "checkout", "-q", "-b", "queue")
            git(r, "merge", "-q", "--no-ff", "--no-commit", "feat")
            commit(r, {"notes-core/a.rs": "3"}, msg="queue merge feat")
            v, out = run_queue(r, "main")
            expect("queue: the merge commit changes a PR-changed key file again: fail",
                   (v, "  notes-core/a.rs" in out), (False, True))

        @case
        def gitlink_directory():
            r = start()
            git(r, "rm", "-rq", "notes-core")
            git(r, "update-index", "--add", "--cacheinfo", "160000,%s,notes-core" % ("1" * 40))
            git(r, "commit", "-q", "-m", "notes-core becomes a submodule")
            v, out = run(r)
            expect("directory replaced by a gitlink: fail, the bare path is listed",
                   (v, "\n  notes-core\n" in out + "\n"), (False, True))

        @case
        def non_utf8_path():
            r = start()
            # APFS refuses a non-UTF-8 file name, so put it into the index directly.
            oid = subprocess.run(["git", "-C", r, "hash-object", "-w", "--stdin"], input=b"x", capture_output=True,
                                 env=dict(_GIT_ENV)).stdout.decode().strip()
            git(r, "update-index", "--add", "--cacheinfo", "100644,%s,notes-core/caf\udce9.rs" % oid)
            git(r, "commit", "-q", "-m", "latin-1 name")
            v, out = run(r)
            expect("a key path whose name is not UTF-8 is gated, not a crash", v, False)

        @case
        def workflow_lint():
            good = (
                "permissions:\n  contents: read\non:\n  pull_request_target:\n  merge_group:\n"
                "steps:\n  - uses: actions/checkout@" + "a" * 40 + "\n    with:\n      persist-credentials: false\n"
                "  - name: pr\n    if: ${{ github.event_name == 'pull_request_target' }}\n    run: |\n"
                "      set -euo pipefail\n      git fetch --no-recurse-submodules x\n      [ -f x ] || exit 0 # no-checker\n      python3 -I \"$tmp/check-key-review.py\" --repo .\n"
                "  - name: queue\n    if: ${{ github.event_name == 'merge_group' }}\n    run: |\n"
                "      set -euo pipefail\n      python3 -I \"$tmp/check-key-review.py\" --queue\n")
            expect("workflow lint: a sound workflow has no problems", lint_workflow(good), [])
            expect("workflow lint: a Decide-style skip is caught",
                   bool(lint_workflow(good.replace("if: ${{ github.event_name == 'merge_group' }}", "if: ${{ steps.gate.outputs.run == 'true' }}"))), True)
            expect("workflow lint: an unmarked exit 0 is caught", bool(lint_workflow(good.replace("exit 0 # no-checker", "exit 0"))), True)
            expect("workflow lint: continue-on-error is caught", bool(lint_workflow(good + "    continue-on-error: true\n")), True)
            expect("workflow lint: an unpinned action is caught", bool(lint_workflow(good.replace("a" * 40, "v4"))), True)
            expect("workflow lint: a step missing the checker is caught",
                   bool(lint_workflow(good.replace("python3 -I \"$tmp/check-key-review.py\" --queue", "echo skipped"))), True)
            for bad in ("exit 3", "exit", "return", "exit $rc", "exit 0", "return 0"):
                expect("workflow lint: `%s` in a run block is caught" % bad,
                       bool(lint_workflow(good.replace("      set -euo pipefail\n      python3", "      set -euo pipefail\n      " + bad + "\n      python3"))), True)
            for ok_ in ("exit 1", "exit 2", "[ -z x ] && exit 1"):
                expect("workflow lint: `%s` is allowed" % ok_,
                       lint_workflow(good.replace("      set -euo pipefail\n      python3", "      set -euo pipefail\n      " + ok_ + "\n      python3")), [])
            expect("workflow lint: a second `if:` for an event is caught",
                   bool(lint_workflow(good + "  - name: again\n    if: ${{ github.event_name == 'merge_group' }}\n    run: echo\n")), True)
            expect("workflow lint: a run block without `set -euo pipefail` is caught",
                   bool(lint_workflow(good.replace("      set -euo pipefail\n      python3", "      python3"))), True)
            expect("workflow lint: `||` on the checker line is caught",
                   bool(lint_workflow(good.replace("--queue\n", "--queue || true\n"))), True)
            expect("workflow lint: `||` on a checker continuation is caught",
                   bool(lint_workflow(good.replace("--repo .\n", "--repo . \\\n        --x || true\n"))), True)
            expect("workflow lint: a second `permissions:` key is caught",
                   bool(lint_workflow(good + "permissions:\n  contents: read\n")), True)
            expect("workflow lint: a token never unset is caught", bool(lint_workflow(good + "  env:\n    GH_TOKEN: x\n")), True)
            two = good.replace("      git fetch --no-recurse-submodules x\n", "      git fetch --no-recurse-submodules x\n      curl -u \"$GH_TOKEN\" x\n") + "  - name: other\n    run: |\n      set -euo pipefail\n      unset GH_TOKEN\n"
            expect("workflow lint: an unset in another run block does not cover a block that uses the token",
                   bool(lint_workflow(two)), True)
            expect("workflow lint: an unset in the same run block is enough",
                   lint_workflow(good.replace("      git fetch --no-recurse-submodules x\n", "      git fetch --no-recurse-submodules x\n      curl -u \"$GH_TOKEN\" x\n      unset GH_TOKEN\n")), [])
            expect("workflow lint: a fetch that recurses into submodules is caught",
                   bool(lint_workflow(good.replace("--no-recurse-submodules", ""))), True)
            expect("workflow lint: a write token is caught", bool(lint_workflow(good.replace("contents: read", "contents: write"))), True)

        def sweep_repo(files, listed="notes-core/\n", exempt=""):
            r = new_repo()
            base = {"scripts/key-paths.txt": listed, "scripts/key-paths-not-listed.txt": exempt}
            base.update(files)
            commit(r, base)
            return r

        def sw(r, **kw):
            lines = []
            try:
                code = sweep(r, say=lines.append, **kw)
            except Fatal as e:
                return None, str(e)
            return code, "\n".join(lines)

        @case
        def sweep_cases():
            hit = {"notes-core/a.rs": "// seed\n"}
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n", "src/quiet.rs": "fn main() {}\n"}))
            code, out = sw(r)
            expect("sweep: an unlisted hit exits 1", code, 1)
            expect("sweep: the unlisted hit is named, a file with no term is not",
                   ("src/new.rs" in out, "src/quiet.rs" in out), (True, False))
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), listed="notes-core/\nsrc/new.rs\n")
            expect("sweep: a listed hit exits 0", sw(r)[0], 0)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), exempt="src/new.rs a label, no key\n")
            expect("sweep: an exempted hit exits 0", sw(r)[0], 0)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let x = 1;\n"}), exempt="src/new.rs a label, no key\n")
            expect("sweep: an exemption that matches no hit (stale) exits 1", sw(r)[0], 1)
            r = sweep_repo(dict(hit, **{"gen/g.rs": "let mnemonic = 1;\n"}))
            expect("sweep: a named generated file is skipped", sw(r, generated=("gen/g.rs",))[0], 0)
            expect("sweep: the same file, not named generated, is a hit", sw(r, generated=())[0], 1)
            r = sweep_repo({"README": "x"})
            expect("sweep: a tree with nothing to sweep exits 2", sw(r)[0], 2)
            r = sweep_repo(dict(hit, **{"notes-core/b.rs": "fn b() {}\n", "src/z.rs": "fn z() {}\n"}), listed="notes-core/a.rs\nsrc/z.rs\n")
            expect("sweep: a listed source file with no key term exits 1", sw(r)[0], 1)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), listed="notes-core/\nsrc/new.rs\n", exempt="src/new.rs twice\n")
            expect("sweep: an exact exemption of a listed file exits 1", sw(r)[0], 1)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), exempt="src/new.rs\n")
            expect("sweep: an exemption without a reason is an error (exit 2 path)", sw(r)[0], None)
            r = sweep_repo(dict(hit, **{"Foo.swift": "let k = Cipher\n", "a/b/AndroidManifest.xml": "<application android:allowBackup=\"true\"/>\n", "x.entitlements": "<key>keychain-access-groups</key>\n"}))
            code, out = sw(r)
            expect("sweep: Swift sources, Android manifests and entitlements are swept",
                   (code, "Foo.swift" in out, "AndroidManifest.xml" in out, "x.entitlements" in out), (1, True, True, True))

        @case
        def corrupt_object_is_fatal():
            # A git error must never read as "the file is absent": it is an error (exit 2), not a pass.
            r = start()
            k = commit(r, {"notes-core/a.rs": "2"})
            commit(r, {"app/b.rs": "2"}, trailer=k)
            tree = git(r, "rev-parse", "%s:notes-core" % k).stdout.strip()
            obj = os.path.join(r, ".git", "objects", tree[:2], tree[2:])
            os.chmod(obj, 0o644)
            os.remove(obj)
            v, out = run(r)
            expect("a missing tree object: error (None), never a pass or a plain fail", v, None)
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                code = main(["--repo", r, "--base", "main", "--head", "HEAD", "--base-ref", "native-ui"])
            expect("main(): a corrupt repository exits 2", code, 2)
            # blob() itself: an unreadable ref is an error, and only a clean "not there" is None.
            r2 = start()
            try:
                blob(r2, "0" * 40, "notes-core/a.rs")
                raised = False
            except Fatal:
                raised = True
            expect("blob(): a git error raises Fatal, it does not read as 'absent'", raised, True)
            expect("blob(): a clean 'path is absent' is None", blob(r2, "HEAD", "notes-core/nope.rs"), None)

        @case
        def unrelated_history_is_fatal():
            # A reviewed commit K on an orphan branch, merged in with --allow-unrelated-histories: K has no
            # merge base with the base, so "what did K change" cannot be answered. That is an error
            # (exit 2), not a pass; a tolerant merge-base would read it as "K changed nothing".
            r = start({"notes-core/x.rs": "x0"})
            git(r, "checkout", "-q", "--orphan", "k")
            git(r, "rm", "-rqf", ".")
            k = commit(r, {"notes-core/y.rs": "y1", "notes-core/x.rs": "x1"}, msg="reviewed on an orphan branch")
            git(r, "checkout", "-q", "feat")
            git(r, "merge", "-q", "--allow-unrelated-histories", "-X", "ours", "--no-edit", "k")
            # -X ours kept the base's x.rs (x0): x.rs is "reverted to the base" relative to K.
            git(r, "commit", "-q", "--allow-empty", "-m", "review\n\nKey-Review: " + k)
            v, out = run(r)
            expect("a reviewed commit with no merge base with the base: error (None), not a pass", v, None)
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                code = main(["--repo", r, "--base", "main", "--head", "HEAD", "--base-ref", "native-ui"])
            expect("main(): unrelated histories exit 2", code, 2)

        @case
        def bad_base():
            r = start()
            v, _ = run(r, base="nope")
            expect("bad base ref: error, not pass", v, None)

        _SCRATCH[0] = True
        try:
            fails.extend(run_cases(cases))

            def boom():
                raise Fatal("simulated git failure")
            expect("a git failure inside a case is a reported failure", run_cases([boom], say=lambda _m: None), ["boom"])
        finally:
            _SCRATCH[0] = False

    if fails:
        print("self-test FAILED: %s" % ", ".join(fails))
        return 1
    print("self-test ok")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--base", default="origin/native-ui")
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--base-ref", default="", help="the PR's base branch name, to recognise the cutover PR")
    ap.add_argument("--head-ref", default="", help="the PR's head branch name, to recognise the cutover PR")
    ap.add_argument("--head-repo", default="", help="the PR's head repository (owner/name), for the cutover exemption")
    ap.add_argument("--this-repo", default="", help="this repository (owner/name)")
    ap.add_argument("--repo", default=os.path.dirname(HERE), help="the checkout to check (default: this script's repository)")
    ap.add_argument("--queue", action="store_true", help="--base..--head is a merge queue branch: check each queued PR against the state it merged into")
    ap.add_argument("--sweep", action="store_true", help="list source files that use key terms but are neither listed nor exempted")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--lint", action="store_true", help="key-paths.txt agrees with docs/REVIEW.md section 4, every path exists")
    args = ap.parse_args(argv)
    try:
        sys.stdout.reconfigure(errors="backslashreplace")
    except (AttributeError, ValueError):
        pass
    if args.self_test:
        return self_test()
    if args.lint:
        try:
            return 0 if lint(os.path.dirname(HERE)) else 1
        except (Fatal, OSError, ValueError) as e:
            print("error: %s" % e)
            return 2
    if args.sweep:
        try:
            return sweep(args.repo)
        except (Fatal, OSError) as e:
            print("error: %s" % e)
            return 2
    if is_cutover(args.base_ref, args.head_ref, args.head_repo, args.this_repo):
        print("cutover PR (native-ui into main): key-review gate not applied; docs/REVIEW.md section 7's security review covers this range")
        return 0
    try:
        run = check_queue if args.queue else check
        return 0 if run(args.repo, args.base, args.head, load_patterns(), base_name=args.base_ref or None) else 1
    except Fatal as e:
        print("error: %s" % e)
        return 2


if __name__ == "__main__":
    sys.exit(main())

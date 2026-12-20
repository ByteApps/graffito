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
  scripts/check-key-review.py --lint        # key-paths.txt vs docs/REVIEW.md
  scripts/check-key-review.py --self-test   # the checker's own logic
Exit 0 = pass, 1 = fail, 2 = could not run (bad ref, no history).
"""
import argparse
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


# The self-test's scratch repositories must not read the developer's git
# config (signing, hooks, templates, aliases): while it runs, every git call
# gets an empty global and system config and no hooks.
_SCRATCH = [False]


def git(repo, *args, check=True):
    env, pre = _GIT_ENV, []
    if _SCRATCH[0]:
        env = dict(_GIT_ENV, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        pre = ["-c", "core.hooksPath="]
    p = subprocess.run(["git", "-C", repo, *pre, *args], capture_output=True, text=True, env=env)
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
    for pat in patterns:
        if pat.endswith("/"):
            if path.startswith(pat):
                return True
        elif path == pat or fnmatch.fnmatchcase(path, pat):
            return True
    return False


def blob(repo, ref, path):
    """The object id of `path` at `ref`, or None when the file is absent."""
    p = git(repo, "rev-parse", "--verify", "-q", "%s:%s" % (ref, path), check=False)
    return p.stdout.strip() if p.returncode == 0 else None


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
    """The paths section 4 of REVIEW.md lists: backticked tokens holding a `/`."""
    a = review_text.index("## 4. Key and encryption code")
    a = review_text.index("The paths:", a)
    z = review_text.index("\n\n`scripts/key-paths.txt` is the machine-readable form", a)
    return set(t for t in re.findall(r"`([^`\s]+)`", review_text[a:z]) if "/" in t)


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
        return [f for f in key_changed if blob(repo, head, f) != blob(repo, r, f)]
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


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--base", default="origin/native-ui")
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--base-ref", default="", help="the PR's base branch name, to recognise the cutover PR")
    ap.add_argument("--head-ref", default="", help="the PR's head branch name, to recognise the cutover PR")
    ap.add_argument("--head-repo", default="", help="the PR's head repository (owner/name), for the cutover exemption")
    ap.add_argument("--this-repo", default="", help="this repository (owner/name)")
    ap.add_argument("--repo", default=os.path.dirname(HERE), help="the checkout to check (default: this script's repository)")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--lint", action="store_true", help="key-paths.txt agrees with docs/REVIEW.md section 4, every path exists")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if args.lint:
        try:
            return 0 if lint(os.path.dirname(HERE)) else 1
        except (Fatal, OSError, ValueError) as e:
            print("error: %s" % e)
            return 2
    if is_cutover(args.base_ref, args.head_ref, args.head_repo, args.this_repo):
        print("cutover PR (native-ui into main): key-review gate not applied; docs/REVIEW.md section 7's security review covers this range")
        return 0
    try:
        return 0 if check(args.repo, args.base, args.head, load_patterns(), base_name=args.base_ref or None) else 1
    except Fatal as e:
        print("error: %s" % e)
        return 2


if __name__ == "__main__":
    sys.exit(main())

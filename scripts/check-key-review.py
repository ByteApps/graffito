#!/usr/bin/env python3
"""Fail a change that touches key or encryption code without a recorded review.

The review itself (the key-crypto-reviewer agent, docs/REVIEW.md section 4)
happens outside CI. When the reviewer approves a commit, the author adds a
trailer to a later commit:

    Key-Review: pass <full 40-hex sha of the reviewed commit>

This check cannot prove a review happened. It catches a forgotten review and
a stale one: every key-path file changed in the PR must read, at the PR head,
the same as it did at the reviewed commit (or the same as at the base, for a
file a merge of the base brought in unchanged).

Key paths come from scripts/key-paths.txt.

Usage:
  scripts/check-key-review.py [--base origin/native-ui] [--head HEAD]
  scripts/check-key-review.py --self-test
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


def git(repo, *args, check=True):
    p = subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, env=_GIT_ENV)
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


def newest_trailer(repo, mb, head):
    """(commit, value) of the newest Key-Review trailer in mb..head, or None."""
    out = git(repo, "log", "--format=%x01%H%x00%(trailers:key=Key-Review,valueonly)",
              "%s..%s" % (mb, head)).stdout
    for rec in out.split("\x01"):
        if not rec.strip():
            continue
        commit, _, vals = rec.partition("\x00")
        lines = [v.strip() for v in vals.splitlines() if v.strip()]
        if lines:
            return commit.strip(), lines[-1]
    return None


def check(repo, base, head, patterns, say=print):
    """Returns True when the change passes."""
    for ref in (base, head):
        if git(repo, "rev-parse", "--verify", "-q", ref + "^{commit}", check=False).returncode != 0:
            raise Fatal("cannot resolve %r (is history fetched? try fetch-depth: 0)" % ref)
    mb_p = git(repo, "merge-base", base, head, check=False)
    if mb_p.returncode != 0:
        raise Fatal("no merge base between %s and %s (shallow checkout?)" % (base, head))
    mb = mb_p.stdout.strip()
    changed = [f for f in git(repo, "diff", "--name-only", "-z", mb, head).stdout.split("\0") if f]
    key_changed = sorted(f for f in changed if is_key_path(f, patterns))
    if not key_changed:
        say("no key or encryption path changed")
        return True
    say("key or encryption paths changed (%d):" % len(key_changed))
    for f in key_changed:
        say("  " + f)

    found = newest_trailer(repo, mb, head)
    if not found:
        say("FAIL: no 'Key-Review: pass <sha>' trailer in the commits of this change.")
        say("Run the key-crypto-reviewer on the change, then add that trailer, naming the approved commit.")
        return False
    tcommit, value = found
    m = re.fullmatch(r"pass\s+([0-9a-fA-F]{40})", value)
    if not m:
        say("FAIL: the trailer on %s is %r; it must read 'Key-Review: pass <full 40-hex sha>'." % (tcommit[:12], value))
        return False
    reviewed = m.group(1).lower()
    in_range = set(git(repo, "rev-list", "%s..%s" % (mb, head)).stdout.split())
    full = git(repo, "rev-parse", "--verify", "-q", reviewed + "^{commit}", check=False)
    if full.returncode != 0 or full.stdout.strip() not in in_range:
        say("FAIL: the trailer names %s, which is not a commit of this change (mb..head)." % reviewed[:12])
        return False
    say("newest trailer: commit %s reviewed %s" % (tcommit[:12], reviewed[:12]))

    stale = []
    for f in key_changed:
        h = blob(repo, head, f)
        if h != blob(repo, reviewed, f) and h != blob(repo, base, f):
            stale.append(f)
    if stale:
        say("FAIL: re-review needed. Changed after the reviewed commit %s:" % reviewed[:12])
        for f in stale:
            say("  " + f)
        return False
    say("key review recorded: every changed key path matches the reviewed commit %s" % reviewed[:12])
    return True


# ---------------------------------------------------------------- self-test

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

        def start():
            r = new_repo()
            commit(r, {"README": "x", "notes-core/a.rs": "1", "app/b.rs": "1"})
            git(r, "checkout", "-q", "-b", "feat")
            return r

        # 1. no key file changed
        r = start()
        commit(r, {"app/b.rs": "2"})
        v, out = run(r)
        expect("no key file: pass", (v, "no key or encryption path changed" in out), (True, True))

        # 2. key file, no trailer
        r = start()
        commit(r, {"notes-core/a.rs": "2"})
        v, out = run(r)
        expect("key file, no trailer: fail", (v, "notes-core/a.rs" in out), (False, True))

        # 3. trailer matches
        r = start()
        k = commit(r, {"notes-core/a.rs": "2"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
        v, out = run(r)
        expect("trailer matches: pass", v, True)

        # 3b. trailer on the key commit's successor with only a docs change; reviewed = head
        r = start()
        k = commit(r, {"notes-core/a.rs": "2"})
        h = commit(r, {"app/b.rs": "3"}, trailer="pass " + k)
        v, _ = run(r)
        expect("trailer names an earlier commit, later non-key change: pass", v, True)

        # 4. key file changed after the trailer
        r = start()
        k = commit(r, {"notes-core/a.rs": "2"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
        commit(r, {"notes-core/a.rs": "3"})
        v, out = run(r)
        expect("key file changed after trailer: fail", (v, "re-review needed" in out, "notes-core/a.rs" in out), (False, True, True))

        # 5. trailer names a sha outside the range
        r = start()
        outside = git(r, "rev-parse", "main").stdout.strip()
        commit(r, {"notes-core/a.rs": "2"}, trailer="pass " + outside)
        v, out = run(r)
        expect("trailer sha outside range: fail", (v, "not a commit of this change" in out), (False, True))

        # 5b. malformed trailer and unknown sha
        r = start()
        commit(r, {"notes-core/a.rs": "2"}, trailer="pass abc123")
        v, _ = run(r)
        expect("short sha in trailer: fail", v, False)
        r = start()
        commit(r, {"notes-core/a.rs": "2"}, trailer="pass " + "0" * 40)
        v, _ = run(r)
        expect("unknown sha in trailer: fail", v, False)

        # 6. merge of the base brings in someone else's key change after the review
        r = start()
        k = commit(r, {"notes-core/a.rs": "2", "notes-core/mine.rs": "m"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
        git(r, "checkout", "-q", "main")
        commit(r, {"notes-core/a.rs": "2", "notes-core/other.rs": "o"}, msg="someone else's key change")
        git(r, "checkout", "-q", "feat")
        git(r, "merge", "-q", "--no-edit", "main")
        v, out = run(r)
        expect("merge of base after review: pass", v, True)

        # 6b. a change by the base that the branch did not take is not ours
        r = start()
        k = commit(r, {"notes-core/a.rs": "2"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
        git(r, "checkout", "-q", "main")
        commit(r, {"notes-core/a.rs": "9"}, msg="base moves on")
        git(r, "checkout", "-q", "feat")
        v, _ = run(r)
        expect("base moved on, not merged: pass", v, True)

        # 7. non-key change after the review
        r = start()
        k = commit(r, {"notes-core/a.rs": "2"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
        commit(r, {"app/c.rs": "new", "README": "y"})
        v, _ = run(r)
        expect("non-key change after review: pass", v, True)

        # 8. a later trailer supersedes an earlier one
        r = start()
        k1 = commit(r, {"notes-core/a.rs": "2"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k1)
        k2 = commit(r, {"notes-core/a.rs": "3"})
        commit(r, {"app/b.rs": "3"}, trailer="pass " + k2)
        v, _ = run(r)
        expect("newest trailer wins: pass", v, True)

        # 9. a key file deleted after review
        r = start()
        k = commit(r, {"notes-core/a.rs": "2"})
        commit(r, {"app/b.rs": "2"}, trailer="pass " + k)
        os.remove(os.path.join(r, "notes-core/a.rs"))
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "delete")
        v, _ = run(r)
        expect("key file deleted after review: fail", v, False)

        # 10. unresolvable ref reports instead of passing
        r = start()
        v, _ = run(r, base="nope")
        expect("bad base ref: error, not pass", v, None)

    if fails:
        print("self-test FAILED: %s" % ", ".join(fails))
        return 1
    print("self-test passed")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--base", default="origin/native-ui")
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    try:
        repo = os.path.dirname(HERE)
        return 0 if check(repo, args.base, args.head, load_patterns()) else 1
    except Fatal as e:
        print("error: %s" % e)
        return 2


if __name__ == "__main__":
    sys.exit(main())

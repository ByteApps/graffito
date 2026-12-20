#!/usr/bin/env python3
"""Wave 1 (onboarding) checks on the Mac app through the in-process driver
socket: no pointer, no keyboard, no focus.

usage: mac_w1_test.py FIXTURE_SOCKET BIN SOCKDIR SCRATCH SHOTS_DIR
  FIXTURE_SOCKET  a running Debug instance started in fixture mode
  BIN             the Debug app binary; real-mode instances are started (and
                  stopped) here, each with the in-memory keychain, its own temp
                  data directory and the regtest network (no public network)
  SOCKDIR         short directory for the real instances' sockets
  SCRATCH         temp directory for data dirs and app logs
  SHOTS_DIR       the directory the apps were told to write screenshots to
Fixture part: every screen renders its fixture, key controls exist by id,
primary actions dispatch the expected Action, text fields send the expected
ViewInput, light and dark screenshots. Real part: create (device entropy),
import (mnemonic, hex, WIF, xprv), dice. Prints ok/FAIL lines, exit 1 on any
failure.
"""
import os
import shutil
import re
import signal
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from mac_driver import send  # noqa: E402

fails = []


def check(name, cond, detail=""):
    print(("ok   " if cond else "FAIL ") + name + (f" ({detail})" if detail and not cond else ""))
    if not cond:
        fails.append(name)


def wait_for(sock, ident, timeout=10.0):
    end = time.time() + timeout
    while time.time() < end:
        if send(sock, {"cmd": "value", "id": ident}).get("ok"):
            return True
        time.sleep(0.1)
    return False


def gone(sock, ident, timeout=5.0):
    end = time.time() + timeout
    while time.time() < end:
        if not send(sock, {"cmd": "value", "id": ident}).get("ok"):
            return True
        time.sleep(0.1)
    return False


def tap(sock, ident):
    r = send(sock, {"cmd": "tap", "id": ident})
    time.sleep(0.25)
    return r.get("ok") is True


def dispatched(sock):
    return send(sock, {"cmd": "dispatched"}).get("actions", [])


def inputs(sock):
    return send(sock, {"cmd": "inputs"}).get("inputs", [])


def wait_action(sock, fragment, timeout=5.0):
    end = time.time() + timeout
    while time.time() < end:
        if any(fragment in a for a in dispatched(sock)):
            return True
        time.sleep(0.1)
    return False


def wait_input(sock, fragment, timeout=5.0):
    end = time.time() + timeout
    while time.time() < end:
        if any(fragment in a for a in inputs(sock)):
            return True
        time.sleep(0.1)
    return False


def shot(sock, name):
    r = send(sock, {"cmd": "screenshot", "path": name})
    check(f"screenshot {name}", r.get("ok") is True, str(r.get("error", "")))


def load(sock, fixture, slug, gone_id=None):
    """Loads a fixture and waits for its screen; `gone_id` is an id of the PREVIOUS fixture that must disappear
    first, so a reload of the same screen is not mistaken for the new fixture."""
    r = send(sock, {"cmd": "load_fixture", "name": fixture})
    return r.get("ok") is True and wait_for(sock, f"screen.{slug}") and (gone_id is None or gone(sock, gone_id, 5))


def appearances(sock, name):
    for mode in ("light", "dark"):
        send(sock, {"cmd": "appearance", "value": mode})
        time.sleep(0.5)
        shot(sock, f"w1-{name}-{mode}.png")
    send(sock, {"cmd": "appearance", "value": "light"})


# ---------------------------------------------------------------- fixture part

def fixture_part(s):
    # onboarding
    check("onboarding loads", load(s, "onboarding", "onboarding"))
    for i in ("onboarding.door-create-device", "onboarding.door-import"):
        check(f"onboarding has {i}", wait_for(s, i))
    check("onboarding: no saved-key door in this fixture", gone(s, "onboarding.restore-saved-key", 1))
    appearances(s, "onboarding")
    # Welcome expanded and with a saved key, light and dark.
    check("onboarding: more options opens", tap(s, "onboarding.more-options") and wait_for(s, "onboarding.create-dice", 5))
    appearances(s, "onboarding-more")
    check("onboarding: more options closes", tap(s, "onboarding.more-options") and gone(s, "onboarding.create-dice", 5))
    check("onboarding-saved-key loads", load(s, "onboarding-saved-key", "onboarding"))
    check("onboarding-saved-key: continue exists", wait_for(s, "onboarding.restore-saved-key"))
    check("onboarding-saved-key: notice exists", wait_for(s, "onboarding.saved-key-notice"))
    appearances(s, "onboarding-saved")
    tap(s, "onboarding.more-options")
    appearances(s, "onboarding-saved-more")
    check("onboarding: back to the plain fixture", load(s, "onboarding", "onboarding", gone_id="onboarding.saved-key-notice"))
    check("onboarding: create tap", tap(s, "onboarding.door-create-device"))
    check("onboarding: create dispatched doorCreateDevice(24)", wait_action(s, "doorCreateDevice(24)"), str(dispatched(s)))
    check("onboarding: import tap", tap(s, "onboarding.door-import"))
    check("onboarding: import dispatched doorImport", wait_action(s, "doorImport"))

    # entropy-source
    check("entropy-source loads", load(s, "entropy-source", "entropy-source"))
    check("entropy-source: back control", wait_for(s, "ui.nav-back"))
    for v in ("device", "dice"):
        check(f"entropy-source: row {v}", wait_for(s, f"entropy-source.pick-entropy-source|{v}"))
    appearances(s, "entropy-source")
    tap(s, "entropy-source.pick-entropy-source|device")
    check("entropy-source: device dispatched", wait_action(s, 'pickEntropySource("device")'), str(dispatched(s)))
    tap(s, "entropy-source.pick-entropy-source|dice")
    check("entropy-source: dice dispatched", wait_action(s, 'pickEntropySource("dice")'))

    # dice
    check("dice loads", load(s, "dice", "dice"))
    for n in range(1, 7):
        check(f"dice: face {n}", wait_for(s, f"dice.face.{n}"))
    check("dice: count reads 0", send(s, {"cmd": "value", "id": "dice.count"}).get("value") == "0")
    appearances(s, "dice")
    tap(s, "dice.face.3")
    check("dice: face 3 dispatched", wait_action(s, "diceRoll(3)"), str(dispatched(s)))
    tap(s, "dice.dice-undo")
    check("dice: undo dispatched", wait_action(s, "diceUndo"))
    # Start over AFTER other taps (a destructive-role Button never received the
    # driver's click in a non-key window; the plain Button does).
    tap(s, "ui.dice-clear")
    check("dice: start over (no rolls) clears at once, after other taps", wait_action(s, "diceClear"))
    check("dice: continue exists", wait_for(s, "dice.dice-continue"))
    tap(s, "dice.dice-continue")
    check("dice: continue is disabled below 50 rolls", not any("diceContinue" in a for a in dispatched(s)))
    check("dice-clear-confirm fixture loads", load(s, "modal-dice-clear-confirm", "dice"))
    time.sleep(0.8)
    check("dice-clear-confirm: 40 rolls", send(s, {"cmd": "value", "id": "dice.count"}).get("value") == "40")
    # A native confirmationDialog is window-modal and activates the app, so on a
    # Mac it waits for an active app: an automated (inactive) session is never
    # interrupted and takes no focus.
    check("dice-clear-confirm: dialog waits, app stays inactive", send(s, {"cmd": "ping"}).get("active") is False)
    appearances(s, "dice-clear-confirm")

    # backup-words
    check("backup-words loads", load(s, "backup-words", "backup-words"))
    check("backup-words: word grid", wait_for(s, "backup-words.words"))
    check("backup-words: grid reports 12 words", send(s, {"cmd": "value", "id": "backup-words.words"}).get("value") == "12 words")
    appearances(s, "backup-words")
    # The recovery phrase is for paper: no Copy, no regenerate once shown.
    check("backup-words: iCloud toggle drawn", wait_for(s, "ui.set-icloud-backup"))
    check("backup-words: no Copy", not send(s, {"cmd": "value", "id": "ui.copy-text"}).get("ok"))
    check("backup-words: no regenerate", not send(s, {"cmd": "value", "id": "backup-words.regenerate-words"}).get("ok"))
    # "no regenerate" can only catch a re-added button that is visible: the old
    # one sat inside a collapsed "Advanced" disclosure, and this in-process
    # driver sees no untagged text (`texts` lists only `.driverText` views), so
    # the "Advanced" label itself is checked by the iOS UI test instead.
    tap(s, "backup-words.backup-continue")
    check("backup-words: continue dispatched", wait_action(s, "backupContinue"))

    # quiz
    check("quiz loads", load(s, "quiz", "quiz"))
    check("quiz: prompt", wait_for(s, "quiz.prompt"))
    check("quiz: answer field", wait_for(s, "quiz.answer-field"))
    appearances(s, "quiz")
    r = send(s, {"cmd": "type", "id": "quiz.answer-field", "text": "zoo wrong words"})
    check("quiz: typing ok", r.get("ok") is True, str(r))
    check("quiz: quizAnswer input sent", wait_input(s, "quizAnswer(<redacted>)"), str(inputs(s)))
    tap(s, "quiz.quiz-submit")
    check("quiz: verify dispatched quizSubmit", wait_action(s, "quizSubmit"))

    # import-key
    check("import-key loads", load(s, "import-key", "import-key"))
    check("import-key: field", wait_for(s, "import-key.field"))
    appearances(s, "import-key")
    r = send(s, {"cmd": "type", "id": "import-key.field", "text": "abandon abandon"})
    check("import-key: typing ok", r.get("ok") is True, str(r))
    check("import-key: importText input sent", wait_input(s, "importText(<redacted>)"), str(inputs(s)))
    check("import-key: importChanged dispatched", wait_action(s, "importChanged"))
    for i, frag in (("import-key.paste-import", "pasteImport"), ("import-key.import-file", "importFile")):
        tap(s, i)
        check(f"import-key: {i} dispatched", wait_action(s, frag))
    tap(s, "import-key.import-scan")
    check("import-key: scan dispatched importScan", wait_action(s, "importScan"))
    time.sleep(0.8)
    shot(s, "w1-import-key-scan-sheet-light.png")
    check("import-key: scan sheet has Cancel", wait_for(s, "ui.cancel-scan", 3))
    tap(s, "ui.cancel-scan")
    check("import-key: cancel dispatched cancelScan", wait_action(s, "cancelScan"))
    time.sleep(0.5)
    tap(s, "import-key.import-confirm")
    check("import-key: import dispatched importConfirm", wait_action(s, "importConfirm"))

    # account-picker
    check("account-picker loads", load(s, "account-picker", "account-picker"))
    for n in range(5):
        check(f"account-picker: row {n}", wait_for(s, f"account-picker.row.{n}"))
    appearances(s, "account-picker")
    r = send(s, {"cmd": "type", "id": "account-picker.row.0", "text": "x"})  # a row is not a field
    check("account-picker: typing into a row is refused", r.get("ok") is not True)
    tap(s, "account-picker.row.2")
    check("account-picker: row 2 dispatched", wait_action(s, "pickAccount(2)"), str(dispatched(s)))
    tap(s, "account-picker.accounts-page|next")
    check("account-picker: next dispatched", wait_action(s, "accountsPage(1)"))
    tap(s, "account-picker.accounts-page|prev")
    check("account-picker: previous dispatched", wait_action(s, "accountsPage(-1)"))


# ------------------------------------------------------------------- real part

class Real:
    """One real-mode app instance."""

    def __init__(self, bin_, sockdir, scratch, n, shots):
        self.sock = f"{sockdir}/r{n}.sock"
        self.data = f"{scratch}/real-data-{n}"
        self.log = f"{scratch}/real-app-{n}.log"
        # A fresh folder every time: a reused scratch dir keeps "terms_accepted"
        # from the previous run and the terms checks then fail.
        shutil.rmtree(self.data, ignore_errors=True)
        os.makedirs(self.data, exist_ok=True)
        env = dict(os.environ, GRAFFITO_DRIVER_SOCKET=self.sock, GRAFFITO_DRIVER_SHOTS=shots,
                   GRAFFITO_KEYCHAIN_MEMORY="1", APP_DATA_DIR=self.data, APP_NETWORK="regtest",
                   APP_TEST_SHOW_WORDS="1", GRAFFITO_RUN_ID=f"real{n}")
        env.pop("GRAFFITO_FIXTURE", None)
        env.pop("APP_KEY", None)
        self.out = open(self.log, "w")
        self.p = subprocess.Popen([bin_], env=env, stdout=self.out, stderr=subprocess.STDOUT)
        end = time.time() + 20
        self.up = False
        while time.time() < end and not self.up:
            try:
                self.up = send(self.sock, {"cmd": "ping"}, timeout=2).get("ok") is True
            except OSError:
                time.sleep(0.2)

    def state(self):
        return send(self.sock, {"cmd": "state"})

    def wait_route(self, route, timeout=15.0):
        end = time.time() + timeout
        while time.time() < end:
            if self.state().get("route") == route:
                return True
            time.sleep(0.1)
        return False

    def wait_state(self, key, want, timeout=15.0):
        end = time.time() + timeout
        while time.time() < end:
            if self.state().get(key) == want:
                return True
            time.sleep(0.1)
        return False

    def log_text(self):
        self.out.flush()
        return open(self.log, errors="replace").read()

    def last(self, pat):
        m = re.findall(pat, self.log_text())
        return m[-1] if m else None

    def sharing(self):
        ws = send(self.sock, {"cmd": "windows"}).get("windows", [])
        return sorted({w.get("sharing") for w in ws})

    def stop(self):
        try:
            send(self.sock, {"cmd": "quit"}, timeout=3)
        except OSError:
            pass
        for _ in range(25):
            if self.p.poll() is not None:
                break
            time.sleep(0.2)
        if self.p.poll() is None:
            self.p.send_signal(signal.SIGTERM)
            try:
                self.p.wait(5)
            except subprocess.TimeoutExpired:
                self.p.kill()
        self.out.close()


def accept_terms(r, name):
    check(f"{name}: first screen is the terms", r.wait_route("terms"))
    check(f"{name}: accept terms", tap(r.sock, "terms.accept-terms"))
    check(f"{name}: onboarding follows", r.wait_route("onboarding"))


def finish_quiz(r, name, words):
    check(f"{name}: quiz route", r.wait_route("quiz"))
    check(f"{name}: secure screen off again", r.wait_state("secure", False))
    check(f"{name}: windows capturable again", r.sharing() == [1], str(r.sharing()))
    q = r.last(r"cb-test: quiz=(\d+) (\d+) (\d+)")
    check(f"{name}: quiz positions known", q is not None)
    if q is None:
        return
    send(r.sock, {"cmd": "type", "id": "quiz.answer-field", "text": "wrong wrong wrong"})
    tap(r.sock, "quiz.quiz-submit")
    check(f"{name}: wrong answer shows a status and stays", wait_for(r.sock, "ui.status", 8) and r.state().get("route") == "quiz")
    shot(r.sock, f"w1-real-{name}-quiz-wrong-light.png")
    answer = " ".join(words[int(i) - 1] for i in q)
    send(r.sock, {"cmd": "type", "id": "quiz.answer-field", "text": answer, "replace": True})
    tap(r.sock, "quiz.quiz-submit")
    check(f"{name}: lands on notebooks", r.wait_route("notebooks"))
    st = r.state()
    check(f"{name}: no failure", st.get("failed") is False)


def real_create(bin_, sockdir, scratch, shots, dice=False):
    name = "dice" if dice else "create"
    r = Real(bin_, sockdir, scratch, name, shots)
    try:
        check(f"{name}: real instance answers", r.up)
        if not r.up:
            return
        st = r.state()
        check(f"{name}: real mode", st.get("real") is True, str(st))
        accept_terms(r, name)
        shot(r.sock, f"w1-real-{name}-onboarding-light.png")
        if dice:
            # Welcome has no dice button on screen until "More options" opens.
            check(f"{name}: more options", tap(r.sock, "onboarding.more-options"))
            check(f"{name}: dice row appears", wait_for(r.sock, "onboarding.create-dice", 5), str(r.state()))
            check(f"{name}: dice tap", tap(r.sock, "onboarding.create-dice"))
        else:
            check(f"{name}: create tap", tap(r.sock, "onboarding.door-create-device"))
        if dice:
            check(f"{name}: dice screen", r.wait_route("dice"))
            # "Roll dice" is the 24-word path: tap until the shell says ready.
            for i in range(130):
                if r.state().get("dice_ready"):
                    break
                tap_fast(r.sock, f"dice.face.{(i % 6) + 1}")
            check(f"{name}: enough rolls, ready", r.wait_state("dice_ready", True), str(r.state()))
            shot(r.sock, "w1-real-dice-ready-light.png")
            tap(r.sock, "dice.dice-continue")
        check(f"{name}: backup-words", r.wait_route("backup-words"))
        check(f"{name}: secure screen on", r.wait_state("secure", True))
        check(f"{name}: windows capture-blocked (sharingType none)", r.wait_sharing([0]), str(r.sharing()))
        shot(r.sock, f"w1-real-{name}-backup-words-light.png")
        w = r.last(r"cb-test: words=([a-z ]+)")
        check(f"{name}: words known to the test hook", w is not None and len(w.split()) == 24)
        words = w.split() if w else []
        tap(r.sock, "backup-words.backup-continue")
        finish_quiz(r, name, words)
    finally:
        r.stop()


def tap_fast(sock, ident):
    send(sock, {"cmd": "tap", "id": ident})
    time.sleep(0.06)


def wait_sharing(self, want, timeout=8.0):
    end = time.time() + timeout
    while time.time() < end:
        if self.sharing() == want:
            return True
        time.sleep(0.15)
    return False


Real.wait_sharing = wait_sharing


def real_import(bin_, sockdir, scratch, shots, fmt, material, route):
    r = Real(bin_, sockdir, scratch, f"import-{fmt}", shots)
    name = f"import-{fmt}"
    try:
        check(f"{name}: real instance answers", r.up)
        if not r.up:
            return
        accept_terms(r, name)
        check(f"{name}: door tap", tap(r.sock, "onboarding.door-import"))
        check(f"{name}: import-key", r.wait_route("import-key"))
        check(f"{name}: field", wait_for(r.sock, "import-key.field"))
        rr = send(r.sock, {"cmd": "type", "id": "import-key.field", "text": material})
        check(f"{name}: typing ok", rr.get("ok") is True, str(rr))
        check(f"{name}: shell detects the format", r.wait_state("import_ok", True), r.state().get("import_feedback", ""))
        shot(r.sock, f"w1-real-{name}-detected-light.png")
        check(f"{name}: import tap", tap(r.sock, "import-key.import-confirm"))
        check(f"{name}: lands on {route}", r.wait_route(route), str(r.state()))
        if route == "account-picker":
            check(f"{name}: account rows", wait_for(r.sock, "account-picker.row.0"))
            shot(r.sock, f"w1-real-{name}-account-picker-light.png")
            tap(r.sock, "account-picker.row.0")
            check(f"{name}: picking an account leaves the picker", wait_leave(r, "account-picker"))
        else:
            shot(r.sock, f"w1-real-{name}-landed-light.png")
        check(f"{name}: no failure", r.state().get("failed") is False)
    finally:
        r.stop()


def wait_leave(r, route, timeout=15.0):
    end = time.time() + timeout
    while time.time() < end:
        if r.state().get("route") != route:
            return True
        time.sleep(0.15)
    return False


ABANDON = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
TPRV = "tprv8ZgxMBicQKsPe5YMU9gHen4Ez3ApihUfykaqUorj9t6FDqy3nP6eoXiAo2ssvpAjoLroQxHqr3R5nE3a5dU3DHTjTgJDd7zrbniJr6nrCzd"
WIF = "cN9spWsvaxA8taS7DFMxnk1yJD2gaF2PX1npuTpy3vuZFJdwavaw"
HEX = "11" * 32


def main(fixture_sock, bin_, sockdir, scratch, shots):
    fixture_part(fixture_sock)
    real_create(bin_, sockdir, scratch, shots)
    real_create(bin_, sockdir, scratch, shots, dice=True)
    real_import(bin_, sockdir, scratch, shots, "mnemonic", ABANDON, "notebooks")
    real_import(bin_, sockdir, scratch, shots, "hex", HEX, "home")
    real_import(bin_, sockdir, scratch, shots, "wif", WIF, "home")
    real_import(bin_, sockdir, scratch, shots, "xprv", TPRV, "notebooks")
    print("PASS" if not fails else "FAILED: " + ", ".join(fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:6]))

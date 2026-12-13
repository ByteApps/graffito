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
ViewInput, light and dark screenshots. Real part: create (24 words, 12 words, dice; never through entropy-source),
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


def load(sock, fixture, slug):
    r = send(sock, {"cmd": "load_fixture", "name": fixture})
    return r.get("ok") is True and wait_for(sock, f"screen.{slug}")


def appearances(sock, name):
    for mode in ("light", "dark"):
        send(sock, {"cmd": "appearance", "value": mode})
        time.sleep(0.5)
        shot(sock, f"w1-{name}-{mode}.png")
    send(sock, {"cmd": "appearance", "value": "light"})


# ---------------------------------------------------------------- fixture part

def texts(sock):
    return send(sock, {"cmd": "texts"}).get("texts", [])


def has_text(sock, frag, timeout=4.0):
    end = time.time() + timeout
    while time.time() < end:
        if any(frag in t for t in texts(sock)):
            return True
        time.sleep(0.2)
    return False


def no_action(sock, frag):
    time.sleep(0.5)
    return not any(frag in a for a in dispatched(sock))


def no_action_count(sock, frag, n):
    time.sleep(0.5)
    return sum(1 for a in dispatched(sock) if frag in a) == n


def press(sock, title):
    r = send(sock, {"cmd": "press", "title": title})
    return r.get("ok") is True


def fixture_part(s):
    # A Mac window, not a phone in a window: the same 560 x 680 for every shot.
    send(s, {"cmd": "size", "w": 560, "h": 680})
    # onboarding
    check("onboarding loads", load(s, "onboarding", "onboarding"))
    for i in ("onboarding.door-create-device", "onboarding.door-import", "onboarding.more-options"):
        check(f"onboarding has {i}", wait_for(s, i))
    check("onboarding: no saved-key door in this fixture", gone(s, "onboarding.restore-saved-key", 1))
    check("onboarding: no 'seed' wording", not any("seed" in t.lower() for t in texts(s)))
    appearances(s, "onboarding")
    check("onboarding: create tap", tap(s, "onboarding.door-create-device"))
    check("onboarding: create dispatched doorCreateDevice(24)", wait_action(s, "doorCreateDevice(24)"), str(dispatched(s)))
    # a second tap while the create is pending sends nothing (no timer: it stays off
    # until the route changes or an error arrives; a fixture never navigates)
    tap(s, "onboarding.door-create-device")
    check("onboarding: no second create while pending", no_action_count(s, "doorCreateDevice(24)", 1))
    check("onboarding: import tap", tap(s, "onboarding.door-import"))
    check("onboarding: import dispatched doorImport", wait_action(s, "doorImport"))
    # the More options menu entries (virtual taps: an NSMenu is not drivable without the pointer)
    for ident, frag in (("onboarding.create-12", "doorCreateDevice(12)"), ("onboarding.create-18", "doorCreateDevice(18)"),
                        ("onboarding.create-dice", "doorCreateDice(24)")):
        load(s, "onboarding", "onboarding")   # a fresh Welcome: the earlier create is no longer pending
        check(f"onboarding: {ident} tap", tap(s, ident))
        check(f"onboarding: {ident} dispatched {frag}", wait_action(s, frag), str(dispatched(s)))
    check("onboarding: the old two-step door is never sent", no_action(s, "doorCreate("))
    check("onboarding: entropy-source is never picked", no_action(s, "pickEntropySource"))
    tap(s, "onboarding.own-randomness")
    check("onboarding: own-randomness prompt opens", has_text(s, "Add your own randomness"))
    time.sleep(0.6)
    shot(s, "w1-onboarding-own-randomness-light.png")
    check("onboarding: prompt Cancel", press(s, "Cancel"))
    # saved key
    check("saved-key onboarding loads", load(s, "onboarding-saved-key", "onboarding"))
    check("saved-key: primary 'Continue with saved key'", wait_for(s, "onboarding.restore-saved-key"))
    appearances(s, "onboarding-saved-key")
    tap(s, "onboarding.restore-saved-key")
    check("saved-key: dispatched restoreSavedKey", wait_action(s, "restoreSavedKey"))

    # entropy-source: no longer part of any create path, but the route still renders (Slint uses it)
    check("entropy-source still loads", load(s, "entropy-source", "entropy-source"))

    # dice
    check("dice loads", load(s, "dice", "dice"))
    for n in range(1, 7):
        check(f"dice: face {n}", wait_for(s, f"dice.face.{n}"))
    check("dice: count reads 0", send(s, {"cmd": "value", "id": "dice.count"}).get("value") == "0")
    check("dice: fingerprint card title", has_text(s, "Fingerprint of your rolls (SHA-256)"))
    check("dice: Last rolls", has_text(s, "Last rolls"))
    appearances(s, "dice")
    tap(s, "dice.face.3")
    check("dice: face 3 dispatched", wait_action(s, "diceRoll(3)"), str(dispatched(s)))
    check("dice: Undo and Start over exist", wait_for(s, "dice.dice-undo") and wait_for(s, "ui.dice-clear"))
    check("dice: continue exists", wait_for(s, "dice.dice-continue"))
    tap(s, "dice.dice-continue")
    check("dice: continue is disabled below the minimum", no_action(s, "diceContinue"))
    # Start over with 40 rolls: a native alert, window-modal, drivable without focus.
    check("dice-clear-confirm fixture loads", load(s, "modal-dice-clear-confirm", "dice"))
    check("dice-clear-confirm: alert text", has_text(s, "This clears all 40 rolls. You can't undo this.", 8))
    check("dice-clear-confirm: 40 rolls", send(s, {"cmd": "value", "id": "dice.count"}).get("value") == "40")
    check("dice-clear-confirm: app stays inactive (no focus taken)", send(s, {"cmd": "ping"}).get("active") is False)
    appearances(s, "dice-clear-confirm")
    check("dice-clear-confirm: Cancel pressed", press(s, "Cancel"))
    check("dice-clear-confirm: Cancel dispatched navBack", wait_action(s, "navBack"), str(dispatched(s)))
    check("dice-clear-confirm fixture reloads", load(s, "modal-dice-clear-confirm", "dice"))
    time.sleep(0.8)
    check("dice-clear-confirm: Start Over pressed", press(s, "Start Over"))
    check("dice-clear-confirm: Start Over dispatched diceClear", wait_action(s, "diceClear"), str(dispatched(s)))

    # With rolls on the board: Undo, and Start over asks first (more than 5 rolls)
    check("dice-clear-confirm fixture reloads again", load(s, "modal-dice-clear-confirm", "dice"))
    time.sleep(0.8)
    press(s, "Cancel")
    time.sleep(0.5)
    if send(s, {"cmd": "route"}).get("route") == "dice":
        tap(s, "dice.dice-undo")
        check("dice: undo dispatched", wait_action(s, "diceUndo"), str(dispatched(s)[-3:]))
        tap(s, "ui.open-dice-clear-confirm")
        check("dice: Start over with rolls asks first (openDiceClearConfirm)", wait_action(s, "openDiceClearConfirm"))

    # backup-words
    check("backup-words loads", load(s, "backup-words", "backup-words"))
    check("backup-words: word grid", wait_for(s, "backup-words.words"))
    check("backup-words: grid reports 12 words", send(s, {"cmd": "value", "id": "backup-words.words"}).get("value") == "12 words")
    check("backup-words: no Copy control", gone(s, "ui.copy-text", 1))
    check("backup-words: footnote says a computer", has_text(s, "This key lives on a computer that's online"))
    appearances(s, "backup-words")
    tap(s, "backup-words.backup-continue")
    check("backup-words: continue dispatched", wait_action(s, "backupContinue"))

    # quiz
    check("quiz loads", load(s, "quiz", "quiz"))
    check("quiz: prompt", wait_for(s, "quiz.prompt"))
    check("quiz: prompt text", has_text(s, "Enter words 3, 7 and 11 of your recovery phrase."))
    for n in (1, 2, 3):
        check(f"quiz: field {n}", wait_for(s, f"quiz.word-field-{n}"))
    appearances(s, "quiz")
    tap(s, "quiz.quiz-submit")
    check("quiz: Verify is disabled until all three are filled", no_action(s, "quizSubmit"))
    for n, w in ((1, "zoo"), (2, "wrong"), (3, "words")):
        r = send(s, {"cmd": "type", "id": f"quiz.word-field-{n}", "text": w, "replace": True})
        check(f"quiz: typing field {n} ok", r.get("ok") is True, str(r))
    check("quiz: quizAnswer input sent", wait_input(s, "quizAnswer(<redacted>)"), str(inputs(s)))
    tap(s, "quiz.quiz-submit")
    check("quiz: verify dispatched quizSubmit", wait_action(s, "quizSubmit"))
    check("quiz-one-wrong loads", load(s, "quiz-one-wrong", "quiz"))
    check("quiz-one-wrong: Word 7 error", has_text(s, "Word 7 doesn't match. Check your paper copy."))
    check("quiz-one-wrong: only Word 7", not has_text(s, "Word 3 doesn't match", 1) and not has_text(s, "Word 11 doesn't match", 1))
    appearances(s, "quiz-one-wrong")

    # import-key
    check("import-key loads", load(s, "import-key", "import-key"))
    check("import-key: field", wait_for(s, "import-key.field"))
    check("import-key: helper copy", has_text(s, "recovery words, separated by spaces"))
    appearances(s, "import-key")
    tap(s, "import-key.import-confirm")
    check("import-key: Import is disabled while nothing valid is entered", no_action(s, "importConfirm"))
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
    check("import-key-valid loads", load(s, "import-key-valid", "import-key"))
    check("import-key-valid: label", has_text(s, "12-word recovery phrase"))
    appearances(s, "import-key-valid")
    tap(s, "import-key.import-confirm")
    check("import-key-valid: import dispatched importConfirm", wait_action(s, "importConfirm"))
    check("import-key-invalid loads", load(s, "import-key-invalid", "import-key"))
    time.sleep(0.5)
    appearances(s, "import-key-invalid")

    # account-picker
    check("account-picker loads", load(s, "account-picker", "account-picker"))
    for n in range(5):
        check(f"account-picker: row {n}", wait_for(s, f"account-picker.row.{n}"))
    appearances(s, "account-picker")
    r = send(s, {"cmd": "type", "id": "account-picker.row.0", "text": "x"})  # a row is not a field
    check("account-picker: typing into a row is refused", r.get("ok") is not True)
    send(s, {"cmd": "size", "w": 560, "h": 1000})   # the whole list on screen for the taps
    time.sleep(0.5)
    tap(s, "account-picker.row.2")
    check("account-picker: row 2 dispatched", wait_action(s, "pickAccount(2)"), str(dispatched(s)))
    check("account-picker: no Previous / Next paging", gone(s, "account-picker.accounts-page|next", 1))
    check("account-picker: Show more accounts row", wait_for(s, "account-picker.show-more-accounts"))
    tap(s, "account-picker.show-more-accounts")
    check("account-picker: show more dispatched", wait_action(s, "showMoreAccounts"), str(dispatched(s)))
    check("account-picker-loading loads", load(s, "account-picker-loading", "account-picker"))
    time.sleep(0.5)
    appearances(s, "account-picker-loading")
    check("account-picker-switch loads", load(s, "account-picker-switch", "account-picker"))
    time.sleep(0.5)
    shot(s, "w1-account-picker-switch-light.png")


# ------------------------------------------------------------------- real part

class Real:
    """One real-mode app instance."""

    def __init__(self, bin_, sockdir, scratch, n, shots):
        self.sock = f"{sockdir}/r{n}.sock"
        self.data = f"{scratch}/real-data-{n}"
        self.log = f"{scratch}/real-app-{n}.log"
        # a fresh data folder every time: a leftover one has the terms accepted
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
    # the backup check holds the phrase as it is typed: capture-protected too
    check(f"{name}: secure screen on at the quiz", r.wait_state("secure", True))
    check(f"{name}: quiz windows capture-blocked", r.wait_sharing([0]), str(r.sharing()))
    q = r.last(r"cb-test: quiz=(\d+) (\d+) (\d+)")
    check(f"{name}: quiz positions known", q is not None)
    if q is None:
        return
    check(f"{name}: quiz asks three words", len(q) == 3, str(q))
    good = [words[int(i) - 1] for i in q]

    def fill(vals):
        for n, v in enumerate(vals, 1):
            send(r.sock, {"cmd": "type", "id": f"quiz.word-field-{n}", "text": v, "replace": True})

    fill(["wrong", good[1], good[2]])
    tap(r.sock, "quiz.quiz-submit")
    check(f"{name}: wrong word is named under its field and the screen stays",
          has_text(r.sock, f"Word {int(q[0])} doesn't match. Check your paper copy.", 8) and r.state().get("route") == "quiz")
    shot(r.sock, f"w1-real-{name}-quiz-wrong-light.png")
    fill(good)
    tap(r.sock, "quiz.quiz-submit")
    check(f"{name}: lands on notebooks", r.wait_route("notebooks"))
    check(f"{name}: secure screen off after the quiz", r.wait_state("secure", False))
    check(f"{name}: windows capturable again", r.wait_sharing([1]), str(r.sharing()))
    check(f"{name}: route trace never had entropy-source", "entropy-source" not in r.state().get("trace", []), str(r.state().get("trace")))
    st = r.state()
    check(f"{name}: no failure", st.get("failed") is False)


def real_create(bin_, sockdir, scratch, shots, kind="default"):
    """kind: default (Create a new key, 24 words), words12 (More options), dice (More options)."""
    name = {"default": "create", "words12": "create12", "dice": "dice"}[kind]
    count = 12 if kind == "words12" else 24
    r = Real(bin_, sockdir, scratch, name, shots)
    try:
        check(f"{name}: real instance answers", r.up)
        if not r.up:
            return
        send(r.sock, {"cmd": "size", "w": 560, "h": 680})
        st = r.state()
        check(f"{name}: real mode", st.get("real") is True, str(st))
        accept_terms(r, name)
        shot(r.sock, f"w1-real-{name}-onboarding-light.png")
        if kind == "default":
            check(f"{name}: create tap", tap(r.sock, "onboarding.door-create-device"))
        elif kind == "words12":
            check(f"{name}: More options > 12 words", tap(r.sock, "onboarding.create-12"))
        else:
            check(f"{name}: More options > dice", tap(r.sock, "onboarding.create-dice"))
            check(f"{name}: dice screen directly", r.wait_route("dice"))
            check(f"{name}: the dice screen is capture-blocked (fingerprint and rolls are key material)",
                  r.wait_sharing([0]), str(r.sharing()))
            for i in range(130):
                if r.state().get("dice_ready"):
                    break
                tap_fast(r.sock, f"dice.face.{(i % 6) + 1}")
                if i == 19:
                    shot(r.sock, "w1-real-dice-mid-light.png")
                    tap(r.sock, "ui.open-dice-clear-confirm")
                    check(f"{name}: Start over alert", has_text(r.sock, "Start over?", 6) or has_text(r.sock, "This clears all", 6))
                    shot(r.sock, "w1-real-dice-start-over-alert-light.png")
                    check(f"{name}: alert Cancel", press(r.sock, "Cancel"))
                    time.sleep(0.4)
            check(f"{name}: enough rolls, ready", r.wait_state("dice_ready", True), str(r.state()))
            shot(r.sock, "w1-real-dice-ready-light.png")
            tap(r.sock, "dice.dice-continue")
        check(f"{name}: backup-words", r.wait_route("backup-words"))
        check(f"{name}: secure screen on", r.wait_state("secure", True))
        check(f"{name}: windows capture-blocked (sharingType none)", r.wait_sharing([0]), str(r.sharing()))
        shot(r.sock, f"w1-real-{name}-backup-words-light.png")
        check(f"{name}: route trace never had entropy-source", "entropy-source" not in r.state().get("trace", []), str(r.state().get("trace")))
        w = r.last(r"cb-test: words=([a-z ]+)")
        check(f"{name}: words known to the test hook", w is not None and len(w.split()) == count, str(w and len(w.split())))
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
    real_create(bin_, sockdir, scratch, shots, kind="words12")
    real_create(bin_, sockdir, scratch, shots, kind="dice")
    real_import(bin_, sockdir, scratch, shots, "mnemonic", ABANDON, "notebooks")
    real_import(bin_, sockdir, scratch, shots, "hex", HEX, "home")
    real_import(bin_, sockdir, scratch, shots, "wif", WIF, "home")
    real_import(bin_, sockdir, scratch, shots, "xprv", TPRV, "notebooks")
    print("PASS" if not fails else "FAILED: " + ", ".join(fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:6]))

#!/usr/bin/env python3
"""Native macOS UI checks through the in-app driver socket (no pointer, no
keyboard, no focus). Drives two running Debug instances:
  review   started with GRAFFITO_FIXTURE=info (tour, info, terms review)
  accept   started with GRAFFITO_FIXTURE=terms-accept
usage: mac_native_ui_test.py REVIEW_SOCKET ACCEPT_SOCKET SHOTS_DIR
SHOTS_DIR is the directory the apps were told to write screenshots to
(GRAFFITO_DRIVER_SHOTS); files are written there by relative name.
Prints "ok"/"FAIL" lines and a verdict; exit 1 on any failure.
"""
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from mac_driver import send  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
fails = []


def check(name, cond, detail=""):
    print(("ok   " if cond else "FAIL ") + name + (f" ({detail})" if detail and not cond else ""))
    if not cond:
        fails.append(name)


def snap(fixture, field):
    text = open(f"{ROOT}/graffito-shell/tests/snapshots/fixture/{fixture}.snap", encoding="utf-8").read()
    m = re.search(rf'^\s*{field}: "(.*)",$', text, re.M)
    return m.group(1).replace("\\n", "\n").replace('\\"', '"')


def wait_for(sock, ident, timeout=8.0):
    end = time.time() + timeout
    while time.time() < end:
        r = send(sock, {"cmd": "value", "id": ident})
        if r.get("ok"):
            return True
        time.sleep(0.1)
    return False


def texts(sock):
    return "\n".join(send(sock, {"cmd": "texts"}).get("texts", []))


def shot(sock, name):
    r = send(sock, {"cmd": "screenshot", "path": name})
    check(f"screenshot {name}", r.get("ok") is True, r.get("error", ""))


def wait_text(sock, needle, timeout=8.0):
    end = time.time() + timeout
    while time.time() < end:
        if needle in texts(sock):
            return True
        time.sleep(0.15)
    return False


def main(review, accept, shots):
    # --- F14: the 28-screen tour (load_fixture, wait_for, expect_route, screenshot)
    f14 = [f for f in os.listdir(f"{ROOT}/graffito-shell/flows") if f.startswith("F14-")][0]
    tour = json.load(open(f"{ROOT}/graffito-shell/flows/{f14}"))["tables"]["tour"]
    check("tour has 28 rows", len(tour) == 28)
    steps = 0
    for row in tour:
        r = send(review, {"cmd": "load_fixture", "name": row["fixture"]})
        ok = r.get("ok") is True
        ok = ok and wait_for(review, f"screen.{row['route']}")
        ok = ok and send(review, {"cmd": "route"}).get("route") == row["route"]
        if row["route"] == "entropy-source":
            check("tour entropy-source shows back", wait_for(review, "ui.nav-back"))
        steps += 4 if ok else 0
        check(f"tour {row['route']}", ok, str(r))
    check("tour steps 112", steps == 112, str(steps))

    # --- info
    send(review, {"cmd": "load_fixture", "name": "info"})
    check("info root", wait_for(review, "screen.info"))
    title, body = snap("info", "info_title"), snap("info", "info_body")
    alltext = texts(review)
    check("info title shown", title in alltext)
    check("info body shown", body.split("\n\n")[0] in alltext, alltext[:200])
    check("info version shown", "Version 0.1.0" in alltext)
    check("info companion shown", "byteapps.com/graffito/companion" in alltext)
    check("info back control exists", wait_for(review, "ui.nav-back"))
    for mode in ("light", "dark"):
        send(review, {"cmd": "appearance", "value": mode})
        time.sleep(0.5)
        shot(review, f"info-{mode}.png")
    send(review, {"cmd": "appearance", "value": "light"})
    before = len(send(review, {"cmd": "dispatched"}).get("actions", []))
    check("info back tap ok", send(review, {"cmd": "tap", "id": "ui.nav-back"}).get("ok") is True)
    time.sleep(0.3)
    acts = send(review, {"cmd": "dispatched"}).get("actions", [])
    check("info back dispatched navBack", len(acts) == before + 1 and "navBack" in acts[-1], str(acts))

    # --- terms, review mode (sheet)
    send(review, {"cmd": "appearance", "value": "light"})
    send(review, {"cmd": "load_fixture", "name": "terms"})
    check("terms review root", wait_for(review, "screen.terms"))
    dis = snap("terms", "disclaimer_body")
    check("terms disclaimer shown", wait_text(review, dis[:60]), texts(review)[:200])
    check("terms review has no accept", not send(review, {"cmd": "value", "id": "terms.accept-terms"}).get("ok"))
    check("terms review back exists", wait_for(review, "ui.nav-back"))
    for mode in ("light", "dark"):
        send(review, {"cmd": "appearance", "value": mode})
        time.sleep(0.4)
        shot(review, f"terms-review-{mode}.png")
    send(review, {"cmd": "appearance", "value": "light"})
    r = send(review, {"cmd": "tap", "id": "ui.nav-back"})
    time.sleep(0.3)
    acts = send(review, {"cmd": "dispatched"}).get("actions", [])
    check("terms back dispatched navBack", r.get("ok") and "navBack" in acts[-1], str(acts))

    # --- window placement never moves a sheet away from its parent
    send(review, {"cmd": "load_fixture", "name": "terms"})
    check("placement: sheet up", wait_for(review, "screen.terms"))
    before_w = send(review, {"cmd": "windows"})
    send(review, {"cmd": "place"})
    time.sleep(0.3)
    w = send(review, {"cmd": "windows"})
    check("placement: place leaves every window frame alone once parked",
          [x["frame"] for x in before_w["windows"]] == [x["frame"] for x in w["windows"]], f"{before_w['windows']} -> {w['windows']}")
    sheets = [x for x in w["windows"] if x["sheet"]]
    # AppKit's own text-input window (TUINSWindow) is never visible; it is
    # not a parent.
    parents = [x for x in w["windows"] if not x["sheet"] and x["visible"]]
    check("placement: sheet still attached to its parent", all(x.get("attached") for x in sheets), str(sheets))
    check("placement: one sheet and one parent", len(sheets) == 1 and len(parents) == 1, str(w))
    if len(sheets) == 1 and len(parents) == 1:
        sf, pf, sc = sheets[0]["frame"], parents[0]["frame"], w["screen"]
        check("placement: sheet stays inside its parent",
              sf["x"] >= pf["x"] - 1 and sf["x"] + sf["w"] <= pf["x"] + pf["w"] + 1
              and sf["y"] >= pf["y"] - 1 and sf["y"] + sf["h"] <= pf["y"] + pf["h"] + 1, f"{sf} in {pf}")
        check("placement: parent parked bottom-right",
              abs(pf["x"] + pf["w"] - (sc["x"] + sc["w"] - 8)) < 2 and abs(pf["y"] - (sc["y"] + 8)) < 2, f"{pf} {sc}")

    # --- registries only hold what is on screen
    send(review, {"cmd": "load_fixture", "name": "info"})
    check("gone: info up", wait_for(review, "screen.info") and wait_text(review, "Version 0.1.0"))
    send(review, {"cmd": "load_fixture", "name": "settings"})
    check("gone: settings up", wait_for(review, "screen.settings"))
    time.sleep(0.5)
    check("gone: screen.info not reported", not send(review, {"cmd": "value", "id": "screen.info"}).get("ok"))
    ids = [e["id"] for e in send(review, {"cmd": "tree"}).get("elements", [])]
    check("gone: tree has no info ids", "screen.info" not in ids and "screen.settings" in ids, str(ids))
    check("gone: info body text not reported", snap("info", "info_body").split("\n\n")[0] not in texts(review)
          and "Version 0.1.0" not in texts(review))
    check("gone: tap on a gone id fails", not send(review, {"cmd": "tap", "id": "screen.info"}).get("ok"))

    # --- terms, accept mode (second instance; the first never saw an accept)
    check("accept root", wait_for(accept, "screen.terms"))
    check("accept heading shown", wait_text(accept, "Before you begin"))
    check("accept disclaimer shown", wait_text(accept, "free software provided"))
    check("accept has no back", not send(accept, {"cmd": "value", "id": "ui.nav-back"}).get("ok"))
    check("accept button exists", wait_for(accept, "terms.accept-terms"))
    for mode in ("light", "dark"):
        send(accept, {"cmd": "appearance", "value": mode})
        time.sleep(0.4)
        shot(accept, f"terms-accept-{mode}.png")
    send(accept, {"cmd": "appearance", "value": "light"})
    check("accept tap ok", send(accept, {"cmd": "tap", "id": "terms.accept-terms"}).get("ok") is True)
    time.sleep(0.3)
    acts = send(accept, {"cmd": "dispatched"}).get("actions", [])
    check("accept dispatched acceptTerms", len(acts) == 1 and "acceptTerms" in acts[0], str(acts))
    other = send(review, {"cmd": "dispatched"}).get("actions", [])
    check("review instance never saw acceptTerms", not any("acceptTerms" in a for a in other))

    # --- the sheet is a real window with a real size
    ping = send(accept, {"cmd": "ping"})
    check("accept instance not active", ping.get("active") is False)
    print("PASS" if not fails else "FAILED: " + ", ".join(fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:4]))

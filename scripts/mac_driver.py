#!/usr/bin/env python3
"""Send one command to a Graffito macOS driver socket and print the JSON reply.

usage: mac_driver.py SOCKET CMD [key=value ...]
       mac_driver.py SOCKET '{"cmd":"ping"}'
Exit status 1 if the reply has "ok": false. Standard library only.
"""
import json
import socket
import sys


def send(path, req, timeout=15.0):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(timeout)
    s.connect(path)
    s.sendall(json.dumps(req).encode() + b"\n")
    buf = b""
    while not buf.endswith(b"\n"):
        chunk = s.recv(65536)
        if not chunk:
            break
        buf += chunk
    s.close()
    return json.loads(buf) if buf else {"ok": False, "error": "no reply"}


def main(argv):
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    path, cmd = argv[1], argv[2]
    if cmd.lstrip().startswith("{"):
        req = json.loads(cmd)
    else:
        req = {"cmd": cmd}
        for kv in argv[3:]:
            k, _, v = kv.partition("=")
            req[k] = v
    reply = send(path, req)
    print(json.dumps(reply, sort_keys=True))
    return 0 if reply.get("ok") else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))

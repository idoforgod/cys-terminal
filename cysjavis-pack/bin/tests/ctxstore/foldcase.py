#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""foldcase.py - the fold's truth cases of the reviewers, as fixtures (unit 20, FIX 2 items C5-C8).

The same shape as codex r1's fold_check.py (~/.cys/state/reviewer-codex/s1-context-check/): a fake lane (fix1_fixture)
with a worker (surface 7) and the head (8), both TODO files, a SESSION_STATE.md without cards, message files written at
given times, ledger rows that carry each file's hash, and one --date fold run in its own process (ctx_driver).
"""
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fix1_fixture as F  # noqa: E402

DATE, D0 = F.DATE, F.D0
DRIVER = os.path.join(HERE, "ctx_driver.py")


def save(p, o):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w") as fh:
        fh.write(json.dumps(o, ensure_ascii=False) + "\n")


def lane(tag):
    f = F.Lane(tag)
    f.live = [{"surface_id": 7, "role": "worker"}, {"surface_id": 8, "role": "master"}]
    save(os.path.join(f.state, "queue-state.json"), [{"surface_id": 7, "role": "worker", "enqueued_at": D0 + 1},
                                                     {"surface_id": 8, "role": "master", "enqueued_at": D0 + 1}])
    for role in ("WORKER", "MASTER"):
        with open(os.path.join(f.pack, "round", role + "_TODO.md"), "w") as fh:
            fh.write("# TODO\n- [ ] Work\n")
    with open(os.path.join(f.pack, "round", "SESSION_STATE.md"), "w") as fh:
        fh.write("# State\n")
    return f


def write(p, text, t):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w") as fh:
        fh.write(text)
    os.utime(p, (t, t))
    return p


def sent(p, t, frm="7", to="8"):
    text = open(p).read()
    return {"origin": "queue", "from": frm, "surface": to, "ts_epoch": t, "chars": len(text), "preview": text[:64],
            "sha256": hashlib.sha256(text.encode()).hexdigest()}


def ledger(f, rows):
    with open(f.ledger, "w") as fh:
        for x in [{"origin": "boot", "ts_epoch": F.EP, "daemon_epoch": F.EP}] + list(rows):
            fh.write(json.dumps(x) + "\n")


def day(f, extra=()):
    d = {"home": f.h, "pid": 4242, "daemon_epoch": F.EP, "ledger": f.ledger, "pack": f.pack, "socket": f.socket, "out": f.out,
         "live": f.live, "seat_dir": "seat"}
    p = os.path.join(f.h, "lane.json")
    save(p, d)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CYS_", "JAVIS_", "AITERM_"))}
    env.update(PYTHONDONTWRITEBYTECODE="1", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
    r = subprocess.run([sys.executable, "-I", "-B", DRIVER, p, "--", "--date", DATE, "--json", "--now", str(D0 + 90000)] + list(extra),
                       capture_output=True, text=True, env=env, timeout=60)
    return r.returncode, r.stdout, r.stderr


def entry(f, role="worker"):
    base = os.path.join(f.out, "seat", role, DATE)
    md = open(base + ".md").read() if os.path.exists(base + ".md") else None
    side = json.load(open(base + ".json")) if os.path.exists(base + ".json") else None
    return md, side

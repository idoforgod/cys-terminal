#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""hookcase.py - run the REAL /bin/sh session-start hook (hooks/inject-work-map.sh) against a fixture pack (unit 20, FIX 2).

The shape of the reviewers' saved cases (codex r1: ~/.cys/state/reviewer-codex/s1-context-check/hooks_check.py): a fixture
pack whose bin/ is a link to this worktree's bin/, a store with one daily entry, and a `cys` stand-in that answers the
seat's role. Each case runs the hook through /bin/sh with a time limit; a run that outlives it is killed (its own group).
"""
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(os.path.dirname(HERE))
HOOK = os.path.join(os.path.dirname(BIN), "hooks", "inject-work-map.sh")
SCR = os.path.join(os.path.expanduser("~"), ".cys", "state", "worker-3", "ctxstore", "scratch")
DAY = "2026-11-22"
STUB = "#!/bin/sh\nif [ \"$1\" = surface-role ]; then printf '%s\\n' \"$TEST_ROLE\"; exit 0; fi\nexit 3\n"


def save(p, x):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(x, ensure_ascii=False) + "\n")


class Case(object):
    def __init__(self, tag, role="worker", entry=True):
        os.makedirs(SCR, exist_ok=True)
        self.root = os.path.realpath(tempfile.mkdtemp(prefix="f2h-%s-" % tag, dir=SCR))
        self.pack = os.path.join(self.root, "pack")
        os.makedirs(os.path.join(self.pack, "round"))
        os.symlink(BIN, os.path.join(self.pack, "bin"))
        self.store = os.path.join(self.pack, "round", "CONTEXT")
        os.makedirs(self.store)
        self.role = role
        self.dir = os.path.join(self.store, "seat", role)
        self.side = os.path.join(self.dir, DAY + ".json")
        self.md = os.path.join(self.dir, DAY + ".md")
        self.data = {"date": DAY, "role": role, "covered": "00:00:00-24:00:00",
                     "counts": {"sent": 2, "sent_with_file": 2, "sent_typed": 0, "received": 1},
                     "units": {"own_act": [{"unit": "EXAMPLE"}], "named_to_it": []}, "orders": [],
                     "state": [{"unit": "EXAMPLE", "kind": "report", "path": "round/report.md", "time": "05:00:00", "gap_s": 68400}],
                     "open": None, "pointers": []}
        if entry:
            save(self.side, self.data)
            with open(self.md, "w") as fh:
                fh.write("# own entry\n")
            save(os.path.join(self.store, "dept", DAY + ".json"), {"entries": []})
        stub = os.path.join(self.root, "cys")
        with open(stub, "w") as fh:
            fh.write(STUB)
        os.chmod(stub, 0o755)
        os.makedirs(os.path.join(self.root, "tmp"))
        self.env = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "LC_ALL")}
        self.env.update(CYS_PACK_DIR=self.pack, CYS_SURFACE_ID="7", CYS_SOCKET=os.path.join(self.root, "test.sock"),
                        CYS_BIN=stub, CYS_ROLE=role, CYS_PY=sys.executable, CYS_NO_AUTOSTART="1", CYS_HOOK_LANE_GUARD="0",
                        TEST_ROLE=role, TMPDIR=os.path.join(self.root, "tmp"), PYTHONDONTWRITEBYTECODE="1")

    def outside(self, name="other-lane"):
        """A folder outside this pack holding a store of ANOTHER lane, whose sidecar names the unit OTHER-LANE."""
        o = os.path.join(self.root, name, "CONTEXT")
        save(os.path.join(o, "seat", self.role, DAY + ".json"), dict(self.data, units={"own_act": [{"unit": "OTHER-LANE"}], "named_to_it": []}))
        with open(os.path.join(o, "seat", self.role, DAY + ".md"), "w") as fh:
            fh.write("# other lane\n")
        save(os.path.join(o, "_intake", "_cursor.jsonl"), {"store_began": 1})
        save(os.path.join(o, "dept", DAY + ".json"), {"entries": [{"role": "OTHER-LANE", "entry": "x"}]})
        return o

    def run(self, limit=8.0):
        p = subprocess.Popen(["/bin/sh", HOOK], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             env=self.env, start_new_session=True)
        t = time.monotonic()
        timeout = False
        try:
            out, err = p.communicate(b'{"source":"startup"}', timeout=limit)
        except subprocess.TimeoutExpired:
            timeout = True
            os.killpg(p.pid, signal.SIGKILL)
            out, err = p.communicate()
        return {"rc": p.returncode, "timeout": timeout, "seconds": time.monotonic() - t,
                "out": out.decode("utf-8", "replace"), "err": err.decode("utf-8", "replace"), "bytes": len(out)}

    def close(self):
        shutil.rmtree(self.root, ignore_errors=True)


def good(r, cap=2048):
    """The codex row's bar: rc 0, a non-empty block within the budget that says WORK MAP, no timeout."""
    return r["rc"] == 0 and 0 < r["bytes"] <= cap and "WORK MAP" in r["out"] and not r["timeout"]

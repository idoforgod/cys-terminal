#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_review_send.py - send a long review request to a reviewer seat WITHOUT typing its body (owner order 2026-11-30, R-10).

WHY. A long text typed into a codex seat arrives as a paste: codex swallows the Enter that comes with it, and a later Enter is
held by the typing guard - the owner had to press Enter by hand. So the body stays in its FILE; the seat gets ONE line (at most
200 characters) naming a request file; the request file names the ack file and the body. Delivery is confirmed ONLY by the ack
file the reviewer writes - never by reading the screen. For codex, gemini and claude reviewer seats.

USAGE
  python3 javis_review_send.py (--to <role> | --surface <ref>) --body <file> [--queued] [--timeout S] [--socket PATH]

FILES (in the lane pack, where a reviewer seat may write): <pack>/round/_reviews/<id>.req.md (written here) and <id>.ack
(written by the reviewer). A direct send is one `cys send` and one `cys send-key Return`; a seat that refuses the direct send
(busy) gets the same line queued. No other key is ever sent.

EXIT  0 sent and acked  ·  1 sent, no ack within --timeout (stated)  ·  2 refused (nothing delivered)
"""
import argparse
import os
import secrets
import shutil
import subprocess
import sys
import time

LINE_MAX = 200
TIMEOUT_S = 180.0
CALL_TIMEOUT_S = 60
RC_ACKED, RC_NOACK, RC_REFUSED = 0, 1, 2


def _run(argv):
    return subprocess.run(argv, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=CALL_TIMEOUT_S)


def _call(run, argv):
    """(result, why): result None = cys did not answer in time (delivery unknown); why = one line for a failure, else ''."""
    try:
        r = run(argv)
    except subprocess.TimeoutExpired:
        return None, "no answer within %d s" % CALL_TIMEOUT_S
    except OSError as e:
        return None, "%s: %s" % (type(e).__name__, e)
    if r.returncode != 0:
        return r, "rc %d: %s" % (r.returncode, " ".join((r.stderr or r.stdout or "").split())[:200])
    return r, ""


def pointer(rid, req):
    return '[review-request %s] Read "%s" and follow it (ack first).' % (rid, req)


def request_text(rid, ack, body):
    return ("REVIEW REQUEST %s\n"
            "1. FIRST, before anything else, create the ack file: %s\n"
            "   (one line, for example: ACK %s). The sender counts this request as delivered only when that file exists.\n"
            "2. Then read the request body and do the review it asks for: %s\n" % (rid, ack, rid, body))


def refused(why):
    print("REFUSED %s" % why)
    return RC_REFUSED


def note(text):
    sys.stderr.write("review-send: %s\n" % text)


def acked(path):
    return os.path.isfile(path) and not os.path.islink(path)


def main(argv=None, run=_run, cys=None):
    ap = argparse.ArgumentParser(description="send a review request as a one-line pointer; confirm by the reviewer's ack file",
                                 allow_abbrev=False)
    who = ap.add_mutually_exclusive_group(required=True)
    who.add_argument("--to", help="reviewer role, e.g. reviewer-codex (one seat; no pattern)")
    who.add_argument("--surface", help="reviewer surface ref, e.g. surface:7")
    ap.add_argument("--body", required=True, help="the request body file (it is never typed)")
    ap.add_argument("--queued", action="store_true", help="the seat is busy: queue the line (the daemon types it when quiet)")
    ap.add_argument("--timeout", type=float, default=TIMEOUT_S, help="seconds to wait for the ack file (default %(default)s)")
    ap.add_argument("--socket", help="cys socket (default: this seat's environment)")
    a = ap.parse_args(argv)

    if a.to is not None and any(c in a.to for c in "*?["):
        return refused("--to %r is a pattern - one request goes to one seat" % a.to)
    body = os.path.abspath(a.body)
    try:
        if not os.path.isfile(body) or os.path.getsize(body) == 0:
            return refused("body %s is not a non-empty file" % body)
        with open(body, "rb") as f:
            f.read(1)
    except OSError as e:
        return refused("body %s cannot be read (%s)" % (body, e))
    cys = cys or os.environ.get("CYS_BIN") or shutil.which("cys")
    if not cys:
        return refused("the cys command was not found (CYS_BIN or PATH)")
    pack = os.path.abspath(os.environ.get("CYS_PACK_DIR") or os.path.expanduser(os.path.join("~", ".cys", "pack")))
    if not os.path.isdir(pack):
        return refused("no pack at %s" % pack)
    reviews = os.path.join(pack, "round", "_reviews")
    rid = "rv-%s-%s" % (time.strftime("%H%M%S"), secrets.token_hex(3))
    req, ack = os.path.join(reviews, rid + ".req.md"), os.path.join(reviews, rid + ".ack")
    line = pointer(rid, req)
    if len(line) > LINE_MAX or any(ord(c) < 32 for c in line):
        return refused("the pointer line would be %d characters (limit %d) or holds a control character: %s"
                       % (len(line), LINE_MAX, reviews))
    try:
        os.makedirs(reviews, exist_ok=True)
        with open(req, "x", encoding="utf-8", newline="\n") as f:
            f.write(request_text(rid, ack, body))
    except OSError as e:
        return refused("the request file cannot be written (%s)" % e)

    base = ["--socket", a.socket] if a.socket else []
    target = ["--to", a.to] if a.to is not None else ["--surface", a.surface]
    send = [cys, "send"] + base + target
    queued, how = a.queued, None
    if not queued:
        r, why = _call(run, send + [line])
        if r is None:
            how = "send unconfirmed (%s); not sent again" % why
        elif r.returncode == 0:
            if "QUEUED" in (r.stdout or ""):
                how = "queued by the daemon"
            else:
                how = "direct"
                _k, why = _call(run, [cys, "send-key"] + base + target + ["Return"])
                if why:
                    note("Return not delivered (%s) - the line may sit in the composer; no other key is sent" % why)
        else:
            note("direct send refused (%s) - queuing the same line" % why)
            queued = True
    if queued:
        r, why = _call(run, send + ["--queued", line])
        if r is not None and r.returncode != 0:
            os.remove(req)
            return refused("cys did not take the line (%s)" % why)
        how = "queued" if r is not None else "queued send unconfirmed (%s)" % why

    start = time.monotonic()
    while True:
        if acked(ack):
            print("ACKED %s after %.1f s (%s) request %s" % (rid, time.monotonic() - start, how, req))
            return RC_ACKED
        if time.monotonic() - start >= a.timeout:
            break
        time.sleep(min(0.5, max(0.05, a.timeout)))
    print("NOACK %s: sent (%s), no ack file %s within %.0f s - the reviewer has not confirmed it; request %s"
          % (rid, how, ack, a.timeout, req))
    return RC_NOACK


if __name__ == "__main__":
    sys.exit(main())

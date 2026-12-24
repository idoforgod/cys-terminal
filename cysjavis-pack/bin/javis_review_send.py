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
(busy) gets the same line queued.

ONE GUARDED RETURN. A codex seat sometimes takes the pointer line but not its Return: the line stays in the
composer and the ack never comes. When no ack
has come after RETRY_AFTER_S, the seat's composer is read ONCE through the daemon (`cys read-screen --composer`); ONE more Return
is sent only when ALL hold: modal is false, human_bytes is 0, before_cursor_empty is present and False or None (None = the
daemon cannot tell; seen on the stuck codex box), the LAST prompt line among the last screen lines is EXACTLY this request's
pointer line (nothing else typed with it), it stands ALONE between two identical full-width rule lines (the input box with
one row - not an echo in the transcript, not a multi-row draft), human_bytes is an integer 0 and before_cursor_empty is
exactly False or None (type-checked), and the ack has still not come after the read. Anything else sends nothing. Residual: a dialog that opens in the milliseconds between
the read and the key is not seen (the daemon offers no state-checked key). No other key is ever sent.

EXIT  0 sent and acked  ·  1 sent, no ack within --timeout (stated)  ·  2 refused (nothing delivered)
"""
import argparse
import json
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
RETRY_AFTER_S = 30.0      # seconds without an ack before the composer is read - ONCE per request
TAIL_LINES = 8            # last non-empty screen lines searched for the composer's prompt line
PROMPT_MARKS = ("\u203a", "\u276f", ">")   # codex, claude, gemini input-line marks; the LAST such line is the composer
BOX_CHARS = set("\u2500\u2501\u2550\u256d\u256e\u256f\u2570\u2502 ")   # the rule line that closes an input box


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


def _box_rule(line):
    t = line.strip()
    return len(t) >= 10 and set(t) <= BOX_CHARS


def stuck_line(run, cys, base, target, rid, line):
    """(stuck, why) - True only when the daemon's composer view shows THIS request's line still waiting in the input."""
    r, why = _call(run, [cys, "read-screen"] + base + target + ["--composer"])
    if r is None or why:
        return False, "composer not read (%s)" % (why or "no answer")
    try:
        j = json.loads(r.stdout or "")
        comp, text = j["composer"], j["text"]
    except (ValueError, KeyError, TypeError) as e:
        return False, "composer answer not readable (%s)" % type(e).__name__
    if not isinstance(comp, dict) or not isinstance(text, str):
        return False, "composer answer has an unexpected shape"
    if comp.get("modal") is not False:
        return False, "a dialog may be open (modal=%r)" % comp.get("modal")
    hb = comp.get("human_bytes")
    if type(hb) is not int or hb != 0:                  # an int zero only (a JSON false is not a count)
        return False, "human bytes in the input or not an integer (%r)" % hb
    if "before_cursor_empty" not in comp or not (comp["before_cursor_empty"] is False or comp["before_cursor_empty"] is None):
        # False = text before the cursor; None = the daemon cannot tell (seen on a stuck codex box); else skip
        return False, "composer state not usable (before_cursor_empty=%r)" % comp.get("before_cursor_empty", "<absent>")
    tail = [ln for ln in text.splitlines() if ln.strip()][-TAIL_LINES:]
    idx = [k for k, ln in enumerate(tail) if ln.lstrip().startswith(PROMPT_MARKS)]
    if not idx:
        return False, "no prompt line in the last %d screen lines" % TAIL_LINES
    k = idx[-1]
    body = tail[k].strip()[1:].strip()
    if body != line:
        return False, "the last prompt line is not exactly this request's pointer"
    # the whole input box must be exactly: rule, this one pointer line, the SAME rule (no other input row, no inner rule)
    if k < 1 or k + 1 >= len(tail):
        return False, "the input box is not fully on screen"
    top, bottom = tail[k - 1].strip(), tail[k + 1].strip()
    if not (_box_rule(top) and _box_rule(bottom) and top == bottom and len(top) >= 40):
        return False, "the pointer line is not alone between two equal full-width rule lines"
    return True, "line still in the composer"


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
    inspected = False
    while True:
        if acked(ack):
            print("ACKED %s after %.1f s (%s) request %s" % (rid, time.monotonic() - start, how, req))
            return RC_ACKED
        if time.monotonic() - start >= a.timeout:
            break
        if not inspected and time.monotonic() - start >= RETRY_AFTER_S:
            inspected = True                      # one read per request, whatever it shows
            stuck, why = stuck_line(run, cys, base, target, rid, line)
            if stuck and acked(ack):
                stuck, why = False, "the ack came during the read"
            elif stuck and time.monotonic() - start >= a.timeout:
                stuck, why = False, "the wait ended during the read"
            if stuck:
                _k, kwhy = _call(run, [cys, "send-key"] + base + target + ["Return"])
                waited = time.monotonic() - start
                how = "%s; one extra Return after %.0f s (%s)%s" % (how, waited, why, (" - NOT delivered: " + kwhy) if kwhy else "")
                note("no ack after %.0f s and the line sat in the composer: one extra Return sent%s"
                     % (waited, (" - not delivered (%s)" % kwhy) if kwhy else ""))
            else:
                note("no ack after %.0f s; no extra Return (%s)" % (time.monotonic() - start, why))
        time.sleep(min(0.5, max(0.05, a.timeout)))
    print("NOACK %s: sent (%s), no ack file %s within %.0f s - the reviewer has not confirmed it; request %s"
          % (rid, how, ack, a.timeout, req))
    return RC_NOACK


if __name__ == "__main__":
    sys.exit(main())

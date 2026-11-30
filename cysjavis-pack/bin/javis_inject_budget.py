#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_inject_budget.py - how big are the rules files a seat starts with? (READ-ONLY)

Primary source (Claude Code docs, memory): "target under 200 lines per CLAUDE.md file. Longer files consume more
context and reduce adherence."

Reports bytes and lines of the four files a seat may be started with - soul.md, the role directive, the memory
index (memory/MEMORY.md) and CLAUDE.md - against a budget, then the largest '## ' sections of every file over
budget, largest first (size only: which section to shorten is the owner's call).
Budget: 200 lines per file - the docs' target for CLAUDE.md, applied to all four by our choice - and, for soul.md,
SOUL_CAP_BYTES, the same cap the SessionStart hook (inject-context.sh SOUL_CAP) warns on.

This tool only reads. It never trims, retires, reorders or rewrites any rules file - those are the owner's text.

  javis_inject_budget.py [--pack P] [--role R] [--claude-md F] [--top N] [--json]
    --pack       lane pack (default $CYS_PACK_DIR, else ~/.cys/pack)
    --role       seat role (default $CYS_ROLE): master, cso, worker*, reviewer*, other -> <ROLE>_DIRECTIVE.md
    --claude-md  CLAUDE.md to measure (default $CLAUDE_CONFIG_DIR/CLAUDE.md, else ~/.claude/CLAUDE.md)
Exit: 0 report printed (also when files are over budget), 2 the pack folder does not exist.
"""
import argparse
import glob
import json
import os
import re
import sys

LINES_BUDGET = 200        # Claude Code docs target for one CLAUDE.md; applied to all four files (ours)
SOUL_CAP_BYTES = 32768    # = inject-context.sh SOUL_CAP (test_inject_budget B4 keeps the two equal)
PRIMARY = ('Claude Code docs: "target under 200 lines per CLAUDE.md file. Longer files consume more context '
           'and reduce adherence."')
_HEAD_RE = re.compile(r"^(#{1,2})\s+(.*?)\s*$")
_FENCE_RE = re.compile(r"^\s*(```|~~~)")


def read(path):
    """bytes of a file, or None when it is absent or unreadable (reported, never hidden)."""
    try:
        with open(path, "rb") as f:
            return f.read()
    except OSError:
        return None


def count_lines(data):
    return data.count(b"\n") + (1 if data and not data.endswith(b"\n") else 0)


def directive_path(pack, role):
    d = os.path.join(pack, "directives")
    r = (role or "").strip().lower()
    if not r:
        return None
    if r == "master":
        name = "MASTER"
    elif r.startswith("cso"):
        name = "CSO"
    elif r.startswith("worker"):
        name = "WORKER"
    elif r.startswith("reviewer"):
        exact = os.path.join(d, "REVIEWER_DIRECTIVE.md")
        if os.path.exists(exact):
            return exact
        found = sorted(glob.glob(os.path.join(d, "REVIEWER*_DIRECTIVE.md")))
        return found[0] if found else exact
    else:
        name = re.sub(r"[^A-Z0-9_]", "_", r.upper())
    return os.path.join(d, name + "_DIRECTIVE.md")


def sections(data):
    """'## ' sections (title, bytes, lines); a section runs to the next '#'/'##' heading outside code fences."""
    out, cur, fenced = [], None, False
    for raw in data.split(b"\n"):
        line = raw.decode("utf-8", "replace").rstrip("\r")
        if _FENCE_RE.match(line):
            fenced = not fenced
        m = None if fenced else _HEAD_RE.match(line)
        if m:
            if cur:
                out.append(cur)
            cur = [m.group(2), 0, 0] if m.group(1) == "##" else None
        if cur is not None:
            cur[1] += len(raw) + 1
            cur[2] += 1
    if cur:
        out.append(cur)
    return [tuple(c) for c in out]


def measure(label, path, top):
    row = {"label": label, "path": path, "state": "absent", "bytes": None, "lines": None,
           "budget": "%d L" % LINES_BUDGET + (", %d B" % SOUL_CAP_BYTES if label == "soul" else ""), "sections": []}
    data = read(path) if path else None
    if data is None:
        return row
    row["bytes"], row["lines"] = len(data), count_lines(data)
    over = row["lines"] > LINES_BUDGET or (label == "soul" and row["bytes"] > SOUL_CAP_BYTES)
    row["state"] = "OVER" if over else "ok"
    if over:
        row["sections"] = sorted(sections(data), key=lambda s: -s[1])[:top]
    return row


def main(argv=None):
    ap = argparse.ArgumentParser(prog="javis_inject_budget.py", description=__doc__.split("\n")[0])
    ap.add_argument("--pack", default=os.environ.get("CYS_PACK_DIR") or os.path.expanduser("~/.cys/pack"))
    ap.add_argument("--role", default=os.environ.get("CYS_ROLE", ""))
    cfg = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude")
    ap.add_argument("--claude-md", default=os.path.join(cfg, "CLAUDE.md"))
    ap.add_argument("--top", type=int, default=5)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    pack = os.path.abspath(os.path.expanduser(a.pack))
    if not os.path.isdir(pack):
        print("no pack folder: %s (give --pack or set CYS_PACK_DIR)" % pack)
        return 2
    rows = [measure("soul", os.path.join(pack, "soul.md"), a.top),
            measure("directive", directive_path(pack, a.role), a.top),
            measure("memory", os.path.join(pack, "memory", "MEMORY.md"), a.top),
            measure("CLAUDE.md", os.path.abspath(os.path.expanduser(a.claude_md)), a.top)]
    over = sum(1 for r in rows if r["state"] == "OVER")
    if a.json:
        print(json.dumps({"pack": pack, "role": a.role, "over_budget": over, "files": rows,
                          "primary": PRIMARY, "read_only": True}, ensure_ascii=False))
        return 0
    print("rules files a seat starts with (pack %s, role %s) - %s" % (pack, a.role or "-", PRIMARY))
    for r in rows:
        print("%-6s %8s B %6s L  budget %-15s %-9s %s" % (
            r["state"], "-" if r["bytes"] is None else r["bytes"], "-" if r["lines"] is None else r["lines"],
            r["budget"], r["label"], r["path"] or "(no role given)"))
        for title, nb, nl in r["sections"]:
            print("  %8d B %6d L  ## %s" % (nb, nl, title))
    print("over budget: %d of %d. This tool only reads: it never trims, retires, reorders or rewrites a rules "
          "file - shortening one is the owner's decision." % (over, len(rows)))
    return 0


if __name__ == "__main__":
    sys.exit(main())

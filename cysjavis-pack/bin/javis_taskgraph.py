#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_taskgraph.py - the task-graph step of work assignment (stage-1 item 22, unit S1-TASKGRAPH).

The owner's order: when the seat that assigns the work (a department head; the CEO seat when it assigns to heads) gives work to
staff, it uses graph engineering to make the flow, the plan and the strategy that bring the best result. This module is the
mechanical half: the head writes the graph (units, seats, what each needs); the tool measures it, prints the plan and refuses a
ticket only on SHAPE. It never writes into the graph file and never judges whether an edge is true.

Graph file v1 - <lane pack>/round/graphs/<work-id>.tg, one line per unit, '#' comments, repo-relative forward-slash paths:
    repo <absolute path of the git work tree>          (needed by branch=; with `base` it names the trees files resolve in)
    base <commit>                                      (needed by branch=)
    forbid <file>,<file>                               (files no unit may change except a node marked integrator)
    node <id> seat=<seat> [new] [open|done] [integrator] [branch=<ref>] [files=a,b] [needs=<id>,..] [context=<id>,..]
         [est=<hours>] [resource=<name>] [order=<owner order id>|order=none] [ruled=<flag>~<other>:<reason>]...
order= names the owner order the unit serves; it never refuses anything (absent = the ticket says "ORDER: not named").
A ruling is PER PAIR: ruled=<type>~<other-node>:<reason> for every flag that has another node (same-file-two-seats,
serial-resource, context-across-seats - the node the context comes from); ruled=forbidden-file~<path>:<reason>; a bare type only
for added-seat-on-bound-work. A reason has at least 10 characters and no spaces. A cycle cannot be ruled.

FILES ARE FILE SETS (FIX 1), never text. A declared entry (files=, forbid, the path of a forbidden-file ruling) is normalised -
NFC, './' and '//' dropped, a trailing '/' read as '<dir>/*' - or refused as a shape error of its line ('..', an absolute path,
a backslash, nothing left; a path through a symbolic link of the trees). It then becomes the set of files it covers in the
trees at `base`, at every measured branch tip and at their merge-bases (a literal: that file or every file below that folder;
a pattern: every file - or folder - it matches; `*` crosses '/'). An entry that covers NO file there is PLANNED and stays a
pattern: it collides with an entry of the other side when one path could be named by both - two patterns: a path both match
(decided exactly: a witness path is built and checked again with fnmatch on both; a failed check is an operational error,
never a pass); a literal and a pattern: the pattern matches the literal or a folder above it; two literals: equal, or one a
folder above the other. A planned literal names ONE file - a planned folder is written with a trailing '/'; a pattern is
never probed as a folder (with '*' crossing '/', that would make 'd/*.md' collide with 'd/x.txt'). A measured branch contributes
every path of `git diff -M --name-status` from its merge-base - for a rename BOTH ends. Case is folded when the volume of `repo`
ignores case, or when the graph names no repo (the careful side).

Checks (decide nothing; a flag is information until a ticket for ITS node is asked for):
    same-file-two-seats   two open nodes on different seats touch one file and no needs-path orders them: a shared file,
                          a file against a folder of the same name, a planned entry that could be the other's file, or a file
                          added into a folder the other branch renamed away. Both measured: a file with the same content at
                          both tips, deleted at both, or moved the same way by both is a carried copy - cleared
    cycle                 a cycle in needs edges: one flag per cycle, on the nodes ON it (a node that waits on a cycle is not)
    context-across-seats  a context edge whose ends are on different seats
    added-seat-on-bound-work  a `new` seat given a context edge or a needs edge to an open node on another seat
    forbidden-file        an open non-integrator node touching a forbid file (the same file sets)
    serial-resource       two open, unordered nodes on different seats name the same resource=
Plus, never a flag: the longest chain over needs edges AND each seat's own order, waves, each seat's order (over every node no
cycle blocks), and an UNCHECKED line for every open node with no files and no branch (a node on the seat named `head` is a
decision, not a file change, and is not listed). A '#' starts a comment anywhere on a line, so a path or a reason cannot hold one.

WHAT STOPS A TICKET (a CLOSED list - ShapeError): a missing graph file (a relative --graph path is not looked for), a missing
node, a parse error of a line (the refused spellings above among them), an unknown token, a duplicate node id, an edge to a
missing node, a cycle that contains this node, branch= without repo, a ref git VERIFIABLY reports absent (rev-parse --verify:
exit 1 and nothing printed), an unruled flag on this node. EVERYTHING ELSE is operational (OperationalError or any exception:
no permission, not UTF-8, a repo folder not there, no merge-base, any other git failure, a time-out of 30 s on every git call):
the ticket goes out with "GRAPH CHECK DID NOT RUN: <error>" and the CALLER (javis_orchestra.py) writes the one ledger row.

CLI:  check <graph> [--node <id>]            prints the table, writes <work-id>.plan.txt beside the graph
                                             rc 0 / 1 unruled flags / 2 shape error / 3 did not run (operational)
      recheck <graph> --node <id> --branch <ref>   the same check with the node's files measured from <ref>; new flags are lines
                                             for the head (rc 0), never a refusal
"""
import collections
import fnmatch
import itertools
import os
import re
import shlex
import subprocess
import sys
sys.dont_write_bytecode = True  # SEAL-1 layer 4: no __pycache__ from the sibling import below, whatever the caller's env
import unicodedata

_BIN_DIR =os.path.dirname(os.path.abspath(__file__))
if _BIN_DIR not in sys.path:
    sys.path.insert(0, _BIN_DIR)
import javis_safe_io  # noqa: E402 - the checked write of the plan file (integration-0.15.2 SAFEIO)

FLAG_TYPES = ("same-file-two-seats", "context-across-seats", "added-seat-on-bound-work", "forbidden-file", "serial-resource",
              "cycle")
PAIR_TYPES = ("same-file-two-seats", "context-across-seats", "serial-resource")
ID_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*\Z")
ORDER_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._:-]*\Z")
GLOB_RE = re.compile(r"[*?\[]")
MIN_REASON = 10
GIT_TIMEOUT = 30
FORBID_KEY = "forbidden-file~"


class ShapeError(Exception):
    """The graph (or how it was named) is not well formed - one of the CLOSED list; a deterministic verdict."""


class OperationalError(Exception):
    """The check could not run (a folder not there, git failed, no merge-base): never a verdict on the graph."""


# ---------------------------------------------------------------- canonical paths
def canon_path(raw, where):
    """A declared entry -> its canonical text (NFC; './', '//' and '/./' dropped; a trailing '/' = '<dir>/*').
    '..', an absolute path, a backslash or nothing left are refused as a shape error of the line."""
    s = unicodedata.normalize("NFC", raw)
    bad = None
    if s.startswith("/") or re.match(r"[A-Za-z]:", s):
        bad = "an absolute path"
    elif "\\" in s:
        bad = "a backslash (use '/')"
    elif ".." in s.split("/"):
        bad = "a '..' segment"
    parts = [p for p in s.split("/") if p not in ("", ".")]
    if bad is None and not parts:
        bad = "nothing is left after normalising"
    if bad:
        raise ShapeError("%s%s - %s; give a path relative to the repository root" % (where, raw, bad))
    out = "/".join(parts)
    if s.endswith("/") and not out.endswith("*"):
        out += "/*"
    return out


def _ancestors_of(p):
    parts = p.split("/")
    return ["/".join(parts[:i]) for i in range(1, len(parts))]


def _same(s):
    return s


def _folder(repo):
    """str.casefold when the volume of `repo` ignores case (probed: the folder's name with its case swapped names the same
    folder), or when the graph names no repo; else no folding."""
    if not repo:
        return str.casefold
    p = os.path.abspath(repo)
    while True:
        head, tail = os.path.split(p)
        if not tail or head == p:
            return str.casefold                      # no letter to probe with: the careful side
        if tail.swapcase() != tail:
            try:
                return str.casefold if os.path.samefile(p, os.path.join(head, tail.swapcase())) else _same
            except FileNotFoundError:
                return _same
        p = head


# ---------------------------------------------------------------- patterns, compared exactly
def _glob_tokens(p):
    """fnmatch's own reading of a pattern: '*' and single-character tokens (a literal, '?', or a whole [...] class -
    its members are asked of fnmatch itself, so the class rules are Python's)."""
    toks, i, n = [], 0, len(p)
    while i < n:
        c = p[i]
        if c == "*":
            if not toks or toks[-1] != "*":
                toks.append("*")
            i += 1
        elif c == "[":
            j = i + 1
            if j < n and p[j] == "!":
                j += 1
            if j < n and p[j] == "]":
                j += 1
            while j < n and p[j] != "]":
                j += 1
            if j >= n:
                toks.append("[")                     # no closing ']': fnmatch reads a literal '['
                i += 1
            else:
                toks.append(p[i:j + 1])
                i = j + 1
        else:
            toks.append(c)
            i += 1
    return toks


def _one_char(t1, t2):
    """A character both single-character tokens accept, or None. The candidates are complete for unions of ranges: every
    character the tokens name, one below and one above each, NUL and a few plain ones."""
    pool = set("a0_.-Z/")
    pool.add("\x00")
    for t in (t1, t2):
        for ch in t:
            o = ord(ch)
            for x in (o - 1, o, o + 1):
                if 0 <= x < 0x110000:
                    pool.add(chr(x))
    for c in sorted(pool):
        if fnmatch.fnmatchcase(c, t1) and fnmatch.fnmatchcase(c, t2):
            return c
    return None


def _witness(p, q):
    """A path both patterns match, or None. Breadth-first over (position in p, position in q); the result is checked again
    with fnmatch on both - a failed check is an OperationalError, never a pass."""
    tp, tq = _glob_tokens(p), _glob_tokens(q)
    goal = (len(tp), len(tq))
    prev = {(0, 0): None}
    queue = collections.deque([(0, 0)])
    while queue and goal not in prev:
        i, j = queue.popleft()
        a = tp[i] if i < len(tp) else None
        b = tq[j] if j < len(tq) else None
        moves = []
        if a == "*":
            moves.append(((i + 1, j), ""))
        if b == "*":
            moves.append(((i, j + 1), ""))
        if a == "*" and b not in (None, "*"):
            moves.append(((i, j + 1), _one_char(b, b)))
        if b == "*" and a not in (None, "*"):
            moves.append(((i + 1, j), _one_char(a, a)))
        if a not in (None, "*") and b not in (None, "*"):
            moves.append(((i + 1, j + 1), _one_char(a, b)))
        for st, c in moves:
            if c is not None and st not in prev:
                prev[st] = ((i, j), c)
                queue.append(st)
    if goal not in prev:
        return None
    out, st = [], goal
    while prev[st] is not None:
        st, c = prev[st]
        out.append(c)
    w = "".join(reversed(out))
    if not (fnmatch.fnmatchcase(w, p) and fnmatch.fnmatchcase(w, q)):
        raise OperationalError("pattern compare: the built path %r does not match both %r and %r" % (w, p, q))
    return w


def _could_share(p, e):
    """Could one path be named by both entries? Two literals: equal, or one is a folder above the other (a file and a
    folder of one name cannot both exist). A literal and a pattern: the pattern matches the literal or a folder above it.
    Two patterns: a path both match (the witness). A planned literal names ONE file - a planned folder is written with a
    trailing '/' ('<dir>/*'); a pattern is never probed as a folder (with '*' crossing '/', that would make 'd/*.md'
    collide with every 'd/x.txt')."""
    lit_p, lit_e = not GLOB_RE.search(p), not GLOB_RE.search(e)
    if lit_p and lit_e:
        return p == e or e.startswith(p + "/") or p.startswith(e + "/")
    if lit_p:
        return _covers(e, p)
    if lit_e:
        return _covers(p, e)
    return _witness(p, e) is not None


def _covers(p, f):
    """Does entry p cover the path f (f itself, or a folder above it)?"""
    return any(fnmatch.fnmatchcase(x, p) for x in [f] + _ancestors_of(f))


def _hits_existing(p, f):
    """A planned entry p against an existing file f: p covers f, or f is a FILE where the planned literal p needs a folder."""
    return _covers(p, f) or (not GLOB_RE.search(p) and f in _ancestors_of(p))


# ---------------------------------------------------------------- parse
def parse_text(text, source="<graph>"):
    """Parse graph text. Returns a dict: path, repo, base, forbid, nodes (OrderedDict id -> node dict)."""
    g = {"path": source, "repo": None, "base": None, "forbid": [], "nodes": collections.OrderedDict()}
    for n, raw in enumerate(text.splitlines(), 1):
        line = raw.split("#", 1)[0].replace("\r", "").strip()
        if not line:
            continue
        tok = line.split()
        head = tok[0]
        if head in ("repo", "base"):
            if len(tok) != 2:
                raise ShapeError("line %d: '%s' takes exactly one value" % (n, head))
            if g[head] is not None:
                raise ShapeError("line %d: a second '%s' line" % (n, head))
            if head == "base" and tok[1].startswith("-"):
                raise ShapeError("line %d: base %r - a ref cannot start with '-'" % (n, tok[1]))
            g[head] = tok[1]
            continue
        if head == "forbid":
            if len(tok) != 2:
                raise ShapeError("line %d: 'forbid' takes one comma list" % n)
            g["forbid"].extend(canon_path(x, "line %d: forbid " % n) for x in tok[1].split(",") if x)
            continue
        if head != "node" or len(tok) < 2:
            raise ShapeError("line %d: not a repo / base / forbid / node line: %s" % (n, raw.strip()))
        nid = tok[1]
        if not ID_RE.match(nid):
            raise ShapeError("line %d: node id %r - letters, digits, '.', '_', '-' only" % (n, nid))
        if nid in g["nodes"]:
            raise ShapeError("line %d: node %s is defined twice" % (n, nid))
        d = {"id": nid, "line": n, "new": False, "integrator": False, "state": "open", "files": [], "needs": [],
             "context": [], "est": 1.0, "ruled": collections.OrderedDict()}
        for t in tok[2:]:
            if t == "new":
                d["new"] = True
            elif t == "integrator":
                d["integrator"] = True
            elif t in ("open", "done"):
                d["state"] = t
            elif "=" in t:
                k, v = t.split("=", 1)
                if k == "files":
                    for x in v.split(","):
                        c = canon_path(x, "line %d: files=" % n) if x else None
                        if c and c not in d["files"]:
                            d["files"].append(c)
                elif k in ("needs", "context"):
                    d[k] = [x for x in v.split(",") if x]
                elif k == "est":
                    try:
                        d["est"] = float(v)
                    except ValueError:
                        raise ShapeError("line %d: est=%r is not a number" % (n, v))
                    if d["est"] < 0:
                        raise ShapeError("line %d: est must not be negative" % n)
                elif k in ("seat", "branch", "resource"):
                    if not v:
                        raise ShapeError("line %d: %s= is empty" % (n, k))
                    if k == "branch" and v.startswith("-"):
                        raise ShapeError("line %d: branch=%r - a ref cannot start with '-'" % (n, v))
                    d[k] = v
                elif k == "order":
                    if not ORDER_RE.match(v):
                        raise ShapeError("line %d: order=%r - an owner order id or 'none'" % (n, v))
                    d["order"] = v
                elif k == "ruled":
                    key, reason = _parse_ruling(v, n)
                    d["ruled"][key] = reason
                else:
                    raise ShapeError("line %d: unknown field %r" % (n, k))
            else:
                raise ShapeError("line %d: unknown token %r" % (n, t))
        if "seat" not in d:
            raise ShapeError("line %d: node %s has no seat=" % (n, nid))
        g["nodes"][nid] = d
    nodes = g["nodes"]
    for d in nodes.values():
        for e in d["needs"] + d["context"]:
            if e not in nodes:
                raise ShapeError("node %s: edge to unknown node %s" % (d["id"], e))
            if e == d["id"]:
                raise ShapeError("node %s: an edge to itself" % d["id"])
        for key in d["ruled"]:
            typ, _, other = key.partition("~")
            if typ in PAIR_TYPES and other not in nodes:
                raise ShapeError("node %s: ruled=%s names an unknown node" % (d["id"], key))
        if d.get("branch") and not (g["repo"] and g["base"]):
            raise ShapeError("node %s: branch= needs a 'repo' and a 'base' line (no guess from the working directory)" % d["id"])
    if g["repo"] is not None and not os.path.isabs(g["repo"]):
        raise ShapeError("repo %r must be an absolute path" % g["repo"])
    return g


def _parse_ruling(v, n):
    key, sep, reason = v.partition(":")
    if not sep:
        raise ShapeError("line %d: ruled=%s has no ':<reason>'" % (n, v))
    if len(reason) < MIN_REASON:
        raise ShapeError("line %d: ruled=%s - the reason must have at least %d characters" % (n, key, MIN_REASON))
    typ, tilde, other = key.partition("~")
    if typ == "cycle":
        raise ShapeError("line %d: a cycle cannot be ruled - break it" % n)
    if typ not in FLAG_TYPES:
        raise ShapeError("line %d: ruled=%s - unknown flag type %r" % (n, key, typ))
    if typ in PAIR_TYPES and not (tilde and other):
        raise ShapeError("line %d: ruled=%s - this flag is ruled per pair: ruled=%s~<other-node>:<reason>" % (n, key, typ))
    if typ == "forbidden-file":
        if not (tilde and other):
            raise ShapeError("line %d: ruled=%s - name the file: ruled=forbidden-file~<path>:<reason>" % (n, key))
        key = FORBID_KEY + canon_path(other, "line %d: ruled=forbidden-file~" % n)
    if typ == "added-seat-on-bound-work" and tilde:
        raise ShapeError("line %d: ruled=%s - this flag has no other node: ruled=%s:<reason>" % (n, key, typ))
    return key, reason


def load(path):
    """Read and parse. A missing file is a shape error; any other read or decoding failure is operational (it propagates)."""
    try:
        with open(path, "rb") as f:
            data = f.read()
    except FileNotFoundError:
        raise ShapeError("graph file not found: %s" % path)
    return parse_text(data.decode("utf-8-sig"), path)


def resolve_graph_path(arg, pack_dir):
    """A work id -> <pack>/round/graphs/<id>.tg; an absolute path as given. A relative path is not looked for (no cwd
    guess) - for the closed list it is a graph file that is not found."""
    if os.path.isabs(arg):
        return arg
    if ID_RE.match(arg):
        return os.path.join(pack_dir, "round", "graphs", arg + ".tg")
    raise ShapeError("--graph %r: give a work id (file under <pack>/round/graphs/) or an absolute path" % arg)


# ---------------------------------------------------------------- git (read-only, every call bounded)
def _git(repo, *args):
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0")
    r = subprocess.run(["git", "-C", repo] + list(args), capture_output=True, encoding="utf-8", env=env,
                       timeout=GIT_TIMEOUT)
    return r.returncode, r.stdout, r.stderr


def _commit(repo, ref, what):
    """The commit id of ref. Absent = exit 1 with nothing printed (a shape verdict); anything else failing is operational."""
    rc, out, err = _git(repo, "rev-parse", "--verify", "--quiet", ref + "^{commit}")
    oid = out.strip()
    if rc == 0 and oid:
        return oid
    if rc == 1 and not oid and not err.strip():
        raise ShapeError("%s: git reports %s absent in %s (rev-parse --verify: exit 1, nothing printed)" % (what, ref, repo))
    raise OperationalError("%s: git rev-parse --verify %s: exit %d: %s" % (what, ref, rc, (err.strip() or oid or "-")[:300]))


def _tree(repo, commit, cache):
    if commit not in cache:
        rc, out, err = _git(repo, "ls-tree", "-r", "-z", "--full-tree", commit)
        if rc != 0:
            raise OperationalError("git ls-tree %s: exit %d: %s" % (commit[:12], rc, err.strip()[:300]))
        m = {}
        for ent in out.split("\0"):
            if "\t" in ent:
                meta, path = ent.split("\t", 1)
                mode, _kind, obj = meta.split()
                m[unicodedata.normalize("NFC", path)] = (mode, obj)
        cache[commit] = m
    return cache[commit]


def _changes(repo, nid, ref, base_c):
    """(tip, merge-base, records) of a branch: `git diff -M --name-status -z` from its merge-base with base. A record is
    (status letter, path) or (status letter, source, destination) for a rename or copy."""
    tip = _commit(repo, ref, "node %s: branch=%s" % (nid, ref))
    rc, mb, err = _git(repo, "merge-base", base_c, tip)
    mb = mb.strip()
    if rc != 0 or not mb:
        raise OperationalError("node %s: no merge-base of branch %s and base (git exit %d%s)"
                               % (nid, ref, rc, (": " + err.strip()[:200]) if err.strip() else ""))
    rc, out, err = _git(repo, "diff", "--no-ext-diff", "-M", "--name-status", "-z", mb, tip)
    if rc != 0:
        raise OperationalError("node %s: git diff: exit %d: %s" % (nid, rc, err.strip()[:300]))
    tok, recs, i = out.split("\0"), [], 0
    nfc = lambda s: unicodedata.normalize("NFC", s)
    while i < len(tok) and tok[i]:
        st = tok[i]
        if st[:1] in ("R", "C"):
            recs.append((st[0], nfc(tok[i + 1]), nfc(tok[i + 2])))
            i += 3
        else:
            recs.append((st[0], nfc(tok[i + 1])))
            i += 2
    return tip, mb, recs


# ---------------------------------------------------------------- analysis
def _sides_overlap(s1, s2):
    """Files two touch sets share: (shared existing files, other items). A side = (existing files, declared entries,
    planned entries, folders above its files). Other items: a file against a folder of the same name; a planned entry of one
    side that could be a file of the other (the item is the planned entry)."""
    c1, d1, p1, a1 = s1
    c2, d2, p2, a2 = s2
    common = c1 & c2
    other = (c1 & a2) | (c2 & a1)
    for pl, dl, cl in ((p1, d2, c2), (p2, d1, c1)):
        for p in pl:
            if any(_could_share(p, e) for e in dl) or any(_hits_existing(p, f) for f in cl):
                other.add(p)
    return common, other


def _forbid_items(sn, sf):
    """Files of a node's side that a forbid side names: shared existing files, a planned entry of the node that a forbid
    entry could name (the node's entry), a planned forbid entry that an existing-file entry of the node could name (the
    forbid entry)."""
    cn, dn, pn, an_ = sn
    cf, df, pf, af = sf
    items = (cn & cf) | (cn & af) | (cf & an_)
    for p in pn:
        if any(_could_share(p, e) for e in df) or any(_hits_existing(p, f) for f in cf):
            items.add(p)
    resolved = [e for e in dn if e not in pn]
    for p in pf:
        if any(_could_share(p, e) for e in resolved) or any(_hits_existing(p, f) for f in cn):
            items.add(p)
    return items


def analyze(g, override=None):
    """Measure the graph. override = (node id, ref): measure that node from ref instead of (or as well as) its branch=."""
    nodes = g["nodes"]
    ids = list(nodes)
    repo = g["repo"]
    refs = []
    for d in nodes.values():
        ref = override[1] if override and override[0] == d["id"] else d.get("branch")
        if ref:
            refs.append((d["id"], ref))
    trees, commits, base_c = {}, [], None
    if repo:
        if not os.path.isdir(repo):
            raise OperationalError("repo folder not found: %s" % repo)
        if g["base"]:
            base_c = _commit(repo, g["base"], "base")
            commits.append(base_c)
    if refs and base_c is None:
        raise ShapeError("measuring a branch needs a 'repo' and a 'base' line")
    changes = {}
    for nid, ref in refs:
        changes[nid] = _changes(repo, nid, ref, base_c)
        commits += [changes[nid][1], changes[nid][0]]
    fold = _folder(repo)
    disp = {}

    def F(p):
        k = fold(p)
        disp.setdefault(k, p)
        return k

    U, links, tree_f = set(), set(), {}
    for c in commits:
        if c in tree_f:
            continue
        tf = {}
        for p, v in _tree(repo, c, trees).items():
            k = F(p)
            tf[k] = v
            U.add(k)
            if v[0] == "120000":
                links.add(k)
        tree_f[c] = tf
    dir_files = collections.defaultdict(set)
    for u in U:
        for a in _ancestors_of(u):
            dir_files[a].add(u)

    def cover(e):
        if not GLOB_RE.search(e):
            s = set(dir_files.get(e, ()))
            if e in U:
                s.add(e)
            return s
        rx = re.compile(fnmatch.translate(e))
        s = set(u for u in U if rx.match(u))
        for dname, fs in dir_files.items():
            if rx.match(dname):
                s |= fs
        return s

    def side(entries, where, extra=()):
        conc, decl, plan = set(extra), [], []
        for e in entries:
            k = F(e)
            for a in _ancestors_of(k):
                if a in links:
                    raise ShapeError("%s%s passes through the symbolic link %s of the repository - name the real path"
                                     % (where, e, disp[a]))
            decl.append(k)
            s = cover(k)
            if s:
                conc |= s
            else:
                plan.append(k)
        anc = set(a for f in conc for a in _ancestors_of(f))
        return conc, decl, plan, anc

    sides, renames, added, gone_dirs, measured = {}, {}, {}, {}, {}
    for d in nodes.values():
        nid = d["id"]
        extra = set()
        if nid in changes:
            tip, mb, recs = changes[nid]
            ren, add = {}, set()
            for r in recs:
                if r[0] in ("R", "C"):
                    s_, t_ = F(r[1]), F(r[2])
                    extra |= {s_, t_}
                    add.add(t_)
                    if r[0] == "R":
                        ren[s_] = t_
                else:
                    p = F(r[1])
                    extra.add(p)
                    if r[0] == "A":
                        add.add(p)
            tip_dirs = set(a for p in tree_f[tip] for a in _ancestors_of(p))
            renames[nid], added[nid] = ren, add
            gone_dirs[nid] = set(a for s_ in ren for a in _ancestors_of(s_) if a not in tip_dirs)
            measured[nid] = (tip, set(disp[x] for x in extra))
        sides[nid] = side(d["files"], "node %s: files=" % nid, extra)
    fside = side(g["forbid"], "forbid ")

    def carried(f, a, b):
        ta, tb = tree_f[changes[a][0]], tree_f[changes[b][0]]
        va, vb = ta.get(f), tb.get(f)
        if va is not None:
            return va == vb
        if vb is not None:
            return False
        ra, rb = renames[a].get(f), renames[b].get(f)
        if ra is None and rb is None:
            return True                                      # deleted at both
        return ra is not None and ra == rb and ta.get(ra) == tb.get(rb)   # moved the same way by both

    succ = collections.defaultdict(list)
    for d in nodes.values():
        for p in d["needs"]:
            succ[p].append(d["id"])
    reach_cache = {}

    def reach(x):
        if x not in reach_cache:
            seen, stack = set(), [x]
            while stack:
                for s in succ[stack.pop()]:
                    if s not in seen:
                        seen.add(s)
                        stack.append(s)
            reach_cache[x] = seen
        return reach_cache[x]

    def ordered(a, b):
        return b in reach(a) or a in reach(b)

    rows, flags = [], []
    shared, carried_set = set(), set()
    pairs = 0
    for a, b in itertools.combinations(ids, 2):
        A, B = nodes[a], nodes[b]
        if A["state"] == "done" or B["state"] == "done":
            continue
        common, other = _sides_overlap(sides[a], sides[b])
        if a in changes and b in changes:
            for x, y in ((a, b), (b, a)):
                other |= set(p for p in added[y] if any(anc in gone_dirs[x] for anc in _ancestors_of(p)))
        if not (common or other):
            continue
        shared |= set(disp[f] for f in common | other)
        if a in changes and b in changes:
            same = set(f for f in common if carried(f, a, b))
            if same:
                rows.append("F-COPY %s~%s: %d shared file(s) identical, deleted or moved the same way at both tips "
                            "(carried copy, not a collision)" % (a, b, len(same)))
                carried_set |= set(disp[f] for f in same)
            common = common - same
        hits = common | other
        if not hits:
            continue
        pairs += 1
        shown = sorted(disp[f] for f in hits)
        rows.append("F %s~%s: %d file(s): %s%s" % (a, b, len(hits), ", ".join(shown[:4]), " ..." if len(hits) > 4 else ""))
        if A["seat"] == B["seat"]:
            continue
        if ordered(a, b):
            rows.append("F-ORDERED %s~%s: a needs-path orders them - serial, not a collision" % (a, b))
            continue
        flags.append(_flag("same-file-two-seats", [a, b], {a: "same-file-two-seats~" + b, b: "same-file-two-seats~" + a},
                           "%s(%s) ~ %s(%s): %d file(s): %s%s - one owner per file, or ROWS NEEDED"
                           % (a, A["seat"], b, B["seat"], len(hits), ", ".join(shown[:4]), " ..." if len(hits) > 4 else ""),
                           files=shown))
    # cycles (per cycle, on the nodes ON it), then levels, waves and seat order over every node no cycle blocks
    indeg = {i: len(nodes[i]["needs"]) for i in ids}
    q = [i for i in ids if indeg[i] == 0]
    order, level = [], {i: 0 for i in q}
    while q:
        i = q.pop(0)
        order.append(i)
        for s in succ[i]:
            level[s] = max(level.get(s, 0), level[i] + 1)
            indeg[s] -= 1
            if indeg[s] == 0:
                q.append(s)
    done_order = set(order)
    in_cycle, groups = set(), []
    for i in ids:
        if i in reach(i) and i not in in_cycle:
            grp = [j for j in ids if j in reach(i) and i in reach(j)]
            in_cycle |= set(grp)
            groups.append(grp)
    waiting = [i for i in ids if i not in done_order and i not in in_cycle]
    for grp in groups:
        flags.append(_flag("cycle", grp, {i: None for i in grp}, "among: %s" % ", ".join(grp)))
    wv = collections.defaultdict(list)
    for i in order:
        wv[level[i]].append(i)
    waves = [wv[k] for k in sorted(wv)]
    seat_order = collections.OrderedDict()
    for d in nodes.values():
        if d["state"] == "open" and d["id"] in done_order:
            seat_order.setdefault(d["seat"], []).append(d["id"])
    for s in seat_order:
        seat_order[s].sort(key=lambda i: (level[i], nodes[i]["line"]))
    weight = {i: (nodes[i]["est"] if nodes[i]["state"] == "open" else 0.0) for i in order}
    prev = collections.defaultdict(list)
    for i in order:
        prev[i].extend(nodes[i]["needs"])
    chain_needs = _longest(order, prev, weight)
    for s, seq in seat_order.items():
        for x, y in zip(seq, seq[1:]):
            prev[y].append(x)
    chain = _longest(sorted(order, key=lambda i: (level[i], nodes[i]["line"])), prev, weight)
    # seat checks
    for d in nodes.values():
        for c in d["context"]:
            if nodes[c]["seat"] != d["seat"]:
                flags.append(_flag("context-across-seats", [d["id"]], {d["id"]: "context-across-seats~" + c},
                                   "%s(%s) needs the context of %s(%s) - same seat" % (d["id"], d["seat"], c, nodes[c]["seat"])))
        if d["new"] and d["state"] == "open":
            why = (["context of %s" % c for c in d["context"] if nodes[c]["seat"] != d["seat"]]
                   + ["result of open %s" % p for p in d["needs"] if nodes[p]["state"] == "open" and nodes[p]["seat"] != d["seat"]])
            if why:
                flags.append(_flag("added-seat-on-bound-work", [d["id"]], {d["id"]: "added-seat-on-bound-work"},
                                   "%s(%s, new): %s" % (d["id"], d["seat"], "; ".join(why))))
    for d in nodes.values():
        if d["state"] == "open" and not d["integrator"] and g["forbid"]:
            bad = sorted(disp[f] for f in _forbid_items(sides[d["id"]], fside))
            if bad:
                flags.append(_flag("forbidden-file", [d["id"]], {d["id"]: [FORBID_KEY + f for f in bad]},
                                   "%s(%s): %d file(s): %s - ROWS NEEDED for the integrator"
                                   % (d["id"], d["seat"], len(bad), ", ".join(bad[:3])), files=bad))
    for a, b in itertools.combinations(ids, 2):
        A, B = nodes[a], nodes[b]
        if (A.get("resource") and A.get("resource") == B.get("resource") and A["state"] == B["state"] == "open"
                and A["seat"] != B["seat"] and not ordered(a, b)):
            flags.append(_flag("serial-resource", [a, b], {a: "serial-resource~" + b, b: "serial-resource~" + a},
                               "%s: %s(%s) and %s(%s) can run at once" % (A["resource"], a, A["seat"], b, B["seat"])))
    unchecked = [d["id"] for d in nodes.values()
                 if d["state"] == "open" and not sides[d["id"]][0] and not sides[d["id"]][1] and d["seat"] != "head"]
    # rulings (a forbidden-file key compares its path folded)

    def kf(key):
        return FORBID_KEY + fold(key[len(FORBID_KEY):]) if key.startswith(FORBID_KEY) else key

    for f in flags:
        f["ruled"] = _ruling_of(f, nodes, kf)
    used = set()
    for f in flags:
        for nid, key in f["keys"].items():
            for k in (key if isinstance(key, list) else [key]):
                if k:
                    used.add((nid, kf(k)))
    unused = [(d["id"], k) for d in nodes.values() for k in d["ruled"] if (d["id"], kf(k)) not in used]
    return {"graph": g, "rows": rows, "flags": flags, "pairs": pairs, "shared": shared, "carried": carried_set,
            "measured": measured, "waves": waves, "chain": chain, "chain_needs": chain_needs, "seat_order": seat_order,
            "unchecked": unchecked, "unused_rulings": unused, "level": level, "in_cycle": sorted(in_cycle, key=ids.index),
            "waiting": waiting}


def _flag(typ, nodes_on, keys, text, files=None):
    return {"type": typ, "on": list(nodes_on), "keys": keys, "text": text, "files": files or []}


def _ruling_of(f, nodes, kf=lambda k: k):
    """None if unruled; else the reason(s). A pair flag is ruled when EITHER end carries ruled=<type>~<the other end>."""
    typ = f["type"]
    if typ == "cycle":
        return None
    if typ == "forbidden-file":
        nid = f["on"][0]
        have = dict((kf(k), v) for k, v in nodes[nid]["ruled"].items())
        reasons = [have.get(kf(k)) for k in f["keys"][nid]]
        return None if any(r is None for r in reasons) else "; ".join(reasons)
    for nid, key in f["keys"].items():
        r = nodes[nid]["ruled"].get(key)
        if r is not None:
            return r
    return None


def _longest(order, prev, weight):
    best = {}
    for i in order:
        cands = [best[p] for p in prev[i] if p in best]
        m = max(cands, key=lambda x: x[0]) if cands else (0.0, [])
        best[i] = (m[0] + weight[i], m[1] + [i])
    return max(best.values(), key=lambda x: (x[0], -len(x[1]))) if best else (0.0, [])


# ---------------------------------------------------------------- output
def flags_on(an, nid):
    return [f for f in an["flags"] if nid in f["on"]]


def summary_line(an):
    g = an["graph"]
    nodes = g["nodes"].values()
    return ("# %s: nodes %d, needs-edges %d, context-edges %d, same-file pairs %d, branch-measured %d, shared files %d "
            "(carried copies %d)" % (g["path"], len(g["nodes"]), sum(len(d["needs"]) for d in nodes),
                                     sum(len(d["context"]) for d in nodes), an["pairs"], len(an["measured"]),
                                     len(an["shared"]), len(an["carried"])))


def table_lines(an):
    g, out = an["graph"], [summary_line(an)]
    out.extend(an["rows"])
    out.append("CHAIN longest = %g h (needs edges and each seat's order): %s" % (an["chain"][0], " -> ".join(an["chain"][1])))
    out.append("CHAIN needs only = %g h: %s" % (an["chain_needs"][0], " -> ".join(an["chain_needs"][1])))
    for w, ids in enumerate(an["waves"]):
        out.append("WAVE %d: %s" % (w, ", ".join(ids)))
    for s, seq in an["seat_order"].items():
        out.append("SEAT %s: %d open node(s), est %g h, order: %s"
                   % (s, len(seq), sum(g["nodes"][i]["est"] for i in seq), " -> ".join(seq)))
    for nid in an["waiting"]:
        out.append("CYCLE-WAIT %s(%s): needs a node in a cycle - not refused, it cannot start until the cycle is broken"
                   % (nid, g["nodes"][nid]["seat"]))
    for nid in an["unchecked"]:
        out.append("UNCHECKED %s(%s): no files declared and no branch - same-file checks did not cover it"
                   % (nid, g["nodes"][nid]["seat"]))
    for nid, key in an["unused_rulings"]:
        out.append("RULED-UNUSED %s: ruled=%s matches no flag of this graph" % (nid, key))
    for f in an["flags"]:
        out.append("FLAG %s %s%s" % (f["type"], f["text"], "" if f["ruled"] is None else "  [ruled: %s]" % f["ruled"]))
    unruled = sum(1 for f in an["flags"] if f["ruled"] is None)
    out.append("RESULT flags=%d unruled=%d" % (len(an["flags"]), unruled))
    return out


def blocked_by_command(pack_dir, nid, needs):
    tool = os.path.join(pack_dir, "bin", "javis_task.py")
    return "python3 %s create %s --id %s --blocked-by %s" % (shlex.quote(tool), shlex.quote(nid), shlex.quote(nid),
                                                              " ".join(shlex.quote(x) for x in needs))


def node_lines(an, nid, pack_dir, work_id):
    """The four generated lines a ticket for this node carries: NEEDS, NEEDED BY, SEAT ORDER, ORDER (the owner order)."""
    nodes = an["graph"]["nodes"]
    d = nodes[nid]
    tag = "[graph %s | node %s]" % (work_id, nid)
    if d["needs"]:
        needs = "NEEDS: %s - order at work time only if the head runs: %s" % (
            ", ".join("%s (%s)" % (p, nodes[p]["state"]) for p in d["needs"]), blocked_by_command(pack_dir, nid, d["needs"]))
    else:
        needs = "NEEDS: none"
    by = [x for x in nodes.values() if nid in x["needs"]]
    needed_by = "NEEDED BY: %s" % (", ".join("%s (%s)" % (x["id"], x["seat"]) for x in by) if by else "none")
    seq = an["seat_order"].get(d["seat"], [])
    if nid in seq:
        k = seq.index(nid)
        so = "SEAT ORDER (%s): before: %s | this: %s | after: %s" % (
            d["seat"], ", ".join(seq[:k]) or "none", nid, ", ".join(seq[k + 1:]) or "none")
    elif d["state"] == "done":
        so = "SEAT ORDER (%s): this node is done" % d["seat"]
    elif nid in an["in_cycle"]:
        so = "SEAT ORDER (%s): this node is in a cycle" % d["seat"]
    else:
        so = "SEAT ORDER (%s): this node waits on a cycle (a node it needs is in one) - no place in the seat order yet" % d["seat"]
    order = "ORDER: %s" % (d["order"] if d.get("order") else "not named")
    return ["%s %s" % (tag, needs), "%s %s" % (tag, needed_by), "%s %s" % (tag, so), "%s %s" % (tag, order)]


def plan_text(an, pack_dir):
    g = an["graph"]
    work_id = os.path.splitext(os.path.basename(g["path"]))[0]
    out = ["# PLAN %s - written by javis_taskgraph.py from %s (the tool never writes into the graph file)" % (work_id, g["path"])]
    out.extend(table_lines(an))
    out.append("")
    out.append("# PER NODE (what a ticket for each open node carries)")
    for nid, d in g["nodes"].items():
        if d["state"] != "open":
            continue
        own = flags_on(an, nid)
        verdict = ("REFUSED - unruled: " + "; ".join(f["type"] for f in own if f["ruled"] is None)
                   if any(f["ruled"] is None for f in own) else "PASSES (%d flag(s), all ruled)" % len(own))
        out.append("NODE %s (%s): %s" % (nid, d["seat"], verdict))
        for line in node_lines(an, nid, pack_dir, work_id):
            out.append("  " + line)
    return "\n".join(out) + "\n"


def write_plan(an, pack_dir):
    g = an["graph"]
    base = os.path.splitext(g["path"])[0]
    path = base + ".plan.txt"
    # owned_dir: the pack for a graph inside it (every work id), so a linked round/ or round/graphs/ is refused (codex M1).
    # An absolute --graph outside the pack has no stable root but the folder the caller named: that folder is opened
    # O_NOFOLLOW and identity-checked; the folders above it are the caller's own spelling (load() already read through them).
    root = os.path.normpath(os.path.abspath(pack_dir))
    inside = os.path.normpath(os.path.abspath(path)).startswith(root.rstrip(os.sep) + os.sep)
    # 0o666 = what open(tmp, "w") made: the umask decides, so a umask 077 plan stays 0600 (codex M6)
    javis_safe_io.write_atomic(path, plan_text(an, pack_dir), pack_dir if inside else os.path.dirname(path), mode=0o666)
    return path


# ---------------------------------------------------------------- the step in task-prompt / phase-plan
def node_verdict(an, nid):
    """(refusal lines, ruled lines) for a ticket of this node."""
    nodes = an["graph"]["nodes"]
    if nid not in nodes:
        return ["node %s is not in the graph %s" % (nid, an["graph"]["path"])], []
    refused, ruled = [], []
    for f in flags_on(an, nid):
        if f["type"] == "cycle":
            refused.append("FLAG cycle %s - a cycle cannot be ruled; break it in the graph" % f["text"])
        elif f["ruled"] is None:
            refused.append("FLAG %s %s - unruled on this node; add ruled=%s:<reason> after ruling it"
                           % (f["type"], f["text"], _key_hint(f, nid)))
        else:
            ruled.append("ruled %s on %s: %s" % (f["type"], nid, f["ruled"]))
    return refused, ruled


def _key_hint(f, nid):
    k = f["keys"].get(nid)
    if isinstance(k, list):
        return ",".join(x for x in k)
    return k or f["type"]


def ticket_step(verb, graph_arg, node, pack_dir, err=None):
    """Called by task-prompt / phase-plan with --graph and --node. Returns (lines for the ticket, rc, operational error).
    rc None = the ticket goes out (with the lines); rc 1 = refused on the CLOSED shape list (nothing printed on stdout).
    An operational error is NOT a refusal: it is returned as text (rc None, no lines) and the CALLER prints the
    'GRAPH CHECK DID NOT RUN' line and writes the one ledger row - so the row is written even when this module cannot
    be imported."""
    err = err or sys.stderr
    try:
        path = resolve_graph_path(graph_arg, pack_dir)
        an = analyze(load(path))
        refused, ruled = node_verdict(an, node)
        try:  # the plan is information: failing to write it changes no verdict
            plan = write_plan(an, pack_dir)
        except OSError as pe:
            plan = "NOT WRITTEN (%s)" % pe
        if refused:
            print("[%s] graph %s: ticket for node %s refused - plan %s" % (verb, path, node, plan), file=err)
            for line in refused:
                print("[%s]   %s" % (verb, line), file=err)
            return [], 1, None
        work_id = os.path.splitext(os.path.basename(path))[0]
        lines = node_lines(an, node, pack_dir, work_id)
        print("[%s] graph %s node %s: passes (%s) - plan %s" % (verb, path, node, "; ".join(ruled) or "no flag on this node",
                                                                plan), file=err)
        return lines, None, None
    except ShapeError as e:
        print("[%s] graph: ticket refused - %s" % (verb, e), file=err)
        return [], 1, None
    except Exception as e:  # operational: the check did not run - never stop the ticket
        return [], None, "%s: %s" % (type(e).__name__, e)


# ---------------------------------------------------------------- CLI
def _pack_dir():
    return os.environ.get("CYS_PACK_DIR") or os.path.join(os.path.expanduser("~"), ".cys", "pack")


def main(argv=None):
    import argparse
    ap = argparse.ArgumentParser(prog="javis_taskgraph.py", description="Task-graph check of work assignment (shape only).")
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("check", help="measure a graph, print the table, write <work-id>.plan.txt beside it")
    c.add_argument("graph", help="work id (file under <pack>/round/graphs/) or absolute path")
    c.add_argument("--node", default=None, help="also give the verdict of a ticket for this node")
    r = sub.add_parser("recheck", help="the same check with the node's files measured from a branch (hand-in time)")
    r.add_argument("graph")
    r.add_argument("--node", required=True)
    r.add_argument("--branch", required=True)
    a = ap.parse_args(argv)
    pack = _pack_dir()
    try:
        g = load(resolve_graph_path(a.graph, pack))
        if a.cmd == "check":
            an = analyze(g)
            for line in table_lines(an):
                print(line)
            print("PLAN %s" % write_plan(an, pack))
            if a.node:
                refused, ruled = node_verdict(an, a.node)
                for line in refused or ruled or ["no flag on node %s" % a.node]:
                    print("NODE %s: %s" % (a.node, line))
                return 1 if refused else 0
            return 1 if any(f["ruled"] is None for f in an["flags"]) else 0
        if a.node not in g["nodes"]:
            raise ShapeError("node %s is not in the graph" % a.node)
        if a.branch.startswith("-"):
            raise ShapeError("--branch %r - a ref cannot start with '-'" % a.branch)
        before = analyze(g)
        after = analyze(g, override=(a.node, a.branch))
        old = set(f["text"] for f in flags_on(before, a.node))
        new = [f for f in flags_on(after, a.node) if f["text"] not in old]
        print(summary_line(after))
        print("RECHECK node %s measured from %s: %d file(s); flags on the node declared-only %d, measured %d"
              % (a.node, a.branch, len(after["measured"][a.node][1]), len(old), len(flags_on(after, a.node))))
        for f in new:
            print("NEW FLAG %s %s%s - for the head to rule; not a refusal of the hand-in"
                  % (f["type"], f["text"], "" if f["ruled"] is None else "  [ruled: %s]" % f["ruled"]))
        print("RESULT new_flags=%d" % len(new))
        return 0
    except ShapeError as e:
        print("SHAPE_ERROR %s" % e)
        return 2
    except Exception as e:  # operational
        print("GRAPH CHECK DID NOT RUN: %s: %s" % (type(e).__name__, e))
        return 3


if __name__ == "__main__":
    sys.exit(main())

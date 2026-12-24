#!/usr/bin/env python3
"""test_safe_io_census - fail when code reached from a hot entry point opens a file with a raw open outside javis_safe_io.

Scope (entry points) and allowlist are DATA: safe_io_census_scope.json beside this file.

  raw open : a call to open(), builtins.open(), io.open(), codecs.open() or os.open() (os.fdopen(os.open(..)) is seen
             by its os.open).
  entries  : per scoped file (scope "files"). A shell hook has the one entry "<blocks>": every embedded python block -
             each heredoc fed to python and each `python -c '..'` / `"$CYS_PY" .. -c ".."` string - is an entry as a
             whole (its top level and every function in it are reached). A python file lists qualnames (the functions
             hooks / session start / prompt submit / schedule ticks / daemon-run verbs call), "<module>" (import-time top
             level, without the `if __name__ == "__main__":` body) and "<main>" (that body = the file run as a command).
  reach    : an AST call graph from the entries. From reached code: a Name that resolves (enclosing functions first,
             then module level) to a def or class, called OR only referenced (dispatch tables, set_defaults(func=..),
             callbacks); self.x / cls.x to the enclosing class and its same-file bases; ClassName.x; a reached class
             reaches all its methods; a reached function reaches the defs nested in it; `import javis_x [as y]` and
             `from javis_x import f [as g]` (also inside functions) reach javis_x's <module>, and y.f / g resolve into
             cysjavis-pack/bin/javis_x.py, which is then scanned for what is reached in it (javis_safe_io.py never is).
             Unreached code is not scanned, so it is never a failure.
  not seen : getattr()/globals()/importlib dispatch, a method called on an object whose class no reached code names,
             and scripts run as a subprocess (by a hook or by a module) unless that script is itself a scoped file.
  key      : (file, innermost function qualname or "<module>", call text = the call's source segment with whitespace
             runs collapsed). A raw open in the `__main__` body keys as "<module>", as census.py does.
  failure  : major            - the key is a major census site (never allowlistable);
             unlisted         - no allow row has the key;
             over-n           - more calls with the key than the allow row's n;
             unparsed         - a scanned file / python block does not parse (the scanner cannot see it);
             allow-major / allow-no-reason - a bad allow row (data check);
             allow-guard-missing - an allow row with "needs" (guard texts) matched a raw open whose function source
                                lacks one of them: the row allows the GUARDED site only, never an older unguarded body
                                with the same call text;
             entry-unresolved - a scope entry that names nothing in the file: a missing qualname, "<main>" without a
                                main block, "<blocks>" on a shell file in which no python block is found, or any other
                                entry form (the old "<sh>" bug class);
             scope-stale      - a shell file declared "no_python" in which a python block is found;
             stale-expected-red - an "expected_red" key whose file was scanned but whose raw open is no longer found
                                (fixed: delete the row - the list must be EMPTY in the final series);
             expected-red-over-pin / expected-red-major - more than EXPECTED_RED_MAX rows, or a major key in the list.
  expected : scope "expected_red" = ruled hot-path sites another unit fixes (RULING-SAFEIO-S7-16SITES: the 14
             INTEG-SAFEIO-HOTPATH sites). An unlisted raw open whose key is in it is printed EXPECTED-RED and is not a
             failure; any other unlisted raw open still fails. The count is pinned at EXPECTED_RED_MAX (14).

CLI: python3 test_safe_io_census.py --root <tree> [--unit u ...] [--emit] [--reach]   (rc 1 if any failure)
     without those options the unittest below runs on this file's own repo (3 levels up); its mutation controls run on
     temporary copies of the scoped files, never on the files themselves.
"""
import argparse
import ast
import collections
import json
import os
import re
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))     # <repo>/cysjavis-pack/bin/tests/<this>
SCOPE_FILE = os.path.join(HERE, "safe_io_census_scope.json")
BIN = "cysjavis-pack/bin"
RAW_OPENS = ("open", "builtins.open", "io.open", "codecs.open", "os.open")
SAFE_IO = "javis_safe_io"
MOD_RE = re.compile(r"^javis_[A-Za-z0-9_]+$")
HEREDOC_RE = re.compile(r"""<<-?\s*(['"]?)([A-Za-z_][A-Za-z_0-9]*)\1""")   # same as census.py
PY_HEREDOC_RE = re.compile(r"python|CYS_PY|\bpy\b")                          # same as census.py
INLINE_C_RE = re.compile(r"""(?:python[0-9.]*|CYS_PY\}?|\bpy)["']?(?:\s+-[XW]\s*\S+|\s+-[A-Za-z]+)*?\s+-[A-Za-z]*c\s+(['"])""")
# the ONE captured shape the census follows: `[IFS=] read -r -d '' VAR <<'TAG'` (quoted tag: the body is verbatim)
CAPTURE_RE = re.compile(r"""^\s*(?:IFS=\s+)?read\s+-r\s+-d\s+(?:''|"")\s+([A-Za-z_]\w*)\s*<<(['"])([A-Za-z_]\w*)\2""")
VAR_REF_RE = re.compile(r"^\$(?:([A-Za-z_]\w*)|\{([A-Za-z_]\w*)\})$")            # the whole -c string is $VAR / ${VAR}
SH_ENTRY = "<blocks>"
EXPECTED_RED_MAX = 14       # RULING-SAFEIO-S7-16SITES: sites 1-14 (INTEG-SAFEIO-HOTPATH); never raised, emptied when it lands
TOP, MAIN = "<module>", "<main>"


def load_scope(path=SCOPE_FILE):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def dotted(node):
    if isinstance(node, ast.Name):
        return node.id
    if isinstance(node, ast.Attribute):
        d = dotted(node.value)
        return d + "." + node.attr if d else ""
    return ""


def read_quoted(lines, i, col, quote):
    """(text, last line index) of the shell string whose opening quote ends at lines[i][:col]; text None if unclosed.
    Double quotes: only \\$ \\` \\" \\\\ are unescaped; a trailing backslash stays (python reads it as the same line join)."""
    out, j, k = [], i, col
    while j < len(lines):
        s = lines[j]
        while k < len(s):
            ch = s[k]
            if ch == quote:
                return "".join(out), j
            if quote == '"' and ch == "\\" and k + 1 < len(s) and s[k + 1] in '$`"\\':
                out.append(s[k + 1])
                k += 2
                continue
            out.append(ch)
            k += 1
        out.append("\n")
        j, k = j + 1, 0
    return None, j


def captured_python(lines):
    """{VAR: (body offset, body)} for each CAPTURE_RE heredoc whose VAR has no other writer: outside the body and
    comment lines its name occurs only on that line and inside `-c "$VAR"`. Anything else (assigned again, eval,
    another read, an unclosed heredoc) is not followed, so `-c "$VAR"` stays a text that does not parse: UNPARSED."""
    out = {}
    for i, line in enumerate(lines):
        m = CAPTURE_RE.match(line)
        if not m:
            continue
        var, tag, j = m.group(1), m.group(3), i + 1
        while j < len(lines) and lines[j].rstrip("\r") != tag:
            j += 1
        if j == len(lines):
            continue
        ref = re.compile(r"""-[A-Za-z]*c\s+"\$(?:%s|\{%s\})\"""" % (var, var))
        if any(re.search(r"\b%s\b" % var, ref.sub("", other)) for k, other in enumerate(lines)
               if not i <= k <= j and not other.lstrip().startswith("#")):
            continue
        out[var] = (i + 1, "\n".join(lines[i + 1:j]))
    return out


def python_blocks(kind, text):
    """[(line offset, python source or None, first line)]: the file itself for py; for sh each python heredoc
    (census.py's extractor), each inline -c string (None = an unclosed string) and, once, each captured heredoc body
    that a `-c "$VAR"` runs."""
    if kind == "py":
        return [(0, text, 1)]
    out, lines, i = [], text.split("\n"), 0
    captured, taken = captured_python(lines), set()
    while i < len(lines):
        if lines[i].lstrip().startswith("#"):
            i += 1
            continue
        m = HEREDOC_RE.search(lines[i])
        if m:
            j = i + 1
            while j < len(lines) and lines[j].strip() != m.group(2):
                j += 1
            if PY_HEREDOC_RE.search(lines[i]):
                out.append((i + 1, "\n".join(lines[i + 1:j]), i + 2))
                taken.update(v for v, (off, _body) in captured.items() if off == i + 1)
            i = j + 1
            continue
        c = INLINE_C_RE.search(lines[i])
        if c:
            src, j = read_quoted(lines, i, c.end(), c.group(1))
            ref = VAR_REF_RE.match(src) if src is not None and c.group(1) == '"' else None
            var = ref and (ref.group(1) or ref.group(2))
            if var in captured:
                if var not in taken:                      # the captured body, scanned once however often it runs
                    taken.add(var)
                    out.append((captured[var][0], captured[var][1], captured[var][0] + 1))
            else:
                out.append((i, src, i + 1))
            i = j + 1
            continue
        i += 1
    return out


def segment(lines, node):
    """ast.get_source_segment from lines split once (3.9 re-splits the whole source per call); cols are UTF-8 bytes."""
    l0, l1 = node.lineno - 1, node.end_lineno - 1
    b0, b1 = lines[l0].encode("utf-8"), lines[l1].encode("utf-8")
    if l0 == l1:
        return b0[node.col_offset:node.end_col_offset].decode("utf-8")
    return "\n".join([b0[node.col_offset:].decode("utf-8")] + lines[l0 + 1:l1] + [b1[:node.end_col_offset].decode("utf-8")])


def is_main_guard(node):
    t = getattr(node, "test", None)
    if not (isinstance(node, ast.If) and isinstance(t, ast.Compare) and len(t.ops) == 1 and isinstance(t.ops[0], ast.Eq)):
        return False
    sides = [t.left, t.comparators[0]]
    return (any(isinstance(s, ast.Name) and s.id == "__name__" for s in sides)
            and any(isinstance(s, ast.Constant) and s.value == "__main__" for s in sides))


class Src(object):
    """One python source (a .py file or one python block of a shell file): defs, refs and raw opens per container.
    A container is "<module>", "<main>" or a function qualname; it is the unit the call graph reaches."""

    def __init__(self, path, offset, text):
        self.path, self.offset, self.lines = path, offset, re.split(r"\r\n|\r|\n", text)
        self.defs, self.bases, self.cls_of, self.spans = {}, {}, {}, {}
        self.refs, self.opens = collections.defaultdict(set), collections.defaultdict(list)
        self.mods, self.names = {}, {}
        self.has_main = False
        for st in ast.parse(text).body:
            if is_main_guard(st):
                self.has_main = True
                for x in st.body:
                    self.visit(x, "", MAIN, TOP, None)
                for x in st.orelse:
                    self.visit(x, "", TOP, TOP, None)
            else:
                self.visit(st, "", TOP, TOP, None)

    def visit(self, node, prefix, cont, key, cls):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            q = prefix + node.name
            self.defs[q] = "def"
            self.cls_of[q] = cls
            self.spans[q] = (node.lineno, node.end_lineno)
            self.refs[q]
            a = node.args
            for x in node.decorator_list + a.defaults + [d for d in a.kw_defaults if d is not None]:
                self.visit(x, prefix, cont, q, cls)
            for x in node.body:
                self.visit(x, q + ".", q, q, cls)
            return
        if isinstance(node, ast.ClassDef):
            q = prefix + node.name
            self.defs[q] = "class"
            self.bases[q] = [dotted(b) for b in node.bases]
            for x in node.decorator_list + node.bases + [k.value for k in node.keywords]:
                self.visit(x, prefix, cont, key, cls)
            for x in node.body:
                self.visit(x, q + ".", cont, key, q)
            return
        if isinstance(node, ast.Import):
            for a in node.names:
                if MOD_RE.match(a.name):
                    self.mods[a.asname or a.name] = a.name
                    self.refs[cont].add(("mod", a.name))
        elif isinstance(node, ast.ImportFrom):
            if node.module and MOD_RE.match(node.module) and not node.level:
                self.refs[cont].add(("mod", node.module))
                for a in node.names:
                    self.names[a.asname or a.name] = (node.module, a.name)
        elif isinstance(node, ast.Call) and dotted(node.func) in RAW_OPENS:
            seg = segment(self.lines, node) or dotted(node.func)
            self.opens[cont].append((key, node.lineno + self.offset, " ".join(seg.split())))
        elif isinstance(node, ast.Name) and isinstance(node.ctx, ast.Load):
            self.refs[cont].add(("name", node.id))
        elif isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name):
            self.refs[cont].add(("attr", node.value.id, node.attr))
        for ch in ast.iter_child_nodes(node):
            self.visit(ch, prefix, cont, key, cls)

    def lookup(self, cont, name):
        """A Name as seen from container cont: ("local", qualname) | ("mod", module, name) | ("load", module) | None."""
        parts = cont.split(".") if cont not in (TOP, MAIN) else []
        for n in range(len(parts), -1, -1):
            q = ".".join(parts[:n] + [name])
            if q in self.defs:
                return ("local", q)
        if name in self.names:
            return ("mod",) + self.names[name]
        if name in self.mods:
            return ("load", self.mods[name])
        return None

    def member(self, cls, attr, seen=()):
        """cls.attr in this source, or in a same-source base class."""
        if cls + "." + attr in self.defs:
            return ("local", cls + "." + attr)
        for b in self.bases.get(cls, []):
            r = self.lookup(TOP, b) if b and "." not in b else None
            if r and r[0] == "local" and self.defs.get(r[1]) == "class" and r[1] not in seen:
                got = self.member(r[1], attr, seen + (cls,))
                if got:
                    return got
        return None

    def resolve(self, cont, ref):
        if ref[0] == "mod":
            return ("load", ref[1])
        if ref[0] == "name":
            return self.lookup(cont, ref[1])
        base, attr = ref[1], ref[2]
        if base in ("self", "cls") and self.cls_of.get(cont):
            return self.member(self.cls_of[cont], attr)
        r = self.lookup(cont, base)
        if r and r[0] == "load":
            return ("mod", r[1], attr)
        if r and r[0] == "local" and self.defs[r[1]] == "class":
            return self.member(r[1], attr)
        if r and r[0] == "mod":
            return ("mod", r[1], r[2] + "." + attr)
        return None


class Graph(object):
    """Sources of one tree and the containers reached from the entries pushed into it."""

    def __init__(self, root):
        self.root = root
        self.cache = {}          # module name -> Src | None (absent, javis_safe_io or unparsed)
        self.unparsed = []       # (file, line, msg)
        self.reached = set()     # (id(src), container)
        self.order = []          # (src, container) in reach order
        self.todo = []
        self.via = {}            # (id(src), container) -> (file, container) it was first reached from; None = an entry
        self.cur = None
        self.sh_paths = set()    # shell files whose python blocks were parsed
        self.func_text = {}      # (file, qualname) -> whitespace-collapsed source of a function holding a raw open

    def module(self, name):
        if name not in self.cache:
            self.cache[name] = None
            path = BIN + "/" + name + ".py"
            full = os.path.join(self.root, path)
            if name != SAFE_IO and os.path.isfile(full):
                with open(full, "rb") as fh:
                    text = fh.read().decode("utf-8", "replace")
                try:
                    self.cache[name] = Src(path, 0, text)
                except SyntaxError as e:
                    self.unparsed.append((path, e.lineno or 0, e.msg))
        return self.cache[name]

    def push(self, src, cont):
        if (id(src), cont) not in self.reached:
            self.reached.add((id(src), cont))
            self.via[(id(src), cont)] = self.cur
            self.order.append((src, cont))
            self.todo.append((src, cont))

    def reach(self, src, q):
        """Reach a def or class qualname of src (and every def nested in it; a class also reaches its same-file bases)."""
        kind = src.defs.get(q)
        if kind is None or (id(src), kind + ":" + q) in self.reached:
            return
        self.reached.add((id(src), kind + ":" + q))
        if kind == "def":
            self.push(src, q)
        for b in src.bases.get(q, []) if kind == "class" else []:
            r = src.lookup(TOP, b) if b and "." not in b else None
            if r and r[0] == "local":
                self.reach(src, r[1])
        for d in src.defs:
            if d.startswith(q + ".") and src.defs[d] == "def":
                self.push(src, d)

    def target(self, src, t):
        if t is None:
            return
        if t[0] == "local":
            self.reach(src, t[1])
            return
        m = self.module(t[1])
        if m is None:
            return
        self.push(m, TOP)
        if t[0] == "mod":
            name = t[2]
            if name in m.defs:
                self.reach(m, name)
            elif "." not in name:
                self.target(m, m.lookup(TOP, name))

    def run(self):
        while self.todo:
            src, cont = self.todo.pop()
            self.cur = (src.path, cont)
            for ref in sorted(src.refs.get(cont, ())):
                self.target(src, src.resolve(cont, ref))

    def rows(self):
        out = []
        for src, cont in self.order:
            for key, line, call in src.opens.get(cont, ()):
                out.append((src.path, key, line, call))
                if key in src.spans:
                    a, b = src.spans[key]
                    self.func_text[(src.path, key)] = " ".join(" ".join(src.lines[a - 1:b]).split())
        return sorted(out)


def scan(root, scope, units=None, stats=None):
    """Raw opens in reached code: (rows [(file, func, line, call)], unparsed [(file, line, msg)], bad [(kind, file, entry)])."""
    stats = stats if stats is not None else {}
    stats.update(files=0, absent=[], raw_opens=0, reached=0, followed=[])
    g, bad = Graph(root), []
    for path in sorted(scope["files"]):
        ent = scope["files"][path]
        if units is not None and not set(ent["units"]) & set(units):
            continue
        if os.path.basename(path) == SAFE_IO + ".py":
            continue
        full = os.path.join(root, path)
        if not os.path.isfile(full):
            stats["absent"].append(path)
            continue
        stats["files"] += 1
        entries = ent.get("entries") if isinstance(ent.get("entries"), dict) else {}
        if not entries:
            bad.append(("entry-unresolved", path, "(no entries)"))
        if ent["kind"] == "py" and path.startswith(BIN + "/") and path.endswith(".py"):
            src = g.module(path[len(BIN) + 1:-3])
            if src is None:
                continue
            for e in sorted(entries):
                if e == TOP or (e == MAIN and src.has_main):
                    g.push(src, e)
                elif e not in (TOP, MAIN, SH_ENTRY) and e in src.defs:
                    g.reach(src, e)
                else:
                    bad.append(("entry-unresolved", path, e))
            continue
        if ent["kind"] != "sh":
            bad.append(("entry-unresolved", path, "(kind %s)" % ent["kind"]))
            continue
        for e in sorted(entries):
            if e != SH_ENTRY:
                bad.append(("entry-unresolved", path, e))
        with open(full, "rb") as fh:
            text = fh.read().decode("utf-8", "replace")
        blocks = python_blocks("sh", text)
        if blocks and ent.get("no_python"):
            bad.append(("scope-stale", path, "no_python but %d python block(s)" % len(blocks)))
        if not blocks and SH_ENTRY in entries and not ent.get("no_python"):
            bad.append(("entry-unresolved", path, SH_ENTRY))
        if SH_ENTRY not in entries:
            continue
        for offset, src_text, first in blocks:
            if src_text is None:
                g.unparsed.append((path, first, "unclosed -c string"))
                continue
            try:
                src = Src(path, offset, src_text)
            except SyntaxError as e:
                g.unparsed.append((path, (e.lineno or 0) + offset, e.msg))
                continue
            g.sh_paths.add(path)
            for c in [TOP] + ([MAIN] if src.has_main else []) + sorted(src.defs):
                if c in (TOP, MAIN) or src.defs[c] == "def":
                    g.push(src, c)
    g.run()
    rows = g.rows()
    scoped = set(scope["files"])
    stats["raw_opens"] = len(rows)
    stats["reached"] = len(g.order)
    stats["followed"] = sorted(set(s.path for s, _ in g.order) - scoped)
    stats["graph"], stats["rows"], stats["func_text"] = g, rows, g.func_text
    stats["scanned"] = set(s.path for s in g.cache.values() if s is not None) | set(g.sh_paths)
    return rows, sorted(g.unparsed), sorted(bad)


# RULING-SAFEIO-FIX1-CLOSE item 2(c): javis_safe_io reads with NO owned_dir. owned_dir's positional index per call.
READ_CALLS = {
    "read_regular": 3, "read_regular_supervised": 3, "open_regular": 2, "connect_sqlite_ro": 2,
    "read_regular_snapshot": None, "read_feed_snapshot": None,
}


def _read_calls(tree):
    """(func, call, line, owned) for every javis_safe_io read call in tree; func = the dotted def/class path
    ("<module>" at top level); owned = an owned_dir is passed (keyword, ** or *args, or positionally)."""
    out = []

    def walk(node, path):
        for ch in ast.iter_child_nodes(node):
            if isinstance(ch, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                walk(ch, path + [ch.name])
                continue
            if isinstance(ch, ast.Call):
                f = ch.func
                name = f.attr if isinstance(f, ast.Attribute) else f.id if isinstance(f, ast.Name) else None
                if name in READ_CALLS:
                    kws = [k.arg for k in ch.keywords]
                    index = READ_CALLS[name]
                    owned = ("owned_dir" in kws or None in kws or (index is not None and len(ch.args) > index)
                             or any(isinstance(a, ast.Starred) for a in ch.args))
                    out.append((".".join(path) or TOP, name, ch.lineno, owned))
            walk(ch, path)
    walk(tree, [])
    return out


def helper_reads(root, scope, units=None):
    """({(file, func, call): [lines]} rootless, {(file, func, call): [lines]} owned, files scanned). The WHOLE file -
    every function, not only reached code: a read with no owned root follows links the user placed, so each one needs
    a rootless_reads row with its reason. Files: the scoped files of units (all units: also every bin/javis_*.py)."""
    rels = set(p for p, e in scope["files"].items() if units is None or set(e["units"]) & set(units))
    bdir = os.path.join(root, BIN)
    if units is None and os.path.isdir(bdir):
        rels.update(BIN + "/" + n for n in os.listdir(bdir) if n.endswith(".py") and MOD_RE.match(n[:-3]))
    rootless, owned, scanned = {}, {}, set()
    for rel in sorted(rels):
        full = os.path.join(root, rel)
        if os.path.basename(rel) == SAFE_IO + ".py" or not os.path.isfile(full):
            continue
        with open(full, "rb") as fh:
            text = fh.read().decode("utf-8", "replace")
        scanned.add(rel)
        for offset, src, _first in ([(0, text, 1)] if rel.endswith(".py") else python_blocks("sh", text)):
            if src is None:
                continue
            try:
                tree = ast.parse(src)
            except SyntaxError:  # the raw-open census reports it as UNPARSED
                continue
            for func, call, line, has in _read_calls(tree):
                (owned if has else rootless).setdefault((rel, func, call), []).append(line + offset)
    return rootless, owned, scanned


def failure(kind, key, lines):
    return {"kind": kind, "file": key[0], "func": key[1], "call": key[2], "lines": sorted(lines)}


def check(root, units=None, scope=None, stats=None):
    """Sorted list of failures (dicts: kind file func call lines) for the tree at root."""
    scope = scope if scope is not None else load_scope()
    major = set((k["file"], k["func"], k["call"]) for k in scope["major_keys"])
    allow, fails = {}, []
    for a in scope["allow"]:
        key = (a["file"], a["func"], a["call"])
        allow[key] = a
        if not str(a.get("reason", "")).strip():
            fails.append(failure("allow-no-reason", key, []))
        if key in major:
            fails.append(failure("allow-major", key, []))
        needs = a.get("needs")
        if needs is not None and not (isinstance(needs, list) and needs and all(isinstance(n, str) and n.strip() for n in needs)):
            fails.append(failure("allow-no-reason", key, []))
    red = {}
    for r in scope.get("expected_red", []):
        key = (r["file"], r["func"], r["call"])
        red[key] = r
        if key in major:
            fails.append(failure("expected-red-major", key, []))
    if len(red) > EXPECTED_RED_MAX or len(scope.get("expected_red", [])) > EXPECTED_RED_MAX:
        fails.append(failure("expected-red-over-pin", ("scope", "expected_red", "%d rows > %d" % (
            len(scope.get("expected_red", [])), EXPECTED_RED_MAX)), []))
    stats = stats if stats is not None else {}
    rows, unparsed, bad = scan(root, scope, units, stats)
    rootless, owned, rscanned = helper_reads(root, scope, units)
    stats["rootless_reads"] = sorted(rootless)
    rows_rl = dict(((r["file"], r["func"], r["call"]), r) for r in scope.get("rootless_reads", []))
    for key, r in rows_rl.items():
        if not str(r.get("reason", "")).strip():
            fails.append(failure("read-no-reason", key, []))
    for key, lines in rootless.items():
        if key not in rows_rl:
            fails.append(failure("read-unlisted", key, lines))
    for key, r in rows_rl.items():
        if key[0] in rscanned and key not in rootless and (units is None or r.get("unit") in units):
            fails.append(failure("read-stale", key, []))
    for r in scope.get("conditional_roots", []) + scope.get("required_roots", []):
        key = (r["file"], r["func"], r["call"])
        if not str(r.get("none_when") or r.get("reason", "")).strip():
            fails.append(failure("read-no-reason", key, []))
        if key[0] in rscanned and key not in owned and (units is None or r.get("unit") in units):
            fails.append(failure("read-stale", key, []))
    stats["expected_red"] = []
    for kind, path, entry in bad:
        fails.append(failure(kind, (path, entry, "-"), []))
    for path, line, msg in unparsed:
        fails.append(failure("unparsed", (path, "-", msg), [line]))
    seen = {}
    for path, func, line, call in rows:
        seen.setdefault((path, func, call), []).append(line)
    for key, lines in seen.items():
        if key in major:
            fails.append(failure("major", key, lines))
        elif key not in allow and key in red:
            stats["expected_red"].append(failure("expected-red", key, lines))
        elif key not in allow:
            fails.append(failure("unlisted", key, lines))
        elif len(lines) > int(allow[key]["n"]):
            fails.append(failure("over-n", key, lines))
        elif allow[key].get("needs"):
            text = stats["func_text"].get((key[0], key[1]), "")
            missing = [n for n in allow[key]["needs"] if " ".join(n.split()) not in text]
            if missing:
                fails.append(failure("allow-guard-missing", (key[0], key[1], key[2] + " | missing: " + "; ".join(missing)), lines))
    for key in sorted(red):
        if key[0] in stats["scanned"] and key not in seen:
            fails.append(failure("stale-expected-red", key, []))
    return sorted(fails, key=lambda f: (f["file"], f["func"], f["call"], f["kind"]))


def render(f):
    return "%s %s %s L%s %s" % (f["kind"].upper(), f["file"], f["func"], ",".join(map(str, f["lines"])) or "-", f["call"])


def copy_tree(root, dst, scope):
    """Copy the scoped files and every cysjavis-pack/bin/javis_*.py of root into dst (the controls' private tree)."""
    rels = set(scope["files"])
    bdir = os.path.join(root, BIN)
    rels.update(BIN + "/" + n for n in os.listdir(bdir) if MOD_RE.match(n[:-3]) and n.endswith(".py"))
    for rel in sorted(rels):
        if os.path.isfile(os.path.join(root, rel)):
            os.makedirs(os.path.dirname(os.path.join(dst, rel)), exist_ok=True)
            shutil.copyfile(os.path.join(root, rel), os.path.join(dst, rel))


def plant(path, old, new, call):
    """Replace the first old with new in path (old "" = append); returns the 1-based line of call, which must then
    occur exactly once in the file."""
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    if old not in text:
        raise AssertionError("anchor missing in %s: %r" % (path, old))
    text = text.replace(old, new, 1) if old else text + new
    if text.count(call) != 1:
        raise AssertionError("call not exactly once in %s: %r" % (path, call))
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    return text[:text.index(call)].count("\n") + 1


def plant_def(path, name, call, first, before=""):
    """Plant into the top-level def NAME (found by name, whatever its signature): `before` goes just above the def,
    `first` becomes the first statement of its body (4-space indent). Returns the 1-based line of call (once)."""
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    heads = list(re.finditer(r"^def %s\(.*?\)[^\n]*:[ \t]*(?:#[^\n]*)?\n" % re.escape(name), text, re.M | re.S))
    if len(heads) != 1:
        raise AssertionError("def %s found %d times in %s" % (name, len(heads), path))
    m = heads[0]
    text = text[:m.start()] + before + m.group(0) + "    " + first + "\n" + text[m.end():]
    if text.count(call) != 1:
        raise AssertionError("call not exactly once in %s: %r" % (path, call))
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    return text[:text.index(call)].count("\n") + 1


class SafeIoCensusTest(unittest.TestCase):
    maxDiff = None

    def test_no_raw_open_outside_safe_io(self):
        stats = {}
        fails = check(REPO, stats=stats)
        self.assertEqual([], [render(f) for f in fails],
                         "raw opens outside javis_safe_io (files scanned %d, absent %d, expected-red %d - EMPTY in the "
                         "final series)" % (stats["files"], len(stats["absent"]), len(stats["expected_red"])))


class CensusControls(unittest.TestCase):
    """Mutation controls: each plants one raw open in a temporary copy and asserts the exact failure line it adds."""
    maxDiff = None

    @classmethod
    def setUpClass(cls):
        cls.scope = load_scope()

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="safe-io-census-")
        copy_tree(REPO, self.tmp, self.scope)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def control(self, rel, units, old, new, func, call, planter=None):
        """Plant new in the copy. Compared by failure key (kind, file, func, call) - planting shifts later line
        numbers - the planted copy must add exactly the one UNLISTED key of call in func (func None: none), lose
        none and change no other key's count; the added failure must render as the exact line of the plant."""
        def keyed(fails):
            return dict(((f["kind"], f["file"], f["func"], f["call"]), f) for f in fails)
        before = keyed(check(self.tmp, units, self.scope))
        line = planter(os.path.join(self.tmp, rel)) if planter else plant(os.path.join(self.tmp, rel), old, new, call)
        after = keyed(check(self.tmp, units, self.scope))
        added = sorted(k for k in after if k not in before)
        lost = sorted(k for k in before if k not in after)
        moved = sorted(k for k in after if k in before and len(after[k]["lines"]) != len(before[k]["lines"]))
        want = [] if func is None else [("unlisted", rel, func, call)]
        self.assertEqual((want, [], []), (added, lost, moved))
        if want:
            self.assertEqual("UNLISTED %s %s L%d %s" % (rel, func, line, call), render(after[want[0]]))
        return [render(after[k]) for k in added]

    def test_a_new_function_called_by_norm_is_red(self):
        call = 'open("/tmp/planted_a", "rb")'
        self.control("cysjavis-pack/hooks/role-capability-gate.sh", ["s1-csobrain"], None, None, "fresh_hot_read", call,
                     lambda f: plant_def(f, "_norm", call, "fresh_hot_read()",
                                         before="def fresh_hot_read():\n    return %s.read()\n\n\n" % call))

    def test_b_raw_open_in_decide_is_red(self):
        call = "open('/tmp/planted_b', 'r')"
        self.control("cysjavis-pack/hooks/role-capability-gate.sh", ["s1-csobrain"], None, None, "decide", call,
                     lambda f: plant_def(f, "decide", call, call))

    def test_c_raw_open_in_inject_context_heredoc_is_red(self):
        call = "open('/tmp/planted_c', 'r')"
        self.control("cysjavis-pack/hooks/inject-context.sh", ["s1-smartwork"], "",
                     "\n\"$CYS_PY\" - <<'PYEOF'\n%s\nPYEOF\n" % call, TOP, call)

    def test_c2_raw_open_in_inject_context_inline_c_string_is_red(self):
        call = "open('/tmp/planted_c2', 'r')"
        self.control("cysjavis-pack/hooks/inject-context.sh", ["s1-smartwork"], "",
                     "\n_X=$(\"$CYS_PY\" -B -c \"import sys\n%s\" 2>/dev/null)\n" % call, TOP, call)

    def test_c3_raw_write_open_in_a_heredoc_variable_block_is_red(self):
        """`read -r -d '' VAR <<'TAG'` run as `-c "$VAR"` (inject-context.sh _IC_FITPY): the body is scanned."""
        call = "open('/tmp/planted_c3', 'w')"
        self.control("cysjavis-pack/hooks/inject-context.sh", ["s1-smartwork"], "mode = sys.argv[1]\n",
                     "mode = sys.argv[1]\n%s\n" % call, TOP, call)

    def test_c4_a_heredoc_variable_with_another_writer_stays_unparsed(self):
        """Only a variable whose one writer is the captured heredoc is followed. Another mention of its name, or a
        `-c "$VAR"` of a variable no heredoc filled, stays UNPARSED (fail closed: unread text is never skipped)."""
        rel = "cysjavis-pack/hooks/inject-context.sh"

        def unparsed(extra):
            with open(os.path.join(self.tmp, rel), "a", encoding="utf-8") as fh:
                fh.write(extra)
            return [f for f in check(self.tmp, ["s1-smartwork"], self.scope)
                    if f["kind"] == "unparsed" and f["file"] == rel]
        self.assertEqual(3, len(unparsed('\n_IC_FITPY="$_IC_FITPY$EXTRA"\n')))   # the three -c "$_IC_FITPY" lines
        self.assertEqual(4, len(unparsed('\n"$CYS_PY" -B -c "$_NEVER_CAPTURED"\n')))

    def test_d_raw_open_in_autopilot_sha256_file_is_red(self):
        call = "open('/tmp/planted_d', 'rb')"
        self.control("cysjavis-pack/bin/javis_cycle_autopilot.py", ["s1-restore"], None, None, "sha256_file", call,
                     lambda f: plant_def(f, "sha256_file", call, call))

    def test_e_unreached_function_stays_green_and_reached_twin_is_red(self):
        call = "open('/tmp/planted_e', 'r')"
        rel = "cysjavis-pack/bin/javis_orchestra.py"
        probe = "\n\ndef _census_probe_unreached():\n    return %s\n" % call
        self.control(rel, ["s1-taskgraph"], "", probe, None, call)                 # unreached: the run adds 0 ...
        self.control(rel, ["s1-taskgraph"], "", "\n\n_census_probe_unreached()\n",
                     "_census_probe_unreached", call)                            # ... and 1 once <module> calls it

    def test_f_expected_red_reads_then_goes_stale_and_is_pinned(self):
        """An expected-red key is printed EXPECTED-RED and is no failure; once its raw open is gone (fixed) it fails
        STALE-EXPECTED-RED; a 15th row fails the pin. (Control d already shows an unlisted site beside the real list.)"""
        rel, call = "cysjavis-pack/bin/javis_cycle_autopilot.py", "open('/tmp/planted_f', 'rb')"
        full = os.path.join(self.tmp, rel)
        with open(full, encoding="utf-8") as fh:
            original = fh.read()
        line = plant_def(full, "cmd_tick", call, call)
        scope = json.loads(json.dumps(self.scope))
        scope["expected_red"] = [{"file": rel, "func": "cmd_tick", "call": call, "reason": "control"}]
        st = {}
        fails = [render(f) for f in check(self.tmp, ["s1-restore"], scope, st)]
        self.assertEqual(["EXPECTED-RED %s cmd_tick L%d %s" % (rel, line, call)], [render(f) for f in st["expected_red"]])
        self.assertEqual([], [f for f in fails if call in f])
        with open(full, "w", encoding="utf-8") as fh:
            fh.write(original)
        fails = [render(f) for f in check(self.tmp, ["s1-restore"], scope, {})]
        self.assertEqual(["STALE-EXPECTED-RED %s cmd_tick L- %s" % (rel, call)], [f for f in fails if call in f])
        scope["expected_red"] = [dict(scope["expected_red"][0], call="open(%d)" % i) for i in range(EXPECTED_RED_MAX + 1)]
        fails = [render(f) for f in check(self.tmp, ["s1-restore"], scope, {})]
        self.assertIn("EXPECTED-RED-OVER-PIN scope expected_red L- %d rows > %d" % (EXPECTED_RED_MAX + 1, EXPECTED_RED_MAX),
                      fails)

    def test_g_guard_pinned_allow_row(self):
        """An allow row with `needs` allows its call only in a body holding every guard text; the same call in a body
        without one fails ALLOW-GUARD-MISSING (the rule that keeps an older unguarded body from riding the row)."""
        rel, call = "cysjavis-pack/bin/javis_cycle_autopilot.py", "open('/tmp/planted_g', 'rb')"
        full = os.path.join(self.tmp, rel)
        with open(full, encoding="utf-8") as fh:
            original = fh.read()
        scope = json.loads(json.dumps(self.scope))
        scope["allow"].append({"file": rel, "func": "cmd_tick", "call": call, "n": 1, "reason": "control",
                               "needs": ["GUARD_TOKEN_G"]})
        plant_def(full, "cmd_tick", call, call + "  # GUARD_TOKEN_G")
        fails = [render(f) for f in check(self.tmp, ["s1-restore"], scope, {})]
        self.assertEqual([], [f for f in fails if "planted_g" in f])
        with open(full, "w", encoding="utf-8") as fh:
            fh.write(original)
        line = plant_def(full, "cmd_tick", call, call)
        fails = [render(f) for f in check(self.tmp, ["s1-restore"], scope, {})]
        self.assertEqual(["ALLOW-GUARD-MISSING %s cmd_tick L%d %s | missing: GUARD_TOKEN_G" % (rel, line, call)],
                         [f for f in fails if "planted_g" in f])

    def test_h_a_rootless_read_needs_a_row_an_owned_one_does_not(self):
        """RULING-SAFEIO-FIX1-CLOSE item 2(c): a planted javis_safe_io read with no owned_dir fails READ-UNLISTED; the
        same read passing owned_dir positionally or by keyword adds nothing."""
        rel = "cysjavis-pack/bin/javis_orchestra.py"
        before = set(render(f) for f in check(self.tmp, None, self.scope))
        line = plant(os.path.join(self.tmp, rel), "", "\n\ndef _census_probe_rootless(p):\n"
                     "    javis_safe_io.read_regular(p, 10, None, ROOT_P)\n"
                     "    javis_safe_io.open_regular(p, owned_dir=ROOT_P)\n"
                     "    return javis_safe_io.read_regular(p, 10)\n", "javis_safe_io.read_regular(p, 10)\n")
        added = sorted(set(render(f) for f in check(self.tmp, None, self.scope)) - before)
        self.assertEqual(["READ-UNLISTED %s _census_probe_rootless L%d read_regular" % (rel, line)], added)
        feed_line = plant(os.path.join(self.tmp, rel), "", "\n\ndef _census_probe_feed(p):\n"
                          "    javis_safe_io.read_feed_snapshot(p, 10, accept_complete_eof=True, owned_dir=ROOT_P)\n"
                          "    return javis_safe_io.read_feed_snapshot(p, 10, accept_complete_eof=True)\n",
                          "javis_safe_io.read_feed_snapshot(p, 10, accept_complete_eof=True)\n")
        after = {render(f) for f in check(self.tmp, None, self.scope)}
        self.assertEqual(["READ-UNLISTED %s _census_probe_feed L%d read_feed_snapshot" % (rel, feed_line)],
                         sorted(after - before - set(added)))

    def test_feed_root_pin_rejects_the_previous_optional_reader(self):
        rel = "cysjavis-pack/bin/javis_cycle_verifier.py"
        scope_units = ["s1-restore"]
        before = {render(f) for f in check(self.tmp, scope_units, self.scope)}
        expected = "READ-STALE %s read_feed_records L- read_feed_snapshot" % rel
        self.assertNotIn(expected, before)
        stable = '''    return javis_safe_io.read_feed_snapshot(
        path, FEED_READ_CAP, accept_complete_eof=True,
        owned_dir=_safeio_owned_root(path, state_socket_dir()) or os.path.dirname(os.path.abspath(path)),
    )'''
        reverted = '''    return javis_safe_io.read_regular(
        path, FEED_READ_CAP, owned_dir=_safeio_owned_root(path, state_socket_dir())
    )'''
        plant(os.path.join(self.tmp, rel), stable, reverted,
              "path, FEED_READ_CAP, owned_dir=_safeio_owned_root(path, state_socket_dir())")
        after = {render(f) for f in check(self.tmp, scope_units, self.scope)}
        self.assertEqual([expected], sorted(after - before))

    def test_i_rows_are_exact(self):
        """A removed rootless_reads row fails READ-UNLISTED, a row naming no rootless call fails READ-STALE, a row
        without a reason fails READ-NO-REASON, a conditional_roots row naming no owned call fails READ-STALE."""
        base = set(render(f) for f in check(self.tmp, None, self.scope))
        rl = self.scope["rootless_reads"]
        self.assertTrue(rl, "no rootless_reads rows to test")
        gone = json.loads(json.dumps(self.scope))
        gone["rootless_reads"] = rl[1:]
        k = rl[0]
        self.assertEqual(["READ-UNLISTED %s %s" % (k["file"], k["func"])],
                         sorted(" ".join(r.split()[:3]) for r in set(render(f) for f in check(self.tmp, None, gone)) - base))
        extra = json.loads(json.dumps(self.scope))
        extra["rootless_reads"].append({"unit": "s1-taskgraph", "file": "cysjavis-pack/bin/javis_orchestra.py",
                                        "func": "no_such_func", "call": "read_regular", "reason": ""})
        extra["conditional_roots"].append({"unit": "s1-taskgraph", "file": "cysjavis-pack/bin/javis_orchestra.py",
                                           "func": "no_such_func2", "call": "read_regular", "none_when": "control"})
        self.assertEqual(["READ-NO-REASON cysjavis-pack/bin/javis_orchestra.py no_such_func L- read_regular",
                          "READ-STALE cysjavis-pack/bin/javis_orchestra.py no_such_func L- read_regular",
                          "READ-STALE cysjavis-pack/bin/javis_orchestra.py no_such_func2 L- read_regular"],
                         sorted(set(render(f) for f in check(self.tmp, None, extra)) - base))

    def test_required_reach(self):
        """The hot code the r1 reviews planted in is reached (names the base tree defines; decide_overseer exists in
        no tree, _is_cso_brain_cli only in s1-csobrain's)."""
        stats = {}
        scan(REPO, self.scope, None, stats)
        got = set((s.path, c) for s, c in stats["graph"].order)
        want = [("cysjavis-pack/hooks/role-capability-gate.sh", q) for q in
                ("decide", "main", "decide_cso", "cso_bash_verdict", "_norm", "todo_cap_verdict")]
        want += [("cysjavis-pack/hooks/inject-context.sh", TOP),
                 ("cysjavis-pack/bin/javis_cycle_autopilot.py", "sha256_file"),
                 ("cysjavis-pack/bin/javis_cycle_autopilot.py", "cmd_tick"),
                 ("cysjavis-pack/bin/javis_cycle_verifier.py", "cmd_watch"),
                 ("cysjavis-pack/bin/javis_orchestra.py", "reviewer_roster"),
                 ("cysjavis-pack/bin/javis_orchestra.py", "check_verdicts")]
        self.assertEqual([], [w for w in want if w not in got])

    def test_scope_entry_that_names_nothing_is_refused(self):
        bad = json.loads(json.dumps(self.scope))
        bad["files"]["cysjavis-pack/hooks/inject-context.sh"]["entries"] = {"<sh>": "the v1 bug class"}
        bad["files"]["cysjavis-pack/bin/javis_orchestra.py"]["entries"]["no_such_function"] = "typo"
        before = set(render(f) for f in check(self.tmp, None, self.scope))
        added = sorted(set(render(f) for f in check(self.tmp, None, bad)) - before)
        self.assertEqual(["ENTRY-UNRESOLVED cysjavis-pack/bin/javis_orchestra.py no_such_function L- -",
                          "ENTRY-UNRESOLVED cysjavis-pack/hooks/inject-context.sh <sh> L- -"], added)


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", default=REPO, help="tree to scan (default: this file's repo)")
    ap.add_argument("--unit", action="append", help="only files of this census unit (repeatable)")
    ap.add_argument("--emit", action="store_true", help="also print every raw open seen as a JSON row")
    ap.add_argument("--reach", action="store_true", help="also print every reached container as a JSON row")
    a = ap.parse_args(argv)
    stats = {}
    fails = check(a.root, a.unit, stats=stats)
    for path, func, line, call in stats["rows"] if a.emit else []:
        print(json.dumps({"file": path, "func": func, "line": line, "call": call}, ensure_ascii=False, sort_keys=True))
    g = stats["graph"]
    for path, cont, via in sorted(set((s.path, c, g.via[(id(s), c)]) for s, c in g.order), key=str) if a.reach else []:
        print(json.dumps({"reached": path, "container": cont, "via": via}, ensure_ascii=False, sort_keys=True))
    for f in stats["expected_red"]:
        print(render(f))
    for f in fails:
        print(render(f))
    print("SAFE_IO_CENSUS root=%s units=%s files=%d absent=%d reached=%d followed=%d raw_opens=%d expected_red=%d/%d "
          "failures=%d" % (a.root, ",".join(a.unit or ["all"]), stats["files"], len(stats["absent"]), stats["reached"],
                           len(stats["followed"]), stats["raw_opens"], len(stats["expected_red"]),
                           len(load_scope().get("expected_red", [])), len(fails)))
    for path in stats["absent"]:
        print("ABSENT %s" % path)
    for path in stats["followed"]:
        print("FOLLOWED %s" % path)
    return 1 if fails else 0


if __name__ == "__main__":
    if any(x.split("=")[0] in ("--root", "--unit", "--emit", "--reach") for x in sys.argv[1:]):
        sys.exit(main(sys.argv[1:]))
    unittest.main()

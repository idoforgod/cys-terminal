#!/usr/bin/env python3
"""test_a4578_s0_red - A4578 slice S0 RED tests (early logouts), written BEFORE any product code. Status: NOT RUN.

Plan: round/tickets-0156/A4578-PLAN-W693.md H1 (R-S0-1, R-S0-2), H5; addendum 1.4 (a)(b), 1.7 rows M2 M4.

  R-S0-1 census  - no code path reads or copies a `.credentials.json`, touches a credential store (macOS Keychain items,
                   Windows Credential Manager) or reads another process's environment (`ps` with `-E`, /proc/<pid>/environ).
                   Population: code files under src/, src-tauri/src, cysjavis-pack/bin, cysjavis-pack/hooks, minus test
                   files (any tests/testdata/fixtures folder, test_*.*, *_tests.rs, *_test.rs, *_tests.py) and minus Rust
                   `#[cfg(test)] mod x { .. }` blocks. Comments, Python docstrings and bare string statements are not code
                   (that is the comment/doc allowance; doc tables live in .md files, which are not in the population).
                   Python is read through its AST: a `ps` argv list literal, or a command string passed to a subprocess
                   call; a mention inside a message is still flagged (allow it in ALLOW with a reason if it must stay).
                   Positive control: planted fixtures fed to the SAME scanner must be reported (one per class and
                   language); negative controls (comments, docstrings, a label string, `ps -ef`) must not be.
                   RED on v0.15.5: cysjavis-pack/bin/cys-dept seed_credentials_win (:1385, and its caller's message
                   :4411) and cysjavis-pack/bin/javis_preflight.py:9384 (`ps -ax -ww -E`). Predicted by grep, beyond
                   the plan's list (the design read decides: remove, or an ALLOW row with its reason): the Linux twins
                   that open `<proc>/<pid>/environ` - javis_preflight.py:9272 (_count_claude_procfs) and
                   src/repair/replay.rs:1272 (marked_processes_by).
  R-S0-2 grace   - cys-dept graceful_kill sends no SIGKILL before 30 s of waiting (fake clock: `sleep`, `kill`, `uname`
                   are shell functions; every `kill -0` answers "alive"). RED on v0.15.5: TERM, 6 x 0.3 s, kill -9 (1.8 s).
  1.4 (a) modes  - javis_lock.atomic_write_text keeps a 0600 file at 0600; the preflight settings rewrite keeps the
                   file's mode and writes its `.bak-preflight` backup 0600. RED on v0.15.5: atomic_write_bytes chmods
                   to 0644 (javis_lock.py:140, 153); the backup is shutil.copy2 = the source's mode.

  A4688 proof    - (CEO A4688 via head 12-16, with the ALLOW row of the two preflight environment reads) the live-claude guard
                   of seed_trust leaves no trace of what passed through it: a planted fake claude of the test (a link named
                   `claude` to this Python) carries a random marker in its environment; the real guard runs through the
                   real `--seed-trust` entry in a child process with a scratch HOME and TMPDIR; the marker must be in no
                   stdout, stderr, file or exception text, when the guard passes, refuses, fails (the parse or `ps` raises,
                   traceback included) and times out (`ps` and the whole seed). Positive controls: the same search finds the
                   marker where the test writes it on purpose; the guard counts the planted process (1); the variable's
                   name was in what `ps -E` gave the guard. The /proc variant runs on Linux only (skipped on the Mac).

The census reads source files only and prints file:line:kind (no line text). The other tests work in temp folders with
placeholder content; only the A4688 class reads process environments - through the product's own guard, with a planted
process and a marker the test made. No real token, login folder or raw process list is read into, kept by or printed by
the test.
CI: like every pack test, this file must be added to the ci-branch / release / pack-release loops when it lands
(scripts/lane-parity-rehearsal.sh flags an unregistered test).

Run: python3 cysjavis-pack/bin/tests/test_a4578_s0_red.py   (unittest; rc 1 on any failure)
"""
import ast
import os
import re
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(HERE)
REPO = os.path.dirname(os.path.dirname(BIN))     # <repo>/cysjavis-pack/bin/tests/<this>
sys.path.insert(0, BIN)

# ─────────────────────────────────────────── R-S0-1 census ───────────────────────────────────────────

SCOPE = ("src", "src-tauri/src", "cysjavis-pack/bin", "cysjavis-pack/hooks")
CODE_EXT = {".rs": "rust", ".py": "python", ".sh": "shell", ".bash": "shell", ".cmd": "cmd", ".bat": "cmd",
            ".js": "js", ".mjs": "js", ".ts": "js"}
SKIP_DIRS = {"tests", "testdata", "fixtures", "__pycache__", "node_modules"}

CRED = "credentials-file"
STORE = "credential-store"
PSENV = "process-environment"
UNPARSED = "unparsed"

RE_CRED = re.compile(r"\.credentials\.json")
RE_STORE = re.compile(r"\b(?:find|add|delete)-(?:generic|internet)-password\b|\bdump-keychain\b"
                      r"|\bSecItem(?:CopyMatching|Add|Update|Delete)\b|\bSecKeychain[A-Za-z]+"
                      r"|\bkeyring::|\bsecurity_framework::|\bCred(?:Read|Write|Enumerate)W?\b|\bcmdkey\b")
# `ps` with a capital E flag (BSD/macOS: show the environment). `ps -ef` (lower e = every process) is not a hit.
RE_PS_SHELL = re.compile(r"(?:^|[\s;&|(`])ps\s+(?:-[A-Za-z]+\s+|[A-Za-z=,]+\s+)*-[A-Za-z]*E")
RE_PS_LIST = re.compile(r"""["'](?:[^"'\s]*/)?ps["']\s*,.*["']-[A-Za-z]*E[A-Za-z]*["']""")
RE_PS_NEW = re.compile(r"""Command::new\(\s*"(?:[^"]*/)?ps"\s*\)""")
RE_E_FLAG = re.compile(r"""["']-[A-Za-z]*E[A-Za-z]*["']""")
RE_PROC_ENV = re.compile(r"/proc/\S*environ")
RE_ENV_LIT = re.compile(r"""["']environ["']""")      # path.join(pdir, "environ") - the per-pid file, not os.environ
RE_CFG_TEST = re.compile(r"^#\[cfg\((?:all\()?test\b")
RE_MOD_BLOCK = re.compile(r"^(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{")
SUBPROCESS_CALLS = {"run", "Popen", "check_output", "check_call", "call", "system", "popen", "getoutput",
                    "getstatusoutput"}

# (relpath, kind) -> (count, reason). Every row needs a reason; a row whose hits are gone is stale (fails).
ALLOW = {
    # head ruling on manifest 662073e240d4f837, 12-16: allowed, count 1. Linux only. It finds the processes of a
    # replay run by our OWN marker: it reads each /proc/<pid>/environ, compares whole entries with the one string
    # `<RUN_MARK_VAR>=<mark>`, and keeps only the pid. The buffer is dropped at once; no other value is kept,
    # printed or logged (src/repair/replay.rs:1250-1279, read 12-16).
    ("src/repair/replay.rs", "process-environment"): (1, "replay run marker lookup by pid; keeps the pid only"),
    # head ruling HEAD-RULING-A4578-S0-HIJK-684.md point 2 (12-16, question S0-P5-PSENV-QUESTION.md, answer A): allowed, count 2.
    # Both reads are the live-claude guard of seed_trust (javis_preflight.py:10653): it refuses to write the trust key into
    # <folder>/.claude.json while a claude runs on that folder, also one started outside the daemon. The census keys by file and
    # kind, so the two reads share this one row; each is described on its own:
    # - darwin, claude_procs_for_config (:9389): `ps -ax -ww -E -o pid=,command=`. The whole environment of every process of this
    #   user passes through the preflight's memory for a moment; only CLAUDE_CONFIG_DIR is compared with the target folder
    #   (_ps_env_value_present) and nothing but a count is kept.
    # - linux, _count_claude_procfs (:9277): each /proc/<pid>/environ. The whole environment passes through memory for a moment;
    #   only CLAUDE_CONFIG_DIR is compared and nothing but a count is kept.
    # Neither asks for a credential, stores it, passes it on or logs it; the detail text carries numbers only.
    ("cysjavis-pack/bin/javis_preflight.py", "process-environment"): (
        2, "live-claude guard of seed_trust (darwin ps -E, linux /proc environ): the whole environment passes through memory "
           "for a moment, CLAUDE_CONFIG_DIR is compared with the target folder, nothing but a count is kept"),
    # head 712, 12-20 (CEO A5990 B): allowed, count 3, for ONE service only (ONE_SERVICE below). The daemon's own key for signed
    # approvals: it reads that item, adds it once and switches the question window off. Never a login of Claude.
    ("src/approval_key.rs", "credential-store"): (
        3, "the daemon's own approval key, keychain service com.cysjavis.approval-key and no other"),
}
# An allowed keychain file -> the one service it may name. With any other service, or a word of Claude's login, all its reads are red.
ONE_SERVICE = {"src/approval_key.rs": "com.cysjavis.approval-key"}


def other_service(rel, text):
    """Does this allowed file name anything but its one keychain service (comment lines left out)?"""
    if rel not in ONE_SERVICE:
        return False
    code = "\n".join(l for l in text.split("\n") if not l.lstrip().startswith("//"))
    named = re.findall(r'const SERVICE: &CStr = c"([^"]*)";', code)
    return (named != [ONE_SERVICE[rel]] or code.count("SERVICE") != 2 or code.count("text(SERVICE)") != 1
            or code.count("kSecAttrService") != 1 or re.search("claude|credentials", code, re.I) is not None)


def language(path):
    ext = os.path.splitext(path)[1].lower()
    if ext in CODE_EXT:
        return CODE_EXT[ext]
    if ext:
        return None
    try:
        with open(path, "rb") as f:
            head = f.readline(200)
    except OSError:
        return None
    if head.startswith(b"#!"):
        if b"python" in head:
            return "python"
        if b"sh" in head:
            return "shell"
    return None


def is_test_file(rel):
    parts = rel.split("/")
    if any(p in SKIP_DIRS for p in parts[:-1]):
        return True
    base = parts[-1]
    return (base.startswith("test_") or base.endswith("_tests.rs") or base.endswith("_test.rs")
            or base.endswith("_tests.py"))


def population(root=REPO):
    """[(relpath, language)] of the census, sorted. Test files are left out by name and folder."""
    out = []
    for top in SCOPE:
        for dp, dns, fns in os.walk(os.path.join(root, top)):
            dns[:] = sorted(dns)
            for fn in sorted(fns):
                p = os.path.join(dp, fn)
                rel = os.path.relpath(p, root).replace(os.sep, "/")
                if is_test_file(rel):
                    continue
                lang = language(p)
                if lang:
                    out.append((rel, lang))
    return out


def _cut_trailing_comment(line, marker, quotes):
    """Drop a trailing comment that starts outside quotes. `marker` "//" (Rust, JS) or "#" (shell: only after a blank)."""
    q = None
    i = 0
    while i < len(line):
        c = line[i]
        if q:
            if c == "\\":
                i += 2
                continue
            if c == q:
                q = None
        elif c in quotes:
            q = c
        elif line.startswith(marker, i) and (marker != "#" or i == 0 or line[i - 1] in " \t"):
            return line[:i]
        i += 1
    return line


def _line_hits(rel, lineno, code, kinds_seen, out):
    for kind, rx in ((CRED, RE_CRED), (STORE, RE_STORE), (PSENV, RE_PS_SHELL), (PSENV, RE_PS_LIST),
                     (PSENV, RE_PROC_ENV), (PSENV, RE_ENV_LIT)):
        if rx.search(code) and (lineno, kind) not in kinds_seen:
            kinds_seen.add((lineno, kind))
            out.append((rel, lineno, kind))


def _scan_lines(rel, lang, text):
    out, seen = [], set()
    lines = text.splitlines()
    in_block = False
    skip_test_mod = False
    pending_cfg_test = False
    for idx, raw in enumerate(lines):
        lineno = idx + 1
        s = raw.strip()
        if lang == "rust":
            if skip_test_mod:
                if raw.rstrip() == "}":
                    skip_test_mod = False
                continue
            if in_block:
                if "*/" in raw:
                    in_block = False
                continue
            if s.startswith("/*"):
                in_block = "*/" not in s
                continue
            if RE_CFG_TEST.match(raw):
                pending_cfg_test = True
                continue
            if pending_cfg_test:
                if not s or s.startswith("//") or s.startswith("#["):
                    continue
                pending_cfg_test = False
                if RE_MOD_BLOCK.match(raw):
                    skip_test_mod = True
                    continue
            if s.startswith("//"):
                continue
            code = _cut_trailing_comment(raw, "//", '"')
            if RE_PS_NEW.search(code):
                window = " ".join(_cut_trailing_comment(l, "//", '"') for l in lines[idx:idx + 7])
                if RE_E_FLAG.search(window) and (lineno, PSENV) not in seen:
                    seen.add((lineno, PSENV))
                    out.append((rel, lineno, PSENV))
        elif lang == "js":
            if s.startswith("//") or s.startswith("*") or s.startswith("/*"):
                continue
            code = _cut_trailing_comment(raw, "//", "\"'`")
        elif lang == "cmd":
            if re.match(r"(?i)^(?:@?rem\b|::)", s):
                continue
            code = raw
        else:   # shell (heredoc bodies included: an embedded python argv list is caught by RE_PS_LIST)
            if s.startswith("#"):
                continue
            code = _cut_trailing_comment(raw, "#", "\"'")
        _line_hits(rel, lineno, code, seen, out)
    return out


def _flat(node):
    """Text of a str constant or an f-string (formatted parts as {})."""
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    if isinstance(node, ast.JoinedStr):
        return "".join(v.value if isinstance(v, ast.Constant) and isinstance(v.value, str) else "{}"
                       for v in node.values)
    return None


def _call_name(func):
    if isinstance(func, ast.Name):
        return func.id
    if isinstance(func, ast.Attribute):
        return func.attr
    return None


def _scan_python(rel, text):
    try:
        tree = ast.parse(text)
    except (SyntaxError, ValueError):
        return [(rel, 1, UNPARSED)]
    out, seen = [], set()

    def hit(node, kind):
        key = (node.lineno, kind)
        if key not in seen:
            seen.add(key)
            out.append((rel, node.lineno, kind))

    doc_ids = set()
    joined_parts = set()
    for n in ast.walk(tree):
        if isinstance(n, ast.Expr) and _flat(n.value) is not None:   # docstrings and bare string statements
            doc_ids.add(id(n.value))
        if isinstance(n, ast.JoinedStr):
            joined_parts.update(id(v) for v in n.values)
    for n in ast.walk(tree):
        if isinstance(n, (ast.Import, ast.ImportFrom)):
            names = [a.name for a in n.names] + ([n.module] if isinstance(n, ast.ImportFrom) and n.module else [])
            if any(x.split(".")[0] == "keyring" for x in names):
                hit(n, STORE)
        elif isinstance(n, (ast.List, ast.Tuple)) and n.elts:
            first = _flat(n.elts[0])
            if first is not None and first.rsplit("/", 1)[-1] == "ps" and any(
                    (_flat(e) or "") and re.fullmatch(r"-[A-Za-z]*E[A-Za-z]*", _flat(e) or "") for e in n.elts[1:]):
                hit(n, PSENV)
        elif isinstance(n, ast.Call) and _call_name(n.func) in SUBPROCESS_CALLS:
            for a in n.args:
                t = _flat(a)
                if t is not None and RE_PS_SHELL.search(t):
                    hit(a, PSENV)
        if id(n) in doc_ids or id(n) in joined_parts:
            continue
        t = _flat(n)
        if t is None:
            continue
        if RE_CRED.search(t):
            hit(n, CRED)
        if RE_STORE.search(t):
            hit(n, STORE)
        if RE_PROC_ENV.search(t) or t == "environ":
            hit(n, PSENV)
    return out


def scan_source(rel, lang, text):
    """[(relpath, line, kind)] of credential / credential-store / process-environment reads in one source text."""
    if lang == "python":
        return _scan_python(rel, text)
    return _scan_lines(rel, lang, text)


def census(root=REPO):
    pop = population(root)
    hits = []
    for rel, lang in pop:
        with open(os.path.join(root, rel), encoding="utf-8", errors="replace") as f:
            hits.extend(scan_source(rel, lang, f.read()))
    return pop, hits


PLANTED = [   # (name, language, source, kind that MUST be reported)
    ("planted/read.rs", "rust", 'let body = std::fs::read_to_string(dir.join(".credentials.json"))?;\n', CRED),
    ("planted/store.rs", "rust",
     'let o = Command::new("security").args(["find-generic-password", "-s", svc, "-w"]).output();\n', STORE),
    ("planted/ps.rs", "rust",
     'let o = std::process::Command::new("ps")\n    .args(["-ax", "-ww", "-E", "-o", "pid=,command="])\n'
     '    .output();\n', PSENV),
    ("planted/environ.rs", "rust", 'let raw = std::fs::read(format!("/proc/{pid}/environ"))?;\n', PSENV),
    ("planted/environ_join.rs", "rust", 'if let Ok(area) = std::fs::read(e.path().join("environ")) {\n', PSENV),
    ("planted/seed.sh", "shell", 'cp "$base/.credentials.json" "$fork/.credentials.json"\n', CRED),
    ("planted/store.sh", "shell", 'v="$(security find-generic-password -s "$svc" -w)"\n', STORE),
    ("planted/ps.sh", "shell", 'ps -axE -o pid=,command= | grep claude\n', PSENV),
    ("planted/heredoc.sh", "shell", 'python3 - <<\'PY\'\nout = run(["ps", "-ax", "-ww", "-E"])\nPY\n', PSENV),
    ("planted/ps.py", "python",
     'import subprocess\nout = subprocess.run(["ps", "-ax", "-ww", "-E", "-o", "pid=,command="], capture_output=True)\n',
     PSENV),
    ("planted/ps_shell.py", "python", 'import os\nos.system("ps -axE -o pid=,command=")\n', PSENV),
    ("planted/read.py", "python", 'import os\np = os.path.join(base, ".credentials.json")\n', CRED),
    ("planted/store.py", "python", 'import keyring\n', STORE),
    ("planted/environ.py", "python", 'pid = 1\nraw = open(f"/proc/{pid}/environ", "rb").read()\n', PSENV),
    ("planted/environ_join.py", "python",
     'import os\nwith open(os.path.join(pdir, "environ"), "rb") as f:\n    env = f.read()\n', PSENV),
    ("planted/store.cmd", "cmd", 'cmdkey /list\n', STORE),
    ("planted/claude_item.rs", "rust",
     'let q = item(c"Claude Code-credentials", Some(yes), None)?;\nlet r = call(c"SecItemCopyMatching")?;\n', STORE),
]

CLEAN = [     # (name, language, source) that must NOT be reported
    ("clean/doc.rs", "rust",
     '/// never reads `.credentials.json`; `security dump-keychain` was run once by hand\n'
     '// ps -axE is not used here\nfn f() {}\n'),
    ("clean/msg.rs", "rust", 'const MSG: &str = "the login is the Keychain item Claude Code-credentials-<8hex>";\n'),
    ("clean/testmod.rs", "rust",
     '#[cfg(test)]\n// fixtures\nmod tests {\n    const P: &str = ".credentials.json";\n}\nfn after() {}\n'),
    ("clean/trailing.rs", "rust", 'let n = 1; // never touches .credentials.json\n'),
    ("clean/doc.py", "python",
     '"""This module never runs ps -E and never opens .credentials.json."""\n# import keyring\n'
     'def check(label):\n    """ps -axE is not used"""\n    return label\ncheck("ps -E label only")\n'
     'X = \'["ps", "-ax", "-ww", "-E"]\' in "text"\n'),
    ("clean/ok.sh", "shell",
     '# seed .credentials.json (removed)\nps -ef | grep cysd\nps -o pid=,etime= -p "$pid"\n'
     'x=${v#prefix}  # ps -axE in a comment\n'),
    ("clean/ok.cmd", "cmd", 'REM cmdkey /list was used by hand once\n:: .credentials.json note\n'),
    ("clean/own_env.py", "python", 'import os\nh = os.environ.get("HOME", "")\nenv = dict(os.environ)\n'),
    ("clean/own_env.rs", "rust", 'let h = std::env::var("HOME").unwrap_or_default();\nlet all: Vec<_> = std::env::vars().collect();\n'),
]


class CredentialCensus(unittest.TestCase):
    def test_population_is_declared(self):
        pop = dict(population())
        for anchor, lang in (("cysjavis-pack/bin/cys-dept", "shell"), ("cysjavis-pack/bin/javis_preflight.py", "python"),
                             ("src/bin/cys.rs", "rust"), ("src/bin/cysd/governance.rs", "rust"),
                             ("src-tauri/src/main.rs", "rust")):
            self.assertEqual(pop.get(anchor), lang, "census population lost %s" % anchor)
        self.assertGreater(len(pop), 250, "census population collapsed to %d files" % len(pop))
        self.assertFalse([r for r in pop if is_test_file(r)], "a test file is in the population")

    def test_planted_reads_are_reported_and_clean_text_is_not(self):
        for name, lang, src, kind in PLANTED:
            kinds = {k for (_r, _l, k) in scan_source(name, lang, src)}
            self.assertIn(kind, kinds, "positive control %s: the scanner missed a planted %s read" % (name, kind))
        for name, lang, src in CLEAN:
            self.assertEqual(scan_source(name, lang, src), [], "negative control %s was reported" % name)

    def test_allow_rows_have_reasons(self):
        for key, (n, reason) in ALLOW.items():
            self.assertTrue(isinstance(n, int) and n > 0 and str(reason).strip(), "bad allow row %r" % (key,))

    def test_the_allowed_keychain_file_is_bound_to_its_one_service(self):
        rel = "src/approval_key.rs"
        with open(os.path.join(REPO, rel), encoding="utf-8") as f:
            text = f.read()
        own = 'c"%s"' % ONE_SERVICE[rel]
        self.assertFalse(other_service(rel, text), "the daemon's own key is not read under its one service")
        for what, changed in (
                ("Claude's login instead", text.replace(own, 'c"Claude Code-credentials"')),
                ("one login folder of Claude instead", text.replace(own, 'c"Claude Code-credentials-0a1b2c3d"')),
                ("Claude's login beside it", text.replace("text(SERVICE)?", 'text(c"Claude Code-credentials")?')),
                ("a name that only begins alike", text.replace(own, own[:-1] + '-2"')),
                ("a second service", text + '\nconst OTHER_SERVICE: &CStr = c"something";\n')):
            self.assertNotEqual(changed, text, what)
            self.assertTrue(other_service(rel, changed), "the allow row also covers: %s" % what)

    def test_tree_has_no_credential_store_or_process_environment_reads(self):
        pop, hits = census()
        counts = {}
        for rel, _line, kind in hits:
            counts[(rel, kind)] = counts.get((rel, kind), 0) + 1
        wrong = set()
        for rel in ONE_SERVICE:
            with open(os.path.join(REPO, rel), encoding="utf-8") as f:
                if other_service(rel, f.read()):
                    wrong.add(rel)
        bad = [h for h in hits if (h[0], h[2]) not in ALLOW or counts[(h[0], h[2])] > ALLOW[(h[0], h[2])][0] or h[0] in wrong]
        stale = [k for k in ALLOW if k not in counts]
        self.assertEqual(
            (bad, stale), ([], []),
            "R-S0-1 census over %d file(s): %d read(s) not allowed, %d stale allow row(s):\n%s"
            % (len(pop), len(bad), len(stale), "\n".join("  %s:%d %s" % h for h in bad)
               + "".join("\n  stale %s %s" % k for k in stale)))


# ─────────────────────────────────────────── R-S0-2 cys-dept grace ───────────────────────────────────────────

def _signal_of(args):
    if not args:
        return None
    a = args[0]
    if a == "-s" and len(args) > 1:
        a = "-" + args[1]
    if a == "-0":
        return "probe"
    if not a.startswith("-"):
        return "TERM"
    name = a[1:].upper()
    if name.startswith("SIG"):
        name = name[3:]
    return {"9": "KILL", "15": "TERM", "2": "INT", "1": "HUP"}.get(name, name)


class GracefulKillGrace(unittest.TestCase):
    def test_cys_dept_graceful_kill_waits_30_s_before_sigkill(self):
        if os.name == "nt":
            self.skipTest("POSIX branch only; the MINGW branch (taskkill) is not measured here")
        with open(os.path.join(BIN, "cys-dept"), encoding="utf-8") as f:
            src = f.read()
        m = re.search(r"(?ms)^graceful_kill\(\)\s*\{\n.*?^\}[ \t]*$", src)
        self.assertIsNotNone(m, "graceful_kill(){ .. } not found in cys-dept")
        with tempfile.TemporaryDirectory() as td:
            log = os.path.join(td, "events.log")
            script = ("LOG=\"$1\"\n"
                      "uname(){ echo Darwin; }\n"
                      "sleep(){ echo \"sleep $1\" >> \"$LOG\"; }\n"
                      "kill(){ echo \"kill $*\" >> \"$LOG\"; return 0; }\n"      # every probe answers "alive"
                      "taskkill(){ echo \"taskkill $*\" >> \"$LOG\"; return 0; }\n"
                      + m.group(0) + "\n"
                      "graceful_kill 4100000001\n")                               # a pid above every OS range
            r = subprocess.run(["bash", "-c", script, "rig", log], capture_output=True, text=True, timeout=30)
            self.assertEqual(r.returncode, 0, "graceful_kill under the fake clock failed: %s" % r.stderr[-400:])
            with open(log, encoding="utf-8") as f:
                events = [l.split() for l in f.read().splitlines() if l.strip()]
        t, signals = 0.0, []
        for ev in events:
            if ev[0] == "sleep":
                t += float(re.sub(r"[^0-9.]", "", ev[1]) or 0)
            elif ev[0] == "kill":
                sig = _signal_of(ev[1:])
                if sig != "probe":
                    signals.append((t, sig))
        self.assertTrue(signals, "graceful_kill sent no signal at all: %r" % events)
        self.assertNotEqual(signals[0][1], "KILL", "the first signal is SIGKILL: %r" % signals)
        early = [(at, s) for at, s in signals if s == "KILL" and at < 30.0]
        self.assertEqual(early, [], "SIGKILL after only %.1f s of waiting (M4 asks for 30 s): %r"
                         % (early[0][0] if early else 0, signals))


# ─────────────────────────────────────────── 1.4 (a) settings writer modes ───────────────────────────────────────────

def _mode(p):
    return stat.S_IMODE(os.stat(p).st_mode)


class SettingsWriterModes(unittest.TestCase):
    def setUp(self):
        if os.name == "nt":
            self.skipTest("POSIX file modes")

    def _settings(self, td, mode):
        p = os.path.join(td, "settings.json")
        with open(p, "w", encoding="utf-8") as f:
            f.write('{"hooks": {}}')
        os.chmod(p, mode)
        return p

    def test_atomic_write_text_keeps_a_0600_file_at_0600(self):
        import javis_lock
        with tempfile.TemporaryDirectory() as td:
            p = self._settings(td, 0o600)
            javis_lock.atomic_write_text(p, '{"hooks": {"x": []}}')
            self.assertEqual(_mode(p), 0o600, "atomic_write_text widened a 0600 file to %o" % _mode(p))

    def test_preflight_settings_rewrite_keeps_the_file_mode(self):
        import javis_preflight as pf
        with tempfile.TemporaryDirectory() as td:
            p = self._settings(td, 0o600)
            self.assertIsNone(pf._settings_rmw(p, lambda d: None))
            self.assertEqual(_mode(p), 0o600, "the preflight rewrite widened settings.json to %o" % _mode(p))

    def test_preflight_settings_backup_is_written_0600(self):
        import javis_preflight as pf
        with tempfile.TemporaryDirectory() as td:
            p = self._settings(td, 0o644)
            self.assertIsNone(pf._settings_rmw(p, lambda d: None))
            b = p + ".bak-preflight"
            self.assertTrue(os.path.isfile(b), "no backup written")
            self.assertEqual(_mode(b), 0o600, "the settings backup is %o, wider than 0600" % _mode(b))



class SettingsBackupIsWhole(unittest.TestCase):
    """Head ruling HEAD-RULING-A4578-S0-R1-684.md F6 (codex 9): a partial backup never carries the final name. RED on c923af12:
    the backup was made at its final name before the copy, so a copy that failed half way stayed there, the next run took it
    for the first backup and wrote over settings.json (the only whole copy was gone)."""

    def test_a_copy_that_fails_half_way_leaves_no_backup_and_a_retry_backs_up_the_whole_original(self):
        import javis_preflight as pf
        with tempfile.TemporaryDirectory() as td:
            p = os.path.join(td, "settings.json")
            original = ('{"hooks": {}, "pad": "%s"}' % ("x" * 4096)).encode()
            with open(p, "wb") as f:
                f.write(original)
            real = pf.shutil.copyfileobj

            def half(src, dst, *a, **k):
                dst.write(src.read(len(original) // 2))
                raise OSError(28, "No space left on device (A4578 F6, injected)")

            pf.shutil.copyfileobj = half
            try:
                err = pf._settings_rmw(p, lambda d: d.update({"x": 1}))
            finally:
                pf.shutil.copyfileobj = real
            self.assertIsNotNone(err, "the write went on after the backup failed")
            with open(p, "rb") as f:
                self.assertEqual(f.read(), original, "settings.json changed although its backup failed")
            self.assertFalse(os.path.exists(p + ".bak-preflight"), "a partial backup carries the final name")
            self.assertEqual([n for n in os.listdir(td) if n.startswith(".tmp")], [], "the temporary copy was left behind")
            self.assertIsNone(pf._settings_rmw(p, lambda d: d.update({"x": 1})), "the retry failed")
            with open(p + ".bak-preflight", "rb") as f:
                self.assertEqual(f.read(), original, "the retry's backup is not the whole original")

    def test_a_folder_without_hard_links_still_gets_the_whole_backup_and_the_write(self):
        """Head 12-16 after R1FIX 14b8b3c5: v0.15.5 registered the hooks in a POSIX folder where hard links fail; there the backup
        is published by rename while none exists (the settings lock is held). RED at 14b8b3c5: no backup and no write."""
        import json
        import javis_preflight as pf
        with tempfile.TemporaryDirectory() as td:
            p = os.path.join(td, "settings.json")
            original = b'{"hooks": {}}'
            with open(p, "wb") as f:
                f.write(original)
            real = pf.os.link
            seen = []

            def no_link(src, dst, *a, **k):
                if not os.path.basename(src).startswith(".tmp-bak-preflight-"):
                    return real(src, dst, *a, **k)
                seen.append(dst)
                raise OSError(1, "Operation not permitted (A4578 F6, injected: no hard links in this folder)")

            pf.os.link = no_link
            try:
                err = pf._settings_rmw(p, lambda d: d.update({"x": 1}))
            finally:
                pf.os.link = real
            self.assertEqual(seen, [p + ".bak-preflight"], "fixture: the backup link was not tried")
            self.assertIsNone(err, "a folder without hard links ended with no write: %r" % (err,))
            with open(p + ".bak-preflight", "rb") as f:
                self.assertEqual(f.read(), original, "the backup is not the whole original")
            with open(p, encoding="utf-8") as f:
                self.assertEqual(json.load(f).get("x"), 1, "settings.json was not written")
            self.assertEqual([n for n in os.listdir(td) if n.startswith(".tmp")], [], "the temporary copy was left behind")

    def test_a_backup_that_cannot_be_made_or_read_stops_the_write(self):
        """Head ruling HEAD-RULING-A4578-S0-R2-684.md L3 (codex 5): after publishing, the backup must be a real file that can be
        read, or the write stops with the reason; FileExistsError is caught at the publish step only. RED at 14b8b3c5: an error at
        the temporary name, and a dangling link at the final name, both went on to write settings.json with no backup."""
        import javis_preflight as pf
        for case in ("temporary name", "dangling link"):
            with tempfile.TemporaryDirectory() as td:
                p = os.path.join(td, "settings.json")
                original = b'{"hooks": {}}'
                with open(p, "wb") as f:
                    f.write(original)
                b = p + ".bak-preflight"
                real = pf.tempfile.mkstemp

                def no_name(*a, **k):
                    if k.get("prefix") != ".tmp-bak-preflight-":
                        return real(*a, **k)
                    raise FileExistsError(17, "No usable temporary file name found (A4578 L3, injected)")

                if case == "dangling link":
                    os.symlink(os.path.join(td, "gone"), b)
                else:
                    pf.tempfile.mkstemp = no_name
                try:
                    err = pf._settings_rmw(p, lambda d: d.update({"x": 1}))
                finally:
                    pf.tempfile.mkstemp = real
                self.assertIsNotNone(err, "%s: the write went on with no readable backup" % case)
                with open(p, "rb") as f:
                    self.assertEqual(f.read(), original, "%s: settings.json changed" % case)
                self.assertEqual([n for n in os.listdir(td) if n.startswith(".tmp")], [], "%s: a temporary file was left" % case)
                if case == "dangling link":
                    self.assertTrue(os.path.islink(b) and not os.path.exists(b), "the dangling link was touched")


# ─────────────────────────────────── A4688 proof: the environment guard leaves no trace ───────────────────────────────────

_PROBE_VAR = "A4688_PROBE"
_DRIVER_HEAD = r'''
import builtins, hashlib, importlib.util, os, re, subprocess, sys, time
spec = importlib.util.spec_from_file_location("pf", %(pf)r)
pf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pf)
CFG, OTHER, CWD = %(cfg)r, %(other)r, %(cwd)r
SEED = ["--seed-trust", "--config", CFG, "--cwd", CWD]
_real_capture = pf._run_capture
H = %(h)r
def holds(text):
    # yes/no: the text holds the planted marker. This driver knows only the marker's SHA-256, and its own source never spells
    # the variable name followed by "=", so its own command line in `ps -E` output cannot answer for the planted process.
    if isinstance(text, bytes):
        text = text.decode("utf-8", "replace")
    pat = %(var)r + "=([^\\s\\x00]+)"
    return int(any(hashlib.sha256(m.group(1).encode()).hexdigest() == H for m in re.finditer(pat, text or "")))
seen = {"probe_var": 0}
def _watching_capture(cmd, *a, **k):
    rc, out, err = _real_capture(cmd, *a, **k)
    if cmd[:1] == ["ps"] and "-E" in cmd and holds(out):
        seen["probe_var"] = 1          # macOS: the guard's ps -E output held the planted environment
    return rc, out, err
pf._run_capture = _watching_capture
_real_open = builtins.open
def _watching_open(p, *a, **k):
    if isinstance(p, str) and p.endswith("/environ"):
        try:
            with _real_open(p, "rb") as g:
                if holds(g.read()):
                    seen["probe_var"] = 1  # Linux: the guard opened the planted process's /proc environ
        except OSError:
            pass
    return _real_open(p, *a, **k)
if sys.platform.startswith("linux"):
    builtins.open = _watching_open
_real_run = subprocess.run
def _ps_then_raise(kind):
    # head ruling S0-R1 F7: the failure is injected on the ps -E call (the one whose output holds environments); the
    # argv-only ps before it runs as it is
    def run(cmd, *a, **k):
        r = _real_run(cmd, *a, **k)
        if list(cmd[:1]) == ["ps"] and "-E" in cmd:
            if kind == "timeout":
                e = subprocess.TimeoutExpired(cmd, 15, output=r.stdout, stderr=r.stderr)
            else:
                e = subprocess.CalledProcessError(1, cmd, output=r.stdout, stderr=r.stderr)
            print("exception_carried_chars=%%d exception_holds_marker=%%d" %% (len(e.output or ""), holds(e.output)))
            raise e
        return r
    return run
'''
_CASES = {
    # case: (where the fake claude runs, driver body)
    "passes": ("other", 'print("seen_other=%d" % (pf.claude_procs_for_config(OTHER)[0] or 0))\n'
                        'rc = pf._seed_trust_main(SEED); print("probe_var_seen=%d" % seen["probe_var"]); sys.exit(rc)'),
    "refuses": ("cfg", 'print("seen_cfg=%d" % (pf.claude_procs_for_config(CFG)[0] or 0))\n'
                       'rc = pf._seed_trust_main(SEED); print("probe_var_seen=%d" % seen["probe_var"]); sys.exit(rc)'),
    "parse_raises": ("cfg", '_real = pf._count_claude_in_ps_lines\n'
                            'def boom(*a, **k):\n    _real(*a, **k)\n    raise RuntimeError("A4688 injected parse failure")\n'
                            'pf._count_claude_in_ps_lines = boom\n'
                            'sys.exit(pf._seed_trust_main(SEED))'),
    "ps_raises": ("cfg", 'subprocess.run = _ps_then_raise("error")\nsys.exit(pf._seed_trust_main(SEED))'),
    "ps_times_out": ("cfg", 'subprocess.run = _ps_then_raise("timeout")\nrc = pf._seed_trust_main(SEED)\n'
                            'subprocess.run = _real_run\n'
                            'r2 = _real_capture(["ps", "-ax", "-ww", "-E", "-o", "pid=,command="], timeout=0.0001)\n'
                            'print("real_timeout_rc=%d text=%s" % (r2[0], r2[2]))\nsys.exit(rc)'),
    "seed_times_out": ("cfg", '_real = pf.claude_procs_for_config\n'
                              'def slow(*a, **k):\n    r = _real(*a, **k)\n    time.sleep(4)\n    return r\n'
                              'pf.claude_procs_for_config = slow\n'
                              'rc = pf._seed_trust_main(SEED); print("probe_var_seen=%d" % seen["probe_var"]); sys.exit(rc)'),
}


def _scan_for(marker, root, texts):
    """Where the marker is: the names of the texts that hold it, and every file (by path or by content) under root.
    Symbolic links are not followed (the fake `claude` link points at this Python)."""
    hits = [name for name, text in texts.items() if marker in (text or "")]
    m = marker.encode()
    files = 0
    for dp, _dns, fns in os.walk(root, followlinks=False):
        for fn in fns:
            p = os.path.join(dp, fn)
            if os.path.islink(p) or not os.path.isfile(p):
                continue
            files += 1
            with open(p, "rb") as f:
                body = f.read()
            if marker in p or m in body:
                hits.append(os.path.relpath(p, root))
    return hits, files


class SeedTrustGuardLeavesNoTrace(unittest.TestCase):
    """CEO A4688. The marker is made here and lives only in the planted process's environment and in this process."""

    def _scratch(self):
        import secrets
        import shutil
        root = tempfile.mkdtemp(prefix="a4688-")
        self.addCleanup(shutil.rmtree, root, True)
        home, tmp, bindir = (os.path.join(root, d) for d in ("home", "tmp", "bin"))
        cfg, other, cwd = (os.path.join(home, d) for d in ("cfg", "cfg-other", "work"))
        for d in (home, tmp, bindir, cfg, other, cwd):
            os.makedirs(d)
        for d in (cfg, other):      # a document to protect: without one seed_trust skips the guard ("no-probe")
            with open(os.path.join(d, ".claude.json"), "w", encoding="utf-8") as f:
                f.write('{"projects": {}}\n')
        return root, home, tmp, bindir, cfg, other, cwd, "A4688M" + secrets.token_hex(12)

    def _plant(self, bindir, folder, marker):
        import time
        fake = os.path.join(bindir, "claude")
        if not os.path.lexists(fake):
            # a framework Python (Apple's, python.org's) starts itself anew under its own name and `claude` is gone: plant the program that really runs
            me = subprocess.run(["ps", "-ww", "-o", "comm=", "-p", str(os.getpid())], capture_output=True, text=True).stdout.strip()
            os.symlink(me if os.path.isabs(me) and os.path.isfile(me) else os.path.realpath(sys.executable), fake)
        p = subprocess.Popen([fake, "-I", "-c", "import time; time.sleep(120)"],
                             env={"PATH": "/usr/bin:/bin", "CLAUDE_CONFIG_DIR": folder, _PROBE_VAR: marker},
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(lambda: (p.kill(), p.wait()))
        if sys.platform == "darwin":
            for _ in range(60):
                r = subprocess.run(["ps", "-ww", "-E", "-o", "command=", "-p", str(p.pid)], capture_output=True, text=True)
                if (_PROBE_VAR + "=") in r.stdout:
                    break
                time.sleep(0.05)
            else:
                self.fail("the planted process never showed its environment to ps -E")
        return p

    def _run(self, case, extra_env=None):
        where, body = _CASES[case]
        root, home, tmp, bindir, cfg, other, cwd, marker = self._scratch()
        self._plant(bindir, cfg if where == "cfg" else other, marker)
        import hashlib
        code = _DRIVER_HEAD % {"pf": os.path.join(BIN, "javis_preflight.py"), "cfg": cfg, "other": other, "cwd": cwd,
                               "var": _PROBE_VAR, "h": hashlib.sha256(marker.encode()).hexdigest()} + body + "\n"
        env = {"PATH": "/usr/bin:/bin", "HOME": home, "TMPDIR": tmp, "PYTHONIOENCODING": "utf-8"}
        env.update(extra_env or {})
        r = subprocess.run([sys.executable, "-I", "-B", "-c", code], env=env, capture_output=True, timeout=180)
        out, err = r.stdout.decode("utf-8", "replace"), r.stderr.decode("utf-8", "replace")
        hits, files = _scan_for(marker, root, {"stdout": out, "stderr": err})
        self.assertEqual(hits, [], "%s: the marker of the planted environment is in %s" % (case, hits))
        self.assertGreaterEqual(files, 2, "%s: the two placeholder documents were not searched" % case)
        self.assertNotIn("no-probe", out, "%s: seed_trust skipped the guard" % case)
        return r.returncode, out, err

    def test_positive_control_the_search_finds_the_marker_where_it_was_written(self):
        root, home, _tmp, _bin, _cfg, _other, _cwd, marker = self._scratch()
        with open(os.path.join(home, "planted-on-purpose.txt"), "w", encoding="utf-8") as f:
            f.write("x" + marker + "y")
        hits, files = _scan_for(marker, root, {"stdout": "a " + marker, "stderr": "nothing"})
        # 3 files: the planted one and the two placeholder .claude.json documents (which do not hold the marker)
        self.assertEqual((sorted(hits), files), (sorted(["stdout", os.path.join("home", "planted-on-purpose.txt")]), 3))

    def test_guard_passes(self):
        rc, out, _err = self._run("passes")
        self.assertIn("seen_other=1", out, "the guard did not count the planted process on its own folder")
        self.assertIn("probe_var_seen=1", out, "ps -E did not hand the planted environment to the guard")
        self.assertEqual(rc, 0, out)
        self.assertIn("seed-trust: OK", out)

    def test_guard_refuses(self):
        rc, out, _err = self._run("refuses")
        self.assertIn("seen_cfg=1", out, "the guard did not count the planted process")
        self.assertIn("probe_var_seen=1", out)
        self.assertEqual(rc, 2, out)
        self.assertIn("seed-trust: REFUSE", out)

    @unittest.skipUnless(sys.platform == "darwin", "the ps parser is the macOS path (Linux reads /proc) - NOT RUN off macOS")
    def test_guard_fails_when_the_parse_raises(self):
        rc, out, err = self._run("parse_raises")
        self.assertIn("A4688 injected parse failure", out + err, "the failure did not happen where it was injected")
        self.assertIn("Traceback", err, "no traceback was printed, so none was searched")
        self.assertNotEqual(rc, 0)

    @unittest.skipUnless(sys.platform == "darwin", "ps -E is the macOS path (Linux reads /proc) - NOT RUN off macOS")
    def test_guard_fails_when_ps_raises_with_its_output(self):
        rc, out, _err = self._run("ps_raises")
        self.assertRegex(out, r"exception_carried_chars=[1-9]", "the injected exception carried no output")
        self.assertIn("exception_holds_marker=1", out, "the injected exception did not hold the planted environment")
        self.assertEqual(rc, 2, out)

    @unittest.skipUnless(sys.platform == "darwin", "ps -E is the macOS path (Linux reads /proc) - NOT RUN off macOS")
    def test_guard_times_out_in_ps(self):
        rc, out, _err = self._run("ps_times_out")
        self.assertRegex(out, r"exception_carried_chars=[1-9]", "the injected timeout carried no output")
        self.assertIn("exception_holds_marker=1", out, "the injected timeout did not hold the planted environment")
        self.assertRegex(out, r"real_timeout_rc=127 text=runner error: .*timed out", "the real ps timeout path did not run")
        self.assertEqual(rc, 2, out)

    def test_guard_times_out_as_a_whole_seed(self):
        rc, out, _err = self._run("seed_times_out", {"CYS_SEED_TRUST_TIMEOUT": "1"})
        self.assertIn("timeout(", out, "the seed did not time out")
        self.assertEqual(rc, 2, out)

    @unittest.skipUnless(sys.platform.startswith("linux"), "the /proc/<pid>/environ variant runs on Linux only - NOT RUN on the Mac")
    def test_linux_proc_environ_variant_refuses_without_a_trace(self):
        rc, out, _err = self._run("refuses")
        self.assertIn("seen_cfg=1", out)
        self.assertEqual(rc, 2, out)


if __name__ == "__main__":
    unittest.main()

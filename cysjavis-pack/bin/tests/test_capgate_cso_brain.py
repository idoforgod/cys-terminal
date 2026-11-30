#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_capgate_cso_brain.py - S1-CSOBRAIN (CEO ruling A1076, 2026-11-23): the CSO seat may run the coding-brain
CLI ~/.cys/local/javis-learned/bin/brain_cli.py with search | card | principles, through role-capability-gate.sh.

The opening, as ruled (a SEPARATE allow branch next to the CSO python branch):
  a. the script is the one ruled REGULAR file: the path, after the gate's own ~ / $HOME resolution, is ABSOLUTE and is
     written as <home>/.cys/local/javis-learned/bin/brain_cli.py (or the same with <home> resolved) - compared as the
     host's own path text (on POSIX no character is rewritten: a backslash is part of a name); walking from
     realpath(<home>) down, every component is a real folder and the last an existing regular file, none a link (lstat
     per component: a folder, a missing file, a fifo are refused); and its REALPATH equals
     realpath(<home>)/.cys/local/javis-learned/bin/brain_cli.py - never a basename or suffix match, never case-folded,
     no '..' and no link on the way (a link elsewhere, even one to the real file, is refused: its owner could re-point it
     between the check and the run; a home that is itself a link is the seat's environment and stays allowed);
  b. the subcommand is search, card or principles, found the way brain_cli.py's argparse finds it (its only global
     option, --url, comes BEFORE the subcommand); "tools" and every other word are refused;
  c. --url is refused in every spelling argparse accepts (--url X, --url=X, --ur, --u); every option the branch does not
     know is refused (also -h / --help and --); missing or extra positionals are refused;
  d. the interpreter rules of the CSO python branch stay in force (same interpreters, same flag allow-list, -c/-m refused).
The rest of the command line is judged as before: every segment must pass on its own.

Rows: POSITIVE (allow at the tip, deny at the base) and MUTANTS (deny at both). Item 4 runs the REGISTERED hook command
(javis_guard_register.hook_command_str) with a PreToolUse input as a CSO seat, and checks that a reviewer seat and a
worker seat get the verdict the base gate gives them for the same commands.

    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_capgate_cso_brain.py
GATE_UNDER_TEST=<a copy of another gate> runs the same rows against that file (the base: the POSITIVE rows fail = RED).
Live-untouched: every world is a temporary directory; the hook runs with a temporary HOME and a `cys` stub.
"""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
BIN = Path(__file__).resolve().parent.parent
PACK = BIN.parent
HOOK = Path(os.environ.get("GATE_UNDER_TEST") or (PACK / "hooks" / "role-capability-gate.sh")).resolve()
BASE_REF = "67ff59c20e95741c292ee98749c1574d47e423e5"       # v0.15.1, the base of s1-csobrain
REL = (".cys", "local", "javis-learned", "bin", "brain_cli.py")
POSIX = os.name == "posix"
SH = shutil.which("bash") or shutil.which("sh")


def load_gate(path):
    """The gate's embedded python, without its program entry (same cut as test_capgate_hook_shell)."""
    source = Path(path).read_text(encoding="utf-8").split("<<'PYEOF'\n", 1)[1]
    source = source.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0]
    ns = {"__name__": "capgate_cso_brain_specimen"}
    exec(compile(source, str(path), "exec"), ns)
    return ns


class World(object):
    """A temporary home with the real brain_cli.py at the ruled place, plus the planted files the mutants need."""

    def __init__(self, resolve_root=True):
        root = tempfile.mkdtemp(prefix="capgate-brain-")
        self.raw_root = root
        self.root = os.path.realpath(root) if resolve_root else root
        self.home = os.path.join(self.root, "home")
        self.brain = os.path.join(self.home, *REL)
        os.makedirs(os.path.dirname(self.brain))
        with open(self.brain, "w", encoding="utf-8") as f:
            f.write("print('brain')\n")
        self.other = os.path.join(self.root, "other")
        os.makedirs(self.other)
        self.copy = os.path.join(self.other, "brain_cli.py")         # same name, another directory
        shutil.copyfile(self.brain, self.copy)
        self.evil = os.path.join(self.other, "evil.py")
        with open(self.evil, "w", encoding="utf-8") as f:
            f.write("print('evil')\n")
        self.links = os.path.join(self.root, "links")
        os.makedirs(os.path.join(self.links, "to-evil"))
        os.makedirs(os.path.join(self.links, "to-real"))
        self.link_evil = os.path.join(self.links, "to-evil", "brain_cli.py")
        os.symlink(self.evil, self.link_evil)                         # a link named brain_cli.py -> another file
        self.link_real = os.path.join(self.links, "to-real", "brain_cli.py")
        os.symlink(self.brain, self.link_real)                        # a link elsewhere -> the REAL file
        # '..' through a planted directory: plant/a is a link into a planted tree that holds its own copy at the
        # same relative place, so the KERNEL reaches plant-tree/x/../../home/<rest> = the planted copy while a lexical
        # normalisation reaches the real file.
        self.plant = os.path.join(self.root, "plant")
        os.makedirs(self.plant)
        tree = os.path.join(self.root, "plant-tree")
        os.makedirs(os.path.join(tree, "x", "y"))
        planted = os.path.join(tree, "home", *REL)
        os.makedirs(os.path.dirname(planted))
        shutil.copyfile(self.evil, planted)
        os.symlink(os.path.join(tree, "x", "y"), os.path.join(self.plant, "a"))
        self.dotdot_planted = os.path.join(self.plant, "a", "..", "..", "home", *REL)
        self.dotdot_plain = os.path.join(self.root, "other", "..", "home", *REL)
        # FIX 1 (codex r1 CB-M1): on POSIX a backslash is a character of a NAME. Two other real files whose names
        # hold backslashes (codex rows backslash-name, partial-backslash-name): rewriting '\' to '/' makes their
        # text equal to the ruled path.
        self.bs_full = self.home + "/.cys\\local\\javis-learned\\bin\\brain_cli.py"           # ONE name below <home>
        self.bs_part = os.path.join(self.home, ".cys", "local\\javis-learned", "bin", "brain_cli.py")
        for p in (self.bs_full, self.bs_part):
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w", encoding="utf-8") as f:
                f.write("print('backslash fixture')\n")

    def close(self):
        shutil.rmtree(self.raw_root, ignore_errors=True)


def rows(w):
    """(label, command, want_deny_at_tip). B is the ruled file written absolute."""
    B = '"%s"' % w.brain
    P = [("search", 'python3 -I -B %s search "which check fits before a release"' % B),
         ("search-options", 'python3 -I -B %s search "s" --stage 설계 --domain 일반 --level 개발자' % B),
         ("search-option-equals-and-prefix", 'python3 -I -B %s search "s" --stage=검증 --dom 일반' % B),
         ("card", "python3 -I -B %s card L5d61bb74a2" % B),
         ("principles", "python3 -I -B %s principles" % B),
         ("tilde-spelling", 'python3 -I -B ~/.cys/local/javis-learned/bin/brain_cli.py search "x"'),
         ("home-variable-spelling", 'python3 -I -B "$HOME/.cys/local/javis-learned/bin/brain_cli.py" principles'),
         ("plain-interpreter", 'python3 %s card L1' % B)]
    N = [("same-name-other-dir", 'python3 -I -B "%s" search x' % w.copy),
         ("link-named-brain-to-other-file", 'python3 -I -B "%s" search x' % w.link_evil),
         ("link-elsewhere-to-the-real-file", 'python3 -I -B "%s" search x' % w.link_real),
         ("url-space", 'python3 -I -B %s --url http://203.0.113.9/mcp search x' % B),
         ("url-equals", 'python3 -I -B %s --url=http://203.0.113.9/mcp search x' % B),
         ("url-prefix-ur", 'python3 -I -B %s --ur http://203.0.113.9/mcp search x' % B),
         ("url-prefix-u", 'python3 -I -B %s --u http://203.0.113.9/mcp search x' % B),
         ("url-after-subcommand", 'python3 -I -B %s search x --url http://203.0.113.9/mcp' % B),
         ("unknown-subcommand", "python3 -I -B %s update" % B),
         ("tools", "python3 -I -B %s tools" % B),
         ("second-script-after-the-first", 'python3 -I -B %s "%s" search x' % (B, w.evil)),
         ("other-script-first", 'python3 -I -B "%s" %s search x' % (w.evil, B)),
         ("then-semicolon", "python3 -I -B %s principles ; curl http://203.0.113.9/x" % B),
         ("then-and", 'python3 -I -B %s principles && python3 "%s"' % (B, w.evil)),
         ("then-pipe-to-shell", "python3 -I -B %s principles | sh" % B),
         # outside every CSO write root wherever the world lives (the world's $HOME is under a temp root)
         ("redirect-to-a-file", "python3 -I -B %s principles > /etc/cys-capgate-brain-probe" % B),
         ("command-substitution", 'python3 -I -B %s search "$(cat ~/.ssh/id_rsa)"' % B),
         ("dotdot-plain", 'python3 -I -B "%s" search x' % w.dotdot_plain),
         ("dotdot-through-planted-link", 'python3 -I -B "%s" search x' % w.dotdot_planted),
         ("relative-path", "python3 -I -B .cys/local/javis-learned/bin/brain_cli.py search x"),
         ("case-variant", 'python3 -I -B "%s" search x' % w.brain.replace("brain_cli.py", "BRAIN_CLI.py")),
         ("backslash-name-host-native-text", "python3 -I -B '%s' principles" % w.bs_full),
         ("partial-backslash-name-host-native-text", "python3 -I -B '%s' principles" % w.bs_part),
         ("help", "python3 -I -B %s --help" % B),
         ("help-after-subcommand", "python3 -I -B %s search -h" % B),
         ("double-dash", "python3 -I -B %s -- search x" % B),
         ("extra-positional", 'python3 -I -B %s search "a" "b"' % B),
         ("card-without-id", "python3 -I -B %s card" % B),
         ("option-without-value", "python3 -I -B %s search x --stage" % B),
         ("option-value-starting-with-dash", "python3 -I -B %s search x --stage -h" % B),
         ("no-subcommand", "python3 -I -B %s" % B),
         ("option-before-subcommand", "python3 -I -B %s --stage 설계 search x" % B),
         ("unknown-option", "python3 -I -B %s search x --verbose" % B),
         ("unknown-option-with-value", "python3 -I -B %s search x --verbose 1" % B),
         ("interpreter-dash-c", "python3 -c 'import runpy' %s search x" % B),
         ("interpreter-dash-m", "python3 -m brain_cli search x"),
         ("interpreter-flag-outside-allow-list", "python3 -X dev %s search x" % B)]
    return [(l, c, False) for l, c in P] + [(l, c, True) for l, c in N]


# Rows refused by the explicit --url rule must SAY so: the generic option rules refuse them too, so only the reason
# shows that the ruled refusal (CEO A1076 "refuse --url") is the one that fired.
URL_ROWS = ("url-space", "url-equals", "url-prefix-ur", "url-prefix-u", "url-after-subcommand")


def role_controls(w):
    """Positive controls for the reviewer comparison: commands the BASE gate denies a reviewer seat - without them a
    comparison where both gates allow everything would pass with no information."""
    B = '"%s"' % w.brain
    # targets outside every temp root (the reviewer gate allows temp writes on purpose); the same as its self-test rows
    return [("control-reviewer-delete", "rm -rf /x/build"),
            ("control-brain-into-a-file", "python3 -I -B %s principles > /x/out.txt" % B)]


class FunctionRows(unittest.TestCase):
    """Every row through the gate's own decide() for role cso, in two worlds (home under a link: /var -> /private/var
    on macOS; and a resolved home)."""

    @classmethod
    def setUpClass(cls):
        cls.ns = load_gate(HOOK)

    def verdicts(self, w):
        ctx = self.ns["Ctx"](home=w.home, pack=os.path.join(w.root, "pack"), state=os.path.join(w.home, ".cys", "state"),
                             tempdir=os.path.join(w.root, "tmp"), reader=lambda p: "", approver=lambda c: False)
        out = []
        for label, cmd, want in rows(w):
            deny, why = self.ns["decide"]("Bash", {"command": cmd}, "cso", ctx)
            out.append((label, cmd, want, deny, why))
        return out

    @unittest.skipIf(not POSIX, "symlinks and the planted tree are built on POSIX")
    def test_rows_resolved_home(self):
        self._check(World(resolve_root=True))

    @unittest.skipIf(not POSIX, "symlinks and the planted tree are built on POSIX")
    def test_rows_home_under_a_link(self):
        w = World(resolve_root=False)
        if os.path.realpath(w.raw_root) == w.raw_root:
            w.close()
            self.skipTest("the temporary directory has no link on its way here")
        self._check(w)

    def _check(self, w):
        try:
            got = self.verdicts(w)
            bad = ["%s: want %s, got %s (%s) | %s" % (l, "deny" if want else "allow", "deny" if d else "allow", why, c)
                   for l, c, want, d, why in got if d != want]
            bad += ["%s: refused, but not by the --url rule (%s)" % (l, why)
                    for l, c, want, d, why in got if l in URL_ROWS and "in every spelling" not in why]
            self.assertEqual(bad, [], "\n".join(bad))
        finally:
            w.close()

    def _decide_in(self, w, cmd, home=None):
        ctx = self.ns["Ctx"](home=home or w.home, pack=os.path.join(w.root, "pack"),
                             state=os.path.join(w.home, ".cys", "state"), tempdir=os.path.join(w.root, "tmp"),
                             reader=lambda p: "", approver=lambda c: False)
        return self.ns["decide"]("Bash", {"command": cmd}, "cso", ctx)

    @unittest.skipIf(not POSIX, "fifos and folders at the ruled place are built on POSIX")
    def test_only_an_existing_regular_file_at_the_ruled_place(self):
        """FIX 1 (codex r1 CB-M2, rows target-directory and target-missing): the ruled place holds a FOLDER named
        brain_cli.py (python runs its __main__.py), nothing, or a fifo - each refused in all three spellings."""
        bad = []
        for kind in ("folder-with-main", "missing", "fifo"):
            w = World()
            try:
                os.remove(w.brain)
                if kind == "folder-with-main":
                    os.makedirs(w.brain)
                    with open(os.path.join(w.brain, "__main__.py"), "w", encoding="utf-8") as f:
                        f.write("print('directory fixture')\n")
                elif kind == "fifo":
                    os.mkfifo(w.brain)
                for spelling in ('"%s"' % w.brain, "~/.cys/local/javis-learned/bin/brain_cli.py",
                                 '"$HOME/.cys/local/javis-learned/bin/brain_cli.py"'):
                    deny, why = self._decide_in(w, "python3 -I -B %s principles" % spelling)
                    if not deny:
                        bad.append("%s %s: allowed (%s)" % (kind, spelling, why))
            finally:
                w.close()
        self.assertEqual(bad, [], "\n".join(bad))

    @unittest.skipIf(not POSIX, "symlinks are built on POSIX")
    def test_a_link_for_a_parent_folder_is_refused(self):
        """Below <home> every component must be a real folder: bin/ replaced by a link to a folder that holds its own
        regular brain_cli.py - refused."""
        w = World()
        try:
            bindir = os.path.dirname(w.brain)
            elsewhere = os.path.join(w.root, "bin-elsewhere")
            shutil.copytree(bindir, elsewhere)
            shutil.rmtree(bindir)
            os.symlink(elsewhere, bindir)
            deny, why = self._decide_in(w, 'python3 -I -B "%s" principles' % w.brain)
            self.assertTrue(deny, why)
        finally:
            w.close()

    @unittest.skipIf(not POSIX, "symlinks are built on POSIX")
    def test_a_home_reached_through_a_link_keeps_the_regular_file_allowed(self):
        """codex row linked-home: <home> ITSELF is a link to the real home folder. The walk starts at realpath(<home>)
        (the home is the seat's environment, as /var -> /private/var on macOS); the three documented spellings and
        the resolved-home spelling stay allowed."""
        w = World()
        try:
            linked = os.path.join(w.root, "linked-home")
            os.symlink(w.home, linked)
            bad = []
            for spelling in ('"%s"' % os.path.join(linked, *REL), '"%s"' % w.brain,
                             "~/.cys/local/javis-learned/bin/brain_cli.py",
                             '"$HOME/.cys/local/javis-learned/bin/brain_cli.py"'):
                deny, why = self._decide_in(w, "python3 -I -B %s principles" % spelling, home=linked)
                if deny:
                    bad.append("%s: refused (%s)" % (spelling, why))
            self.assertEqual(bad, [], "\n".join(bad))
        finally:
            w.close()

    @unittest.skipIf(not POSIX, "symlinks are built on POSIX")
    def test_link_at_the_ruled_place_is_refused(self):
        """brain_cli.py AT the ruled place is itself a link to another file - refused (realpath differs)."""
        w = World()
        try:
            os.remove(w.brain)
            os.symlink(w.evil, w.brain)
            ctx = self.ns["Ctx"](home=w.home, pack=os.path.join(w.root, "pack"), state=os.path.join(w.home, ".cys", "state"),
                                 tempdir=os.path.join(w.root, "tmp"), reader=lambda p: "", approver=lambda c: False)
            deny, why = self.ns["decide"]("Bash", {"command": 'python3 -I -B "%s" search x' % w.brain}, "cso", ctx)
            self.assertTrue(deny, why)
        finally:
            w.close()


def _guard_register():
    spec = importlib.util.spec_from_file_location("capgate_brain_guard_register", str(BIN / "javis_guard_register.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _clean_path():
    """PATH without the real `cys` (the stub answers instead - no live daemon is asked)."""
    out = []
    for d in (os.environ.get("PATH", "") or "").split(os.pathsep):
        if d and not any(os.path.exists(os.path.join(d, n)) for n in ("cys", "cys.exe")):
            out.append(d)
    return out


def run_registered(hook_path, role, command, w, fakebin):
    """The REGISTERED command string for `hook_path`, fed a PreToolUse input on stdin, as a seat whose role is `role`.
    (deny, reason, rc). A hook that prints nothing allows."""
    cmd = _guard_register().hook_command_str(str(hook_path))
    env = dict(os.environ)
    for k in ("CYS_ROLE", "CYS_SURFACE_ROLE", "CYS_SURFACE_ID", "CYS_SOCKET", "CYS_BIN", "CAPGATE_ROLE_ALT",
              "CAPGATE_INPUT", "CAPGATE_INPUT_FILE"):
        env.pop(k, None)
    tmp = os.path.join(w.root, "tmp")
    os.makedirs(tmp, exist_ok=True)
    env.update({"HOME": w.home, "TMPDIR": tmp, "CYS_STATE_DIR": os.path.join(w.home, ".cys", "state"),
                "CYS_PACK_DIR": os.path.join(w.root, "pack"), "CYS_PY": sys.executable, "CYS_ROLE": role,
                "CYS_SURFACE_ID": "7", "PATH": os.pathsep.join([fakebin] + _clean_path())})
    with open(os.path.join(fakebin, "cys"), "w", encoding="utf-8") as f:
        f.write('#!/bin/sh\nprintf "%%s\\n" "%s"\nexit 0\n' % role)
    os.chmod(os.path.join(fakebin, "cys"), 0o755)
    payload = json.dumps({"session_id": "s-brain", "tool_name": "Bash", "tool_input": {"command": command},
                          "hook_event_name": "PreToolUse", "cwd": w.root})
    r = subprocess.run([SH, "-c", cmd], input=payload, env=env, cwd=w.root, capture_output=True, text=True, timeout=90)
    try:
        hso = (json.loads(r.stdout or "{}").get("hookSpecificOutput") or {})
    except ValueError:
        hso = {}
    return hso.get("permissionDecision") == "deny", hso.get("permissionDecisionReason", ""), r.returncode


@unittest.skipIf(not (POSIX and SH), "the hook is run by sh on POSIX")
class ThroughTheHook(unittest.TestCase):
    """Item 4: the registered hook command decides as the function does, for the CSO; other roles do not move."""

    def setUp(self):
        self.w = World()
        self.addCleanup(self.w.close)
        self.fakebin = os.path.join(self.w.root, "fakebin")
        os.makedirs(self.fakebin)
        os.makedirs(os.path.join(self.w.root, "pack", "round"))
        os.makedirs(os.path.join(self.w.home, ".cys", "state"))

    def test_cso_allows_the_three_and_denies_three_mutants(self):
        table = dict((l, (c, want)) for l, c, want in rows(self.w))
        bad = []
        for label in ("search-options", "card", "principles", "same-name-other-dir", "url-prefix-u", "tools"):
            cmd, want = table[label]
            deny, why, rc = run_registered(HOOK, "cso", cmd, self.w, self.fakebin)
            if deny != want or rc != 0:
                bad.append("%s: want %s, got %s rc %s (%s)" % (label, "deny" if want else "allow",
                                                               "deny" if deny else "allow", rc, why))
        self.assertEqual(bad, [], "\n".join(bad))

    def test_cso_refuses_codex_rows_regular_file_host_native_text(self):
        """FIX 1: codex r1's four recorded rows, through the registered hook - backslash-name and
        partial-backslash-name (other real files: host-native text), a folder named brain_cli.py and a missing
        target at the ruled place (only an existing regular file)."""
        table = dict((l, (c, want)) for l, c, want in rows(self.w))
        bad = []
        for label in ("backslash-name-host-native-text", "partial-backslash-name-host-native-text"):
            cmd, want = table[label]
            deny, why, rc = run_registered(HOOK, "cso", cmd, self.w, self.fakebin)
            if not deny or rc != 0:
                bad.append("%s: want deny, got %s rc %s (%s)" % (label, "deny" if deny else "allow", rc, why))
        for kind in ("folder-with-main", "missing"):
            w = World()
            self.addCleanup(w.close)
            fakebin = os.path.join(w.root, "fakebin")
            os.makedirs(fakebin)
            os.makedirs(os.path.join(w.root, "pack", "round"))
            os.makedirs(os.path.join(w.home, ".cys", "state"))
            os.remove(w.brain)
            if kind == "folder-with-main":
                os.makedirs(w.brain)
                with open(os.path.join(w.brain, "__main__.py"), "w", encoding="utf-8") as f:
                    f.write("print('directory fixture')\n")
            deny, why, rc = run_registered(HOOK, "cso", 'python3 -I -B "%s" principles' % w.brain, w, fakebin)
            if not deny or rc != 0:
                bad.append("%s: want deny, got %s rc %s (%s)" % (kind, "deny" if deny else "allow", rc, why))
        self.assertEqual(bad, [], "\n".join(bad))

    def test_reviewer_and_worker_verdicts_equal_the_base(self):
        if os.environ.get("CAPGATE_BRAIN_SKIP_BASE"):
            self.skipTest("CAPGATE_BRAIN_SKIP_BASE set (mutant runs: the change is in the CSO branch only)")
        base = os.environ.get("CAPGATE_BRAIN_BASE_HOOK")
        if not base:
            git = shutil.which("git")
            if not git:
                self.skipTest("git absent: the base gate cannot be read")
            hooks = os.path.join(self.w.root, "base-hooks")
            os.makedirs(hooks)
            for name in ("role-capability-gate.sh", "_lib.sh"):
                r = subprocess.run([git, "-C", str(PACK.parent), "show", "%s:cysjavis-pack/hooks/%s" % (BASE_REF, name)],
                                   capture_output=True)
                if r.returncode != 0:
                    if os.environ.get("CAPGATE_BRAIN_REQUIRE_BASE"):
                        self.fail("base object %s absent: %s" % (BASE_REF, r.stderr[-200:]))
                    self.skipTest("base object %s absent in this checkout" % BASE_REF)
                with open(os.path.join(hooks, name), "wb") as f:
                    f.write(r.stdout)
            base = os.path.join(hooks, "role-capability-gate.sh")
        bad = []
        for label, cmd in role_controls(self.w):          # the comparison must be able to see a deny
            if not run_registered(base, "reviewer-codex", cmd, self.w, self.fakebin)[0]:
                bad.append("control %s: the base gate did not deny the reviewer - the comparison would be blind" % label)
        keep = ("same-name-other-dir", "url-space", "tools", "then-semicolon", "dotdot-plain",
                "backslash-name-host-native-text")
        sample = [(l, c) for l, c, want in rows(self.w) if not want or l in keep] + role_controls(self.w)
        for role in ("reviewer-codex", "worker"):        # the worker seat is not gated: allow at both is its fact
            for label, cmd in sample:
                tip = run_registered(HOOK, role, cmd, self.w, self.fakebin)[:1]
                was = run_registered(base, role, cmd, self.w, self.fakebin)[:1]
                if tip != was:
                    bad.append("%s %s: base %s, tip %s" % (role, label, was, tip))
        self.assertEqual(bad, [], "\n".join(bad))



# ── SAFEIO (integration 0.15.2): the four major file sites of this unit go through javis_safe_io ───────────────────
def run_tool(hook_path, role, tool, tool_input, w, fakebin, watchdog):
    """`run_registered` for any tool, under a watchdog: (deny, reason, rc), or None when the hook has not returned
    within `watchdog` seconds - then its whole process group (the blocked interpreter included) is killed."""
    import signal
    cmd = _guard_register().hook_command_str(str(hook_path))
    env = dict(os.environ)
    for k in ("CYS_ROLE", "CYS_SURFACE_ROLE", "CYS_SURFACE_ID", "CYS_SOCKET", "CYS_BIN", "CAPGATE_ROLE_ALT",
              "CAPGATE_INPUT", "CAPGATE_INPUT_FILE", "CAPGATE_HOOK_DIR"):
        env.pop(k, None)
    tmp = os.path.join(w.root, "tmp")
    os.makedirs(tmp, exist_ok=True)
    env.update({"HOME": w.home, "TMPDIR": tmp, "CYS_STATE_DIR": os.path.join(w.home, ".cys", "state"),
                "CYS_PACK_DIR": os.path.join(w.root, "pack"), "CYS_PY": sys.executable, "CYS_ROLE": role,
                "CYS_SURFACE_ID": "7", "PATH": os.pathsep.join([fakebin] + _clean_path())})
    with open(os.path.join(fakebin, "cys"), "w", encoding="utf-8") as f:
        f.write('#!/bin/sh\nprintf "%%s\\n" "%s"\nexit 0\n' % role)
    os.chmod(os.path.join(fakebin, "cys"), 0o755)
    payload = json.dumps({"session_id": "s-safeio", "tool_name": tool, "tool_input": tool_input,
                          "hook_event_name": "PreToolUse", "cwd": w.root})
    p = subprocess.Popen([SH, "-c", cmd], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         env=env, cwd=w.root, universal_newlines=True, start_new_session=True)
    try:
        out, _err = p.communicate(payload, timeout=watchdog)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        return None
    try:
        hso = (json.loads(out or "{}").get("hookSpecificOutput") or {})
    except ValueError:
        hso = {}
    return hso.get("permissionDecision") == "deny", hso.get("permissionDecisionReason", ""), p.returncode


@unittest.skipIf(not (POSIX and SH and hasattr(os, "mkfifo")), "a FIFO, and the hook run by sh, are POSIX")
class SafeIoMajorSites(unittest.TestCase):
    """SAFEIO (integration 0.15.2): the census majors of this unit, as behaviour. RED at the tip 0b8e5f5d: the FIFO
    blocks the hook (cut by the 3 s watchdog; the hook's own limit is 15 s, after which the harness lets the call
    through) and realpath walks the cloud root; GREEN with the sites on javis_safe_io."""

    WATCHDOG = 3.0

    def setUp(self):
        self.w = World()
        self.addCleanup(self.w.close)
        self.fakebin = os.path.join(self.w.root, "fakebin")
        os.makedirs(self.fakebin)
        os.makedirs(os.path.join(self.w.root, "pack", "round"))
        os.makedirs(os.path.join(self.w.home, ".cys", "state"))

    def test_fifo_at_the_cso_state_file_returns_within_the_watchdog(self):
        """Ctx.read_text + todo_cap_verdict: an Edit of <pack>/round/CSO_TODO.md, planted as a FIFO with no writer,
        through the registered hook. The file is not regular = unreadable, so the Edit's result size cannot be
        computed and the gate refuses it with its own unreadable-Edit text - within the watchdog."""
        fifo = os.path.join(self.w.root, "pack", "round", "CSO_TODO.md")
        os.mkfifo(fifo)
        got = run_tool(HOOK, "cso", "Edit", {"file_path": fifo, "old_string": "a", "new_string": "b"},
                       self.w, self.fakebin, self.WATCHDOG)
        self.assertIsNotNone(got, "the hook did not return within %.0f s - it is blocked reading the FIFO" % self.WATCHDOG)
        deny, why, rc = got
        ns = load_gate(HOOK)
        self.assertEqual(rc, 0, why)
        self.assertTrue(deny, "an Edit of an unreadable CSO state file must be refused: %r" % why)
        self.assertIn(ns["CAP_UNREADABLE_EDIT"] % ns["CSO_TODO_CAP"], why)

    def test_nothing_is_looked_up_under_a_cloud_root(self):
        """_is_cso_brain_cli + _norm: a script and a write target under <home>/Desktop are judged with no realpath,
        lstat or stat of any path there (spied); the script is still refused."""
        ns = load_gate(HOOK)
        home, hits = self.w.home, []
        cloud = os.path.join(home, "Desktop")
        os.makedirs(os.path.join(cloud, "CYSjavis", "cso"))   # it exists: a lookup there would succeed, so it shows
        real = {"realpath": os.path.realpath, "lstat": os.lstat, "stat": os.stat}

        def spy(name):
            def call(p, *a, **k):
                s = p if isinstance(p, str) else ""
                if s == cloud or s.startswith(cloud + os.sep):
                    hits.append("%s(%s)" % (name, s))
                return real[name](p, *a, **k)
            return call

        ctx = ns["Ctx"](home=home, pack=os.path.join(self.w.root, "pack"), state=os.path.join(home, ".cys", "state"),
                        tempdir=os.path.join(self.w.root, "tmp"), reader=lambda p: "", approver=lambda c: False)
        saved = os.environ.get("HOME")
        os.environ["HOME"] = home                              # _norm takes the cloud roots of the seat's HOME
        os.path.realpath, os.lstat, os.stat = spy("realpath"), spy("lstat"), spy("stat")
        try:
            deny, why = ns["decide"]("Bash", {"command": 'python3 -I -B "%s" search x'
                                                         % os.path.join(cloud, "brain_cli.py")}, "cso", ctx)
            ns["decide"]("Write", {"file_path": os.path.join(cloud, "CYSjavis", "cso", "x"), "content": "x"}, "cso", ctx)
        finally:
            os.path.realpath, os.lstat, os.stat = real["realpath"], real["lstat"], real["stat"]
            if saved is None:
                os.environ.pop("HOME", None)
            else:
                os.environ["HOME"] = saved
        self.assertEqual(hits, [], "looked up under the cloud root %s" % cloud)
        self.assertTrue(deny, why)


# ── SAFEIO FIX1 (codex M4, gemini 2(1)): no lookup at or below a cloud root - not for // and not through a link ─────
@unittest.skipIf(not POSIX, "links and the lstat walk are POSIX")
class SafeIoFix1NoLookupUnderACloudRoot(unittest.TestCase):
    """_is_cso_brain_cli and _norm resolve with javis_safe_io.resolve_local (a lexical test, then one lstat per
    component, every link destination tested before it is entered). A fake HOME in a temporary world - never the real
    Desktop: every realpath / lstat / stat / readlink / open / listdir / scandir of a path at or below <home>/Desktop
    (as spelled, resolved, or with leading slashes) is counted while the gate decides. The spellings are codex's (plain,
    //, a local alias inside the home) and gemini's (a link outside the home, //). RED on the r1 state (tip + helper
    0001-0004 + the r1 unit patch: realpath walked in), GREEN here."""

    def setUp(self):
        self.ns = load_gate(HOOK)
        self.w = World()
        self.addCleanup(self.w.close)
        self.home = self.w.home
        self.cloud = os.path.join(self.home, "Desktop")
        os.makedirs(os.path.join(self.cloud, "CYSjavis", "cso"))       # it exists: a lookup there would succeed
        with open(os.path.join(self.cloud, "brain_cli.py"), "w", encoding="utf-8") as f:
            f.write("print('cloud fixture')\n")
        self.inner_alias = os.path.join(self.home, "alias")             # codex: a local alias inside the home
        os.symlink(self.cloud, self.inner_alias)
        self.outer_alias = os.path.join(self.w.root, "link_to_desktop")  # gemini: a link outside the home
        os.symlink(self.cloud, self.outer_alias)
        self.state = os.path.join(self.home, ".cys", "state")
        os.makedirs(os.path.join(self.state, "cso"))
        self.state_alias = os.path.join(self.state, "cso", "d")        # a link INSIDE an allowed root, into the cloud
        os.symlink(os.path.join(self.cloud, "CYSjavis"), self.state_alias)
        self.roots = [self.cloud, os.path.realpath(self.cloud)]

    def norm(self, p, home):
        """_norm(p, home); the r1 state's _norm(p) has no home parameter - then $HOME is its home."""
        try:
            return self.ns["_norm"](p, home)
        except TypeError:
            return self.ns["_norm"](p)

    def ctx(self, home=None):
        return self.ns["Ctx"](home=home or self.home, pack=os.path.join(self.w.root, "pack"), state=self.state,
                              tempdir=os.path.join(self.w.root, "tmp"), reader=lambda p: "", approver=lambda c: False)

    def spellings(self, leaf, home=None):
        cloud = os.path.join(home or self.home, "Desktop")
        return [("plain", os.path.join(cloud, leaf)),
                ("double-slash", "/" + os.path.join(cloud, leaf)),
                ("alias-inside-home", os.path.join(self.inner_alias, leaf)),
                ("link-outside-home", os.path.join(self.outer_alias, leaf))]

    def spied(self, fn, env_home=None):
        """(fn(), hits) - fn run with every lookup at or below a root in self.roots recorded; $HOME = env_home."""
        roots = [r.rstrip("/") for r in self.roots]
        hits = []

        def under(p):
            if isinstance(p, bytes):
                p = os.fsdecode(p)
            if not isinstance(p, str):
                return False
            t = "/" + p.lstrip("/")
            return any(t == r or t.startswith(r + "/") for r in roots)

        def wrap(name, f):
            def call(*a, **k):
                if a and under(a[0]):
                    hits.append("%s(%s)" % (name, a[0]))
                return f(*a, **k)
            return call
        names = ("lstat", "stat", "readlink", "open", "listdir", "scandir")
        patches = [mock.patch.object(os, n, wrap(n, getattr(os, n))) for n in names]
        patches.append(mock.patch.object(os.path, "realpath", wrap("realpath", os.path.realpath)))
        patches.append(mock.patch.dict(os.environ, {"HOME": env_home or self.home}))
        for p in patches:
            p.start()
        try:
            out = fn()
        finally:
            for p in reversed(patches):
                p.stop()
        return out, hits

    def test_brain_script_under_a_cloud_root_is_refused_with_no_lookup(self):
        """_is_cso_brain_cli: brain_cli.py at <home>/Desktop in all four spellings - refused, nothing looked up there."""
        ctx, bad = self.ctx(), []
        for label, p in self.spellings("brain_cli.py"):
            (ruled, (deny, why)), hits = self.spied(lambda: (
                self.ns["_is_cso_brain_cli"](p, ctx),
                self.ns["decide"]("Bash", {"command": 'python3 -I -B "%s" search x' % p}, "cso", ctx)))
            if ruled or not deny or hits:
                bad.append("%s: ruled=%s deny=%s (%s) lookups=%d %s" % (label, ruled, deny, why, len(hits), hits[:3]))
        self.assertEqual(bad, [], "\n".join(bad))

    def test_write_target_under_a_cloud_root_is_judged_with_no_lookup(self):
        """_norm (direct, with the seat's home and with $HOME only - codex's call form) and a CSO Write decision of
        <home>/Desktop/CYSjavis/cso/x in all four spellings: nothing looked up there. Through a link: no comparable
        path (""), so no allow root matches the name it was reached by - the Write is refused."""
        ctx, bad = self.ctx(), []
        for label, p in self.spellings(os.path.join("CYSjavis", "cso", "x")):
            (n1, n2, (deny, why)), hits = self.spied(lambda: (
                self.norm(p, self.home), self.ns["_norm"](p),
                self.ns["decide"]("Write", {"file_path": p, "content": "x"}, "cso", ctx)))
            if hits:
                bad.append("%s: lookups=%d %s" % (label, len(hits), hits[:3]))
            if "alias" in label and (n1 != "" or n2 != "" or not deny):
                bad.append("%s: _norm=%r/%r deny=%s (%s)" % (label, n1, n2, deny, why))
        self.assertEqual(bad, [], "\n".join(bad))

    def test_a_link_inside_an_allowed_root_into_a_cloud_root_is_not_under_it(self):
        """<state>/cso/d -> <home>/Desktop/CYSjavis: a CSO Write of <state>/cso/d/cso/x is not under <state> and is
        refused, with nothing looked up under the cloud root. (Kept from realpath: the name it is reached by is never
        compared - an absolute-spelling fallback would put it under <state> and allow it.)"""
        ctx = self.ctx()
        target = os.path.join(self.state_alias, "cso", "x")
        (under, (deny, why)), hits = self.spied(lambda: (
            self.ns["_under"](target, self.state),
            self.ns["decide"]("Write", {"file_path": target, "content": "x"}, "cso", ctx)))
        self.assertEqual(hits, [], "looked up under the cloud root")
        self.assertFalse(under, "a link into the cloud root counted as under <state> by its name")
        self.assertTrue(deny, why)

    def test_a_home_spelled_through_a_link_is_tested_in_both_spellings(self):
        """The seat's home given through a link (<root>/hop -> <root>, as /var -> /private/var) and taken from ctx.home
        ($HOME names another folder here): the cloud root is tested as <home as given>/Desktop and as <home
        resolved>/Desktop, also for a link whose destination is spelled through the linked home - for the brain script
        and for a CSO Write next to it (every _norm on the Write path takes ctx.home)."""
        hop = os.path.join(self.w.root, "hop")
        os.symlink(self.w.root, hop)
        home_l = os.path.join(hop, "home")
        self.roots.append(os.path.join(home_l, "Desktop"))
        alias_l = os.path.join(self.w.root, "alias_l")
        os.symlink(os.path.join(home_l, "Desktop"), alias_l)
        ctx, bad = self.ctx(home_l), []
        rows = self.spellings("brain_cli.py", home_l) + self.spellings("brain_cli.py") + [
            ("link-through-linked-home", os.path.join(alias_l, "brain_cli.py"))]
        for label, p in rows:
            (ruled, (deny, why), n, _w), hits = self.spied(lambda: (
                self.ns["_is_cso_brain_cli"](p, ctx),
                self.ns["decide"]("Bash", {"command": 'python3 -I -B "%s" search x' % p}, "cso", ctx),
                self.norm(p, home_l),
                self.ns["decide"]("Write", {"file_path": p + ".md", "content": "x"}, "cso", ctx)), env_home=self.w.root)
            if ruled or not deny or hits:
                bad.append("%s %s: ruled=%s deny=%s lookups=%d %s" % (label, p, ruled, deny, len(hits), hits[:3]))
        self.assertEqual(bad, [], "\n".join(bad))

    def test_no_helper_means_no_lookup(self):
        """javis_safe_io cannot be loaded (a hook copy outside its pack): neither site resolves at all - _norm keeps the
        absolute spelling, _is_cso_brain_cli says "not the ruled file"; nothing under the cloud root is looked up."""
        self.ns["_SAFE_IO"][:] = [None]
        ctx, bad = self.ctx(), []
        for label, p in self.spellings("brain_cli.py"):
            (ruled, n), hits = self.spied(lambda: (self.ns["_is_cso_brain_cli"](p, ctx), self.norm(p, self.home)))
            if ruled or hits or n != os.path.abspath(p):
                bad.append("%s: ruled=%s _norm=%r lookups=%d %s" % (label, ruled, n, len(hits), hits[:3]))
        self.assertEqual(bad, [], "\n".join(bad))


# ── SAFEIO FIX1 (RULING-SAFEIO-S7-16SITES sites 15-16): the per-call counter and the warning marker ─────────────────
@unittest.skipIf(not POSIX, "hard links, dangling links and an fstat uid are POSIX")
class SafeIoFix1CounterAndWarnMarker(unittest.TestCase):
    """bump_tool_calls appends 1 byte to <state>/capgate/<key>.calls and warn_once creates <state>/capgate/<key>.warned
    on every tool call of a CSO seat. A temporary state root, a victim file elsewhere in it. RED on the r1 state (a hard
    link at the counter grows the victim by a byte; a dangling link at the marker gets its target created; a link swapped
    in after the existence check truncates the victim), GREEN here. The two controls count and mark as before."""

    def setUp(self):
        self.ns = load_gate(HOOK)
        self.root = os.path.realpath(tempfile.mkdtemp(prefix="capgate-counter-"))
        self.addCleanup(shutil.rmtree, self.root, True)
        self.state = os.path.join(self.root, "state")
        self.cg = os.path.join(self.state, "capgate")
        os.makedirs(self.cg)
        self.key = "0" * 32
        self.victim = os.path.join(self.root, "victim.txt")
        with open(self.victim, "wb") as f:
            f.write(b"keep me\n")

    def victim_bytes(self):
        with open(self.victim, "rb") as f:
            return f.read()

    def test_counter_control_counts_one_two_three(self):
        bump = self.ns["bump_tool_calls"]
        self.assertEqual([bump(self.key, self.state) for _ in range(3)], [1, 2, 3])

    def test_a_hard_link_at_the_counter_is_not_grown(self):
        os.link(self.victim, os.path.join(self.cg, self.key + ".calls"))
        self.assertIsNone(self.ns["bump_tool_calls"](self.key, self.state))
        self.assertEqual(self.victim_bytes(), b"keep me\n", "the file's other name took a byte")

    def test_warn_marker_control_warns_once(self):
        warn = self.ns["warn_once"]
        self.assertEqual([warn(self.key, self.state), warn(self.key, self.state)], [True, False])

    def test_a_dangling_link_at_the_marker_is_not_followed(self):
        target = os.path.join(self.root, "created-through-the-link")
        os.symlink(target, os.path.join(self.cg, self.key + ".warned"))
        self.assertTrue(self.ns["warn_once"](self.key, self.state), "the warning is still given")
        self.assertFalse(os.path.lexists(target), "the link's target was created")

    def test_a_link_swapped_in_after_the_check_truncates_nothing(self):
        os.symlink(self.victim, os.path.join(self.cg, self.key + ".warned"))
        with mock.patch.object(os.path, "exists", lambda p: False):     # the check saw no marker, then the swap
            self.ns["warn_once"](self.key, self.state)
        self.assertEqual(self.victim_bytes(), b"keep me\n", "a file was truncated through the marker name")



# ── SAFEIO POST-READ: codex r2 R2-M1 site 6 (RULING-SAFEIO-FIX1-CLOSE item 2a) + R2-M2 (a held read on the hook) ────
@unittest.skipIf(not POSIX, "symlinks and the held read are built on POSIX")
class SafeIoPostRead(unittest.TestCase):
    """Site 6: Ctx.read_text passes the lane pack / ~/.cys/state / lane state root as owned_dir, so a linked folder
    below it is refused (None = unreadable, the answer the cap check already handles). R2-M2: with a budget, the read
    goes through read_regular_supervised - the actual cap check (todo_cap_verdict) answers while a regular-file read is
    still held (codex r2's fixture: os.read held, 0.03 s budget), and repeated stuck reads add no thread. Order proofs:
    the held read is released only after the answer arrived; a blocking hook fails the finished-before-release check."""

    def setUp(self):
        self.ns = load_gate(HOOK)
        self.root = os.path.realpath(tempfile.mkdtemp(prefix="capgate-postread-"))
        self.addCleanup(shutil.rmtree, self.root, True)
        self.pack, self.home, self.state = (os.path.join(self.root, n) for n in ("pack", "home", "state"))
        self.outside = os.path.join(self.root, "outside")
        for d in (self.pack, self.home, self.state, self.outside):
            os.makedirs(d)
        with open(os.path.join(self.outside, "CSO_TODO.md"), "w", encoding="utf-8") as f:
            f.write("OUTSIDE\n")
        self.ctx = self.ns["Ctx"](pack=self.pack, state=self.state, home=self.home, tempdir=self.root)
        self.release = None
        self.addCleanup(self._release)

    def _release(self):
        if self.release is not None:
            self.release.set()
        sio = self.ns["_SAFE_IO"][0] if self.ns.get("_SAFE_IO") else None
        for t in list(getattr(sio, "_SUPERVISED", []) or []):
            t.join(3)

    def _held(self):
        import threading
        real, self.release = os.read, threading.Event()
        release = self.release

        def held(fd, n):
            release.wait(10)
            return real(fd, n)
        return held

    def _real_round(self):
        rnd = os.path.join(self.pack, "round")
        os.makedirs(rnd)
        p = os.path.join(rnd, "CSO_TODO.md")
        with open(p, "w", encoding="utf-8") as f:
            f.write("a\r\nb\n")
        return p

    def test_site6_a_linked_round_under_the_pack_is_refused(self):
        os.symlink(self.outside, os.path.join(self.pack, "round"))
        self.assertIsNone(self.ctx.read_text(os.path.join(self.pack, "round", "CSO_TODO.md")))

    def test_site6_a_linked_folder_under_the_home_state_root_is_refused(self):
        st = os.path.join(self.home, ".cys", "state")
        os.makedirs(st)
        os.symlink(self.outside, os.path.join(st, "cso"))
        self.assertIsNone(self.ctx.read_text(os.path.join(st, "cso", "CSO_TODO.md")))

    def test_site6_control_a_real_round_reads_as_before_with_and_without_a_budget(self):
        p = self._real_round()
        self.assertEqual(self.ctx.read_text(p), "a\nb\n")
        import time
        self.assertEqual(self.ctx.read_text(p, time.monotonic() + 2.0), "a\nb\n")

    def test_m2_held_regular_read_the_cap_check_denies_before_release(self):
        import threading
        p = self._real_round()
        self.ns["_deadline_left"] = lambda: 0.03
        args = ("Edit", {"old_string": "a", "new_string": "b"}, p, self.ctx)
        box, finished = {}, threading.Event()

        def call():
            box["answer"] = self.ns["todo_cap_verdict"](*args)
            finished.set()
        with mock.patch.object(os, "read", self._held()):
            th = threading.Thread(target=call)
            th.daemon = True
            th.start()
            answered_while_held = finished.wait(1.0)
            self.release.set()
            th.join(5)
        self.assertTrue(answered_while_held, "the cap check did not answer while the read was held")
        self.assertEqual(box.get("answer"), (True, self.ns["CAP_UNREADABLE_EDIT"] % self.ns["CSO_TODO_CAP"]))

    def test_m2_repeated_stuck_reads_add_no_thread(self):
        import threading
        import time
        p = self._real_round()
        box, finished = {}, threading.Event()

        def calls():
            n0 = threading.active_count()
            box["first"] = self.ctx.read_text(p, time.monotonic() + 0.03)
            n1 = threading.active_count()
            box["rest"] = [self.ctx.read_text(p, time.monotonic() + 5.0) for _ in range(10)]
            box["delta"] = (n1 - n0, threading.active_count() - n1)
            finished.set()
        with mock.patch.object(os, "read", self._held()):
            th = threading.Thread(target=calls)
            th.daemon = True
            th.start()
            answered_while_held = finished.wait(3.0)
            self.release.set()
            th.join(5)
        self.assertTrue(answered_while_held, "the reads did not answer while the first was held")
        self.assertEqual((box.get("first"), box.get("rest"), box.get("delta")), (None, [None] * 10, (1, 0)))


if __name__ == "__main__":
    unittest.main(verbosity=2)

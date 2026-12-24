#!/usr/bin/env python3
"""test_a4578_m1_red - A4578 slice S1, M1 entry point 4 (phoenix fresh fallback), RED tests. Status: NOT RUN.

Rule (A4578-PLAN-ADDENDUM-2-W693.md M1, "one effective folder, computed once"): every entry point launches a seat
with the folder the daemon recorded. Entry point 4: phoenix's fresh fallback passes the saved cwd and the folder.
v0.15.5 javis_phoenix.py:2575-2581 runs `cys launch-agent --role <r> --agent <a>` with neither, and its caller
(javis_phoenix.py:3328-3330) passes only (socket, role, agent) although it holds the topology entry. A fresh seat then
starts in the caller's cwd on the spec's template folder.

Kinds: D = red on v0.15.5, green after the fix.
  RED-S1-M1-4a (D): spawn_fresh_production(..., cwd=, config_dir=) runs `launch-agent` with `--cwd <saved cwd>` and
                    carries the folder (as an argument or in the env it hands to `cys`). v0.15.5: TypeError (no such
                    keyword) - red at run time. The keyword names are a PROPOSAL; rename here, same asserts.
  RED-S1-M1-4b (D): the fallback caller passes the entry's cwd and folder (AST of javis_phoenix.py: every call of
                    spawn_fresh_production has the keywords cwd= and config_dir=).
No real cys, socket, seat, login folder or environment is touched: `cys` is replaced by a recorder.
This file is not in CI yet (scripts/lane-parity-rehearsal.sh flags unregistered tests; one line in the release list).
Do NOT confuse with test_a4578_s9_red.py (S9, another helper).

Run: python3 -I -B cysjavis-pack/bin/tests/test_a4578_m1_red.py   (unittest; rc 1 on any failure or error)
"""
import ast
import importlib.util
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
PH = os.path.normpath(os.path.join(HERE, "..", "javis_phoenix.py"))


def _load_phoenix():
    spec = importlib.util.spec_from_file_location("javis_phoenix_a4578_m1", PH)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class _Result(object):
    returncode = 0
    stdout = "surface:9\n"
    stderr = ""


class PhoenixFreshFallbackPinsTheFolder(unittest.TestCase):
    def test_m1_4a_fresh_fallback_passes_the_saved_cwd_and_the_recorded_folder(self):
        m = _load_phoenix()
        calls = []

        def recorder(*args, **kw):
            calls.append((tuple(str(a) for a in args), dict(kw)))
            return _Result()

        m.cys = recorder
        cwd = "/Users/x/w/c1"
        folder = "/Users/x/.cys/claude-default-dept-7"
        import inspect
        params = set(inspect.signature(m.spawn_fresh_production).parameters)
        self.assertTrue({"cwd", "config_dir"} <= params,
                        "spawn_fresh_production takes no cwd= / config_dir= (v0.15.5 javis_phoenix.py): %r" % sorted(params))
        m.spawn_fresh_production("/Users/x/.local/state/cys-dept-dept-7/cys.sock", "worker-1", "claude",
                                 cwd=cwd, config_dir=folder)
        self.assertEqual(len(calls), 1, "one cys call: %r" % (calls,))
        args, kw = calls[0]
        self.assertEqual(args[0], "launch-agent", args)
        self.assertIn("--fresh", args, "A5816: the last resort must say that it starts empty on purpose: %r" % (args,))
        self.assertIn("--cwd", args, "no --cwd: the fresh seat starts in the caller's cwd: %r" % (args,))
        self.assertEqual(args[args.index("--cwd") + 1], cwd, args)
        env = kw.get("env") if isinstance(kw.get("env"), dict) else {}
        carried = list(args) + [str(v) for k, v in kw.items() if k != "env"] + [str(v) for v in env.values()]
        self.assertTrue(any(c == folder or c.endswith("=" + folder) for c in carried),
                        "the recorded folder is not carried: args=%r kw=%r" % (args, kw))

    def test_m1_4b_the_fallback_caller_passes_the_entrys_cwd_and_folder(self):
        with open(PH, encoding="utf-8") as f:
            tree = ast.parse(f.read(), PH)
        calls = [n for n in ast.walk(tree) if isinstance(n, ast.Call)
                 and getattr(n.func, "id", getattr(n.func, "attr", None)) == "spawn_fresh_production"]
        self.assertTrue(calls, "spawn_fresh_production has no caller any more - re-read this pin")
        for c in calls:
            names = {k.arg for k in c.keywords}
            self.assertTrue({"cwd", "config_dir"} <= names,
                            "javis_phoenix.py:%d calls spawn_fresh_production without cwd= and config_dir=" % c.lineno)




class PhoenixHeldAtSpawnIsItsOwnOutcome(unittest.TestCase):
    """D2 (head S1-R2 final, codex M1): a role the daemon held at spawn (launch-agent exit 92) leaves `pending` and the judged
    roles, so it neither fails the run (C: "surface 없음" -> FAILED / INCOMPLETE) nor gets the later stages; the result lists it.
    Source pin on _run_restore_locked (its spawn needs a live daemon)."""

    def test_d2_a_role_held_at_spawn_leaves_pending_and_the_judged_roles(self):
        with open(PH, encoding="utf-8") as f:
            src = f.read()
        body = src[src.index("def _run_restore_locked("):]
        body = body[:body.index("\ndef ", 1)]
        held = body.index('if res["rc"] == 92:')
        self.assertIn("held_now.add(role)", body[held:held + 300], "the held role is not noted")
        loop = body.index("for role in pending:", body.index("_release_shared_restore_lease("))
        for want in ("pending = [r for r in pending if r not in held_now]",
                     "target_roles = [r for r in target_roles if r not in held_now]"):
            at = body.find(want)
            self.assertTrue(held < at < loop, "%r is not between the held spawn and the later stages" % want)
        self.assertLess(loop, body.index("outcomes = {r: j[\"roles\"]"), "the verdict is judged before the held role left")
        self.assertIn('"held_roles": sorted(held_now)', body, "the result does not list the held role")

if __name__ == "__main__":
    unittest.main()

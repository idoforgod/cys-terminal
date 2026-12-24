#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_task_prompt_gate.py — 0.15.0 「스스로 해결」 T7b: 위임 티켓을 짓는 모든 진입점이 작업 배정 관문을 묻는다.

계약(C11 O-C11-3 · RULINGS I1 / I7 / Q4 / K6 / H3 / AU6 / AR4 · HH7): `task-prompt`(누가 부르든)와 `phase-plan` 은
티켓이 **향하는 레인**의 `cys repair gate --lane <key> --json` 을 묻는다 — 열림이면 티켓이 종전과 같고, 보류면
일반 작업 티켓을 내지 않고 까닭을 말하며, 수리 티켓(`--repair` · `--merge` · `--owner-token`)은 언제나 낸다.
판독 자체를 할 수 없으면(cys 부재 · 형식 밖 답 · 시간 초과) 일반 티켓을 보류하고 까닭을 말한다(I1 (5) — 시간이
지났다고 열리지 않는다). 병합 티켓의 명령 줄은 `--files` 와 R 자신의 `--trigger` 를 싣고, CLI 가 그대로 받는다.
`--owner-token` 은 정확히 한 줄을 싣는다. HQ 레인에서는 충돌 요약 한 줄을 요약마다 한 번 낸다(표식은 이 도구의
상태 파일 — 수리 장부 밖). 가짜 `cys` 를 PATH 앞에 두어 데몬도 실제 장부도 건드리지 않는다.

    python3 cysjavis-pack/bin/tests/test_task_prompt_gate.py
"""
import ast
import contextlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import types
import unittest

TESTS_DIR = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(TESTS_DIR)
sys.path.insert(0, BIN)

import javis_orchestra as orch  # noqa: E402

GATE_OPEN = {"lane": "x", "verdict": "open", "cause": None, "conflict_summary": None, "lane_conflicts": []}
GATE_HELD = {"lane": "x", "verdict": "held",
             "cause": {"kind": "pending", "text": "이 부서가 아직 따라잡지 못한 수리가 있습니다(대기 1건 · 충돌 0건)",
                       "pending": 1, "conflict": 0, "rows": None},
             "conflict_summary": None, "lane_conflicts": []}


def rust_merge_ticket():
    """A5795: the Mac words of src/pack.rs `GUIDE_MERGE_TICKET` (`cys pack-ownership <rel> --guide merge-ticket`)."""
    with open(os.path.join(os.path.dirname(os.path.dirname(BIN)), "src", "pack.rs"), encoding="utf-8") as f:
        return re.search(r'^pub const GUIDE_MERGE_TICKET: &str = "([^"\\\n]*)";$', f.read(), re.M).group(1)


def make_stub(d, gate_reply, gate_rc, status_reply=None, log=None, guide=None):
    """A fake `cys` that answers `repair gate`, `repair status` and (with `guide`) the merge ticket's sentence, and records its argv."""
    os.makedirs(d, exist_ok=True)
    payload = os.path.join(d, "replies.json")
    with open(payload, "w", encoding="utf-8") as f:
        json.dump({"gate": gate_reply, "gate_rc": gate_rc, "status": status_reply, "log": log, "guide": guide}, f)
    script = os.path.join(d, "cys_stub.py")
    with open(script, "w", encoding="utf-8") as f:
        f.write(
            "import json, sys\n"
            "r = json.load(open(%r, encoding='utf-8'))\n"
            "if r['log']:\n"
            "    open(r['log'], 'a', encoding='utf-8').write(json.dumps(sys.argv[1:]) + '\\n')\n"
            "a = sys.argv[1:]\n"
            "if a[:2] == ['repair', 'gate']:\n"
            "    print(json.dumps(r['gate'])); sys.exit(r['gate_rc'])\n"
            "if a[:2] == ['repair', 'status'] and r['status'] is not None:\n"
            "    print(json.dumps(r['status'])); sys.exit(0)\n"
            "if a[:1] == ['pack-ownership'] and a[2:] == ['--guide', 'merge-ticket', '--json'] and r['guide'] is not None:\n"
            "    print(json.dumps(r['guide'])); sys.exit(0)\n"
            "sys.exit(3)\n" % payload)
    if os.name == "nt":
        with open(os.path.join(d, "cys.cmd"), "w", encoding="utf-8") as f:
            f.write('@"%s" "%s" %%*\r\n' % (sys.executable, script))
    else:
        p = os.path.join(d, "cys")
        with open(p, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\nexec %s %s \"$@\"\n" % (sys.executable, script))
        os.chmod(p, 0o755)
    return d


@contextlib.contextmanager
def path_with(d):
    old = os.environ.get("PATH", "")
    os.environ["PATH"] = (d + os.pathsep + old) if d else "/nonexistent-cys-free"
    try:
        yield
    finally:
        os.environ["PATH"] = old


def run_tp(**kw):
    args = types.SimpleNamespace(task="T", scope="S", success="C", to="worker", surface=None,
                                 no_survival_gate=True, repair=None, merge=None, owner_token=None,
                                 owner_token_path=None)
    for k, v in kw.items():
        setattr(args, k, v)
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        rc = orch.cmd_task_prompt(args)
    return rc, out.getvalue(), err.getvalue()


def run_pp(**kw):
    args = types.SimpleNamespace(task="T", scope="S", success="C", to="worker", phases="설계;구현",
                                 repair=None)
    for k, v in kw.items():
        setattr(args, k, v)
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        rc = orch.cmd_phase_plan(args)
    return rc, out.getvalue(), err.getvalue()


class TicketGate(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="t7b-gate-")
        self.pack = os.path.join(self.tmp, "pack")
        os.makedirs(os.path.join(self.pack, "state"))
        self._env = {k: os.environ.get(k) for k in ("CYS_PACK_DIR", "CYS_SOCKET", "CYS_DEPTS_JSON", "CYS_LOCAL_DIR")}
        os.environ["CYS_PACK_DIR"] = self.pack
        os.environ.pop("CYS_SOCKET", None)
        os.environ["CYS_DEPTS_JSON"] = os.path.join(self.tmp, "depts.json")
        os.environ["CYS_LOCAL_DIR"] = os.path.join(self.tmp, "local")
        self.log = os.path.join(self.tmp, "argv.log")

    def tearDown(self):
        for k, v in self._env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        shutil.rmtree(self.tmp, ignore_errors=True)

    def stub(self, gate, rc, status=None):
        return make_stub(os.path.join(self.tmp, "bin"), gate, rc, status, self.log)

    def calls(self):
        if not os.path.exists(self.log):
            return []
        with open(self.log, encoding="utf-8") as f:
            return [json.loads(x) for x in f if x.strip()]

    # T-3 · I7 (1)/(2): OPEN → the ticket is exactly the ticket built without the gate (stdout unchanged)
    def test_open_gate_leaves_the_ticket_unchanged(self):
        with path_with(self.stub(GATE_OPEN, 0)):
            rc, out, err = run_tp()
        self.assertEqual(rc, 0, err)
        rules = orch.extract_worker_rules() or orch.FALLBACK_RULES
        prereq = orch.resolve_prereq_block(orch._split_csv(None), orch._split_csv(None), os.path.join(self.pack, "memory"))
        self.assertEqual(out, orch.build_task_ticket("T", "S", "C", "worker", rules=rules, prereq_block=prereq,
                                                    probes=orch._split_csv(None)) + "\n")
        self.assertIn("작업 배정 관문: 열림", err)
        self.assertEqual(next(c for c in self.calls() if c[0] == "repair")[:4], ["repair", "gate", "--lane", "base"])

    # T-1 · I1: HELD → an ordinary ticket is refused, the cause said, nothing on stdout
    def test_held_gate_refuses_an_ordinary_ticket_and_says_why(self):
        with path_with(self.stub(GATE_HELD, 95)):
            rc, out, err = run_tp()
        self.assertEqual(rc, 1)
        self.assertEqual(out, "")
        self.assertIn("보류", err)
        self.assertIn("대기 1건", err)

    # T-2 · H3: a repair ticket always goes out (held or not)
    def test_repair_tickets_pass_a_held_gate(self):
        with path_with(self.stub(GATE_HELD, 95)):
            rc, out, err = run_tp(repair="R-3")
        self.assertEqual(rc, 0, err)
        self.assertRegex(out, r"^\[Task delegation [0-9a-f]{8} — includes the four absolute-emphasis rules · work management anchor\]\n")
        self.assertIn("수리 티켓이라 낸다", err)

    # T-4 · I1 (5): the local read cannot run → ordinary tickets held, saying why; a repair ticket goes out
    def test_an_unreadable_gate_holds_ordinary_tickets(self):
        cases = [
            ("no cys", None),
            ("exit 2", (GATE_OPEN, 2)),
            ("open with 95", (GATE_OPEN, 95)),
            ("not json", ("garbage", 0)),
        ]
        for name, stub in cases:
            d = None
            if stub is not None:
                d = make_stub(os.path.join(self.tmp, "b-%s" % name.replace(" ", "_")), stub[0], stub[1])
            with path_with(d):
                rc, out, err = run_tp()
                rc2, out2, _ = run_tp(repair="R-1")
            self.assertEqual(rc, 1, name)
            self.assertEqual(out, "", name)
            self.assertIn("확인할 수 없어", err, name)
            self.assertEqual(rc2, 0, name)
            self.assertRegex(out2, r"^\[Task delegation [0-9a-f]{8} — includes the four absolute-emphasis rules · work management anchor\]\n", name)

    # T-5 · Q4: HQ building a ticket for a department asks THAT department's gate
    def test_a_ticket_for_a_department_asks_the_departments_gate(self):
        sock = os.path.join(self.tmp, "state", "cys-dept-dept-a", "cys.sock")
        with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
            json.dump({"depts": {"dept-a": {"socket": sock}}}, f)
        import javis_lane
        want = javis_lane.lane_key(sock)
        self.assertNotEqual(want, "base")
        with path_with(self.stub(GATE_OPEN, 0)):
            rc, _, err = run_tp(surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        self.assertEqual(next(c for c in self.calls() if c[0] == "repair")[:4], ["repair", "gate", "--lane", want])
        # a department the registry does not know → not resolvable → held (never "open by default")
        with path_with(self.stub(GATE_OPEN, 0)):
            rc, out, err = run_tp(surface="dept-zz/surface:5")
        self.assertEqual((rc, out), (1, ""))
        self.assertIn("dept-zz", err)

    # T-6 · Q4: phase-plan asks the same gate
    def test_phase_plan_is_gated_too(self):
        with path_with(self.stub(GATE_HELD, 95)):
            rc, out, err = run_pp()
            rc2, out2, _ = run_pp(repair="R-2")
        self.assertEqual((rc, out), (1, ""))
        self.assertIn("보류", err)
        self.assertEqual(rc2, 0)
        self.assertIn("════════ P1", out2)

    # T-8 · K6 / T4's hand-over: exactly ONE owner-token line, from the gate's one function
    def test_owner_token_line_is_exactly_one_line(self):
        tok = "ot-" + "a" * 26
        with path_with(self.stub(GATE_HELD, 95)):
            rc, out, err = run_tp(owner_token=tok, owner_token_path="directives/MASTER_DIRECTIVE.md")
        self.assertEqual(rc, 0, err)
        lines = [ln for ln in out.splitlines() if ln.startswith("주인 지시 표:")]
        self.assertEqual(lines, ["주인 지시 표: %s (규칙 문서 directives/MASTER_DIRECTIVE.md)" % tok])
        # the path from the ledger's token record when not given
        import hashlib
        rec = os.path.join(os.environ["CYS_LOCAL_DIR"], "repairs", "owner-tokens", hashlib.sha256(tok.encode()).hexdigest() + ".json")
        os.makedirs(os.path.dirname(rec))
        with open(rec, "w", encoding="utf-8") as f:
            json.dump({"paths": ["soul.md"]}, f)
        with path_with(self.stub(GATE_OPEN, 0)):
            rc, out, _ = run_tp(owner_token=tok)
        self.assertEqual(rc, 0)
        self.assertIn("주인 지시 표: %s (규칙 문서 soul.md)" % tok, out)
        with path_with(self.stub(GATE_OPEN, 0)):
            rc, out, err = run_tp(owner_token="ot-short")
        self.assertEqual((rc, out), (2, ""))
        # one function: the gate's line, the token line and the merge lines all come from `_ticket_gate`
        src = open(orch.__file__, encoding="utf-8").read()
        tree = ast.parse(src)
        holders = {n.name for n in ast.walk(tree) if isinstance(n, ast.FunctionDef)
                   and any(isinstance(c, ast.Call) and getattr(c.func, "id", None) == "_owner_token_line" for c in ast.walk(n))}
        self.assertEqual(holders, {"_ticket_gate"})

    # T-9 / T-10 · E-4-11 · AU6 / AR4: the merge ticket's lines carry --files and R's OWN trigger; a
    # boot-critical repair gets the `--resolves` line (R1 / T1 · HJ1)
    def test_merge_ticket_lines(self):
        status = {"repair": "R-7", "trigger": "update", "classification": "general",
                  "files": [{"rel": "bin/a.py", "kind": "edit"}, {"rel": "bin/b c.py", "kind": "edit"},
                            {"rel": "settings:Stop:x.sh", "kind": {"hook_unregister": {"event": "Stop", "script": "x.sh"}}}]}
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-7")
        self.assertEqual(rc, 0, err)
        # RULINGS IG6 — REWRITTEN: the repair's hook target is kept. Old expectation, quoted:
        # "  1) cys repair begin --files bin/a.py 'bin/b c.py' --joins R-7 --trigger update" (the hook dropped)
        self.assertIn("  1) cys repair begin --files bin/a.py 'bin/b c.py' --unregister-hook Stop:x.sh --joins R-7 --trigger update", out)
        self.assertIn("  3) cys repair recheck R-7", out)
        self.assertNotIn("owner-order", out, "never a made-up trigger")
        status.update(classification="boot_critical", trigger="owner_order")
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, _ = run_tp(merge="R-7")
        self.assertIn("  1) cys repair begin --files bin/a.py 'bin/b c.py' --trigger owner-order --resolves R-7", out)
        self.assertNotIn("--joins", out)
        with path_with(self.stub(GATE_HELD, 95, None)):
            rc, out, err = run_tp(merge="R-7")
        self.assertEqual((rc, out), (2, ""), "a record that cannot be read gives no ticket")

    # A5795 (rule 0 · CEO A5840): step 3 of a protected repair's ticket is the sentence `cys` returns for this system;
    #   without an answer (an older binary) it names no approval and points to the repair's own status
    def test_merge_ticket_step_3_comes_from_cys(self):
        status = {"repair": "R-7", "trigger": "update", "classification": "boot_critical",
                  "files": [{"rel": "hooks/guard.sh", "kind": "edit"}]}
        mac = "  3) 리뷰어1·리뷰어2 서명 뒤: cys repair submit <새 수리 번호>  (주인의 최종 승인은 이 부서의 승인 탭)"
        for guide, want in ((rust_merge_ticket(), mac), ("<<merge-ticket>>", "  3) <<merge-ticket>>"),
                            (None, "  3) 리뷰어1·리뷰어2 서명을 받는다 — 그다음 할 일은 cys repair status <새 수리 번호> 가 말한다")):
            d = make_stub(os.path.join(self.tmp, "bin"), GATE_HELD, 95, status, self.log, guide)
            with path_with(d):
                rc, out, err = run_tp(merge="R-7")
            self.assertEqual(rc, 0, err)
            self.assertIn(want, out.splitlines(), "a5795 B12 merge-ticket: not the words cys returned")

    # RULINGS IK2: the merge ticket prints the department row's reason (the worker learns that R's bytes never
    # arrived, or that its check failed) — the row of the lane the ticket is FOR, nothing of another lane
    def test_merge_ticket_prints_the_rows_reason(self):
        sock = os.path.join(self.tmp, "state", "cys-dept-dept-a", "cys.sock")
        with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
            json.dump({"depts": {"dept-a": {"socket": sock}}}, f)
        import javis_lane
        key = javis_lane.lane_key(sock)
        why = "사본 검사 실패 — 살아 있는 파일은 바꾸지 않았습니다 · bin/a.py: 검사 시간 초과"
        status = {"repair": "R-7", "trigger": "update", "classification": "general",
                  "files": [{"rel": "bin/a.py", "kind": "edit"}],
                  "lane_rows": [{"lane": "base", "state_label": "검증됨", "reason": "적용 뒤 이 부서의 검사 통과"},
                                {"lane": key, "state_label": "충돌", "reason": why}]}
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-7", surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        lines = out.splitlines()
        self.assertIn("  까닭(이 부서의 행 · 충돌): %s" % why, lines)
        self.assertNotIn("적용 뒤 이 부서의 검사 통과", out, "never another lane's row")
        head = [i for i, ln in enumerate(lines) if ln.startswith("병합 티켓 — R-7")][0]
        self.assertTrue(lines[head + 1].startswith("  까닭("), "the reason follows the head line")

    # RULINGS JI1: the merge ticket prints the hook operations THIS lane completed for R (the daemon read them from
    # the operation records) — never another lane's; records the daemon could not read → its sentence, never nothing
    def test_merge_ticket_prints_the_lanes_completed_hook_operations(self):
        sock = os.path.join(self.tmp, "state", "cys-dept-dept-a", "cys.sock")
        with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
            json.dump({"depts": {"dept-a": {"socket": sock}}}, f)
        import javis_lane
        key = javis_lane.lane_key(sock)
        status = {"repair": "R-9", "trigger": "update", "classification": "general",
                  "files": [{"rel": "settings:Stop:x.sh", "kind": {"hook_unregister": {"event": "Stop", "script": "x.sh"}}}],
                  "lane_rows": [{"lane": key, "state_label": "충돌", "reason": ""}],
                  "hook_ops": [{"lane": key, "op": "op-1", "kind": "hook-unregister", "lines": ["Stop:x.sh"], "text": "훅 등록 해제(작업 op-1: Stop:x.sh)"},
                               {"lane": "base", "op": "op-2", "kind": "hook-unregister", "lines": ["Stop:x.sh"], "text": "훅 등록 해제(작업 op-2: Stop:x.sh)"}],
                  "hook_ops_unreadable": None}
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-9", surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        lines = out.splitlines()
        self.assertIn("  이 부서가 마친 훅 작업: 훅 등록 해제(작업 op-1: Stop:x.sh)", lines)
        self.assertNotIn("op-2", out, "never another lane's operation")
        status["hook_ops"] = []
        status["hook_ops_unreadable"] = "완료한 훅 작업을 확인할 수 없습니다 — R-9/ops: 목록을 읽을 수 없음"
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-9", surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        self.assertIn("  완료한 훅 작업을 확인할 수 없습니다 — R-9/ops: 목록을 읽을 수 없음", out.splitlines())
        # RULINGS JL1 (a): more records than the display read takes → the ticket is still produced, with that line
        status["hook_ops_unreadable"] = "완료한 훅 작업을 확인할 수 없습니다 — 작업 기록이 많습니다(256건·4194304바이트까지만 읽습니다)"
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-9", surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        self.assertIn("  완료한 훅 작업을 확인할 수 없습니다 — 작업 기록이 많습니다(256건·4194304바이트까지만 읽습니다)", out.splitlines())
        self.assertIn("  3) cys repair recheck R-9", out)

    # RULINGS KI1 (KF2): a repair that does not propagate to the asking lane — a rule-document repair made in another
    # lane — gets NO ticket line: refused before any line with the sentence of that lane's informational row (and the
    # way that is open: the lane's own owner order); before that row exists, with the same meaning. The daemon's own
    # answer is read from `status` (the lanes of its propagation), the class is not re-derived here. Control: a repair
    # whose propagation includes the lane still gets its ticket.
    def test_merge_ticket_is_refused_for_a_repair_that_does_not_reach_the_lane(self):
        sock = os.path.join(self.tmp, "state", "cys-dept-dept-a", "cys.sock")
        with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
            json.dump({"depts": {"dept-a": {"socket": sock}}}, f)
        import javis_lane
        key = javis_lane.lane_key(sock)
        said = "규칙 문서 수리 — 고친 부서에서만 적용됩니다. 이 부서에는 이 부서의 주인 지시로 적용하세요"
        status = {"repair": "R-11", "trigger": "owner_order", "classification": "rule_document",
                  "files": [{"rel": "directives/WORKER_DIRECTIVE.md", "kind": "edit"}],
                  "lanes": {"base": "검증됨"}, "propagation_complete": True,
                  "lane_rows": [{"lane": "base", "state_label": "검증됨", "reason": ""},
                                {"lane": key, "state_label": "대기", "reason": said}]}
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-11", surface="dept-a/surface:5")
        self.assertNotEqual(rc, 0, out)
        self.assertNotIn("병합 티켓", out)
        self.assertNotIn("--joins", out)
        self.assertIn("병합 티켓을 내지 않습니다 — R-11: " + said, err)
        # before the lane's informational row exists: refused with the same meaning
        status["lane_rows"] = [{"lane": "base", "state_label": "검증됨", "reason": ""}]
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-11", surface="dept-a/surface:5")
        self.assertNotEqual(rc, 0, out)
        self.assertNotIn("--joins", out)
        self.assertIn("이 부서(%s)에 전파되지 않습니다" % key, err)
        self.assertIn("이 부서의 주인 지시로", err)
        # control: the lane IS in the propagation → the ticket as before
        status.update({"classification": "general", "trigger": "update", "files": [{"rel": "bin/a.py", "kind": "edit"}],
                       "lanes": {"base": "검증됨", key: "충돌"}, "propagation_complete": False,
                       "lane_rows": [{"lane": key, "state_label": "충돌", "reason": "x"}]})
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-11", surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        self.assertIn("  1) cys repair begin --files bin/a.py --joins R-11 --trigger update", out)

    # RULINGS IG6: a HOOK-ONLY repair (a hook unregistration and no file) gets its merge ticket — the hook target
    # and R's trigger kept, `begin --unregister-hook … --joins R` and `recheck R` printed (no `--files`)
    def test_a_hook_only_repair_gets_its_merge_ticket(self):
        status = {"repair": "R-8", "trigger": "grant", "classification": "general",
                  "files": [{"rel": "settings:Stop:x.sh", "kind": {"hook_unregister": {"event": "Stop", "script": "x.sh"}}},
                            {"rel": "settings:PreToolUse:y z.sh", "kind": {"hook_unregister": {"event": "PreToolUse", "script": "y z.sh"}}}]}
        with path_with(self.stub(GATE_HELD, 95, status)):
            rc, out, err = run_tp(merge="R-8")
        self.assertEqual(rc, 0, err)
        self.assertIn("  1) cys repair begin --unregister-hook Stop:x.sh --unregister-hook 'PreToolUse:y z.sh' --joins R-8 --trigger grant", out)
        self.assertIn("  3) cys repair recheck R-8", out)
        self.assertNotIn("--files", out)
        bad = dict(status, files=[{"rel": "settings:Stop:x.sh", "kind": {"hook_unregister": {"event": "", "script": "x.sh"}}}])
        with path_with(self.stub(GATE_HELD, 95, bad)):
            rc, out, err = run_tp(merge="R-8")
        self.assertEqual((rc, out), (2, ""), "a hook target that cannot be read gives no ticket")

    # T-9 (the real CLI): the merge lines parse with the built `cys` when it is there (exit ≠ 2 = not a
    # usage error; no daemon is started — `cys repair` never autostarts, the socket points nowhere)
    def test_merge_lines_are_accepted_by_the_real_cli(self):
        td = os.environ.get("CARGO_TARGET_DIR")
        exe = os.path.join(td, "debug", "cys.exe" if os.name == "nt" else "cys") if td else None
        if not exe or not os.path.exists(exe):
            self.skipTest("the built cys binary is not available here (CARGO_TARGET_DIR/debug/cys)")
        env = dict(os.environ, HOME=self.tmp, CYS_SOCKET=os.path.join(self.tmp, "no.sock"), CYS_NO_AUTOSTART="1")
        for line in ["repair begin --files bin/a.py bin/b.py --joins R-7 --trigger update",
                     "repair begin --files bin/a.py --unregister-hook Stop:x.sh --joins R-7 --trigger update",
                     "repair begin --unregister-hook Stop:x.sh --joins R-7 --trigger update",  # IG6: hook-only
                     "repair begin --files bin/a.py --trigger owner-order --resolves R-7",
                     "repair recheck R-7"]:
            r = subprocess.run([exe] + line.split(), capture_output=True, text=True, env=env, timeout=60)
            self.assertNotEqual(r.returncode, 2, "%s → %s" % (line, r.stderr[-300:]))
        bad = subprocess.run([exe, "repair", "begin", "--joins", "R-7", "--trigger", "update"], capture_output=True, text=True, env=env, timeout=60)
        self.assertEqual(bad.returncode, 2, "a line without --files is refused by the parser (the mutation)")

    # RULINGS IK1 (blocking — queue blocking): a department whose HOME holds Korean letters or a space. The
    # key `javis_lane.lane_key` makes from its socket reaches the REAL `cys repair gate` as ONE argument (no
    # shell); with an empty ledger the answer is OPEN and the department's ordinary ticket goes out.
    def test_a_korean_or_spaced_home_gets_the_open_gate_of_the_real_cli(self):
        td = os.environ.get("CARGO_TARGET_DIR")
        exe = os.path.join(td, "debug", "cys.exe" if os.name == "nt" else "cys") if td else None
        if not exe or not os.path.exists(exe):
            self.skipTest("the built cys binary is not available here (CARGO_TARGET_DIR/debug/cys)")
        import javis_lane
        saved = {k: os.environ.get(k) for k in ("HOME", "CYS_NO_AUTOSTART")}
        os.environ["HOME"] = self.tmp
        os.environ["CYS_NO_AUTOSTART"] = "1"
        os.makedirs(os.environ["CYS_LOCAL_DIR"])  # the repairs root's parent exists, the ledger is empty
        try:
            for i, home in enumerate(("홍길동", "Hong Gil Dong", "홍 길동")):
                sock = os.path.join(self.tmp, "Users", home, ".local", "state", "cys-dept-sales %d" % i, "cys.sock")
                with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
                    json.dump({"depts": {"sales": {"socket": sock}}}, f, ensure_ascii=False)
                key, why = orch._gate_lane_key("sales")
                self.assertIsNone(why)
                self.assertEqual(key, javis_lane.lane_key(sock))
                with path_with(os.path.dirname(exe)):
                    state, v, why = orch._repair_gate(key)
                    self.assertEqual(state, "open", "%s → %s" % (key, why))
                    self.assertEqual(v["lane"], key)
                    rc, out, err = run_tp(surface="sales/surface:5")
                self.assertEqual(rc, 0, err)
                self.assertRegex(out, r"^\[Task delegation [0-9a-f]{8} — includes the four absolute-emphasis rules · work management anchor\]\n")
        finally:
            for k, v in saved.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v

    # HH7: in the HQ lane the conflict summary is printed once per distinct summary; the mark lives in
    # the tool's own state file, never under the repairs folder
    def test_conflict_summary_is_printed_once_per_summary(self):
        from unittest import mock
        g = dict(GATE_OPEN, conflict_summary="수리 충돌로 남은 부서 1곳: dept-a(R-1)")
        with path_with(self.stub(g, 0)):
            _, _, e0 = run_tp()  # not the HQ lane (this pack is no lane pack) → not printed
            with mock.patch.object(orch, "_issuer_lane", lambda: ("base", None)):
                _, _, e1 = run_tp()
                _, _, e2 = run_tp()
        self.assertNotIn("dept-a(R-1)", e0)
        self.assertIn("dept-a(R-1)", e1)
        self.assertNotIn("dept-a(R-1)", e2)
        self.assertTrue(os.path.exists(os.path.join(self.pack, "state", orch.REPAIR_SUMMARY_STATE)))
        self.assertFalse(os.path.exists(os.path.join(os.environ["CYS_LOCAL_DIR"], "repairs")))
        g2 = dict(GATE_OPEN, conflict_summary="수리 충돌로 남은 부서 2곳: dept-a(R-1), dept-b(R-1)")
        with path_with(self.stub(g2, 0)), mock.patch.object(orch, "_issuer_lane", lambda: ("base", None)):
            _, _, e3 = run_tp()
        self.assertIn("dept-b(R-1)", e3)

    # P3 (0.15.5 · CAUSE-A2 option 2): a lane's GENERAL conflict rows no longer hold the gate — they are a
    # WARNING on EVERY ticket of that lane (count + R-ids + the road), read from the gate's one JSON
    def _summary(self, *parts):
        return ("수리 충돌로 남은 부서 %d곳: %s — 일반 수리 충돌은 작업 배정을 막지 않고 티켓마다 경고로 따라갑니다"
                % (len(parts), ", ".join(parts)))

    def _warning_lines(self, with_gate_out, plain_out):
        have = set(plain_out.splitlines())
        return [x for x in with_gate_out.splitlines() if x not in have]

    def test_a_lane_with_general_conflict_rows_gets_the_warning_on_every_ticket(self):
        g = dict(GATE_OPEN, lane_conflicts=["R-4"], conflict_summary=self._summary("base(R-4)", "dept-a(R-2, R-4, R-6)"))
        with path_with(self.stub(GATE_OPEN, 0)):
            _, plain, _ = run_tp()
        with path_with(self.stub(g, 0)):
            for n in range(3):                       # EVERY ticket — not once per summary
                rc, out, err = run_tp()
                self.assertEqual(rc, 0, err)
                warn = self._warning_lines(out, plain)
                self.assertTrue(warn, "ticket %d carries no warning" % n)
                text = "\n".join(warn)
                self.assertIn("1건", text)
                self.assertIn("R-4", text)
                self.assertNotIn("R-2", text)         # another lane's rows are not this lane's warning
                self.assertIn("cys repair recheck", text)   # the road: merge, then recheck
                self.assertIn("막지 않", text)

    def test_a_ticket_for_a_department_carries_that_departments_rows(self):
        sock = os.path.join(self.tmp, "state", "cys-dept-dept-a", "cys.sock")
        with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
            json.dump({"depts": {"dept-a": {"socket": sock}}}, f)
        import javis_lane
        key = javis_lane.lane_key(sock)
        g = dict(GATE_OPEN, lane_conflicts=["R-2", "R-4", "R-6"], conflict_summary=self._summary("base(R-4)", "%s(R-2, R-4, R-6)" % key))
        with path_with(self.stub(GATE_OPEN, 0)):
            _, plain, _ = run_tp(surface="dept-a/surface:5")
        with path_with(self.stub(g, 0)):
            rc, out, err = run_tp(surface="dept-a/surface:5")
        self.assertEqual(rc, 0, err)
        text = "\n".join(self._warning_lines(out, plain))
        for rid in ("R-2", "R-4", "R-6"):
            self.assertIn(rid, text)
        self.assertIn("3건", text)

    def test_the_holding_row_is_not_in_the_warning_and_a_foreign_lane_gets_none(self):
        # a row marked as the one that HOLDS belongs to the hold text, not to the warning
        g = dict(GATE_OPEN, lane_conflicts=["R-2"], conflict_summary=self._summary("base(R-2, R-6[최종 승인 필요])"))
        with path_with(self.stub(GATE_OPEN, 0)):
            _, plain, _ = run_tp()
        with path_with(self.stub(g, 0)):
            _, out, _ = run_tp()
        text = "\n".join(self._warning_lines(out, plain))
        self.assertIn("R-2", text)
        self.assertNotIn("R-6", text)
        # a summary that names only other lanes (even one whose key ends with ours) → the ticket is unchanged
        g2 = dict(GATE_OPEN, lane_conflicts=[], conflict_summary=self._summary("other-base(R-9)", "dept-b(R-1)"))
        with path_with(self.stub(g2, 0)):
            _, out2, _ = run_tp()
        self.assertEqual(out2, plain)

    def test_the_warning_is_on_phase_plans_and_repair_tickets_too(self):
        g = dict(GATE_OPEN, lane_conflicts=["R-4"], conflict_summary=self._summary("base(R-4)"))
        with path_with(self.stub(GATE_OPEN, 0)):
            _, plain_pp, _ = run_pp()
        with path_with(self.stub(g, 0)):
            rc, out, err = run_pp()
            rc2, out2, err2 = run_tp(repair="R-7")
        self.assertEqual((rc, rc2), (0, 0), (err, err2))
        self.assertIn("R-4", "\n".join(self._warning_lines(out, plain_pp)))
        self.assertIn("R-4", out2)

    def test_a_held_gate_still_refuses_and_the_warning_never_replaces_the_cause(self):
        g = dict(GATE_HELD, lane_conflicts=["R-4"], conflict_summary=self._summary("base(R-4)"))
        with path_with(self.stub(g, 95)):
            rc, out, err = run_tp()
        self.assertEqual((rc, out), (1, ""))
        self.assertIn("대기 1건", err)

    # ── P3-FIX1 (M1): the warning is decided by DATA (the gate's `lane_conflicts`), never by parsing the display text ──
    # a lane key can hold spaces and a spaced em dash (a HOME folder's name); the display summary puts the key in
    # unchanged, and the old reader split that text at the first " — " and lost the lane with its R-ids.
    F1_NAMES = ("Cho Yoon-sik — Work Folder", "My Dept Folder", "dept (a) (b)", "a, b", "홍길동 — 영업 1팀 (본부)",
                "weird(R-9), other — tail")

    def _dept_key(self, name, dept="dept-a"):
        import javis_lane
        sock = os.path.join(self.tmp, "Users", name, ".local", "state", "cys-dept-%s" % dept, "cys.sock")
        with open(os.environ["CYS_DEPTS_JSON"], "w", encoding="utf-8") as f:
            json.dump({"depts": {dept: {"socket": sock}}}, f, ensure_ascii=False)
        return javis_lane.lane_key(sock)

    def test_a_lane_key_with_a_spaced_em_dash_or_other_odd_characters_still_gets_the_warning(self):
        for name in self.F1_NAMES:
            key = self._dept_key(name)
            g = dict(GATE_OPEN, lane_conflicts=["R-2", "R-4"],
                     conflict_summary=self._summary("base(R-1)", "%s(R-2, R-4)" % key))
            with path_with(self.stub(GATE_OPEN, 0)):
                _, plain, _ = run_tp(surface="dept-a/surface:5")
            with path_with(self.stub(g, 0)):
                rc, out, err = run_tp(surface="dept-a/surface:5")
            self.assertEqual(rc, 0, "%r: %s" % (name, err))
            text = "\n".join(self._warning_lines(out, plain))
            self.assertIn("R-2", text, "lane %r: the warning was lost" % key)
            self.assertIn("R-4", text, "lane %r" % key)
            self.assertIn("2건", text, "lane %r" % key)

    def test_the_decision_is_the_field_and_the_display_text_never_decides(self):
        key = self._dept_key("Cho Yoon-sik — Work Folder")
        with path_with(self.stub(GATE_OPEN, 0)):
            _, plain, _ = run_tp(surface="dept-a/surface:5")
        # the text names the lane with rows, the field says none → no warning
        g = dict(GATE_OPEN, lane_conflicts=[], conflict_summary=self._summary("%s(R-9)" % key))
        with path_with(self.stub(g, 0)):
            _, out, _ = run_tp(surface="dept-a/surface:5")
        self.assertEqual(out, plain)
        # the text says nothing (no summary at all), the field lists rows → warning
        g2 = dict(GATE_OPEN, lane_conflicts=["R-3"], conflict_summary=None)
        with path_with(self.stub(g2, 0)):
            _, out2, _ = run_tp(surface="dept-a/surface:5")
        self.assertIn("R-3", "\n".join(self._warning_lines(out2, plain)))

    def test_an_open_answer_without_a_readable_field_carries_a_plain_could_not_list_warning(self):
        with path_with(self.stub(GATE_OPEN, 0)):
            _, plain, _ = run_tp()
        bad = {"missing (an old binary)": {k: v for k, v in GATE_OPEN.items() if k != "lane_conflicts"},
               "null": dict(GATE_OPEN, lane_conflicts=None),
               "a string": dict(GATE_OPEN, lane_conflicts="R-1"),
               "an object": dict(GATE_OPEN, lane_conflicts={"ids": ["R-1"]}),
               "a bad member": dict(GATE_OPEN, lane_conflicts=["R-1", "bogus"]),
               "a number": dict(GATE_OPEN, lane_conflicts=["R-1", 5])}
        for what, g in bad.items():
            with path_with(self.stub(g, 0)):
                rc, out, err = run_tp()
            self.assertEqual(rc, 0, "%s: %s" % (what, err))
            warn = "\n".join(self._warning_lines(out, plain))
            self.assertTrue(warn, "%s: the ticket went out with NOTHING" % what)
            self.assertIn("확인할 수 없", warn, what)
            self.assertIn("cys repair status", warn, what)
        # the gate's own reason rides along when it gave one (the lane's read failed)
        g = dict(GATE_OPEN, lane_conflicts=None, lane_conflicts_error="R-9: 수리 기록을 읽을 수 없습니다")
        with path_with(self.stub(g, 0)):
            _, out, _ = run_tp()
        self.assertIn("R-9: 수리 기록을 읽을 수 없습니다", "\n".join(self._warning_lines(out, plain)))
        # an empty list is "none": the ticket is unchanged
        with path_with(self.stub(dict(GATE_OPEN, lane_conflicts=[]), 0)):
            _, same, _ = run_tp()
        self.assertEqual(same, plain)

    # the real binary + a real ledger fixture on disk: the whole road, not a stub of it
    def _real_cli_exe(self):
        td = os.environ.get("CARGO_TARGET_DIR")
        exe = os.path.join(td, "debug", "cys.exe" if os.name == "nt" else "cys") if td else None
        if not exe or not os.path.exists(exe):
            self.skipTest("the built cys binary is not available here (CARGO_TARGET_DIR/debug/cys)")
        return exe

    def _write_ledger(self, key, general_ids, holding_ids=()):
        """`<local>/repairs`: one in-force repair per id, a conflict row of `key` for each, and the lane's job state
        (no catch-up recorded) — what a department born with only conflict rows looks like on disk."""
        root = os.path.join(os.environ["CYS_LOCAL_DIR"], "repairs")
        os.makedirs(os.path.join(root, "lanes"), exist_ok=True)
        for rid, cls in [(i, "general") for i in general_ids] + [(i, "boot_critical") for i in holding_ids]:
            rec = {"schema": 1, "id": rid, "created_at": 1.0, "trigger": "owner_order", "symptom": "", "cause": "",
                   "classification": cls, "files": [], "worker_record": None, "verify": None, "audit": None,
                   "audit_due_at": None, "approval": None, "owner_token_sha256": None, "attempt": 1, "methods": [],
                   "resubmits": [], "pending_request": None, "lock": None, "state": "probation",
                   "intake_signatures": [], "owner_original": False, "origin_lane": "base", "resolves": None,
                   "committed": [], "fixer_seats": [], "checks": [], "reapplies": None}
            row = {"schema": 1, "repair": rid, "lane": key, "state": "conflict", "probation": None, "merge": None,
                   "merge_history": [], "approval_ref": None, "conflict_live": [], "applied": [], "applied_history": [],
                   "merge_base": [], "merge_lock": None, "merge_attempt": 0, "reason": "", "updated_at": 1.0}
            d = os.path.join(root, rid)
            os.makedirs(os.path.join(d, "lanes"), exist_ok=True)
            with open(os.path.join(d, "record.json"), "w", encoding="utf-8") as f:
                json.dump(rec, f, ensure_ascii=False)
            with open(os.path.join(d, "lanes", key + ".json"), "w", encoding="utf-8") as f:
                json.dump(row, f, ensure_ascii=False)
        job = {"schema": 1, "lane": key, "last_incarnation": "t", "last_probation_check": 1.0, "last_sweep": 1.0,
               "initial_catchup_complete": False, "pack_instance": None, "pack_dir": None, "pack_dir_identity": None,
               "pack_generation": None}
        with open(os.path.join(root, "lanes", key + ".job.json"), "w", encoding="utf-8") as f:
            json.dump(job, f, ensure_ascii=False)

    def test_the_real_cli_and_a_real_ledger_warn_for_a_lane_with_a_spaced_em_dash(self):
        exe = self._real_cli_exe()
        saved = {k: os.environ.get(k) for k in ("HOME", "CYS_NO_AUTOSTART", "CYS_SOCKET")}
        os.environ["HOME"] = self.tmp
        os.environ["CYS_NO_AUTOSTART"] = "1"
        os.makedirs(os.environ["CYS_LOCAL_DIR"])
        try:
            for name in ("Cho Yoon-sik — Work Folder", "홍길동 — 영업 1팀 (본부)", "dept (a) (b)", "a, b"):
                key = self._dept_key(name, "sales")
                shutil.rmtree(os.path.join(os.environ["CYS_LOCAL_DIR"], "repairs"), ignore_errors=True)
                with path_with(os.path.dirname(exe)):
                    _, plain, _ = run_tp(surface="sales/surface:5")   # the same ticket, empty ledger: no warning
                self._write_ledger(key, ["R-1", "R-2"])
                with path_with(os.path.dirname(exe)):
                    state, v, why = orch._repair_gate(key)
                    self.assertEqual(state, "open", "%s → %s" % (key, why))
                    self.assertEqual(v.get("lane_conflicts"), ["R-1", "R-2"], "%s: %s" % (key, v))
                    rc, out, err = run_tp(surface="sales/surface:5")
                self.assertEqual(rc, 0, err)
                warn = "\n".join(self._warning_lines(out, plain))
                self.assertIn("R-1", warn, "lane %r: the ticket carries no warning" % key)
                self.assertIn("R-2", warn, key)
                self.assertIn("2건", warn, key)
            # the registry cannot list the lane at all (none on disk): the ids still come from the lane's own rows
            key = self._dept_key("Cho Yoon-sik — Work Folder", "sales")
            sock = os.path.join(self.tmp, "Users", "Cho Yoon-sik — Work Folder", ".local", "state", "cys-dept-sales", "cys.sock")
            os.remove(os.environ["CYS_DEPTS_JSON"])
            shutil.rmtree(os.path.join(os.environ["CYS_LOCAL_DIR"], "repairs"), ignore_errors=True)
            os.environ["CYS_SOCKET"] = sock
            with path_with(os.path.dirname(exe)):
                _, plain, _ = run_tp()
            self._write_ledger(key, ["R-1", "R-2"])
            with path_with(os.path.dirname(exe)):
                rc, out, err = run_tp()
            self.assertEqual(rc, 0, err)
            self.assertIn("R-2", "\n".join(self._warning_lines(out, plain)), "no registry: the warning was lost")
            # the row that HOLDS is not in the list, and the gate is held then
            shutil.rmtree(os.path.join(os.environ["CYS_LOCAL_DIR"], "repairs"), ignore_errors=True)
            self._write_ledger(key, ["R-1"], ["R-5"])
            with path_with(os.path.dirname(exe)):
                state, v, why = orch._repair_gate(key)
            self.assertEqual(state, "held", why)
            self.assertEqual(v.get("lane_conflicts"), ["R-1"], v)
        finally:
            for k, v in saved.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v

    # T-7 · Q4 census: every place that builds a delegation ticket calls the gate; a new builder
    # without it fails (mutation below)
    def test_every_ticket_builder_calls_the_gate(self):
        src = open(orch.__file__, encoding="utf-8").read()
        self.assertEqual(self.ungated(src), set())
        mutated = src + "\n\ndef cmd_new_builder(args):\n    return build_task_ticket('T', 'S', 'C', 'worker', rules=[])\n"
        self.assertEqual(self.ungated(mutated), {"cmd_new_builder"})

    @staticmethod
    def ungated(src):
        tree = ast.parse(src)
        selftest_only = {"cmd_self_test"}  # in-process self-test: builds sample tickets it never delivers
        bad = set()
        for fn in (n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef)):
            if fn.name in ("build_task_ticket",) or fn.name in selftest_only:
                continue
            names = {getattr(c.func, "id", None) for c in ast.walk(fn) if isinstance(c, ast.Call)}
            if "build_task_ticket" in names and "_ticket_gate" not in names:
                bad.add(fn.name)
        return bad


if __name__ == "__main__":
    unittest.main()

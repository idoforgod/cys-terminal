#!/usr/bin/env python3
"""U5 TEXT (0.15.4): one pin per changed sentence of the rotate refusal, and the controls that keep their verdict.

The circle before: a master or worker refused by `cys-dept rotate` was told "ask the CSO", and the CSO's capability hook says
"report to master". The refusal now ends in ONE true sentence that names the road that works: the owner's app (top-bar
[↻ 재시작] button, or the status-bar daemon badge after an update) restarts the main daemon AND the department daemons
together; there is no way to pick one department.

Rows (each is its own test):
  P1 refused by the daemon's answer (master)  -> rc 7, the phrase 'CSO/GUI 전용', the new sentence, no 'CSO에 요청하라'
  P2 refused by the daemon's answer (worker)  -> same
  P3 refused by the env clause (no daemon)    -> same
  P4 down is NOT changed                      -> still 'CSO에 요청하라.', not the rotate sentence (not measured, not touched)
  P5 the CSO still passes the gate            -> rc 8 ('no such dept': past the gate, nothing touched)
  P6..P7 the docs carry their sentence (CEO header + the composed CEO_TEMPLATE; the manual)
  (no CSO_DIRECTIVE line: that file sits exactly at its byte-budget ratchet, test_directive_byte_budget_ratchet)
Run:  CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_rotate_text_u5.py
Hermetic: the sandbox of test_role_authority_shell.py (fake HOME, env -i, a `cys` stub); no live daemon, no lane touched.
"""
import importlib.util
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACK = HERE.parents[1]
REPO = PACK.parent
DEPT = PACK / "bin" / "cys-dept"

_spec = importlib.util.spec_from_file_location("role_authority_shell_u5", str(HERE / "test_role_authority_shell.py"))
_ras = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_ras)

# the ONE sentence of the refusal (cys-dept) and the sentences of the docs - exact text
S_REFUSAL = ("작업을 저장하고 대기 중인 메시지가 모두 전달된 뒤, 앱 상단의 [↻ 재시작]을 눌러 "
             "메인 데몬과 연결 가능한 등록 부서 데몬을 순서대로 다시 시작하세요. 부서 하나만 다시 시작하려면 작업 목록에서 그 부서 줄의 「다시 시작」을 누르세요.")
S_CEO = ("단 `rotate`(데몬 회전·재시작)는 CSO 좌석에서도 실행되지 않는다(CSO 능력 게이트가 `cys-dept` 를 막는다) — 오너가 앱에서 한다: 위쪽 [↻ 재시작] 버튼은 "
         "메인 데몬과 부서 데몬들을 함께, 작업 목록에서 부서 줄의 「다시 시작」은 그 부서 하나만 다시 켠다(업데이트 뒤 상태바의 데몬 배지는 그 목록을 연다).")
S_MANUAL = ("- 데몬을 새로 켜는 길은 앱 하나입니다: 상단바 **[↻ 재시작]** 버튼이 메인 데몬과 부서 데몬들을 함께, 작업 목록(위 배지를 눌러도 열립니다)에서 부서 줄의 "
            "**「다시 시작」** 단추가 그 부서 하나만 저장한 뒤 다시 켜고 좌석을 복원합니다. 좌석(master·CSO·워커)이 `cys-dept rotate` 로 대신할 수는 없습니다(master·워커는 exit 7 로 거부되고, CSO 는 능력 게이트가 막습니다).")
PHRASE = "부서 lifecycle mutation은 CSO/GUI 전용"
OLD_ADVICE = "CSO에 요청하라."


class RotateRefusalText(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.sb = _ras.Sandbox(Path(self._tmp.name))

    def run_dept(self, verb, role_answer, env_role, daemon_ok=True):
        self.sb.configure(STUB_OUT=role_answer, STUB_RC="0" if daemon_ok else "1", CYS_ROLE=env_role)
        return self.sb.run(["bash", str(DEPT), verb, "x"])

    def assert_new_refusal(self, r):
        self.assertEqual(r.returncode, 7, r.stderr)
        self.assertIn(PHRASE, r.stderr)
        self.assertIn("단일소유 강제", r.stderr)
        self.assertIn(S_REFUSAL, r.stderr)
        self.assertNotIn(OLD_ADVICE, r.stderr, "the circle ('ask the CSO') must be gone from the rotate refusal")

    def test_p1_master_refused_by_the_daemons_answer(self):
        self.assert_new_refusal(self.run_dept("rotate", "master", "master"))

    def test_p2_worker_refused_by_the_daemons_answer(self):
        self.assert_new_refusal(self.run_dept("rotate", "worker", "worker"))

    def test_p3_refused_by_the_env_clause_when_no_daemon_answers(self):
        r = self.run_dept("rotate", "", "master", daemon_ok=False)
        self.assert_new_refusal(r)

    def test_p4_down_is_not_changed(self):
        r = self.run_dept("down", "master", "master")
        self.assertEqual(r.returncode, 7, r.stderr)
        self.assertIn(PHRASE, r.stderr)
        self.assertIn(OLD_ADVICE, r.stderr)
        self.assertNotIn(S_REFUSAL, r.stderr)

    def test_p5_the_cso_still_passes_the_gate(self):
        r = self.run_dept("rotate", "cso", "cso")
        self.assertEqual(r.returncode, 8, r.stderr)              # 8 = not registered: past the gate, nothing touched
        self.assertNotIn("단일소유 강제", r.stderr)


class DocSentences(unittest.TestCase):
    def read(self, rel):
        return (REPO / rel).read_text(encoding="utf-8")

    def test_p6_ceo_header_and_the_composed_template(self):
        self.assertIn(S_CEO, self.read("scripts/ceo_template_header.md"))
        self.assertIn(S_CEO, self.read("cysjavis-pack/directives/CEO_TEMPLATE.md"))

    def test_p7_manual(self):
        self.assertIn(S_MANUAL, self.read("USER-MANUAL.md"))


if __name__ == "__main__":
    unittest.main(verbosity=2)

"""Row 13(a): exercise the real refusal routes with a scratch registry and role stub."""

from pathlib import Path
import tempfile
import unittest

from test_capgate_hook_shell import _HookEnv
from test_role_authority_shell import DEPT, Sandbox


GUIDANCE = (
    "작업을 저장하고 대기 중인 메시지가 모두 전달된 뒤, 앱 상단의 [↻ 재시작]을 눌러 "
    "메인 데몬과 연결 가능한 등록 부서 데몬을 순서대로 다시 시작하세요."
)


class RotateShellGuidance(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="rotate-shell-")
        self.addCleanup(scratch.cleanup)
        self.sandbox = Sandbox(Path(scratch.name))

    def command(self, verb, role):
        self.sandbox.configure(STUB_OUT=role, CYS_ROLE=role)
        return self.sandbox.run(["/bin/bash", str(DEPT), verb, "dept-fixture"])

    def test_resolved_master_denial_names_the_existing_restart(self):
        reply = self.command("rotate", "master")
        self.assertEqual(reply.returncode, 7, reply.stderr)
        self.assertEqual(reply.stdout, "")
        self.assertIn("데몬 권위 역할=master", reply.stderr)
        self.assertIn(GUIDANCE, reply.stderr)

    def test_other_lifecycle_denial_retains_its_guidance(self):
        reply = self.command("down", "master")
        self.assertEqual(reply.returncode, 7, reply.stderr)
        self.assertIn("CSO에 요청하라.", reply.stderr)
        self.assertNotIn(GUIDANCE, reply.stderr)

    def test_resolved_cso_reaches_the_existing_registry_check(self):
        # The empty scratch registry guarantees a safe refusal before any stop.
        reply = self.command("rotate", "cso")
        self.assertEqual(reply.returncode, 8, reply.stderr)
        self.assertIn("미등재", reply.stderr)
        self.assertNotIn(GUIDANCE, reply.stderr)


class RotateHookGuidance(_HookEnv):
    def setUp(self):
        super().setUp()
        self.fake_cys(role="cso")

    def command(self, args):
        return self.run_hook(
            "Bash", {"command": args}, cwd=self.home,
            CYS_ROLE="cso", CYS_SURFACE_ID="7",
        )

    def test_exact_cso_rotate_denial_names_the_existing_restart(self):
        reply = self.command("cys-dept rotate dept-fixture")
        self.assertEqual(reply.rc, 0, reply.err)
        self.assertTrue(reply.denied, reply.out)
        self.assertIn(GUIDANCE, reply.reason)

    def test_other_department_denials_retain_their_reason(self):
        for command in (
            "cys-dept down dept-fixture",
            "cys-dept rotate",
            "cys-dept rotate --extra",
            "cys-dept rotate dept-fixture --extra",
            "cys-dept rotate dept-fixture; ls",
            "cys-dept rotate dept-fixture > fixture.out",
        ):
            with self.subTest(command=command):
                reply = self.command(command)
                self.assertEqual(reply.rc, 0, reply.err)
                self.assertTrue(reply.denied, reply.out)
                self.assertIn("CSO 허용 접두 목록 밖이다", reply.reason)
                self.assertNotIn(GUIDANCE, reply.reason)

    def test_read_only_command_keeps_its_allow_result(self):
        reply = self.command("cys status")
        self.assertEqual(reply.rc, 0, reply.err)
        self.assertFalse(reply.denied, reply.reason)


if __name__ == "__main__":
    unittest.main(verbosity=2)

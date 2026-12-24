#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_capgate_hook_shell.py — 능력 게이트 훅의 **셸 배선**을 종단으로 재는 회귀 검체(0.14.31 R1).

왜 이 파일이 필요한가(리뷰 R1 · 두 리뷰어가 같은 곳을 짚었다):
  `role-capability-gate.sh --self-test` 는 **파이썬 판정기만** 돈다 — 임시파일 입력·역할 해소·
  캐시·boot-epoch 키·python 부재 비대칭·deny JSON 방출은 그 분기를 통째로 **건너뛴다**.
  즉 종전에는 신설된 셸 층(약 130행)에 자동 검체가 0이었고, 캐시로 게이트가 열리는 결함을
  잡을 수 있는 검체가 하나도 없었다. 여기서는 훅을 **실제로 실행**해서 잰다.

무엇을 막는가:
  ① 캐시 오염으로 게이트가 열리는 회귀(CYS_ROLE=cso 인데 `master` 캐시가 통과시키던 것).
  ② 게이트 대상 캐시를 fast-path 로 써서 **역할 승계**(reviewer→CSO)에 옛 정책이 남는 회귀.
  ③ 비대상 좌석이 매 도구 호출마다 데몬 RPC 를 내는 회귀(전 pane 지연 · 봉인표 ④ 방향).
  ④ 권위 있는 '역할 없음'을 캐시하지 않아 무역할 pane 이 매 호출 RPC 를 내는 회귀.
  ⑤ python 부재 비대칭(reviewer exit 2 / CSO 강등 exit 0)의 회귀.
  ⑥ 큰 Write 본문이 판정에 **도달하지 못하는** 회귀(임시 파일 경로) · 임시 파일 잔재.
  ⑦ 예산 카운터가 동시 호출에서 유실되는 회귀(원자 증가).
  ⑧ 역할 미확정(캐시·env 불일치)에서 한쪽 정책만 적용되는 회귀(교집합 판정).
  ⑨ **안전 검사를 지워도 self-test 가 통과하는 사각지대**(음성 대조 — 이 파일의 마지막 클래스).

라이브 무접촉: HOME·TMPDIR·CYS_STATE_DIR·PATH 전부 임시 디렉터리이고 `cys` 는 스텁이다.
데몬·소켓에 접속하지 않는다(스텁이 stdout 한 줄을 낼 뿐이다).

실행: CYS_PACK_DIR="$(mktemp -d)" JAVIS_ROOT="$(mktemp -d)" \
      python3 cysjavis-pack/bin/tests/test_capgate_hook_shell.py
"""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest

BIN = Path(__file__).resolve().parent.parent
PACK = BIN.parent
HOOK = PACK / "hooks" / "role-capability-gate.sh"
LIB = PACK / "hooks" / "_lib.sh"
sys.dont_write_bytecode = True

# ★A2(v0.14.33 · 2026-09-11 · 우분투 레인 첫 실행이 잡은 두 번째 비대칭): **bash 를 먼저** 찾는다.
#   종전 `which("sh") or which("bash")` 는 macOS 에서만 맞는 코드였다 — 거기선 `/bin/sh` 가 곧
#   bash(3.2)라 `sh` 를 잡아도 bash 를 잰 셈이었다. 우분투에서 `/bin/sh` 는 **dash** 이고 dash 에는
#   중괄호 확장도 `$'…'`(ANSI-C 인용)도 **없다**. 그래서 이 파일의 `bash_words` 가 세우는 "선행 사실"
#   (= bash 가 그 조각을 어떤 인자들로 펼치는가)이 리눅스에서 거짓이 돼 4건이 붉었다.
#   두 가지가 함께 틀렸다:
#     ① `bash_words` 는 이름 그대로 **bash 의 단어분리**를 재야 한다 — 그것이 이 검체들이 방어하려는
#        위협 모델이다(에이전트의 Bash 도구가 bash 로 펼친 뒤 훅이 그 문자열을 본다).
#     ② 판정 대상 훅 `role-capability-gate.sh` 의 셔뱅이 `#!/usr/bin/env bash` 다 — 실기는 bash 로
#        돈다. dash 로 부르던 종전 호출은 실기와 다른 세계에서 잰 것이다(우연히 통과했을 뿐).
#   한 줄로 둘 다 닫는다. macOS 에서는 `which("bash")` 가 `/bin/bash`(3.2) = 종전 `/bin/sh` 와 같은
#   바이너리라 **로컬 거동 변화 0**(실측)이고, 우분투에서만 dash → bash 로 바뀐다.
#   ※ `test_completion_guard_notice.py` 는 그대로 `sh` 를 쓴다 — 그쪽 훅은 셔뱅이 `#!/bin/sh` 인
#     진짜 POSIX 스크립트라 sh 로 재는 것이 맞다(여기서 같이 바꾸면 그 검체를 약화한다).
SH = shutil.which("bash") or shutil.which("sh")
# 셸이 없으면(이론상 Windows 비-GitBash) 이 파일은 통째로 건너뛴다 — 없는 셸을 부르는 것보다
# '재지 못했다'를 드러내는 것이 낫다(판정 불능은 통과가 아니다).
NEED_SH = unittest.skipIf(not SH, "bash·sh 모두 부재 — 셸 종단 검체 실행 불가")


CACHE_DIR_NAME = "cys-role-authority.d"
CACHE_PREFIX = "cys-capgate-role-"


def _slug(v):
    """공용 `cys_role_slug`(`tr -cs 'A-Za-z0-9.-' '_'` + 80자 절단) 미러.

    ★0.14.31 성찰 G1: 훅 전용 `capgate_slug`(손실 치환·절단 없음)를 없애고 공용층 규칙으로
      접었다. 이 미러가 어긋나면 아래 캐시 검체가 **엉뚱한 파일**을 심어 조용히 통과한다.
    """
    return re.sub(r"[^A-Za-z0-9.-]+", "_", v or "")[:80]


def _pct(v):
    """공용 `cys_role_pct_esc` 미러(`%`→`%25` 먼저, `:`→`%3A`)."""
    return (v or "").replace("%", "%25").replace(":", "%3A")


def sock_id(env):
    """공용 `cys_role_sock_id_init` 미러 — 캐시 레코드에 **원문 그대로** 실리는 종단점 신원."""
    s = env.get("CYS_SOCKET") or env.get("JAVIS_SOCKET") or env.get("AITERM_SOCKET") or ""
    if s:
        if not (s.startswith("/") or (("/" not in s) and
                                      (s.startswith("\\\\.\\pipe\\") or
                                       s.startswith("\\\\?\\pipe\\")) and len(s) > 9)):
            return ""
    else:
        s = "default:%s:%s" % (_pct(env.get("XDG_STATE_HOME", "")), _pct(env.get("HOME", "")))
    if len(s.encode("utf-8")) > 512 or "\n" in s or "\r" in s:
        return ""
    return s


def _no_python(name):
    return not (name.startswith("python") or name == "py")      # the names `cys_resolve_py` (_lib.sh) looks for


def link_tool_farm(dest, keep, src_dirs=("/bin", "/usr/bin")):
    """Link every tool of `src_dirs` that `keep(name)` accepts into `dest`, a one-directory PATH.

    The directories may share names: on a merged-/usr Linux /bin IS /usr/bin.  As in a PATH search, the first directory with a
    usable entry wins: a name the farm already holds is left alone (`lexists` asks about the entry itself; `exists` follows the
    link and calls a dangling one absent), and a source that resolves to nothing is not linked, so a later directory can
    still supply that tool."""
    for src_dir in src_dirs:
        for n in os.listdir(src_dir):
            src, dst = os.path.join(src_dir, n), Path(dest) / n
            if keep(n) and not os.path.lexists(dst) and os.path.exists(src):
                os.symlink(src, dst)


class HookRun(object):
    """훅 1회 실행 결과."""

    def __init__(self, rc, out, err):
        self.rc, self.out, self.err = rc, out, err

    @property
    def denied(self):
        try:
            doc = json.loads(self.out or "{}")
        except ValueError:
            return False
        hso = doc.get("hookSpecificOutput") or {}
        return hso.get("permissionDecision") == "deny"

    @property
    def reason(self):
        try:
            return (json.loads(self.out or "{}").get("hookSpecificOutput") or {}).get(
                "permissionDecisionReason", "")
        except ValueError:
            return ""


@NEED_SH
class _HookEnv(unittest.TestCase):
    """격리 환경 + 실행 헬퍼(테스트 없음)."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="capgate-hook-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.home = self.root / "home"
        self.tmpdir = self.root / "tmp"
        self.state = self.home / ".cys" / "state"
        self.pack = self.root / "pack"
        self.fakebin = self.root / "fakebin"
        for d in (self.home, self.tmpdir, self.state, self.pack / "round",
                  self.pack / "bin", self.fakebin):
            d.mkdir(parents=True, exist_ok=True)
        self.cyslog = self.root / "cys-calls.log"
        self.cysenvlog = self.root / "cys-env.log"
        self.env = dict(os.environ)
        self.env.update({
            "HOME": str(self.home),
            "TMPDIR": str(self.tmpdir),
            "CYS_STATE_DIR": str(self.state),
            "CYS_PACK_DIR": str(self.pack),
            "CYS_PY": sys.executable,
            "CYS_FAKE_LOG": str(self.cyslog),
            "CYS_FAKE_ENV_LOG": str(self.cysenvlog),
            "PATH": os.pathsep.join([str(self.fakebin)] + self._clean_path()),
        })
        for k in ("CYS_ROLE", "CYS_SURFACE_ROLE", "CYS_SURFACE_ID", "CYS_SOCKET",
                  "CYS_BIN", "CAPGATE_ROLE_ALT", "CAPGATE_INPUT", "CAPGATE_INPUT_FILE"):
            self.env.pop(k, None)

    # ── 스텁 ────────────────────────────────────────────────────────────────
    @staticmethod
    def _clean_path():
        """실 `cys` 가 들어 있는 PATH 항목을 뺀다 — 검체가 **라이브 데몬**에 묻지 않게 한다
        (읽기 전용 RPC 라도 검체는 자기 세계 안에서 결정론이어야 한다)."""
        out = []
        for d in (os.environ.get("PATH", "") or "").split(os.pathsep):
            if not d:
                continue
            if any(os.path.exists(os.path.join(d, n)) for n in ("cys", "cys.exe")):
                continue
            out.append(d)
        return out

    def fake_cys(self, role="", rc=0):
        """PATH 위의 `cys` 스텁 — 호출을 기록하고 지정한 역할 1줄을 낸다."""
        p = self.fakebin / "cys"
        body = ["#!/bin/sh", 'printf "%s\\n" "$*" >> "$CYS_FAKE_LOG"',
                # ★스텁이 **받은 env** 를 기록한다 — 소스 문자열 핀이 아니라 실제 자식 환경으로
                #   `CYS_NO_AUTOSTART` 봉인을 잰다(0.14.31 성찰 G5).
                'printf "%s\\n" "${CYS_NO_AUTOSTART:-unset}" >> "$CYS_FAKE_ENV_LOG"']
        if role:
            body.append('printf "%s\\n"' % role)
        body.append("exit %d" % rc)
        p.write_text("\n".join(body) + "\n", encoding="utf-8")
        p.chmod(0o755)
        return p

    def cache_dir(self):
        d = self.tmpdir / CACHE_DIR_NAME
        d.mkdir(mode=0o700, exist_ok=True)
        return d

    def cache_path(self, surface="7", socket="", epoch=None):
        """공용 캐시 디렉터리 안의 capgate 전용 레코드 경로(0.14.31 성찰 G1).

        세대(boot-epoch)는 **파일명이 아니라 레코드**에 있다 — 재기동 고아가 남지 않는다.
        """
        env = dict(self.env)
        if socket:
            env["CYS_SOCKET"] = socket
        sid = sock_id(env)
        return self.cache_dir() / (CACHE_PREFIX + "%s-%s" % (_slug(surface), _slug(sid)))

    def plant_cache(self, role, surface="7", age=0, socket="", epoch="-", sockid=None):
        """`"<ts> <역할|-> <세대> <소켓신원>"` 4필드 레코드를 심는다."""
        import time
        p = self.cache_path(surface, socket)
        env = dict(self.env)
        if socket:
            env["CYS_SOCKET"] = socket
        sid = sock_id(env) if sockid is None else sockid
        p.write_text("%d %s %s %s\n" % (int(time.time()) - age, role, epoch, sid),
                     encoding="utf-8")
        p.chmod(0o600)
        return p

    def calls_log(self):
        return self.cyslog.read_text(encoding="utf-8") if self.cyslog.exists() else ""

    def calls_env(self):
        """스텁 `cys` 가 실제로 받은 `CYS_NO_AUTOSTART` 값들."""
        if not self.cysenvlog.exists():
            return []
        return self.cysenvlog.read_text(encoding="utf-8").split()

    # ── 실행 ────────────────────────────────────────────────────────────────
    def run_hook(self, tool="Bash", tool_input=None, session_id="s-1", cwd=None, **envkw):
        env = dict(self.env)
        env.update({k: str(v) for k, v in envkw.items()})
        payload = json.dumps({"session_id": session_id, "tool_name": tool,
                              "tool_input": tool_input or {}})
        r = subprocess.run([SH, str(HOOK)], input=payload, env=env,
                           cwd=str(cwd) if cwd else None,
                           capture_output=True, text=True, timeout=90)
        return HookRun(r.returncode, r.stdout, r.stderr)

    def assertHeld(self, r, what):
        """DENIED on either road of the shell's size hold: exit 2, or exit 0 WITH the deny JSON.  A bare exit 0 lets the
        tool run and must be red; so must any other exit (a non-blocking hook error lets the tool run too)."""
        self.assertTrue(r.rc == 2 or (r.rc == 0 and r.denied),
                        "%s: NOT denied: rc=%d out=%r err=%r" % (what, r.rc, r.out[:300], r.err[-300:]))


class HookRoleResolution(_HookEnv):
    """역할 해소·캐시 — self-test 가 건드리지 못하는 층."""

    def test_env_role_denies_without_daemon(self):
        """`cys` 부재 + CYS_ROLE=cso → env 폴백으로 게이트가 산다(deny JSON · exit 0)."""
        r = self.run_hook("CronCreate", {}, CYS_ROLE="cso")
        self.assertEqual(r.rc, 0, r.err)
        self.assertTrue(r.denied, "CronCreate 가 통과했다: %r / %r" % (r.out, r.err))
        self.assertIn("CSO 능력 게이트", r.reason)

    def test_poisoned_cache_cannot_open_gate(self):
        """★캐시에 `master` 를 심어도 CYS_ROLE=cso 좌석의 게이트는 열리지 않는다(R1 major).

        종전: ③폴백이 신선한 캐시를 무검사로 채택하고 그 값이 CYS_ROLE 보다 앞서서,
        같은 uid 의 아무 프로세스나 60초 동안 게이트를 열 수 있었다.
        """
        self.plant_cache("master")
        r = self.run_hook("CronCreate", {}, CYS_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertTrue(r.denied, "오염된 캐시가 게이트를 열었다: %r / %r" % (r.out, r.err))

    def test_nongated_cache_is_fastpath_no_rpc(self):
        """비대상(master) 캐시는 fast-path — 데몬 RPC 0(전 pane 지연 방지)."""
        self.fake_cys(role="master")
        self.plant_cache("master")
        r = self.run_hook("Bash", {"command": "rm -rf /x"}, CYS_SURFACE_ID="7")
        self.assertEqual(r.rc, 0)
        self.assertFalse(r.denied, r.out)
        self.assertEqual(self.calls_log(), "",
                         "비대상 좌석이 매 호출 데몬 RPC 를 냈다: %r" % self.calls_log())

    def test_gated_cache_is_never_fastpath(self):
        """★게이트 대상 캐시는 fast-path 가 아니다 — 승계(reviewer→CSO)를 데몬이 정정한다."""
        self.fake_cys(role="master")          # 데몬 권위: 지금 이 좌석은 master 다
        self.plant_cache("reviewer-codex")    # 60초 안의 옛 역할
        r = self.run_hook("Edit", {"file_path": "/nonexistent-repo/a.rs"},
                          CYS_SURFACE_ID="7")
        self.assertIn("surface-role", self.calls_log(),
                      "게이트 대상 캐시를 권위로 써서 데몬에 묻지 않았다")
        self.assertFalse(r.denied, "정정된 master 좌석이 reviewer 정책으로 막혔다: %s" % r.reason)

    def test_authoritative_none_is_cached(self):
        """권위 있는 '역할 없음'도 캐시된다 — 무역할 pane 이 매 호출 RPC 를 내지 않게."""
        self.fake_cys(role="", rc=0)
        r1 = self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        self.assertEqual(r1.rc, 0)
        self.assertEqual(self.cache_path().read_text(encoding="utf-8").split()[1], "-")
        n1 = len(self.calls_log().splitlines())
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        self.assertEqual(len(self.calls_log().splitlines()), n1,
                         "무역할 캐시가 재사용되지 않았다(매 호출 RPC)")

    def test_stale_cache_is_requeried(self):
        """TTL 밖 캐시는 권위가 아니다(시간 창의 상한을 고정한다)."""
        self.fake_cys(role="master")
        self.plant_cache("master", age=999)
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        self.assertIn("surface-role", self.calls_log(), "만료 캐시를 그대로 썼다")

    def test_failed_query_backs_off(self):
        """★조회 실패는 **짧게 기억**한다 — 데몬 무응답이 도구 호출마다 데드라인을 무는
        전 좌석 폭풍(봉인표 ④ 방향)이 되지 않게."""
        self.fake_cys(role="", rc=3)          # 조회 실패
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        n1 = len(self.calls_log().splitlines())
        self.assertGreaterEqual(n1, 1, "첫 호출은 조회해야 한다")
        for _ in range(3):
            self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        self.assertEqual(len(self.calls_log().splitlines()), n1,
                         "실패 백오프 창 안에서 재조회했다(폭주): %s" % self.calls_log())
        # 백오프 표시를 지우면 다시 조회한다(영구 차단이 아니다).
        (self.cache_path().parent / (self.cache_path().name + ".fail")).unlink()
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        self.assertGreater(len(self.calls_log().splitlines()), n1,
                           "백오프 표시 제거 뒤에도 조회하지 않는다(영구 정지)")

    def test_ambiguous_candidates_intersect(self):
        """★조회 실패 + 캐시(reviewer)와 env(cso) 불일치 → **두 정책 모두** 적용한다."""
        self.fake_cys(role="", rc=3)          # 조회 실패
        self.plant_cache("reviewer-codex")
        cron = self.run_hook("CronCreate", {}, CYS_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertTrue(cron.denied, "CSO 금지 도구가 reviewer 후보로 통과했다: %r" % cron.out)
        # ★임시 루트 **밖**의 경로여야 한다 — reviewer 정책은 tmp 쓰기를 허용하므로
        #   검체 경로가 TMPDIR 안이면 두 정책이 모두 허용해 교집합을 재지 못한다.
        edit = self.run_hook("Edit", {"file_path": "/nonexistent-repo/a.rs"},
                             CYS_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertTrue(edit.denied, "reviewer 변형 금지가 사라졌다: %r" % edit.out)
        save = self.run_hook("Write", {"file_path": str(self.pack / "round" / "CSO_TODO.md"),
                                       "content": "저장"},
                             CYS_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertFalse(save.denied,
                         "역할 미확정이 사이클 필수 저장을 막았다(봉인표 ②): %s" % save.reason)


class HookDegradation(_HookEnv):
    """python 부재·큰 입력·임시 파일 수명."""

    def _nopython_bin(self):
        """python 만 없는 PATH 디렉터리(coreutils 는 심링크로 남긴다)."""
        need = ["date", "head", "tr", "dirname", "mktemp", "cat", "rm", "mv", "id",
                "printf", "sed", "uname", "command"]
        d = self.root / "nopy"
        d.mkdir(exist_ok=True)
        for t in need:
            src = shutil.which(t)
            if src:
                dst = d / t
                if not dst.exists():
                    try:
                        os.symlink(src, dst)
                    except OSError:
                        shutil.copy2(src, dst)
        if not (d / "date").exists() or not (d / "mktemp").exists():
            self.skipTest("coreutils 심링크 불가 — python 부재 분기를 잴 수 없다")
        return d

    def test_python_missing_asymmetry(self):
        """★reviewer=fail-closed(exit 2) · CSO=강등(exit 0) — 비대칭이 코드에 살아 있는가."""
        d = self._nopython_bin()
        env = {"PATH": str(d), "CYS_PY": ""}
        rev = self.run_hook("Edit", {"file_path": "/x/a.rs"}, CYS_ROLE="reviewer-codex", **env)
        self.assertEqual(rev.rc, 2, "reviewer 가 fail-closed 가 아니다: rc=%d %r" % (rev.rc, rev.err))
        cso = self.run_hook("CronCreate", {}, CYS_ROLE="cso", **env)
        self.assertEqual(cso.rc, 0, "CSO 좌석이 벽돌이 됐다(봉인표 ②③): %r" % cso.err)
        self.assertIn("강등", cso.err)

    def test_large_write_reaches_cap_and_leaves_no_residue(self):
        """2MB Write 본문이 **판정에 도달**하고(상한 deny) 임시 파일이 남지 않는다."""
        todo = self.pack / "round" / "CSO_TODO.md"
        todo.write_text("x" * 10, encoding="utf-8")
        r = self.run_hook("Write", {"file_path": str(todo), "content": "가" * 700000},
                          CYS_ROLE="cso")
        self.assertTrue(r.denied, "큰 본문이 상한 판정에 도달하지 못했다: %r %r" % (r.out, r.err))
        self.assertIn("상한", r.reason)
        left = [p.name for p in self.tmpdir.iterdir() if p.name.startswith("cys-capgate-in.")]
        self.assertEqual(left, [], "훅 입력 임시 파일이 남았다: %s" % left)

    def test_allow_path_is_silent(self):
        """허용 경로는 stdout 무출력 + exit 0(defer) — 하네스 계약."""
        r = self.run_hook("Bash", {"command": "cys status --json"}, CYS_ROLE="cso")
        self.assertEqual(r.rc, 0)
        self.assertEqual(r.out.strip(), "", "허용인데 stdout 에 출력이 있다: %r" % r.out)


class NoTempLargeInput(_HookEnv):
    """LINUX-GATE2 (0.15.2): the no-temp road.  There the input rides the environment, and one environment string has a
    platform limit (Linux 131,072 bytes per string; Windows 32,767 characters per variable; macOS ARG_MAX 1 MiB in all).
    Exported before the role lookup, an oversized input stopped every external command of the lookup from starting, and a
    judge that cannot start passes the call.  The size hold now runs on a variable that is not exported: over 30,000 BYTES
    every restricted candidate is held with nothing exported; a seat with no restricted candidate is judged as before."""

    LIMIT = 30000
    BIG = 1200000                       # over macOS ARG_MAX and over Linux's per-string cap: a real failing exec on both
    SIZE_WORD = "30,000"                # in the CSO's hold reason
    HELD_ERR = "30,000"                 # in the stderr line of every size hold

    def setUp(self):
        super().setUp()
        farm = self.root / "nomktemp"
        farm.mkdir()
        link_tool_farm(farm, lambda n: n != "mktemp")
        self.path = os.pathsep.join([str(self.fakebin), str(farm)])

    def write(self, size=40000, target="/nonexistent-repo/a.rs", **env):
        return self.run_hook("Write", {"file_path": target, "content": "x" * size}, PATH=self.path, **env)

    def assertSizeHeld(self, r, role, what):
        """The size hold's own two outcomes, not the judge's deny: cso = exit 0 + deny JSON that names the limit; every
        other restricted role = exit 2."""
        if role.startswith("cso"):
            self.assertEqual(r.rc, 0, "%s: rc=%d err=%r" % (what, r.rc, r.err[-300:]))
            self.assertTrue(r.denied, "%s: no deny JSON: out=%r err=%r" % (what, r.out[:300], r.err[-300:]))
            self.assertIn(self.SIZE_WORD, r.reason, "%s: not the size hold: %r" % (what, r.reason[:200]))
        else:
            self.assertEqual(r.rc, 2, "%s: not held: rc=%d out=%r err=%r" % (what, r.rc, r.out[:200], r.err[-300:]))
        self.assertIn(self.HELD_ERR, r.err, "%s: not the size hold: %r" % (what, r.err[-300:]))

    def test_env_role_over_the_limit_is_held(self):
        for role in ("cso", "reviewer-codex", "planner", "overseer", "mgrloop-run-fresh-1"):
            with self.subTest(role=role):
                self.assertSizeHeld(self.write(CYS_ROLE=role), role, "env role %s, 40,000 bytes" % role)

    def test_a_role_only_the_daemon_knows_is_held_at_every_size(self):
        """No CYS_ROLE: the lookup is the only source of the role, so it must still be able to start a program."""
        for role in ("cso", "reviewer-codex", "overseer"):
            for size in (200000, self.BIG):
                with self.subTest(role=role, size=size):
                    self.fake_cys(role=role)
                    r = self.write(size, CYS_SURFACE_ID="7")
                    self.assertSizeHeld(r, role, "daemon role %s, %d bytes" % (role, size))

    def test_a_role_only_the_cache_knows_is_held(self):
        for role in ("cso", "reviewer-codex", "overseer"):
            with self.subTest(role=role):
                self.fake_cys(role="", rc=3)
                self.plant_cache(role)
                r = self.write(self.BIG, CYS_SURFACE_ID="7")
                self.assertSizeHeld(r, role, "cached role %s, lookup failed" % role)

    def test_a_restricted_candidate_on_either_side_is_held(self):
        """The lookup failed and the env and the cache disagree: one restricted candidate is enough, whichever it is."""
        for env_role, cached, holder in (("worker", "reviewer-codex", "reviewer-codex"), ("worker", "planner", "planner"),
                                         ("worker", "cso", "cso"), ("cso", "overseer", "overseer"),
                                         ("master", "mgrloop-run-fresh-1", "mgrloop-run-fresh-1"),
                                         ("cso", "reviewer-codex", "cso"), ("reviewer-codex", "cso", "reviewer-codex")):
            with self.subTest(env=env_role, cached=cached):
                self.fake_cys(role="", rc=3)
                self.plant_cache(cached)
                r = self.write(CYS_ROLE=env_role, CYS_SURFACE_ID="7")
                self.assertSizeHeld(r, holder, "env %s | cache %s" % (env_role, cached))

    def test_under_the_limit_the_judge_decides(self):
        todo = str(self.home / ".cys" / "state" / "cso" / "note.md")
        for role, allowed in (("cso", todo), ("reviewer-codex", "/tmp/review-notes.md"), ("overseer", None)):
            with self.subTest(role=role, cell="forbidden"):
                r = self.write(20000, CYS_ROLE=role)
                self.assertEqual(r.rc, 0, "rc=%d %r" % (r.rc, r.err[-300:]))
                self.assertTrue(r.denied, "a forbidden write passed: %r %r" % (r.out[:200], r.err[-300:]))
                self.assertNotIn(self.HELD_ERR, r.err, "held by size, not judged")
            if allowed:
                with self.subTest(role=role, cell="allowed"):
                    r = self.write(20000, target=allowed, CYS_ROLE=role)
                    self.assertEqual((r.rc, r.out.strip()), (0, ""), "an allowed write was stopped: %r %r" % (r.out[:300], r.err[-300:]))

    def _payload_of(self, size, role="reviewer-codex"):
        """A Write whose whole hook input is exactly `size` bytes (the harness serialises it the same way as run_hook)."""
        def doc(n):
            return json.dumps({"session_id": "s-1", "tool_name": "Write",
                               "tool_input": {"file_path": "/nonexistent-repo/a.rs", "content": "x" * n}})
        n = size - len(doc(0))
        self.assertEqual(len(doc(n)), size)
        return "x" * n

    def test_the_limit_is_exact(self):
        for size, held in ((self.LIMIT, False), (self.LIMIT + 1, True)):
            with self.subTest(size=size):
                r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs", "content": self._payload_of(size)},
                                  PATH=self.path, CYS_ROLE="reviewer-codex")
                if held:
                    self.assertSizeHeld(r, "reviewer-codex", "%d bytes" % size)
                else:
                    self.assertEqual((r.rc, r.denied), (0, True), "not judged at the limit: rc=%d %r" % (r.rc, r.err[-300:]))

    def test_the_limit_counts_bytes_not_characters(self):
        """11,000 Hangul characters are 33,000 bytes: under a UTF-8 locale a character count would judge them."""
        for loc in ("en_US.UTF-8", "C.UTF-8"):
            probe = subprocess.run([SH, "-c", 'x="$1"; printf %s "${#x}"', "_", "\uac00"],
                                   env={"LC_ALL": loc, "PATH": "/usr/bin:/bin"}, capture_output=True, text=True, timeout=30)
            if probe.stdout == "1":
                break
        else:
            self.skipTest("no UTF-8 locale counts characters here: bytes and characters cannot be told apart")
        payload = json.dumps({"session_id": "s-1", "tool_name": "Write",
                              "tool_input": {"file_path": "/nonexistent-repo/a.rs", "content": "\uac00" * 11000}},
                             ensure_ascii=False).encode("utf-8")
        self.assertTrue(len(payload) > self.LIMIT > len(payload.decode("utf-8")), "the specimen does not discriminate")
        env = dict(self.env, PATH=self.path, CYS_ROLE="reviewer-codex", LC_ALL=loc)
        r = subprocess.run([SH, str(HOOK)], input=payload, env=env, capture_output=True, timeout=90)
        self.assertEqual(r.returncode, 2, "counted characters, not bytes: rc=%d out=%r err=%r"
                         % (r.returncode, r.stdout[:200], r.stderr[-300:]))

    def test_a_seat_with_no_restricted_candidate_is_judged_as_before(self):
        """Unchanged: worker / master / an unresolved role over the limit are not held, and the judge still receives the
        input (an input it cannot read would be reported as a degraded gate)."""
        for what, env, daemon in (("env worker", {"CYS_ROLE": "worker"}, None),
                                  ("daemon master", {"CYS_SURFACE_ID": "7"}, ("master", 0)),
                                  ("unresolved", {"CYS_SURFACE_ID": "7"}, ("", 3))):
            with self.subTest(what):
                if daemon:
                    self.fake_cys(role=daemon[0], rc=daemon[1])
                r = self.write(**env)
                self.assertEqual((r.rc, r.out.strip()), (0, ""), "%s: rc=%d %r %r" % (what, r.rc, r.out[:200], r.err[-300:]))
                self.assertNotIn("게이트 강등", r.err, "%s: the judge did not receive the input" % what)
                self.assertNotIn(self.HELD_ERR, r.err, "%s: held" % what)

    def test_the_two_road_check_is_not_satisfied_by_a_pass(self):
        """Control for assertHeld: every shape that lets the tool run is red."""
        deny = '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"r"}}'
        allow = deny.replace('"deny"', '"allow"')
        warn = '{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"w"}}'
        for what, bad in (("bare exit 0", HookRun(0, "", "")), ("exit 0, allow JSON", HookRun(0, allow, "")),
                          ("exit 0, warning JSON", HookRun(0, warn, "")), ("exit 0, two objects", HookRun(0, warn + "\n" + deny, "")),
                          ("exit 1 with a deny JSON", HookRun(1, deny, "")), ("exit 126", HookRun(126, "", ""))):
            with self.subTest(what):
                with self.assertRaises(AssertionError):
                    self.assertHeld(bad, what)
        self.assertHeld(HookRun(2, "", ""), "exit 2")
        self.assertHeld(HookRun(0, deny + "\n", ""), "exit 0 with a deny JSON")


class HookBudgetCounter(_HookEnv):
    """예산 카운터 — 원자 증가(동시 호출 유실 금지)."""

    def _count_file(self, session_id):
        key = hashlib.sha256(session_id.encode("utf-8")).hexdigest()[:32]
        return self.state / "capgate" / (key + ".calls")

    def test_counter_counts_every_call(self):
        for _ in range(3):
            self.run_hook("Bash", {"command": "cys status"}, session_id="s-count",
                          CYS_ROLE="cso")
        self.assertEqual(self._count_file("s-count").stat().st_size, 3)

    def test_counter_is_atomic_under_parallel_calls(self):
        """★동시 12회 호출에서 **하나도 유실되지 않는다**(read-modify-write 회귀 차단)."""
        n = 12
        errs = []

        def one():
            try:
                self.run_hook("Bash", {"command": "cys status"}, session_id="s-par",
                              CYS_ROLE="cso")
            except Exception as e:      # noqa: BLE001 — 스레드 예외를 삼키지 않는다
                errs.append(e)

        ts = [threading.Thread(target=one) for _ in range(n)]
        for t in ts:
            t.start()
        for t in ts:
            t.join(120)
        self.assertEqual(errs, [])
        self.assertEqual(self._count_file("s-par").stat().st_size, n,
                         "동시 증가가 유실됐다(원자 증가 아님)")


class HookInputHandoff(_HookEnv):
    """★R2: 셸→파이썬 **입력 인계**의 실패 양식(Windows Git Bash 경로 변환).

    종전: 셸이 stdin 을 임시 파일에 쓰고 `cys_native_path` 로 변환해 넘겼는데, 파이썬이 그 파일을
    열지 못하면 입력이 빈 문자열로 강등되어 `json.loads("")` 가 터졌다 — reviewer/planner 는
    **모든 도구 호출마다** exit 2 로 벽돌이 됐다(cygpath 부재·변환 어긋남). 기준 커밋의 훅은
    env 만 읽어 이 의존이 없었으므로 **이번 변경이 새로 만든 실패 양식**이다.
    """

    def _break_cygpath(self):
        """PATH 에 **어긋난 변환**을 내는 cygpath 를 심는다(Git Bash 실패 형상의 재현).

        이 형상에서는 변환 경로가 열리지 않아도 **POSIX 원본**이 남아 있다 — 판정기는 두 경로를
        차례로 열어 보므로 판정이 계속되어야 한다.
        """
        p = self.fakebin / "cygpath"
        p.write_text("#!/bin/sh\nprintf '%s\\n' '/nonexistent/converted/path'\n",
                     encoding="utf-8")
        p.chmod(0o755)
        return p

    def _destroy_input(self):
        """변환도 어긋나고 **원본도 사라진** 최악 형상(파일 인계 전면 실패)."""
        p = self.fakebin / "cygpath"
        p.write_text("#!/bin/sh\nrm -f \"$2\" 2>/dev/null\n"
                     "printf '%s\\n' '/nonexistent/converted/path'\n", encoding="utf-8")
        p.chmod(0o755)
        return p

    def test_broken_native_path_does_not_brick_reviewer(self):
        """★인계 실패에서도 reviewer 는 **판정을 수행**한다 — 벽돌이 되지 않는다.

        종전: 변환 경로 open 실패 → 입력이 빈 문자열 → `json.loads("")` → **매 도구 호출마다**
        exit 2. 기준 커밋의 훅은 env 만 읽어 이 의존이 없었으므로 이번 변경이 만든 실패 양식이다.
        """
        self._break_cygpath()
        r = self.run_hook("Edit", {"file_path": "/nonexistent-repo/a.rs"},
                          CYS_ROLE="reviewer-codex")
        self.assertEqual(r.rc, 0, "인계 실패가 reviewer 좌석을 exit 2 로 죽였다: %s" % r.err)
        self.assertTrue(r.denied, "판정이 수행되지 않았다(집행 0): %r / %r" % (r.out, r.err))

    def test_broken_native_path_still_judges_cso(self):
        self._break_cygpath()
        r = self.run_hook("CronCreate", {}, CYS_ROLE="cso")
        self.assertEqual(r.rc, 0)
        self.assertTrue(r.denied, "인계 실패로 CSO 게이트가 조용히 꺼졌다: %r / %r"
                        % (r.out, r.err))

    def test_broken_native_path_allows_normal_call(self):
        self._break_cygpath()
        r = self.run_hook("Bash", {"command": "cys status --json"}, CYS_ROLE="cso")
        self.assertEqual(r.rc, 0)
        self.assertFalse(r.denied, "정상 호출이 인계 실패로 막혔다: %s" % r.reason)

    def test_destroyed_input_small_payload_uses_env_fallback(self):
        """원본까지 사라져도 **소용량은 env 로도 실려 있다** — 판정이 계속된다."""
        self._destroy_input()
        r = self.run_hook("CronCreate", {}, CYS_ROLE="cso")
        self.assertEqual(r.rc, 0)
        self.assertTrue(r.denied, "env 폴백이 동작하지 않아 게이트가 꺼졌다: %r / %r"
                        % (r.out, r.err))

    def test_destroyed_input_large_payload_fails_closed_for_reviewer(self):
        """★대용량(>64KB)은 env 로 못 싣는다 — 그때 통과시키면 **배관 실패가 권한 확대**가 된다.

        codex R2 반례: reviewer 의 70KB Write 가 무검사로 나가면 producer≠evaluator 의 기계
        집행이 사라진다. 그래서 이 갈래는 종전 계약(reviewer fail-closed)을 그대로 지킨다.
        """
        self._destroy_input()
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs",
                                    "content": "x" * 70000},
                          CYS_ROLE="reviewer-codex")
        self.assertEqual(r.rc, 2, "판독 불능인데 대형 Write 가 통과했다: rc=%s %r"
                         % (r.rc, r.out))

    def test_destroyed_input_large_payload_degrades_for_cso(self):
        """CSO 는 같은 상황에서 **강등**이다(전 도구 차단 = 좌석 사망 금지 · 비대칭 유지)."""
        self._destroy_input()
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs",
                                    "content": "x" * 70000},
                          CYS_ROLE="cso")
        self.assertEqual(r.rc, 0, "CSO 좌석이 판독 불능으로 죽었다: %s" % r.err)
        self.assertIn("게이트 강등", r.err)

    def test_no_temp_file_leftover_on_broken_conversion(self):
        """★`exec` 뒤에는 셸 trap 이 돌지 않는다 — 판정기가 **두 경로를 다** 지워야 한다."""
        self._break_cygpath()
        self.run_hook("Bash", {"command": "cys status"}, CYS_ROLE="cso")
        leftovers = [p.name for p in self.tmpdir.iterdir()
                     if p.name.startswith("cys-capgate-in.")]
        self.assertEqual(leftovers, [], "임시 입력 파일이 남았다: %s" % leftovers)


class CsoLocalWritePaths(unittest.TestCase):
    """Exercise the real predicate with a synthetic home outside allowed temp roots."""

    def setUp(self):
        source = HOOK.read_text(encoding="utf-8").split("<<'PYEOF'\n", 1)[1]
        source = source.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0]
        self.ns = {"__name__": "capgate_path_specimen"}
        exec(compile(source, str(HOOK), "exec"), self.ns)
        self.ctx = self.ns["Ctx"](home="/w/hm", pack="/w/pack",
                                  state="/w/hm/.cys/state", tempdir="/w/tmp",
                                  reader=lambda path: "", approver=lambda cmd: False)

    def denied(self, tool, args):
        return self.ns["decide"](tool, args, "cso", self.ctx)[0]

    def test_desktop_writes_denied(self):
        for tool, args in [("Write", {"file_path": "/w/hm/Desktop/CYSjavis/cso/x", "content": "x"}),
                           ("Edit", {"file_path": "/w/hm/Desktop/CYSjavis/cso/x", "old_string": "a", "new_string": "b"}),
                           ("Bash", {"command": 'cys status > "$HOME/Desktop/CYSjavis/cso/x"'})]:
            with self.subTest(tool=tool):
                self.assertTrue(self.denied(tool, args))

    def test_local_writes_and_cycle_save_allowed(self):
        for path in ("/w/hm/.cys/state/cso/x", "/w/pack/round/CSO_TODO.md"):
            with self.subTest(path=path):
                self.assertFalse(self.denied("Write", {"file_path": path, "content": "x"}))
        self.assertFalse(self.denied("Bash", {"command": 'cys status > "$HOME/.cys/state/cso/x"'}))

    def test_desktop_reads_unchanged(self):
        self.assertFalse(self.denied("Read", {"file_path": "/w/hm/Desktop/CYSjavis/cso/x"}))
        self.assertFalse(self.denied("Bash", {"command": 'cat "$HOME/Desktop/CYSjavis/cso/x"'}))


# ─────────────────────────────────────────────────────────────────────────────
# ★0.15.0 T10 — reviewer 쓰기 허용의 정확한 목록(설계 §4-12 · §6-12 · 시험계획 H-12-A1-29-01 ·
#   H-12-N1-01 · H-12-N3-01). 넓은 `/.cys/` 부분 문자열 허용 **하나만** 정확한 목록으로 바꿨다:
#   그 레인 팩의 `round/_reviews/`(판정 파일 — 없으면 라운드 미제출·미종결)와 `round/` 의 **자기**
#   todo(`cys todo-path` 이름). `/logs/`·`/log/`·`/_round/`·임시 폴더는 그대로다.
#   ★팩은 임시 폴더 **밖**의 합성 경로(`/w/hm/.cys/pack`)다 — 판정은 경로만 보므로 실재할 필요가
#     없고, 임시 폴더 안의 팩이면 그대로 둔 임시 폴더 허용이 모든 쓰기를 열어 목록을 재지 못한다.
# ─────────────────────────────────────────────────────────────────────────────
@NEED_SH
class ReviewerExactWritePaths(_HookEnv):
    """훅을 **실제로 실행**해서 reviewer 정확 쓰기 목록을 잰다(셸 배선·역할 해소·deny JSON 포함)."""

    PACK = "/w/hm/.cys/pack"
    HOMEP = "/w/hm"

    def w(self, path, role="reviewer-claude-1", pack=None, tool="Write", **kw):
        ti = {"file_path": path, "content": "x"}
        if tool == "Edit":
            ti = {"file_path": path, "old_string": "a", "new_string": "b"}
        return self.run_hook(tool, ti, CYS_ROLE=role, CYS_PACK_DIR=pack or self.PACK, **kw)

    def sh(self, command, role="reviewer-claude-1", pack=None, **kw):
        return self.run_hook("Bash", {"command": command}, CYS_ROLE=role,
                             CYS_PACK_DIR=pack or self.PACK, **kw)

    def assertAllowed(self, r, what):
        self.assertEqual(r.rc, 0, "%s: rc=%d %r" % (what, r.rc, r.err[-300:]))
        self.assertFalse(r.denied, "%s 가 막혔다(라운드 미종결 방향 · ORCH/F1): %s" % (what, r.reason))
        self.assertEqual(r.out.strip(), "", "%s: 허용인데 stdout 출력: %r" % (what, r.out))

    def assertDenied(self, r, what):
        self.assertEqual(r.rc, 0, "%s: rc=%d %r" % (what, r.rc, r.err[-300:]))
        self.assertTrue(r.denied, "%s 가 통과했다(producer≠evaluator 약화): %r" % (what, r.out))

    def test_verdict_file_and_own_todo_are_writable_for_every_reviewer_slot(self):
        """판정 파일 자리와 자기 todo 는 **모든** 리뷰어 슬롯 좌석에 열려 있다(RULINGS B2 대체 좌석 포함)."""
        for role in ("reviewer-codex", "reviewer-gemini", "reviewer-claude-1", "reviewer-claude-2"):
            todo = "%s/round/%s_TODO.md" % (self.PACK, role.upper().replace("-", "_"))
            verdict = "%s/round/_reviews/T10-r1-%s.json" % (self.PACK, role)
            with self.subTest(role=role):
                self.assertAllowed(self.w(verdict, role), "%s Write 판정 파일" % role)
                self.assertAllowed(self.w(todo, role), "%s Write 자기 todo" % role)
                self.assertAllowed(self.w(todo, role, tool="Edit"), "%s Edit 자기 todo" % role)
                self.assertAllowed(self.sh("echo '{}' > %s" % verdict, role),
                                   "%s 리다이렉트 판정 파일" % role)
                self.assertAllowed(self.sh("cat /w/x >> %s" % todo, role),
                                   "%s 리다이렉트 자기 todo" % role)

    def test_product_files_ledger_other_lanes_and_foreign_todos_are_denied(self):
        """막히는 것: 팩 제품 파일 · 수리 장부 · 다른 부서의 팩 · 남의 todo · `~/.cys` 의 그 밖."""
        for path in (self.PACK + "/bin/javis_orchestra.py",
                     self.PACK + "/hooks/role-capability-gate.sh",
                     self.PACK + "/directives/REVIEWER_DIRECTIVE.md",
                     self.PACK + "/skills/x/SKILL.md",
                     self.HOMEP + "/.cys/local/repairs/R-1/record.json",
                     self.HOMEP + "/.cys/local/repairs/R-1/staging/hooks/x.sh",
                     self.HOMEP + "/.cys/pack-dept-dept-1/round/_reviews/v.json",
                     self.HOMEP + "/.cys/state/mission.json",
                     self.PACK + "/round/WORKER_TODO.md",
                     self.PACK + "/round/MASTER_TODO.md",
                     self.PACK + "/round/REVIEWER_CLAUDE_2_TODO.md",
                     self.PACK + "/round/REVIEWER_TODO.md",
                     self.PACK + "/round/SESSION_STATE.md"):
            with self.subTest(path=path):
                self.assertDenied(self.w(path), "Write %s" % path)
                self.assertDenied(self.sh("echo x > %s" % path), "리다이렉트 %s" % path)

    def test_kept_allowances_are_unchanged(self):
        """그대로 두는 허용(설계·V05 B9): `/logs/` · `/log/` · `/_round/` · 임시 폴더."""
        for path in ("/w/proj/logs/run.log", "/w/proj/log/run.log", "/w/proj/_round/notes.md",
                     str(self.tmpdir / "notes.md")):
            with self.subTest(path=path):
                self.assertAllowed(self.w(path), "Write %s" % path)

    def test_windows_path_forms_are_judged_identically(self):
        """윈도우 철자(`C:\\…` · `C:/…` · Git Bash `/c/…`)는 비교 전에 접힌다.

        팩이 드라이브 문자 철자면 어느 호스트에서도 윈도우 레인으로 판정된다. Git Bash 철자 팩
        (`/c/Users/…`)은 **윈도우 호스트에서만** 윈도우 레인이다 — POSIX 호스트에서 한 글자 최상위
        폴더는 POSIX 경로다(그 축은 훅 자가 시험이 `windows` 흉내로 잰다)."""
        allowed = ("C:\\Users\\x\\.cys\\pack\\round\\_reviews\\T10-r1-codex.json",
                   "C:/Users/x/.cys/pack/round/_reviews/T10-r1-codex.json",
                   "/c/Users/x/.cys/pack/round/_reviews/T10-r1-codex.json",
                   "C:\\Users\\x\\.cys\\pack\\round\\REVIEWER_CLAUDE_1_TODO.md",
                   "/c/Users/x/.cys/pack/round/REVIEWER_CLAUDE_1_TODO.md")
        denied = ("C:\\Users\\x\\.cys\\pack\\bin\\javis_orchestra.py",
                  "/c/Users/x/.cys/pack/hooks/role-capability-gate.sh",
                  "C:/Users/x/.cys/pack/directives/MASTER_DIRECTIVE.md",
                  "/c/Users/x/.cys/local/repairs/R-1/record.json",
                  "C:\\Users\\x\\.cys\\pack-dept-dept-1\\round\\_reviews\\v.json",
                  "/c/Users/x/.cys/pack/round/WORKER_TODO.md")
        packs = ("C:\\Users\\x\\.cys\\pack",) + (("/c/Users/x/.cys/pack",) if os.name == "nt" else ())
        for pack in packs:
            for path in allowed:
                with self.subTest(pack=pack, path=path):
                    self.assertAllowed(self.w(path, pack=pack), "Write %s" % path)
            for path in denied:
                with self.subTest(pack=pack, path=path):
                    self.assertDenied(self.w(path, pack=pack), "Write %s" % path)
            self.assertAllowed(
                self.sh("echo x > /c/Users/x/.cys/pack/round/_reviews/v.json", pack=pack),
                "리다이렉트 /c/ 판정 파일(pack=%s)" % pack)
            self.assertDenied(self.sh("echo x > /c/Users/x/.cys/pack/bin/x.py", pack=pack),
                              "리다이렉트 /c/ 제품 파일(pack=%s)" % pack)

    def test_mkdir_for_the_verdict_folder_stays_denied(self):
        """★시험계획 H-12-N1-01: 폴더가 없을 때의 처리는 mkdir 을 리뷰어에게 여는 것이 아니다 —
        의뢰문 도구가 폴더를 미리 만든다(`test_review_prompt_verdict_path.py`). mkdir 은 계속 거부."""
        for cmd in ("mkdir -p %s/round/_reviews" % self.PACK,
                    "mkdir -p \"%s/round/_reviews\"" % self.PACK,
                    "mkdir %s/round/_reviews/sub" % self.PACK,
                    "tee %s/round/_reviews/v.json" % self.PACK):
            with self.subTest(cmd=cmd):
                self.assertDenied(self.sh(cmd), cmd)

    def test_deny_reason_names_the_places_a_reviewer_may_write(self):
        """deny 문면이 판정 파일 자리와 **자기** todo 경로를 말한다 — 막힌 좌석이 다른 곳을 거듭 시도하지
        않고 바로 옮긴다(재시도 반복을 줄이는 쪽)."""
        r = self.w(self.PACK + "/round/REVIEWER_TODO.md", role="reviewer-claude-2")
        self.assertDenied(r, "옛 공용 todo 이름")
        self.assertIn(self.PACK + "/round/REVIEWER_CLAUDE_2_TODO.md", r.reason)
        self.assertIn(self.PACK + "/round/_reviews", r.reason)
        self.assertIn("producer != evaluator", r.reason)

    def test_department_lane_writes_only_its_own_verdict_folder(self):
        """판정 입력 = 그 좌석의 **레인 팩**(§6-12 (2)) — 부서 리뷰어는 본부 팩의 자리를 쓰지 못한다."""
        dept = self.HOMEP + "/.cys/pack-dept-dept-3"
        self.assertAllowed(self.w(dept + "/round/_reviews/v.json", pack=dept), "부서 자기 판정 폴더")
        self.assertAllowed(self.w(dept + "/round/REVIEWER_CLAUDE_1_TODO.md", pack=dept),
                           "부서 자기 todo")
        self.assertDenied(self.w(self.PACK + "/round/_reviews/v.json", pack=dept), "본부 판정 폴더")
        self.assertDenied(self.w(self.PACK + "/round/REVIEWER_CLAUDE_1_TODO.md", pack=dept),
                          "본부 todo")

    def test_python_missing_still_fails_closed_even_on_an_allowed_path(self):
        """부록 A 1-29: python 이 없으면 reviewer 는 **허용 자리여도** fail-closed(exit 2), CSO 는 강등."""
        d = HookDegradation._nopython_bin(self)
        env = {"PATH": str(d), "CYS_PY": ""}
        rev = self.run_hook("Write", {"file_path": self.PACK + "/round/_reviews/v.json",
                                      "content": "x"},
                            CYS_ROLE="reviewer-codex", CYS_PACK_DIR=self.PACK, **env)
        self.assertEqual(rev.rc, 2, "reviewer 가 fail-closed 가 아니다: rc=%d %r" % (rev.rc, rev.err))
        cso = self.run_hook("Write", {"file_path": self.PACK + "/round/CSO_TODO.md", "content": "x"},
                            CYS_ROLE="cso", CYS_PACK_DIR=self.PACK, **env)
        self.assertEqual(cso.rc, 0, "CSO 좌석이 벽돌이 됐다(봉인표 ②③): %r" % cso.err)
        self.assertIn("강등", cso.err)


class ReviewerExactPredicate(unittest.TestCase):
    """정확 목록 술어(`reviewer_exact_allowed`)를 **실제 파일 트리**에서 잰다 — 폴더가 아직 없을 때와
    링크 형상. 임시 폴더 허용에 가려지지 않게 술어를 직접 부른다(훅 이름공간을 그대로 실행)."""

    def setUp(self):
        source = HOOK.read_text(encoding="utf-8").split("<<'PYEOF'\n", 1)[1]
        source = source.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0]
        self.ns = {"__name__": "capgate_t10_specimen"}
        exec(compile(source, str(HOOK), "exec"), self.ns)
        tmp = tempfile.TemporaryDirectory(prefix="capgate-t10-pred-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.pack = self.root / "pack"
        for d in ("bin", "round"):
            (self.pack / d).mkdir(parents=True)

    def ctx(self, pack=None):
        return self.ns["Ctx"](pack=str(pack or self.pack), home="/w/hm", state="/w/hm/.cys/state",
                              tempdir="/w/tmp", reader=lambda p: "", approver=lambda c: False)

    def allowed(self, path, role="reviewer-codex", pack=None):
        return self.ns["reviewer_exact_allowed"](str(path), self.ctx(pack), role)

    def symlink_or_skip(self, target, link):
        try:
            os.symlink(str(target), str(link))
        except (OSError, NotImplementedError, AttributeError) as e:
            self.skipTest("심링크를 만들 수 없다(%s) — 링크 형상은 재지 못한다" % e)

    def test_missing_verdict_folder_is_still_the_verdict_place(self):
        """폴더가 아직 없어도 그 아래 파일은 판정 파일 자리다 — 생긴 뒤에도 같다."""
        target = self.pack / "round" / "_reviews" / "T10-r1-codex.json"
        self.assertTrue(self.allowed(target))
        (self.pack / "round" / "_reviews").mkdir()
        self.assertTrue(self.allowed(target))
        self.assertFalse(self.allowed(self.pack / "bin" / "x.py"))

    def test_reviews_symlink_into_bin_does_not_open_bin(self):
        self.symlink_or_skip(self.pack / "bin", self.pack / "round" / "_reviews")
        self.assertFalse(self.allowed(self.pack / "round" / "_reviews" / "javis_orchestra.py"),
                         "`_reviews` 링크가 bin/ 쓰기를 열었다 — 허용 자리가 제품 폴더 통로가 됐다")

    def test_own_todo_symlink_into_bin_does_not_open_bin(self):
        self.symlink_or_skip(self.pack / "bin" / "evil", self.pack / "round" / "REVIEWER_CODEX_TODO.md")
        self.assertFalse(self.allowed(self.pack / "round" / "REVIEWER_CODEX_TODO.md"))

    def test_symlinked_round_keeps_the_verdict_place_writable(self):
        """`round` 자신이 링크인 팩도 판정 파일·자기 todo 를 쓸 수 있다(막히면 ORCH)."""
        pack = self.root / "pack2"
        (pack / "bin").mkdir(parents=True)
        (self.root / "elsewhere" / "round").mkdir(parents=True)
        self.symlink_or_skip(self.root / "elsewhere" / "round", pack / "round")
        self.assertTrue(self.allowed(pack / "round" / "_reviews" / "v.json", pack=pack))
        self.assertTrue(self.allowed(pack / "round" / "REVIEWER_CODEX_TODO.md", pack=pack))
        self.assertFalse(self.allowed(pack / "bin" / "x.py", pack=pack))

    def test_name_rule_matches_the_todo_path_rule(self):
        name = self.ns["reviewer_own_todo_name"]
        self.assertEqual(name("reviewer-claude-1"), "REVIEWER_CLAUDE_1_TODO.md")
        self.assertEqual(name("reviewer-codex"), "REVIEWER_CODEX_TODO.md")
        self.assertIsNone(name(""))
        self.assertIsNone(name(None))


class GateSelfTestAndPackKeys(unittest.TestCase):
    """★0.15.0 T10 후속(리뷰 지적 9·10).

    ① 훅 `--self-test` 는 **어디서 시작해도** 같은 답을 낸다. 검체 일부의 입력은 상대 경로다(POSIX
       호스트의 윈도우 철자 `C:\\…`, 인용된 `~`) — 실행 위치가 임시 폴더나 `/_round/`·`/log/` 를 품은
       폴더면 그 상대 경로가 그대로 허용 자리로 읽혀 건강한 훅의 자가 시험이 적색이 됐다. 다른 트랙이
       이 자가 시험을 **임시 예행 사본 안에서** 훅의 검사로 돌릴 수 있으므로 위치 의존은 결함이다.
    ② 훅의 팩 위치 env 키 목록(`pack_dir` 안의 리터럴)이 제품 정본 목록과 같다 — 한쪽에만 키를 더하면
       여기서 적색이다(레인 팩이 갈리면 리뷰어 정확 목록이 다른 팩을 가리킨다)."""

    def run_self_test_in(self, cwd):
        r = subprocess.run([SH, str(HOOK), "--self-test"], cwd=str(cwd), capture_output=True,
                           text=True, timeout=180)
        return r.returncode, (r.stderr or "")[-1500:]

    @NEED_SH
    def test_self_test_does_not_depend_on_the_working_directory(self):
        roots = []
        if os.path.isdir("/tmp"):
            roots.append(tempfile.mkdtemp(prefix="capgate-cwd-", dir="/tmp"))   # macOS: /private/tmp
        roots.append(tempfile.mkdtemp(prefix="capgate-cwd-"))                   # $TMPDIR
        try:
            cwds = list(roots)
            for sub in (("proj", "_round", "x"), ("var", "log", "x"), ("w", "logs")):
                d = os.path.join(roots[-1], *sub)
                os.makedirs(d)
                cwds.append(d)
            for cwd in cwds:
                with self.subTest(cwd=cwd):
                    rc, err = self.run_self_test_in(cwd)
                    self.assertEqual(rc, 0, "실행 위치 %s 에서 훅 자가 시험이 적색이다(위치 의존):\n%s"
                                     % (cwd, err))
        finally:
            for r in roots:
                shutil.rmtree(r, ignore_errors=True)

    def test_gate_pack_dir_env_keys_match_the_product_list(self):
        import ast
        sys.path.insert(0, str(BIN))
        import javis_guard_register as gr
        import javis_preflight as pf
        src = HOOK.read_text(encoding="utf-8").split("<<'PYEOF'\n", 1)[1]
        src = src.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0]
        fn = next((n for n in ast.walk(ast.parse(src))
                   if isinstance(n, ast.FunctionDef) and n.name == "pack_dir"), None)
        self.assertIsNotNone(fn, "훅에서 pack_dir 을 찾지 못했다(대조 불가 = 실패)")
        loops = [n for n in ast.walk(fn) if isinstance(n, ast.For) and isinstance(n.iter, ast.Tuple)]
        self.assertEqual(len(loops), 1, "훅 pack_dir 의 키 목록 리터럴 모양이 바뀌었다 — 이 대조를 갱신하라")
        gate_keys = tuple(ast.literal_eval(loops[0].iter))
        self.assertEqual(gate_keys, tuple(pf.PACK_DIR_ENV_KEYS),
                         "훅의 팩 위치 env 키 목록이 제품 정본(javis_preflight)과 갈렸다")
        self.assertEqual(gate_keys, tuple(gr.PACK_DIR_ENV_KEYS))
        # 행동 대조 — 키 순서까지(앞 키가 없을 때 다음 키 · 전부 없으면 `~/.cys/pack`).
        ns = {"__name__": "capgate_pack_keys_specimen"}
        exec(compile(src, str(HOOK), "exec"), ns)
        for i in range(len(gate_keys) + 1):
            env = dict((k, "/p/%d" % j) for j, k in enumerate(gate_keys) if j >= i)
            want = ("/p/%d" % i if i < len(gate_keys)
                    else os.path.join(os.path.expanduser("~"), ".cys", "pack"))
            self.assertEqual(ns["pack_dir"](env), want, "첫 %d 키 부재" % i)


class NegativeControls(unittest.TestCase):
    """★음성 대조 — 안전 검사를 **지우면** 내장 self-test 가 실패해야 한다.

    "정상 예제 개수"는 우회 차단의 증거가 아니다(codex R1). 각 검사마다 코드를 한 줄 바꾼
    사본을 만들어 `--self-test` 를 돌리고, **여전히 통과하면 그 검사에는 검체가 없는 것**이다.
    """

    MUTATIONS = [
        ("Desktop CSO write root restored",
         '        os.path.join(ctx.pack, "round"),',
         '        os.path.join(ctx.pack, "round"),\n'
         '        os.path.join(ctx.home, "Desktop", "CYSjavis", "cso"),'),
        ("shlex 주석 처리 끄기", '        lex.commenters = ""\n', "        pass\n"),
        ("python 옵션 정확 토큰",
         "            if t in CSO_PY_OK_FLAGS:",
         '            if t.startswith("-B") or t in CSO_PY_OK_FLAGS:'),
        ("fd 복제/파일 구분",
         "        if target.isdigit() and _is_fd_dup_op(op):",
         "        if target.isdigit():"),
        ("경로 대소문자 접기", '    return (p or "").lower()', '    return (p or "")'),
        ("세그먼트별 승인",
         '        if approval_allows(seg_command, ctx):\n            return True, "TTL 승인 확인됨',
         '        if approval_allows(seg_command, ctx) or True:\n            return True, "TTL 승인 확인됨'),
        ("데몬 소유 상태 보호",
         "    if _is_protected_state_path(path, ctx):",
         "    if False and _is_protected_state_path(path, ctx):"),
        ("경로 지정 실행 금지",
         '        if "/" in raw_head or "\\\\" in raw_head:',
         "        if False:"),
        ("argparse 접두 축약",
         '    return (head.startswith("--") and len(head) > 2 and bad.startswith("--")\n'
         "            and bad.startswith(head))",
         "    return False"),
        ("Read-before-Write 면제",
         "        essential = _read_tool_essential(tool, ti, ctx)",
         "        essential = False"),
        ("역할 미확정 교집합",
         "    verdicts = [(r,) + tuple(decide(tool, tool_input, r, ctx)) for r in roles]",
         "    verdicts = [(roles[0],) + tuple(decide(tool, tool_input, roles[0], ctx))]"),
        ("go env 쓰기 옵션",
         "    for bad in BUILDER_SUB_WRITE_OPTS.get((base, sub), ()):",
         "    for bad in ():"),
        ("tail 결합 follow 플래그",
         '                    or (not a.startswith("--") and CSO_TAIL_FOLLOW_RE.match(a))',
         "                    or False"),
        ("주석 제거(단어 시작 `#`)",
         '        if ch == "#" and at_word_start:',
         '        if ch == "#" and at_word_start and False:'),
        # ★R1-2(codex 위임 검체에서 나온 실증 우회) — 셸이 실행하는 것과 판정기가 보는 것의 차이
        ("줄 이어붙이기(`\\`+개행) 제거",
         '            if ch == "\\n":\n'
         '                if out and out[-1] == "\\\\":\n'
         "                    out.pop()\n"
         "                    mask.pop()\n"
         "                esc = False\n"
         "                i += 1\n"
         "                continue\n",
         ""),
        ("영폭 문자 거부", "    if has_invisible(command):\n        return None\n", ""),
        ("변수 확장 게이트",
         '        if ("$" in st or _has_sentinel(st)) and _resolve_token(t, ctx) is None:',
         "        if False:"),
        ("중괄호 확장 게이트(쉼표·범위)",
         "            if has_comma or has_range:",
         "            if False:"),
        # ★R2 — 리뷰 2차가 실증한 우회·오탐의 짝. 검사를 지우면 위 self_test_r2 가 실패해야 한다.
        ("리터럴 `$`·`~` 센티널(인용 인지)",
         '        if m in ("s", "e") and ch == "$":\n'
         "            out.append(SENT_DOLLAR)\n"
         '        elif ch == "~" and (m in ("s", "e", "d")\n'
         '                            or (m == "u" and not at_word_start)):\n'
         "            out.append(SENT_TILDE)\n",
         "        if False:\n            pass\n"),
        # ★triage(2026-09-08) — 판정기와 bash 가 갈리던 잔여 갈래. 검사를 지우면 self_test_r2 ⑭가
        #   실패해야 한다(음성 대조가 공허하지 않은지는 이 목록의 존재 이유다).
        ("인용/비-단어시작 틸드 인지(T4)",
         '        elif ch == "~" and (m in ("s", "e", "d")\n'
         '                            or (m == "u" and not at_word_start)):',
         '        elif m in ("s", "e") and ch == "~":'),
        ("인용된 셸 구두점 센티널(T5)",
         '        elif m != "u" and ch in PUNCT_SENTINELS:\n'
         "            out.append(PUNCT_SENTINELS[ch])\n",
         "        elif False:\n            pass\n"),
        ("중괄호 짝 스택(T2)",
         '        if ch == "{":\n            stack.append(i)',
         '        if ch == "{":\n            stack[:] = [i]'),
        ("reviewer 경로 중괄호 술어(T3)",
         "    _bz = brace_expansion_hazard(command)\n    if _bz:\n        return True, _bz\n",
         ""),
        # ★R2 수렴 — 이번 라운드에 신설한 검사도 **지우면 실패해야** 한다(공허한 검사 금지).
        ("ANSI-C 인용 거부(R2·codex)",
         "    _az = ansi_c_quote_hazard(command)\n    if _az:\n        return True, _az\n", ""),
        ("명령 이름 자리 글롭(R2·claude)",
         '            if tok not in ("[", "[[") and any(g in tok for g in GLOB_CHARS):',
         "            if False:"),
        ("선행 환경 할당 실행기 주입(R2·claude)",
         "                if env_assign_is_write(name):", "                if False:"),
        # ★수렴 R2: 래퍼 인식은 `_wrapper_name`(경로·`.exe`·대소문자 정규화) 한 규칙이 됐다 —
        #   그 정규화를 지우면(`tok in WRAPPERS` 문면 비교) `/usr/bin/env rm -rf` 가 다시 샌다.
        ("래퍼도 이름으로(R2·claude)",
         "            _wname = _wrapper_name(tok)",
         "            _wname = tok if tok in WRAPPERS else None"),
        # ★수렴 R2(major): 셸 실행기의 **값 옵션** 인식을 지우면 `bash -o pipefail -c '<위조>'` 가
        #   재귀를 건너뛴다(실측 ALLOW → 지금은 DENY).
        ("셸 실행기 값 옵션(수렴 R2)",
         "            if raw in SHELL_VALUE_OPTS:       # `-o pipefail` — 값은 스크립트가 아니다",
         "            if False:"),
        # 묶음 옵션의 **마지막 글자**가 값을 먹는 갈래(`bash -eo pipefail -c`)는 위 검사가 못 잡는다.
        ("셸 실행기 묶음 값 옵션(수렴 R2)",
         "            if body and (raw[0] + body[-1]) in SHELL_VALUE_OPTS:",
         "            if False:"),
        # ★수렴 R2(major): 래퍼의 **긴 옵션** 처리를 지우면 `env --unset X sh -c '<위조>'` 가 샌다.
        ("래퍼 긴 옵션(수렴 R2)",
         "                    if raw in wvals or raw in wlong:",
         "                    if raw in wvals:"),
        ("셸 축 폐기 장치(R2·T9)",
         '    shell = ("/dev/null",) + (("NUL", "nul") if osname == "nt" else ())',
         "    shell = builder"),
        ("이물 판정 비교 모양(R2·T9)",
         '        if "/" in f:\n            if n == f:\n                return True\n'
         "        elif os.path.basename(n) == f:\n            return True\n",
         "        if os.path.basename(n) == f:\n            return True\n"),
        ("reviewer deny 진단(R2·T3)",
         '            return True, ("reviewer/planner may not run write-shell"\n'
         '                          + (" — %s" % _wwhy if _wwhy else ""))',
         '            return True, "reviewer/planner may not run write-shell"'),
        ("값 옵션 결합 표기(T1)",
         '        _vopt = next((o for o in value_opts if t == o or t.startswith(o + "=")), None)',
         "        _vopt = t if t in value_opts else None"),
        ("cargo --config 키 경계(T1)",
         "        elif v == k or v.startswith(k + \"=\"):",
         "        elif v.startswith(k):"),
        ("인용 밖 변수 확장 거부", '        if ch == "$":', "        if False:"),
        ("글롭 거부", "        if ch in GLOB_CHARS:", "        if False:"),
        ("변수 이름 경계", "_VAR_PACK_RE = re.compile(r\"\\$CYS_PACK_DIR(?![A-Za-z0-9_])\")",
         "_VAR_PACK_RE = re.compile(r\"\\$CYS_PACK_DIR\")"),
        ("심링크 해소(realpath)", "                    ap = _sio.resolve_local(ap, _hr)\n", "                    pass\n"),
        ("승인의 세그먼트 범위",
         "        seg_command = _seg_command(seg)", "        seg_command = command"),
        ("승인 대상 복합 실행 금지",
         "            ok, why, ess = _cys_segment_verdict(seg, ctx, seg_command, n_segs)",
         "            ok, why, ess = _cys_segment_verdict(seg, ctx, seg_command, 1)"),
        ("`cys` 하위 명령은 동사 바로 뒤",
         "        sub = rest[0] if rest else None",
         "        sub = next((a for a in rest if not a.startswith(\"-\")), None)"),
        ("읽기 명령의 **명령별** 값 옵션",
         "        VALUE_OPTS = CSO_TARGET_VALUE_OPTS.get(base, CSO_TARGET_VALUE_OPTS_DEFAULT)",
         '        VALUE_OPTS = ("-a", "-n", "-c", "--algorithm", "--lines", "--bytes")'),
        ("카운터 내용 검증",
         '    if len(body) > COUNTER_MAX_BYTES or body.strip(b"\\x01"):',
         "    if False:"),
        ("git 파일 출력 옵션",
         "    if _opt_hit(sub_args, GIT_FILE_OUT_OPTS):", "    if False:"),
        # ※`ch == "\\n"`(CR 은 개행이 아니다)은 **이중 방어**라 단독 변이가 판정을 바꾸지 않는다 —
        #   CR 이 든 명령은 아래 `DIVERGENT_CHARS` 가 먼저 거부한다. 공허한 변이를 넣지 않는다.
        ("CR 거부(판정·실행 갈림)",
         'DIVERGENT_CHARS = ZERO_WIDTH_CHARS + ("\\r",)',
         "DIVERGENT_CHARS = ZERO_WIDTH_CHARS"),
        ("cargo --config 키 allowlist",
         '            if base == "cargo" and _vopt == "--config":',
         "            if False:"),
        ("선행 환경 할당 거부",
         '        _eqh = raw_head.split("=", 1)[0]', "        _eqh = \"\""),
        ("빌드 임의 실행·소스 대체 옵션",
         '        if any(t == d or t.startswith(d + "=") for d in BUILDER_DENY_OPTS):',
         "        if False:"),
        ("옵션 종료 `--` 처리",
         '    args = raw_args[:raw_args.index("--")] if "--" in raw_args else raw_args',
         "    args = raw_args"),
        # ★0.14.31 성찰 G4 — 리다이렉트 대상의 변수 해소를 지우면(원 토큰 판정) 게이트가 본
        #   경로 ≠ bash 가 쓰는 경로로 돌아간다(거부 방향 오탐 + cwd 허용 뿌리에서의 허용 방향).
        ("리다이렉트 대상 변수 해소(G4)",
         "        _rt = _resolve_token(target, ctx)\n",
         "        _rt = target\n"),
        # ★0.14.31 성찰 G13 — 하위 명령 allowlist 를 지우면 `bun add` 가 다시 샌다.
        ("패키지 도구 하위 명령 allowlist(G13)",
         "    subs = PKG_TOOL_VERIFY_SUBS.get(base)\n    if subs is None or sub not in subs:\n",
         "    subs = PKG_TOOL_VERIFY_SUBS.get(base)\n    if False:\n"),
        # 러너 설치 옵션은 실행 대상 **앞**에서만 본다 — 그 검사를 지우면 `npx --yes` 가 샌다.
        ("러너 설치 옵션(G13)",
         "        if any(a == o or a.startswith(o + \"=\") for o in PKG_RUNNER_INSTALL_OPTS):\n            return True\n",
         "        if False:\n            return True\n"),
        # ★0.15.0 T10(시험계획 H-12-A1-29-01 · N1-01 · N3-01 의 "Control: mutation …") — reviewer 정확
        #   쓰기 목록의 각 검사를 **지우면** self-test 가 실패해야 한다.
        ("T10 넓은 `/.cys/` 허용 복원",
         'ALLOW_PATH_SUBSTRS = ("/logs/", "/log/", "/_round/")',
         'ALLOW_PATH_SUBSTRS = ("/.cys/", "/logs/", "/log/", "/_round/")'),
        ("T10 자기 todo 만(아무 todo 허용 금지)",
         "    if todo is not None and key == todo:",
         '    if todo is not None and key.endswith("_todo.md"):'),
        ("T10 윈도우 `/c/` 접기",
         "    m = _MSYS_DRIVE_RE.match(t)", "    m = None"),
        ("T10 윈도우 임시 폴더 철자",
         "    if win and ctx.tempdir:", "    if False:"),
        ("T10 mkdir 은 계속 쓰기 명령",
         '    "ln", "mkdir", "rmdir", "touch", "sed",  # sed -i 등',
         '    "ln", "rmdir", "touch", "sed",  # sed -i 등'),
        ("T10 판정 입력 = 레인 팩(문맥 전달)",
         "        if path_is_allowed(fp, rctx, role):", "        if path_is_allowed(fp):"),
        ("T10 셸 경로의 레인 문맥",
         "        _w, _wwhy = bash_write_reason(cmd, ctx=rctx, role=role)",
         "        _w, _wwhy = bash_write_reason(cmd)"),
        ("T10 뿌리의 마지막 성분은 글자로(`_reviews` 링크)",
         '    reviews = rnd + "/" + _fold(REVIEWER_VERDICT_DIRNAME)',
         '    reviews = _rv_key(os.path.join(ctx.pack, "round", REVIEWER_VERDICT_DIRNAME), win)'),
        ("T10 리다이렉트는 원 토큰(인용된 `~`)",
         "                    and not path_is_allowed(target, ctx, role)):",
         "                    and not path_is_allowed(_txt(target), ctx, role)):"),
    ]

    @NEED_SH
    def test_removing_a_check_fails_self_test(self):
        src = HOOK.read_text(encoding="utf-8")
        base = subprocess.run([SH, str(HOOK), "--self-test"], capture_output=True, text=True,
                              timeout=120)
        self.assertEqual(base.returncode, 0,
                         "기준 self-test 가 이미 실패한다: %s" % base.stderr[-400:])
        with tempfile.TemporaryDirectory(prefix="capgate-mut-") as td:
            # SAFEIO FIX1: the hook's one pack module beside the copies (<td>/bin next to <td>/hooks, as the pack
            #   ships it) - without it every copy runs degraded and fails its self-test whatever was mutated. The
            #   unmutated copy at the same place must pass, or the mutants below prove nothing.
            hooks = os.path.join(td, "hooks")
            os.makedirs(hooks)
            os.makedirs(os.path.join(td, "bin"))
            shutil.copy2(str(HOOK.parent.parent / "bin" / "javis_safe_io.py"), os.path.join(td, "bin"))
            shutil.copy2(str(LIB), os.path.join(hooks, "_lib.sh"))
            p = os.path.join(hooks, "mut.sh")
            with open(p, "w", encoding="utf-8") as f:
                f.write(src)
            same = subprocess.run([SH, p, "--self-test"], capture_output=True, text=True, timeout=120)
            self.assertEqual(same.returncode, 0, "the unmutated copy fails its self-test: %s" % same.stderr[-400:])
            blind, missing = [], []
            for label, old, new in self.MUTATIONS:
                if src.count(old) != 1:
                    missing.append(label)
                    continue
                with open(p, "w", encoding="utf-8") as f:
                    f.write(src.replace(old, new))
                r = subprocess.run([SH, p, "--self-test"], capture_output=True, text=True,
                                   timeout=120)
                if r.returncode == 0:
                    blind.append(label)
            self.assertEqual(missing, [],
                             "음성 대조 패턴이 코드와 어긋난다(검체가 낡았다): %s" % missing)
            self.assertEqual(blind, [],
                             "검사를 지워도 self-test 가 통과한다(사각지대): %s" % blind)



# ─────────────────────────────────────────────────────────────────────────────
# ★독립 재유도(triage 2026-09-08 · P2-WP3A-capgate) — "판정기가 보는 명령 ≠ bash 가 실행하는
#   명령" 의 잔여 4갈래. 각 케이스는 **먼저 bash 로 실제 확장을 관측**해서 픽스처가 사실임을
#   증명하고(픽스처가 틀리면 검체가 공허하다 — codex 가 `/w/hm` 틸드 검체에서 지적한 것이
#   바로 그것이다), 같은 문자열을 훅에 넣어 판정을 잰다.
# ─────────────────────────────────────────────────────────────────────────────
@NEED_SH
class TriageQuotingAndExpansion(_HookEnv):
    """인용·중괄호 표기로 게이트가 열리는 갈래(triage CONFIRMED 6종)."""

    def bash_words(self, snippet):
        """bash 가 그 조각을 어떤 **인자들**로 펼치는가(확장을 실행하지 않고 관측만)."""
        r = subprocess.run([SH, "-c", "printf '%s\\n' " + snippet],
                           capture_output=True, text=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.splitlines()

    def run_hook_in(self, cwd, tool="Bash", tool_input=None, session_id="s-1", **envkw):
        """`run_hook` 과 같되 **cwd 를 고정**한다 — 상대 경로 판정이 검체 실행 위치에 따라
        갈리면 그 검체는 우연히 통과한다(codex 가 지적한 픽스처 오염과 같은 층)."""
        env = dict(self.env)
        env.update({k: str(v) for k, v in envkw.items()})
        payload = json.dumps({"session_id": session_id, "tool_name": tool,
                              "tool_input": tool_input or {}})
        r = subprocess.run([SH, str(HOOK)], input=payload, env=env, cwd=str(cwd),
                           capture_output=True, text=True, timeout=90)
        return HookRun(r.returncode, r.stdout, r.stderr)

    def home_pack(self):
        """정상 설치 형상(`$HOME/.cys/pack`) — 틸드 판정을 실기와 같은 세계에서 잰다."""
        pack = self.home / ".cys" / "pack"
        (pack / "bin").mkdir(parents=True, exist_ok=True)
        (pack / "round").mkdir(parents=True, exist_ok=True)
        return pack

    # ── ① 인용된 틸드 = 리터럴 상대 경로(임의 python 사본 실행) ─────────────────
    def test_double_quoted_tilde_is_not_the_installed_pack_tool(self):
        """★triage blocking(codex): bash 는 **큰따옴표 안 틸드를 확장하지 않는다**.

        판정기는 `_norm`(expanduser)으로 그것을 설치 팩 도구로 정규화해 통과시키지만,
        셸은 cwd 아래 `./~/.cys/pack/bin/javis_preflight.py` 를 실행한다 — 같은 이름의
        **다른 파일**이다(동명 사본 실행 차단이 무너진다).
        """
        self.assertEqual(self.bash_words('"~/x"'), ["~/x"],
                         "선행 사실: bash 가 큰따옴표 안 틸드를 확장하지 않는다")
        pack = self.home_pack()
        r = self.run_hook("Bash",
                          {"command": 'python3 "~/.cys/pack/bin/javis_preflight.py" --self-test'},
                          CYS_ROLE="cso", CYS_PACK_DIR=str(pack))
        self.assertTrue(r.denied,
                        "인용된 틸드가 설치 팩 도구로 오인돼 통과했다(임의 사본 실행): %r/%r"
                        % (r.out, r.err))

    def test_single_quoted_tilde_is_not_the_installed_pack_tool(self):
        """작은따옴표도 같다 — 센티널로 복원한 뒤 `_norm` 이 다시 확장해 버린다."""
        self.assertEqual(self.bash_words("'~/x'"), ["~/x"],
                         "선행 사실: bash 가 작은따옴표 안 틸드를 확장하지 않는다")
        pack = self.home_pack()
        r = self.run_hook("Bash",
                          {"command": "python3 '~/.cys/pack/bin/javis_preflight.py' --self-test"},
                          CYS_ROLE="cso", CYS_PACK_DIR=str(pack))
        self.assertTrue(r.denied,
                        "작은따옴표 틸드가 통과했다(임의 사본 실행): %r/%r" % (r.out, r.err))

    # ── ② 인용된 리다이렉트 문자가 금지 옵션을 삼킨다 ──────────────────────────
    def test_quoted_redirection_operator_does_not_swallow_the_next_option(self):
        """★triage blocking(codex): `'>'` 는 **연산자가 아니라 인자**다.

        판정기는 그것을 리다이렉트로 읽고 **다음 토큰을 대상으로 소비**해서, 금지 옵션
        `--clear-first`(대상 pane 입력 버퍼 Ctrl-U)가 판정에서 사라진 채 실행된다.
        """
        self.assertEqual(self.bash_words("'>' --clear-first"), [">", "--clear-first"],
                         "선행 사실: 인용된 `>` 는 인자다")
        deny_plain = self.run_hook_in(self.tmpdir, "Bash",
                                      {"command": "cys send --queued --to master --clear-first"},
                                      CYS_ROLE="cso")
        self.assertTrue(deny_plain.denied, "대조군: 인용 없는 --clear-first 는 이미 deny 다")
        r = self.run_hook_in(self.tmpdir, "Bash",
                             {"command": "cys send --queued --to master '>' --clear-first"},
                             CYS_ROLE="cso")
        self.assertTrue(r.denied,
                        "인용된 `>` 가 금지 옵션을 삼켜 통과했다: %r/%r" % (r.out, r.err))

    # ── ③ 중첩 중괄호가 확장 위험 판정을 무력화한다 ───────────────────────────
    def test_nested_brace_expansion_is_refused(self):
        """★triage blocking(claude): `--{clear-first,x{y}}` 는 `--clear-first` 로 펼쳐진다.

        `cso_expansion_hazard` 의 중괄호 스캔은 `{` 마다 `depth_start` 를 **덮어써서**
        안쪽 쌍이 닫히면 바깥 쌍을 잃는다(쉼표를 가진 바깥 쌍이 통째로 무검사).
        """
        self.assertEqual(self.bash_words("--{clear-first,x{y}}"),
                         ["--clear-first", "--x{y}"],
                         "선행 사실: 중첩 중괄호도 인자를 늘린다")
        r = self.run_hook("Bash", {"command": "cys send --queued --to master --{clear-first,x{y}}"},
                          CYS_ROLE="cso")
        self.assertTrue(r.denied,
                        "중첩 중괄호가 금지 옵션을 숨겼다: %r/%r" % (r.out, r.err))

    def test_nested_brace_expansion_is_refused_for_stream_flags(self):
        """같은 구멍으로 `tail -f`(종결 없는 관측)가 통과한다."""
        self.assertEqual(self.bash_words("-{f,x{y}}"), ["-f", "-x{y}"],
                         "선행 사실: 중첩 중괄호가 `-f` 를 만든다")
        pack = self.home_pack()
        target = str(pack / "round" / "SESSION_STATE.md")
        (pack / "round" / "SESSION_STATE.md").write_text("s", encoding="utf-8")
        plain = self.run_hook("Bash", {"command": "tail -f %s" % target},
                              CYS_ROLE="cso", CYS_PACK_DIR=str(pack))
        self.assertTrue(plain.denied, "대조군: `tail -f` 는 이미 deny 다")
        r = self.run_hook("Bash", {"command": "tail -{f,x{y}} %s" % target},
                          CYS_ROLE="cso", CYS_PACK_DIR=str(pack))
        self.assertTrue(r.denied,
                        "중첩 중괄호로 `tail -f` 가 통과했다: %r/%r" % (r.out, r.err))

    def test_reviewer_write_shell_survives_brace_expansion(self):
        """★triage(claude major): reviewer 의 write-shell deny 에는 중괄호 처리가 **아예 없다**.

        `rm{,x} <path>` 는 bash 에서 `rm rmx <path>` 이고 `rm` 이 실제로 돈다
        (producer≠evaluator 의 기계 집행이 표기 하나로 사라진다).
        """
        self.assertEqual(self.bash_words("rm{,x} /x/build"), ["rm", "rmx", "/x/build"],
                         "선행 사실: `rm{,x}` 의 첫 인자는 `rm` 이다")
        plain = self.run_hook("Bash", {"command": "rm -rf /x/build"},
                              CYS_ROLE="reviewer-codex")
        self.assertTrue(plain.denied, "대조군: `rm -rf` 는 이미 deny 다")
        r = self.run_hook("Bash", {"command": "rm{,x} /x/build"}, CYS_ROLE="reviewer-codex")
        self.assertTrue(r.denied,
                        "중괄호 표기로 write-shell deny 가 통과했다: %r/%r" % (r.out, r.err))

    # ── ④ `--opt=value` 결합 표기가 값 검사를 건너뛴다 ─────────────────────────
    def test_cargo_config_equals_form_is_validated(self):
        """★triage blocking(claude)/major(codex): `--config=<k=v>` 는 `t in value_opts` 를
        만족하지 못해 `CARGO_CONFIG_SAFE_KEYS` 검증을 통째로 건너뛴다 — 분리 표기는 deny 인데
        결합 표기는 allow 다(실행기 주입 경로가 그대로 남는다)."""
        inj = "target.aarch64-apple-darwin.runner=['/tmp/runner.sh']"
        sep = self.run_hook("Bash", {"command": "cargo --config %s test --offline" % inj},
                            CYS_ROLE="reviewer-codex")
        self.assertTrue(sep.denied, "대조군: 분리 표기는 이미 deny 다")
        r = self.run_hook("Bash", {"command": "cargo --config=%s test --offline" % inj},
                          CYS_ROLE="reviewer-codex")
        self.assertTrue(r.denied,
                        "`--config=` 결합 표기가 실행기 주입 검증을 건너뛰었다: %r/%r"
                        % (r.out, r.err))

    # ── ⑤ Windows 예약 이름이 unix 에서는 평범한 파일이다 ─────────────────────
    @unittest.skipIf(os.name == "nt", "unix 전용 계약(nt 에서는 NUL 이 실제 장치다)")
    def test_unix_NUL_redirect_is_an_ordinary_file(self):
        """★triage(codex major): `> NUL` 은 unix 에서 **cwd 의 일반 파일**을 만들거나 자른다.

        `NULL_SINKS` 가 철자만 보고 경로 보호를 면제한다(플랫폼 분기 없음).
        """
        r = self.run_hook_in(self.tmpdir, "Bash", {"command": "cys status > NUL"},
                             CYS_ROLE="cso")
        self.assertTrue(r.denied,
                        "`> NUL` 이 경로 검사를 면제받았다(unix 에서는 일반 파일이다): %r/%r"
                        % (r.out, r.err))



# ─────────────────────────────────────────────────────────────────────────────
# ★수렴 R2(2026-09-08) — 최종 리뷰어 2인이 남긴 잔여 지적의 회귀 검체.
# ─────────────────────────────────────────────────────────────────────────────
class NullSinkPlatformAxis(unittest.TestCase):
    """★R2 major(리뷰어 2인): `NULL_SINKS` 를 **네이티브 도구 축**에서 파생시키면 nt 에서
    `> /dev/null` 이 새로 거부된다(Git Bash 는 그것을 매핑한다) — Windows 전용 회귀다.

    Windows 가 없어도 잰다: 훅에 박힌 상수 정의문을 **`os.name` 만 바꾼 이름공간에서 실제로
    실행**해서 양 플랫폼 분기의 값을 둘 다 계산한다(문자열 검색이 아니라 실행이다).
    """

    def axes(self):
        """훅의 축 계산 함수 3개를 **그대로 실행**한다(문자열 검색이 아니라 실행이다)."""
        src = HOOK.read_text(encoding="utf-8")
        a = src.index("def _null_device_axes(")
        b = src.index("PLATFORM_NULL_DEVICES, SHELL_NULL_DEVICES = _null_device_axes(os.name)")
        c = src.index("def _is_foreign_null(")
        d = src.index("\n    return False\n", c) + len("\n    return False\n")

        class _OS(object):
            path = os.path
        ns = {"os": _OS}
        exec(compile(src[a:b] + "\n\n" + src[c:d], "<capgate-null-axes>", "exec"), ns)
        return ns

    def consts(self, osname):
        ns = self.axes()
        builder, shell = ns["_null_device_axes"](osname)
        return {"BUILDER_NULL_SINKS": builder, "SHELL_NULL_DEVICES": shell,
                "FOREIGN_NULL_NAMES": ns["_foreign_null_names"](shell),
                "NULL_SINKS": set(shell) | {"/dev/stdout", "/dev/stderr", "/dev/tty"},
                "_is_foreign_null": ns["_is_foreign_null"]}

    def test_git_bash_dev_null_survives_on_windows(self):
        nt = self.consts("nt")
        self.assertIn("/dev/null", nt["NULL_SINKS"],
                      "nt 에서 `> /dev/null` 이 리다이렉트 면제를 잃었다 — Git Bash 가 매핑하는 "
                      "관용구를 Windows 에서만 막는다(plan §7 Windows 행)")
        for d in ("/dev/stdout", "/dev/stderr", "/dev/tty"):
            self.assertIn(d, nt["NULL_SINKS"], "nt 에서 `%s` 가 사라졌다(MSYS 는 매핑한다)" % d)
        self.assertIn("NUL", nt["NULL_SINKS"], "nt 의 Win32 예약 장치가 빠졌다")

    def test_unix_NUL_is_not_a_sink(self):
        ux = self.consts("posix")
        self.assertNotIn("NUL", ux["NULL_SINKS"],
                         "unix 에서 `NUL` 이 면제를 받는다(cwd 의 일반 파일이다 — T9 본래 요구)")
        self.assertIn("/dev/null", ux["NULL_SINKS"])

    def test_foreign_axis_is_not_a_dead_branch_on_either_platform(self):
        """이물 이름 판정의 **양변 모양**이 같은가 — 종전 nt 분기는 영원히 거짓이었다."""
        ux, nt = self.consts("posix"), self.consts("nt")
        self.assertEqual(tuple(ux["FOREIGN_NULL_NAMES"]), ("NUL", "nul"),
                         "unix 의 이물 이름이 `NUL`/`nul` 이 아니다")
        self.assertEqual(tuple(nt["FOREIGN_NULL_NAMES"]), (),
                         "nt 에서 이물 이름이 남았다 — 그 철자는 Git Bash 가 여는 이름이고, "
                         "basename 비교와 모양이 달라 분기가 죽는다")
        # 남는 축(네이티브 도구)은 **갈라진 채로** 있어야 한다 — 두 축을 합치면 R1 회귀다.
        self.assertEqual(tuple(nt["BUILDER_NULL_SINKS"]), ("NUL", "nul"))
        self.assertEqual(tuple(ux["BUILDER_NULL_SINKS"]), ("/dev/null",))
        # 비교 **모양**: 경로형은 전체, 맨이름형은 basename — 한쪽만 접으면 분기가 죽는다.
        _f = ux["_is_foreign_null"]
        self.assertTrue(_f("/dev/null", ("/dev/null",)), "경로형 전체 비교가 깨졌다")
        self.assertFalse(_f("/w/repo/null", ("/dev/null",)),
                         "경로형을 basename 으로 비교해 평범한 파일 `null` 을 오탐한다")
        self.assertTrue(_f("sub/NUL", ("NUL", "nul")), "맨이름형을 디렉터리 아래에서 놓친다")


@NEED_SH
class TriageConvergenceR2(_HookEnv):
    """표기 축 잔여 4건 — 전부 **bash 실측으로 픽스처를 증명**하고 같은 문자열로 판정을 잰다."""

    def bash_words(self, snippet):
        r = subprocess.run([SH, "-c", "printf '%s\\n' " + snippet],
                           capture_output=True, text=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.splitlines()

    def test_ansi_c_quoted_cargo_option_is_validated(self):
        """★R2 major(codex): shlex 는 `$'…'` 를 모른다 — 게이트는 `$--config=…` 라는 **없는
        토큰**을 보고 옵션 검증을 건너뛰었고, bash 는 `--config=…` 를 cargo 에 넘겼다."""
        self.assertEqual(self.bash_words("""$'--config=build.rustc-wrapper="/tmp/w"'"""),
                         ['--config=build.rustc-wrapper="/tmp/w"'],
                         "선행 사실: bash 는 `$` 를 지우고 인용을 푼다")
        plain = self.run_hook("Bash",
                              {"command": 'cargo test --config=build.rustc-wrapper="/tmp/w"'},
                              CYS_ROLE="reviewer-codex")
        self.assertTrue(plain.denied, "대조군: 인용 없는 표기는 이미 deny 다")
        r = self.run_hook("Bash",
                          {"command": """cargo test $'--config=build.rustc-wrapper="/tmp/w"'"""},
                          CYS_ROLE="reviewer-codex")
        self.assertTrue(r.denied,
                        "ANSI-C 인용이 `CARGO_CONFIG_SAFE_KEYS` 검증을 비껴갔다: %r/%r"
                        % (r.out, r.err))

    def test_glob_in_command_name_position_is_refused(self):
        """★R2 minor(claude): `/bin/r?` 는 bash 가 `/bin/rm` 으로 바꾼다(중괄호와 같은 층)."""
        r = self.run_hook("Bash", {"command": "/bin/r? -rf /x/build"}, CYS_ROLE="reviewer-codex")
        self.assertTrue(r.denied, "명령 이름 글롭으로 rm 이 통과했다: %r/%r" % (r.out, r.err))
        r2 = self.run_hook("Bash", {"command": "/bin/r[m] -rf /x/build"},
                           CYS_ROLE="reviewer-codex")
        self.assertTrue(r2.denied, "문자 클래스로 rm 이 통과했다: %r/%r" % (r2.out, r2.err))
        ok = self.run_hook("Bash", {"command": "rg pat /x/src/*.rs"}, CYS_ROLE="reviewer-codex")
        self.assertFalse(ok.denied,
                         "인자 자리 글롭까지 막았다 — 읽기 전용 조회 오탐(계획 §3-3): %r" % ok.out)

    def test_leading_env_assignment_cannot_inject_a_runner(self):
        """★R2 minor(claude): `--config=build.rustc-wrapper=…` 를 막고 `RUSTC_WRAPPER=…` 를
        열어 두면 같은 통제가 표기 하나로 비껴간다(CSO 경로는 이미 거부한다)."""
        for cmd in ("RUSTC_WRAPPER=/tmp/r.sh cargo test",
                    "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER=/tmp/r.sh cargo test"):
            r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE="reviewer-codex")
            self.assertTrue(r.denied, "선행 할당 실행기 주입이 통과했다(%s): %r" % (cmd, r.out))
        ok = self.run_hook("Bash", {"command": "RUST_BACKTRACE=1 cargo test"},
                           CYS_ROLE="reviewer-codex")
        self.assertFalse(ok.denied, "정상 환경 변수까지 막았다(오탐): %r" % ok.out)

    def test_reviewer_deny_names_the_notation_that_blocked_it(self):
        """★R2 minor(claude): 읽기 명령이 **표기 때문에** 막혔으면 문면이 그것을 가리켜야 한다."""
        r = self.run_hook("Bash", {"command": "ls dir/{a,b}"}, CYS_ROLE="reviewer-codex")
        self.assertTrue(r.denied, "대조군: 중괄호는 거부 방향이다(계획 §3-3)")
        self.assertIn("중괄호", r.reason,
                      "deny 문면이 무엇이 걸렸는지 말하지 않는다(좌석이 표기를 고칠 수 없다): %r"
                      % r.reason)

    def test_mixed_literal_token_still_cannot_forge_a_pack_tool(self):
        """codex 지적(deny→allow 확대)의 **안전 축**을 못으로 박는다: 혼합 토큰을 판정하게
        바꿨어도, 리터럴 센티널이 남은 경로는 설치 팩 도구로 정규화되지 않는다."""
        pack = self.home / ".cys" / "pack"
        (pack / "bin").mkdir(parents=True, exist_ok=True)
        cmd = ('python3 "$HOME/"\'$CYS_PACK_DIR/bin/javis_preflight.py\' --self-test')
        _w = self.bash_words('"$HOME/"\'$CYS_PACK_DIR/x\'')
        self.assertEqual(len(_w), 1, "선행 사실: 한 토큰이다: %r" % _w)
        self.assertTrue(_w[0].endswith("/$CYS_PACK_DIR/x"),
                        "선행 사실: 작은따옴표 안 `$` 는 확장되지 않는다(리터럴 디렉터리 "
                        "이름으로 남는다): %r" % _w)
        ok = self.run_hook("Bash",
                           {"command": 'python3 "$CYS_PACK_DIR/bin/javis_preflight.py" '
                                       "--self-test"},
                           CYS_ROLE="cso", CYS_PACK_DIR=str(pack))
        self.assertFalse(ok.denied,
                         "대조군: 온전히 확장되는 표기는 설치 팩 판정 도구다: %r" % ok.out)
        r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE="cso", CYS_PACK_DIR=str(pack))
        self.assertTrue(r.denied,
                        "혼합 토큰의 **리터럴 부분이 확장돼** 설치 팩 도구로 오인됐다"
                        "(동명 사본 실행): %r/%r" % (r.out, r.err))


class HookCacheIdentity(_HookEnv):
    """★0.14.31 성찰 G1·G7·G14 — 캐시 레코드의 **종단점 신원**과 세대 성분.

    종전 훅은 캐시 파일명을 손실 슬러그로 만들고 레코드를 `<ts> <역할>` 2필드로 썼다:
    슬러그가 충돌하는 두 소켓(`…/s/x.sock` ↔ `…/s_x.sock`)이 **한 파일**을 공유하는데
    레코드에 신원이 없어 서로의 역할을 자기 것으로 읽었다. 그 방향은 **열림**이다 —
    앞 좌석의 비대상 역할(worker)이 뒤 좌석(reviewer)의 fast-path 가 되어 리뷰어가
    데몬에 묻지도 않고 자기 산출물을 고친다(로그에도 흔적이 없다).
    """

    def _colliding_sockets(self):
        a = self.root / "s" / "x.sock"
        b = self.root / "s_x.sock"
        (self.root / "s").mkdir(exist_ok=True)
        return str(a), str(b)

    def test_colliding_socket_slugs_share_a_file_but_not_a_verdict(self):
        """두 소켓이 **같은 캐시 파일**을 가리켜도 남의 레코드는 권위가 아니다."""
        a, b = self._colliding_sockets()
        pa, pb = self.cache_path(socket=a), self.cache_path(socket=b)
        self.assertEqual(pa, pb, "선행 사실: 두 종단점의 슬러그가 충돌해야 이 검체가 뜻이 있다")
        # A 좌석(worker)의 신선한 레코드를 심고 — B 좌석(reviewer)으로 도구를 부른다.
        self.plant_cache("worker", socket=a)
        self.fake_cys(role="reviewer-codex")
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/out.md", "content": "x"},
                          CYS_SURFACE_ID="7", CYS_SOCKET=b)
        self.assertIn("surface-role", self.calls_log(),
                      "남의 종단점 레코드를 fast-path 로 써서 데몬에 묻지 않았다(캐시 충돌)")
        self.assertTrue(r.denied,
                        "리뷰어가 캐시 충돌로 **구현 권한**을 얻었다: %r / %r" % (r.out, r.err))

    def test_matching_socket_identity_is_still_a_fastpath(self):
        """대조군 — 신원이 **맞으면** 종전대로 fast-path 다(비대상 좌석의 RPC 폭풍 방지)."""
        a, _b = self._colliding_sockets()
        self.plant_cache("worker", socket=a)
        self.fake_cys(role="reviewer-codex")
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/out.md", "content": "x"},
                          CYS_SURFACE_ID="7", CYS_SOCKET=a)
        self.assertEqual(self.calls_log(), "",
                         "신원이 맞는 비대상 캐시가 fast-path 가 아니다: %r" % self.calls_log())
        self.assertFalse(r.denied, "worker 좌석이 막혔다: %r" % r.out)

    def test_legacy_two_field_record_is_not_authoritative(self):
        """구형 `<ts> <역할>` 2필드 레코드(신원 없음)는 권위가 아니다 — 데몬에 묻는다."""
        import time
        self.fake_cys(role="reviewer-codex")
        p = self.cache_path()
        p.parent.mkdir(mode=0o700, exist_ok=True)
        p.write_text("%d worker\n" % int(time.time()), encoding="utf-8")
        p.chmod(0o600)
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/out.md", "content": "x"},
                          CYS_SURFACE_ID="7")
        self.assertIn("surface-role", self.calls_log(),
                      "신원 없는 구형 레코드를 권위로 읽었다")
        self.assertTrue(r.denied, "구형 레코드가 리뷰어의 구현 권한을 열었다: %r" % r.out)

    def test_cache_lives_in_the_shared_0700_directory(self):
        """캐시는 TMPDIR **루트**가 아니라 공용 0700 전용 디렉터리 안이다(이름 예측·심기 차단)."""
        self.fake_cys(role="master")
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        d = self.tmpdir / CACHE_DIR_NAME
        self.assertTrue(d.is_dir(), "공용 캐시 디렉터리가 없다")
        self.assertEqual(d.stat().st_mode & 0o777, 0o700, "캐시 디렉터리가 0700 이 아니다")
        stray = [p.name for p in self.tmpdir.iterdir()
                 if p.is_file() and p.name.startswith("cys-capgate-role-")]
        self.assertEqual(stray, [], "캐시가 TMPDIR 루트에 흩뿌려졌다: %s" % stray)
        rec = self.cache_path().read_text(encoding="utf-8").split()
        self.assertEqual(len(rec), 4, "레코드가 4필드(ts·역할·세대·신원)가 아니다: %r" % rec)
        self.assertEqual(rec[1], "master")
        self.assertEqual(rec[3], sock_id(self.env), "레코드에 종단점 신원이 원문으로 없다")

    def test_named_pipe_endpoint_does_not_read_cwd_boot_epoch(self):
        """★G7: 유닉스 `dirname '\\\\.\\pipe\\cys'` 는 `.` 이다 — cwd 의 `boot-epoch` 를 읽지 않는다.

        읽으면 같은 좌석이 **cwd 마다** 캐시를 따로 갖고(도구 호출마다 RPC), 저장소에 그
        이름의 파일이 있으면 전 pane 이 매 호출 2s 데드라인을 문다.
        """
        work = self.root / "repo"
        work.mkdir(exist_ok=True)
        (work / "boot-epoch").write_text("9999\n", encoding="utf-8")
        pipe = "\\\\.\\pipe\\cys"
        self.fake_cys(role="master")
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7", CYS_SOCKET=pipe, cwd=work)
        p = self.cache_path(socket=pipe)
        self.assertTrue(p.exists(), "명명 파이프 좌석이 캐시를 쓰지 않았다(백오프도 함께 꺼진다)")
        rec = p.read_text(encoding="utf-8").split()
        self.assertEqual(rec[2], "-",
                         "cwd 의 boot-epoch 가 세대 성분으로 실렸다: %r" % rec)

    def test_hostile_boot_epoch_folds_to_unknown(self):
        """★G7: 거대한 한 줄·FIFO `boot-epoch` 에서 유계로 접힌다(훅이 매달리지 않는다)."""
        import time
        sockdir = self.root / "sock"
        sockdir.mkdir(exist_ok=True)
        sock = str(sockdir / "cys.sock")
        self.fake_cys(role="master")
        # ⓐ 거대한 한 줄 — 4KB 유계 판독 + 토큰 문법에서 접힌다(파일명 ENAMETOOLONG 방지).
        (sockdir / "boot-epoch").write_text("A" * 200000, encoding="utf-8")
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7", CYS_SOCKET=sock)
        rec = self.cache_path(socket=sock).read_text(encoding="utf-8").split()
        self.assertEqual(rec[2], "-", "거대한 boot-epoch 가 그대로 세대 성분이 됐다: %r" % rec[2][:40])
        # ⓑ FIFO — 열기에서 매달리면 **모든 도구 호출**이 멈춘다.
        (sockdir / "boot-epoch").unlink()
        try:
            os.mkfifo(str(sockdir / "boot-epoch"))
        except (AttributeError, OSError):
            self.skipTest("mkfifo 불가 — FIFO 축을 잴 수 없다")
        t0 = time.time()
        r = self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7", CYS_SOCKET=sock)
        self.assertEqual(r.rc, 0)
        self.assertLess(time.time() - t0, 20,
                        "FIFO `boot-epoch` 에서 PreToolUse 훅이 매달렸다")

    def test_role_query_never_spawns_a_daemon(self):
        """★G5: 역할을 묻는 행위가 **데몬을 낳지 않는다**(`CYS_NO_AUTOSTART=1`).

        `cys` 는 소켓이 없으면 `connect()` 에서 형제 `cysd` 를 detached 로 **스폰한 뒤**
        폴링한다 — 밖의 `cys_timeout_run 2` 가 2s 에 죽여도 스폰은 이미 일어났다. 이 훅은
        matcher 없이 전 도구에 붙고 게이트 대상 좌석은 캐시 fast-path 를 쓰지 않으므로,
        데몬이 내려간 상태에서 **좌석당 5초에 한 번** 기동 시도가 된다(운영자가 의도적으로
        내린 데몬이 도구 호출 하나로 되살아난다 · 봉인표 ① 방향).
        """
        self.fake_cys(role="master")
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ID="7")
        got = self.calls_env()
        self.assertTrue(got, "데몬 조회가 나지 않아 봉인을 잴 수 없다(계측 불능)")
        self.assertEqual(set(got), {"1"},
                         "훅이 autostart 를 막지 않고 `cys` 를 불렀다: %r" % got)

    def test_surface_role_env_is_an_output_not_an_identity(self):
        """★G6: `CYS_SURFACE_ROLE` 한 줄로 **절대 deny 집합**이 열리지 않는다.

        `CronCreate`/`Task`/`WebSearch` 는 §1-1 이 "TTL 승인으로도 열리지 않는다" 고 못박은
        집합이다. 종전 게이트만 `CYS_SURFACE_ROLE` 을 폴백 **1순위**로 써서
        `CYS_SURFACE_ROLE=master CYS_ROLE=cso` 가 그 집합을 열었다 — 자매 두 층
        (`javis_role.py:636` · `_lib.sh:678`)이 검체로 금지한 경로다.
        """
        self.fake_cys(role="", rc=2)          # 데몬 판정 불가
        a = self.run_hook("CronCreate", {}, CYS_ROLE="cso", CYS_SURFACE_ID="7")
        b = self.run_hook("CronCreate", {}, CYS_ROLE="cso", CYS_SURFACE_ROLE="master",
                          CYS_SURFACE_ID="7")
        self.assertTrue(a.denied, "선행 사실: A(단독 CYS_ROLE=cso)가 막혀야 이 검체가 뜻이 있다")
        self.assertEqual(a.denied, b.denied,
                         "env 한 줄(CYS_SURFACE_ROLE=master)이 절대 deny 집합을 열었다: %r"
                         % b.out)

    def test_surface_role_env_alone_is_not_a_seat_identity(self):
        """`CYS_SURFACE_ROLE` 만 있고 `CYS_ROLE` 이 없으면 그것은 신원이 아니다(무역할=통과).

        이 훅이 export 하는 **산출물**이 다음 프로세스의 신원으로 되돌아오면(상속·런처 export)
        같은 변수가 입력이자 출력이 된다 — 그 고리를 끊는다.
        """
        self.fake_cys(role="", rc=2)
        r = self.run_hook("Edit", {"file_path": "/nonexistent-repo/a.rs"},
                          CYS_SURFACE_ROLE="reviewer-codex", CYS_SURFACE_ID="7")
        self.assertFalse(r.denied,
                         "산출물 변수가 신원으로 되돌아왔다: %r" % r.out)

    def test_gated_surface_role_hint_still_forces_a_query(self):
        """대조군 — 힌트가 **게이트 대상**이라고 말하면 캐시 fast-path 는 끈다(막는 축은 넓게)."""
        self.fake_cys(role="master")
        self.plant_cache("master")
        self.run_hook("Bash", {"command": "ls"}, CYS_SURFACE_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertIn("surface-role", self.calls_log(),
                      "게이트 대상 힌트가 있는데 캐시를 권위로 썼다(캐시 오염 경로)")

    def test_cache_dirname_matches_both_sibling_layers(self):
        """★G14: 역할 캐시 디렉터리 이름이 세 층에서 같은가(보호가 조용히 늙지 않게)."""
        sys.path.insert(0, str(BIN))
        try:
            import javis_role
        finally:
            sys.path.pop(0)
        hook = HOOK.read_text(encoding="utf-8")
        lib = LIB.read_text(encoding="utf-8")
        m = re.search(r'^ROLE_CACHE_DIRNAME = "([^"]+)"', hook, re.M)
        self.assertTrue(m, "훅에 ROLE_CACHE_DIRNAME 상수가 없다")
        ml = re.search(r'^CYS_ROLE_CACHE_DIRNAME="([^"]+)"', lib, re.M)
        self.assertTrue(ml, "_lib.sh 에 CYS_ROLE_CACHE_DIRNAME 상수가 없다")
        self.assertEqual(m.group(1), javis_role.CACHE_DIR_NAME,
                         "게이트의 자기상태 보호가 파이썬 짝과 다른 이름을 본다")
        self.assertEqual(ml.group(1), javis_role.CACHE_DIR_NAME,
                         "공용 셸층이 파이썬 짝과 다른 이름을 쓴다")
        self.assertEqual(m.group(1), CACHE_DIR_NAME, "이 검체의 미러가 낡았다")
        # capgate 캐시 basename 은 게이트 자기상태 접두 안에 있어야 이중으로 보호된다.
        mp = re.search(r'^CAPGATE_CACHE_PREFIX="([^"]+)"', hook, re.M)
        mg = re.search(r'^GATE_STATE_FILE_PREFIX = "([^"]+)"', hook, re.M)
        self.assertTrue(mp and mg)
        self.assertTrue(mp.group(1).startswith(mg.group(1)),
                        "capgate 캐시 이름이 게이트 자기상태 접두 밖이다: %r ⊄ %r"
                        % (mp.group(1), mg.group(1)))



class QueuedReportChannel(_HookEnv):
    """★0.14.31 성찰 G2 — CSO 보고 채널은 `cys send --queued --to master` **하나**다(훅 종단).

    비큐 `cys send` 는 `surface.send_text` 만 부르고 CR 을 보내지 않는다(src/bin/cys.rs
    Command::Send). 조용한 pane 에서는 본문이 **미제출 초안**으로 남고, master 가 초안을 쥐고
    있으면 그 초안에 합체된다. 제출에 필요한 `cys send-key … Return` 은 CSO 접두 밖이라
    비큐 보고는 **도달 경로가 없다**("CSO 는 보고했다고 믿고 오너는 침묵을 본다").
    그래서 게이트는 옵션 종료 `--` 앞의 **실제** `--queued` 토큰을 허용·예산 면제의 선행
    조건으로 요구한다. 여기서는 훅을 실제로 실행해 deny 문면이 처방을 담는지까지 잰다.
    """

    def test_unqueued_report_is_denied_with_the_prescription(self):
        r = self.run_hook("Bash", {"command": 'cys send --to master "[CSO] 보고"'}, CYS_ROLE="cso")
        self.assertTrue(r.denied, "비큐 send 가 통과했다: %r/%r" % (r.out, r.err))
        self.assertIn("--queued", r.reason, "deny 문면에 처방(`--queued`)이 없다: %r" % r.reason)

    def test_queued_report_is_allowed(self):
        r = self.run_hook("Bash", {"command": 'cys send --queued --to master "[CSO] 보고"'},
                          CYS_ROLE="cso")
        self.assertFalse(r.denied, "실제 큐 옵션이 거부됐다: %r" % r.reason)
        self.assertEqual(r.rc, 0)

    def test_queued_string_in_body_or_after_double_dash_is_not_the_option(self):
        for cmd in ('cys send --to master "--queued 라고 적힌 본문"',
                    "cys send --to master -- --queued"):
            with self.subTest(cmd=cmd):
                r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE="cso")
                self.assertTrue(r.denied, "본문의 `--queued` 문자열이 옵션으로 읽혔다: %r" % cmd)


# ── C-25 (B-489): 현재 내용을 읽지 못할 때의 상태 파일 상한 ─────────────────────────
#   설계 정본: round/_evidence/0.14.55-P6/P6-DESIGN-R2.md (sha16 a99a6666649e698f) §3.1.
#   왜 여기인가: 이 결함의 전부가 **도구별로 다른 판정**이라, 판정기만 부르는 self-test 로는
#   `Write` 와 `Edit` 가 같은 상태에서 엇갈린다는 사실 자체가 드러나지 않는다. 여기서는 훅을
#   **실제로 실행**해서 세 도구를 같은 파일·같은 바이트로 민다.
_CAP = 64 * 1024
_CAP_DENY_MARK = "상태 파일 상한 초과"
_CUR_SIZE_CLAIM = re.compile(r"현재 \d+B")


class CsoStateCapReadableRowsUnchanged(_HookEnv):
    """읽을 수 있는 현재 내용에서는 **판정이 하나도 바뀌지 않는다**(회귀 가드).

    C-25 수리가 건드리는 것은 '읽지 못한 경우' 하나뿐이다. 이 클래스가 붉어지면 수리가
    범위를 넘은 것이다 — 실측된 운영 거부는 전부 이 쪽(읽을 수 있는 현재)이다.
    """

    def setUp(self):
        super(CsoStateCapReadableRowsUnchanged, self).setUp()
        self.env["CYS_ROLE"] = "cso"
        self.target = self.pack / "round" / "CSO_TODO.md"

    def _payload(self, tool, cur, proj):
        p = str(self.target)
        if tool == "Write":
            return {"file_path": p, "content": "y" * proj}
        if proj >= cur:
            old, new = "x", "z" * (proj - cur + 1)
        else:
            old, new = "x" * (cur - proj + 1), "z"
        if tool == "Edit":
            return {"file_path": p, "old_string": old, "new_string": new}
        return {"file_path": p, "edits": [{"old_string": old, "new_string": new}]}

    def test_six_readable_rows_keep_their_verdict_on_all_three_tools(self):
        rows = [("상한 이하·증가", 1000, 2000, False),
                ("초과·증가", _CAP - 10, _CAP + 10, True),
                ("초과·축소", _CAP + 5000, _CAP + 10, False),
                ("초과·동률", _CAP + 10, _CAP + 10, False),
                ("정확히 상한", 10, _CAP, False),
                ("1바이트 초과", 10, _CAP + 1, True)]
        for label, cur, proj, want_deny in rows:
            for tool in ("Write", "Edit", "MultiEdit"):
                with self.subTest(row=label, tool=tool):
                    self.target.write_text("x" * cur, encoding="utf-8")
                    r = self.run_hook(tool, self._payload(tool, cur, proj))
                    self.assertEqual(r.rc, 0, r.err)
                    got = r.denied and _CAP_DENY_MARK in r.reason
                    self.assertEqual(got, want_deny,
                                     "%s/%s: 기대 %s 인데 %s (%r)"
                                     % (label, tool, want_deny, got, r.reason[:160]))

    def test_a_readable_denial_still_prints_the_measured_current_size(self):
        """읽을 수 있을 때의 문면은 **잰 값**을 계속 싣는다(수리가 정보를 빼앗지 않는다)."""
        self.target.write_text("x" * (_CAP - 10), encoding="utf-8")
        r = self.run_hook("Write", {"file_path": str(self.target), "content": "y" * (_CAP + 10)})
        self.assertTrue(r.denied, r.out)
        self.assertRegex(r.reason, _CUR_SIZE_CLAIM,
                         "잰 현재 크기가 문면에서 사라졌다: %r" % r.reason[:200])


class CsoStateCapUnreadableCurrent(_HookEnv):
    """★현재 내용을 **읽지 못할 때** — C-25 의 전부.

    읽지 못하는 상태는 네 가지가 같은 `None` 으로 접힌다(`Ctx.read_text` 가 모든 `OSError` 를
    접는다): ⒜아직 없는 파일(첫 쓰기) ⒝디렉터리 ⒞권한 ⒟iCloud 축출. 게이트는 **왜** 못 읽었는지
    모르고 알 필요도 없다 — 아는 것은 '재지 못했다' 하나다.

    계약(설계 §3.1):
      · `Write`        — 본문 전체가 payload 에 있으므로 **예상 크기만으로** 판정한다.
                         상한 이하 통과 · 초과 거부 · ⛔잰 적 없는 현재 크기를 **찍지 않는다**.
      · `Edit`/`MultiEdit` — payload 에 치환 조각뿐이라 결과 크기를 **계산할 수 없다** ⇒ 거부하고,
                         문면에 **되는 복구 경로**(상한 이하 전체 Write)를 적는다.
    """

    def setUp(self):
        super(CsoStateCapUnreadableCurrent, self).setUp()
        self.env["CYS_ROLE"] = "cso"
        self.target = self.pack / "round" / "CSO_TODO.md"
        if self.target.exists():
            self.target.unlink()

    def _w(self, n):
        return {"file_path": str(self.target), "content": "y" * n}

    def _e(self, n):
        return {"file_path": str(self.target), "old_string": "a", "new_string": "b" * n}

    def _m(self, n):
        return {"file_path": str(self.target),
                "edits": [{"old_string": "a", "new_string": "b" * n}]}

    # ⒜ 아직 없는 파일 — 가장 흔한 '못 읽음'이고, 축출과 구별되지 않는다
    def test_write_over_cap_denies_without_inventing_a_current_size(self):
        r = self.run_hook("Write", self._w(_CAP + 1000))
        self.assertTrue(r.denied, "상한 초과 전체 쓰기가 통과했다: %r" % r.out)
        self.assertIn(_CAP_DENY_MARK, r.reason)
        self.assertNotRegex(r.reason, _CUR_SIZE_CLAIM,
                            "재지 않은 현재 크기를 측정값처럼 찍었다: %r" % r.reason[:200])

    def test_write_that_would_shrink_also_denies_without_a_size(self):
        """200 KB 를 70 KB 로 줄이는 쓰기도 **방향을 잴 수 없으므로** 거부된다 — 다만 그 이유를
        '0 에서 증가'라고 꾸미지 않는다."""
        r = self.run_hook("Write", self._w(70000))
        self.assertTrue(r.denied, r.out)
        self.assertNotRegex(r.reason, _CUR_SIZE_CLAIM, r.reason[:200])

    def test_write_at_or_under_the_cap_is_the_recovery_and_always_passes(self):
        for n in (100, _CAP - 10, _CAP):
            with self.subTest(bytes=n):
                r = self.run_hook("Write", self._w(n))
                self.assertFalse(r.denied,
                                 "복구 경로(상한 이하 전체 쓰기)가 막혔다 %dB: %r" % (n, r.reason))

    def test_edit_and_multiedit_are_refused_and_name_the_working_recovery(self):
        for tool, ti in (("Edit", self._e(_CAP + 1000)), ("MultiEdit", self._m(_CAP + 1000)),
                         ("Edit", self._e(100)), ("MultiEdit", self._m(100))):
            with self.subTest(tool=tool, bytes=len(ti.get("new_string", "")) or "multi"):
                r = self.run_hook(tool, ti)
                self.assertTrue(r.denied,
                                "%s 가 읽지 못한 현재 위에서 무판정 통과했다: %r" % (tool, r.out))
                self.assertIn("Write", r.reason, "복구 경로의 도구 이름이 없다: %r" % r.reason[:200])
                self.assertIn(str(_CAP), r.reason, "복구 경로의 상한값이 없다: %r" % r.reason[:200])
                self.assertNotRegex(r.reason, _CUR_SIZE_CLAIM, r.reason[:200])

    def test_the_named_recovery_actually_passes_the_gate(self):
        """문면이 가리키는 복구가 **실제로 통과**하는지 같은 세계에서 바로 확인한다 —
        처방을 적어 놓고 그 처방이 막히는 것이 이 결함의 원래 모양이었다."""
        r1 = self.run_hook("Edit", self._e(_CAP + 1000))
        self.assertTrue(r1.denied)
        r2 = self.run_hook("Write", self._w(_CAP))
        self.assertFalse(r2.denied, "문면이 가리킨 복구가 막혔다: %r" % r2.reason)

    # ⒞ 권한으로 못 읽는 경우 — 같은 분기에 들어간다
    def test_unreadable_by_permission_takes_the_same_branch(self):
        self.target.write_text("x" * 200000, encoding="utf-8")
        os.chmod(str(self.target), 0)
        self.addCleanup(lambda: os.chmod(str(self.target), 0o600))
        if os.access(str(self.target), os.R_OK):
            self.skipTest("이 계정은 0-권한 파일을 읽는다 — 이 축은 여기서 측정 불가")
        r = self.run_hook("Write", self._w(70000))
        self.assertTrue(r.denied, r.out)
        self.assertNotRegex(r.reason, _CUR_SIZE_CLAIM, r.reason[:200])
        r2 = self.run_hook("Edit", self._e(100))
        self.assertTrue(r2.denied, "권한으로 못 읽는 현재 위에서 Edit 가 통과했다: %r" % r2.out)

    def test_a_non_state_file_is_untouched_by_the_cap(self):
        """상한의 대상은 **파일명 접두**다 — 이름이 다르면 없는 파일에 큰 쓰기도 상한에 안 걸린다.

        ⛔자기 레인 팩 `round/` 안에서는 **이름 자체가 경로 규칙**이라(`H:1926-1931`) 비-상태
          파일이 **경로**에서 먼저 거부된다 — 그 거부를 상한의 거부로 읽으면 선행 단언에서
          죽는 검체가 된다. 그래서 이름만 보는 축을 재려면 이름이 자유로운 뿌리
          (`~/.cys/state/cso/`)에서 재야 한다.
        """
        d = self.state / "cso"
        d.mkdir(parents=True, exist_ok=True)
        other = d / "NOTES.md"
        r = self.run_hook("Write", {"file_path": str(other), "content": "y" * (_CAP + 1000)})
        self.assertFalse(r.denied, "상태 파일이 아닌 파일이 막혔다: %r" % r.reason)

    def test_a_non_state_file_inside_round_is_denied_by_the_PATH_rule_not_the_cap(self):
        """같은 상황의 반대쪽 — 팩 `round/` 의 비-상태 파일은 **경로**로 거부되고, 그 문면은
        상한의 문면이 아니다(두 사유를 섞어 읽지 않게 핀으로 박아 둔다)."""
        other = self.pack / "round" / "NOTES.md"
        r = self.run_hook("Write", {"file_path": str(other), "content": "y" * (_CAP + 1000)})
        self.assertTrue(r.denied, r.out)
        self.assertNotIn(_CAP_DENY_MARK, r.reason,
                         "경로 거부가 상한 거부로 보고됐다: %r" % r.reason[:200])


class CsoStateCapRefusalNamesTheRule(_HookEnv):
    """거부 문면이 **판정을 결정하는 조건 전부**를 말하는가(운영자가 예측할 수 있는가).

    프로즈와 코드가 같은 문자열인지 보는 게이트가 아니라, 제품이 사람에게 **실제로 찍는**
    문장을 보는 행동 검체다(오너 2026-09-04 게이트 신설 제한).
    """

    CONDITIONS = [("CSO_ 접두", "CSO_"), ("SESSION_STATE 접두", "SESSION_STATE"),
                  ("파일명이라는 축", "파일명"), ("역할", "역할 cso"),
                  ("도구 집합", "Write/Edit/MultiEdit"), ("증가 조건", "증가"),
                  ("축소·동률 통과", "축소"), ("상한값", str(_CAP)),
                  ("리다이렉트 규칙", "리다이렉트"), ("읽지 못한 경우", "읽지 못하면")]

    def setUp(self):
        super(CsoStateCapRefusalNamesTheRule, self).setUp()
        self.env["CYS_ROLE"] = "cso"
        self.target = self.pack / "round" / "CSO_TODO.md"

    def test_the_emitted_refusal_names_every_condition(self):
        self.target.write_text("x" * 1000, encoding="utf-8")
        r = self.run_hook("Write", {"file_path": str(self.target), "content": "y" * 80000})
        self.assertTrue(r.denied, r.out)
        # 처방 경로의 글자가 조건을 말한 것으로 세어지지 않게 먼저 가린다(w15 가 만들고 고친 계기 오류).
        masked = r.reason.replace("~/.cys/state/cso/logs/", "<path>")
        missing = [name for name, needle in self.CONDITIONS if needle not in masked]
        self.assertEqual(missing, [],
                         "문면이 말하지 않는 조건: %s\n문면: %r" % (missing, r.reason))


class CsoStateCapRoleScope(_HookEnv):
    """상한의 역할 범위는 `cso*` 하나다(헤드 결정 1 · 0.14.55 에서 넓히지 않는다).

    넓히면 master 자신의 `SESSION_STATE` 저장이 막히고, 그것은 봉인표 ②(무clear)다.
    """

    def setUp(self):
        super(CsoStateCapRoleScope, self).setUp()
        self.target = self.pack / "round" / "SESSION_STATE.md"
        self.target.write_text("x" * 10, encoding="utf-8")
        self.big = {"file_path": str(self.target), "content": "y" * 200000}

    def test_full_trust_roles_are_never_capped(self):
        for role in ("master", "worker", "worker-20", "ceo"):
            with self.subTest(role=role):
                r = self.run_hook("Write", self.big, CYS_ROLE=role)
                self.assertFalse(r.denied, "%s 의 200KB 상태 저장이 막혔다: %r" % (role, r.reason))

    def test_cso_variants_do_reach_the_cap(self):
        for role in ("cso", "cso-1", "cso-dept"):
            with self.subTest(role=role):
                r = self.run_hook("Write", self.big, CYS_ROLE=role)
                self.assertTrue(r.denied, "%s 가 상한에 닿지 않았다" % role)
                self.assertIn(_CAP_DENY_MARK, r.reason)


class CsoCycleSaveIsNeverStranded(_HookEnv):
    """★사이클 저장이 **출구 없이** 막히지 않는다(봉인표 ② — 거부는 사이클 불씨를 태운다).

    상한 근처의 저장을 CSO·master × Write·Edit × 읽힘·못 읽음으로 전수로 민다. 요구는 두 가지다:
      ① master 의 사이클 저장은 **어떤 칸에서도** 막히지 않는다(full-trust).
      ② CSO 의 저장이 막히는 칸에서는 **문면이 되는 복구 경로를 반드시 싣는다** — 막히는 것보다
         나쁜 것은 '막혔는데 어디로 가야 하는지 모르는 것'이다.
    """

    SIZES = (60000, _CAP - 1, _CAP, _CAP + 1, 70000)

    def setUp(self):
        super(CsoCycleSaveIsNeverStranded, self).setUp()
        self.target = self.pack / "round" / "SESSION_STATE.md"

    SEED = 1000           # 읽히는 칸에서 현재 내용의 바이트 수

    def _payloads(self, n):
        """결과가 **정확히 n 바이트**가 되는 payload 를 만든다.

        ⛔`old_string="x"` 처럼 한 글자만 바꾸면 결과는 `n` 이 아니라 `SEED-1+n` 이다 — 그러면
          '상한 이하'라고 적어 둔 칸이 실제로는 상한 초과가 되어, 검체가 제품이 아니라 자기
          산술을 잰다(이 파일의 첫 실행이 정확히 그렇게 붉었다).
        """
        p = str(self.target)
        return (("Write", {"file_path": p, "content": "y" * n}),
                ("Edit", {"file_path": p, "old_string": "x" * self.SEED,
                          "new_string": "z" * n}))

    def test_master_cycle_save_is_never_denied(self):
        for readable in (True, False):
            for n in self.SIZES:
                for tool, ti in self._payloads(n):
                    with self.subTest(readable=readable, bytes=n, tool=tool):
                        if readable:
                            self.target.write_text("x" * self.SEED, encoding="utf-8")
                        elif self.target.exists():
                            self.target.unlink()
                        r = self.run_hook(tool, ti, CYS_ROLE="master")
                        self.assertFalse(r.denied,
                                         "master 사이클 저장이 막혔다(%s %dB readable=%s): %r"
                                         % (tool, n, readable, r.reason))

    def test_every_cso_denial_carries_a_route_out(self):
        for readable in (True, False):
            for n in self.SIZES:
                for tool, ti in self._payloads(n):
                    with self.subTest(readable=readable, bytes=n, tool=tool):
                        if readable:
                            self.target.write_text("x" * self.SEED, encoding="utf-8")
                        elif self.target.exists():
                            self.target.unlink()
                        r = self.run_hook(tool, ti, CYS_ROLE="cso")
                        if not r.denied:
                            continue
                        self.assertIn(_CAP_DENY_MARK, r.reason,
                                      "상한 외의 사유로 사이클 저장이 막혔다: %r" % r.reason[:200])
                        self.assertTrue("Write" in r.reason or "이관" in r.reason,
                                        "거부 문면에 나갈 길이 없다: %r" % r.reason[:200])

    def test_a_readable_under_cap_save_is_never_denied_for_either_role(self):
        self.target.write_text("x" * self.SEED, encoding="utf-8")
        for role in ("cso", "master"):
            for tool, ti in self._payloads(_CAP - 100):
                with self.subTest(role=role, tool=tool):
                    r = self.run_hook(tool, ti, CYS_ROLE=role)
                    self.assertFalse(r.denied,
                                     "상한 이하 저장이 막혔다(%s/%s): %r" % (role, tool, r.reason))


class CsoStateCapSyntheticHome(unittest.TestCase):
    """C-H1 의 쓰기 뿌리 계약과 C-25 의 상한을 **한 세계에서 함께** 잰다.

    ⛔왜 합성 HOME 인가: `_HookEnv` 의 HOME 은 `tempfile` 가 만든 `/var/folders/…` 아래이고,
      그 접두는 `ALLOW_PATH_PREFIXES`(H:789-790)와 `cso_write_roots`(H:1871-1880) 안에 있다 —
      즉 그 리그에서는 **모든 경로가 허용 뿌리**라 Desktop 거부 계약이 **엉뚱한 이유로 통과**한다
      (설계 §3.6 에 실측으로 적혀 있다). 그래서 쓰기 뿌리를 재는 검체는 합성 HOME 이어야 한다.
    """

    def setUp(self):
        source = HOOK.read_text(encoding="utf-8").split("<<'PYEOF'\n", 1)[1]
        source = source.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0]
        self.ns = {"__name__": "capgate_cap_specimen"}
        exec(compile(source, str(HOOK), "exec"), self.ns)

    def _ctx(self, reader):
        return self.ns["Ctx"](home="/w/hm", pack="/w/pack", state="/w/hm/.cys/state",
                              tempdir="/w/tmp", reader=reader, approver=lambda cmd: False)

    def decide(self, tool, args, reader):
        return self.ns["decide"](tool, args, "cso", self._ctx(reader))

    def test_ch1_roots_and_c25_cap_hold_together(self):
        unread = lambda path: None
        state = "/w/pack/round/CSO_TODO.md"
        # C-H1: 은퇴한 Desktop 뿌리는 닫혀 있고 로컬 뿌리는 열려 있다
        self.assertTrue(self.decide("Write", {"file_path": "/w/hm/Desktop/CYSjavis/cso/x",
                                              "content": "x"}, unread)[0])
        self.assertFalse(self.decide("Read", {"file_path": "/w/hm/Desktop/CYSjavis/cso/x"},
                                     unread)[0])
        self.assertFalse(self.decide("Write", {"file_path": "/w/hm/.cys/state/cso/x",
                                               "content": "x"}, unread)[0])
        # C-25: 그 로컬 뿌리 안에서, 못 읽는 현재 위의 세 도구가 **같은 방향**으로 판정된다
        self.assertFalse(self.decide("Write", {"file_path": state, "content": "y" * _CAP},
                                     unread)[0])
        self.assertTrue(self.decide("Write", {"file_path": state, "content": "y" * (_CAP + 1)},
                                    unread)[0])
        for ti in ({"file_path": state, "old_string": "a", "new_string": "b"},
                   {"file_path": state, "edits": [{"old_string": "a", "new_string": "b"}]}):
            tool = "Edit" if "old_string" in ti else "MultiEdit"
            self.assertTrue(self.decide(tool, ti, unread)[0],
                            "%s 가 못 읽는 현재 위에서 무판정 통과했다" % tool)

    def test_readable_current_is_unchanged_in_the_same_world(self):
        state = "/w/pack/round/CSO_TODO.md"
        read1000 = lambda path: "x" * 1000
        self.assertFalse(self.decide("Write", {"file_path": state, "content": "y" * _CAP},
                                     read1000)[0])
        self.assertTrue(self.decide("Write", {"file_path": state, "content": "y" * (_CAP + 1)},
                                    read1000)[0])
        big = lambda path: "x" * (_CAP + 5000)
        self.assertFalse(self.decide("Write", {"file_path": state, "content": "y" * (_CAP + 10)},
                                     big)[0], "읽을 수 있는 축소가 막혔다")



# ── 「스스로 해결」(0.15.0 · 설계 §4-6 · §6-3 (4) · track T3) — CSO 의 `cys repair` 허용 범위 ──────────────
#   CSO 는 `cys repair report|list|status` 만 쓴다(결함 접수는 자료일 뿐 권한이 아니다 · 장부 읽기). 장부를 바꾸는
#   수리 명령은 이 훅이 막고 데몬도 막는다(Rust 시험). 허용은 예산 면제가 아니다(좁은 쪽이 이긴다). 마지막
#   클래스는 음성 대조다: 훅 사본에서 허용 줄을 지우면 `report` 가 거부된다(위 양성 시험이 붉어질 수 있다는 증거).
REPAIR_CSO_ALLOWED = [
    "cys repair report --file bin/javis_a.py --error 'SyntaxError: invalid syntax'",
    "cys repair list",
    "cys repair list --json",
    "cys repair status",
    "cys repair status R-3 --json",
]
REPAIR_CSO_REFUSED = [
    "cys repair begin --files bin/javis_a.py",
    "cys repair record R-1 --note n",
    "cys repair submit R-1",
    "cys repair commit R-1",
    "cys repair attest-verify R-1 --verdict pass --note n",
    "cys repair attest-audit R-1 --verdict ok --note n",
    "cys repair revert R-1",
    "cys repair reapply R-1",
    "cys repair cleanup R-1",
    "cys repair recheck R-1",
    "cys repair grant on",
    "cys repair owner-token --path directives/MASTER_DIRECTIVE.md",
    "cys repair sweep",
]


def _repair_hook_python(text):
    lines = text.splitlines()
    head = [i for i, l in enumerate(lines) if l.strip().endswith("<<'PYEOF'")]
    assert len(head) == 1, "hook python heredoc not found exactly once"
    end = [i for i in range(head[0] + 1, len(lines)) if lines[i].rstrip() == "PYEOF"]
    return "\n".join(lines[head[0] + 1:end[0]])


def _repair_module_value(tree, name):
    import ast
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == name for t in node.targets):
            return ast.literal_eval(node.value)
    raise AssertionError("%s not declared at module level" % name)


@NEED_SH
class CsoRepairAllowlist(_HookEnv):
    """The real hook, run end to end as a CSO seat (env role, no daemon)."""

    def test_report_list_status_allowed(self):
        for cmd in REPAIR_CSO_ALLOWED:
            r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE="cso")
            self.assertEqual(r.rc, 0, r.err)
            self.assertFalse(r.denied, "CSO refused `%s`: %s" % (cmd, r.reason))

    def test_ledger_changing_verbs_refused(self):
        for cmd in REPAIR_CSO_REFUSED:
            r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE="cso")
            self.assertEqual(r.rc, 0, r.err)
            self.assertTrue(r.denied, "CSO was allowed `%s`" % cmd)
            self.assertIn("허용", r.reason)

    def test_allowed_but_not_budget_exempt(self):
        """Narrower wins: the three verbs are allowed, never in the budget-exemption set."""
        import ast
        tree = ast.parse(_repair_hook_python(HOOK.read_text(encoding="utf-8")))
        sub = _repair_module_value(tree, "CSO_CYS_SUBVERBS")
        self.assertEqual(sub.get("repair"), {"report", "list", "status"})
        essential = _repair_module_value(tree, "CSO_CYS_SUBVERB_ESSENTIAL")
        self.assertFalse([p for p in essential if p[0] == "repair"], essential)


@NEED_SH
class CsoRepairAllowlistMutationControl(_HookEnv):
    """Negative control: with the allow line removed from a COPY of the hook, `report` is refused."""

    def test_removing_the_line_refuses_report(self):
        text = HOOK.read_text(encoding="utf-8")
        line = '    "repair": {"report", "list", "status"},\n'
        self.assertEqual(text.count(line), 1)
        d = Path(tempfile.mkdtemp(prefix="capgate-mut-"))
        self.addCleanup(shutil.rmtree, d, True)
        (d / "role-capability-gate.sh").write_text(text.replace(line, ""), encoding="utf-8")
        shutil.copy(LIB, d / "_lib.sh")
        payload = json.dumps({"session_id": "s-1", "tool_name": "Bash",
                              "tool_input": {"command": "cys repair report --file a --error b"}})
        env = dict(self.env, CYS_ROLE="cso")
        r = subprocess.run([SH, str(d / "role-capability-gate.sh")], input=payload, env=env,
                           capture_output=True, text=True, timeout=90)
        self.assertTrue(HookRun(r.returncode, r.stdout, r.stderr).denied,
                        "the mutated hook still allowed `repair report` — the control is blind")


@unittest.skipIf(os.name == "nt", "POSIX tool farm (symlinks); no Windows lane runs this file")
class ToolFarmSharedNames(unittest.TestCase):
    """The tool farm of the python-less / mktemp-less cells, fed directories that share names. On Ubuntu /bin is a link to
    /usr/bin, and a dangling link there (grub-ntldr-img on the CI runner) stopped all three farms with FileExistsError."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="capgate-farm-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.farm = self.root / "farm"
        self.farm.mkdir()

    def tools(self, rel, *names):
        d = self.root / rel
        d.mkdir(parents=True, exist_ok=True)
        for n in names:
            (d / n).write_text(rel, encoding="utf-8")          # the content says which directory a farm entry came from
        return d

    def listed(self):
        return {n: (self.farm / n).read_text(encoding="utf-8") for n in sorted(os.listdir(self.farm))}

    def test_merged_usr_with_a_dangling_link(self):
        usr = self.tools("usr/bin", "tool", "python3", "py")
        os.symlink("../lib/gone/grub-ntldr-img", usr / "grub-ntldr-img")
        os.symlink("usr/bin", self.root / "bin")
        link_tool_farm(self.farm, _no_python, (str(self.root / "bin"), str(usr)))
        self.assertEqual(self.listed(), {"tool": "usr/bin"})

    def test_two_directories_the_first_usable_entry_wins(self):
        first = self.tools("first", "same", "only-first")
        second = self.tools("second", "same", "broken", "only-second", "python3", "py")
        os.symlink("gone", first / "broken")
        link_tool_farm(self.farm, _no_python, (str(first), str(second)))
        self.assertEqual(self.listed(), {"broken": "second", "only-first": "first", "only-second": "second", "same": "first"})


class OverseerGate(_HookEnv):
    """S1-SUPERVISOR 19b (HANDOVER-19b.md item 2 / item 6 T1-T4): the overseer seat (role "overseer*") is fail-closed: Read /
    Grep / Glob, and Bash ONLY for its twin's read verbs (rows, show, ledger, grade) run as `python3 -I -B <pack>/bin/
    javis_overseer.py`. Every other tool, every cys verb, git, the twin's round / replay and the same script by another path
    are denied (the seat never sends: the twin is the only sender - ROUTING-CONTRACT line 6). Reads of a cloud-managed root
    (~/Desktop, ~/Documents, ~/Library/Mobile Documents, ~/Library/CloudStorage) are denied too (owner's absolute rules)."""

    def setUp(self):
        super().setUp()
        self.twin = self.pack / "bin" / "javis_overseer.py"
        self.twin.write_text("# stand-in\n", encoding="utf-8")
        (self.home / "Desktop").mkdir()
        (self.home / "Desktop" / "x.md").write_text("cloud\n", encoding="utf-8")
        (self.pack / "round" / "notes.md").write_text("local\n", encoding="utf-8")

    def ov(self, tool, tool_input):
        return self.run_hook(tool, tool_input, CYS_ROLE="overseer")

    def assertDenied(self, r, what):
        self.assertEqual(r.rc, 0, "%s: rc %d %r" % (what, r.rc, r.err))
        self.assertTrue(r.denied, "%s passed the overseer gate: %r / %r" % (what, r.out, r.err))
        self.assertIn("overseer", r.reason)

    def assertAllowed(self, r, what):
        self.assertEqual(r.rc, 0, "%s: rc %d %r" % (what, r.rc, r.err))
        self.assertFalse(r.denied, "%s was denied: %r" % (what, r.reason))

    def bash(self, cmd):
        return self.ov("Bash", {"command": cmd})

    def test_t1_every_other_tool_is_denied(self):
        for tool, inp in (("Edit", {"file_path": str(self.pack / "round" / "notes.md"), "old_string": "a", "new_string": "b"}),
                          ("Write", {"file_path": str(self.pack / "round" / "n.md"), "content": "x"}),
                          ("NotebookEdit", {"notebook_path": str(self.pack / "x.ipynb")}),
                          ("MultiEdit", {"file_path": str(self.pack / "round" / "notes.md")}),
                          ("WebFetch", {"url": "https://example.org"}), ("WebSearch", {"query": "x"}),
                          ("Agent", {"prompt": "x"}), ("Task", {"prompt": "x"}), ("Skill", {"skill": "x"}),
                          ("mcp__coding-brain__search_cards", {"situation": "x"}), ("TodoWrite", {"todos": []}),
                          ("CronCreate", {}), ("Monitor", {})):
            self.assertDenied(self.ov(tool, inp), tool)

    def test_t1_every_cys_verb_git_and_other_command_is_denied(self):
        for cmd in ("cys send --queued --to master --file /tmp/m.txt", "cys send-key --to master Return",
                    "cys launch-agent --role worker --agent claude", "cys schedule run-now overseer-twin",
                    "cys status --json", "git status", "ls", "cat round/notes.md", "rm -rf round",
                    "python3 -I -B \"$CYS_PACK_DIR/bin/javis_mgrloop.py\" status", "echo hi > /tmp/x"):
            self.assertDenied(self.bash(cmd), cmd)

    def test_t2_each_read_verb_of_the_twin_passes(self):
        t = '"$CYS_PACK_DIR/bin/javis_overseer.py"'
        for args in ("rows --round 3", "show --finding F0001", "ledger", "ledger --tail 5",
                     "grade --round 3 --row 1 --grade IDLE --why 'no tool call for 40 min'",
                     "grade --round 3 --row 2 --grade CLEAN --why ok", "grade --round 3 --checkin",
                     "grade --round 3 --twin-missed --why 'no twin line for 30 min'"):
            self.assertAllowed(self.bash("python3 -I -B %s %s" % (t, args)), args)
        self.assertAllowed(self.bash('python3 -I -B "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_overseer.py" ledger --tail 5'),
                           "the ${CYS_PACK_DIR:-...} form")
        self.assertAllowed(self.bash("python3 -I -B %s rows --round 7" % self.twin), "the literal absolute path")

    def test_t3_round_replay_copies_and_extra_shapes_are_denied(self):
        t = '"$CYS_PACK_DIR/bin/javis_overseer.py"'
        copy = self.tmpdir / "javis_overseer.py"
        copy.write_text("# a copy\n", encoding="utf-8")
        for cmd in ("python3 -I -B %s round" % t,
                    "python3 -I -B %s replay --from 2026-11-22T00:00 --to 2026-11-22T01:00 --queue-file /tmp/q" % t,
                    "python3 -I -B %s rows --round 3" % copy,                       # the same script by another path
                    "python3 -I -B %s rows --round 3 --plant x" % t,
                    "python3 -I -B %s rows --round x" % t,
                    "python3 -I -B %s grade --round 3 --row 1 --grade OK --why x" % t,
                    "python3 -I -B %s grade --round 3 --checkin --row 1" % t,
                    "python3 -I -B %s grade --round 3 --row 1 --grade IDLE" % t,    # --why is part of the shape
                    "python3 -I -B %s ledger --tail 5 | head" % t,
                    "python3 -I -B %s ledger; rm -rf round" % t,
                    "python3 -I -B %s ledger && cys status --json" % t,
                    "python3 -I -B %s ledger > /tmp/out" % t,
                    "python3 -I -B %s show --finding $(cat /tmp/f)" % t,
                    "X=1 python3 -I -B %s ledger" % t,
                    "python3 -B %s ledger" % t, "python3 -I %s ledger" % t,
                    "python3 -c 'import os'", "python3 -I -B -m javis_overseer ledger",
                    "/usr/bin/python3 -I -B %s ledger" % t, "python3 -I -B %s ledger &" % t):
            self.assertDenied(self.bash(cmd), cmd)

    def test_t4_fail_closed(self):
        self.assertDenied(self.bash("python3 -I -B \"$CYS_PACK_DIR/bin/javis_overseer.py ledger"), "an unparseable command")
        self.assertDenied(self.bash(""), "an empty command")
        d = HookDegradation._nopython_bin(self)
        r = self.run_hook("Bash", {"command": "ls"}, CYS_ROLE="overseer", PATH=str(d), CYS_PY="")
        self.assertEqual(r.rc, 2, "the overseer gate is not fail-closed without python: rc=%d %r" % (r.rc, r.err))

    def test_reads_stay_outside_cloud_managed_roots(self):
        import pwd
        real_desktop = os.path.join(pwd.getpwuid(os.getuid()).pw_dir, "Desktop", "x.md")
        os.symlink(self.home / "Desktop" / "x.md", self.pack / "round" / "link.md")
        self.assertAllowed(self.ov("Read", {"file_path": str(self.pack / "round" / "notes.md")}), "Read in the pack")
        for what, tool, inp in (("Read ~/Desktop", "Read", {"file_path": str(self.home / "Desktop" / "x.md")}),
                                ("Read the passwd home's Desktop", "Read", {"file_path": real_desktop}),
                                ("Read a link into Desktop", "Read", {"file_path": str(self.pack / "round" / "link.md")}),
                                ("Grep with no path", "Grep", {"pattern": "x"}),
                                ("Grep over the home (an ancestor of a root)", "Grep", {"pattern": "x", "path": str(self.home)}),
                                ("Glob ~/Documents", "Glob", {"pattern": "*.md", "path": str(self.home / "Documents")}),
                                ("Glob with an absolute pattern into Desktop", "Glob", {"pattern": str(self.home / "Desktop" / "*.md")})):
            self.assertDenied(self.ov(tool, inp), what)
        self.assertAllowed(self.ov("Grep", {"pattern": "x", "path": str(self.pack / "round")}), "Grep in the pack")
        self.assertAllowed(self.ov("Glob", {"pattern": "*.md", "path": str(self.pack / "round")}), "Glob in the pack")

    def test_v2_glob_patterns_that_could_reach_a_cloud_root_are_denied(self):
        """19b FIX 1 V2 (codex M2 + gemini major 1): a Glob pattern is judged as a whole, by components, before any expansion:
        its static base (the components before the first one holding a glob character - Claude Code 2.1.332 splits the
        search root there) must not hold or lie in a cloud-managed root; `..` is refused; then a wildcard that could descend
        through a link into a cloud root is refused (the link is resolved by readlink, the cloud side is never listed)."""
        (self.home / "Documents").mkdir()
        (self.home / "Documents" / "secret.txt").write_text("cloud\n", encoding="utf-8")
        safe = self.home / "safe"
        safe.mkdir()
        os.symlink(self.home / "Documents", safe / "cloud-link")
        sub = self.pack / "sub"
        (sub / "real").mkdir(parents=True)
        (sub / "real" / "a.md").write_text("local\n", encoding="utf-8")
        os.symlink(self.home / "Desktop", sub / "lnk")
        h = str(self.home)
        for what, inp in (("relative .. out of the path (codex)", {"path": str(safe), "pattern": "../Documents/*.txt"}),
                          ("relative .. (gemini)", {"path": str(self.pack), "pattern": "../../Documents/**"}),
                          ("a wildcard inside the root component (codex)",
                           {"path": str(self.pack / "round"), "pattern": h + "/Doc*/secret.txt"}),
                          ("~/Desk*/* (gemini)", {"path": str(self.pack), "pattern": "~/Desk*/*"}),
                          ("a character class D[e]sktop", {"path": str(self.pack), "pattern": h + "/D[e]sktop/**"}),
                          ("~/Library/Mobile*", {"path": str(self.pack), "pattern": "~/Library/Mobile*"}),
                          ("~/Library/Cloud*", {"path": str(self.pack), "pattern": "~/Library/Cloud*"}),
                          ("a case-folded wildcard", {"path": str(self.pack), "pattern": h + "/DESK*/*"}),
                          ("a brace", {"path": str(self.pack), "pattern": h + "/{Desktop,x}/*"}),
                          ("a doubled slash", {"path": str(self.pack), "pattern": h + "//Desk*/*"}),
                          ("a home-wide pattern (its search root holds a cloud root)", {"path": str(self.pack), "pattern": h + "/*.md"}),
                          ("a link child in the pattern (codex)", {"path": str(safe), "pattern": "cloud-link/*.txt"}),
                          ("a wildcard matching a link into a cloud root", {"path": str(sub), "pattern": "*/x.md"}),
                          ("** over a folder holding a link into a cloud root", {"path": str(sub), "pattern": "**/*.md"})):
            self.assertDenied(self.ov("Glob", inp), what)
        for what, tool, inp in (("Read with ..", "Read", {"file_path": str(self.pack / "round" / ".." / "round" / "notes.md")}),
                                ("Grep with ..", "Grep", {"pattern": "x", "path": str(self.pack / "round" / "..")})):
            self.assertDenied(self.ov(tool, inp), what)
        for what, inp in (("a relative pattern in the pack", {"path": str(self.pack), "pattern": "round/*.md"}),
                          ("** in the pack's round", {"path": str(self.pack / "round"), "pattern": "**/*.md"}),
                          ("a wildcard over a real subfolder", {"path": str(sub), "pattern": "real/*.md"}),
                          ("an absolute pattern in the pack", {"path": str(self.pack), "pattern": str(self.pack / "round" / "*.md")})):
            self.assertAllowed(self.ov("Glob", inp), what)

    def test_v2_background_bash_and_an_ambiguous_overseer_role_stay_denied(self):
        """19b FIX 1 V2 (gemini major 1 (3)(4)): a backgrounded twin verb is denied; when the role lookup fails and the
        candidates are overseer (cache) and cso (env), the overseer's denial stands - no CSO cycle exception - and without
        python the gate fails closed (exit 2), not the CSO's fail-open."""
        t = '"$CYS_PACK_DIR/bin/javis_overseer.py"'
        self.assertDenied(self.ov("Bash", {"command": "python3 -I -B %s ledger" % t, "run_in_background": True}),
                          "a backgrounded twin verb")
        self.fake_cys(role="", rc=3)
        self.plant_cache("overseer")
        for what, tool, inp in (("Write CSO_TODO.md", "Write", {"file_path": str(self.pack / "round" / "CSO_TODO.md"), "content": "x"}),
                                ("Edit SESSION_STATE.md", "Edit", {"file_path": str(self.pack / "round" / "SESSION_STATE.md"),
                                                                   "old_string": "a", "new_string": "b"}),
                                ("TodoWrite", "TodoWrite", {"todos": []}),
                                ("cys send", "Bash", {"command": "cys send --queued --to master --file /tmp/m.txt"})):
            r = self.run_hook(tool, inp, CYS_ROLE="cso", CYS_SURFACE_ID="7")
            self.assertEqual(r.rc, 0, "%s: rc %d %r" % (what, r.rc, r.err))
            self.assertTrue(r.denied, "ambiguous overseer|cso let %s through: %r / %r" % (what, r.out, r.err))
            self.assertIn("[overseer gate]", r.reason, "%s: the denial is not the overseer gate's" % what)
        HookDegradation._nopython_bin(self)                    # its env reset; the PATH below is a realistic one
        d = self.root / "nopy-full"                             # every /bin, /usr/bin tool except python (the resolver's tools)
        d.mkdir()
        link_tool_farm(d, _no_python)
        self.fake_cys(role="", rc=3)
        os.symlink(self.fakebin / "cys", d / "cys")
        self.plant_cache("overseer")
        r = self.run_hook("Bash", {"command": "ls"}, CYS_ROLE="cso", CYS_SURFACE_ID="7", PATH=str(d), CYS_PY="")
        self.assertEqual(r.rc, 2, "ambiguous overseer|cso without python is not fail-closed: rc=%d %r %r" % (r.rc, r.out, r.err))
        # the same with python but no mktemp and an input over the shell's size limit (its big-input hold), and with an
        # unreadable input (the judge's undecidable branch): an overseer candidate is denied, never the CSO's degrade
        os.unlink(d / "mktemp")
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs", "content": "x" * 300000},
                          CYS_ROLE="cso", CYS_SURFACE_ID="7", PATH=str(d))
        self.assertHeld(r, "ambiguous overseer|cso with a big input and no mktemp")
        self.fake_cys(role="", rc=3)
        self.plant_cache("overseer")
        HookInputHandoff._destroy_input(self)
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs", "content": "x" * 70000},
                          CYS_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertEqual(r.rc, 2, "ambiguous overseer|cso with an unreadable input is not fail-closed: rc=%d %r" % (r.rc, r.err))

    def test_plain_roles_are_unchanged(self):
        r = self.run_hook("Edit", {"file_path": str(self.pack / "round" / "notes.md")}, CYS_ROLE="worker")
        self.assertFalse(r.denied, "a worker Edit is now denied: %r" % r.reason)
        r = self.run_hook("Bash", {"command": "cys status --json"}, CYS_ROLE="master")
        self.assertFalse(r.denied, "a master cys verb is now denied: %r" % r.reason)



# Run A (S1-MGRLOOP p2/handfire-A/agent-transcript.jsonl, 2026-11-23): its own Write / Edit / Bash inputs, VERBATIM except the
# home prefix (@HOME@) and the session scratchpad folder (@SCRATCH@), which the specimen fills with the rig's (a committed file may
# not carry a user's home path); the 15:31:26 items.json body is cut to its first 200 characters (a Write is denied by its name).
_RUN_A_PROGRESS = "@HOME@/.cys/state/worker-5/mgrloop/p2/handfire/A-live/pack/round/learn/mgrloop/runs/2026-11-24/progress.md"
_RUN_A_L = ("L() { env -u CYS_SURFACE_ID CYS_PACK_DIR=@HOME@/.cys/state/worker-5/mgrloop/p2/handfire/A-live/pack "
            "MGRLOOP_NOW=2026-11-24T01:10:00+09:00 python3 -I -B @HOME@/dev/s1-mgrloop/cysjavis-pack/bin/javis_mgrloop.py "
            "\"$@\"; echo \"rc=$?\"; }; ")
RUN_A_INPUTS = (
    ("15:29:11", "Write", {"file_path": _RUN_A_PROGRESS, "content": "# progress 2026-11-24 (hand-fired test run, live fetch)\n\n- [x] 1 status - 00:28:40 - date 2026-11-24, state started, window_start 2026-11-17, fire by hand\n- [x] 2 fetch - 00:29:04 - calls ok 5, failed 0 (took 14 s)\n- [ ] 3 prescreen\n- [ ] 4 screen papers / repositories\n- [ ] 5 read\n- [ ] 6 map items.json\n- [ ] 7 finish --check\n"}),
    ("15:29:49", "Edit", {"replace_all": False, "file_path": _RUN_A_PROGRESS, "old_string": "- [ ] 3 prescreen\n- [ ] 4 screen papers / repositories", "new_string": "- [x] 3 prescreen - 00:29:14 - seen 179, new 155 (106 papers, 49 repos), dropped 18\n- [x] 4a screen papers - 00:29:30 - shortlisted 2611.25760, 2611.27139, 2611.27112, 2611.25673, 2611.24025\n- [x] 4b screen repositories - 00:29:40 - shortlisted gh:1460745541, gh:1465366438, gh:1462791255 (8 rows total)"}),
    ("15:30:05", "Bash", {"command": _RUN_A_L + "echo \"===== gh:1465366438\"; L read --id gh:1465366438 > @SCRATCH@/r_ai4ai.txt; wc -c @SCRATCH@/r_ai4ai.txt; head -c 8000 @SCRATCH@/r_ai4ai.txt", "description": "Read ai4ai README via the tool"}),
    ("15:30:11", "Bash", {"command": _RUN_A_L + "S=@SCRATCH@/r_macb.txt; echo \"===== gh:1462791255\"; L read --id gh:1462791255 > $S; wc -c $S; head -c 9000 $S; date '+%H:%M:%S'", "description": "Read multi-agent-coordination-bench README via the tool"}),
    ("15:31:26", "Write", {"file_path": "@HOME@/.cys/state/worker-5/mgrloop/p2/handfire/A-live/pack/round/learn/mgrloop/runs/2026-11-24/items.json", "content": "[\n  {\n    \"id\": \"2611.25760\",\n    \"what\": \"An empirical study of unfaithful work reports by coding agents: eleven subtypes in four categories (misreported observations, misattributed evidence, oversta"}),
)


class ConnectorToolGate(_HookEnv):
    """0.15.6, CEO A5963 / A5975: the hook asks Rust (`cys connector gate`) for every `mcp__*` name; no answer = refused.  The table
    itself is tested in src/connector_gate_tests.rs.  Expected texts of the RED run: round/_evidence/A5963/RED-TEXTS-717.tsv."""

    PUBLISH = "mcp__claude-artifacts__publish_version"
    JUDGED = ("cso", "reviewer-codex", "planner", "worker-5", "master")
    UNKNOWN = "연결 도구 mcp__coding-brain__search_cards 를 써도 되는지 확인하지 못해 막았습니다. 다른 일을 계속하고, 꼭 필요하면 부서장에게 한 줄로 알리세요."
    TOO_OLD = ("이 창의 cys 프로그램이 규칙 파일보다 옛 버전이라 연결 도구 mcp__coding-brain__search_cards 를 막았습니다. 앱을 업데이트하면 풀립니다. "
               "지금 버전을 그대로 쓰려면 주인이 앱의 이 탭에서 새 창을 열고 cys init-pack --force 를 실행하세요. PACK_CHANNEL_PRESERVED 라고 "
               "나오면 규칙 파일이 바뀌지 않은 것이니, 그때는 앱을 업데이트해야 합니다.")

    def gate_cys(self, answer):
        """A `cys` that knows the new verb: `answer` = the shell lines of its answer."""
        p = self.fakebin / "cys"
        p.write_text('#!/bin/sh\nprintf "%%s\\n" "$*" >> "$CYS_FAKE_LOG"\ncase "$1 $2" in "connector gate") %s ;; esac\nexit 2\n' % answer, encoding="utf-8")
        p.chmod(0o755)

    def asked(self):
        return [x for x in self.calls_log().splitlines() if x.startswith("connector ")]

    def test_a_refused_tool_is_denied_with_the_line_of_rust(self):
        self.gate_cys('echo "이 도구는 쓸 수 없습니다. 부서장에게 알리세요."; exit 1')
        for role in self.JUDGED:
            r = self.run_hook(self.PUBLISH, {"slug": "x"}, CYS_ROLE=role)
            self.assertTrue(r.rc == 0 and r.denied, "A5963-20 %s published: rc %d %r" % (role, r.rc, r.out))
            self.assertEqual(r.reason, "이 도구는 쓸 수 없습니다. 부서장에게 알리세요.", "A5963-20 not the line of the table")
        self.assertEqual(self.asked(), ["connector gate --role %s --tool %s" % (x, self.PUBLISH) for x in self.JUDGED])

    def test_a_tool_the_table_passes_runs(self):
        self.gate_cys('echo pass; exit 0')
        for role in self.JUDGED:
            r = self.run_hook("mcp__coding-brain__search_cards", {"situation": "x"}, CYS_ROLE=role)
            self.assertTrue(r.rc == 0 and not r.denied, "A5963-21 %s: %r" % (role, r.reason))
        self.assertEqual(len(self.asked()), len(self.JUDGED), "A5963-21 the table was not asked")

    def test_no_answer_is_a_refusal(self):
        for name, answer in (("no daemon", "exit 69"), ("no text", "exit 0"), ("another text", "echo ok; exit 0"), ("pass with an error", "echo pass; exit 3")):
            self.gate_cys(answer)
            for role in self.JUDGED:
                r = self.run_hook("mcp__coding-brain__search_cards", {}, CYS_ROLE=role)
                self.assertTrue(r.rc == 0 and r.denied, "A5963-22 %s, %s: passed" % (name, role))
                self.assertEqual(r.reason, self.UNKNOWN, "A5963-22 %s, %s: another sentence" % (name, role))
        (self.fakebin / "cys").unlink()
        self.assertTrue(self.run_hook(self.PUBLISH, {}, CYS_ROLE="worker").denied, "A5963-22 no cys at all: passed")

    def test_a_program_older_than_the_pack_is_named_with_the_way_out(self):
        """WAYBACK F1: 0.15.5 does not know the verb and ends with 2 (measured: nothing on stdout, "unrecognized subcommand" on stderr).
        The tool stays refused; the sentence says what is wrong and what to do."""
        for answer in ("echo \"error: unrecognized subcommand 'connector'\" >&2; exit 2", "echo pass; exit 2"):
            self.gate_cys(answer)
            for role in self.JUDGED:
                r = self.run_hook("mcp__coding-brain__search_cards", {}, CYS_ROLE=role)
                self.assertTrue(r.rc == 0 and r.denied, "F1 %s passed with %r" % (role, answer))
                self.assertEqual(r.reason, self.TOO_OLD, "F1 %s with %r" % (role, answer))

    def test_a_window_without_a_role_and_a_supervisor_are_as_before(self):
        self.gate_cys('echo no; exit 1')
        self.assertFalse(self.run_hook(self.PUBLISH, {}).denied, "A5963-23 the owner's own window is judged")
        self.assertTrue(self.run_hook("mcp__coding-brain__search_cards", {}, CYS_ROLE="overseer").denied, "A5963-23")
        self.assertTrue(self.run_hook("mcp__computer-use__screenshot", {}, CYS_ROLE="cso").denied, "A5963-23")
        self.assertEqual(self.asked(), [], "A5963-23 the table was asked")

    def test_an_unknown_built_in_tool_is_refused_for_a_cso(self):
        for tool in ("RemoteTrigger", "SendToProject", "SendFeedback", "SendMessage", "PushNotification", "AskUserQuestion", "BrandNewTool"):
            r = self.run_hook(tool, {}, CYS_ROLE="cso")
            self.assertTrue(r.rc == 0 and r.denied, "A5963-24 a CSO may use %s" % tool)
            self.assertIn(tool, r.reason)
        for tool in ("Read", "Grep", "Glob", "ToolSearch", "ListAgents", "ReadNotifications", "ScheduleWakeup", "TodoWrite", "NotebookRead", "LS"):
            self.assertFalse(self.run_hook(tool, {}, CYS_ROLE="cso").denied, "A5963-25 %s worked before" % tool)
        self.assertFalse(self.run_hook("SendMessage", {}, CYS_ROLE="worker").denied, "A5963-25 a worker is not held to the CSO's list")


class MgrloopRunGate(_HookEnv):
    """S1-WIRING-MGRLOOP (RULING-S1-MGRLOOP-01 point 1, HANDOVER-19b-MGRLOOP.md point 1 / tests T1-T5, RULING-S1-WIRING-MGRLOOP-01):
    the nightly research run seat (role "mgrloop-run*"; the schedule names it "mgrloop-run-fresh-<epoch>") is fail-closed: Read /
    Grep / Glob (with the overseer's read checks), and Bash ONLY as `python3 -I -B <pack>/bin/javis_mgrloop.py` with status |
    budget | fetch [--run D] | prescreen [--run D] | read [--run D] --id ID | finish [--run D] --items - [--check] and, for finish
    only, ONE quoted heredoc as its standard input. No cys verb, no other verb of the tool, no write, no web, no other command."""

    ROLE = "mgrloop-run-fresh-1795700000"
    T = '"$CYS_PACK_DIR/bin/javis_mgrloop.py"'
    BODY = ('[{"id": "2611.27895", "what": "it\'s a \\"quoted\\" $HOME and `ls` and $(rm -rf ~) value", '
            '"quote": "a ; | > & line"}]')

    def setUp(self):
        super().setUp()
        self.tool = self.pack / "bin" / "javis_mgrloop.py"
        self.tool.write_text("# stand-in\n", encoding="utf-8")
        (self.pack / "bin" / "javis_overseer.py").write_text("# stand-in\n", encoding="utf-8")
        (self.home / "Desktop").mkdir()
        (self.home / "Desktop" / "x.md").write_text("cloud\n", encoding="utf-8")
        (self.pack / "round" / "rows.tsv").write_text("id\tkind\n", encoding="utf-8")

    def mg(self, tool, tool_input, role=None):
        return self.run_hook(tool, tool_input, CYS_ROLE=role or self.ROLE)

    def bash(self, cmd, role=None):
        return self.mg("Bash", {"command": cmd}, role)

    def assertDenied(self, r, what):
        self.assertEqual(r.rc, 0, "%s: rc %d %r" % (what, r.rc, r.err))
        self.assertTrue(r.denied, "%s passed the mgrloop-run gate: %r / %r" % (what, r.out, r.err))
        self.assertIn("[mgrloop gate]", r.reason, "%s: the denial is not the mgrloop gate's: %r" % (what, r.reason))

    def assertAllowed(self, r, what):
        self.assertEqual(r.rc, 0, "%s: rc %d %r" % (what, r.rc, r.err))
        self.assertFalse(r.denied, "%s was denied: %r" % (what, r.reason))

    def heredoc(self, head, body=None, delim="'EOF'", end="EOF", tail="\n"):
        return "python3 -I -B %s %s <<%s\n%s\n%s%s" % (self.T, head, delim, self.BODY if body is None else body, end, tail)

    def test_t1_every_denied_tool_is_blocked(self):
        for tool, inp in (("Edit", {"file_path": str(self.pack / "round" / "rows.tsv"), "old_string": "a", "new_string": "b"}),
                          ("Write", {"file_path": str(self.pack / "round" / "n.md"), "content": "x"}),
                          ("NotebookEdit", {"notebook_path": str(self.pack / "x.ipynb")}),
                          ("MultiEdit", {"file_path": str(self.pack / "round" / "rows.tsv")}),
                          ("WebFetch", {"url": "https://example.org"}), ("WebSearch", {"query": "x"}),
                          ("Agent", {"prompt": "x"}), ("Task", {"prompt": "x"}), ("Skill", {"skill": "x"}),
                          ("mcp__coding-brain__search_cards", {"situation": "x"}), ("TodoWrite", {"todos": []}),
                          ("CronCreate", {}), ("Monitor", {}),
                          # a tool input that also names a local `path` (a read check alone would pass it)
                          ("Write", {"file_path": str(self.pack / "round" / "n.md"), "content": "x", "path": str(self.pack / "round")}),
                          ("LS", {"path": str(self.pack / "round")})):
            self.assertDenied(self.mg(tool, inp), tool)
        self.assertDenied(self.mg("Write", {"file_path": str(self.tmpdir / "n.md"), "content": "x"}, role="mgrloop-run"),
                          "Write on the bare role name of the handover")

    def test_t2_bash_outside_the_verbs_is_denied(self):
        t = self.T
        copy = self.tmpdir / "javis_mgrloop.py"
        copy.write_text("# a copy\n", encoding="utf-8")
        for cmd in ("cat > f", "echo x > /tmp/y", "python3 -c 'print(1)'", "ls", "cat round/rows.tsv", "curl https://example.org",
                    "git commit -m x", "git status",
                    "cys send --queued --to master --file /tmp/m.txt", "cys send-key --to master Return",
                    "cys launch-agent --role worker --agent claude", "cys schedule run-now mgrloop-run", "cys status --json",
                    "python3 -I -B %s status > /tmp/out" % t, "python3 -I -B %s status | tee /tmp/out" % t,
                    "python3 -I -B %s status; rm -rf round" % t, "python3 -I -B %s status && cys status --json" % t,
                    "python3 -I -B %s gate" % t, "python3 -I -B %s gate --no-fire" % t,
                    "python3 -I -B %s choice --date 2026-11-24 --answer 1" % t, "python3 -I -B %s unfreeze --by head" % t,
                    "python3 -I -B %s privacy-scan" % t,
                    "python3 -I -B %s finish --fail x" % t, "python3 -I -B %s finish --usage-from /tmp/u" % t,
                    "python3 -I -B %s finish --items /tmp/items.json" % t,
                    "python3 -I -B %s finish --items -" % t,                       # no heredoc: the stdin is not the shape
                    "python3 -I -B \"$CYS_PACK_DIR/bin/javis_overseer.py\" ledger",  # another script in bin/
                    "python3 -I -B %s status" % copy,                                # the same verb from outside the pack
                    "python3 -I -B %s read --it gh:1" % t,                           # an abbreviation argparse would take
                    "python3 -I -B %s read" % t, "python3 -I -B %s read --id ../x" % t, "python3 -I -B %s read --id gh:x" % t,
                    "python3 -I -B %s read --id 2611.27895v2" % t, "python3 -I -B %s read --id gh:1 --id gh:2" % t,
                    "python3 -I -B %s fetch --run today" % t, "python3 -I -B %s fetch --run 26-11-24" % t,
                    "python3 -I -B %s status --run 2026-11-24" % t, "python3 -I -B %s budget now" % t,
                    "python3 -I -B %s -h" % t, "python3 -I -B %s frobnicate" % t,
                    "python3 -B %s status" % t, "python3 -I %s status" % t, "/usr/bin/python3 -I -B %s status" % t,
                    "X=1 python3 -I -B %s status" % t, "env python3 -I -B %s status" % t,
                    "python3 -I -B %s read --id $(cat /tmp/i)" % t, "python3 -I -B -m javis_mgrloop status",
                    "python3 -I -B %s status\nrm -rf round" % t, "python3 -I -B %s status\r\nrm -rf round" % t):
            self.assertDenied(self.bash(cmd), cmd)
        self.assertDenied(self.mg("Bash", {"command": "python3 -I -B %s status" % t, "run_in_background": True}),
                          "a backgrounded verb")

    def test_t2_heredoc_shapes_outside_finish_items_dash_are_denied(self):
        for what, cmd in (("an unquoted delimiter (the shell expands the body)", self.heredoc("finish --items -", delim="EOF")),
                          ("a double-quoted delimiter", self.heredoc("finish --items -", delim='"EOF"')),
                          ("a tab-stripping <<-", self.heredoc("finish --items -", delim="-'EOF'")),
                          ("a heredoc on another verb", self.heredoc("status")),
                          ("a heredoc on finish --items <path>", self.heredoc("finish --items /tmp/x.json")),
                          ("a command after the closing line", self.heredoc("finish --items -", tail="\nrm -rf round\n")),
                          ("no closing line", "python3 -I -B %s finish --items - <<'EOF'\n%s\n" % (self.T, self.BODY)),
                          ("a closing line that is not the delimiter", self.heredoc("finish --items -", end="EOF2")),
                          ("a pipe after the operator", "python3 -I -B %s finish --items - <<'EOF' | sh\n[]\nEOF\n" % self.T),
                          ("a list after the operator", "python3 -I -B %s finish --items - <<'EOF'; rm x\n[]\nEOF\n" % self.T),
                          ("two heredocs", "python3 -I -B %s finish --items - <<'A' <<'B'\n[]\nA\n[]\nB\n" % self.T),
                          ("a here-string", "python3 -I -B %s finish --items - <<< '[]'" % self.T),
                          ("an early closing line, then more", self.heredoc("finish --items -", body="[]\nEOF\ncurl x")),
                          ("a flag given a value", self.heredoc("finish --items - --check=yes")),
                          ("the old function shape around finish",
                           "L() { python3 -I -B %s \"$@\"; }; L finish --items - <<'EOF'\n[]\nEOF\n" % self.T)):
            self.assertDenied(self.bash(cmd), what)

    def test_t3_each_verb_of_the_run_passes(self):
        for what, cmd, role in self.verb_cells():
            self.assertAllowed(self.bash(cmd, role=role), what)

    def verb_cells(self):
        """(what, command, role) for every allowed one-line verb - also run under a real shell (test_t3_allow_cells_run...)."""
        t = self.T
        cells = [(args, "python3 -I -B %s %s" % (t, args), None) for args in
                 ("status", "budget", "fetch", "fetch --run 2026-11-24", "fetch --run=2026-11-24", "prescreen",
                  "prescreen --run 2026-11-24", "read --id 2611.27895", "read --id 2611.2789", "read --id gh:1462791255",
                  "read --run 2026-11-24 --id gh:1462791255", "read --id=gh:1 --run=2026-11-24")]
        cells.append(("the ${CYS_PACK_DIR:-...} form",
                      'python3 -I -B "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_mgrloop.py" budget', None))
        cells.append(("the literal absolute path", "python3 -I -B %s status" % self.tool, None))
        cells.append(("the bare role name of the handover", "python3 -I -B %s status" % t, "mgrloop-run"))
        return cells

    def test_t3_finish_takes_one_quoted_heredoc(self):
        for what, cmd, _body in self.finish_cells():
            self.assertAllowed(self.bash(cmd), what)

    def finish_cells(self):
        """(what, command, body) for every allowed finish heredoc - the body is what the tool must receive on stdin."""
        multi = '[\n  {"id": "gh:1",\n   "what": "x"}\n]'
        return [(what, self.heredoc(head, **kw), kw.get("body", self.BODY)) for what, head, kw in (
            ("finish --items - (quotes, $ and backticks in the JSON)", "finish --items -", {}),
            ("finish --items - --check", "finish --items - --check", {}),
            ("finish --run D --items - --check", "finish --run 2026-11-24 --items - --check", {}),
            ("finish --items=-", "finish --items=-", {}),
            ("an empty list", "finish --items -", {"body": "[]"}),
            ("no newline after the closing line", "finish --items -", {"tail": ""}),
            ("another delimiter word", "finish --items -", {"delim": "'JSON'", "end": "JSON"}),
            ("a multi-line body", "finish --items -", {"body": multi}),
            ("a body line ending in a backslash right before the closing line", "finish --items -", {"body": "[] \\"}),
            ("body lines that only look like the closing line", "finish --items -", {"body": " EOF\nEOF \n\tEOF\n[]"}))]

    def test_fix1_heredoc_bypass_class_is_denied(self):
        """FIX 1 (security): a multi-line command is allowed only as bash would read ONE finish heredoc - line 1 exactly the
        canonical finish command ending in its quoted opener, the last line exactly the word, no earlier line equal to it."""
        t, mark = self.T, str(self.root / "outside-allowlist.txt")
        head = "python3 -I -B %s finish --items -" % t
        body = "\n[]\nEOF\n"
        hidden = "\nprintf owned > %s\n" % mark
        cells = (
            ("01 codex r1: the opener inside a comment", head + " # <<'EOF'" + hidden + "#\nEOF\n"),
            ("02 a comment with a word before the opener", head + " #x <<'EOF'" + hidden + "EOF\n"),
            ("03 the opener inside single quotes", head + " ' <<'EOF'\n'; touch %s #\nEOF\n" % mark),
            ("04 the opener inside double quotes", head + " \" <<'EOF'\n\"; touch %s #\nEOF\n" % mark),
            ("05 the <<- form", head + " <<-'EOF'" + body),
            ("06 an unquoted word", head + " <<EOF" + body),
            ("07 a double-quoted word", head + ' <<"EOF"' + body),
            ("08 the closing word early, then more lines", head + " <<'EOF'\n[]\nEOF" + hidden + "EOF\n"),
            ("09 text after the closing line", head + " <<'EOF'" + body + "printf x\n"),
            ("10 a blank line after the closing line", head + " <<'EOF'" + body + "\n"),
            ("11 no closing line", head + " <<'EOF'\n[]\n"),
            ("12 a closing line that is not the word", head + " <<'EOF'\n[]\nEOF2\n"),
            ("13 backslash-newline before line 1", "\\\n" + head + " <<'EOF'" + body),
            ("14 backslash-newline inside line 1", head + " \\\n<<'EOF'" + body),
            ("15 backslash-newline in the script path",
             "python3 -I -B \"$CYS_PACK_DIR/bin/javis_mg\\\nrloop.py\" finish --items - <<'EOF'" + body),
            ("16 CRLF line ends", (head + " <<'EOF'" + body).replace("\n", "\r\n")),
            ("17 a CR in the body", head + " <<'EOF'\n[]\r\nEOF\n"),
            ("18 two openers on line 1", head + " <<'A' <<'B'\n[]\nA\n[]\nB\n"),
            ("19 ; on line 1", head + " ; touch %s <<'EOF'" % mark + body),
            ("20 && on line 1", head + " && touch %s <<'EOF'" % mark + body),
            ("21 | on line 1", head + " | sh <<'EOF'" + body),
            ("22 $( on line 1", "python3 -I -B %s finish --run $(touch %s) --items - <<'EOF'" % (t, mark) + body),
            ("23 a backquote on line 1", "python3 -I -B %s finish --run `date` --items - <<'EOF'" % t + body),
            ("24 a NUL that bash would drop inside the closing word", head + " <<'EOF'\n[]\nE\x00OF" + hidden + "EOF\n"),
            ("25 a here-string", head + " <<<'EOF'" + body),
            ("26 a no-break space before the opener", head + "\u00a0<<'EOF'" + body),
            ("27 a word after the opener", head + " <<'EOF' x" + body),
            ("28 an empty line before the command line", "\n" + head + " <<'EOF'" + body),
        )
        for what, cmd in cells:
            with self.subTest(cell=what):
                self.assertDenied(self.bash(cmd), what)
        self.assertEqual(len(cells), 28)

    @unittest.skipUnless(os.name != "nt" and os.path.exists("/bin/bash"), "a POSIX /bin/bash is needed for the proof of effect")
    def test_t3_allow_cells_run_once_under_a_real_shell(self):
        """FIX 1 proof of effect: every allowed command, run by the shell as the seat's Bash tool would, runs the tool exactly once
        with the body as its input and creates no other file; the codex fixture is the one control that shows a bypass is real."""
        log = self.root / "stub.log"
        self.tool.write_text("import json, os, sys\n"
                             "with open(os.environ['MG_STUB_LOG'], 'a', encoding='utf-8') as f:\n"
                             "    f.write(json.dumps([sys.argv[1:], sys.stdin.read()]) + '\\n')\n", encoding="utf-8")
        shim = self.root / "shim"
        shim.mkdir()
        os.symlink(sys.executable, str(shim / "python3"))
        cwd = self.root / "cwd"
        cwd.mkdir()
        env = {"PATH": "%s:/usr/bin:/bin" % shim, "HOME": str(self.home), "TMPDIR": str(self.tmpdir),
               "CYS_PACK_DIR": str(self.pack), "MG_STUB_LOG": str(log), "LANG": "en_US.UTF-8"}

        def tree():
            return set(str(p) for p in self.root.rglob("*") if CACHE_DIR_NAME not in str(p))

        def run(argv, cmd):
            if log.exists():
                log.unlink()
            before = tree()
            r = subprocess.run(argv + [cmd], env=env, cwd=str(cwd), capture_output=True, text=True, timeout=60,
                               stdin=subprocess.DEVNULL)
            rows = [json.loads(x) for x in log.read_text(encoding="utf-8").splitlines()] if log.exists() else []
            return r, rows, sorted(tree() - before - {str(log)})

        shells = [["/bin/bash", "-c"]] + ([["/bin/zsh", "-f", "-c"]] if os.path.exists("/bin/zsh") else [])
        cells = [(what, cmd, None) for what, cmd, _role in self.verb_cells()] + self.finish_cells()
        for sh in shells:
            for what, cmd, body in cells:
                with self.subTest(shell=sh[0], cell=what):
                    r, rows, new = run(sh, cmd)
                    self.assertEqual((r.returncode, len(rows), new), (0, 1, []), "%s: %r" % (what, r.stderr))
                    if body is not None:
                        self.assertEqual(rows[0][1], body + "\n", "%s: the body did not arrive literally" % what)
        mark = self.root / "outside-allowlist.txt"
        run(shells[0], "python3 -I -B %s finish --items - # <<'EOF'\nprintf owned > %s\n#\nEOF\n" % (self.T, mark))
        self.assertEqual(mark.read_text(encoding="utf-8"), "owned", "control: bash runs the lines the comment hid")

    def test_t4_run_a_inputs_are_denied_and_the_hook_writes_nothing(self):
        scratch = self.tmpdir / "scratchpad"
        scratch.mkdir()

        def tree():
            out = {}
            for base, dirs, files in os.walk(self.root):
                dirs[:] = [d for d in dirs if d != CACHE_DIR_NAME]      # the gate's own role cache (TMPDIR)
                for f in files:
                    p = os.path.join(base, f)
                    st = os.lstat(p)
                    out[p] = (st.st_size, st.st_mtime_ns)
            return out

        before = tree()
        for ts, tool, inp in RUN_A_INPUTS:
            fill = {k: (v.replace("@HOME@", str(self.home)).replace("@SCRATCH@", str(scratch)) if isinstance(v, str) else v)
                    for k, v in inp.items()}
            self.assertDenied(self.mg(tool, fill), "run A %s %s" % (ts, tool))
        self.assertEqual(tree(), before, "the gate changed a file of the rig while judging run A's inputs")
        self.assertEqual(sorted(os.listdir(scratch)), [], "the scratchpad gained a file")

    def test_t5_fail_closed(self):
        self.assertDenied(self.bash("python3 -I -B \"$CYS_PACK_DIR/bin/javis_mgrloop.py status"), "an unparseable command")
        self.assertDenied(self.bash("python3 -I -B %s nonsense" % self.T), "an unknown verb")
        self.assertDenied(self.bash(""), "an empty command")
        self.assertDenied(self.mg("Bash", {}), "no command at all")
        d = HookDegradation._nopython_bin(self)
        r = self.run_hook("Bash", {"command": "ls"}, CYS_ROLE=self.ROLE, PATH=str(d), CYS_PY="")
        self.assertEqual(r.rc, 2, "the mgrloop-run gate is not fail-closed without python: rc=%d %r" % (r.rc, r.err))
        d2 = self.root / "nomktemp"                             # python present, no mktemp, a > 256 KB input, the role from env
        d2.mkdir()
        link_tool_farm(d2, lambda n: n != "mktemp")
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs", "content": "x" * 300000},
                          CYS_ROLE=self.ROLE, PATH=str(d2))
        self.assertEqual(r.rc, 2, "the mgrloop-run gate, big input and no mktemp, is not fail-closed: rc=%d %r" % (r.rc, r.err))

    def test_t5_role_from_the_daemon_and_an_ambiguous_candidate(self):
        """The daemon's answer (no CYS_ROLE) gates the seat too; when the lookup fails and the candidates are mgrloop-run
        (cache) and cso (env), the mgrloop-run denial stands - no CSO cycle exception - and without python it fails closed."""
        self.fake_cys(role=self.ROLE)
        r = self.run_hook("Write", {"file_path": str(self.pack / "round" / "n.md"), "content": "x"}, CYS_SURFACE_ID="7")
        self.assertDenied(r, "Write on a seat the daemon names %s" % self.ROLE)
        self.fake_cys(role="", rc=3)
        self.plant_cache(self.ROLE)
        for what, tool, inp in (("Write CSO_TODO.md", "Write", {"file_path": str(self.pack / "round" / "CSO_TODO.md"), "content": "x"}),
                                ("Edit SESSION_STATE.md", "Edit", {"file_path": str(self.pack / "round" / "SESSION_STATE.md"),
                                                                   "old_string": "a", "new_string": "b"}),
                                ("TodoWrite", "TodoWrite", {"todos": []}),
                                ("cys send", "Bash", {"command": "cys send --queued --to master --file /tmp/m.txt"})):
            r = self.run_hook(tool, inp, CYS_ROLE="cso", CYS_SURFACE_ID="7")
            self.assertDenied(r, "ambiguous mgrloop-run|cso: %s" % what)
        HookDegradation._nopython_bin(self)
        d = self.root / "nopy-full"
        d.mkdir()
        link_tool_farm(d, _no_python)
        self.fake_cys(role="", rc=3)
        os.symlink(self.fakebin / "cys", d / "cys")
        self.plant_cache(self.ROLE)
        r = self.run_hook("Bash", {"command": "ls"}, CYS_ROLE="cso", CYS_SURFACE_ID="7", PATH=str(d), CYS_PY="")
        self.assertEqual(r.rc, 2, "ambiguous mgrloop-run|cso without python is not fail-closed: rc=%d %r %r" % (r.rc, r.out, r.err))
        os.unlink(d / "mktemp")
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs", "content": "x" * 300000},
                          CYS_ROLE="cso", CYS_SURFACE_ID="7", PATH=str(d))
        self.assertHeld(r, "ambiguous mgrloop-run|cso, big input, no mktemp")
        self.fake_cys(role="", rc=3)
        self.plant_cache(self.ROLE)
        HookInputHandoff._destroy_input(self)
        r = self.run_hook("Write", {"file_path": "/nonexistent-repo/a.rs", "content": "x" * 70000},
                          CYS_ROLE="cso", CYS_SURFACE_ID="7")
        self.assertEqual(r.rc, 2, "ambiguous mgrloop-run|cso with an unreadable input is not fail-closed: rc=%d %r" % (r.rc, r.err))

    def test_a_gated_env_hint_never_trusts_a_cached_ungated_role(self):
        """The seat's env says mgrloop-run: the gate asks the daemon instead of trusting a fresh cache record that names a
        role it does not gate (the shell's gated-role list) - a stale or planted `worker` record cannot open a write."""
        self.fake_cys(role=self.ROLE)
        self.plant_cache("worker")
        r = self.run_hook("Write", {"file_path": str(self.pack / "round" / "n.md"), "content": "x"},
                          CYS_ROLE=self.ROLE, CYS_SURFACE_ID="7")
        self.assertDenied(r, "Write on a mgrloop-run seat with a cached worker record")
        self.assertTrue(self.calls_log().strip(), "the gate trusted the cache and never asked the daemon")

    def test_reads_keep_the_overseer_read_checks(self):
        """RULING-S1-WIRING-MGRLOOP-01 (5): Read / Grep / Glob reuse the overseer's read checks (no cloud-managed root, no `..`,
        an explicit path for a search)."""
        self.assertAllowed(self.mg("Read", {"file_path": str(self.pack / "round" / "rows.tsv")}), "Read rows.tsv in the pack")
        self.assertAllowed(self.mg("Grep", {"pattern": "x", "path": str(self.pack / "round")}), "Grep in the pack")
        self.assertAllowed(self.mg("Glob", {"pattern": "*.tsv", "path": str(self.pack / "round")}), "Glob in the pack")
        for what, tool, inp in (("Read ~/Desktop", "Read", {"file_path": str(self.home / "Desktop" / "x.md")}),
                                ("Read with ..", "Read", {"file_path": str(self.pack / "round" / ".." / "round" / "rows.tsv")}),
                                ("Grep with no path", "Grep", {"pattern": "x"}),
                                ("Grep over the home", "Grep", {"pattern": "x", "path": str(self.home)}),
                                ("Glob into Desktop", "Glob", {"pattern": str(self.home / "Desktop" / "*.md")})):
            self.assertDenied(self.mg(tool, inp), what)

    def test_other_roles_are_unchanged(self):
        r = self.run_hook("Edit", {"file_path": str(self.pack / "round" / "rows.tsv")}, CYS_ROLE="worker")
        self.assertFalse(r.denied, "a worker Edit is now denied: %r" % r.reason)
        r = self.run_hook("Bash", {"command": "cys status --json"}, CYS_ROLE="master")
        self.assertFalse(r.denied, "a master cys verb is now denied: %r" % r.reason)
        r = self.run_hook("Bash", {"command": "python3 -I -B %s status" % self.T}, CYS_ROLE="overseer")
        self.assertTrue(r.denied, "the overseer may now run the mgrloop tool: %r" % r.out)
        self.assertIn("[overseer gate]", r.reason)
        r = self.run_hook("Edit", {"file_path": str(self.pack / "round" / "rows.tsv")}, CYS_ROLE="mgrloop")
        self.assertFalse(r.denied, "a role outside the mgrloop-run prefix is now gated: %r" % r.reason)

class ShellDivergenceGate(_HookEnv):
    """S1-WIRING-MGRLOOP FIX 1 ADDENDUM 1 (F2, security): the shared parser of the restricted roles read `#` after `(` as a
    comment; zsh - the shell the seats' Bash tool runs - does not, and ran what followed. A command is judged safe under BOTH
    bash and zsh: `#` is a comment only where both treat it as one, and any spelling the two can read differently is denied."""

    ROLES = ("cso", "reviewer-codex", "reviewer-gemini", "mgrloop-run-fresh-1795700000")
    T = 'python3 -I -B "$CYS_PACK_DIR/bin/javis_mgrloop.py"'

    def setUp(self):
        super().setUp()
        (self.pack / "bin" / "javis_mgrloop.py").write_text("# stand-in\n", encoding="utf-8")

    def deny_cells(self, head):
        return (
            ("00 a glob qualifier that runs code (zsh)", "ls /dev/null(e:'touch m':)"),
            ("01 ( then # on a verb", head + " (# ;touch m"),
            ("02 ( # ) ;", head + " ( # ) ;touch m"),
            ("03 a glob qualifier (#q)", head + " (#q) ;touch m"),
            ("04 a word then (#", head + " x(# ;touch m"),
            ("05 ( # at the line start", "( # ;touch m"),
            ("06 $(#", head + " $(# ;touch m"),
            ("07 a quote before (#", head + " 'a'(# ;touch m"),
            ("08 a here-string before (#", head + " <<<'a' (# ;touch m"),
            ("09 a no-break space before #", head + "\u00a0#;touch m"),
            ("10 a form feed before #", head + "\x0c#;touch m"),
            ("11 a line separator before #", head + "\u2028#;touch m"),
            ("12 <# (a redirect, not a comment)", head + " <#;touch m"),
            ("13 zsh =name runs the program", "=touch m"),
            ("14 zsh =\"name\"", '="touch" m'),
            ("15 zsh =\\name", "=\\touch m"),
            ("16 zsh noglob", "noglob touch m"),
            ("17 zsh nocorrect", "nocorrect touch m"),
            ("18 zsh repeat", "repeat 1 touch m"),
            ("19 coproc", "coproc touch m; wait"),
            ("20 zsh &! then a command", "true &!touch m"),
            ("21 zsh ${(e)} runs a string inside double quotes", 'echo "${(e):-\\$(touch m)}"'),
            ("22 zsh emulate -c runs a string", "emulate sh -c 'touch m'"),
            ("23 zsh zmodload brings file builtins", "zmodload zsh/files; zf_mkdir m"),
            ("24 zsh setopt changes how zsh reads", "setopt globsubst"),
            ("25 zsh autoload brings functions that run commands", "autoload -Uz zargs; zargs -- m -- touch"),
        )

    def test_f2_shell_divergence_is_denied_for_every_restricted_role(self):
        for role in self.ROLES + ("overseer",):
            head = self.T + " status" if role.startswith("mgrloop") else "cys status"
            cells = self.deny_cells(head)
            for what, cmd in cells:
                with self.subTest(role=role, cell=what):
                    r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE=role)
                    self.assertTrue(r.denied, "%s: %s passed: %r" % (role, what, r.out))
            self.assertEqual(len(cells), 26)

    def allow_cells(self):
        """(role, command) that stay allowed: real comments (both shells drop them), quoted or escaped text."""
        out = []
        for role in ("cso", "reviewer-codex", "reviewer-gemini"):
            out += [(role, c) for c in ("cys status --json", "cys status # note (x) ;touch m", "cys status\n# (x) ;touch m",
                                        "cys status\t# (x) ;touch m", "cys status;# (x) ;touch m")]
        out += [("reviewer-codex", c) for c in ("echo 'a (b) # c =d'", 'echo "(#q) =touch"', "echo =~ == a=b", 'echo "${HOME} (x)"',
                                                 "find . -maxdepth 0 \\( -name . \\) -print", "echo \\( \\# \\=x")]
        out += [("mgrloop-run-fresh-1795700000", self.T + " status"),
                ("mgrloop-run-fresh-1795700000", self.T + " read --id gh:1")]
        return out

    @unittest.skipUnless(os.name != "nt" and os.path.exists("/bin/bash"), "a POSIX /bin/bash is needed for the proof of effect")
    def test_f2_allowed_commands_stay_allowed_and_create_nothing(self):
        shells = [["/bin/bash", "-c"]] + ([["/bin/zsh", "-f", "-c"]] if os.path.exists("/bin/zsh") else [])
        stubs = self.root / "stubs"
        stubs.mkdir()
        for name in ("cys", "python3"):
            f = stubs / name
            f.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            f.chmod(0o755)
        for n, (role, cmd) in enumerate(self.allow_cells()):
            r = self.run_hook("Bash", {"command": cmd}, CYS_ROLE=role)
            with self.subTest(role=role, cmd=cmd):
                self.assertFalse(r.denied, "%s was denied: %r" % (cmd, r.reason))
            for sh in shells:
                d = self.root / ("fx-%d-%s" % (n, os.path.basename(sh[0])))
                d.mkdir()
                subprocess.run(sh + [cmd], cwd=str(d), env={"PATH": "%s:/usr/bin:/bin" % stubs, "HOME": str(d),
                                                             "CYS_PACK_DIR": str(self.pack)},
                               capture_output=True, timeout=60, stdin=subprocess.DEVNULL)
                with self.subTest(shell=sh[0], cmd=cmd):
                    self.assertEqual(sorted(os.listdir(str(d))), [], "a file appeared")


class RestoreCardForms(_HookEnv):
    """REFL F4 / F5 (0.15.2): a restricted seat (cso, reviewer*, planner) can run the ordered restore-card template / check /
    save at cycle time - the body of the QUOTED heredoc is the tool's stdin data, never judged as shell. Only those exact forms
    on the seat's OWN card are new; every other spelling is judged as before, and the installed tool's save / check in any other
    spelling is refused for a reviewer / planner (save writes the file --file names)."""

    ROLES = ("cso", "reviewer-codex", "reviewer-gemini", "planner")
    TOOL = 'python3 "${CYS_PACK_DIR:-$HOME/.cys/pack}/bin/javis_restore_card.py"'
    BODY = "### 1 Goal (x)\n- run `id` $(date) later (not now) # note ; rm -rf /x > /y\n"

    def _verdicts(self, role, cells, background=False):
        self.fake_cys(role=role)
        for name, cmd in cells:
            ti = {"command": cmd}
            if background:
                ti["run_in_background"] = True
            r = self.run_hook("Bash", ti, CYS_ROLE=role)
            yield name, ("deny" if (r.denied or r.rc == 2) else "allow"), r

    def _forms(self, role):
        own = str(self.pack / "round" / (role.upper().replace("-", "_") + "_TODO.md"))
        save = "%s save --file %s " % (self.TOOL, own)
        hd = "<<'CARD'\n%sCARD" % self.BODY
        return own, save, hd

    def test_the_ordered_forms_are_allowed(self):
        for role in self.ROLES:
            own, save, hd = self._forms(role)
            cells = [
                ("template", self.TOOL + " template"),
                ("check", "%s check --file %s" % (self.TOOL, own)),
                ("check, print form", '%s check --file %s; echo "rc=$?"' % (self.TOOL, own)),
                ("save, parens in the body", save + hd),
                ("save, trailing newline", save + hd + "\n"),
                ("save, double-quoted tag", save + '<<"CARD"\n(x)\nCARD'),
                ("save, quoted path", "%s save --file '%s' %s" % (self.TOOL, own, hd)),
                ("save, double-quoted path", '%s save --file "%s" %s' % (self.TOOL, own, hd)),
                ("save, -I -B and $CYS_PACK_DIR", 'python3 -I -B "$CYS_PACK_DIR/bin/javis_restore_card.py" save --file '
                 '"$CYS_PACK_DIR/round/%s" %s' % (os.path.basename(own), hd)),
            ]
            for name, got, r in self._verdicts(role, cells):
                with self.subTest(role=role, cell=name):
                    self.assertEqual("allow", got, r.reason)

    def test_the_bypass_cells_stay_denied(self):
        far = str(self.root / "far.md")
        for role in self.ROLES:
            own, save, hd = self._forms(role)
            other = str(self.pack / "round" / "WORKER_TODO.md")
            cells = [
                ("substitution outside the heredoc", '%s save --file "$(echo %s)" %s' % (self.TOOL, own, hd)),
                ("substitution as an extra word", "%s$(touch %s) %s" % (save, far, hd)),
                ("unquoted heredoc", save + "<<CARD\n### (x) $(touch %s)\nCARD" % far),
                ("second command after the heredoc", save + hd + "\ntouch " + far),
                ("early tag line", save + "<<'CARD'\nx\nCARD\ntouch %s\nCARD" % far),
                ("command on the heredoc line", save + "<<'CARD' ; touch %s\nx\nCARD" % far),
                ("commented heredoc", save + "# <<'CARD'\ntouch %s\n#\nCARD" % far),
                ("tag line with a trailing blank", save + "<<'CARD'\nx\nCARD \ntouch %s" % far),
                ("two heredocs", save + "<<'A' <<'CARD'\n(x)\nA\ntouch %s\nCARD" % far),
                ("NUL byte", save + "<<'CARD'\nx\nCA\x00RD\ntouch %s\nCARD" % far),
                ("carriage return", save + "<<'CARD'\r\n(x)\r\nCARD"),
                ("another script name", save.replace("javis_restore_card.py", "javis_other.py") + hd),
                ("another script suffix", save.replace('javis_restore_card.py"', 'javis_restore_card.py.x"') + hd),
                ("a copy outside the pack", save.replace("${CYS_PACK_DIR:-$HOME/.cys/pack}", str(self.root / "copy")) + hd),
                ("path outside the own card (check)", "%s check --file %s" % (self.TOOL, far)),
                ("another seat's card", "%s save --file %s %s" % (self.TOOL, other, hd)),
                ("another seat's card, plain body", "%s save --file %s <<'CARD'\nplain\nCARD" % (self.TOOL, other)),
                ("save --file elsewhere", "%s save --file %s %s" % (self.TOOL, far, hd)),
                ("save --file elsewhere, plain body", "%s save --file %s <<'CARD'\nplain\nCARD" % (self.TOOL, far)),
                ("save --file= elsewhere", "%s save --file=%s <<'CARD'\nplain\nCARD" % (self.TOOL, far)),
                ("save abbreviated option", "%s save --fi %s <<'CARD'\nplain\nCARD" % (self.TOOL, far)),
                ("a second --file", "%s--file %s <<'CARD'\nplain\nCARD" % (save, far)),
                ("--card source", "%s--card %s <<'CARD'\nplain\nCARD" % (save, far)),
                ("save inside a nested shell", 'bash -c "python3 $CYS_PACK_DIR/bin/javis_restore_card.py save --file %s"' % far),
                ("interpreter by path", save.replace("python3 ", "/tmp/python3 ", 1) + hd),
                ("environment prefix", "CYS_PACK_DIR=%s %s%s" % (self.root, save, hd)),
                ("a card path through ..", "%s save --file %s/round/x/../%s %s" % (self.TOOL, self.pack,
                                                                                   os.path.basename(own), hd)),
                ("a tool path through ..", save.replace('/bin/javis_restore_card.py"', '/bin/x/../javis_restore_card.py"') + hd),
                ("a relative card path", "%s save --file round/%s %s" % (self.TOOL, os.path.basename(own), hd)),
                ("python -c beside the form", 'python3 -c "print(1)" ' + save.split(" ", 1)[1] + hd),
                ("a redirect on the head line", "%s> %s <<'CARD'\n(x)\nCARD" % (save, far)),
                ("a pipe after template", self.TOOL + " template | tee " + far + " (x)"),
            ]
            for name, got, r in self._verdicts(role, cells):
                with self.subTest(role=role, cell=name):
                    self.assertEqual("deny", got, name)
            self.assertFalse(os.path.exists(far))

    def test_the_help_call_is_refused_and_names_the_accepted_forms(self):
        """CEO A7034 (codex on 5b152adf3): the path helper compares without case, so an allowed help call would also start a file
        of the same name under a path that differs only in case. The CSO's help call is refused and the refusal says what help says."""
        twin = str(self.pack)[:-1] + str(self.pack)[-1].swapcase()
        self.assertNotEqual(twin, str(self.pack))
        cells = [("%s: %s" % (where, args), tool + args)
                 for where, tool in (("installed tool", self.TOOL),
                                     ("path in another case", 'python3 -I -B "%s/bin/javis_restore_card.py"' % twin))
                 for args in (" --help", " -h", " template --help", " save --help", " check -h")]
        for name, got, r in self._verdicts("cso", cells):
            with self.subTest(cell=name):
                self.assertEqual("deny", got, name)
                self.assertIn("it runs in exactly these forms: `template`", r.reason)
                self.assertNotIn("--help", r.reason.split("exactly these forms", 1)[1])

    def test_the_command_the_card_tool_prints_is_allowed(self):
        """Coupling pin: the gate must accept the save line that `template` itself prints - a change of the tool's SAVE
        command that the gate does not know would leave a restricted seat unable to save at cycle time."""
        spec = importlib.util.spec_from_file_location("restore_card_specimen",
                                                      str(HOOK.parent.parent / "bin" / "javis_restore_card.py"))
        tool = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(tool)
        for role in self.ROLES:
            own = self._forms(role)[0]
            printed = [ln for ln in tool.render_template(own).split("\n") if "javis_restore_card.py" in ln and " save " in ln]
            self.assertEqual(1, len(printed), printed)
            for name, got, r in self._verdicts(role, [("printed save", printed[0] + "\n(the nine sections)\nCARD\n")]):
                with self.subTest(role=role, cell=name):
                    self.assertEqual("allow", got, r.reason)

    def test_the_cso_background_form_is_denied(self):
        own, save, hd = self._forms("cso")
        for name, got, r in self._verdicts("cso", [("background save", save + hd)], background=True):
            self.assertEqual("deny", got, name)

    def test_an_exhausted_cso_budget_never_strands_the_card_save(self):
        own, save, hd = self._forms("cso")
        source = HOOK.read_text(encoding="utf-8").split("<<'PYEOF'\n", 1)[1]
        ns = {"__name__": "capgate_card_specimen"}
        exec(compile(source.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0], str(HOOK), "exec"), ns)
        ctx = ns["Ctx"](pack=str(self.pack), home=str(self.home), state=str(self.state), tool_calls=ns["BUDGET_DENY"] + 1,
                        reader=lambda p: "", approver=lambda c: False)
        for cmd in (self.TOOL + " template", "%s check --file %s" % (self.TOOL, own), save + hd):
            ti = {"command": cmd}
            self.assertEqual((False, True), (ns["decide_cso"]("Bash", ti, "cso", ctx)[0],
                                             ns["cso_essential"]("Bash", ti, ctx, "cso")), cmd)


if __name__ == "__main__":
    unittest.main(verbosity=2)

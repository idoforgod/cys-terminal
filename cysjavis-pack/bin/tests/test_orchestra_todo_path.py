#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_orchestra_todo_path.py — 위임 티켓의 todo 경로·생존 게이트가 **수신 좌석**에 묶이는가 + 장부 id 배선 회귀
(0.14.30 A4 #10 · PREP #10 · 0.14.56 #6).

## 무엇을 막는가 — 두 형식(CEO ruling 2026-10-28 22:40 `ebe8081218a26eb5` §1)
(N) **헌장이 부르는 형식(`--surface` 없음)은 0.14.55(9da2418d) 그대로다.** 열 개 레인의 헌장이 이 형식으로
    부른다. 이 경로가 rc 1 로 답하면 헌장을 그대로 따른 좌석이 막히고 위임 자체가 멈춘다 — 그래서 티켓의 todo 세
    줄(발부자 절대경로 · 선언 지시 · 선언 한 줄)과 생존 게이트(그 역할의 산 좌석 아무나)를 **바이트 그대로** 둔다.
    남는 결함(번호 붙은 워커·일회용 좌석이 `--to worker` 티켓을 받으면 `WORKER_TODO.md` 를 가리킨다)은 기록된
    잔여이고, 헌장 줄이 바뀌기 전까지 그 좌석들에는 `--surface` 를 명시해 보낸다(CEO 임시 완화).
(A) **`--surface N` 형식은 수신 좌석이 자기 todo 를 산출한다**(0.14.56 #6-a): 티켓은 파일을 이름 붙이지 않고
    수신 좌석이 `cys todo-path`·`--emit-decl` 로 자기 경로·선언을 받는다. S14 불변식(경로와 선언 scope 는
    **같은 바인딩**)은 수신 좌석의 한 생산자가 둘 다 만드는 더 강한 형태로 유지된다.
(W) **`--surface` 형식의 우회 줄**(CEO 조건 ⒝): codex 셸은 CYS_* 를 지워 `cys todo-path` 가
    `CYS_SURFACE_ID 없음` 으로 거부된다. 티켓은 그 거부를 **이름으로** 말하고 읽기 전용 우회를 싣는다 —
    역할은 발부 시점에 이 데몬의 **그 surface 행**에서 읽은 값이다(추측 0). 역할을 읽지 못했으면(이 데몬에
    없는 surface · 생존 게이트 생략 · 형식 밖 역할) 우회를 싣지 않고 "master 에 보고" 를 이름 붙여 말한다.
(B) **플레이스홀더 방치**: E1·P3 블록의 `<id>`·`<task-id>` 를 워커가 치환하지 않으면 done 게이트가
    대상 불일치로 거부한다. 발부자가 아는 값은 발부 시점에 박고(--task-id), 모르면 stderr 로 고지한다.
(C) **수신 surface 를 잰 생존 게이트**(0.14.56 #6-b · `--surface` 형식에서만): 그 행을 `live_roles` 와 같은
    술어로 잰다 — 단 수신자가 발부자 데몬에 있다고 레인으로 밝힌 `<lane>/surface:N` 일 때만이다(PKG-3A M2 · X 절).
    맨 번호·다른 레인·발부자 레인 미상은 거부하지 않고 'liveness UNVERIFIED' 를 stderr 와 티켓 머리에 적는다.

## 이 파일이 못박는 것
  N1 골든 픽스처 두 개(fixtures/task-prompt-noflag-{worker,worker-2}.txt · 9da2418d 코드가 만든 바이트)의 sha256 이
     핀과 같다(누가 픽스처를 새 코드로 재생성하면 여기서 붉어진다).
  N2 `--surface` 없는 티켓이 그 골든과 **바이트 동일**(고정 입력: 팩 /nonexistent-golden/pack-dept-dept-G ·
     날짜 2026-10-28 · FALLBACK_RULES). 의도한 티켓 변경은 두 골든을 새 코드로 재생성하고 커밋에 그렇게 적는다.
  N3 양성 대조(같은 실행): 골든의 1바이트를 뒤집으면 비교기가 그 오프셋을 정확히 짚는다(처음·가운데·끝).
  N4 Control Center 일회용 좌석 경로(`--to worker --no-survival-gate`, `--surface` 없음)도 0.14.55 형식이다
     (발부자 절대경로 + 선언 한 줄 · `cys todo-path` 없음) — 기록된 잔여 결함이 여기 산다.
  A1 `--surface` 형식의 todo 두 줄이 `cys todo-path` 를 지시하고 `_TODO.md`·`${CYS_PACK_DIR`·발부자 팩 경로를
     싣지 않는다(worker · worker-2 · reviewer-gemini · worker-fresh-<epoch>).
  A2 그 두 줄은 수신자 역할과 무관하게 바이트 동일 — 발부자가 수신자별 파일을 고르지 않는다.
  A3 `--surface` 형식에 발부자 선언 없음 · 선언은 `cys todo-path --emit-decl` · 위치·은퇴 계약 유지.
  A4 역할을 읽지 못한 `--surface` 티켓에는 발부자 팩 이름(부서 팩 · G4 밖 이름)이 새지 않는다.
  A6 (pane 안일 때만) 생산자 `cys todo-path --role` 이 두 워커에 서로 다른 파일을 낸다. pane 밖은 정직하게 skip.
  W1 이 데몬의 산 surface 로 보낸 티켓의 우회 줄: `CYS_SURFACE_ID 없음` 을 이름으로 말하고
     `CYS_PACK_DIR=<발부자 팩> cys todo-path --role <그 행의 역할>`·`--emit-decl` 을 싣는다.
  W2 이 데몬에 없는 surface → 우회 명령 없음 · "역할을 읽지 못했다 … master 에 보고" 를 이름으로.
  W3 `--surface` + `--no-survival-gate` → 역할을 읽지 않았으므로 W2 와 같다(추측 0).
  W4 행의 역할이 형식 밖(kebab 아님) → 명령에 보간하지 않고 W2 와 같다.
  B1 --task-id 지정 시 E1 set-status·증거 경로·probe --task 가 실 id 로 치환되고 플레이스홀더 0.
  B2 --task-id 미지정 시 티켓이 **byte-동일**(하위호환)이고 stderr 에 고지 1줄.
  B3 부적격 id(공백·경로 문자)는 exit 2 로 거부(문자열이 명령문에 그대로 보간되므로 위생 필수).
  C1 --surface 의 행이 죽었으면 같은 역할의 다른 산 좌석이 있어도 거부(exit 1) — 역할이 아니라 그 행을 잰다.
  C2 --surface 의 행이 살아 있으면 역할이 `worker` 가 아니어도(역할 `worker` 부재) 발부한다.
  C3 ★`--surface` 없이 역할 `worker` 의 산 좌석이 둘이어도 **발부한다**(exit 0 · 0.14.55 게이트 · CEO ⒞ 의
     실패 방향: 헌장 경로는 rc 1 로 답하지 않는다).
  C4 역할의 산 좌석이 하나면 발부(exit 0).
  C5 맨 번호 surface 는 거부하지 않고 'liveness UNVERIFIED (…)' 를 stderr 와 티켓 머리에 함께 싣는다 ·
     C5c 발부자 레인을 밝힌 surface 가 이 데몬에 없으면 거부(PKG-3A M2).
  X1-X7 (PKG-3A M2) 한 번호가 두 데몬에 있어도 맨 번호는 판정하지 않는다 · 다른 레인·발부자 레인 미상도 같다 ·
     발부자 레인을 밝힌 행만 판정(죽음 → 거부 · 삶 → 역할 우회) · 레인 토큰 위생 · --help 의 새 형식.
  C6 idle 경고는 --surface 의 그 행을 읽는다(같은 역할의 다른 행이 아니다).
  C7 --no-survival-gate 는 status 를 부르지 않는다(종전 그대로).
  C8 --surface 값 위생(N 또는 surface:N 만) — 위반 exit 2.
  C9 CLI 가 --surface 를 받는다.
  C10 live_roles 술어는 cmd_check·self-test 용으로 종전 그대로.

실행(CI 동형): CYS_PACK_DIR="$(mktemp -d)" python3 bin/tests/test_orchestra_todo_path.py
출력: PASS/FAIL 행 · 실패 시 exit 1 · 전부 통과 시 종료 토큰 ORCHESTRA-TODO-PATH-OK.
"""
import contextlib
import hashlib
import io
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
import types
from unittest import mock

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(SELF)
ORCH = os.path.join(BIN, "javis_orchestra.py")
PY = sys.executable or "python3"
sys.path.insert(0, BIN)

import javis_orchestra as orch  # noqa: E402 — 순수 함수·명령 함수 직접 핀

fails = []
checked = [0]


def check(name, cond, detail=""):
    checked[0] += 1
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" — " + detail) if detail else ""))
    if not cond:
        fails.append(name)


def ticket(to_role, **kw):
    try:
        return orch.build_task_ticket("T", "S", "C", to_role, rules=orch.FALLBACK_RULES, **kw)
    except Exception as e:                  # noqa: BLE001 — 한 칸의 예외가 뒤 칸을 지우지 않게 그 칸의 실패로 남긴다
        return "<build_task_ticket raised %s: %s>" % (type(e).__name__, str(e)[:80])


def todo_block(t):
    """`todo 영속:` 줄부터 `보고 채널:` 직전까지 — 티켓의 todo 지시 전체."""
    lines = t.splitlines()
    starts = [i for i, ln in enumerate(lines) if ln.startswith("todo 영속:")]
    ends = [i for i, ln in enumerate(lines) if ln.startswith("Reporting channel:")]
    if len(starts) != 1 or len(ends) != 1 or ends[0] <= starts[0]:
        return None
    return "\n".join(lines[starts[0]:ends[0]])


@contextlib.contextmanager
def pack_env(value):
    old = os.environ.get("CYS_PACK_DIR")
    os.environ["CYS_PACK_DIR"] = value
    try:
        yield
    finally:
        if old is None:
            os.environ.pop("CYS_PACK_DIR", None)
        else:
            os.environ["CYS_PACK_DIR"] = old


# ── N. `--surface` 없는 형식 = 0.14.55(9da2418d) 바이트 그대로 (CEO ruling ebe8081218a26eb5 §1 ⒜) ─────
GOLDEN_PACK = "/nonexistent-golden/pack-dept-dept-G"
GOLDEN = {"worker": ("task-prompt-noflag-worker.txt",
                     "fa0f875eb2ae6ec3ca32018f2843fbe13d0ac8afd6f8cd3217b31be2752ecd8a"),
          "worker-2": ("task-prompt-noflag-worker-2.txt",
                       "dd25356bd074a8c86e89ff6ec96e4d26493049549f612066a4c875278791491a")}
NEW_GOLDEN = {"worker": "task-prompt-noflag-en-worker.txt", "worker-2": "task-prompt-noflag-en-worker-2.txt"}
_real_strftime = time.strftime


def _fixed_date(fmt, *a):
    return "2026-10-28" if fmt == "%Y-%m-%d" else _real_strftime(fmt, *a)


def signed_task_header(text):
    return bool(re.match(r"^\[Task delegation [0-9a-f]{8} — includes the four absolute-emphasis rules · work management anchor\]\n", text))


def expected_signed_task(body, role="worker", surface="", recipient_role=""):
    header = "[Task delegation %s — includes the four absolute-emphasis rules · work management anchor]"
    payload = "\0".join((header, role, surface, recipient_role, body)).encode("utf-8")
    return (header % hashlib.sha256(payload).hexdigest()[:8]) + "\n" + body


def golden_mismatch(actual, expected):
    """첫 불일치 바이트 오프셋 — 같으면 None. 길이만 다르면 짧은 쪽 길이."""
    if actual == expected:
        return None
    for i in range(min(len(actual), len(expected))):
        if actual[i] != expected[i]:
            return i
    return min(len(actual), len(expected))


if os.sep != "/":
    print("SKIP N1-N3 골든 — 픽스처는 POSIX 경로 결합의 바이트다(이 플랫폼 os.sep=%r) · 측정 불능(통과 아님)" % os.sep)
else:
    with pack_env(GOLDEN_PACK), mock.patch("time.strftime", side_effect=_fixed_date):
        for role, (fname, pin) in GOLDEN.items():
            with open(os.path.join(SELF, "fixtures", fname), "rb") as f:
                exp = f.read()
            got_sha = hashlib.sha256(exp).hexdigest()
            check("N1 골든 픽스처 고정(%s · sha256 핀)" % role, got_sha == pin, got_sha)
            cur = orch.build_task_ticket("T-PIN", "S-PIN", "C-PIN", role,
                                         rules=orch.FALLBACK_RULES).encode("utf-8")
            # U9 영문 골든(새 이름 · 구 픽스처는 이력으로 남는다): 헤더·라벨·보고·증거 줄은 영문, todo 세 줄은 구 바이트 그대로.
            with open(os.path.join(SELF, "fixtures", NEW_GOLDEN[role]), "rb") as f:
                new_exp = f.read()
            # The historical English fixture pins the body; derive its current signature independently.
            expected = expected_signed_task(new_exp.decode("utf-8").partition("\n")[2], role).encode("utf-8")
            off = golden_mismatch(cur, expected)
            check("N2 signed English ticket keeps the golden body (%s)" % role,
                  off is None, "offset=%s header=%r" % (off, cur.splitlines()[0]))
            for pos in (0, len(exp) // 2, len(exp) - 1):
                bad = bytearray(exp)
                bad[pos] ^= 0x01
                check("N3 양성 대조 — 1바이트 뒤집기(@%d)를 비교기가 그 오프셋으로 거부(%s)" % (pos, role),
                      golden_mismatch(bytes(bad), exp) == pos)
            #   길이 차 1바이트도 거부해야 한다 — 뒤집기 셋만으로는 끝 공백을 지우는 비교기(strip)가 살아남았다(M6c-8 실측).
            check("N3 양성 대조 — 끝에 1바이트 덧붙임을 비교기가 거부(%s)" % role,
                  golden_mismatch(exp + b"\n", exp) == len(exp))
            check("N3 양성 대조 — 마지막 1바이트 제거를 비교기가 거부(%s)" % role,
                  golden_mismatch(exp[:-1], exp) == len(exp) - 1)

env = dict(os.environ)
env["CYS_PACK_DIR"] = env.get("CYS_PACK_DIR") or "/tmp"
# ★0.15.0 T7b (RULINGS I1 · Q4 — REWRITE, old expectation kept): `task-prompt` now asks the assignment gate
#   (`cys repair gate --lane … --json`) before it builds a ticket, and holds an ordinary ticket when that read cannot
#   run (no `cys` in this test's PATH). This file measures the survival gate and the todo path, not the assignment
#   gate (tests/test_task_prompt_gate.py does), so the subprocess runs get a fake `cys` that answers the gate OPEN and
#   the in-process runs replace `_ticket_gate` by the open answer; every expectation below is unchanged (rc 0 · ticket).
import tempfile  # noqa: E402
_gate_stub = tempfile.mkdtemp(prefix="orch-gate-stub-")
with open(os.path.join(_gate_stub, "gate.py"), "w", encoding="utf-8") as _f:
    _f.write("import json, sys\nif sys.argv[1:3] == ['repair', 'gate']:\n"
             "    print(json.dumps({'verdict': 'open', 'cause': None, 'conflict_summary': None})); sys.exit(0)\n"
             "sys.exit(3)\n")
if os.name == "nt":
    with open(os.path.join(_gate_stub, "cys.cmd"), "w", encoding="utf-8") as _f:
        _f.write('@"%s" "%s" %%*\r\n' % (sys.executable, os.path.join(_gate_stub, "gate.py")))
else:
    with open(os.path.join(_gate_stub, "cys"), "w", encoding="utf-8") as _f:
        _f.write("#!/bin/sh\nexec %s %s \"$@\"\n" % (sys.executable, os.path.join(_gate_stub, "gate.py")))
    os.chmod(os.path.join(_gate_stub, "cys"), 0o755)
env["PATH"] = _gate_stub + os.pathsep + env.get("PATH", "")
r_cc = subprocess.run([PY, ORCH, "task-prompt", "--task", "T", "--scope", "S", "--success", "C",
                       "--to", "worker", "--no-survival-gate", "--output-format", "F"],
                      capture_output=True, text=True, encoding="utf-8", env=env, timeout=60)
cc_path = os.path.join(os.path.abspath(env["CYS_PACK_DIR"]), "round", "WORKER_TODO.md")
check("N4 Control Center 일회용 좌석 경로(`--surface` 없음) = 0.14.55 형식(발부자 절대경로 + 선언 · cys todo-path 없음)",
      r_cc.returncode == 0 and ('"%s"' % cc_path) in r_cc.stdout
      and "<!-- javis:todo v1 owner=worker scope=" in r_cc.stdout and "`cys todo-path`" not in r_cc.stdout,
      "rc=%s path=%s" % (r_cc.returncode, cc_path))

# ── A. `--surface` 형식: todo 경로·선언은 수신 좌석이 산출한다 ─────────────────────────────
FRESH = "worker-fresh-1793190000"           # schedule.rs 가 만드는 일회용 좌석 역할 꼴
issuer_pack = os.path.abspath(orch.pack_dir())


def todo_main(t):
    """`--surface` 형식의 todo 두 줄(`todo 영속:`·`todo 선언:`) — 우회 줄은 뺀다."""
    return "\n".join(ln for ln in (todo_block(t) or "").splitlines()
                     if ln.startswith("todo 영속:") or ln.startswith("todo 선언:"))


mains = {}
for role in ("worker", "worker-2", "reviewer-gemini", FRESH):
    t = ticket(role, recipient={"surface": 7, "role": role})
    b = todo_block(t)
    mains[role] = todo_main(t)
    check("A1 todo 블록 존재(%s)" % role, b is not None, repr(t[-600:]))
    m = mains[role]
    check("A1 수신 좌석 산출 지시 `cys todo-path`(%s)" % role, "`cys todo-path`" in m, m[:200])
    check("A1 발부자가 고른 todo 파일 없음(%s)" % role, "_TODO.md" not in (b or ""), (b or "")[:200])
    check("A1 todo 두 줄에 발부자 팩 경로 없음(%s)" % role, issuer_pack not in m, issuer_pack)
    check("A1 늦은 셸 전개 없음(%s)" % role, "${CYS_PACK_DIR" not in (b or ""))

check("A2 todo 두 줄이 수신자 역할과 무관하게 바이트 동일(발부자가 수신자별 파일을 고르지 않는다)",
      mains["worker"] != "" and mains["worker"] == mains["worker-2"] == mains[FRESH] == mains["reviewer-gemini"],
      "worker=%r worker-2=%r" % (mains["worker"][:120], mains["worker-2"][:120]))

t0 = ticket("worker", recipient={"surface": 7, "role": "worker"})
check("A3 발부자 선언 없음(`<!-- javis:todo` 0)", "<!-- javis:todo" not in t0)
check("A3 발부자 scope 없음(`scope=` 0)", "scope=" not in t0)
check("A3 선언은 수신 좌석 생성기로(`cys todo-path --emit-decl`)", "cys todo-path --emit-decl" in t0)
check("A3 위치 계약 유지(첫 체크박스보다 위)", "첫 체크박스보다 위" in t0)
check("A3 은퇴 계약 유지(status=retired)", "status=retired" in t0)

for pk in ("/tmp/pack-dept-dept-9", "/tmp/자비스"):
    with pack_env(pk):
        tk = ticket("worker", recipient={"surface": 7, "role": None, "why": "test"})
    leaf = os.path.basename(pk)
    check("A4 역할을 읽지 못한 --surface 티켓에 발부자 팩 이름이 새지 않음(%s)" % leaf,
          leaf not in tk and pk not in tk)

# A6 — 생산자(데몬 `cys todo-path`)가 두 워커를 가른다 · pane 밖·cys 부재는 측정 불능(통과 아님)
cys = shutil.which("cys")
if cys and os.environ.get("CYS_SURFACE_ID"):
    got = {}
    for role in ("worker", "worker-2"):
        r = subprocess.run([cys, "todo-path", "--role", role], capture_output=True,
                           text=True, encoding="utf-8", timeout=30)
        got[role] = os.path.basename(r.stdout.strip()) if r.returncode == 0 else None
    check("A6 생산자 todo-path 가 두 워커에 서로 다른 파일(WORKER_TODO.md ≠ WORKER_2_TODO.md)",
          got == {"worker": "WORKER_TODO.md", "worker-2": "WORKER_2_TODO.md"}, repr(got))
else:
    print("SKIP A6 cys 부재 또는 pane 밖 실행 — 측정 불능(통과 아님)")

# ── B. --task-id 배선 ──────────────────────────────────────────────────────────
t_id = ticket("worker", probes=["submit"], task_id="t-abc.1")
t_no = ticket("worker", probes=["submit"])
check("B1a E1 set-status 가 실 id 로 치환", "set-status t-abc.1 done" in t_id)
check("B1b 증거 경로가 실 id 로 치환", "_round/evidence/t-abc.1/" in t_id)
check("B1c probe --task 가 실 id 로 치환", "--task t-abc.1" in t_id)
check("B1d 플레이스홀더 0(치환 누락 시 done 게이트가 거부한다)",
      "<id>" not in t_id and "<task-id>" not in t_id)
check("B2a 미지정 티켓은 종전 플레이스홀더 유지(하위호환)",
      "set-status <id> done" in t_no and "<task-id>" in t_no)
check("B2b task_id=None 은 기본값과 byte-동일",
      ticket("worker", probes=["submit"], task_id=None) == t_no)

r_no = subprocess.run([PY, ORCH, "task-prompt", "--task", "T", "--scope", "S",
                       "--to", "worker", "--no-survival-gate"],
                      capture_output=True, text=True, encoding="utf-8", env=env, timeout=60)
check("B2c 미지정 시 stderr 고지 1줄(stdout 무오염)",
      r_no.returncode == 0 and "task id 미지정" in r_no.stderr
      and "task id 미지정" not in r_no.stdout, repr(r_no.stderr[:120]))
r_id = subprocess.run([PY, ORCH, "task-prompt", "--task", "T", "--scope", "S",
                       "--to", "worker", "--no-survival-gate", "--task-id", "t-1"],
                      capture_output=True, text=True, encoding="utf-8", env=env, timeout=60)
check("B2d 지정 시 고지 없음", r_id.returncode == 0 and "task id 미지정" not in r_id.stderr,
      repr(r_id.stderr[:120]))
r_bad = subprocess.run([PY, ORCH, "task-prompt", "--task", "T", "--scope", "S",
                        "--to", "worker", "--no-survival-gate", "--task-id", "../etc/passwd"],
                       capture_output=True, text=True, encoding="utf-8", env=env, timeout=60)
check("B3 부적격 id 거부(exit 2 · 명령문 보간 위생)",
      r_bad.returncode == 2 and "--task-id" in r_bad.stderr, "rc=%s" % r_bad.returncode)

# ── C. 생존 게이트는 수신 surface 를 잰다 ───────────────────────────────────────

def row(sid, role, alive=True, idle=0, exited=False, status_age=None):
    st = {"state": "working", "age_secs": status_age} if status_age is not None else {}
    return {"surface_id": sid, "surface_ref": "surface:%d" % sid, "role": role,
            "agent_alive": alive, "exited": exited, "idle_secs": idle, "status": st}


def run_tp(rows, to="worker", surface=None, no_gate=False):
    """cmd_task_prompt 를 가짜 status 로 프로세스 안에서 돌린다 → (rc, stdout, stderr, status 호출 수)."""
    calls = [0]

    def fake_status():
        calls[0] += 1
        if rows is None:
            raise AssertionError("status must not be read under --no-survival-gate")
        return {"surfaces": rows}

    args = types.SimpleNamespace(task="T", scope="S", success="C", to=to, surface=surface,
                                 no_survival_gate=no_gate)
    real = orch.cys_status
    orch.cys_status = fake_status
    # ★0.15.0 T7b (REWRITE — before T7b `cmd_task_prompt` had no assignment gate): the gate answers OPEN here
    real_gate = orch._ticket_gate
    orch._ticket_gate = lambda prefix, a, lane: (None, [])
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = orch.cmd_task_prompt(args)
    except Exception as e:                  # noqa: BLE001 — 한 칸의 예외가 뒤 칸을 지우지 않게 그 칸의 실패로 남긴다
        rc = "EXC:%s:%s" % (type(e).__name__, str(e)[:80])
    finally:
        orch.cys_status = real
        orch._ticket_gate = real_gate
    return rc, out.getvalue(), err.getvalue(), calls[0]


# (PKG-3A M2) 발부자 레인 env — 수신 행은 `<lane>/surface:N` 이 발부자 레인일 때만 판정된다(X 절 머리 주석).
LANE_UNV = "liveness UNVERIFIED"
X_PACK = "/nonexistent-x/pack-dept-dept-T"
X_SOCK = "/nonexistent-x/state/cys-dept-dept-T/cys.sock"


@contextlib.contextmanager
def issuer_env(pack, sock):
    old = {k: os.environ.get(k) for k in ("CYS_PACK_DIR", "CYS_SOCKET")}
    os.environ["CYS_PACK_DIR"] = pack
    if sock is None:
        os.environ.pop("CYS_SOCKET", None)
    else:
        os.environ["CYS_SOCKET"] = sock
    try:
        yield
    finally:
        for k, v in old.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def run_x(rows, surface, pack=X_PACK, sock=X_SOCK):
    with issuer_env(pack, sock):
        return run_tp(rows, to="worker", surface=surface)


# C1 — CEO 실측 형상: 실제 수신자(surface:133, worker-7)가 죽었는데 같은 역할의 다른 좌석과 `worker` 는 살아 있다
rc, so, se, _ = run_x([row(126, "worker"), row(133, "worker-7", alive=False, status_age=9999),
                       row(140, "worker-7")], "dept-T/surface:133")
check("C1 죽은 수신 surface 는 같은 역할의 산 좌석이 있어도 거부(exit 1 · 티켓 미출력)",
      rc == 1 and so == "" and "surface:133" in se, "rc=%s se=%r" % (rc, se[-200:]))

# C2 — 수신 surface 가 살아 있고 역할이 worker 가 아니다(역할 worker 는 아예 없다)
rc, so, se, _ = run_x([row(133, "worker-7")], "dept-T/surface:133")
check("C2 산 수신 surface(역할 worker-7)는 역할 worker 부재여도 발부",
      rc == 0 and signed_task_header(so) and LANE_UNV not in so, "rc=%s se=%r" % (rc, se[-200:]))

# C3 — ★`--surface` 없이 역할 worker 의 산 좌석 둘: 0.14.55 게이트 그대로 발부(CEO ruling ebe80812 §1 · 실패 방향:
#   헌장이 부르는 경로는 rc 1 로 답하지 않는다 — 막히면 헌장을 그대로 따른 좌석이 값을 치른다)
rc, so, se, _ = run_tp([row(126, "worker"), row(150, "worker")], to="worker")
check("C3 --surface 없음 · 역할 worker 의 산 좌석 둘 → 발부(exit 0 · 0.14.55 형식 · 거부 문구 없음)",
      rc == 0 and signed_task_header(so) and "WORKER_TODO.md" in so and "산 좌석이" not in se,
      "rc=%s se=%r" % (rc, se[-240:]))

# C4 — 역할의 산 좌석이 하나면 종전대로
rc, so, se, _ = run_tp([row(126, "worker"), row(150, "worker", alive=False, exited=True)], to="worker")
check("C4 역할의 산 좌석 하나 → 발부(exit 0)", rc == 0 and signed_task_header(so), "rc=%s se=%r" % (rc, se[-200:]))

# C5 — 이 데몬에 없는 surface: 거부하지 않고 UNVERIFIED 를 stderr 와 티켓 머리에
rc, so, se, _ = run_tp([row(126, "worker")], to="worker", surface="999")
head = "\n".join(so.splitlines()[:3])
check("C5 교차 데몬 surface → 발부(exit 0)·stderr 와 티켓 머리에 UNVERIFIED",
      rc == 0 and LANE_UNV in se and LANE_UNV in head, "rc=%s head=%r se=%r" % (rc, head, se[-200:]))
check("C5b 같은 데몬의 수신자에는 UNVERIFIED 없음(byte-동일 머리)",
      LANE_UNV not in run_tp([row(126, "worker")], to="worker")[1])
# C5c — 발부자 레인을 밝혔는데 그 행이 이 데몬에 없다 = 그런 좌석이 없다 → 거부(PKG-3A M2)
rc, so, se, _ = run_x([row(126, "worker")], "dept-T/surface:999")
check("C5c 발부자 레인 dept-T/surface:999 가 이 데몬에 없음 → 거부(rc 1·티켓 미출력)",
      rc == 1 and so == "" and "dept-T/surface:999" in se, "rc=%s se=%r" % (rc, se[-200:]))

# C6 — idle 경고는 그 행을 읽는다(같은 역할의 먼저 나오는 행이 아니다)
idle_thr = int(os.environ.get("CYS_IDLE_SECONDS", "300"))
rc, so, se, _ = run_x([row(120, "worker-7", idle=0), row(133, "worker-7", idle=idle_thr + 699)],
                      "dept-T/133")
check("C6 idle 경고가 수신 surface:133 의 idle 을 읽는다",
      rc == 0 and ("idle %d초" % (idle_thr + 699)) in se and "surface:133" in se, "se=%r" % se[-240:])

# C7 — --no-survival-gate 는 status 를 읽지 않는다(Control Center 일회용 경로 · 종전 그대로)
rc, so, se, calls = run_tp(None, to="worker", surface=None, no_gate=True)
check("C7 --no-survival-gate → status 미호출·발부", rc == 0 and calls == 0 and signed_task_header(so),
      "rc=%s calls=%s" % (rc, calls))

# C8 — --surface 값 위생
rc, so, se, _ = run_tp([row(126, "worker")], to="worker", surface="133;rm")
check("C8 --surface 위생 위반 → exit 2", rc == 2 and so == "", "rc=%s" % rc)

# C9 — CLI 가 --surface 를 받는다(생존 게이트는 --no-survival-gate 로 생략 — 파서 계약만)
r_sf = subprocess.run([PY, ORCH, "task-prompt", "--task", "T", "--scope", "S", "--surface", "surface:12",
                       "--no-survival-gate"],
                      capture_output=True, text=True, encoding="utf-8", env=env, timeout=60)
check("C9 CLI --surface 인자 수용", r_sf.returncode == 0 and signed_task_header(r_sf.stdout),
      "rc=%s se=%r" % (r_sf.returncode, r_sf.stderr[-200:]))

# C10 — live_roles 술어(cmd_check·self-test 의 소비)는 종전 그대로
check("C10 live_roles 종전 술어",
      orch.live_roles({"surfaces": [row(1, "cso"), row(2, "worker", alive=False),
                                    row(3, "worker-7", alive=False, status_age=10),
                                    row(4, "worker-9", exited=True)]})
      == {"cso": True, "worker-7": True})

# ── W. `--surface` 형식의 우회 줄 — 이름 붙은 거부 + 읽기 전용 우회(CEO ⒝ · 추측 0) ─────────────────────────
REFUSAL = "CYS_SURFACE_ID 없음"
rc, so, se, _ = run_x([row(126, "worker"), row(133, "worker-7")], "dept-T/surface:133")
want_path = "CYS_PACK_DIR=%s cys todo-path --role worker-7" % shlex.quote(X_PACK)
check("W1 산 surface:133(worker-7) → 거부 이름(`%s`)과 우회 `%s`·`--emit-decl` 을 싣는다" % (REFUSAL, want_path),
      rc == 0 and REFUSAL in so and want_path in so and (want_path + " --emit-decl") in so
      and "--role worker " not in so and "--role worker`" not in so,
      "rc=%s tail=%r" % (rc, so[-900:]))

UNKNOWN = "역할을 읽지 못했다"
for name, (rows, surface, no_gate) in {
        "W2 이 데몬에 없는 surface": ([row(126, "worker")], "999", False),
        "W3 --surface + --no-survival-gate": (None, "133", True),
        "W4 형식 밖 역할(kebab 아님)": ([row(133, "Worker 7;rm -rf")], "dept-T/133", False)}.items():
    with issuer_env(X_PACK, X_SOCK):
        rc, so, se, _ = run_tp(rows, to="worker", surface=surface, no_gate=no_gate)
    check("%s → 우회 명령 없음 · '%s … master 에 보고' 를 이름으로" % (name, UNKNOWN),
          rc == 0 and UNKNOWN in so and "master 에 보고" in so and "todo-path --role" not in so
          and "Worker 7;rm" not in so,
          "rc=%s tail=%r" % (rc, so[-700:]))

# ── X. 수신 surface 는 데몬에 결박된다 (0.14.56 PKG-3A M2 · HEAD-RULING-PKG3A-R1 §1) ─────────────────────────
# surface 번호는 데몬마다 따로 매겨져 서로 겹친다(리뷰어 실측 2026-10-31: 126 이 base 와 dept-5 에 함께 있다). 발부자 데몬의
# 행으로 판정해도 되는 것은 수신자가 **발부자 데몬에 있다고 이름으로 밝힌** `<lane>/surface:N` 일 때뿐이다. 그 밖(맨 번호 ·
# 다른 레인 · 발부자 레인 미상)은 거부하지 않고 UNVERIFIED 를 stderr 와 티켓 머리에 싣고, 역할 기반 todo 우회를 싣지 않는다.
def no_role_fallback(so):
    return "todo-path --role" not in so and UNKNOWN in so and "master 에 보고" in so


# X1 — 리뷰어 실측 형상: 발부자 데몬의 126 은 산 `worker` 다. 맨 번호 126 은 다른 데몬의 좌석일 수 있다 → 판정 금지.
rc, so, se, _ = run_x([row(126, "worker")], "126")
head = "\n".join(so.splitlines()[:3])
check("X1 맨 번호(발부자 데몬에 같은 id 의 산 행) → 발부·UNVERIFIED(stderr+머리)·역할 우회 없음",
      rc == 0 and LANE_UNV in se and LANE_UNV in head and no_role_fallback(so),
      "rc=%s head=%r tail=%r" % (rc, head, so[-500:]))
# X2 — 같은 id 의 행이 발부자 데몬에서 죽었다: 그 행은 수신자가 아닐 수 있으므로 거부하지 않는다
rc, so, se, _ = run_x([row(126, "worker", alive=False, exited=True)], "surface:126")
check("X2 맨 surface:N(발부자 데몬의 같은 id 가 죽음) → 거부 없음(rc 0)·UNVERIFIED·역할 우회 없음",
      rc == 0 and LANE_UNV in se and no_role_fallback(so), "rc=%s se=%r" % (rc, se[-300:]))
# X3 — 다른 레인을 이름으로 밝힘(발부자 = dept-T): 발부자 데몬의 같은 번호 행을 읽지 않는다
rc, so, se, _ = run_x([row(126, "worker")], "dept-5/surface:126")
check("X3 다른 레인 dept-5/surface:126 → 발부·UNVERIFIED·역할 우회 없음·레인 이름이 메시지에",
      rc == 0 and LANE_UNV in se and "dept-5" in se and no_role_fallback(so),
      "rc=%s se=%r" % (rc, se[-300:]))
# X4 — 발부자 레인을 이름으로 밝힘: 그 행을 잰다(죽었으면 거부 · 살았으면 역할 우회)
rc, so, se, _ = run_x([row(126, "worker"), row(133, "worker-7", alive=False, status_age=9999)],
                      "dept-T/surface:133")
check("X4a 발부자 레인 dept-T/surface:133 이 죽음 → 거부(rc 1·티켓 미출력)",
      rc == 1 and so == "" and "surface:133" in se, "rc=%s se=%r" % (rc, se[-300:]))
rc, so, se, _ = run_x([row(126, "worker"), row(133, "worker-7")], "dept-T/133")
x_path = "CYS_PACK_DIR=%s cys todo-path --role worker-7" % shlex.quote(X_PACK)
check("X4b 발부자 레인 dept-T/133 이 삶 → 발부·UNVERIFIED 없음·역할 우회(worker-7)",
      rc == 0 and LANE_UNV not in se and LANE_UNV not in so and x_path in so, "rc=%s tail=%r" % (rc, so[-600:]))
# X5 — 발부자 레인 미상: 팩은 dept-T 인데 소켓이 다른 부서(접두 충돌 dept-T0 포함) / 소켓 없음 / 팩이 레인 팩이 아님
for name, (pack, sock) in {
        "X5a 소켓이 다른 부서": (X_PACK, "/nonexistent-x/state/cys-dept-dept-Q/cys.sock"),
        "X5b 소켓 접두 충돌(dept-T0)": (X_PACK, "/nonexistent-x/state/cys-dept-dept-T0/cys.sock"),
        "X5c 부서 팩인데 CYS_SOCKET 없음": (X_PACK, None),
        "X5d 레인 팩이 아닌 팩(mktemp 형)": ("/nonexistent-x/tmp.AbC123", X_SOCK)}.items():
    rc, so, se, _ = run_x([row(133, "worker-7")], "dept-T/surface:133", pack=pack, sock=sock)
    check("%s → 발부자 레인 미상 → 판정 없음·UNVERIFIED·역할 우회 없음" % name,
          rc == 0 and LANE_UNV in se and no_role_fallback(so), "rc=%s se=%r" % (rc, se[-300:]))
# X6 — 레인 토큰 위생: 형식 밖 레인은 exit 2
rc, so, se, _ = run_x([row(133, "worker-7")], "dept T;rm/surface:133")
check("X6 레인 토큰 위생 위반 → exit 2", rc == 2 and so == "", "rc=%s" % rc)
# X7 — CLI --help 가 새 형식을 말한다
r_h = subprocess.run([PY, ORCH, "task-prompt", "--help"], capture_output=True, text=True, encoding="utf-8",
                     env=env, timeout=60)
check("X7 task-prompt --help 에 <lane>/surface:N 형식", r_h.returncode == 0 and "<lane>/surface:N" in r_h.stdout,
      "rc=%s" % r_h.returncode)

# ── G. 작업 지침 선택 플래그(R4·R6·R7·R11) — 주면 그 줄 하나만 늘고, 안 주면 티켓 바이트가 그대로다 ──────────────
GUIDE = (  # (build_task_ticket 인자, task-prompt 플래그, 티켓 줄 머리)
    ("inputs", "--inputs", "Inputs received: "),
    ("check", "--check", "Check (commands and expected results): "),
    ("evidence", "--evidence", "Evidence for the completion report: "),
    ("stops_at", "--stops-at", "Stop conditions for unattended execution: "),
    ("result_to", "--result-to", "Where to send unattended results: "),
    ("waits_for_owner", "--waits-for-owner", "Items awaiting owner confirmation in unattended execution: "),
)
OLD_PARAMS = ["task", "scope", "success", "to_role", "rules", "output_format", "prereq_block", "dont", "tier_hint",
              "probes", "task_id", "liveness_note", "recipient"]
NEW_PARAMS = [k for k, _f, _h in GUIDE]


def added_lines(base, new, *, address=("worker", "", ""), printed=False):
    """Validate both signatures and return added body lines, or reject altered/removed lines."""
    if printed:
        if not (base.endswith("\n") and new.endswith("\n")):
            return None
        base, new = base[:-1], new[:-1]
    base_body, new_body = base.partition("\n")[2], new.partition("\n")[2]
    if base != expected_signed_task(base_body, *address) or new != expected_signed_task(new_body, *address):
        return None
    b, n = base_body.split("\n"), new_body.split("\n")
    out, i = [], 0
    for ln in n:
        if i < len(b) and ln == b[i]:
            i += 1
        else:
            out.append(ln)
    return out if i == len(b) else None


g_base = ticket("worker")
for key, _flag, label in GUIDE:
    value = "V-%s /tmp/x.log" % key
    t = ticket("worker", **{key: value})
    extra = added_lines(g_base, t)
    check("G1 %s → 그 줄 하나만 늘어난다" % key, extra == [label + value], repr(extra if extra is not None else t[:300]))
    rows = t.split("\n")
    at = rows.index(label + value) if label + value in rows else -1
    rules_at = next((i for i, ln in enumerate(rows) if ln.startswith("Four absolute-emphasis rules (")), -1)
    check("G1 %s 줄은 4규칙 블록보다 앞(작업 설명 부)" % key, 0 < at < rules_at - 1, "at=%s rules=%s" % (at, rules_at))
    rcp = {"surface": 7, "role": "worker"}
    check("G1 %s — --surface 형식 티켓에서도 그 줄 하나만" % key,
          added_lines(ticket("worker", recipient=rcp), ticket("worker", recipient=rcp, **{key: value}),
                      address=("worker", "7", "worker"))
          == [label + value])

all_kw = {k: "V-" + k for k in NEW_PARAMS}
want_all = [label + "V-" + key for key, _f, label in GUIDE]
check("G2 여섯 개를 함께 주면 여섯 줄이 정해진 순서로", added_lines(g_base, ticket("worker", **all_kw)) == want_all,
      repr(added_lines(g_base, ticket("worker", **all_kw))))
check("G2 인자 순서를 뒤집어 줘도 같은 티켓",
      ticket("worker", **dict(reversed(list(all_kw.items())))) == ticket("worker", **all_kw)
      and ticket("worker", **all_kw) != g_base)

# G3·G4 — 빈 값·공백뿐인 값·끝 개행
for blank in (None, "", "   ", "\n", " \r\n\t"):
    check("G3 여섯 개 모두 %r → 플래그 없는 티켓과 바이트 동일" % blank,
          ticket("worker", **{k: blank for k in NEW_PARAMS}) == g_base)
for key, _flag, label in GUIDE:
    check("G4 %s 값의 끝 개행·공백은 빈 줄을 만들지 않는다" % key,
          ticket("worker", **{key: "v\n"}) == ticket("worker", **{key: "v"})
          and ticket("worker", **{key: "v  \r\n\n"}) == ticket("worker", **{key: "v"})
          and added_lines(g_base, ticket("worker", **{key: "v\n"})) == [label + "v"])
multi = "첫 줄\n  둘째 줄(들여쓰기 보존)"
check("G4 여러 줄 값은 속을 그대로 싣는다(오류 출력·원문)",
      added_lines(g_base, ticket("worker", inputs=multi)) == ["Inputs received: 첫 줄", "  둘째 줄(들여쓰기 보존)"])
check("G4 플래그 없는 티켓은 개행으로 끝나지 않는다(종전 그대로)", not g_base.endswith("\n"))

# G5 — 인자 순서: 새 인자는 맨 뒤에만 붙는다(종전 위치 인자 호출이 같은 티켓을 낸다)
import inspect  # noqa: E402
params = inspect.signature(orch.build_task_ticket).parameters
check("G5 종전 인자 순서 그대로 · extra lines는 keyword-only",
      list(params) == OLD_PARAMS + NEW_PARAMS + ["trailing_lines"]
      and params["trailing_lines"].kind == inspect.Parameter.KEYWORD_ONLY, repr(params))
old_values = ["T", "S", "C", "worker", orch.FALLBACK_RULES, "F", "P-BLOCK", "D", "heavy", ["submit"], "t-1", "L",
              {"surface": 7, "role": "worker"}]
check("G5 종전 위치 인자 전부 = 이름 인자 호출과 같은 티켓(새 줄 0)",
      orch.build_task_ticket(*old_values) == orch.build_task_ticket(**dict(zip(OLD_PARAMS, old_values)))
      and not any(h in orch.build_task_ticket(*old_values) for _k, _f, h in GUIDE))

# G6 — blank optional fields keep the complete signed frame from the historical body.
if os.sep == "/":
    with pack_env(GOLDEN_PACK), mock.patch("time.strftime", side_effect=_fixed_date):
        for role, fname in NEW_GOLDEN.items():
            with open(os.path.join(SELF, "fixtures", fname), "rb") as f:
                exp = expected_signed_task(f.read().decode("utf-8").partition("\n")[2], role).encode("utf-8")
            for blank in (None, ""):
                try:
                    cur = orch.build_task_ticket("T-PIN", "S-PIN", "C-PIN", role, rules=orch.FALLBACK_RULES,
                                                 **{k: blank for k in NEW_PARAMS}).encode("utf-8")
                except TypeError as e:
                    cur = str(e).encode("utf-8")
                check("G6 새 인자 %r → 골든과 바이트 동일(%s)" % (blank, role), golden_mismatch(cur, exp) is None)


# G7 — CLI: 플래그가 티켓에 실리고, 순서·빈 값이 결과를 바꾸지 않는다
def run_cli(*extra, **env_extra):
    return subprocess.run([PY, ORCH, "task-prompt", "--task", "T", "--scope", "S", "--success", "C",
                           "--no-survival-gate"] + list(extra), capture_output=True, text=True, encoding="utf-8",
                          env=dict(env, **env_extra), timeout=60)


c_base = run_cli()
pairs = [[flag, "V-" + key] for key, flag, _h in GUIDE]
c_fwd = run_cli(*[a for p in pairs for a in p])
c_rev = run_cli(*[a for p in reversed(pairs) for a in p])
check("G7 CLI 여섯 플래그 → 여섯 줄만 늘어난다",
      c_base.returncode == 0 and c_fwd.returncode == 0
      and added_lines(c_base.stdout, c_fwd.stdout, printed=True) == want_all,
      "rc=%s se=%r" % (c_fwd.returncode, c_fwd.stderr[-200:]))
check("G7 CLI 플래그 순서를 바꿔도 stdout 바이트 동일", c_rev.returncode == 0 and c_rev.stdout == c_fwd.stdout)

base_output, optional_output = c_base.stdout, c_fwd.stdout
check("G7 CLI baseline and optional output have a final LF",
      base_output.endswith("\n") and optional_output.endswith("\n"))
bad_signature = re.sub(r"(?<=\[Task delegation )[0-9a-f]",
                       lambda match: "1" if match[0] == "0" else "0", optional_output, count=1)
optional_body = optional_output.partition("\n")[2].removesuffix("\n")
changed_body = re.sub(r"^Task: T$", "Task: changed", optional_body, count=1, flags=re.MULTILINE)
for label, before, after in (
    ("baseline missing final LF", base_output.removesuffix("\n"), optional_output),
    ("optional output missing final LF", base_output, optional_output.removesuffix("\n")),
    ("both outputs missing final LF", base_output.removesuffix("\n"), optional_output.removesuffix("\n")),
    ("an extra final LF on the optional output", base_output, optional_output + "\n"),
    ("a bad signature on the optional output", base_output, bad_signature),
    ("a changed existing body line with a valid signature", base_output, expected_signed_task(changed_body) + "\n"),
):
    observed = added_lines(before, after, printed=True)
    check("G7 CLI rejects " + label, observed is None, repr(observed))

for key, flag, label in GUIDE:
    one = run_cli(flag, "V-" + key)
    check("G7 CLI %s 하나 → 그 줄 하나만" % flag,
          one.returncode == 0 and added_lines(c_base.stdout, one.stdout, printed=True) == [label + "V-" + key],
          "rc=%s se=%r" % (one.returncode, one.stderr[-160:]))
    for blank in ("", "  ", "\n"):
        empty = run_cli(flag, blank)
        check("G7 CLI %s %r → 플래그 없는 stdout 과 바이트 동일" % (flag, blank),
              empty.returncode == 0 and empty.stdout == c_base.stdout, "rc=%s" % empty.returncode)

# G8 — 새 플래그가 종전에 통하던 줄임 표기를 모호하게 만들지 않는다(argparse 접두 해소)
OLD_FLAGS = ["--help", "--task", "--scope", "--success", "--to", "--surface", "--output-format", "--requires-skills",
             "--related-memory", "--manifest", "--phase", "--dont", "--tier", "--probes", "--task-id", "--repair",
             "--merge", "--owner-token", "--owner-token-path", "--no-survival-gate", "--graph", "--node"]
usage = run_cli("--help").stdout.split("\n\n", 1)[0]
have = set(re.findall(r"(?<![\w-])--[a-z][a-z-]*", usage)) | {"--help"}
check("G8 task-prompt 옵션 = 종전 + 새 여섯", have == set(OLD_FLAGS) | {f for _k, f, _h in GUIDE},
      repr(sorted(have ^ (set(OLD_FLAGS) | {f for _k, f, _h in GUIDE}))))
broken = []
for old in OLD_FLAGS:
    for n in range(3, len(old)):
        prefix = old[:n]
        if [o for o in OLD_FLAGS if o.startswith(prefix)] == [old] and \
                any(f.startswith(prefix) for _k, f, _h in GUIDE):
            broken.append(prefix)
check("G8 종전에 하나로 해소되던 줄임 표기가 그대로", not broken, repr(broken))

# G9 — Windows 서구 코드 페이지 파이프(cp1252): 새 줄이 있어도 죽지 않는다(출력은 UTF-8 고정)
c_win = run_cli(*[a for p in pairs for a in p], PYTHONIOENCODING="cp1252")
check("G9 PYTHONIOENCODING=cp1252 에서도 rc 0 · 새 줄 UTF-8",
      c_win.returncode == 0 and all(w in c_win.stdout for w in want_all), "rc=%s se=%r" % (c_win.returncode,
                                                                                    c_win.stderr[-200:]))

print("\n=== %d/%d PASS ===" % (checked[0] - len(fails), checked[0]))
if fails:
    print("FAIL: %s" % fails, file=sys.stderr)
    sys.exit(1)
print("ORCHESTRA-TODO-PATH-OK")

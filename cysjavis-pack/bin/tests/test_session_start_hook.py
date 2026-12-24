#!/usr/bin/env python3
"""test_session_start_hook.py — session-start.sh 3상태 재대조·안내문 계약 핀 (WP-1·핀ⓒ).

가짜 JARVIS_DIR(디렉티브 파일)+PATH 스텁 cys로 hook을 sh 실행:
  ⓐ claim 성공 → 디렉티브 주입(현행)
  ⓑ 명시적 거부(claim_denied) → 디렉티브 대신 self-demote 지시·exit 0
  ⓒ 데몬-불가(스텁이 비0+무패턴/응답없음) → fail-open: 디렉티브 주입+고지 1줄
+ 안내문(role-less)이 javis_bootstrap.py 단일 진입점·exit 7 인계·인용 의무를 담는지
+ worker role은 재대조 미적용(무왕복) 핀.

★(0.14.31 · WP-4) 역할 **자동 복구** 확장:
  ⓓ 무역할 + `cys reclaim-role --auto` 가 역할을 돌려주면 → 그 역할 지침 주입 + 고지
  ⓔ 무역할 + `role=`(무결합) → 종전 안내문(무회귀). 두 왕복(surface-role·reclaim-role)은 실제로 났다
  ⓕ `cys surface-role` exit 2(판정 불가) → **reclaim 왕복 0**(모르는 상태에서 역할을 옮기지 않는다)
  ⓖ 역할명 형식 가드 — 데몬 유래 값이라도 [a-zA-Z0-9_-] 밖이면 채택하지 않는다
"""
import os
import shutil
import subprocess
import sys
import tempfile

SELF = os.path.dirname(os.path.abspath(__file__))
HOOK = os.path.join(SELF, "..", "..", "hooks", "session-start.sh")
fails = []


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" — " + detail) if detail else ""))
    if not cond:
        fails.append(name)


def setup(tmp, claim_mode, reclaim_mode="none"):
    """claim_mode: ok | denied | dead(비0 무패턴) | silent(무한대기→timeout)

    reclaim_mode(★0.14.31 WP-4): 스텁 `cys` 의 surface-role·reclaim-role 응답 조합.
      reclaim-role 의 stdout 계약은 **4줄**이다: `role=` · `reason=` · `env_role=` · `detail=`
      (넷째는 진단 축 — 사유 어휘를 늘리지 않고 처방만 가른다 · 빈 값·부재 모두 정상).
      none        surface-role exit 0 · `role=` / no_candidate / env_role=unknown  (무결합)
      found       surface-role exit 0 · `role=cso` / bound / env_role=unknown      (자동 복구)
      undecidable surface-role **exit 2** · (호출되면 안 된다)
      bogus       surface-role exit 0 · 형식 위반 역할명
      taken       surface-role exit 0 · `role=` / no_candidate / **env_role=other_live**
                  (★강등 — 그 역할을 지금 다른 산 좌석이 쥐었다)
      mine        surface-role exit 0 · `role=worker` / already_roled / **env_role=self**
                  (내가 그 역할이다 — 강등 없음)
    """
    pack = os.path.join(tmp, "pack")
    bindir = os.path.join(tmp, "stubbin")
    os.makedirs(os.path.join(pack, "directives"), exist_ok=True)
    os.makedirs(bindir, exist_ok=True)
    for d in ("MASTER", "WORKER", "CSO", "REVIEWER"):
        with open(os.path.join(pack, "directives", "%s_DIRECTIVE.md" % d), "w",
                  encoding="utf-8") as f:
            f.write("DIRECTIVE-BODY-%s\n" % d)
    body = {"ok": "exit 0",
            "denied": "echo 'claim_denied: privileged role held by live surface' >&2; exit 1",
            "dead": "echo 'connect error' >&2; exit 1",
            "silent": "sleep 10"}[claim_mode]
    def _rc(role, reason, env_role, detail=""):
        # ★(수렴 R2) 계약은 4줄이다 — 넷째 `detail=` 은 사유 코드가 아니라 진단 축이고 빈 값이
        #   정상이다(구 바이너리는 이 줄이 없다 → 훅은 종전대로 동작해야 한다).
        return ("printf 'role=%s\\nreason=%s\\nenv_role=%s\\ndetail=%s\\n' "
                "'{r}' '{s}' '{e}' '{d}'; exit 0"
                .format(r=role, s=reason, e=env_role, d=detail))
    sr_body, rc_body = {
        "none":        ("exit 0", _rc("", "no_candidate", "unknown")),
        "found":       ("exit 0", _rc("cso", "bound", "unknown")),
        "undecidable": ("exit 2", _rc("cso", "bound", "unknown")),
        "bogus":       ("exit 0", _rc("cso; rm -rf /", "bound", "unknown")),
        "taken":       ("exit 0", _rc("", "no_candidate", "other_live")),
        "mine":        ("exit 0", _rc("worker", "already_roled", "self")),
        # ★(R2) 데몬이 **결합을 커밋**했는데 env 는 다른 값 — 훅은 데몬 답을 채택해야 한다.
        "bound_other":  ("exit 0", _rc("cso", "bound", "vacant")),
        # ★(R2) worker 중복제거 실전형: 이 좌석은 정당하게 worker-2 를 쥐었고 env 는 stale
        #   `worker` 이며, 그 `worker` 는 **다른 산 좌석**이 쥐었다(other_live).
        #   종전 규칙은 이 좌석을 **강등**해 지침 0 으로 만들었다(두 리뷰어 공통 blocking).
        "dedup_live":   ("exit 0", _rc("worker-2", "already_roled", "other_live")),
        # ★(R2) 특권 빈 좌석이 있으나 자동 경로는 열지 않는다 — 처방을 고지해야 한다.
        "priv_optin":   ("exit 0", _rc("", "privileged_needs_optin", "unknown")),
        # ★(R2) 데몬이 이 좌석의 축을 모른다 — 무결합 + 처방 고지.
        "axes_unknown": ("exit 0", _rc("", "caller_axes_unknown", "unknown")),
        # ★(독립 재유도) 신고 $PWD 와 좌석의 실제 cwd 가 다른 폴더다 — 축 미확정과 **처방이
        #   다른** 무결합이므로 사유를 나눠 말한다(신고로 다른 폴더의 역할을 가져오지 않는다).
        "cwd_conflict": ("exit 0", _rc("", "no_candidate", "unknown", "reported_cwd_conflict")),
        # ★(R2) 데몬이 **판정해서** 무역할이라고 답했고 env 역할은 주인이 없다(미등록).
        "unregistered":  ("exit 0", _rc("", "no_candidate", "vacant")),
        # ★(수렴 R2) 구 바이너리 — 넷째 줄(`detail=`)이 **없는** 3줄 응답. 훅은 종전대로 돈다.
        "legacy3":      ("exit 0",
                         "printf 'role=\\nreason=no_candidate\\nenv_role=unknown\\n'; exit 0"),
        # ★독립 재유도(triage · codex major #7): **손상된 응답**을 '정상적인 빈 역할 답변'으로
        #   읽으면 안 된다. ⓐ 형식 가드에 걸린 역할명(첫 줄이 `role=` 이지만 채택 불가) ·
        #   ⓑ 첫 줄이 계약 형식이 아니고 명령 자체가 실패(exit 1). 둘 다 CYS_RECLAIMED 가
        #   빈 문자열이 되어 `env_role=other_live` 와 만나면 **강등**으로 떨어진다.
        "bogus_live":   ("exit 0", _rc("cso; rm -rf /", "bound", "other_live")),
        "garbled_live": ("exit 0",
                         "printf 'cys: connection reset by peer\\nreason=bound\\n"
                         "env_role=other_live\\n'; exit 1"),
        # ★0.14.31 성찰 G8: 느린 데몬 — surface-role 이 예산의 절반 가까이를 먹는다(3s).
        #   남은 예산(12-3=9s)이 reclaim 바닥(10s)에 못 미치므로 훅은 reclaim 을 **건너뛴다**.
        "slow_found":   ("sleep 3; exit 0", _rc("cso", "bound", "unknown")),
    }[reclaim_mode]
    with open(os.path.join(bindir, "cys"), "w", encoding="utf-8", newline="\n") as f:
        f.write("#!/bin/sh\necho \"cys $@\" >> \"%s/calls.log\"\n"
                "echo \"$1 ${CYS_NO_AUTOSTART:-unset}\" >> \"%s/autostart.log\"\n"
                "case \"$1\" in\n"
                "  claim-role) %s;;\n"
                "  surface-role) %s;;\n"
                "  reclaim-role) %s;;\n"
                "esac\nexit 0\n" % (tmp, tmp, body, sr_body, rc_body))
    os.chmod(os.path.join(bindir, "cys"), 0o755)
    env = dict(os.environ)
    env.update({"CYS_PACK_DIR": pack, "CYS_SURFACE_ID": "3",
                "PATH": bindir + os.pathsep + env.get("PATH", "")})
    env.pop("CYS_ROLE", None)
    return env


def run_hook(env, role=None):
    e = dict(env)
    if role:
        e["CYS_ROLE"] = role
    r = subprocess.run(["sh", HOOK], capture_output=True, text=True, encoding="utf-8",
                       env=e, stdin=subprocess.DEVNULL, timeout=30)
    return r.returncode, r.stdout, r.stderr


# ── 1. role-less 안내문 계약 ──
tmp = tempfile.mkdtemp(prefix="hook-t1-")
env = setup(tmp, "ok")
code, out, _ = run_hook(env)
check("1a 안내문 exit 0", code == 0)
check("1b 단일 진입점 스크립트", "javis_bootstrap.py" in out)
check("1c exit 7 인계 분기", "exit 7" in out and "인계" in out)
check("1d 인용 의무 명문", "인용" in out)
check("1e 산문 부트 지시 제거", "preflight.py --fix" not in out.replace("javis_preflight", ""))
shutil.rmtree(tmp)

# ── 2. ⓐ master claim 성공 → 디렉티브 주입 ──
tmp = tempfile.mkdtemp(prefix="hook-t2-")
env = setup(tmp, "ok")
code, out, _ = run_hook(env, role="master")
check("2a ⓐ성공: 디렉티브 주입", "DIRECTIVE-BODY-MASTER" in out)
check("2b ⓐ성공: self-demote 없음", "역할 주소 상실" not in out)
# ★R13 부트 브리지: 구 산문 §0만 아는 디렉티브 기계에도(hook=system층 전파) 스크립트 경로 고지
check("2c ★R13 부트 브리지 주입(javis_bootstrap 부재 시 생략)",
      "부트 브리지" not in out)  # 가짜 팩엔 bin/javis_bootstrap.py 없음 → 브리지 미주입(조건부 확인)

shutil.rmtree(tmp)

# ── 2x. ★R13 브리지 존재 케이스: 팩에 javis_bootstrap.py 있으면 master 주입에 브리지 동봉 ──
tmp = tempfile.mkdtemp(prefix="hook-t2x-")
env = setup(tmp, "ok")
_bs = os.path.join(env["CYS_PACK_DIR"], "bin")
os.makedirs(_bs, exist_ok=True)
open(os.path.join(_bs, "javis_bootstrap.py"), "w", encoding="utf-8").write("# stub\n")
code, out, _ = run_hook(env, role="master")
check("2x1 ★R13 브리지 주입", "부트 브리지" in out and "javis_bootstrap.py" in out)
check("2x2 브리지는 worker엔 미주입", "부트 브리지" not in run_hook(env, role="worker")[1])
shutil.rmtree(tmp)

# ── 3. ⓑ 명시적 거부 → self-demote·디렉티브 미주입 ──
tmp = tempfile.mkdtemp(prefix="hook-t3-")
env = setup(tmp, "denied")
code, out, _ = run_hook(env, role="master")
check("3a ⓑ거부: self-demote 지시", "역할 주소 상실" in out and "인계" in out)
check("3b ⓑ거부: 디렉티브 미주입", "DIRECTIVE-BODY-MASTER" not in out)
check("3c ⓑ거부: exit 0(hook 무해)", code == 0)
shutil.rmtree(tmp)

# ── 4. ⓒ 데몬-불가(비0·무패턴) → fail-open: 디렉티브 주입+고지 ──
tmp = tempfile.mkdtemp(prefix="hook-t4-")
env = setup(tmp, "dead")
code, out, _ = run_hook(env, role="master")
check("4a ⓒ불가: 디렉티브 주입(fail-open)", "DIRECTIVE-BODY-MASTER" in out)
check("4b ⓒ불가: 고지 1줄", "역할 재확인 불가" in out)
check("4c ⓒ불가: self-demote 없음", "역할 주소 상실" not in out)
shutil.rmtree(tmp)

# ── 5. ⓒ 무응답(timeout 상한) → fail-open ──
tmp = tempfile.mkdtemp(prefix="hook-t5-")
env = setup(tmp, "silent")
code, out, _ = run_hook(env, role="master")
check("5a ⓒ무응답: 디렉티브 주입(fail-open)", "DIRECTIVE-BODY-MASTER" in out)
shutil.rmtree(tmp)

# ── 6. worker는 재대조 미적용(권한 role 아님 — claim 왕복 0) ──
tmp = tempfile.mkdtemp(prefix="hook-t6-")
env = setup(tmp, "denied")
code, out, _ = run_hook(env, role="worker")
check("6a worker 디렉티브 주입", "DIRECTIVE-BODY-WORKER" in out)
calls = ""
if os.path.exists(os.path.join(tmp, "calls.log")):
    calls = open(os.path.join(tmp, "calls.log"), encoding="utf-8").read()
# ★(R1) 문자열 정밀화: `reclaim-role` 이 부분문자열로 `claim-role` 을 포함한다 — 종전 검사는
#   그 두 개를 구별하지 못했다. 이 핀의 뜻은 "worker 는 **특권 재대조**(`cys claim-role <role>`)를
#   하지 않는다"이고, 그 뜻 그대로 **명령 토큰 단위**로 잰다(느슨해진 것이 아니라 정확해졌다).
check("6b worker claim 왕복 0(특권 재대조 없음)",
      not any(l.startswith("cys claim-role") for l in calls.splitlines()))
shutil.rmtree(tmp)


# ══════════════════════════════════════════════════════════════════════════════
# ★(0.14.31 · WP-4) 무역할 좌석의 역할 자동 복구
# ══════════════════════════════════════════════════════════════════════════════

def calls_of(tmp):
    p = os.path.join(tmp, "calls.log")
    return open(p, encoding="utf-8").read() if os.path.exists(p) else ""


# ── 7. ⓓ 자동 복구 성공 → 그 역할 지침 주입 + 고지(안내문 대신) ──
tmp = tempfile.mkdtemp(prefix="hook-t7-")
env = setup(tmp, "ok", reclaim_mode="found")
code, out, _ = run_hook(env)
check("7a ⓓ복구: 역할 지침 주입", "DIRECTIVE-BODY-CSO" in out)
check("7b ⓓ복구: 고지 1줄", "역할 자동 복구" in out and "cso" in out)
check("7c ⓓ복구: 무역할 안내문 대신 지침", "javis_bootstrap.py" not in out)
check("7d ⓓ복구: exit 0", code == 0)
_c = calls_of(tmp)
check("7e ⓓ복구: 인자 계약(--auto --config --cwd)",
      "reclaim-role --auto --config" in _c and "--cwd" in _c, _c.strip().replace("\n", " | "))
shutil.rmtree(tmp)

# ── 8. ⓔ 무결합(role=) → 종전 안내문 그대로(무회귀) + 두 왕복은 실제로 났다 ──
tmp = tempfile.mkdtemp(prefix="hook-t8-")
env = setup(tmp, "ok", reclaim_mode="none")
code, out, _ = run_hook(env)
check("8a ⓔ무결합: 종전 안내문 유지", "javis_bootstrap.py" in out and code == 0)
check("8b ⓔ무결합: 역할 지침 미주입", "DIRECTIVE-BODY-" not in out)
check("8c ⓔ무결합: 고지 없음", "역할 자동 복구" not in out)
_c = calls_of(tmp)
check("8d ⓔ무결합: surface-role·reclaim-role 왕복 각 1",
      "surface-role" in _c and "reclaim-role" in _c)
shutil.rmtree(tmp)

# ── 9. ⓕ 판정 불가(surface-role exit 2) → reclaim 왕복 0 ──
tmp = tempfile.mkdtemp(prefix="hook-t9-")
env = setup(tmp, "ok", reclaim_mode="undecidable")
code, out, _ = run_hook(env)
_c = calls_of(tmp)
check("9a ⓕ판정불가: reclaim 왕복 0", "reclaim-role" not in _c, _c.strip().replace("\n", " | "))
check("9b ⓕ판정불가: 고지 1줄", "역할 판정 불가" in out)
check("9c ⓕ판정불가: 역할 지침 미주입(안내문 유지)",
      "DIRECTIVE-BODY-" not in out and "javis_bootstrap.py" in out)
check("9d ⓕ판정불가: exit 0", code == 0)
shutil.rmtree(tmp)

# ── 10. ⓖ 형식 가드 — 역할명이 [a-zA-Z0-9_-] 밖이면 채택하지 않는다 ──
tmp = tempfile.mkdtemp(prefix="hook-t10-")
env = setup(tmp, "ok", reclaim_mode="bogus")
code, out, _ = run_hook(env)
check("10a ⓖ형식가드: 미채택(안내문 유지)", "javis_bootstrap.py" in out)
check("10b ⓖ형식가드: 지침 미주입", "DIRECTIVE-BODY-" not in out)
check("10c ⓖ형식가드: 고지 없음", "역할 자동 복구" not in out)
shutil.rmtree(tmp)

# ── 11. ★재핀(R1): 역할이 **있어도** 데몬에 묻는다 — 그러나 답이 `self` 면 종전 그대로다 ──
#   종전 핀은 "역할 보유 시 왕복 0"이었다. 그 규칙은 승계 뒤 전임자 셸의 stale `CYS_ROLE` 을
#   영원히 교정하지 못하게 만들어, 두 세션이 같은 역할로 행동하는 상태를 방치했다(적대검증
#   R1 major). 이제는 묻되 **강등은 `env_role=other_live` 에서만** 한다. (이 핀은 같은 WP-4
#   커밋에서 내가 세운 것이고 선행 릴리스의 계약이 아니다 — 반례가 아니라 재핀이다.)
tmp = tempfile.mkdtemp(prefix="hook-t11-")
env = setup(tmp, "ok", reclaim_mode="mine")
code, out, _ = run_hook(env, role="worker")
_c = calls_of(tmp)
check("11a 역할 보유해도 데몬 권위 조회는 한다", "reclaim-role" in _c and "surface-role" in _c)
check("11b env_role=self 면 종전 지침 주입(강등 없음)",
      "DIRECTIVE-BODY-WORKER" in out and "역할 주소 상실" not in out)
check("11c 역할 보유 시 --env-role 로 현재 역할을 신고", "--env-role worker" in _c,
      _c.strip().replace("\n", " | "))
shutil.rmtree(tmp)

# ── 11x. ★(R2 재핀 · 두 리뷰어 공통 blocking) **데몬의 답이 이긴다** ──
#   종전 규칙은 `role=` 을 `CYS_ROLE` 이 **빌 때만** 채택했다. 그 규칙에서는
#     ① 데몬이 `role=cso/bound` 로 이미 결합을 커밋했는데 훅이 그 답을 버리고 stale env 의
#        worker 지침을 주입했고(데몬과 세션이 서로 다른 역할을 믿는다),
#     ② worker 중복제거로 이 좌석이 정당하게 `worker-2` 를 쥔 경우 `env_role=other_live` 만
#        보고 **강등**해 살아 있는 역할 좌석을 지침 0 으로 만들었다(치명위험 ③).
#   이제 규칙은 하나다: `role=` 이 비어 있지 않으면 그것이 이 좌석의 역할이다.
tmp = tempfile.mkdtemp(prefix="hook-t11x-")
env = setup(tmp, "ok", reclaim_mode="bound_other")
code, out, _ = run_hook(env, role="worker")
check("11x-a ①커밋된 권위 역할을 채택한다(stale env 를 이긴다)", "DIRECTIVE-BODY-CSO" in out)
check("11x-b ①stale env 지침은 주입하지 않는다", "DIRECTIVE-BODY-WORKER" not in out)
check("11x-c ①교정 사실을 고지한다", "역할 교정" in out and "cso" in out)
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t11y-")
env = setup(tmp, "ok", reclaim_mode="dedup_live")
code, out, _ = run_hook(env, role="worker")
check("11y-a ②정당한 worker-2 좌석이 강등되지 않는다", "역할 주소 상실" not in out)
check("11y-b ②권위 역할(worker-2)의 지침을 받는다", "DIRECTIVE-BODY-WORKER" in out)
check("11y-c ②exit 0", code == 0)
shutil.rmtree(tmp)

# ── 11z. ★(R2 · codex minor) 처방이 있는 무결합 사유는 **세션에 보인다** ──
#   종전에는 둘째 줄(`reason=`)을 읽지 않고 stderr 도 버려서 "왜 안 붙었는지"도
#   "무엇을 하면 되는지"도 어디에도 남지 않았다.
tmp = tempfile.mkdtemp(prefix="hook-t11z-")
env = setup(tmp, "ok", reclaim_mode="priv_optin")
code, out, _ = run_hook(env)
check("11z-a 특권 opt-in 처방 고지", "--takeover-empty-seat" in out)
check("11z-b 자동 경로가 특권을 옮기지 않는다는 사실 명시", "특권 역할" in out)
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t11w-")
env = setup(tmp, "ok", reclaim_mode="axes_unknown")
code, out, _ = run_hook(env)
check("11w-a 축 미확정 고지 + 수동 처방", "cys claim-role" in out and "확정하지 못" in out)
shutil.rmtree(tmp)

# ── 11t. ★(독립 재유도) cwd 충돌은 축 미확정과 **다른 처방**을 낸다 ──
#   신고한 폴더와 좌석의 실제 폴더가 다르면 두 조건을 함께 만족하는 후보가 없다. 그 사실과
#   "신고로 남의 폴더 역할을 가져오지 않는다"를 말해야 사람이 무엇을 할지 안다.
tmp = tempfile.mkdtemp(prefix="hook-t11t-")
env = setup(tmp, "ok", reclaim_mode="cwd_conflict")
code, out, _ = run_hook(env)
check("11t-a cwd 충돌 사유가 그대로 고지된다", "실제 작업 폴더가 달라" in out)
check("11t-b 처방이 붙는다(해당 폴더에서 시작 · claim-role)",
      "cys claim-role" in out and "폴더에서 세션을 시작" in out)
check("11t-c 강등이 아니다", "역할 주소 상실" not in out)
check("11t-d 사유 코드는 종전 어휘 그대로다(처방만 진단 축으로 가른다)",
      "reported_cwd_conflict" not in out)
shutil.rmtree(tmp)

# ── 11s. ★(수렴 R2) **구 바이너리 3줄 응답**(넷째 줄 없음)에서도 종전대로 동작한다 ──
#   `detail=` 은 추가 줄이다. 없으면 빈 값이고, 없는 것을 충돌로 읽으면 정상 좌석에 엉뚱한
#   처방이 붙는다(그리고 있는 줄을 못 읽으면 처방이 사라진다). 양방향을 여기서 함께 잰다.
tmp = tempfile.mkdtemp(prefix="hook-t11s-")
env = setup(tmp, "ok", reclaim_mode="legacy3")
code, out, _ = run_hook(env)
check("11s-a 넷째 줄이 없어도 훅이 산다", code == 0)
check("11s-b 없는 진단 축을 충돌로 읽지 않는다", "실제 작업 폴더가 달라" not in out)
shutil.rmtree(tmp)

# ── 11v. ★(R2 · codex major) 판정된 '무역할' + 주인 없는 env 역할 → 지침은 주되 **미등록 고지** ──
#   지침을 끊으면 지침 없는 좌석을 새로 만든다(치명위험 ③). 그러나 등록되지 않았다는 사실을
#   숨기면 그 좌석은 자기 `cys` 명령이 왜 거부되는지 모른 채 역할처럼 행동한다.
tmp = tempfile.mkdtemp(prefix="hook-t11v-")
env = setup(tmp, "ok", reclaim_mode="unregistered")
code, out, _ = run_hook(env, role="worker")
check("11v-a 미등록 고지가 뜬다", "역할 등록이 없다" in out)
check("11v-b 처방(claim-role)이 붙는다", "cys claim-role worker" in out)
check("11v-c 지침은 그대로 주입한다(지침 없는 좌석을 만들지 않는다)", "DIRECTIVE-BODY-WORKER" in out)
check("11v-d 강등이 아니다", "역할 주소 상실" not in out)
shutil.rmtree(tmp)

# ── 11u. ★음성 대조: master|cso 는 아래 재대조가 그 자리에서 등록하므로 이 고지 대상이 아니다 ──
tmp = tempfile.mkdtemp(prefix="hook-t11u-")
env = setup(tmp, "ok", reclaim_mode="unregistered")
code, out, _ = run_hook(env, role="cso")
check("11u-a cso 에는 미등록 고지 없음(재대조가 등록한다)", "역할 등록이 없다" not in out)
check("11u-b cso 지침 주입 유지", "DIRECTIVE-BODY-CSO" in out)
shutil.rmtree(tmp)

# ── 13. ★강등: `env_role=other_live` — 그 역할을 지금 다른 산 좌석이 쥐었다 ──
tmp = tempfile.mkdtemp(prefix="hook-t18-")
env = setup(tmp, "ok", reclaim_mode="taken")
code, out, _ = run_hook(env, role="reviewer-codex")
check("13a 강등: 역할 지침 미주입", "DIRECTIVE-BODY-REVIEWER" not in out)
check("13b 강등: 인계 안내", "역할 주소 상실" in out and "reviewer-codex" in out)
check("13c 강등: 복구 경로 명시(claim-role)", "cys claim-role reviewer-codex" in out)
check("13e 강등은 `role=` 이 빈 경우에만(권위 역할이 오면 채택이 이긴다 — 11y 가 반례)",
      "역할 교정" not in out)
check("13d 강등: exit 0(좌석을 죽이지 않는다)", code == 0)
shutil.rmtree(tmp)

# ── 14. ★음성 대조: 같은 무결합이라도 `env_role` 이 other_live 가 **아니면** 강등하지 않는다 ──
#   "호출자에게 역할이 없다"로 내리면 경합 한 번에 살아 있는 좌석이 지침을 잃는다(치명위험 ③).
tmp = tempfile.mkdtemp(prefix="hook-t14-")
env = setup(tmp, "ok", reclaim_mode="none")  # role= · no_candidate · env_role=unknown
code, out, _ = run_hook(env, role="cso")
check("14a 무결합+env_role=unknown 은 강등 아님", "역할 주소 상실" not in out)
check("14b 종전 지침 주입 유지(fail-open)", "DIRECTIVE-BODY-CSO" in out)
shutil.rmtree(tmp)

# ── 15. ★판정 불가(surface-role exit 2)면 역할 보유 세션도 건드리지 않는다 ──
tmp = tempfile.mkdtemp(prefix="hook-t15-")
env = setup(tmp, "ok", reclaim_mode="undecidable")
code, out, _ = run_hook(env, role="worker")
_c = calls_of(tmp)
check("15a 판정 불가: reclaim 왕복 0", "reclaim-role" not in _c)
check("15b 판정 불가: 지침 유지·강등 없음",
      "DIRECTIVE-BODY-WORKER" in out and "역할 주소 상실" not in out)
check("15c 판정 불가: 역할 보유 세션엔 '판정 불가' 고지 없음(무역할 전용 문안)",
      "역할 판정 불가" not in out)
shutil.rmtree(tmp)

# ── 16. ★Windows 경로 표기: 두 인자가 cys_native_path 를 거쳐 나간다(소스 핀 + 행위 핀) ──
#   MSYS `$PWD`(/c/…)를 원문으로 넘기면 데몬의 네이티브 표기와 **항상** 어긋나 Windows 의
#   모든 호출이 무결합이 된다(WP-4 가 그 플랫폼에 배포되지 않는다).
tmp = tempfile.mkdtemp(prefix="hook-t16-")
env = setup(tmp, "ok", reclaim_mode="none")
code, out, _ = run_hook(env)
_c = calls_of(tmp)
check("16a --config·--cwd 가 실제로 실려 나간다", "--config" in _c and "--cwd" in _c)
_src = open(HOOK, encoding="utf-8").read()
check("16b 두 인자가 cys_native_path 를 경유(원문 전달 금지)",
      'cys_native_path "${CLAUDE_CONFIG_DIR:-}"' in _src and 'cys_native_path "$PWD"' in _src)
shutil.rmtree(tmp)

# ── 17. ★독립 재유도(triage · codex major #7): 손상된 응답은 강등 근거가 아니다 ──
#   `role=` 이 비어 있다는 사실은 **데몬이 판정해서 '이 좌석은 무역할'이라고 답했을 때만**
#   성립한다. 형식 위반·실패한 명령의 출력은 '판정 없음'이고, 그것으로 강등하면 데몬이 방금
#   결합해 준(reason=bound) 좌석까지 지침 0 으로 만든다(치명위험 ③ 바보 좌석).
tmp = tempfile.mkdtemp(prefix="hook-t17a-")
env = setup(tmp, "ok", reclaim_mode="bogus_live")
code, out, _ = run_hook(env, role="reviewer-codex")
check("17a 형식 위반 역할명 + other_live 에서 강등하지 않는다", "역할 주소 상실" not in out)
check("17b 형식 위반이어도 좌석은 지침을 받는다(무채택·무강등)",
      "DIRECTIVE-BODY-REVIEWER" in out)
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t17b-")
env = setup(tmp, "ok", reclaim_mode="garbled_live")
code, out, _ = run_hook(env, role="reviewer-codex")
check("17c 손상된 응답(첫 줄 비계약·exit 1)에서 강등하지 않는다", "역할 주소 상실" not in out)
check("17d 손상된 응답에서도 지침은 주입된다", "DIRECTIVE-BODY-REVIEWER" in out)
shutil.rmtree(tmp)

# ── 12. Windows 함정 회귀 — 재대조가 검증되지 않은 `timeout` 을 직접 부르지 않는다 ──
#   PortableGit 의 System32 timeout.exe 는 인자를 받으면 즉시 rc=1 이라, 재대조가 실행조차
#   되지 않은 채 '데몬 미응답'으로 접힌다. 판정은 소스에 있고 행위로는 mac 에서 못 재므로 소스 핀.
_hook_src = open(HOOK, encoding="utf-8").read()
_code_lines = [l for l in _hook_src.splitlines() if not l.lstrip().startswith("#")]
_code = "\n".join(_code_lines)
check("12a 훅이 bare `timeout N cys` 를 쓰지 않는다(cys_timeout_run 경유)",
      "timeout 2 cys" not in _code and "command -v timeout" not in _code)
#   ★R1: 종전 12b 는 헬퍼 **등장 횟수**만 셌다 — 한 호출이 bare 로 바뀌고 다른 곳에 헬퍼가
#   하나 더 생기면 그대로 통과한다. 이제 **각 호출의 실제 형태**를 본다.
check("12b-1 surface-role 이 cys_timeout_run 경유",
      "cys_timeout_run 5 cys surface-role" in _code)
check("12b-2 reclaim-role 이 cys_timeout_run 경유(데드라인은 예산 파생 · G8)",
      'cys_timeout_run "$CYS_SS_RECLAIM_DEADLINE" cys reclaim-role --auto' in _code)
check("12b-3 claim-role 재대조가 cys_timeout_run 경유",
      "cys_timeout_run 2 cys claim-role" in _code)
check("12b-4 bare `cys surface-role`·`cys reclaim-role` 직접 호출 0",
      not any(l.strip().startswith(("cys surface-role", "cys reclaim-role"))
              for l in _code.splitlines()))
check("12c 훅에 ps·flock 없음(Windows 안전)",
      " ps " not in _code and "flock" not in _code)

# ── 18. ★0.14.31 성찰 G5 — 역할을 묻는 행위가 데몬을 낳지 않는다 ──
#   `cys` 는 소켓이 없으면 autostart 경로에서 형제 `cysd` 를 detached 로 **스폰한 뒤** 폴링한다.
#   밖의 `cys_timeout_run` 데드라인이 죽여도 스폰은 이미 일어났다 — 즉 운영자가 의도적으로 내린
#   데몬이 세션 시작 훅 하나로 되살아난다(봉인표 ① 방향). 두 왕복 모두 `CYS_NO_AUTOSTART=1`
#   안에서 돌아야 하고, 그 사실은 **스텁이 받은 env** 로만 정직하게 잴 수 있다.
tmp = tempfile.mkdtemp(prefix="hook-t13-")
env = setup(tmp, "ok", reclaim_mode="found")
run_hook(env)
_al = os.path.join(tmp, "autostart.log")
_seen = {}
if os.path.exists(_al):
    for line in open(_al, encoding="utf-8").read().splitlines():
        parts = line.split()
        if len(parts) == 2:
            _seen.setdefault(parts[0], set()).add(parts[1])
check("18a surface-role 왕복이 실제로 났다(계측 가능)", "surface-role" in _seen,
      "autostart.log=%r" % _seen)
check("18b surface-role 이 CYS_NO_AUTOSTART=1 안에서 돈다",
      _seen.get("surface-role") == {"1"}, "받은 값: %r" % _seen.get("surface-role"))
check("18c reclaim-role 왕복이 실제로 났다(계측 가능)", "reclaim-role" in _seen,
      "autostart.log=%r" % _seen)
check("18d reclaim-role 이 CYS_NO_AUTOSTART=1 안에서 돈다",
      _seen.get("reclaim-role") == {"1"}, "받은 값: %r" % _seen.get("reclaim-role"))
#   부수 계약: 봉인이 **자식에게만** 걸린다 — 훅 본체의 나머지 소비자(claim-role 재대조)까지
#   조용히 바뀌면 그 자리의 계약이 이 커밋 밖에서 변한 것이다(범위를 못박는다).
check("18e 봉인은 두 자리에만 걸렸다(claim-role 은 종전 그대로)",
      _seen.get("claim-role", {"unset"}) == {"unset"},
      "받은 값: %r" % _seen.get("claim-role"))
shutil.rmtree(tmp)

# ── 19. ★0.14.31 성찰 G8 — 두 왕복 합에 하나의 예산 ──
#   surface-role 5s + reclaim-role 12s 가 각자 데드라인이면 데몬 의존 합계가 17s 이고, SessionStart 는
#   preflight HOOK_TIMEOUT_S 표에 없어 플랫폼 기본 30s 가 천장이다. 부트 폭풍에서 훅이 통째로
#   취소되면 그 귀결은 **지침 미주입**(바보 좌석 · 전 pane 동시). 훅은 surface-role 뒤 경과를 재서
#   남은 예산을 reclaim 에 주고, 남은 예산이 CLI 내부 총예산(10s) 밑이면 reclaim 을 건너뛴다.
import time as _time
tmp = tempfile.mkdtemp(prefix="hook-t19a-")
env = setup(tmp, "ok", reclaim_mode="slow_found")
_t0 = _time.monotonic()
code, out, _ = run_hook(env)
_dt = _time.monotonic() - _t0
_calls = open(os.path.join(tmp, "calls.log"), encoding="utf-8").read() \
    if os.path.exists(os.path.join(tmp, "calls.log")) else ""
check("19a 느린 데몬(3s)에서 reclaim-role 왕복을 내지 않는다(남은 예산 < 바닥 10s)",
      "cys surface-role" in _calls and "cys reclaim-role" not in _calls, "calls=%r" % _calls)
check("19b 건너뛴 사실을 고지한다(무채택·무강등 · 다음 세션 재시도)",
      "자동 복구를 건너뛴다" in out and "DIRECTIVE-BODY-CSO" not in out, out[-300:])
check("19c 좌석은 종전 경로(무역할 안내문)를 받는다 — 좌석 사망이 아니다",
      code == 0 and "javis_bootstrap.py" in out, "rc=%s" % code)
check("19d 두 왕복 합이 예산(12s) 안이다(실측 %.1fs)" % _dt, _dt < 12.0)
shutil.rmtree(tmp)
# 양성 대조: 빠른 데몬이면 reclaim 이 그대로 난다(예산이 정상 경로를 깎지 않는다).
tmp = tempfile.mkdtemp(prefix="hook-t19b-")
env = setup(tmp, "ok", reclaim_mode="found")
code, out, _ = run_hook(env)
_calls = open(os.path.join(tmp, "calls.log"), encoding="utf-8").read()
check("19e 양성 대조: 빠른 데몬에서는 reclaim 왕복이 나고 역할이 복구된다",
      "cys reclaim-role" in _calls and "DIRECTIVE-BODY-CSO" in out, "calls=%r" % _calls)
shutil.rmtree(tmp)
check("19f 예산 상수가 훅에 선언돼 있다(바닥 = CLI 내부 총예산 10s)",
      "CYS_SS_ROLE_BUDGET_S=12" in _code and "CYS_SS_RECLAIM_MIN_S=10" in _code)

# ── 20. ★(0.14.41 U4 C2 ①) 역할이 확정됐는데 지침을 못 읽으면 **stdout 사실 고지** · exit 0 ──
#   종전: `[ -f "$D" ] || exit 0` · `[ -d "$JARVIS_DIR" ] || exit 0` 가 한 글자 없이 끝났다 —
#   /clear·compact 뒤 좌석이 지침 없이 앉고 모델은 그 사실조차 모른다(치명위험 ③ 바보 좌석).
#   고지는 **사실만**이다: 보고 지시·push·작업 금지 지시 없음(반박 D8 — clear 주기마다 전 좌석이
#   같은 보고를 push 하는 약한 ① 경로 · master 좌석의 부트 브리지 이탈 방지). stderr 는 쓰지
#   않는다(종료코드 0 훅의 stderr 는 누구에게도 보이지 않는다 — 반박 R13).
def _calls(tmp):
    p = os.path.join(tmp, "calls.log")
    return open(p, encoding="utf-8").read() if os.path.exists(p) else ""


tmp = tempfile.mkdtemp(prefix="hook-t20a-")
env = setup(tmp, "ok")
os.remove(os.path.join(env["CYS_PACK_DIR"], "directives", "WORKER_DIRECTIVE.md"))
code, out, err = run_hook(env, role="worker")
check("20a 지침 파일 부재 → exit 0(훅 무해)", code == 0, "rc=%s" % code)
check("20b stdout 사실 고지(역할 지침 미주입 + 파일 경로)",
      "역할 지침을 주입하지 못했다" in out and "WORKER_DIRECTIVE.md" in out, out[-400:])
check("20c 각성 머리줄 없음(지침 없이 각성했다고 믿지 않게)", "역할 각성" not in out, out[-300:])
check("20d 보고 지시·push 없음(사실만)",
      "보고하라" not in out and "cys feed push" not in _calls(tmp) and "cys send" not in _calls(tmp),
      out[-300:])
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t20b-")
env = setup(tmp, "ok")
open(os.path.join(env["CYS_PACK_DIR"], "directives", "REVIEWER_DIRECTIVE.md"), "w").close()
code, out, _ = run_hook(env, role="reviewer-gemini")
check("20e 0바이트 지침 → 같은 고지(머리줄만 찍고 본문 없는 각성 금지)",
      code == 0 and "역할 지침을 주입하지 못했다" in out and "역할 각성" not in out, out[-300:])
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t20c-")
env = setup(tmp, "ok")
_bs = os.path.join(env["CYS_PACK_DIR"], "bin")
os.makedirs(_bs, exist_ok=True)
open(os.path.join(_bs, "javis_bootstrap.py"), "w", encoding="utf-8").write("# stub\n")
os.remove(os.path.join(env["CYS_PACK_DIR"], "directives", "MASTER_DIRECTIVE.md"))
code, out, _ = run_hook(env, role="master")
check("20f master 지침 부재 → 고지 · 작업 금지 지시 없음 · exit 0",
      code == 0 and "역할 지침을 주입하지 못했다" in out and "시작하지 말" not in out, out[-400:])
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t20d-")
env = setup(tmp, "ok")
env["CYS_PACK_DIR"] = os.path.join(tmp, "no-such-pack")
code, out, _ = run_hook(env, role="worker")
check("20g 팩 폴더 부재 + cys pane + 역할 → 고지 · exit 0",
      code == 0 and "역할 지침을 주입하지 못했다" in out and "no-such-pack" in out, out[-300:])
code, out, _ = run_hook(env)
check("20h 팩 폴더 부재 + 역할 없음 → 무출력(종전 계약)", code == 0 and out.strip() == "", repr(out[-200:]))
e2 = dict(env)
e2.pop("CYS_SURFACE_ID", None)
r2 = subprocess.run(["sh", HOOK], capture_output=True, text=True, encoding="utf-8",
                    env=dict(e2, CYS_ROLE="worker"), stdin=subprocess.DEVNULL, timeout=30)
check("20i 팩 폴더 부재 + cys pane 밖 → 무출력(종전 — 밖에서 떠들지 않는다)",
      r2.returncode == 0 and r2.stdout.strip() == "", repr(r2.stdout[-200:]))
shutil.rmtree(tmp)

tmp = tempfile.mkdtemp(prefix="hook-t20e-")
env = setup(tmp, "ok", reclaim_mode="taken")
os.remove(os.path.join(env["CYS_PACK_DIR"], "directives", "WORKER_DIRECTIVE.md"))
code, out, _ = run_hook(env, role="worker")
check("20j 강등 대상(other_live) + 지침 부재 → 강등 문안이 우선(지침 부재 고지 아님)",
      code == 0 and "역할 주소 상실" in out and "역할 지침을 주입하지 못했다" not in out, out[-300:])
shutil.rmtree(tmp)

# 경로 줄은 printf — macOS /bin/sh(xpg_echo)가 백슬래시를 먹지 않게(G8 · 윈도우 경로 동형)
tmp = tempfile.mkdtemp(prefix="hook-t20f-")
env = setup(tmp, "ok")
odd = os.path.join(tmp, "pack\\nwin")
shutil.move(env["CYS_PACK_DIR"], odd)
env["CYS_PACK_DIR"] = odd
os.remove(os.path.join(odd, "directives", "CSO_DIRECTIVE.md"))
code, out, _ = run_hook(env, role="cso-1")
check("20k 경로의 백슬래시가 그대로 찍힌다(printf · G8)", "pack\\nwin" in out, repr(out[-300:]))
shutil.rmtree(tmp)
check("20l 고지 경로 줄은 printf 로만 찍는다(소스 핀)",
      "역할 지침을 주입하지 못했다" in _code and "printf '  지침 위치: %s" in _code, "")

# ── 21. ★(0.14.41 · U18) 작업 폴더 읽기 막힘 고지 ──
#   데몬(cysd)은 macOS 에서 **역할 좌석**을 만들 때 작업 폴더 목록 읽기를 한 번 재고, EPERM(폴더
#   접근 권한 거부)이면 pane env `CYS_CWD_BLOCKED=<그 폴더>` 를 싣는다(스폰 동작은 그대로 — 셸은
#   그 폴더에서 뜬다). 좌석은 그 사실을 모르면 읽기·쓰기 실패를 제멋대로 해석한다(다른 폴더에 대신
#   저장 · 마스터에게 자발 보고 폭주). 훅은 **1줄**만 말한다: 무엇이 막혔나 + 그 폴더가 필요한
#   지시를 받으면 그 회신에만 적는다 · 자발 push 금지 · 대신 저장 금지. /clear 마다 반복돼도 1줄이다.
#   ★(통합 시 §20→§21 재번호 — WP-C2(U4 C2①)가 §20을 먼저 병합해 선점) 순서: 이 고지는 §20의
#   지침 판독 가능성 검사보다 **먼저** 나온다(session-start.sh — 지침 파일 부재/무읽기/빈 파일이라도
#   작업 폴더 막힘 사실은 좌석에 알려야 한다. 독립 사실이라 판독 가능성 게이트에 종속시키지 않았다).
tmp = tempfile.mkdtemp(prefix="hook-t21-")
env = setup(tmp, "ok")
env_b = dict(env)
env_b["CYS_CWD_BLOCKED"] = "/Users/x/Desktop/proj"
code, out, _ = run_hook(env_b, role="worker")
_lines = [l for l in out.splitlines() if "고지(작업 폴더)" in l]
check("21a 막힌 폴더 좌석: 고지 정확히 1줄", len(_lines) == 1, repr(_lines))
_l = _lines[0] if _lines else ""
check("21b 고지에 그 폴더 경로가 실린다", "/Users/x/Desktop/proj" in _l, _l)
check("21c '그 지시의 회신에만' + '자발 보고·push 금지' 문안", "회신에만" in _l and "자발" in _l, _l)
check("21d 다른 폴더에 대신 저장 금지 문안", "대신 저장" in _l, _l)
check("21e 디렉티브 주입은 그대로(고지는 추가일 뿐) · exit 0",
      "DIRECTIVE-BODY-WORKER" in out and code == 0, "rc=%s" % code)
code, out2, _ = run_hook(env, role="worker")
check("21f env 없으면 고지 0줄(무회귀)", "고지(작업 폴더)" not in out2)
code, out3, _ = run_hook(env_b)
check("21g 무역할 세션(사람이 연 셸)은 고지하지 않는다", "고지(작업 폴더)" not in out3)
env_w = dict(env)
env_w["CYS_CWD_BLOCKED"] = "C:\\Users\\x\\Desktop\\new"
code, out4, _ = run_hook(env_w, role="worker")
check("21h 경로 원문 보존(printf — /bin/sh xpg_echo 가 백슬래시를 먹지 않는다 · G8 동형)",
      "C:\\Users\\x\\Desktop\\new" in out4, out4[:400])
env_e = dict(env)
env_e["CYS_CWD_BLOCKED"] = ""
code, out5, _ = run_hook(env_e, role="worker")
check("21i 빈 값이면 고지 0줄", "고지(작업 폴더)" not in out5)
shutil.rmtree(tmp)

# ★(0.14.42 · R2NC-F2) Claude Code 는 1만 자 넘는 훅 출력을 파일로 빼고 앞부분(약 2천 자) 미리보기만 모델에게 준다 — 역할 지침은
#   전부 그보다 길다. 그래서 '앞부분만 보이면 지침 전문을 Read 로 끝까지 읽어라' 줄이 **미리보기 창 안(머리)** 에, 지침 본문 **앞**에
#   있어야 한다(수동 /clear·compact·resume 에서 좌석이 지침 없이 앉지 않게). RED(HEAD 1b614e47): 그 줄이 없다.
tmp = tempfile.mkdtemp(prefix="hook-t22-")
env = setup(tmp, "ok")
for _role, _body in (("master", "DIRECTIVE-BODY-MASTER"), ("worker", "DIRECTIVE-BODY-WORKER")):
    code, out, _ = run_hook(env, role=_role)
    _i = out.find("Read 도구로 끝까지")
    _j = out.find(_body)
    check("22 %s: 지침 전문 읽기 안내가 미리보기 창(앞 2,000자) 안 · 지침 본문 앞 · exit 0" % _role,
          code == 0 and 0 <= _i < 2000 and (_j < 0 or _i < _j) and "_DIRECTIVE.md" in out[max(0, _i - 400):_i + 200],
          "i=%d j=%d head=%r" % (_i, _j, out[:300]))
    # ★(0.14.42 · 수정 단계 후속 — R2NC-F4 계열 ②) 부트·사이클은 CLI 가 지침 전문을 첫 제출로 **이미 붙여 넣는다**. 훅 출력은
    #   늘 파일로 빠지므로 '미리보기만 보이면 읽어라' 조건은 그때도 참이다 — 조건이 그것뿐이면 모델이 붙여 넣은 전문을 두고
    #   같은 지침(~9.5만 B)과 soul.md 를 한 번 더 Read 해 컨텍스트가 매 부트·사이클 두 배로 든다. 그래서 줄은 '전문이 이 대화에
    #   이미 있으면 다시 읽지 않는다' 를 같은 줄에 싣고, 줄 전체가 미리보기 창(앞 2,000자) 안에 끝나야 한다.
    #   RED(HEAD a96357d1): 그 조건이 없다.
    _line = out[_i:].split("\n", 1)[0] if _i >= 0 else ""
    _line_start = out.rfind("\n", 0, max(0, _i)) + 1 if _i >= 0 else -1
    check("22b %s: 읽기 안내는 '전문이 이 대화에 이미 있으면 다시 읽지 않는다' 조건을 같은 줄에 싣고 미리보기 창 안에서 끝난다" % _role,
          "이미 있으면" in _line and "다시 읽지 않는다" in _line
          and 0 <= _line_start and _i + len(_line) < 2000,
          "line=%r end=%d" % (out[_line_start:_i + len(_line)], _i + len(_line)))
shutil.rmtree(tmp)

# ── 23. ★(0.15.0 · 「스스로 해결」 M1 · RULINGS B10 · CONTRACTS C6 6.7 / O-C6-6) 역할별 규칙 블록 ──
#   훅은 읽기 안내 줄 **뒤**·지침 본문 **앞**에 `cys repair rules --role "$CYS_ROLE"` 의 출력을 싣는다. 문구의 정본은
#   프로그램 본체 상수(src/repair/rules.rs)뿐이고 훅에 사본이 없다(B10). 스텁 cys 는 그 상수를 **소스에서 읽어** 그대로
#   돌려준다(test_pack_guard_hooks_guidance.py 가 src/pack.rs 를 읽는 것과 같은 방식) — 길이·위치 측정이 실제 문구로 된다.
import re as _re
_ROOT = os.path.normpath(os.path.join(SELF, "..", "..", ".."))
_RULES_RS = os.path.join(_ROOT, "src", "repair", "rules.rs")


def _rust_rules():
    try:
        src = open(_RULES_RS, encoding="utf-8").read()
    except OSError:
        return {}
    return dict(_re.findall(r'pub const (RULES_[A-Z_]+): &str = r#"(.*?)"#;', src, _re.S))


_RR = _rust_rules()
check("23-0 본체 상수 5종을 src/repair/rules.rs 에서 읽었다(측정 가능 — 못 읽으면 미측정=실패)",
      sorted(_RR) == ["RULES_COMMON", "RULES_CSO", "RULES_MASTER_CEO", "RULES_REVIEWER", "RULES_WORKER"],
      "%s keys=%r" % (_RULES_RS, sorted(_RR)))
# 훅이 닿는 역할군(그 밖은 위 case 에서 exit 0)과 각 블록 — 블록 = 공통 + 역할 상수(rules_text · O-C6-2/3).
_ROLE_CONST = {"master": "RULES_MASTER_CEO", "worker": "RULES_WORKER", "worker-2": "RULES_WORKER",
               "cso-1": "RULES_CSO", "reviewer-codex": "RULES_REVIEWER", "reviewer-claude-1": "RULES_REVIEWER"}
_ROLE_BODY = {"master": "DIRECTIVE-BODY-MASTER", "worker": "DIRECTIVE-BODY-WORKER",
              "worker-2": "DIRECTIVE-BODY-WORKER", "cso-1": "DIRECTIVE-BODY-CSO",
              "reviewer-codex": "DIRECTIVE-BODY-REVIEWER", "reviewer-claude-1": "DIRECTIVE-BODY-REVIEWER"}


def _block(role):
    return _RR.get("RULES_COMMON", "") + _RR.get(_ROLE_CONST[role], "")


def setup_rules(tmp, mode="ok"):
    """setup() + `cys repair rules` 를 아는 스텁. mode:
      ok      실제 블록(소스에서 읽은 상수)을 stdout 에 · rc 0
      unknown repair 를 모르지만 rc 0 · 무출력(기존 스텁의 기본 동작 — 비교 기준선)
      old     옛 cys: clap 오류를 stderr 에 · rc 2
      partial stdout 에 일부를 쓰고 rc 1
      hang    응답 없음(10s — 훅의 2s 상한이 끊어야 한다)
      crlf    블록을 줄마다 CR 을 붙여 rc 0(네이티브 윈도우 출력 모사)"""
    env = setup(tmp, "ok")
    blocks = os.path.join(tmp, "blocks")
    os.makedirs(blocks, exist_ok=True)
    for role in _ROLE_CONST:
        with open(os.path.join(blocks, role + ".txt"), "w", encoding="utf-8", newline="\n") as f:
            f.write(_block(role))
    arm = {"ok": 'cat "%s/$4.txt"; exit 0' % blocks,
           "unknown": "exit 0",
           "old": "echo \"error: unrecognized subcommand 'repair'\" >&2; exit 2",
           "partial": "printf 'PARTIAL-RULES-OUTPUT\\n'; exit 1",
           "hang": "exec sleep 10",
           "crlf": "sed 's/$/\\r/' \"%s/$4.txt\"; exit 0" % blocks}[mode]
    with open(os.path.join(tmp, "stubbin", "cys"), "w", encoding="utf-8", newline="\n") as f:
        f.write("#!/bin/sh\necho \"cys $@\" >> \"%s/calls.log\"\n"
                "echo \"$1 ${CYS_NO_AUTOSTART:-unset}\" >> \"%s/autostart.log\"\n"
                "case \"$1\" in\n"
                "  claim-role) exit 0;;\n"
                "  surface-role) exit 0;;\n"
                "  reclaim-role) printf 'role=\\nreason=no_candidate\\nenv_role=unknown\\ndetail=\\n'; exit 0;;\n"
                "  repair) [ \"$2\" = rules ] && [ \"$3\" = --role ] || exit 2\n"
                "    %s;;\n"
                "esac\nexit 0\n" % (tmp, tmp, arm))
    return env


# 23a — 위치: 읽기 안내 줄 < 블록 < 지침 본문, 블록은 상수 그대로(바이트 동일 · 사본 아님)
tmp = tempfile.mkdtemp(prefix="hook-t23a-")
env = setup_rules(tmp, "ok")
_outs = {}
for _role in _ROLE_CONST:  # every role key, incl. the longest fallback name reviewer-claude-1 (RULINGS AF3)
    code, out, _ = run_hook(env, role=_role)
    _outs[_role] = out
    _ig = out.find("Read 도구로 끝까지")
    _ib = out.find(_block(_role)) if _RR else -1
    _id = out.find(_ROLE_BODY[_role])
    check("23a %s: 블록이 읽기 안내 뒤·지침 본문 앞에 상수 그대로 실린다 · exit 0" % _role,
          code == 0 and 0 <= _ig < _ib < _id and out.count("■ 「스스로 해결」") == 1,
          "ig=%d ib=%d id=%d" % (_ig, _ib, _id))
    # 23b — O-C6-6 상한, ★T1d(RULINGS CX2)부터 정규화 없이 **실제 출력**으로 잰다: 안내 줄은 경로를 싣지 않고(팩 기준 상대
    #   이름만) 전체 경로는 블록 뒤로 갔으므로, 출력 첫 글자부터 블록 끝까지가 경로 길이와 무관하다 — 그 길이 < 1,800자.
    #   (종전: 안내 줄의 두 경로를 "홈 23자 + 팩 안 경로" 길이로 바꿔 친 머리줄+안내 줄+블록 < 1,800 — 긴 경로를 놓쳤다.)
    _lines = out.split("\n")
    _guid = next((l for l in _lines if "Read 도구로 끝까지" in l), "")
    _end = _ib + len(_block(_role)) if _ib >= 0 else -1
    check("23b %s: 출력 처음~블록 끝 = %d자 < 1,800(실측 · 정규화 없음) · 안내 줄에 절대 경로 없음" % (_role, _end),
          0 <= _ib and _end < 1800 and env["CYS_PACK_DIR"] not in _guid
          and ("directives/%s_DIRECTIVE.md" % _ROLE_BODY[_role].split("-")[-1]) in _guid,
          "guid=%r" % _guid[:200])
# 23c — 호출 형태: `cys repair rules --role <역할>` · CYS_NO_AUTOSTART=1 안에서(부록 A-1 #17)
_c = calls_of(tmp)
check("23c-1 훅이 `cys repair rules --role <역할>` 을 부른다", "cys repair rules --role reviewer-codex" in _c, _c[-300:])
_al = open(os.path.join(tmp, "autostart.log"), encoding="utf-8").read().splitlines()
check("23c-2 rules 호출은 CYS_NO_AUTOSTART=1 안에서 돈다", [l for l in _al if l.startswith("repair ")]
      and all(l == "repair 1" for l in _al if l.startswith("repair ")), repr(_al))
shutil.rmtree(tmp)

# 23d — 실패는 전부 무출력·exit 0 이고 출력은 'repair 를 모르는 cys' 와 바이트 동일하다(부록 A-1 #26 출력 계약 ·
#   B10 "prints nothing on any failure"). hang 은 2초 상한이 끊는다(OQ-H-12 (b) · 부록 A-1 #25 예산).
import time as _t23


def _neutral(out, tmp):
    """출력 속 그 실행의 임시 경로를 지운다 — 실행마다 임시 폴더가 달라 경로 글자만 다르다(비교 대상이 아니다)."""
    return out.replace(os.path.realpath(tmp), "<TMP>").replace(tmp, "<TMP>")


for _role in ("worker", "master"):
    tmp = tempfile.mkdtemp(prefix="hook-t23d-")
    _base = _neutral(run_hook(setup_rules(tmp, "unknown"), role=_role)[1], tmp)
    shutil.rmtree(tmp)
    check("23d-0 %s: 기준선(repair 모름)에는 블록이 없다" % _role, "■ 「스스로 해결」" not in _base and _ROLE_BODY[_role] in _base)
    for _mode in ("old", "partial", "hang"):
        tmp = tempfile.mkdtemp(prefix="hook-t23d-")
        _env = setup_rules(tmp, _mode)
        _t0 = _t23.monotonic()
        code, out, _ = run_hook(_env, role=_role)
        _dt = _t23.monotonic() - _t0
        out = _neutral(out, tmp)
        shutil.rmtree(tmp)
        check("23d %s/%s: exit 0 · 출력이 기준선과 바이트 동일(무출력) · %.1fs" % (_role, _mode, _dt),
              code == 0 and out == _base and (_mode != "hang" or _dt < 9.0),
              "diff head=%r" % out[:200] if out != _base else "dt=%.1f" % _dt)
    # cys 가 PATH 에 아예 없다 — 다른 단계도 cys 를 건너뛰고, 블록 호출은 시도조차 하지 않는다.
    tmp = tempfile.mkdtemp(prefix="hook-t23d-")
    _env = setup_rules(tmp, "ok")
    _env["PATH"] = os.pathsep.join(d for d in os.environ.get("PATH", "").split(os.pathsep)
                                   if d and not os.path.exists(os.path.join(d, "cys")))
    code, out, _ = run_hook(_env, role=_role)
    out = _neutral(out, tmp)
    shutil.rmtree(tmp)
    check("23d %s/absent: cys 없음 → exit 0 · 블록 없음 · 지침은 그대로" % _role,
          code == 0 and "■ 「스스로 해결」" not in out and _ROLE_BODY[_role] in out and out == _base,
          repr(out[:200]))

# 23e — 셸 사본 없음(B10 · A-3s-04 (a)): 어떤 블록의 어떤 줄(12자 이상 조각)도 훅 소스에 없다. 탐지기 자기 점검 포함.
_hook_text = open(HOOK, encoding="utf-8").read()


def _copies(text):
    """블록 문구 조각(한글 6자 이상을 담은 12자 이상 조각) 중 text 에 그대로 있는 것. 코드 이름(`javis_orchestra.py`
    같은 명령 이름)은 훅이 다른 이유로 쓰므로 문구 사본으로 세지 않는다 — 사본은 한국어 문장 조각으로 드러난다."""
    found = []
    for name, val in _RR.items():
        for ln in val.splitlines():
            for frag in _re.split(r"[.:·()`\"']", ln):
                frag = frag.strip()
                hangul = sum(1 for ch in frag if "\uac00" <= ch <= "\ud7a3")
                if len(frag) >= 12 and hangul >= 6 and frag in text:
                    found.append((name, frag))
    return found


check("23e-1 훅 소스에 블록 문구 사본이 없다(본체 상수 하나뿐)", _RR and not _copies(_hook_text), repr(_copies(_hook_text)[:3]))
_planted = _hook_text + "\necho '%s'\n" % (_RR.get("RULES_MASTER_CEO", "x").splitlines() or ["x"])[0]
check("23e-2 탐지기 자기 점검: 심어 둔 사본은 잡힌다", bool(_copies(_planted)))
check("23e-3 훅은 블록을 `cys repair rules --role` 로만 얻는다",
      'cys_timeout_run 2 cys repair rules --role "${CYS_ROLE:-}"' in _code, "")

# 23f — CRLF(부록 A-3 #9): 훅 파일에 CR 이 없고, CR 을 섞어 내는 cys 여도 훅 출력에는 CR 이 없다.
check("23f-1 session-start.sh 에 CR 바이트 0", b"\r" not in open(HOOK, "rb").read())
tmp = tempfile.mkdtemp(prefix="hook-t23f-")
code, out, _ = run_hook(setup_rules(tmp, "crlf"), role="worker-2")
shutil.rmtree(tmp)
check("23f-2 CRLF 출력 cys → 훅 출력에 CR 0 · 블록은 실린다", code == 0 and "\r" not in out and _block("worker-2") in out,
      repr(out[:120]))

# ── 24. ★(T1d · RULINGS CX2 + DQ1 · reviewer1 codex M1) 블록이 먼저 — 그 뒤에 무엇이 오든 ──
#   닫힌 규칙: 지침을 주입하는 모든 길에서 출력은 머리줄 → 읽기 안내 → 역할 블록 전체로 **시작**하고, 고지(전부)와 경로 줄은 그 뒤다.
#   제품이 받아들이는 가장 긴 팩 폴더(PATH_MAX − 팩 안 가장 긴 상대 경로 − 구분자·NUL)를 실제로 만들고, 훅이 낼 수 있는 고지의
#   **모든 조합**(역할 복구·교정·레지스트리 이상 3종 동시·축 미확정 × 재대조 고지 × 작업 폴더 고지) × 새 설치 / 수동 clear 뒤의
#   기존 설치(옛 지침 — 컴파일 블록 없음)에서 **출력 전체**로 잰다(길이 치환 없음).
import json
_PACK_SRC = os.path.normpath(os.path.join(SELF, "..", ".."))
_LONGEST_REL = max((len(os.path.relpath(os.path.join(d, f), _PACK_SRC))
                    for d, _, fs in os.walk(_PACK_SRC) if "__pycache__" not in d for f in fs), default=80)
try:
    _PATH_MAX = os.pathconf("/", "PC_PATH_MAX")
except (AttributeError, OSError, ValueError):
    _PATH_MAX = 260
_PACK_MAX = _PATH_MAX - 2 - _LONGEST_REL  # '/' + NUL — a longer pack folder cannot hold the pack's longest file


def _long_pack(base):
    """base 아래에 길이가 정확히 _PACK_MAX 인 팩 폴더 경로를 만든다(구성요소 ≤ 200자 · ASCII)."""
    p = base
    while len(p) < _PACK_MAX:
        p = os.path.join(p, "p" * min(200, _PACK_MAX - len(p) - 1))
    os.makedirs(os.path.join(p, "directives"), exist_ok=True)
    return p


_R24 = dict(_ROLE_CONST, cso="RULES_CSO")
_FILE_OF = {"master": "MASTER", "worker": "WORKER", "worker-2": "WORKER", "cso-1": "CSO", "cso": "CSO",
            "reviewer-codex": "REVIEWER", "reviewer-claude-1": "REVIEWER"}
# reclaim 응답(role, reason, env_role, detail) — "ROLE" 은 그 레그의 역할로 바뀐다.
_RECLAIM = {"none": ("", "no_candidate", "unknown", ""),
            "recovery": ("ROLE", "bound", "unknown", ""),
            "correction": ("ROLE", "bound", "vacant", ""),
            "anomalies": ("", "privileged_needs_optin", "vacant", "reported_cwd_conflict"),
            "axes": ("", "caller_axes_unknown", "unknown", "")}
_CLAIM = {"ok": "exit 0", "rc6": "exit 6", "dead": "echo 'connect error' >&2; exit 1"}
_CWD_FMT = '■ 고지(작업 폴더): 이 좌석이 시작될 때 작업 폴더 %s 를 읽을 수 없었다(macOS 폴더 접근 권한 — 사람에게는 앱 화면 알림이 따로 뜬다). 그 폴더가 필요한 지시를 받으면 착수 전에 ls 로 지금 읽히는지 확인하고, 안 되면 그 지시의 회신에만 적어라 — 자발 보고·push 금지, 다른 폴더에 대신 저장 금지.'
_FIXED = "■ 아래에 이 좌석에 대한 고지가 있다 — 미리보기에서 잘려 보이면 전체 출력(파일로 빠진 부분)에서 끝까지 읽어라."


def _expected_notices(reclaim, claim, cwd, role, blocked):
    want = []
    if reclaim == "recovery":
        want.append("■ 고지: 역할 자동 복구 — 이 좌석의 데몬 권위 역할은 '%s' 이다(env 유실 복구)." % role)
    if reclaim == "correction":
        want.append("■ 고지: 역할 교정 — env CYS_ROLE 은 '%s' 이지만 데몬 권위 역할은 '%s' 이다." % (_env_role_for(reclaim, role), role))
    if reclaim == "anomalies":
        if role not in ("master", "cso"):
            want.append("■ 고지: 데몬 레지스트리에 이 좌석의 역할 등록이 없다(env CYS_ROLE=%s · 그 역할은 비어 있다)." % role)
        want.append("■ 고지: 같은 계정·같은 폴더에 **특권 역할(master·cso)의 빈 좌석**이 있다.")
        want.append("■ 고지: 이 세션이 신고한 폴더와 좌석의 실제 작업 폴더가 달라 자동 역할 복구를 건너뛴다.")
    if reclaim == "axes":
        want.append("■ 고지: 데몬이 이 좌석의 계정 dir·작업 디렉터리를 확정하지 못해 자동 역할 복구를 건너뛴다.")
    if role in ("master", "cso"):
        if claim == "rc6":
            want.append("■ 고지: 발신 신원 미확정(pane 밖·세션 분리 실행) — 역할 재대조를 건너뛴다. 현행 각성 유지(fail-open).")
        if claim in ("rc6", "dead"):
            want.append("■ 고지: 역할 재확인 불가(데몬 미응답 — cys 밖 실행일 수 있음). 현행 각성 유지(fail-open).")
    if cwd:
        want.append(_CWD_FMT % blocked)
    return want


def _env_role_for(reclaim, role):
    if reclaim == "recovery":
        return ""
    if reclaim == "correction":
        return "worker" if not role.startswith("worker") else "reviewer-codex"
    return role


def setup_long(tmp, existing, reclaim, claim, role):
    env = setup(tmp, "ok")
    pack = _long_pack(os.path.join(tmp, "L"))
    for name in ("MASTER", "WORKER", "CSO", "REVIEWER"):
        if existing:
            body = "# %s 절대지침 (0.14.56 의 사용자 소유 사본)\nDIRECTIVE-BODY-%s\n" % (name, name) + "옛 본문 줄\n" * 400
        else:
            body = open(os.path.join(_PACK_SRC, "directives", "%s_DIRECTIVE.md" % name), encoding="utf-8").read()
            body += "\nDIRECTIVE-BODY-%s\n" % name
        with open(os.path.join(pack, "directives", "%s_DIRECTIVE.md" % name), "w", encoding="utf-8", newline="\n") as f:
            f.write(body)
    with open(os.path.join(pack, "soul.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write("# soul\n")
    with open(os.path.join(tmp, "block.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(_RR.get("RULES_COMMON", "") + _RR.get(_R24[role], ""))
    r, why, er, det = _RECLAIM[reclaim]
    rc_line = "printf 'role=%s\\nreason=%s\\nenv_role=%s\\ndetail=%s\\n' '%s' '%s' '%s' '%s'; exit 0" % (
        "%s", "%s", "%s", "%s", role if r == "ROLE" else r, why, er, det)
    with open(os.path.join(tmp, "stubbin", "cys"), "w", encoding="utf-8", newline="\n") as f:
        f.write("#!/bin/sh\necho \"cys $@\" >> \"%s/calls.log\"\n"
                "case \"$1\" in\n"
                "  claim-role) %s;;\n"
                "  surface-role) exit 0;;\n"
                "  reclaim-role) %s;;\n"
                "  repair) [ \"$2\" = rules ] && [ \"$3\" = --role ] || exit 2\n"
                "    cat \"%s/block.txt\"; exit 0;;\n"
                "esac\nexit 0\n" % (tmp, _CLAIM[claim], rc_line, tmp))
    env["CYS_PACK_DIR"] = pack
    return env, pack


def run_hook_at(env, role, clear, cwd=None):
    e = dict(env)
    e.pop("CYS_ROLE", None)
    if role:
        e["CYS_ROLE"] = role
    payload = json.dumps({"source": "clear" if clear else "startup", "transcript_path": "/x/t.jsonl"}) + "\n"
    r = subprocess.run(["sh", HOOK], capture_output=True, text=True, encoding="utf-8",
                       env=e, input=payload, timeout=30, cwd=cwd)
    return r.returncode, r.stdout


check("24-0 가장 긴 팩 폴더를 실제로 만든다(PATH_MAX %d − 가장 긴 상대 경로 %d → %d자)" % (_PATH_MAX, _LONGEST_REL, _PACK_MAX),
      _PACK_MAX > 150, "PATH_MAX=%d" % _PATH_MAX)
_legs = 0
_bad = []
_worst = 0
for _role in _R24:
    for _existing in (False, True):
        for _reclaim in _RECLAIM:
            for _claim in (_CLAIM if _role in ("master", "cso") else ("ok",)):
                for _cwd in (False, True):
                    tmp = tempfile.mkdtemp(prefix="hook-t24-")
                    env, pack = setup_long(tmp, _existing, _reclaim, _claim, _role)
                    blocked = os.path.join(pack, "blocked-at-creation")
                    if _cwd:
                        env["CYS_CWD_BLOCKED"] = blocked
                    code, out = run_hook_at(env, _env_role_for(_reclaim, _role), _existing)
                    shutil.rmtree(tmp)
                    _legs += 1
                    leg = "%s·%s·%s·claim=%s·cwd=%s" % ("기존(clear)" if _existing else "새 설치", _role, _reclaim, _claim, _cwd)
                    blk = _RR.get("RULES_COMMON", "") + _RR.get(_R24[_role], "")
                    lines = out.split("\n")
                    head = "■ CYSJavis 역할 각성 (CYS_ROLE=%s)" % _role
                    instr = lines[1] if len(lines) > 1 else ""
                    start = head + "\n" + instr + "\n" + blk
                    end = len(start)
                    want = _expected_notices(_reclaim, _claim, _cwd, _role, blocked)
                    rest = out[end:]
                    d_abs = os.path.join(pack, "directives", "%s_DIRECTIVE.md" % _FILE_OF[_role])
                    problems = []
                    if code != 0:
                        problems.append("rc=%s" % code)
                    if not out.startswith(start):
                        problems.append("output does not BEGIN with head + instruction + complete block")
                    if "Read 도구로 끝까지" not in instr or "CYS_PACK_DIR" not in instr:
                        problems.append("line 2 is not the read instruction")
                    if end > 2000:
                        problems.append("block ends at %d > 2000" % end)
                    if want and not rest.startswith(_FIXED + "\n"):
                        problems.append("fixed notice line missing directly after the block")
                    if not want and not rest.startswith("■ 지침 경로: "):
                        problems.append("paths line not directly after the block (no notice)")
                    if want and _FIXED not in out:
                        problems.append("fixed line absent")
                    pos = 0
                    for w in want:
                        k = rest.find(w + "\n")
                        if k < 0:
                            problems.append("notice missing or altered after the block: %r" % w[:60])
                        pos = max(pos, k)
                    pi = rest.find("■ 지침 경로: ")
                    if pi < 0 or d_abs not in rest[pi:pi + len(d_abs) + 40] or rest.find("DIRECTIVE-BODY-%s" % _FILE_OF[_role]) < pi:
                        problems.append("paths line missing / not before the directive body")
                    if want and pi < pos:
                        problems.append("paths line before a notice")
                    _worst = max(_worst, end)
                    if problems:
                        _bad.append((leg, problems))
check("24a 모든 조합 %d 레그: 출력이 머리줄+읽기 안내+역할 블록 전체로 시작(끝 ≤ 2,000 · 최대 %d) · 고지는 전부 블록 뒤(문구 그대로, 고정 한 줄 뒤) · 경로 줄은 그 뒤 · 지침 본문 앞"
      % (_legs, _worst), _legs >= 200 and not _bad, repr(_bad[:3]))

# DQ2 — 작업 폴더 고지의 값은 좌석이 만들어질 때 막혔던 폴더다: cd 뒤에 시작한 좌석에도 그 값 그대로(현재 폴더·pwd 가 아니다).
tmp = tempfile.mkdtemp(prefix="hook-t24e-")
env, pack = setup_long(tmp, True, "none", "ok", "worker")
other = os.path.join(tmp, "elsewhere")
os.makedirs(other)
env["CYS_CWD_BLOCKED"] = os.path.join(pack, "blocked-at-creation")
code, out = run_hook_at(env, "worker", True, cwd=other)
shutil.rmtree(tmp)
_cw = [l for l in out.split("\n") if "고지(작업 폴더)" in l]
check("24e cd 뒤 좌석: 작업 폴더 고지는 1줄 · 만들어질 때의 값(%d자) 그대로 · 현재 폴더·pwd 로 바꾸지 않는다" % len(env["CYS_CWD_BLOCKED"]),
      code == 0 and len(_cw) == 1 and _cw[0] == _CWD_FMT % env["CYS_CWD_BLOCKED"] and other not in _cw[0] and "pwd" not in _cw[0],
      repr(_cw)[:200])

# S5-MUT part 1 · H-04-A1-24-01 (RULINGS JU 2): a NORMAL start pushes nothing. 20d checks "no cys send / cys feed push"
#   in ONE fixture (the role directive missing); a push added to the normal path (the scenario: a 결함 N건 message per
#   clear) stayed green. Here: every role and both sources (startup / clear) the fixtures above build, each with every
#   claim answer, three starts per leg in one place — the stub's calls log holds no `cys send` and no `cys feed` line;
#   and the role-less start of setup() the same.
_legs25a = 0
_pushes25a = []
for _role in _R24:
    for _clear in (False, True):
        for _claim in _CLAIM:
            tmp = tempfile.mkdtemp(prefix="hook-t25a-")
            env, _pk = setup_long(tmp, False, "none", _claim, _role)
            for _ in range(3):
                run_hook_at(env, _role, _clear)
            _legs25a += 1
            _sent = [l for l in _calls(tmp).splitlines() if l.startswith("cys send") or l.startswith("cys feed")]
            if _sent:
                _pushes25a.append((_role, "clear" if _clear else "startup", _claim, _sent[:2]))
            shutil.rmtree(tmp)
tmp = tempfile.mkdtemp(prefix="hook-t25a-")
env = setup(tmp, "ok")
for _role in (None, "master", "worker", "cso", "reviewer-codex"):
    run_hook(env, role=_role)
_legs25a += 1
_sent = [l for l in _calls(tmp).splitlines() if l.startswith("cys send") or l.startswith("cys feed")]
if _sent:
    _pushes25a.append(("setup()", "no payload", "ok", _sent[:2]))
shutil.rmtree(tmp)
check("25a 보통의 시작 %d 레그(역할 전부 × startup·clear × claim 응답 전부, 레그마다 3회 + 역할 없음): cys send · cys feed 호출 0" % _legs25a,
      _legs25a >= 2 * len(_R24) * len(_CLAIM) + 1 and not _pushes25a, repr(_pushes25a[:3]))

# ── 26. 0156-DEPTRULES: a department made after head office switched over has no rule file of its own ──
_CEO_LINE = "# [본문 — 표준 MASTER 운영 계약 전문]"


def setup_dept(tmp, name="pack-dept-dept-1", claim="ok"):
    """setup() makes head office's pack; beside it stands a department's folder without a rule file. Returns env, head office, department."""
    env = setup(tmp, claim)
    office = env["CYS_PACK_DIR"]
    dept = os.path.join(tmp, name)
    os.makedirs(os.path.join(dept, "directives"))
    env["CYS_PACK_DIR"] = dept
    return env, office, dept


# 26a to 26d: the notice. Neither folder holds the whole set (head office has no soul.md) and the department has a piece of its own,
#   so nothing can be chosen: the notice must then name head office's file for this role and say read it whole before any work.
tmp = tempfile.mkdtemp(prefix="hook t26a-")   # a blank in the path, as in the home of a user with two names
env, _office, _dept = setup_dept(tmp)
open(os.path.join(_dept, "soul.md"), "w", encoding="utf-8").write("SOUL-OF-THE-DEPARTMENT\n")
code, out, _ = run_hook(env, role="worker")
_named = os.path.join(_office, "directives", "WORKER_DIRECTIVE.md")
check("26a 부서에 지침이 없고 본부에는 있다 → 고지가 본부의 그 파일을 끝까지 읽으라고 한다",
      code == 0 and "역할 지침을 주입하지 못했다" in out and _named in out and "끝까지 읽어라" in out, out[-500:])
code, out, _ = run_hook(env, role="master")
_named = os.path.join(_office, "directives", "MASTER_DIRECTIVE.md")
check("26b 부서장에게는 구분선 아래만 읽으라고 한다(본부장의 글은 그의 것이 아니다)",
      code == 0 and _named in out and _CEO_LINE in out and "아래만" in out, out[-500:])
os.rename(_dept, os.path.join(tmp, "pack-other"))
env["CYS_PACK_DIR"] = os.path.join(tmp, "pack-other")
code, out, _ = run_hook(env, role="worker")
check("26c 부서 폴더가 아니면 옆 폴더를 말하지 않는다",
      code == 0 and "역할 지침을 주입하지 못했다" in out and "끝까지 읽어라" not in out, out[-500:])
os.remove(os.path.join(_office, "directives", "WORKER_DIRECTIVE.md"))
env["CYS_PACK_DIR"] = _office
code, out, _ = run_hook(env, role="worker")
check("26d 본부 자신의 고지는 종전 그대로다",
      code == 0 and "역할 지침을 주입하지 못했다" in out and "끝까지 읽어라" not in out, out[-500:])
shutil.rmtree(tmp)

# 26e: which folder: one table for the program and the hooks (src/living_rules/update_tests.rs reads the same file).
import json as _json26
_LIB26 = os.path.join(os.path.dirname(HOOK), "_lib.sh")
_T26 = _json26.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fixtures", "rules-root-cases.json"), encoding="utf-8"))


def _fill26(folder, has, start):
    has = {"whole": {}, "none": {"only": []}}.get(has, has) if isinstance(has, str) else has
    os.makedirs(os.path.join(folder, "directives"), exist_ok=True)
    for rel in start:
        if rel in has.get("only", start) and rel not in has.get("lacks", []):
            with open(os.path.join(folder, rel), "w", encoding="utf-8") as f:
                f.write("" if rel in has.get("empty", []) else "one line\n")


def _root26(pack, shell):
    r = subprocess.run([shell, "-c", '_CYS_LIB_DEFINE_ONLY=1; . "$1"; cys_rules_root "$2"; printf %s "$CYS_RULES_ROOT"', "_", _LIB26, pack],
                       capture_output=True, text=True, encoding="utf-8")
    return r.stdout


for _c in _T26["cases"]:
    tmp = tempfile.mkdtemp(prefix="hook-t26e-")
    _own, _base = os.path.join(tmp, _c["pack"]), os.path.join(tmp, "pack")
    _fill26(_own, _c["own_has"], _T26["start"])
    _fill26(_base, _c["base_has"], _T26["start"])
    _want = _own if _c["reads"] == "own" else _base
    _got = [_root26(_own, sh) for sh in ("sh", shutil.which("bash") or "/bin/bash", shutil.which("dash") or "sh")]
    check("26e %s → %s" % (_c["name"], _c["reads"]), _got == [_want] * 3, repr(_got))
    shutil.rmtree(tmp)
if os.name != "nt":   # a path as Windows writes it; here the backslash is a letter of the name
    tmp = tempfile.mkdtemp(prefix="hook-t26f-")
    _own = tmp + "/D:\\Homes\\Two Names\\.cys\\pack-dept-a"
    _fill26(_own, "none", _T26["start"])
    _fill26(tmp + "/D:\\Homes\\Two Names\\.cys/pack", "whole", _T26["start"])
    check("26f backslashes and a blank in the path", _root26(_own, "sh") == tmp + "/D:\\Homes\\Two Names\\.cys/pack" == _root26(_own + "\\", "sh"),
          repr(_root26(_own, "sh")))
    shutil.rmtree(tmp)

# 26g to 26m: the start itself while the program gives no answer.
_SHEETS26 = {"worker": "WORKER", "cso": "CSO", "reviewer-codex": "REVIEWER", "overseer": "OVERSEER", "master": "MASTER"}
_SEP26 = "\n---\n\n" + _CEO_LINE + "\n\n"


def _office26(office, master=None, newline="\n"):
    for rel in _T26["start"]:
        with open(os.path.join(office, rel), "w", encoding="utf-8", newline="") as f:
            text = "# %s\nOFFICE-%s\n" % (rel, rel.split("/")[-1][:-3])
            f.write((master if master and rel.endswith("MASTER_DIRECTIVE.md") else text).replace("\n", newline))


def _start26(role, master=None, newline="\n", pre=None, own=None):
    """one start in a department beside a whole head office; returns (rc, output, office, department)"""
    tmp = tempfile.mkdtemp(prefix="hook t26g-")
    env, office, dept = setup_dept(tmp)
    _office26(office, master, newline)
    if pre is not None:
        with open(os.path.join(office, "directives", "MASTER_DIRECTIVE.md.pre-ceo"), "w", encoding="utf-8") as f:
            f.write(pre)
    for rel in own or []:
        with open(os.path.join(dept, rel), "w", encoding="utf-8") as f:
            f.write("DEPARTMENT-%s\n" % rel.split("/")[-1][:-3])
    os.makedirs(os.path.join(dept, "memory"))
    os.makedirs(os.path.join(office, "memory"), exist_ok=True)
    open(os.path.join(dept, "memory", "MEMORY.md"), "w", encoding="utf-8").write("MEMORY-OF-THE-DEPARTMENT\n")
    open(os.path.join(office, "memory", "MEMORY.md"), "w", encoding="utf-8").write("MEMORY-OF-HEAD-OFFICE\n")
    code, out, _ = run_hook(env, role=role)
    shutil.rmtree(tmp)
    return code, out, office, dept


_CEO26 = "# CEO\nTHE-CEO-PART\n" + _SEP26 + "# MASTER\nOFFICE-MASTER_DIRECTIVE\n"
for _role, _sheet in _SHEETS26.items():
    code, out, _office, _dept = _start26(_role, master=_CEO26)
    _file = os.path.join(_office, "directives", _sheet + "_DIRECTIVE.md")
    check("26g %s: 부서에 규칙이 없으면 본부의 지침과 soul 로 시작한다" % _role,
          code == 0 and "역할 각성" in out and "OFFICE-%s_DIRECTIVE" % _sheet in out and "OFFICE-soul" in out and "THE-CEO-PART" not in out, out[-400:])
    _guid = next((l for l in out.split("\n") if "Read 도구로 끝까지" in l), "")
    check("26h %s: 안내 줄은 본부의 폴더를 말하고(절대 경로 없음) 경로 줄은 파일이 있는 곳이다" % _role,
          "본부 팩 폴더" in _guid and _office not in _guid and "■ 지침 경로: " + _file in out and os.path.join(_office, "soul.md") in out
          and len("\n".join(out.split("\n")[:2])) < 700, _guid)
    check("26i %s: 장기메모리는 부서의 것이다" % _role, "MEMORY-OF-THE-DEPARTMENT" in out and "MEMORY-OF-HEAD-OFFICE" not in out, out[-300:])
code, out, _, _ = _start26("master", master=_CEO26, newline="\r\n")
check("26j 줄 끝이 CRLF 여도 부서장은 구분선 아래만 받는다", "OFFICE-MASTER_DIRECTIVE" in out and "THE-CEO-PART" not in out, out[-400:])
check("26k 부서장의 안내 줄과 경로 줄은 몇 째 줄 다음부터인지 말한다", out.count("7줄 다음부터") == 2, out[:900])
code, out, _, _ = _start26("master", master=_CEO26, pre="AN-OLDER-SHEET\n")
check("26l .pre-ceo 가 있어도 구분선 아래의 글을 받는다(그 파일은 오래된 글이다)",
      "OFFICE-MASTER_DIRECTIVE" in out and "AN-OLDER-SHEET" not in out and "THE-CEO-PART" not in out, out[-400:])
code, out, _, _ = _start26("master", master="THE-CEO-PART\n", pre="THE-SHEET-BEFORE\n")
code, out2, _, _ = _start26("master", master="# CEO\nTHE-CEO-PART\n" + _SEP26 + _CEO26)
check("26p 구분선이 두 번 있으면(두 번 승격된 글) 마지막 구분선 아래만 받는다", "OFFICE-MASTER_DIRECTIVE" in out2 and "THE-CEO-PART" not in out2, out2[-400:])
check("26m 구분선이 없는 승격본이면 승격 전 파일을 받는다", "THE-SHEET-BEFORE" in out and "THE-CEO-PART" not in out, out[-400:])
code, out, _, _ = _start26("worker", own=[_T26["start"][0], _T26["start"][7]])
check("26n 부서의 규칙이 모자라면 본부의 한 벌만 쓴다(섞지 않는다)", "OFFICE-WORKER_DIRECTIVE" in out and "DEPARTMENT-" not in out, out[-400:])
code, out, _, _dept = _start26("worker", own=_T26["start"])
check("26o 부서에 한 벌이 다 있으면 종전처럼 부서의 것이다",
      "DEPARTMENT-WORKER_DIRECTIVE" in out and "DEPARTMENT-soul" in out and "OFFICE-" not in out and "본부 팩 폴더" not in out
      and "■ 지침 경로: " + os.path.join(_dept, "directives") in out, out[-400:])

print("\n%d FAIL" % len(fails) if fails else "\nALL PASS")
sys.exit(1 if fails else 0)

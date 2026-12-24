#!/usr/bin/env python3
"""javis_wakeup.py — P0-2 wakeup 큐: 코얼레싱 + 멱등키 + zombie 가드 (클린룸 파일 포트)

계약(출처: _research/Paperclip_박사급_연구보고서.md §4 P0-2):
- enqueue가 몰려도 같은 (target, task_key)의 pending은 1건으로 병합(coalesced_count 증가,
  reason은 최신으로 갱신, payload는 얕은 병합 — Paperclip mergeCoalescedContextSnapshot의 축소판).
- idempotency_key가 같은 요청은 중복 삽입하지 않는다(suppressed로 기록).
- zombie 가드: 배달(drain) 시 대상 생존을 확인하고, 죽은 대상에는 배달하지 않고 skipped 처리
  ("죽은 런에 병합하면 불멸화" 함정의 배달 측 방어).
- 원장은 append-only: 모든 사건(queued/coalesced/suppressed/delivered/skipped/digest)을
  queue.jsonl에 기록.

★T-0147-2 층1 I6 (설계 `_round/T-0147-2-DESIGN-wakeup-demotion.md` §2 층1) 가산:
- `enqueue --severity {info,warn,critical}`(기본 warn). 코얼레싱 시 severity 는 **상승만** 한다.
- `drain` digest: 같은 target 의 살아남은 pending 을 **1건으로 접어 cys send 를 1회만** 호출한다
  (종전: pending 1건당 1회 → master stdin 잠식의 직접 원인). 단건이면 종전 포맷 그대로(무회귀).
  digest 본문에는 각 항목의 W-id·severity·task_key·근거를 **줄 단위로 보존**한다(뭉개기 금지).

상태 저장: $JAVIS_ROOT/_round/wakeups/pending/<safe(target)>__<safe(task_key)>.json
원장:      $JAVIS_ROOT/_round/wakeups/queue.jsonl (append-only)
enqueue 직렬화: pending 파일별 read-modify-write를 .lock 디렉터리(mkdir 원자성)로 보호.

대상 생존 판정(zombie 가드) 우선순위:
  1) 테스트/강제 주입: JAVIS_WAKEUP_LIVENESS=alive|dead
  2) `cys list` **비종료 행의 role 열**을 공유 술어(javis_boot_node.requirement_satisfied)로 해소
     — exited=true 행의 role 토큰에 속아 죽은 대상에 배달하던 결함(재감사 G27) 수리.
     (cys 없으면 unknown→배달 보류 아닌 경고 배달)
배달은 기본 드라이런(cys send --queued 명령을 출력만). --deliver 시 실제 실행.

exit codes: 0 ok · 2 usage · **4 paused(kill-switch 로 배달 거부)** · 5 nothing-to-do

★운영계약 §9-7 항목 11(v0.4):
- `drain --deliver` 는 배달 **전에** `AUTOPILOT_PAUSED` 2경로를 확인하고, 어느 하나라도
  존재하면 배달하지 않고 exit 4 로 거부한다(fail-closed · 확인 불능도 거부).
- `cancel` 은 pending 을 실제로 취소·삭제한다(종전에는 취소 인터페이스 자체가 없었다).
"""
import argparse
import contextlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import threading
sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
import time
import uuid

# ★번들 파이썬(Windows embeddable · python312._pth) 경로 가드 — 형제 모듈 import 보장.
#   ._pth 는 표준 경로 계산을 우회해 **스크립트 폴더를 sys.path 에 넣지 않는다**
#   (2026-07-29 Windows 0.14.4 실측: `ModuleNotFoundError: No module named 'javis_scrub'`).
#   unix/mac 은 스크립트 폴더가 이미 sys.path[0] 이라 이 블록은 무동작(멱등).
#   ★append 인 이유는 MAJ#1 과 동일 — **발견이 목적이지 기존 항목의 precedence 를 강등하지 않는다**
#   (bin/ 을 stdlib 앞에 놓지 않아 미래의 이름충돌 shadowing 을 원천 차단).
#   선례(append 형태): javis_report.py:33-34.
#   (hooks/inject_gate.py:22 는 insert(0) + CYS_PACK_DIR 기반 경로 — 형태가 다르므로 선례 아님)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

import javis_scrub  # ★G2: 원장 기록 직전 비밀 마스킹(같은 폴더 형제 모듈 — 부재 시 즉시 실패=fail-closed)

ROOT = os.environ.get("JAVIS_ROOT") or os.getcwd()  # 개인경로 하드코딩 금지(pack scan gate) — env 또는 CWD(워크스페이스 루트에서 호출)
WK_DIR = os.path.join(ROOT, "_round", "wakeups")
PENDING_DIR = os.path.join(WK_DIR, "pending")
# ★(0.14.31 · triage 2026-09-08 · codex major M10) 데몬이 `durable=false`(큐 WAL 저장 실패)로
#   답한 배달의 **보관소**. pending 에서 빼되(다음 drain 이 다시 보내면 큐에 멱등 키가 없어
#   중복 배달 = 폭주 ①) 버리지도 않는다 — 원본 레코드를 여기 남겨 사후 재투입이 가능하게 한다.
UNCONFIRMED_DIR = os.path.join(WK_DIR, "unconfirmed")
LEDGER = os.path.join(WK_DIR, "queue.jsonl")

EXIT_OK, EXIT_USAGE, EXIT_EMPTY = 0, 2, 5
# ★운영계약 §9-7 항목 11(a) · §9-4 · §9-1 조건③ — kill-switch 배달 차단.
#   정지 중 `drain --deliver` 가 자율 루프를 wake 로 재점화시키는 경로를 닫는다.
#   exit 4 는 `cys gate-check` 의 paused 코드와 같은 의미로 맞춘다(호출부 분기 일관성).
EXIT_PAUSED = 4
# ★(0.14.31 · 성찰 Q4) enqueue 가 **수락 세대**(내구 미확정 표식 레코드)를 슬롯 밖으로 옮기지 못해
#   새 요청을 성공으로 답할 수 없을 때. 호출자(report_gate)는 rc≠0 에 seen 을 되돌려 다음 주기에
#   다시 온다 — 병합해 놓고 `coalesced` 로 답하면 그 요청은 drain 이 영구히 건너뛴다(무성 유실).
EXIT_PARK_FAILED = 6
PAUSED_BASENAME = "AUTOPILOT_PAUSED"
# 팩 경로 env 키 목록·순서는 Rust 정본 `src/pack.rs::PACK_DIR_ENV_KEYS` 와 동일하다
# (javis_orchestra·javis_report·javis_bootstrap 과 같은 목록 — 한 곳만 고치면 계약이 깨진다).
PACK_DIR_ENV_KEYS = ("CYS_PACK_DIR", "JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR")


def pack_dir():
    for key in PACK_DIR_ENV_KEYS:
        v = os.environ.get(key, "")
        if v:
            return v
    return os.path.join(os.path.expanduser("~"), ".cys", "pack")


def paused_paths():
    """kill-switch 파일 2경로(§9-4 2중 기록 규약과 동일 판정식).

    set 은 둘 다 기록하고, 확인은 **어느 하나라도 존재하면 정지**다(fail-closed).
    """
    return [os.path.join(pack_dir(), PAUSED_BASENAME),
            os.path.join(ROOT, "_round", PAUSED_BASENAME)]


def paused_evidence():
    """(paused: bool, evidence: list[str]) — 확인 불능도 거부(정지와 동일 취급).

    측정 불능을 '정지 아님'으로 읽으면 kill-switch 가 측정 실패 한 번으로
    무력화된다 — 이 계약에서 측정 불능은 통과가 아니다.

    ★(0.15.0 · RULINGS JE1 · H-05-N4-01) 파일 시스템에 **직접** 묻는다(`os.lstat`). 종전의 `os.path.exists` 는
    모든 오류를 삼켜 False 를 돌려주므로 아래 '확인 불능' 갈래가 죽어 있었다 — 표지가 있는데 그 폴더를 읽을 수
    없으면(EACCES) '정지 아님'으로 읽혀 배달이 나갔다. "그런 파일 없음"·"디렉터리 아님"만 '표지 없음'이고,
    그 밖의 어떤 오류도 확인 불능 = 정지다.
    """
    hits = []
    for p in paused_paths():
        try:
            os.lstat(p)
        except (FileNotFoundError, NotADirectoryError):
            continue
        except Exception as e:  # 권한 거부·입출력 오류·잘못된 경로 등 — 확인 불능 = 정지(fail-closed)
            hits.append("%s (확인 불능: %s)" % (p, e))
            continue
        hits.append(p)
    return bool(hits), hits

# ★T-0147-2 층1 I6 — severity 등급. 순서가 곧 계약이다(코얼레싱은 **상승만**).
_SEV_DEFAULT = "warn"
_SEV_RANK = {"info": 0, "warn": 1, "critical": 2}
# digest 항목 근거의 표시 상한. 요약(뭉개기)이 아니라 **절단 + 절단 표시**다 — 설계 I6 는
# "task·key·근거 1줄씩 병기"를 계약으로 못 박았으므로 근거를 없애는 축약은 금지다.
_DIGEST_REASON_MAX = 300
_CALL_S = {"list": 10, "send": 15}   # A4578 S2b: timeouts of `cys list` and `cys send`; drain --hard-limit shortens them


def _now():
    return time.strftime("%Y-%m-%dT%H:%M:%S%z")


def _safe(s):
    return re.sub(r"[^A-Za-z0-9._-]", "_", s)[:80]


def _pending_path(target, task_key):
    return os.path.join(PENDING_DIR, f"{_safe(target)}__{_safe(task_key)}.json")


def _ledger_append(event):
    os.makedirs(WK_DIR, exist_ok=True)
    event["ts"] = _now()
    # ★G2(cokacdir 성찰 2026-07-04): 원장(queue.jsonl) 기록 직전 비밀 마스킹 — 값 단위 재귀.
    event = javis_scrub.scrub_obj(event)
    with open(LEDGER, "a", encoding="utf-8") as f:
        f.write(json.dumps(event, ensure_ascii=False) + "\n")


def _write_json_atomic(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = f"{path}.tmp.{os.getpid()}.{uuid.uuid4().hex[:8]}"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(obj, f, ensure_ascii=False, indent=1)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


class _FileLock:
    """mkdir 원자성 기반 락. stale(30초+)은 rename으로 원자적 회수."""

    def __init__(self, path, timeout=5.0, stale_sec=30.0):
        self.path, self.timeout, self.stale_sec = path, timeout, stale_sec

    def __enter__(self):
        deadline = time.time() + self.timeout
        os.makedirs(os.path.dirname(self.path), exist_ok=True)
        while True:
            try:
                os.mkdir(self.path)
                return self
            except FileExistsError:
                try:
                    if time.time() - os.stat(self.path).st_mtime > self.stale_sec:
                        os.rename(self.path, f"{self.path}.stale.{time.time_ns()}")
                        continue
                except OSError:
                    pass
                if time.time() > deadline:
                    raise TimeoutError(f"lock timeout: {self.path}")
                time.sleep(0.02)

    def __exit__(self, *exc):
        try:
            os.rmdir(self.path)
        except OSError:
            pass


def live_target_rows(list_output):
    """★순수 판정(G27): `cys list` 출력 → **비종료** 행의 role 목록.

    종전 가드는 `cys list` **출력 전문**에 target 문자열이 있으면 alive 로 봤다 — 그래서
    `exited=true` 행의 role 토큰(죽은 노드가 남긴 litter 행)에 속아 **죽은 대상에 배달**했다
    (재감사 G27). 행 단위로 파싱해 exited 행을 배제하고, role 열만 후보로 삼는다.
    파싱 형식은 javis_boot_node.cys_list_rows 와 동형(TAB 구분 key=value 열).
    """
    roles = []
    for ln in (list_output or "").splitlines():
        cols = ln.split("\t")
        if not cols or not cols[0].strip().startswith("surface:"):
            continue
        role, exited = None, None
        for c in cols[1:]:
            if "=" not in c:
                continue
            k, v = c.split("=", 1)
            k, v = k.strip(), v.strip()
            if k == "role":
                role = v
            elif k == "exited":
                exited = (v == "true")
        if role and exited is not True:
            roles.append(role)
    return roles


def _target_matches(target, live_roles):
    """대상 role 이 라이브 좌석으로 해소되는가 — **공유 술어 소비**(A1 클래스).

    javis_boot_node.role_matches_requirement 가 단일 정의다(정확일치 + worker 접두만).
    소비 불가(부서 팩 결손) 시에만 동형 폴백 — 조용한 접힘 금지(사유는 호출부가 남긴다).
    """
    try:
        import javis_boot_node as _bn
        return _bn.requirement_satisfied(target, set(live_roles))
    except Exception:
        return any(target == r or (target == "worker" and r.startswith("worker"))
                   for r in live_roles)


def _target_alive(target):
    """zombie 가드. 반환 'alive'|'dead'|'unknown'."""
    override = os.environ.get("JAVIS_WAKEUP_LIVENESS")
    if override in ("alive", "dead"):
        return override
    cys = shutil.which("cys")
    if not cys:
        return "unknown"
    try:
        # ★W3(2026-08-29): liveness 프로브는 관측이다 — 소켓이 죽어 있으면 `cys list` 가
        #   autostart 게이트로 **그 순간의 디스크 바이트**(설치 창이면 반쯤 추출된 cysd)를
        #   라이벌 데몬으로 띄운다. 죽은 데몬은 dead/unknown 판정이 정답이지 부활 트리거가
        #   아니다(javis_org.dept_status 의 동형 봉인 · 회귀 핀 = lib.rs
        #   pack_wakeup_liveness_probe_seals_autostart).
        proc = subprocess.run([cys, "list"], capture_output=True, text=True, timeout=_CALL_S["list"],
                              env={**os.environ, "CYS_NO_AUTOSTART": "1"})
        out = proc.stdout
        # ★★측정 실패 fail-safe(R1 라운드1 2026-08-29 · 드리프트 fail-safe 의 나머지 반쪽):
        #   NO_AUTOSTART 봉인 아래 소켓이 죽어 있으면 실측 `cys list` 는 **stdout 0바이트 +
        #   rc!=0**(에러는 stderr뿐)이다. 아래 드리프트 fail-safe 는 "출력이 있는데 못 읽었다"만
        #   덮어서 이 모양이 'dead' 로 흘렀고, drain 의 zombie 가드가 pending 을 영구 삭제했다 —
        #   단지 **지금 닿지 않을 뿐**인 데몬인데도(자가치유 무음 소실 · 앵커 ③ 인접). 실패한
        #   측정은 죽음의 증거가 아니라 **미측정** = unknown(경고 배달 — 계약: 모듈 docstring).
        #   봉인은 그대로다: 여기서 기동을 유발하지 않고, 판정만 정직하게 강등한다.
        if proc.returncode != 0 or not (out or "").strip():
            sys.stderr.write("[wakeup] cys list 측정 실패(rc=%s · stdout %d바이트) — liveness="
                             "unknown 으로 강등해 배달은 계속한다(자가치유 전멸 방지)\n"
                             % (proc.returncode, len(out or "")))
            return "unknown"
        # ★G27: exited 행 배제 + 공유 술어(정확일치·worker 접두)로 해소. 종전의 전문 정규식
        #   경계 매칭은 '부분일치'는 막았지만 '죽은 행'은 못 막았다 — 두 결함은 다른 축이다.
        rows = live_target_rows(out)
        # ★★파서 드리프트 fail-safe(자가치유 전멸 차단): `cys list` 포맷이 바뀌어 파싱이 0행을
        #   내면 **전 대상이 'dead'** 가 되어 wakeup 배달이 전부 skip 된다 — 주기 자가치유·자율
        #   착수 wake 가 조용히 전멸한다(가장 발견하기 어려운 종류의 사고다). 출력은 있는데 행을
        #   못 뽑았다면 그것은 '대상이 죽었다'가 아니라 **'우리가 못 읽었다'** = unknown 이고,
        #   unknown 은 배달 보류가 아니라 경고 배달이다(계약: 모듈 docstring).
        if not rows and (out or "").strip():
            sys.stderr.write("[wakeup] cys list 파싱 0행(포맷 드리프트?) — liveness=unknown 으로 "
                             "강등해 배달은 계속한다(자가치유 전멸 방지)\n")
            return "unknown"
        return "alive" if _target_matches(target, rows) else "dead"
    except (subprocess.SubprocessError, OSError):
        return "unknown"


def _load_pending(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (FileNotFoundError, json.JSONDecodeError):
        return None


def _severity_of(rec):
    """pending 레코드의 severity — **구버전 레코드(키 부재)는 warn** 으로 읽는다.

    ADR-2 스큐 안전: 팩이 부분 갱신돼 구버전 enqueue 가 만든 pending 이 신버전 drain 을
    만나도 종전과 같은 등급으로 처리돼야 한다(모르는 값도 warn 으로 접어 KeyError 를 만들지
    않는다 — 배달 경로에서 예외를 올리면 그 wakeup 은 영영 배달되지 않는다).
    """
    sev = (rec or {}).get("severity")
    return sev if sev in _SEV_RANK else _SEV_DEFAULT


def _max_severity(a, b):
    """★T-0147-2 I6 — severity 는 **상승만** 한다(절대 하강 금지).

    코얼레싱은 "같은 (target, task_key) 를 1건으로 접는" 연산인데, 나중 도착한 warn 이 앞선
    critical 을 덮으면 **치명 신호가 병합에 먹혀 영영 안 보인다**. 병합은 정보를 줄여도 되지만
    등급을 낮춰서는 안 된다.
    """
    return a if _SEV_RANK[a] >= _SEV_RANK[b] else b


def cmd_enqueue(a):
    payload = json.loads(a.payload) if a.payload else {}
    path = _pending_path(a.to, a.task)
    lock = _QueueLock(os.path.dirname(PENDING_DIR), 8.0)   # A4578 S2b r2: the one queue lock (was this record's own)
    with lock:
        cur = _load_pending(path)
        if cur:
            # 멱등키: 같은 키의 요청은 중복 없이 억제
            if a.idempotency_key and a.idempotency_key in cur.get("idempotency_keys", []):
                _ledger_append({"event": "suppressed", "target": a.to, "task_key": a.task,
                                "idempotency_key": a.idempotency_key, "wakeup_id": cur["id"]})
                print(json.dumps({"result": "suppressed", "id": cur["id"]}, ensure_ascii=False))
                return EXIT_OK
        if a.idempotency_key and os.path.isdir(PENDING_DIR):   # A4578 S2b r5 M1: the key also across this task's other generations and claims
            for n in _record_names(os.path.basename(path)[:-len(".json")]):   # r6: the shared filter (no temp, lock or other entry)
                sib = _load_pending(os.path.join(PENDING_DIR, n))
                if sib and (sib.get("target"), sib.get("task_key")) == (a.to, a.task) and a.idempotency_key in (sib.get("idempotency_keys") or []):
                    _ledger_append({"event": "suppressed", "target": a.to, "task_key": a.task,
                                    "idempotency_key": a.idempotency_key, "wakeup_id": sib.get("id")})
                    print(json.dumps({"result": "suppressed", "id": sib.get("id")}, ensure_ascii=False))
                    return EXIT_OK
        if cur and cur.get(PARK_MARK):
            # ★(0.14.31 · 성찰 Q4) 이 슬롯의 레코드는 이미 **수락된 세대**다 — 데몬이 exit 0 으로
            #   받았고 내구만 미확정이며, 보관 이동이 실패해 표식만 남았다. 종전에는 후속 요청이
            #   여기에 **병합**돼 `coalesced` 로 성공 처리됐는데 drain 은 표식 레코드를 영구히
            #   건너뛴다 — 같은 (target, task) 채널의 모든 후속 wakeup 이 무성으로 유실됐다.
            #   위의 멱등키 억제는 그대로 옳다(그 사건은 정말 수락됐다). 그 밖의 요청은 세대를
            #   가른다: 수락 세대를 슬롯 밖으로 옮긴 뒤 새 레코드를 만든다. 옮기지 못하면 이
            #   요청을 성공으로 답하지 않는다(rc≠0 → 호출자가 seen 을 되돌려 다음 주기에 다시 온다).
            state, where = _split_accepted_generation(path, cur)
            if state == "failed":
                _ledger_append({"event": "enqueue_refused", "target": a.to, "task_key": a.task,
                                "idempotency_key": a.idempotency_key,
                                "blocked_by": cur["id"], "reason": a.reason,
                                "why": "수락 세대(내구 미확정 표식)를 슬롯 밖으로 옮기지 못했다 — "
                                       "병합하면 이 요청은 drain 이 영구히 건너뛴다(유실)"})
                print(json.dumps({"result": "refused", "reason": "accepted_generation_stuck",
                                  "blocked_by": cur["id"]}, ensure_ascii=False))
                return EXIT_PARK_FAILED
            _ledger_append({"event": "generation_split", "target": a.to, "task_key": a.task,
                            "accepted_wakeup_id": cur["id"], "park_state": state,
                            "moved_to": where})
            cur = None
        if cur:
            # 코얼레싱: 최신 reason으로 갱신, payload 얕은 병합, count 증가
            cur["coalesced_count"] = cur.get("coalesced_count", 0) + 1
            cur["reason"] = a.reason
            cur["payload"] = {**cur.get("payload", {}), **payload}
            # ★T-0147-2 I6 — severity 는 최대치로 **상승만**(`_max_severity` 주석 참조).
            cur["severity"] = _max_severity(_severity_of(cur), a.severity)
            if a.idempotency_key:
                cur.setdefault("idempotency_keys", []).append(a.idempotency_key)
            cur["updated_at"] = _now()
            if getattr(a, "retain", False):
                cur["retain"] = True
            _write_json_atomic(path, cur)
            _ledger_append({"event": "coalesced", "target": a.to, "task_key": a.task,
                            "wakeup_id": cur["id"], "coalesced_count": cur["coalesced_count"],
                            "severity": cur["severity"]})
            print(json.dumps({"result": "coalesced", "id": cur["id"],
                              "coalesced_count": cur["coalesced_count"],
                              "severity": cur["severity"]}, ensure_ascii=False))
            return EXIT_OK
        rec = {
            "id": f"W-{uuid.uuid4().hex[:10]}",
            "target": a.to,
            "task_key": a.task,
            "reason": a.reason,
            "payload": payload,
            "severity": a.severity,   # ★T-0147-2 I6 (기본 warn — 구 호출부는 무변경으로 종전 등급)
            "idempotency_keys": [a.idempotency_key] if a.idempotency_key else [],
            "coalesced_count": 0,
            "queued_at": _now(),
            "queued_ns": time.time_ns(),   # 0.15.6 G1 (R4 M3): orders a task's generations inside one second
            "updated_at": _now(),
        }
        if getattr(a, "retain", False):
            rec["retain"] = True   # A4578 S2b M3: kept on a dead target and on fast-fail by every drain; removed only when delivered
        _write_json_atomic(path, rec)
        _ledger_append({"event": "queued", "target": a.to, "task_key": a.task,
                        "wakeup_id": rec["id"], "reason": a.reason, "severity": rec["severity"]})
        print(json.dumps({"result": "queued", "id": rec["id"],
                          "severity": rec["severity"]}, ensure_ascii=False))
        return EXIT_OK


def _as_text(blob):
    """bytes → str(utf-8 · 치환) · str → 그대로 · None → ""."""
    if blob is None:
        return ""
    if isinstance(blob, bytes):
        return blob.decode("utf-8", errors="replace")
    return blob


def _echo_captured(cp):
    """★(0.14.31 · 성찰 Q9) 캡처한 CLI 출력을 사람에게 흘려 준다 — **표시 오류를 배달 사실과
    격리**한다. 종전에는 이 echo 가 `subprocess.run` 과 같은 try 안에 있었고 `UnicodeEncodeError`
    (ValueError 계열)는 except 절에 잡히지 않아 drain 이 통째로 죽었다: `cys send --queued` 는
    이미 성공했는데 pending 이 남아 다음 drain 이 **같은 wakeup 을 재전송**했다(Windows cp949
    콘솔 · 데몬 응답의 `·`/한글). 여기서 실패하면 ASCII 한 줄만 남기고 계속 간다."""
    for stream, blob in ((sys.stdout, getattr(cp, "stdout", None)),
                         (sys.stderr, getattr(cp, "stderr", None))):
        if not blob:
            continue
        try:
            stream.write(_as_text(blob))
            stream.flush()
        except (UnicodeError, OSError, ValueError):
            try:
                sys.stderr.write("warn: captured cys output is not displayable on this console "
                                 "(encoding) - delivery verdict unaffected\n")
            except Exception:  # noqa: BLE001 — 표시는 부수 효과다
                pass


def _isolate_console_encoding():
    """★(0.14.31 · 성찰 Q9) 콘솔이 UTF-8 이 아니어도(Windows cp949 · C 로캘) 한글·기호 출력이
    프로세스를 죽이지 않게 한다 — 표시는 부수 효과이고 배달 사실은 원장·pending 파일이 말한다."""
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(errors="backslashreplace")
        except (AttributeError, ValueError, OSError):
            pass


# javis_snapshot 소비 — 리네임 시 동반 수정
def _durable_verdict(cp):
    """`cys send --queued` 출력에서 내구 표식을 읽는다 — True(내구) · False(미확정) · None(미상).

    구 데몬·구 CLI 는 이 표식을 **아예 내지 않는다**(키 부재 = 스큐). 그때 `None` 을 돌려
    종전 동작(삭제)을 유지한다 — '부재 ≠ 부정'. 표식이 있고 false 일 때만 보관 경로로 간다.
    """
    # ★(0.14.31 · 성찰 Q9) 응답은 **바이트**로 받는다(`text=True` 금지) — 로캘 디코딩은 여기서
    #   `errors="replace"` 로 하며 판정 토큰은 ASCII 라 치환 문자에 영향받지 않는다. str 도 받는다
    #   (javis_snapshot 등 구 호출부 호환).
    out = _as_text(getattr(cp, "stdout", None))
    err = _as_text(getattr(cp, "stderr", None))
    blob = f"{out}\n{err}".lower()
    if "durable=false" in blob:
        return False
    if "durable=true" in blob:
        return True
    return None


# 수락됐으나 내구 미확정인 레코드의 표식(값 = 표식 시각). 이 키가 있으면 drain 은 그 레코드를
# **재전송 대상에서 뺀다** — 큐에 멱등 키가 없어 재전송은 곧 중복 배달이기 때문이다(폭주 ①).
PARK_MARK = "delivered_unconfirmed_at"


def _park_unconfirmed(path, rec):
    """내구 미확정 배달의 원본을 처리한다. 반환 = `(상태, 경로)`.

    상태는 셋이며 **원장에 그대로 적힌다**(사실을 뭉개지 않는다):
      · `"parked"`  — `unconfirmed/` 로 옮겼다(원본은 pending 에 없다).
      · `"marked"`  — 이동은 실패했지만 원본에 [`PARK_MARK`] 를 영속화했다. pending 에 남되
                      다음 drain 이 **재전송하지 않는다**.
      · `"failed"`  — 표식조차 남기지 못했다(원본 파일 자체가 잡혀 있다). 다음 drain 이 같은
                      digest 를 **재전송한다** — 그 사실을 숨기지 않고 그대로 적는다.

    ★(0.14.31 · 수렴 R2 · reviewer-claude minor + reviewer-codex F2) 종전에는 ⓐ `os.makedirs` 가
    try 밖이라 여기서 OSError 가 나면 `cmd_drain` 이 통째로 예외 종료했고(이미 `cys send --queued`
    는 성공한 뒤다 → 다음 drain 이 같은 digest 를 재전송 = 중복 배달), ⓑ `os.replace` 실패 시
    **원본 경로를 그대로 돌려주어** 원장에는 `delivered_unconfirmed{parked:<pending 경로>}` 가
    남는데 파일은 여전히 pending 에 있었다(원장은 '보관했다'고 말하는데 실제로는 재전송 대기).
    """
    # 경로는 **호출 시점의** WK_DIR 에서 파생한다(검체 하네스가 WK_DIR 을 스크래치로 갈아끼운다).
    try:
        parked_dir = os.path.join(WK_DIR, "unconfirmed")
        os.makedirs(parked_dir, exist_ok=True)
        dest = os.path.join(parked_dir, f"{_safe(rec.get('id') or 'w')}.json")
        os.replace(path, dest)
        return ("parked", dest)
    except OSError:
        # 이동 실패는 삭제로 접지 않는다 — 원본을 그 자리에 두는 편이 유실보다 낫다.
        # 대신 **재전송 대상에서 빼는 표식**을 영속화한다(그것이 실패해야 비로소 재전송 위험이다).
        pass
    try:
        marked = dict(rec)
        marked[PARK_MARK] = _now()
        _write_json_atomic(path, marked)
        return ("marked", path)
    except OSError:
        return ("failed", path)


def _split_accepted_generation(path, rec):
    """★(0.14.31 · 성찰 Q4) 수락 세대(표식 레코드)를 pending **슬롯** 밖으로 — `(상태, 경로)`.

      ① 보관소(`unconfirmed/`)로 이동을 다시 시도한다(원래 가려던 곳 · 성공하면 `"parked"`).
      ② 실패하면 **같은 디렉터리 안에서** 세대 접미 이름으로 비켜 세운다(`"sidestepped"`) —
         디렉터리 내 rename 은 보관소의 makedirs/replace 실패와 독립이다. 표식은 그대로라
         drain 은 여전히 건너뛰고 `list`/`cancel` 은 여전히 본다(사람이 처분할 수 있다).
      ③ 그것도 실패하면 `"failed"` — 호출자는 새 요청을 **성공 처리하지 않는다**.
    """
    state, where = _park_unconfirmed(path, rec)
    if state == "parked":
        return state, where
    try:
        alt = f"{path[:-len('.json')]}.accepted-{uuid.uuid4().hex[:8]}.json"
        os.replace(path, alt)
        return "sidestepped", alt
    except OSError:
        return "failed", path


_REC_TAIL = r"(?:\+[A-Za-z0-9._-]+\+\d+|\.accepted-[0-9a-f]{8})?\.json(?:\.inflight-\d+)?"


def _record_names(stem=None):
    """A4578 S2b r6: the ONE candidate filter of enqueue's key scan, drain and recovery - regular files (lstat: no link followed) named
    <name>.json, <name>+<W-id>+<n>.json, <name>.accepted-<hex>.json, or one of these + .inflight-<pid>; temp, lock, stale-lock and other
    entries are skipped. `stem`: only that <name>'s records."""
    pat, out = re.compile((re.escape(stem) if stem else ".+?") + _REC_TAIL), []
    for n in sorted(os.listdir(PENDING_DIR)) if os.path.isdir(PENDING_DIR) else []:
        try:
            if pat.fullmatch(n) and stat.S_ISREG(os.lstat(os.path.join(PENDING_DIR, n)).st_mode):
                out.append(n)
        except OSError:
            continue
    return out


def _iter_pending():
    out = []
    for name in _record_names():
        if name.endswith(".json"):   # A4578 S2b r6: published records only (a claim, <name>.json.inflight-<pid>, is not pending)
            rec = _load_pending(os.path.join(PENDING_DIR, name))
            if rec:
                out.append((os.path.join(PENDING_DIR, name), rec))
    return out


def cmd_list(a):
    rows = [rec for _, rec in _iter_pending()]
    print(json.dumps(rows, ensure_ascii=False, indent=1))
    return EXIT_OK


def _build_send_message(rec):
    n = rec.get("coalesced_count", 0)
    merged = f" (병합 {n}건)" if n else ""
    return (f"[wakeup {rec['id']}] task={rec['task_key']} reason={rec['reason']}{merged} "
            f"payload={json.dumps(rec.get('payload', {}), ensure_ascii=False)}")


def _fold_reason(reason):
    """digest 항목의 근거 **1줄** — 개행을 공백으로 접고 상한 초과분만 절단한다.

    요약하지 않는다(설계 I6 "뭉개기 금지"). 자를 때는 잘랐다는 사실을 `…` 로 남긴다 —
    조용한 절삭은 수신자가 "이게 전부"라고 오해하게 만든다.
    """
    s = " ".join(str(reason or "").split())
    return s if len(s) <= _DIGEST_REASON_MAX else s[:_DIGEST_REASON_MAX] + "…"


def _digest_sort_key(rec, top=None):
    """digest 항목 정렬 — severity 내림차순(critical 먼저) → task_key 오름차순.

    결정론이 목적이다: 같은 pending 집합은 언제 접어도 같은 본문을 내야 데몬 에코·원장 대조·
    회귀 테스트가 성립한다. 심각한 것을 먼저 읽히게 두는 것은 수신자(사람·LLM) 배려다.
    0.15.6 G1 (R4 M3, HEAD-RULING-S2B-R4-PLAN-712.md Q1): a task ranks by the highest severity among its generations in
    this digest (`top`: task_key -> rank); inside a task the generations go oldest first (queued_at, then queued_ns, then id).
    """
    ns = rec.get("queued_ns")
    rank = (top or {}).get(rec.get("task_key"), _SEV_RANK[_severity_of(rec)])
    return (-rank, rec.get("task_key") or "", rec.get("queued_at") or "", ns if isinstance(ns, int) else 0, rec.get("id") or "")


def _build_digest_message(target, recs):
    """★T-0147-2 층1 I6 — 같은 target 의 N건을 **1 push** 로 접는다.

    · 단건이면 `_build_send_message` 포맷 **그대로**다(무회귀 — 기존 테스트·운영 습관 보존).
    · 2건 이상이면 첫 줄 `[wakeup digest <N>건] target=<target>` + 항목 1줄씩.

    ★데몬 계약(설계 §2 층3 A3′ 상태머신): 데몬은 배달된 텍스트에서 `W-<hex>` 토큰을 **전부**
      뽑아 `queue.delivered` 이벤트로 에코한다. 그 이벤트가 critical 티어의 유일한 Inject-ack
      (= disarm 근거)이므로, **병합된 전 항목의 W-id 가 본문에 리터럴로 남아야 한다**.
      id 를 요약·생략하면 ack 가 영영 오지 않아 critical edge 가 disarm 되지 않는다.
    ★critical 필드 보존(설계 I6): 항목마다 task_key·severity·근거 1줄을 병기한다. payload 는
      비어있지 않을 때만 줄 끝에 붙여 단건 포맷과 정보량을 맞춘다.

    `recs` 는 호출부가 `_digest_sort_key` 로 정렬해 넘긴다(정렬 책임을 한 곳에 둔다).
    """
    if len(recs) == 1:
        return _build_send_message(recs[0])
    lines = [f"[wakeup digest {len(recs)}건] target={target}"]
    for rec in recs:
        line = (f"- [{rec['id']}] sev={_severity_of(rec)} task={rec.get('task_key')} queued={rec.get('queued_at')} "
                f"reason={_fold_reason(rec.get('reason'))}")
        payload = rec.get("payload") or {}
        if payload:
            line += " payload=%s" % json.dumps(payload, ensure_ascii=False)
        lines.append(line)
    return "\n".join(lines)


# ★G13(cokacdir 성찰 2026-07-04): 연속 배달실패 카운터 + fast-fail — hang/유령 대상 무한
#   재시도('idle 5분' 산문 규칙뿐이던 갭)를 결정론으로 차단. 임계 도달 시 pending 종결 +
#   카운터 리셋(이후 재큐잉은 깨끗한 재시도 — 자가 회복·수동 리셋 불요).
FAILCOUNT = os.path.join(WK_DIR, "failcount.json")


def _load_failcount():
    try:
        with open(FAILCOUNT, encoding="utf-8") as f:
            return json.load(f)
    except (FileNotFoundError, json.JSONDecodeError):
        return {}


def _bump_failcount(target, reset=False):
    with _FileLock(FAILCOUNT + ".lock"):
        fc = _load_failcount()
        fc[target] = 0 if reset else fc.get(target, 0) + 1
        _write_json_atomic(FAILCOUNT, fc)
        return fc[target]


def cmd_cancel(a):
    """★운영계약 §9-7 항목 11(b) — pending wake 를 **실제로** 취소·삭제한다.

    종전에는 취소 인터페이스가 없어(§11-18) "해제 전까지 drain --deliver 를 실행하지
    않는 것"이 취소의 집행이었다 — 사람의 규율뿐이라 누군가 한 번 실행하면 끝이었다.

    선택자(--target / --task / --idempotency-key) 가 하나도 없으면 거부한다 —
    전량 취소는 **--all 명시로만** 한다(오조작 전면 삭제 차단).
    취소는 관측·안전 조작이므로 **정지 중에도 허용**된다(재점화 위험을 줄이는 방향).
    """
    if not (a.target or a.task or a.idempotency_key or a.all):
        print("usage: cancel 은 --target / --task / --idempotency-key 중 하나 이상, 또는 "
              "--all 을 명시해야 한다(전량 오삭제 차단).", file=sys.stderr)
        return EXIT_USAGE
    wk = os.path.dirname(PENDING_DIR)
    if not os.path.isdir(wk):   # A4578 S2b r5 M4: no queue folder = nothing to cancel; nothing scanned, locked or made
        print("nothing to cancel")
        return EXIT_EMPTY
    try:   # A4578 S2b r4 M0: select AND remove under the one queue lock
        with _QueueLock(wk, 8.0):
            return _cancel_locked(a)
    except TimeoutError as e:
        print("cancel failed: %s" % e, file=sys.stderr)
        return EXIT_EMPTY


def _cancel_locked(a):
    hit = []
    for path, rec in _iter_pending():
        if a.target and rec.get("target") != a.target:
            continue
        if a.task and rec.get("task_key") != a.task:
            continue
        if a.idempotency_key and a.idempotency_key not in (rec.get("idempotency_keys") or []):
            continue
        hit.append((path, rec))
    if not hit:
        print("nothing to cancel")
        return EXIT_EMPTY
    cancelled = []
    for path, rec in hit:
        try:
            os.remove(path)
        except OSError as e:
            print("cancel failed: %s — %s" % (rec.get("id"), e), file=sys.stderr)
            continue
        _ledger_append({"event": "cancelled", "target": rec.get("target"),
                        "task_key": rec.get("task_key"), "wakeup_id": rec.get("id"),
                        "why": a.reason or "manual cancel"})
        cancelled.append(rec.get("id"))
        print("cancelled: %s → %s (task=%s)"
              % (rec.get("id"), rec.get("target"), rec.get("task_key")))
    print(json.dumps({"cancelled": len(cancelled), "ids": cancelled}, ensure_ascii=False))
    return EXIT_OK if cancelled else EXIT_EMPTY


def _cut_at_hard_limit():
    print("[wakeup] drain cut at its hard limit", file=sys.stderr, flush=True)
    os._exit(1)   # the locks go with the process; its claims are put back by the next drain (_Claims.recover)


class _QueueLock:
    """A4578 S2b r2 F1: the ONE lock of a queue - flock (POSIX) or msvcrt.locking (Windows) on <queue>/queue.lock; r4: held only for a short
    write (enqueue, cancel, a drain's claim and acknowledgement), never across `cys list` or `cys send`; also a drain's drain-<pid>.alive. The
    kernel drops it with the process (no stale reclaim). Busy past `timeout` s = TimeoutError."""

    def __init__(self, wk, timeout, name="queue.lock"):
        self.path, self.timeout, self.f = os.path.join(wk, name), timeout, None

    def __enter__(self):
        os.makedirs(os.path.dirname(self.path), exist_ok=True)
        self.f, deadline = open(self.path, "a+b"), time.time() + self.timeout
        while True:
            try:
                if os.name == "nt":
                    import msvcrt
                    self.f.seek(0)
                    msvcrt.locking(self.f.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(self.f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                return self
            except OSError:
                if time.time() >= deadline:
                    self.f.close()
                    raise TimeoutError("queue lock busy: %s" % self.path)
                time.sleep(0.02)

    def __exit__(self, *exc):
        self.f.close()   # closing the handle drops the lock


class _Claims:
    """A4578 S2b r4 (way A, HEAD-RULING-S2B-R4-A-712.md): claim() renames <name>.json to <name>.json.inflight-<pid> under the queue lock; the send
    runs unlocked; ack() removes a claim under the lock; close() puts back what is still claimed - to <name>.json, or beside a newer record as
    <name>+<W-id>+<n>.json (never over any file, never merged). drain-<pid>.alive, locked for the drain's life, tells a crashed drain's claims (recover()
    puts them back) from a running one's. A crash after the daemon took a send and before its ack sends it again (carried, S3)."""

    def __init__(self, wk):
        self.wk, self.held, self.alive = wk, {}, None

    def recover(self):   # under the queue lock, before this drain's own alive lock
        for name in _record_names():   # r6: the shared filter
            m = re.match(r"(.+\.json)\.inflight-(\d+)$", name)
            if not m:
                continue
            try:
                probe = _QueueLock(self.wk, 0, "drain-%s.alive" % m.group(2)).__enter__()
            except TimeoutError:
                continue   # its drain still runs
            probe.__exit__(None, None, None)
            c = os.path.join(PENDING_DIR, name)
            back = self._back(c, os.path.join(PENDING_DIR, m.group(1)), _load_pending(c) or {})
            with contextlib.suppress(OSError):
                os.remove(probe.path)
            if back != c:   # 0.15.6 G3: a put-back that failed is logged as put_back_failed (the claim stays), never as recovered
                _ledger_append({"event": "claim_recovered", "claim": name})

    def claim(self, path, rec):   # under the queue lock
        if self.alive is None:
            self.alive = _QueueLock(self.wk, 0, "drain-%d.alive" % os.getpid()).__enter__()
        c = "%s.inflight-%d" % (path, os.getpid())
        os.replace(path, c)
        self.held[c] = (path, rec)
        return c

    def ack(self, c):   # delivered, or skipped (dead target, fast-fail); a dry run holds no claim
        with _QueueLock(self.wk, 8.0):
            if self.held.pop(c, None):
                os.remove(c)

    def _back(self, c, path, rec):   # r5 M2, under the queue lock: never over an occupied path; a generation has its own namespace ("+" is never
        dest, n = path, 0            # in a task's file name, _safe); the real path is logged when it is not <name>.json
        while True:                  # 0.15.6 G3 (R5 M3): published with no replace - any entry, a dangling link included, is never replaced
            try:
                if os.name == "nt":
                    os.rename(c, dest)           # Windows: rename refuses an existing name
                else:
                    os.link(c, dest)             # POSIX: link refuses any existing entry and follows no link
                    try:
                        os.remove(c)
                    except OSError:
                        os.remove(dest)          # one record, one name
                        raise
                break
            except FileExistsError:
                dest, n = "%s+%s+%d.json" % (path[:-len(".json")], _safe(rec.get("id") or "w"), n), n + 1
            except OSError as e:             # the claim stays; a later drain's recovery puts it back
                _ledger_append({"event": "put_back_failed", "wakeup_id": rec.get("id"), "claim": os.path.basename(c), "error": str(e)[:200]})
                return c
        if dest != path:
            _ledger_append({"event": "put_back_beside", "wakeup_id": rec.get("id"), "restored": os.path.basename(dest)})
        return dest

    def close(self):
        if self.held or self.alive:
            with _QueueLock(self.wk, 8.0):
                for c, (path, rec) in sorted(self.held.items()):
                    self._back(c, path, rec)
                self.held.clear()
                if self.alive:
                    self.alive.__exit__(None, None, None)
                    with contextlib.suppress(OSError):
                        os.remove(self.alive.path)


def _detach_nt(argv, popen=subprocess.Popen):
    """Windows (S2B-WIN-DRAIN): the same drain in a child without a window, in its own group, that holds none of the hook's handles (it writes to
    this run's log); this process ends at once. If the harness kills the child, its claims are put back by the next drain."""
    rest = [x for x in argv if x != "--detach-session"]
    child = popen([sys.executable, "-I", "-B", os.path.abspath(__file__)] + rest, stdin=subprocess.DEVNULL, stdout=sys.stdout, stderr=sys.stderr,
                  close_fds=True, creationflags=0x08000000 | 0x00000200)   # CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    print("detached %d" % child.pid, flush=True)
    return EXIT_OK


def _lane_pipe(pack, home, p=os.path):
    """Windows: the pipe of the lane whose pack this is (lib.rs default_socket_path, dept_socket_path), None = no lane's pack."""
    pack = p.normcase(p.normpath(pack))
    name, head = p.basename(pack), "pack-dept-"
    if p.dirname(pack) != p.normcase(p.join(home, ".cys")) or not (name == "pack" or name.startswith(head) and name != head):
        return None
    return "\\\\.\\pipe\\cys" + ("" if name == "pack" else "-dept-" + name[len(head):])


def _lane_binding(pack, sock):
    """A4578 S2b M2 (r2): "same" only on a POSITIVE match (samefile, else the exact path) with the lane's own socket - pack-dept-<n>:
    ~/.local/state/cys-dept-<n>/cys.sock (lib.rs dept_socket_path); base pack ~/.cys/pack: the base default (lib.rs default_socket_path:
    ~/.local/state/cys/cys.sock; $XDG_STATE_HOME/cys/cys.sock on Linux). "other" or "unknown" = not this lane's."""
    home, pack = os.path.expanduser("~"), os.path.normpath(pack)
    if os.name == "nt":
        own = _lane_pipe(pack, home)
        return "unknown" if not sock or not own else "same" if os.path.normcase(sock) == own else "other"
    name = os.path.basename(pack)
    if not sock or os.path.dirname(pack) != os.path.join(home, ".cys"):
        return "unknown"
    if name.startswith("pack-dept-"):
        own = os.path.join(home, ".local", "state", "cys-dept-" + name[len("pack-dept-"):], "cys.sock")
    elif name == "pack":
        state = sys.platform.startswith("linux") and os.environ.get("XDG_STATE_HOME") or os.path.join(home, ".local", "state")
        own = os.path.join(state, "cys", "cys.sock")
    else:
        return "unknown"
    try:
        return "same" if os.path.samefile(sock, own) else "other"
    except OSError:
        return "same" if os.path.normpath(sock) == own else "other"


def cmd_drain(a):
    """A4578 S2b r4: no drain holds the queue lock across `cys list` or `cys send` (_Claims); drains share a queue by claims. No queue folder =
    nothing is locked, scanned or made."""
    wk = os.path.dirname(PENDING_DIR)
    cl = _Claims(wk)
    try:
        return _drain_locked(a, wk if os.path.isdir(wk) else None, cl)
    finally:
        cl.close()


def _drain_locked(a, wk, cl):
    """★T-0147-2 층1 I6 — **target 별 digest 배달**(종전: pending 1건당 cys send 1회).

    종전 루프는 pending N건이면 master stdin 에 N개의 메시지를 꽂았다. 그 자체가 wakeup
    홍수의 마지막 증폭단이었다(설계 §0-2: queued 1030 / coalesced 0). 여기서 N→1 로 접는다.

    무회귀 계약:
      · 단건이면 메시지 포맷·원장·stdout 이 종전과 동일하다(digest 원장 레코드도 남기지 않는다).
      · stdout JSON 의 `delivered` 는 **병합된 항목 수**다(digest 1건이 3항목이면 3).
        게이트(`javis_report_gate.Runner.drain`)가 이 숫자로 배달 성공을 판정하므로 의미를
        바꾸면 배달 성공이 실패로 뒤집힌다.
      · zombie 가드(G27)·fast-fail 임계(G13)·원장 마스킹(G2)·exit code 전부 유지.
    A4578 S2b flags (the master's SessionStart hook), help in main(); a run cut by --hard-limit may send an item again next start.
    """
    keep, cap = getattr(a, "keep_on_fail", False), getattr(a, "max", None)
    if getattr(a, "detach_session", False) and os.name == "nt":
        return _detach_nt(sys.argv[1:])
    if getattr(a, "detach_session", False):
        if hasattr(os, "setsid") and os.getpgid(0) != os.getpid():   # a group leader cannot setsid (EPERM), and is out of the group
            os.setsid()
        print("detached %d" % os.getpid(), flush=True)
    if getattr(a, "hard_limit", None):
        _CALL_S.update(list=3, send=5)
        cut = threading.Timer(a.hard_limit, _cut_at_hard_limit)
        cut.daemon = True
        cut.start()
    sock = os.environ.get("AITERM_SOCKET", "")
    if getattr(a, "require_lane", False) and _lane_binding(ROOT, sock) != "same":
        print("pack %s and endpoint %s are not one lane (%s) - notices kept" % (ROOT, sock or "-", _lane_binding(ROOT, sock)))
        return EXIT_EMPTY
    # ★운영계약 §9-7 항목 11(a): 배달 **전에** kill-switch 2경로를 확인한다.
    #   드라이런(--deliver 없음)은 관측이므로 정지 중에도 허용한다(§9-4 허용 범위).
    if getattr(a, "deliver", False):
        paused, evidence = paused_evidence()
        if paused:
            if wk:   # A4578 S2b r2 M1a: no queue folder = no ledger line (it would make the folder)
                _ledger_append({"event": "deliver_refused_paused",
                                "target": getattr(a, "target", None), "evidence": evidence})
            print("refused: AUTOPILOT_PAUSED — 정지 중에는 wake 를 배달하지 않는다"
                  "(자율 루프 재점화 차단 · 운영계약 §9-4·§9-7-11). 근거: %s"
                  % "; ".join(evidence), file=sys.stderr)
            print(json.dumps({"delivered": 0, "skipped": 0, "refused": "paused",
                              "evidence": evidence}, ensure_ascii=False))
            return EXIT_PAUSED
    if wk is None:
        print("nothing pending")   # A4578 S2b r2 M1a: no queue folder = an empty snapshot, before any scan
        return EXIT_EMPTY
    fastfail_max = int(os.environ.get("JAVIS_FASTFAIL_MAX", "3"))
    # ★(0.14.31 · 수렴 R2 · reviewer-codex F2) 이미 수락됐으나 내구 미확정으로 표식된 레코드는
    #   **재전송 대상이 아니다**. 큐에 멱등 키가 없어 재전송은 곧 중복 배달이다(정본 §7 위험 ①).
    #   `cancel`·`list` 는 종전대로 이 레코드도 본다(사람이 처분할 수 있어야 한다).
    with _QueueLock(wk, 8.0):   # A4578 S2b r4: recover, snapshot and claim under the queue lock (milliseconds); list and send run unlocked
        if a.deliver:
            cl.recover()
        pending = [(pp, rr) for pp, rr in _iter_pending() if not rr.get(PARK_MARK)]
        if a.target:
            pending = [(p, r) for p, r in pending if r["target"] == a.target]
        if not pending:
            print("nothing pending")
            return EXIT_EMPTY
        # target 별 그룹. 삽입 순서 = `_iter_pending` 의 파일명 정렬 순서라 그룹 순회도 결정론이다.
        groups = {}
        for path, rec in pending:
            groups.setdefault(rec["target"], []).append((path, rec))
        for target, items in groups.items():   # r4: --max before the claim (a drain claims only what it may send); a dry run claims nothing
            if cap:
                items = sorted(items, key=lambda pr: (pr[1].get("queued_at") or "", pr[0]))[:cap]
            groups[target] = [(cl.claim(p, r), r) for p, r in items] if a.deliver else items
    delivered = skipped = 0
    for target, items in groups.items():
        # 생존 판정은 **target 당 1회**(종전 pending 당 1회) — 판정 기준·강등 규칙은 그대로이고
        # 같은 target 을 같은 순간에 두 번 묻지 않을 뿐이다(`cys list` 호출도 N→1).
        alive = _target_alive(target)
        durable = None  # 이 target 의 내구 표식(True·False·None=미상) — 그룹마다 새로 판정한다
        if keep and alive != "alive":
            print(f"kept {len(items)} pending: {target} is {alive}")
            continue
        if alive == "dead":
            # zombie 가드: 죽은 대상에 배달/병합 유지 금지 → skipped로 종결(pending 제거)
            for path, rec in items:
                if rec.get("retain") or not a.deliver:
                    continue   # A4578 S2b M3 (r2: a dry run too): a retained or previewed notice stays (r4: put back by close)
                cl.ack(path)
                _ledger_append({"event": "skipped", "target": target, "wakeup_id": rec["id"],
                                "why": "target_dead(zombie guard)"})
                print(f"skipped (대상 사망): {rec['id']} → {target}")
                skipped += 1
            continue
        top = {}
        for _p, r in items:
            top[r.get("task_key")] = max(top.get(r.get("task_key"), 0), _SEV_RANK[_severity_of(r)])
        items.sort(key=lambda pr: _digest_sort_key(pr[1], top))
        msg = _build_digest_message(target, [rec for _p, rec in items])
        cmd = ["cys", "send", "--queued", "--to", target, msg]
        if a.deliver:
            if alive == "unknown":
                print(f"warn: {target} 생존 미확인 상태로 배달 시도", file=sys.stderr)
            try:
                # ★(triage 2026-09-08 · codex major M10) 출력을 **읽는다**. `cys send --queued` 는
                #   데몬의 `durable:false`(큐 WAL 저장 실패)를 stdout 조각 `· durable=false` 와
                #   stderr 경고로만 알리고 **exit 0** 이다(항목은 메모리 큐에 있고 다음 틱이 재시도
                #   하므로 비0 은 중복 배달을 부른다 — CLI 쪽 설계는 타당하다). 종전에는 소비자가
                #   반환코드만 보고 성공으로 처리해 원본 pending 을 즉시 지웠다: 데몬이 WAL 재시도
                #   전에 죽으면 그 wakeup 은 **양쪽 어디에도 없다**(메시지 유실).
                # ★(0.14.31 · 성찰 Q9) **바이트**로 받는다 — `text=True` 는 로캘(cp949 등)로
                #   디코딩하다 `UnicodeDecodeError` 를 `run()` 안에서 올렸고, 그것은 아래 except 에
                #   잡히지 않아 drain 이 죽었다(전송은 이미 성공 → pending 잔존 → 재전송 = 중복).
                cp = subprocess.run(cmd, check=True, timeout=_CALL_S["send"], capture_output=True)
                if _load_failcount().get(target):
                    _bump_failcount(target, reset=True)  # 성공 = 연속실패 해소
            except (subprocess.SubprocessError, OSError, FileNotFoundError) as e:
                # ★digest 는 배달 **1회**다 — 실패도 1회로 센다(항목 수만큼 세면 pending 이 많은
                #   target 이 첫 실패에서 곧장 임계를 넘어 전 항목을 잃는다).
                streak = _bump_failcount(target)
                if streak >= fastfail_max and not keep:
                    # ★G13 fast-fail: 임계 도달 — pending 종결(무한 재시도 차단)·카운터 리셋
                    for path, rec in items:
                        if rec.get("retain"):
                            continue   # A4578 S2b r4: put back by close
                        cl.ack(path)
                        _ledger_append({"event": "skipped", "target": target,
                                        "wakeup_id": rec["id"],
                                        "why": f"fast-fail(연속 {streak}회 배달실패)"})
                        print(f"skipped (fast-fail {streak}회): {rec['id']} → {target}",
                              file=sys.stderr)
                        skipped += 1
                    _bump_failcount(target, reset=True)
                    continue
                for _path, rec in items:
                    _ledger_append({"event": "deliver_failed", "target": target,
                                    "wakeup_id": rec["id"], "why": str(e), "fail_streak": streak})
                    print(f"deliver failed (pending 유지·연속 {streak}회): {rec['id']} — {e}",
                          file=sys.stderr)
                continue
            # ★(0.14.31 · 성찰 Q9) 수락·내구 판정을 **표시보다 먼저** 확정한다. 그 뒤의 echo 는
            #   격리돼 있어 어떤 표시 오류도 아래의 pending 종결(삭제/보관)을 건너뛰게 하지 않는다.
            durable = _durable_verdict(cp)
            _echo_captured(cp)  # 캡처했으므로 사람이 보던 문면을 그대로 흘려 준다(관측 손실 0)
        else:
            durable = None
            # digest 본문은 여러 줄이라 그대로 찍으면 DRYRUN 이 N 줄이 된다 — **표시만** 1줄로
            # 접는다(실제 배달 인자는 원문 그대로). W-id 는 전부 리터럴로 남는다.
            print("DRYRUN:", " ".join(cmd[:-1] + [cmd[-1].replace("\n", "\\n")]))
        for path, rec in items:
            if a.deliver and durable is False:
                # 내구 미확정 — 원본을 **보관**하고 원장에 사실을 남긴다(pending 에는 두지 않는다:
                # 다음 drain 이 다시 보내면 큐에 멱등 키가 없어 중복 배달이 된다).
                # ★(수렴 R2) 보관이 실패하면 그 사실을 `delivered_unconfirmed` 로 덮지 않는다 —
                #   `park_failed` 로 갈라 적고, 재전송이 예정돼 있는지까지 한 줄에 남긴다.
                with _QueueLock(wk, 8.0):   # A4578 S2b r4: the claim (this drain's own generation) is parked; marked or failed = put back here
                    state, parked = _park_unconfirmed(path, rec)
                    if state == "parked":
                        cl.held.pop(path, None)
                    else:   # 0.15.6 G2 (R4 m2): put back now, under this lock, so park_failed names the file that really holds it
                        parked = cl._back(path, cl.held[path][0], rec)
                        cl.held.pop(path, None)
                if state == "parked":
                    _ledger_append({"event": "delivered_unconfirmed", "target": target,
                                    "wakeup_id": rec["id"], "durable": False,
                                    "queue_entry_id": None, "parked": parked,
                                    "why": "데몬이 큐 WAL 저장에 실패했다(durable=false) — 데몬이 "
                                           "재시도 전에 죽으면 이 wakeup 은 유실된다"})
                    print(f"warn: 내구 미확정 배달 — 원본 보관: {rec['id']} → {parked}",
                          file=sys.stderr)
                else:
                    retransmit = state == "failed"
                    _ledger_append({"event": "park_failed", "target": target,
                                    "wakeup_id": rec["id"], "durable": False,
                                    "queue_entry_id": None, "pending": parked,
                                    "park_state": state, "will_retransmit": retransmit,
                                    "why": "보관 이동이 실패했다 — 원본은 pending 에 남아 있다"
                                           + ("(표식 실패 · 다음 drain 이 재전송한다 = 중복 배달)"
                                              if retransmit else
                                              "(미확정 표식을 남겼다 · 재전송하지 않는다)")})
                    print(f"warn: 내구 미확정 배달 — 보관 실패({state}): {rec['id']} → {parked}",
                          file=sys.stderr)
                delivered += 1
                continue
            if a.deliver:   # A4578 S2b r2 M3: a dry run removes nothing and counts nothing
                cl.ack(path)
                delivered += 1
            _ledger_append({"event": "delivered" if a.deliver else "delivered_dryrun",
                            "target": target, "wakeup_id": rec["id"]})
        if len(items) > 1:
            # 접힘 사실 자체를 원장에 남긴다(M1 계수의 근거 — "N건을 1 push 로 접었다").
            _ledger_append({"event": "digest", "target": target, "count": len(items),
                            "wakeup_ids": [rec["id"] for _p, rec in items]})
    print(json.dumps({"delivered": delivered, "skipped": skipped}, ensure_ascii=False))
    return EXIT_OK


def main(argv=None):
    p = argparse.ArgumentParser(description="wakeup 큐 — 코얼레싱·멱등·zombie 가드 (P0-2)")
    sub = p.add_subparsers(dest="cmd", required=True)

    c = sub.add_parser("enqueue")
    c.add_argument("--to", required=True, help="대상(역할/노드 이름)")
    c.add_argument("--task", required=True, help="task_key(병합 단위)")
    c.add_argument("--reason", required=True)
    c.add_argument("--payload", help="JSON 문자열")
    c.add_argument("--idempotency-key", dest="idempotency_key")
    c.add_argument("--retain", action="store_true", help="kept on a dead target and on fast-fail by every drain; removed only when delivered")
    # ★T-0147-2 I6 — 기본 warn(구 호출부는 무변경으로 종전 등급 유지). 코얼레싱 시 상승만.
    c.add_argument("--severity", choices=tuple(_SEV_RANK), default=_SEV_DEFAULT,
                   help="심각도(기본 warn) — 병합 시 최대치로 상승만 한다")
    c.set_defaults(fn=cmd_enqueue)

    c = sub.add_parser("list")
    c.set_defaults(fn=cmd_list)

    c = sub.add_parser("drain")
    c.add_argument("--target", help="특정 대상만")
    c.add_argument("--deliver", action="store_true",
                   help="실제 cys send 실행(기본 드라이런). "
                        "AUTOPILOT_PAUSED 2경로 중 하나라도 존재하면 배달을 거부한다(exit 4)")
    c.add_argument("--max", type=int, help="per target, only the N oldest items; the rest stay pending")
    c.add_argument("--keep-on-fail", action="store_true", help="only to a live target; nothing removed on a failure")
    c.add_argument("--hard-limit", type=float, help="seconds: short call limits, the run ends by then")
    c.add_argument("--detach-session", action="store_true", help="leave the caller's session, print 'detached <pid>'")
    c.add_argument("--require-lane", action="store_true", help="send only through this pack's own lane endpoint (AITERM_SOCKET); else keep all, rc 5")
    c.set_defaults(fn=cmd_drain)

    # ★운영계약 §9-7 항목 11(b) — pending 을 실제로 취소·삭제한다.
    c = sub.add_parser("cancel")
    c.add_argument("--target", help="대상(역할/노드 이름)만 취소")
    c.add_argument("--task", help="task_key 만 취소")
    c.add_argument("--idempotency-key", dest="idempotency_key",
                   help="해당 멱등키를 가진 pending 만 취소")
    c.add_argument("--all", action="store_true",
                   help="선택자 없이 전량 취소(명시 필수 — 오삭제 차단)")
    c.add_argument("--reason", help="취소 사유(원장 기록)")
    c.set_defaults(fn=cmd_cancel)

    a = p.parse_args(argv)
    _isolate_console_encoding()  # ★성찰 Q9 — 표시 오류가 배달 사실을 바꾸지 못하게
    return a.fn(a)


if __name__ == "__main__":
    sys.exit(main())

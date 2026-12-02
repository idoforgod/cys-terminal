#!/usr/bin/env python3
"""javis_org.py — 부서 자동 편성 브리지 (org-manifest → 검증·적용·착수확인·삭제).
설계: multi-master-ceo/2026-06-26-org-provisioning-design.md (v2)
하우스스타일: javis_manifest.py (--self-test 밀폐 검증)
exit: 0=성공 1=위반/실패 2=입출력 3=권한(CSO아님) 4=대상없음
(org-audit 동사: 0=수렴 1=미수렴 2=입출력 — read-only 파생 집계·영속 0 · T10/P3-3)
"""
import argparse, json, os, sys, hashlib, subprocess, tempfile, tarfile, time, shutil, unicodedata
sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)

# RC-6: OS중립 파일락 — unix는 fcntl.flock(제로 회귀·파일 닫힐 때 자동 해제), Windows는 fcntl
# 부재라 msvcrt 바이트락으로 폴백(과거 top-level `import fcntl`이 Windows에서 즉시 ModuleNotFoundError로
# javis_org 전체 불능이던 P0 차단). 락 실패해도 최종 원자교체(os.replace)가 일관성 보장 → best-effort.
try:
    import fcntl as _fcntl
    def _flock(f):
        _fcntl.flock(f, _fcntl.LOCK_EX)
except ImportError:  # Windows
    import msvcrt as _msvcrt
    def _flock(f):
        try:
            _msvcrt.locking(f.fileno(), _msvcrt.LK_LOCK, 1)
        except OSError:
            pass

# ★형제 모듈 경로 가드(tests/test_import_guard.py 계약 · 선례 javis_bootstrap.py:127):
#   Windows 번들 파이썬(embeddable)은 스크립트 폴더를 sys.path 에 넣지 않는다.
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

# 역할 해소 단일 소유(0.14.31 P6). import 실패는 이 도구를 죽이지 않는다 — 구 팩·부서 팩에
# 아직 이 모듈이 없을 수 있고(`build.rs` 는 git 추적 파일만 임베드), 그때는 **종전 env 판정**만
# 남는다(강등의 방향이 '더 허용'이 아니라 '현행 유지'라는 것이 이 배선의 요점이다).
try:
    import javis_role as _role_mod
except Exception:
    _role_mod = None

HOME = os.path.expanduser("~")
CATALOG = os.environ.get("CYS_DEPT_CATALOG", f"{HOME}/.cys/dept-catalog.json")
DEPTS = os.environ.get("CYS_DEPTS_JSON", f"{HOME}/.cys/depts.json")
MISSIONS = os.environ.get("CYS_DEPT_MISSIONS", f"{HOME}/.cys/dept-missions")
ALLOWED_ROLES = ("worker", "reviewer", "cso")  # tasks[].to enum
MIN_QUOTE = 20  # source_quote 최소 길이(F3)
# ★0.14.56 PKG-3A M3 (HEAD-RULING-PKG3A-R1 §1 · head answer to the w53 plan, point 2) — every wait on a child is bounded
#   (C11; commit 54373fe5: "the CSO turn must never sit on a delivery wait"; cys request() has no read cap,
#   javis_phoenix.py `request()` note). Read-only / idempotent children are killed at the bound and read as UNKNOWN or
#   as a failure. The two MUTATING children (cys-dept create, cys-dept down) are NEVER killed: see _run_mutating.
CYS_CALL_TIMEOUT_S = 15        # cys status · cys queue list · cys send (a send timeout goes through the item-state check)
TASK_PROMPT_TIMEOUT_S = 60     # the task-prompt child (its own cys status call is bounded at 12 s)
PURGE_VERIFY_TIMEOUT_S = 60    # javis_purge_verify.py (read-only)
DEPT_CREATE_TIMEOUT_S = 240    # cys-dept create - the bound javis_bootstrap gives cys-dept allocate (CYS_DEPT_FB_ALLOC_S)
DEPT_DOWN_TIMEOUT_S = 120      # cys-dept down

def expand(p): return os.path.expandvars(os.path.expanduser(p)) if p else p

def cwd_in_work_folder(cwd, disp, work_folder=None):
    """S1-HOME: a department's cwd is <the owner's work folder>/<display>. The folder is compared by IDENTITY, not text -
    the owner's spelling cysjavis and the old spelling CYSjavis are one folder on a case-insensitive volume."""
    import contextlib
    import io
    import unicodedata
    try:
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            import javis_home
            p = os.path.normpath(expand(cwd))
            parent, base = os.path.split(p)
            if unicodedata.normalize("NFC", base) != unicodedata.normalize("NFC", disp):
                return False
            wf = work_folder or javis_home.work_folder()
            if isinstance(wf, str) and os.path.isabs(wf):
                r = javis_home.same_folder(parent, wf)
                if isinstance(r, bool):
                    return r
    except (Exception, SystemExit):  # missing, broken or failing resolver (prints, exits): the old text rule
        pass
    # S1-HOME FIX 1 (gemini r1): an answer that is not a path / not a verdict falls back the same way
    return expand(cwd).replace("\\", "/").rstrip("/").endswith("/" + disp)

def load_json(path, default=None):
    if not os.path.exists(path):
        if default is not None: return default
        raise FileNotFoundError(path)
    # ★K2-03(2026-09-17 한글 사용자명 감사): utf-8-sig — 한국어 Windows 편집기("UTF-8(BOM)")로 저장한 카탈로그/매니페스트의
    #   선두 U+FEFF 를 받아들인다(strict utf-8 은 JSONDecodeError "Unexpected UTF-8 BOM" — 감사 §5-(e) 재현은 cys-dept 쪽이지만
    #   같은 파일(dept-catalog.json)을 catalog_upsert 가 여기로 읽는다). BOM 없는 파일엔 동일 동작 · cp949 는 여전히 거부.
    with open(path, encoding="utf-8-sig") as f:
        return json.load(f)

def sha256_text(s): return hashlib.sha256(s.encode("utf-8")).hexdigest()
def sha256_file(path):
    with open(path, "rb") as f: return hashlib.sha256(f.read()).hexdigest()

APP_RECOVERY_LINE = (" 앱 화면에서 누른 것이라면: 앱을 완전히 종료하고 Dock 이나 Finder 에서 다시 열어라"
                     "(터미널·좌석에서 연 앱은 그 좌석의 신원을 물려받는다).")


def require_cso():
    """부서 mutation 단일소유 게이트 — **단조 거부**(monotone deny) 합성(0.14.31 P6).

    ★I5 수렴(판정관 T3a·T3b · 2026-09-08): 여기에 **ⓓ 통과 절**이 붙는다 — 데몬이 권위 있게
      `cso` 라고 답하면 stale `CYS_ROLE` 이 그것을 뒤집지 못한다(정본 §8 의 표적 그 자체였다).
      새 허용의 근거는 **살아 있는 데몬의 직접 응답**(`SOURCE_DAEMON`)뿐이다: 디스크 캐시는
      같은 uid 의 아무 프로세스나 쓸 수 있어서 그것을 통과 근거로 삼으면 위조 한 줄이
      lifecycle mutation 을 연다(codex 설계 비평 (g)). 캐시가 `cso` 라고 말하고 env 가 stale 이면
      `confirm_role_detail()` 로 **디스크를 건너뛰고 한 번 더 직접** 묻는다 — 그래야 첫 호출은
      허용되고 60초 안의 둘째 호출은 캐시 때문에 거부되는 판정 요동이 생기지 않는다.
      자식 프리미티브(`cys-dept`)도 **같은 규칙**으로 같은 커밋에서 바꾼다 — 부모만 열면
      `destroy_dept` 가 자식 거부 rc 를 만나 정리 경로가 새로 도달 가능해진다(codex (f)).

    ★왜 '데몬 답으로 갈아끼우기'가 아니라 '거부만 추가'였는가(codex R1 적대 검토 · 종전 판):
      이 함수가 허용한 뒤 하위 프리미티브 `cys-dept down` 이 **자기 env 판정으로 거부**하면,
      `destroy_dept` 는 그 실패를 삼키지 않으면서도 pack/workdir 격리는 best-effort 로
      **계속 진행한다**(:511-524). 즉 '부모 허용 + 자식 거부' = 살아 있는 부서의 팩·작업 폴더가
      이동되는 **반파괴(half-op)** 다. 그래서 이 층은 종전보다 **더 허용하지 않는다**:
        ⓐ 데몬이 권위 있게 비-cso 역할을 말하면 → 거부(승계 후 stale env 로 mutation 하던 길을 닫는다)
        ⓑ 데몬이 권위 있게 '역할 없음'을 말하는데 env 가 역할을 주장하면 → 거부(같은 이유)
        ⓒ 판정 불가·주소 없음 → **종전 그대로** `CYS_ROLE == "cso"` 만 본다
      새 허용 경로가 없으므로 '부모 허용 + 자식 거부' 조합은 이 변경으로 늘지 않는다.
    """
    why = ""
    granted = False
    if _role_mod is not None:
        try:
            role, src = _role_mod.resolve_role_detail()
            if _role_mod.is_authoritative_none(src):
                if (os.environ.get("CYS_ROLE") or "").strip():
                    why = ("데몬이 이 좌석에 역할이 없다고 답했다(env CYS_ROLE=%s 는 stale). "
                           % (os.environ.get("CYS_ROLE") or "").strip()[:32])
            elif _role_mod.is_authoritative(src):
                if role != "cso":
                    why = "데몬 권위 역할=%s (env 가 아니라 데몬이 신원의 정본이다). " % role[:32]
                elif src == _role_mod.SOURCE_DAEMON:
                    granted = True                          # ⓓ 데몬이 **방금** cso 라고 답했다
                elif os.environ.get("CYS_ROLE") == "cso":
                    granted = True                          # 종전 판정이 이미 허용 — 새 허용 아님
                else:
                    # 캐시만으로는 stale env 를 뒤집지 못한다 — 디스크를 건너뛰고 직접 확인한다.
                    role2, src2 = _role_mod.confirm_role_detail()
                    if src2 == _role_mod.SOURCE_DAEMON and role2 == "cso":
                        granted = True
                    elif _role_mod.is_authoritative(src2) and role2 != "cso":
                        why = ("데몬 권위 역할=%s (env 가 아니라 데몬이 신원의 정본이다). "
                               % (role2 or "-")[:32])
            elif (os.environ.get("CYS_ROLE") or "").strip() == "cso":
                # ★수렴 R2(blocking · reviewer-codex): 권위 있는 답이 **없다**는 것은 조회가
                #   실패했거나 `.fail` 백오프가 조회를 **지웠다**는 뜻이다. 그 상태에서 stale env
                #   하나로 통과시키면 같은 uid 가 쓸 수 있는 표식 한 줄이 판정을 바꾼다(codex
                #   실측: `HOME=/tmp/h:x` · 신선한 `.fail` → 조회 0회 → ('cso','env-cys-role') →
                #   통과. 같은 입력에서 base 는 그 신원을 표현하지 못해 매번 물었고 데몬이
                #   `worker` 라 exit 3 이었다). 그래서 **env 로 통과하기 전에 살아 있는 데몬이
                #   반박하지 않는다는 것을 한 번 확인한다** — 디스크 캐시·디스크 백오프를 건너뛴다.
                #   데몬이 정말 죽어 있으면 이 확인도 실패하고 그때는 종전대로 env 로 통과한다
                #   (회귀 0 · 복구 경로 보존 · 프로세스 안 표식이 2s 중복 대기를 막는다).
                role2, src2 = _role_mod.confirm_role_detail()
                if _role_mod.is_authoritative_none(src2):
                    why = ("데몬이 이 좌석에 역할이 없다고 답했다(env CYS_ROLE=cso 는 stale). ")
                elif _role_mod.is_authoritative(src2) and role2 != "cso":
                    why = ("데몬 권위 역할=%s (env 가 아니라 데몬이 신원의 정본이다). "
                           % (role2 or "-")[:32])
        except Exception:
            why = ""      # 해소 실패가 이 게이트를 **열지도 닫지도** 않는다 — 아래 종전 판정으로.
            granted = False
    if granted:
        return
    if why or os.environ.get("CYS_ROLE") != "cso":
        # 0.15.3 ROTATE-STALE-ROLE (e): 데몬이 답한 거부에만 앱 복구 한 줄을 더한다 — 앱은 좌석이 아니라서 좌석 복구를
        #   칠 수 없고, 터미널·좌석에서 연 앱은 그 좌석의 신원을 물려받는다. 판정은 그대로다(새 허용 없음).
        app = APP_RECOVERY_LINE if why else ""
        sys.stderr.write("[javis_org] ★CSO 전용: apply/destroy는 CYS_ROLE=cso에서만(부서 mutation 단일소유). %sCSO에 위임하라.%s\n" % (why, app))
        sys.exit(3)

def _dept_key_ok(key):
    """카탈로그 key 의 부서명 규약 판정 — 정본은 cys-dept::dept_name_ok, 파이썬 재수출은 javis_bootstrap.dept_name_ok
    (단일 출처·사본 금지 — 두 소스의 정규식은 javis_bootstrap self-test 가 대조한다). 형제 모듈은 _audit_formation_mod 와
    같은 지연 로드. ★P2(2026-09-17 부트체인 감사): 정본 미로드도 거부(False) — create 이전에
    apply_manifest 가 write_mission/ensure_dirs 로 key 기반 경로를 쓰므로 v_schema 에서 fail-closed 한다.
    ★알려진 부작용(2라운드 검증 적발): javis_bootstrap 은 import 시 sys.stdout/stderr 를 utf-8(errors=replace) 로
    reconfigure 한다(그 파일 R3 주석 — 직접 실행 cp949 콘솔의 UnicodeEncodeError 방어). 제품 경로(cys-dept
    PYTHONUTF8=1 · GUI inject_runtime_path ENV_PY_UTF8 · 좌석 env 주입)에선 이미 UTF-8 이라 무변경이고, PYTHONUTF8 없이
    cp949 콘솔에서 직접 `javis_org.py apply` 를 칠 때만 한글 출력 바이트가 UTF-8 로 바뀐다(크래시 대신 mojibake —
    javis_bootstrap 과 같은 선택). v_schema 가 key 를 볼 때만 로드되므로 status/list 계열은 영향 없음."""
    try:
        d = os.path.dirname(os.path.abspath(__file__))
        if d not in sys.path:
            sys.path.insert(0, d)
        import javis_bootstrap
        return bool(javis_bootstrap.dept_name_ok(key))
    except Exception as e:
        sys.stderr.write("[javis_org] 부서명 검증기 로드 실패 — key 거부: %s: %s\n"
                         % (type(e).__name__, " ".join(str(e).splitlines())))
        return False

def v_schema(m):
    errs = []
    if not isinstance(m, dict): return ["매니페스트가 객체 아님"]
    if m.get("kind") != "org-manifest": errs.append("kind != 'org-manifest'")
    if m.get("manifest_version") != 1: errs.append("manifest_version != 1")
    if m.get("reconcile_mode", "additive") != "additive":
        errs.append("MVP reconcile_mode는 additive만(exact는 후속)")
    src = m.get("source") or {}
    if not src.get("design_doc"): errs.append("source.design_doc 누락")
    if not src.get("design_doc_sha256"): errs.append("source.design_doc_sha256 누락")
    for key in ("departments", "tasks"):
        if not isinstance(m.get(key), list): errs.append(f"필수 키 누락/배열아님: {key}")
    for i, d in enumerate(m.get("departments") or []):
        for f in ("key", "display", "account", "cwd", "mission_md", "source_quote"):
            if not d.get(f): errs.append(f"departments[{i}].{f} 누락")
        # ★K2-04(2026-09-17 한글 사용자명 감사): key 는 `cys-dept create <key>` 의 부서명 인자(acctdir 접미·소켓·미션 경로 합성)라
        #   cys-dept validate_dept_name 의 ASCII 화이트리스트가 적용된다. 한글 key('영업부')는 apply 단계에서 exit 2
        #   "부적격 부서명" 으로 늦게 터지고 GUI 엔 "부서 런칭 실패" 로만 보였다 — 여기서 조기 진단한다(한글은 display 에).
        if d.get("key") and not _dept_key_ok(d["key"]):
            errs.append(f"departments[{i}].key 부적격({d['key']!r}) — key 는 영문·숫자·'_'·'-' 만(최대 40자 · 한글 등 표시명은 display 에)")
    for i, t in enumerate(m.get("tasks") or []):
        for f in ("dept", "task", "scope", "source_quote"):
            if not t.get(f): errs.append(f"tasks[{i}].{f} 누락")
        if t.get("to", "worker") not in ALLOWED_ROLES:
            errs.append(f"tasks[{i}].to enum 위반: {t.get('to')}")
    return errs

def _atomic_write(path, obj):
    d = os.path.dirname(path) or "."
    fd, tmp = tempfile.mkstemp(dir=d, suffix=".tmp")
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(obj, f, ensure_ascii=False, indent=2)
    os.replace(tmp, path)

def catalog_upsert(catalog_path, dept):
    """catalog 전용 .lock으로 직렬화 + 원자교체. mission_key=key 규약."""
    lock = catalog_path + ".lock"
    with open(lock, "w") as lf:
        _flock(lf)
        cat = load_json(catalog_path, {"version":1,"accounts":{},"departments":{}})
        cat.setdefault("departments", {})[dept["key"]] = {
            "display": dept["display"], "account": dept["account"],
            "mission_key": dept["key"], "cwd": dept["cwd"]}
        _atomic_write(catalog_path, cat)

def write_mission(key, mission_md):
    os.makedirs(MISSIONS, exist_ok=True)
    with open(os.path.join(MISSIONS, f"{key}.md"), "w", encoding="utf-8") as f:
        f.write(mission_md)

def ensure_dirs(dept):
    cwd = expand(dept["cwd"])
    os.makedirs(cwd, exist_ok=True)
    return cwd

def backfill_mission_key(depts_path, key, mission_key, display=None):
    """레거시 부서에 mission_key 소급(F6). cys-dept와 같은 .lock으로 직렬화, 다른 필드 무접촉.
    매처: cwd 마지막 세그먼트가 display(한글 규약·1차) 또는 key(영문 레거시·2차)와 정확일치(R3-1).
    정확일치라 suffix-bleed(R1 BLOCK-1) 회귀 없음. expand()로 $HOME 토큰 정규화."""
    lock = depts_path + ".lock"
    with open(lock, "w") as lf:
        _flock(lf)
        reg = load_json(depts_path, {"depts":{}})
        for name, e in reg.get("depts", {}).items():
            cwd_base = os.path.basename(expand(e.get("cwd","")).rstrip("/"))
            # ★K2-06(2026-09-17 한글 사용자명 감사): macOS 에서 등재 cwd 는 커널 표기(NFD)일 수 있다 — cys-dept
            #   resolve_dept_cwd → `pwd -P` 가 NFD 를 돌려주는 것을 실측(Finder/Cocoa 생성 한글 폴더 = NFD). manifest
            #   display 는 NFC 타이핑이라 바이트 정확일치가 실패해 backfill 이 누락됐다. **비교만** 양변 NFC 로 접는다
            #   (등재값은 정규화하지 않는다 — claude 신뢰 키는 저장 표기가 정본 · javis_preflight claude_project_key R5).
            nfc = lambda s: unicodedata.normalize("NFC", s)
            if (display and nfc(cwd_base) == nfc(display)) or nfc(cwd_base) == nfc(key):  # 한글 display 1차·영문 key 레거시 2차
                if not e.get("mission_key"):
                    e["mission_key"] = mission_key
        _atomic_write(depts_path, reg)

def v_catalog_consistency(depts, catalog):
    """기존 catalog key의 recorded display/cwd ≠ manifest display/cwd면 거부 (R3-2 display drift 차단).
    신규 key(catalog 미등록)는 대상 아님 — F1 승인플래그가 담당."""
    errs = []
    cat_depts = catalog.get("departments") or {}
    for i, d in enumerate(depts):
        key = d.get("key", "")
        rec = cat_depts.get(key)
        if not rec: continue  # 신규 key는 drift 대상 아님
        tag = f"departments[{i}]({key})"
        if rec.get("display") and d.get("display") and rec["display"] != d.get("display"):
            errs.append(f"{tag}: catalog display drift — catalog '{rec['display']}' ≠ manifest '{d.get('display')}'")
        if rec.get("cwd") and d.get("cwd") and expand(rec["cwd"]) != expand(d.get("cwd")):
            errs.append(f"{tag}: catalog cwd drift — catalog '{rec['cwd']}' ≠ manifest '{d.get('cwd')}'")
    return errs

def v_refs(depts, tasks):
    keys = {d.get("key") for d in depts}
    return [f"tasks[{i}].dept '{t.get('dept')}' 미존재(참조 무결성)"
            for i, t in enumerate(tasks) if t.get("dept") not in keys]

def v_sha256(actual, expected):
    return [] if actual == expected else [f"design_doc sha256 불일치(SOT 드리프트): 실제 {actual[:12]}… ≠ 매니페스트 {expected[:12]}…"]

def validate_manifest(m, doc_text=None, catalog=None):
    errs = v_schema(m)
    if errs: return errs  # 스키마 깨지면 이후 검사 무의미
    catalog = catalog if catalog is not None else load_json(CATALOG, {})
    if doc_text is None:
        dd = expand(m["source"]["design_doc"])
        doc_text = open(dd, encoding="utf-8").read() if os.path.exists(dd) else ""
        errs += v_sha256(sha256_text(doc_text) if doc_text else "", m["source"]["design_doc_sha256"])
    errs += v_quote_binding(m.get("departments", []), doc_text, catalog)
    errs += v_quote_binding(  # tasks는 quote-수준(길이/존재/고유)만 — 정체결속·account·cwd는 dept만
        [{"key":t.get("dept"),"display":"","account":"","cwd":"","source_quote":t.get("source_quote","")}
         for t in m.get("tasks", [])], doc_text, {"accounts":{},"departments":{}}, dept_level=False)
    errs += v_catalog_consistency(m.get("departments", []), catalog)  # R3-2 display/cwd drift
    errs += v_refs(m.get("departments", []), m.get("tasks", []))
    return errs

def cmd_validate(path):
    try:
        m = load_json(path)
    except Exception as e:
        sys.stderr.write(f"[validate] 매니페스트 로드 실패: {e}\n"); return 2
    errs = validate_manifest(m)
    if errs:
        sys.stderr.write("[validate] FAIL:\n" + "\n".join(f"  - {e}" for e in errs) + "\n")
        return 1
    print(json.dumps({"validate": "ok", "departments": len(m["departments"]),
                      "tasks": len(m["tasks"])}, ensure_ascii=False))
    return 0

def _norm(s): return " ".join((s or "").split())

def v_quote_binding(depts, doc_text, catalog, dept_level=True):
    """F1: quote 존재+정체결속+key↔account+cwd패턴+span유일+길이/고유성.
    dept_level=False(tasks)면 dept-수준 검사(정체·account·cwd)를 건너뛰고 quote-수준(길이/존재/고유/span)만."""
    errs = []
    ndoc = _norm(doc_text)
    accounts = (catalog.get("accounts") or {}).keys()
    cat_depts = catalog.get("departments") or {}
    disp_to_key = {v.get("display"): k for k, v in cat_depts.items() if v.get("display")}  # 역인덱스(R1 BLOCK-2)
    seen_quotes = {}
    for i, d in enumerate(depts):
        key, disp, acct = d.get("key",""), d.get("display",""), d.get("account","")
        q = _norm(d.get("source_quote", ""))
        tag = f"departments[{i}]({key})"
        # 길이(F3) → 존재 → 고유성(F3) 순 (존재성을 고유성보다 먼저 — 부재 분기 도달 보장)
        if len(q) < MIN_QUOTE:
            errs.append(f"{tag}: source_quote 길이<{MIN_QUOTE}")
        elif q not in ndoc:
            errs.append(f"{tag}: source_quote 부재(doc에 없음)")
        elif ndoc.count(q) != 1:
            errs.append(f"{tag}: source_quote 고유성 위반(doc 내 {ndoc.count(q)}회)")
        else:
            # 정체 결속: quote가 display 또는 key 변별토큰 포함 (dept-수준만)
            if dept_level and disp not in q and key not in q:
                errs.append(f"{tag}: quote가 부서 정체(display/key) 미포함 — 결속 실패")
            # span 유일성 (quote-수준)
            if q in seen_quotes:
                errs.append(f"{tag}: source_quote가 {seen_quotes[q]}와 동일 span 재사용")
            seen_quotes[q] = tag
        if dept_level:
            # ★key 결속(R1 BLOCK-2): quote가 가리키는 catalog display의 정규 key 중 매니페스트 key가
            #   있어야 함. display 위장(실재 부서명을 허위 key에 부착)을 account 대조 없이 차단.
            matched_keys = {ck for cd, ck in disp_to_key.items() if cd and cd in q}
            if matched_keys and key not in matched_keys:
                errs.append(f"{tag}: quote가 가리키는 정규 key {sorted(matched_keys)} 중 매니페스트 key='{key}' 없음 — 오귀속")
            # key↔account 일관성
            if key in cat_depts:
                want = cat_depts[key].get("account")
                if want and acct != want:
                    errs.append(f"{tag}: account 오배정({acct}≠catalog {want})")
            else:
                # 신규 key(catalog 미등록): account 유효성 + 오너 승인 플래그 둘 다 필수 (R1 BLOCK-2)
                if acct not in accounts:
                    errs.append(f"{tag}: 신규 key의 account '{acct}'가 승인 accounts에 없음")
                if not d.get("new_dept_approved"):
                    errs.append(f"{tag}: 신규 key '{key}'는 오너 승인 플래그(new_dept_approved) 필요 — account 유효성만으로 통과 불가")
            # cwd 규약 경로
            cwd = d.get("cwd", "")
            if disp and not cwd_in_work_folder(cwd, disp):
                errs.append(f"{tag}: cwd가 규약 경로(<작업 폴더 Desktop/cysjavis>/{disp}) 불일치")
    return errs

def intake_ok(surfaces, idle_max=600):
    """착수 PASS = role=worker 별개 surface가 alive + 데몬 관측 하드신호(idle/line). 부서장 working은 불충분."""
    for s in surfaces:
        if s.get("role") != "worker": continue
        if not s.get("agent_alive"): continue
        active = (s.get("idle_secs", 1e9) < idle_max) or (s.get("line_count", 0) > 0) or (s.get("queue_depth", 0) > 0)
        if active: return True
    return False

def dept_status(socket):
    """부서 소켓의 cys status --json 회수."""
    try:
        r = subprocess.run(["cys", "--socket", socket, "status", "--json"], capture_output=True, text=True, encoding="utf-8", errors="replace",
                           env={**os.environ, "CYS_NO_AUTOSTART": "1"}, timeout=CYS_CALL_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        return None   # PKG-3A M3: a stuck dept daemon reads as 'not answering', never a hang in the caller's turn
    if r.returncode != 0: return None
    try: return json.loads(r.stdout)
    except Exception: return None

def cmd_status(path=None):
    reg = load_json(DEPTS, {"depts":{}})
    keys = None
    tasks = []
    if path:
        m = load_json(path); keys = {d["key"] for d in m["departments"]}
        tasks = m.get("tasks") or []
    rows = []
    for name, e in reg.get("depts", {}).items():
        if keys is not None and e.get("mission_key") not in keys: continue
        st = dept_status(e["socket"])
        surfaces = (st or {}).get("surfaces", [])
        rows.append({"dept": name, "display": e.get("display_name", name),
                     "alive": st is not None, "intake": intake_ok(surfaces)})
    # ★0.14.56 E3 P-1: the first ticket counts as started only on the daemon's delivery receipt
    tickets = [{"dept": t.get("dept"), "task": t.get("task"), "first_ticket": first_ticket_state_of(t)} for t in tasks]
    ok = (all(r["intake"] for r in rows) if rows else False) and all(x["first_ticket"] == "delivered" for x in tickets)
    print(json.dumps({"status": "ok" if ok else "incomplete", "depts": rows, "first_tickets": tickets}, ensure_ascii=False))
    return 0 if ok else 1

# ── ★T10(P3-3 최소안) org-audit — pack-only **read-only** 파생 집계 ─────────────────────────
# 정본 이원화 금지(R3 corrected (b)안): 이미 9갈래 부분 진실(depts.json·topology·org.status·
# formation 상태파일·티켓·레인 마커·ceo-pending/.pre-ceo/영수증·묘비 쌍·fallback map)이 있고
# 복원 리바이버(spawn_org_restore)는 depts.json 에 결박돼 있다 — 신설 영속 정본(org-state.json)은
# 10번째 갈래+복원 이원화라 기각. 이 동사는 **매번 파생 계산**만 하고(영속 쓰기 0) 판정을
# exit code(0=수렴/1=미수렴/2=입출력)로 낸다. 기존 cmd_status 의 exit 계약(집계=intake 축)은
# 무접촉 보존 — org-audit 는 편제(편성·승격) 축의 별도 동사다.
# ★라이브 관측 우선 규약(P3-3 결합 4행): formation 상태파일은 '전이 감지용 캐시'다 — 여기서는
#   updated_epoch 를 붙인 참고 필드(formation_cache)로만 노출하고, 판정(team_state)은 데몬
#   org.status(cys status --json) 라이브 관측으로만 한다(캐시를 실시간 사실로 승격 인용 금지).

def _audit_formation_mod():
    """형제 모듈 javis_formation 로드(REQUIRED_ROLES SOT·캐시 판독기 재사용) — 실패=None(폴백)."""
    try:
        d = os.path.dirname(os.path.abspath(__file__))
        if d not in sys.path:
            sys.path.insert(0, d)
        import javis_formation
        return javis_formation
    except Exception:
        return None

def _audit_daemon_status(socket=None):
    """데몬 org.status 회수(`cys status --json` = org.status RPC) — read-only·autostart 금지.
    socket=None 은 base(부서 레인에서 실행돼도 CYS_SOCKET 스크럽으로 base 데몬만 본다).
    반환 = (dict|None, probe_reason|None) — ★SF-3(P3 수정 라운드): bare `cys` PATH 의존이라
    'cys 부재'와 '데몬 사망'이 같은 None 으로 접히면 원인 구분이 불가하다 → 실패 사유를
    문자열로 병기(cys-not-found / timeout / spawn-error / exit-N / bad-json). 판정(alive)은
    종전과 동일하게 dict 유무만 쓴다(read-only 강등 계약 불변)."""
    env = {**os.environ, "CYS_NO_AUTOSTART": "1"}
    if socket is None:
        env.pop("CYS_SOCKET", None)
        cmd = ["cys", "status", "--json"]
    else:
        cmd = ["cys", "--socket", socket, "status", "--json"]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env, timeout=10)
    except FileNotFoundError:
        return None, "cys-not-found"
    except subprocess.TimeoutExpired:
        return None, "timeout"
    except Exception:
        return None, "spawn-error"
    if r.returncode != 0:
        return None, "exit-%d" % r.returncode
    try:
        d = json.loads(r.stdout)
        return (d, None) if isinstance(d, dict) else (None, "bad-json")
    except Exception:
        return None, "bad-json"

def _audit_seat(surfaces, role):
    """역할 좌석 관측: agent(부착) / empty_shell(좌석만) / absent. agent '존재'를 쓴다 —
    부팅 중(미seen) 노드를 결원으로 오판하지 않는 보수 판정(dept_classify_idle 선례)."""
    for s in surfaces:
        if s.get("exited"):
            continue
        if (s.get("role") or "") != role:
            continue
        return "agent" if s.get("agent") is not None else "empty_shell"
    return "absent"

def _audit_ticket_state(name):
    """티켓 대장 관측(정보 전용 — 오너 결정 ⑩B: 상비편성이 admission 정본·티켓은 수동 선언
    레인 전용이라 수렴 판정에 **불참**)."""
    d = os.path.join(HOME, ".cys", "state", "dept-boot-tickets")
    if os.path.exists(os.path.join(d, name + ".ticket")):
        return "present"
    if os.path.exists(os.path.join(d, name + ".ticket.used")):
        return "used"
    return "none"

# ★0.15.0 T8(「스스로 해결」 M14 · C11 11.8–11.9): CEO 지침 = 생성된 머리말 + 이 구분선 + 사용자 본부 지침(조립).
#   scripts/gen_ceo_template.py SEPARATOR 와 같은 바이트(test_ceo_composition 이 cys-dept·preflight·앱과 함께 고정).
_CEO_SEPARATOR = "\n---\n\n# [본문 — 표준 MASTER 운영 계약 전문]\n\n".encode("utf-8")


def _pre_ceo_present(md_path):
    """★CG2 — .pre-ceo 실재의 한 판정(사본 · 정본 javis_preflight `_c03_pre_ceo_present`): 항목이 있다(사전적 — 끊긴 링크·
    읽을 수 없는 파일·폴더도 '있다')."""
    return os.path.lexists(md_path + ".pre-ceo")


def _ceo_promoted(md_b, pre_exists):
    """★RULINGS CB1 — '승격'의 한 뜻(사본 · 정본은 javis_preflight `Preflight._c03_ceo_promoted`):
    .pre-ceo 실재 ∨ 살아 있는 MASTER 에 생성기의 구분선(LF·CRLF)이 있다. tests/fixtures/ceo-promoted-cases.json 이
    정본·cys-dept·A12·앱과 같은 답임을 고정한다."""
    if pre_exists:
        return True
    if md_b is None:
        return False
    return _CEO_SEPARATOR in md_b or _CEO_SEPARATOR.replace(b"\n", b"\r\n") in md_b


def _audit_ceo_axis(dept_count):
    """CEO 축 파생: 마커(부트·pending)·.pre-ceo·영수증·디렉티브 등가로 승격 상태를 계산.
    수렴 = (부서 0 ∧ 미승격) 또는 (부서 ≥1 ∧ 승격 ∧ PENDING 없음 ∧ base 데몬 생존).
    ★T8(RULINGS CB1): 승격 = 한 술어 `_ceo_promoted` — .pre-ceo 실재 ∨ 지침에 조립 구분선. 조립에서는 '지침 ≠ 틀'이
      정상이다(본문 = 사용자 본부 지침) — 바이트 등가로 판정하지 않는다."""
    base_pack = os.path.join(HOME, ".cys", "pack")          # cys-dept PACK_DEFAULT 동일 규약
    md = os.path.join(base_pack, "directives", "MASTER_DIRECTIVE.md")
    receipt = os.path.join(base_pack, "directives", ".ceo-receipt.json")          # O-C11-1(조립 영수증)
    legacy_receipt = os.path.join(base_pack, "directives", ".ceo-template-applied")  # 0.14.x 영수증
    pending = os.path.join(HOME, ".cys", "state", "ceo-pending")
    marker = os.path.join(HOME, ".cys", ".master-bootstrapped")
    try:
        with open(md, "rb") as a:
            mb = a.read()
    except OSError:
        mb = None
    promoted = _ceo_promoted(mb, _pre_ceo_present(md))   # 영수증 단독은 승격 증거 아님(강등이 증거 보존)
    is_pending = os.path.exists(pending)
    base_st, base_probe = _audit_daemon_status(None)
    base_alive = base_st is not None
    if dept_count >= 1:
        state = "ceo" if (promoted and not is_pending) else ("pending" if is_pending else "unpromoted")
        conv = promoted and not is_pending and base_alive
    else:
        state = "demote-due" if promoted else "master"
        conv = not promoted   # 부서 0 이면 base 데몬 생존은 편제 수렴 판정 밖(정보 필드로만)
    return {"state": state, "promoted": promoted, "pending": is_pending,
            "boot_marker": os.path.exists(marker),
            "receipt": os.path.exists(receipt) or os.path.exists(legacy_receipt),
            "daemon_alive": base_alive, "daemon_probe": base_probe,  # 실패 사유(생존 시 None·SF-3)
            "dept_count": dept_count, "converged": conv}

def cmd_org_audit():
    """org-audit — {ceo, depts:{name:{daemon_alive, master_seat, team_state}}} 파생 출력.
    exit 0=수렴 / 1=미수렴 / 2=입출력. 영속 쓰기 0 · 스폰 0 · read-only(역할 가드 불요)."""
    try:
        reg = load_json(DEPTS, {"depts": {}})
    except Exception as e:
        sys.stderr.write("[org-audit] depts.json 판독 실패: %s\n" % e)
        return 2
    fm = _audit_formation_mod()
    required = list(getattr(fm, "REQUIRED_ROLES", None) or
                    ("master", "cso", "worker", "reviewer-gemini", "reviewer-codex"))
    external = set()
    if fm is not None:
        try:
            external = set(fm._external_roles())
        except Exception:
            external = set()
    need = [r for r in required if r not in external]
    depts_out, all_ok = {}, True
    for name, e in sorted((reg.get("depts") or {}).items()):
        sock = (e or {}).get("socket") or ""
        st, probe = _audit_daemon_status(sock) if sock else (None, "no-socket")
        alive = st is not None
        surfaces = (st or {}).get("surfaces", [])
        master_seat = _audit_seat(surfaces, "master") if alive else "unknown"
        missing = [r for r in need if _audit_seat(surfaces, r) != "agent"] if alive else list(need)
        if not alive:
            team_state = "unknown"
        elif not missing:
            team_state = "complete"
        elif len(missing) == len(need):
            team_state = "empty"
        else:
            team_state = "partial"
        cache = {}
        if fm is not None and sock:
            try:
                obj = fm._read_state_obj(sock)
                if obj:
                    cache = {"state": obj.get("state"),
                             "updated_epoch": obj.get("updated_epoch")}
            except Exception:
                cache = {}
        conv = alive and master_seat == "agent" and team_state == "complete"
        all_ok = all_ok and conv
        depts_out[name] = {"daemon_alive": alive, "master_seat": master_seat,
                           "team_state": team_state, "missing": missing,
                           "daemon_probe": probe,      # 실패 사유(생존 시 None) — SF-3: cys 부재/사망 구분
                           "ticket": _audit_ticket_state(name),
                           "formation_cache": cache,   # 참고 전용 — 판정은 라이브 관측(위)뿐
                           "converged": conv}
    ceo = _audit_ceo_axis(len(depts_out))
    all_ok = all_ok and ceo["converged"]
    print(json.dumps({"audit": "converged" if all_ok else "unconverged",
                      "ceo": ceo, "depts": depts_out}, ensure_ascii=False, indent=1))
    return 0 if all_ok else 1

def tar_snapshot(key, workdir, dest_dir=None):
    """--purge-workdir 의무 선행. 성공 시 경로 반환, 실패(소스 없음·예외) 시 None → 호출자가 rm 중단."""
    if not workdir or not os.path.isdir(workdir): return None
    dest_dir = dest_dir or f"{HOME}/.cys/dept-snapshots"
    os.makedirs(dest_dir, exist_ok=True)
    stamp = os.environ.get("CYS_SNAP_STAMP", str(int(os.path.getmtime(workdir))))
    out = os.path.join(dest_dir, f"{key}-{stamp}.tar.gz")
    # ★D1b(purge-safety 2026-07-16): 읽기불가 항목(TCC 거부 등)의 예외가 raw traceback으로 전파되고
    # 부분 tar가 잔존하던 결함 봉인 — 예외=부분 tar 정리 후 None(_snapshot_gate의 fail-closed 경로).
    try:
        with tarfile.open(out, "w:gz") as tar:
            tar.add(workdir, arcname=os.path.basename(workdir.rstrip("/")))
    except (OSError, tarfile.TarError) as ex:
        sys.stderr.write("[snapshot] %s 실패: %s: %s\n" % (workdir, type(ex).__name__, ex))
        try:
            if os.path.exists(out): os.remove(out)
        except OSError:
            pass
        return None
    return out if os.path.exists(out) else None

def _snapshot_gate(name, workdir):
    """--purge-workdir 선행 결정 (R1 REVISE-2): (proceed, action).
    workdir 부재=백업·삭제 둘 다 no-op → skip 후 진행(영구 락인 해소) /
    workdir 존재+스냅샷 실패=진짜 위험 → fail-closed abort."""
    if not (workdir and os.path.isdir(workdir)):
        return True, ("workdir_absent_skip", workdir)
    snap = tar_snapshot(name, workdir)
    if not snap:
        return False, ("abort_no_snapshot", workdir)
    return True, ("snapshot", snap)

# ★기능2: 격리(휴지통) 루트 — 삭제는 전부 mv로 통일(백업 없는 rm 금지). cys-dept의 TRASH_ROOT와 동일
# 규약 · discover_depts glob(`cys-dept-*`)은 `cys-trash/`를 무매치 = 재발견 절단(부활 차단·복구 양립).
TRASH_ROOT = f"{HOME}/.local/state/cys-trash"

# ★D1a(purge-safety 2026-07-16): workdir 격리 자격 게이트 — deny-by-default allowlist.
# 실사고: 전 부서 레지스트리 cwd=$HOME라 --purge-workdir가 홈 전체를 스냅샷(TCC .Trash에서 사망)하고,
# 성공했다면 홈을 trash로 mv하는 파괴 경로였다. cwd는 에이전트 작업 디렉토리(공유 가능) 의미이므로,
# 스냅샷·격리는 레지스트리 엔트리가 workdir_owned=true로 소유권을 선언한 부서 전용 경로에만 허용한다.
_PROTECTED_ROOTS = ("/", "/Users", "/tmp", "/var", "/private/tmp", "/private/var")

def _workdir_quarantine_eligible(workdir, entry):
    """(eligible, label). 평가 순서: 부재 → 보호루트/홈 → 소유 미선언 → 홈 밖(realpath) → 적격."""
    if not (workdir and os.path.isdir(workdir)):
        return False, "workdir_absent_skip"
    real = os.path.realpath(workdir)
    home = os.path.realpath(HOME)
    if real == home or real in tuple(os.path.realpath(p) for p in _PROTECTED_ROOTS):
        return False, "workdir_protected_skip"
    if entry.get("workdir_owned") is not True:
        return False, "workdir_shared_skip"
    if not real.startswith(home + os.sep):
        return False, "workdir_outside_home_skip"
    return True, "workdir_owned"

def _quarantine(src, trash_dir, label):
    """삭제 대신 격리(mv → trash_dir/label). 대상(디렉토리) 없으면 None, 격리하면 action 튜플."""
    if not (src and os.path.isdir(src)):
        return None
    os.makedirs(trash_dir, exist_ok=True)
    dest = os.path.join(trash_dir, label)
    shutil.move(src, dest)
    return (f"quarantine_{label}", dest)

# ─── S8 M3: `.producer` 표식 쓰기 — "이 격리는 지금 진행 중이다"를 디스크에 남긴다 ──────────────
# 읽는 쪽은 데몬(`trash.rs` producer_state)이고, 읽는 규칙은 설계 r2 §3.4 다:
#   open+살아 있는 pid → 삭제 거부(producer_active) · open+죽은 pid → "생산자가 끝내지 못함" 표지와
#   함께 삭제 가능 · complete|aborted → 보통 항목 · 표식 없음 → "생산자 알 수 없음"(구 버전과 동일).
# ★절대 규칙(r2 §3.4 · R1-k): **표식 기록 실패가 격리를 실패·지연·재배열시키지 않는다.** 오류는
#   stderr 한 줄이고, 그래서 이 함수는 어떤 예외도 밖으로 내보내지 않는다.
# ★남의 창은 건드리지 않는다: 같은 격리 폴더를 쓰는 생산자가 둘(이 파일과 cys-dept)이라 표식 파일도
#   하나다 — 다른 pid 의 `open` 은 덮지 않고, 닫는 것도 **내 pid 의 표식**만 닫는다.
def _proc_start_token():
    """pid 재사용을 구별할 프로세스 시작 토큰. Linux `/proc` 에서만 얻고 없으면 빈 문자열이다.
    ★현재 판독기(`trash.rs real_alive`)는 이 값을 **대조하지 않는다**(pid 존재만 본다) — 나중을
    위한 기록이며, 그래서 빈 문자열이어도 판정이 달라지지 않는다."""
    try:
        with open("/proc/self/stat", encoding="utf-8") as f:
            return f.read().rsplit(")", 1)[1].split()[19]
    except Exception:
        return ""

def _producer_mark(trash_dir, state, producer, create=False):
    """`create=True` 는 **곧 이동이 일어난다고 이미 확정된 순간**에만 쓴다 — 그때는 `_quarantine` 이
    같은 폴더를 바로 만들기 때문에 표식이 폴더를 먼저 만드는 것이 새 쓰레기가 되지 않는다. 닫을
    때는 절대 만들지 않는다(없으면 쓸 것도 없다)."""
    try:
        if create and not os.path.isdir(trash_dir):
            os.makedirs(trash_dir, exist_ok=True)
        if not os.path.isdir(trash_dir):
            return  # 격리 폴더가 없다 — 표식 때문에 **빈 격리 항목을 만들지 않는다**
        path = os.path.join(trash_dir, ".producer")
        mine = os.getpid()
        cur = None
        try:
            with open(path, encoding="utf-8") as f:
                cur = json.load(f)
        except Exception:
            cur = None
        if isinstance(cur, dict) and cur.get("pid") != mine:
            if state == "open" and cur.get("state") == "open":
                return  # 다른 생산자가 창을 열어 뒀다 — 더 넓은 창이 이긴다
            if state != "open":
                return  # 내 표식이 아니면 닫지 않는다
        body = json.dumps({"v": 1, "state": state, "producer": producer, "pid": mine,
                           "start_token": _proc_start_token(), "ts": time.time()},
                          ensure_ascii=False)
        tmp = "%s.tmp-%d" % (path, mine)
        with open(tmp, "w", encoding="utf-8") as f:
            f.write(body)
        os.replace(tmp, path)  # 원자적 tmp+rename
    except Exception as e:
        sys.stderr.write("[destroy] .producer 표식 기록 실패(격리는 그대로 계속한다): %s\n" % e)

def destroy_dept(name, mission_key, purge=False, purge_workdir=False, purge_state=False):
    require_cso()  # 게이트를 효과 함수에 (R1 REVISE-1) — import 직접호출 우회 차단
    actions = []
    # ★기능2 단일 진입점(오케스트레이터): pack-dept·workdir는 여기서 격리, state 디렉토리는 하위
    # 프리미티브(cys-dept down --purge-state)에 위임한다 — 세 디렉토리 모두 동일 trash 하위(같은 ts).
    ts = os.environ.get("CYS_TRASH_STAMP", str(int(time.time())))
    trash_dir = f"{TRASH_ROOT}/{name}-{ts}"
    # workdir 경로는 down(레지스트리 해제) **전에** 포착한다 — down 이후엔 depts.json 엔트리가 사라져
    # 조회가 빈값이 된다(종전 post-down 재조회 rmtree는 이 때문에 실운영에서 no-op이던 잠복결함).
    reg = load_json(DEPTS, {"depts":{}}); e = reg["depts"].get(name, {})
    workdir = expand(e.get("cwd",""))
    # 1) 작업물 삭제는 의무 스냅샷 뒤에만 — 단 D1a 자격 게이트 통과(소유 선언) 경로에서만.
    #    부적격(공유 cwd·홈·보호루트·부재)=skip 후 진행(no-op — state·pack 격리는 계속).
    wd_eligible = False
    if purge_workdir:
        wd_eligible, wd_label = _workdir_quarantine_eligible(workdir, e)
        if not wd_eligible:
            actions.append((wd_label, workdir))
            sys.stderr.write("[destroy] %s: workdir 격리 skip(%s) — %s\n" % (name, wd_label, workdir))
        else:
            proceed, action = _snapshot_gate(name, workdir)
            actions.append(action)
            if not proceed:
                return actions  # abort_no_snapshot (workdir 존재+스냅샷 실패만)
    # 2) cys-dept down 위임 — purge_state면 --purge-state 전달(state 격리도 프리미티브에 위임·단일소유).
    #    CYS_TRASH_STAMP 공유로 프리미티브도 동일 trash 하위(<name>-<ts>/state)에 격리.
    # ★D1c(purge-safety 2026-07-16): PATH 의존 제거 — GUI(Finder 런칭) PATH엔 cys-dept가 없어
    #   FileNotFoundError로 죽던 잠복결함 + PATH 선두의 부서팩 forwarder가 base판을 가리던 드리프트 봉인.
    #   검증기(javis_purge_verify.py)와 동일하게 자기 디렉토리에서 해소. CYS_DEPT_BIN=테스트 주입용.
    cys_dept = os.environ.get("CYS_DEPT_BIN") or os.path.join(
        os.path.dirname(os.path.abspath(__file__)), "cys-dept")
    if not os.path.exists(cys_dept):
        actions.append(("down", 127))
        sys.stderr.write("[destroy] %s: cys-dept 미발견(%s) — down 불가\n" % (name, cys_dept))
        return actions  # down 실패로 cmd_destroy가 비0 판정
    down_cmd = [cys_dept, "down", name] + (["--purge-state"] if purge_state else [])
    down_rc, down_out = _run_mutating(down_cmd, DEPT_DOWN_TIMEOUT_S, env={**os.environ, "CYS_TRASH_STAMP": ts})
    if down_rc is None:   # PKG-3A M3: still running - termination not confirmed -> stop before any isolation, no retry
        actions.append(("down", "unknown"))
        sys.stderr.write("[destroy] %s: cys-dept down %s. pack/workdir 격리를 하지 않고 중단한다(반파괴 방지).\n"
                         % (name, down_out))
        return actions
    r = subprocess.CompletedProcess(down_cmd, down_rc, stdout="", stderr=down_out)
    actions.append(("down", r.returncode))
    # ★0.14.31 P6 R1 (두 리뷰어 blocking): 거부 또는 종료 완료 미확인 시 격리를 중단한다.
    #   `cys-dept down` 의 아래 rc는 종료 완료의 근거가 될 수 없다 —
    #     7 = 단일소유 강제 거부(env 절 또는 데몬 권위 절 · cys-dept 가드)
    #     2 = 인자 검증 거부(미지 플래그·인자 과다·이름 없음 — 전부 teardown **이전**)
    #    10 = 레지스트리 판독 실패(원본 보존) — 사전 조회 또는 kill·소켓 정리·묘비 뒤
    #         reg_remove 재판독에서도 발생하므로 이미 종료됐을 수 있다.
    #   그런데도 아래 3)4)가 pack/workdir 을 격리하면 **살아 있는 부서의 팩·작업 폴더를 옮기는**
    #   반파괴(half-op)가 된다. 부모(require_cso)와 자식(cysd_role_gate)은 이제 각자 시각에
    #   데몬에 묻기 때문에 '부모 허용 + 자식 거부' 조합이 실제로 생길 수 있다(워크디렉터리
    #   tar.gz 가 60s 를 넘으면 캐시 TTL 을 가로지른다). 그래서 **격리 이전에 멈춘다**.
    #   ★스냅샷(tar.gz)은 이미 만들어졌을 수 있으나 그것은 비파괴 백업이라 되돌릴 것이 없다.
    #   ★그 밖의 비0(예: 3 = teardown 은 끝났고 state 격리만 실패)은 종전 계약대로
    #   best-effort 격리를 계속한다(사용자 회수 표면 최대화 · 기존 핀 불변).
    if r.returncode in (2, 7, 10):
        reason = (
            "레지스트리 판독 실패로 종료 완료 미확인 — 이미 종료됐을 수 있음"
            "(kill·소켓 정리·묘비가 선행됐을 수 있다) · 레지스트리 복구 후 down 재시도"
            if r.returncode == 10 else "조작을 **거부**했다 — 부서는 살아 있다"
        )
        sys.stderr.write(
            "[destroy] %s: cys-dept down(rc=%d) — %s. "
            "pack/workdir 격리를 하지 않고 중단한다(반파괴 방지). %s\n"
            % (name, r.returncode, reason, (r.stderr or "").strip()[:300]))
        return actions
    # ★F1(reviewer1): down 실패(특히 --purge-state의 state 격리 실패=exit 3)를 삼키지 않는다 —
    #   사유를 stderr로 정직 보고하고 최종 exit는 cmd_destroy가 비0으로 판정한다. 부분 실패라도
    #   pack/workdir 격리는 best-effort로 진행(사용자 회수 표면 최대화).
    if r.returncode != 0:
        sys.stderr.write("[destroy] %s: cys-dept down 실패(rc=%d) — %s\n"
                         % (name, r.returncode, (r.stderr or "").strip()[:300]))
    # ★S8 M3: 내가 옮기는 동안을 표식으로 알린다 — **옮길 것이 실제로 있을 때만** 쓴다(표식 때문에
    #   빈 격리 항목이 생기면 그 자체가 새 쓰레기다). 이 창은 내 이동 둘(pack·workdir)을 덮고,
    #   위임한 `cys-dept down --purge-state` 의 state 이동은 그쪽이 자기 표식으로 덮는다.
    #   두 창 사이의 틈(down 종료 ~ 여기)은 미리보기-digest 결박이 막는다: 그 사이에 pack 이 들어오면
    #   주문은 `entry_changed_since_preview` 로 거부되고, 삭제가 먼저면 pack 은 새 항목으로 남는다.
    pack = f"{HOME}/.cys/pack-dept-{name}" if purge else None
    _mark_srcs = [p for p in (pack, workdir if (purge_workdir and wd_eligible) else None)
                  if p and os.path.isdir(p)]
    if _mark_srcs:
        _producer_mark(trash_dir, "open", "javis_org.destroy_dept", create=True)
    # 3) pack-dept 격리(백업 없는 rmtree → mv 정합화) — forwarder는 self-reap(직접 회수 안 함)
    if purge:
        a = _quarantine(pack, trash_dir, "pack")
        if a: actions.append(a)
    # 4) workdir 격리(down 전 포착 경로 사용) — D1a 자격 게이트 통과 시에만(스냅샷과 대칭)
    if purge_workdir and wd_eligible:
        a = _quarantine(workdir, trash_dir, "workdir")
        if a: actions.append(a)
    # 내 이동이 끝났다 — 창을 닫는다. ★예외로 여기 도달하지 못하면 표식은 `open` + 곧 죽는 pid 로
    #   남고, 그것이 설계가 말하는 "생산자가 끝내지 못함(중단)" 표지다(I-9).
    if _mark_srcs:
        _producer_mark(trash_dir, "complete", "javis_org.destroy_dept")
    # ★F1(reviewer1): purge_state 성공 경로에 사후 결정론 검증기를 배선한다 — 라이브에서도 재등재0·
    #   묘비생존·형제무오염을 확인하고, 검증 실패도 비0로 전파(격리 미완/부활창을 "done"으로 오보하지
    #   않는다). down이 이미 실패면 검증 skip(중복 보고 회피 — cmd_destroy가 down 실패로 이미 비0).
    if purge_state and r.returncode == 0:
        verifier = os.path.join(os.path.dirname(os.path.abspath(__file__)), "javis_purge_verify.py")
        state_root = expand("~/.local/state")
        dept_roster = expand("~/.local/state/cys/phoenix/dept_roster.json")
        try:
            vr = subprocess.run(["python3", verifier, "--dept", name,
                                 "--state-root", state_root, "--depts-json", DEPTS,
                                 "--dept-roster", dept_roster], capture_output=True, text=True, encoding="utf-8", errors="replace",
                                timeout=PURGE_VERIFY_TIMEOUT_S)
        except subprocess.TimeoutExpired:   # PKG-3A M3: a read-only verifier - killed at the bound, read as a failure
            vr = subprocess.CompletedProcess([], 124, stdout="", stderr="verifier timed out after %d s" % PURGE_VERIFY_TIMEOUT_S)
        actions.append(("verify", vr.returncode))
        if vr.returncode != 0:
            sys.stderr.write("[destroy] %s: 사후 검증 실패(rc=%d) — %s\n"
                             % (name, vr.returncode, (vr.stdout or vr.stderr or "").strip()[:400]))
    return actions

def cmd_destroy(args):
    require_cso()
    # ★D1d(purge-safety 2026-07-16): 예외가 raw traceback으로 GUI 토스트까지 새던 결함 봉인 —
    #   최상위에서 1줄 사유로 정직 보고하고 비0 반환(SystemExit=require_cso 등은 그대로 전파).
    try:
        reg = load_json(DEPTS, {"depts":{}})
        targets = list(reg.get("depts", {}).keys()) if args.all else ([args.dept] if args.dept else [])
        if not targets: sys.stderr.write("[destroy] 대상 없음(--dept 또는 --all)\n"); return 4
        allres = {}
        failed = False   # ★F1: down·검증 실패 누적 — 최종 exit 판정
        for name in targets:
            mk = reg["depts"].get(name, {}).get("mission_key")
            res = destroy_dept(name, mk, purge=args.purge, purge_workdir=args.purge_workdir,
                               purge_state=args.purge_state)
            allres[name] = res
            if any(a[0]=="abort_no_snapshot" for a in res):
                sys.stderr.write(f"[destroy] {name}: 스냅샷 실패 → 작업물 삭제 중단(fail-closed)\n"); return 1
            # ★F1(reviewer1): down·사후검증 실패는 최종 exit 비0 — 부분 성공을 "done"·0으로 오보 금지
            #   (state 잔존→재발견→부활 차단 붕괴를 조용히 통과시키던 결함 봉인).
            if any(a[0]=="down" and a[1]!=0 for a in res) or any(a[0]=="verify" and a[1]!=0 for a in res):
                failed = True
        print(json.dumps({"destroy": "done" if not failed else "incomplete", "targets": allres,
                          "note": "forwarder는 소켓 소멸 후 ~30s self-reap(직접 회수 안 함)"}, ensure_ascii=False))
        return 1 if failed else 0
    except Exception as ex:
        sys.stderr.write("[destroy] 실행 실패: %s: %s\n" % (type(ex).__name__, ex))
        return 1

def classify_dept(alive, intake):
    if not alive: return "redeploy"   # 소켓 死 → 멱등 apply 재실행(cys-dept REUSE_DEAD 재spawn)
    if not intake: return "hang"       # 소켓 alive·worker 미착수 → CSO 명시 개입 필요
    return "ok"

def correct_intake(name, e, m):
    """2단 생존창 후 분기 교정. redeploy=apply 재실행, hang=read-screen 진단+재각성 권고(CSO)."""
    time.sleep(8)  # 2단 생존창(뜨자마자 죽는 데몬 거짓양성 차단)
    st = dept_status(e["socket"])
    alive = st is not None
    intake = intake_ok((st or {}).get("surfaces", []))
    kind = classify_dept(alive, intake)
    if kind == "ok": return ("ok", name)
    if kind == "redeploy":
        rc, _ = create_dept(e.get("mission_key") or name)  # REUSE_DEAD 경로 재spawn
        return ("redeployed", name)
    # hang: 자동 down→create 금지(데이터 위험) — CSO 개입 지시 반환
    return ("hang_needs_cso", name)

def apply_plan(m):
    """부수효과 없는 실행계획. 순서: dept당 catalog→mission→ensure→create→backfill, 그 후 tasks."""
    plan = []
    for d in m["departments"]:
        plan.append(("catalog_upsert", d))
        plan.append(("write_mission", d))
        plan.append(("ensure_dirs", d))
        plan.append(("create_dept", d["key"]))
        plan.append(("backfill_mission_key", d))  # dept dict 보존(display까지 전달·R3-1)
    for t in m["tasks"]:
        plan.append(("dispatch_task", t))
    return plan

def create_dept(key):
    """cys-dept create 위임. 부서장 각성·미션주입·격리·멱등 전부 cys-dept 책임."""
    require_cso()  # 게이트를 효과 함수에 (R1 REVISE-1) — import 직접호출 우회 차단
    rc, out = _run_mutating(["cys-dept", "create", key], DEPT_CREATE_TIMEOUT_S,
                            env={**os.environ})  # 부모 role 상속(require_cso로 cso 보장·하류 가드 유지)
    if rc is None:   # PKG-3A M3: still running - outcome unknown, never retried here
        return 124, "[create] %s: cys-dept create %s" % (key, out)
    return rc, out

def _run_mutating(argv, bound, env=None):
    """A MUTATING child (cys-dept create / down) under a bound that never kills it (PKG-3A M3 · head answer to the w53
    plan, point 2): killing a create or a down midway can leave a half-built or half-stopped department, which is worse
    than waiting. Output goes to a log file, not a pipe - a child left running must neither block on a full pipe nor die
    on a broken pipe once this process has gone. Returns (rc, output) when the child ended inside the bound, else
    (None, message naming the pid and the log); the caller returns non-zero and never retries."""
    fd, log = tempfile.mkstemp(prefix="javis-org-%s-" % os.path.basename(argv[0]), suffix=".log")
    with os.fdopen(fd, "w+b") as f:
        try:
            p = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT, env=env)
        except BaseException:      # nothing started: the log has no reader, remove it and fail as subprocess.run did
            try:
                os.unlink(log)
            except OSError:
                pass
            raise
        try:
            rc = p.wait(timeout=bound)
        except subprocess.TimeoutExpired:
            return None, ("outcome unknown - still running as pid %d after %d s (output: %s); check `cys-dept list` "
                          "and the department daemon before any retry - not retried" % (p.pid, bound, log))
        f.seek(0)
        out = f.read().decode("utf-8", "replace")
    try:
        os.unlink(log)
    except OSError:
        pass
    return rc, out

def dispatch_task(t):
    """첫 프로젝트 = 유일 실행 티켓(task-prompt). 미션 md의 첫프로젝트와 중복 금지(DUP-4)."""
    cmd = ["python3", f"{HOME}/.cys/pack/bin/javis_orchestra.py", "task-prompt",
           "--task", t["task"], "--scope", t["scope"], "--to", t.get("to") or "worker"]
    if t.get("success"): cmd += ["--success", t["success"]]
    if t.get("dont"): cmd += ["--dont", t["dont"]]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=TASK_PROMPT_TIMEOUT_S)
    except subprocess.TimeoutExpired:   # PKG-3A M3: read-only (it prints a ticket) - killed at the bound
        return 124, "[dispatch] %s: task-prompt timed out after %d s - no ticket generated" % (t.get("dept"), TASK_PROMPT_TIMEOUT_S)
    out = (r.stdout or "") + (r.stderr or "")
    if r.returncode != 0:
        return r.returncode, out
    # ★0.14.56 E3: the ticket used to stop here (captured, then discarded) — deliver it and prove it arrived.
    return _deliver_first_ticket(t, r.stdout or "", out)

def _dept_socket_for(mission_key):
    """The new department's socket from depts.json by mission_key. Exactly one match or None (never a guess)."""
    reg = load_json(DEPTS, {"depts": {}})
    hits = [e.get("socket") for e in (reg.get("depts") or {}).values()
            if isinstance(e, dict) and e.get("mission_key") == mission_key and e.get("socket")]
    return (hits[0] if len(hits) == 1 else None), len(hits)

def _ledger_size(ledger):
    try:
        return os.path.getsize(ledger)
    except OSError:
        return 0

def _ledger_rows(path, start=0):
    rows = []
    with open(path, "rb") as f:
        f.seek(start if start <= _ledger_size(path) else 0)
        for l in f.read().decode("utf-8", "replace").splitlines():
            try:
                row = json.loads(l)
            except ValueError:
                continue   # a partial last line or a torn row is not a receipt
            if isinstance(row, dict):   # PKG-3A #15: a valid non-object line is not a row (it crashed .get below)
                rows.append(row)
    return rows

def _ticket_receipt(ledger, nonce, start=0, digest=None, sent_at=None):
    """'delivered' | 'unreadable' | 'rotated' | None from the department's delivery ledger. The item's queue id comes
    from a row whose preview carries the nonce (a single delivery: the head item) or, inside a merged queue digest,
    from the digest_parts entry whose sha256 is the copy's digest (governance.rs writes digest_text of each item; the
    preview and the row's queue_entry_id name only the head). The rotated generation (delivery.rs rotate_if_needed:
    <ledger>.jsonl.1, one generation) is read first. 'rotated' = no receipt AND the generations that still exist begin
    after the send — the receipt may have rotated away, so absence proves nothing (never 'lost')."""
    gens, bad_cur, bad_old = [], False, False
    for path in (os.path.splitext(ledger)[0] + ".jsonl.1", ledger):
        if not os.path.exists(path):
            continue
        try:
            gens.append(_ledger_rows(path, start if path == ledger else 0))
        except OSError:   # keep reading: the other generation can still settle it (r2 review minor)
            bad_cur, bad_old = (True, bad_old) if path == ledger else (bad_cur, True)
    if not gens:
        return "unreadable" if (bad_cur or bad_old) else None
    rows = [r for g in gens for r in g]
    ids = {r.get("queue_entry_id") for r in rows if nonce in (r.get("preview") or "") and r.get("queue_entry_id")}
    if digest:
        ids |= {p.get("queue_entry_id") for r in rows for p in (r.get("digest_parts") or [])
                if isinstance(p, dict) and p.get("sha256") == digest and p.get("queue_entry_id")}
    ids.discard(None)
    for r in rows:
        hit = r.get("queue_entry_id") in ids or bool(ids & set(r.get("merged_ids") or []))
        if hit and r.get("kind") == "receipt" and isinstance(r.get("delivered_at"), (int, float)):
            return "delivered"
    if bad_cur:
        return "unreadable"   # the newest rows could not be read: only a receipt settles it, never absence
    if digest is None:
        return "rotated"   # without the copy's digest a delivery merged into a queue digest is invisible: never 'lost'
    if sent_at is not None and os.path.exists(os.path.splitext(ledger)[0] + ".jsonl.1"):
        first = next((r["ts_epoch"] for g in gens for r in g if isinstance(r.get("ts_epoch"), (int, float))), None)
        if first is None or first > sent_at:
            return "unreadable" if bad_old else "rotated"   # the readable rows do not reach back to the send
    return None

def _queue_has(sock, nonce, expired=False):
    """True/False: the department's queue (or its expired list) holds an item whose preview carries the nonce.
    None when the read fails — that is UNKNOWN, never 'absent'."""
    cmd = ["cys", "--socket", sock, "queue", "list", "--json"] + (["--expired"] if expired else [])
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", env={**os.environ, "CYS_NO_AUTOSTART": "1"},
                           timeout=CYS_CALL_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        return None   # PKG-3A M3: UNKNOWN, never 'absent'
    if r.returncode != 0:
        return None
    try:
        items = json.loads(r.stdout or "[]")
    except ValueError:
        return None
    return any(isinstance(i, dict) and nonce in (i.get("preview") or "") for i in items)

def _ticket_state(sock, nonce, digest=None, sent_at=None):
    """'delivered' | 'pending' | 'expired' | 'lost' | 'unknown' for an earlier first-ticket send (P1P2-DIRECTIONS)."""
    import javis_lane
    ledger = javis_lane.lane_state_path("delivery", sock)
    if _ticket_receipt(ledger, nonce, digest=digest, sent_at=sent_at) == "delivered":
        return "delivered"
    # an unreadable or rotated ledger does not settle it: the queue still can (pending / expired); unknown only below
    for expired, name in ((False, "pending"), (True, "expired")):
        q = _queue_has(sock, nonce, expired)
        if q is None:
            return "unknown"
        if q:
            return name
    again = _ticket_receipt(ledger, nonce, digest=digest, sent_at=sent_at)   # closes the delivered-between-reads race
    return {"delivered": "delivered", "unreadable": "unknown", "rotated": "unknown"}.get(again, "lost")

def _first_ticket_key(t):
    raw = "\0".join(str(t.get(k, "")) for k in ("dept", "task", "scope")) + "\0" + str(t.get("to") or "worker")
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()[:16]

def _copies(t):
    """This task key's durable copies, oldest first: [(seq, time_ns, path)]. Name: <dept>-<key>-<seq:06d>-<time_ns:020d>-
    <nonce>.txt. The order is total and deterministic — a per-key sequence, then the send time — never the random nonce
    (two sends in one second used to tie on a 1-second stamp and sort by nonce)."""
    import javis_lane
    d, pre = os.path.join(javis_lane.state_dir(), "org-dispatch"), "%s-%s-" % (t["dept"], _first_ticket_key(t))
    try:
        names = [n for n in os.listdir(d) if n.startswith(pre) and n.endswith(".txt")]
    except OSError:
        return []
    out = []
    for n in names:
        f = n[len(pre):-4].split("-")
        if len(f) == 3 and f[0].isdigit() and f[1].isdigit():
            out.append((int(f[0]), int(f[1]), os.path.join(d, n)))
    return sorted(out)

def _latest_copy(t):
    """The newest durable copy for this task's key, or None."""
    c = _copies(t)
    return c[-1][2] if c else None

def _copy_ticket(path):
    """(nonce, digest of the sent text, send epoch) of a durable copy — what _ticket_state needs to find it."""
    nonce = os.path.basename(path)[:-4].rsplit("-", 1)[1]
    sent_at = int(os.path.basename(path)[:-4].rsplit("-", 2)[1]) / 1e9
    try:
        import javis_mission   # delivery_digest = the mirror of delivery.rs digest_text (one owner — no copy here)
        with open(path, encoding="utf-8") as f:
            digest = javis_mission.delivery_digest(f.read())
    except Exception:
        digest = None   # the preview match still works for a single delivery; a digest-merged one reads 'lost'/'unknown'
    return nonce, digest, sent_at

def first_ticket_state_of(t):
    """status-side check (P-1): 'absent' | 'unresolved' | the _ticket_state of the newest send for this task."""
    sock, _n = _dept_socket_for(t["dept"])
    if sock is None:
        return "unresolved"
    prev = _latest_copy(t)
    if prev is None:
        return "absent"
    return _ticket_state(sock, *_copy_ticket(prev))

def _deliver_first_ticket(t, ticket, out):
    sock, n = _dept_socket_for(t["dept"])
    if sock is None:
        return 4, out + "\n[dispatch] dept_unresolved: %d registry entries carry mission_key=%r" % (n, t["dept"])
    try:
        import javis_lane   # the state dir and ledger path rule, mirrored from Rust (one owner — no copy here)
    except Exception as e:
        return 2, out + "\n[dispatch] ledger_unavailable: %s" % e
    key = _first_ticket_key(t)
    resend = ""
    prev = _latest_copy(t)
    if prev is not None:   # P-2: one first ticket per (dept, task, scope, to)
        pn, pdigest, psent = _copy_ticket(prev)
        st = _ticket_state(sock, pn, pdigest, psent)
        if st in ("delivered", "pending"):
            return 0, out + "\n[dispatch] %s (existing item, not resent) nonce=%s key=%s ticket=%s" % (st, pn, key, prev)
        if st == "unknown":
            return 1, out + "\n[dispatch] unknown state of the existing item, not resent nonce=%s key=%s ticket=%s" % (pn, key, prev)
        resend = " RESEND of %s item nonce=%s" % (st, pn)
    nonce = os.urandom(5).hex()   # the marker "[org-dispatch <10 hex>]" is 26 chars: inside the 64-char ledger preview
    d = os.path.join(javis_lane.state_dir(), "org-dispatch")
    os.makedirs(d, exist_ok=True)
    seq = 1 + max((c[0] for c in _copies(t)), default=0)
    while True:   # the keyed copy exists BEFORE the send: a client killed after the daemon accepted cannot hide it
        path = os.path.join(d, "%s-%s-%06d-%020d-%s.txt" % (t["dept"], key, seq, time.time_ns(), nonce))
        try:
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o644)   # PKG-3A #13
            break
        except FileExistsError:
            seq += 1
    with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:   # durable copy (LF on every OS · PKG-3A #13); its first line carries the nonce the previews show
        f.write("[org-dispatch %s] %s" % (nonce, ticket))
    to = t.get("to") or "worker"
    try:
        s = subprocess.run(["cys", "--socket", sock, "send", "--queued", "--to", to, "--file", path],
                           capture_output=True, text=True, encoding="utf-8", errors="replace", env={**os.environ, "CYS_NO_AUTOSTART": "1"},
                           timeout=CYS_CALL_TIMEOUT_S)
    except subprocess.TimeoutExpired:   # PKG-3A M3: the item-state check below settles a send that did not answer
        s = subprocess.CompletedProcess([], 124, stdout="", stderr="cys send timed out after %d s" % CYS_CALL_TIMEOUT_S)
    if s.returncode != 0:
        why = (s.stderr or s.stdout or "")[-200:]
        st = _ticket_state(sock, *_copy_ticket(path))
        if st in ("pending", "delivered"):   # the daemon holds it; the client failed after the hand-off
            return 0, out + "\n[dispatch] queued nonce=%s key=%s ticket=%s%s (send exited rc=%d but the item is %s)" % (
                nonce, key, path, resend, s.returncode, st)
        if st == "lost":
            os.remove(path)
            return s.returncode, out + "\n[dispatch] send_failed rc=%d: %s" % (s.returncode, why)
        return 1, out + "\n[dispatch] send_failed rc=%d and the item state is %s - copy kept, the next apply re-checks " \
                        "ticket=%s: %s" % (s.returncode, st, path, why)
    # P-1: no wait here — the caller's turn never sits on a delivery; `status` reports the receipt
    return 0, out + "\n[dispatch] queued nonce=%s key=%s ticket=%s%s" % (nonce, key, path, resend)

def apply_manifest(m, dispatch_lines=None):
    require_cso()  # 게이트를 효과 함수에 (R1 REVISE-1) — import 직접호출 우회 차단
    results = []
    for action, arg in apply_plan(m):
        if action == "catalog_upsert": catalog_upsert(CATALOG, arg); results.append((action, arg["key"], 0))
        elif action == "write_mission": write_mission(arg["key"], arg["mission_md"]); results.append((action, arg["key"], 0))
        elif action == "ensure_dirs": ensure_dirs(arg); results.append((action, arg["key"], 0))
        elif action == "create_dept":
            rc, out = create_dept(arg); results.append((action, arg, rc))
        elif action == "backfill_mission_key": backfill_mission_key(DEPTS, arg["key"], arg["key"], arg["display"]); results.append((action, arg["key"], 0))
        elif action == "dispatch_task":
            rc, out = dispatch_task(arg); results.append((action, arg["dept"], rc))
            # R2 M3: the operator must see RESEND / unknown / queued — not only the rc
            lines = [l for l in out.splitlines() if l.startswith("[dispatch]")]
            if rc != 0 and not lines:
                lines = ["[dispatch] %s rc=%d: %s" % (arg["dept"], rc, out.strip()[-200:])]
            for l in lines:
                sys.stderr.write(l + "\n")
            if dispatch_lines is not None:
                dispatch_lines.extend(lines)
    return results

def cmd_apply(path):
    require_cso()
    try: m = load_json(path)
    except Exception as e: sys.stderr.write(f"[apply] 로드 실패: {e}\n"); return 2
    errs = validate_manifest(m)
    if errs:
        sys.stderr.write("[apply] validate FAIL — apply 중단:\n" + "\n".join(f"  - {e}" for e in errs) + "\n")
        return 1
    dispatch_lines = []
    results = apply_manifest(m, dispatch_lines)
    fails = [(a,k) for a,k,rc in results if rc != 0]
    print(json.dumps({"apply": "done" if not fails else "partial",
                      "results": [[a,str(k),rc] for a,k,rc in results],
                      "fails": [[a,str(k)] for a,k in fails],
                      "dispatch": dispatch_lines}, ensure_ascii=False))
    return 0 if not fails else 1

def self_test():
    failures = []
    def chk(name, cond, msg=""):
        if not cond: failures.append(f"{name}: {msg}")
    # Task별로 케이스가 여기 누적된다.
    # --- Task2: v_schema ---
    good_dept = {"key":"future-research","display":"미래연구부","account":"acct-a",
                 "cwd":"$HOME/Desktop/cysjavis/미래연구부","mission_md":"# m","source_quote":"x"}
    m_ok = {"manifest_version":1,"kind":"org-manifest","reconcile_mode":"additive",
            "source":{"design_doc":"/d","design_doc_sha256":"a"},
            "departments":[good_dept],"tasks":[]}
    chk("schema-ok", v_schema(m_ok) == [], f"errs={v_schema(m_ok)}")
    chk("schema-bad-kind", any("kind" in e for e in v_schema({**m_ok,"kind":"x"})), "kind 위반 미검출")
    chk("schema-bad-to", any("to" in e for e in v_schema({**m_ok,
        "tasks":[{"dept":"future-research","to":"ceo","task":"t","scope":"s","source_quote":"q"}]})),
        "to enum 위반 미검출")
    chk("schema-miss-field", any("departments" in e for e in v_schema({k:v for k,v in m_ok.items() if k!="departments"})),
        "필수키 누락 미검출")
    # --- Task3: v_quote_binding (F1) ---
    doc = ("미래연구부는 모든 통찰의 원천 엔진이다. "
           "저술콘텐츠부는 통찰을 칼럼과 책으로 대중에 전파한다. "
           "이 문장은 부서 정체 토큰을 포함하지 않는 충분히 긴 고유 문장이다.")
    cat = {"accounts":{"acct-a":"x","owner":"y"},
           "departments":{
             "future-research":{"display":"미래연구부","account":"acct-a"},
             "authoring":{"display":"저술콘텐츠부","account":"owner"}}}
    d_ok = {"key":"future-research","display":"미래연구부","account":"acct-a",
            "cwd":"$HOME/Desktop/cysjavis/미래연구부",
            "source_quote":"미래연구부는 모든 통찰의 원천 엔진이다."}
    chk("f1-ok", v_quote_binding([d_ok], doc, cat) == [], f"errs={v_quote_binding([d_ok],doc,cat)}")
    # 오귀속: 실재(미래연구부) 문장을 엉뚱한 key/account(authoring/acct-a)에 붙임 → FAIL
    d_mis = {**d_ok, "key":"authoring", "display":"미래연구부", "account":"acct-a"}
    chk("f1-misattr", v_quote_binding([d_mis], doc, cat) != [], "오귀속 미검출")
    # key↔account 불일치 (authoring은 owner여야)
    d_acct = {"key":"authoring","display":"저술콘텐츠부","account":"acct-a",
              "cwd":"$HOME/Desktop/cysjavis/저술콘텐츠부",
              "source_quote":"저술콘텐츠부는 통찰을 칼럼과 책으로 대중에 전파한다."}
    chk("f1-account", any("account" in e for e in v_quote_binding([d_acct], doc, cat)), "계정 오배정 미검출")
    # quote가 부서정체 토큰 미포함
    d_noid = {**d_ok, "source_quote":"이 문장은 부서 정체 토큰을 포함하지 않는 충분히 긴 고유 문장이다."}
    chk("f1-noident", any("정체" in e for e in v_quote_binding([d_noid], doc, cat)), "정체 결속 미검출")
    # quote가 doc에 없음
    d_fab = {**d_ok, "source_quote":"존재하지 않는 긴 문장 어쩌고저쩌고 일이삼사오육칠팔."}
    chk("f1-absent", any("부재" in e for e in v_quote_binding([d_fab], doc, cat)), "부재 quote 미검출")
    # span 재사용: 두 부서가 같은 quote
    d_dup1 = {**d_ok}
    d_dup2 = {**d_ok, "key":"authoring", "display":"미래연구부"}
    chk("f1-span", any("재사용" in e for e in v_quote_binding([d_dup1,d_dup2], doc, cat)), "span 재사용 미검출")
    # 짧은 quote
    d_short = {**d_ok, "source_quote":"미래연구부"}
    chk("f1-short", any("길이" in e or "고유" in e for e in v_quote_binding([d_short], doc, cat)), "짧은 quote 미검출")
    # --- R1 BLOCK-2: 오귀속이 account 대조가 아니라 '결속/승인플래그'로 잡히는가 ---
    empty_cat = {"accounts":{"acct-a":"x","owner":"y"},"departments":{}}
    # greenfield(empty catalog) fabricated 신규key + 실재 quote + display 위장 → 승인플래그 없으면 FAIL
    d_mis_empty = {**d_ok, "key":"shadow-ops", "display":"미래연구부", "account":"acct-a",
                   "source_quote":"미래연구부는 모든 통찰의 원천 엔진이다."}
    chk("f1-misattr-empty", v_quote_binding([d_mis_empty], doc, empty_cat) != [], "empty-catalog 오귀속(신규key 승인없음) 미검출")
    # 승인 플래그 있으면 greenfield 신규 정상 통과 (account 유효 + 결속 OK)
    d_new_ok = {**d_mis_empty, "key":"future-research", "new_dept_approved":True}
    chk("f1-new-approved", v_quote_binding([d_new_ok], doc, empty_cat) == [], f"승인된 신규부서 오탐: {v_quote_binding([d_new_ok],doc,empty_cat)}")
    # 오귀속이 '결속(역인덱스)'으로 잡히는가: populated catalog, 실재quote↔허위key, account유효+승인있어도 FAIL
    d_keybind = {**d_ok, "key":"shadow-ops", "display":"미래연구부", "account":"acct-a",
                 "new_dept_approved":True, "source_quote":"미래연구부는 모든 통찰의 원천 엔진이다."}
    chk("f1-keybind", any("오귀속" in e for e in v_quote_binding([d_keybind], doc, cat)), "결속(역인덱스)으로 오귀속 미검출")
    # --- Task4: v_refs / v_sha256 / validate_manifest ---
    chk("refs-ok", v_refs([good_dept],[{"dept":"future-research","to":"worker","task":"t","scope":"s","source_quote":"q"}])==[], "정상 참조 오류")
    chk("refs-bad", v_refs([good_dept],[{"dept":"no-such","to":"worker","task":"t","scope":"s","source_quote":"q"}])!=[], "붕뜬 task 미검출")
    chk("sha-ok", v_sha256("abc","abc")==[], "sha 일치 오탐")
    chk("sha-bad", v_sha256("abc","def")!=[], "sha 불일치 미검출")
    # --- Task5: catalog_upsert (격리 tmp) ---
    import tempfile as _tf
    td = _tf.mkdtemp()
    cpath = os.path.join(td, "catalog.json")
    json.dump({"version":1,"accounts":{"acct-a":"x","owner":"y"},"departments":{}}, open(cpath,"w"))
    catalog_upsert(cpath, {"key":"authoring","display":"저술콘텐츠부","account":"owner",
                           "cwd":"$HOME/Desktop/cysjavis/저술콘텐츠부"})
    catalog_upsert(cpath, {"key":"authoring","display":"저술콘텐츠부","account":"owner",
                           "cwd":"$HOME/Desktop/cysjavis/저술콘텐츠부"})  # 멱등
    c2 = json.load(open(cpath))
    chk("cat-upsert", "authoring" in c2["departments"], "upsert 미반영")
    chk("cat-idem", len(c2["departments"])==1, "멱등 위반(중복)")
    chk("cat-mkey", c2["departments"]["authoring"]["mission_key"]=="authoring", "mission_key 미설정")
    # --- R1 BLOCK-1: backfill suffix 오탐 — basename 정확일치 (무관 레거시 메타 오염 차단) ---
    dpath = os.path.join(td, "depts.json")
    # cwd가 'future-research'로 끝나는 레거시(mission_key 없음) — key='research'로 backfill 시도
    json.dump({"depts":{"dept-1":{"cwd":"/x/future-research","socket":"s1"}}}, open(dpath,"w"))
    backfill_mission_key(dpath, "research", "research")  # endswith면 future-research에 오염
    r1 = json.load(open(dpath))
    chk("backfill-no-suffix-bleed", r1["depts"]["dept-1"].get("mission_key") != "research",
        "suffix 오탐: 무관 레거시(future-research)에 key='research' 오염")
    # 정확한 basename 일치는 backfill 됨
    json.dump({"depts":{"dept-2":{"cwd":"/x/research","socket":"s2"}}}, open(dpath,"w"))
    backfill_mission_key(dpath, "research", "research")
    r2 = json.load(open(dpath))
    chk("backfill-exact-match", r2["depts"]["dept-2"].get("mission_key") == "research",
        "정확 basename 일치인데 backfill 안 됨")
    # --- R3-1: 한글-display 레거시 cwd backfill 소급 성공 (라이브 규약 커버 — over-correction 해소) ---
    # 라이브 cwd 전건이 한글 display로 끝남(.../미래연구부) → 영문 key(future-research)와 영영 불일치였음
    json.dump({"depts":{"d3":{"cwd":"$HOME/Desktop/cysjavis/미래연구부","socket":"s3"}}}, open(dpath,"w"))
    backfill_mission_key(dpath, "future-research", "future-research", "미래연구부")
    r3 = json.load(open(dpath))
    chk("backfill-hangul-display", r3["depts"]["d3"].get("mission_key") == "future-research",
        "한글 display 레거시 cwd backfill 소급 실패(over-correction)")
    # 한글 display여도 부분문자열 오탐은 여전 차단(정확일치라 suffix-bleed 회귀 없음)
    json.dump({"depts":{"d4":{"cwd":"$HOME/Desktop/cysjavis/구미래연구부","socket":"s4"}}}, open(dpath,"w"))
    backfill_mission_key(dpath, "future-research", "future-research", "미래연구부")
    r4 = json.load(open(dpath))
    chk("backfill-hangul-no-bleed", r4["depts"]["d4"].get("mission_key") != "future-research",
        "한글 display 부분문자열(구미래연구부) 오탐")
    # --- K2-06(2026-09-17 한글 사용자명 감사): macOS NFD 등재 cwd ↔ NFC display 정확일치 회귀 핀 ---
    _nfd = unicodedata.normalize("NFD", "미래연구부")
    assert _nfd != "미래연구부" and len(_nfd.encode()) > len("미래연구부".encode())  # 픽스처 자체가 NFD 인지(핀 무효화 방지)
    json.dump({"depts":{"d5":{"cwd":"$HOME/Desktop/cysjavis/"+_nfd,"socket":"s5"}}}, open(dpath,"w"))
    backfill_mission_key(dpath, "future-research", "future-research", "미래연구부")
    r5 = json.load(open(dpath))
    chk("backfill-nfd-cwd", r5["depts"]["d5"].get("mission_key") == "future-research",
        "NFD 등재 cwd(커널 표기)가 NFC display 와 불일치로 backfill 누락(K2-06 회귀)")
    json.dump({"depts":{"d6":{"cwd":"","socket":"s6"}}}, open(dpath,"w"))
    backfill_mission_key(dpath, "future-research", "future-research", None)
    chk("backfill-empty-cwd-no-match", not json.load(open(dpath))["depts"]["d6"].get("mission_key"),
        "빈 cwd 가 display=None 과 매칭(정규화 도입 회귀)")
    # --- K2-04: 카탈로그 key 한글 → v_schema 조기 진단(cys-dept validate_dept_name 과 같은 집합 · 정본 javis_bootstrap) ---
    m_ko = {**m_ok, "departments":[{**good_dept, "key":"영업부"}]}
    chk("schema-key-hangul", any(".key 부적격" in e for e in v_schema(m_ko)),
        "한글 key 가 v_schema 를 통과 — cys-dept create 에서 exit 2 로 늦게 터진다(K2-04)")
    chk("schema-key-hangul-only", [e for e in v_schema(m_ko) if ".key" not in e] == [], "key 진단이 다른 필드를 오염")
    m_key_ok = {**m_ok, "departments":[{**good_dept, "key":"Sales_KR-2"}]}
    chk("schema-key-ascii", v_schema(m_key_ok) == [], f"정형 key 오탐: {v_schema(m_key_ok)}")
    chk("schema-key-display-hangul-ok", v_schema(m_ok) == [], "한글 display 가 key 진단에 걸림(표시명은 한글 허용)")
    # --- P2(2026-09-17 부트체인 감사): 검증기 import 실패는 경로 쓰기 전 schema/apply 거부 ---
    from contextlib import redirect_stderr, redirect_stdout
    from io import StringIO
    from unittest.mock import patch
    # 정상 입력 대조를 먼저 세운다. 검증기만 fail-open 으로 바꾸면 apply 진입까지 도달해야
    # 아래 no-write 핀이 red 가 된다(무관한 문서/quote 오류로 rc=1 이 되는 공허한 통과 방지).
    validator_doc = os.path.join(td, "validator-design.md")
    with open(validator_doc, "w", encoding="utf-8") as f:
        f.write(doc)
    validator_manifest = {**m_key_ok,
        "source": {"design_doc": validator_doc, "design_doc_sha256": sha256_text(doc)},
        "departments": [{**m_key_ok["departments"][0], "source_quote": d_ok["source_quote"]}]}
    validator_catalog = {"accounts": cat["accounts"],
                         "departments": {"Sales_KR-2": validator_manifest["departments"][0]}}
    chk("apply-validator-positive-control", validate_manifest(
        validator_manifest, doc_text=doc, catalog=validator_catalog) == [],
        "검증기 정상일 때도 apply 입력이 거부되어 no-write 핀이 공허함")
    validator_input = os.path.join(td, "selftest-import-failure.json")
    def validator_load(path, default=None):
        # CATALOG 는 객체형 departments, 매니페스트는 배열형 departments 이다. 경로를
        # 구분해야 fail-open 변이가 AttributeError 대신 의도한 chk 로 실패한다.
        if path == validator_input: return validator_manifest
        if path == CATALOG: return validator_catalog
        raise AssertionError("예상 밖 self-test JSON 경로: %s" % path)
    diag = StringIO()
    with patch.dict(sys.modules, {"javis_bootstrap": None}), redirect_stderr(diag):
        chk("schema-key-validator-missing", not _dept_key_ok("Sales_KR-2"),
            "검증기 import 실패인데 key 허용(fail-open)")
        chk("schema-validator-missing", any(".key 부적격" in e for e in v_schema(m_key_ok)),
            "검증기 import 실패가 v_schema 를 통과")
        lines = diag.getvalue().splitlines()
        chk("schema-validator-diagnostic", len(lines) == 2 and all(
            "[javis_org] 부서명 검증기 로드 실패 — key 거부:" in line for line in lines),
            "검증기 실패 사유가 호출당 stderr 1줄로 진단되지 않음")
        # 권한/입력만 밀폐 주입하고 실제 validate_manifest → v_schema 순서는 유지한다.
        with patch.object(sys.modules[__name__], "require_cso"), \
             patch.object(sys.modules[__name__], "load_json", side_effect=validator_load), \
             patch.object(sys.modules[__name__], "apply_manifest", return_value=[]) as apply_mock, \
             redirect_stdout(StringIO()):
            rc = cmd_apply(validator_input)
        chk("apply-validator-missing-no-write", rc == 1 and not apply_mock.called,
            "검증기 import 실패 뒤 write_mission/ensure_dirs 를 실행하는 apply_manifest 진입")
    # --- K2-03: UTF-8 BOM 카탈로그(한국어 Windows 편집기 'UTF-8(BOM)' 저장) 판독 ---
    bpath = os.path.join(td, "bom-catalog.json")
    with open(bpath, "wb") as f:
        f.write(b"\xef\xbb\xbf" + json.dumps({"departments":{"sales-kr":{"display":"영업부(한국)"}}}, ensure_ascii=False).encode("utf-8"))
    try:
        chk("load-json-bom", load_json(bpath)["departments"]["sales-kr"]["display"] == "영업부(한국)", "BOM 카탈로그 내용 불일치")
    except Exception as e:
        chk("load-json-bom", False, f"BOM 카탈로그 판독 실패(K2-03 회귀): {e}")
    # --- R3-2: catalog display/cwd drift 거부 (기존 key 재할당 위장 차단) ---
    cat_drift = {"accounts":{"acct-a":"x"},
                 "departments":{"future-research":{"display":"미래연구부","account":"acct-a","cwd":"$HOME/Desktop/cysjavis/미래연구부"}}}
    d_drift = [{"key":"future-research","display":"위장된딴부서","account":"acct-a","cwd":"$HOME/Desktop/cysjavis/미래연구부"}]
    chk("catalog-drift-display", any("display" in e for e in v_catalog_consistency(d_drift, cat_drift)), "display drift 미검출")
    d_cwd_drift = [{"key":"future-research","display":"미래연구부","account":"acct-a","cwd":"$HOME/Desktop/cysjavis/딴경로"}]
    chk("catalog-drift-cwd", any("cwd" in e for e in v_catalog_consistency(d_cwd_drift, cat_drift)), "cwd drift 미검출")
    d_consistent = [{"key":"future-research","display":"미래연구부","account":"acct-a","cwd":"$HOME/Desktop/cysjavis/미래연구부"}]
    chk("catalog-consistent", v_catalog_consistency(d_consistent, cat_drift) == [], f"정합인데 오탐: {v_catalog_consistency(d_consistent, cat_drift)}")
    chk("catalog-newkey-skip", v_catalog_consistency([{"key":"brand-new","display":"신규","cwd":"x"}], cat_drift) == [], "신규key를 drift로 오탐")
    # --- Task6: apply 분해(부수효과 없는 plan 생성) ---
    plan = apply_plan(m_ok)  # [(action, key/args), ...]
    chk("apply-order", plan[0][0]=="catalog_upsert" and "create_dept" in [p[0] for p in plan], "apply 순서/구성 오류")
    chk("apply-create-after-cat",
        [p[0] for p in plan].index("catalog_upsert") < [p[0] for p in plan].index("create_dept"),
        "catalog upsert가 create보다 먼저가 아님(cross-file 순서)")
    # --- Task7: intake_ok (부서장 자기 working 오집계 금지) ---
    only_master = [{"role":"master","agent":"claude","agent_alive":True,"idle_secs":3,"line_count":50,"status":"working"}]
    chk("intake-master-only", intake_ok(only_master)==False, "부서장만 있는데 착수 PASS(오집계)")
    with_worker = only_master + [{"role":"worker","agent":"claude","agent_alive":True,"idle_secs":2,"line_count":10,"status":"working"}]
    chk("intake-worker", intake_ok(with_worker)==True, "워커 착수인데 FAIL")
    dead_worker = only_master + [{"role":"worker","agent":"claude","agent_alive":False,"idle_secs":9999,"line_count":0,"status":None}]
    chk("intake-dead", intake_ok(dead_worker)==False, "죽은 워커를 착수로 오판")
    # --- Task8: classify_dept (데몬死 vs hang) ---
    chk("cls-dead", classify_dept(alive=False, intake=False)=="redeploy", "데몬死 분류 오류")
    chk("cls-hang", classify_dept(alive=True, intake=False)=="hang", "hang 분류 오류")
    chk("cls-ok", classify_dept(alive=True, intake=True)=="ok", "정상 분류 오류")
    # --- Task9: tar_snapshot fail-closed ---
    src = os.path.join(td, "workdir"); os.makedirs(src, exist_ok=True)
    open(os.path.join(src,"a.txt"),"w").write("data")
    snap = tar_snapshot("authoring", src, dest_dir=td)
    chk("snap-made", snap and os.path.exists(snap), "스냅샷 미생성")
    chk("snap-missing-src", tar_snapshot("x", os.path.join(td,"nope"), dest_dir=td) is None, "없는 소스에 스냅샷 성공(위험)")
    # --- R1 REVISE-2: workdir 부재=skip(no abort 영구락인), 존재=의무스냅샷 ---
    proceed_abs, act_abs = _snapshot_gate("x", os.path.join(td,"nope-wd"))
    chk("snapgate-absent-skip", proceed_abs and act_abs[0]=="workdir_absent_skip", "workdir 부재인데 abort(영구 락인)")
    proceed_pre, act_pre = _snapshot_gate("authoring", src)  # src는 위에서 생성된 실재 workdir
    chk("snapgate-present-snap", proceed_pre and act_pre[0]=="snapshot", "workdir 존재인데 스냅샷 안 됨")
    # --- D1a(purge-safety): workdir 격리 자격 게이트 truth table ---
    chk("wdgate-absent", _workdir_quarantine_eligible(os.path.join(td,"nope-wd2"), {}) == (False,"workdir_absent_skip"),
        "부재 workdir 판정 오류")
    chk("wdgate-home", _workdir_quarantine_eligible(HOME, {"workdir_owned": True}) == (False,"workdir_protected_skip"),
        "홈이 보호루트로 차단 안 됨(소유 선언으로도 우회 불가여야 — 실사고 재발 경로)")
    chk("wdgate-root", _workdir_quarantine_eligible("/", {"workdir_owned": True}) == (False,"workdir_protected_skip"),
        "루트가 차단 안 됨")
    chk("wdgate-shared", _workdir_quarantine_eligible(src, {}) == (False,"workdir_shared_skip"),
        "소유 미선언(공유) workdir이 skip 안 됨")
    chk("wdgate-outside", _workdir_quarantine_eligible(src, {"workdir_owned": True}) == (False,"workdir_outside_home_skip"),
        "홈 밖(tmp) workdir이 소유 선언만으로 통과(경계 붕괴)")
    _owned = os.path.join(HOME, ".cys", "selftest-wd-%d" % os.getpid())
    os.makedirs(_owned, exist_ok=True)
    try:
        chk("wdgate-owned", _workdir_quarantine_eligible(_owned, {"workdir_owned": True}) == (True,"workdir_owned"),
            "적격(홈 내부+소유 선언) workdir이 거부됨")
        _link = os.path.join(_owned, "esc-link")
        try:
            os.symlink(td, _link)
            chk("wdgate-symlink-escape", _workdir_quarantine_eligible(_link, {"workdir_owned": True})[0] is False,
                "심링크로 홈 밖 탈출이 통과(realpath 우회)")
        finally:
            if os.path.islink(_link): os.remove(_link)
    finally:
        os.rmdir(_owned)
    # --- D1b(purge-safety): tar_snapshot 예외 fail-closed(부분 tar 정리·None 반환) ---
    _real_ld = os.listdir
    def _deny_ld(p="."):
        if str(p).endswith("deny-dir"): raise PermissionError(1, "Operation not permitted", str(p))
        return _real_ld(p)
    src_deny = os.path.join(td, "wd-deny"); os.makedirs(os.path.join(src_deny, "deny-dir"), exist_ok=True)
    os.listdir = _deny_ld
    try:
        snapped = tar_snapshot("denytest", src_deny, dest_dir=td)
    finally:
        os.listdir = _real_ld
    chk("snap-exc-none", snapped is None, "읽기불가 예외인데 None 아님(traceback 전파 결함 재발)")
    chk("snap-exc-clean", not [f for f in _real_ld(td) if f.startswith("denytest-")], "실패 부분 tar 잔존")
    # --- R6/S2: down rc=10 은 종료 완료 미확인(종료 후 판독 실패도 가능) — 격리 0 ---
    # HOME/등재/팩/작업물 전부 td 내부. OS별 실행파일 형식에 기대지 않도록 CYS_DEPT_BIN 의
    # 자식 결과만 목으로 주입하며, 스냅샷과 격리는 실제 함수로 관측한다.
    refuse_home = os.path.join(td, "destroy-refuse-home")
    refuse_name = "registry-refusal"
    refuse_pack = os.path.join(refuse_home, ".cys", "pack-dept-" + refuse_name)
    refuse_work = os.path.join(refuse_home, "workdir")
    refuse_trash = os.path.join(refuse_home, ".local", "state", "cys-trash")
    for p in (refuse_pack, refuse_work): os.makedirs(p, exist_ok=True)
    refuse_reg = os.path.join(refuse_home, "depts.json")
    with open(refuse_reg, "w", encoding="utf-8") as f:
        json.dump({"depts": {refuse_name: {"cwd": refuse_work, "workdir_owned": True}}}, f)
    with open(refuse_reg, "rb") as f: refuse_bytes = f.read()
    refuse_bin = os.path.join(refuse_home, "cys-dept-mock")
    with open(refuse_bin, "w", encoding="utf-8") as f: f.write("CYS_DEPT_BIN self-test fixture\n")
    refuse_cmd = [refuse_bin, "down", refuse_name]
    refuse_diag = StringIO()
    with patch.multiple(sys.modules[__name__], HOME=refuse_home, DEPTS=refuse_reg,
                        TRASH_ROOT=refuse_trash), \
         patch.object(sys.modules[__name__], "require_cso"), \
         patch.dict(os.environ, {"CYS_DEPT_BIN": refuse_bin}), \
         patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(
             refuse_cmd, 10, "", "registry read refused")) as down_mock, \
         patch.object(sys.modules[__name__], "_quarantine", wraps=_quarantine) as quarantine_mock, \
         redirect_stderr(refuse_diag):
        refuse_actions = destroy_dept(refuse_name, None, purge=True, purge_workdir=True)
    with open(refuse_reg, "rb") as f: refuse_after = f.read()
    chk("destroy-registry-read-refusal-no-quarantine",
        down_mock.call_count == 1 and down_mock.call_args[0][0] == refuse_cmd
        and ("down", 10) in refuse_actions and any(a[0] == "snapshot" for a in refuse_actions)
        and not quarantine_mock.called and os.path.isdir(refuse_pack) and os.path.isdir(refuse_work)
        and not os.path.exists(refuse_trash) and refuse_after == refuse_bytes
        and "레지스트리 판독 실패로 종료 완료 미확인 — 이미 종료됐을 수 있음" in refuse_diag.getvalue()
        and "kill·소켓 정리·묘비가 선행됐을 수 있다" in refuse_diag.getvalue()
        and "레지스트리 복구 후 down 재시도" in refuse_diag.getvalue()
        and "부서는 살아 있다" not in refuse_diag.getvalue(),
        "down rc=10 에서 pack/workdir 격리 또는 원본 변경·거부 사유 누락: %r" % refuse_actions)
    # --- S8 M3: `.producer` 표식 — 쓰기 규칙과 '격리를 절대 방해하지 않는다' ---
    def _mark_read(d):
        try:
            with open(os.path.join(d, ".producer"), encoding="utf-8") as f: return json.load(f)
        except Exception: return None
    mk_home = os.path.join(td, "destroy-mark-home")
    mk_name = "marked"
    mk_pack = os.path.join(mk_home, ".cys", "pack-dept-" + mk_name)
    mk_work = os.path.join(mk_home, "workdir")
    mk_trash_root = os.path.join(mk_home, ".local", "state", "cys-trash")
    for _p in (mk_pack, mk_work): os.makedirs(_p, exist_ok=True)
    mk_reg = os.path.join(mk_home, "depts.json")
    with open(mk_reg, "w", encoding="utf-8") as f:
        json.dump({"depts": {mk_name: {"cwd": mk_work, "workdir_owned": True}}}, f)
    mk_bin = os.path.join(mk_home, "cys-dept-mock")
    with open(mk_bin, "w", encoding="utf-8") as f: f.write("CYS_DEPT_BIN self-test fixture\n")
    with patch.multiple(sys.modules[__name__], HOME=mk_home, DEPTS=mk_reg, TRASH_ROOT=mk_trash_root), \
         patch.object(sys.modules[__name__], "require_cso"), \
         patch.dict(os.environ, {"CYS_DEPT_BIN": mk_bin, "CYS_TRASH_STAMP": "100"}), \
         patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(
             [mk_bin, "down", mk_name], 0, "", "")), \
         redirect_stderr(StringIO()):
        mk_actions = destroy_dept(mk_name, None, purge=True, purge_workdir=True)
    mk_dir = os.path.join(mk_trash_root, mk_name + "-100")
    mk_rec = _mark_read(mk_dir)
    chk("producer-mark-complete-after-moves",
        isinstance(mk_rec, dict) and mk_rec.get("state") == "complete" and mk_rec.get("v") == 1
        and mk_rec.get("pid") == os.getpid() and mk_rec.get("producer") == "javis_org.destroy_dept"
        and "start_token" in mk_rec and isinstance(mk_rec.get("ts"), float)
        and os.path.isdir(os.path.join(mk_dir, "pack")) and os.path.isdir(os.path.join(mk_dir, "workdir"))
        and not [f for f in os.listdir(mk_dir) if f.startswith(".producer.tmp-")],
        "격리 뒤 표식이 complete 가 아니거나 임시파일 잔존: %r / %r" % (mk_rec, mk_actions))
    # 옮길 것이 하나도 없으면 표식도 격리 폴더도 만들지 않는다(빈 항목 금지).
    none_home = os.path.join(td, "destroy-mark-none-home")
    none_trash = os.path.join(none_home, ".local", "state", "cys-trash")
    none_reg = os.path.join(none_home, "depts.json"); os.makedirs(none_home, exist_ok=True)
    with open(none_reg, "w", encoding="utf-8") as f: json.dump({"depts": {"nomove": {}}}, f)
    with patch.multiple(sys.modules[__name__], HOME=none_home, DEPTS=none_reg, TRASH_ROOT=none_trash), \
         patch.object(sys.modules[__name__], "require_cso"), \
         patch.dict(os.environ, {"CYS_DEPT_BIN": mk_bin, "CYS_TRASH_STAMP": "100"}), \
         patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(
             [mk_bin, "down", "nomove"], 0, "", "")), \
         redirect_stderr(StringIO()):
        destroy_dept("nomove", None, purge=True, purge_workdir=True)
    chk("producer-mark-no-empty-entry", not os.path.exists(none_trash),
        "옮길 것이 없는데 격리 폴더·표식이 생겼다: %s" % none_trash)
    # 남의 창은 덮지 않고, 남의 표식은 닫지 않는다(한 폴더를 두 생산자가 쓴다).
    own_dir = os.path.join(td, "mark-ownership"); os.makedirs(own_dir, exist_ok=True)
    foreign = {"v": 1, "state": "open", "producer": "cys-dept", "pid": 1, "start_token": "", "ts": 1.0}
    with open(os.path.join(own_dir, ".producer"), "w", encoding="utf-8") as f: json.dump(foreign, f)
    _producer_mark(own_dir, "open", "javis_org.destroy_dept")
    chk("producer-mark-foreign-open-not-overwritten", _mark_read(own_dir) == foreign,
        "다른 pid 의 open 창을 덮었다: %r" % _mark_read(own_dir))
    _producer_mark(own_dir, "complete", "javis_org.destroy_dept")
    chk("producer-mark-foreign-not-closed", _mark_read(own_dir) == foreign,
        "내 것이 아닌 표식을 닫았다: %r" % _mark_read(own_dir))
    # 내 표식은 내가 닫는다.
    _producer_mark(own_dir + "-mine", "open", "javis_org.destroy_dept", create=True)
    _producer_mark(own_dir + "-mine", "complete", "javis_org.destroy_dept")
    chk("producer-mark-own-closed", (_mark_read(own_dir + "-mine") or {}).get("state") == "complete",
        "내 표식을 닫지 못했다: %r" % _mark_read(own_dir + "-mine"))
    # 없는 폴더에 닫기 — 폴더를 만들지 않는다.
    _producer_mark(os.path.join(td, "mark-absent"), "complete", "javis_org.destroy_dept")
    chk("producer-mark-close-never-creates", not os.path.exists(os.path.join(td, "mark-absent")),
        "닫기가 격리 폴더를 만들었다")
    # ★기록 실패가 예외로 새지 않는다(격리를 실패·지연시키지 않는다는 규칙의 기계 확인).
    raise_diag = StringIO()
    def _boom(*a, **k): raise OSError(28, "No space left on device")
    with patch.object(os, "replace", _boom), redirect_stderr(raise_diag):
        _producer_mark(own_dir + "-mine", "open", "javis_org.destroy_dept")
    chk("producer-mark-never-raises", "표식 기록 실패(격리는 그대로 계속한다)" in raise_diag.getvalue(),
        "표식 기록 실패가 stderr 1줄로 보고되지 않았다: %r" % raise_diag.getvalue())
    print(json.dumps({"self_test": "ok" if not failures else "fail",
                      "failures": failures}, ensure_ascii=False))
    return 1 if failures else 0

def main():
    ap = argparse.ArgumentParser(description="부서 자동 편성 브리지")
    ap.add_argument("--self-test", action="store_true", help="결정론 자기검증")
    sub = ap.add_subparsers(dest="cmd")
    v = sub.add_parser("validate", help="org-manifest 검증 (0=준수 1=위반 2=입출력)")
    v.add_argument("manifest")
    a = sub.add_parser("apply", help="매니페스트 적용 (CSO 전용)")
    a.add_argument("manifest")
    s = sub.add_parser("status", help="부서 착수확인 집계")
    s.add_argument("manifest", nargs="?")
    sub.add_parser("org-audit",
                   help="편제 read-only 파생 집계(0=수렴 1=미수렴 2=입출력 · 영속 0 — T10/P3-3)")
    d = sub.add_parser("destroy", help="부서 삭제 (CSO 전용)")
    d.add_argument("--dept"); d.add_argument("--all", action="store_true")
    d.add_argument("--purge", action="store_true")
    d.add_argument("--purge-workdir", action="store_true")
    d.add_argument("--purge-state", action="store_true",
                   help="★기능2: 부서 state 디렉토리(대화기억)까지 격리(cys-dept down --purge-state 위임)")
    args = ap.parse_args()
    if args.self_test: return self_test()
    if not args.cmd: ap.print_help(); return 2
    if args.cmd == "validate": return cmd_validate(args.manifest)
    if args.cmd == "apply": return cmd_apply(args.manifest)
    if args.cmd == "status": return cmd_status(args.manifest)
    if args.cmd == "org-audit": return cmd_org_audit()
    if args.cmd == "destroy": return cmd_destroy(args)
    return 2

if __name__ == "__main__":
    sys.exit(main())

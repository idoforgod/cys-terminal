#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_pyseal_census.py — SEAL-1(PYTHONDONTWRITEBYTECODE) 강제점 census 회귀 핀 (팩 측 · 2언어 미러 · standalone).

★왜 이 파일이 존재하는가(A6 · 2026-09-03 · CEO 승인 정의 = ceo/bugfix-2026-09-03/impl/W-A/DESIGN.md §A6):
  SEAL-1(2026-08-01 실사고 — 번들 python 이 번들 안에 `__pycache__/*.pyc` 를 써서 코드서명 봉인이
  깨지고 Gatekeeper 가 "손상되었기 때문에 열 수 없습니다"로 차단 · 정본 src/lib.rs `ENV_PY_NO_BYTECODE`)
  은 3층으로 봉인돼 있고 각 층은 **지점별** 핀이 지킨다 — Rust: `python_command` 팩토리 핀 ·
  `spawn_env_pairs` 핀 · 직스폰 전수 열거 핀 `bundled_python_spawn_sites_are_enumerated_and_sealed`
  (src/lib.rs:2536-2643 · cargo test) · 훅 셸 층: H-PYSEAL-1(run_bootstrap_health.py:4074).
  그러나 **강제점 전체 집합을 한 자리에서 세는** 검체는 없었다: 강제점 하나가 조용히 사라지거나
  (예: cys-dept 헤드 export 삭제) 새 진입점(훅 · bin 셸 스크립트 · Rust 직스폰)이 봉인 없이 생겨도,
  cargo 테스트를 안 도는 팩 레인(pack-release · 팩 단독 CI)은 초록이다. 0.14.27 의 SEAL-1 3중 구현은
  **신규 구현 대상이 아니라 census 회귀 테스트로 유지 여부만 확인**한다(CLAUDE.md 정정 기록
  2026-08-29) — 이 파일이 그 census 다.

census 정의(CEO 승인 · 표는 전부 grep 실측값으로 고정 — 추정 0 · 초판 2026-09-03 · ⓐ 확장 2026-09-04):
  ⓐ 강제점 집합 — 비주석 코드의 강제/정의 **18점(패턴 19줄)** 을 파일별 **정확 개수**로 고정.
     0 = 봉인 소실(SEAL-1 재발 경로). 초과도 FAIL 이다 — 중복 강제는 무해하지만 "어느 지점이 정본인가"가
     흐려진다(늘렸으면 봉인을 확인하고 이 표에 등재하라).
     ★2026-09-04 갱신(A6 후속 · **11점 12줄 → 17점 18줄** · 추가 6줄 = 6점) — 사유: 초판 표가 강제점
     3종을 놓쳤고 셋 다 **변조로 실증**했다(각각 그 줄만 지워도 census 가 `PYSEAL-CENSUS-OK`/exit 0 =
     초록이었다). 즉 "census 가 초록이니 봉인이 전수 유지된다"는 문장이 그 사이 거짓이었다.
       ① `src/bin/cys.rs:16578` `run_scoped`(= `cys run -- <명령>` 임의 명령 스폰의 방어심도) — ⓑ 는
          같은 파일 주석(:8709·:16577)이 니들을 계속 보유해 집합에서 안 빠지므로 못 잡고, ⓒ(iii) 은
          스폰 줄이 `Command::new(&command[0])`(:16573)라 "py"/"python" 이 없어 애초에 지점으로 세지
          않으며, src/lib.rs 의 봉인기전 marker assert(:2624-2628)도 cys.rs 를 목록에 넣지 않았다 —
          2언어 어느 핀도 이 지점을 지키지 않았다.
       ② 층3 호출부 3곳(`src/bin/cys.rs:1257` · `src/bin/cysd/main.rs:1089` ·
          `src-tauri/src/main.rs:5748`) — 층3 은 함수 정의(src/lib.rs:159)만으로는 무효이고 이 세 호출이
          있어야 성립한다(src/lib.rs:150-155 "스레드가 생기기 전 각 바이너리 main 첫 줄" 계약).
          src/lib.rs:2977 핀은 함수를 **직접 호출해** 행동만 검사하므로 호출부 소멸을 보지 못한다.
       ③ 켜짐 값 상수 `src/lib.rs:97 PY_NO_BYTECODE_ON = "1"` — 빈 값이면 CPython 이 '끔'으로 읽어
          층1·층2·층3 이 **동시에** 죽는다(값 규약 근거 src/lib.rs:95-96). cargo 측 핀
          (src/lib.rs:2503 `assert!(!PY_NO_BYTECODE_ON.is_empty(), …)`)은 잡지만, 이 census 의 존재
          이유가 바로 "cargo 를 안 도는 팩 레인"이라 같은 계급의 구멍이었다.
     ★2026-09-27 갱신(0.14.42 발행 준비 · **17점 18줄 → 18점 19줄**) — 0.14.42 가 새로 만든 번들 python
       기동 지점 `src/bin/cysd/teamtoken.rs`(데몬이 팩 `javis_teamtoken.py` 를 대화 승인 토큰 판정마다 띄우는 자식)의
       봉인은 `python_command` 팩토리 호출 **한 줄뿐**이다. 그 줄을 `Command::new(&interp)` 처럼 이름에 "py" 가 없는
       변수로 바꾸면(변조 M6 실증) ⓒ(iii) 탐지 규약("py"/"python" 이름 휴리스틱)과 src/lib.rs 핀이 **둘 다** 못 보고
       census 가 초록(`PYSEAL-CENSUS-OK`/exit 0)이었다 → 그 줄을 강제점으로 등재하고 ⓒ(v) 를 신설했다.
     (표가 세는 것은 줄 번호가 아니라 **비주석 줄의 개수**다 — 주석의 행번호는 2026-09-04 grep 재실측.)
  ⓑ 참조 파일 집합 — `PYTHONDONTWRITEBYTECODE`/`ENV_PY_NO_BYTECODE` 를 언급하는 파일 **39개 목록** 고정
     (2026-09-04 W-A A2: 17→18 · 훅 런처/본체 분할 검체 등재 — 등재 사유는 목록 주석 참조)
     (확장자 13종 · target/node_modules/_worktrees/.git 제외 · 이 파일 자신 제외 · grep -rl 동형).
     신규/소멸 → FAIL: 그 파일의 봉인을 점검한 뒤 목록을 갱신하라(갱신 = "봉인을 확인했다"는 선언).
  ⓒ 신규 진입점 검출(양방향):
     (i)  hooks/**/*.sh(_lib.sh 제외) 가운데 **비주석 줄**에서 `python`/`CYS_PY` 를 쓰는 훅은 `_lib.sh`
          source 필수(+ 소비 훅 하한 29 — 술어가 깨져 0건이 되는 공허 통과 차단). 비주석 한정인 이유:
          cys-statusline.sh 는 주석 "python 등 외부 의존 없음"이 명문 계약인 의존 0 훅이다
          (run_bootstrap_health.py:727-731 의 의도적 제외와 동일 판정).
     (ii) bin/ 직속 비-python 셸 스크립트(셔뱅 sh/bash 판정 · 실행비트 무관 = Windows 체크아웃 안전)가
          비주석 줄에서 `python` 을 부르면 `export PYTHONDONTWRITEBYTECODE=1`(또는 _lib.sh 2줄형
          `PYTHONDONTWRITEBYTECODE=1` + `export PYTHONDONTWRITEBYTECODE` · 값 "1" 고정 = 빈 값은 CPython 이
          '끔'으로 읽는다) 또는 `_lib.sh` source 필수. 현 미봉인 3건은 **명시 allowlist** — 신규 미봉인 =
          FAIL · allowlist 항목의 소멸/봉인/python 미사용 = FAIL(묵은 allowlist 는 의도적으로 정리하라).
     (iii) Rust python 직스폰 지점 수 — src/lib.rs 핀의 탐지 규약(같은 줄에 `Command::new(` 가 닫히고
          인자에 "py" 또는 줄에 "python" · `//` 줄 제외 · vendor/target 제외 · ASCII 소문자화)을 **그대로
          미러**해 {cys.rs 1 · boot_supervisor 1 · cysd/main 2 · tauri/main 4 · native_publication_transition_tests 1} 를 2언어로 핀 — cargo 를
          안 도는 레인에서도 같은 값이 같은 순간에 깨진다.
     (iv) SEAL-1 층4 — bin/*.py 직속 파일의 첫 형제 import 앞에 `sys.dont_write_bytecode = True`
          필수. 외부 호출자의 환경과 무관하게 팩 내부 캐시 쓰기를 막는다(+ 소비 파일 하한 30).
     (v)  ★2026-09-27 신설(0.14.42) 번들 python **해소** 소비 파일 — Rust 비주석 코드에서 `bundled_python3(`
          (cysd 의 번들 인터프리터 절대경로 해소)를 부르는 파일 집합을 **양방향 고정**하고, 각 파일이 비주석
          코드에 봉인 수단(`python_command(` 팩토리 또는 `ENV_PY_NO_BYTECODE` 직봉인)을 **실제로** 갖는지 본다.
          (iii) 이 스폰 줄의 **이름**을 보는 것과 달리 이것은 "번들 인터프리터를 손에 쥔 파일" 을 본다 —
          해소 결과를 이름에 "py" 가 없는 변수로 넘겨 직스폰해도 그 파일의 봉인 수단이 0 이면 잡힌다.
          신규 소비 파일 = FAIL(봉인을 점검한 뒤 BUNDLED_RESOLVER_FILES 에 등재) · 소멸 = FAIL.

종료 코드(run_bootstrap_health 규약과 동형): 0 = 전부 측정·통과(말미 `PYSEAL-CENSUS-OK`) ·
1 = FAIL 1건 이상 · 2 = UNMEASURED(레포 루트에 src/lib.rs 부재 = 팩 단독 설치 — **측정 불능은 통과가
아니다**). 루트 해소: `PYSEAL_CENSUS_ROOT`(비어 있지 않으면 · 변조 대조용 사본 루트) → 기본
dirname(PACK)(= git 워크트리). stdlib 전용 · 쓰기 0 · 결정론(정렬 key=str · LC_ALL 무관) · 실측 <0.1s.
변조 대조(계측 타당성): ceo/bugfix-2026-09-04/impl/W-A/evidence/checks/check-A6-mutation.sh
(초판 = ceo/bugfix-2026-09-03/… · **이 포인터는 계약이 아니라 흔적이다** — 팩 밖 절대경로라 통합
리포로 병합되면 거짓이 될 수 있으니 발견 즉시 갱신하라). 실증 내용: ⓪실 루트 PASS(양성) ·
⓪′**무변조 rsync 전체 사본 PASS**(귀속 기준선 — 부분 사본은 docs/ 결손으로 ⓑ 가 항상 FAIL 해
"무엇 때문에 FAIL 했는가"가 오염된다) · ①cys.rs run_scoped 1줄 제거 ②층3 호출부 3줄 제거
③`PY_NO_BYTECODE_ON` 값 `"1"`→`""` 치환 사본이 각각 **정확히 그 항목만** FAIL(exit 1).

    CYS_PACK_DIR="$(mktemp -d)" python3 cysjavis-pack/bin/tests/test_pyseal_census.py
"""
import os
import re
import string
import sys

# 로케일 비의존 출력(W-A4 선례 · test_seat_latch_negation 동형): cp949 파이프 캡처에서 한글 진단
# UnicodeEncodeError 즉사 방지.
for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

TESTS_DIR = os.path.dirname(os.path.abspath(__file__))
PACK = os.path.dirname(os.path.dirname(TESTS_DIR))
ROOT = os.path.abspath(os.environ.get("PYSEAL_CENSUS_ROOT") or os.path.dirname(PACK))
# ⓑ 자기 제외는 **루트 상대경로**로 — 변조 대조 사본 루트에서도 사본 test 파일이 같은 규칙으로 빠진다.
SELF_REL = "cysjavis-pack/bin/tests/" + os.path.basename(os.path.abspath(__file__))

fails = []


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" — " + detail) if detail else ""))
    if not cond:
        fails.append(name)


def _lines(text):
    """Rust `str::lines()` 동형: '\\n' 분할 + 꼬리 '\\r' 제거(CRLF 체크아웃 안전 · 유니코드 행분리자는
    쪼개지 않는다 — splitlines() 와 달리 (iii) 미러 핀이 Rust 와 같은 줄 경계를 본다)."""
    out = [l[:-1] if l.endswith("\r") else l for l in text.split("\n")]
    if out and out[-1] == "":
        out.pop()
    return out


def _read_text(path):
    with open(path, "rb") as fh:
        return fh.read().decode("utf-8", "replace")


def _code_lines(text, comment):
    """비주석 줄만 [(lineno, line)]. comment = '//'(.rs · doc 주석 `///` 포함) 또는 '#'(셸 · 셔뱅 줄 포함)."""
    return [(i, l) for i, l in enumerate(_lines(text), 1) if not l.lstrip().startswith(comment)]


def _rel(path):
    return os.path.relpath(path, ROOT).replace(os.sep, "/")


# ═══════════════════════════════════════════════════════════════════════════
# ⓐ 강제점 집합 — 18점(패턴 19줄) · 비주석 코드 · 파일별 정확 개수 (행번호는 2026-09-04 실측 · teamtoken.rs 는 2026-09-27)
#   mode "sub"  = 비주석 줄 가운데 패턴을 **부분 문자열**로 포함하는 줄 수
#   mode "line" = 비주석 줄 가운데 패턴과 **줄 전체가 정확히 같은** 줄 수(들여쓰기·조건 분기 안으로
#                 들어가면 "무조건 헤드 export" 계약이 깨진 것이므로 FAIL 이 맞다 — H-PYSEAL-1 과 동형)
#   ★2026-09-04 A6 후속으로 6줄(=6점) 추가 — 6번째는 R2 적대검증이 변조로 찾은 층2 값 줄 — 사유·변조 실증은 상단 독스트링 ⓐ 갱신 절.
# ═══════════════════════════════════════════════════════════════════════════
ENFORCEMENT = (
    ("src/lib.rs", "//", (
        ("sub", 'pub const ENV_PY_NO_BYTECODE: &str = "PYTHONDONTWRITEBYTECODE";', 1),  # 정본 상수 = 키(:94)
        ("sub", 'pub const PY_NO_BYTECODE_ON: &str = "1";', 1),                         # ★정본 상수 = 켜짐 값(:97) —
                                                                                        #   빈 값이면 CPython 이 '끔'으로
                                                                                        #   읽어 층1·2·3 동시 무효(:95-96)
        ("sub", "cmd.env(ENV_PY_NO_BYTECODE, PY_NO_BYTECODE_ON);", 1),                  # python_command 팩토리 = 층1(:133)
        ("sub", "set_var(ENV_PY_NO_BYTECODE, PY_NO_BYTECODE_ON)", 1),                   # in-process 층3 정의(:159)
        ("sub", "ENV_PY_NO_BYTECODE.to_string(),", 1),                                  # spawn_env_pairs 키 = 층2(:1173)
        ("sub", "PY_NO_BYTECODE_ON.to_string(),", 1),                                   # ★spawn_env_pairs **값**(:1174) —
                                                                                        #   층2 는 키·값을 두 줄로 push 한다.
                                                                                        #   값을 `String::new()` 로 바꾸면
                                                                                        #   pane·훅·스케줄 잡이 빈 값을 상속해
                                                                                        #   CPython 이 '끔'으로 읽는다(층2 사망).
                                                                                        #   ③과 정확히 같은 계급의 구멍이었다
                                                                                        #   (2026-09-04 R2 적대검증 변조 실증).
    )),
    ("src/bin/cys.rs", "//", (
        ("sub", "cmd.env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON);", 1),        # ★run_scoped = `cys run -- <명령>`
                                                                                        #   임의 명령 스폰 방어심도(:16578)
        ("line", "    cys::seal_python_bytecode_in_process();", 1),                      # ★층3 호출부 — cys main 선두(:1257)
                                                                                        #   line 모드인 이유: 이 항목의 계약은
                                                                                        #   '스레드 생성 전 main 선두'(lib.rs:150-155)
                                                                                        #   라 **위치**가 본질이다. sub 면 조건
                                                                                        #   분기 안으로 옮겨도 초록이다(R2 실증).
    )),
    ("src/bin/cysd/boot_supervisor.rs", "//", (
        ("sub", ".env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON)", 1),            # run_ensure_team tokio 직봉인(:816)
    )),
    ("src/bin/cysd/main.rs", "//", (
        ("sub", ".env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON)", 1),            # office-bridge tokio 직봉인(:1653)
        ("line", "    cys::seal_python_bytecode_in_process();", 1),                      # ★층3 호출부 — cysd main 선두(:1089)
                                                                                        #   (`#[tokio::main]`→async_main 인 이유)
    )),
    ("src/bin/cysd/teamtoken.rs", "//", (
        ("sub", "let mut cmd = cys::python_command(python());", 1),                     # ★0.14.42 대화 승인 토큰 판정 자식
                                                                                        #   (javis_teamtoken.py · run_with :195) —
                                                                                        #   이 파일의 유일한 봉인이 팩토리 호출이다.
                                                                                        #   직스폰으로 바꾸면 번들 python 이 매 판정
                                                                                        #   마다 캐시를 쓸 수 있다(2026-09-27 등재 ·
                                                                                        #   변조 M6 은 ⓒ(iii) 를 빠져나갔다).
    )),
    ("src-tauri/src/main.rs", "//", (
        ("sub", "cmd.env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON);", 1),        # inject_runtime_path(:4092)
        ("line", "    cys::seal_python_bytecode_in_process();", 1),                      # ★층3 호출부 — GUI main 선두(:5748)
    )),
    ("cysjavis-pack/hooks/_lib.sh", "#", (
        ("line", "PYTHONDONTWRITEBYTECODE=1", 1),                                       # 프리루드 무조건 대입(:265)
        ("line", "export PYTHONDONTWRITEBYTECODE", 1),                                  # + export(:266) — H-PYSEAL-1 짝
    )),
    ("cysjavis-pack/bin/cys-dept", "#", (
        ("line", "export PYTHONDONTWRITEBYTECODE=1", 1),                                # 헤드 단일 지점 export(:42)
    )),
    ("scripts/installer-app/install-core.sh", "#", (
        ("line", "export PYTHONDONTWRITEBYTECODE=1", 1),                                # DMG 설치 코어(:67)
    )),
    ("scripts/verify-gatekeeper-user-path.sh", "#", (
        ("sub", 'PYTHONDONTWRITEBYTECODE=1 "$PYB"', 1),                                 # ⑥-B SEAL-1 완화 프로브(:334)
    )),
)


def check_enforcement():
    for rel, comment, pats in ENFORCEMENT:
        path = os.path.join(ROOT, *rel.split("/"))
        if not os.path.isfile(path):
            for _mode, pat, _want in pats:
                check("ⓐ %s :: %s" % (rel, pat), False,
                      "파일 부재 — 강제점 소실 또는 이동(이동이면 봉인을 확인하고 ENFORCEMENT 표를 갱신하라)")
            continue
        code = _code_lines(_read_text(path), comment)
        for mode, pat, want in pats:
            if mode == "line":
                hits = [i for i, l in code if l == pat]
            else:
                hits = [i for i, l in code if pat in l]
            check("ⓐ %s :: %s" % (rel, pat), len(hits) == want,
                  "비주석 %d줄(기대 %d) @%s%s" % (
                      len(hits), want, ",".join(str(i) for i in hits) or "-",
                      "" if len(hits) == want else
                      " — 0이면 봉인 소실(SEAL-1 .pyc 번들 오염 재발 경로), 초과면 중복 강제(정본 흐림) "
                      "→ 봉인을 확인한 뒤 ENFORCEMENT 표를 갱신하라"))


# ═══════════════════════════════════════════════════════════════════════════
# ⓑ 참조 파일 집합 — grep -rl 동형(확장자 13종 · 4 디렉토리 제외 · 자기 제외) · 2026-09-04 실측 18
#   (확장자 없는 cysjavis-pack/bin/cys-dept 는 정의상 이 집합 밖이고 ⓐ·ⓒ(ii) 가 핀한다.)
# ═══════════════════════════════════════════════════════════════════════════
REF_EXTS = (".rs", ".sh", ".py", ".ts", ".js", ".md", ".toml", ".yml", ".yaml", ".json", ".plist", ".bat", ".ps1")
REF_SKIP_DIRS = frozenset(("target", "node_modules", "_worktrees", ".git"))
REF_NEEDLES = (b"PYTHONDONTWRITEBYTECODE", b"ENV_PY_NO_BYTECODE")
# 2026-10-23 at cc93b458 (0.14.53 WP3): 39 files under REF_EXTS, REF_SKIP_DIRS, SELF_REL
# and either REF_NEEDLES byte string (including comments); symlinks are not followed.
REFERENCING_FILES = (  # 정렬 key=str(코드포인트 순 · LC_ALL=C sort 와 동일) · 중복 없음
    # 0.14.52 seal audit: New C8 marker/name readers and consumer control set the seal on each Python command.
    ".github/workflows/ci-branch.yml",
    # ★2026-09-04 W-A 등재(IG-9 워크플로 생산자 쌍 `67e4849`/`9d452d9` 로 유입).
    #   **봉인 점검 결과(등재 = 이 선언)**: 이것은 **진짜 강제점**이다 — 주석·문서 언급이 아니라
    #   스텝 env 로 `PYTHONDONTWRITEBYTECODE: '1'` 을 실제로 건다(`:255`). 그 스텝이 Windows
    #   러너에서 python 을 호출하므로 봉인이 그 실행에 **적용된다**. 따라서 니들 보유는 정상이며
    #   제거 대상이 아니다(제거하면 그 레인만 봉인이 빠진다).
    # ★2026-09-04 W-C C1 등재 — 동봉 런타임 봉인(runtime-manifest) 배선. **봉인 점검 결과**:
    #   둘 다 **새 python 진입점이 맞다**(러너 python3 로 javis_runtime_seal.py 를 emit/verify
    #   호출한다). 그래서 전 호출 지점에 봉인을 붙였다 — release.yml 은 두 호출 모두 인라인
    #   `PYTHONDONTWRITEBYTECODE=1` 접두, windows-build.yml 은 emit 이 인라인 접두이고 설치본
    #   대조 스텝은 step-level `env:` 로 건다. 봉인이 필요한 이유가 이 레인에서는 특히 구체적이다:
    #   검증 대상이 **동봉 런타임 트리 자신**이라, 판독기가 그 트리 안에 __pycache__ 를 새로 쓰면
    #   자기가 검사할 대상을 오염시켜 '추가 파일' 오탐을 만든다(SEAL-1 과 같은 계급).
    # 0157-OWNRUN: the six Mac jobs of release.yml, moved with their sealed python calls. No new python entry point.
    ".github/workflows/mac-tests.yml",
    ".github/workflows/release.yml",
    ".github/workflows/windows-build.yml",
    # 0.14.52 seal audit: New C8 marker reader sets the seal on its selected Python child.
    ".github/workflows/windows-health.yml",
    # ★2026-09-22 통합(0.14.39 · WP-D-cli autopilot self-test) 등재. **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도 강제점도 **아니다**. 니들은 이 모듈의 자기검체(`--self-test`)가 쓰는 **밀폐
    #   env 한 줄**(`"PYTHONDONTWRITEBYTECODE": "1"`)이다 — javis_wakeup 배달 멱등키 전제를 셸 스텁
    #   `cys` 로 재는 구간이라 `os.environ` 을 상속하지 않는 env 를 손으로 조립하고, 그 자리에서 봉인을
    #   **벗기지 않고 상속 방향으로** 다시 건다(test_lane_redirect.py·test_role_authority_shell.py 와 같은 계급).
    #   프로덕션 경로(틱·escalate)는 python 자식을 띄우지 않으므로 강제점 계수에 들어가지 않는다.
    "cysjavis-pack/bin/javis_cycle_autopilot.py",
    # ★2026-09-08 P6 등재(0.14.31 · 역할 해소 단일 소유 모듈 신설). **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도, 강제점도 **아니다**. 이 모듈이 띄우는 자식은 Rust 바이너리 `cys` 하나뿐이고
    #   (`surface-role` 조회), 그 자식 env 는 부모 것을 그대로 복사해 넘긴다 — 즉 봉인을 **벗기지도
    #   새로 걸지도 않는다**(벗겼다면 그것이 SEAL-1 재발이고, 새로 걸었다면 강제점으로 세야 한다).
    #   니들 보유 사유는 그 사실을 적어 둔 주석 1줄이다(성격 표기이지 누락이 아니다).
    "cysjavis-pack/bin/javis_role.py",
    # 0.15.2 s1-context (unit 20) R-14: the five ctxstore test helpers and tests build the env of the python child they start
    #   (env.update / dict(os.environ, ...)) and set PYTHONDONTWRITEBYTECODE=1 in it - the sealing direction, never a strip
    #   (same class as test_lane_redirect.py). Not a new bundled-python entry point.
    "cysjavis-pack/bin/tests/ctxstore/foldcase.py",
    "cysjavis-pack/bin/tests/ctxstore/hookcase.py",
    "cysjavis-pack/bin/tests/ctxstore/test_context_gate.py",
    "cysjavis-pack/bin/tests/ctxstore/test_ctx_f2_c10_bounded_fold.py",
    "cysjavis-pack/bin/tests/ctxstore/test_ctx_f2_c3_verified_append.py",
    # 0.15.2 S1-WIRING-CONTEXT: same class - the driver child's env gets PYTHONDONTWRITEBYTECODE=1 (sealing direction); the
    #   row-text cells run `python3 -I -B` (-B). Not a new bundled-python entry point.
    "cysjavis-pack/bin/tests/ctxstore/test_ctx_lane_auto.py",
    "cysjavis-pack/bin/tests/run_bootstrap_health.py",
    # INT3 R11 (0.15.6, A4578 S2b 0d548e48d): seal checked - a test harness, not a new python entry point. It sets
    #   PYTHONDONTWRITEBYTECODE=1 for itself and every child (:138) and starts its python children with -B (:127, :401, :721).
    "cysjavis-pack/bin/tests/test_a4578_s2b.py",
    # ★2026-09-04 W-A A2 등재 — 훅 런처/본체 분할 검체. **봉인 점검 결과(등재 = 이 선언)**:
    #   python 서브프로세스를 하나도 띄우지 않는다(스폰 대상은 전부 `sh`/`dash`/`bash` 런처다) —
    #   따라서 새 python 진입점도 강제점도 아니다. 니들을 보유하는 이유는 단 하나, 프리루드의
    #   봉인(SEAL-1)이 훅 본체까지 **상속되는지 관측**하기 때문이다(PRELUDE-1b).
    # ★0.14.55 P4 C-08 등재(WP12-B2 rotation probe 포팅 92044e48 로 유입).
    #   **봉인 점검 결과(등재 = 이 선언)**: 이것은 **진짜 강제점**이다 — 주석·문서 언급이 아니라
    #   `probe_rotation_bins` 셸 조각을 real bash 로 돌릴 때 자식 env 에 `PYTHONDONTWRITEBYTECODE="1"`
    #   을 실제로 건다(`:1583`). 그 자식이 python 을 부르는 경로를 포함하므로 봉인이 그 실행에
    #   **적용된다**. 따라서 니들 보유는 정상이며 이 등재가 맞다.
    "cysjavis-pack/bin/tests/test_dept_name_guard.py",
    "cysjavis-pack/bin/tests/test_hook_launcher_split.py",
    # ★2026-10-06 0.14.44 WA 등재 — 브리지 스크립트 단독 실행 검체. **봉인 점검 결과(등재 = 이 선언)**:
    #   강제점이 아니라 **밀폐 env 를 짜는 한 줄**이다 — 검체가 `sys.executable` 로 `javis_hud_bridge.py` 를 띄울 때
    #   env 를 `os.environ` 상속 없이 새로 짜므로 봉인(`PYTHONDONTWRITEBYTECODE=1`)을 직접 실어 준다(벗기지 않고
    #   거는 방향 · test_lane_redirect 와 같은 계급). 새 번들 python 진입점은 아니다.
    "cysjavis-pack/bin/tests/test_hud_bridge_0144_specimen.py",
    # ★2026-09-21 WP-B-hooks 등재 — 레인 가드 위임(R안)·표식·C83 검체. **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도 강제점도 **아니다**. 이 검체가 띄우는 것은 `sh <훅>`(훅이 `$CYS_PY` 로 python 을
    #   exec 하는 능력 게이트 포함)과 `sys.executable` 로 도는 `javis_mission.py status --json` 뿐이고,
    #   그 env 는 `os.environ` 을 **상속하지 않는 밀폐 env** 라 봉인을 검체가 직접 실어야 한다 — 니들은
    #   그 밀폐 env 한 줄(`"PYTHONDONTWRITEBYTECODE": "1"`)이다(test_role_authority_shell 과 같은 계급 ·
    #   벗기지 않고 상속 방향으로 건다). 실험실 팩(hooks/·bin/*.py 사본)에 `.pyc` 가 남으면 그 사본이
    #   tempfile 과 함께 사라지므로 봉인 관측 축은 아니다.
    "cysjavis-pack/bin/tests/test_lane_redirect.py",
    "cysjavis-pack/bin/tests/test_org_audit.py",
    # 0.14.52 seal audit: Private child env seals Rust cys/cysd descendants; no direct Python child.
    "cysjavis-pack/bin/tests/test_phoenix_c6_reap.py",
    # ★2026-10-09 0.14.48 A 등재 — phoenix 기본 인코딩 내성 검체. **봉인 점검 결과(등재 = 이 선언)**:
    #   강제점이 아니라 **자식 env 를 짜는 두 줄**이다 — `_bare_env()`(os.environ 사본에서 UTF-8 강제 변수만 벗기고
    #   `PYTHONDONTWRITEBYTECODE=1` 을 직접 싣는다 — 벗기지 않고 상속 방향으로 다시 건다)와 끝에서 끝 E 의 데몬 자식 env 한 줄.
    #   검체가 `sys.executable` 로 띄우는 python 자식은 전부 `_bare_env()` 를 거치므로 봉인이 그 실행에 적용된다
    #   (test_lane_redirect.py·test_role_authority_shell.py 와 같은 계급). 프로덕션 경로의 새 python 진입점이 아니다.
    "cysjavis-pack/bin/tests/test_phoenix_encoding_default.py",
    # PKG-3A (0.14.56): a specimen, not an entry point - like test_wp18 it imports product modules
    #   (javis_preflight, javis_skillscan, javis_checklist, javis_actprobe) in rig children, so their env
    #   carries PYTHONDONTWRITEBYTECODE to keep .pyc out of the tree it measures.
    "cysjavis-pack/bin/tests/test_pkg3a_owned_tools.py",
    # ★2026-09-08 통합 단계 등재(오너 참고1 · CONTRACTS §B-11 "음성 검체 1개 추가").
    #   **봉인 점검 결과(등재 = 이 선언)**: 새 python 진입점도 강제점도 **아니다** — 이 파일은
    #   봉인을 *강제*하는 게 아니라 봉인이 실제로 듣는지를 **관측**한다(데몬이 주입하는 env 를
    #   재현해 인터프리터를 한 번 돌리고 트리에 `.pyc` 가 0개임을 재는다). 니들 보유 이유는 그
    #   env 이름·값을 실제로 싸서 돌려야 하기 때문이다. ba 축은 이 census 의 ⓐ·ⓒ(iii) 와 같은
    #   사실을 **정적이 아니라 실행으로** 재는 짝이다(정적 핀만 있을 때 남는 계급 — "env 를 실었다"와
    #   "실었는데 인터프리터가 무시한다"의 차이 — 을 닫는다).
    "cysjavis-pack/bin/tests/test_pyseal_negative_specimen.py",
    # ★2026-09-15 WP6-6 등재 — 부트 유예 앵커 검체(0.14.31 감사 · 17bb59d 로 CI 이름 루프 5곳 등재 뒤
    #   이 census 가 신규 검출). **봉인 점검 결과(등재 = 이 선언)**: 강제점 **아니다** — env 를 걸거나
    #   벗기는 코드 줄이 0이다. 이 검체가 스폰하는 것은 가짜 `cys` 스텁(`#!/bin/sh`)과 게이트 자기호출
    #   (`sys.executable` = 검체를 띄운 그 인터프리터 · env 는 `os.environ` 복사 + override 라 봉인이
    #   **상속**된다 — 벗기지도 새로 걸지도 않음)뿐이라 번들 python 의 새 진입점도 아니다. 니들 보유는
    #   docstring 의 실행 규약 예시 1줄(`… PYTHONDONTWRITEBYTECODE=1 \ python3 …`)뿐이다(성격 표기이지
    #   누락이 아니다 — 지우면 검체 실행 규약 안내가 사라질 뿐 봉인은 그대로다).
    "cysjavis-pack/bin/tests/test_resource_gate_boot_anchor.py",
    # ★2026-09-08 P6 등재 — 셸 역할 권위·단일소유 가드 검체. **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도 강제점도 아니다. 이 검체가 스폰하는 것은 `sh`/`bash`/`cys-dept`(bash)와
    #   가짜 `cys` 스텁(sh)뿐이다. 니들은 **밀폐 env 를 짜는 한 줄**에 있다 — 검체가 띄우는 셸이
    #   번들 python 을 물었을 때 그 자식이 캐시를 쓰지 않도록 상속시키는 것이라 봉인 방향이 옳다.
    "cysjavis-pack/bin/tests/test_role_authority_shell.py",
    # ★2026-09-08 P6 수렴 등재 — 독립 판정관 회귀 핀. **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도 강제점도 아니다. 이 검체가 스폰하는 것은 `bash`(게이트 훅)·`sh`(슬러그
    #   대조)·`cys-dept`(bash)와 가짜 `cys` 스텁(sh)뿐이고, 파이썬은 **자기 프로세스 안에서**
    #   `javis_role`/`javis_org`/`javis_snapshot` 을 import 해 쓴다(자식 python 0).
    #   니들은 `cys-dept` 를 `env -i` 로 띄울 때 짜는 **밀폐 env 한 줄**에 있다 — 그 셸이 번들
    #   python 을 물었을 때 자식이 `__pycache__` 를 쓰지 않도록 상속시키는 것이라 봉인 방향이 옳다
    #   (빼면 검체가 팩 트리를 오염시킨다 = SEAL-1 과 같은 계급).
    "cysjavis-pack/bin/tests/test_role_authority_triage.py",
    # ★2026-10-24 WP18 등재(skillscan fail-open 봉인 검체 신설). **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도 **프로덕션 강제점도 아니다** — 이 파일은 검체다. 니들을 가진 이유는
    #   이 검체가 **제품 모듈을 리그에서 자식으로 import 해 돌린다**는 점이다: ⓐ 실제
    #   `Preflight.c60_gate_wiring()` 구동(드라이버가 `cysjavis-pack/bin` 을 sys.path 에 넣고
    #   javis_preflight 를 import 한다) ⓑ 제품 스캐너 사본 실행. 그 자식이 봉인 없이 돌면
    #   **저장소 트리의 `cysjavis-pack/bin/__pycache__` 에 .pyc 를 쓴다** — 검체가 자기가 재는
    #   트리를 오염시키는 SEAL-1 과 같은 계급이다. 그래서 두 자식 env 에 `PYTHONDONTWRITEBYTECODE`
    #   를 **상속 방향으로** 다시 건다(벗기지 않는다 · javis_cycle_autopilot.py 와 같은 계급).
    #   훅 갈래(run_hook)는 제품 트리를 import 하지 않고 임시 팩의 스텁만 돌리므로 니들이 없다 —
    #   그 사실도 검체가 스스로 재고 있다(F6 가 리그 전수를 순회해 .pyc 0 을 단언한다).
    "cysjavis-pack/bin/tests/test_wp18_skillscan_failopen.py",
    "cysjavis-pack/hooks/_lib.sh",
    "docs/RELEASE.md",
    # ★2026-09-04 W-C 등재 — 사용자 대면 릴리스 노트. **봉인 점검 결과**: 진입점도 강제점도
    #   아니다. python 을 한 번도 띄우지 않으며, 니들은 W-A A6(번들 파이썬 캐시 차단의 전 지점
    #   회귀 테스트)를 사용자 언어로 설명하는 **산문 1줄**에만 있다. 등재 이유는 이 센서스가
    #   확장자 기준 전수 스캔이라 산문 언급도 집합에 들어오기 때문이다(누락이 아니라 성격 표기).
    "docs/RELEASE_NOTES_0.14.30.md",
    "docs/plans/v4-repair-spec.md",
    "scripts/deploy_gate.py",
    "scripts/installer-app/install-core.sh",
    "scripts/precompile-bundled-python.sh",
    # 0.14.52 seal audit: All three subprocess sites receive sealed env; Python shims/direct child also use -B.
    "scripts/tests/test_c8_ci_consumer.py",
    # ★2026-09-26 등재(0.14.42 · 11b8ddd9 FATAL-1 이 넣은 검체 — 그 뒤 이 census 가 5개 CI 팩 루프에서 적색이었다.
    #   6371f8bd 기준에서도 같은 FAIL 1건이므로 R3 가 만든 적색이 아니다). **봉인 점검 결과(등재 = 이 선언)**:
    #   새 python 진입점도 제품 강제점도 **아니다**. 이 검체가 띄우는 것은 샌드박스 cysd(Rust)·트립와이어 `cys`
    #   스텁(sh)·`/bin/ps` 뿐이고, 니들은 그 샌드박스 env 를 짜는 한 줄(`PYTHONDONTWRITEBYTECODE="1"`)이다 —
    #   `os.environ` 복사본 위에 봉인을 **상속 방향으로** 다시 건다(cysd 가 팩 python 을 띄워도 캐시를 쓰지 않게 ·
    #   test_lane_redirect·test_role_authority_shell 과 같은 계급). 벗기는 줄은 0이다.
    "scripts/tests/test_cysd_dispatch_storm_e2e.py",
    # 2026-10-29 registration (0.14.56 H-04-R, worker-15; head ruling on INTEG-DRYRUN-1: register, do not drop the
    #   line). Needle: ONE occurrence, the docstring run line `PYTHONDONTWRITEBYTECODE=1 python3 scripts/tests/...`,
    #   which is how ci-branch runs it. **Seal inspection result**: NOT a python entry point and NOT a product
    #   enforcement point; it starts NO child process (the checked scripts are loaded in-process with
    #   importlib exec_module and their main() is called with redirected stdout/stderr), so it neither strips
    #   nor sets the seal.
    "scripts/tests/test_download_page_check.py",
    # 2026-10-23 registration (0.14.53 WP3 B-437 R1-R3 added the G1/G6 specimens for the gate step 6-B SEAL-1
    #   relaxation, which is how this file entered the set: f0ac3b0c holds 0 needles, cc93b458 holds 19
    #   (19 occurrences on 19 lines, all PYTHONDONTWRITEBYTECODE; ENV_PY_NO_BYTECODE 0).
    #   **Seal inspection result (registering IS that declaration)**: NOT a new python entry point and NOT a product
    #   enforcement point. Its children are `bash` (the two gate scripts under test), `git`, `hdiutil`, `xattr`,
    #   `sleep`, and ONE `sys.executable` call (:730, the host interpreter already running the specimen, for
    #   `seal emit`) spawned with NO env= at all, so it strictly inherits and never strips - the same class this list
    #   already decided for test_resource_gate_boot_anchor above ("env 는 os.environ 복사 + override 라 봉인이
    #   상속된다 — 벗기지도 새로 걸지도 않음"), and strictly weaker than it;
    #   every bundled-interpreter path it names is a FAKE python3 it writes under its own temp mountpoint, and the
    #   file holds no /Applications path at all. Its needles are (a) assertion text mirroring the gate PASS/FAIL
    #   lines, (b) a fake interpreter body branching on the variable, (c) one extra_env entry that SIMULATES an
    #   inheriting caller for G6, and (d) an assertion that the production script still carries
    #   `env -u PYTHONDONTWRITEBYTECODE "$PY"` for step 6-A (the intended judgement change locked by BAR-R2-AMEND-1).
    #   No line strips the seal from a product path, so needle retention is correct; deleting the literal to keep this
    #   census quiet would only hide the specimen from it (the M6 class of mutation this file exists to catch).
    "scripts/tests/test_release_postprocess_gate.py",
    # 0.14.52 seal audit: Private sealed env reaches bash workflow bodies and their Python verifier children.
    "scripts/tests/test_unix_pty_results.py",
    "scripts/verify-gatekeeper-user-path.sh",
    "src-tauri/src/main.rs",
    "src/app_bundle.rs",
    "src/bin/cys.rs",
    "src/bin/cysd/boot_supervisor.rs",
    # 0.14.52 seal audit: Rig-held EnvGuard and pane spawn seal cover the shell-string Python child.
    "src/bin/cysd/caller_matrix_tests.rs",
    "src/bin/cysd/main.rs",
    # 0.14.52 seal audit: Python supervisor and compiler override both restore seal after env_clear; embedded children inherit it.
    "src/bin/cysd/native_publication_transition_tests.rs",
    "src/bin/cysd/schedule.rs",
    "src/bin/cysd/state.rs",
    "src/lib.rs",
    # ★2026-11-14 T5b 등재(0.15.0 「스스로 해결」 예행·보호장치 심사 · 종전 43개 → 46개). **봉인 점검 결과(등재 = 이 선언)**:
    #   셋 다 새 번들 python 진입점이 아니고 **봉인을 거는 쪽**이다 — 예행·심사는 자식 env 를 `env_clear` 로 새로
    #   짜므로(상속 없음) 보통 좌석이 데몬에게서 물려받는 봉인(`PYTHONDONTWRITEBYTECODE=1`)을 그 env 에 직접 싣는다
    #   (replay.rs `base_env` · screen.rs 의 훅 시험 env 두 곳 · rehearsal.rs 의 컴파일 검사는 `-B` 와 함께). 벗기지
    #   않고 거는 방향이다 — 예행이 깐 팩 사본에 `__pycache__` 가 남지 않는다(test_lane_redirect 와 같은 계급).
    "src/repair/rehearsal.rs",
    # 2026-11-16 WY1 registration (0.15.0, RULINGS LH2 — 48 → 49 files). **Seal inspection result (registering IS
    #   that declaration)**: NOT a new python entry point and NOT a product enforcement point; a Rust test module.
    #   Its needles (3 lines) are ASSERTIONS that the seal is SET: `check_child_env` states
    #   `PYTHONDONTWRITEBYTECODE=1`, and a real child of the non-unix check path sees exactly
    #   `PYTHONDONTWRITEBYTECODE=1` + `CYS_NO_AUTOSTART=1`. Its one real Python spawn goes through the
    #   product's `bounded_py_compile` (the sealed `python_command` factory, the seal restated after `env_clear`, `-B`),
    #   and the test asserts no `__pycache__` next to the checked file. Its other "interpreters" are fake `/bin/sh`
    #   scripts. No line strips the seal (same class as replay.rs / rehearsal.rs above).
    "src/repair/rehearsal_tests.rs",
    "src/repair/replay.rs",
    "src/repair/screen.rs",
    # 2026-12-22 A6172 registration (0.15.6, 54 -> 55 files). Seal inspection result: a Rust test, no product entry point. Its one Python
    #   child is the start check javis_preflight.py, started by `run_with`, which sets PYTHONDONTWRITEBYTECODE=1 for every child.
    "tests/linked_department.rs",
)


def check_referencing():
    want = list(REFERENCING_FILES)
    check("ⓑ 핀 목록 정렬·중복 없음(%d)" % len(want), want == sorted(set(want), key=str),
          "REFERENCING_FILES 는 key=str 정렬·유일해야 diff 가 결정론이다")
    found, unreadable = [], []
    for dp, dns, fns in os.walk(ROOT):
        dns[:] = sorted((d for d in dns if d not in REF_SKIP_DIRS), key=str)
        for fn in sorted(fns, key=str):
            if not fn.endswith(REF_EXTS):
                continue
            p = os.path.join(dp, fn)
            if os.path.islink(p):  # grep -r 동형: 명령행 인자가 아닌 심링크는 따라가지 않는다
                continue
            rel = _rel(p)
            if rel == SELF_REL:
                continue
            try:
                with open(p, "rb") as fh:
                    blob = fh.read()
            except OSError as e:
                unreadable.append("%s(%s)" % (rel, e.__class__.__name__))
                continue
            if any(n in blob for n in REF_NEEDLES):
                found.append(rel)
    found = sorted(found, key=str)
    check("ⓑ 참조 파일 전수 판독", not unreadable, "판독 실패 %s — 측정 불능은 통과가 아니다" % unreadable)
    added = sorted(set(found) - set(want), key=str)
    removed = sorted(set(want) - set(found), key=str)
    detail = "실측 %d" % len(found)
    if added:
        detail += " · 신규 %s → 그 파일이 새 python 진입점/강제점인지 봉인을 점검한 뒤 REFERENCING_FILES 에 등재하라" % added
    if removed:
        detail += " · 소멸 %s → 강제점/참조 소실인지 확인한 뒤 목록에서 내려라" % removed
    check("ⓑ 참조 파일 집합 %d개 고정" % len(want), not added and not removed, detail)


# ═══════════════════════════════════════════════════════════════════════════
# ⓒ(i) hooks/**/*.sh — 비주석 python/CYS_PY 소비 훅은 _lib.sh source 필수 (+ 소비 훅 하한)
# ═══════════════════════════════════════════════════════════════════════════
# `. "$(dirname "$0")/_lib.sh" …` · `. "$(dirname "$0")/../_lib.sh" …` · 2단 폴백 `|| . "${CYS_PACK_DIR…}/hooks/_lib.sh"`
LIB_SOURCE_RE = re.compile(r'^\s*(?:\|\||&&)?\s*(?:\.|source)\s+.*_lib\.sh')
HOOK_CONSUMER_FLOOR = 29  # 2026-09-03 실측 29(의존 0 훅 2 = cys-hook.sh·cys-statusline.sh 제외) — 축소 회귀·술어 붕괴 차단


def check_hooks():
    hooks_dir = os.path.join(ROOT, "cysjavis-pack", "hooks")
    if not os.path.isdir(hooks_dir):
        check("ⓒ(i) hooks 디렉토리", False, "%s 부재 — 측정 불능은 통과가 아니다" % hooks_dir)
        return
    consumers, nosrc = [], []
    for dp, dns, fns in os.walk(hooks_dir):
        dns[:] = sorted(dns, key=str)
        for fn in sorted(fns, key=str):
            if not fn.endswith(".sh") or fn == "_lib.sh":
                continue
            p = os.path.join(dp, fn)
            rel = os.path.relpath(p, hooks_dir).replace(os.sep, "/")
            code = [l for _i, l in _code_lines(_read_text(p), "#")]
            if not any(("python" in l or "CYS_PY" in l) for l in code):
                continue
            consumers.append(rel)
            if not any(LIB_SOURCE_RE.match(l) for l in code):
                nosrc.append(rel)
    check("ⓒ(i) python/CYS_PY 소비 훅 전수 _lib.sh source", not nosrc,
          "미적용 %s — 프리루드 없이 $CYS_PY/번들 python 을 부르면 SEAL-1 훅 층 밖이다(H-PYSEAL-1 참조): "
          "훅 선두에 2단 source 프리루드를 넣어라" % nosrc if nosrc else "소비 훅 %d개 전부 source" % len(consumers))
    check("ⓒ(i) 소비 훅 하한 %d" % HOOK_CONSUMER_FLOOR, len(consumers) >= HOOK_CONSUMER_FLOOR,
          "실측 %d%s" % (len(consumers),
                        "" if len(consumers) >= HOOK_CONSUMER_FLOOR else
                        " — 훅 삭제면 하한을 내리고, 아니면 소비 술어(python/CYS_PY · 비주석)가 깨진 것이다"))


# ═══════════════════════════════════════════════════════════════════════════
# ⓒ(ii) bin/ 직속 비-python 셸 스크립트 — python 호출 시 봉인 필수 · 미봉인 allowlist 양방향 고정
# ═══════════════════════════════════════════════════════════════════════════
SHELL_SHEBANG_RE = re.compile(r'^#!\s*(?:\S*/)?(?:env\s+(?:-S\s+)?)?(?:sh|bash|dash|ksh|zsh)(?:\s|$)')
EXPORT_ONE_RE = re.compile(r'(?:^|[;\s])export\s+PYTHONDONTWRITEBYTECODE=1(?:[;\s]|$)')
ASSIGN_ONE_RE = re.compile(r'(?:^|[;\s])PYTHONDONTWRITEBYTECODE=1(?:[;\s]|$)')
EXPORT_BARE_RE = re.compile(r'(?:^|[;\s])export\s+PYTHONDONTWRITEBYTECODE(?:[;\s]|$)')
# 2026-09-03 실측 미봉인 3건 — 개발용 e2e/게이트 셸(호스트 python3 · 번들 밖 경로). 신규 항목 추가는
# "왜 봉인이 불필요한가"를 이 주석에 적는 결정이지, FAIL 을 끄는 스위치가 아니다.
BIN_UNSEALED_ALLOWLIST = ("javis_org_e2e.sh", "javis_purge_e2e.sh", "rsi-gate.sh")


def _shell_sealed(code):
    return (any(EXPORT_ONE_RE.search(l) for l in code)
            or (any(ASSIGN_ONE_RE.search(l) for l in code) and any(EXPORT_BARE_RE.search(l) for l in code))
            or any(LIB_SOURCE_RE.match(l) for l in code))


def check_bin():
    bin_dir = os.path.join(ROOT, "cysjavis-pack", "bin")
    if not os.path.isdir(bin_dir):
        check("ⓒ(ii) bin 디렉토리", False, "%s 부재 — 측정 불능은 통과가 아니다" % bin_dir)
        return
    info = {}  # name -> (python 호출 여부, 봉인 여부) · 셸 셔뱅 파일만(.py/.json 등은 밖)
    for name in sorted(os.listdir(bin_dir), key=str):
        p = os.path.join(bin_dir, name)
        if not os.path.isfile(p):
            continue
        text = _read_text(p)
        first = _lines(text)[0] if text else ""
        if not SHELL_SHEBANG_RE.match(first):
            continue
        code = [l for _i, l in _code_lines(text, "#")]
        info[name] = (any("python" in l for l in code), _shell_sealed(code))
    new_unsealed = sorted((n for n, (py, sealed) in info.items()
                           if py and not sealed and n not in BIN_UNSEALED_ALLOWLIST), key=str)
    check("ⓒ(ii) bin/ 셸 스크립트 신규 미봉인 0", not new_unsealed,
          ("미봉인 %s — 헤드에 `export PYTHONDONTWRITEBYTECODE=1` 또는 _lib.sh source 를 넣어 봉인하라"
           "(번들 python 이 .pyc 를 쓰면 코드서명 파손)" % new_unsealed) if new_unsealed
          else "셸 스크립트 %d개 검사(python 호출 %d · 봉인 %d · allowlist %d)" % (
              len(info), sum(1 for py, _s in info.values() if py),
              sum(1 for py, s in info.values() if py and s), len(BIN_UNSEALED_ALLOWLIST)))
    stale = []
    for n in BIN_UNSEALED_ALLOWLIST:
        if n not in info:
            stale.append("%s(소멸 또는 셸 셔뱅 아님)" % n)
        elif not info[n][0]:
            stale.append("%s(python 미사용)" % n)
        elif info[n][1]:
            stale.append("%s(봉인됨)" % n)
    check("ⓒ(ii) 미봉인 allowlist %d건 현행" % len(BIN_UNSEALED_ALLOWLIST), not stale,
          ("묵은 항목 %s — 의도적으로 BIN_UNSEALED_ALLOWLIST 에서 내려라(허수 allowlist 는 신규 미봉인의 은신처)"
           % stale) if stale else "소멸·봉인·python 미사용 0")
    sealed_names = sorted((n for n, (py, s) in info.items() if py and s), key=str)
    check("ⓒ(ii) 봉인 술어 실증(cys-dept 봉인 인식)", "cys-dept" in sealed_names,
          "봉인 %s" % sealed_names)


# ═══════════════════════════════════════════════════════════════════════════
# ⓒ(iii) Rust python 직스폰 지점 — src/lib.rs bundled_python_spawn_sites_are_enumerated_and_sealed 미러
# ═══════════════════════════════════════════════════════════════════════════
RUST_SPAWN_PIN = {  # Rust 핀 expected 와 동일 값(2026-08-26 실측 · 2026-09-03 파이썬 미러 재실측 일치)
    "src/bin/cys.rs": 1,                  # 테스트(tar escape 재현 · 호스트 python) · 층3 바닥
    "src/bin/cys/row25_carrier_tests.rs": 1,  # 95af63eb0 fixture: python3 -I -B, env_clear; mirrors src/lib.rs
    "src/bin/cysd/boot_supervisor.rs": 1,  # run_ensure_team · .env 직봉인
    "src/bin/cysd/native_publication_transition_tests.rs": 1,  # Existing Rust mirror: sealed supervisor.
    "src/bin/cysd/main.rs": 2,             # office-bridge(tokio 직봉인) + self-test 게이트
    "src-tauri/src/main.rs": 3,            # orchestra/resource-gate/boot · inject_runtime_path
    # 0.15.3 ROTATE-STALE-ROLE moved one test spawn out of main.rs (Rust pin updated in 090a11ae; this mirror was missed)
    "src-tauri/src/stale_role_tests.rs": 1,  # test rig spawn, sealed by apply_orchestra_boot_env
    "src/pack_update4_tests.rs": 1,        # UPDATE4 fixture: `-I -B`; mirrors src/lib.rs
}
_ASCII_LOWER = str.maketrans(string.ascii_uppercase, string.ascii_lowercase)  # Rust to_ascii_lowercase 동형


def check_rust_spawn():
    needle = "Command" + "::" + "new("  # Rust 핀과 같은 조각 결합(자기참조 회피 관례 통일)
    files = []
    for base in (("src",), ("src-tauri", "src")):
        for dp, dns, fns in os.walk(os.path.join(ROOT, *base)):
            dns[:] = sorted((d for d in dns if d not in ("vendor", "target")), key=str)
            for fn in sorted(fns, key=str):
                if fn.endswith(".rs"):
                    files.append(os.path.join(dp, fn))
    check("ⓒ(iii) .rs 소스 트리 스캔(>10)", len(files) > 10,
          "files=%d%s" % (len(files), "" if len(files) > 10 else " — 측정 불능은 통과가 아니다"))
    found, bad_utf8 = {}, []
    for f in files:
        with open(f, "rb") as fh:
            raw = fh.read()
        try:
            src = raw.decode("utf-8")  # Rust read_to_string 동형(엄격) — rustc 도 비-UTF-8 소스를 거부한다
        except UnicodeDecodeError:
            bad_utf8.append(_rel(f))
            continue
        rel = _rel(f)
        for line in _lines(src):
            t = line.lstrip()
            if t.startswith("//"):
                continue
            pos = t.find(needle)
            if pos < 0:
                continue
            rest = t[pos + len(needle):]
            close = rest.find(")")
            if close < 0:
                continue
            arg = rest[:close].translate(_ASCII_LOWER)
            if "py" in arg or "python" in t.translate(_ASCII_LOWER):
                found[rel] = found.get(rel, 0) + 1
    check("ⓒ(iii) .rs UTF-8 판독", not bad_utf8,
          "비-UTF-8 %s — Rust 핀은 이 파일을 건너뛰지만 측정 불능은 통과가 아니다" % bad_utf8 if bad_utf8 else "전수 판독")
    fmt = lambda d: "{" + ", ".join("%s:%d" % kv for kv in sorted(d.items(), key=lambda kv: str(kv[0]))) + "}"
    check("ⓒ(iii) Rust python 직스폰 지점 2언어 미러 핀", found == RUST_SPAWN_PIN,
          "실측 %s · 핀 %s%s" % (fmt(found), fmt(RUST_SPAWN_PIN),
                                "" if found == RUST_SPAWN_PIN else
                                " — 새 지점이면 ① std 는 python_command 팩토리, tokio/기타 빌더는 "
                                ".env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON), GUI 는 inject_runtime_path 로 "
                                "**먼저 봉인**하고 ② src/lib.rs 핀과 이 RUST_SPAWN_PIN 을 **같은 커밋**에서 갱신하라"
                                "(한쪽만 올리면 2언어 미러가 깨진 채 초록/적색이 갈린다)"))


# ═══════════════════════════════════════════════════════════════════════════
# ⓒ(iv) SEAL-1 층4 — 팩 밖 호출자의 환경과 무관하게 첫 형제 import 전에 캐시 쓰기 차단
# ═══════════════════════════════════════════════════════════════════════════
SIBLING_IMPORT_RE = re.compile(
    r'^\s*(?:import|from)\s+javis_\w+|import_module\(\s*["\']javis_|spec_from_file_location\(')
SEAL4_ASSIGN_RE = re.compile(r'^\s*sys\.dont_write_bytecode\s*=\s*True\s*(?:#.*)?$')
SEAL4_CONSUMER_FLOOR = 30  # 2026-09-21 실측 33 — 술어 붕괴로 소비 파일이 0이 되는 공허 통과 차단


def check_seal4():
    bin_dir = os.path.join(ROOT, "cysjavis-pack", "bin")
    if not os.path.isdir(bin_dir):
        check("ⓒ(iv) SEAL-1 층4 bin 디렉토리", False,
              "%s 부재 — 측정 불능은 통과가 아니다" % bin_dir)
        return
    consumers, unsealed = [], []
    # 직속 *.py 만 순회하므로 tests/ 와 그 아래 검체는 소비 파일에 들어가지 않는다.
    for name in sorted(os.listdir(bin_dir), key=str):
        path = os.path.join(bin_dir, name)
        if not name.endswith(".py") or not os.path.isfile(path):
            continue
        code = _code_lines(_read_text(path), "#")
        first_import = next((i for i, line in code if SIBLING_IMPORT_RE.search(line)), None)
        if first_import is None:
            continue
        consumers.append(name)
        if not any(i < first_import and SEAL4_ASSIGN_RE.match(line) for i, line in code):
            unsealed.append("%s:%d" % (name, first_import))
    check("ⓒ(iv) SEAL-1 층4 소비 파일 하한 %d" % SEAL4_CONSUMER_FLOOR,
          len(consumers) >= SEAL4_CONSUMER_FLOOR, "실측 %d" % len(consumers))
    check("ⓒ(iv) SEAL-1 층4 첫 형제 import 전 봉인", not unsealed,
          "소비 파일 %d · 위반 %d %s — 행번호는 첫 형제 import 위치" % (
              len(consumers), len(unsealed), unsealed))


# ═══════════════════════════════════════════════════════════════════════════
# ⓒ(v) 번들 python 해소 소비 파일 — `bundled_python3(` 를 부르는 Rust 파일은 봉인 수단을 코드로 갖는다
#   (2026-09-27 신설 · 0.14.42 teamtoken 자식 · 변조 M6 = 해소 결과를 `interp` 로 받아 직스폰 → 종전 census 초록)
# ═══════════════════════════════════════════════════════════════════════════
BUNDLED_RESOLVER_RE = re.compile(r'(?<![A-Za-z0-9_])bundled_python3\(')
BUNDLED_RESOLVER_FILES = (  # 2026-09-27 실측 · 정렬 key=str · 추가 = "봉인을 확인했다" 는 선언
    "src/bin/cysd/boot_supervisor.rs",  # run_ensure_team — tokio 빌더 `.env(cys::ENV_PY_NO_BYTECODE, …)` 직봉인
    "src/bin/cysd/main.rs",             # 정의처 + auto-restore(python_command 경유 spawn) · office-bridge(직봉인)
    "src/bin/cysd/receipts.rs",         # A5838 receipts: child javis_open_orders.py ingest - python_command factory
    "src/bin/cysd/teamtoken.rs",        # ★0.14.42 javis_teamtoken.py 판정 자식 — python_command 팩토리
)
SEAL_MEANS = ("python_command(", "ENV_PY_NO_BYTECODE")


def check_bundled_resolver():
    want = list(BUNDLED_RESOLVER_FILES)
    check("ⓒ(v) 핀 목록 정렬·중복 없음(%d)" % len(want), want == sorted(set(want), key=str),
          "BUNDLED_RESOLVER_FILES 는 key=str 정렬·유일해야 diff 가 결정론이다")
    found = {}
    for base in (("src",), ("src-tauri", "src")):
        for dp, dns, fns in os.walk(os.path.join(ROOT, *base)):
            dns[:] = sorted((d for d in dns if d not in ("vendor", "target")), key=str)
            for fn in sorted(fns, key=str):
                if not fn.endswith(".rs"):
                    continue
                path = os.path.join(dp, fn)
                code = [l for _i, l in _code_lines(_read_text(path), "//")]
                if any(BUNDLED_RESOLVER_RE.search(l) for l in code):
                    found[_rel(path)] = code
    added = sorted(set(found) - set(want), key=str)
    removed = sorted(set(want) - set(found), key=str)
    detail = "실측 %d" % len(found)
    if added:
        detail += (" · 신규 %s → 그 파일이 번들 인터프리터를 새로 띄우는지 확인하고, 스폰을 python_command 팩토리 "
                   "또는 .env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON) 로 봉인한 뒤 등재하라" % added)
    if removed:
        detail += " · 소멸 %s → 해소 지점이 옮겨졌는지 확인한 뒤 목록에서 내려라" % removed
    check("ⓒ(v) 번들 python 해소 소비 파일 %d개 고정" % len(want), not added and not removed, detail)
    unsealed = sorted((rel for rel, code in found.items()
                       if not any(m in l for l in code for m in SEAL_MEANS)), key=str)
    check("ⓒ(v) 해소 소비 파일 전수 봉인 수단 보유", not unsealed,
          ("봉인 수단 0 %s — 번들 python 을 해소해 놓고 팩토리·직봉인 어느 쪽도 코드에 없다(이름 휴리스틱 ⓒ(iii) 가 "
           "못 보는 직스폰 = SEAL-1 재발 경로)" % unsealed) if unsealed
          else "소비 파일 %d개 전부 봉인 수단 보유" % len(found))


def main():
    lib_rs = os.path.join(ROOT, "src", "lib.rs")
    if not os.path.isfile(lib_rs):
        print("UNMEASURED: repo root not found (root=%s · src/lib.rs 부재 = 팩 단독 설치) — "
              "측정 불능은 통과가 아니다(exit 2)" % ROOT)
        return 2
    print("census root: %s" % ROOT)
    check_enforcement()
    check_referencing()
    check_hooks()
    check_bin()
    check_rust_spawn()
    check_seal4()
    check_bundled_resolver()
    if fails:
        print("FAILED %d: %s" % (len(fails), "; ".join(fails)))
        return 1
    print("PYSEAL-CENSUS-OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())

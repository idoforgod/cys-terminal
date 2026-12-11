#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_review_prompt_verdict_path.py — review-prompt 가 verdict JSON **정본 경로·저장 지시**를 강제하는가 (0.14.30 A8).

무엇을 막는가(dept-1 실측 2026-09-04 · CEO 상신): reviewer-codex R3 verdict(7,581B)가 `_reviews/` 에
0건이었고 **유일한 완전본이 부서장 좌석 큐 안에만** 있었다 — 큐 배달 전에 좌석이 정리됐다면 판정
근거가 통째로 휘발됐을 것이다(화면 캡처는 pane 폭 때문에 1,533B 부분본). `round-log` 는 리뷰어 행에
`--verdict-json <파일>` 을 **요구**하는데 의뢰문은 그 파일을 어디에 쓰라고 말하지 않았다 — 요구와
지시가 갈린 자리다.

밀폐: `CYS_PACK_DIR`(레인)·`JAVIS_ROOT`(handoff 소스)를 임시 디렉터리로 덮어 라이브 팩·라이브
`_round` 무접촉. 서브프로세스는 review-prompt 생성(과 ⑳의 round-log)뿐이다. ★0.15.0 T10 부터 생성기가
쓰는 것은 **verdict 폴더 하나**(`<팩>/round/_reviews/`)뿐이다 — 리뷰어 관문이 mkdir 을 쓰기 명령으로
거부하므로(설계 §4-12 · 시험계획 H-12-N1-01) 의뢰문 도구가 폴더를 미리 만든다(종전 문면 "파일 쓰기는
0이다"는 그 계약 변경으로 고쳤다 — ⑯이 '그 폴더 말고는 아무것도 쓰지 않는다'를 잰다).

  ① 생성문에 **저장 경로**가 실재(레인 팩 파생 · `<팩>/round/_reviews/<task>-r<N>-<evaluator>.json`)
  ② 저장 지시 토큰 실재(정본 저장 · 스키마 계약 · round-log 짝 · mkdir 안내)
  ③ 성공 기준에 **파일 실재**가 들어간다(파일 없으면 미제출)
  ④ 레인별 유일 — 서로 다른 CYS_PACK_DIR 은 서로 다른 경로를 내고 각자 자기 팩 아래다
  ⑤ (round·evaluator)별 유일 — r1↔r3, codex↔gemini 가 서로 다른 파일명
  ⑥ 미해소 플레이스홀더 0(`<task>`·`<N>`·`<evaluator>`) · `--reviewer` 미지정도 **구체 경로**
  ⑦ round-log 요구와 같은 파일을 가리킨다(짝 결속 — 소스에서 요구 문구 실재 확인)
  ⑧ 경로 탈출 0 — task 에 `../`·`/` 가 있어도 basename 에 분리자가 남지 않는다
  ⑨ ★음성 대조(계측 타당성) — 주입 블록을 제거한 **변조 사본**은 위 토큰·경로를 내지 않는다
  ⑩~⑮ D-13 — 설치 팩 계약 경로·상수 파생 프롬프트·스키마 변조·문서 드리프트·revision
  ⑯~⑳ 0.15.0 T10 — 폴더는 도구가 만든다(그 밖에는 아무것도 쓰지 않는다) · 의뢰문은 mkdir 을 시키지
     않는다 · 팩이 없으면 만들지 않는다(exit 0 · 경고) · 리뷰어 관문이 그 경로를 받는다 · 파일이
     있으면 round-log 가 리뷰어 행을 기록한다(라운드 종결) · 없으면 거부(미제출)
출력: PASS/FAIL 행 · 실패 시 exit 1 · 전부 통과 시 종료 토큰 REVIEW-PROMPT-VERDICT-PATH-OK.
실행 규약(CI 동형): CYS_PACK_DIR="$(mktemp -d)" python3 bin/tests/test_review_prompt_verdict_path.py
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

SELF = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.dirname(SELF)
PACK = os.path.dirname(BIN)
ORC = os.path.join(BIN, "javis_orchestra.py")
VERDICT = os.path.join(BIN, "javis_verdict.py")
PY = sys.executable or "python3"
sys.path.insert(0, BIN)
import javis_verdict as V

fails = []


def check(name, cond, detail=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", name, (" — " + detail) if detail else ""))
    if not cond:
        fails.append(name)


def run_rp(pack, task="R3 게이트", reviewer="codex", rnd=3, script=None, pythonpath=None):
    env = dict(os.environ)
    env["CYS_PACK_DIR"] = pack
    for k in ("JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR"):
        env.pop(k, None)
    env["JAVIS_ROOT"] = pack                     # handoff·불변식 소스 격리(라이브 _round 무접촉)
    env["PYTHONPATH"] = pythonpath or BIN
    # D13: 실물 cys 조회를 막아 ACK 사전검사도 라이브 데몬·상태 경로와 격리한다.
    env["PATH"] = ""
    cmd = [PY, script or ORC, "review-prompt", "--task", task, "--scope", "bin/x.py",
           "--round", str(rnd)]
    if reviewer:
        cmd += ["--reviewer", reviewer]
    return subprocess.run(cmd, capture_output=True, text=True, timeout=90, env=env)


root = tempfile.mkdtemp()
try:
    pack_a = os.path.join(root, "pack-a")
    pack_b = os.path.join(root, "pack-dept-sales")
    os.makedirs(pack_a); os.makedirs(pack_b)

    r = run_rp(pack_a)
    out = r.stdout
    check("0 생성 성공", r.returncode == 0, repr(r.stderr[-200:]))
    expect = os.path.join(pack_a, "round", "_reviews", "R3_게이트-r3-codex.json")
    check("1 저장 경로 실재(레인 팩 파생)", expect in out, repr(expect))
    # ★0.15.0 T10 재핀: 종전 핀은 `mkdir -p` 안내의 **존재**를 요구했다 — 그 지시는 리뷰어 관문이
    #   거부하는 명령이었다(설계 §4-12). 새 계약: 폴더는 도구가 만들고 의뢰문은 mkdir 을 시키지 않는다.
    for tok, label in (("Verdict file (required", "정본 저장 지시"),
                       ("REVIEWER_VERDICT_CONTRACT", "스키마 계약"),
                       ("--verdict-json", "round-log 짝"),
                       ("The folder is ready", "폴더 준비 안내(T10)")):
        check("2 저장 지시 토큰: %s" % label, tok in out, tok)
    check("2b 리뷰어에게 mkdir 을 시키지 않는다(T10 · H-12-N1-01)",
          "mkdir -p" not in out and "do not mkdir" in out, repr(out[-500:]))
    # ⑯ T10: 폴더는 의뢰문 도구가 만든다 — 그리고 **그 폴더 말고는** 아무것도 쓰지 않는다.
    _written = sorted(os.path.relpath(os.path.join(d, n), pack_a)
                      for d, ds, fs in os.walk(pack_a) for n in ds + fs)
    check("16 verdict 폴더가 생겼다(없던 폴더 · T10)",
          os.path.isdir(os.path.dirname(expect)), repr(_written))
    check("16b 그 폴더 말고는 쓰지 않는다",
          _written == sorted([os.path.join("round"), os.path.join("round", "_reviews")]),
          repr(_written))
    check("3 성공 기준에 파일 실재",
          "Completion criterion (file exists)" in out and "not submitted" in out, repr(out[-400:]))

    rb = run_rp(pack_b)
    expect_b = os.path.join(pack_b, "round", "_reviews", "R3_게이트-r3-codex.json")
    check("4 레인별 유일", expect_b in rb.stdout and expect not in rb.stdout, repr(expect_b))

    r1 = run_rp(pack_a, rnd=1)
    rg = run_rp(pack_a, reviewer="gemini")
    check("5a 라운드별 유일",
          os.path.join(pack_a, "round", "_reviews", "R3_게이트-r1-codex.json") in r1.stdout
          and expect not in r1.stdout)
    check("5b 평가자별 유일",
          os.path.join(pack_a, "round", "_reviews", "R3_게이트-r3-gemini.json") in rg.stdout
          and expect not in rg.stdout)

    rn = run_rp(pack_a, reviewer=None)
    check("6a --reviewer 미지정도 구체 경로(앵커 역할로 접음)",
          os.path.join(pack_a, "round", "_reviews", "R3_게이트-r3-reviewer1.json") in rn.stdout,
          repr(rn.stdout[-300:]))
    check("6b 미해소 플레이스홀더 0",
          not any(t in out for t in ("<task>", "<N>", "<evaluator>")), repr(out[-300:]))

    with open(ORC, encoding="utf-8") as f:
        src = f.read()
    check("7 round-log 가 리뷰어 행에 --verdict-json 을 요구한다(짝 결속)",
          "--verdict-json <파일> 필수" in src)

    revil = run_rp(pack_a, task="../../etc/passwd")
    line = [l for l in revil.stdout.splitlines() if "_reviews" in l]
    check("8a 경로 탈출 0(_reviews 밖으로 못 나간다)",
          bool(line) and all(os.path.dirname(l.strip()).endswith(os.path.join("round", "_reviews"))
                             for l in line if l.strip().endswith(".json")),
          repr(line))
    check("8b basename 에 분리자 없음",
          bool(line) and all("/" not in os.path.basename(l.strip())
                             for l in line if l.strip().endswith(".json")), repr(line))

    # ⑨ ★음성 대조 — 주입 블록을 제거한 사본은 아무 토큰도 내지 않는다
    lines = src.split("\n")
    try:
        i0 = next(i for i, l in enumerate(lines) if l.strip().startswith("# ★A8("))
        i1 = next(i for i, l in enumerate(lines) if i > i0 and 'lines.append("Reply:' in l)
    except StopIteration:
        check("9 변조 앵커 실재", False, "A8 블록 앵커를 못 찾았다(핀 무효)")
    else:
        mut = os.path.join(root, "javis_orchestra.py")
        with open(mut, "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines[:i0] + lines[i1:]))
        rm = run_rp(pack_a, script=mut)
        check("9 변조본은 저장 지시·경로 0(계측 타당성)",
              rm.returncode == 0 and "Verdict file (required" not in rm.stdout
              and "_reviews" not in rm.stdout,
              repr((rm.returncode, rm.stdout[-200:], rm.stderr[-200:])))

    # ⑩ D-13: 프로젝트 _round 대신 설치 레인의 system 소유 계약을 안내해야 한다.
    old_contract = "_round/REVIEWER_VERDICT_CONTRACT.md"
    contract_path = os.path.join(pack_a, "round", "REVIEWER_VERDICT_CONTRACT.md")
    check("D13-10 설치 팩 계약 경로", old_contract not in out and contract_path in out,
          "기대 경로=%s, 구 경로 잔존=%s" % (contract_path, old_contract in out))

    # ⑪ D-13: 검증기 상수를 읽어 핀한다. 리뷰어용 enum 에서 검증기 전용 강등값은 제외.
    reviewer_enum = tuple(value for value in V.VERDICT_ENUM if value != "INVESTIGATE")
    for label, values in (("TOP_KEYS", V.TOP_KEYS), ("REQUIRED_TOP", V.REQUIRED_TOP),
                          ("reviewer_enum", reviewer_enum), ("SEVERITY_ENUM", V.SEVERITY_ENUM),
                          ("EVIDENCE_KEYS", V.EVIDENCE_KEYS), ("ISSUE_CONTRACT", V.ISSUE_CONTRACT)):
        absent = [value for value in values if value not in out]
        check("D13-11 상수 탑재: %s" % label, not absent, "누락=%r" % absent)
    skeleton_lines = []
    for line in out.splitlines():
        try:
            obj = json.loads(line.strip())
        except ValueError:
            continue
        if isinstance(obj, dict) and set(obj) == set(V.TOP_KEYS):
            skeleton_lines.append(obj)
    check("D13-11 빈 JSON 골격 한 줄", len(skeleton_lines) == 1,
          "TOP_KEYS 와 일치하는 JSON 줄=%d" % len(skeleton_lines))
    make_skeleton = getattr(V, "skeleton", None)
    skel = make_skeleton() if callable(make_skeleton) else None
    # 키 집합은 상수에 결속하고, 플레이스홀더 값은 계약의 빈 골격과 대조한다.
    check("D13-11 skeleton 공개·빈 값 계약",
          isinstance(skel, dict) and set(skel) == set(V.TOP_KEYS)
          and skel.get("verdict") == "|".join(reviewer_enum)
          and skel.get("justification") == "" and skel.get("missing") == []
          and skel.get("revision") == ""
          and skel.get("evidence") == [{key: "file:line" if key == "ref" else
                                        False if key == "verified" else ""
                                        for key in V.EVIDENCE_KEYS}]
          and skel.get("issues") == [{key: "|".join(V.SEVERITY_ENUM) if key == "severity" else
                                      "file:line" if key == "where" else ""
                                      for key in V.ISSUE_CONTRACT}]
          and skeleton_lines == [skel], repr(skel))

    # ⑫ D-13: bin/ 형제 schemas/ 가 먼저 읽히는 별도 트리로 하드코딩을 검출한다.
    # ⑨의 A8 제거 사본과 경로를 분리하고, PYTHONPATH 도 사본 bin/ 으로만 지정한다.
    mutated = os.path.join(root, "schema-mutant")
    mutant_bin = os.path.join(mutated, "bin")
    shutil.copytree(BIN, mutant_bin, ignore=shutil.ignore_patterns("tests", "__pycache__"))
    os.makedirs(os.path.join(mutated, "schemas"))
    with open(os.path.join(PACK, "schemas", "verdict_schema.json"), encoding="utf-8") as f:
        schema = json.load(f)
    schema["SEVERITY_ENUM"].append("cosmetic")
    with open(os.path.join(mutated, "schemas", "verdict_schema.json"), "w", encoding="utf-8") as f:
        json.dump(schema, f, ensure_ascii=False)
    rm_schema = run_rp(pack_a, script=os.path.join(mutant_bin, "javis_orchestra.py"),
                       pythonpath=mutant_bin)
    check("D13-12 스키마 변조가 프롬프트에 전파",
          rm_schema.returncode == 0 and "cosmetic" not in out and "cosmetic" in rm_schema.stdout,
          repr((rm_schema.returncode, rm_schema.stderr[-200:])))

    # ⑬ D-13: CLI 와 동봉 문서의 바이트를 대조한다(부재도 FAIL).
    contract_run = subprocess.run([PY, VERDICT, "contract"], capture_output=True,
                                  timeout=90, env=dict(os.environ, CYS_PACK_DIR=pack_a))
    make_contract = getattr(V, "contract_markdown", None)
    contract = make_contract() if callable(make_contract) else None
    check("D13-13 contract_markdown 공개·CLI 일치",
          isinstance(contract, str) and contract.startswith("# REVIEWER_VERDICT_CONTRACT")
          and contract_run.returncode == 0
          and contract_run.stdout in (contract.encode("utf-8"), (contract + "\n").encode("utf-8")),
          "생성기=%s, CLI exit=%d" % (callable(make_contract), contract_run.returncode))
    shipped_path = os.path.join(PACK, "round", "REVIEWER_VERDICT_CONTRACT.md")
    shipped = None
    if os.path.isfile(shipped_path):
        with open(shipped_path, "rb") as f:
            shipped = f.read()
    check("D13-13 계약 문서 드리프트 0",
          contract_run.returncode == 0 and shipped is not None and contract_run.stdout == shipped,
          "동봉=%s, CLI exit=%d, stderr=%r" %
          (shipped is not None, contract_run.returncode, contract_run.stderr[-200:]))

    # ⑭ D-13: 커밋 식별자는 선택 키지만, 제출했다면 비어 있지 않은 문자열이어야 한다.
    base_verdict = {"verdict": "ACCEPT", "justification": "x",
                    "evidence": [{"claim": "c", "ref": "f:1", "verified": True}], "issues": []}
    errors = V.validate_verdict(dict(base_verdict, revision="3acb4c9d"))[0]
    check("D13-14 revision 문자열 허용", not errors, repr(errors))
    errors = V.validate_verdict(dict(base_verdict, revision=""))[0]
    check("D13-14 revision 빈 문자열 거부", len(errors) == 1, repr(errors))
    errors = V.validate_verdict(base_verdict)[0]
    check("D13-14 revision 부재 허용", not errors, repr(errors))

    # ⑮ D-13: 실행기·리뷰어·두 소비 스킬에 낡은 프로젝트 경로가 남아 있으면 FAIL.
    for rel in ("directives/REVIEWER_DIRECTIVE.md", "bin/javis_orchestra.py",
                "skills/skillscan-semantic/SKILL.md", "skills/vibecoding/SKILL.md"):
        with open(os.path.join(PACK, *rel.split("/")), encoding="utf-8") as f:
            consumer = f.read()
        check("D13-15 구 경로 제거: %s" % rel, old_contract not in consumer)
        if rel == "directives/REVIEWER_DIRECTIVE.md":
            check("D13-15 디렉티브 계약·revision 안내",
                  "REVIEWER_VERDICT_CONTRACT.md" in consumer and "revision" in consumer)

    # ⑰ T10: 팩 디렉터리 자체가 없으면 만들지 않는다(오타 난 CYS_PACK_DIR 로 팩을 지어내지 않는다) —
    #   그래도 의뢰문은 나가고(exit 0 · 리뷰가 멈추면 ORCH) master 에게 stderr 로 알린다.
    ghost = os.path.join(root, "no-such-pack")
    rg2 = run_rp(ghost)
    check("17 팩이 없으면 만들지 않는다(exit 0 · 경고 · 의뢰문은 나간다)",
          rg2.returncode == 0 and not os.path.exists(ghost) and "주의" in rg2.stderr
          and "could not be prepared in advance" in rg2.stdout and "mkdir -p" not in rg2.stdout,
          repr((rg2.returncode, os.path.exists(ghost), rg2.stderr[-300:])))
    # ⑱ 이미 있는 폴더는 건드리지 않는다(안의 파일 보존 · 멱등).
    keep = os.path.join(os.path.dirname(expect), "keep.json")
    with open(keep, "w", encoding="utf-8") as f:
        f.write("{}")
    rk = run_rp(pack_a)
    check("18 이미 있는 폴더는 그대로(멱등 · 안의 파일 보존)",
          rk.returncode == 0 and os.path.isfile(keep) and "The folder is ready" in rk.stdout,
          repr(rk.stderr[-200:]))
    os.unlink(keep)

    # ⑲ T10: 생산자(verdict_json_path)와 소비자(리뷰어 관문)가 **같은 자리**를 말한다 — 의뢰문이 준
    #   경로를 리뷰어 관문의 정확 목록이 받는다. 임시 폴더 허용에 가려지지 않게 정확 목록 술어를
    #   직접 부른다(훅의 파이썬을 그대로 실행 — 사본을 만들지 않는다).
    hook = os.path.join(PACK, "hooks", "role-capability-gate.sh")
    with open(hook, encoding="utf-8") as f:
        _src = f.read().split("<<'PYEOF'\n", 1)[1]
    _src = _src.split('\nif os.environ.get("CAPGATE_SELF_TEST"):', 1)[0]
    _ns = {"__name__": "capgate_t10_rp"}
    exec(compile(_src, hook, "exec"), _ns)
    _gctx = _ns["Ctx"](pack=pack_a, home=root, state=os.path.join(root, "state"), tempdir="/w/tmp",
                       reader=lambda p: "", approver=lambda c: False)
    for _role in ("reviewer-codex", "reviewer-claude-2"):
        check("19 리뷰어 관문이 의뢰문의 verdict 경로를 받는다(%s)" % _role,
              _ns["reviewer_exact_allowed"](expect, _gctx, _role) is True, expect)
    check("19b 같은 문맥에서 팩 제품 파일은 받지 않는다(대조)",
          _ns["reviewer_exact_allowed"](os.path.join(pack_a, "bin", "x.py"), _gctx,
                                        "reviewer-codex") is False)

    # ⑳ T10: 판정 파일이 **있으면** 라운드가 그 리뷰어 몫으로 종결된다(round-log 가 행을 기록) —
    #   **없으면** 미제출로 거부된다. 리뷰어가 판정 파일을 못 쓰는 좁힘은 곧 '라운드가 끝나지 않음'이다.
    def run_rl(vpath):
        env = dict(os.environ)
        env["CYS_PACK_DIR"] = pack_a
        for k in ("JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR"):
            env.pop(k, None)
        env["JAVIS_ROOT"] = pack_a
        env["PYTHONPATH"] = BIN
        env["PATH"] = ""
        return subprocess.run([PY, ORC, "round-log", "--task", "R3 게이트", "--round", "3",
                               "--evaluator", "codex", "--verdict", "ACCEPT",
                               "--verdict-json", vpath],
                              capture_output=True, text=True, timeout=90, env=env)

    r_missing = run_rl(expect)
    check("20a 판정 파일이 없으면 미제출(round-log 거부)",
          r_missing.returncode != 0 and not os.path.exists(expect),
          repr((r_missing.returncode, r_missing.stderr[-200:])))
    with open(expect, "w", encoding="utf-8") as f:
        json.dump({"verdict": "ACCEPT", "justification": "T10 종단 검체",
                   "evidence": [{"claim": "c", "ref": "bin/x.py:1", "verified": True}],
                   "issues": []}, f, ensure_ascii=False)
    r_ok = run_rl(expect)
    _ledger = os.path.join(pack_a, "round", "ORCHESTRATION-R3_게이트.md")
    _ledger_txt = open(_ledger, encoding="utf-8").read() if os.path.isfile(_ledger) else ""
    check("20b 판정 파일이 있으면 리뷰어 행이 기록된다(라운드 종결)",
          r_ok.returncode == 0 and "| 3 | codex |" in _ledger_txt and "ACCEPT" in _ledger_txt,
          repr((r_ok.returncode, r_ok.stderr[-300:], _ledger_txt[-300:])))

    # ㉑ 작업 지침 R5·R8 — 요구마다 충족/미충족 · 정확성 빈틈만(문체 제외) · 같은 종류가 되풀이되면 접근 방식 변경.
    #   밀어붙이는 두 문장은 없다. 라운드·평가자·앵커 역할·평가 기준 유무와 무관하게 같은 세 가지가 실린다.
    def run_g(extra, enc=None):
        env = dict(os.environ)
        env["CYS_PACK_DIR"] = pack_a
        for k in ("JAVIS_PACK_DIR", "AITERM_PACK_DIR", "AITERM_JARVIS_DIR"):
            env.pop(k, None)
        env["JAVIS_ROOT"] = pack_a
        env["PYTHONPATH"] = BIN
        env["PATH"] = ""
        if enc:
            env["PYTHONIOENCODING"] = enc
        return subprocess.run([PY, ORC, "review-prompt", "--task", "G21", "--scope", "bin/x.py"] + extra,
                              capture_output=True, text=True, encoding="utf-8", timeout=90, env=env)

    NEW_POINTS = (("충족·미충족", "'met' or 'unmet'"), ("정확성만", "gaps that affect correctness"),
                  ("문체 제외", "do not report style or wording points"), ("되풀이", "If the same kind of point recurs"),
                  ("접근 변경", "propose changing the approach"))
    OLD_LINES = ("결함을 찾는 것이 직무다", "칭찬만 하는 리뷰 금지", "최고 전문가", "재귀적 개선")
    for label, extra in (("r1", ["--reviewer", "codex"]),
                         ("r3", ["--reviewer", "gemini", "--round", "3"]),
                         ("reviewer2", ["--reviewer-role", "reviewer2", "--round", "2"]),
                         ("success", ["--success", "SC-ZZZ", "--round", "1"])):
        rr = run_g(extra)
        rows = rr.stdout.split("\n")
        for name, tok in NEW_POINTS:
            check("21 %s: %s (정확히 1번)" % (label, name), rr.returncode == 0 and rr.stdout.count(tok) == 1,
                  "rc=%s n=%d" % (rr.returncode, rr.stdout.count(tok)))
        check("21 %s: 밀어붙이는 옛 문장 0" % label, not [t for t in OLD_LINES if t in rr.stdout],
              repr([t for t in OLD_LINES if t in rr.stdout]))
        fmt = next((i for i, ln in enumerate(rows) if ln.startswith("Review format:")), -1)
        gate = next((i for i, ln in enumerate(rows) if ln.startswith("Pass condition:")), -1)
        block = rows[fmt + 1:gate] if 0 <= fmt < gate else []
        check("21 %s: 세 가지는 '리뷰 형식'과 '통과 조건' 사이" % label,
              all(any(tok in ln for ln in block) for _n, tok in NEW_POINTS), repr(block))
        later = [ln for ln in rows if ln.startswith("Round ")]
        if "--round" in extra and extra[extra.index("--round") + 1] != "1":
            n = extra[extra.index("--round") + 1]
            check("21 %s: 라운드 %s 줄 1개 · 평문 · 종결 조건 유지" % (label, n),
                  len(later) == 1 and later[0].startswith("Round %s: check whether the previous points are resolved" % n)
                  and "closing condition is the same pass condition as above" in later[0], repr(later))
        else:
            check("21 %s: 1라운드에는 라운드 줄 없음" % label, later == [], repr(later))
        plain = block + later
        marks = [m for m in ("*", "★", "⚠", "⛔", "절대") if any(m in ln for ln in plain)]
        caps = [w for ln in plain for w in re.findall(r"\b[A-Z]{2,}\b", ln)]
        check("21 %s: 새 문장에 강조 표시 0(별표·경고 기호·'절대'·대문자 낱말)" % label,
              bool(block) and not marks and not caps, repr((marks, caps)))
    rw = run_g(["--round", "2"], enc="cp1252")
    check("21 cp1252 파이프에서도 rc 0 · 새 문장 UTF-8", rw.returncode == 0
          and all(tok in rw.stdout for _n, tok in NEW_POINTS), repr((rw.returncode, rw.stderr[-200:])))
finally:
    shutil.rmtree(root, ignore_errors=True)

if fails:
    print("\n%d FAIL: %s" % (len(fails), ", ".join(fails)))
    sys.exit(1)
print("\nALL PASS")
print("REVIEW-PROMPT-VERDICT-PATH-OK")
sys.exit(0)

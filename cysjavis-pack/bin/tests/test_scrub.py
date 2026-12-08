#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""test_scrub.py — javis_scrub 비밀 마스킹 회귀 잠금(보안).

배경: `_normalize` 가 U+2028(LINE SEPARATOR)·U+2029(PARAGRAPH SEPARATOR)·
bidi isolate(U+2066..2069) 를 제거하지 못해, 이 문자를 비밀 토큰 사이에 끼워
넣으면 sk-/ghp_/AKIA 등 접두 패턴이 깨져 마스킹이 0건이 되고 원문(비밀 전체)이
그대로 통과하던 우회를 실측 재현·수리했다. 본 테스트는 그 우회 재발을 막고,
동시에 정상 텍스트(한국어·코드·URL·경로·개행)가 훼손되지 않음을 잠근다.

모든 비가시 문자는 chr() 코드포인트로만 표기(소스 왕복 훼손 방지).
부작용 0 · 표준 라이브러리만. 직접 실행 시 전건 통과면 exit 0.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import javis_scrub as s  # noqa: E402

_fail = []


def check(name, cond, detail=""):
    mark = "OK  " if cond else "FAIL"
    print("[%s] %s%s" % (mark, name, ("" if cond else "  <<< " + repr(detail))))
    if not cond:
        _fail.append(name)


# ── ① 비가시 분리문자로 쪼갠 비밀은 반드시 마스킹된다(우회 차단) ────────────────
SECRET = "sk-ABCDEFGHIJKLMNOP"          # 접두 sk- + 16자 → 고신뢰 패턴
GH = "ghp_" + "A" * 36
SPLITTERS = {
    "U+2028 LINE SEP": chr(0x2028),
    "U+2029 PARA SEP": chr(0x2029),
    "U+2060 WORD JOINER": chr(0x2060),
    "U+2066 LRI": chr(0x2066),
    "U+2069 PDI": chr(0x2069),
    "U+200B ZWSP": chr(0x200B),
    "U+FEFF BOM": chr(0xFEFF),
    "U+00AD SOFT HYPHEN": chr(0x00AD),
    "U+202E RLO": chr(0x202E),
    "U+0007 BEL(Cc)": chr(0x0007),
}
for label, ch in SPLITTERS.items():
    inp = "sk-ABCD" + ch + "EFGHIJKLMNOP"          # sk- 토큰 중간에 분리문자 삽입
    out, n = s.scrub(inp)
    check("우회차단 sk- via %s" % label, n >= 1 and SECRET not in out, (n, out))
    inp2 = "leak ghp_" + "A" * 18 + ch + "A" * 18   # ghp_ 토큰 중간에 삽입
    out2, n2 = s.scrub(inp2)
    check("우회차단 ghp_ via %s" % label, n2 >= 1 and GH not in out2, (n2, out2))

# 대조군: 접두 붙은 온전한 비밀은 종전대로 마스킹
for name, secret, needle in [
    ("sk- contiguous", SECRET, SECRET),
    ("ghp_ contiguous", GH, GH),
    ("AKIA", "AKIA" + "0123456789AB", "AKIA0123456789AB"),
    ("key=val", "api_key=SUPERSECRETVALUE123", "SUPERSECRETVALUE123"),
]:
    out, n = s.scrub(secret)
    check("정상 마스킹 %s" % name, n >= 1 and needle not in out, (n, out))


# ── ② 정상 텍스트 무훼손(비밀 없음 → 원문 바이트 그대로, 개행·탭 보존) ─────────
NORMAL = {
    "한국어 문장": "주인님께 보고드립니다. 오늘 작업은 정상 완료되었습니다.",
    "멀티라인 개행탭": "line1\n\tindented line2\r\nline3",
    "파일경로": "/Users/x/proj/cysjavis-pack/bin/javis_scrub.py:42",
    "URL": "https://example.com/path?a=1&b=2#frag",
    "코드 스니펫": "def f(x):\n    return x_key + api  # not a secret literal",
}
for name, text in NORMAL.items():
    out, n = s.scrub(text)
    check("무훼손 %s (n=0)" % name, n == 0, (n, out))
    check("무훼손 %s (원문 동일)" % name, out == text, out)

# 개행/탭이 '마스킹이 발생한' 경우에도 보존되는지(구조 파괴 금지) — 종전엔 \n\t가 삭제됨
multiline_secret = "머리말 줄1\n\tapi_key=SUPERSECRETVALUE123\n꼬리말 줄3"
out, n = s.scrub(multiline_secret)
check("마스킹 시 개행보존", n >= 1 and "\n" in out and "\t" in out
      and "SUPERSECRETVALUE123" not in out, (n, out))
check("마스킹 시 구조보존(머리·꼬리말)", "머리말 줄1" in out and "꼬리말 줄3" in out, out)

# 가시적 공백(스페이스)로 분리된 것은 비밀이 아니다(오탐 금지) — 원문 유지
vis = "sk-ABCD" + chr(0x20) + "EFGHIJKLMNOP"      # ← 일반 스페이스 U+0020
out, n = s.scrub(vis)
check("가시 스페이스는 비밀 아님(오탐0)", n == 0 and out == vis, (n, out))


# ── ③ scrub_obj 재귀·민감키 계약 유지 ─────────────────────────────────────
obj = {
    "note": "sk-ABCD" + chr(0x2028) + "EFGHIJKLMNOP",
    "token": "opaque-value-xyz",
    "nested": ["ghp_" + "A" * 18 + chr(0x2029) + "A" * 18, {"password": "p"}],
    "task_key": "T1-normal-key",
}
red = s.scrub_obj(obj)
check("scrub_obj: 분리문자 비밀 마스킹", SECRET not in red["note"], red["note"])
check("scrub_obj: 민감키(token) 값 마스킹", red["token"] == s.MASK.strip(), red["token"])
check("scrub_obj: 중첩 리스트 비밀 마스킹", GH not in red["nested"][0], red["nested"][0])
check("scrub_obj: 정상키(task_key) 보존", red["task_key"] == "T1-normal-key", red["task_key"])


# ══ 0.15.5 P8 — 세 모양 추가(JWT · 자격증명 URI · 무작위 문자열) ═══════════════════════
# 합성 비밀은 전부 실행 시점에 부품으로 조립한다(파일에 진짜처럼 보이는 값을 두지 않는다).
import base64
import collections
import math
import random
import string
import subprocess

_HERE = os.path.dirname(os.path.abspath(__file__))
_SCRUB_PATH = os.path.join(os.path.dirname(_HERE), "javis_scrub.py")


def _b64u(rng, nbytes):
    return base64.urlsafe_b64encode(bytes(rng.randrange(256) for _ in range(nbytes))).decode().rstrip("=")


def _jwt(seed):
    rng = random.Random(seed)
    return "eyJ" + _b64u(rng, 18) + ".eyJ" + _b64u(rng, 40) + "." + _b64u(rng, 32)


def _mixed(seed, n):
    """서로 다른 n자(소문자·대문자·숫자 모두 포함) — 엔트로피 = log2(n) 로 결정론."""
    rng = random.Random(seed)
    k3 = max(1, n // 5)
    k1 = (n - k3 + 1) // 2
    k2 = n - k3 - k1
    pool = (rng.sample(string.ascii_lowercase, k1) + rng.sample(string.ascii_uppercase, k2)
            + rng.sample(string.digits, k3))
    rng.shuffle(pool)
    return "".join(pool)


def _rs(seed, alphabet, n):
    """seed 한 번으로 n자 — (generator 안에서 Random(seed) 를 매번 만들면 같은 글자만 나온다)"""
    rng = random.Random(seed)
    return "".join(rng.choice(alphabet) for _ in range(n))


def _entropy(s):
    c = collections.Counter(s)
    return -sum(v / len(s) * math.log2(v / len(s)) for v in c.values())


def _candidate(s):
    """독립 오라클 — 요청서의 무작위 문자열 조건(길이≥32·대소문자·숫자 포함·hex 아님·엔트로피≥4.3)."""
    return (len(s) >= 32 and any(ch.islower() for ch in s) and any(ch.isupper() for ch in s)
            and any(ch.isdigit() for ch in s) and not all(ch in string.hexdigits for ch in s)
            and _entropy(s) >= 4.3)


def _masked(text, secret):
    out, n = s.scrub(text)
    return n >= 1 and secret not in out, (n, len(out))


def _sr(text):
    """무작위 문자열 층(옵트인 bare_random=True)까지 켠 scrub."""
    return s.scrub(text, bare_random=True)


def _masked_r(text, secret):
    out, n = _sr(text)
    return n >= 1 and secret not in out, (n, len(out))


# ── ④ JWT ────────────────────────────────────────────────────────────────────
for seed in range(1, 6):
    j = _jwt(seed)
    for ctx, tpl in (("맨값", "{}"), ("문장 속", "보고: 토큰은 {} 입니다."), ("라벨 뒤", "jwt_value = {}"),
                     ("따옴표", "\"id_token\": \"{}\"")):
        ok, d = _masked(tpl.format(j), j)
        check("JWT 마스킹 seed%d %s" % (seed, ctx), ok, d)
check("JWT scrub_obj 값 단위", _jwt(7) not in s.scrub_obj({"note": "x " + _jwt(7)})["note"])

# ── ⑤ 자격증명 URI ───────────────────────────────────────────────────────────
for scheme in ("postgres", "mysql", "redis", "amqp", "https", "mongodb+srv", "ftp"):
    rng = random.Random(len(scheme))
    pw = "".join(rng.choice(string.ascii_letters + string.digits) for _ in range(16))
    uri = "%s://svc%d:%s@db.internal:5432/main" % (scheme, len(scheme), pw)
    ok, d = _masked("연결: " + uri + " 로 접속", pw)
    check("자격증명 URI 마스킹 %s" % scheme, ok, d)
pw2 = _rs(3, string.ascii_letters, 12)
for ctx, tpl in (("대문자 스킴", "POSTGRES://u:{}@h/db"), ("라벨 뒤", "uri_value=redis://u:{}@h:6379"),
                 ("괄호·따옴표 안", "(see \"amqp://u:{}@h\")")):
    ok, d = _masked(tpl.format(pw2), pw2)
    check("자격증명 URI %s" % ctx, ok, d)
out, n = s.scrub("(see \"amqp://u:%s@h:5672\") and more" % pw2)
check("자격증명 URI 뒤 구두점·따옴표는 삼키지 않는다", out.rstrip().endswith("and more") and "\")" in out, out)
for name, text in (("자격증명 없는 URL", "https://example.com/a/b?x=1"), ("user@host 만", "ssh://git@host:22/repo.git"),
                   ("포트만 있는 URL", "http://localhost:8080/health"), ("이메일", "mail me at a.b@example.com now"),
                   ("두 JSON 값 사이", "{\"a\":\"xx://u:pwd\",\"b\":\"c" + chr(64) + "d.com\"}")):
    out, n = s.scrub(text)
    check("자격증명 URI 오탐 0: %s" % name, n == 0 and out == text, (n, out))

# ── ⑤-b P8-FIX1 M1 — 자격증명 검출은 권한부(authority) 안에서 끝난다: 첫 / ? # 공백 이전 ─────────────────
# 까닭: 비밀번호 문자 클래스가 포트 뒤 '?'·'#' 를 넘어 질의 속 이메일의 '@' 까지 삼켜, userinfo 없는 평범한 URL 이
#   통째로 마스킹됐다(codex r1 M1). approval_queue 는 마스킹본을 원본 위에 다시 쓰므로 그것이 곧 기록 손실이다.
# 표본은 런타임에 조각으로 조립한다(커밋 훅이 비밀형 리터럴을 거부한다 — 우회 금지).
_AT = chr(64)
_EM = "ops" + _AT + "example.com"
_NOCRED = [
    ("codex 표본: host:port + 질의 속 이메일", "https://example.com:8443?contact=" + _EM),
    ("host:port + 경로 + 질의 속 이메일", "https://example.com:8443/path?contact=" + _EM),
    ("host:port + 조각(#) 속 이메일", "https://example.com:8443#" + _EM),
    ("IPv6 host:port + 질의 속 이메일", "https://[2001:db8::1]:8443?contact=" + _EM),
    ("IPv6 loopback + 질의 속 이메일", "http://[::1]:8080?e=" + _EM),
    ("IPv6 host:port + 경로 + 질의 속 이메일", "https://[2001:db8::1]:8443/path?contact=" + _EM),
    ("질의 속 이메일(포트 없음)", "https://example.com/p?contact=" + _EM),
    ("경로 속 이메일(포트 있음)", "https://example.com:8443/users/" + _EM + "/profile"),
    ("mailto 이메일", "mailto:" + _EM),
    ("mailto 이메일 + 질의에 콜론", "mailto:" + _EM + "?subject=a:b"),
]
for name, uri in _NOCRED:
    for ctx, tpl in (("맨값", "{}"), ("문장 속", "승인 요청: 링크 {} 확인 바랍니다.")):
        text = tpl.format(uri)
        out, n = s.scrub(text)
        check("M1 userinfo 없는 URL 바이트 보존 [%s] %s" % (name, ctx), n == 0 and out == text, (n, out))
    obj = {"summary": "see " + uri, "urls": [uri], "n": 7}
    check("M1 scrub_obj 값 단위 보존 [%s]" % name, s.scrub_obj(obj) == obj)
# 승인 큐가 마스킹본을 되쓰는 모양 그대로(요약 필드를 가진 항목): 평범한 URL 이 든 항목은 한 바이트도 안 변한다
_item = {"id": "a1", "summary": "열기: https://example.com:8443?contact=" + _EM + " 만료 전 확인", "status": "pending"}
check("M1 승인 항목 모양 왕복 동일", s.scrub_obj(_item) == _item)
# 대조군(진짜 자격증명은 여전히 가려진다 — 같은 모양에 userinfo 가 붙은 것까지)
_pwc = _rs(5, string.ascii_letters + string.digits, 14)
for name, tpl in (("기본 user:pw@host", "postgres://svc:{}@db.internal:5432/main"),
                  ("자격증명 + 포트 + 질의 속 이메일", "https://svc:{}@example.com:8443?contact=" + _EM),
                  ("자격증명 + 경로 + 질의 속 이메일", "https://svc:{}@example.com:8443/path?contact=" + _EM),
                  ("자격증명 + IPv6 host", "postgres://svc:{}@[::1]:5432/db"),
                  ("자격증명, 비밀번호에 ':' 포함", "redis://svc:{}:x@cache.internal:6379/0"),
                  ("자격증명, 다른 URL 속 중첩", "https://example.com:8443/go?next=http://svc:{}@h.internal/x")):
    ok, d = _masked("연결: " + tpl.format(_pwc) + " 끝", _pwc)
    check("M1 대조군: 진짜 자격증명은 가린다 [%s]" % name, ok, d)

# ── ⑥-0 헤드 판정(P8): 기본 scrub = 여덟 + JWT + 자격증명 URI. 무작위 문자열 층은 기본 꺼짐(옵트인) ──
# 까닭: approval_queue 처럼 마스킹본을 원본 파일 위에 다시 쓰는 호출자가 있어, 오탐이 곧 기록 손실이다.
_dv = _mixed(71, 40)
check("전제(후보) 기본-꺼짐 표본", _candidate(_dv))
out, n = s.scrub("note " + _dv + " end")
check("기본 scrub 은 무작위 문자열을 건드리지 않는다", n == 0 and out == "note " + _dv + " end", (n,))
_plain = {"note": "x " + _dv, "l": ["y " + _dv], "n": 3}
check("기본 scrub_obj 도 건드리지 않는다", s.scrub_obj(_plain) == _plain)
out, n = s.scrub("note " + _dv + " end", bare_random=True)
check("옵트인(bare_random=True) 은 같은 열을 가린다", n >= 1 and _dv not in out, (n,))
red = s.scrub_obj(_plain, bare_random=True)
check("옵트인 scrub_obj: 중첩 dict·list 까지 전달, 비문자열 보존", _dv not in red["note"] and _dv not in red["l"][0] and red["n"] == 3, red)
try:
    s.scrub("x " + _dv, True)
    _pos = False
except TypeError:
    _pos = True
check("옵트인은 키워드 전용(위치 인자로는 켜지지 않는다)", _pos)
out, n = s.scrub("x " + _jwt(17) + " y postgres://u:" + _rs(4, string.ascii_letters, 12) + "@h/db")
check("기본에서도 JWT·자격증명 URI 는 가린다", n == 2, n)

# ── ⑥ 무작위 문자열(라벨·접두 없음) — 옵트인 층(bare_random=True) ──────────────────────────────────────────
for seed in range(1, 6):
    v = _mixed(seed, 40)
    check("전제(후보) seed%d" % seed, _candidate(v))
    ok, d = _masked_r("note " + v + " end", v)
    check("무작위 40자 맨값 seed%d" % seed, ok, d)
rng_u = random.Random(11)
tok = _b64u(rng_u, 32)
while not (_candidate(tok) and "_" in tok and "-" in tok):
    tok = _b64u(rng_u, 32)
ok, d = _masked_r("key: " + tok, tok)
check("token_urlsafe 형(43자, '-'·'_' 포함)", ok, d)
v32, v31 = _mixed(21, 32), _mixed(21, 31)
check("경계 전제", _candidate(v32) and not _candidate(v31))
ok, d = _masked_r("x " + v32 + " y", v32)
check("경계: 32자는 잡는다", ok, d)
out, n = _sr("x " + v31 + " y")
check("경계: 31자는 잡지 않는다", n == 0 and out == "x " + v31 + " y", (n, out))

# ── ⑦ 무작위 문자열 오탐 0 — 해시·경로·이름 (옵트인 층을 켠 가장 엄격한 모드로 잰다) ──────────────────────────────────
sha256 = _rs(5, "0123456789abcdef", 64)
upper_hex = sha256.upper()
check("sha256(hex) 는 비밀 아님", _sr("digest " + sha256 + " ok")[1] == 0)
check("대문자 hex 도 비밀 아님", _sr("digest " + upper_hex + " ok")[1] == 0)
check("40자 git 해시", _sr("commit " + sha256[:40])[1] == 0)
_sri = "sha256-" + _rs(8, string.ascii_letters + string.digits, 43) + chr(61)
check("전제(후보) SRI base64 해시", _candidate(_sri.rstrip(chr(61))))
check("sha256-<base64> 표기는 비밀 아님", _sr("integrity " + _sri + " ok")[1] == 0)
lower_only = _rs(6, string.ascii_lowercase, 40)
check("소문자만의 긴 열", _sr(lower_only)[1] == 0)
check("전제: 합성 표본이 한 글자 반복이 아니다", len(set(sha256)) > 8 and len(set(lower_only)) > 8 and len(set(pw2)) > 4, (len(set(sha256)), len(set(lower_only)), len(set(pw2))))
check("한 문자 반복", _sr("A1" * 30)[1] == 0)
long40 = _mixed(31, 40)
for name, text in (
        ("경로 `/` 바로 뒤", "/Users/x/round/tickets/" + long40 + ".md"),
        ("확장자 바로 앞", "see " + long40 + ".md for details"),
        ("`/` 바로 앞", "dir " + long40 + "/inner"),
        ("`/` 뒤 + `/` 앞(폴더 이름)", "/a/" + long40 + "/b"),
        ("윈도 경로", "C:\\proj\\round\\" + long40 + ".md")):
    out, n = _sr(text)
    check("경로 규칙: %s" % name, n == 0 and out == text, (n, out))
for name, text in (("확장자(숫자 포함) + 공백", "see " + long40 + ".mp3 ok"), ("확장자 + 쉼표", "see " + long40 + ".md, ok"),
                   ("이중 확장자", "see " + long40 + ".tar.gz ok")):
    out, n = _sr(text)
    check("경로 규칙: %s" % name, n == 0 and out == text, (n, out))
# 점 뒤가 '글자 몇 개 + 하이픈…' 인 값 사슬은 확장자가 아니다 — 앞 열은 잡혀야 한다(적대 시험에서 새던 면제)
chain = long40 + ".Ab-" + _mixed(61, 40)
ok, d = _masked_r("x " + chain + " y", long40)
check("점 뒤 'Ab-…' 는 확장자로 읽지 않는다(앞 열을 잡는다)", ok, d)
out, n = _sr("value is " + long40 + " and done")
check("경로 밖의 같은 열은 잡는다(경로 규칙 대조군)", n >= 1 and long40 not in out, (n, out))
for nm in ("Restore-Card-Stale-Marker-Review-Of-Quartz-Jumps-Fox-2026-12-07-V2",
           "Frozen-Bench-Cards-Dev-Blind-Seal-Mixed-Query-Judge-2026-12-06",
           "Review_Round_Quartz_Vexing_Jumps_Fox_Blind_Plan_0155_P8"):
    check("이름 전제(후보) %s…" % nm[:12], _candidate(nm))
    out, n = _sr("marker `" + nm + "` listed")
    check("일반 낱말을 하이픈·밑줄로 이은 이름은 비밀 아님 %s…" % nm[:12], n == 0 and out == "marker `" + nm + "` listed", (n, out))
# 실제 TODO 의 lane·마커 이름은 낱말 사이에 시각(20261207T223705Z)·짧은 코드(P8·RC2)가 낀다 — 같은 모양을 부품으로 조립
for nm in ("-".join(["PK", "RC2", "Plan", "review", "round", "notes", "draft", "sealed", "20261207T223705Z", "final"]),
           "-".join(["RELEASE", "Review", "round", "notes", "draft", "20261207T223705Z"]),
           "_".join(["IDEMPOTENT", "quartz", "vexing", "z20261207z", "final", "Check"]),
           "-".join(["stale", "marker", "three", "plain", "words", "quartz", "jumps", "fox", "20261207T223705Z"])):
    check("이름 전제(후보·시각 낀 모양) %s…" % nm[:12], _candidate(nm))
    out, n = _sr("lane=" + nm + " status=active")
    check("시각·코드가 낀 낱말 이름은 비밀 아님 %s…" % nm[:12], n == 0 and out == "lane=" + nm + " status=active", (n, out))
# 낱말 접두가 붙어도 무작위 몸통은 잡는다(면제는 낱말형이 아닌 토막 합 20자 이하일 때만)
for pre in ("prod-api-", "live_key_", "Release-Notes-"):
    body = _mixed(51, 40)
    ok, d = _masked_r("x " + pre + body + " y", body)
    check("낱말 접두 + 무작위 40자는 잡는다 %s" % pre, ok, d)

# ── ⑧ 짧은 여섯 모양 유지(이 하한 아래로 올리지 않는다) ──────────────────────
for name, text, needle in (
        ("sk- 8자", "sk-" + "A1b2C3d4", "A1b2C3d4"),
        ("ghp_ 16자", "ghp_" + "A1b2C3d4E5f6G7h8", "A1b2C3d4E5f6G7h8"),
        ("AKIA 12자", "AKIA" + "0123456789AB", "0123456789AB"),
        ("AIza 10자", "AIza" + "A1b2C3d4E5", "A1b2C3d4E5"),
        ("Bearer 15자", "Bearer " + "A1b2C3d4E5f6G7h", "A1b2C3d4E5f6G7h"),
        ("token= 짧은 값", "token=ab", "ab"),
        ("password: 짧은 값", "password: x1", "x1"),
        ("secret= 한 글자", "secret=z", "z")):
    out, n = s.scrub(text)
    check("짧은 모양 유지: %s" % name, n >= 1 and needle not in out, (n, out))
for name, text in (("sk- 7자", "sk" + "-A1b2C3d"), ("ghp_ 15자", "gh" + "p_A1b2C3d4E5f6G7h"),
                   ("AKIA 11자", "AKIA0123456789A"[:15]), ("AIza 9자", "AIzaA1b2C3d4E"),
                   ("Bearer 14자", "Bearer A1b2C3d4E5f6G7")):
    out, n = s.scrub(text)
    check("하한 바로 아래는 종전대로 통과: %s" % name, n == 0, (n, out))
for name, text, needle in (("xox", "xoxb-" + "1234567890-abcdefgh", "1234567890-abcdefgh"),
                           ("PEM", "-----BEGIN " + "PRIVATE KEY-----\nMIIBVgIBADANBg\n-----END " + "PRIVATE KEY-----", "MIIBVgIBADANBg")):
    out, n = s.scrub(text)
    check("기존 여덟 중 유지: %s" % name, n >= 1 and needle not in out, (n, out))

# ── ⑨ 이미 마스킹된 기록은 다시 건드리지 않는다(멱등) ────────────────────────
mixed_text = "보고 " + _jwt(9) + " 그리고 postgres://u:" + pw2 + "@h/db 그리고 " + _mixed(41, 40) + " 끝"
once, n1 = s.scrub(mixed_text)
twice, n2 = s.scrub(once)
check("기본: JWT·URI 두 모양 마스킹 건수", n1 >= 2, n1)
check("기본: 마스킹본을 다시 scrub 해도 변화 없음(멱등)", n2 == 0 and twice == once, (n2,))
once_r, n1r = _sr(mixed_text)
twice_r, n2r = _sr(once_r)
check("옵트인: 세 모양 마스킹 건수", n1r >= 3, n1r)
check("옵트인: 마스킹본을 다시 scrub 해도 변화 없음(멱등)", n2r == 0 and twice_r == once_r, (n2r,))

# ── ⑩ 1 MB 적대 입력 — 정규식 시간이 선형이어야 한다(자식 프로세스 + 시한) ─────
_ADV_CODE = r"""
import sys, time, importlib.util, random, string
spec = importlib.util.spec_from_file_location("javis_scrub", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
MB = 1 << 20
rng = random.Random(1)
cases = {
    "jwt_hyphen_chain": "eyJ-" * (MB // 4) + ".eyJ",
    "jwt_dot_chain": "eyJabcdefgh." * (MB // 12),
    "uri_scheme_chain": "xx://u:" * (MB // 7),
    "uri_long_tail": "scheme://u:" + "p" * MB,
    "one_mixed_run": "".join(rng.choice(string.ascii_letters + string.digits) for _ in range(MB)),
    "name_many_segments": "Ab1-" * (MB // 4),
    "dashes": "-" * MB,
    "label_long_value": "password=" + "x" * MB,
}
for name, text in cases.items():
    for label, kw in (("", {}), ("_optin", {"bare_random": True})):
        t0 = time.perf_counter()
        out, n = m.scrub(text, **kw)
        print("%s%s %.3f" % (name, label, time.perf_counter() - t0))
"""
try:
    r = subprocess.run([sys.executable, "-B", "-c", _ADV_CODE, _SCRUB_PATH], capture_output=True, text=True, timeout=120)
    times = dict(line.split() for line in r.stdout.splitlines() if line.strip())
    check("1 MB 적대 입력 8종 x 2모드(기본·옵트인): 자식 정상 종료", r.returncode == 0 and len(times) == 16, (r.returncode, r.stderr[-300:]))
    for name, t in sorted(times.items()):
        check("1 MB 적대 입력 %s 가 10초 안(%.2fs)" % (name, float(t)), float(t) < 10.0, t)
except subprocess.TimeoutExpired:
    check("1 MB 적대 입력: 120초 안에 끝나지 않음(파국적 역추적)", False, "timeout")

# ── ⑪ cp1252 표준출력 밖(cys 창 밖) — 한국어가 든 마스킹 줄이 예외를 내지 않는다 ─
_CP_CODE = r"""
import sys, importlib.util
spec = importlib.util.spec_from_file_location("javis_scrub", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
j = sys.argv[2]
rv = sys.argv[3]
out2, n2 = m.scrub("한국어 줄: " + rv + " 끝", bare_random=True)
sys.stdout.write("n2=%d\n" % n2)
sys.stdout.write(ascii(out2) + "\n")
out, n = m.scrub("한국어 보고 줄: " + j + " 끝")
red = m.scrub_obj({"메모": "값 " + j, "목록": ["다음 " + j]})
sys.stdout.write("enc=" + sys.stdout.encoding.lower().replace("-", "") + "\n")
sys.stdout.write("n=%d\n" % n)
sys.stdout.write(ascii(out) + "\n")
sys.stdout.write(ascii(red) + "\n")
"""
_env = dict(os.environ)
_env.pop("PYTHONUTF8", None)
_env["PYTHONIOENCODING"] = "cp1252"
_jw = _jwt(13)
_rv = _mixed(77, 40)
r = subprocess.run([sys.executable, "-B", "-c", _CP_CODE, _SCRUB_PATH, _jw, _rv], capture_output=True, text=True,
                   env=_env, timeout=60)
check("cp1252 stdout: 자식 정상 종료", r.returncode == 0, (r.returncode, r.stderr[-300:]))
check("cp1252 stdout: 대조군(실제로 cp1252)", "enc=cp1252" in r.stdout, r.stdout[:60])
check("cp1252 stdout: JWT 마스킹됨(n>=1, 값 없음)", "\nn=0" not in r.stdout and _jw not in r.stdout, r.stdout[:80])
check("cp1252 stdout: 옵트인 무작위 마스킹됨(n2>=1, 값 없음)", "n2=0" not in r.stdout and "n2=" in r.stdout and _rv not in r.stdout, r.stdout[:80])


# ── ⑩ INTEG-FIX1 (P8 x Q9): 팩 발행 비밀 스캐너가 테스트 픽스처를 오탐·차단하지 않는다 ──
_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
_PACK_SCANNER = os.path.join(_REPO_ROOT, "scripts", "scan-pack-secrets.sh")
if os.path.isfile(_PACK_SCANNER) and os.path.exists(os.path.join(_REPO_ROOT, ".git")):
    _scan = subprocess.run(["bash", _PACK_SCANNER], cwd=_REPO_ROOT, capture_output=True, text=True, timeout=60)
    check("P8 x Q9: scripts/scan-pack-secrets.sh 통과(exit 0)", _scan.returncode == 0,
          (_scan.returncode, (_scan.stdout + _scan.stderr).strip()[:300]))

if _fail:
    print("\n%d FAIL: %s" % (len(_fail), _fail))
    sys.exit(1)
print("\njavis_scrub 회귀 테스트 전건 통과")

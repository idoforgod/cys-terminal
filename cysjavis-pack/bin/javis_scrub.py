#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_scrub.py — 원장·와이어 기록용 비밀 마스킹 공용 유틸 (G2 · cokacdir 성찰 2026-07-04)

voice_gate.py(mask_secrets)의 고신뢰 패턴 계층을 팩 공용으로 이식. 원장 특성상 hex 전용 열·
경로·커밋해시·task key 는 가리지 않는다 — 원장의 정상 구성요소라 오탐 0 이 요구되기 때문
(음성 게이트는 '낭독 불가' 근거로 과탐 계층 유지 — 별개 정책).
★0.15.5 P8: 기본 scrub 은 정규식 열 개 — 기존 여덟 + JWT + 자격증명 URI. 정규식이 아닌 '무작위 문자열'
층(_mask_random: [A-Za-z0-9_-] 32자 이상 열이 소문자·대문자·숫자를 모두 담고, hex 전용이 아니며, 엔트로피
4.3 bit/문자 이상)은 **옵트인**이다 — scrub(text, bare_random=True) / scrub_obj(obj, bare_random=True)
(키워드 전용·기본 꺼짐). 마스킹본을 원본 위에 다시 쓰는 호출자(승인 큐 등)가 있어 오탐이 곧 기록
손실이라서다(헤드 판정). 옵트인 층의 경로 규칙(열 바로 앞 `/`, 바로 뒤 `.확장자`·`/` = 파일 이름)과 낱말을
하이픈·밑줄로 이은 이름 제외는 그 층에만 걸린다.

계약:
- scrub(text) -> (text', n): 비밀 미검출(n=0)이면 원문 바이트 그대로, 검출 시
  정규화(NFKC·zero-width 제거)+마스킹본. 마스킹 문자열은 앞뒤 패딩(토큰 글루 방지).
- scrub_obj(obj) -> obj': dict/list 재귀로 str 값만 마스킹 — 직렬화 '후' 마스킹은
  JSON 구조를 깰 수 있어 값 단위로 적용한다. 비문자열·키·구조는 보존.
"""
import collections
import math
import re
import unicodedata

MASK = " 마스킹된 비밀값 "  # 앞뒤 패딩 — 토큰 글루 방지 (voice_gate 원칙 7 승계)

# 고신뢰 비밀 패턴 (voice_gate.py _SECRET_PATTERNS의 구체 접두사·구조 계층)
_SECRET_PATTERNS = [
    re.compile(r"-----BEGIN[A-Z ]*PRIVATE KEY-----[\s\S]*?(-----END[A-Z ]*PRIVATE KEY-----|$)"),
    re.compile(r"(?i)\b(api[_-]?key|secret|token|passwd|password|비밀번호|암호)\s*[:=]\s*\S+"),
    re.compile(r"\bsk-[A-Za-z0-9_-]{8,}"),
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{16,}"),
    re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}"),
    re.compile(r"\bAKIA[0-9A-Z]{12,}"),
    re.compile(r"\bAIza[0-9A-Za-z_-]{10,}"),
    re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{15,}"),
    # ★0.15.5 P8(요청 A2481) — 위 여덟에 **더하는** 두 모양. 여덟의 짧은 하한(sk- 8·gh 16·AKIA 12·AIza 10·
    #   Bearer 15·라벨 뒤 아무 값)은 그대로 둔다.
    #   JWT: 시작을 `(?<![A-Za-z0-9_-])` 로 묶어 같은 열 안의 시작 후보를 한 번만 본다 — `\b` 로는 'eyJ-eyJ-…'
    #   1 MB 입력에서 후보마다 열 끝까지 훑어 시간이 제곱으로 늘었다(실측: 테스트 ⑩).
    re.compile(r"(?<![A-Za-z0-9_-])eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}"),
    #   자격증명 URI: scheme://user:password@host — 스킴 대소문자 무관, 따옴표·꺾쇠 안으로 번지지 않고
    #   (JSON 의 이웃 값을 삼키지 않는다), 호스트는 구두점·괄호 앞에서 끊는다(뒤 따옴표·괄호를 삼키지 않는다).
    #   ★P8-FIX1 M1: userinfo(user:password@)는 권한부 안에서만 찾는다 — 사용자·비밀번호 클래스가 '/' 에 더해
    #   '?'·'#' 도 못 넘는다(스킴 뒤 첫 / ? # 공백이 권한부의 끝). 안 그러면 'https://host:8443?c=<이메일>' 처럼
    #   userinfo 없는 URL 의 포트(:8443)가 비밀번호로, 질의 속 이메일의 골뱅이가 구분자로 읽혀 URL 이 통째로 가려지고,
    #   승인 큐가 그 마스킹본을 원본 위에 되쓴다(기록 손실). 호스트 꼬리는 그대로 둔다(진짜 자격증명의 가림 범위 불변).
    re.compile(r"(?i)\b[a-z][a-z0-9+.-]{1,15}://[^\s/:@?#\"'`<>]{1,64}:[^\s/@?#\"'`<>]{3,}@[^\s/\"'`<>(){}\[\],;]*"),
]

# ★0.15.5 P8 — 라벨·접두 없는 무작위 문자열. 정규식 하나로는 못 가린다(소문자·대문자·숫자 동시 포함, hex 아님,
# 엔트로피, 경로 안의 파일 이름, 낱말로 이은 이름) — 그래서 열을 찾고 아래 함수로 가른다.
_RUN_RE = re.compile(r"[A-Za-z0-9_-]{32,}")
# 열 바로 뒤: 확장자 또는 경로 구분자. 확장자는 짧고(최대 10자) **토큰 문자가 이어지지 않아야** 한다 —
# `\b` 만 쓰면 'abc.Xy-…'(다음 토막이 글자 몇 개 뒤 '-')가 확장자로 읽혀 앞 열이 면제됐다(적대 시험에서 실측: 5% 가량).
_FILE_TAIL_RE = re.compile(r"\.[A-Za-z][A-Za-z0-9]{0,9}(?![A-Za-z0-9_-])|[/\\]")
_HEX_ONLY_RE = re.compile(r"[0-9A-Fa-f]+")
_DIGEST_PREFIX_RE = re.compile(r"sha(?:1|224|256|384|512)-")   # SRI 표기 sha256-<base64> 는 해시다
_SEP_RE = re.compile(r"[-_]+")
# 이름의 한 토막 '낱말형': 소문자 낱말 · 첫 글자만 대문자 · 대문자 약어 · 숫자 · 짧은 '문자+숫자'(V2·P8·A2481)
_WORDISH_RE = re.compile(r"[a-z]{2,}|[A-Z][a-z]+|[A-Z]{2,}|[0-9]+|[A-Za-z]{1,3}[0-9]{1,4}")
_NAME_MIXED_MAX = 20   # 낱말형이 아닌 토막(시각 20261207T223705Z 같은 것)의 길이 합 상한 — 실측 이름은 16 이하
_ENTROPY_MIN = 4.3     # 문자당 비트(요청서). 32자 이상 열의 상한은 5.0 이상이라 이름·문장과 가른다


def _entropy(v):
    n = len(v)
    return -sum(c / n * math.log2(c / n) for c in collections.Counter(v).values())


def _name_like(v):
    """하이픈·밑줄로 이은 '일반 낱말의 이름'(마커·참조·티켓·lane 이름)인가: 토막의 60% 이상이 낱말형이고
    낱말형이 아닌 토막의 길이 합이 _NAME_MIXED_MAX 이하. 구분자가 없는 열(토막 1개)은 소문자·대문자·숫자를
    모두 가져 낱말형이 될 수 없으므로 이름이 아니다. 무작위 값은 토막 대부분이 섞인 긴 열이라 이 문턱을 못 넘는다
    (측정: 보고서 R1)."""
    segs = [x for x in _SEP_RE.split(v) if x]
    if len(segs) < 2:
        return False
    plain = sum(1 for x in segs if _WORDISH_RE.fullmatch(x))
    if plain * 5 < len(segs) * 3:
        return False
    return sum(len(x) for x in segs if not _WORDISH_RE.fullmatch(x)) <= _NAME_MIXED_MAX


def _looks_random(v):
    """32자 이상 열이 값처럼 보이는가: 소문자·대문자·숫자 모두 포함 · hex 만이 아님 · 엔트로피 ≥ 4.3 ·
    낱말로 이은 이름이 아님."""
    if _HEX_ONLY_RE.fullmatch(v) or _DIGEST_PREFIX_RE.match(v):
        return False            # sha256·커밋 해시(hex) · sha256-<base64> — 값과 구별할 수 없다(요청서가 인정한 한계)
    if not (re.search("[a-z]", v) and re.search("[A-Z]", v) and re.search("[0-9]", v)):
        return False
    return _entropy(v) >= _ENTROPY_MIN and not _name_like(v)


def _random_spans(t):
    """무작위 문자열로 판정된 열의 (start, end) 목록. **경로 규칙**: `/`·`\\` 바로 뒤의 열, 또는 바로 뒤가
    `.확장자`·`/`·`\\` 인 열은 파일·폴더 이름이지 값이 아니다(요청서 — 이 규칙이 없으면 실제 카드 168장 중 18장 오탐)."""
    out = []
    for m in _RUN_RE.finditer(t):
        s, e = m.span()
        if s and t[s - 1] in "/\\":
            continue
        if _FILE_TAIL_RE.match(t, e):
            continue
        if _looks_random(m.group(0)):
            out.append((s, e))
    return out


def _mask_random(t):
    spans = _random_spans(t)
    if not spans:
        return t, 0
    parts, last = [], 0
    for s, e in spans:
        parts.append(t[last:s])
        parts.append(MASK)
        last = e
    parts.append(t[last:])
    return "".join(parts), len(spans)

# 비밀 토큰을 눈에 안 띄게 쪼개 패턴 매칭을 우회시키는 '비가시 분리문자'는 유니코드
# 일반 카테고리로 포괄 제거한다 — Cc(제어)·Cf(포맷: zero-width/WORD JOINER/bidi
# isolate U+2066‥2069/BOM 등)·Zl(U+2028 LINE SEPARATOR)·Zp(U+2029 PARAGRAPH
# SEPARATOR). 하드코딩 범위 나열은 U+2028/2029·U+2066‥2069 를 빠뜨려 우회를 허용했다
# (실측 재현). 단, \t \n \r 은 텍스트 구조라 보존한다(개행 파괴 금지).
_KEEP_CTRL = frozenset("\t\n\r")
_STRIP_CATS = frozenset({"Cc", "Cf", "Zl", "Zp"})


def _strip_invisibles(text):
    """제어·포맷·행/문단 분리문자 제거 — \\t \\n \\r 만 예외로 보존."""
    return "".join(
        c for c in text
        if c in _KEEP_CTRL or unicodedata.category(c) not in _STRIP_CATS
    )


def _normalize(text):
    """NFKC + 비가시 분리문자 제거 (매칭 우회 차단 · \\t\\n\\r 보존 — voice_gate 원칙 7 승계)."""
    return _strip_invisibles(unicodedata.normalize("NFKC", text))


def scrub(text, *, bare_random=False):
    """비밀 의심 토큰 마스킹. 반환 (텍스트, 마스킹 건수) — n=0이면 원문 바이트 보존.
    기본(bare_random=False) = 정규식 열 개(기존 여덟 + JWT + 자격증명 URI). bare_random=True 는 거기에
    무작위 문자열 층(_mask_random)을 더한다 — 키워드 전용·기본 꺼짐(0.15.5 P8 헤드 판정: 마스킹본을
    원본 위에 다시 쓰는 호출자가 있어, 오탐이 곧 기록 손실이다. 켜는 것은 표시 전용 호출자의 몫)."""
    t = _normalize(text)
    n = 0
    for pat in _SECRET_PATTERNS:
        t, k = pat.subn(MASK, t)
        n += k
    if bare_random:
        t, k = _mask_random(t)
        n += k
    return (t if n else text), n


# 민감 키 이름 — 값이 고신뢰 패턴에 안 걸려도(불투명 토큰) 키가 민감하면 값 전체를 마스킹한다.
# 키워드 집합은 위 _SECRET_PATTERNS의 key=value 계층과 동일 — 'task_key'·'idempotency_key' 등
# 정상 원장 키는 'api...key' 접두가 없어 미매칭(원장 오탐 0 원칙 유지).
_SECRET_KEY_RE = re.compile(r"(?i)(api[_-]?key|secret|token|passwd|password|비밀번호|암호)")


def scrub_obj(obj, *, bare_random=False):
    """dict/list/str 재귀 마스킹 — str 값만 교체, 키·구조·비문자열 보존.
    ★WP-8(P-UTIL-1): 키 이름이 민감(_SECRET_KEY_RE)하면 값이 패턴에 안 걸려도 전체 마스킹.
    bare_random 은 scrub() 의 같은 이름 옵션을 그대로 전달한다(기본 꺼짐)."""
    if isinstance(obj, str):
        return scrub(obj, bare_random=bare_random)[0]
    if isinstance(obj, dict):
        out = {}
        for k, v in obj.items():
            if isinstance(v, str) and _SECRET_KEY_RE.search(str(k)):
                out[k] = MASK.strip()  # 민감키의 문자열 값은 내용 무관 마스킹(불투명 토큰 차단)
            else:
                out[k] = scrub_obj(v, bare_random=bare_random)
        return out
    if isinstance(obj, list):
        return [scrub_obj(v, bare_random=bare_random) for v in obj]
    return obj

#!/usr/bin/env python3
"""원격 발행 검증 — `docs/RELEASE.md` 의 메인·다운로드 페이지 검증 6항목을 기계로 돌린다.

★배경: 이 6항목은 지금까지 **100% 수동 게이트**였다(`verify-release-remote.sh`·
`release-assemble.py` 는 이 레인에 존재하지 않는다 — 실측). 수동이라 v0.13.17 에서
메인 밴드 누락이 **404 가 아니라 무증상 구버전 배포**로 나갔다. 이 스크립트가 그 공백을 닫는다.

검증 항목
  ① 구버전 문자열 0
  ② 신버전 문자열 9 (밴드 전건 반영)
  ③ 용량 4토큰 — 실자산 content-length 로 재계산해 페이지 표기와 대조 (MiB 버림)
  ④ 다운로드 링크 4종 HEAD 200
     ★정적 `href="…"` 만 보면 **JS 로 설정되는 zip 링크를 놓친다**(실측: 라이브 zip 은
       `w.setAttribute('href','/downloads/…zip')` 로 붙는다). 그래서 정적/동적 양쪽을 본다.
  ⑤ Windows Defender 안내 섹션 잔존 — **다운로드 페이지**(`/downloads/`)의 섹션 마커
     `data-cys-release-marker="windows-defender-guidance-v2"` 를 **정확히 1건** 단언 (오너 지시 ⓐ·ⓒ)
     ★루트(`/`)가 아니다 — 오너 체크리스트 ⓐ 가 검사 대상을 "다운로드 페이지"로 못박는다.
     ★낱말 grep(smartscreen/defender/…)은 **제거하지 않고 보조 축으로 AND** 유지한다
       (마커 껍데기만 남고 카피가 비는 사고 + 기존 루트 밴드 감시 축 보존).
  ⑥ SHA256SUMS.txt — 신버전 전수·구버전 0줄 + **실자산 바이트 해시 대조** (오너 지시 ⓑ)
     ★2026-09-27(0.14.42 발행 준비): '전 자산' 을 **기준 목록 13종 전부 등재**로 기계화했다
       (`expected_sums_names` — 버전 붙은 5종 + 무버전 8종 · 정본 scripts/release-verify.py 와 self-test 로
       대조). 종전엔 배포 4종만 등재를 요구해 나머지 9종이 SUMS·서버에서 통째로 빠져도 PASS 였다.
  ⑧ 무버전 자산 버전 결속 — `latest.json` 의 version·플랫폼 URL 이 신버전을 가리키는지 +
     팩 미러 자기정합(pack-manifest.json 의 digest == 실제 pack.tar.gz 바이트).
     ★왜 필요한가(2026-09-04 W-C R2 ④): ⑥ 의 구버전 탐지 정규식은 'cys_<숫자>.<숫자>.<숫자>_' 라
       **파일명에 버전이 없는 자산 8종**(app.tar.gz 4 · latest.json · pack.tar.gz ·
       pack-manifest 2)에 걸리지 않는다. 그것들만 구버전으로 남겨도 ①~⑦ 이 전부 통과해
       **7/7 PASS 도장이 찍힌다**(실측: 발행 전 현행 사이트의 latest.json 이 구버전이었다).
       ⑥ 은 'SUMS 는 새건데 바이트가 낡음'을, ⑧ 은 '교체 자체를 잊어 둘 다 낡음'을 잡는다.
     ★pack_version 은 **본체 버전과 동등 단언하지 않는다** — 팩-only 릴리스 레인이 따로 있어
       (scripts/release-lane-check.sh) 팩 버전이 본체보다 앞설 수 있다. 동등을 요구하면 정상
       상태를 실패로 만든다. 그래서 팩은 자기정합(digest↔바이트)만 본다.
  ⑦ 메인페이지 macOS(Safari) 안내 삭제 확인 (2026-08-24 오너 지시) — 루트(`/`)에서
     ⓐ`dl-hero__macnote` 0건 ⓑ`dl-hero__winnote` **정확히 1건**(윈도우 안내 생존)
     ⓒ`App Translocation` 0건. 셋을 **AND** 로 본다.
     ★ⓑ가 핵심 안전장치다 — 삭제 대상 macOS 문단이 class 를 `"dl-hero__winnote dl-hero__macnote"`
       로 **둘 다** 달고 있어(라이브 실측), winnote 로 매칭한 구현은 바로 아래 형제인 진짜 윈도우
       안내까지 지운다. 그 회귀는 ⓐ·ⓒ만으로는 통과해 버리므로 ⓑ 로 0건을 즉시 잡는다.
     ★⑤(다운로드 페이지 Defender 섹션)와 **다른 페이지·다른 축**이다 — 어느 쪽도 약화시키지 않는다.

사용: python3 scripts/verify-release-remote.py <신버전> --skeleton-dir <검토된 골격 폴더>   # ★② 는 골격 없이 측정 불능(FAIL)
      python3 scripts/verify-release-remote.py <신버전>               # 공개 목록에서 전임 파생 · 정본 8축
      python3 scripts/verify-release-remote.py <신버전> <구버전>      # 인자는 파생값과 같아야 한다
      python3 scripts/verify-release-remote.py <신버전> --no-prev     # ① SKIP · 부분 측정
      python3 scripts/verify-release-remote.py --self-test           # 오프라인 판정·인자·main 시험
      ★과거의 조용한 생략(7/7 PASS)은 허용하지 않는다. 구버전 인자가 없으면 파생하며,
        목록 수신·스키마·완결 실패 또는 전임 부재는 ① FAIL 이다. --no-prev 만 명시적으로 면제한다.
종료코드: 0 = 정본 8축 전건 통과 · 1 = 축 실패 또는 측정 불능 · 2 = 인자 오류(원격 무접촉)
          3 = --no-prev 로 ①을 재지 않고 나머지 7축만 통과(정본 합격 아님); 실패는 3보다 우선한다.
"""
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import zlib

SITE = "https://www.cysinsight.com"
UA = "Mozilla/5.0"
results = []

# ⑤ 전용 상수 — 다운로드 페이지 Windows Defender 안내 섹션의 지문.
# 라이브 실측(2026-08-17):
#   /downloads/ → windows-defender-guidance-v2 1건 · macos-install-guidance-v1 1건
#   /          → data-cys-release-marker 0건
DEFENDER_MARKER = 'data-cys-release-marker="windows-defender-guidance-v2"'
DEFENDER_MARKER_EXPECT = 1
GUIDANCE_WORDS = r"(?i)smartscreen|defender|추가 정보|알 수 없는 게시자"
# ★마커 속성 자체를 낱말 집계에서 **빼기 위한** 정규식. 이유는 아래 ⑤ 주석의 항진명제 절 참조.
#   값이 무엇이든(`…-v2`·`macos-install-guidance-v1`·앞으로 생길 마커) 전부 지운다 — 마커
#   문자열에 감시 낱말이 섞이는 사고를 이름 규칙에 의존하지 않고 구조적으로 차단한다.
MARKER_ATTR_RE = re.compile(r'data-cys-release-marker="[^"]*"')

# ⑦ 전용 상수 — 메인페이지 macOS(Safari) 안내 문단 삭제 확인 (2026-08-24 오너 지시).
# 라이브 실측(2026-08-24 · 읽기 전용 GET, 삭제 **전** 상태):
#   /  →  dl-hero__macnote 1 · dl-hero__winnote 2 · "App Translocation" 1
# 삭제 후 기대치는 아래 EXPECT 상수 셋이다(0 / 1 / 0).
MACNOTE_CLASS = "dl-hero__macnote"
WINNOTE_CLASS = "dl-hero__winnote"
TRANSLOCATION_TOKEN = "App Translocation"
MACNOTE_EXPECT = 0
WINNOTE_EXPECT = 1          # ★0 도 실패다 — 윈도우 안내 소실 회귀를 여기서 잡는다
TRANSLOCATION_EXPECT = 0


# ⑧ 전용 — 파일명에 버전이 없어 ⑥ 의 구버전 정규식에 걸리지 않는 자산(실측 8종).
VERSIONLESS_ASSETS = ("cys_aarch64.app.tar.gz", "cys_aarch64.app.tar.gz.sig",
                      "cys_x64.app.tar.gz", "cys_x64.app.tar.gz.sig",
                      "latest.json", "pack.tar.gz",
                      "pack-manifest.json", "pack-manifest.json.minisig")


# ⑥ 기준 목록 — 버전 붙은 5종(배포 4종 + NSIS 설치본 업데이터 서명). 무버전 8종(VERSIONLESS_ASSETS)과 합쳐
#   release-postprocess.py 가 SUMS 에 싣는 '자기 자신을 뺀 전 자산' 13종이 된다(v0.14.41 SUMS 실측 13줄 일치).
VERSIONED_ASSETS = ("cys_{v}_aarch64.dmg", "cys_{v}_x64.dmg", "cys_{v}_x64-setup.exe",
                    "cys_{v}_x64-setup.exe.sig", "cys_{v}_x64-setup.zip")
OLD_VERSIONED_RE = re.compile(r"cys_\d+\.\d+\.\d+_")


def expected_sums_names(ver):
    """⑥ 가 SUMS 에 **전부** 있기를 요구하는 자산 이름 집합(순수)."""
    return set(a.format(v=ver) for a in VERSIONED_ASSETS) | set(VERSIONLESS_ASSETS)


def sums_coverage_verdict(lines, ver):
    """⑥ 등재 판정 — 순수함수(네트워크 무접촉). lines = SHA256SUMS.txt 의 비지 않은 줄들.

    통과 조건(AND): 줄이 있다 · 기준 13종이 **전부** 등재 · 구버전 버전 붙은 줄 0 · 형식 이상 줄 0.
    해시가 실자산과 맞는지는 이 함수가 아니라 main 의 바이트 대조가 본다(여기는 목록만).
    """
    names, malformed = [], []
    for l in lines:
        p = l.split()
        if len(p) == 2 and re.fullmatch(r"[0-9a-f]{64}", p[0]):
            names.append(p[1])
        else:
            malformed.append(l[:60])
    have = set(names)
    missing = sorted(expected_sums_names(ver) - have)
    old = sorted(n for n in names if OLD_VERSIONED_RE.search(n) and ("cys_%s_" % ver) not in n)
    newn = sum(1 for n in names if ("cys_%s_" % ver) in n)
    bad = []
    if not lines:
        bad.append("SUMS 비어 있음")
    if missing:
        bad.append("미등재 %d종 %s" % (len(missing), ", ".join(missing)))
    if old:
        bad.append("구버전 줄 %d %s" % (len(old), ", ".join(old)))
    if malformed:
        bad.append("형식 이상 줄 %d %s" % (len(malformed), malformed))
    detail = "총 %d줄 · 신버전 %d · 구버전 %d · 기준 %d종 중 누락 %d" % (
        len(lines), newn, len(old), len(expected_sums_names(ver)), len(missing))
    return (not bad), (detail if not bad else detail + " — " + "; ".join(bad))


def _load_release_verify():
    """self-test 정본 대조용 — 같은 체크아웃의 scripts/release-verify.py 를 적재(없으면 None)."""
    import importlib.util
    import os
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "release-verify.py")
    if not os.path.isfile(path):
        return None
    spec = importlib.util.spec_from_file_location("release_verify_for_remote", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def versionless_verdict(latest, manifest, pack_digest_ok, ver):
    """⑧ 판정 — 순수함수(네트워크 무접촉)라 --self-test 가 합성 표본으로 시험한다.

    latest / manifest = 파싱된 dict 또는 None(수신·판독 실패 = 통과가 아니라 실패).
    pack_digest_ok    = manifest['digest'] 가 실제 pack.tar.gz 바이트와 일치하는가(True/False/None).
    """
    bad = []
    if latest is None:
        bad.append("latest.json 판독 불가")
    else:
        lv = latest.get("version")
        if lv != ver:
            bad.append("latest.json version=%r (기대 %r)" % (lv, ver))
        tag = "/v%s/" % ver
        plats = latest.get("platforms") or {}
        if not plats:
            bad.append("latest.json platforms 비어 있음")
        for name in sorted(plats):
            url = (plats.get(name) or {}).get("url", "")
            if tag not in url:
                bad.append("latest.json platforms.%s url 이 %s 를 안 가리킴" % (name, tag))
    if manifest is None:
        bad.append("pack-manifest.json 판독 불가")
    elif not manifest.get("digest"):
        bad.append("pack-manifest.json digest 없음")
    if pack_digest_ok is False:
        bad.append("pack.tar.gz 바이트가 pack-manifest digest 와 불일치")
    elif pack_digest_ok is None:
        bad.append("pack.tar.gz 대조 불가")
    return (not bad), ("; ".join(bad) if bad else
                       "latest.json %s 결속(플랫폼 %d) · 팩 미러 digest 일치" % (ver, len(latest.get("platforms") or {})))


def main_macnote_counts(html):
    """⑦ 3축 집계 — 순수함수(네트워크 무접촉)라 --self-test 가 합성 표본으로 시험할 수 있다."""
    return {"macnote": html.count(MACNOTE_CLASS),
            "winnote": html.count(WINNOTE_CLASS),
            "translocation": html.count(TRANSLOCATION_TOKEN)}


def macnote_verdict(counts):
    """집계 → (통과여부, 사람이 읽을 상세). 세 축 AND."""
    ok = (counts["macnote"] == MACNOTE_EXPECT
          and counts["winnote"] == WINNOTE_EXPECT
          and counts["translocation"] == TRANSLOCATION_EXPECT)
    detail = ("macnote %d(기대 %d) · winnote %d(기대 %d·윈도우 안내 생존) · '%s' %d(기대 %d)"
              % (counts["macnote"], MACNOTE_EXPECT, counts["winnote"], WINNOTE_EXPECT,
                 TRANSLOCATION_TOKEN, counts["translocation"], TRANSLOCATION_EXPECT))
    if counts["winnote"] < WINNOTE_EXPECT:
        detail += " ★윈도우 안내가 사라졌다 — winnote 매칭 회귀 의심"
    return ok, detail


def check(name, ok, detail=""):
    results.append(ok)
    print(("PASS " if ok else "FAIL ") + name + (" | " + detail if detail else ""))


def get(url, head=False):
    a = ["curl", "-s", "-A", UA, "--max-time", "120"]
    if head:
        a.append("-I")
    return subprocess.run(a + [url], capture_output=True).stdout.decode("utf-8", "replace")


def clen(url):
    m = re.search(r"(?i)content-length:\s*(\d+)", get(url, head=True))
    return int(m.group(1)) if m else None


def get_json(url):
    """JSON 수신 — 실패(빈 응답·파싱 오류)는 None. 측정 불능은 통과가 아니다(호출부에서 실패 처리)."""
    raw = get(url)
    if not raw:
        return None
    try:
        return json.loads(raw)
    except ValueError:
        return None


# P9: complete public binary-release inventory; pack-only tags never supply axis ①.
RELEASES_URL = "https://api.github.com/repos/idoforgod/cys-terminal/releases"
BINARY_TAG_RE = re.compile(r"v([0-9]+\.[0-9]+\.[0-9]+)")
PUBLISHED_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")


def vkey(ver):
    return tuple(int(n) for n in ver.split("."))


def derive_prev(releases, ver):
    """Pure P1..P7 selector -> (derived | received-empty | fetch/schema-failed, value, reason)."""
    failed = "fetch/schema-failed"
    if not isinstance(releases, list):
        message = " message=%r" % releases.get("message") if isinstance(releases, dict) else ""
        return failed, None, "P1 release list unavailable/malformed (%s)%s" % (type(releases).__name__, message)
    # Validate the complete inventory BEFORE selecting. Unrelated tag fields are not our schema.
    indexed = {}
    for i, row in enumerate(releases):
        if not isinstance(row, dict) or not isinstance(row.get("tag_name"), str):
            return failed, None, "P2 record[%d]: object and string tag_name required" % i
        tag = row["tag_name"]
        match = BINARY_TAG_RE.fullmatch(tag)
        if not match:
            continue
        for field in ("draft", "prerelease"):
            if field not in row or not isinstance(row[field], bool):
                return failed, None, "P2 record[%d] %s: required boolean %s" % (i, tag, field)
        pub = row.get("published_at")
        timestamp = None
        if pub is not None and not isinstance(pub, str):
            return failed, None, "P2 record[%d] %s: published_at must be string/null" % (i, tag)
        if pub:
            if not PUBLISHED_RE.fullmatch(pub):
                return failed, None, "P2 record[%d] %s: published_at must be ISO-8601Z" % (i, tag)
            try:
                timestamp = datetime.strptime(pub, "%Y-%m-%dT%H:%M:%SZ")
            except ValueError:
                return failed, None, "P2 record[%d] %s: invalid calendar/time published_at" % (i, tag)
        version = match.group(1)
        key = vkey(version)
        if key in indexed:
            return failed, None, "P3 duplicate canonical version %s at records %d/%d" % (version, indexed[key][0], i)
        indexed[key] = (i, version, row, timestamp)
    # A published target supplies the time boundary even when it is a prerelease.
    # Resolve it from validated records before filtering stable predecessor candidates.
    target = vkey(ver)
    target_row = indexed.get(target)
    target_pub = target_row[3] if target_row is not None and not target_row[2]["draft"] else None
    eligible = {}
    for key, (i, version, row, timestamp) in indexed.items():
        if row["draft"]:
            continue
        if timestamp is None:
            return failed, None, "P4 record[%d] %s: public record has empty published_at" % (i, version)
        if row["prerelease"]:
            continue
        eligible[key] = (timestamp, version)
    candidates = []
    for key, (timestamp, version) in eligible.items():
        if key >= target:
            continue
        if target_pub is not None and timestamp >= target_pub:
            continue
        candidates.append((key, timestamp, version))
    if not candidates:
        return "received-empty", None, "P7 complete inventory has no preceding stable binary release for %s" % ver
    return "derived", max(candidates)[2], "P7 latest of %d eligible predecessors" % len(candidates)


def fetch_prev(ver):
    """At most ten 100-record pages; only a short page proves inventory completion."""
    releases = []
    for page in range(1, 11):
        rows = get_json(RELEASES_URL + "?per_page=100&page=%d" % page)
        if not isinstance(rows, list):
            state, value, reason = derive_prev(rows, ver)
            return state, value, "page %d: %s" % (page, reason)
        if len(rows) > 100:
            return "fetch/schema-failed", None, "page %d exceeds per_page=100" % page
        releases.extend(rows)
        if len(rows) < 100:
            return derive_prev(releases, ver)
    return "fetch/schema-failed", None, "release inventory incomplete after 10 full pages"


def code(url):
    return subprocess.run(["curl", "-s", "-o", "/dev/null", "-w", "%{http_code}", "-A", UA,
                           "-I", "--max-time", "120", url], capture_output=True).stdout.decode()


def p9_self_test():
    """T-1..15, T-34..35 and M3: isolated fixtures exercise the real main, never curl."""
    import contextlib
    import io
    import itertools
    import types
    import unittest
    from unittest.mock import patch

    verifier = types.SimpleNamespace(**globals())
    VRR = verifier
    V, OLD = '9.9.55', '9.9.54'
    # H-04-R: the exact-page axis reads the repo's sanitized fixture pages (scripts/tests/fixtures/download_page) under
    # fixture profiles; the real skeletons live outside the repo (--skeleton-dir).
    import shutil
    import tempfile
    fix = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'tests', 'fixtures', 'download_page')
    dpc = _page_check()
    sk_ix = open(os.path.join(fix, 'index-sanitized.skeleton'), 'rb').read()
    sk_dl = open(os.path.join(fix, 'downloads-index.skeleton'), 'rb').read()
    js = dict(('./assets/' + n, open(os.path.join(fix, 'assets', n), 'rb').read()) for n in os.listdir(os.path.join(fix, 'assets')))
    fx_profiles = {'index.html': dpc.PROFILES['index.html']._replace(
                       skeleton_sha256=dpc.sha256(sk_ix), js_pins=dict((n, dpc.sha256(b)) for n, b in js.items())),
                   'downloads/index.html': dpc.PROFILES['downloads/index.html']._replace(
                       skeleton_sha256=dpc.sha256(sk_dl))}
    skel_dir = tempfile.mkdtemp(prefix='vrr-skel-')
    for name, b in (('index.skeleton', sk_ix), ('downloads-index.skeleton', sk_dl)):
        with open(os.path.join(skel_dir, name), 'wb') as f:
            f.write(b)


    def release(v=OLD, **kw):
        row = dict(tag_name='v' + v, draft=False, prerelease=False, published_at='2026-10-20T00:00:00Z')
        row.update(kw)
        return row


    class Remote:
        """Small synthetic asset bodies; HEAD lengths independently exercise size labels."""
        def __init__(self, mod, pages=None, residual='', bad=False):
            self.mod = mod
            self.pages = pages if pages is not None else [[release()]]
            self.calls = []
            self.blobs = {n: n.encode() for n in mod.expected_sums_names(V)}
            self.four = ['cys_%s_%s' % (V, s) for s in ('aarch64.dmg', 'x64.dmg', 'x64-setup.exe', 'x64-setup.zip')]
            one_mib = dict((s, 1) for s in dpc.SUFFIXES)                       # clen() answers 1 MiB below
            self.html = dpc.render(sk_ix, V, one_mib).decode('utf-8') + residual
            self.dl = dpc.render(sk_dl, V, {})
            if bad:
                self.html += V  # exactly one failed axis (new-version count)

        def get(self, url, **kw):
            self.calls.append(url)
            if url == self.mod.SITE + '/':
                return self.html
            if url.endswith('/downloads/'):
                return self.dl.decode('utf-8')
            if url.endswith('/SHA256SUMS.txt'):
                return ''.join('%s  %s\n' % (hashlib.sha256(b).hexdigest(), n) for n, b in self.blobs.items())
            raise AssertionError('unexpected GET: ' + url)

        def get_json(self, url):
            self.calls.append(url)
            if '/releases?' in url:
                page = int(url.rsplit('page=', 1)[1])
                if page > len(self.pages):
                    raise AssertionError('unexpected release page')
                return self.pages[page - 1]
            if url.endswith('/latest.json'):
                return dict(version=V, platforms={'test': {'url': 'https://example.invalid/v%s/a' % V}})
            if url.endswith('/pack-manifest.json'):
                return dict(digest=hashlib.sha256(self.blobs['pack.tar.gz']).hexdigest())
            raise AssertionError('unexpected JSON: ' + url)

        def run(self, argv, **kw):
            url = argv[-1]
            assert url.startswith(self.mod.SITE + '/downloads/'), url
            return types.SimpleNamespace(stdout=self.blobs[url.rsplit('/', 1)[1]], returncode=0)

        def get_bytes(self, url):
            self.calls.append(url)
            if url == self.mod.SITE + '/':
                return self.html.encode('utf-8')
            if url == self.mod.SITE + '/downloads/':
                return self.dl
            if url.startswith(self.mod.SITE + '/assets/'):
                return js.get('.' + url[len(self.mod.SITE):])
            raise AssertionError('unexpected GET (bytes): ' + url)

        @contextlib.contextmanager
        def installed(self):
            with patch.dict(self.mod.main.__globals__, get=self.get, get_json=self.get_json, get_bytes=self.get_bytes,
                            PAGE_PROFILES=fx_profiles, clen=lambda u: 1024 * 1024, code=lambda u: '200'), \
                    patch.object(self.mod.subprocess, 'run', self.run):
                yield self


    class P9Tests(unittest.TestCase):
        def setUp(self):
            self.m = VRR
            self.m.results.clear()

        def run_main(self, args, **kw):
            remote = Remote(self.m, **kw)
            out = io.StringIO()
            with remote.installed(), contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
                rc = self.m.main(['x', V] + args + ['--skeleton-dir', skel_dir])
            return rc, out.getvalue(), remote

        def derive(self, rows, want, state='derived', target=V):
            got = self.m.derive_prev(rows, target)
            self.assertEqual(got[:2], (state, want), got)
            return got

        def test_t01_binary_only(self):
            self.derive([release(), release('9.9.56', tag_name='pack-v9.9.56')], OLD)
            self.derive([release('9.9.52'), release('9.9.53', tag_name='pack-v9.9.53')], '9.9.52')
            self.derive([release('9.9.56', tag_name='pack-v9.9.56')], None, 'received-empty')
            self.derive([release(tag_name='v' + OLD + '\n')], None, 'received-empty')

        def test_t02_draft_with_timestamp(self):
            self.derive([release('9.9.52'), release('9.9.53', draft=True)], '9.9.52')
            self.derive([release(draft=True, published_at=None)], None, 'received-empty')

        def test_t03_numeric_order(self):
            self.derive([release('9.9.9'), release()], OLD)

        def test_t04_target_relative(self):
            self.derive([release('9.9.52'), release('9.9.56')], '9.9.52', target='9.9.53')
            self.derive([release(V)], None, 'received-empty')

        def test_t05_t34_late_hotfix_all_orders(self):
            rows = [release(published_at='2026-10-27T00:00:00Z'), release('9.9.52'),
                    release(V, published_at='2026-10-26T00:00:00Z')]
            for order in itertools.permutations(rows):
                with self.subTest(order=[r['tag_name'] for r in order]):
                    self.derive(list(order), '9.9.52')
            self.derive([release(published_at='2026-10-26T00:00:00Z'), rows[2]], None, 'received-empty')

        def test_r1_published_prerelease_target_boundary(self):
            rows = [release(published_at='2026-10-27T00:00:00Z'), release('9.9.52'),
                    release(V, prerelease=True, published_at='2026-10-26T00:00:00Z')]
            for order in itertools.permutations(rows):
                with self.subTest(order=[r['tag_name'] for r in order]):
                    self.derive(list(order), '9.9.52')
            # Draft targets, even with a timestamp, have no public-time boundary.
            rows[2]['draft'] = True
            self.derive(rows, OLD)
            self.derive(rows[:2], OLD)  # absent target also has no boundary

        def test_r1_prerelease_target_main_stale_tokens(self):
            rows = [release(published_at='2026-10-27T00:00:00Z'), release('9.9.52'),
                    release(V, prerelease=True, published_at='2026-10-26T00:00:00Z')]
            rc, out, _ = self.run_main([], pages=[rows], residual='9.9.52 ' * 2)
            self.assertEqual(rc, 1, out)
            self.assertIn('FAIL ① 구버전 문자열 0 (9.9.52)', out)
            self.assertIn('발견 2개', out)
            # Supporting a prerelease target must not reject an otherwise clean page.
            rc, out, _ = self.run_main([], pages=[rows])
            self.assertEqual(rc, 0, out)
            self.assertIn('=== 8/8 PASS ===', out)

        def test_t06_prerelease(self):
            self.derive([release('9.9.52'), release(prerelease=True)], '9.9.52')

        def test_t07_invalid_envelopes_and_records(self):
            for rows in (None, {'message': 'fixture API error'}, [None], ['bad'], [{}], [release(tag_name=4)]):
                with self.subTest(rows=rows):
                    self.derive(rows, None, 'fetch/schema-failed')
            self.assertIn('fixture API error', self.m.derive_prev({'message': 'fixture API error'}, V)[2])

        def test_t08_t09_pagination(self):
            pack = [release(tag_name='pack-v9.9.%d' % n) for n in range(100)]
            with patch.dict(self.m.fetch_prev.__globals__, get_json=unittest.mock.Mock(side_effect=[pack, [release()]])):
                fetch = self.m.fetch_prev.__globals__['get_json']
                self.assertEqual(self.m.fetch_prev(V)[:2], ('derived', OLD))
                self.assertTrue(fetch.call_args_list[1].args[0].endswith('per_page=100&page=2'))
            with patch.dict(self.m.fetch_prev.__globals__, get_json=unittest.mock.Mock(return_value=pack)):
                fetch = self.m.fetch_prev.__globals__['get_json']
                self.assertEqual(self.m.fetch_prev(V)[0], 'fetch/schema-failed')
                self.assertEqual(fetch.call_count, 10)
            for last in (None, {'message': 'page two error'}, pack + [release()]):
                with patch.dict(self.m.fetch_prev.__globals__, get_json=unittest.mock.Mock(side_effect=[pack, last])):
                    self.assertEqual(self.m.fetch_prev(V)[0], 'fetch/schema-failed')

        def test_t10_three_false_passes(self):
            for prev in ('pack-v9.9.56', '9.9.56', '9.9.52'):
                with self.subTest(prev=prev):
                    rc, out, _ = self.run_main([prev], pages=[[release(), release('9.9.52')]], residual=OLD * 2)
                    self.assertEqual(rc, 1, out)
                    self.assertIn('FAIL ①ⓑ', out)
                    self.assertIn('FAIL ① ', out)
                    rc, out, _ = self.run_main([prev], pages=[[release(), release('9.9.52')]])
                    self.assertEqual(rc, 1, out)
                    self.assertIn('FAIL ①ⓑ', out)

        def test_t11_t13_no_prev_partial(self):
            rc, out, remote = self.run_main(['--no-prev'])
            self.assertEqual(rc, 3, out)
            self.assertEqual(len(self.m.results), 7)
            self.assertNotIn('7/7 PASS', out)
            self.assertFalse(any('/releases?' in u for u in remote.calls))

        def test_t12_failure_precedes_partial(self):
            self.assertEqual(self.run_main(['--no-prev'], bad=True)[0], 1)

        def test_t13_canonical_and_failure(self):
            for args in ([], [OLD]):
                rc, out, _ = self.run_main(args)
                self.assertEqual(rc, 0, out)
                self.assertIn('=== 8/8 PASS ===', out)
            self.assertEqual(self.run_main([], bad=True)[0], 1)
            self.assertEqual(self.run_main([OLD], residual=OLD)[0], 1)

        def test_t14_repeated_main(self):
            with Remote(self.m).installed(), contextlib.redirect_stdout(io.StringIO()):
                for _ in range(2):
                    self.assertEqual(self.m.main(['x', V, OLD, '--skeleton-dir', skel_dir]), 0)
                    self.assertEqual(len(self.m.results), 8)

        def test_t14b_skeleton_dir_is_required(self):
            """H-04-R: without the reviewed skeletons axis 2 is unmeasured = FAIL (exit 1); the other axes still run."""
            out = io.StringIO()
            with Remote(self.m).installed(), contextlib.redirect_stdout(out):
                rc = self.m.main(['x', V, OLD])
            self.assertEqual((rc, len(self.m.results)), (1, 8), out.getvalue())
            self.assertIn('--skeleton-dir 미지정', out.getvalue())

        def test_t15_args_no_network(self):
            for argv in (['x'], ['x', V, OLD, '--no-prev'], ['x', V, '--bad'], ['x', V, OLD, '1.2.3'], ['x', 'bad']):
                with patch.dict(self.m.main.__globals__, get=unittest.mock.Mock(side_effect=AssertionError('network')),
                                get_json=unittest.mock.Mock(side_effect=AssertionError('network'))), \
                        contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(self.m.main(argv), 2)
            self.assertEqual(self.run_main([])[0], 0)

        def test_t35_duplicates_and_empty_public(self):
            for rows in ([release(), release()], [release(published_at=None)], [release(published_at='')]):
                with self.subTest(rows=rows):
                    self.derive(rows, None, 'fetch/schema-failed')
            for rows in ([], [release(draft=True, published_at=None)], [release(tag_name='pack-v9.9.54')], [release('9.9.56')]):
                self.derive(rows, None, 'received-empty')

        def test_m3_required_booleans_and_calendar(self):
            bad_rows = []
            for field in ('draft', 'prerelease'):
                row = release(); del row[field]; bad_rows.append(row)
                for value in ('false', 0, None):
                    bad_rows.append(release(**{field: value}))
            for value in (123, '2026-99-99T99:99:99Z', '2026-02-29T00:00:00Z', '2026-10-20T24:00:00Z',
                          '2026-10-20 00:00:00', '2026-10-20T00:00:00Z\n'):
                bad_rows.append(release(published_at=value))
            for row in bad_rows:
                with self.subTest(row=row):
                    self.derive([row], None, 'fetch/schema-failed')
                    rc, out, _ = self.run_main([OLD], pages=[[row]])
                    self.assertEqual(rc, 1, out)
                    self.assertIn('fetch/schema-failed', out)
            self.derive([release(published_at='2024-02-29T23:59:59Z')], OLD)
            self.derive([release(), {'tag_name': 'pack-v9.9.56', 'draft': 'bad', 'published_at': 3}], OLD)

        def test_failed_and_empty_main_are_not_skip(self):
            for page, state in (([], 'received-empty'), (None, 'fetch/schema-failed'), ({'message': 'fixture API error'}, 'fetch/schema-failed')):
                rc, out, _ = self.run_main([], pages=[page])
                self.assertEqual(rc, 1, out)
                self.assertIn(state, out)
                self.assertNotIn('SKIP ①', out)


    suite = unittest.defaultTestLoader.loadTestsFromTestCase(P9Tests)
    return unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful()


def self_test():
    """⑦ 판정 로직을 합성 표본으로 시험한다(라이브 무접촉)."""
    tally = {"pass": 0, "fail": 0}

    def ok(name, cond, detail=""):
        tally["pass" if cond else "fail"] += 1
        print(("PASS " if cond else "FAIL ") + name + (" | " + detail if detail else ""))

    mac_p = ('<p class="dl-hero__winnote dl-hero__macnote">참고 — macOS(Safari) 설치: '
             'App Translocation 때문에 …</p>\n')
    win_p = '<p class="dl-hero__winnote">참고 — 윈도우 설치파일: SmartScreen …</p>\n'

    # ⓐ 삭제 완료 상태 = 통과
    v, d = macnote_verdict(main_macnote_counts("<div>\n" + win_p + "</div>"))
    ok("⑦ⓐ 삭제 완료 페이지는 통과", v, d)

    # ⓑ 삭제 전(macnote 잔존) = 실패
    v, d = macnote_verdict(main_macnote_counts("<div>\n" + mac_p + win_p + "</div>"))
    ok("⑦ⓑ 삭제 안 된 페이지는 실패", not v, d)

    # ⓒ ★회귀: winnote 로 매칭해 둘 다 지운 페이지 = 실패 (macnote 0·translocation 0 이라
    #    ⓐ·ⓒ축만 보면 통과해버린다 — winnote 축이 유일한 검출기다)
    v, d = macnote_verdict(main_macnote_counts("<div>\n</div>"))
    ok("⑦ⓒ 윈도우 안내까지 지운 회귀는 실패", not v, d)

    # ⓓ 윈도우 안내 중복(2건) = 실패
    v, d = macnote_verdict(main_macnote_counts("<div>\n" + win_p + win_p + "</div>"))
    ok("⑦ⓓ winnote 2건은 실패", not v, d)

    # ── ⑧ 무버전 자산 버전 결속 (2026-09-04 R2 ④) ──
    # 이 축이 없던 동안 '무버전 자산만 구버전' 상태가 7/7 PASS 로 통과했다. 그 사고를 합성
    # 표본으로 재현해 **실제로 실패로 잡히는지**를 여기서 못박는다(음성 대조 없으면 vacuous).
    # 합성 버전이다 — 실제 릴리스 버전을 박으면 범프 때마다 이 픽스처가 낡고
    # 버전 센서스에 미분류로 걸린다(2026-09-04 실측). 자릿수 형식만 같으면 된다.
    V, OLD = "9.9.9", "9.9.8"
    def mk(ver, tag=None):
        tag = tag or ver
        return {"version": ver, "platforms": {
            "darwin-aarch64": {"url": "https://example.invalid/releases/download/v%s/cys_aarch64.app.tar.gz" % tag},
            "windows-x86_64": {"url": "https://example.invalid/releases/download/v%s/cys_%s_x64-setup.exe" % (tag, tag)}}}
    man = {"pack_version": "0.14.31", "digest": "deadbeef"}   # 팩 버전은 본체와 달라도 정상이다

    v, d = versionless_verdict(mk(V), man, True, V)
    ok("⑧ⓐ 전부 신버전이면 통과", v, d)
    v, d = versionless_verdict(mk(OLD, OLD), man, True, V)
    ok("⑧ⓑ latest.json 이 통째로 구버전이면 실패", not v, d)
    v, d = versionless_verdict(mk(V, OLD), man, True, V)
    ok("⑧ⓒ version 만 갱신되고 URL 이 구버전 태그면 실패", not v, d)
    v, d = versionless_verdict(mk(V), man, False, V)
    ok("⑧ⓓ 팩 미러 바이트가 digest 와 어긋나면 실패", not v, d)
    v, d = versionless_verdict(None, man, True, V)
    ok("⑧ⓔ latest.json 판독 불가는 통과가 아니라 실패", not v, d)
    v, d = versionless_verdict(mk(V), man, None, V)
    ok("⑧ⓕ 팩 대조 불가도 통과가 아니라 실패", not v, d)
    # ★핵심 회귀: 버전 붙은 자산은 전부 신버전인데 **무버전 자산만** 구버전인 상태.
    #   이것이 종전 7축이 7/7 PASS 를 주던 바로 그 형상이다.
    v, d = versionless_verdict(mk(OLD, OLD), man, True, V)
    ok("⑧ⓖ ★무버전 자산만 구버전인 형상은 반드시 실패", not v, d)

    # ── ⑥ SUMS 전 자산 등재(누락 0) — 2026-09-27 0.14.42 발행 준비 (오너 체크리스트 ⓑ) ──
    # 종전 ⑥ 은 SUMS 에 **배포 4종**만 등재를 요구했다(`for f in four`). 그래서 SUMS 에서
    # `cys_<V>_x64-setup.exe.sig`·업데이터 tar.gz·latest.json·팩 3종 같은 나머지 9종이 통째로
    # 빠져도(= 서버에 올리지도 SUMS 에 싣지도 않아도) '신버전 ≥4 · 구버전 0 · 등재된 것은 전부 해시
    # 일치' 로 PASS 였다 — 'SUMS 신버전 **전 자산** 갱신·누락 0' 의 '전 자산' 이 기계로 재지지 않았다.
    full = sorted(expected_sums_names(V))
    ok("⑥ⓐ 기준 목록은 13종(release-postprocess 관례와 같다)", len(full) == 13, "%d종" % len(full))
    v, d = sums_coverage_verdict(["%s  %s" % ("0" * 64, n) for n in full], V)
    ok("⑥ⓑ 13종 전부 등재면 통과", v, d)
    for drop in ("cys_%s_x64-setup.exe.sig" % V, "cys_aarch64.app.tar.gz", "latest.json",
                 "pack-manifest.json.minisig"):
        v, d = sums_coverage_verdict(["%s  %s" % ("0" * 64, n) for n in full if n != drop], V)
        ok("⑥ⓒ ★%s 하나만 빠진 SUMS 는 실패(종전 판정 PASS)" % drop, not v and drop in d, d)
    v, d = sums_coverage_verdict(["%s  %s" % ("0" * 64, n) for n in full]
                                 + ["%s  cys_%s_x64.dmg" % ("0" * 64, OLD)], V)
    ok("⑥ⓓ 구버전 줄이 섞이면 실패", not v, d)
    v, d = sums_coverage_verdict([], V)
    ok("⑥ⓔ 빈 SUMS 는 통과가 아니라 실패", not v, d)
    v, d = sums_coverage_verdict(["%s  %s" % ("0" * 64, n.replace(V, OLD)) for n in full], V)
    ok("⑥ⓕ 버전 붙은 자산이 전부 구버전이면 실패", not v, d)
    # 정본 대조 — 발행 전 관문(scripts/release-verify.py)의 기대 집합과 **같은 13종**인지 기계로 본다.
    #   두 목록이 갈리면 '발행 전엔 통과 · 홈페이지 검증은 다른 기준' 이 된다(한쪽만 고치는 드리프트 차단).
    rv = _load_release_verify()
    if rv is None:
        print("SKIP ⑥ⓖ scripts/release-verify.py 부재(체크아웃 밖 실행) — 정본 대조를 재지 않았다")
    else:
        upd = set(a.format(v=V) for a in rv.UPDATER_PLATFORMS.values())
        canon = set(a.format(v=V) for a in rv.REQUIRED_ASSETS) | upd | set(a + ".sig" for a in upd)
        ok("⑥ⓖ 기준 목록 = release-verify.py 정본(REQUIRED_ASSETS ∪ 업데이터 자산 ∪ 그 .sig)",
           canon == set(full), "차집합 %s / %s" % (sorted(canon - set(full)), sorted(set(full) - canon)))

    # ── 인자 계약: 구버전 생략은 파생, 면제는 명시 --no-prev 로만 ──
    # 종전엔 구버전을 빼먹으면 ① 을 조용히 빼고 분모 8→7 로 "7/7 PASS" 를 냈다 — 오너 문서의 합격
    # 문구("7/7 PASS")와 정확히 일치해 **빼먹은 실행이 합격으로 읽혔다**(홈페이지 옛 링크 잔존 사고를 놓침).
    # 여기서는 main() 을 실제로 부르되 네트워크 함수를 **트립와이어**로 바꿔, 인자 오류가 수신 **전에**
    # exit 2 로 끝나는지 잰다(트립와이어가 울리면 = 인자 검사 없이 원격으로 나갔다 = 실패).
    g = globals()
    saved = {k: g[k] for k in ("get", "get_json", "clen", "code")}
    calls = []

    def _trip(*a, **k):
        calls.append(a[:1])
        raise RuntimeError("tripwire: 인자 검사 전에 원격 수신을 시도했다")
    try:
        for k in saved:
            g[k] = _trip
        for label, argv, want in (
                ("⑨ⓐ 신버전 부재는 수신 전 exit 2", ["x"], 2),
                ("⑨ⓑ 구버전 + --no-prev 동시 지정은 모순 — 수신 전 exit 2", ["x", V, OLD, "--no-prev"], 2),
                ("⑨ⓒ 모르는 플래그는 수신 전 exit 2", ["x", V, OLD, "--bogus"], 2),
                ("⑨ⓓ 위치 인자 3개 이상은 수신 전 exit 2", ["x", V, OLD, "1.2.3"], 2)):
            del calls[:]
            try:
                rc = main(argv)
            except RuntimeError as e:
                rc = "원격 수신 시도(%s)" % e
            ok(label, rc == want and not calls, "rc=%r · 수신 시도 %d회" % (rc, len(calls)))
        # 양성 대조 — 정상 인자(구버전 명시 · --no-prev 명시)는 인자 검사를 **통과**해 수신 단계로 간다.
        for label, argv in (("⑨ⓐ 구버전 생략은 파생 수신 단계로 진행", ["x", V]),
                            ("⑨ⓔ 구버전 명시는 수신 단계로 진행", ["x", V, OLD]),
                            ("⑨ⓕ --no-prev 명시는 수신 단계로 진행", ["x", V, "--no-prev"])):
            del calls[:]
            try:
                rc = main(argv)
            except RuntimeError:
                rc = "tripwire"
            ok(label, rc == "tripwire" and len(calls) == 1, "rc=%r · 수신 시도 %d회" % (rc, len(calls)))
    finally:
        g.update(saved)

    ok("P9 H-02/H-03 offline contract suite", p9_self_test())

    total = tally["pass"] + tally["fail"]
    print("\n=== self-test %d/%d PASS (실패 %d건) ===" % (tally["pass"], total, tally["fail"]))
    return 0 if tally["fail"] == 0 else 1


# ---- H-04-R: the exact-page axis (design round/_evidence/0.14.56-P9/h04r-r3/H04R-DESIGN-r3.md s5.3) ----------------
PAGE_PROFILES = None          # None = download_page_check.PROFILES; only this file's own self-test replaces it
PAGE_URLS = (("index.html", "/"), ("downloads/index.html", "/downloads/"))
PAGE_CODED_LIMIT = 1024 * 1024
PAGE_DECODED_LIMIT = 1024 * 1024


class PageResponseError(ValueError):
    """Axis 2 could not measure the representation at the requested URL."""


def _page_content_encoding(headers, body_size):
    # Ignore interim blocks and trailers. The final status block must be complete.
    blocks = re.split(rb"\r?\n\r?\n", headers)
    final = next((block for block in reversed(blocks[:-1]) if block.startswith(b"HTTP/")), b"")
    lines = final.splitlines()
    if not lines or not re.fullmatch(rb"HTTP/\d+(?:\.\d+)? 200(?:[ \t].*)?", lines[0]):
        raise PageResponseError("missing or invalid final HTTP 200 headers")

    fields = {}
    relevant = (b"content-encoding", b"transfer-encoding", b"content-length")
    for line in lines[1:]:
        name, separator, value = line.partition(b":")
        if not separator or not re.fullmatch(rb"[!#$%&'*+\-.^_\x60|~0-9A-Za-z]+", name):
            raise PageResponseError("invalid HTTP header")
        name = name.lower()
        if name in relevant:
            if name in fields:
                raise PageResponseError(f"ambiguous {name.decode('ascii').title()}")
            fields[name] = value.strip(b" \t").lower()

    transfer = fields.get(b"transfer-encoding")
    length = fields.get(b"content-length")
    if transfer is not None and length is not None:
        raise PageResponseError("ambiguous HTTP framing")
    if transfer not in (None, b"chunked"):
        raise PageResponseError("unsupported Transfer-Encoding")
    if length is not None:
        if not length.isdigit() or length.lstrip(b"0") != str(body_size).encode().lstrip(b"0"):
            raise PageResponseError("HTTP body length does not match Content-Length")

    coding = fields.get(b"content-encoding", b"identity")
    if coding not in (b"identity", b"gzip"):
        raise PageResponseError("unsupported Content-Encoding")
    return coding


def _decode_page_gzip(body):
    if not body:
        raise PageResponseError("incomplete gzip stream")
    data = memoryview(body)
    decoded = bytearray()
    offset = 0
    while offset < len(data):
        member = zlib.decompressobj(16 + zlib.MAX_WBITS)
        while not member.eof:
            if offset == len(data):
                raise PageResponseError("incomplete gzip stream")
            chunk = data[offset:offset + 16384]
            try:
                remaining = PAGE_DECODED_LIMIT - len(decoded)
                decoded.extend(member.decompress(chunk, remaining + 1))
            except zlib.error as exc:
                raise PageResponseError("invalid gzip member") from exc
            if len(decoded) > PAGE_DECODED_LIMIT or member.unconsumed_tail:
                raise PageResponseError("decoded size limit exceeded")
            # At EOF zlib checked CRC32 and ISIZE. Any unused bytes start a new member.
            offset += len(chunk) - len(member.unused_data)
    return bytes(decoded)


def get_bytes(url):
    """Return decoded representation bytes only after HTTP and coding checks."""
    try:
        with TemporaryDirectory(prefix="cys-release-page-") as work:
            headers = Path(work) / "headers"
            body = Path(work) / "body"
            r = subprocess.run(
                ["curl", "--disable", "-s", "-A", UA, "--max-time", "120",
                 "--header", "Accept-Encoding: gzip, identity", "--suppress-connect-headers",
                 "--max-filesize", str(PAGE_CODED_LIMIT), "--dump-header", str(headers),
                 "--output", str(body), "--write-out", "%{http_code}", url],
                capture_output=True,
            )
            if r.returncode == 63:
                raise PageResponseError("coded size limit exceeded")
            if r.returncode:
                raise PageResponseError(f"HTTP transfer failed (curl {r.returncode})")
            if r.stdout != b"200":
                status = r.stdout.decode("ascii", "replace") if r.stdout.isdigit() else "unknown"
                raise PageResponseError(f"HTTP {status}")
            with body.open("rb") as f:
                wire = f.read(PAGE_CODED_LIMIT + 1)
            if len(wire) > PAGE_CODED_LIMIT:
                raise PageResponseError("coded size limit exceeded")
            coding = _page_content_encoding(headers.read_bytes(), len(wire))
    except OSError as exc:
        raise PageResponseError(f"HTTP capture unavailable ({exc.strerror})") from exc
    return _decode_page_gzip(wire) if coding == b"gzip" else wire


def skeleton_dir_arg(argv):
    args = list(argv[1:])
    i = args.index("--skeleton-dir") if "--skeleton-dir" in args else -1
    return args[i + 1] if 0 <= i < len(args) - 1 else None


def _page_check():
    import importlib.util
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "download_page_check.py")
    spec = importlib.util.spec_from_file_location("download_page_check", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def pages_verdict(ver, skeleton_dir):
    """-> (ok, detail) for index.html and downloads/index.html. Unmeasured (no folder, unreadable skeleton, a skeleton whose
    sha256 differs from its pin, an empty page, a missing Content-Length) is never a pass."""
    if not skeleton_dir:
        return False, "--skeleton-dir 미지정 — 검토된 골격 없이는 잴 수 없다(측정 불능)"
    try:
        dpc = _page_check()
        profiles = PAGE_PROFILES or dpc.PROFILES
        bad = []
        for rel, path in PAGE_URLS:
            prof = profiles[rel]
            try:
                with open(os.path.join(skeleton_dir, prof.skeleton_name), "rb") as f:
                    tpl = f.read()
            except OSError as e:
                bad.append("%s: 골격 판독 불가(%s)" % (rel, e))
                continue
            if dpc.sha256(tpl) != prof.skeleton_sha256:
                bad.append("%s SKELETON-PIN: %s sha256 %s != 핀 %s" % (rel, prof.skeleton_name, dpc.sha256(tpl),
                                                                   prof.skeleton_sha256))
                continue
            def read_response(request):
                try:
                    return get_bytes(SITE + request)
                except PageResponseError as exc:
                    bad.append(f"{rel}: 측정 불능 ({request}): {exc}")
                    return None

            page = read_response(path)
            if page is None:
                continue
            if not page:
                bad.append("%s: 빈 응답" % rel)
                continue
            sizes = dict(("cys_%s%s" % (ver, s), clen("%s/downloads/cys_%s%s" % (SITE, ver, s)))
                         for s in prof.size_suffixes)
            if any(v is None for v in sizes.values()):
                bad.append("%s: 자산 Content-Length 없음 %s(측정 불능)" % (rel, sorted(k for k, v in sizes.items() if v is None)))
                continue

            def fetch(name):
                return read_response(name[1:]) if dpc.NAME_RE.match(name) else None

            def fetch_versioned(request):
                return read_response("/" + request)

            adv = dpc.make_advisory(prof, tpl, ver, sizes, fetch, fetch_versioned=fetch_versioned)
            bad += ["%s %s: %s" % (rel, c, d[:300]) for c, d in dpc.check_publish(page, tpl, prof, ver, sizes, fetch, adv)]
        return not bad, "; ".join(bad) if bad else "2종 일치(바이트 단위)"
    except Exception as e:                                # the axis never passes on a crash
        return False, "페이지 검사 중단: %s: %s" % (type(e).__name__, e)


def parse_args(argv):
    """argv → (ver, prev, no_prev) 또는 문자열(인자 오류 사유). 순수함수 — 원격 무접촉."""
    args = list(argv[1:])
    if "--skeleton-dir" in args:                       # H-04-R: the one flag that takes a value
        i = args.index("--skeleton-dir")
        if i + 1 >= len(args) or args[i + 1].startswith("--") or args.count("--skeleton-dir") > 1:
            return "--skeleton-dir 는 폴더 경로 하나를 받는다"
        del args[i:i + 2]
    flags = [a for a in args if a.startswith("--")]
    pos = [a for a in args if not a.startswith("--")]
    unknown = [f for f in flags if f != "--no-prev"]
    if unknown:
        return "모르는 플래그: %s" % " ".join(unknown)
    no_prev = "--no-prev" in flags
    if not pos:
        return "신버전 인자가 없다"
    if len(pos) > 2:
        return "위치 인자는 <신버전> <구버전> 둘까지다(받은 것: %s)" % " ".join(pos)
    ver = pos[0]
    prev = pos[1] if len(pos) > 1 else None
    if prev and no_prev:
        return "구버전(%s)과 --no-prev 를 함께 줬다 — 모순이다(둘 중 하나만)" % prev
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", ver):
        return "신버전은 숫자 세 자리 버전이어야 한다: %s" % ver
    return ver, prev, no_prev


def main(argv):
    results.clear()
    if "--self-test" in argv[1:]:
        return self_test()
    parsed = parse_args(argv)
    if isinstance(parsed, str):
        print("✗ 인자 오류(원격 무접촉 · exit 2): %s\n" % parsed, file=sys.stderr)
        doc = __doc__.strip()
        print(doc[doc.find("사용:"):] if "사용:" in doc else doc, file=sys.stderr)
        return 2
    ver, prev, no_prev = parsed
    four = ["cys_%s_aarch64.dmg" % ver, "cys_%s_x64.dmg" % ver,
            "cys_%s_x64-setup.exe" % ver, "cys_%s_x64-setup.zip" % ver]

    main_html = get(SITE + "/")
    if not main_html:
        check("메인 페이지 수신", False, "빈 응답")
        return 1

    # ① always measures the derived predecessor; an explicit argument cannot substitute its own baseline.
    if no_prev:
        print("SKIP ① 구버전 미지정(--no-prev 명시) — 구버전 문자열 잔존은 이 실행에서 재지 않았다")
    else:
        state, derived, reason = fetch_prev(ver)
        if state != "derived":
            check("① 전임 공개판 파생", False, "%s: %s; 전임이 정말 없으면 --no-prev 명시" % (state, reason))
        else:
            if prev is not None and prev != derived:
                check("①ⓑ 기준값 정합", False, "인자 %s ≠ 파생 %s — 이 실행은 정본이 아니다" % (prev, derived))
            n = main_html.count(derived)
            check("① 구버전 문자열 0 (%s)" % derived, n == 0, "발견 %d개 · %s" % (n, reason))

    # ② (H-04-R) 페이지 2종 = 검토된 골격 + 이번 값. 종전 ②(신버전 문자열 9개)는 이 축의 한 결과다: 골격의 VER 칸이
    #   index 9 · downloads 12 이고 그 밖의 바이트는 전부 고정이다. 골격은 저장소 밖(--skeleton-dir)에 있고 핀은
    #   download_page_check.PROFILES 하나다(D-3). 골격이 없거나·못 읽거나·핀과 다르면 측정 불능 = FAIL.
    ok2, detail2 = pages_verdict(ver, skeleton_dir_arg(argv))
    check("② 페이지 2종 = 검토된 골격 + 이번 값 (index.html · downloads/index.html)", ok2, detail2)

    # ③ 용량 4토큰
    bad = []
    for f in four:
        L = clen("%s/downloads/%s" % (SITE, f))
        if L is None:
            bad.append("%s: 자산 부재" % f)
            continue
        tok = "%dMB" % (L // 1024 // 1024)
        if tok not in main_html:
            bad.append("%s: 표기 %s 없음(실제 %d B)" % (f, tok, L))
    check("③ 용량 4토큰 실자산 대조", not bad, "; ".join(bad) if bad else "4종 일치")

    # ④ 링크 4종 200 (정적 href + JS setAttribute 양쪽)
    urls = set(re.findall(r'href="([^"]*(?:dmg|setup\.exe|setup\.zip))"', main_html))
    urls |= set(re.findall(r"""setAttribute\(\s*['"]href['"]\s*,\s*['"]([^'"]*(?:dmg|setup\.exe|setup\.zip))['"]""", main_html))
    full = sorted((u if u.startswith("http") else SITE + u.lstrip(".")) for u in urls)
    codes = {u: code(u) for u in full}
    bad = [u for u, c in codes.items() if c != "200"]
    check("④ 다운로드 링크 4종 HEAD 200", len(full) == 4 and not bad,
          "링크 %d개 · 비200 %s" % (len(full), bad or "없음"))

    # ⑤ Defender 안내 섹션 잔존 — 다운로드 페이지의 섹션 마커가 정본 (오너 지시 ⓐ·ⓒ)
    #
    # ★왜 루트(`/`)가 아니라 다운로드 페이지(`/downloads/`)인가 — 오너 체크리스트 정본 문언:
    #   「ⓐ**다운로드 페이지** Defender 안내 섹션 잔존 grep 확인 ⓑSHA256SUMS 전 자산 갱신·누락 0
    #    ⓒ**원격 검증(verify-release-remote)에 안내 섹션 출현 포함**」
    #   ★출처(리포 내 정본): docs/RELEASE.md 의 발행 후 검증 ⑤ 항목. 종전 이 인용은 저장소
    #     어디에도 원문이 없어 주석만 읽는 사람이 출처에 도달할 수 없었다(적대적 리뷰 지적).
    #     2026-08-18 에 RELEASE.md ⑤ 를 이 구현에 맞춰 갱신하면서 그 문언을 문서에 심었다.
    #   안내 섹션의 실체는 /downloads/ 의 <section data-cys-release-marker="…-v2"> 이고,
    #   루트에는 밴드 카피의 낱말만 흩어져 있다(실측: 루트 마커 0건 · 다운로드 1건).
    #   구 구현은 루트만 봤으므로 ⓐ 가 지목한 페이지를 **한 번도 받지 않았다** = ⓒ 미구현.
    #
    # ★왜 낱말 grep 이 아니라 마커인가 — 낱말 grep 은 섹션이 통째로 사라져도 페이지 다른 곳에
    #   'Defender' 한 낱말만 남아 있으면 통과한다(무증상 통과). 마커는 섹션 그 자체의 지문이라
    #   섹션이 빠지면 즉시 0이 된다. 개수까지 단언해 중복 삽입(마커 2건)도 잡는다.
    #
    # ★낱말 grep 은 제거하지 않고 **보조 축으로 AND** 한다 — 회귀 감시 축이 줄면 안 되므로
    #   (a) 다운로드 낱말 ≥1: 마커 <section> 껍데기만 남고 본문 카피가 비는 사고 차단
    #   (b) 루트   낱말 ≥1: 기존 감시 축(버전 범프 일괄 치환이 밴드 카피를 통째로 갈아끼워
    #                        루트 안내가 조용히 사라지는 사고 — RELEASE.md ⑤) 그대로 보존
    #
    # ★2026-08-18 교정 — (a) 는 **항진명제였다**(적대적 리뷰 지적 · 실측 반증됨).
    #   마커 문자열 `data-cys-release-marker="windows-defender-guidance-v2"` 안에 'defender'
    #   가 들어 있어, GUIDANCE_WORDS 가 마커 자신에게 걸렸다. 즉 mk==1 인 한 dlw>=1 이
    #   **구조적으로 보장**돼 (a) 는 절대 실패할 수 없었다 — 주석이 막는다고 쓴 바로 그 사고
    #   (마커 껍데기만 남고 본문 카피가 빈 <section>)가 그대로 통과했다.
    #   고침: 낱말을 세기 **전에** 마커 속성을 전부 지운다. 그러면 낱말은 오직 **본문 카피**에서만
    #   나온다. 라이브 실측(2026-08-18 · 읽기 전용 GET): /downloads/ 낱말 원본 5 → 마커 제거 후
    #   **4**(전부 본문 'Defender'), 마커 1건 — 즉 이 교정으로 현행 페이지 판정은 안 바뀌고
    #   (여전히 PASS) 항진명제만 사라진다. 루트(`/`)는 마커가 0건이라(실측) 제거 전후 8로 동일하다.
    dl_html = get(SITE + "/downloads/")
    if not dl_html:
        check("⑤ Defender 안내 섹션 마커 (다운로드 페이지)", False, "/downloads/ 빈 응답")
    else:
        mk = dl_html.count(DEFENDER_MARKER)
        # 마커 속성을 지운 **본문**에서만 낱말을 센다(항진명제 차단).
        dlw = len(re.findall(GUIDANCE_WORDS, MARKER_ATTR_RE.sub("", dl_html)))
        rootw = len(re.findall(GUIDANCE_WORDS, MARKER_ATTR_RE.sub("", main_html)))
        ok5 = mk == DEFENDER_MARKER_EXPECT and dlw >= 1 and rootw >= 1
        check("⑤ Defender 안내 섹션 마커 (다운로드 페이지)", ok5,
              "마커 %d(기대 %d) · 다운로드 본문 낱말 %d(보조·마커 제외) · 루트 낱말 %d(보조)"
              % (mk, DEFENDER_MARKER_EXPECT, dlw, rootw))

    # ⑥ SHA256SUMS.txt
    sums = get("%s/downloads/SHA256SUMS.txt" % SITE)
    lines = [l for l in sums.splitlines() if l.strip()]
    # ★기준 13종 전부 등재(누락 0)·구버전 0·형식 이상 0 — sums_coverage_verdict(self-test ⑥ⓐ~ⓖ 로 고정).
    ok6, detail = sums_coverage_verdict(lines, ver)
    # 실자산 바이트 해시 대조 — 표기만 갱신되고 바이트가 구버전인 사고 차단
    if ok6:
        want = {}
        for l in lines:
            p = l.split()
            if len(p) == 2:
                want[p[1]] = p[0]
        mismatch = []
        # ★2026-09-04 R2 ④: 대조 대상을 배포 4종에서 **SUMS 전 항목**으로 넓혔다. 종전에는
        #   무버전 자산(app.tar.gz·pack.tar.gz·latest.json 등)이 SUMS 에 등재돼 있어도 바이트를
        #   한 번도 확인하지 않아, 'SUMS 는 갱신했는데 자산은 구버전' 사고를 그쪽에서 놓쳤다.
        #   비용: 자산 전체를 받으므로 회선 사용이 늘어난다(실측 4종 832MB → 전 항목 약 1.2GB).
        #   릴리스당 1회 도는 게이트라 이 비용을 받는다 — 놓치는 것이 더 비싸다.
        for f in sorted(want):
            blob = subprocess.run(["curl", "-s", "-A", UA, "--max-time", "600",
                                   "%s/downloads/%s" % (SITE, f)], capture_output=True).stdout
            if not blob:
                mismatch.append("%s 수신 실패" % f)
            elif hashlib.sha256(blob).hexdigest() != want[f]:
                mismatch.append("%s 해시 불일치" % f)
        for f in four:
            if f not in want:
                mismatch.append("%s 미등재" % f)
        ok6 = not mismatch
        detail += " · 실자산 대조 " + (", ".join(mismatch) if mismatch else "%d종 일치" % len(want))
    check("⑥ SHA256SUMS.txt 전수·실자산 대조", ok6, detail)

    # ⑦ 메인페이지 macOS(Safari) 안내 삭제 확인 (오너 지시 2026-08-24)
    # 이미 받아둔 main_html 을 재사용한다 — 추가 왕복 없음.
    ok7, detail7 = macnote_verdict(main_macnote_counts(main_html))
    check("⑦ 메인 macOS 안내 삭제 · 윈도우 안내 잔존", ok7, detail7)

    # ⑧ 무버전 자산 버전 결속 (2026-09-04 W-C R2 ④)
    latest = get_json("%s/downloads/latest.json" % SITE)
    manifest = get_json("%s/downloads/pack-manifest.json" % SITE)
    pack_ok = None
    if manifest and manifest.get("digest"):
        blob = subprocess.run(["curl", "-s", "-A", UA, "--max-time", "600",
                               "%s/downloads/pack.tar.gz" % SITE], capture_output=True).stdout
        pack_ok = bool(blob) and hashlib.sha256(blob).hexdigest() == manifest["digest"]
    ok8, detail8 = versionless_verdict(latest, manifest, pack_ok, ver)
    check("⑧ 무버전 자산 버전 결속(latest.json·팩 미러)", ok8, detail8)

    npass = sum(1 for r in results if r)
    # ★U4 C4 리뷰1 MINOR-3 수정(2026-09-23): --no-prev 요약은 "N/N PASS" 형태로 쓰지 않는다.
    #   오너 문서(저장소 밖)의 합격 문구가 정확히 "7/7 PASS" 라 --no-prev 실행(측정 7축)의 요약이
    #   우연히 그 문구와 접두가 일치했다 — 인자 오류 메시지가 "구버전이 정말 없으면 --no-prev 를
    #   명시하라"고 안내하므로, 이 플래그 한 개로 무플래그 생략(exit 2 로 막힌 그 경로)과 같은
    #   오독이 재현될 수 있었다. 정상(구버전 포함) 실행만 "N/N PASS" 를 쓴다.
    if no_prev:
        print("\n=== ①SKIP · %d축 통과(8축 중) — 정본 합격 8/8 아님 ===" % npass)
    else:
        print("\n=== %d/%d PASS ===" % (npass, len(results)))
    if npass != len(results):
        return 1
    return 3 if no_prev else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

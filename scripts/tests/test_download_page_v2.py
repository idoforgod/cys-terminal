#!/usr/bin/env python3
"""Row 30 controls. The optional byte replay requires the retained 0.15.5 captures.

Set CYS_SAVED_V2_EVIDENCE to the 0.15.5 evidence root for the replay. The captures
and reviewed skeletons stay outside the repository.
"""
from contextlib import contextmanager
import gzip
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import importlib.util
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory
from threading import Thread
import unittest
from unittest import mock
import zlib

SCRIPTS = Path(__file__).resolve().parents[1]
VERSION = "0.15.5"
KIT = Path("homepage-kit-0.15.5/kit")
SKELETONS = KIT / "skeletons/v2-live"
DEFENDER = b'data-cys-release-marker="windows-defender-guidance-v2"'
VERSIONED_HOME = "/js/home.js?v=2116e887"
LENGTHS = {
    "_aarch64.dmg": 305892726,
    "_x64.dmg": 317174964,
    "_x64-setup.exe": 160092245,
    "_x64-setup.zip": 160099446,
}
# The published captures and the reviewed AFTER skeletons are independent inputs.
SAVED = {
    "/": ("0155-release/publish-after-index-page.html",
          "13e7d48a7fab428681f29bd5e6422df3e0212ab459c52caf89febfda5fedc088"),
    "/downloads/": ("0155-d5/post-run-get-downloads.html",
                    "f1fa4c286af2303b5b83487e0bfe9abe690ea2037719aab7681ee451424fcdc6"),
    "/js/home.js": ("0155-release/publish-after-home.js",
                    "2116e8874e51b8fd9d483998a8eac817b3fb324156993a392621de3ff488757f"),
    "index.skeleton": (str(SKELETONS / "index.skeleton"),
                       "16f06149b4d48209c66caf816f89e510464edad56ef5a5b5414129c4fcbcb845"),
    "downloads-index.skeleton": (str(SKELETONS / "downloads-index.skeleton"),
                                 "b67998478e77b8d48dea47a1de1d3bfa0e48c1a818ae03355c024ee330f2084d"),
}


def load_script(directory, stem):
    spec = importlib.util.spec_from_file_location(stem, directory / (stem + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def saved_inputs(root):
    data = {}
    for key, (relpath, expected) in SAVED.items():
        contents = (root / relpath).read_bytes()
        measured = hashlib.sha256(contents).hexdigest()
        if measured != expected:
            raise AssertionError(f"saved v2 witness changed: {relpath}: {measured} != {expected}")
        data[key] = contents
    pages = {key: data[key] for key in ("/", "/downloads/", "/js/home.js")}
    # The stored JS body is the expected response in this offline replay.
    # Keep the two request keys independent so differing responses can be tested.
    pages[VERSIONED_HOME] = data["/js/home.js"]
    return root / SKELETONS, pages


def replay(verifier, skeletons, served):
    fetches = []
    lengths = {verifier.SITE + f"/downloads/cys_{VERSION}{suffix}": size for suffix, size in LENGTHS.items()}
    responses = {verifier.SITE + path: content for path, content in served.items()}

    def get(url):
        fetches.append(url)
        return responses.get(url) if url == verifier.SITE + VERSIONED_HOME else responses[url]

    with mock.patch.object(verifier, "get_bytes", side_effect=get), \
         mock.patch.object(verifier, "clen", side_effect=lengths.__getitem__), \
         mock.patch.object(verifier.subprocess, "run", side_effect=AssertionError("unexpected live transport")):
        ok, why = verifier.pages_verdict(VERSION, str(skeletons))
    return ok, why, fetches


def response(body, *, status=200, headers=(), length=None, chunked=False, interim=b""):
    fields = (("Connection", "close"),) + tuple(headers)
    if chunked:
        fields += (("Transfer-Encoding", "chunked"),)
        body = f"{len(body):X}\r\n".encode() + body + b"\r\n0\r\n\r\n"
    elif not any(name.lower() == "transfer-encoding" for name, _ in fields):
        fields += (("Content-Length", str(len(body) if length is None else length)),)
    text = f"HTTP/1.1 {status} fixture\r\n"
    text += "".join(f"{name}: {value}\r\n" for name, value in fields) + "\r\n"
    return interim + text.encode("ascii") + body


def coded(body, coding="gzip", **kwargs):
    return response(body, headers=(("Content-Encoding", coding),), **kwargs)


@contextmanager
def loopback(responses):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            pass

        def do_GET(self):
            requests.append((self.path, self.headers.get("Accept-Encoding")))
            try:
                self.wfile.write(responses.get(self.path, response(b"", status=404)))
            except (BrokenPipeError, ConnectionResetError):
                # curl may stop reading as soon as it sees an excessive length.
                self.close_connection = True

    with TemporaryDirectory() as curl_home, HTTPServer(("127.0.0.1", 0), Handler) as server:
        (Path(curl_home) / ".curlrc").write_text('location\nheader = "Accept-Encoding: fixture-curlrc"\n')
        with mock.patch.dict(os.environ, {"CURL_HOME": curl_home, "NO_PROXY": "127.0.0.1",
                                          "no_proxy": "127.0.0.1"}):
            thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.01})
            thread.start()
            try:
                yield f"http://127.0.0.1:{server.server_port}", requests
            finally:
                server.shutdown()
                thread.join()


class RealCurlRepresentation(unittest.TestCase):
    def test_accepts_complete_offered_responses_and_keeps_body_bytes(self):
        verifier = load_script(SCRIPTS, "verify-release-remote")
        body = b"/* loopback fixture */\n"
        gzip_bytes = gzip.compress(body)
        limit_body = b"a" * (1024 * 1024)
        positives = {
            "identity": (response(body), body),
            "explicit-identity": (coded(body, "identity"), body),
            "gzip": (coded(gzip_bytes, "GZip"), body),
            "chunked-gzip": (coded(gzip_bytes, chunked=True), body),
            "multi-member": (coded(gzip_bytes + gzip.compress(b"200")), body + b"200"),
            "coded-size-exact-limit": (response(limit_body), limit_body),
            "decoded-size-exact-limit": (coded(gzip.compress(limit_body)), limit_body),
            "interim-then-200": (
                response(body, interim=b"HTTP/1.1 103 Early Hints\r\nContent-Encoding: br\r\n\r\n"), body),
            "status-like-body-1": (response(b"line\n200"), b"line\n200"),
            "status-like-body-2": (response(b"line\n200\n"), b"line\n200\n"),
            "status-like-body-3": (response(b"line200"), b"line200"),
            "status-like-body-4": (response(b"line\n200\n404"), b"line\n200\n404"),
        }
        with loopback({"/" + label: wire for label, (wire, _) in positives.items()}) as (site, requests):
            for label, (_, expected) in positives.items():
                with self.subTest(case=label):
                    self.assertEqual(verifier.get_bytes(site + "/" + label), expected)
                    print(f"case {label}: accepted, exact bytes")
            self.assertEqual([path for path, _ in requests], ["/" + label for label in positives])

    def test_offers_only_the_supported_content_codings(self):
        verifier = load_script(SCRIPTS, "verify-release-remote")
        with loopback({"/": response(b"body")}) as (site, requests):
            self.assertEqual(verifier.get_bytes(site + "/"), b"body")
            self.assertEqual(requests, [("/", "gzip, identity")])
            print("case negotiation: only gzip and identity offered")

    def test_refuses_malformed_and_unoffered_representations(self):
        verifier = load_script(SCRIPTS, "verify-release-remote")
        body = b"/* loopback fixture */\n"
        wire = gzip.compress(body)
        raw_encoder = zlib.compressobj(wbits=-zlib.MAX_WBITS)
        raw_deflate = raw_encoder.compress(body) + raw_encoder.flush()
        limit = 1024 * 1024
        exact_limit_gzip = gzip.compress(b"a" * limit)
        cases = {
            "gzip-footer-short-1": (coded(wire[:-1]), "incomplete gzip"),
            "gzip-footer-short-4": (coded(wire[:-4]), "incomplete gzip"),
            "gzip-footer-short-8": (coded(wire[:-8]), "incomplete gzip"),
            "gzip-data-truncated": (coded(wire[:len(wire) // 2]), "incomplete gzip"),
            "gzip-empty": (coded(b""), "incomplete gzip"),
            "gzip-invalid": (coded(b"invalid gzip"), "invalid gzip"),
            "gzip-crc": (coded(wire[:-8] + bytes([wire[-8] ^ 1]) + wire[-7:]), "invalid gzip"),
            "gzip-isize": (coded(wire[:-1] + bytes([wire[-1] ^ 1])), "invalid gzip"),
            "gzip-trailing-garbage": (coded(wire + b"garbage"), "invalid gzip"),
            "gzip-second-footer-short": (coded(wire + wire[:-1]), "incomplete gzip"),
            "http-partial-gzip": (coded(wire, length=len(wire) + 1), "HTTP transfer failed"),
            "http-partial-identity": (response(body, length=len(body) + 1), "HTTP transfer failed"),
            "deflate-zlib": (coded(zlib.compress(body), "deflate"), "unsupported Content-Encoding"),
            "deflate-raw": (coded(raw_deflate, "deflate"), "unsupported Content-Encoding"),
            "br": (coded(b"\x0b\x00\x80x\x03", "br"), "unsupported Content-Encoding"),
            "zstd": (coded(bytes.fromhex("28b52ffd200109000078"), "zstd"), "unsupported Content-Encoding"),
            "unknown": (coded(body, "fictional"), "unsupported Content-Encoding"),
            "duplicate-coding": (response(wire, headers=(("Content-Encoding", "gzip"),
                                                        ("content-encoding", "gzip"))), "ambiguous Content-Encoding"),
            "stacked-coding": (coded(wire, "gzip, identity"), "unsupported Content-Encoding"),
            "empty-coding": (coded(wire, ""), "unsupported Content-Encoding"),
            "bare-transfer-gzip": (response(wire, headers=(("Transfer-Encoding", "gzip"),)),
                                   # curl 8.14.1 can reject this before header validation.
                                   r"^(?:unsupported Transfer-Encoding|HTTP transfer failed \(curl 61\))$"),
            "duplicate-length": (response(body, headers=(("Content-Length", str(len(body))),)),
                                 "ambiguous Content-Length"),
            "length-with-transfer-coding": (
                response(body, chunked=True, headers=(("Content-Length", str(len(body))),)),
                "ambiguous HTTP framing"),
            "coded-size-limit": (response(b"a" * (limit + 1)), "coded size limit"),
            "coded-size-limit-chunked": (response(b"a" * (limit + 1), chunked=True), "coded size limit"),
            "decoded-size-limit": (coded(gzip.compress(b"a" * (limit + 1))), "decoded size limit"),
            "decoded-size-limit-across-members": (coded(exact_limit_gzip + wire), "decoded size limit"),
            "redirect": (response(body, status=302, headers=(("Location", "/redirect-target"),)), "HTTP 302"),
            "http-404": (response(body, status=404), "HTTP 404"),
        }
        with loopback({"/" + label: wire for label, (wire, _) in cases.items()}) as (site, requests):
            for label, (_, reason) in cases.items():
                with self.subTest(case=label):
                    with TemporaryDirectory() as capture, mock.patch("tempfile.tempdir", capture):
                        with self.assertRaisesRegex(ValueError, reason):
                            verifier.get_bytes(site + "/" + label)
                        self.assertEqual(list(Path(capture).iterdir()), [], "partial HTTP capture left behind")
                    print(f"case {label}: refused ({reason})")
            self.assertNotIn("/redirect-target", [path for path, _ in requests])


class ScriptPathTests(unittest.TestCase):
    def test_accepts_v2_home_js_and_the_legacy_assets_directory(self):
        checker = load_script(SCRIPTS, "download_page_check")
        for name in ("./js/home.js", "./assets/main-e5a35f84.js"):
            with self.subTest(name=name):
                self.assertIsNotNone(checker.NAME_RE.fullmatch(name))
        for name in ("../js/home.js", "./js/../home.js", "./js/home.js?extra=1", "/js/home.js"):
            with self.subTest(name=name):
                self.assertIsNone(checker.NAME_RE.fullmatch(name))


class SyntheticV2Advisory(unittest.TestCase):
    def test_matching_token_checks_versioned_bytes(self):
        checker = load_script(SCRIPTS, "download_page_check")
        js = b"/* public-safe v2 response fixture */\n"
        digest = hashlib.sha256(js).hexdigest()
        request = "js/home.js?v=" + digest[:8]
        base = (SCRIPTS / "tests/fixtures/download_page/index-sanitized.skeleton").read_bytes()
        tpl, count = re.subn(rb'src="\./assets/main-e5a35f84\.js"',
                             b'src="' + request.encode() + b'"', base)
        self.assertEqual(count, 1)
        profile = checker.PROFILES["index.html"]._replace(
            skeleton_sha256=checker.sha256(tpl), js_pins={"./js/home.js": digest},
        )
        lengths = {f"cys_{VERSION}{suffix}": size for suffix, size in LENGTHS.items()}
        page = checker.render(tpl, VERSION, {suffix: checker.mib(size) for suffix, size in LENGTHS.items()})
        versioned = mock.Mock(return_value=js)
        advisory = checker.make_advisory(profile, tpl, VERSION, lengths,
                                         {"./js/home.js": js}.get, fetch_versioned=versioned)
        self.assertEqual(checker._advisory_codes(advisory, page), [])
        versioned.assert_called_once_with(request)
        versioned.reset_mock()
        versioned.return_value = b"/* divergent query response */"
        errors = checker._advisory_codes(advisory, page)
        self.assertEqual([code for code, _ in errors], ["ADVISORY-SCRIPT-SRC-UNPINNED"])
        versioned.assert_called_once_with(request)


@unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "retained 0.15.5 captures are opt-in")
class SavedV2Replay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.skeletons, cls.served = saved_inputs(Path(os.environ["CYS_SAVED_V2_EVIDENCE"]))

    def verify(self, changes=None, wires=None):
        served = dict(self.served)
        served.update(changes or {})
        verifier = load_script(SCRIPTS, "verify-release-remote")
        responses = {path: response(body) for path, body in served.items() if body is not None}
        responses.update(wires or {})
        with loopback(responses) as (site, requests):
            lengths = {site + f"/downloads/cys_{VERSION}{suffix}": size for suffix, size in LENGTHS.items()}
            with mock.patch.object(verifier, "SITE", site), \
                 mock.patch.object(verifier, "clen", side_effect=lengths.__getitem__):
                ok, why = verifier.pages_verdict(VERSION, str(self.skeletons))
        return ok, why, [path for path, _ in requests]

    def test_axis_two_accepts_both_saved_v2_pages_and_reads_the_pinned_script(self):
        ok, why, fetched = self.verify()
        self.assertTrue(ok, why)
        self.assertEqual(set(fetched), {"/", "/downloads/", "/js/home.js", VERSIONED_HOME})

    def test_axis_two_rejects_a_wrong_or_missing_versioned_script_with_a_good_bare_script(self):
        for payload, code in ((b"wrong cached JS", "ADVISORY-SCRIPT-SRC-UNPINNED"),
                              (None, "ADVISORY-SCRIPT-SRC-UNMEASURED")):
            with self.subTest(payload=payload):
                ok, why, fetched = self.verify({VERSIONED_HOME: payload})
                self.assertFalse(ok, why)
                self.assertIn(code, why)
                self.assertTrue(any(url.endswith(VERSIONED_HOME) for url in fetched))

    def test_axis_two_accepts_complete_gzip_at_each_reviewed_request(self):
        for path, body in self.served.items():
            with self.subTest(path=path):
                ok, why, fetched = self.verify(wires={path: coded(gzip.compress(body))})
                self.assertTrue(ok, why)
                self.assertIn(path, fetched)
                print(f"axis 2 complete gzip {path}: accepted")

    def test_axis_two_refuses_truncated_versioned_gzip_despite_good_bare_script(self):
        wire = gzip.compress(self.served[VERSIONED_HOME])
        for missing in (1, 4, 8):
            with self.subTest(missing=missing):
                ok, why, fetched = self.verify(wires={VERSIONED_HOME: coded(wire[:-missing])})
                self.assertFalse(ok, why)
                self.assertIn(VERSIONED_HOME, fetched)
                self.assertIn("/js/home.js", fetched)
                self.assertIn("ADVISORY-SCRIPT-SRC-UNMEASURED", why)
                self.assertIn("incomplete gzip", why)
                print(f"axis 2 gzip footer missing {missing}: refused as unmeasured")

    def test_axis_two_distinguishes_representation_refusal_from_empty_page(self):
        ok, why, _ = self.verify(wires={"/": coded(b"")})
        self.assertFalse(ok, why)
        self.assertIn("측정 불능", why)
        self.assertIn("incomplete gzip", why)
        self.assertNotIn("빈 응답", why)
        print("axis 2 empty coded HTML: refused as unmeasured")

    def test_axis_two_refuses_changed_decoded_bytes_at_the_versioned_url(self):
        changed = self.served[VERSIONED_HOME] + b"\n// fixture-only change\n"
        ok, why, fetched = self.verify(wires={VERSIONED_HOME: coded(gzip.compress(changed))})
        self.assertFalse(ok, why)
        self.assertIn(VERSIONED_HOME, fetched)
        self.assertIn("/js/home.js", fetched)
        self.assertIn("ADVISORY-SCRIPT-SRC-UNPINNED", why)
        print("axis 2 validly coded wrong versioned script: refused by pin")

    def test_axis_two_blocks_a_page_change_outside_the_slots(self):
        ok, why, _ = self.verify({"/": self.served["/"] + b"\n"})
        self.assertFalse(ok, why)
        self.assertIn("index.html PAGE-DIFF", why)

    def test_axis_two_blocks_a_changed_pinned_script(self):
        ok, why, _ = self.verify({"/js/home.js": self.served["/js/home.js"] + b"\n// fixture-only change\n"})
        self.assertFalse(ok, why)
        self.assertIn("index.html SCRIPT-SHA", why)

    def test_axis_two_blocks_defender_marker_removal(self):
        page = self.served["/downloads/"]
        self.assertEqual(page.count(DEFENDER), 1)
        ok, why, _ = self.verify({"/downloads/": page.replace(DEFENDER, b"")})
        self.assertFalse(ok, why)
        self.assertIn("downloads/index.html PAGE-DIFF", why)


@unittest.skipUnless(os.environ.get("CYS_SAVED_V2_EVIDENCE"), "retained 0.15.5 captures are opt-in")
class SavedV2Advisory(unittest.TestCase):
    """Exercise advisory refusals directly, independently of the earlier byte comparison."""

    @classmethod
    def setUpClass(cls):
        skeletons, served = saved_inputs(Path(os.environ["CYS_SAVED_V2_EVIDENCE"]))
        checker = load_script(SCRIPTS, "download_page_check")
        cls.page = served["/"]
        js = served["/js/home.js"]
        profile = checker.PROFILES["index.html"]._replace(js_pins={"./js/home.js": hashlib.sha256(js).hexdigest()})
        lengths = {f"cys_{VERSION}{suffix}": size for suffix, size in LENGTHS.items()}
        cls.checker = checker
        cls.advisory = staticmethod(checker.make_advisory(
            profile, (skeletons / profile.skeleton_name).read_bytes(), VERSION,
            lengths, {"./js/home.js": js}.get,
        ))

    def codes(self, page):
        return [code for code, _ in self.checker._advisory_codes(self.advisory, page)]

    def test_reviewed_script_and_guide_are_allowed_by_the_advisory(self):
        self.assertEqual(self.codes(self.page), [])

    def test_another_query_or_another_script_path_is_refused_by_the_advisory(self):
        source = b'js/home.js?v=2116e887'
        self.assertEqual(self.page.count(source), 1)
        for changed, expected in (
            (b'js/home.js?v=deadbeef', "ADVISORY-SCRIPT-SRC-UNPINNED"),
            (b'js/other.js?v=2116e887', "ADVISORY-SCRIPT-SRC-UNMEASURED"),
        ):
            with self.subTest(changed=changed):
                got = self.codes(self.page.replace(source, changed, 1))
                self.assertIn(expected, got)
                self.assertNotIn("ADVISORY-UNBOUND-DOWNLOAD-ELEMENT", got)

    def test_changed_or_second_styled_guide_is_refused_by_the_advisory(self):
        guides = re.findall(rb'<a\b[^>]*\bclass="dl-btn dl-btn--ext"[^>]*>.*?</a>', self.page, re.DOTALL)
        self.assertEqual(len(guides), 1)
        guide = guides[0]
        other_href = re.sub(rb'\bhref="[^"]+"', b'href="https://example.invalid/other-guide"', guide, count=1)
        extra_attribute = guide.replace(b'>', b' data-extra="fixture">', 1)
        for label, changed in (
            ("another href", other_href), ("extra attribute", extra_attribute), ("second guide", guide + guide),
        ):
            with self.subTest(label=label):
                got = self.codes(self.page.replace(guide, changed, 1))
                self.assertIn("ADVISORY-UNBOUND-DOWNLOAD-ELEMENT", got)
                self.assertNotIn("ADVISORY-SCRIPT-SRC-UNMEASURED", got)


def main(argv):
    if "--real-evidence" not in argv[1:]:
        return int(not unittest.main(argv=argv, exit=False).result.wasSuccessful())
    if argv[1:] != ["--real-evidence"]:
        print("--real-evidence runs the complete replay without test-selection flags.", file=sys.stderr)
        return 2
    if not os.environ.get("CYS_SAVED_V2_EVIDENCE"):
        print("Set CYS_SAVED_V2_EVIDENCE to the reviewed real capture directory.", file=sys.stderr)
        return 2
    suite = unittest.defaultTestLoader.loadTestsFromModule(sys.modules[__name__])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    print(f"real evidence: {result.testsRun - len(result.skipped)} executed, {len(result.skipped)} skipped")
    return 0 if result.wasSuccessful() and result.testsRun and not result.skipped else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))

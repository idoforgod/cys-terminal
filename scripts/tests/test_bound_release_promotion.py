"""Exercise release promotion over an injected transport with no network adapter."""
from copy import deepcopy
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest


MODULE = Path(__file__).resolve().parents[1] / "bound-release-promotion.py"
REPO = "/repos/example/fixture"
TAG = "v0.15.6"
TAG_REF = "refs/tags/" + TAG
COMMIT = "1" * 40
TAG_OBJECT = "2" * 40
TOOL = "3" * 40
FILES = {"SHA256SUMS.txt": b"synthetic approved manifest\n", "fixture.dmg": b"fixture artifact"}


def digest(blob):
    return sha256(blob).hexdigest()


class Transport:
    def __init__(self):
        self.release = {
            "id": 17, "tag_name": TAG, "draft": True, "prerelease": False,
            "name": "Reviewed title", "body": "Reviewed notes",
        }
        self.repo_id = 23
        self.ref = {"ref": TAG_REF, "object": {"type": "tag", "sha": TAG_OBJECT}}
        self.tag = {"sha": TAG_OBJECT, "object": {"type": "commit", "sha": COMMIT}}
        self.assets = {
            ident: {"id": ident, "name": name, "size": len(blob), "state": "uploaded",
                    "digest": "sha256:" + digest(blob)}
            for ident, (name, blob) in enumerate(FILES.items(), 70)
        }
        self.blobs = {ident: FILES[asset["name"]] for ident, asset in self.assets.items()}
        self.calls = []
        self.latest_id = 12
        self.patch_behavior = "success"
        self.block_page = False
        self.publish_change = None

    def request(self, method, path, *, body=None):
        self.calls.append((method, path, body))
        if method == "PATCH":
            assert path == REPO + "/releases/17", path
            assert (body, self.release["draft"]) == ({"tag_name": TAG, "draft": False, "make_latest": "true"}, True)
            if self.patch_behavior != "timeout_before_change":
                self.release["draft"] = False
                self.latest_id = 17
                if self.publish_change:
                    self.publish_change(self)
            if self.patch_behavior.startswith("timeout"):
                raise TimeoutError("fixture timeout")
            return deepcopy(self.release)
        if method != "GET":
            raise AssertionError((method, path))
        if path == REPO:
            return {"id": self.repo_id, "full_name": "example/fixture"}
        if path == REPO + "/git/ref/tags/" + TAG:
            return deepcopy(self.ref)
        if path == REPO + "/git/tags/" + TAG_OBJECT:
            return deepcopy(self.tag)
        if path == REPO + "/releases/latest":
            return {"id": self.latest_id}
        if path == REPO + "/releases/17":
            return deepcopy(self.release)
        if path.startswith(REPO + "/releases/17/assets?per_page=100&page="):
            if self.block_page:
                raise OSError("partial response")
            page = int(path.rsplit("=", 1)[1])
            assets = list(self.assets.values())
            return {
                "rows": deepcopy(assets[(page - 1) * 100:page * 100]),
                "next_page": page + 1 if len(assets) > page * 100 else None,
            }
        raise AssertionError(("unexpected path", path))

    def asset_chunks(self, path):
        self.calls.append(("DOWNLOAD", path, None))
        assert path.startswith(REPO + "/releases/assets/"), path
        blob = self.blobs[int(path.rsplit("/", 1)[1])]
        yield blob[:1]
        yield blob[1:]

    def writes(self):
        return [call for call in self.calls if call[0] == "PATCH"]


class PromotionTests(unittest.TestCase):
    def setUp(self):
        self.assertTrue(MODULE.is_file(), "no ID-bound promotion implementation")
        spec = importlib.util.spec_from_file_location("bound_release_promotion", MODULE)
        self.mod = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = self.mod
        spec.loader.exec_module(self.mod)
        self.api = Transport()
        self.approval = self.mod.Approval(
            repository="example/fixture", repository_id=23, release_id=17, tag=TAG,
            commit=COMMIT, manifest_sha256=digest(FILES["SHA256SUMS.txt"]), tool_commit=TOOL,
            make_latest=True, prerelease=False,
        )
        self.receipt = {
            "repository_id": 23, "release_id": 17, "tag": TAG, "commit": COMMIT,
            "manifest_sha256": self.approval.manifest_sha256, "tool_commit": TOOL,
            "host": "macos", "permission": "contents:read",
            "checks": ["aarch64-dmg-mounted", "aarch64-dmg-detached", "aarch64-sidecar",
                       "x64-dmg-mounted", "x64-dmg-detached", "x64-sidecar", "bundle-digests"],
        }
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.journal = Path(self.scratch.name)
        self.verifications = []

    def verify(self, version, bundle, body, *, expected_manifest_sha256):
        self.verifications.append((version, expected_manifest_sha256))
        self.assertEqual(body, "Reviewed notes")
        all_files = {path.name: path.read_bytes() for path in bundle.iterdir()}
        if all_files != FILES:
            raise ValueError("asset inventory does not match approved manifest")
        if digest(all_files["SHA256SUMS.txt"]) != expected_manifest_sha256:
            raise ValueError("manifest mismatch")

    def seal(self, receipt=None):
        return self.mod.seal_draft(
            self.api, self.approval, self.receipt if receipt is None else receipt,
            verifier=self.verify,
        )

    def publish(self, sealed, **options):
        params = {"owner_freeze": True, "cutover_checked": True}
        params.update(options)
        return self.mod.promote(
            self.api, self.approval, sealed, digest(sealed), self.journal, **params
        )

    def test_exact_id_one_patch_and_public_readback(self):
        sealed = self.seal()
        self.assertEqual(digest(sealed), digest(self.seal()))
        self.assertEqual(self.verifications, [("0.15.6", self.approval.manifest_sha256)] * 2)
        self.api.calls.clear()
        self.assertEqual(self.publish(sealed), "published")
        self.assertEqual(self.api.writes(), [
            ("PATCH", REPO + "/releases/17", {"tag_name": TAG, "draft": False, "make_latest": "true"})
        ])
        index = self.api.calls.index(self.api.writes()[0])
        self.assertEqual(self.api.calls[index - 1][0], "GET")
        self.assertIn(("GET", REPO + "/releases/17", None), self.api.calls[index + 1:])
        self.assertIn(("GET", REPO + "/releases/latest", None), self.api.calls[index + 1:])
        self.assertTrue(list(self.journal.glob("*intent*")))

    def test_generation_changes_refuse_zero_writes(self):
        cases = [
            ("repository_id", lambda api: setattr(api, "repo_id", 99)),
            ("release_id", lambda api: api.release.update(id=42)),
            ("tag", lambda api: api.release.update(tag_name="v0.15.7")),
            ("tag", lambda api: api.ref.clear()),
            ("commit", lambda api: api.tag["object"].update(sha="4" * 40)),
            ("title", lambda api: api.release.update(name="changed")),
            ("body", lambda api: api.release.update(body="changed")),
            ("prerelease", lambda api: api.release.update(prerelease=True)),
            ("draft", lambda api: api.release.update(draft=False)),
            ("assets", lambda api: api.assets[71].update(id=99)),
            ("assets", lambda api: api.assets[71].update(size=999)),
            ("assets", lambda api: api.assets[71].update(digest="sha256:" + "b" * 64)),
            ("assets", lambda api: api.assets.pop(71)),
            ("assets", lambda api: api.assets.update({99: {**api.assets[71], "id": 99, "name": "unknown.zip"}})),
            ("assets", lambda api: api.assets[71].update(state="starter")),
            ("assets", lambda api: api.assets[71].update(id=70)),
            ("assets", lambda api: api.assets[71].update(name="SHA256SUMS.txt")),
            ("assets", lambda api: setattr(api, "block_page", True)),
        ]
        for field, change in cases:
            with self.subTest(field=field, control=change.__code__.co_firstlineno):
                self.api = Transport()
                sealed = self.seal()
                change(self.api)
                with self.assertRaisesRegex(self.mod.Refusal, field):
                    self.publish(sealed)
                self.assertEqual(self.api.writes(), [])

    def test_missing_digest_is_measured_by_asset_id(self):
        self.api.assets[71]["digest"] = None
        sealed = self.seal()
        self.api.calls.clear()
        self.api.blobs[71] = b"x" * self.api.assets[71]["size"]
        with self.assertRaisesRegex(self.mod.Refusal, "assets"):
            self.publish(sealed)
        self.assertIn(("DOWNLOAD", REPO + "/releases/assets/71", None), self.api.calls)
        self.assertEqual(self.api.writes(), [])

    def test_short_pages_still_follow_the_explicit_continuation(self):
        request = self.api.request
        ordinary = request("GET", REPO + "/releases/17/assets?per_page=100&page=1")
        first, second = ordinary["rows"]

        def paged(method, path, *, body=None):
            if "/assets?" in path:
                self.api.calls.append((method, path, body))
                if path.endswith("&page=1"):
                    return {"rows": [first], "next_page": 2}
                if path.endswith("&page=2"):
                    return {"rows": [second], "next_page": None}
                raise AssertionError(path)
            return request(method, path, body=body)

        self.api.request = paged
        sealed = self.seal()
        self.api.calls.clear()
        self.assertEqual(self.publish(sealed), "published")
        self.assertEqual(len(self.api.writes()), 1)
        self.assertIn(("GET", REPO + "/releases/17/assets?per_page=100&page=2", None), self.api.calls)

    def test_missing_partial_or_skipped_pagination_cannot_authorize_patch(self):
        sealed = self.seal()
        request = self.api.request
        for bad_page in (
            {"rows": []},
            {"rows": [], "next_page": 2},
            {"rows": list(self.api.assets.values()), "next_page": 3},
            {"rows": list(self.api.assets.values()), "next_page": 2, "partial": True},
        ):
            with self.subTest(page=bad_page):
                def incomplete(method, path, *, body=None):
                    if "/assets?" in path:
                        return bad_page
                    return request(method, path, body=body)

                self.api.request = incomplete
                with self.assertRaisesRegex(self.mod.Refusal, "assets"):
                    self.publish(sealed)
                self.assertEqual(self.api.writes(), [])

    def test_an_unresolved_intent_blocks_a_later_release_in_the_same_repo(self):
        sealed = self.seal()
        (self.journal / "23-99.intent.json").write_text('{"repository_id":23,"release_id":99}')
        with self.assertRaisesRegex(self.mod.Refusal, "unresolved.*attempt"):
            self.publish(sealed)
        self.assertEqual(self.api.writes(), [])

    def test_wrong_receipt_manifest_tool_or_read_scope(self):
        for field, value in [
            ("manifest_sha256", "0" * 64), ("tool_commit", "9" * 40),
            ("release_id", 404), ("permission", "contents:write"),
            ("checks", ["x64-sidecar"]),
        ]:
            with self.subTest(field=field):
                receipt = deepcopy(self.receipt)
                receipt[field] = value
                with self.assertRaisesRegex(self.mod.Refusal, "receipt"):
                    self.seal(receipt)
                self.assertEqual(self.api.calls, [])
        with self.assertRaisesRegex(self.mod.Refusal, "receipt"):
            self.seal({})
        self.assertEqual(self.api.calls, [])

    def test_forged_seal_or_missing_approval_refuses_before_the_remote_read(self):
        sealed = self.seal()
        self.api.calls.clear()
        for options in ({"owner_freeze": False}, {"cutover_checked": False}):
            with self.assertRaises(self.mod.Refusal):
                self.publish(sealed, **options)
        with self.assertRaisesRegex(self.mod.Refusal, "seal"):
            self.mod.promote(self.api, self.approval, sealed, "0" * 64, self.journal,
                             owner_freeze=True, cutover_checked=True)
        self.assertEqual(self.api.calls, [])

    def test_timeout_with_unchanged_draft_is_unknown_and_cannot_retry(self):
        sealed = self.seal()
        self.api.patch_behavior = "timeout_before_change"
        self.assertEqual(self.publish(sealed), "unknown")
        with self.assertRaisesRegex(self.mod.Refusal, "attempt"):
            self.publish(sealed)
        self.assertEqual(len(self.api.writes()), 1)
        self.assertTrue(any("unknown" in path.read_text() for path in self.journal.iterdir()))

    def test_timeout_reconciles_only_the_bound_release(self):
        sealed = self.seal()
        self.api.patch_behavior = "timeout_after_change"
        self.assertEqual(self.publish(sealed), "published")
        self.assertEqual(len(self.api.writes()), 1)
        self.assertTrue(all("/releases/tags/" not in path for _, path, _ in self.api.calls))

    def test_acknowledgement_with_different_generation_or_latest_does_not_prove_public(self):
        for change in (
            lambda api: api.release.update(body="raced after compare"),
            lambda api: setattr(api, "latest_id", 503),
        ):
            with self.subTest(control=change.__code__.co_firstlineno), tempfile.TemporaryDirectory() as separate:
                self.api = Transport()
                self.journal = Path(separate)
                sealed = self.seal()
                self.api.publish_change = change
                self.assertEqual(self.publish(sealed), "unknown")
                self.assertEqual(len(self.api.writes()), 1)


if __name__ == "__main__":
    unittest.main()

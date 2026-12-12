"""Offline slice 3 tests for the approved peer, root fence and page handoff."""
import base64
import contextlib
import json
from pathlib import Path
import socket
import shutil
import struct
import subprocess
import unittest
from unittest import mock

import test_homepage_kit_receipt as receipts
from homepage_kit_fixture import sha


def ssh_string(value):
    return struct.pack(">I", len(value)) + value


def public_key(seed):
    return ssh_string(b"ssh-ed25519") + ssh_string(bytes([seed]) * 32)


class EnrolledPeer(unittest.TestCase):
    setUp = receipts.ReceiptAndRedaction.setUp
    approve = receipts.ReceiptAndRedaction.approve
    approval = receipts.ReceiptAndRedaction.approval
    argv = receipts.ReceiptAndRedaction.argv
    invoke = receipts.ReceiptAndRedaction.invoke
    publish_receipt_fixture = receipts.ReceiptAndRedaction.publish_receipt_fixture

    def known_host_line(self, key=None):
        key = public_key(5) if key is None else key
        return b"[fixture.invalid]:2200 ssh-ed25519 " + base64.b64encode(key) + b"\n"

    def make_binding(self, **changes):
        if not hasattr(self, "fixture_receipt"):
            _approved, self.fixture_receipt, self.receipt_path, _raw = self.publish_receipt_fixture()
        self.enrollment_path = self.root / "trusted-enrollment.json"
        self.known_hosts = self.root / "known_hosts"

        def root_pin(path):
            meta = path.stat()
            return {"path": str(path), "dev": meta.st_dev, "ino": meta.st_ino}

        enrollment = {
            "schema_version": 1, "site_id": "row33-fixture",
            "public_origin": "https://www.fixture.invalid",
            "host": "fixture.invalid", "account": "release", "port": 2200,
            "host_key_sha256": sha(public_key(5)),
            "docroot": root_pin(self.docroot), "workspace": root_pin(self.workspace),
        }
        enrollment.update(changes)
        raw = receipts.canonical(enrollment)
        self.enrollment_path.write_bytes(raw)
        self.enrollment_path.chmod(0o600)
        if not self.known_hosts.exists():
            self.known_hosts.write_bytes(self.known_host_line())
            self.known_hosts.chmod(0o600)
        target = sha(raw)
        approval = self.approve(self.approval(target_enrollment_sha256=target))
        scope = dict(self.fixture_receipt, release_input_sha256=approval["release-input-sha"],
                     target_enrollment_sha256=target)
        blob = receipts.canonical(scope)
        self.receipt_path.write_bytes(blob)
        self.args = self.kit.parser().parse_args(self.argv("apply", **approval, **{"receipt-sha": sha(blob)}))
        return enrollment

    @contextlib.contextmanager
    def connect_fixture(self, *, identity=None, mutate_roots=None):
        calls = []
        uploads = []
        self.calls = calls
        self.uploads = uploads
        transport_module = self.kit.load_tool(receipts.SCRIPTS / "homepage-kit" / "transport.py")

        @contextlib.contextmanager
        def connect(policy):
            calls.append(("connect", policy))
            expected = {"host": "fixture.invalid", "account": "release", "port": 2200,
                        "host_key_sha256": sha(public_key(5))}

            class SocketFixture:
                def identity(self):
                    calls.append(("peer",))
                    return expected if identity is None else identity

                @contextlib.contextmanager
                def hold_roots(self, enrollment):
                    calls.append(("roots",))
                    if mutate_roots is not None:
                        mutate_roots(enrollment)
                    with transport_module.hold_verified_roots(enrollment) as roots:
                        yield roots

                def upload_page(self, name, payload):
                    uploads.append((name, payload))

            yield SocketFixture()

        with mock.patch.object(socket, "socket", side_effect=AssertionError("attempted actual network")),              mock.patch.object(subprocess, "Popen", side_effect=AssertionError("spawned actual SSH")):
            yield connect

    def open_gate(self, connect):
        self.assertTrue(hasattr(self.kit, "open_enrolled_session"),
                        "the receipt-validating entry has no enrolled peer and root gate")
        return self.kit.open_enrolled_session(self.args, self.enrollment_path, self.known_hosts, connect)

    def test_enrollment_digest_is_checked_before_host_material_or_transport(self):
        valid = self.make_binding()
        self.enrollment_path.write_bytes(receipts.canonical(dict(valid, host="copy.invalid")))
        # If the check is correctly ordered, even a missing trust input
        # cannot hide the enrollment substitution.
        self.known_hosts.unlink()
        with self.connect_fixture() as connect, self.assertRaisesRegex(Exception, "^ENROLLMENT-DIGEST$"):
            with self.open_gate(connect):
                self.fail("changed enrollment admitted")
        self.assertEqual((self.calls, self.uploads), ([], []))

    def test_a_matching_digest_does_not_approve_malformed_enrollment(self):
        docroot_stat = self.docroot.stat()
        for changes in (
            {"port": True}, {"public_origin": "https://www.fixture.invalid/path"},
            {"host": "release@fixture.invalid"}, {"account": "release@another"},
            {"site_id": ""}, {"unknown": True},
            {"docroot": {"path": str(self.docroot / "nested/.."), "dev": 1, "ino": 2}},
            {"workspace": {"path": str(self.docroot / "overlap"), "dev": 1, "ino": 2}},
            {"workspace": {"path": str(self.workspace), "dev": docroot_stat.st_dev, "ino": docroot_stat.st_ino}},
        ):
            with self.subTest(changes=changes), self.connect_fixture() as connect:
                self.make_binding(**changes)
                with self.assertRaisesRegex(Exception, "^ENROLLMENT-SCHEMA$"):
                    with self.open_gate(connect):
                        self.fail("malformed enrollment admitted")
                self.assertEqual(self.calls, [])

    def test_private_known_hosts_must_match_literal_peer_and_exact_key(self):
        self.make_binding()
        approved = self.known_host_line()
        variants = (
            self.known_host_line(public_key(7)),
            approved.replace(b"[fixture.invalid]:2200", b"[fixture.invalid]:22"),
            approved.replace(b"[fixture.invalid]:2200", b"[wrong.invalid]:2200"),
            approved.replace(b"ssh-ed25519", b"ssh-rsa", 1),
            b"@cert-authority " + approved,
            approved + approved,
        )
        for data in variants:
            with self.subTest(data=data[:35]), self.connect_fixture() as connect:
                self.known_hosts.write_bytes(data)
                with self.assertRaisesRegex(Exception, "^KNOWN-HOSTS-PIN$"):
                    with self.open_gate(connect):
                        self.fail("unapproved host key admitted")
                self.assertEqual(self.calls, [])
        actual = self.root / "alternate-known-hosts"
        self.known_hosts.rename(actual)
        actual.write_bytes(approved)
        self.known_hosts.symlink_to(actual)
        with self.connect_fixture() as connect, self.assertRaisesRegex(Exception, "^KNOWN-HOSTS-INPUT$"):
            with self.open_gate(connect):
                self.fail("symlinked trust input admitted")
        self.assertEqual(self.calls, [])

    def test_revocation_cannot_be_discarded_when_selecting_the_known_host_line(self):
        self.make_binding()
        approved = self.known_host_line()
        revoked = b"@revoked * " + approved.split(b" ", 1)[1]
        self.known_hosts.write_bytes(approved + revoked)
        with self.connect_fixture() as connect, self.assertRaisesRegex(Exception, "^KNOWN-HOSTS-PIN$"):
            with self.open_gate(connect):
                self.fail("revoked key became the approved snapshot")
        self.assertEqual(self.calls, [])

    def test_enrollment_input_refuses_a_symlinked_parent(self):
        self.make_binding()
        alias = self.root / "trusted-alias"
        alias.symlink_to(self.root, target_is_directory=True)
        self.enrollment_path = alias / self.enrollment_path.name
        with self.connect_fixture() as connect, self.assertRaisesRegex(Exception, "^ENROLLMENT-INPUT$"):
            with self.open_gate(connect):
                self.fail("redirected enrollment parents admitted")
        self.assertEqual(self.calls, [])

    def test_receipt_mismatch_precedes_enrollment_and_peer_open(self):
        self.make_binding()
        self.receipt_path.write_bytes(self.receipt_path.read_bytes() + b"\n")
        self.enrollment_path.unlink()
        with self.connect_fixture() as connect, self.assertRaisesRegex(Exception, "^RECEIPT-DIGEST$"):
            with self.open_gate(connect):
                self.fail("changed receipt admitted")
        self.assertEqual(self.calls, [])

    def test_wrong_authenticated_account_or_host_key_cannot_open_roots(self):
        self.make_binding()
        identity = {"host": "fixture.invalid", "account": "release", "port": 2200,
                    "host_key_sha256": sha(public_key(5))}
        for mismatch in ({"account": "other"}, {"host_key_sha256": sha(public_key(7))},
                         {"port": 22}, {"host": "other.invalid"}):
            with self.subTest(mismatch=mismatch), self.connect_fixture(identity=dict(identity, **mismatch)) as connect:
                with self.assertRaisesRegex(Exception, "^PEER-IDENTITY$"):
                    with self.open_gate(connect):
                        self.fail("mismatched peer admitted")
                self.assertEqual([entry[0] for entry in self.calls], ["connect", "peer"])
                self.assertEqual(self.uploads, [])

    def test_resume_and_rollback_refuse_another_docroot_with_matching_bytes(self):
        self.make_binding()
        original = self.root / "original-docroot"
        self.docroot.rename(original)
        shutil.copytree(original, self.docroot)
        for mode in ("resume", "rollback"):
            self.args.mode = mode
            with self.subTest(mode=mode), self.connect_fixture() as connect:
                with self.assertRaisesRegex(Exception, "^ROOT-IDENTITY$"):
                    with self.open_gate(connect):
                        self.fail("a byte-identical copied root was admitted")
                self.assertEqual(self.uploads, [])

    def test_no_follow_refuses_symlink_root_even_when_target_identity_matches(self):
        self.make_binding()
        original = self.root / "original-workspace"
        self.workspace.rename(original)
        self.workspace.symlink_to(original, target_is_directory=True)
        with self.connect_fixture() as connect, self.assertRaisesRegex(Exception, "^ROOT-IDENTITY$"):
            with self.open_gate(connect):
                self.fail("symlink root admitted")
        self.assertEqual(self.uploads, [])

    def test_peer_cannot_write_back_a_different_enrollment_while_opening_roots(self):
        self.make_binding()
        different = self.root / "independent-docroot"
        shutil.copytree(self.docroot, different)

        def substitute(offered):
            meta = different.stat()
            offered["docroot"].update(path=str(different), dev=meta.st_dev, ino=meta.st_ino)

        with self.connect_fixture(mutate_roots=substitute) as connect, \
             self.assertRaisesRegex(Exception, "^ROOT-IDENTITY$"):
            with self.open_gate(connect):
                self.fail("mutating the offered roots changed the approved enrollment")
        self.assertEqual(self.uploads, [])

    def test_root_replacement_after_binding_prevents_page_handoff(self):
        self.make_binding()
        with self.connect_fixture() as connect, self.open_gate(connect) as bound:
            old = self.root / "renamed-docroot"
            self.docroot.rename(old)
            shutil.copytree(old, self.docroot)
            with self.assertRaisesRegex(Exception, "^ROOT-IDENTITY$"):
                bound.upload_pages()
        self.assertEqual(self.uploads, [])

    def test_second_cooperating_session_cannot_take_the_held_site_lock(self):
        self.make_binding()
        with self.connect_fixture() as connect, self.open_gate(connect):
            with self.assertRaisesRegex(Exception, "^ROOT-LOCK$"):
                with self.open_gate(connect):
                    self.fail("second session acquired the same site fence")
        with self.connect_fixture() as connect, self.open_gate(connect):
            self.assertEqual(self.uploads, [])

    def test_unexpected_page_file_is_not_uploaded(self):
        self.make_binding()
        pages = self.run_dir / "pages"
        extra = pages / "extra-fixture.html"
        extra.write_bytes(b"fixture only")
        with self.connect_fixture() as connect, self.open_gate(connect) as bound:
            bound.upload_pages()
        expected = ("downloads-index.html", "downloads-index.skeleton", "index.html", "index.skeleton")
        self.assertEqual(tuple(name for name, _ in self.uploads), expected)
        self.assertEqual(dict(self.uploads), {name: (pages / name).read_bytes() for name in expected})
        self.assertNotIn(extra.name, dict(self.uploads))
        policy = next(item[1] for item in self.calls if item[0] == "connect")
        self.assertEqual(policy.known_hosts, self.known_host_line())
        self.assertEqual((policy.host, policy.port, policy.account), ("fixture.invalid", 2200, "release"))
        for option in ("StrictHostKeyChecking=yes", "GlobalKnownHostsFile=none",
                       "UpdateHostKeys=no", "ProxyCommand=none", "ControlPath=none"):
            self.assertIn(option, policy.options)

    def test_command_arguments_carry_only_the_held_known_hosts_snapshot(self):
        self.make_binding()
        with self.connect_fixture() as connect, self.open_gate(connect):
            policy = self.calls[0][1]
            # Editing the input after approval cannot change the snapshot
            # presented to the actual SSH client.
            self.known_hosts.write_bytes(self.known_host_line(public_key(7)))
            with policy.command() as argv:
                (snapshot_option,) = (item for item in argv if item.startswith("UserKnownHostsFile="))
                snapshot = Path(snapshot_option.split("=", 1)[1])
                self.assertEqual(snapshot.read_bytes(), self.known_host_line())
                self.assertNotEqual(snapshot, self.known_hosts)
                self.assertEqual(snapshot.stat().st_mode & 0o077, 0)
                self.assertEqual(snapshot.parent.stat().st_mode & 0o077, 0)
                self.assertIn("GlobalKnownHostsFile=none", argv)
                self.assertEqual(tuple(argv[:4]), ("/usr/bin/ssh", "-F", "none", "-T"))
                self.assertEqual(tuple(argv[-6:]), ("-p", "2200", "-l", "release", "--", "fixture.invalid"))
            self.assertFalse(snapshot.exists())

    def test_a_changed_page_refuses_the_full_batch_before_any_upload(self):
        self.make_binding()
        (self.run_dir / "pages/index.html").write_bytes(b"unreviewed output")
        with self.connect_fixture() as connect, self.open_gate(connect) as bound:
            with self.assertRaisesRegex(Exception, "^PAGE-INPUT$"):
                bound.upload_pages()
        self.assertEqual(self.uploads, [])


if __name__ == "__main__":
    unittest.main()

"""Slice 4a local fault controls for the receipt-bound homepage forward path."""
import copy
import json
import os
from pathlib import Path
import unittest

import test_homepage_kit_peer as peer_fixture
from test_homepage_kit_receipt import canonical
from homepage_kit_fixture import sha


class Interrupted(RuntimeError):
    pass


def locator(root, path):
    return {"root": root, "path": path}


class BoundForward(unittest.TestCase):
    setUp = peer_fixture.EnrolledPeer.setUp
    approve = peer_fixture.EnrolledPeer.approve
    approval = peer_fixture.EnrolledPeer.approval
    argv = peer_fixture.EnrolledPeer.argv
    invoke = peer_fixture.EnrolledPeer.invoke
    publish_receipt_fixture = peer_fixture.EnrolledPeer.publish_receipt_fixture
    known_host_line = peer_fixture.EnrolledPeer.known_host_line
    make_binding = peer_fixture.EnrolledPeer.make_binding
    connect_fixture = peer_fixture.EnrolledPeer.connect_fixture
    open_gate = peer_fixture.EnrolledPeer.open_gate

    def prepare_forward(self):
        self.make_binding()
        record = json.loads(self.receipt_path.read_bytes())
        self.record = record
        paths = record["private_paths"]
        expected = []
        publication = []

        def op(phase, operation, destination, source=None, before=None, after=None):
            expected.append({
                "seq": len(expected) + 1, "phase": phase, "op": operation, "dst": destination,
                "src": source, "before_sha256": before, "after_sha256": after,
            })

        def setup(operation, role, name, source=None, after=None):
            op("setup", operation, locator(role, name), source, after=after)

        run = str(Path(paths["stage"]).parent)
        for role, name in (
            ("workspace", "runs"), ("workspace", run), ("workspace", paths["stage"]),
            ("stage", "downloads"), ("stage", "pages"), ("workspace", paths["backup"]),
            ("backup", "downloads"),
        ):
            setup("mkdir", role, name)
        setup("journal_append", "workspace", paths["journal"])
        setup("install_receipt", "stage", "run-receipt.json")
        for name, digest in sorted(record["assets"].items()):
            relative = "downloads/" + name
            setup("receive", "stage", relative, locator("package", relative), digest)
        for rel, flat in self.kit.switch.PAGES_ORDER:
            for name, digest in (
                (flat, record["pages"][rel]["want"]),
                (Path(flat).stem + ".skeleton", sha((self.run_dir / "pages" / (Path(flat).stem + ".skeleton")).read_bytes())),
            ):
                relative = "pages/" + name
                setup("receive", "stage", relative, locator("package", relative), digest)
        for name, digest in sorted(record["inputs"].items()):
            setup("receive", "stage", name, locator("package", name), digest)
        for name, digest in sorted(record["tools"].items()):
            setup("receive", "stage", name, locator("package", "tools/" + name), digest)
        for name, digest in sorted(record["before_assets"].items()):
            relative = "downloads/" + name
            setup("backup_copy", "backup", relative, locator("docroot", relative), digest)
        for relative in sorted(record["pages"]):
            setup("backup_copy", "backup", relative, locator("docroot", relative), record["pages"][relative]["pre"])
        setup("write_plan", "stage", "plan.json")
        plan_row = expected[-1]

        for item in self.kit.switch.forward_items("", {"new_ver": record["version"]}):
            dst = item["dst"]
            source = locator("stage", item["src"])
            if dst in record["pages"]:
                before, after = (record["pages"][dst][name] for name in ("pre", "want"))
            else:
                name = Path(dst).name
                before, after = record["before_assets"].get(name), record["assets"][name]
            operation = "link_unlink" if item["kind"] == "create" else "replace"
            op("forward", operation, locator("docroot", dst), source, before, after)
            publication.append(expected[-1])
        plan_row["after_sha256"] = sha(canonical({"ts": record["ts"], "operations": publication}))
        record["operations"] = expected
        self.publication = publication
        self.update_receipt()
        return record

    def update_receipt(self):
        raw = canonical(self.record)
        self.receipt_path.write_bytes(raw)
        self.args.receipt_sha = sha(raw)

    def snapshot(self):
        return {p.relative_to(self.docroot).as_posix(): sha(p.read_bytes())
                for p in self.docroot.rglob("*") if p.is_file()}

    def execute(self, mode, interrupt=None):
        self.args.mode = mode
        with self.connect_fixture() as connect, self.open_gate(connect) as bound:
            self.assertTrue(hasattr(bound, "forward"), "the enrolled kit has no guarded forward executor")
            return bound.forward(interrupt=interrupt)

    def stop_after(self, point, operation):
        def interrupt(event, sequence):
            if event == point and sequence == operation["seq"]:
                raise Interrupted(point)
        with self.assertRaises(Interrupted):
            self.execute("apply", interrupt=interrupt)

    def staged(self, name):
        return self.workspace / self.record["private_paths"]["stage"] / name

    def journal(self):
        return self.workspace / self.record["private_paths"]["journal"]

    def test_apply_and_resume_on_isolated_docroot(self):
        record = self.prepare_forward()
        result = self.execute("apply")
        self.assertEqual(result["moved"], len(self.publication))
        self.assertEqual(self.execute("resume")["moved"], 0)
        data = self.snapshot()
        for operation in self.publication:
            self.assertEqual(data[operation["dst"]["path"]], operation["after_sha256"])
        self.assertEqual(self.staged("run-receipt.json").read_bytes(), canonical(record))
        self.assertEqual(self.journal().stat().st_mode & 0o777, 0o600)
        backup = self.workspace / record["private_paths"]["backup"]
        for name, digest in record["before_assets"].items():
            self.assertEqual(sha((backup / "downloads" / name).read_bytes()), digest)

    def test_resume_finishes_only_the_proved_half_link(self):
        self.prepare_forward()
        first = self.publication[0]
        self.stop_after("after-link", first)
        source = self.staged(first["src"]["path"])
        destination = self.docroot / first["dst"]["path"]
        self.assertEqual(source.stat().st_ino, destination.stat().st_ino)
        self.assertEqual(source.stat().st_nlink, 2)
        self.assertEqual(self.execute("resume")["moved"], len(self.publication))
        self.assertFalse(source.exists())
        self.assertEqual(sha(destination.read_bytes()), first["after_sha256"])

    def test_resume_recognizes_atomic_replace_without_replaying_it(self):
        self.prepare_forward()
        selected = next(item for item in self.publication if item["op"] == "replace")
        self.stop_after("after-move", selected)
        destination = self.docroot / selected["dst"]["path"]
        published_identity = (destination.stat().st_dev, destination.stat().st_ino)
        self.assertFalse(self.staged(selected["src"]["path"]).exists())
        self.assertEqual(sha(destination.read_bytes()), selected["after_sha256"])
        self.execute("resume")
        self.assertEqual((destination.stat().st_dev, destination.stat().st_ino), published_identity)

    def test_staged_receipt_swap_refuses_before_journal_or_forward(self):
        self.prepare_forward()
        self.stop_after("after-intent", self.publication[0])
        receipt = self.staged("run-receipt.json")
        receipt.write_bytes(receipt.read_bytes() + b"\n")
        journal = self.journal().read_bytes()
        before = self.snapshot()
        with self.assertRaisesRegex(Exception, "^STAGED-RECEIPT$"):
            self.execute("resume")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)

    def test_aliased_or_replaced_journal_refuses_without_an_append(self):
        self.prepare_forward()
        self.stop_after("after-intent", self.publication[0])
        journal = self.journal()
        retained = journal.read_bytes()
        outside = self.root / "outside-journal"
        copied = self.root / "retained-real-journal"
        before = self.snapshot()
        os.link(journal, outside)
        with self.assertRaisesRegex(Exception, "^JOURNAL-IDENTITY$"):
            self.execute("resume")
        self.assertEqual(outside.read_bytes(), retained)
        outside.unlink()
        journal.rename(copied)
        journal.symlink_to(copied)
        with self.assertRaisesRegex(Exception, "^JOURNAL-IDENTITY$"):
            self.execute("resume")
        self.assertEqual(copied.read_bytes(), retained)
        journal.unlink()
        journal.write_bytes(retained)
        journal.chmod(0o600)
        with self.assertRaisesRegex(Exception, "^JOURNAL-IDENTITY$"):
            self.execute("resume")
        self.assertEqual(journal.read_bytes(), retained)
        self.assertEqual(self.snapshot(), before)

    def test_resume_checks_later_stage_bytes_before_advancing_the_prefix(self):
        self.prepare_forward()
        self.stop_after("after-intent", self.publication[0])
        later = self.publication[-1]
        self.staged(later["src"]["path"]).write_bytes(b"unapproved stage bytes")
        before = self.snapshot()
        journal = self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^FORWARD-STATE$"):
            self.execute("resume")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)

    def test_unlisted_private_write_refuses_before_workspace_changes(self):
        self.prepare_forward()
        unexpected = {
            "seq": len(self.record["operations"]) + 1, "phase": "setup", "op": "mkdir",
            "dst": locator("workspace", "unlisted"), "src": None,
            "before_sha256": None, "after_sha256": None,
        }
        self.record["operations"].append(unexpected)
        self.update_receipt()
        before = self.snapshot()
        with self.assertRaisesRegex(Exception, "^WRITE-CONTRACT$"):
            self.execute("apply")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_extra_same_version_file_blocks_publication_without_moving_it(self):
        self.prepare_forward()
        foreign = self.docroot / "downloads" / ("cys_" + self.record["version"] + "_foreign.zip")
        foreign.write_bytes(b"foreign, unapproved file")
        before = self.snapshot()
        with self.assertRaisesRegex(Exception, "^FORWARD-INVENTORY$"):
            self.execute("apply")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_before_call_parent_swap_cannot_redirect_a_forward_move(self):
        self.prepare_forward()
        parent = self.docroot / "downloads"
        previous = self.docroot / "saved-downloads"
        outside = self.root / "outside-target"
        outside.mkdir()
        before = self.snapshot()

        def interfere(event, sequence):
            if event == "after-intent" and sequence == self.publication[0]["seq"]:
                parent.rename(previous)
                parent.symlink_to(outside, target_is_directory=True)

        with self.assertRaisesRegex(Exception, "^(BOUND-PARENT|FORWARD-STATE)$"):
            self.execute("apply", interrupt=interfere)
        self.assertEqual(list(outside.iterdir()), [])
        self.assertEqual(sha((previous / "SHA256SUMS.txt").read_bytes()), before["downloads/SHA256SUMS.txt"])

    def test_group_or_other_writable_public_parent_refuses_before_setup(self):
        self.prepare_forward()
        public = self.docroot / "downloads"
        public.chmod(0o777)
        before = self.snapshot()
        try:
            with self.assertRaisesRegex(Exception, "^BOUND-PARENT$"):
                self.execute("apply")
        finally:
            public.chmod(0o755)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_candidate_digest_map_cannot_disagree_with_the_approved_sums(self):
        self.prepare_forward()
        first = self.publication[0]
        path = first["dst"]["path"]
        replacement = b"reviewed receipt row diverges from the pinned SUMS"
        wanted = sha(replacement)
        (self.run_dir / path).write_bytes(replacement)
        self.record["assets"][Path(path).name] = wanted
        first["after_sha256"] = wanted
        for row in self.record["operations"]:
            if row["op"] == "receive" and row["dst"] == locator("stage", path):
                row["after_sha256"] = wanted
            if row["op"] == "write_plan":
                row["after_sha256"] = sha(canonical({"ts": self.record["ts"], "operations": self.publication}))
        self.update_receipt()
        before = self.snapshot()
        with self.assertRaisesRegex(Exception, "^SUMS-BINDING$"):
            self.execute("apply")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_resume_refuses_copied_public_parent_even_with_the_original_file_inodes(self):
        self.prepare_forward()
        self.stop_after("after-intent", self.publication[0])
        original = self.docroot / "downloads"
        saved = self.root / "retained-public-parent"
        original.rename(saved)
        original.mkdir()
        for entry in saved.iterdir():
            os.link(entry, original / entry.name)
        before = self.snapshot()
        retained = self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^JOURNAL-IDENTITY$"):
            self.execute("resume")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), retained)

    def prepare_rollback(self):
        record = self.prepare_forward()
        paths = record["private_paths"]
        rows = record["operations"]

        def operation(op, root, path, source=None, before=None, after=None):
            row = {"seq": len(rows) + 1, "phase": "rollback", "op": op, "src": source,
                   "dst": locator(root, path), "before_sha256": before, "after_sha256": after}
            rows.append(row)
            return row

        operation("journal_append", "workspace", paths["journal"])
        for root, children in (("rollback_stage", ("downloads", "pages")),
                               ("trash", ("rolled-back-new-assets",))):
            operation("mkdir", "workspace", paths[root])
            for child in children:
                operation("mkdir", root, child)
        switch = self.kit.switch
        previous = [("downloads/" + name, "downloads/" + name, record["before_assets"][name], None)
                    for name in switch.versioned_names(record["previous"])]
        versions = [("downloads/" + name, "downloads/" + name,
                     record["before_assets"][name], record["assets"][name])
                    for name in switch.VERSIONLESS_ORDER]
        pages = [(rel, "pages/" + flat, record["pages"][rel]["pre"], record["pages"][rel]["want"])
                 for rel, flat in switch.PAGES_ORDER]
        for name, staged, old, _candidate in previous + versions + pages:
            operation("stage_copy", "rollback_stage", staged, locator("backup", name), after=old)
        for name, staged, old, _candidate in previous:
            operation("link_unlink", "docroot", name, locator("rollback_stage", staged), after=old)
        for name, staged, old, candidate in versions + pages:
            operation("replace", "docroot", name, locator("rollback_stage", staged), candidate, old)
        self.out_rows = [operation("link_unlink", "trash", "rolled-back-new-assets/" + name,
                                   locator("docroot", "downloads/" + name), after=record["assets"][name])
                         for name in switch.versioned_names(record["version"])]
        self.update_receipt()
        return self.snapshot()

    def rollback(self, interrupt=None):
        self.args.mode = "rollback"
        with self.connect_fixture() as connect, self.open_gate(connect) as bound:
            self.assertTrue(hasattr(bound, "rollback"), "the enrolled kit has no guarded rollback executor")
            return bound.rollback(interrupt=interrupt)

    def rolled_out(self):
        return self.workspace / self.record["private_paths"]["trash"] / "rolled-back-new-assets"

    def test_apply_resume_rollback_on_isolated_docroot(self):
        predecessor = self.prepare_rollback()
        self.stop_after("after-link", self.publication[0])
        self.assertEqual(self.execute("resume")["moved"], len(self.publication))
        self.assertTrue(self.rollback()["ok"])
        self.assertEqual(self.snapshot(), predecessor)
        self.assertEqual(sorted(p.name for p in self.rolled_out().iterdir()),
                         sorted(self.kit.switch.versioned_names(self.record["version"])))
        for row in self.out_rows:
            self.assertEqual(sha((self.rolled_out() / Path(row["dst"]["path"]).name).read_bytes()),
                             row["after_sha256"])
        completed = self.journal().read_bytes()
        self.assertTrue(self.rollback()["ok"])
        self.assertEqual(self.journal().read_bytes(), completed)

    def test_rollback_of_partial_forward_only_moves_the_published_candidate(self):
        predecessor = self.prepare_rollback()
        self.stop_after("after-link", self.publication[0])
        self.assertTrue(self.rollback()["ok"])
        self.assertEqual(self.snapshot(), predecessor)
        self.assertEqual([p.name for p in self.rolled_out().iterdir()],
                         [Path(self.out_rows[0]["dst"]["path"]).name])
        with self.assertRaisesRegex(Exception, "^FORWARD-CLOSED$"):
            self.execute("resume")

    def test_rollback_resumes_after_linking_candidate_into_private_trash(self):
        predecessor = self.prepare_rollback()
        self.execute("apply")
        first = self.out_rows[0]

        def interrupt(event, sequence):
            if event == "after-link" and sequence == first["seq"]:
                raise Interrupted(event)

        with self.assertRaises(Interrupted):
            self.rollback(interrupt=interrupt)
        public = self.docroot / first["src"]["path"]
        archived = self.rolled_out() / public.name
        self.assertEqual(public.stat().st_ino, archived.stat().st_ino)
        self.assertTrue(self.rollback()["ok"])
        self.assertEqual(self.snapshot(), predecessor)
        self.assertFalse(public.exists())
        self.assertEqual(sha(archived.read_bytes()), first["after_sha256"])

    def test_rollback_resumes_after_the_atomic_predecessor_replace(self):
        predecessor = self.prepare_rollback()
        self.execute("apply")
        row = next(row for row in self.record["operations"]
                   if row["phase"] == "rollback" and row["op"] == "replace")

        def interrupt(event, sequence):
            if event == "after-move" and sequence == row["seq"]:
                raise Interrupted(event)

        with self.assertRaises(Interrupted):
            self.rollback(interrupt=interrupt)
        restored = self.docroot / row["dst"]["path"]
        inode = restored.stat().st_ino
        self.assertTrue(self.rollback()["ok"])
        self.assertEqual(restored.stat().st_ino, inode)
        self.assertEqual(self.snapshot(), predecessor)

    def test_rollback_rejects_an_extra_version_prefixed_file_without_moving_it(self):
        self.prepare_rollback()
        self.execute("apply")
        file = self.docroot / "downloads" / ("cys_" + self.record["version"] + "_outside.zip")
        file.write_bytes(b"foreign content")
        before, journal = self.snapshot(), self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^ROLLBACK-INVENTORY$"):
            self.rollback()
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)
        self.assertFalse(self.rolled_out().exists())

    def test_rollback_refuses_a_redirected_trash_child_before_journaling(self):
        self.prepare_rollback()
        self.execute("apply")
        outside = self.root / "unapproved-trash"
        outside.mkdir()
        self.rolled_out().parent.mkdir(mode=0o700)
        self.rolled_out().symlink_to(outside, target_is_directory=True)
        before, journal = self.snapshot(), self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^ROLLBACK-DIRECTORY$"):
            self.rollback()
        self.assertEqual(list(outside.iterdir()), [])
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)

    def test_resume_rollback_refuses_a_replaced_recorded_trash_parent(self):
        self.prepare_rollback()
        self.execute("apply")
        first = self.out_rows[0]

        def interrupt(event, sequence):
            if event == "after-link" and sequence == first["seq"]:
                raise Interrupted(event)

        with self.assertRaises(Interrupted):
            self.rollback(interrupt=interrupt)
        replaced = self.rolled_out()
        saved = self.root / "retained-trash"
        replaced.rename(saved)
        replaced.mkdir(mode=0o700)
        for child in saved.iterdir():
            os.link(child, replaced / child.name)
        before, journal = self.snapshot(), self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^ROLLBACK-DIRECTORY$"):
            self.rollback()
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)

    def test_rollback_refuses_a_reviewed_but_out_of_contract_trash_destination(self):
        self.prepare_rollback()
        self.out_rows[0]["dst"]["path"] = "unexpected/" + Path(self.out_rows[0]["dst"]["path"]).name
        self.update_receipt()
        self.execute("apply")
        before, journal = self.snapshot(), self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^ROLLBACK-CONTRACT$"):
            self.rollback()
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)

    def test_rollback_restores_the_predecessor_public_file_mode(self):
        self.prepare_rollback()
        page = self.docroot / "index.html"
        page.chmod(0o640)
        self.execute("apply")
        self.assertEqual(page.stat().st_mode & 0o777, 0o644)
        self.assertTrue(self.rollback()["ok"])
        self.assertEqual(page.stat().st_mode & 0o777, 0o640)

    def test_rollback_refuses_a_changed_staged_receipt_before_writing(self):
        self.prepare_rollback()
        self.execute("apply")
        receipt = self.staged("run-receipt.json")
        receipt.write_bytes(receipt.read_bytes() + b"\n")
        before, journal = self.snapshot(), self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^STAGED-RECEIPT$"):
            self.rollback()
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)
        self.assertFalse(self.rolled_out().exists())

    def test_rollback_refuses_a_changed_backup_before_its_first_write(self):
        self.prepare_rollback()
        self.execute("apply")
        backup = self.workspace / self.record["private_paths"]["backup"] / "index.html"
        backup.write_bytes(b"unapproved predecessor page")
        before, journal = self.snapshot(), self.journal().read_bytes()
        with self.assertRaisesRegex(Exception, "^PRIVATE-SETUP$"):
            self.rollback()
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(self.journal().read_bytes(), journal)
        self.assertFalse(self.rolled_out().exists())

    def test_receipt_binds_closed_plan_against_altered_target_digest(self):
        self.prepare_forward()
        bad = copy.deepcopy(self.record)
        bad["operations"][-1]["after_sha256"] = "a" * 64
        self.record = bad
        self.update_receipt()
        before = self.snapshot()
        with self.assertRaisesRegex(Exception, "^WRITE-CONTRACT$"):
            self.execute("apply")
        self.assertEqual(self.snapshot(), before)
        self.assertEqual(list(self.workspace.iterdir()), [])


if __name__ == "__main__":
    unittest.main()

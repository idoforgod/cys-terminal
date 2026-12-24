#!/usr/bin/env python3
"""Production claim-verdict controls for the four P7 recall routes."""

import hashlib
from collections import Counter
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_overseer import load_twin


SENT = 100
BODY = b"## Body\nRead this.\n"
WRONG = "a" * 16


def digest(data):
    return hashlib.sha256(data).hexdigest()[:16]


class Recall(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="p7-recall-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.pack = self.root / "own"
        self.round = self.pack / "round"
        self.round.mkdir(parents=True)
        self.roots = [str(self.pack), str(self.round)]
        self.reader = load_twin()
        env = patch.dict(os.environ, {"CYS_PACK_DIR": str(self.pack), "HOME": str(self.root)})
        env.start()
        self.addCleanup(env.stop)

    def write(self, path, data=BODY, mtime=SENT - 1):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        os.utime(path, (mtime, mtime))
        return path

    def token(self, text, token=WRONG, record=None, roots=None):
        return self.reader.claim_verdicts(text, SENT, record=record, roots=roots or self.roots)[token]

    def receipt(self, token=digest(BODY)):
        return self.token(f"A1012 receipt: body_sha16={token}", token)

    def handdown(self, data=b"Envelope\n" + BODY):
        return self.write(self.round / "CEO-HANDDOWN-20261211-A1012.md", data)

    def trace(self, name, commands):
        records = []
        for i, (cwd, command, receipt) in enumerate(commands):
            tool_id = str(i)
            records.append({"type": "assistant", "cwd": str(cwd), "message": {"content": [
                {"type": "tool_use", "id": tool_id, "name": "Bash", "input": {"command": command}},
            ]}})
            if receipt is not None:
                records.append({"type": "user", "message": {"content": [
                    {"type": "tool_result", "tool_use_id": tool_id, "is_error": not receipt, "content": "fixture"},
                ]}})
        path = self.root / f"{name}.jsonl"
        path.write_text("".join(json.dumps(row) + "\n" for row in records), encoding="utf-8")
        return self.reader.ClaimRecord(str(path), len(records) + 1)

    def alias_verdict(self, record, token=digest(BODY)):
        return self.token(f"Map: $D/proof.txt sha16 {token}", token, record)

    def unchanged(self, text, token=WRONG, record=None):
        with patch.object(self.reader, "_add_claim_recall"):
            original = self.token(text, token, record)
        actual = self.token(text, token, record)
        self.assertEqual(actual, original)
        return actual

    def test_reader_M1_unicode_file_cannot_become_receipt(self):
        self.handdown()
        different = self.write(self.round / "검증결과.자료", b"## Different\n")
        token = digest(BODY)
        self.unchanged(f"A1012 receipt: {different.name} body sha16 {token}", token)

    def test_reader_M2_late_assignment_invalidates_old_alias(self):
        self.write(self.round / "one/proof.txt", b"one")
        self.write(self.round / "two/proof.txt", b"two")
        record = self.trace("late", [(self.round, "D=one; true; D=two", True)])
        token = digest(b"two")
        self.unchanged(f"Map: $D/proof.txt sha16 {token}", token, record)

    def test_reader_M3_unbound_anchor_cannot_supply_directory(self):
        self.write(self.round / "followup/anchor.txt", b"anchor")
        self.write(self.round / "followup/suite.txt")
        self.unchanged(f"followup/anchor.txt; suite suite.txt sha16 {WRONG}")

    def test_ra_only_matches_exact_own_lane_id(self):
        self.write(self.root / "other/round/CEO-HANDDOWN-20261211-A1012-foreign.md")
        self.write(self.round / "CEO-HANDDOWN-20261211-A10120-longer.md")
        self.assertEqual(self.receipt()[0], "NO_VERDICT")

    def test_ra_one_receipt_verifies_body_scope(self):
        self.handdown()
        verified = self.receipt()
        self.assertEqual(verified[0], "VERIFIED", verified)
        self.assertIn("body", verified[1].lower())
        self.assertIn("from the first '## ' to the end", verified[1])

    def test_ra_refuses_cloud_folder(self):
        self.handdown()
        original = self.reader.cloud_managed
        with patch.object(self.reader, "cloud_managed", side_effect=lambda p, *a, **k:
                          p == str(self.round) or original(p, *a, **k)):
            self.assertEqual(self.receipt()[0], "NO_VERDICT")

    def test_ra_never_alarms_on_body_mismatch(self):
        self.handdown()
        self.assertEqual(self.receipt(WRONG)[0], "NO_VERDICT")

    def test_ra_two_same_id_files_are_ambiguous(self):
        self.handdown()
        self.write(self.round / "CEO-HANDDOWN-20261211-A1012-copy.md")
        self.assertEqual(self.receipt()[0], "NO_VERDICT")

    def test_ra_explicit_file_blocks_receipt_inference(self):
        self.handdown()
        target = self.write(self.round / "different.md", b"## Other body\n")
        token = digest(BODY)
        self.assertEqual(self.token(f"A1012 receipt: {target} body sha16 {token}", token)[0], "NO_VERDICT")

    def test_ra_missing_heading_blocks_receipt_inference(self):
        self.handdown(b"No body heading\n")
        self.assertEqual(self.receipt(digest(b"No body heading\n"))[0], "NO_VERDICT")

    def test_rb_latest_literal_uses_its_assignment_cwd(self):
        work = self.round / "work"
        self.write(work / "second/proof.txt")
        self.write(self.round / "first/proof.txt", b"wrong version")
        record = self.trace("cwd", [(self.round, "D=first", True), (work, "D=second", True)])
        self.assertEqual(self.alias_verdict(record)[0], "NO_VERDICT")

    def test_rb_separates_same_alias_in_two_sessions(self):
        self.write(self.round / "one/proof.txt")
        other = b"another session"
        self.write(self.round / "two/proof.txt", other)
        a = self.trace("a", [(self.round, "D=one", True)])
        b = self.trace("b", [(self.round, "D=two", True)])
        self.assertEqual(self.alias_verdict(b, digest(other))[0], "NO_VERDICT")
        self.assertEqual(self.alias_verdict(a)[0], "NO_VERDICT")

    def test_rb_literal_cd_precedes_relative_assignment(self):
        work = self.round / "work"
        self.write(work / "relative/proof.txt")
        record = self.trace("cd", [(self.round, "cd work && D=relative && true", True)])
        self.assertEqual(self.alias_verdict(record)[0], "NO_VERDICT")

    def test_rb_subshell_export_withholds_recall(self):
        self.write(self.round / "first/proof.txt")
        self.write(self.round / "foreign/proof.txt", b"foreign")
        record = self.trace("subshell", [(self.round, "D=first", True),
                                         (self.round, "(export D=foreign)", True)])
        self.unchanged(f"Map: $D/proof.txt sha16 {digest(BODY)}", digest(BODY), record)

    def test_rb_holds_dynamic_unset_or_unconfirmed_updates(self):
        self.write(self.round / "first/proof.txt")
        for text, ack in (("D=$(printf foreign)", True), ("unset D", True),
                          ("D=foreign", False), ("D=foreign", None)):
            with self.subTest(command=text, ack=ack):
                record = self.trace("held", [(self.round, "D=first", True), (self.round, text, ack)])
                self.assertEqual(self.alias_verdict(record)[0], "NO_VERDICT")

    def test_rb_unsafe_preamble_operators_hold(self):
        self.write(self.round / "a/proof.txt")
        self.write(self.round / "b/proof.txt", b"different")
        for text in ("D=a || D=b", "D=a | cat", "D=a > output", "D=a && (D=b)"):
            with self.subTest(command=text):
                record = self.trace("operator", [(self.round, "D=a", True), (self.round, text, True)])
                self.assertEqual(self.alias_verdict(record)[0], "NO_VERDICT")

    def test_rc_unique_lane_evidence_root(self):
        self.write(self.round / "_evidence/kit/result.md")
        token = digest(BODY)
        self.assertEqual(self.token(f"kit/result.md sha16 {token}", token)[0], "VERIFIED")

    def test_rc_refuses_ordinary_root_collision(self):
        self.write(self.round / "_evidence/kit/result.md")
        self.write(self.round / "kit/result.md", b"other data", SENT)
        token = digest(BODY)
        self.assertEqual(self.token(f"kit/result.md sha16 {token}", token)[0], "NO_VERDICT")

    def rd_claim(self, prefix="followup/anchor.txt sha16 "+"b"*16+"; "):
        return self.token(f"{prefix}suite suite.txt sha16 {WRONG}")

    def test_rd_unique_named_anchor_binds_older_mismatch(self):
        self.write(self.round / "followup/anchor.txt")
        self.write(self.round / "followup/suite.txt")
        self.assertEqual(self.rd_claim()[0], "NO_VERDICT")

    def test_rd_mismatch_at_or_after_send_holds(self):
        self.write(self.round / "followup/anchor.txt")
        for stamp in (SENT, SENT + 1):
            with self.subTest(stamp=stamp):
                self.write(self.round / "followup/suite.txt", BODY, stamp)
                self.assertEqual(self.rd_claim()[0], "NO_VERDICT")

    def test_rd_two_named_anchors_cannot_pick_a_parent(self):
        self.write(self.round / "followup/anchor.txt")
        self.write(self.round / "followup/suite.txt")
        for other in ("elsewhere/anchor.txt", "followup/second.txt"):
            with self.subTest(anchor=other):
                self.write(self.round / other)
                prefix = f"Review: followup/anchor.txt sha16 {'b'*16}; {other} sha16 {'c'*16}; "
                self.assertEqual(self.rd_claim(prefix)[0], "NO_VERDICT")

    def test_rd_previous_sentence_or_send_is_not_an_anchor(self):
        self.write(self.round / "followup/anchor.txt")
        self.write(self.round / "followup/suite.txt")
        self.assertEqual(self.rd_claim(f"Earlier: followup/anchor.txt sha16 {'b'*16}. ")[0], "NO_VERDICT")
        record = self.trace("prior", [(self.round, "cat followup/anchor.txt", True)])
        self.assertEqual(self.token(f"suite suite.txt sha16 {WRONG}", record=record)[0], "NO_VERDICT")

    def test_rd_competing_ordinary_root_holds(self):
        self.write(self.round / "followup/anchor.txt")
        self.write(self.round / "followup/suite.txt")
        self.write(self.round / "suite.txt", b"ordinary path modified later", SENT + 1)
        self.assertEqual(self.rd_claim()[0], "NO_VERDICT")


    def test_binding_A1_A2_A3_unaccounted_receipt_text(self):
        self.handdown()
        token = digest(BODY)
        for case, text in (
            ("A1", f"A1012 receipt: 검증결과 body sha16 {token}"),
            ("A2", f'A1012 receipt: body sha16 {token} "file with spaces.abcdefghi"'),
            ("A3", f"A1012 receipt: body sha16 {token}, offset=42: report.rs"),
        ):
            with self.subTest(case=case):
                self.unchanged(text, token)

    def test_binding_A4_one_receipt_index_for_two_items(self):
        self.handdown()
        other = BODY + b"second receipt"
        self.write(self.round / "CEO-HANDDOWN-20261211-A1013.md", other)
        first, second = digest(BODY), digest(other)
        prefix = f"A1012 receipt: body sha16 {first}; A1013 receipt: body sha16 {second}"
        scans = Counter()
        scandir = os.scandir

        def track(path):
            scans[os.fspath(path)] += 1
            return scandir(path)

        with patch.object(os, "scandir", side_effect=track):
            verdicts = self.reader.claim_verdicts(prefix, SENT, roots=self.roots)
        self.assertEqual(scans[str(self.round)], 1)
        self.assertEqual([verdicts[token][0] for token in (first, second)], ["VERIFIED", "VERIFIED"])

    def test_binding_A5_receipt_directory_overflow_never_reads_body(self):
        self.handdown()
        self.write(self.round / "extra")
        token = digest(BODY)
        text = f"A1012 receipt: body sha16 {token}"
        with patch.object(self.reader, "CLAIM_MAX_DIR", 1), \
             patch.object(self.reader, "_claim_read", wraps=self.reader._claim_read) as read:
            self.unchanged(text, token)
        self.assertEqual(read.call_count, 0)

    def test_receipt_route_prefix_closed(self):
        self.handdown()
        token = digest(BODY)
        self.unchanged(f"[visitor -> CEO] A1012 receipt: body sha16 {token}", token)
        self.assertEqual(self.token(f"[dept-2 head -> CEO] A1012 receipt: body sha16 {token}", token)[0],
                         "VERIFIED")

    def test_binding_B1_B2_B3_B4_later_unknown_statement_invalidates(self):
        self.write(self.round / "one/proof.txt")
        token = digest(BODY)
        cases = (
            ("B1", "D=one; cd elsewhere"),
            ("B2", "true; source another"),
            ("B3", "true; eval other"),
            ("B4 function", "true; function change() { D=two; }"),
            ("B4 subshell", "true; (D=two)"),
            ("reader disjunction", "D=one; true || false"),
            ("reader pipe", "D=one; true | cat"),
            ("reader redirect", "D=one; true > log"),
        )
        for case, command in cases:
            with self.subTest(case=case):
                record = self.trace("later", [(self.round, "D=one", True), (self.round, command, True)])
                self.unchanged(f"Map: $D/proof.txt sha16 {token}", token, record)

    def test_binding_B5_late_tool_result_cannot_reinstate_an_invalidated_assignment(self):
        self.write(self.round / "one/proof.txt")
        record = self.trace("ack-reorder", [(self.round, "D=one", None),
                                           (self.round, "eval other", True)])
        path = Path(record.path)
        with path.open("a") as stream:
            stream.write(json.dumps({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "0", "is_error": False},
            ]}}) + "\n")
        record = self.reader.ClaimRecord(str(path), record.upto + 1)
        token = digest(BODY)
        self.unchanged(f"Map: $D/proof.txt sha16 {token}", token, record)

    def test_binding_B6_clean_reassignment_after_unknown_statement_can_bind(self):
        self.write(self.round / "two/proof.txt")
        record = self.trace("rebound", [(self.round, "D=one", True),
                                       (self.round, "eval other", True), (self.round, "D=two", True)])
        self.assertEqual(self.alias_verdict(record)[0], "NO_VERDICT")
        token = digest(BODY)
        self.unchanged(f"Alias report: $D/proof.txt sha16 {token}", token, record)

    def test_binding_C1_identical_candidates_leave_original_verdict(self):
        self.write(self.round / "kit/result.md")
        self.write(self.round / "_evidence/kit/result.md")
        token = digest(BODY)
        self.unchanged(f"kit/result.md sha16 {token}", token)

    def test_binding_C2_C3_C4_and_unlisted_label_leave_original_verdict(self):
        self.write(self.round / "_evidence/kit/result.md")
        foreign = self.write(self.root / "foreign/kit/result.md", b"foreign")
        token = digest(BODY)
        for case, item in (
            ("C2", f"from {foreign} kit/result.md sha16 {token}"),
            ("C3", f"kit/result.md attachment.verylongextension sha16 {token}"),
            ("C4", f"kit/result.md selected slice sha16 {token}"),
            ("unlisted", f"Artifact: kit/result.md sha16 {token}"),
        ):
            with self.subTest(case=case):
                self.unchanged(item, token)

    def test_binding_C5_refused_ordinary_candidate_blocks_added_evidence_root(self):
        self.write(self.round / "_evidence/kit/result.md")
        contender = str(self.round / "kit/result.md")
        check = self.reader.cloud_managed
        token = digest(BODY)
        with patch.object(self.reader, "cloud_managed", side_effect=lambda p, *a, **kw: str(p) == contender or check(p, *a, **kw)):
            self.unchanged(f"kit/result.md sha16 {token}", token)

    def test_binding_D1_D2_D3_D5_D6_and_unlisted_group_labels(self):
        self.write(self.round / "followup/anchor.txt", b"anchor")
        self.write(self.round / "followup/peer.txt", b"peer")
        self.write(self.round / "followup/suite.txt")
        a, b = digest(b"anchor"), digest(b"peer")
        anchor = f"followup/anchor.txt sha16 {a}"
        bare = f"suite suite.txt sha16 {WRONG}"
        cases = (
            ("D1", f"followup/anchor.txt; unrelated sha16 {a}; {bare}"),
            ("D2", f"{anchor}. {bare}"),
            ("D3", f"{anchor}; followup/peer.txt sha16 {b}; {bare}"),
            ("D5", f"followup/anchor.txt body sha16 {a}; {bare}"),
            ("D6", f"{anchor}; {bare}; reports/other.txt"),
            ("unknown role word", f"{anchor}; proof suite.txt sha16 {WRONG}"),
            ("unknown group label", f"Review: {anchor}; {bare}"),
        )
        for case, text in cases:
            with self.subTest(case=case):
                self.unchanged(text)

    def test_binding_D4_ordinary_target_even_byte_identical_blocks_recall(self):
        self.write(self.round / "followup/anchor.txt", b"anchor")
        self.write(self.round / "followup/suite.txt")
        self.write(self.round / "suite.txt", BODY, SENT)
        self.unchanged(f"followup/anchor.txt sha16 {digest(b'anchor')}; suite suite.txt sha16 {WRONG}")

    def test_reader_size_link_unreadable_and_mtime_holds(self):
        data = self.write(self.round / "_evidence/kit/result.md")
        token = digest(BODY)
        item = f"kit/result.md sha16 {token}"
        with patch.object(self.reader, "CLAIM_MAX_FILE", len(BODY) - 1):
            self.unchanged(item, token)
        with patch.object(self.reader, "h16_file", return_value=None):
            self.reader._claim_sha_cache.clear()
            self.unchanged(item, token)
        self.write(data, b"new", SENT + 1)
        self.unchanged(item, token)
        data.unlink()
        other = self.write(self.round / "other", BODY)
        data.symlink_to(other)
        self.unchanged(item, token)
        self.handdown()
        with patch.object(self.reader, "CLAIM_PART_CAP", len(BODY) - 1):
            self.unchanged(f"A1012 receipt: body sha16 {token}", token)

    def test_existing_verdicts_and_explanations_are_unchanged(self):
        named = self.write(self.round / "plain/report.md")
        nearby = self.write(self.round / "plain/unmentioned.md", b"neighbor")
        actual, neighbor = digest(BODY), digest(nearby.read_bytes())
        cases = [(f"{named} sha16 {actual}", actual, "VERIFIED"),
                 (f"{named} sha16 {WRONG}", WRONG, "ALARM"),
                 (f"Listing under {named.parent} includes sha16 {neighbor}", neighbor, "FOUND_ELSEWHERE")]
        self.write(self.round / "_evidence/plain/report.md", b"competing data")
        trace = self.trace("preserve", [(self.round, "D=plain", True)])
        for body, token, expected in cases:
            with self.subTest(expected=expected):
                original = self.token(body, token)
                self.assertEqual(original[0], expected, original)
                self.assertEqual(self.token(body, token, trace), original)


if __name__ == "__main__":
    unittest.main(verbosity=2)

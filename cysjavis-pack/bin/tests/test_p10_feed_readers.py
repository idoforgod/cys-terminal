#!/usr/bin/env python3
"""P10 controls through the Python feed readers and their real authority gates."""

import ast
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch


TEST_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(TEST_DIR))
import test_teamtoken as team_fixture


def load_verifier():
    spec = importlib.util.spec_from_file_location(
        "javis_cycle_verifier", TEST_DIR.parent / "javis_cycle_verifier.py"
    )
    verifier = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(verifier)
    return verifier


def wire(row):
    return json.dumps(row, ensure_ascii=False).encode("utf-8")


VERIFIER = load_verifier()
TEAM = team_fixture.tt
PROPOSAL = team_fixture.PROPOSAL
OTHER = team_fixture.OTHER_PROPOSAL
CYCLE = "req-p10-cycle"
UTF8_TORN = b'{"request_id":"req-partial", "body":"' + "한".encode("utf-8")[:2]
BAD_JSON = b'{"request_id":"req-p10-cycle", "status":'


def native_row(request_id, *, kind="notification", body="", status="pending"):
    # src/bin/cysd/state.rs:3240-3294,6672-6678 and handlers.rs:10181-10200.
    # main.rs:4353-4359 persists timeout with resolved_at and no decision.
    return {
        "request_id": request_id, "kind": kind, "title": "Fixture", "body": body,
        "surface_id": int(team_fixture.SURFACE), "status": status,
        "decision": "allow" if status == "resolved" else None,
        "created_at": team_fixture.NOW,
        "resolved_at": None if status == "pending" else team_fixture.NOW + 1,
        "tier": None, "publisher_pid": None, "publisher_pgid": None,
        "publisher_surface": int(team_fixture.SURFACE), "risk_class": None,
        "auto_route": False, "resolver_surface": None, "resolver_pid": None,
    }


class P10FeedReaders(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="p10-", dir=team_fixture.TMP)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.lane = self.root / "lane"
        self.lane.mkdir()
        self.feed = self.lane / "feed.jsonl"
        env = patch.dict(os.environ, {
            "CYS_SOCKET": str(self.lane / "cys.sock"),
            "CYS_STATE_DIR": str(self.lane),
            "CYS_PACK_DIR": team_fixture.BASE_PACK,
        })
        env.start()
        self.addCleanup(env.stop)
        conf = patch.multiple(VERIFIER, PROJECT=str(self.root),
                              CYCLE_LOG=str(self.root / "cycle.log"), CYCLE_LOG_ROOT=str(self.root))
        conf.start()
        self.addCleanup(conf.stop)

    def test_boot_listed_reader_dependencies_stay_inside_the_list(self):
        source = TEST_DIR.parents[2] / "src/repair/boot_critical.rs"
        rust = source.read_text(encoding="utf-8")
        listed = set()
        for table in ("PINNED", "PINNED_PROTECTION"):
            rows = rust.split("const %s: &[Row] = &[" % table, 1)[1].split("];", 1)[0]
            listed.update(re.findall(r'"bin/([^"/]+)[.]py"', rows))
        touched = {"javis_cycle_verifier", "javis_safe_io", "javis_teamtoken"}
        checked = listed & touched
        self.assertLessEqual({"javis_safe_io", "javis_teamtoken"}, checked)
        for name in sorted(checked):
            path = TEST_DIR.parent / ("%s.py" % name)
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            imports = set()
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    imports.update(n.name.split(".")[0] for n in node.names)
                if isinstance(node, ast.ImportFrom) and node.module:
                    imports.add(node.module.split(".")[0])
            siblings = {n for n in imports if (TEST_DIR.parent / ("%s.py" % n)).is_file()}
            with self.subTest(file=name):
                self.assertLessEqual(siblings, listed)

    def test_p10_python_corrupt_only_differs_from_clean_empty(self):
        first, second = team_fixture.item(PROPOSAL), team_fixture.item(OTHER)
        cases = [
            ("clean empty", b"", {}, 0),
            ("corrupt only", UTF8_TORN + b"\n", {}, 1),
            ("intact neighbors", wire(first) + b"\r\n" + UTF8_TORN + b"\n" + wire(second) + b"\n",
             {PROPOSAL: first, OTHER: second}, 1),
            ("invalid record shape", b"[]\n", {}, 1),
        ]
        for label, data, expected, damaged in cases:
            self.feed.write_bytes(data)
            with self.subTest(label=label, reader="cycle verifier"):
                records = VERIFIER.read_feed_records()
                self.assertEqual(records, expected)
                self.assertEqual(records.damaged_rows, damaged)
                self.assertEqual(bool(records.problem), bool(damaged))
            with self.subTest(label=label, reader="team-token"):
                proposals, problem = TEAM.read_team_proposals()
                self.assertEqual(proposals, list(expected.values()))
                self.assertEqual(bool(problem), bool(damaged))
            self.assertEqual(self.feed.read_bytes(), data)

    def test_p10_python_damaged_source_cannot_authorize_mutation(self):
        row = native_row(CYCLE, kind="cycle-verify")
        self.feed.write_bytes(wire(row) + b"\n")
        with self.subTest(case="clean request"):
            self.assertEqual(VERIFIER.lookup_request(CYCLE, retries=1, sleep=0), (row, ""))
        data = wire(row) + b"\n" + BAD_JSON + b"\n"
        self.feed.write_bytes(data)
        with self.subTest(case="inspectable row, damaged authority"):
            self.assertEqual(VERIFIER.read_feed_records().get(CYCLE), row)
            record, problem = VERIFIER.lookup_request(CYCLE, retries=1, sleep=0)
            self.assertIsNone(record)
            self.assertTrue(problem)
        calls = []

        def runner(argv):
            calls.append(argv)
            return 1, "", "fixture captures attempted calls; there is no daemon"

        for label, data in (("damaged row after target", data),
                            ("missing target with damage", BAD_JSON + b"\n")):
            with self.subTest(case=label):
                self.feed.write_bytes(data)
                calls.clear()
                with patch.object(VERIFIER.time, "sleep"):
                    result = VERIFIER.adjudicate_request(CYCLE, apply_reply=True, runner=runner, wait_idle=False)
                self.assertFalse(any("reply" in argv for argv in calls), calls)
                self.assertEqual(result["verdict"], VERIFIER.V_DENY_AMBIGUOUS)
                self.assertIsNone(result["decision"])
                self.assertFalse(result["replied"])
                self.assertEqual(self.feed.read_bytes(), data)

    @unittest.skipIf(os.name == "nt", "the team-token chat approval path is POSIX-only")
    def test_p10_python_team_fallback_refuses_damaged_authority(self):
        now = team_fixture.NOW
        team_fixture.delivery([team_fixture.boot(now)])
        proposal = team_fixture.item(PROPOSAL)
        data = wire(proposal) + b"\n" + UTF8_TORN + b"\n"
        self.feed.write_bytes(data)
        refused = TEAM.open_ask(PROPOSAL, now=now)
        self.assertEqual(refused["code"], "feed_unreadable")
        self.assertEqual(team_fixture.events("ask_opened"), [])
        # The entry's existing trusted-input branch supplies a clean proposal snapshot.
        opened = TEAM.open_ask(PROPOSAL, now=now, feed_items=[proposal])
        self.assertTrue(opened["ok"], opened)
        refused = team_fixture.hissue("그래 만들어", now=now, feed_items=None)
        self.assertEqual(refused["code"], "feed_unreadable")
        self.assertNotIn("token", refused)
        self.assertEqual(team_fixture.events("token_issued"), [])
        self.assertEqual(self.feed.read_bytes(), data)

    def test_p10_valid_complete_eof_and_incomplete_tail_are_distinct(self):
        first, second = team_fixture.item(PROPOSAL), team_fixture.item(OTHER)
        data = wire(first) + b"\n" + wire(second)
        self.feed.write_bytes(data)
        records = VERIFIER.read_feed_records()
        self.assertEqual(records, {PROPOSAL: first, OTHER: second})
        self.assertFalse(records.problem)
        proposals, problem = TEAM.read_team_proposals()
        self.assertEqual(proposals, [first])
        self.assertTrue(problem)

        data = wire(first) + b"\n" + UTF8_TORN
        self.feed.write_bytes(data)
        records = VERIFIER.read_feed_records()
        self.assertEqual(records, {PROPOSAL: first})
        self.assertTrue(records.incomplete_tail)
        self.assertEqual(records.damaged_rows, 0)
        proposals, problem = TEAM.read_team_proposals()
        self.assertEqual(proposals, [first])
        self.assertTrue(problem)
        self.assertEqual(self.feed.read_bytes(), data)

    def test_p10_terminal_result_survives_a_later_pending_snapshot(self):
        pending = team_fixture.item(PROPOSAL)
        terminal = dict(pending, status="resolved", decision="allow")
        for label, damage in (("clean", []), ("damaged", [UTF8_TORN])):
            data = b"\n".join((wire(pending), *damage, wire(terminal), wire(pending), b""))
            self.feed.write_bytes(data)
            with self.subTest(case=label, reader="cycle verifier"):
                records = VERIFIER.read_feed_records()
                self.assertEqual(records.get(PROPOSAL), terminal)
                self.assertEqual(records.damaged_rows, len(damage))
            with self.subTest(case=label, reader="team-token"):
                proposals, problem = TEAM.read_team_proposals()
                self.assertEqual(proposals, [terminal])
                self.assertEqual(bool(problem), bool(damage))
            self.assertEqual(self.feed.read_bytes(), data)
        with self.subTest(reader="cycle verifier", case="resolved requests cannot reply again"):
            terminal_cycle = dict(native_row(CYCLE, kind="cycle-verify", status="resolved"), decision="deny")
            pending_cycle = dict(terminal_cycle, status="pending", decision=None)
            self.feed.write_bytes(wire(terminal_cycle) + b"\n" + wire(pending_cycle) + b"\n")

            def no_runner(argv):
                self.fail(f"unexpected action for a resolved request: {argv}")

            result = VERIFIER.adjudicate_request(CYCLE, apply_reply=True, runner=no_runner, wait_idle=False)
            self.assertEqual(result["reason"], "feed request is already resolved")
            self.assertFalse(result["replied"])

    def test_p10_unreadable_oversize_and_unsafe_paths_never_rewrite(self):
        row = team_fixture.item(PROPOSAL)
        data = wire(row) + b"\n"
        readers = [
            ("cycle verifier", VERIFIER, "FEED_READ_CAP", lambda: VERIFIER.read_feed_records().problem),
            ("team-token", TEAM, "FEED_MAX_BYTES", lambda: TEAM.read_team_proposals()[1]),
        ]
        for label, module, cap_name, reader in readers:
            self.feed.unlink(missing_ok=True)
            with self.subTest(reader=label, case="missing regular file"):
                self.assertTrue(reader())
            with self.subTest(reader=label, case="exact cap and cap+1"):
                self.feed.write_bytes(data)
                with patch.object(module, cap_name, len(data)):
                    self.assertFalse(reader())
                    self.feed.write_bytes(data + b"\n")
                    self.assertTrue(reader())
                self.assertEqual(self.feed.read_bytes(), data + b"\n")
            self.feed.unlink(missing_ok=True)
            with self.subTest(reader=label, case="symlink to a readable sentinel"):
                target = self.root / "outside.jsonl"
                target.write_bytes(data)
                self.feed.symlink_to(target)
                self.assertTrue(reader())
                self.assertTrue(self.feed.is_symlink())
                self.assertEqual(target.read_bytes(), data)
            self.feed.unlink(missing_ok=True)
            with self.subTest(reader=label, case="short snapshot after a valid regular-file observation"):
                self.feed.write_bytes(data)
                with patch.object(os, "read", return_value=b""):
                    self.assertTrue(reader())
                self.assertEqual(self.feed.read_bytes(), data)
            with self.subTest(reader=label, case="linked lane directory"):
                alias = self.root / "lane-link"
                alias.symlink_to(self.lane, target_is_directory=True)
                with patch.dict(os.environ, {"CYS_SOCKET": str(alias / "cys.sock")}):
                    self.assertTrue(reader())
                alias.unlink()
                self.assertEqual(self.feed.read_bytes(), data)


    def write_native(self, *rows):
        self.feed.write_bytes(b"".join(wire(row) + b"\n" for row in rows))

    def native_proposal(self):
        return native_row(PROPOSAL, kind="team-create-request", body=team_fixture.body_of(PROPOSAL))

    @unittest.skipIf(os.name == "nt", "chat approval is POSIX-only")
    def test_native_timeout_and_resolved_keep_later_requests_authoritative(self):
        timeout = native_row("req-expired", status="timeout")
        resolved = native_row("req-resolved", status="resolved")
        later = native_row(CYCLE, kind="cycle-verify")
        self.write_native(timeout, dict(timeout, status="pending", resolved_at=None), resolved,
                          dict(resolved, status="pending", decision=None, resolved_at=None),
                          later, self.native_proposal())
        records = VERIFIER.read_feed_records()
        self.assertEqual(records.get("req-expired"), timeout)
        self.assertEqual(records.get("req-resolved"), resolved)
        self.assertEqual(VERIFIER.lookup_request(CYCLE, retries=1), (later, ""))
        team_fixture.delivery([team_fixture.boot(team_fixture.NOW)])
        opened = TEAM.open_ask(PROPOSAL, now=team_fixture.NOW)
        self.assertTrue(opened["ok"], opened)


    @unittest.skipIf(os.name == "nt", "chat approval is POSIX-only")
    def test_value_table_empty_id_notification_leaves_other_approvals_authoritative(self):
        cycle = native_row(CYCLE, kind="cycle-verify")
        team = self.native_proposal()
        team_fixture.delivery([team_fixture.boot(team_fixture.NOW)])
        self.write_native(native_row(""), cycle, team)

        self.assertEqual(VERIFIER.read_feed_records().get(""), native_row(""))
        self.assertEqual(VERIFIER.lookup_request(CYCLE, retries=1), (cycle, ""))
        self.assertTrue(TEAM.open_ask(PROPOSAL, now=team_fixture.NOW)["ok"])

    @unittest.skipIf(os.name == "nt", "chat approval is POSIX-only")
    def test_value_table_empty_id_damaged_notification_holds_only_empty_id(self):
        cycle = native_row(CYCLE, kind="cycle-verify")
        team = self.native_proposal()
        terminal = native_row("", status="timeout")
        broken = dict(native_row(""), publisher_pid=-1)
        team_fixture.delivery([team_fixture.boot(team_fixture.NOW)])
        self.write_native(terminal, broken, native_row(""), cycle, team)

        self.assertEqual(VERIFIER.read_feed_records().get(""), terminal)
        record, problem = VERIFIER.lookup_request("", retries=1)
        self.assertIsNone(record)
        self.assertTrue(problem)
        self.assertEqual(VERIFIER.lookup_request(CYCLE, retries=1), (cycle, ""))
        self.assertTrue(TEAM.open_ask(PROPOSAL, now=team_fixture.NOW)["ok"])


    def test_value_table_wire_cases(self):
        known = native_row(CYCLE, kind="cycle-verify")
        proposal = self.native_proposal()
        neighbor_data = wire(known) + b"\n" + wire(proposal) + b"\n"
        fixtures = Path(__file__).with_name("fixtures") / "p10-feed-values.jsonl"
        cases = [json.loads(line) for line in fixtures.read_text(encoding="utf-8").splitlines()]
        self.assertEqual(len({case[0] for case in cases}), len(cases))
        receipt = os.environ.get("CYS_P10_FEED_RECEIPT")
        native = None
        if receipt:
            prefix = "P10_FEED_ITEM "
            rows = [json.loads(line[len(prefix):])
                    for line in Path(receipt).read_text(encoding="utf-8").splitlines()
                    if line.startswith(prefix)]
            self.assertEqual(len(rows), len(cases))
            native = {name: (valid, rid) for name, valid, rid in rows}
            self.assertEqual(set(native), {case[0] for case in cases})

        for name, raw, accepted, decoded_id, authority in cases:
            with self.subTest(case=name):
                line = raw.encode("utf-8")
                self.feed.write_bytes(neighbor_data + line + b"\n")
                records = VERIFIER.read_feed_records()
                proposals, team_problem = TEAM.read_team_proposals()
                self.assertEqual(proposals, [proposal])
                self.assertEqual(bool(records.problem_for_request(CYCLE)), authority == "hold-all")
                if authority == "hold-all":
                    self.assertTrue(team_problem)
                if authority == "accept":
                    self.assertIn(decoded_id, records)
                    self.assertEqual(records.damaged_rows, 0)
                    self.assertFalse(team_problem)
                elif authority == "hold-id":
                    self.assertEqual(records.damaged_rows, 1)
                    self.assertEqual(len(records._held), 1)
                    held = next(iter(records._held))
                    self.assertEqual(held, "" if name == "sequence/held-empty-id" else "fixture")
                    self.assertTrue(records.problem_for_request(held))

                row, valid = VERIFIER.javis_safe_io._decode(line)
                actual = (valid, row.get("request_id") if valid else None)
                self.assertEqual(actual, (accepted, decoded_id))
                if native is not None:
                    self.assertEqual(actual, native[name])

    def test_value_table_same_source(self):
        source = TEST_DIR.parents[2] / "src/bin/cysd/state.rs"
        if not source.exists():
            self.skipTest("FeedItem Rust source is absent in a pack-only checkout")
        rust = source.read_text(encoding="utf-8")
        fields = rust.split("pub struct FeedItem {", 1)[1].split("\n}", 1)[0]

        def declaration(block):
            default = False
            rows = []
            for line in block.splitlines():
                if line.strip() == "#[serde(default)]":
                    default = True
                field = re.match(r"^    pub (\w+): ([^,]+),", line)
                if field:
                    name, rust_type = field.groups()
                    value = ("false" if rust_type == "bool" else "None") if default else None
                    rows.append((name, rust_type, value))
                    default = False
            return tuple(rows)

        schema = getattr(VERIFIER.javis_safe_io, "_FEED_FIELDS", ())
        self.assertEqual(declaration(fields), schema)
        changed = (
            fields + "\n    pub fixture_added: Option<String>,",
            fields.replace("pub surface_id: Option<u64>", "pub surface_id: Option<u32>"),
            fields.replace("pub request_id: String,", ""),
            fields.replace("#[serde(default)]\n    pub auto_route:", "    pub auto_route:"),
        )
        for mutation in changed:
            self.assertNotEqual(declaration(mutation), schema)

    def test_value_table_closed_hold_all_entrypoints(self):
        source = TEST_DIR.parent / "javis_safe_io.py"
        tree = ast.parse(source.read_text(encoding="utf-8"))
        calls = []
        for node in ast.walk(tree):
            if (isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)
                    and node.func.attr == "_hold_all"):
                self.assertIsInstance(node.args[0], ast.Constant)
                calls.append(node.args[0].value)
        self.assertCountEqual(calls, [
            "identity", "duplicate-request-id", "torn", "snapshot-refused", "snapshot-io-error", "team-tail",
        ])
        assignments = [node for node in ast.walk(tree)
                       if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Store)
                       and node.attr == "_hold_all_reasons"]
        self.assertEqual(len(assignments), 1)
        self.assertEqual(sum(isinstance(node, ast.Attribute) and node.attr == "add"
                             and isinstance(node.value, ast.Attribute) and node.value.attr == "_hold_all_reasons"
                             for node in ast.walk(tree)), 1)

    def test_value_table_lexical_decoder_covers_the_entire_row(self):
        corpus = Path(__file__).with_name("fixtures") / "p10-feed-values.jsonl"
        focus = {"publisher_pid/negative-zero", "created_at/integer-rounds-to-finite",
                 "map/duplicate-ignored", "map/nested-duplicate-ignored", "map/unknown-long-integer"}
        rows = [json.loads(line) for line in corpus.read_text(encoding="utf-8").splitlines()]
        records = {name: raw for name, raw, *_ in rows if name in focus}
        self.assertEqual(records.keys(), focus)
        decode = json.loads
        for name, raw in records.items():
            with self.subTest(case=name), patch.object(json, "loads", wraps=decode) as loads:
                VERIFIER.javis_safe_io._decode(raw.encode("utf-8"))
                loads.assert_called_once()
                self.assertEqual(loads.call_args.args, (raw,))
                self.assertTrue(callable(loads.call_args.kwargs.get("parse_int")))
                self.assertTrue(callable(loads.call_args.kwargs.get("object_pairs_hook")))

    def test_native_open_schema_and_request_scoped_hold(self):
        good = dict(native_row(CYCLE, kind="cycle-verify"), future_field={"version": 1})
        damaged = dict(native_row("another"), status="future_status")
        proposal = self.native_proposal()
        self.write_native(good, damaged, native_row("another"), proposal)
        self.assertEqual(VERIFIER.lookup_request(CYCLE, retries=1), (good, ""))
        self.assertEqual(TEAM.read_team_proposals(), ([proposal], ""))
        blocked, problem = VERIFIER.lookup_request("another", retries=1)
        self.assertIsNone(blocked)
        self.assertTrue(problem)

    def test_native_legacy_optionals_and_bad_types(self):
        legacy = {key: native_row(CYCLE, kind="cycle-verify")[key] for key in
                  ("request_id", "kind", "title", "body", "status", "created_at")}
        self.write_native(legacy)
        self.assertEqual(VERIFIER.lookup_request(CYCLE, retries=1), (legacy, ""))
        bad_fields = {"created_at": True, "status": [], "decision": 3, "auto_route": None,
                      "surface_id": -1, "resolver_pid": 1 << 32, "resolved_at": "1.0"}
        for key, value in bad_fields.items():
            with self.subTest(key=key, value=value):
                self.write_native(legacy, dict(legacy, **{key: value}))
                records = VERIFIER.read_feed_records()
                self.assertEqual(records, {CYCLE: legacy})
                self.assertEqual(records.damaged_rows, 1)
                self.assertIsNone(VERIFIER.lookup_request(CYCLE, retries=1)[0])

    @unittest.skipIf(os.name == "nt", "chat approval is POSIX-only")
    def test_native_malformed_rows_hold_without_reply_and_recover_neighbors(self):
        good = self.native_proposal()
        full = native_row("unrelated", kind="team-create-request")
        incomplete = dict(full)
        del incomplete["title"]
        duplicate = wire(full).replace(b'"status": "pending"', b'"status": "timeout", "status": "pending"')
        ambiguous_id = wire(full).replace(
            b'"request_id": "unrelated"', b'"request_id": "first", "request_id": "unrelated"')
        with patch.object(VERIFIER.time, "sleep"):
            for bad in (wire(incomplete), duplicate, ambiguous_id):
                with self.subTest(bad=bad):
                    self.feed.write_bytes(wire(good) + b"\n" + bad + b"\n")
                    calls = []
                    result = VERIFIER.adjudicate_request(
                        CYCLE, apply_reply=True, wait_idle=False,
                        runner=lambda argv: (calls.append(argv) or 1, "", "inert recorder"),
                    )
                    self.assertIsNone(result["decision"], result)
                    self.assertFalse(any("reply" in argv for argv in calls), calls)
                    self.assertEqual(VERIFIER.read_feed_records(), {PROPOSAL: good})
                    proposals, problem = TEAM.read_team_proposals()
                    self.assertEqual(proposals, [good])
                    self.assertTrue(problem)

    @unittest.skipIf(os.name == "nt", "disposable pathname interleavings use POSIX rename semantics")
    def test_same_size_intermediate_file_cannot_supply_rows(self):
        original = native_row("req-a", kind="cycle-verify")
        switched = native_row("req-b", kind="cycle-verify")
        self.write_native(original)
        other = self.root / "other"
        other.mkdir()
        (other / self.feed.name).write_bytes(wire(switched) + b"\n")
        self.assertEqual(self.feed.stat().st_size, (other / self.feed.name).stat().st_size)
        parked = self.root / "parked"
        stat, read = os.stat, os.read
        replaced = False

        def replace_after_path_stat(path, *args, **kw):
            nonlocal replaced
            observed = stat(path, *args, **kw)
            if path in (str(self.feed), self.feed.name) and not replaced:
                self.lane.rename(parked)
                other.rename(self.lane)
                replaced = True
            return observed

        def restore_after_read(fd, size):
            data = read(fd, size)
            if data and parked.exists():
                self.lane.rename(other)
                parked.rename(self.lane)
            return data

        # Compose two real OS operations at the previously unbound path-stat/read seam.
        for module, check in (
            (VERIFIER, lambda: VERIFIER.read_feed_records(str(self.feed))),
            (TEAM, lambda: TEAM.read_team_proposals(str(self.feed))),
        ):
            replaced = False
            with self.subTest(reader=module.__name__):
                with patch.object(os, "stat", side_effect=replace_after_path_stat), \
                     patch.object(os, "read", side_effect=restore_after_read):
                    result = check()
                self.assertTrue(replaced, "same-size file swap did not run")
                if isinstance(result, dict):
                    self.assertNotIn("req-b", result)
                    if not result.problem:
                        self.assertEqual(result, {"req-a": original})
                else:
                    # A team proposal from the switched file would be unsafe too.
                    proposals, problem = result
                    if not problem:
                        self.assertEqual(proposals, [original])
                    else:
                        self.assertIsNone(proposals)
                self.assertEqual(self.feed.read_bytes(), wire(original) + b"\n")
            original["kind"] = switched["kind"] = "team-create-request"
            self.write_native(original)
            (other / self.feed.name).write_bytes(wire(switched) + b"\n")

    @unittest.skipIf(os.name == "nt", "disposable parent swap uses POSIX rename semantics")
    def test_replaced_parent_holds_even_when_leaf_stat_matches(self):
        first = self.native_proposal()
        self.write_native(first)
        other = self.root / "other"
        other.mkdir()
        os.link(self.feed, other / self.feed.name)
        parked = self.root / "parked"
        inode = self.feed.stat().st_ino
        read = os.read
        for check in (VERIFIER.read_feed_records, TEAM.read_team_proposals):
            def read_and_replace(fd, size):
                data = read(fd, size)
                if data and os.fstat(fd).st_ino == inode and not parked.exists():
                    self.lane.rename(parked)
                    other.rename(self.lane)
                return data

            try:
                with patch.object(os, "read", side_effect=read_and_replace):
                    result = check()
                self.assertTrue(parked.is_dir(), "parent swap did not run")
                if isinstance(result, dict):
                    self.assertTrue(result.read_error)
                    self.assertFalse(result)
                else:
                    self.assertIsNone(result[0])
                    self.assertTrue(result[1])
            finally:
                if parked.exists():
                    self.lane.rename(other)
                    parked.rename(self.lane)

    @unittest.skipIf(os.name == "nt", "chat approval is POSIX-only")
    def test_append_during_read_preserves_ask_ttl_and_witness(self):
        now = team_fixture.NOW
        team_fixture.delivery([team_fixture.boot(now)])
        self.write_native(self.native_proposal())
        self.assertTrue(TEAM.open_ask(PROPOSAL, now=now)["ok"])
        ask = team_fixture.events("ask_opened")[0]
        feed_inode = self.feed.stat().st_ino
        read = os.read

        def append_at_eof(fd, size):
            data = read(fd, size)
            if not data and os.fstat(fd).st_ino == feed_inode:
                with self.feed.open("ab") as out:
                    out.write(wire(native_row("req-notification")) + b"\n")
            return data

        with patch.object(os, "read", side_effect=append_at_eof):
            for seconds in (1, 2):
                with self.subTest(seconds=seconds):
                    result = team_fixture.hissue("그래 만들어", now=now + seconds)
                    self.assertEqual(result["code"], "feed_unreadable")
                    self.assertFalse(result["ask_closed"])
                    self.assertNotIn("token", result)
        self.assertEqual(team_fixture.events("ask_opened"), [ask])
        self.assertEqual(team_fixture.events("ask_closed"), [])
        untrusted = TEAM.issue("그래 만들어", now=now + 3)
        self.assertEqual(untrusted["code"], "not_hook_caller")
        self.assertEqual(team_fixture.events("token_issued"), [])
        result = team_fixture.hissue("그래 만들어", now=ask["expires_at"])
        self.assertTrue(result["ok"], result)
        self.assertEqual(len(team_fixture.events("token_issued")), 1)


if __name__ == "__main__":
    unittest.addModuleCleanup(shutil.rmtree, team_fixture.TMP)
    unittest.main(verbosity=2)

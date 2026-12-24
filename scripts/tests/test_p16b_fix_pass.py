"""Row 25 deciding RED controls for the exact reviewed baseline and one fix pass."""

from datetime import datetime, timedelta, timezone
from pathlib import Path
import hashlib
import json
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch


BASE = "03f16e71d78bcbb6ef444281f12d710287bc61ec"
TREE = "ab221da3034e6b93baaf460d2b15c91b848a198a"
RUN = "stage-one-fixture"
NOW = datetime(2026, 12, 12, 2, tzinfo=timezone.utc)
HERE = Path(__file__).resolve().parent
NATIVE = HERE.parents[1] / "src/bin/cys/row25_carrier_tests.rs"
MOD = runpy.run_path(HERE / "p16b_boot_ab.py")


class Recorder:
    def __init__(self, gate):
        self.account = gate.get("A3643_ACCOUNT")
        self.config = gate.get("A3643_CONFIG")
        self.percent = 34
        self.events = []
        self.clock = NOW
        self.start_bound = 600_000
        self.request_bound = 42
        self.missing_meter = False
        self.meter_stamp = None
        self.receipts = {}
        self.registered = None

    def now(self):
        return self.clock

    def identity(self):
        return (self.account, self.config)

    def meter(self, checkpoint):
        self.events.append(("meter", checkpoint))
        if self.missing_meter:
            return None
        return {"identity": self.identity(), "checkpoint": checkpoint,
                "percent": self.percent, "at": self.meter_stamp or self.clock}

    def session_bound(self, _key, _arm):
        return self.start_bound

    def request_bound_for(self, _body):
        return self.request_bound

    def launch(self, session):
        self.events.append(("launch", session))

    def dispatch(self, handle, body):
        self.events.append(("dispatch", handle, body))

    def receipt(self, identifier):
        return self.receipts.get(identifier)

    def registration(self, _handle):
        return self.registered


class FixPass(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        for name in ("authority", "state", "policy/directives"):
            (self.root / name).mkdir(parents=True)
        self.adapter = Recorder(MOD)
        for what in ("socket.socket", "subprocess.Popen"):
            guard = patch(what, side_effect=AssertionError("provider or process call"))
            spy = guard.start()
            self.addCleanup(guard.stop)
            self.addCleanup(spy.assert_not_called)
        self.frame = {"lane": "base", "role": "master", "provider": "fixture", "profile": "local",
                      "model": "fixture", "pack_shape": "f" * 64, "generation": "once", "seat": 1}
        self.docs = {"soul.md": b"core\ndetail\n", "directives/MASTER_DIRECTIVE.md": b"master\ndetail\n"}
        for name, data in self.docs.items():
            (self.root / "policy" / name).write_bytes(data)
        entry = {"lane": "base", "role": "master"}
        for key, name, end in (("soul", "soul.md", 5), ("master", "directives/MASTER_DIRECTIVE.md", 7)):
            entry[key] = {"sha256": hashlib.sha256(self.docs[name]).hexdigest(), "ranges": [[0, end]]}
        self.manifest = json.dumps({"version": 1, "entries": [entry]})

    def authorized(self):
        profiles = {name: {**{k: v for k, v in self.frame.items() if k not in ("seat", "generation")},
                           "lane": lane} for name, lane in (("master", "dept-5"), ("ceo", "base"))}
        for name, fields in {
            "harness-tests": {"tip": BASE, "tree": TREE, "verdict": "PASS",
                              "manifest_sha256": hashlib.sha256(self.manifest.encode()).hexdigest(),
                              "case_keys": self.keys(), "carrier_profiles": profiles},
            "code-read": {"tip": BASE, "tree": TREE, "verdict": "PASS"},
            "run-go": {"tip": BASE, "run_id": RUN, "decision": "GO"},
        }.items():
            (self.root / "authority" / (name + ".json")).write_text(json.dumps(fields))

    def keys(self):
        return {name: tuple(f"{name}/{i}" for i in range(12)) for name in ("master", "ceo")}

    def stage(self):
        return MOD["StageOne"](self.root / "authority", self.root / "state", self.adapter,
                               run_id=RUN, tip=BASE, tree=TREE, case_keys=self.keys())

    def legacy(self, name):
        ledger = MOD["SpendLedger"](self.root / "legacy.sqlite", run_id=RUN, tip=BASE,
                                   config=self.root / "chosen", account="caller-chosen")
        ledger.sample(0, account=ledger.account, at=NOW, percent=34)
        return ledger.reserve(name, approval=MOD["Approval"](RUN, BASE, True, True, True),
                              config=ledger.config, account=ledger.account,
                              input_bound=100, at=NOW)

    def launched(self):
        return [event for event in self.adapter.events if event[0] == "launch"]

    def test_F1_authority_is_not_supplied_by_the_attempt(self):
        if "StageOne" not in MOD:
            self.assertNotEqual(self.legacy("forged"), "admitted", "caller chose account and approval")
            return
        gate = self.stage()
        attempt = ("master", "master/0", "A", "one")
        self.adapter.account = "wrong"
        self.authorized()
        self.assertNotEqual(gate.start(*attempt), "admitted")
        self.adapter.account = MOD["A3643_ACCOUNT"]
        self.adapter.config = "another-config"
        self.assertNotEqual(gate.start(*attempt), "admitted")
        self.adapter.config = MOD["A3643_CONFIG"]
        for name, foreign in (("harness-tests", {"tip": "other", "tree": TREE, "verdict": "PASS"}),
                              ("code-read", {"tip": BASE, "tree": "other", "verdict": "PASS"}),
                              ("run-go", {"tip": BASE, "run_id": "other", "decision": "GO"})):
            self.authorized()
            path = self.root / "authority" / (name + ".json")
            path.unlink()
            self.assertNotEqual(gate.start(*attempt), "admitted")
            path.write_text(json.dumps(foreign))
            self.assertNotEqual(gate.start(*attempt), "admitted")
        self.assertEqual(self.launched(), [])
        self.authorized()
        self.assertEqual(gate.start(*attempt), "admitted")
        self.assertEqual(len(self.launched()), 1)
        self.adapter.account = "changed-after-first"
        self.assertNotEqual(gate.start("master", "master/0", "B", "two"), "admitted")

    def test_F2_meter_and_durable_tsv_gate_each_admission(self):
        if "StageOne" not in MOD:
            self.assertNotEqual(self.legacy("no-tsv"), "admitted", "reservation admits without a durable TSV")
            return
        self.authorized()
        gate = self.stage()
        self.adapter.missing_meter = True
        self.assertNotEqual(gate.start("master", "master/0", "A", "one"), "admitted")
        self.adapter.missing_meter = False
        with patch("os.fsync", side_effect=OSError("durability fixture")):
            self.assertNotEqual(gate.start("master", "master/0", "A", "one"), "admitted")
        self.assertEqual(self.launched(), [])
        self.assertEqual(gate.start("master", "master/0", "A", "one"), "admitted")
        self.assertIn("\t0\t34\t0\n", gate.ledger_path.read_text())
        self.adapter.request_bound = 600_001
        self.assertNotEqual(gate.dispatch("one", "over"), "dispatched")
        self.assertFalse(any(event[0] == "dispatch" for event in self.adapter.events))
        self.adapter.request_bound = 42
        self.assertEqual(gate.dispatch("one", "bounded"), "dispatched")
        self.assertNotEqual(self.stage().start("master", "master/0", "B", "two"), "admitted")
        self.adapter.receipts["receipt"] = {"start": "one", "tokens": 600_001}
        self.assertEqual(gate.settle("receipt"), "input_limit")
        self.assertEqual(self.stage().start("ceo", "ceo/0", "A", "two"), "input_limit")
        self.assertFalse(gate.finalize())

    def test_F2_inclusive_stop_before_next_launch(self):
        if "StageOne" not in MOD:
            self.assertNotEqual(self.legacy("no-meter-source"), "admitted", "meter is supplied by the caller")
            return
        self.authorized()
        self.adapter.percent = 35
        gate = self.stage()
        self.assertEqual(gate.start("ceo", "ceo/0", "A", "one"), "hard_stop")
        self.assertIn("\t0\t35\t0\n", gate.ledger_path.read_text())
        self.adapter.percent = 1
        self.assertEqual(self.stage().start("ceo", "ceo/0", "A", "two"), "hard_stop")
        self.assertEqual(self.launched(), [])

    def test_F2_finalizer_requires_fresh_terminal_sample(self):
        if "StageOne" not in MOD:
            self.assertNotEqual(self.legacy("no-finalizer"), "admitted")
            return
        self.authorized()
        gate = self.stage()
        for role, cases in self.keys().items():
            for key in cases:
                for arm in ("A", "B"):
                    handle = f"{key}/{arm}"
                    self.adapter.clock += timedelta(seconds=1)
                    self.assertEqual(gate.start(role, key, arm, handle), "admitted")
                    self.adapter.receipts[handle] = {"start": handle, "tokens": 10}
                    self.adapter.clock += timedelta(seconds=1)
                    self.assertEqual(gate.settle(handle), "recorded")
        self.adapter.missing_meter = True
        self.assertFalse(gate.finalize())
        self.adapter.missing_meter = False
        self.adapter.meter_stamp = NOW
        self.assertFalse(gate.finalize())
        self.adapter.meter_stamp = None
        self.assertTrue(gate.finalize())
        self.assertTrue(self.stage().finalize())
        self.assertEqual([line.split("\t")[1:] for line in gate.ledger_path.read_text().splitlines()[1:]],
                         [[str(n), "34", str(n * 10)] for n in (0, 12, 24, 36, 48)])

    def test_F3_payload_receipt_is_issued_then_checked_at_each_consumer(self):
        origin = self.root / "policy"
        request = dict(self.frame)
        caller = {"frame": request, "source": str(origin),
                  "manifest_sha256": hashlib.sha256(self.manifest.encode()).hexdigest()}
        if "StageOne" not in MOD:
            result = MOD["prepare_carriers"](origin, caller, request, self.manifest)
            self.assertNotEqual(result["mode"], "B", "two caller frames and manifest digest admitted B")
            return
        gate = self.stage()
        self.authorized()
        self.assertEqual(gate.start("ceo", "ceo/0", "B", "one"), "admitted")
        self.assertEqual(gate.carriers("one", "stage", request)["mode"], "hold")
        self.adapter.registered = {"source": origin, "frame": request, "manifest": self.manifest}
        self.assertEqual(gate.carriers("one", "stage", request)["mode"], "B")
        for phase in ("stage", "composer", "hook", "adoption"):
            self.assertEqual(gate.carriers("one", phase, request)["mode"], "B")
            self.assertEqual(gate.carriers("one", phase, {**request, "generation": "stale"})["mode"], "A")
            file = origin / "soul.md"
            file.write_bytes(b"new readable policy\n")
            fallback = gate.carriers("one", phase, request)
            self.assertEqual(fallback["mode"], "A")
            self.assertEqual(fallback["documents"]["soul.md"], "new readable policy\n")
            file.unlink()
            self.assertEqual(gate.carriers("one", phase, request)["mode"], "hold")
            file.write_bytes(self.docs["soul.md"])
        self.adapter.registered["manifest"] = self.manifest + " "
        self.assertEqual(gate.carriers("one", "hook", request)["mode"], "A")
        frame = {**request, "profile": "unreviewed"}
        self.adapter.registered.update(frame=frame, manifest=self.manifest)
        self.assertEqual(gate.carriers("one", "hook", frame)["mode"], "A")

    def test_F4_repeated_or_unbound_receipts_cannot_qualify(self):
        meter = MOD["Meter"](100, 0, 10, 400)
        a = MOD["ArmResult"](MOD["Verdict"](True), meter, meter, True)
        b = MOD["ArmResult"](MOD["Verdict"](True), MOD["Meter"](80, 0, 10, 400), meter, True)
        old = [(a, b)] * 12
        if "decision_for" not in MOD:
            self.assertEqual(MOD["disposition"](old), ("A", "incomplete"),
                             "one repeated pair qualified")
            return
        self.assertEqual(MOD["decision_for"](self.keys()["master"], old), ("A", "incomplete"))
        records = []
        for key in self.keys()["master"]:
            for arm, value in (("A", a), ("B", b)):
                origin = MOD["ObservationOrigin"](key, arm, f"{key}-{arm}", "fresh")
                records.append(MOD["ArmProof"](origin, origin, origin, False, None, value))
        def decide(values):
            return MOD["decision_for"](self.keys()["master"], values)
        self.assertEqual(decide(records), ("B", "eligible"))
        self.assertEqual(decide(records[:-2] + records[:2]), ("A", "incomplete"))
        from dataclasses import replace
        origin = replace(records[-2].origin, start=records[0].origin.start)
        duplicated_start = MOD["ArmProof"](origin, origin, origin, False, None, a)
        self.assertEqual(decide([*records[:-2], duplicated_start, records[-1]]), ("A", "incomplete"))
        self.assertEqual(decide([*records[:-1], replace(records[-1], hook_required=True)]), ("A", "incomplete"))
        self.assertEqual(decide([*records[:-1], replace(records[-1], meter_origin=records[0].origin)]),
                         ("A", "incomplete"))

    def test_F4_stopped_tuple_cannot_reserve_after_reopen(self):
        if "StageOne" not in MOD:
            self.assertNotEqual(self.legacy("after-stop"), "admitted", "reservations do not consult tuple stop")
            return
        self.authorized()
        gate = self.stage()
        self.assertEqual(gate.start("master", "master/0", "B", "one"), "admitted")
        self.adapter.receipts["receipt"] = {"start": "one", "tokens": 10, "critical": True}
        self.assertEqual(gate.settle("receipt"), "recorded")
        self.assertEqual(self.stage().start("master", "master/1", "A", "two"), "tuple_stopped")
        self.assertEqual(self.stage().start("ceo", "ceo/0", "A", "three"), "admitted")
        self.assertEqual(len(self.launched()), 2)

    def test_F4_retry_preserves_charged_starts_and_an_observed_failure(self):
        if "StageOne" not in MOD:
            self.assertNotEqual(self.legacy("independent-retry"), "admitted")
            return
        self.authorized()
        gate = self.stage()
        self.assertEqual(gate.start("master", "master/0", "A", "first"), "admitted")
        self.adapter.receipts["one"] = {"start": "first", "tokens": 30,
                                        "invalid_harness": True, "observed": False}
        self.assertEqual(gate.settle("one"), "recorded")
        self.assertEqual(self.stage().start("master", "master/0", "A", "retry"), "admitted")
        self.adapter.receipts["two"] = {"start": "retry", "tokens": 50,
                                        "invalid_harness": True, "observed": True, "passed": False}
        self.assertEqual(gate.settle("two"), "recorded")
        self.assertEqual(self.stage().settle("two"), "duplicate")
        self.assertEqual(self.stage().start("master", "master/0", "A", "again"), "duplicate")
        self.assertEqual(len(self.launched()), 2)
        with gate._change() as state:
            self.assertEqual((len(state["attempts"]), state["spent"]), (2, 80))

    def test_F5_empty_hook_and_ambiguous_adoption_need_a_receipt_or_hold(self):
        if "delivery_proven" not in MOD:
            c07 = NATIVE.read_text().split("fn row25_c07_", 1)[1].split("fn row25_c08_", 1)[0]
            self.assertIn("context.is_empty()", c07, "the pinned C07 accepts an empty context hook")
            return
        valid = [{"kind": "hook", "phase": "fresh", "body": "hook"},
                 {"kind": "submit", "phase": "fresh", "body": "body", "verify": "marker"}]
        self.assertTrue(MOD["delivery_proven"]("fresh", "hook", "body", "marker", valid))
        self.assertFalse(MOD["delivery_proven"]("fresh", "hook", "body", "marker", valid[1:]))
        self.assertFalse(MOD["delivery_proven"]("fresh", "hook", "body", "marker", [*valid, valid[1]]))
        held = [{"kind": "held", "phase": "adopt", "reason": "ambiguous"}]
        self.assertTrue(MOD["delivery_proven"]("adopt", "cli", "restore", "marker", held, ambiguous=True))
        self.assertFalse(MOD["delivery_proven"]("adopt", "cli", "restore", "marker", held + valid[1:], ambiguous=True))


if __name__ == "__main__":
    if sys.argv[1:] == ["--native-carrier-fixture"]:
        observed = json.load(sys.stdin)
        registration = observed.get("registration")
        source = observed["source"]
        request = observed["request"]
        if registration is None:
            selected = MOD["_prepare_carriers"](source, None, request, None)
        elif registration["source"] != source:
            selected = {"mode": "hold", "reason": "unbound_fixture_source", "documents": {}}
        elif (registration["frame"]["role"] != "master"
              or registration["frame"]["lane"] not in ("base", "dept-5")):
            selected = MOD["_prepare_carriers"](source, None, request, None)
        else:
            with tempfile.TemporaryDirectory() as sandbox:
                root = Path(sandbox)
                authority = root / "authority"
                authority.mkdir()
                keys = {name: [f"{name}/{i}" for i in range(12)] for name in ("master", "ceo")}
                fixture_tuple = "master" if registration["frame"]["lane"] == "dept-5" else "ceo"
                profiles = {fixture_tuple: {k: v for k, v in registration["frame"].items()
                                            if k not in ("seat", "generation")}}
                marks = {
                    "harness-tests": {"tip": BASE, "tree": TREE, "verdict": "PASS",
                                      "manifest_sha256": registration["manifest_sha256"],
                                      "case_keys": keys, "carrier_profiles": profiles},
                    "code-read": {"tip": BASE, "tree": TREE, "verdict": "PASS"},
                    "run-go": {"tip": BASE, "run_id": RUN, "decision": "GO"},
                }
                for name, proof in marks.items():
                    (authority / (name + ".json")).write_text(json.dumps(proof))
                adapter = Recorder(MOD)
                adapter.registered = {**registration, "manifest": observed.get("manifest")}
                stage = MOD["StageOne"](authority, root, adapter, run_id=RUN,
                                        tip=BASE, tree=TREE, case_keys=keys)
                stage.start(fixture_tuple, fixture_tuple + "/0", "B", "fixture")
                selected = stage.carriers("fixture", "stage", request)
                if selected["mode"] == "B":
                    selected = stage.carriers("fixture", observed.get("phase", "composer"), request)
        print(json.dumps(selected))
    else:
        unittest.main(verbosity=2)

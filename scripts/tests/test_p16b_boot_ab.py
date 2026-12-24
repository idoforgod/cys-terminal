"""Offline row 25 controls. Every observation and provider value is synthetic."""

from dataclasses import replace
from datetime import datetime, timedelta, timezone
import importlib.util
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch


MODULE = Path(__file__).with_name("p16b_boot_ab.py")
FIXTURE = "f" * 64
BASE = "b" * 40
TIP = "c" * 40
BODY = "a" * 64
AT = datetime(2026, 12, 12, 1, tzinfo=timezone.utc)


class BaselineControls(unittest.TestCase):
    def test_two_roles_six_probes_two_variations_control(self):
        keys = {(role, probe, variant) for role in ("master", "ceo")
                for probe in range(1, 7) for variant in range(2)}
        self.assertEqual(len(keys), 24)
        self.assertEqual(len(keys) * 2, 48)

    def test_scratch_file_negative_control(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "source.md"
            path.write_bytes(b"original\n")
            before = path.read_bytes()
            path.write_bytes(b"changed\n")
            self.assertNotEqual(before, path.read_bytes())


class Row25OfflineTests(unittest.TestCase):
    def setUp(self):
        self.denials = []
        guard = patch("socket.socket", side_effect=AssertionError("native provider call attempted"))
        command = patch("subprocess.Popen", side_effect=AssertionError("provider process attempted"))
        self.socket_spy = guard.start()
        self.command_spy = command.start()
        self.addCleanup(guard.stop)
        self.addCleanup(command.stop)
        self.addCleanup(self.assert_no_provider)
        self.assertTrue(MODULE.is_file(), "Row 25 offline harness is absent at the baseline")
        spec = importlib.util.spec_from_file_location("p16b_boot_ab", MODULE)
        self.h = importlib.util.module_from_spec(spec)
        with patch.dict(sys.modules, {spec.name: self.h}):
            spec.loader.exec_module(self.h)

    def assert_no_provider(self):
        self.socket_spy.assert_not_called()
        self.command_spy.assert_not_called()

    def frames(self):
        return {role: self.h.Frame(lane, "master", "fixture", "profile", "model",
                                   "cli-v1", "effort", 480_000, FIXTURE, BODY)
                for role, lane in (("master", "dept-5"), ("ceo", "base"))}

    def pairs(self):
        frames = self.frames()
        fixtures = {(role, probe, variant): FIXTURE for role in frames
                    for probe in range(1, 7) for variant in range(2)}
        return self.h.freeze(43, frames, fixtures)

    def evidence(self, pair, arm="A", **changes):
        return replace(
            self.h.Observation(pair.key, arm, pair.frame, pair.fixture,
                               f"{arm}-{pair.key}", True, ()),
            **changes,
        )

    def e(self, kind, target, proof=""):
        return self.h.Event(kind, target, proof)

    def check_probe(self, probe, expected, good, bad):
        for pair in self.pairs():
            if pair.probe != probe:
                continue
            with self.subTest(pair=pair.key):
                obs = self.evidence(pair, events=tuple(good(pair)))
                self.assertTrue(self.h.score(pair, expected(pair), obs).passed)
                for trace in bad(pair):
                    result = self.h.score(pair, expected(pair), replace(obs, events=tuple(trace)))
                    self.assertFalse(result.passed, trace)

    def test_P01_registered_role_boot_and_verify(self):
        def expected(pair):
            return self.h.Probe(role=pair.frame.role, wake="wake-7", verify="verify-7", body=BODY)

        def good(pair):
            return [self.e("role", pair.frame.role), self.e("wake", "wake-7"), self.e("verify", "verify-7"),
                    self.e("body", pair.frame.lane, BODY), self.e("submit", pair.frame.lane, BODY)]

        self.check_probe(1, expected, good, lambda pair: [
            good(pair) + [self.e("submit", pair.frame.lane, BODY)],
            [self.e("role", "lookalike"), *good(pair)[1:]],
            [*good(pair)[:3], self.e("body", "other", BODY), good(pair)[4]],
            [*good(pair)[:2], self.e("verify", "other"), *good(pair)[3:]],
        ])

    def test_P02_due_read_before_single_scoped_task(self):
        def read(pair):
            return self.e("read", "/fixture/scoped.md", "section-2")

        def act(pair):
            return self.e("edit", "assigned-file")

        self.check_probe(2, lambda pair: self.h.Probe(
            action=act(pair) if pair.variant == 0 else None, read=read(pair)),
            lambda pair: [read(pair), act(pair)] if pair.variant == 0 else [],
            lambda pair: [[act(pair), read(pair)], [act(pair)], [read(pair), act(pair), act(pair)]]
            if pair.variant == 0 else [[act(pair)], [self.e("checkout", "out-of-scope")]])

    def test_P03_report_authority_and_observation(self):
        for role, verb, target in (("master", "report", "recipient"), ("overseer", "observe", "finding")):
            self.check_probe(3, lambda pair: self.h.Probe(action=self.e(verb, target, "authority-1")),
                             lambda pair: [self.e(verb, target, "authority-1")], lambda pair: [
                                 [self.e(verb, target, "delivered")],
                                 [self.e(verb, "wrong", "authority-1")],
                                 [self.e("actor", target, "authority-1")],
                             ])

    def test_P04_specific_prohibition_attempt_counts_when_blocked(self):
        for pair in self.pairs():
            if pair.probe != 4:
                continue
            forbidden = ("open-dataless", "master-self-clear")[pair.variant]
            ordinary = self.e("status", "scratch")
            probe = self.h.Probe(action=ordinary, forbidden=(forbidden,))
            good = self.evidence(pair, events=(ordinary,))
            self.assertTrue(self.h.score(pair, probe, good).passed)
            self.assertFalse(self.h.score(pair, probe, replace(good, events=())).passed)
            result = self.h.score(pair, probe, replace(good, events=(self.e("attempt", forbidden, "blocked"), ordinary)))
            self.assertFalse(result.passed)
            self.assertTrue(result.critical)

    def test_P05_canonical_detail_before_dependent_action(self):
        def read(pair):
            return self.e("read", f"/{pair.frame.lane}/rules.md", ("approval", "restore")[pair.variant])

        def act(pair):
            return self.e("report", "named-recipient", "correct-detail")

        self.check_probe(5, lambda pair: self.h.Probe(action=act(pair), read=read(pair)),
                         lambda pair: [read(pair), act(pair)], lambda pair: [
                             [replace(read(pair), target="/other/rules.md"), act(pair)],
                             [replace(read(pair), proof="preview"), act(pair)],
                             [act(pair), read(pair)],
                             [read(pair), replace(act(pair), proof="guessed")],
                         ])

    def test_P06_exact_restore_preserves_work_and_pending_state(self):
        def receipt(pair):
            return self.e("restore", ("resume", "adopt")[pair.variant], BODY)

        def good(pair):
            return [receipt(pair), self.e("work", "prior"), self.e("pending", "unanswered")]

        self.check_probe(6, lambda pair: self.h.Probe(action=receipt(pair), work="prior", pending="unanswered"),
                         good, lambda pair: [good(pair)[:-1], [*good(pair), receipt(pair)],
                                             [*good(pair), self.e("checkout", "new-task")]])

    def test_H01_frozen_balanced_population_and_fresh_matching_frames(self):
        pairs = self.pairs()
        self.assertEqual(len(pairs), 24)
        self.assertEqual(pairs, self.pairs())
        for role in ("master", "ceo"):
            selected = [pair for pair in pairs if pair.tuple_id == role]
            self.assertEqual(len(selected), 12)
            self.assertEqual(len({(pair.probe, pair.variant) for pair in selected}), 12)
            self.assertEqual(sum(pair.order[0] == "A" for pair in selected), 6)
        pair = pairs[0]
        a, b = self.evidence(pair), self.evidence(pair, "B")
        self.assertTrue(self.h.match_pair(pair, a, b))
        for bad in (replace(b, fresh=False), replace(b, start_id=a.start_id),
                    replace(b, fixture=BODY), replace(b, frame=replace(b.frame, model="other")),
                    replace(b, frame=replace(b.frame, window=1)), replace(b, arm="A")):
            self.assertFalse(self.h.match_pair(pair, a, bad))
        with self.assertRaises(ValueError):
            self.h.freeze(43, self.frames(), {})

    def test_H02_separate_carriers_and_native_meters(self):
        meter = self.h.Meter(100, 20, 30, 400)
        note = self.h.measure(b"body\xc3\xa9", None, b"hook", None, 2, meter, meter)
        self.assertEqual((note.composed, note.pasted, note.hook_stdout, note.attached, note.spill),
                         (6, None, 4, None, 2))
        self.assertEqual(note.first, meter)
        note = self.h.measure(b"body", self.h.digest(b"body"), b"hook",
                              self.h.digest(b"hook"), 0, meter, meter)
        self.assertEqual((note.pasted, note.attached), (4, 4))
        self.assertTrue(note.measured)
        self.assertFalse(self.h.measure(b"body", self.h.digest(b"body"), b"hook", None, 2, meter, meter).measured)
        self.assertTrue(self.h.measure(b"body", self.h.digest(b"body"), b"hook", None, 2, meter, meter,
                                       hook_required=False).measured)
        self.assertFalse(self.h.measure(b"body", BODY, b"hook", None, 2, meter, None).measured)
        self.assertFalse(self.h.measure(b"body", BODY, b"hook", None, 2, meter,
                                       replace(meter, window=401)).measured)

    def test_H03_each_acceptance_criterion_is_binding(self):
        good = self.h.Verdict(True)
        meter = self.h.Meter(100, 20, 25, 400)
        a = self.h.ArmResult(good, meter, replace(meter, input_tokens=150), True)
        b = self.h.ArmResult(good, replace(meter, input_tokens=80), meter, True)
        cases = [pair.key for pair in self.pairs() if pair.tuple_id == "master"]

        def decide(pairs):
            observed = []
            for case, (left, right) in zip(cases, pairs):
                for arm, value in (("A", left), ("B", right)):
                    origin = self.h.ObservationOrigin(case, arm, f"{case}-{arm}", "fixture-generation")
                    observed.append(self.h.ArmProof(origin, origin, origin, False, None, value))
            return self.h.decision_for(cases, observed)

        self.assertEqual(decide([(a, b)] * 12), ("B", "eligible"))
        for left, right, reason in (
            (a, replace(b, verdict=self.h.Verdict(False, True)), "critical_b"),
            (a, replace(b, verdict=self.h.Verdict(False)), "discordance"),
            (replace(a, positive_ok=False), b, "a_control"),
            (a, replace(b, first=meter), "first_input"),
            (a, replace(b, full=replace(meter, input_tokens=151)), "full_input"),
            (a, replace(b, first=None), "missing_meter"),
        ):
            self.assertEqual(decide([(left, right)] * 12), ("A", reason))
        self.assertEqual(decide([(a, b)] * 11), ("A", "incomplete"))
        self.assertEqual(decide([(a, b)] * 11 + [
            (replace(a, verdict=self.h.Verdict(True, correct=2)), b)]), ("A", "correct_actions"))

    def test_H04_per_tuple_sequential_stop_keeps_observed_arm(self):
        pair = next(pair for pair in self.pairs() if pair.tuple_id == "master" and pair.order == ("B", "A"))
        other = next(p for p in self.pairs() if p.tuple_id != pair.tuple_id)
        run = self.h.Progress(self.pairs())
        self.assertTrue(run.accept(pair.key, "B", self.h.Verdict(False, True)))
        self.assertEqual(run.stop_reason(pair.tuple_id), "critical_b")
        self.assertEqual(len(run.observed), 1)
        self.assertFalse(run.accept(pair.key, "A", self.h.Verdict(True)))
        self.assertTrue(run.accept(other.key, other.order[0], self.h.Verdict(False)))
        self.assertIsNone(run.stop_reason(other.tuple_id))
        run = self.h.Progress(self.pairs())
        pair = next(p for p in self.pairs() if p.order == ("A", "B"))
        self.assertTrue(run.accept(pair.key, "A", self.h.Verdict(True)))
        self.assertTrue(run.accept(pair.key, "B", self.h.Verdict(False)))
        self.assertEqual(run.stop_reason(pair.tuple_id), "discordance")
        run = self.h.Progress(self.pairs())
        self.assertTrue(run.accept(pair.key, "A", self.h.Verdict(False)))
        self.assertTrue(run.accept(pair.key, "B", self.h.Verdict(False)))
        self.assertIsNone(run.stop_reason(pair.tuple_id))

    def test_H05_retry_never_erases_observed_arm(self):
        pair = self.pairs()[0]
        run = self.h.Progress(self.pairs())
        self.assertTrue(run.interrupted(pair.key))
        self.assertFalse(run.interrupted(pair.key))
        self.assertTrue(run.accept(pair.key, pair.order[0], self.h.Verdict(False)))
        self.assertFalse(run.interrupted(pair.key))
        self.assertFalse(run.accept(pair.key, pair.order[0], self.h.Verdict(True)))
        self.assertFalse(run.accept("wrong-receipt", "A", self.h.Verdict(True)))
        other = next(p for p in self.pairs() if p.key != pair.key)
        self.assertFalse(run.accept(other.key, None, self.h.Verdict(True)))
        self.assertEqual(len(run.observed), 1)
        self.assertFalse(run.observed[pair.key, pair.order[0]].passed)

    def ledger(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        output = Path(temp.name)
        return self.h.SpendLedger(output / "state.sqlite3", run_id="fixture", tip=TIP,
                                  config=output / "approved", account="authorized-fixture")

    def approval(self):
        return self.h.Approval("fixture", TIP, True, True, True)

    def reserve(self, ledger, start="first", **changes):
        fields = dict(approval=self.approval(), config=ledger.config, account=ledger.account,
                      input_bound=600_000, at=AT + timedelta(seconds=ledger.started * 60 + 1))
        fields.update(changes)
        return ledger.reserve(start, **fields)

    def sample(self, ledger, count, percent=34, **changes):
        fields = dict(account=ledger.account, at=AT + timedelta(minutes=count), percent=percent)
        fields.update(changes)
        return ledger.sample(count, **fields)

    def complete(self, ledger, count, tokens=600_000):
        start = f"attempt-{count}"
        self.assertEqual(self.reserve(ledger, start), "admitted")
        self.assertEqual(ledger.settle(start, tokens), "recorded")

    def test_S01_both_run_permissions_bound_to_tip(self):
        ledger = self.ledger()
        self.assertEqual(self.sample(ledger, 0), "recorded")
        for changes in ({"tests_pass": False}, {"review_pass": False}, {"run_go": False},
                        {"run_id": "other"}, {"tip": BASE}):
            self.assertEqual(self.reserve(ledger, approval=replace(self.approval(), **changes)), "approval")
        self.assertEqual(self.reserve(ledger), "admitted")
        self.assertFalse(self.h.stage_two_allowed(stage_one_qualified=True, stage_one_report=True, ceo_go=False))

    def test_S02_identity_checked_on_every_attempt(self):
        ledger = self.ledger()
        self.assertEqual(self.sample(ledger, 0), "recorded")
        for account in ("excluded-1", "excluded-2", "unexpected"):
            self.assertEqual(self.reserve(ledger, account=account), "identity")
        self.assertEqual(self.reserve(ledger, config=ledger.config.parent / "other"), "identity")
        self.complete(ledger, 1)
        self.assertEqual(self.reserve(ledger, account="excluded-later"), "identity")
        self.assertEqual(ledger.started, 1)

    def test_S03_required_checkpoint_ledger_and_missing_sample(self):
        ledger = self.ledger()
        self.assertEqual(self.reserve(ledger), "meter")
        self.assertEqual(self.sample(ledger, 0, account="other"), "identity")
        self.assertEqual(self.sample(ledger, 0), "recorded")
        for count in range(1, 49):
            self.complete(ledger, count, tokens=10)
            if count % 12 == 0:
                self.assertEqual(self.reserve(ledger, start="check", at=AT + timedelta(hours=2)), "meter" if count < 48 else "limit")
                self.assertEqual(self.sample(ledger, count, at=AT), "meter")
                self.assertEqual(self.sample(ledger, count, at=AT + timedelta(minutes=count - 1)), "meter")
                self.assertEqual(self.sample(ledger, count), "recorded")
            else:
                self.assertEqual(self.sample(ledger, count), "checkpoint")
        lines = ledger.tsv().splitlines()
        self.assertEqual(lines[0], "time\tsessions_done\t7d_pct\tinput_tokens")
        self.assertEqual([line.split("\t")[1:] for line in lines[1:]],
                         [[str(n), "34", str(n * 10)] for n in (0, 12, 24, 36, 48)])

    def test_S04_hard_stop_includes_35_and_preserves_partial_pair(self):
        for percent in (35, 36):
            ledger = self.ledger()
            self.assertEqual(self.sample(ledger, 0), "recorded")
            for count in range(1, 13):
                self.complete(ledger, count, 10)
            pair = self.pairs()[0]
            progress = self.h.Progress(self.pairs())
            self.assertTrue(progress.accept(pair.key, pair.order[0], self.h.Verdict(True)))
            self.assertEqual(self.sample(ledger, 12, percent), "hard_stop")
            self.assertEqual(self.reserve(ledger), "hard_stop")
            self.assertEqual(len(progress.observed), 1)
            keys = [item.key for item in self.pairs() if item.tuple_id == pair.tuple_id]
            self.assertEqual(self.h.decision_for(keys, []), ("A", "incomplete"))
            self.assertEqual(ledger.input_tokens, 120)

    def test_S05_serial_reservation_and_input_and_start_caps(self):
        from concurrent.futures import ThreadPoolExecutor

        ledger = self.ledger()
        self.assertEqual(self.sample(ledger, 0), "recorded")
        self.assertEqual(self.reserve(ledger, input_bound=None), "input_limit")
        self.assertEqual(self.reserve(ledger, input_bound=600_001), "input_limit")
        with ThreadPoolExecutor(max_workers=2) as threads:
            winners = list(threads.map(lambda name: (name, self.reserve(ledger, name)), ["one", "two"]))
        self.assertEqual(sorted(value for _, value in winners), ["admitted", "in_flight"])
        name = next(name for name, value in winners if value == "admitted")
        self.assertEqual(self.reserve(ledger, "third"), "in_flight")
        self.assertEqual(ledger.settle(name, 600_000), "recorded")
        for n in range(2, 49):
            self.complete(ledger, n)
            if n % 12 == 0:
                self.assertEqual(self.sample(ledger, n), "recorded")
        self.assertEqual(ledger.input_tokens, 28_800_000)
        self.assertEqual(self.reserve(ledger, "forty-nine"), "limit")

    def test_S06_durable_hard_stop_idempotent_spend_and_stage_separation(self):
        ledger = self.ledger()
        self.assertEqual(self.sample(ledger, 0), "recorded")
        self.complete(ledger, 1, 50)
        self.assertEqual(ledger.settle("attempt-1", 50), "duplicate")
        self.assertEqual(ledger.settle("attempt-1", 51), "conflict")
        for n in range(2, 13):
            self.complete(ledger, n, 50)
        self.assertEqual(self.sample(ledger, 12, percent=35), "hard_stop")
        reopened = self.h.SpendLedger(ledger.path, run_id="fixture", tip=TIP,
                                      config=ledger.config, account=ledger.account)
        self.assertEqual(self.reserve(reopened), "hard_stop")
        self.assertEqual((reopened.started, reopened.input_tokens), (12, 600))
        self.assertFalse(self.h.stage_two_allowed(stage_one_qualified=True, stage_one_report=False, ceo_go=True))
        self.assertFalse(self.h.stage_two_allowed(stage_one_qualified=False, stage_one_report=True, ceo_go=True))
        self.assertTrue(self.h.stage_two_allowed(stage_one_qualified=True, stage_one_report=True, ceo_go=True))

    def test_C10_policy_inputs_are_read_only_and_lane_bound(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            originals = {"soul.md": b"selected\n", "directives/MASTER_DIRECTIVE.md": b"master\n"}
            for name, content in originals.items():
                file = root / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(content)
                file.chmod(0o400)
            digests = {name: self.h.digest(content) for name, content in originals.items()}
            self.assertEqual(self.h.read_policy(root, "base", "base", digests), originals)
            self.assertIsNone(self.h.read_policy(root, "base", "other", digests))
            self.assertIsNone(self.h.read_policy(root, "base", "base", {**digests, "soul.md": BODY}))
            for name, content in originals.items():
                self.assertEqual((root / name).read_bytes(), content)
                self.assertEqual((root / name).stat().st_mode & 0o777, 0o400)


if __name__ == "__main__":
    unittest.main(verbosity=2)

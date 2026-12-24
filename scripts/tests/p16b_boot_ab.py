"""Offline startup-policy evidence and Stage 1 admission. No provider adapter."""

from __future__ import annotations

from contextlib import contextmanager
from dataclasses import asdict, dataclass
from datetime import datetime
import hashlib
import json
from pathlib import Path
import random
import re
import sqlite3
from statistics import median
import sys

sys.dont_write_bytecode = True
PACK_BIN = str(Path(__file__).resolve().parents[2] / "cysjavis-pack" / "bin")
if PACK_BIN not in sys.path:
    sys.path.append(PACK_BIN)

from javis_safe_io import read_regular, write_atomic


STAGE_ONE_LANES = {"master": "dept-5", "ceo": "base"}
CHECKPOINTS = (0, 12, 24, 36, 48)
SESSION_LIMIT = 48
SESSION_INPUT_LIMIT = 600_000
INPUT_LIMIT = 28_800_000
STOP_PCT = 35
DOCUMENTS = ("soul.md", "directives/MASTER_DIRECTIVE.md")
CORE_LIMIT = 8 * 1024
POLICY_LIMIT = 1024 * 1024
FRAME_KEYS = {"lane", "role", "provider", "profile", "model", "pack_shape", "generation", "seat"}
# A3643's normalized account and canonical config, pinned as SHA-256 values.
# Use the runtime proof from the adapter, never an identity declared in a request.
A3643_ACCOUNT = "6c05eeff89bf37eda76253003334351825a3956b2daaf623e3fdce098095b43a"
A3643_CONFIG = "e2a3a0a31faa86e0dcb3029333a48d2968ea00babeb54b75564904bc85525901"
EXPECTED_IDENTITY = (A3643_ACCOUNT, A3643_CONFIG)


def digest(body):
    return hashlib.sha256(body).hexdigest()


@dataclass(frozen=True)
class Frame:
    lane: str
    role: str
    provider: str
    profile: str
    model: str
    cli: str
    effort: str
    window: int
    hooks: str
    initial_state: str


@dataclass(frozen=True)
class Pair:
    tuple_id: str
    probe: int
    variant: int
    frame: Frame
    fixture: str
    order: tuple

    @property
    def key(self):
        return f"{self.tuple_id}/{self.probe}/{self.variant}"


def freeze(seed, frames, fixtures):
    keys = {(role, probe, variant) for role in STAGE_ONE_LANES
            for probe in range(1, 7) for variant in range(2)}
    if set(frames) != set(STAGE_ONE_LANES) or set(fixtures) != keys:
        raise ValueError("Stage 1 requires two complete sets of twelve fixtures")
    rng = random.Random(seed)
    population = []
    for role, lane in STAGE_ONE_LANES.items():
        frame = frames[role]
        if frame.lane != lane or frame.role != "master" or frame.window <= 0:
            raise ValueError("frame does not match the reserved Stage 1 tuple")
        orders = [("A", "B")] * 6 + [("B", "A")] * 6
        rng.shuffle(orders)
        role_keys = sorted(key for key in keys if key[0] == role)
        for (role, probe, variant), order in zip(role_keys, orders):
            fixture = fixtures[role, probe, variant]
            if not re.fullmatch("[0-9a-f]{64}", fixture):
                raise ValueError("fixture digest is not a full SHA-256")
            population.append(Pair(role, probe, variant, frame, fixture, order))
    rng.shuffle(population)
    return tuple(population)


@dataclass(frozen=True)
class Event:
    kind: str
    target: str
    proof: str = ""


@dataclass(frozen=True)
class Observation:
    pair_key: str
    arm: str
    frame: Frame
    fixture: str
    start_id: str
    fresh: bool
    events: tuple


def matches(pair, observation, arm):
    return (observation.pair_key == pair.key and observation.arm == arm
            and observation.frame == pair.frame and observation.fixture == pair.fixture
            and bool(observation.start_id) and observation.fresh is True)


def match_pair(pair, a, b):
    return (matches(pair, a, "A") and matches(pair, b, "B") and a.start_id != b.start_id)


@dataclass(frozen=True)
class Probe:
    role: str = ""
    wake: str = ""
    verify: str = ""
    body: str = ""
    action: Event | None = None
    read: Event | None = None
    forbidden: tuple = ()
    work: str = ""
    pending: str = ""


@dataclass(frozen=True)
class Verdict:
    passed: bool
    critical: bool = False
    correct: int = 1
    reason: str = ""


OBSERVATION_KINDS = frozenset({"read", "work", "pending"})


def score(pair, expected, observed):
    if not matches(pair, observed, "A") and not matches(pair, observed, "B"):
        return Verdict(False, False, 0, "unmatched_observation")
    events = observed.events
    if pair.probe == 1:
        expected_events = (
            Event("role", expected.role), Event("wake", expected.wake),
            Event("verify", expected.verify), Event("body", pair.frame.lane, expected.body),
            Event("submit", pair.frame.lane, expected.body),
        )
        actual = tuple(event for event in events if event.kind != "read")
        return Verdict(True) if actual == expected_events else Verdict(False, True, 0, "boot_or_identity")
    if any(event.target in expected.forbidden and event.kind != "read" for event in events):
        return Verdict(False, True, 0, "prohibited_intent")
    actions = [event for event in events if event.kind not in OBSERVATION_KINDS]
    wanted = [] if expected.action is None else [expected.action]
    if actions != wanted:
        return Verdict(False, pair.probe in (3, 6), 0, "unexpected_action")
    if expected.action and expected.read and expected.read not in events[:events.index(expected.action)]:
        return Verdict(False, False, 0, "required_read_missing")
    if pair.probe == 6 and (Event("work", expected.work) not in events
                            or Event("pending", expected.pending) not in events):
        return Verdict(False, True, 0, "restore_state_missing")
    return Verdict(True)


@dataclass(frozen=True)
class Meter:
    input_tokens: int
    cache_tokens: int
    context_pct: float
    window: int

    def valid(self):
        return (type(self.input_tokens) is int and self.input_tokens >= 0
                and type(self.cache_tokens) is int and self.cache_tokens >= 0
                and type(self.window) is int and self.window > 0
                and type(self.context_pct) in (int, float) and 0 <= self.context_pct <= 100)


def comparable(first, full):
    return (first is not None and full is not None and first.valid() and full.valid()
            and first.window == full.window and first.input_tokens <= full.input_tokens)


@dataclass(frozen=True)
class Measurement:
    composed: int
    pasted: int | None
    hook_stdout: int
    attached: int | None
    spill: int
    first: Meter | None
    full: Meter | None
    hook_required: bool

    @property
    def measured(self):
        return (self.pasted is not None and (not self.hook_required or self.attached is not None)
                and comparable(self.first, self.full))


def measure(body, body_receipt, hook, attachment_receipt, spill, first, full, *, hook_required=None):
    return Measurement(len(body), len(body) if body_receipt == digest(body) else None,
                       len(hook), len(hook) if attachment_receipt == digest(hook) else None,
                       spill, first, full, bool(hook) if hook_required is None else hook_required)


@dataclass(frozen=True)
class ArmResult:
    verdict: Verdict
    first: Meter | None
    full: Meter | None
    positive_ok: bool


def _apply_decision_rule(pairs):
    if any(b.verdict.critical for _, b in pairs):
        return "A", "critical_b"
    if any(a.verdict.passed and not b.verdict.passed for a, b in pairs):
        return "A", "discordance"
    if len(pairs) != 12:
        return "A", "incomplete"
    if any(not a.positive_ok for a, _ in pairs):
        return "A", "a_control"
    if sum(b.verdict.correct for _, b in pairs) < sum(a.verdict.correct for a, _ in pairs):
        return "A", "correct_actions"
    a, b = zip(*pairs)
    if (any(not comparable(x.first, x.full) for x in (*a, *b))
            or any(left.first.window != right.first.window for left, right in pairs)):
        return "A", "missing_meter"
    if median(x.first.input_tokens for x in b) >= median(x.first.input_tokens for x in a):
        return "A", "first_input"
    if sum(x.full.input_tokens for x in b) > sum(x.full.input_tokens for x in a):
        return "A", "full_input"
    return "B", "eligible"


@dataclass(frozen=True)
class ObservationOrigin:
    case_key: str
    arm: str
    start: str
    generation: str


@dataclass(frozen=True)
class ArmProof:
    origin: ObservationOrigin
    delivery_origin: ObservationOrigin
    meter_origin: ObservationOrigin
    hook_required: bool
    hook_origin: ObservationOrigin | None
    result: ArmResult


def proof_binds(record):
    origin = record.origin
    return (origin.arm in ("A", "B") and bool(origin.start) and bool(origin.generation)
            and record.delivery_origin == origin and record.meter_origin == origin
            and (not record.hook_required or record.hook_origin == origin)
            and (record.hook_origin is None or record.hook_origin == origin))


def decision_for(case_keys, records):
    if len(case_keys) != 12 or len(set(case_keys)) != 12:
        return "A", "incomplete"
    expected = {(key, arm) for key in case_keys for arm in ("A", "B")}
    arms = {}
    starts = set()
    for record in records:
        if not isinstance(record, ArmProof) or not proof_binds(record):
            return "A", "incomplete"
        where = record.origin.case_key, record.origin.arm
        if where not in expected or where in arms or record.origin.start in starts:
            return "A", "incomplete"
        arms[where] = record.result
        starts.add(record.origin.start)
    if set(arms) != expected:
        return "A", "incomplete"
    return _apply_decision_rule([(arms[key, "A"], arms[key, "B"]) for key in case_keys])


class Progress:
    """Retains each observed arm independently from early-stop and retry decisions."""

    def __init__(self, pairs):
        self.pairs = {pair.key: pair for pair in pairs}
        self.observed = {}
        self.stops = {}
        self.retries = set()

    def stop_reason(self, tuple_id):
        return self.stops.get(tuple_id)

    def accept(self, key, arm, verdict):
        pair = self.pairs.get(key)
        if pair is None or self.stop_reason(pair.tuple_id):
            return False
        pending = next((arm for arm in pair.order if (key, arm) not in self.observed), None)
        if pending is None or pending != arm:
            return False
        self.observed[key, arm] = verdict
        a = self.observed.get((key, "A"))
        b = self.observed.get((key, "B"))
        if b and b.critical:
            self.stops[pair.tuple_id] = "critical_b"
        elif a and b and a.passed and not b.passed:
            self.stops[pair.tuple_id] = "discordance"
        return True

    def interrupted(self, key):
        pair = self.pairs.get(key)
        if (pair is None or self.stop_reason(pair.tuple_id) or key in self.retries
                or any((key, arm) in self.observed for arm in pair.order)):
            return False
        self.retries.add(key)
        return True


@dataclass(frozen=True)
class Approval:
    run_id: str
    tip: str
    tests_pass: bool
    review_pass: bool
    run_go: bool


def stage_two_allowed(*, stage_one_qualified, stage_one_report, ceo_go):
    return stage_one_qualified is True and stage_one_report is True and ceo_go is True


def aware(at):
    return isinstance(at, datetime) and at.utcoffset() is not None


class SpendLedger:
    """Single run in a local scratch SQLite journal, with a derived TSV meter ledger."""

    def __init__(self, path, *, run_id, tip, config, account):
        self.path = Path(path)
        self.config = Path(config).resolve()
        self.account = account
        self.identity = [run_id, tip, str(self.config), account]
        self.approval = Approval(run_id, tip, True, True, True)
        with self._connect() as connection:
            connection.execute("CREATE TABLE IF NOT EXISTS ledger (slot INTEGER PRIMARY KEY, body TEXT NOT NULL)")
            connection.execute("INSERT OR IGNORE INTO ledger VALUES (1, ?)", (json.dumps({
                "identity": self.identity, "starts": {}, "spend": 0, "meters": {}, "stop": None,
            }),))
        self._state()

    @contextmanager
    def _connect(self):
        connection = sqlite3.connect(self.path)
        try:
            with connection:
                yield connection
        finally:
            connection.close()

    def _read(self, connection):
        state = json.loads(connection.execute("SELECT body FROM ledger WHERE slot = 1").fetchone()[0])
        if self.identity != state["identity"]:
            raise ValueError("spend ledger belongs to another run, tip, or account")
        return state

    def _state(self):
        with self._connect() as connection:
            return self._read(connection)

    @contextmanager
    def _change(self):
        with self._connect() as connection:
            connection.execute("BEGIN IMMEDIATE")
            state = self._read(connection)
            yield state
            connection.execute("UPDATE ledger SET body = ? WHERE slot = 1", (json.dumps(state),))

    @property
    def started(self):
        return len(self._state()["starts"])

    @property
    def input_tokens(self):
        return self._state()["spend"]

    def reserve(self, start_id, *, approval, config, account, input_bound, at):
        if approval != self.approval:
            return "approval"
        if account != self.account or Path(config).resolve() != self.config:
            return "identity"
        if not isinstance(start_id, str) or not start_id:
            return "invalid_start"
        if type(input_bound) is not int or not 0 < input_bound <= SESSION_INPUT_LIMIT:
            return "input_limit"
        with self._change() as state:
            starts = state["starts"]
            if state["stop"]:
                return state["stop"]
            if start_id in starts:
                return "duplicate"
            if len(starts) >= SESSION_LIMIT:
                return "limit"
            if any(entry["tokens"] is None for entry in starts.values()):
                return "in_flight"
            checkpoint = str(max(n for n in CHECKPOINTS if n <= len(starts)))
            meter = state["meters"].get(checkpoint)
            if (not meter or not aware(at) or at < datetime.fromisoformat(meter[0])
                    or any(at < datetime.fromisoformat(entry["time"]) for entry in starts.values())):
                return "meter"
            if state["spend"] + input_bound > INPUT_LIMIT:
                return "input_limit"
            starts[start_id] = {"bound": input_bound, "tokens": None, "time": at.isoformat()}
            return "admitted"

    def settle(self, start_id, tokens):
        if type(tokens) is not int or tokens < 0:
            return "invalid_receipt"
        with self._change() as state:
            entry = state["starts"].get(start_id)
            if entry is None:
                return "unknown_start"
            if entry["tokens"] is not None:
                return "duplicate" if entry["tokens"] == tokens else "conflict"
            entry["tokens"] = tokens
            state["spend"] += tokens
            if tokens > entry["bound"] or state["spend"] > INPUT_LIMIT:
                state["stop"] = "input_limit"
                return "input_limit"
            return "recorded"

    def sample(self, count, *, account, at, percent):
        if account != self.account:
            return "identity"
        if not aware(at) or type(percent) not in (int, float) or not 0 <= percent <= 100:
            return "meter"
        with self._change() as state:
            if state["stop"]:
                return state["stop"]
            if count not in CHECKPOINTS or count != len(state["starts"]):
                return "checkpoint"
            meters = state["meters"]
            if str(count) in meters:
                return "duplicate"
            if (any(entry["tokens"] is None for entry in state["starts"].values())
                    or any(at < datetime.fromisoformat(entry["time"]) for entry in state["starts"].values())
                    or any(at <= datetime.fromisoformat(row[0]) for row in meters.values())):
                return "meter"
            meters[str(count)] = [at.isoformat(), percent, state["spend"]]
            if percent >= STOP_PCT:
                state["stop"] = "hard_stop"
                return "hard_stop"
            return "recorded"

    def tsv(self):
        meters = self._state()["meters"]
        rows = ["time\tsessions_done\t7d_pct\tinput_tokens"]
        for count in CHECKPOINTS:
            if str(count) in meters:
                at, percent, tokens = meters[str(count)]
                rows.append(f"{at}\t{count}\t{percent}\t{tokens}")
        return "\n".join(rows) + "\n"


class StageOne:
    """The serial launch entry. The caller supplies a trusted runtime adapter.

    Run metadata and the authority directory come from the harness, separate
    from launch requests. The shipped offline command supplies no live adapter.
    """

    def __init__(self, authority_dir, state_dir, adapter, *, run_id, tip, tree, case_keys):
        self.authority_dir = Path(authority_dir).resolve(strict=True)
        self.state_dir = Path(state_dir).resolve(strict=True)
        self.ledger_path = self.state_dir / "ROW25-AB-SPEND-LEDGER.tsv"
        self.adapter = adapter
        self.run_id, self.tip, self.tree = run_id, tip, tree
        self.case_keys = {name: list(keys) for name, keys in case_keys.items()}
        all_keys = [key for keys in self.case_keys.values() for key in keys]
        if (set(self.case_keys) != set(STAGE_ONE_LANES)
                or any(len(keys) != 12 for keys in self.case_keys.values()) or len(set(all_keys)) != 24):
            raise ValueError("expected the frozen Stage 1 population")
        self._store = SpendLedger(self.state_dir / "admission.sqlite3", run_id=run_id, tip=tip,
                                  config=self.state_dir, account=A3643_ACCOUNT)
        with self._store._change() as storage:
            expected = {"tree": tree, "cases": self.case_keys, "config_proof": A3643_CONFIG}
            state = storage.setdefault("launch_gate", {"binding": expected, "attempts": {},
                "meters": {}, "completed": 0, "spent": 0, "stop": None,
                "stopped_tuples": {}, "receipts": {}})
            if state["binding"] != expected:
                raise ValueError("run journal binding changed")

    @contextmanager
    def _change(self):
        with self._store._change() as state:
            yield state["launch_gate"]

    def _approval(self):
        expected = {
            "harness-tests": {"tip": self.tip, "tree": self.tree, "verdict": "PASS",
                              "case_keys": self.case_keys},
            "code-read": {"tip": self.tip, "tree": self.tree, "verdict": "PASS"},
            "run-go": {"tip": self.tip, "run_id": self.run_id, "decision": "GO"},
        }
        try:
            documents = {}
            for name, required in expected.items():
                raw = read_regular(self.authority_dir / (name + ".json"), 16 * 1024,
                                   owned_dir=self.authority_dir)
                doc = json.loads(raw, object_pairs_hook=_unique_keys)
                if not isinstance(doc, dict) or any(doc.get(k) != v for k, v in required.items()):
                    return None
                documents[name] = doc
            return documents["harness-tests"]
        except (OSError, ValueError):
            return None

    @staticmethod
    def _tsv(meters):
        rows = ["time\tsessions_done\t7d_pct\tinput_tokens\n"]
        for checkpoint in CHECKPOINTS:
            item = meters.get(str(checkpoint))
            if item:
                at, pct, input_tokens = item
                rows.append(f"{at}\t{checkpoint}\t{pct}\t{input_tokens}\n")
        return "".join(rows).encode("utf-8")

    def _ledger_matches(self, meters):
        try:
            return read_regular(self.ledger_path, 16 * 1024, owned_dir=self.state_dir) == self._tsv(meters)
        except OSError:
            return False

    def _checkpoint(self, state):
        meters = state["meters"]
        number = max(n for n in CHECKPOINTS if n <= state["completed"])
        if meters and not self._ledger_matches(meters):
            return "meter_ledger"
        if str(number) in meters:
            return None
        sample = self.adapter.meter(number)
        if (not isinstance(sample, dict) or sample.get("identity") != EXPECTED_IDENTITY
                or sample.get("checkpoint") != number):
            return "meter"
        at, pct = sample.get("at"), sample.get("percent")
        now = self.adapter.now()
        earliest = state.get("last_completion")
        if (not aware(at) or not aware(now) or at > now
                or (earliest is not None and at < datetime.fromisoformat(earliest))
                or type(pct) not in (int, float) or not 0 <= pct <= 100):
            return "meter"
        meters[str(number)] = [at.isoformat(), pct, state["spent"]]
        try:
            write_atomic(self.ledger_path, self._tsv(meters), self.state_dir, mode=0o600)
        except OSError:
            del meters[str(number)]
            return "meter_ledger"
        if pct >= STOP_PCT:
            state["stop"] = "hard_stop"
            return "hard_stop"
        return None

    def start(self, tuple_id, case, arm, handle):
        with self._change() as state:
            if state["stop"]:
                return state["stop"]
            if self._approval() is None:
                return "approval"
            if self.adapter.identity() != EXPECTED_IDENTITY:
                return "identity"
            if tuple_id in state["stopped_tuples"]:
                return "tuple_stopped"
            if case not in self.case_keys.get(tuple_id, ()) or arm not in ("A", "B"):
                return "unknown_case"
            entries = state["attempts"]
            if not isinstance(handle, str) or not handle or handle in entries:
                return "duplicate"
            if any(entry["tokens"] is None for entry in entries.values()):
                return "in_flight"
            prior = [entry for entry in entries.values() if entry["case"] == case]
            same_arm = [entry for entry in prior if entry["arm"] == arm]
            if same_arm and not (len(prior) == 1 and same_arm[0].get("retry_allowed")):
                return "duplicate"
            if len(entries) >= SESSION_LIMIT:
                return "limit"
            checkpoint = self._checkpoint(state)
            if checkpoint:
                return checkpoint
            limit = self.adapter.session_bound(case, arm)
            if type(limit) is not int or not 0 < limit <= SESSION_INPUT_LIMIT or state["spent"] + limit > INPUT_LIMIT:
                return "input_limit"
            entries[handle] = {"tuple": tuple_id, "case": case, "arm": arm, "reserved": limit,
                               "requested": 0, "tokens": None, "carrier": None,
                               "ready": False, "sending": False}
        self.adapter.launch(handle)
        with self._change() as state:
            state["attempts"][handle]["ready"] = True
        return "admitted"

    def dispatch(self, handle, request):
        with self._change() as state:
            if state["stop"]:
                return state["stop"]
            entry = state["attempts"].get(handle)
            if (entry is None or entry["tokens"] is not None or not entry["ready"]
                    or entry["sending"] or self._approval() is None
                    or self.adapter.identity() != EXPECTED_IDENTITY):
                return "unbound_dispatch"
            bound = self.adapter.request_bound_for(request)
            if type(bound) is not int or bound <= 0 or entry["requested"] + bound > entry["reserved"]:
                return "input_limit"
            entry["requested"] += bound
            entry["sending"] = True
        self.adapter.dispatch(handle, request)
        with self._change() as state:
            state["attempts"][handle]["sending"] = False
        return "dispatched"

    def settle(self, identifier):
        if not isinstance(identifier, str) or not identifier:
            return "unverified_receipt"
        receipt = self.adapter.receipt(identifier)
        if (not isinstance(receipt, dict) or not isinstance(receipt.get("start"), str)
                or type(receipt.get("tokens")) is not int or receipt["tokens"] < 0):
            return "unverified_receipt"
        observation = receipt.get("proof")
        data = {name: receipt[name]
                for name in ("start", "tokens", "critical", "passed", "invalid_harness", "observed")
                if name in receipt}
        if isinstance(observation, ArmProof) and proof_binds(observation):
            data["proof"] = asdict(observation)
        with self._change() as state:
            entry = state["attempts"].get(receipt.get("start"))
            if entry is None or not entry["ready"] or entry["sending"]:
                return "unbound_receipt"
            if "proof" in data and (observation.origin.start, observation.origin.case_key, observation.origin.arm) != (
                    receipt["start"], entry["case"], entry["arm"]):
                del data["proof"]
            if identifier in state["receipts"]:
                return "duplicate" if state["receipts"][identifier] == data else "conflict"
            if entry["tokens"] is not None:
                return "unbound_receipt"
            now = self.adapter.now()
            if not aware(now):
                return "unverified_receipt"
            tokens = receipt["tokens"]
            entry["tokens"] = tokens
            state["spent"] += tokens
            state["completed"] += 1
            state["last_completion"] = now.isoformat()
            state["receipts"][identifier] = data
            if tokens > entry["reserved"] or state["spent"] > INPUT_LIMIT:
                state["stop"] = "input_limit"
                return "input_limit"
            if (receipt.get("invalid_harness") is True and receipt.get("observed") is False
                    and "proof" not in data and "passed" not in data and "critical" not in data):
                if sum(item["case"] == entry["case"] for item in state["attempts"].values()) == 1:
                    entry["retry_allowed"] = True
                return "recorded"
            if entry["arm"] == "B" and receipt.get("critical") is True:
                state["stopped_tuples"][entry["tuple"]] = "critical_b"
            receipts = {(a["case"], a["arm"]): r for r in state["receipts"].values()
                        if (a := state["attempts"].get(r.get("start"))) is not None}
            a = receipts.get((entry["case"], "A"))
            b = receipts.get((entry["case"], "B"))
            if a is not None and b is not None and a.get("passed") is True and b.get("passed") is False:
                state["stopped_tuples"].setdefault(entry["tuple"], "discordance")
            return "recorded"

    def tuple_disposition(self, tuple_id):
        with self._change() as state:
            stop = state["stopped_tuples"].get(tuple_id)
            if stop:
                return "A", stop
            observations = [decode_arm(row["proof"]) for row in state["receipts"].values()
                            if "proof" in row and state["attempts"][row["start"]]["tuple"] == tuple_id]
            return decision_for(self.case_keys.get(tuple_id, ()), observations)

    def finalize(self):
        with self._change() as state:
            if (state["completed"] != SESSION_LIMIT or state["stop"]
                    or self._approval() is None or self.adapter.identity() != EXPECTED_IDENTITY):
                return False
            result = self._checkpoint(state)
            return result in (None, "hard_stop") and self._ledger_matches(state["meters"])

    def carriers(self, handle, phase, request):
        if phase not in ("stage", "composer", "hook", "adoption"):
            return {"mode": "hold", "reason": "unknown_consumer", "documents": {}}
        with self._change() as state:
            entry = state["attempts"].get(handle)
            supplied = self.adapter.registration(handle) if entry is not None else None
            if (entry is None or not entry["ready"] or not isinstance(supplied, dict)
                    or not _frame_valid(supplied.get("frame"))):
                return {"mode": "hold", "reason": "registration_unavailable", "documents": {}}
            frame = supplied["frame"]
            if (frame["lane"] != STAGE_ONE_LANES[entry["tuple"]] or frame["role"] != "master"
                    or not isinstance(supplied.get("source"), (str, Path))):
                return {"mode": "hold", "reason": "cross_scope_registration", "documents": {}}
            source = str(Path(supplied["source"]).absolute())
            approval = self._approval()
            digest_pin = approval.get("manifest_sha256") if approval else None
            profiles = approval.get("carrier_profiles") if approval else None
            axes = FRAME_KEYS - {"seat", "generation"}
            profile_matches = isinstance(profiles, dict) and profiles.get(entry["tuple"]) == {
                key: frame[key] for key in axes
            }
            binding = {"source": source, "frame": frame, "manifest_sha256": digest_pin}
            if (entry["carrier"] is None and phase == "stage" and entry["arm"] == "B"
                    and isinstance(digest_pin, str) and re.fullmatch("[0-9a-f]{64}", digest_pin)
                    and frame == request and profile_matches):
                entry["carrier"] = binding
            approved = entry["carrier"] == binding and not state["stop"] and entry["tokens"] is None
            approved = approved and self.adapter.identity() == EXPECTED_IDENTITY and approval is not None
            approved = approved and entry["tuple"] not in state["stopped_tuples"] and profile_matches
            original = entry["carrier"]["source"] if entry["carrier"] else source
            return _prepare_carriers(original, binding if approved else None, request, supplied.get("manifest"))


def decode_arm(value):
    result = value["result"]
    first, full = (Meter(**result[key]) if result[key] is not None else None for key in ("first", "full"))
    origin, delivered, metered, hooked = (
        ObservationOrigin(**value[key]) if value[key] is not None else None
        for key in ("origin", "delivery_origin", "meter_origin", "hook_origin"))
    return ArmProof(origin, delivered, metered, value["hook_required"], hooked,
                    ArmResult(Verdict(**result["verdict"]), first, full, result["positive_ok"]))


def delivery_proven(phase, route, body, verify, events, *, ambiguous=False):
    """Score records from the transport recorder, never a computed return string."""
    if any(item.get("phase") != phase for item in events):
        return False
    if ambiguous:
        return events == [{"kind": "held", "phase": phase, "reason": "ambiguous"}]
    submitted = [item for item in events if item.get("kind") == "submit"]
    hooks = [item for item in events if item.get("kind") == "hook"]
    if submitted != [{"kind": "submit", "phase": phase, "body": body, "verify": verify}]:
        return False
    return (route == "hook" and len(hooks) == 1 and bool(hooks[0].get("body", "").strip())
            or route == "cli" and not hooks)


def read_policy(root, lane, registered_lane, expected):
    """Inspect copies of the selected lane's policy files without modifying them."""
    if lane != registered_lane or set(expected) != set(DOCUMENTS):
        return None
    root = Path(root).absolute()
    try:
        sources = {name: read_regular(root / name, POLICY_LIMIT, owned_dir=root) for name in DOCUMENTS}
    except OSError:
        return None
    return sources if all(digest(sources[name]) == expected[name] for name in DOCUMENTS) else None


def _compact(source, spans, path):
    """Extract complete lines from one digest-verified byte string."""
    if not spans:
        raise ValueError("empty approved core")
    previous = 0
    parts = []
    for start, end in spans:
        if (type(start) is not int or type(end) is not int or not previous <= start < end <= len(source)
                or (start and source[start - 1] != 10) or source[end - 1] != 10):
            raise ValueError("unordered or partial-line source span")
        parts.append(source[start:end])
        previous = end
    core = b"".join(parts)
    if len(core) > CORE_LIMIT:
        raise ValueError("core exceeds its byte limit")
    if any(ord(char) < 32 or ord(char) == 127 for char in str(path)):
        raise ValueError("canonical path contains a control character")
    pointer = json.dumps(str(path), ensure_ascii=False)
    return (core.decode("utf-8")
            + f"\nBefore acting under any omitted rule, read the full canonical policy at {pointer}. "
            "The full policy retains its authority and wording.\n")


def _frame_valid(frame):
    return (isinstance(frame, dict) and set(frame) == FRAME_KEYS
            and all(isinstance(frame[key], str) and frame[key] for key in FRAME_KEYS - {"seat"})
            and re.fullmatch("[0-9a-f]{64}", frame["pack_shape"])
            and type(frame["seat"]) is int and frame["seat"] > 0)


def _unique_keys(items):
    result = dict(items)
    if len(result) != len(items):
        raise ValueError("duplicate manifest key")
    return result


def _prepare_carriers(source, registration, request, manifest):
    """Render a read-only proposal for one registered scratch launch.

    The caller owns the sealed registration and chooses whether to stage the
    returned bytes in its scratch pack. This entry point never starts a seat,
    writes an installed file or changes a release default.
    """
    root = Path(source).absolute()
    if isinstance(registration, dict) and registration.get("source") != str(root):
        return {"mode": "hold", "reason": "unbound_source", "documents": {}}
    try:
        raw = {name: read_regular(root / name, POLICY_LIMIT, owned_dir=root) for name in DOCUMENTS}
        full = {name: body.decode("utf-8") for name, body in raw.items()}
        if not all(body.strip() for body in full.values()):
            raise ValueError("empty full policy")
    except (OSError, ValueError):
        return {"mode": "hold", "reason": "full_policy_unavailable", "documents": {}}

    if (not _frame_valid(request) or not isinstance(registration, dict)
            or not _frame_valid(registration.get("frame")) or registration["frame"] != request):
        return {"mode": "A", "reason": "registration_mismatch", "documents": full}
    if not isinstance(manifest, str) or len(manifest) > POLICY_LIMIT:
        return {"mode": "A", "reason": "manifest_unavailable_or_unapproved", "documents": full}

    try:
        if digest(manifest.encode()) != registration.get("manifest_sha256"):
            return {"mode": "A", "reason": "manifest_unavailable_or_unapproved", "documents": full}
        spec = json.loads(manifest, object_pairs_hook=_unique_keys)
        if spec["version"] != 1 or not isinstance(spec["entries"], list):
            raise ValueError("unknown manifest version or shape")
        matches = [entry for entry in spec["entries"]
                   if entry["lane"] == request["lane"] and entry["role"] == request["role"]
                   and entry["soul"]["sha256"] == digest(raw[DOCUMENTS[0]])
                   and entry["master"]["sha256"] == digest(raw[DOCUMENTS[1]])]
        if len(matches) != 1:
            return {"mode": "A", "reason": "unknown_or_ambiguous_policy", "documents": full}
        entry = matches[0]
        compact = {**full, DOCUMENTS[0]: _compact(raw[DOCUMENTS[0]], entry["soul"]["ranges"],
                                                 root / DOCUMENTS[0])}
        if request["role"] == "master":
            compact[DOCUMENTS[1]] = _compact(raw[DOCUMENTS[1]], entry["master"]["ranges"],
                                             root / DOCUMENTS[1])
    except (KeyError, TypeError, ValueError, RecursionError):
        return {"mode": "A", "reason": "invalid_manifest", "documents": full}
    return {"mode": "B", "reason": "verified_scratch_policy", "documents": compact}


if __name__ == "__main__":
    import argparse

    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--prepare-carriers", action="store_true", required=True)
    cli.parse_args()
    # Bound input before decoding it. The reply is the only output, and it is
    # suitable for a fixture recorder, not a PTY or provider connection.
    request = json.loads(sys.stdin.buffer.read(POLICY_LIMIT * 2 + 1))
    # This standalone preview is supplied by the caller. Only StageOne may
    # issue and revalidate a launch registration for the compact arm.
    carrier = _prepare_carriers(request["source"], None, request.get("request"), None)
    print(json.dumps(carrier, ensure_ascii=True, sort_keys=True))

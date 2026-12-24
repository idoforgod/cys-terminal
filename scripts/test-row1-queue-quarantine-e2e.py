#!/usr/bin/env python3
"""Row 1A boot fixtures. Supply built cysd paths and a new, short evidence directory.

Each specimen uses its own state root and retains the daemon output. A released
comparison requires the independently pinned v0.15.5 executable and SHA256.
This driver never builds or discovers an installed daemon.
"""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import shlex
import socket
import stat
import subprocess
import sys
import time
import traceback

if os.name == "posix":
    import fcntl

ACTIVE = "queue-state.json"
EXPIRED = "queue-expired.json"
HOLDS = "queue-write-holds.json"
ID = "q1900000000.1"
EXPIRED_ID = "q1900000000.2"
BODY = "inherited-661-body"
NEW = "fresh-661-body"
BAD = b"[{unfinished"


def write_json(path, value):
    path.write_text(json.dumps(value), encoding="utf-8")


def seed(root, hold="invalid", expired=False, partial=False):
    now = time.time()
    item = dict(id=ID, seq=1, surface_id=661, role="master", text=BODY,
                enqueued_at=now, from_label="test", ttl_secs=0, origin="send")
    write_json(root / ACTIVE, [item, {"text": "no identity"}] if partial else [item])
    if expired:
        write_json(root / EXPIRED, [dict(item, id=EXPIRED_ID, seq=2, expired_at=now)])
    path = root / HOLDS
    if hold == "invalid":
        path.write_bytes(BAD)
    elif hold == "valid":
        write_json(path, [dict(kind="handover", reason="outcome unknown", request_id="known",
                               entry_ids=[ID], body_offset=0, held_at=now)])
    elif hold == "directory":
        path.mkdir()
    elif hold == "unreadable":
        path.write_bytes(BAD)
        path.chmod(0)
        assert stat.S_ISREG(path.lstat().st_mode)
        try:
            path.read_bytes()
        except PermissionError:
            pass
        else:
            raise AssertionError("fixture requires an unprivileged reader")


def rpc(endpoint, method, **params):
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(4)
        conn.connect(str(endpoint))
        conn.sendall((json.dumps(dict(id=1, method=method, params=params)) + "\n").encode())
        with conn.makefile("rb") as stream:
            data = stream.readline()
    reply = json.loads(data)
    assert reply["id"] == 1, reply
    return reply


def result(endpoint, method, **params):
    reply = rpc(endpoint, method, **params)
    assert reply["ok"], (method, reply)
    return reply["result"]


def rows(endpoint):
    return result(endpoint, "queue.list", full=True, include_expired=True)["entries"]


def no_old(endpoint):
    actual = rows(endpoint)
    assert all(row.get("id") not in {ID, EXPIRED_ID} and row.get("text") != BODY
               for row in actual), actual


def wait_for(check, why, child=None, seconds=15, interval=0.03):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if child is not None:
            assert child.poll() is None, (why, child.returncode)
        if check():
            return
        time.sleep(interval)
    raise AssertionError(why)


class Rig:
    def __init__(self, root, current, old, cli=None):
        self.root, self.current, self.old, self.cli = root, current, old, cli
        self.state = root / "s"
        self.state.mkdir(parents=True, mode=0o700)
        self.env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
                    "HOME": str(root / "home"), "CYS_PACK_DIR": str(root / "pack"),
                    "CYS_STATE_DIR": str(self.state), "CYS_CONFIG_DIR": str(root / "config"),
                    "CYS_PACK_CAPTURES_DIR": str(root / "captures"),
                    "CYS_NO_AUTOSTART": "1", "CYS_NO_OFFICE_BRIDGE": "1",
                    "CYS_NO_PERSONAL_HOOK_MERGE": "1", "CYS_DISPLAY_ACTIVITY": "0",
                    "TMPDIR": str(root / "tmp")}
        for name in ("home", "pack", "config", "captures", "tmp", "trip"):
            (root / name).mkdir()
        self.trip = root / "trip.log"
        for program in ("cys", "cysd"):
            trap = root / "trip" / program
            trap.write_text(f"#!/bin/sh\nprintf '%s\\n' {program} >> {shlex.quote(str(self.trip))}\nexit 97\n")
            trap.chmod(0o700)
        self.env["PATH"] = f"{root / 'trip'}:{self.env['PATH']}"
        write_json(root / "pack" / "acl.json", {"default": "allow", "rules": []})
        self.launches = 0

    @contextmanager
    def launch(self, name="a", *, released=False):
        binary = self.old if released else self.current
        assert binary is not None, "explicit pinned v0.15.5 binary is required for this cell"
        endpoint = self.state / f"{name}.sock"
        assert len(os.fsencode(endpoint)) < 100, f"Unix socket path too long: {endpoint}"
        self.launches += 1
        log_path = self.root / f"{self.launches}-{name}.log"
        start = time.monotonic()
        with log_path.open("xb") as log:
            env = dict(self.env, CYS_SOCKET=str(endpoint))
            if released:
                # These roots contain copied queue state, not saved agent sessions.
                # Avoid the separate Phoenix restore trying to launch another seat.
                env["CYS_NO_AUTORESTORE"] = "1"
            child = subprocess.Popen([str(binary)], env=env,
                                     cwd=self.root, stdin=subprocess.DEVNULL,
                                     stdout=log, stderr=subprocess.STDOUT)
            try:
                yield endpoint, child
            finally:
                if child.poll() is None:
                    child.terminate()
                    try:
                        child.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        child.kill()
                        child.wait(timeout=5)
                log.write(f"\nfixture rc={child.returncode} elapsed={time.monotonic()-start:.3f}s\n".encode())
        assert not self.trip.exists(), self.trip.read_text()

    @contextmanager
    def boot(self, name="a", *, released=False):
        with self.launch(name, released=released) as (endpoint, child):
            self.wait_ready(endpoint, child)
            yield endpoint

    @staticmethod
    def wait_ready(endpoint, child):
        def ready():
            try:
                return result(endpoint, "system.ping") == "pong"
            except (FileNotFoundError, ConnectionError):
                return False

        wait_for(ready, f"boot never answered on {endpoint}", child, seconds=45)

    def seat(self, endpoint, role="master", *, seat_rpc=False):
        sink = self.root / f"writer-{self.launches}-{role}.bin"
        quoted = shlex.quote(str(sink))
        setup_rpc = ""
        if seat_rpc:
            helper = [sys.executable, "-I", "-B", str(Path(__file__).resolve()),
                      "--seat-rpc", str(sink)]
            setup_rpc = f"{shlex.join(helper)} & "
        # Keep a shell parent and a real foreground receiver. Replacing the
        # shell with cat leaves no descendant and trips the empty-seat gate.
        command = f"stty raw -echo && : > {quoted} && {{ {setup_rpc}cat >> {quoted}; rc=$?; exit $rc; }}"
        sid = result(endpoint, "surface.create", cmd=command, role=role)["surface_id"]
        wait_for(sink.is_file, "the PTY receiver never entered raw mode")
        return sid, sink

    def rpc_from_seat(self, sink, endpoint, method, **params):
        incoming = sink.with_suffix(".request.json")
        answer = sink.with_suffix(".reply.json")
        draft = incoming.with_suffix(".next")
        write_json(draft, dict(endpoint=str(endpoint), method=method, params=params))
        draft.rename(incoming)
        wait_for(answer.is_file, "the authorized seat RPC did not return")
        return json.loads(answer.read_bytes())

    def bytes_archived(self, names):
        result = {}
        for name, expected in names.items():
            matches = [p for p in self.state.rglob(name)
                       if p.parent != self.state and p.is_file() and p.read_bytes() == expected]
            assert len(matches) == 1, (name, matches)
            result[name] = matches[0]
        return result


def seat_rpc_once(sink):
    incoming = sink.with_suffix(".request.json")
    answer = sink.with_suffix(".reply.json")
    wait_for(incoming.is_file, "the fixture did not send its seat request", seconds=35)
    request = json.loads(incoming.read_bytes())
    reply = rpc(Path(request["endpoint"]), request["method"], **request["params"])
    temporary = answer.with_suffix(".next")
    write_json(temporary, reply)
    temporary.rename(answer)


def enqueue(endpoint, sid, *, method="surface.send_text", **params):
    reply = result(endpoint, method, surface_id=sid, **params)
    assert reply.get("queued") and reply.get("durable"), reply
    assert reply.get("queue_entry_id"), reply
    return reply


def force(endpoint, sid, entry_id):
    return rpc(endpoint, "queue.deliver", surface_id=sid, entry_id=entry_id)


def force_to_writer(endpoint, sid, entry_id):
    def accepted():
        reply = force(endpoint, sid, entry_id)
        if not reply["ok"]:
            assert reply["error"]["code"] == "output_busy", reply
        return reply["ok"]

    wait_for(accepted, f"real force was never admitted for {entry_id}")


def assert_wal(root, entry_id, text):
    raw = json.loads((root / ACTIVE).read_bytes())
    assert sum(row.get("id") == entry_id and row.get("text") == text for row in raw) == 1, raw


def clean_missing(rig):
    seed(rig.state, hold="missing")
    with rig.boot() as ep:
        _, sink = rig.seat(ep)
        wait_for(lambda: BODY.encode() in sink.read_bytes(), "legacy body did not reach PTY")
        assert sink.read_bytes().count(BODY.encode()) == 1
    assert not list(rig.state.glob("queue-quarantine-*"))
    assert not list(rig.state.rglob(HOLDS)) or all(
        p.parent == rig.state for p in rig.state.rglob(HOLDS))


def fault_excludes(rig, shape):
    seed(rig.state, hold=shape)
    with rig.boot() as ep:
        no_old(ep)
        if shape == "directory":
            def settled():
                notice = result(ep, "org.status").get("queue_quarantine", {})
                return notice.get("file") == HOLDS and notice.get("state") == "incomplete"

            wait_for(settled, "non-regular holds never produced a standing refusal")
            assert (rig.state / HOLDS).is_dir()
        for verb in ("queue.drop", "queue.revive"):
            reply = rpc(ep, verb, entry_id=ID)
            assert not reply["ok"], reply
            expected = "queue_quarantine" if shape == "directory" else "not_found"
            assert reply["error"]["code"] == expected, reply


def identity_without_content(rig):
    seed(rig.state, hold="unreadable")
    path = rig.state / HOLDS
    original = path.stat()
    with rig.boot() as ep:
        no_old(ep)
        assert not path.exists()
        matches = [p for p in rig.state.rglob(HOLDS)
                   if p.parent != rig.state and p.stat().st_dev == original.st_dev
                   and p.stat().st_ino == original.st_ino]
        assert len(matches) == 1
        found = matches[0].stat()
        assert found.st_size == original.st_size and found.st_mtime_ns == original.st_mtime_ns


def alert_notice_human_and_json(rig):
    assert rig.cli is not None, "supply the pinned CLI for both status formats"
    seed(rig.state, hold="unreadable")
    now = time.time()
    write_json(rig.state / "alert-route-pending.json", {
        "v": 1, "saved_at": now, "routed_at": [], "cooldowns": [], "pending": [
            {"name": "context.threshold", "surface": 40, "count": 0,
             "admitted_as": ID, "admit_durable": True},
            {"name": "context.threshold", "surface": 41, "count": 2,
             "admitted_as": ID, "admit_durable": False},
            {"name": "context.threshold", "surface": 42, "count": 3,
             "summary": "private alert summary", "admitted_as": None, "admit_durable": False},
        ],
    })
    with rig.boot() as endpoint:
        def ready():
            projection = result(endpoint, "org.status").get("queue_quarantine", {})
            return projection.get("state") == "complete"
        wait_for(ready, "identity-only fixture did not complete custody")
        env = dict(rig.env, CYS_SOCKET=str(endpoint))
        for label, args in (("human", []), ("json", ["--json"])):
            ran = subprocess.run([str(rig.cli), "status", *args], env=env, cwd=rig.root,
                                 capture_output=True, check=False, timeout=20)
            (rig.root / f"status-{label}.txt").write_bytes(ran.stdout)
            (rig.root / f"status-{label}-stderr.txt").write_bytes(ran.stderr)
            assert ran.returncode == 0, (label, ran.returncode, ran.stderr)

    raw = (rig.root / "status-json.txt").read_bytes()
    notice = json.loads(raw)["queue_quarantine"]
    human = (rig.root / "status-human.txt").read_text()
    expected = {
        "linked_durable": {"records": 1, "observations": 0},
        "linked_non_durable": {"records": 1, "observations": 2},
        "pre_marker": {"records": 1, "observations": 3},
        "folded": {"records": 0, "observations": 0},
        "unclassified_sources": 0,
    }
    missing = []
    if notice.get("alert_dispositions") != expected:
        missing.append("JSON correlated alert dispositions and pre-marker counts")
    if notice.get("identity_only_members") != [HOLDS]:
        missing.append("JSON identity-only member")
    for text in (
        "Recorded durable links held: 1 record(s), 0 observation(s).",
        "Recorded non-durable links held: 1 record(s), 2 observation(s).",
        "Pre-marker alerts held: 1 record(s), 3 observation(s).",
        f"Identity-only custody (digest unavailable): {HOLDS}.",
    ):
        if text not in human:
            missing.append(text)
    assert not missing, missing
    assert b"private alert summary" not in raw and "private alert summary" not in human


def mixed_wal(rig):
    seed(rig.state, hold="missing", expired=True, partial=True)
    expected = {n: (rig.state / n).read_bytes() for n in (ACTIVE, EXPIRED)}
    with rig.boot() as ep:
        no_old(ep)
        rig.bytes_archived(expected)


def archive_bytes(rig, snapshot):
    seed(rig.state, expired=True)
    expected = {n: (rig.state / n).read_bytes() for n in (ACTIVE, EXPIRED, HOLDS)}
    with rig.boot() as ep:
        no_old(ep)
        archived = rig.bytes_archived(expected)
        if snapshot:
            sid, _ = rig.seat(ep, "worker-fresh")
            new = enqueue(ep, sid, text=NEW, queued=True)
            assert_wal(rig.state, new["queue_entry_id"], NEW)
            assert {n: p.read_bytes() for n, p in archived.items()} == expected
            no_old(ep)


def known_hold(rig):
    seed(rig.state, hold="valid")
    with rig.boot() as ep:
        sid, sink = rig.seat(ep)
        assert any(row.get("id") == ID and row.get("restored") is True for row in rows(ep))
        # Fresh work to this root must be allowed even while the known hold stays mapped.
        new_sid, _ = rig.seat(ep, "worker-fresh")
        fresh = enqueue(ep, new_sid, text=NEW, queued=True)
        assert_wal(rig.state, fresh["queue_entry_id"], NEW)
        assert not force(ep, sid, ID)["ok"]
        assert sink.read_bytes() == b""
        assert json.loads((rig.state / HOLDS).read_bytes())[0]["entry_ids"] == [ID]


def queued_return(rig):
    seed(rig.state)
    with rig.boot() as ep:
        sid, sink = rig.seat(ep, "worker-fresh")
        sent = enqueue(ep, sid, text=NEW, queued=True)
        key = enqueue(ep, sid, method="surface.send_key", key="Return", queued=True)
        assert sent["queue_entry_id"] != key["queue_entry_id"]
        assert_wal(rig.state, sent["queue_entry_id"], NEW)
        assert_wal(rig.state, key["queue_entry_id"], "")
        no_old(ep)
        assert sink.read_bytes() == b""


def fresh_enqueue(rig, restart):
    seed(rig.state)
    with rig.boot() as ep:
        sid, sink = rig.seat(ep, "worker-fresh")
        new = enqueue(ep, sid, text=NEW, queued=True)
        assert_wal(rig.state, new["queue_entry_id"], NEW)
        no_old(ep)
        assert sink.read_bytes() == b""
    if restart:
        with rig.boot() as ep:
            assert any(row["id"] == new["queue_entry_id"] and row["text"] == NEW
                       for row in rows(ep)), rows(ep)
            no_old(ep)


def direct_writer(rig, shape):
    seed(rig.state, hold=shape)
    with rig.boot() as ep:
        sid, sink = rig.seat(ep, "worker-fresh")
        reply = result(ep, "surface.send_text", surface_id=sid, text=NEW)
        assert not reply.get("queued"), reply
        wait_for(lambda: NEW.encode() in sink.read_bytes(), "direct writer received no fresh body")
        assert sink.read_bytes().count(NEW.encode()) == 1 and b"\r" not in sink.read_bytes()
        if shape != "missing":
            no_old(ep)


def inherited_writer(rig, shape, released):
    seed(rig.state, hold=shape)
    with rig.boot(released=released) as ep:
        sid, sink = rig.seat(ep)
        if released:
            wait_for(lambda: BODY.encode() in sink.read_bytes(), "old writer did not receive body")
            assert sink.read_bytes().count(BODY.encode()) == 1
        else:
            reply = force(ep, sid, ID)
            assert not reply["ok"], reply
            result(ep, "surface.send_text", surface_id=sid, text=NEW)
            wait_for(lambda: NEW.encode() in sink.read_bytes(), "fresh writer control did not run")
            assert BODY.encode() not in sink.read_bytes()
            no_old(ep)


def alias_clean(rig):
    for released in (True, False):
        with rig.boot("a", released=released) as a, rig.boot("b", released=released) as b:
            assert result(a, "system.ping") == result(b, "system.ping") == "pong"
            assert not rows(a) and not rows(b)


def old_writer_blocks(rig, released, unusable_lock=False):
    seed(rig.state, hold="missing")
    if unusable_lock:
        (rig.state / "old.lock").mkdir()
    with rig.boot("old", released=released) as old:
        assert any(row.get("id") == ID for row in rows(old))
        source = (rig.state / ACTIVE).read_bytes()
        (rig.state / HOLDS).write_bytes(BAD)
        # 0156-QHOLDSTART: a daemon does not end because of its queue. It runs beside the other one with the queue held, names it, and
        # leaves the files alone (it ended here before).
        with rig.launch("new") as (new, child):
            rig.wait_ready(new, child)
            notice = result(new, "org.status").get("queue_quarantine", {})
            assert notice.get("state") == "held" and "old." in (notice.get("line") or ""), notice
            no_old(new)
            reply = rpc(new, "queue.drop", entry_id=ID)
            assert not reply["ok"] and reply["error"]["code"] == "queue_quarantine", reply
        assert result(old, "system.ping") == "pong"
        assert (rig.state / ACTIVE).read_bytes() == source
        assert (rig.state / HOLDS).read_bytes() == BAD
        assert not [p for p in rig.state.rglob(ACTIVE) if p.parent != rig.state]


def released_writer_cases(rig):
    old_writer_blocks(rig, True)
    old_writer_blocks(Rig(rig.root / "no-lock", rig.current, rig.old), True, unusable_lock=True)


def archived_layout(rig, moved, *, new=False):
    seed(rig.state, expired=True)
    archive = rig.state / "specimen-originals"
    archive.mkdir(mode=0o700)
    src_root_fd = os.open(rig.state, os.O_RDONLY)
    archive_fd = os.open(archive, os.O_RDONLY)
    try:
        for name in moved:
            (rig.state / name).rename(archive / name)
        os.fsync(src_root_fd)
        os.fsync(archive_fd)
    finally:
        os.close(archive_fd)
        os.close(src_root_fd)
    if new:
        originals = json.loads((archive / ACTIVE).read_bytes())
        write_json(rig.state / ACTIVE, [dict(originals[0], id="q1900000000.9", seq=9, text=NEW)])
    return archive


def old_expired_revive(rig):
    archive = archived_layout(rig, [ACTIVE])
    original = (archive / ACTIVE).read_bytes()
    with rig.boot(released=True) as ep:
        assert all(r.get("id") != ID for r in rows(ep))
        sid, sink = rig.seat(ep, seat_rpc=True)
        wait_for(lambda: any(r.get("id") == EXPIRED_ID and r.get("surface_id") == sid
                             and r.get("expired") is True for r in rows(ep)), "old expired rehome")
        assert sink.read_bytes() == b""
        revived = rig.rpc_from_seat(sink, ep, "queue.revive", entry_id=EXPIRED_ID, surface_id=sid)
        assert revived["ok"] and revived["result"]["revived"] is True, revived
        force_to_writer(ep, sid, EXPIRED_ID)
        wait_for(lambda: BODY.encode() in sink.read_bytes(), "old revived body did not reach PTY")
    assert (archive / ACTIVE).read_bytes() == original


def old_wal_gone(rig, holds_moved=False):
    moves = [ACTIVE, EXPIRED] + ([HOLDS] if holds_moved else [])
    archive = archived_layout(rig, moves)
    before = {n: (archive / n).read_bytes() for n in moves}
    with rig.boot(released=True) as ep:
        no_old(ep)
        reply = rpc(ep, "queue.revive", entry_id=EXPIRED_ID)
        assert reply["error"]["code"] == "not_found", reply
    assert {n: (archive / n).read_bytes() for n in moves} == before


def old_completed_writer(rig):
    moves = [ACTIVE, EXPIRED, HOLDS]
    archive = archived_layout(rig, moves, new=True)
    before = {n: (archive / n).read_bytes() for n in moves}
    with rig.boot(released=True) as ep:
        no_old(ep)
        _, sink = rig.seat(ep)
        wait_for(lambda: NEW.encode() in sink.read_bytes(), "old writer did not read fresh WAL")
        written = sink.read_bytes()
        assert written.count(NEW.encode()) == 1 and BODY.encode() not in written, written
    assert {n: (archive / n).read_bytes() for n in moves} == before


def old_alert_reconcile(rig, durable, incomplete=False):
    archive = archived_layout(rig, [ACTIVE, EXPIRED, HOLDS])
    if incomplete:
        write_json(rig.state / ACTIVE, [{"text": "unknown membership"}])
    path = rig.state / "alert-route-pending.json"
    now = time.time()
    write_json(path, {"v": 1, "saved_at": now, "routed_at": [], "cooldowns": [],
                      "pending": [{"name": "context.threshold", "surface": 42,
                                   "first_seen": now, "last_seen": now,
                                   "count": 0 if durable and not incomplete else 3,
                                   "summary": "role=worker-old context=62% threshold=60%",
                                   "admitted_as": ID, "admit_durable": durable}]})
    before = {name: (archive / name).read_bytes() for name in (ACTIVE, EXPIRED, HOLDS)}
    with rig.boot(released=True) as ep:
        no_old(ep)
        def reconciled():
            pending = [row for row in json.loads(path.read_bytes())["pending"]
                       if (row.get("name"), row.get("surface")) == ("context.threshold", 42)]
            if durable and not incomplete:
                return pending == []
            return len(pending) == 1 and pending[0]["count"] == 3 and pending[0]["admitted_as"] is None

        # The released worker schedules its own 30 s deadline after startup.
        # The pump's 30 s wake may precede that deadline by a scheduling tick.
        try:
            wait_for(reconciled, "released alert reconciliation did not persist", seconds=75)
        finally:
            write_json(rig.root / "alert-status.json", result(ep, "org.status").get("alert_route"))
    assert {name: (archive / name).read_bytes() for name in before} == before


def old_alert_readmission_cases(rig):
    old_alert_reconcile(rig, False)
    old_alert_reconcile(Rig(rig.root / "partial", rig.current, rig.old), True, incomplete=True)


def old_unlinked_alert_dispatch(rig):
    archive = archived_layout(rig, [ACTIVE, EXPIRED, HOLDS])
    original = (archive / ACTIVE).read_bytes()
    now = time.time()
    write_json(rig.state / "alert-route-pending.json", {
        "v": 1, "saved_at": now, "routed_at": [], "cooldowns": [],
        "pending": [{"name": "context.threshold", "surface": 42,
                     "first_seen": now, "last_seen": now, "count": 1,
                     "summary": "role=worker-old context=62% threshold=60%"}],
    })
    with rig.boot(released=True) as endpoint:
        no_old(endpoint)
        sid, sink = rig.seat(endpoint, "cso", seat_rpc=True)
        # Alert routing requires an agent registration in addition to the role
        # and the live foreground child. Register the actual fixture reader
        # from its own seat through the same public operation as a new agent.
        registered = rig.rpc_from_seat(sink, endpoint, "surface.set_meta", surface_id=sid,
                                       agent="row1-fixture", agent_bin="cat")
        assert registered["ok"] and registered["result"]["surface_id"] == sid, registered
        try:
            wait_for(lambda: b"worker-old" in sink.read_bytes(),
                     "unlinked inherited alert never reached the ordinary CSO writer",
                     seconds=365, interval=0.5)
        finally:
            write_json(rig.root / "alert-status.json", result(endpoint, "org.status").get("alert_route"))
        assert BODY.encode() not in sink.read_bytes()
    assert (archive / ACTIVE).read_bytes() == original


def archived_id_mutation(rig, revive):
    moves = [ACTIVE, EXPIRED, HOLDS]
    archive = archived_layout(rig, moves, new=True)
    before = {n: (archive / n).read_bytes() for n in moves}
    healthy_id = "q1900000000.9"
    if revive:
        raw = json.loads((rig.state / ACTIVE).read_bytes())
        write_json(rig.state / ACTIVE, [])
        write_json(rig.state / EXPIRED, [dict(raw[0], expired_at=time.time())])
    verb = "queue.revive" if revive else "queue.drop"
    lost = EXPIRED_ID if revive else ID
    with rig.boot() as ep:
        assert rpc(ep, verb, entry_id=lost)["error"]["code"] == "not_found"
        if revive:
            sid, sink = rig.seat(ep, seat_rpc=True)
            wait_for(lambda: any(r.get("id") == healthy_id and r.get("surface_id") == sid
                                 and r.get("expired") is True for r in rows(ep)), "healthy expired rehome")
            revived = rig.rpc_from_seat(sink, ep, verb, entry_id=healthy_id, surface_id=sid)
            assert revived["ok"] and revived["result"]["revived"], revived
        else:
            assert result(ep, verb, entry_id=healthy_id)["dropped"]
        no_old(ep)
    assert {n: (archive / n).read_bytes() for n in moves} == before


def stale_lock(rig):
    stale = rig.state / "stale.lock"
    stale.write_text("old unlocked record")
    with rig.boot():
        pass
    seed(rig.state)
    with rig.boot() as ep:
        no_old(ep)
        assert stale.read_text() == "old unlocked record"


def unassociated_names(rig):
    (rig.state / ".dangling.lock").symlink_to(rig.state / "missing")
    unreadable = rig.state / "unassociated.lock"
    unreadable.write_text("independent scratch name")
    unreadable.chmod(0)
    seed(rig.state)
    with rig.boot() as ep:
        no_old(ep)
        assert unreadable.lstat().st_mode & 0o777 == 0
        assert (rig.state / ".dangling.lock").is_symlink()


def transient_doctor(rig, faulty):
    assert rig.cli is not None, "supply the built cys CLI for the doctor contention specimen"
    if faulty:
        seed(rig.state)
    endpoint = rig.state / "a.sock"
    lock_path = rig.state / "a.lock"
    lock_path.touch()
    identity = lock_path.stat().st_ino
    env = dict(rig.env, CYS_SOCKET=str(endpoint), CYS_DOCTOR_LOCK_HOLD_MS="1000")
    log_path = rig.root / "doctor.log"
    with log_path.open("xb") as log, lock_path.open("rb") as lock:
        doctor = subprocess.Popen([str(rig.cli), "doctor", "--json"], env=env, cwd=rig.root,
                                  stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
        try:
            def is_held():
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError:
                    return True
                fcntl.flock(lock, fcntl.LOCK_UN)
                return False

            wait_for(is_held, "doctor never held the real endpoint lock", doctor)
            with rig.launch() as (ep, child):
                rig.wait_ready(ep, child)
                assert lock_path.stat().st_ino == identity
                assert doctor.wait(timeout=30) >= 0, "doctor was terminated during startup"
                if faulty:
                    no_old(ep)
        finally:
            if doctor.poll() is None:
                doctor.terminate()
                doctor.wait(timeout=10)


def doctor_cases(rig):
    transient_doctor(rig, False)
    transient_doctor(Rig(rig.root / "fault", rig.current, rig.old, rig.cli), True)


def immutable_refusal(rig, diagnostic):
    assert sys.platform == "darwin", "this specimen needs the macOS immutable flag"
    seed(rig.state, expired=True)
    original = (rig.state / EXPIRED).stat()
    target = rig.state / EXPIRED
    source = (rig.state / ACTIVE).read_bytes()
    os.chflags(target, original.st_flags | stat.UF_IMMUTABLE)
    try:
        with rig.boot() as ep:
            sid, sink = rig.seat(ep, "worker-fresh")
            replies = []
            deadline = time.monotonic() + 35
            while time.monotonic() < deadline:
                reply = rpc(ep, "surface.send_text", surface_id=sid, text=NEW, queued=True)
                replies.append(reply)
                assert not reply["ok"], reply
                assert "queue_entry_id" not in reply.get("result", {}), reply
                msg = reply["error"]["message"]
                if "Queue quarantine incomplete" in msg:
                    break
                assert "Queue quarantine in progress" in msg, reply
                time.sleep(0.1)
            else:
                raise AssertionError("no standing quarantine refusal within the response budget")
            no_old(ep)
            assert target.stat().st_ino == original.st_ino
            rig.bytes_archived({ACTIVE: source})
            result(ep, "surface.send_text", surface_id=sid, text=NEW)
            wait_for(lambda: NEW.encode() in sink.read_bytes(), "ordinary direct writer did not respond")
            assert BODY.encode() not in sink.read_bytes()
            if diagnostic:
                assert EXPIRED in msg and "Operation not permitted" in msg, msg
                assert "Clear the uchg or schg flag that prevents changes to this file." in msg, msg
            write_json(rig.root / "queue-refusals.json", replies)
    finally:
        locations = [p for p in rig.state.rglob(EXPIRED)
                     if p.is_file() and p.stat().st_ino == original.st_ino]
        assert len(locations) == 1, locations
        os.chflags(locations[0], original.st_flags)
    with rig.boot() as ep:
        no_old(ep)
        sid, _ = rig.seat(ep, "worker-fresh")
        entry = enqueue(ep, sid, text=NEW, queued=True)
        assert_wal(rig.state, entry["queue_entry_id"], NEW)


def same_endpoint_witness(rig):
    stale = rig.state / "a.lock"
    stale.touch()
    seed(rig.state)
    with rig.boot() as ep:
        no_old(ep)
        with stale.open("rb") as held:
            try:
                fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                raise AssertionError("the endpoint descriptor is no longer held")


def clean_lockless_start(rig):
    # Opening a directory as the updateable endpoint lock fails even when
    # the process can otherwise read and write its scratch state directory.
    (rig.state / "a.lock").mkdir()
    seed(rig.state, hold="missing")
    with rig.boot() as endpoint:
        status = result(endpoint, "org.status")
        lock = status.get("endpoint_lock")
        assert lock and lock["state"] == "unavailable" and lock["error"], status
        assert any(row.get("id") == ID for row in rows(endpoint))
        assert not list(rig.state.glob("queue-quarantine-*"))


def witnessed_drain_and_restart(rig):
    seed(rig.state)
    with rig.boot() as ep:
        def complete():
            status = result(ep, "org.status").get("queue_quarantine", {})
            return status.get("state") == "complete"
        wait_for(complete, "initial custody witness never became ready")
        sid, sink = rig.seat(ep, "worker-fresh")
        initial = enqueue(ep, sid, text=NEW, queued=True)["queue_entry_id"]
        if NEW.encode() not in sink.read_bytes():
            force_to_writer(ep, sid, initial)
        wait_for(lambda: NEW.encode() in sink.read_bytes(), "fresh queue entry never drained")
        wait_for(lambda: (rig.state / ACTIVE).read_bytes() == b"[]", "drain never persisted exact []")
    with rig.boot() as ep:
        no_old(ep)
        sid, _ = rig.seat(ep, "worker-fresh")
        fresh = enqueue(ep, sid, text="after the empty WAL", queued=True)["queue_entry_id"]
        assert fresh != initial
        assert fresh.split(".", 1)[0] == initial.split(".", 1)[0]


def completed_head_ack(rig):
    seed(rig.state)
    original = (rig.state / ACTIVE).read_bytes()
    with rig.boot() as endpoint:
        def completed_notice():
            notice = result(endpoint, "org.status").get("queue_quarantine", {})
            return notice if notice.get("state") == "complete" else None

        wait_for(completed_notice, "completed quarantine notice never appeared")
        notice = completed_notice()
        archive = rig.bytes_archived({ACTIVE: original})[ACTIVE]
        params = dict(notice_id=notice["id"], revision=notice["revision"])
        denied = rpc(endpoint, "queue.quarantine_ack", **params)
        assert not denied["ok"] and denied["error"]["code"] == "acl_denied", denied
        assert completed_notice()["revision"] == notice["revision"]
        _, head = rig.seat(endpoint, seat_rpc=True)
        accepted = rig.rpc_from_seat(head, endpoint, "queue.quarantine_ack", **params)
        write_json(rig.root / "ack-results.json", dict(denied=denied, accepted=accepted))
        assert accepted["ok"] and accepted["result"]["acknowledged"], accepted
        assert "queue_quarantine" not in result(endpoint, "org.status")
    with rig.boot() as endpoint:
        assert "queue_quarantine" not in result(endpoint, "org.status")
        assert archive.read_bytes() == original
        no_old(endpoint)


CASES = {
    "A1.01": clean_missing,
    "A1.02": known_hold,
    "A1.03": lambda r: fault_excludes(r, "directory"),
    "A1.04": lambda r: fault_excludes(r, "unreadable"),
    "A1.05": lambda r: inherited_writer(r, "invalid", False),
    "A1.07": mixed_wal,
    "A1.08": lambda r: archive_bytes(r, True),
    "A1.09": lambda r: direct_writer(r, "invalid"),
    "A1.10": lambda r: fresh_enqueue(r, False),
    "A1.11": queued_return,
    "A2.17": lambda r: archived_id_mutation(r, False),
    "A2.18": lambda r: archived_id_mutation(r, True),
    "A6.14": lambda r: inherited_writer(r, "directory", False),
    "A6.15": lambda r: inherited_writer(r, "invalid", False),
    "A6.16": lambda r: inherited_writer(r, "directory", True),
    "A6.17": lambda r: inherited_writer(r, "invalid", True),
    "A6.20": lambda r: direct_writer(r, "missing"),
    "Q03-old": old_expired_revive,
    "Q04-old": old_wal_gone,
    "Q05-old": lambda r: old_wal_gone(r, holds_moved=True),
    "Q06": lambda r: fresh_enqueue(r, True),
    "Q07": lambda r: archive_bytes(r, False),
    "Q10": old_completed_writer,
    "Q11": lambda r: fresh_enqueue(r, True),
    "Q13": lambda r: old_writer_blocks(r, False),
    "Q16-old": lambda r: old_alert_reconcile(r, True),
    "Q17-old": old_alert_readmission_cases,
    "Q17-old-unlinked": old_unlinked_alert_dispatch,
    "Q19-identity": identity_without_content,
    "Q26-status-visibility": alert_notice_human_and_json,
    "Q22-completed-head-ack": completed_head_ack,
    "Q23-Mac-refusal": lambda r: immutable_refusal(r, False),
    "Q27": released_writer_cases,
    "Q28-Mac": lambda r: immutable_refusal(r, False),
    "Q32": alias_clean,
    "Q33": stale_lock,
    "Q34": unassociated_names,
    "Q35": doctor_cases,
    "Q36": same_endpoint_witness,
    "Q38-Mac-refusal": lambda r: immutable_refusal(r, True),
    "Q43": clean_lockless_start,
    "Q47": witnessed_drain_and_restart,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--current", type=Path, required=True)
    parser.add_argument("--released", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--released-sha256")
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("cells", choices=sorted(CASES), nargs="+")
    args = parser.parse_args()
    current = args.current.resolve(strict=True)
    released = args.released.resolve(strict=True) if args.released else None
    cli = args.cli.resolve(strict=True) if args.cli else None
    if released:
        with released.open("rb") as executable:
            got = hashlib.file_digest(executable, "sha256").hexdigest()
        assert got == args.released_sha256, (released, got)
    assert sys.platform != "win32", "the NTFS cells require the Windows runner"
    root = args.evidence.resolve()
    # Each specimen owns its names exclusively. Reusing a directory can hide a failed restore.
    root.mkdir(mode=0o700)
    failed = []
    for i, cell in enumerate(args.cells, 1):
        rig = Rig(root / str(i), current, released, cli)
        try:
            CASES[cell](rig)
        except Exception:
            (rig.root / "failure.txt").write_text(traceback.format_exc())
            failed.append(cell)
            print(f"FAIL {cell} {rig.root}", flush=True)
        else:
            print(f"PASS {cell} {rig.root}", flush=True)
    print(f"ROW1-A tested={len(args.cells)} failed={len(failed)} cells={','.join(failed)}")
    return bool(failed)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--seat-rpc":
        seat_rpc_once(Path(sys.argv[2]))
    else:
        sys.exit(main())

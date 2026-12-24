"""Real group/cancellation interleavings for the staged profile tests."""
from contextlib import contextmanager
import os
from pathlib import Path
import signal
import subprocess
import sys
import time
from unittest import mock

from test_known_issue_stage import SCRIPTS, StagedControls, live_group_members, load_script

mode, cert_str = sys.argv[1:]
cert = Path(cert_str)
renderer = load_script(SCRIPTS, "render_known_issue_evidence")
renderer.TIMEOUT = 2
fixture = StagedControls()
fixture.setUp()
mask = signal.pthread_sigmask(signal.SIG_BLOCK, [])
callbacks = []
read, write = os.pipe()
os.set_blocking(write, False)
previous_fd = signal.set_wakeup_fd(write)
real_kill = os.killpg
real_start = subprocess.Popen
signals = (signal.SIGINT, signal.SIGTERM)
def prior_handler(sig, _):
    callbacks.append(sig)
    if sig == signal.SIGINT:
        raise KeyboardInterrupt

previous = {sig: signal.signal(sig, prior_handler) for sig in signals}
handlers = {sig: signal.getsignal(sig) for sig in signals}

payload = (
    "import os,pathlib,subprocess,sys,time; "
    "child=subprocess.Popen([sys.executable,'-c','import time; time.sleep(30)']); "
    "pathlib.Path(sys.argv[1]).write_text(f'{os.getpgrp()} {child.pid}'); "
    "time.sleep(30)"
)

@contextmanager
def owned_group():
    with renderer.process_group([sys.executable, "-c", payload, str(cert)], cert.parent) as resource:
        until = time.monotonic() + 3
        while not cert.is_file() and time.monotonic() < until:
            time.sleep(0.01)
        assert cert.is_file()
        yield resource

def start(*args, **kwargs):
    proc = real_start(*args, **kwargs)
    if kwargs.get("start_new_session") and mode == "launch":
        until = time.monotonic() + 3
        while not cert.is_file() and time.monotonic() < until:
            time.sleep(0.01)
        assert cert.is_file()
        os.kill(os.getpid(), signal.SIGTERM)
    return proc

def kill(group, sig):
    if mode == "double":
        os.kill(os.getpid(), signal.SIGINT)
    return real_kill(group, sig)

def observe(documents):
    if mode in ("timeout", "launch"):
        renderer._run([sys.executable, "-c", payload, str(cert)], cert.parent)
    else:
        with owned_group():
            if mode == "double":
                os.kill(os.getpid(), signal.SIGTERM)
            if mode == "exception":
                raise ValueError("fixture exception")
    if mode == "success":
        return renderer.observe(documents)
    raise AssertionError("fixture cancel did not end observation")

try:
    if mode == "success":
        renderer.TIMEOUT = 35
    with mock.patch.object(renderer.os, "killpg", side_effect=kill), \
            mock.patch.object(renderer.subprocess, "Popen", side_effect=start):
        result = fixture.stage(fixture.inputs(), observer=observe)
    group, descendant = map(int, cert.read_text().split())
    assert live_group_members(group) == [], (group, descendant)
    assert all(signal.getsignal(sig) is handlers[sig] for sig in signals)
    assert mask == signal.pthread_sigmask(signal.SIG_BLOCK, [])
    assert signal.set_wakeup_fd(write) == write
    assert not callbacks, callbacks
    assert not result["promotion_ready"]
    if mode == "success":
        assert result["verdict"] == "STAGED-EVIDENCE-PASS", result
    else:
        assert result["verdict"] == "UNMEASURED", result
    print(f"{mode}: image result {result['verdict']}, zero live members, signal state restored")
finally:
    for sig, handler in previous.items():
        signal.signal(sig, handler)
    signal.set_wakeup_fd(previous_fd)
    os.close(read)
    os.close(write)

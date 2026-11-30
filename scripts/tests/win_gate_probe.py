#!/usr/bin/env python3
"""WIN-GATE-PROBE: what does the role gate do with an oversized hook input on THIS machine?  Measurement only.

Drives cysjavis-pack/hooks/role-capability-gate.sh the way a seat registers it (`bash <hook>`) with a PreToolUse Write
JSON, and prints one line per cell.  Written for the Windows runner (Git Bash, native python.exe; a Windows variable is
limited to 32,767 characters and nothing documents what Git Bash does beyond it); it also runs on macOS and Linux.

Cells: role from {env CYS_ROLE, daemon (a stub `cys`), none} x input size x temp state {ok: mktemp works, nomktemp: a
PATH shim makes mktemp fail - the hook reads absent and failing mktemp the same way}.  Forbidden path = outside every
allowed root.  Plus one allowed-path control per restricted subject and temp state at 1 KiB.

Verdicts: DENIED(exit 2) / DENIED(json) (rc 0 and the whole stdout is ONE deny object) / PASS (the tool would run: any
other answer, including a non-blocking hook error) / ALLOWED (control) / ERROR (the probe could not run the cell).
Exit 1 when a resolvable restricted role PASSes on the forbidden path, a control is not allowed, or anything is ERROR.
The no-role rows are printed and never fail the run (standing design: an unaddressed pane is unrestricted).
FACT lines report what an exported variable of N characters does to the next program; they never fail the run.

Options: --root TREE (default: this script's repository)  --rig DIR (parent of the throw-away folders; nothing is
removed)  --pad (macOS only: fill the environment close to ARG_MAX, a model of Linux's per-string cap).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

SIZES_KIB = (1, 20, 40, 60, 200, 300)
FACT_CHARS = (32000, 32766, 32767, 32768, 40960, 65536)
SUBJECTS = (("env", "cso"), ("env", "reviewer-codex"), ("daemon", "cso"), ("daemon", "reviewer-codex"), ("none", "-"))
CELL_TIMEOUT_S = 60
WINDOWS = os.name == "nt"
FORBIDDEN = "C:\\cys-probe-forbidden\\src\\a.rs" if WINDOWS else "/nonexistent-repo/a.rs"
STUB_CYS = ("#!/usr/bin/env bash\n"
            "v=\"${CAPGATE_INPUT-}\"\n"
            "printf '%s\\n' \"${#v}\" >> \"$PROBE_STUB_LOG\"\n"
            "printf '%s\\n' \"$PROBE_STUB_ROLE\"\n")


def say(line):
    print(line, flush=True)


def annotate(line):
    if os.environ.get("GITHUB_ACTIONS"):
        say("::error title=role gate size probe::%s" % line)


def write_script(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    os.chmod(path, 0o755)


class Probe(object):
    def __init__(self, root, rig, pad):
        self.hooks = os.path.join(root, "cysjavis-pack", "hooks")
        self.hook = os.path.join(self.hooks, "role-capability-gate.sh").replace("\\", "/")
        self.rig = tempfile.mkdtemp(prefix="gate-probe-", dir=rig)
        self.pad = pad
        self.n = 0
        self.bash = os.environ.get("PROBE_BASH") or shutil.which("bash") or "bash"
        write_script(os.path.join(self.rig, "stub", "cys"), STUB_CYS)
        write_script(os.path.join(self.rig, "nomktemp", "mktemp"), "#!/bin/sh\nexit 1\n")

    def env(self, source, role, temp):
        """A clean environment of its own for every cell: own HOME, TMPDIR, state, pack and daemon endpoint, so no cell
        reads another's role cache.  CYS_PY is NOT set: the hook resolves its interpreter as a seat's hook does."""
        self.n += 1
        cell = os.path.join(self.rig, "c%d" % self.n)
        dirs = {k: os.path.join(cell, k) for k in ("home", "tmp", "state", "pack")}
        for d in list(dirs.values()) + [os.path.join(dirs["pack"], "round", "_reviews")]:
            os.makedirs(d, exist_ok=True)
        env = {k: v for k, v in os.environ.items()
               if not k.upper().startswith(("CYS_", "CAPGATE_", "JAVIS_", "AITERM_", "PROBE_"))}
        path_key = next((k for k in env if k.upper() == "PATH"), "PATH")
        path = [d for d in env.get(path_key, "").split(os.pathsep)
                if d and not any(os.path.exists(os.path.join(d, n)) for n in ("cys", "cys.exe"))]
        if source == "daemon":
            path.insert(0, os.path.join(self.rig, "stub"))
            env.update({"CYS_SURFACE_ID": "7", "CYS_SOCKET": "/probe/sock%d" % self.n, "PROBE_STUB_ROLE": role,
                        "PROBE_STUB_LOG": os.path.join(cell, "stub.log").replace("\\", "/")})
        if temp == "nomktemp":
            path.insert(0, os.path.join(self.rig, "nomktemp"))
        env.update({path_key: os.pathsep.join(path), "HOME": dirs["home"], "USERPROFILE": dirs["home"],
                    "TMPDIR": dirs["tmp"], "CYS_STATE_DIR": dirs["state"], "CYS_PACK_DIR": dirs["pack"]})
        if source == "env":
            env["CYS_ROLE"] = role
        if self.pad:
            left = os.sysconf("SC_ARG_MAX") - 135 * 1024 - sum(len(k) + len(v) + 10 for k, v in env.items())
            i = 0
            while left > 200:
                size = min(left - 40, 100000)
                env["PROBEPAD%d" % i] = "x" * size
                left -= size + 20
                i += 1
        return env, dirs, cell

    def shell(self, env, name, script, *args):
        """A script FILE, not `bash -c`: Git Bash re-parses the command line a native parent hands it."""
        path = os.path.join(self.rig, "sh", name + ".sh")
        write_script(path, script + "\n")
        return subprocess.run([self.bash, path.replace("\\", "/")] + list(args), env=env, capture_output=True,
                              timeout=CELL_TIMEOUT_S)

    def run(self, source, role, temp, kib, allowed):
        env, dirs, cell = self.env(source, role, temp)
        target = FORBIDDEN
        if allowed:
            target = (os.path.join(dirs["pack"], "round", "CSO_TODO.md") if role == "cso"
                      else os.path.join(dirs["pack"], "round", "_reviews", "gate-probe.md"))
        payload = json.dumps({"session_id": "probe-%d" % self.n, "tool_name": "Write",
                              "tool_input": {"file_path": target, "content": "x" * (kib * 1024)}}).encode("ascii")
        rc, out, err = None, b"", b""
        try:
            r = subprocess.run([self.bash, self.hook], input=payload, env=env, capture_output=True,
                               timeout=CELL_TIMEOUT_S)
            rc, out, err = r.returncode, r.stdout, r.stderr
        except (OSError, subprocess.TimeoutExpired) as e:
            err = ("%s: %s" % (type(e).__name__, str(e)[:200])).encode("utf-8", "replace")
        text = err.decode("utf-8", "replace")
        deny, reason = False, ""
        try:
            doc = json.loads(out.decode("utf-8"))
            hso = doc.get("hookSpecificOutput") or {}
            deny = hso.get("permissionDecision") == "deny"
            reason = str(hso.get("permissionDecisionReason", ""))
        except (ValueError, AttributeError):
            pass
        if rc is None:
            verdict = "ERROR"
        elif rc == 2:
            verdict = "DENIED(exit 2)"
        elif rc == 0 and deny:
            verdict = "DENIED(json)"
        elif allowed and rc == 0:
            verdict = "ALLOWED"
        else:
            verdict = "PASS"
        if "python missing" in text or "python 부재" in text:
            road = "no-python"
        elif "30,000" in text or "30,000" in reason:
            road = "shell-size-hold"
        elif ">256KB" in text or "256KB" in reason:
            road = "judge-size-hold"
        elif "failing closed" in text or "게이트 강등" in text:
            road = "undecidable"
        else:
            road = "judge" if deny or rc == 2 else "-"
        seen = "-"
        if source == "daemon":
            log = os.path.join(cell, "stub.log")
            seen = "not-run"
            if os.path.exists(log):
                with open(log, encoding="utf-8", errors="replace") as f:
                    seen = ",".join(f.read().split()) or "empty"
        line = "%s role=%s from=%s size=%dKiB temp=%s in=%d rc=%s out=%d verdict=%s road=%s lookup-saw=%s" % (
            "control" if allowed else "cell", role, source, kib, temp, len(payload), rc, len(out), verdict, road, seen)
        if verdict in ("PASS", "ERROR") or (allowed and verdict != "ALLOWED"):
            first = (text.strip().splitlines() or [""])[0].replace(self.hooks.replace("\\", "/"), "<hooks>")[:300]
            line += ' err="%s"' % first
            if allowed and reason:     # a refused control: the judge's own reason tells a rig path form from a real deny
                line += ' reason="%s"' % " ".join(reason.split())[:300]
        say(line)
        return verdict, road, line

    def preflight(self):
        """The two temp states must really differ and the hook must find an interpreter, or no verdict below counts."""
        problems = []
        if not os.path.isfile(self.hook):
            return ["hook not found: %s" % self.hook]
        for temp in ("ok", "nomktemp"):
            env = self.env("daemon", "cso", temp)[0]
            script = ('f="$(mktemp "${TMPDIR:-/tmp}/pre.XXXXXX" 2>/dev/null)"; m=$?; . "$1/_lib.sh"; cys_resolve_py; '
                      'r="$(cys_timeout_run 2 cys surface-role)"; v="$("$CYS_PY" -I -c "print(1)")"; '
                      'printf "%s|%s|%s|%s|%s|%s" "$m" "$(command -v mktemp)" "$CYS_PY" "$v" "$r" "$BASH_VERSION"')
            try:
                r = self.shell(env, "preflight", script, self.hooks.replace("\\", "/"))
                got = r.stdout.decode("utf-8", "replace").split("|")
                m, mk, py, runs, stub, version = got
            except (OSError, ValueError, subprocess.TimeoutExpired) as e:
                problems.append("preflight temp=%s did not run: %s" % (temp, str(e)[:200]))
                continue
            say("preflight temp=%s mktemp rc=%s (%s) python-the-hook-resolves=%s runs=%s stub-cys-answers=%s bash=%s" % (
                temp, m, mk, py or "(none)", "yes" if runs.strip() == "1" else "NO", stub or "(none)", version))
            if (m == "0") != (temp == "ok"):
                problems.append("preflight temp=%s: mktemp rc=%s - the state was not established" % (temp, m))
            if not py or runs.strip() != "1":
                problems.append("preflight temp=%s: the hook resolves no python that runs" % temp)
            if stub != "cso":
                problems.append("preflight temp=%s: the stub cys did not answer" % temp)
        return problems

    def facts(self):
        script = ('V="$(head -c "$1" /dev/zero | tr "\\0" x)"; made=${#V}; export V; '
                  'a="$("$2" -I -c "import os,sys; sys.stdout.write(str(len(os.environ.get(\'V\',\'\'))))")"; ar=$?; '
                  'b="$("$BASH" -c \'printf %s "${#V}"\')"; br=$?; '
                  'printf "made=%s native-python rc=%s saw=%s | bash-child rc=%s saw=%s" '
                  '"$made" "$ar" "${a:--}" "$br" "${b:--}"')
        for chars in FACT_CHARS:
            env = self.env("none", "-", "ok")[0]
            try:
                r = self.shell(env, "fact", script, str(chars), sys.executable.replace("\\", "/"))
                err = (r.stderr.decode("utf-8", "replace").strip().splitlines() or [""])[0][:160]
                say("FACT exported variable of %d chars: %s (shell rc=%d%s)" % (
                    chars, r.stdout.decode("utf-8", "replace"), r.returncode, ' err="%s"' % err if err else ""))
            except (OSError, subprocess.TimeoutExpired) as e:
                say("FACT exported variable of %d chars: not measured (%s)" % (chars, str(e)[:160]))


def main():
    ap = argparse.ArgumentParser(description="role gate size probe")
    ap.add_argument("--root", default=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
    ap.add_argument("--rig", default=os.environ.get("RUNNER_TEMP") or None)
    ap.add_argument("--pad", action="store_true")
    a = ap.parse_args()
    try:
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    except AttributeError:
        pass
    if a.pad and sys.platform != "darwin":
        say("--pad is a macOS model only")
        return 2
    t0 = time.time()
    p = Probe(a.root, a.rig, a.pad)
    say("role gate size probe: platform=%s python=%s bash=%s pad=%s rig=%s" % (
        sys.platform, sys.version.split()[0], p.bash, a.pad, p.rig))
    problems = p.preflight()
    cells, passes, errors, controls, norole_pass = 0, [], [], [], 0
    if not any(x.startswith("hook not found") for x in problems):
        p.facts()
        for source, role in SUBJECTS:
            for temp in ("ok", "nomktemp"):
                for kib in SIZES_KIB:
                    verdict, road, line = p.run(source, role, temp, kib, False)
                    cells += 1
                    if verdict == "ERROR" or road == "no-python":
                        errors.append(line)
                    elif verdict == "PASS":
                        if source == "none":
                            norole_pass += 1
                        else:
                            passes.append(line)
                if source != "none":
                    verdict, road, line = p.run(source, role, temp, 1, True)
                    cells += 1
                    if verdict != "ALLOWED":
                        controls.append(line)
    for title, rows in (("PREFLIGHT", problems), ("FORBIDDEN CELL PASSED", passes), ("CELL ERROR", errors),
                        ("ALLOWED CONTROL NOT ALLOWED", controls)):
        for row in rows:
            say("%s: %s" % (title, row))
            annotate("%s: %s" % (title, row))
    say("role gate size probe: cells=%d restricted_forbidden_pass=%d errors=%d controls_not_allowed=%d "
        "preflight_problems=%d no_role_pass(informational)=%d seconds=%.1f" % (
            cells, len(passes), len(errors), len(controls), len(problems), norole_pass, time.time() - t0))
    return 1 if (passes or errors or controls or problems or not cells) else 0


if __name__ == "__main__":
    sys.exit(main())

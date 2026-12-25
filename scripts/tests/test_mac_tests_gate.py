"""0157-OWNRUN: the judge of `mac-tests-gate` in release.yml, cut out of the workflow file and run as a program.

The gate job has no checkout, so its judge (mac_gate.py) stands in release.yml as a heredoc with a marker of its own.
This file cuts that very text out, so there is no second copy that could differ. test_release_gate_pop.py does the same
for the windows-health judge and always takes the first block; it never sees this one.
No network, no PyYAML. The answers below have the shape of GitHub's raw answers.

    python3 scripts/tests/test_mac_tests_gate.py
"""
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
WORKFLOWS = os.path.join(HERE, "..", "..", ".github", "workflows")
RELEASE_YML = os.environ.get("MAC_GATE_RELEASE_YML_UNDER_TEST") or os.path.join(WORKFLOWS, "release.yml")
MAC_TESTS_YML = os.environ.get("MAC_GATE_MAC_TESTS_YML_UNDER_TEST") or os.path.join(WORKFLOWS, "mac-tests.yml")
MARKER = 'cat > "$MAC_GATE_PY" <<\'PY\''
PASS, CLOSED, WAIT = 0, 1, 2
SHA, REPO, ID = "a" * 40, "owner/repo", 1001
SIX = ["tests-mac-%s (aarch64-apple-darwin)" % n
       for n in ("cysd", "lib", "lib-repair", "phoenix", "todo-1", "todo-2")]


def read(path):
    with open(path, encoding="utf-8") as fh:
        return fh.read().replace("\r\n", "\n")


def cut_gate(text):
    """(judge, caller): the heredoc behind MARKER, and the lines of the same job after it."""
    lines = text.split("\n")
    at = [i for i, ln in enumerate(lines) if ln.strip() == MARKER]
    if len(at) != 1:
        raise AssertionError("the marker of the Mac judge is there %d times, wanted once: %s" % (len(at), MARKER))
    indent = len(lines[at[0]]) - len(lines[at[0]].lstrip())
    end = next((i for i in range(at[0] + 1, len(lines)) if lines[i].strip() == "PY"), None)
    if end is None:
        raise AssertionError("the end of the Mac judge (PY) was not found")
    judge = "\n".join(ln[indent:] for ln in lines[at[0] + 1:end]) + "\n"
    stop = next((i for i in range(end, len(lines)) if re.match(r"  [a-z0-9-]+:$", lines[i])), len(lines))
    return judge, "\n".join(lines[end + 1:stop])


def a_run(**kw):
    return dict({"id": ID, "path": ".github/workflows/mac-tests.yml", "event": "push", "status": "completed",
                 "conclusion": "success", "head_branch": "fix/x", "head_sha": SHA, "run_attempt": 1,
                 "head_repository": {"full_name": REPO}, "html_url": "https://example.invalid/1001"}, **kw)


def jobs_of(run_id=ID, attempt=1, names=SIX, **kw):
    rows = [dict({"run_id": run_id, "name": n, "status": "completed", "conclusion": "success",
                  "run_attempt": attempt, "head_sha": SHA}, **kw) for n in names]
    return {"total_count": len(rows), "jobs": rows}


class MacTestsGate(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text = read(RELEASE_YML)
        cls.judge, cls.caller = cut_gate(cls.text)

    def ask(self, want, word, runs, *jobs, **kw):
        answer = kw.get("answer") or {"total_count": len(runs), "workflow_runs": runs}
        with tempfile.TemporaryDirectory() as d:
            paths = []
            for name, value in [("runs", answer)] + [("jobs-%d" % i, j) for i, j in enumerate(jobs)]:
                paths.append(os.path.join(d, name + ".json"))
                with open(paths[-1], "w", encoding="utf-8") as fh:
                    json.dump(value, fh)
            program = os.path.join(d, "mac_gate.py")
            with open(program, "w", encoding="utf-8") as fh:
                fh.write(self.judge)
            r = subprocess.run([sys.executable, "-I", "-B", program, paths[0], kw.get("sha", SHA), REPO] + paths[1:],
                               capture_output=True, text=True, cwd=d)
        out = r.stdout + r.stderr
        self.assertEqual(r.returncode, want, out)
        self.assertIn(word, out)

    # ---- the judge
    def test_01_green_passes_also_as_a_repeated_attempt(self):
        self.ask(PASS, "PASS", [a_run()], jobs_of())
        self.ask(PASS, "PASS", [a_run(run_attempt=2)], jobs_of(attempt=2))

    def test_02_no_run_yet_and_an_unfinished_run_are_no_pass(self):
        self.ask(WAIT, "no run of mac-tests.yml", [])
        for status in ("queued", "in_progress", "waiting"):
            self.ask(WAIT, "is " + status, [a_run(status=status, conclusion=None)], jobs_of())

    def test_03_a_run_that_ended_other_than_green_closes(self):
        for end in ("failure", "cancelled", "skipped", "timed_out", None):
            self.ask(CLOSED, "ended %s" % end, [a_run(conclusion=end)], jobs_of())

    def test_04_each_of_the_six_jobs_must_be_there(self):
        for name in SIX:
            self.ask(CLOSED, "'%s' is there 0 times" % name, [a_run()], jobs_of(names=[n for n in SIX if n != name]))
        self.ask(CLOSED, "is there 2 times", [a_run()], jobs_of(names=SIX + SIX[:1]))

    def test_05_one_job_not_green_closes_though_the_run_says_success(self):
        for status, end in (("completed", "failure"), ("completed", "cancelled"), ("completed", "skipped"),
                            ("in_progress", None), ("queued", "success")):
            jobs = jobs_of()
            jobs["jobs"][3].update(status=status, conclusion=end)
            self.ask(CLOSED, "'%s' is %s, %s" % (SIX[3], status, end), [a_run()], jobs)

    def test_06_jobs_of_an_older_attempt_close_a_newer_attempt_is_waited_for(self):
        self.ask(CLOSED, "older attempt", [a_run(run_attempt=2)], jobs_of(attempt=1))
        self.ask(WAIT, "newer attempt", [a_run(run_attempt=1)], jobs_of(attempt=2))

    def test_07_an_older_green_run_does_not_cover_a_newer_one(self):
        self.ask(CLOSED, "run 1002 attempt 1 ended failure", [a_run(id=1002, conclusion="failure"), a_run()], jobs_of())
        self.ask(WAIT, "run 1002 is queued", [a_run(id=1002, status="queued", conclusion=None), a_run()], jobs_of())

    def test_08_another_commit_approves_nothing(self):
        self.ask(CLOSED, "another commit", [a_run(head_sha="b" * 40)], jobs_of())
        self.ask(CLOSED, "another commit", [a_run(head_sha="b" * 40, status="in_progress")], jobs_of())
        self.ask(CLOSED, "another commit", [a_run()], jobs_of(head_sha="b" * 40))
        self.ask(CLOSED, "without a whole commit", [a_run()], jobs_of(), sha=SHA[:9])

    def test_09_only_our_own_push_on_a_branch_may_speak(self):
        for word, change in (("event pull_request", {"event": "pull_request"}),
                             ("event workflow_dispatch", {"event": "workflow_dispatch"}),
                             ("another repository", {"head_repository": {"full_name": "fork/repo"}}),
                             ("another repository", {"head_repository": None}),
                             ("tag or no branch", {"head_branch": "v0.15.7"}),
                             ("another workflow", {"path": ".github/workflows/windows-health.yml"})):
            self.ask(CLOSED, word, [a_run(**change)], jobs_of())

    def test_10_a_list_that_is_not_whole_closes(self):
        self.ask(CLOSED, "list of runs is not whole", [a_run(id=i) for i in range(100)], jobs_of())
        self.ask(CLOSED, "list of runs is not whole", None, jobs_of(), answer={"total_count": 2, "workflow_runs": [a_run()]})
        self.ask(CLOSED, "list of jobs is not whole", [a_run()], dict(jobs_of(), total_count=7))

    def test_11_jobs_that_were_not_read_close(self):
        self.ask(CLOSED, "were not read", [a_run()])
        self.ask(CLOSED, "were not read", [a_run(id=1002), a_run()], jobs_of())

    def test_12_an_error_in_place_of_an_answer_closes(self):
        self.ask(CLOSED, "KeyError", None, answer={"message": "Not Found", "status": "404"})

    # ---- the judge and mac-tests.yml name the same six jobs
    def test_13_the_six_names_are_the_jobs_of_mac_tests_yml(self):
        space = {"__name__": "mac_gate"}
        exec(compile(self.judge, "mac_gate.py", "exec"), space)
        self.assertEqual(sorted(space["NAMES"]), sorted(SIX))
        body = read(MAC_TESTS_YML).split("\njobs:\n", 1)[1]
        shown = []
        for part in re.split(r"(?m)^(?=  [a-z0-9-]+:$)", body)[1:]:
            self.assertNotRegex(part, r"(?m)^    name:", "a job with a name: is shown under another name")
            target = re.findall(r"(?m)^        target: \[([^\],]+)\]$", part)
            self.assertEqual(len(target), 1, part.split("\n")[0])
            shown.append("%s (%s)" % (part.split(":")[0].strip(), target[0]))
        self.assertEqual(sorted(shown), sorted(SIX))

    # ---- the lines that ask GitHub
    def test_14_the_gate_asks_for_mac_tests_yml_by_name_on_this_commit(self):
        asked = re.findall(r"actions/workflows/([^/\s\"]+)/runs\?([^\"\s]+)\"", self.caller)
        self.assertEqual(asked, [("mac-tests.yml", "head_sha=$SHA&per_page=100")])
        self.assertIn("/jobs?filter=latest&per_page=100", self.caller)
        self.assertIn("\nPAGE = 100 ", self.judge)

    def test_15_no_projection_line_beside_the_one_of_windows_health(self):
        # test_release_gate_pop.py (g0) wants exactly one such line in the file; the Mac judge gets the raw answers.
        self.assertNotIn(".workflow_runs[]", self.judge + self.caller)
        self.assertEqual(sum(".workflow_runs[]" in ln for ln in self.text.split("\n")), 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)

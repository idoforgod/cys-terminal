#!/usr/bin/env python3
"""Tests for the non-executing census over saved Claude Bash records."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / "javis_redirect_census.py"
START = "2026-12-04T00:00:00Z"
END = "2026-12-11T00:00:00Z"
WHEN = "2026-12-08T02:00:00Z"
LANE = "dept-fixture"
LIMITS = {
    "source_only": True,
    "runtime_provenance": "UNKNOWN",
    "exemptions_applied": False,
    "enforcement": False,
    "no_candidate_meaning": "No candidate seen in the supported subset.",
}

# The CLI still runs as a real subprocess. In that subprocess, reject any
# attempt to start child work or contact an external service.
NO_EXEC = r"""
from pathlib import Path
import runpy
import sys

cli = sys.argv[1]
sys.argv = [cli] + sys.argv[2:]
sys.path.insert(0, str(Path(cli).parent))

def inspect(event, _args):
    if event.startswith(("subprocess.", "os.exec", "os.posix_spawn", "os.fork")) or event in (
        "os.system", "socket.connect",
    ):
        raise AssertionError("the saved-transcript census attempted execution or network I/O")

sys.addaudithook(inspect)
runpy.run_path(cli, run_name="__main__")
"""


def entry(tool_id, command, *, session="session-a", timestamp=WHEN, tool_name="Bash"):
    data = {
        "type": "assistant", "timestamp": timestamp, "sessionId": session,
        "message": {
            "role": "assistant",
            "content": [{
                "type": "tool_use", "id": tool_id, "name": tool_name,
                "input": {"command": command} if tool_name == "Bash" else {"path": "fixture.txt"},
            }],
        },
    }
    if timestamp is None:
        del data["timestamp"]
    if session is None:
        del data["sessionId"]
    return data


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def build_jsonl(rows):
    return b"".join(json.dumps(row, ensure_ascii=False).encode("utf-8") + b"\n" for row in rows)


class CensusCLI(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="row10-redirect-", dir="/tmp")
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.env = {"HOME": str(self.root), "PATH": "/usr/bin:/bin",
                    "CYS_PACK_DIR": str(self.root / "pack"), "CYS_SOCKET": str(self.root / "no-daemon.sock")}
        self.output = self.root / "census.json"

    def transcript(self, name, *rows, tail=b""):
        path = self.root / name
        path.write_bytes(build_jsonl(rows) + tail)
        return path

    def limits(self, output):
        for name, expected in LIMITS.items():
            self.assertEqual(output["limits"][name], expected, output)

    def run_census(self, *paths, export=False, counts_only=False):
        self.assertTrue(CLI.is_file(), "standalone redirect census command has not been added")
        before = {path: digest(path.read_bytes()) for path in paths}
        argv = [sys.executable, "-I", "-B", "-c", NO_EXEC, str(CLI),
                "--lane", LANE, "--from", START, "--until", END]
        for path in paths:
            argv += ["--transcript", str(path)]
        if counts_only:
            argv.append("--counts-only")
        if export:
            argv += ["--export", str(self.output)]
        process = subprocess.run(argv, cwd=self.root, env=self.env, capture_output=True,
                                 text=True, timeout=12)
        self.assertEqual(process.returncode, 0, process.stderr or process.stdout)
        self.assertEqual({path: digest(path.read_bytes()) for path in paths}, before)
        result = json.loads(process.stdout)
        self.assertEqual(result["lane"], LANE)
        self.limits(result)
        if export:
            exported = json.loads(self.output.read_bytes())
            self.limits(exported)
            sections = ("limits", "counts", "exclusions") if counts_only else (
                "limits", "counts", "observations", "unknown", "exclusions",
            )
            for section in sections:
                self.assertEqual(exported[section], result[section], section)
        return result

    def counters(self, result, *, observations=0, no_candidate=0, unknown=0, duplicate=0, conflict=0):
        expected = {
            "candidate_redirects": observations, "no_candidate_calls": no_candidate,
            "unknown_calls": unknown, "duplicate_rows": duplicate, "conflicting_identities": conflict,
        }
        self.assertEqual({field: result["counts"][field] for field in expected}, expected, result)
        self.assertEqual(len(result["observations"]), observations)
        self.assertEqual(len(result["unknown"]), unknown)

    def observed(self, result):
        return [(row["tool_use_id"], row["command_index"], row["argv"][0], row["operator"], row["descriptor"])
                for row in result["observations"]]

    def test_quoted_static_and_dot_segment_null_targets_are_observations(self):
        path = self.transcript("static.jsonl",
                               entry("quoted", 'printf "%s" sample 2>"/dev/null"'),
                               entry("dot", "printf '%s' sample >/dev/./null"))
        result = self.run_census(path)
        self.counters(result, observations=2)
        self.assertEqual(self.observed(result), [
            ("quoted", 0, "printf", ">", 2), ("dot", 0, "printf", ">", 1),
        ])
        for observation in result["observations"]:
            self.assertEqual(observation["target"], "/dev/null")

    def test_literal_and_comment_are_not_redirects_and_zero_summary_is_scoped(self):
        path = self.transcript("none.jsonl",
                               entry("comment", "printf '%s' sample # ignored 2>/dev/null"),
                               entry("literal", "printf '%s' '2>/dev/null'"),
                               entry("escaped", r"printf '%s' 2\>/dev/null"))
        result = self.run_census(path, export=True)
        self.counters(result, no_candidate=3)
        self.assertEqual(result["exclusions"], {})

    def test_active_double_quote_expansions_are_unknown(self):
        path = self.transcript("active.jsonl",
                               entry("parameter", 'printf "%s" "$target" > /dev/null'),
                               entry("command", 'printf "%s" "$(printf sample)" >/dev/null'),
                               entry("arithmetic", 'printf "%s" "$((2+3))" >/dev/null'),
                               entry("redirect-operand", 'printf "%s" sample >"$target"'))
        result = self.run_census(path)
        self.counters(result, unknown=4)
        self.assertEqual({row["tool_use_id"] for row in result["unknown"]},
                         {"parameter", "command", "arithmetic", "redirect-operand"})

    def test_inert_and_escaped_special_characters_leave_literal_redirect_visible(self):
        path = self.transcript("inert.jsonl",
                               entry("single", "printf '%s' '$(printf sample)' >/dev/null"),
                               entry("escaped", r'printf "%s" "\$target" >/dev/null'))
        result = self.run_census(path)
        self.counters(result, observations=2)
        self.assertEqual([row["tool_use_id"] for row in result["observations"]], ["single", "escaped"])

    def test_unsupported_construct_between_reads_taints_whole_call(self):
        path = self.transcript("unsupported.jsonl",
                               entry("group", 'printf a >/dev/null; (printf b); printf c >/dev/null'),
                               entry("test-expression", '[[ "$candidate" > /dev/null ]]'),
                               entry("heredoc", "cat <<'END'\nDiscard text >/dev/null\nEND\n"),
                               entry("ansi-c", "printf '%s' $'sample' >/dev/null"),
                               entry("continued", "printf '%s' " + chr(92) + "\n sample >/dev/null"))
        result = self.run_census(path)
        self.counters(result, unknown=5)
        self.assertTrue(all(row["reason_code"] for row in result["unknown"]))

    def test_command_ownership_background_pipeline_and_descriptor_order(self):
        path = self.transcript("ownership.jsonl", entry(
            "distinct", "command -v git >/dev/null & printf a 2>>/dev/null | cat &>/dev/null; printf b >/dev/null 2>&1",
        ))
        result = self.run_census(path)
        self.counters(result, observations=4)
        self.assertEqual(self.observed(result), [
            ("distinct", 0, "command", ">", 1),
            ("distinct", 1, "printf", ">>", 2),
            ("distinct", 2, "cat", "&>", "both"),
            ("distinct", 3, "printf", ">", 1),
        ])
        self.assertIs(result["observations"][0]["allow_entry_candidate"], True)
        self.assertIs(result["observations"][1]["allow_entry_candidate"], False)

    def test_exact_probe_candidate_never_suppresses_a_redirect(self):
        path = self.transcript("allow-shapes.jsonl",
                               entry("exact", "git rev-parse --verify -q HEAD >/dev/null"),
                               entry("near-miss", "git rev-parse --verify -q HEAD other >/dev/null"))
        result = self.run_census(path)
        self.counters(result, observations=2)
        self.assertEqual([row["allow_entry_candidate"] for row in result["observations"]], [True, False])
        for row in result["observations"]:
            self.assertEqual(row["runtime_provenance"], "UNKNOWN")

    def test_exact_duplicate_is_counted_once_but_conflict_is_never_counted(self):
        duplicate = entry("same", "printf one >/dev/null")
        first = self.transcript("first.jsonl", duplicate, entry("conflict", "printf two >/dev/null"))
        second = self.transcript("second.jsonl", duplicate, entry("conflict", "printf two"))
        for order in ((first, second), (second, first)):
            with self.subTest(input_order=[path.name for path in order]):
                result = self.run_census(*order)
                self.counters(result, observations=1, duplicate=1, conflict=1)
                self.assertEqual([row["tool_use_id"] for row in result["observations"]], ["same"])
                self.assertEqual(result["conflicts"], [
                    {"lane": LANE, "session_id": "session-a", "tool_use_id": "conflict"},
                ])

    def test_tool_use_identity_is_scoped_to_session(self):
        path = self.transcript("sessions.jsonl",
                               entry("repeat", "printf one >/dev/null", session="first-session"),
                               entry("repeat", "printf two 2>/dev/null", session="second-session"))
        result = self.run_census(path)
        self.counters(result, observations=2)
        self.assertEqual({row["session_id"] for row in result["observations"]},
                         {"first-session", "second-session"})

    def test_window_and_exclusion_counts_are_explicit(self):
        path = self.transcript(
            "exclusions.jsonl",
            entry("start-inclusive", "printf one >/dev/null", timestamp=START),
            entry("end-exclusive", "printf two >/dev/null", timestamp=END),
            entry("before-window", "printf three >/dev/null", timestamp="2026-12-03T23:59:59Z"),
            entry("no-session", "printf four >/dev/null", session=None),
            entry("no-time", "printf five >/dev/null", timestamp=None),
            entry("other-tool", None, tool_name="Read"),
            tail=b"not-json\n{\"type\":",
        )
        result = self.run_census(path, export=True)
        self.counters(result, observations=1)
        self.assertEqual([row["tool_use_id"] for row in result["observations"]], ["start-inclusive"])
        self.assertEqual(result["exclusions"], {
            "outside_window": 2, "missing_identity": 1, "missing_time": 1,
            "other_tool": 1, "malformed_json": 1, "partial_row": 1,
        })

    @unittest.skipIf(sys.platform == "win32", "requires creating a directory symlink")
    def test_transcript_read_refuses_a_link_above_the_parent(self):
        parent = self.root / "actual" / "sessions"
        parent.mkdir(parents=True)
        source = self.transcript("actual/sessions/session.jsonl", entry("real", "pwd"))
        alias = self.root / "alias"
        alias.symlink_to(self.root / "actual", target_is_directory=True)

        result = self.run_census(source, alias / "sessions" / source.name)

        self.counters(result, no_candidate=1)
        self.assertEqual(result["files"], 1)
        self.assertEqual(result["exclusions"], {"unreadable_file": 1})

    def test_large_bash_row_is_excluded_without_creating_a_partial_observation(self):
        command = "printf " + ("x" * (64 * 1024)) + " >/dev/null"
        path = self.transcript("large.jsonl", entry("large", command))
        result = self.run_census(path)
        self.counters(result)
        self.assertEqual(result["exclusions"], {"oversized_command": 1})

    def test_directory_qualified_null_spellings_are_unknown_before_normalization(self):
        path = self.transcript(
            "directory-targets.jsonl",
            entry("trailing-slash", "printf sample >/dev/null/"),
            entry("terminal-dot", "printf sample >/dev/null/."),
            entry("interior-dot", "printf sample >/dev/./null"),
        )
        result = self.run_census(path)
        self.counters(result, observations=1, unknown=2)
        self.assertEqual([item["tool_use_id"] for item in result["observations"]], ["interior-dot"])
        self.assertEqual({item["tool_use_id"] for item in result["unknown"]},
                         {"trailing-slash", "terminal-dot"})

    def test_unknown_share_uses_calls_not_redirect_nodes_in_every_output(self):
        path = self.transcript(
            "coverage.jsonl",
            entry("two-nodes", "printf sample >/dev/null 2>/dev/null"),
            entry("no-node", "printf sample"),
            entry("unknown", 'printf sample >"$target"'),
        )
        for counts_only in (False, True):
            with self.subTest(counts_only=counts_only):
                self.output = self.root / f"coverage-{counts_only}.json"
                result = self.run_census(path, export=True, counts_only=counts_only)
                self.assertEqual(result["counts"]["candidate_redirects"], 2)
                self.assertEqual(result["counts"].get("observed_calls"), 1)
                self.assertEqual(result["counts"]["no_candidate_calls"], 1)
                self.assertEqual(result["counts"]["unknown_calls"], 1)
                coverage = {"eligible_calls": 3, "unknown_calls": 1, "unknown_share": 1 / 3}
                self.assertEqual(result.get("coverage"), coverage)
                self.assertEqual(json.loads(self.output.read_bytes()).get("coverage"), coverage)
                if counts_only:
                    self.assertFalse({"observations", "unknown", "conflicts"} & result.keys())

    def test_zero_observation_and_empty_populations_publish_coverage(self):
        mixed = self.transcript("zero.jsonl", entry("none", "printf sample"),
                                entry("unknown", 'printf "%s" "$value"'))
        empty = self.transcript("empty.jsonl")
        for label, path, expected in (
            ("zero-observations", mixed, {"eligible_calls": 2, "unknown_calls": 1, "unknown_share": 0.5}),
            ("empty", empty, {"eligible_calls": 0, "unknown_calls": 0, "unknown_share": None}),
        ):
            with self.subTest(label=label):
                self.output = self.root / (label + ".json")
                result = self.run_census(path, export=True, counts_only=True)
                self.assertEqual(result["counts"]["candidate_redirects"], 0)
                self.assertEqual(result["counts"].get("observed_calls"), 0)
                self.assertEqual(result.get("coverage"), expected)
                self.assertEqual(json.loads(self.output.read_bytes()).get("coverage"), expected)

    def test_probe_label_requires_the_approved_redirect_configuration(self):
        path = self.transcript(
            "probe-redirection.jsonl",
            entry("single-stdout", "git rev-parse --verify -q HEAD >/dev/null"),
            entry("additional-file", "git rev-parse --verify -q HEAD >/dev/null 2>scratch.txt"),
            entry("extra-descriptor", "git rev-parse --verify -q HEAD 4>/dev/null"),
        )
        result = self.run_census(path)
        self.counters(result, observations=3)
        self.assertEqual([row["allow_entry_candidate"] for row in result["observations"]],
                         [True, False, False])

    def test_input_commands_are_data_even_if_they_could_create_a_file(self):
        marker = self.root / "must-not-be-created"
        path = self.transcript("inert-execution.jsonl",
                               entry("no-exec", 'printf literal > "' + str(marker) + '"'))
        result = self.run_census(path)
        self.counters(result, no_candidate=1)
        self.assertFalse(marker.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)

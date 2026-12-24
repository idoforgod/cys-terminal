#!/usr/bin/env python3
"""A subprocess audit trap exercises the production evaluator's split opener."""

from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


MODULE = Path(__file__).with_name("p7_recall_eval.py")
RIG = """
import collections, importlib.util, json, sys
from pathlib import Path
spec = importlib.util.spec_from_file_location("recall_eval", sys.argv[1])
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
collection = Path(sys.argv[2])
counts = collections.Counter()
sys.addaudithook(lambda event, args: module.open_scope(event, args, collection, "dev", counts))
rows, digest = module.load_split(collection, "dev")
assert rows["cases_H.jsonl"] == [{"id": "DEV-example"}]
try:
    if sys.argv[3] == "inject":
        (collection / "frozen" / "truth_H.jsonl").read_bytes()
    elif sys.argv[3] == "symlink":
        (collection.parent / "aliased-held-out.jsonl").read_bytes()
finally:
    print(json.dumps(dict(counts)), flush=True)
"""


class SplitTrap(unittest.TestCase):
    def test_dev_reads_own_rows_and_injected_held_out_read_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve() / "collection"
            root.mkdir()
            for name, identity in (("dev", "DEV-example"), ("frozen", "HELD-example")):
                split = root / name
                split.mkdir()
                files = {}
                for family in ("H", "S", "U", "M"):
                    for kind in ("cases", "truth"):
                        value = []
                        if family == "H":
                            value.append({"id": identity})
                        data = b"".join((json.dumps(row).encode() + b"\n") for row in value)
                        relative = f"{kind}_{family}.jsonl"
                        (split / relative).write_bytes(data)
                        files[relative] = hashlib.sha256(data).hexdigest()
                (split / "manifest.json").write_text(json.dumps(dict(split=name, files=files)))
            (root.parent / "aliased-held-out.jsonl").symlink_to(root / "frozen/truth_H.jsonl")
            for control, rc in (("clean", 0), ("inject", 1), ("symlink", 1)):
                with self.subTest(control=control):
                    run = subprocess.run([sys.executable, "-I", "-B", "-c", RIG,
                                          str(MODULE), str(root), control],
                                         capture_output=True, text=True, timeout=15)
                    self.assertEqual(run.returncode, rc, run.stderr)
                    counts = {"selected_opens": 9}
                    if rc:
                        counts["forbidden_attempts"] = 1
                    self.assertEqual(json.loads(run.stdout), counts)
                    if rc:
                        self.assertIn("PermissionError: benchmark split is not exposed", run.stderr)
                    else:
                        self.assertEqual(run.stderr, "")


if __name__ == "__main__":
    unittest.main(verbosity=2)

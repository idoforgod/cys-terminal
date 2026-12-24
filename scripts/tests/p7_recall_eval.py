#!/usr/bin/env python3
"""Evaluate P7 against one pre-separated split and record recall-on/off differences."""

import argparse
import ctypes
from collections import Counter
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sys
from unittest.mock import patch


REPO = Path(__file__).resolve().parents[2]
PRODUCT = REPO / "cysjavis-pack/bin/javis_overseer.py"
SETS = ("H", "S", "U", "M")
PAYLOADS = {f"{kind}_{name}.jsonl" for name in SETS for kind in ("cases", "truth")}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def jsonl(data):
    return [json.loads(raw) for raw in data.splitlines() if raw.strip()]


def open_scope(event, args, collection, split, counts):
    """Deny the parent inventory and all sibling-split access in this process."""
    if event not in ("open", "os.listdir", "os.scandir") or not args:
        return
    path = args[0]
    if not isinstance(path, (str, bytes, os.PathLike)):
        return
    path = Path(os.path.abspath(os.fsdecode(path)))
    selected = False
    for candidate in (path, Path(os.path.realpath(path))):
        try:
            relative = candidate.relative_to(collection)
        except ValueError:
            continue
        if not relative.parts or relative.parts[0] != split:
            counts["forbidden_attempts"] += 1
            raise PermissionError("benchmark split is not exposed to this run")
        selected = True
    if selected and event == "open":
        counts["selected_opens"] += 1


def load_split(collection, split, expected_manifest=None):
    root = collection / split
    manifest_file = root / "manifest.json"
    if root.is_symlink() or manifest_file.is_symlink() or manifest_file.stat().st_nlink != 1:
        raise ValueError("a split and its manifest must be physical inputs")
    manifest = manifest_file.read_bytes()
    if expected_manifest is not None and sha(manifest) != expected_manifest:
        raise ValueError("benchmark manifest does not match freeze")
    pin = json.loads(manifest)
    if pin["split"] != split or pin["files"].keys() != PAYLOADS:
        raise ValueError("unexpected split population")
    payloads = {}
    for name, expected in sorted(pin["files"].items()):
        file = root / name
        if file.is_symlink() or file.stat().st_nlink != 1:
            raise ValueError("a split input must not be a link")
        data = file.read_bytes()
        if sha(data) != expected:
            raise ValueError(f"changed split input {name}")
        payloads[name] = jsonl(data)
    return payloads, sha(manifest)


def load_reader():
    sys.path.insert(0, str(PRODUCT.parent))
    spec = importlib.util.spec_from_file_location("p7_eval_reader", PRODUCT)
    reader = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = reader
    spec.loader.exec_module(reader)
    reader.CFG = reader.load_cfg()
    return reader



def sending_vars(reader, session, line_no):
    with open(session, "rb") as stream:
        raw = next((row for index, row in enumerate(stream, 1) if index == line_no), b"")
    if not raw:
        return {}
    row = json.loads(raw)
    content = (row.get("message") or {}).get("content")
    values = {}
    for block in content if isinstance(content, list) else []:
        if isinstance(block, dict) and block.get("type") == "tool_use":
            command = (block.get("input") or {}).get("command")
            if isinstance(command, str) and "cys" in command and "send" in command:
                for send in reader.cys_sends(command):
                    values.update(reader.claim_cmd_vars(command, send["vars"]))
    return values


def file_rows(reader, payloads):
    records, evaluations, variables = {}, {}, {}
    collect = reader._add_claim_recall
    home = str(Path.home())
    for family in SETS:
        cases, labels = payloads[f"cases_{family}.jsonl"], payloads[f"truth_{family}.jsonl"]
        truth = {row["id"]: row["truth"] for row in labels}
        if len(truth) != len(labels) or len(cases) != len(truth) or {row["id"] for row in cases} != truth.keys():
            raise ValueError(f"case and label populations differ: {family}")
        for case in cases:
            rid = case["id"]
            if family == "U":
                yield dict(set=family, id=rid, truth=truth[rid], before=("NO_ALARM", "", ""),
                           after=("NO_ALARM", "", ""), binding=None)
                continue
            pack, session, line_no = case["pack"], case["transcript"], case["line"]
            key = (session, line_no)
            os.environ["CYS_PACK_DIR"] = pack
            roots = [p for p in (pack, os.path.join(pack, "round"), case["cwd"],
                                 home, home + "/.cys/pack", home + "/.cys/pack/round") if p]
            if key not in records:
                records[key] = reader.ClaimRecord(session, line_no)
                try:
                    variables[key] = sending_vars(reader, session, line_no)
                except (OSError, ValueError):
                    variables[key] = {}
            body = case["body"].strip()
            case_key = key, case["t"], body
            if case_key not in evaluations:
                changed = {}

                def record(*args):
                    changed.update(collect(*args))

                args = (body, case["t"], records[key], roots, variables[key])
                with patch.object(reader, "_add_claim_recall"):
                    off = reader.claim_verdicts(*args)
                with patch.object(reader, "_add_claim_recall", side_effect=record):
                    on = reader.claim_verdicts(*args)
                evaluations[case_key] = off, on, changed
            off, on, changed = evaluations[case_key]
            token = case["token"]
            missing = ("NO_VERDICT", "token not read", "")
            before, after = off.get(token, missing), on.get(token, missing)
            binding = changed.get(token)
            # A digest the line carries once belongs to one item: its scope may replace what the reader made of it,
            # by the captured bytes or by a hold.
            owned = body.count(token) == 1
            permitted = binding and (
                before[0] == "NO_VERDICT" or
                (binding[0] in ("retained-tree", "unversioned-held") and before[0] == "FOUND_ELSEWHERE") or
                (owned and binding[0] == "retained-tree") or
                (owned and binding[0] in ("unversioned-held", "receipt-held") and after[0] == "NO_VERDICT")
            )
            if before != after and not permitted:
                raise ValueError(f"recall changed an ineligible result: {family}/{rid}")
            yield dict(set=family, id=rid, truth=truth[rid], before=before, after=after, binding=binding)


def score(rows):
    values = Counter((row["set"], row["truth"], row["after"][0]) for row in rows)
    h_false = values["H", "OK", "ALARM"] + values["H", "NOT_FILE", "ALARM"]
    return dict(H_verified=values["H", "OK", "VERIFIED"], S_caught=values["S", "MISMATCH", "ALARM"],
                M_caught=values["M", "MISMATCH", "ALARM"], H_false=h_false,
                M_wrong=values["M", "MISMATCH", "VERIFIED"],
                H_not_file_verified=values["H", "NOT_FILE", "VERIFIED"],
                H_unscorable_alarms=values["H", "CHANGED", "ALARM"] + values["H", "UNSURE", "ALARM"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("collection", type=Path)
    parser.add_argument("split", choices=("dev", "dev2", "frozen"))
    parser.add_argument("out", type=Path)
    parser.add_argument("--frozen-commit")
    parser.add_argument("--frozen-tree")
    parser.add_argument("--frozen-manifest")
    args = parser.parse_args()
    # The rig host exports this symbol only after its kernel and inherited-fd
    # probes have passed in this same process. Environment flags cannot admit a run.
    try:
        active = ctypes.CDLL(None).p7_boundary_established()
    except (AttributeError, OSError):
        active = False
    if not active:
        parser.error("whole-reader file boundary missing; launch through the pinned macOS P7 rig")
    collection = args.collection.resolve(strict=True)
    exposure_bytes = Path(os.environ["P7_VERIFIED_EXPOSURE"]).read_bytes()
    exposure_hash = sha(exposure_bytes)
    if exposure_hash != os.environ["P7_VERIFIED_EXPOSURE_SHA"]:
        parser.error("reader exposure changed")
    exposure = json.loads(exposure_bytes)
    commit, tree = exposure["commit"], exposure["tree"]
    if (str(collection), args.split, str(args.out)) != (exposure["collection"], exposure["split"], exposure["out"]):
        parser.error("reader invocation differs from the pinned exposure")
    pinned = (args.frozen_commit, args.frozen_tree, args.frozen_manifest)
    if args.split == "frozen":
        if pinned != (commit, tree, exposure["files"][str(collection / "frozen" / "manifest.json")]):
            parser.error("frozen pins disagree with the launch receipt")
    elif any(pinned):
        parser.error("frozen pins are only accepted in held-out mode")

    counts = Counter()
    sys.addaudithook(lambda event, values: open_scope(event, values, collection, args.split, counts))
    payloads, manifest = load_split(collection, args.split, args.frozen_manifest)
    if args.split == "frozen":
        # Curated transcripts are held inside the sealed split; DEV cannot
        # reach them through a case that names a sibling directory.
        session_root = collection / "frozen"
        for family in ("H", "S", "M"):
            for case in payloads[f"cases_{family}.jsonl"]:
                session = Path(case["transcript"])
                if not session.is_absolute() or not session.resolve(strict=True).is_relative_to(session_root):
                    parser.error("a held-out case must use a transcript in its own physical split")
    reader = load_reader()
    rows = list(file_rows(reader, payloads))
    args.out.mkdir()
    with (args.out / "rows.jsonl").open("x", encoding="utf-8") as stream:
        for row in rows:
            print(json.dumps(row, ensure_ascii=False), file=stream)
    counts.update(rows=len(rows))
    result = dict(commit=commit, tree=tree, manifest=manifest, split=args.split,
                  score=score(rows), opens=dict(counts), exposure_sha256=exposure_hash, by_set=dict(Counter(row["set"] for row in rows)),
                  resolved_preserved=sum(row["before"][0] != "NO_VERDICT" for row in rows if row["set"] != "U"),
                  changed=sum(row["before"] != row["after"] for row in rows))
    with (args.out / "receipt.json").open("x") as stream:
        json.dump(result, stream, indent=2)
    print(json.dumps(result), flush=True)
    if result["score"]["H_false"] or result["score"]["M_wrong"] or counts["forbidden_attempts"]:
        sys.exit(1)


if __name__ == "__main__":
    main()

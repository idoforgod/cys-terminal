#!/usr/bin/env python3
"""Verify a locally approved issue inventory. This slice checks parsed HTML only."""
import argparse
from collections import defaultdict
from contextlib import ExitStack
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import stat
import unicodedata

MARKER = "known-issues-guidance-v1"
ID = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")
VERSION = re.compile(r"\d+\.\d+\.\d+")
GIT_ID = re.compile(r"[a-f0-9]{40}")
DIGEST = re.compile(r"[a-f0-9]{64}")
LOCALES = ("ko", "en")
CONTEXTS = {"select", "option", "optgroup", "script", "style", "template", "noscript"}
BLOCKS = {"br", "li", "ol", "p", "ul", "div"}
EVIDENCE_FLAGS = ("O_DIRECTORY", "O_NOFOLLOW", "O_NONBLOCK")
DIR_FD = os.open in os.supports_dir_fd
EVIDENCE_LIMIT = 16 * 1024 * 1024


def digest(raw):
    return sha256(raw).hexdigest()


def matches(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def normalize(text):
    return " ".join(unicodedata.normalize("NFC", text).split())


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate approval key: {key}")
        result[key] = value
    return result


def hidden(node):
    return (node.tag in CONTEXTS or "hidden" in node.attrib or "popover" in node.attrib
            or node.tag in ("details", "dialog") and "open" not in node.attrib)


def text_parts(node, *, outer=True, include_nested=False):
    if not isinstance(node.tag, str) or hidden(node):
        return
    if not outer and not include_nested and (node.tag in ("ol", "ul") or node.get("data-cys-issue-id") is not None):
        return
    if not outer and node.tag in BLOCKS:
        yield " "
    yield node.text or ""
    for child in node:
        yield from text_parts(child, outer=False, include_nested=include_nested)
        yield child.tail or ""
    if not outer and node.tag in BLOCKS:
        yield " "


def ancestry_of(node, parents):
    while node is not None:
        yield node
        node = parents.get(node)


def parse_page(parser, raw, mapping, side, archive):
    root = parser.parse(raw.decode("utf-8"))
    if any(code == "duplicate-attribute" for _, code, _ in parser.errors):
        return {}, [("ISSUE-MARKUP", side)]
    parents = {child: node for node in root.iter() for child in node}
    marked = [n for n in root.iter() if n.get("data-cys-release-marker") == MARKER]
    if len(marked) != 1:
        return {}, [("ISSUE-SECTION", side)]
    section = marked[0]
    if (section.tag != "section" or not any(n.tag == "main" for n in ancestry_of(section, parents))
            or any(hidden(n) for n in ancestry_of(section, parents))):
        return {}, [("ISSUE-SECTION", side)]
    section_nodes = set(section.iter())
    issues = defaultdict(dict)
    numbered = {}
    errors = []
    for node in root.iter():
        key = node.get("data-cys-issue-id")
        if key is not None and node not in section_nodes:
            errors.append(("ISSUE-CONTEXT", key))
            continue
        if node not in section_nodes:
            continue
        ancestry = list(ancestry_of(node, parents))
        if key is not None and (node.tag not in ("p", "li") or any(hidden(n) for n in ancestry)):
            errors.append(("ISSUE-HIDDEN" if any(hidden(n) for n in ancestry) else "ISSUE-MARKUP", key))
            continue
        if key is not None:
            locale = next((n.get("lang") for n in ancestry[:ancestry.index(section)] if n.get("lang")), "")
            text = normalize("".join(text_parts(node)))
            if not matches(ID, key) or locale not in ("", *LOCALES) or not text:
                errors.append(("ISSUE-MARKUP", key))
            elif locale in issues[key]:
                errors.append(("ISSUE-DUPLICATE", key))
            else:
                issues[key][locale] = text
        elif mapping is not None and node.tag in ("p", "li"):
            text = normalize("".join(text_parts(node)))
            m = re.match(r"^([1-9][0-9]{0,4})[.)] (.+)$", text)
            if m:
                ordinal = int(m[1])
                if ordinal in numbered:
                    errors.append(("ISSUE-DUPLICATE", str(ordinal)))
                elif any(hidden(n) for n in ancestry):
                    errors.append(("ISSUE-HIDDEN", str(ordinal)))
                else:
                    numbered[ordinal] = m[2]
    if mapping is not None:
        ordinals = list(mapping.values())
        if (len(set(ordinals)) != len(ordinals) or set(ordinals) - numbered.keys()
                or (side == "previous" or not archive) and numbered.keys() - set(ordinals)):
            errors.append(("BASELINE-COVERAGE" if side == "previous" else "ISSUE-MARKUP", side))
        else:
            for key, ordinal in mapping.items():
                if key in issues:
                    errors.append(("ISSUE-DUPLICATE", key))
                issues[key][""] = numbered[ordinal]
    return issues, errors


def read_proof(root, name):
    with ExitStack() as held:
        flags = os.O_RDONLY | os.O_NOFOLLOW
        parts = name.split("/")
        if any(part in ("", ".", "..") or "\\" in part for part in parts):
            raise ValueError("invalid relative evidence path")
        parent = root
        for part in parts[:-1]:
            parent = os.open(part, flags | os.O_DIRECTORY, dir_fd=parent)
            held.callback(os.close, parent)
        fd = os.open(parts[-1], flags | os.O_NONBLOCK, dir_fd=parent)
        held.callback(os.close, fd)
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError("expected a regular evidence file")
        with os.fdopen(fd, "rb", closefd=False) as stream:
            raw = stream.read(EVIDENCE_LIMIT + 1)
        if len(raw) > EVIDENCE_LIMIT or not raw.strip():
            raise ValueError("unusable evidence file")
        return digest(raw)


def check_proofs(records, required, missing, present, release, evidence_dir):
    errors = []
    proofs = {}
    for proof in records:
        key = proof.get("issue_id") if isinstance(proof, dict) else None
        if not matches(ID, key):
            errors.append(("FIXED-IDENTITY", "invalid issue ID"))
        elif key in proofs:
            errors.append(("FIXED-DUPLICATE", key))
        else:
            proofs[key] = proof
    for key in sorted(proofs.keys() - missing):
        errors.append(("FIXED-STILL-OPEN" if key in present else "FIXED-UNEXPECTED", key))
    for key in sorted(missing - proofs.keys()):
        errors.append(("ISSUE-MISSING", key))
    eligible = sorted(proofs.keys() & missing)
    if not eligible:
        return errors
    if not DIR_FD or not all(hasattr(os, flag) for flag in EVIDENCE_FLAGS):
        return errors + [("FIXED-EVIDENCE-UNMEASURED", key) for key in eligible]
    with ExitStack() as held:
        try:
            fd = os.open(evidence_dir, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        except (OSError, TypeError, ValueError):
            return errors + [("FIXED-EVIDENCE", key) for key in eligible]
        held.callback(os.close, fd)
        for key in eligible:
            proof = proofs[key]
            if any(proof.get(field) != value for field, value in release.items()):
                errors.append(("FIXED-IDENTITY", key))
            elif not required.get(key) or proof.get("platforms") != required[key]:
                errors.append(("FIXED-PLATFORM", key))
            elif proof.get("status") != "FIXED":
                errors.append(("FIXED-STATUS", key))
            else:
                try:
                    before, after = (normalize(proof[field]) for field in ("before", "after"))
                    if not before or not after or before == after or read_proof(fd, proof["evidence"]) != proof["evidence_sha256"]:
                        raise ValueError("invalid proof payload")
                except (OSError, KeyError, TypeError, AttributeError, ValueError):
                    errors.append(("FIXED-EVIDENCE", key))
    return errors


def check_carry(previous, candidate, *, release, approval_bytes, approval_sha256, evidence_dir=None):
    if not matches(DIGEST, approval_sha256) or digest(approval_bytes) != approval_sha256:
        return [("APPROVAL-DIGEST", "approval")]
    release_fields = {"previous": VERSION, "version": VERSION, "commit": GIT_ID, "tree": GIT_ID}
    if not isinstance(release, dict) or set(release) != set(release_fields) or any(
            not matches(pattern, release[key]) for key, pattern in release_fields.items()):
        return [("RELEASE-IDENTITY", "release")]
    try:
        record = json.loads(approval_bytes, object_pairs_hook=unique_object)
        if record["release"] != release:
            return [("RELEASE-IDENTITY", "release")]
        baseline, wording, fixed = (record[key] for key in ("baseline_ids", "wording", "fixed"))
        legacy, required = record.get("legacy", {}), record.get("required_platforms", {})
        archive = record.get("archive_replay", False)
        if (not isinstance(baseline, list) or not baseline or not all(matches(ID, key) for key in baseline)
                or len(set(baseline)) != len(baseline) or not isinstance(wording, dict) or not isinstance(fixed, list)
                or not isinstance(legacy, dict) or set(legacy) - {"previous", "candidate"}
                or not isinstance(required, dict) or type(archive) is not bool):
            raise ValueError("invalid approval fields")
        for mapping in legacy.values():
            if not isinstance(mapping, dict) or any(not matches(ID, key) or type(n) is not int
                                                    or n < 1 for key, n in mapping.items()):
                raise ValueError("invalid legacy map")
        for key, clauses in wording.items():
            if (not matches(ID, key) or not isinstance(clauses, dict) or set(clauses) != set(LOCALES)
                    or any(not isinstance(text, str) or not normalize(text) for text in clauses.values())):
                raise ValueError("invalid approved wording")
        for key, platforms in required.items():
            if (key not in baseline or not isinstance(platforms, list) or not platforms
                    or not all(matches(ID, name) for name in platforms) or len(set(platforms)) != len(platforms)):
                raise ValueError("invalid required platforms")
    except (TypeError, ValueError, KeyError):
        return [("APPROVAL-RECORD", "approval")]
    for side, content in (("previous", previous), ("candidate", candidate)):
        if record.get(side + "_page_sha256") != digest(content):
            return [("PAGE-DIGEST", side)]
    try:
        import html5lib
        if html5lib.__version__ != "1.1":
            return [("PARSER-UNMEASURED", "html5lib==1.1")]
    except (ImportError, AttributeError):
        return [("PARSER-UNMEASURED", "html5lib==1.1")]
    observed = {}
    errors = []
    for side, content in (("previous", previous), ("candidate", candidate)):
        try:
            parser = html5lib.HTMLParser(namespaceHTMLElements=False)
            observed[side], issues = parse_page(parser, content, legacy.get(side), side, archive)
            errors.extend(issues)
        except (ValueError, RecursionError):
            return [("PARSER-UNMEASURED", side)]
    if errors:
        return errors
    previous_ids, present = set(observed["previous"]), set(observed["candidate"])
    if set(baseline) != previous_ids:
        return [("BASELINE-COVERAGE", "previous")]
    if not archive:
        errors.extend(("ISSUE-MISSING", key) for key in sorted(wording.keys() - previous_ids - present))
        for key, views in sorted(observed["candidate"].items()):
            if key not in wording:
                errors.append(("ISSUE-UNAPPROVED", key))
                continue
            clauses = {locale: normalize(text) for locale, text in wording[key].items()}
            combined = (" ".join(clauses.values()), " ".join(reversed(tuple(clauses.values()))))
            if views != clauses and (set(views) != {""} or views[""] not in combined):
                errors.append(("ISSUE-WORDING", key))
    return errors + check_proofs(fixed, required, previous_ids - present, present, release, evidence_dir)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous-page", "candidate-page", "approval", "evidence-dir"):
        parser.add_argument("--" + name, type=Path, required=name != "evidence-dir")
    for name in ("previous", "version", "commit", "tree", "approval-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    release = {key: getattr(args, key) for key in ("previous", "version", "commit", "tree")}
    try:
        errors = check_carry(args.previous_page.read_bytes(), args.candidate_page.read_bytes(),
                             release=release, approval_bytes=args.approval.read_bytes(),
                             approval_sha256=args.approval_sha256, evidence_dir=args.evidence_dir)
    except OSError:
        errors = [("INPUT-UNMEASURED", "local files")]
    unknown = any("UNMEASURED" in code for code, _ in errors)
    verdict = "UNMEASURED" if unknown else "REFUSE" if errors else "PARSED-ONLY-PASS"
    print(json.dumps({"verdict": verdict, "errors": errors, "promotion_ready": False}))
    return 2 if unknown else int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())

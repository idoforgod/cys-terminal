"""Validate the independently approved, offline release-input record."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat


SHA256 = re.compile(r"[a-f0-9]{64}")
VERSION = re.compile(r"[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}")
SKELETONS = ("index.skeleton", "downloads-index.skeleton")
PAGES = ("index.html", "downloads/index.html")
TOOLS = ("homepage-switch.py", "download_page_advisory.py",
         "homepage-kit/kit.py", "homepage-kit/transport.py")
FIELDS = {"schema_version", "version", "previous", "checker_sha256", "skeletons",
          "js_pins", "tool_pins", "sums_sha256", "before_sums_sha256",
          "predecessor_pages", "target_enrollment_sha256"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def matches(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate approval key")
        result[key] = value
    return result


def digest_map(value, keys=None):
    return (isinstance(value, dict) and (keys is None or value.keys() == set(keys))
            and all(matches(SHA256, pin) for pin in value.values()))


def valid_schema(record):
    if not isinstance(record, dict) or record.keys() != FIELDS:
        return False
    return (type(record["schema_version"]) is int and record["schema_version"] == 1
            and all(matches(VERSION, record[name]) for name in ("version", "previous"))
            and all(matches(SHA256, record[name])
                    for name in ("checker_sha256", "sums_sha256", "before_sums_sha256"))
            and digest_map(record["skeletons"], SKELETONS)
            and digest_map(record["js_pins"])
            and digest_map(record["tool_pins"], TOOLS)
            and digest_map(record["predecessor_pages"], PAGES)
            and (record["target_enrollment_sha256"] is None
                 or matches(SHA256, record["target_enrollment_sha256"])))


def regular_bytes(path):
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise OSError("pin input is not a regular file")
        return stream.read()


def approved_profiles(checker_bytes, checker_path):
    # This is the exact reviewed code buffer. Loading the path separately
    # could execute bytes that were swapped after the digest check.
    namespace = {"__name__": "approved_download_page_checker", "__file__": str(checker_path)}
    exec(compile(checker_bytes, "approved download-page checker", "exec"), namespace)
    return namespace["PROFILES"]


def check_inputs(*, approval_bytes, approval_sha256, version, previous, checker_path, skeleton_dir):
    """Return deterministic refusals for the local approval and page-checker pins.

    The tool, SUMS and predecessor fields are validated here as record fields.
    Kit preparation owns checking the corresponding artifact bytes it consumes.
    """
    if (not isinstance(approval_bytes, bytes) or not matches(SHA256, approval_sha256)
            or digest(approval_bytes) != approval_sha256):
        return [("APPROVAL-DIGEST", "release inputs")]
    try:
        record = json.loads(approval_bytes.decode("utf-8"), object_pairs_hook=unique_object)
    except (ValueError, RecursionError):
        return [("APPROVAL-SCHEMA", "release inputs")]
    if not valid_schema(record):
        return [("APPROVAL-SCHEMA", "release inputs")]
    canonical = json.dumps(record, sort_keys=True, ensure_ascii=True,
                           separators=(", ", ": "), allow_nan=False).encode("utf-8")
    if canonical != approval_bytes:
        return [("APPROVAL-CANONICAL", "release inputs")]
    if (record["version"], record["previous"]) != (version, previous):
        return [("RELEASE-IDENTITY", "release inputs")]

    try:
        checker_bytes = regular_bytes(checker_path)
        if digest(checker_bytes) != record["checker_sha256"]:
            return [("CHECKER-PIN", "download_page_check.py")]
        profiles = approved_profiles(checker_bytes, checker_path)
        if profiles.keys() != set(PAGES):
            return [("CHECKER-PIN", "download_page_check.py")]
        by_name = {profile.skeleton_name: profile for profile in profiles.values()}
        if by_name.keys() != set(SKELETONS):
            return [("CHECKER-PIN", "download_page_check.py")]
        js_pins = {}
        for profile in profiles.values():
            for name, pin in profile.js_pins.items():
                if name in js_pins and js_pins[name] != pin:
                    return [("JS-PINS", "download_page_check.py")]
                js_pins[name] = pin
    except (OSError, SyntaxError, ImportError, AttributeError, TypeError, ValueError, KeyError, SystemExit):
        return [("CHECKER-PIN", "download_page_check.py")]

    errors = []
    for name in SKELETONS:
        try:
            measured = digest(regular_bytes(Path(skeleton_dir) / name))
        except OSError:
            measured = None
        if measured != record["skeletons"][name] or measured != by_name[name].skeleton_sha256:
            errors.append(("SKELETON-PIN", name))
    if js_pins != record["js_pins"]:
        errors.append(("JS-PINS", "download_page_check.py"))
    return errors

"""Canonical approval and receipt records. This module performs no publication."""
import json
import re


SCHEMA_VERSION = 1
RECEIPT = "run-receipt.json"
FIELDS = {
    "schema_version", "scope", "release_input_sha256", "target_enrollment_sha256",
    "ts", "version", "previous", "sums_sha256", "before_sums_sha256",
    "assets", "before_assets", "pages", "inputs", "tools", "private_paths", "operations",
}
PAGES = ("index.html", "downloads/index.html")
INPUTS = ("expect.json", "pages.json")
SERVER_TOOLS = ("homepage-switch.py", "download_page_check.py")
SUMS = "SHA256SUMS.txt"
TS = re.compile(r"[0-9]{8}-[0-9]{6}")
PATH_PART = re.compile(r"[A-Za-z0-9_.-]+")
LOCATOR_FIELDS = {"root", "path"}
OP_FIELDS = {"seq", "phase", "op", "src", "dst", "before_sha256", "after_sha256"}
PHASES = {"setup", "forward", "move_old", "rollback"}
WRITE_ROLES = {
    ("setup", "mkdir"): ({None}, {"workspace", "stage", "backup", "old_assets", "rollback_stage", "trash"}),
    ("setup", "install_receipt"): ({None, "package"}, {"workspace", "stage"}),
    ("setup", "receive"): ({"package"}, {"stage"}),
    ("setup", "backup_copy"): ({"docroot"}, {"backup"}),
    ("setup", "stage_copy"): ({"package", "backup"}, {"stage"}),
    ("setup", "write_plan"): ({None}, {"stage", "workspace"}),
    ("forward", "link_unlink"): ({"stage"}, {"docroot"}),
    ("forward", "replace"): ({"stage"}, {"docroot"}),
    ("move_old", "link_unlink"): ({"docroot"}, {"old_assets"}),
    ("rollback", "stage_copy"): ({"backup", "old_assets"}, {"rollback_stage"}),
    ("rollback", "link_unlink"): ({"rollback_stage", "docroot"}, {"docroot", "trash"}),
    ("rollback", "replace"): ({"rollback_stage"}, {"docroot"}),
}


class InvalidRecord(Exception):
    def __init__(self, code):
        self.code = code
        super().__init__(code)


def canonical(record):
    return json.dumps(record, sort_keys=True, ensure_ascii=True,
                      separators=(", ", ": "), allow_nan=False).encode("utf-8")


def read_document(pins, path, expected, subject, valid, *, reader=None):
    try:
        raw = (pins.regular_bytes if reader is None else reader)(path)
    except (OSError, ValueError):
        raise InvalidRecord(subject + "-INPUT") from None
    if not pins.matches(pins.SHA256, expected) or pins.digest(raw) != expected:
        raise InvalidRecord(subject + "-DIGEST")
    try:
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=pins.unique_object)
        if not valid(value):
            raise InvalidRecord(subject + "-SCHEMA")
        encoded = canonical(value)
    except (ValueError, RecursionError):
        raise InvalidRecord(subject + "-SCHEMA") from None
    if encoded != raw:
        raise InvalidRecord(subject + "-CANONICAL")
    return value, raw


def read_approval(pins, path, expected, version, previous):
    approval, raw = read_document(pins, path, expected, "APPROVAL", pins.valid_schema)
    if (approval["version"], approval["previous"]) != (version, previous):
        raise InvalidRecord("RELEASE-IDENTITY")
    return approval, raw


def private_paths(ts):
    prefix = "runs/" + ts + "/"
    return {key: prefix + literal for key, literal in (
        ("stage", "stage"), ("backup", "backup"), ("old_assets", "old-assets"),
        ("rollback_stage", "rollback-stage"), ("trash", "trash"), ("journal", "journal.jsonl"),
    )}


def inspection(approval, approval_sha, ts, assets, before_assets, pages, inputs, tools):
    return {
        "schema_version": SCHEMA_VERSION, "scope": "inspection", "release_input_sha256": approval_sha,
        "target_enrollment_sha256": approval["target_enrollment_sha256"], "ts": ts,
        "version": approval["version"], "previous": approval["previous"],
        "sums_sha256": approval["sums_sha256"], "before_sums_sha256": approval["before_sums_sha256"],
        "assets": assets, "before_assets": before_assets, "pages": pages, "inputs": inputs, "tools": tools,
        "private_paths": private_paths(ts), "operations": [],
    }


def locator(value):
    return (isinstance(value, dict) and value.keys() == LOCATOR_FIELDS
            and isinstance(value["root"], str) and isinstance(value["path"], str)
            and all(part not in (".", "..") and PATH_PART.fullmatch(part) is not None
                    for part in value["path"].split("/")))


def write_roles(operation, paths):
    phase, op, src, dst = (operation[key] for key in ("phase", "op", "src", "dst"))
    if not isinstance(phase, str) or not isinstance(op, str):
        return False
    source, destination = src["root"] if src is not None else None, dst["root"]
    if (phase, op) == ("move_old", "mkdir"):
        return source is None and destination == "workspace" and dst["path"] == paths["old_assets"]
    if (phase, op) == ("rollback", "mkdir"):
        parents = {"rollback_stage": {"downloads", "pages"}, "trash": {"rolled-back-new-assets"}}
        return source is None and (
            (destination == "workspace" and dst["path"] in {paths["rollback_stage"], paths["trash"]})
            or dst["path"] in parents.get(destination, ())
        )
    if op == "journal_append":
        return (phase in PHASES and source is None and destination == "workspace"
                and dst["path"] == paths["journal"])
    choices = WRITE_ROLES.get((phase, op))
    if not choices or source not in choices[0] or destination not in choices[1]:
        return False
    if phase == "rollback" and op == "link_unlink":
        return (source, destination) in {("rollback_stage", "docroot"), ("docroot", "trash")}
    if op == "install_receipt":
        return dst["path"] == (paths["stage"] + "/" + RECEIPT if destination == "workspace" else RECEIPT)
    return src is None or src != dst


def valid_operation(pins, sequence, operation, paths):
    if (not isinstance(operation, dict) or operation.keys() != OP_FIELDS
            or type(operation["seq"]) is not int or operation["seq"] != sequence
            or (operation["src"] is not None and not locator(operation["src"]))
            or not locator(operation["dst"]) or not write_roles(operation, paths)):
        return False
    before, after = operation["before_sha256"], operation["after_sha256"]
    if operation["op"] in {"mkdir", "install_receipt", "journal_append"}:
        return before is None and after is None
    if operation["op"] == "replace":
        return pins.matches(pins.SHA256, before) and pins.matches(pins.SHA256, after)
    return before is None and pins.matches(pins.SHA256, after)


def valid_receipt(pins, value, asset_names):
    if (not isinstance(value, dict) or value.keys() != FIELDS
            or type(value["schema_version"]) is not int or value["schema_version"] != SCHEMA_VERSION
            or value["scope"] not in ("inspection", "publish")
            or not pins.matches(TS, value["ts"])
            or not all(pins.matches(pins.VERSION, value[key]) for key in ("version", "previous"))
            or not all(pins.matches(pins.SHA256, value[key])
                       for key in ("release_input_sha256", "sums_sha256", "before_sums_sha256"))
            or (value["target_enrollment_sha256"] is not None
                and not pins.matches(pins.SHA256, value["target_enrollment_sha256"]))
            or not pins.digest_map(value["assets"], asset_names(value["version"]))
            or not pins.digest_map(value["before_assets"], asset_names(value["previous"]))
            or not pins.digest_map(value["inputs"], INPUTS)
            or not pins.digest_map(value["tools"], SERVER_TOOLS)
            or value["private_paths"] != private_paths(value["ts"])
            or not isinstance(value["pages"], dict) or value["pages"].keys() != set(PAGES)
            or not all(pins.digest_map(page, ("pre", "want")) for page in value["pages"].values())
            or not isinstance(value["operations"], list)):
        return False
    if value["scope"] == "inspection":
        return not value["operations"]
    return (value["target_enrollment_sha256"] is not None and bool(value["operations"])
            and all(valid_operation(pins, seq, op, value["private_paths"])
                    for seq, op in enumerate(value["operations"], 1)))


def read_publish_receipt(pins, path, expected, approval, approval_sha, ts, asset_names):
    receipt, raw = read_document(
        pins, path, expected, "RECEIPT", lambda value: valid_receipt(pins, value, asset_names)
    )
    if (receipt["scope"] != "publish" or receipt["ts"] != ts
            or receipt["release_input_sha256"] != approval_sha
            or any(receipt[key] != approval[key] for key in (
                "version", "previous", "target_enrollment_sha256", "sums_sha256", "before_sums_sha256",
            ))
            or receipt["assets"][SUMS] != approval["sums_sha256"]
            or receipt["before_assets"][SUMS] != approval["before_sums_sha256"]
            or any(receipt["pages"][name]["pre"] != approval["predecessor_pages"][name] for name in PAGES)
            or any(receipt["tools"][name] != (
                approval["checker_sha256"] if name == "download_page_check.py" else approval["tool_pins"][name]
            ) for name in SERVER_TOOLS)):
        raise InvalidRecord("RECEIPT-IDENTITY")
    return receipt, raw

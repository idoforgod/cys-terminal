"""ID-bound promotion policy for an injected transport.

There is no CLI or network transport here. The hosted workflow still refuses
promotion. A future caller must hold the release writer group and supply the
reviewed authority and a retained, trusted journal directory.
"""
from dataclasses import asdict, dataclass
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import re
from tempfile import TemporaryDirectory


MANIFEST = "SHA256SUMS.txt"
CHECKS = frozenset({
    "aarch64-dmg-mounted", "aarch64-dmg-detached", "aarch64-sidecar",
    "x64-dmg-mounted", "x64-dmg-detached", "x64-sidecar", "bundle-digests",
})
REPOSITORY = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+")
TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+")
GIT_SHA = re.compile(r"[0-9a-f]{40}")
DIGEST = re.compile(r"[0-9a-f]{64}")
ASSET_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.+-]*")
PAGE_SIZE = 100
MAX_PAGES = 100


class Refusal(RuntimeError):
    pass


@dataclass(frozen=True)
class Approval:
    repository: str
    repository_id: int
    release_id: int
    tag: str
    commit: str
    manifest_sha256: str
    tool_commit: str
    make_latest: bool
    prerelease: bool

    @property
    def repo_path(self):
        return f"/repos/{self.repository}"

    @property
    def release_path(self):
        return f"{self.repo_path}/releases/{self.release_id}"


def require(condition, field):
    if not condition:
        raise Refusal(f"{field}: reverify the approved draft before promotion")


def matches(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def positive_id(value):
    return type(value) is int and value > 0


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")


def check_approval(approval):
    require(matches(REPOSITORY, approval.repository)
            and approval.repository.rsplit("/", 1)[1] not in (".", ".."), "repository")
    require(positive_id(approval.repository_id) and positive_id(approval.release_id), "release_id")
    require(matches(TAG, approval.tag) and matches(GIT_SHA, approval.commit), "tag commit")
    require(matches(DIGEST, approval.manifest_sha256) and matches(GIT_SHA, approval.tool_commit),
            "approved manifest or tool")
    require(type(approval.make_latest) is bool and type(approval.prerelease) is bool
            and not (approval.make_latest and approval.prerelease), "approved latest or prerelease")


def check_receipt(approval, receipt):
    bound = ("repository_id", "release_id", "tag", "commit", "manifest_sha256", "tool_commit")
    require(isinstance(receipt, dict) and set(receipt) == set(bound) | {"host", "permission", "checks"},
            "Mac receipt fields")
    for field in bound:
        value = receipt[field]
        approved = getattr(approval, field)
        require(type(value) is type(approved) and value == approved, f"Mac receipt {field}")
    require(receipt["host"] == "macos" and receipt["permission"] == "contents:read", "Mac receipt scope")
    checks = receipt["checks"]
    require(isinstance(checks, list) and all(isinstance(check, str) for check in checks)
            and len(checks) == len(CHECKS) and set(checks) == CHECKS, "Mac receipt checks")


def read(api, path, field):
    try:
        return api.request("GET", path)
    except (OSError, ValueError) as error:
        raise Refusal(f"{field}: read failed, reverify the approved draft") from error


def read_object(api, path, field):
    value = read(api, path, field)
    require(isinstance(value, dict), field)
    return value


def read_tag(api, approval):
    ref = read_object(api, f"{approval.repo_path}/git/ref/tags/{approval.tag}", "tag ref")
    require(ref.get("ref") == f"refs/tags/{approval.tag}", "tag ref")
    target = ref.get("object")
    require(isinstance(target, dict) and matches(GIT_SHA, target.get("sha")), "tag target")
    chain = []
    while target.get("type") == "tag":
        oid = target["sha"]
        require(oid not in chain and len(chain) < 16, "tag chain")
        chain.append(oid)
        tag = read_object(api, f"{approval.repo_path}/git/tags/{oid}", "tag object")
        require(tag.get("sha") == oid, "tag object")
        target = tag.get("object")
        require(isinstance(target, dict) and matches(GIT_SHA, target.get("sha")), "tag object")
    require(target.get("type") == "commit" and target.get("sha") == approval.commit, "tag commit")
    return {"ref": ref["ref"], "chain": chain, "commit": target["sha"]}


def read_asset_bytes(api, path, size, output):
    count = 0
    digest = sha256()
    try:
        for chunk in api.asset_chunks(path):
            require(isinstance(chunk, bytes), "assets download body")
            count += len(chunk)
            require(count <= size, "assets downloaded size")
            digest.update(chunk)
            if output is not None:
                output.write(chunk)
    except (OSError, ValueError) as error:
        raise Refusal("assets download failed, reverify the approved draft") from error
    require(count == size, "assets downloaded size")
    return digest.hexdigest()


def inventory(api, approval, bundle):
    rows = {}
    names = set()
    for number in range(1, MAX_PAGES + 1):
        path = f"{approval.release_path}/assets?per_page={PAGE_SIZE}&page={number}"
        # The transport must normalize the successful response and its
        # Link continuation. A short page can still have a next page.
        page = read_object(api, path, "assets page")
        require(set(page) == {"rows", "next_page"} and isinstance(page["rows"], list)
                and len(page["rows"]) <= PAGE_SIZE, "assets page")
        next_page = page["next_page"]
        require(next_page is None or (type(next_page) is int and next_page == number + 1
                                     and bool(page["rows"])), "assets continuation")
        for raw in page["rows"]:
            require(isinstance(raw, dict), "assets row")
            asset_id, name, size = raw.get("id"), raw.get("name"), raw.get("size")
            require(positive_id(asset_id) and asset_id not in rows, "assets duplicate or invalid ID")
            require(matches(ASSET_NAME, name) and name not in names, "assets duplicate or invalid name")
            require(type(size) is int and size >= 0 and raw.get("state") == "uploaded", "assets state or size")
            advertised = raw.get("digest")
            if advertised is not None:
                require(isinstance(advertised, str) and advertised.startswith("sha256:")
                        and matches(DIGEST, advertised[7:]), "assets digest")
            download = f"{approval.repo_path}/releases/assets/{asset_id}"
            if bundle is not None:
                with (bundle / name).open("xb") as output:
                    measured = read_asset_bytes(api, download, size, output)
            elif advertised is None:
                measured = read_asset_bytes(api, download, size, None)
            else:
                measured = advertised[7:]
            require(advertised is None or advertised[7:] == measured, "assets advertised digest")
            rows[asset_id] = {"id": asset_id, "name": name, "size": size,
                              "state": raw["state"], "sha256": measured}
            names.add(name)
        if next_page is None:
            break
    else:
        raise Refusal("assets pagination did not reach a final page")
    require(any(row["name"] == MANIFEST and row["sha256"] == approval.manifest_sha256
                for row in rows.values()), "assets approved manifest")
    return sorted(rows.values(), key=lambda row: row["id"])


def release_fields(api, approval, *, draft):
    release = read_object(api, approval.release_path, "release_id")
    require(positive_id(release.get("id")) and release["id"] == approval.release_id, "release_id")
    require(release.get("tag_name") == approval.tag, "release tag")
    require(release.get("draft") is draft, "draft state")
    require(release.get("prerelease") is approval.prerelease, "prerelease state")
    require(isinstance(release.get("name"), str), "title")
    require(isinstance(release.get("body"), str), "body")
    return {"release_id": release["id"], "tag": release["tag_name"],
            "draft": draft, "prerelease": release["prerelease"],
            "title": release["name"], "body_sha256": sha256(release["body"].encode()).hexdigest()}, release["body"]


def compare(expected, observed):
    require(set(expected) == set(observed), "sealed snapshot fields")
    for field in expected:
        require(expected[field] == observed[field], field)


def snapshot(api, approval, *, draft, bundle=None):
    repo = read_object(api, approval.repo_path, "repository_id")
    require(positive_id(repo.get("id")) and repo["id"] == approval.repository_id
            and repo.get("full_name") == approval.repository, "repository_id")
    before, body = release_fields(api, approval, draft=draft)
    tag = read_tag(api, approval)
    assets = inventory(api, approval, bundle)
    # Detect release or ref movement itself while paging or recovering a
    # missing asset digest. These are still observations, not a server CAS.
    after, _ = release_fields(api, approval, draft=draft)
    compare(before, after)
    require(tag == read_tag(api, approval), "tag changed during inventory")
    return {"repository_id": repo["id"], **after, "tag_ref": tag, "assets": assets}, body


def verify_bundle(version, directory, body, *, expected_manifest_sha256):
    spec = importlib.util.spec_from_file_location("release_verify", Path(__file__).with_name("release-verify.py"))
    verifier = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(verifier)
    try:
        verifier.verify(version, directory, body, expected_manifest_sha256=expected_manifest_sha256)
    except verifier.VerifyError as error:
        raise Refusal("bundle verifier refused the approved release") from error


def seal_draft(api, approval, receipt, *, verifier=verify_bundle):
    check_approval(approval)
    check_receipt(approval, receipt)
    with TemporaryDirectory(prefix="release-promotion-") as directory:
        bundle = Path(directory)
        generation, body = snapshot(api, approval, draft=True, bundle=bundle)
        try:
            verifier(approval.tag[1:], bundle, body, expected_manifest_sha256=approval.manifest_sha256)
        except (OSError, ValueError) as error:
            raise Refusal("bundle verifier refused the approved release") from error
        # Check after the verifier so that the seal binds the same generation
        # whose files just passed.
        current, _ = snapshot(api, approval, draft=True)
        compare(generation, current)
    return canonical({"version": 1, "approval": asdict(approval), "receipt": receipt, "generation": generation})


def seal_record(approval, sealed, approved_digest):
    require(type(sealed) is bytes and matches(DIGEST, approved_digest)
            and sha256(sealed).hexdigest() == approved_digest, "seal digest")
    try:
        record = json.loads(sealed)
        canonical_bytes = canonical(record)
    except (ValueError, UnicodeError) as error:
        raise Refusal("seal encoding is invalid; reverify the approved draft") from error
    require(isinstance(record, dict) and set(record) == {"version", "approval", "receipt", "generation"}
            and canonical_bytes == sealed and record["version"] == 1
            and canonical(record["approval"]) == canonical(asdict(approval))
            and isinstance(record["generation"], dict), "seal authority or format")
    check_receipt(approval, record["receipt"])
    return record["generation"]


def persist(path, record):
    try:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
        with os.fdopen(os.open(path, flags, 0o600), "wb") as output:
            output.write(canonical(record))
            output.flush()
            os.fsync(output.fileno())
        directory = os.open(path.parent, os.O_RDONLY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    except OSError as error:
        raise Refusal("promotion attempt journal cannot record the bound action") from error


def attempt_paths(journal, approval):
    root = Path(journal)
    stem = f"{approval.repository_id}-{approval.release_id}"
    return root / f"{stem}.intent.json", root / f"{stem}.result.json"


def check_pending(journal, approval):
    intent, _ = attempt_paths(journal, approval)
    require(not intent.exists(), "existing promotion attempt")
    for attempt in Path(journal).glob(f"{approval.repository_id}-*.intent.json"):
        outcome = attempt.with_name(attempt.name.replace(".intent.json", ".result.json"))
        try:
            previous = json.loads(attempt.read_bytes())
            result = json.loads(outcome.read_bytes())
        except (OSError, ValueError) as error:
            raise Refusal("an unresolved promotion attempt requires reconciliation") from error
        require(isinstance(previous, dict)
                and set(previous) == {"repository_id", "release_id", "tag", "seal_sha256"}
                and isinstance(result, dict)
                and all(result.get(key) == value for key, value in previous.items())
                and result.get("status") == "published",
                "an unresolved promotion attempt requires reconciliation")


def confirm_public(api, approval, generation):
    public, _ = snapshot(api, approval, draft=False)
    compare({**generation, "draft": False}, public)
    latest = read(api, f"{approval.repo_path}/releases/latest", "latest")
    require(latest is None or (isinstance(latest, dict) and positive_id(latest.get("id"))), "latest")
    points_to_release = latest is not None and latest["id"] == approval.release_id
    require(points_to_release is approval.make_latest, "latest")


def promote(api, approval, sealed, approved_digest, journal, *, owner_freeze, cutover_checked):
    """Try one bound transition, then prove public or leave the attempt unresolved."""
    check_approval(approval)
    try:
        require(owner_freeze is True and cutover_checked is True, "owner freeze or cutover")
        generation = seal_record(approval, sealed, approved_digest)
        check_pending(journal, approval)

        current, _ = snapshot(api, approval, draft=True)
        compare(generation, current)
        intent, outcome = attempt_paths(journal, approval)
        target = {"repository_id": approval.repository_id, "release_id": approval.release_id,
                  "tag": approval.tag, "seal_sha256": approved_digest}
        persist(intent, target)
    except Refusal as error:
        raise Refusal(f"release {approval.release_id}: {error}") from error
    try:
        api.request("PATCH", approval.release_path, body={
            "tag_name": approval.tag, "draft": False, "make_latest": str(approval.make_latest).lower()
        })
        response = "received"
    except (OSError, ValueError):
        # Delivery may have succeeded. Use only the same numeric ID to
        # reconcile and never reissue or redirect the transition.
        response = "unavailable"

    try:
        confirm_public(api, approval, generation)
        status, readback = "published", "bound readback matched"
    except Refusal as error:
        status, readback = "unknown", str(error)
    persist(outcome, {**target, "status": status, "patch_response": response, "readback": readback})
    return status

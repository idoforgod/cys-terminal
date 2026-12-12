"""Bind a publication session to the reviewed enrollment and held roots.

The connector is injected. This module has no live SSH or process launcher.
"""
import base64
from collections import namedtuple
from contextlib import contextmanager
import fcntl
import hashlib
import ipaddress
import os
from pathlib import Path, PurePosixPath
import re
import stat
import struct
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit


ENROLLMENT_FIELDS = {
    "schema_version", "site_id", "public_origin", "host", "port", "account",
    "host_key_sha256", "docroot", "workspace",
}
ROOT_FIELDS = {"path", "dev", "ino"}
ACCOUNT = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*")
DNS_LABEL = re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")
DIGEST = re.compile(r"[0-9a-f]{64}")
BASENAME = re.compile(r"[A-Za-z0-9_.-]+")
ROOT_FLAGS = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
FILE_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
KEY_ALGORITHMS = {
    "ssh-ed25519": "ssh-ed25519",
    "ssh-rsa": "rsa-sha2-512,rsa-sha2-256",
    "ecdsa-sha2-nistp256": "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384": "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521": "ecdsa-sha2-nistp521",
}
SSH_OPTIONS = (
    "StrictHostKeyChecking=yes", "GlobalKnownHostsFile=none", "CheckHostIP=no",
    "VerifyHostKeyDNS=no", "UpdateHostKeys=no", "CanonicalizeHostname=no",
    "ProxyCommand=none", "ProxyJump=none", "ControlMaster=no", "ControlPath=none",
    "ControlPersist=no", "BatchMode=yes", "ClearAllForwardings=yes",
    "ForwardAgent=no", "ForwardX11=no", "PermitLocalCommand=no",
)
class PeerPolicy(namedtuple("PeerPolicyFields", "host account port host_key_sha256 known_hosts prefix options")):
    __slots__ = ()

    @contextmanager
    def command(self):
        # OpenSSH closes inherited descriptors at startup. Hand it one
        # private scratch copy of the approved bytes, never the source path.
        # The caller must consume this argv only while this context is held.
        with TemporaryDirectory(prefix="homepage-host-key-") as directory:
            snapshot = Path(directory).resolve() / "known_hosts"
            if re.fullmatch(r"/[A-Za-z0-9/_.-]+", str(snapshot)) is None:
                raise PeerRefusal("KNOWN-HOSTS-INPUT")
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
            try:
                fd = os.open(snapshot, flags, 0o600)
                with os.fdopen(fd, "wb") as output:
                    output.write(self.known_hosts)
            except OSError:
                raise PeerRefusal("KNOWN-HOSTS-INPUT") from None
            argv = list(self.prefix)
            for option in self.options + ("UserKnownHostsFile=" + str(snapshot),):
                argv.extend(("-o", option))
            argv.extend(("-p", str(self.port), "-l", self.account, "--", self.host))
            yield tuple(argv)



class PeerRefusal(Exception):
    def __init__(self, code):
        super().__init__(code)
        self.code = code


def matches(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def literal_host(value):
    if not isinstance(value, str):
        return False
    try:
        return str(ipaddress.ip_address(value)) == value and "%" not in value
    except ValueError:
        labels = value.split(".")
        return (len(value) <= 253 and len(labels) > 1
                and not all(label.isdecimal() for label in labels)
                and all(DNS_LABEL.fullmatch(label) for label in labels))


def exact_origin(value):
    if not isinstance(value, str) or not value.startswith("https://"):
        return False
    try:
        parsed = urlsplit(value)
        host, port = parsed.hostname, parsed.port
    except ValueError:
        return False
    if not literal_host(host) or port in (0, 443):
        return False
    rendered = "[" + host + "]" if ":" in host else host
    rendered = rendered if port is None else rendered + ":" + str(port)
    return value == "https://" + rendered


def absolute_path(value):
    if not isinstance(value, str) or not value.startswith("/") or value.startswith("//"):
        return False
    candidate = PurePosixPath(value)
    return (len(candidate.parts) > 1 and candidate.as_posix() == value
            and ".." not in candidate.parts and value.isprintable())


def valid_root(value):
    return (isinstance(value, dict) and value.keys() == ROOT_FIELDS and absolute_path(value["path"])
            and type(value["dev"]) is int and value["dev"] >= 0
            and type(value["ino"]) is int and value["ino"] > 0)


def valid_enrollment(value):
    if (not isinstance(value, dict) or value.keys() != ENROLLMENT_FIELDS
            or type(value["schema_version"]) is not int or value["schema_version"] != 1
            or not isinstance(value["site_id"], str) or not value["site_id"].strip()
            or not value["site_id"].isprintable() or not exact_origin(value["public_origin"])
            or not literal_host(value["host"]) or not matches(ACCOUNT, value["account"])
            or type(value["port"]) is not int or not 1 <= value["port"] <= 65535
            or not matches(DIGEST, value["host_key_sha256"])
            or not valid_root(value["docroot"]) or not valid_root(value["workspace"])):
        return False
    docroot, workspace = (value[role] for role in ("docroot", "workspace"))
    left, right = (PurePosixPath(root["path"]) for root in (docroot, workspace))
    return (left != right and left not in right.parents and right not in left.parents
            and (docroot["dev"], docroot["ino"]) != (workspace["dev"], workspace["ino"]))


@contextmanager
def open_directory(path, code):
    path = str(path)
    if not absolute_path(path):
        raise PeerRefusal(code)
    try:
        parent = os.open("/", ROOT_FLAGS)
    except OSError:
        raise PeerRefusal(code) from None
    try:
        for part in PurePosixPath(path).parts[1:]:
            try:
                child = os.open(part, ROOT_FLAGS, dir_fd=parent)
            except (OSError, ValueError):
                raise PeerRefusal(code) from None
            os.close(parent)
            parent = child
        yield parent
    finally:
        os.close(parent)


def regular_bytes(parent, name, code, *, private=False):
    if name in (".", "..") or not matches(BASENAME, name):
        raise PeerRefusal(code)
    try:
        fd = os.open(name, FILE_FLAGS, dir_fd=parent)
        with os.fdopen(fd, "rb") as source:
            meta = os.fstat(source.fileno())
            if not stat.S_ISREG(meta.st_mode):
                raise PeerRefusal(code)
            if private and (meta.st_uid != os.geteuid() or meta.st_mode & 0o077 or meta.st_nlink != 1):
                raise PeerRefusal(code)
            return source.read()
    except (OSError, ValueError):
        raise PeerRefusal(code) from None


def private_input(path, code):
    path = Path(path)
    with open_directory(path.parent, code) as parent:
        directory = os.fstat(parent)
        if directory.st_uid != os.geteuid() or directory.st_mode & 0o077:
            raise PeerRefusal(code)
        return regular_bytes(parent, path.name, code, private=True)


def read_enrollment(path):
    return private_input(path, "ENROLLMENT-INPUT")


def key_algorithm(raw, key_type):
    if len(raw) < 4:
        return None
    name_size = struct.unpack(">I", raw[:4])[0]
    end = name_size + 4
    if end >= len(raw) or raw[4:end] != key_type.encode("ascii"):
        return None
    if key_type == "ssh-ed25519" and (len(raw) - end != 36 or raw[end:end + 4] != b"\0\0\0 "):
        return None
    return KEY_ALGORITHMS.get(key_type)


def peer_policy(enrollment, known_hosts_path):
    if not valid_enrollment(enrollment):
        raise PeerRefusal("ENROLLMENT-SCHEMA")
    data = private_input(known_hosts_path, "KNOWN-HOSTS-INPUT")
    host, port = enrollment["host"], enrollment["port"]
    endpoint = host if port == 22 else "[{}]:{}".format(host, port)
    selected = []
    endpoint_bytes = endpoint.encode("ascii")
    for line in data.splitlines():
        fields = line.split()
        if not fields:
            continue
        if fields[0] == b"@revoked":
            # Pinning a single literal row must not discard an explicit
            # revocation of that same key, including wildcard revocations.
            try:
                revoked = base64.b64decode(fields[3], validate=True)
            except (IndexError, ValueError):
                raise PeerRefusal("KNOWN-HOSTS-PIN") from None
            if hashlib.sha256(revoked).hexdigest() == enrollment["host_key_sha256"]:
                raise PeerRefusal("KNOWN-HOSTS-PIN")
            continue
        if fields[0] != endpoint_bytes:
            continue
        if len(fields) < 3:
            raise PeerRefusal("KNOWN-HOSTS-PIN")
        try:
            name = fields[1].decode("ascii")
            blob = base64.b64decode(fields[2], validate=True)
        except (UnicodeError, ValueError):
            raise PeerRefusal("KNOWN-HOSTS-PIN") from None
        algorithms = key_algorithm(blob, name)
        if (not algorithms or base64.b64encode(blob) != fields[2]
                or hashlib.sha256(blob).hexdigest() != enrollment["host_key_sha256"]):
            raise PeerRefusal("KNOWN-HOSTS-PIN")
        selected.append((b" ".join(fields[:3]) + b"\n", algorithms))
    if len(selected) != 1:
        raise PeerRefusal("KNOWN-HOSTS-PIN")
    snapshot, algorithms = selected[0]
    return PeerPolicy(host, enrollment["account"], port, enrollment["host_key_sha256"],
                      snapshot, ("/usr/bin/ssh", "-F", "none", "-T"), SSH_OPTIONS + ("HostKeyAlgorithms=" + algorithms,))


def verify_peer(policy, identity):
    expected = {"host": policy.host, "account": policy.account, "port": policy.port,
                "host_key_sha256": policy.host_key_sha256}
    if (not isinstance(identity, dict) or type(identity.get("port")) is not int
            or identity != expected):
        raise PeerRefusal("PEER-IDENTITY")


def verify_root(descriptor, approved):
    try:
        got = os.fstat(descriptor)
    except OSError:
        raise PeerRefusal("ROOT-IDENTITY") from None
    if (not stat.S_ISDIR(got.st_mode) or got.st_uid != os.geteuid() or got.st_mode & 0o022
            or (got.st_dev, got.st_ino) != (approved["dev"], approved["ino"])):
        raise PeerRefusal("ROOT-IDENTITY")


HeldRoots = namedtuple("HeldRoots", "docroot workspace")


def verify_held_roots(roots, enrollment):
    for role in ("docroot", "workspace"):
        expected = enrollment[role]
        verify_root(getattr(roots, role), expected)
        # Confirm that the enrolled name still reaches the held object.
        with open_directory(expected["path"], "ROOT-IDENTITY") as named:
            verify_root(named, expected)


def fence_roots(roots, enrollment):
    verify_held_roots(roots, enrollment)
    try:
        # Lock the verified workspace inode, without creating a lock file.
        fcntl.flock(roots.workspace, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        raise PeerRefusal("ROOT-LOCK") from None


def require_directory_sync(roots):
    """Prove the enrolled roots and public downloads parent support fsync."""
    downloads = os.open("downloads", ROOT_FLAGS, dir_fd=roots.docroot)
    try:
        for descriptor in (roots.workspace, roots.docroot, downloads):
            os.fsync(descriptor)
    finally:
        os.close(downloads)


@contextmanager
def hold_verified_roots(enrollment):
    if not valid_enrollment(enrollment):
        raise PeerRefusal("ENROLLMENT-SCHEMA")
    with open_directory(enrollment["docroot"]["path"], "ROOT-IDENTITY") as docroot, \
         open_directory(enrollment["workspace"]["path"], "ROOT-IDENTITY") as workspace:
        roots = HeldRoots(docroot, workspace)
        fence_roots(roots, enrollment)
        yield roots


def prepared_pages(package, expected):
    """Read and verify the closed, approved batch before any file is handed off."""
    with open_directory(package, "PAGE-INPUT") as root:
        try:
            pages = os.open("pages", ROOT_FLAGS, dir_fd=root)
        except OSError:
            raise PeerRefusal("PAGE-INPUT") from None
        try:
            batch = []
            for name, digest in expected:
                payload = regular_bytes(pages, name, "PAGE-INPUT")
                if not matches(DIGEST, digest) or hashlib.sha256(payload).hexdigest() != digest:
                    raise PeerRefusal("PAGE-INPUT")
                batch.append((name, payload))
            return batch
        finally:
            os.close(pages)

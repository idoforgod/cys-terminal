#!/usr/bin/env python3
"""Preflight or explicitly publish a private scratch Git checkout of one checked commit."""

import argparse
import ctypes
from contextlib import ExitStack, contextmanager
import hashlib
import os
from pathlib import Path
import secrets
import stat
import subprocess
import sys

sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

from javis_census_io import (EvidenceError, HeldDirectory, MAX_INPUT, capture_git, commit_id,
                             git_environment, git_text, identity, observe_error, path_parts,
                             read_fd, report, stamp)


RENAME_EXCLUSIVE = 0x4
PACK_LIMIT = 32 * 1024 * 1024


def git_at(fd, *arguments, data=None, stdout_limit=MAX_INPUT):
    return capture_git(fd, *arguments, data=data, stdout_limit=stdout_limit).stdout


def under(path, root):
    return root == path or root in path.parents


def allowed_scratch(path):
    if sys.platform != "darwin":
        return False
    base = subprocess.check_output(["/usr/bin/getconf", "DARWIN_USER_TEMP_DIR"], text=True,
                                   env=git_environment(), timeout=5).strip()
    return any(under(path, item) for item in (Path("/private/tmp"), Path(base).resolve()))


def publish_stage(parent, staged, wanted):
    # Unlike ordinary rename(), RENAME_EXCL cannot replace a competing empty directory.
    if sys.platform != "darwin":
        raise EvidenceError("exclusive on-volume directory publication unavailable")
    native = ctypes.CDLL(None, use_errno=True).renameatx_np
    native.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint)
    native.restype = ctypes.c_int
    if native(parent.fd, os.fsencode(staged), parent.fd, os.fsencode(wanted), RENAME_EXCLUSIVE):
        code = ctypes.get_errno()
        raise EvidenceError(f"exclusive scratch publication refused: {os.strerror(code)}")


def admin_check(repository):
    admin = repository / ".git"
    if not stat.S_ISDIR(os.lstat(admin).st_mode):
        raise EvidenceError("expected private Git admin directory, not linked/shared checkout")
    with HeldDirectory(admin) as current:
        for name in ("commondir", "gitdir", "objects/info/alternates", "objects/info/http-alternates"):
            if os.path.lexists(current.path / name):
                raise EvidenceError("shared Git administration or objects")
        current.check_named()


@contextmanager
def held_subdirectory(parent, name):
    child = HeldDirectory(parent.path / name)
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    child.fd = os.open(name, flags, dir_fd=parent.fd)
    try:
        yield child
    finally:
        os.close(child.fd)


def tracked_objects(source, commit):
    output = git_at(source.fd, "ls-tree", "-rz", "--full-tree", commit)
    objects = {}
    for entry in output.split(b"\x00"):
        if not entry:
            continue
        info, name = entry.split(b"\t", 1)
        mode, kind, oid = info.split()
        path = Path(os.fsdecode(name))
        parts = path_parts(path)
        if (mode not in (b"100644", b"100755") or kind != b"blob" or path.is_absolute()
                or ".git" in parts):
            raise EvidenceError("scratch creation supports regular tracked files only")
        objects[parts] = (mode, oid)
    return objects


@contextmanager
def tracked_file(root, parts):
    with ExitStack() as stack:
        parent = root
        for component in parts[:-1]:
            parent = stack.enter_context(held_subdirectory(parent, component))
        with parent.open_file(parts[-1]) as handle:
            yield handle


def checkout_snapshot(root, objects):
    snapshot, observed_ids = {}, set()
    for parts, (mode, oid) in objects.items():
        try:
            with tracked_file(root, parts) as handle:
                body, info = read_fd(handle, MAX_INPUT)
        except OSError as error:
            raise EvidenceError(f"checkout file unavailable: {'/'.join(parts)} ({error})") from error
        algorithm = "sha256" if len(oid) == 64 else "sha1"
        content = hashlib.new(algorithm, b"blob %d\x00" % len(body))
        content.update(body)
        file_identity = identity(info)
        if (content.hexdigest().encode("ascii") != oid
                or bool(info.st_mode & stat.S_IXUSR) != (mode == b"100755")
                or file_identity in observed_ids):
            raise EvidenceError("checkout contents do not match the bound regular Git objects")
        observed_ids.add(file_identity)
        snapshot[parts] = stamp(info)
    for parts, observed in snapshot.items():
        try:
            with tracked_file(root, parts) as current:
                if stamp(os.fstat(current)) != observed:
                    raise EvidenceError("checkout contents changed during verification")
        except OSError as error:
            raise EvidenceError(f"checkout file disappeared: {'/'.join(parts)} ({error})") from error
    root.check_named()
    return snapshot


def populate(source, stage_fd, commit, tree):
    fmt = git_at(source.fd, "rev-parse", "--show-object-format").decode().strip()
    if fmt not in ("sha1", "sha256"):
        raise EvidenceError("unsupported Git object format")
    packed = git_at(source.fd, "pack-objects", "--stdout", "--revs", "--window=0",
                    data=(commit + "\n").encode("ascii"), stdout_limit=PACK_LIMIT)
    git_at(stage_fd, "init", "-q", "--template=", "--object-format=" + fmt)
    git_at(stage_fd, "index-pack", "--stdin", data=packed)
    git_at(stage_fd, "update-ref", "HEAD", commit)
    git_at(stage_fd, "read-tree", commit)
    git_at(stage_fd, "checkout-index", "--all")
    if git_at(stage_fd, "write-tree").decode().strip() != tree:
        raise EvidenceError("staged tree did not match the selected object")


def execute(args):
    with HeldDirectory(args.source) as source:
        destination = Path(args.destination).absolute()
        if under(destination, source.path) or under(source.path, destination):
            raise EvidenceError("source and destination must be separate")
        admin_check(source.path)
        commit = commit_id(source.path, args.commit)
        tree = git_text(source.path, "rev-parse", commit + "^{tree}")
        with HeldDirectory(destination.parent) as parent:
            if (not allowed_scratch(parent.path) or not allowed_scratch(source.path)
                    or any(os.path.lexists(p / ".git") for p in (parent.path, *parent.path.parents))):
                raise EvidenceError("expected private system-scratch roots outside an existing checkout")
            if (os.fstat(parent.fd).st_uid != os.getuid() or os.path.lexists(destination)
                    or destination.name in ("", ".", "..", ".git")):
                raise EvidenceError("destination exists or is not owned scratch")
            if not args.create_scratch:
                source.check_named()
                parent.check_named()
                report("PREFLIGHT", commit=commit, tree=tree, destination=str(destination), created=False)
                return 0
            staged = ".javis-checkout-" + secrets.token_hex(16)
            os.mkdir(staged, mode=0o700, dir_fd=parent.fd)
            observed_identity, published = None, False
            try:
                with held_subdirectory(parent, staged) as stage:
                    observed_identity = identity(os.fstat(stage.fd))
                    objects = tracked_objects(source, commit)
                    populate(source, stage.fd, commit, tree)
                    materialized = checkout_snapshot(stage, objects)
                    source.check_named()
                    parent.check_named()
                    stage.check_named()
                    publish_stage(parent, staged, destination.name)
                    published = True
                    parent.check_named()
                    with held_subdirectory(parent, destination.name) as named:
                        if identity(os.fstat(named.fd)) != observed_identity:
                            raise EvidenceError("published destination identity changed")
                        admin_check(named.path)
                        if (git_at(named.fd, "rev-parse", "HEAD", "HEAD^{tree}").decode().splitlines()
                                != [commit, tree]):
                            raise EvidenceError("published Git identity changed")
                        if checkout_snapshot(named, objects) != materialized:
                            raise EvidenceError("checkout contents changed from private staging")
                        named.check_named()
                    report("CREATED", commit=commit, tree=tree, destination=str(destination), created=True,
                           verified_tracked_paths=len(objects))
                    return 0
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                detail = dict(getattr(error, "diagnostics", {}))
                detail["scratch_stage"] = {
                    "path": str(parent.path / staged),
                    "identity": list(observed_identity) if observed_identity is not None else None,
                    "publication_attempt": "published_unconfirmed" if published else "not_published",
                    "requested_destination": str(destination),
                }
                problem = EvidenceError(str(error))
                problem.diagnostics = detail
                raise problem from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("source", "destination"):
        parser.add_argument("--" + field, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--create-scratch", action="store_true")
    args = parser.parse_args()
    try:
        return execute(args)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())

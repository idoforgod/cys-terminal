#!/usr/bin/env python3
"""Preflight or explicitly publish a private scratch Git checkout of one checked commit."""

import argparse
import ctypes
import os
from pathlib import Path
import secrets
import stat
import subprocess
import sys

from javis_census_io import (EvidenceError, GIT, HeldDirectory, commit_id, git_environment, git_text,
                             identity, observe_error, report)


RENAME_EXCLUSIVE = 0x4
PACK_LIMIT = 32 * 1024 * 1024


def git_at(fd, *arguments, data=None):
    # Both cwd and .git are selected via this already opened directory.
    def enter():
        os.fchdir(fd)

    result = subprocess.run([GIT, "--no-pager", "-c", "core.fsmonitor=false", *arguments],
                            input=data, capture_output=True, env=git_environment(),
                            pass_fds=(fd,), preexec_fn=enter, timeout=20)
    if result.returncode:
        raise EvidenceError(f"Git {arguments[0]} failed ({result.returncode}): "
                            f"{result.stderr[:500].decode(errors='replace').strip()}")
    return result.stdout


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


def populate(source, stage_fd, commit, tree):
    fmt = git_at(source.fd, "rev-parse", "--show-object-format").decode().strip()
    if fmt not in ("sha1", "sha256"):
        raise EvidenceError("unsupported Git object format")
    entries = git_at(source.fd, "ls-tree", "-rz", "--full-tree", commit)
    for entry in entries.split(b"\x00"):
        if entry and not entry.startswith((b"100644 blob ", b"100755 blob ")):
            raise EvidenceError("scratch creation supports regular tracked files only")
    packed = git_at(source.fd, "pack-objects", "--stdout", "--revs", "--window=0",
                    data=(commit + "\n").encode("ascii"))
    if len(packed) > PACK_LIMIT:
        raise EvidenceError("Git object pack exceeds scratch byte limit")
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
            flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
            stage_fd = os.open(staged, flags, dir_fd=parent.fd)
            try:
                populate(source, stage_fd, commit, tree)
                source.check_named()
                parent.check_named()
                before = identity(os.fstat(stage_fd))
                if identity(os.stat(staged, dir_fd=parent.fd, follow_symlinks=False)) != before:
                    raise EvidenceError("staged directory identity changed")
                publish_stage(parent, staged, destination.name)
                parent.check_named()
                with HeldDirectory(destination) as named:
                    if identity(os.fstat(named.fd)) != before:
                        raise EvidenceError("published destination identity changed")
                    admin_check(named.path)
                    if (git_at(named.fd, "rev-parse", "HEAD", "HEAD^{tree}").decode().splitlines()
                            != [commit, tree]):
                        raise EvidenceError("published Git identity changed")
                    named.check_named()
                report("CREATED", commit=commit, tree=tree, destination=str(destination), created=True)
                return 0
            finally:
                os.close(stage_fd)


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

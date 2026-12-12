"""Record only allowlisted diagnostics without printing private operands."""
from contextlib import contextmanager
import errno
import json
import os
import stat
import subprocess
import uuid


FAILURES = {
    "arguments": "invalid homepage kit arguments",
    "inspection": "offline homepage preparation failed",
    "receipt": "homepage release receipt unavailable",
    "logging": "private diagnostic logging unavailable",
    "configuration": "connection configuration unavailable",
    "transport": "transport did not complete",
    "after_write": "homepage operation outcome unknown",
}


class DiagnosticBoundary:
    def __init__(self):
        self.phase = "arguments"
        self.directory = None
        self.directory_identity = None

    def run(self, phase, action, *args):
        self.phase = phase
        return action(*args)

    def check_directory(self, directory):
        with private_directory(directory) as descriptor:
            meta = os.fstat(descriptor)
            if os.fstatvfs(descriptor).f_flag & os.ST_RDONLY:
                raise OSError("diagnostic directory is read-only")
        self.directory = directory
        self.directory_identity = meta.st_dev, meta.st_ino

    def before_write(self):
        self.phase = "after_write"

    def log(self, error):
        if self.directory is None:
            return
        private_log(self.directory, self.phase, diagnostic_kind(error), self.directory_identity)


def diagnostic_kind(error):
    if isinstance(error, KeyboardInterrupt):
        return "interrupt"
    if isinstance(error, (TimeoutError, subprocess.TimeoutExpired)):
        return "timeout"
    if isinstance(error, OSError):
        number = error.errno if type(error.errno) is int else None
        return "os-error:" + errno.errorcode.get(number, "unknown")
    return "operation-error"


@contextmanager
def private_directory(directory):
    if not directory.is_absolute() or len(directory.parts) < 2 or ".." in directory.parts:
        raise OSError("diagnostic directory must be absolute")
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    descriptors = [os.open("/", flags)]
    try:
        for part in directory.parts[1:]:
            descriptors.append(os.open(part, flags, dir_fd=descriptors[-1]))
        directory_fd = descriptors[-1]
        st = os.fstat(directory_fd)
        if not stat.S_ISDIR(st.st_mode) or st.st_uid != os.geteuid() or st.st_mode & 0o777 != 0o700:
            raise OSError("diagnostic directory is not private")
        yield directory_fd
    finally:
        for fd in reversed(descriptors):
            os.close(fd)


def private_log(directory, phase, kind, identity=None):
    with private_directory(directory) as directory_fd:
        meta = os.fstat(directory_fd)
        if identity is not None and (meta.st_dev, meta.st_ino) != identity:
            raise OSError("diagnostic directory changed")
        name = "homepage-kit-" + uuid.uuid4().hex + ".json"
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        fd = os.open(name, flags, 0o600, dir_fd=directory_fd)
        with os.fdopen(fd, "wb") as stream:
            current = os.fstat(stream.fileno())
            if not stat.S_ISREG(current.st_mode) or current.st_uid != os.geteuid() or current.st_mode & 0o777 != 0o600:
                raise OSError("diagnostic file is not private")
            stream.write(json.dumps({"phase": phase, "category": kind}, sort_keys=True).encode() + b"\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.fsync(directory_fd)

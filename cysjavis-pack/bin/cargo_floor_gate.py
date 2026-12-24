#!/usr/bin/env python3
"""Measure an available-space floor on one held directory. Does not start or admit a build."""

import argparse
from datetime import datetime, timezone
import os
import sys

sys.dont_write_bytecode = True  # SEAL-1 층4: 호출자 env 와 무관하게 형제 import 의 __pycache__ 기록 차단(D-pyc 2026-09-21)
_SELF_DIR = os.path.dirname(os.path.abspath(__file__))
if _SELF_DIR not in sys.path:
    sys.path.append(_SELF_DIR)

from javis_census_io import EvidenceError, HeldDirectory, identity, number, observe_error, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", required=True)
    parser.add_argument("--minimum-bytes", type=int, required=True)
    args = parser.parse_args()
    try:
        if not number(args.minimum_bytes, 0, 2**63 - 1):
            raise EvidenceError("byte floor outside supported range")
        if not hasattr(os, "fstatvfs"):
            raise EvidenceError("held volume sampling unavailable on this platform")
        with HeldDirectory(args.directory) as directory:
            device, inode = identity(os.fstat(directory.fd))
            volume = os.fstatvfs(directory.fd)
            when = datetime.now(timezone.utc).isoformat()
            if volume.f_frsize <= 0 or not 0 <= volume.f_bavail <= volume.f_blocks:
                raise EvidenceError("invalid available block measurement")
            available = volume.f_bavail * volume.f_frsize
            directory.check_named()
            report("MEASURED", device=device, inode=inode, available_bytes=available,
                   minimum_bytes=args.minimum_bytes, sampled_at=when, admission=False,
                   comparison="AT_OR_ABOVE" if available >= args.minimum_bytes else "BELOW")
            return 0
    except (OSError, ValueError) as error:
        return observe_error(error)


if __name__ == "__main__":
    raise SystemExit(main())

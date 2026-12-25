#!/bin/bash
# builds held-new.exe and held-old.exe from held.nsi; needs makensis, python3 and the tag v0.15.6
set -euo pipefail
cd "$(dirname "$0")"
top=$(git rev-parse --show-toplevel)
for side in new old; do
  mkdir -p "build/$side/binaries"
  for bin in cys cysd; do
    python3 "$top/scripts/tests/nsis-hook-compile/make_versioned_pe.py" --version 0.15.7.0 --out "build/$side/binaries/$bin-x86_64-pc-windows-msvc.exe"
  done
done
cp "$top/src-tauri/nsis-hooks.nsh" build/new/nsis-hooks.nsh
git show v0.15.6:src-tauri/nsis-hooks.nsh > build/old/nsis-hooks.nsh
if cmp -s <(tr -d '\r' < build/new/nsis-hooks.nsh) build/old/nsis-hooks.nsh; then echo "both hooks are the same: no control" >&2; exit 1; fi
for side in new old; do makensis -V2 -INPUTCHARSET UTF8 "-DSIDE=$side" held.nsi; done
ls -l build/held-*.exe

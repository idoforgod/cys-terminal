#!/bin/bash
# Both update artifacts are raw ustar. Do not use a tar listing that hides AppleDouble.
set -euo pipefail
[ "$#" -gt 0 ] || exit 2
dir=$(cd "$(dirname "$0")" && pwd -P)
check=$(mktemp "${TMPDIR:-/tmp}/mac-archive.XXXXXXXX")
trap 'unlink "$check"' EXIT
rustc --edition=2021 "$dir/check_mac_updater.rs" -o "$check"
for archive in "$@"; do
  [ -s "$archive" ] && [ -f "$archive" ] && [ ! -L "$archive" ] || exit 2
  gzip -dc < "$archive" | "$check"
done

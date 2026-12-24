#!/bin/bash
# No extraction and no signing material. Run on macOS or Linux.
set -euo pipefail
cd "$(dirname "$0")/../.."
T=$(mktemp -d "${TMPDIR:-/tmp}/archive.XXXXXXXX")
mkdir -p "$T/cys.app/Contents/MacOS" "$T/second.app"
printf x >"$T/cys.app/Contents/MacOS/cys"
printf y >"$T/loose"
printf z >"$T/._cys.app"
export COPYFILE_DISABLE=1
check() {
  local expected=$1 tag=$2 rc=0
  shift 2
  (cd "$T"; tar --format=ustar -czf "$tag.tar.gz" "$@")
  bash scripts/check-mac-updater.sh "$T/$tag.tar.gz" || rc=$?
  printf '%s expected=%s rc=%s\n' "$tag" "$expected" "$rc"
  [ "$rc" = "$expected" ]
}
check 0 single cys.app
check 1 double cys.app second.app
check 1 wrong second.app
check 1 loose cys.app loose
check 1 hidden cys.app ._cys.app
check 1 repeated cys.app cys.app
grep -F 'bash scripts/check-mac-updater.sh "$APP.tar.gz"' scripts/build-macos-signed.sh
grep -F 'bash .release-tools/scripts/check-mac-updater.sh' .github/workflows/release-publish.yml

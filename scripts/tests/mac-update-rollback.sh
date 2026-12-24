#!/bin/bash
# Scratch-only control for the placement sequence. No privileges requested.
set -euo pipefail
swap=$(cd "$(dirname "$0")/../../src-tauri/src" && pwd -P)/mac_swap.sh
r=$(mktemp -d "$TMPDIR/admin.XXXXXXXX")
for fault in placement badseal none; do
  q="$r/$fault"; mkdir "$q"; cd "$q"
  mkdir -p old.app new.app saved
  printf OLD >old.app/version; printf NEW >new.app/version
  check() { [[ "$(cat "$1/version")" == NEW && "$fault" != badseal ]]; }
  seat() { [[ "$fault" != placement ]] && /bin/mv "$1" "$2"; }
  dest=$q/old.app; parked=$q/saved/previous.app; next=$q/new.app
  rc=0
  (set -e; source "$swap") || rc=$?
  if [[ "$fault" == none ]]; then
    [[ $rc == 0 && $(cat "$dest/version") == NEW && $(cat "$parked/version") == OLD ]] || { echo "FAIL $fault rc=$rc"; exit 1; }
  else
    [[ $rc != 0 && $(cat "$dest/version") == OLD ]] || { echo "FAIL $fault rc=$rc"; exit 1; }
  fi
  echo "PASS $fault"
done

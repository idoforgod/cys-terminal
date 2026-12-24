#!/bin/bash
# Inject an old-backup cleanup failure after successful placement.
set -eu
cd "$(dirname "$0")/../.."
code=src-tauri/src/mac_update.rs
step=$(sed -n '/^{swap}$/,/^printf .*parked/p' "$code" | sed -e '/^{swap}$/d' -e 's/{cleanup}/exit 75/g')
[ -n "$step" ] || exit 2
rc=0
result=$(parked=preserved; /bin/sh -ec "parked=preserved; $step") || rc=$?
echo "receipt=$result rc=$rc"
[ "$rc" = 0 ] && [ "$result" = preserved ]

# $1 = pack, $2 = this folder. The pack's own library, unchanged. Three ways to the same command: the released one, a direct call, the library's Python way.
. "$1/hooks/_lib.sh"; cys_resolve_py; echo "OSTYPE=${OSTYPE:-} timeout=$(command -v timeout) [$(timeout --version 2>&1 | head -1)] gtimeout=$(command -v gtimeout) CYS_PY=$CYS_PY shell=$BASH"
case "${OSTYPE:-}" in
  darwin*|linux*) chain() { "$@" sh "$HERE/chain.sh"; } ;;
  *) chain() { "$@" powershell -NoProfile -ExecutionPolicy Bypass -File "$HERE/chain.ps1"; } ;;
esac
HERE="$2"; released() { cys_timeout_run "$@"; }; python_way() { ( timeout() { return 1; }; gtimeout() { return 1; }; cys_timeout_run "$@" ); }; now() { shift; "$@"; }
for way in released now python_way; do
  echo "=== $way: parents of the command, from itself upwards"; chain $way 40 </dev/null
  echo "=== $way: exit codes"; $way 10 sh -c 'exit 0'; echo "0 -> $?"; $way 10 sh -c 'exit 1'; echo "1 -> $?"; $way 10 sh -c 'exit 2'; echo "2 -> $?"
  [ $way = now ] || { s=$(date +%s); $way 1 sleep 4; echo "4 s under a limit of 1 -> $? after $(( $(date +%s) - s )) s"; }
  for c in "surface-role" "reclaim-role --auto --env-role worker" "claim-role worker"; do echo "=== $way: cys $c"; ( CYS_NO_AUTOSTART=1; export CYS_NO_AUTOSTART; $way 12 cys $c </dev/null 2>&1 | cut -c1-260 | head -6; echo "rc ${PIPESTATUS[0]:-?}" ); done
done

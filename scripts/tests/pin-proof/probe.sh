# $1 = pack, $2 = this folder, $3 = chain | hook, $4 = what the stand-in cys does (hook only). The pack's own library, unchanged; output through a pipe.
u() { if command -v cygpath >/dev/null 2>&1; then cygpath -u "$1"; else printf '%s' "$1"; fi; }
. "$1/hooks/_lib.sh"; cys_resolve_py; HERE="$2"; ms() { "$CYS_PY" -c 'import time; print(int(time.time() * 1000))' | tr -d '\r'; }
if [ "$3" = hook ]; then  # the hook file as it lies in the pack, with the stand-in `cys` in front
  STUB_LOG="$2/stub.log"; STUB_MODE="$4"; export STUB_LOG STUB_MODE; : > "$STUB_LOG"; s=$(ms)
  printf '%s\n' '{"session_id":"c1ea0009-0000-4000-8000-000000000009","transcript_path":"C:/x/c1ea0009-0000-4000-8000-000000000009.jsonl","source":"clear"}' | PATH="$(u "$2/stub"):$PATH" ${BASH:-sh} "$1/hooks/session-start.sh" >/dev/null 2>&1
  echo "hook rc $?, it began at $s and took $(( $(ms) - s )) ms; the calls it made (time | program that started cys | arguments):"; cat "$STUB_LOG"; exit 0
fi
echo "OSTYPE=${OSTYPE:-} timeout=$(command -v timeout) [$(timeout --version 2>&1 | head -1)] gtimeout=$(command -v gtimeout) CYS_PY=$CYS_PY shell=$BASH"
released() { cys_timeout_run "$@"; }; python_way() { ( timeout() { return 1; }; gtimeout() { return 1; }; cys_timeout_run "$@" ); }; now() { shift; "$@"; }
S="$2/stub/cys"
for way in released python_way now; do
  for n in 0 1 2; do s=$(ms); $way 10 "$S" exit $n; r=$?; echo "$way: exit $n -> $r, $(( $(ms) - s )) ms"; done
  [ $way = now ] || { s=$(ms); $way 10 "$S" sleep 30; r=$?; echo "$way: 30 s under the limit of 10 -> $r, $(( $(ms) - s )) ms"; }
  for c in "surface-role" "reclaim-role --auto --env-role worker" "claim-role worker"; do echo "$way: cys $c: $( CYS_NO_AUTOSTART=1; export CYS_NO_AUTOSTART; $way 12 cys $c </dev/null 2>&1 | tr -d '\r' | tr '\n' ' ' | cut -c1-230 )"; done
done

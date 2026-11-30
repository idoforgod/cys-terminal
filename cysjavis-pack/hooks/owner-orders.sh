#!/bin/sh
# owner-orders.sh - the open-order ledger's hook (S1-OPENITEMS, stage-1 item 14), ONE script on three events; the python side
# (bin/javis_open_orders.py `hook`) reads the payload's hook_event_name:
#   UserPromptSubmit -> capture door 1: one appended spool line, verbatim, NOTHING printed (this hook's stdout would enter the
#                       model's context on every prompt), exit 0 always;
#   SessionStart     -> a bounded ingest, then the short open-order list (the head: at most 2,000 characters; a worker: the
#                       orders typed at its own seat); resume prints nothing;
#   Stop             -> a bounded ingest, nothing printed.
# Capture door 2 - the transcript sweep inside every ingest - does not need this hook at the seat it reads: a seat whose Claude
# config dir has no hook (a seat relaunched by hand) is still captured when any seat of the lane ingests.
# Registration (three rows) is NOT made by this unit: ROWS NEEDED for integration (head ruling RULING-S1-OPENITEMS-01).
# Shape: the prelude ends at its source line and the null-free lane-redirect line follows at once (RULING-LANE-REDIRECT-LINE (b));
# no output is thrown away anywhere in this hook.

case $0 in
  */*|*\\*) _oo_dir=${0%[/\\]*}; [ -n "$_oo_dir" ] || _oo_dir=/ ;;
  *) _oo_dir=. ;;
esac
_oo_lib="$_oo_dir/_lib.sh"
if [ ! -f "$_oo_lib" ]; then
  _oo_lib="${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh"
  _oo_dir="${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks"
fi
[ -f "$_oo_lib" ] || { echo "[cys-hook] _lib.sh missing - owner-orders hook degraded" >&2; exit 0; }
. "$_oo_lib" || { echo "[cys-hook] _lib.sh failed to load - owner-orders hook degraded" >&2; exit 0; }
case "$(command -v cys_lane_redirect)" in '') ;; *) cys_lane_redirect "$@" ;; esac

# Only a cys seat is captured (a plain claude session outside cys has no CYS_SURFACE_ID).
case "$(command -v cys_require_surface)" in '') ;; *) cys_require_surface ;; esac

_oo_py="$_oo_dir/../bin/javis_open_orders.py"
[ -f "$_oo_py" ] || { echo "[cys-hook] javis_open_orders.py missing - owner-orders hook degraded" >&2; exit 0; }
[ -n "${CYS_PY:-}" ] || { echo "[cys-hook] no python - owner order not captured" >&2; exit 0; }
case "$(command -v cys_native_path)" in '') ;; *) _oo_py="$(cys_native_path "$_oo_py")" ;; esac

"$CYS_PY" -I -B "$_oo_py" hook
exit 0

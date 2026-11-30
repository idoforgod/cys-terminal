#!/bin/sh
# SessionStart (startup / clear / compact): print this seat's RESTORE CARD - the top block of its own card file - as this hook's
# own output, so it arrives whole (under 10,000 characters; a longer hook output reaches the session only as a ~2 KB preview,
# measured in round/_evidence/S1-RESTORE/P1-NOTE.md). resume prints nothing. The printer is bin/javis_restore_card.py `hook`.
# Contract: stdout carries the card text only; always exit 0 - a hook never breaks a session start.
# Registration (the SessionStart row) is NOT made by this unit: it is a ROWS NEEDED item for integration (head ruling
# RULING-S1-RESTORE-01).

# Shared prelude without a null device: the hook's own folder (split on '/' and on '\' for a Windows path), then the pack's.
# Shape (FIX 1 R3): the source line ends the prelude and the lane-redirect line follows it at once, in the null-free form
# ruled in RULING-LANE-REDIRECT-LINE (b) - test_lane_redirect.py R-8 reads exactly this shape.
case $0 in
  */*|*\\*) _rc_dir=${0%[/\\]*}; [ -n "$_rc_dir" ] || _rc_dir=/ ;;
  *) _rc_dir=. ;;
esac
_rc_lib="$_rc_dir/_lib.sh"
if [ ! -f "$_rc_lib" ]; then
  _rc_lib="${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh"
  _rc_dir="${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks"
fi
[ -f "$_rc_lib" ] || { echo "[cys-hook] _lib.sh missing - restore-card hook degraded" >&2; exit 0; }
. "$_rc_lib" || { echo "[cys-hook] _lib.sh failed to load - restore-card hook degraded" >&2; exit 0; }
case "$(command -v cys_lane_redirect)" in '') ;; *) cys_lane_redirect "$@" ;; esac

_rc_py="$_rc_dir/../bin/javis_restore_card.py"
[ -f "$_rc_py" ] || { echo "[cys-hook] javis_restore_card.py missing - restore-card hook degraded" >&2; exit 0; }
[ -n "${CYS_PY:-}" ] || { echo "[cys-hook] no python - restore card not printed" >&2; exit 0; }

# The seat's role from the daemon-backed resolver when the prelude has it (env CYS_ROLE is only its fallback).
_rc_role="${CYS_ROLE:-}"
case "$(command -v cys_resolve_role)" in
  '') ;;
  *) cys_resolve_role; _rc_role="${CYS_RESOLVED_ROLE:-}" ;;
esac
case "$(command -v cys_native_path)" in '') ;; *) _rc_py="$(cys_native_path "$_rc_py")" ;; esac

"$CYS_PY" -I -B -X utf8 "$_rc_py" hook --role "$_rc_role"
exit 0

#!/bin/sh
# rules-4.sh - SessionStart: part 4 of this seat's living rules as this hook's own output. One hook gives at most 10,000
# characters, so the rules come in numbered parts, one hook per part (rules-1.sh to rules-4.sh, the same but for the number).
# `cys rules part` waits for session-start.sh, which settles the role. It prints nothing when the rules are off, when the start
# ends without a role, or with a program from before the command. Always exit 0; no output is thrown away.
case $0 in
  */*|*\\*) _ru_dir=${0%[/\\]*}; [ -n "$_ru_dir" ] || _ru_dir=/ ;;
  *) _ru_dir=. ;;
esac
_ru_lib="$_ru_dir/_lib.sh"
[ -f "$_ru_lib" ] || _ru_lib="${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh"
[ -f "$_ru_lib" ] || { echo "[cys-hook] _lib.sh missing - rules hook degraded" >&2; exit 0; }
. "$_ru_lib" || { echo "[cys-hook] _lib.sh failed to load - rules hook degraded" >&2; exit 0; }
case "$(command -v cys_lane_redirect)" in '') ;; *) cys_lane_redirect "$@" ;; esac
case "$(command -v cys_require_surface)" in '') ;; *) cys_require_surface ;; esac
case "$(command -v cys)" in '') exit 0 ;; esac
CYS_NO_AUTOSTART=1 cys rules part 4
exit 0

#!/bin/sh
# rules-look.sh - PreToolUse, UserPromptSubmit, Stop: are all parts of this seat's living rules in its conversation? A missing
# part is given again, at most twice; a step with rules of its own gets them before the step. `cys rules look` reads the event
# from its input and prints the answer; nothing is the normal case. This check never stops a seat's work: a call is held at
# most once for one text, every fault ends silent, always exit 0; no output is thrown away.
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
CYS_NO_AUTOSTART=1 cys rules look
exit 0

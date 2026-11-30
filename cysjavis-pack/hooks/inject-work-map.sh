#!/bin/sh
# SessionStart (startup, resume, compact, clear): the WORK MAP block of unit 20 - its own hook output, so it never
# pushes the restore card out of a preview. At most 2,048 bytes (4,096 for the head); nothing when the role is not shown.
# Fail-open: a missing or failing printer gives no block and never blocks a session start (its error stays on stderr).
# Registration (AWAKENING_HOOKS, SELFCORR_HOOKS) is a ROW NEEDED of unit 20 - this file alone registers nothing.
# ── 공용 프리루드(CS-4①) — loud-skip: 소실 시 조용히 꺼지지 않고 stderr 1줄 후 강등 ──
. "$(dirname "$0")/_lib.sh" 2>/dev/null \
  || . "${CYS_PACK_DIR:-$HOME/.cys/pack}/hooks/_lib.sh" 2>/dev/null \
  || { echo "[cys-hook] _lib.sh 소실 — 훅 강등(inject-work-map)" >&2; exit 0; }
command -v cys_lane_redirect >/dev/null 2>&1 && cys_lane_redirect "$@"
PACK="${CYS_PACK_DIR:-$HOME/.cys/pack}"
[ -f "$PACK/bin/javis_context_given.py" ] || exit 0
"${CYS_PY:-python3}" -I -B -X utf8 "$PACK/bin/javis_context_given.py" --pack "$PACK"
exit 0

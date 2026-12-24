#!/bin/sh
# rig_a4578_s1_restore.sh - A4578 S1 RED rig, real binaries, macOS. NOT RUN when written.
# Rules: head ruling 3 / addendum-2 C (B2 "the transcript decides the folder", M1 "one effective folder").
# Modelled on the W693 rig (repro.sh, p3.sh): own HOME, own sockets, own packs, fake claude = `sh fakeclaude.sh`, which
# appends `role=[..] sid=[..] ccd=[$CLAUDE_CONFIG_DIR] args=[$*]` to <rig>/out/seen.log (no screen wrapping).
#
# Kinds: D = red on v0.15.5, green after the fix; N = new behaviour (red until it exists); C = control (green on
# v0.15.5; red only against an over-wide fix - on v0.15.5 a failing control means this rig is broken).
#   case 1 D  record = default folder, transcript only in the lane folder -> after restart: lane folder AND --resume <id>
#             (v0.15.5: default folder, and the missing file there starts a fresh session, cys.rs:17010-17020)
#   case 2 D  the same exact id after a SECOND restart (a fresh turn in the right folder does not count)
#   case 3 C  deliberate switch: record = default, transcript in the default folder -> stays default, --resume <id>
#   case 4 N  transcript in two folders, record differs from the lane folder -> held (not started) + visible in status
#   case 5 N  no transcript, record differs from the lane folder -> held + visible in status
#   case 6a N record = lane folder, no transcript where resume looks (worker-6) -> fresh start + one visible status line
#             ('not found'), never reported resumed (head ruling 5 B2; v0.15.5 starts fresh silently)
#   case 6b C record = lane folder, transcript in the lane folder and in the default (worker-66) -> resumed on the lane, no hold
#   case 7 D* M1: a base CLI addressing a lane socket, shipped variable spec (cysjavis-pack/agents.json:6) ->
#             launch folder = record = the lane's value. *Static reading: on macOS v0.15.5 the typed line keeps the
#             template and the pane shell expands it in the lane daemon's env (render_launch, cys.rs:16858-16863), so
#             this case may be GREEN on v0.15.5 = a control on macOS; it discriminates on Windows (render_launch
#             resolves the spec in the CLI's env, cys.rs:16852-16856). The first run decides; report it as measured.
#   case 8 D  the brief's item 6 (A1): new launch on a lane whose spec names its folder, then restart + restore ->
#             record = lane folder right after launch, and the restored seat runs on it (v0.15.5 records the daemon
#             default <HOME>/.cys/claude, and restore pins it).
# Assumptions to confirm at the design read: the "lane folder" of group A is the folder the lane's spec names (there
# is no depts.json in this HOME); "held" shows in `cys status` as a line naming the role and the word hold (proposal).
#
# Usage:  sh scripts/tests/rig_a4578_s1_restore.sh <new-or-empty rig dir> [<cys binary> <cysd binary>]
# Exit:   0 all PASS · 1 at least one case RED · 2 INVALID (the rig could not measure)
# Time:   about 15 min (four daemons, each ended only by its own timeout).
# Safety: every client call has CYS_NO_AUTOSTART=1, and so does every daemon env (phoenix's own cys calls); each daemon
#   runs only as `timeout <N> cysd` with cwd = the rig HOME and is waited for, so none outlives the rig; long client
#   calls run under timeout too; nothing outside <rig> is written; no kill, no rm, no chmod. Never point <rig> at a real
#   HOME. Transcript files are placeholders (one JSON line); no real conversation, login or token is read or written.
set -u

R=${1:-}
[ -n "$R" ] || { echo "usage: sh $0 <new-or-empty rig dir> [cys cysd]"; exit 2; }
CYS=${2:-$(command -v cys)}
CYSD=${3:-$(command -v cysd)}
TO=$(command -v timeout || command -v gtimeout)
[ -n "$CYS" ] && [ -x "$CYS" ] || { echo "INVALID: no cys binary"; exit 2; }
[ -n "$CYSD" ] && [ -x "$CYSD" ] || { echo "INVALID: no cysd binary"; exit 2; }
[ -n "$TO" ] || { echo "INVALID: no timeout/gtimeout (the daemon may only run under a timeout)"; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "INVALID: python3 needed for JSON"; exit 2; }
if [ -e "$R" ] && [ -n "$(ls -A "$R" 2>/dev/null)" ]; then
  echo "INVALID: $R is not empty (use a new folder; this rig never deletes)"; exit 2
fi
mkdir -p "$R" || exit 2
R=$(cd "$R" && pwd -P) || exit 2
case "$R" in *'"'*|*'\'*) echo "INVALID: rig path holds a quote or backslash"; exit 2 ;; esac
SOCKA="$R/run/cys.sock"
SOCKB="$R/run7/cys.sock"
[ "${#SOCKB}" -le 100 ] || { echo "INVALID: socket path longer than 100 bytes: $SOCKB"; exit 2; }

HOMED="$R/home"
DEF="$HOMED/.cys/claude"               # the daemon default of group A (no CYS_ACCOUNT_DIR)
LANE="$R/acct/lane folder é"           # group A lane folder (named by its spec)
LANE7="$R/acct/lane seven"             # group B lane value (CYS_ACCOUNT_DIR of the lane daemon)
O="$R/out"
SEEN="$O/seen.log"
mkdir -p "$HOMED" "$R/run" "$R/run7" "$R/pack" "$R/pack7" "$R/basepack" "$R/bin" "$R/tmp" "$O" "$DEF" "$LANE" \
  "$LANE7" "$R/w" || exit 2
: > "$SEEN"

S1=a4578000-0000-4000-8000-000000000001
S3=a4578000-0000-4000-8000-000000000003
S4=a4578000-0000-4000-8000-000000000004
S5=a4578000-0000-4000-8000-000000000005
S6=a4578000-0000-4000-8000-000000000006
S66=a4578000-0000-4000-8000-000000000066
for c in c1 c3 c4 c5 c6 c66 c7 c8; do mkdir -p "$R/w/$c" || exit 2; done

cat > "$R/bin/fakeclaude.sh" <<EOF
printf '%s\n' "FAKECLAUDE role=[\$CYS_ROLE] sid=[\$CYS_SURFACE_ID] ccd=[\$CLAUDE_CONFIG_DIR] args=[\$*]" >> "$SEEN"
echo "FAKECLAUDE CCD=[\$CLAUDE_CONFIG_DIR] ARGS=[\$*]"
printf '\n❯ '
exec sleep 600
EOF
# group A pack: the spec names the lane folder (a department lane today)
cat > "$R/pack/agents.json" <<EOF
{
 "claude": {
  "cmd": "sh $R/bin/fakeclaude.sh",
  "env": { "CLAUDE_CONFIG_DIR": "$LANE" },
  "ready_marker": "❯",
  "prompt_marker": "❯",
  "inject_delay_secs": 1,
  "resume_arg": "--resume {session_id}",
  "resume_arg_fallback": "--continue"
 }
}
EOF
# group B lane pack: the shipped variable spec (cysjavis-pack/agents.json:6), fake command
cat > "$R/pack7/agents.json" <<EOF
{
 "claude": {
  "cmd": "sh $R/bin/fakeclaude.sh",
  "env": { "CLAUDE_CONFIG_DIR": "\${CYS_ACCOUNT_DIR:-\$HOME/.cys/claude}" },
  "ready_marker": "❯",
  "prompt_marker": "❯",
  "inject_delay_secs": 1,
  "resume_arg": "--resume {session_id}",
  "resume_arg_fallback": "--continue"
 }
}
EOF

# claude's project folder name for a cwd (cys::claude_project_component: every char not ASCII alnum or '-' -> '-')
comp() { python3 -I -c 'import sys
print("".join(c if (c.isascii() and c.isalnum()) or c == "-" else "-" for c in sys.argv[1]))' "$1"; }
plant() {   # <config folder> <cwd> <session id>: a placeholder transcript at projects/<comp(cwd)>/<id>.jsonl
  P="$1/projects/$(comp "$2")"
  mkdir -p "$P" && printf '%s\n' '{"type":"placeholder"}' > "$P/$3.jsonl"
}
plant "$LANE" "$R/w/c1" "$S1"                                   # case 1: only in the lane folder
plant "$DEF" "$R/w/c3" "$S3"                                    # case 3: only in the default folder
plant "$DEF" "$R/w/c4" "$S4"; plant "$LANE" "$R/w/c4" "$S4"     # case 4: in both
:                                                               # case 5: none
:                                                               # case 6 (worker-6): none
plant "$DEF" "$R/w/c66" "$S66"; plant "$LANE" "$R/w/c66" "$S66" # case 6 (worker-66): in both

# the 0.15.5 records (governance.rs persist_topology shape, no source mark)
python3 -I - "$R/run/topology.json" "$R" "$DEF" "$LANE" "$S1" "$S3" "$S4" "$S5" "$S6" "$S66" <<'PY' || exit 2
import json, sys, time
out, R, DEF, LANE, s1, s3, s4, s5, s6, s66 = sys.argv[1:]
def e(role, cwd, sid, folder):
    return {"role": role, "agent": "claude", "agent_bin": "claude", "cwd": R + "/w/" + cwd,
            "title": role + "-claude", "session_id": sid, "claude_config_dir": folder,
            "pack_reinject": None, "awakened_at": None}
doc = {"schema_version": 1, "tombstones_rev": 0, "updated_at": time.time(), "tombstones": [], "entries": [
    e("worker-1", "c1", s1, DEF), e("worker-3", "c3", s3, DEF), e("worker-4", "c4", s4, DEF),
    e("worker-5", "c5", s5, DEF), e("worker-6", "c6", s6, LANE), e("worker-66", "c66", s66, LANE)]}
with open(out, "w", encoding="utf-8") as f:
    json.dump(doc, f, ensure_ascii=False, indent=1)
PY
cp "$R/run/topology.json" "$O/a0-topology.json"

RIGPATH="$R/bin:$(dirname "$CYS"):$(dirname "$CYSD"):/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"
xenv() {   # <socket> <pack> <account dir or empty> <command...>
  XS=$1; XP=$2; XA=$3; shift 3
  if [ -n "$XA" ]; then
    env -i HOME="$HOMED" PATH="$RIGPATH" USER="${USER:-rig}" LANG=en_US.UTF-8 TMPDIR="$R/tmp" \
      CYS_SOCKET="$XS" CYS_PACK_DIR="$XP" CYS_ACCOUNT_DIR="$XA" CYS_NO_AUTOSTART=1 CYS_NO_OFFICE_BRIDGE=1 "$@"
  else
    env -i HOME="$HOMED" PATH="$RIGPATH" USER="${USER:-rig}" LANG=en_US.UTF-8 TMPDIR="$R/tmp" \
      CYS_SOCKET="$XS" CYS_PACK_DIR="$XP" CYS_NO_AUTOSTART=1 CYS_NO_OFFICE_BRIDGE=1 "$@"
  fi
}
# clients: group A = a lane CLI; group B = a BASE CLI (its own pack, no CYS_ACCOUNT_DIR) on the lane socket
cl() { G=$1; shift
  case $G in A) xenv "$SOCKA" "$R/pack" "" "$CYS" "$@" ;; B) xenv "$SOCKB" "$R/basepack" "" "$CYS" "$@" ;; esac; }
note() { echo "$*" | tee -a "$O/rig.log"; }

DPID=
start_daemon() {   # <A|B> <seconds> <log>
  if cl "$1" list >/dev/null 2>&1; then note "INVALID: a daemon already answers on the group $1 socket"; exit 2; fi
  case $1 in
    A) ( cd "$HOMED" && xenv "$SOCKA" "$R/pack" "" "$TO" "$2" "$CYSD" >>"$3" 2>&1 ) & ;;
    B) ( cd "$HOMED" && xenv "$SOCKB" "$R/pack7" "$LANE7" "$TO" "$2" "$CYSD" >>"$3" 2>&1 ) & ;;
  esac
  DPID=$!
  i=0
  until cl "$1" list >/dev/null 2>&1; do
    i=$((i + 1))
    if [ "$i" -ge 100 ]; then note "INVALID: daemon $1 did not answer within 20 s (log $3)"; wait "$DPID"; exit 2; fi
    sleep 0.2
  done
  note "daemon $1 up after $i ticks (timeout $2 s, cwd $HOMED)"
}
end_daemon() {   # <A|B>
  note "waiting for daemon $1 to end by its own timeout"
  wait "$DPID"
  if cl "$1" list >/dev/null 2>&1; then note "INVALID: something still answers on the group $1 socket"; exit 2; fi
}
wait_auto_restore() {   # <log>: phoenix's auto-restore, if it runs, finishes before our own restore
  i=0
  until grep -q "auto-restore finished" "$1" 2>/dev/null || [ "$i" -ge 225 ]; do sleep 0.2; i=$((i + 1)); done
  note "auto-restore line after $i ticks (225 = not seen)"
}
mark() { wc -l < "$SEEN" | tr -d ' '; }
seen() {   # <offset> <role>: the role's newest fake-claude line after the offset
  tail -n +"$(( $1 + 1 ))" "$SEEN" | grep -F "role=[$2] " | tail -1
}
ccd() { printf '%s\n' "$1" | sed -n 's/^.* ccd=\[\(.*\)\] args=\[.*$/\1/p'; }
args() { printf '%s\n' "$1" | sed -n 's/^.* args=\[\(.*\)\]$/\1/p'; }
rec() {   # <topology file> <role> <field>
  python3 -I -c 'import json, sys
try:
    d = json.load(open(sys.argv[1], encoding="utf-8"))
except (OSError, ValueError):
    d = {}
e = next((x for x in d.get("entries", []) if x.get("role") == sys.argv[2]), {})
v = e.get(sys.argv[3])
print("" if v is None else v)' "$1" "$2" "$3"
}
held() {   # <status file> <role>: a status line naming the role and "hold"
  grep -E "(^|[^A-Za-z0-9-])$2([^A-Za-z0-9-]|$)" "$1" 2>/dev/null | grep -qi "hold"
}
has_resume() { case " $1 " in *" --resume $2 "*) return 0 ;; esac; return 1; }

RED=0
verdict() {   # <case> <kind> <0 pass|1 red> <detail>
  if [ "$3" -eq 0 ]; then note "case $1 $2 PASS: $4"; else note "case $1 $2 RED: $4"; RED=1; fi
}

# ─────────────── group A, restart 1: the 0.15.5 records meet the first start of the new code ───────────────
note "== A1: restore from the crafted 0.15.5 records (cases 1, 3, 4, 5, 6) + new launch of worker-8 (case 8)"
start_daemon A 360 "$O/cysd-a1.log"
N=$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1], encoding="utf-8")).get("entries", [])))' \
  "$R/run/topology.json")
[ "$N" -ge 6 ] || { note "INVALID: daemon start rewrote the crafted topology ($N entries)"; wait "$DPID"; exit 2; }
M1=$(mark)
wait_auto_restore "$O/cysd-a1.log"
cl A list > "$O/a1-list-before-restore.txt" 2>&1
note "a1 restore rc=$( (cd "$HOMED" && xenv "$SOCKA" "$R/pack" "" "$TO" 240 "$CYS" restore >"$O/a1-restore.log" 2>&1); echo $?)"
note "a1 launch worker-8 rc=$( (cd "$R/w/c8" && xenv "$SOCKA" "$R/pack" "" "$TO" 90 "$CYS" launch-agent --role worker-8 \
  --agent claude --cwd "$R/w/c8" >"$O/a1-launch-8.log" 2>&1); echo $?)"
sleep 4
cl A list > "$O/a1-list.txt" 2>&1
cl A status > "$O/a1-status.txt" 2>&1
cp "$R/run/topology.json" "$O/a1-topology.json"
end_daemon A
[ -n "$(tail -n +"$((M1 + 1))" "$SEEN")" ] || { note "INVALID: no seat started at all in A1 (see $O/a1-restore.log)"; exit 2; }

L=$(seen "$M1" worker-1); C=$(ccd "$L"); A=$(args "$L"); RC=$(rec "$O/a1-topology.json" worker-1 claude_config_dir)
P=1; [ "$C" = "$LANE" ] && has_resume "$A" "$S1" && [ "$RC" = "$LANE" ] && P=0
verdict 1 D "$P" "runs on [$C] args [$A] record [$RC]; want lane [$LANE] + --resume $S1"
L=$(seen "$M1" worker-3); C=$(ccd "$L"); A=$(args "$L")
P=1; [ "$C" = "$DEF" ] && has_resume "$A" "$S3" && P=0
verdict 3 C "$P" "runs on [$C] args [$A]; want default [$DEF] + --resume $S3"
for pair in "4:worker-4" "5:worker-5"; do
  K=${pair%%:*}; RO=${pair#*:}; L=$(seen "$M1" "$RO")
  P=1; [ -z "$L" ] && held "$O/a1-status.txt" "$RO" && P=0
  verdict "$K" N "$P" "$RO started: [$L]; held in status: $(held "$O/a1-status.txt" "$RO" && echo yes || echo no)"
done
# case 6, head ruling 5 B2 (record = lane folder): no file where resume looks -> fresh start + one visible line,
# never reported as resumed (6a N); the file in the recorded folder -> resumed there, no hold (6b C).
L=$(seen "$M1" worker-6); C=$(ccd "$L"); A=$(args "$L")
P=0
if [ "$C" != "$LANE" ] || held "$O/a1-status.txt" worker-6 || has_resume "$A" "$S6"; then P=1; fi
grep -E "(^|[^A-Za-z0-9-])worker-6([^A-Za-z0-9-]|$)" "$O/a1-status.txt" | grep -qi "not found" || P=1
verdict 6a N "$P" "worker-6 on [$C] args [$A] held=$(held "$O/a1-status.txt" worker-6 && echo yes || echo no); want the lane folder, fresh (no --resume), and a status line naming worker-6 with 'not found'"
L=$(seen "$M1" worker-66); C=$(ccd "$L"); A=$(args "$L")
P=1; [ "$C" = "$LANE" ] && has_resume "$A" "$S66" && ! held "$O/a1-status.txt" worker-66 && P=0
verdict 6b C "$P" "worker-66 on [$C] args [$A]; want the lane folder + --resume $S66, no hold"
L8=$(seen "$M1" worker-8); C8=$(ccd "$L8"); R8=$(rec "$O/a1-topology.json" worker-8 claude_config_dir)
[ "$C8" = "$LANE" ] || { note "INVALID: case 8 launch precondition - the new seat ran on [$C8], not [$LANE]"; exit 2; }

# ─────────────── group A, restart 2 ───────────────
note "== A2: second restart (cases 2 and 8)"
start_daemon A 300 "$O/cysd-a2.log"
M2=$(mark)
wait_auto_restore "$O/cysd-a2.log"
note "a2 restore rc=$( (cd "$HOMED" && xenv "$SOCKA" "$R/pack" "" "$TO" 200 "$CYS" restore >"$O/a2-restore.log" 2>&1); echo $?)"
sleep 4
cl A list > "$O/a2-list.txt" 2>&1
cl A status > "$O/a2-status.txt" 2>&1
cp "$R/run/topology.json" "$O/a2-topology.json"
end_daemon A
L=$(seen "$M2" worker-1); C=$(ccd "$L"); A=$(args "$L")
P=1; [ "$C" = "$LANE" ] && has_resume "$A" "$S1" && P=0
verdict 2 D "$P" "after the 2nd restart runs on [$C] args [$A]; want lane + exactly --resume $S1"
L=$(seen "$M2" worker-8); C=$(ccd "$L"); R82=$(rec "$O/a2-topology.json" worker-8 claude_config_dir)
P=1; [ "$R8" = "$LANE" ] && [ "$C" = "$LANE" ] && [ "$R82" = "$LANE" ] && P=0
verdict 8 D "$P" "record after launch [$R8]; restored seat on [$C], record [$R82]; want all [$LANE]"

# ─────────────── group B: base CLI on a lane socket, shipped variable spec (M1) ───────────────
note "== B: case 7"
start_daemon B 120 "$O/cysd-b.log"
cp -R "$R/pack7/." "$R/basepack/" || { note "INVALID: could not copy the installed lane pack for the base CLI"; wait "$DPID"; exit 2; }
M3=$(mark)
note "b launch worker-7 rc=$( (cd "$R/w/c7" && xenv "$SOCKB" "$R/basepack" "" "$TO" 90 "$CYS" launch-agent --role worker-7 \
  --agent claude --cwd "$R/w/c7" >"$O/b-launch-7.log" 2>&1); echo $?)"
sleep 4
cl B list > "$O/b-list.txt" 2>&1
cp "$R/run7/topology.json" "$O/b-topology.json"
end_daemon B
L=$(seen "$M3" worker-7); C=$(ccd "$L"); R7=$(rec "$O/b-topology.json" worker-7 claude_config_dir)
[ -n "$L" ] || { note "INVALID: case 7 - no seat started (see $O/b-launch-7.log)"; exit 2; }
P=1; [ "$C" = "$LANE7" ] && [ "$R7" = "$LANE7" ] && P=0
verdict 7 "D*" "$P" "launch folder [$C], record [$R7]; want both exactly [$LANE7]"

if [ "$RED" -eq 0 ]; then note "RESULT PASS (all 8 cases)"; exit 0; fi
note "RESULT RED (see the case lines above; evidence in $O)"
exit 1

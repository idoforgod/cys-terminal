# A9421 step 9, trial only. $1 = pack, $2 = role: the very line of session-start.sh that asks claim-role, through the pack's own library (on Windows with timeout.exe in the way).
. "$1/hooks/_lib.sh"; cys_resolve_py; CYS_ROLE="$2"
CLAIM_OUT=$(cys_timeout_run 2 cys claim-role "$CYS_ROLE" 2>&1); CLAIM_RC=$?
echo "rc=$CLAIM_RC"; printf '%s\n' "$CLAIM_OUT" | tr -d '\r'

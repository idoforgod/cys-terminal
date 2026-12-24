#!/usr/bin/env bash
# F58-H9: with a GNU-shaped `stat` and a constitution token file present, guard.sh must still reach its verdict.
# GNU `stat -f %m FILE` treats %m as a file name: it prints a file-system block for FILE on stdout and exits 1, so the
# `|| stat -c %Y` answer is appended to that block and the arithmetic aborts the hook before it can deny anything.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; pack="$(cd "$here/../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/guard-mtime.XXXXXX")" || exit 1
trap 'rm -r "$tmp"' EXIT
mkdir -p "$tmp/pack/hooks" "$tmp/bin" "$tmp/home"
cp "$pack"/hooks/guard.sh "$tmp/pack/hooks/"
[ -f "$pack/hooks/_lib.sh" ] && cp "$pack/hooks/_lib.sh" "$tmp/pack/hooks/"
cat > "$tmp/bin/stat" <<'STUB'
#!/bin/sh
if [ "$1" = "-f" ]; then printf '  File: "%s"\n    ID: 0 Namelen: 255 Type: apfs\n' "$3"; exit 1; fi
if [ "$1" = "-c" ]; then echo 1700000000; exit 0; fi
exit 1
STUB
chmod +x "$tmp/bin/stat"
input='{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git push --force origin main"},"cwd":"/tmp"}'
run() {
  printf '%s' "$input" | env -i HOME="$tmp/home" TMPDIR="$tmp" PATH="$tmp/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
    CYS_PACK_DIR="$tmp/pack" CYS_ROLE=worker bash "$tmp/pack/hooks/guard.sh" >"$tmp/out" 2>"$tmp/err"
  rc=$?
}
denied() { [ "$rc" = 2 ] || grep -q '"deny"' "$tmp/out"; }
fail=0
run; if denied; then echo "PASS control: no token, the push is denied"; else echo "FAIL control: no token, rc=$rc"; fail=1; fi
: > "$tmp/pack/hooks/CONSTITUTION_EDIT_AUTHORIZED"
run; if denied; then echo "PASS token + GNU stat: the push is still denied"; else echo "FAIL token + GNU stat: not denied, rc=$rc: $(head -2 "$tmp/err")"; fail=1; fi
exit $fail

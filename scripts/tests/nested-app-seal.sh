#!/bin/bash
# Only modify a new scratch fixture. Never re-sign the distribution app.
set -euo pipefail
cd "$(dirname "$0")/../.."
d=$(mktemp -d "${TMPDIR:-/tmp}/nested-seal.XXXXXXXX")
outer="$d/Fixture.app"
inner="$outer/Contents/Helpers/Inner.app"
make_probe() {
  mkdir -p "$1/Contents/MacOS" "$1/Contents/Resources"
  cp /bin/echo "$1/Contents/MacOS/probe"
  printf '%s\n' '<?xml version="1.0"?><plist version="1.0"><dict>' \
    '<key>CFBundleExecutable</key><string>probe</string>' \
    "<key>CFBundleIdentifier</key><string>org.example.$2</string>" \
    '<key>CFBundlePackageType</key><string>APPL</string></dict></plist>' >"$1/Contents/Info.plist"
}
make_probe "$outer" outer
make_probe "$inner" inner
for binary in cys-app cysd cys; do cp /bin/echo "$outer/Contents/MacOS/$binary"; done
mkdir -p "$outer/Contents/Resources/runtime/python/bin"
touch "$outer/Contents/Resources/runtime/python/bin/python3" "$outer/Contents/Resources/pack.tar.gz" "$outer/Contents/Resources/pack-manifest.json"
byte="$inner/Contents/Resources/one"
printf A >"$byte"
for p in "$inner" "$outer"; do /usr/bin/codesign --force --sign - "$p"; done
/usr/bin/codesign --verify --deep --strict "$outer"
python3 -I -B scripts/atomic_bundle.py install "$outer" "$d/accepted.app"
printf B >"$byte"
/usr/bin/codesign --verify --strict "$outer"
if /usr/bin/codesign --verify --deep --strict "$outer"; then
  echo 'changed inner resource accepted' >&2
  exit 1
fi
bad=0
rc=0
python3 -I -B scripts/atomic_bundle.py install "$outer" "$d/refused.app" >"$d/rejection" 2>&1 || rc=$?
if [ "$rc" != 1 ] || [ -e "$d/refused.app" ] || ! grep -q "Inner.app" "$d/rejection"; then
  echo "nested mutation was not refused by atomic_bundle.py"; bad=1
fi
pin() {
  if grep -Fq -- "$2" "$1"; then echo "PASS $1 $2"
  else echo "MISSING $1 $2"; bad=1; fi
}
for which in SRC DEST; do
  pin scripts/installer-app/install-core.sh "/usr/bin/codesign --verify --deep --strict \"\$$which\""
done
pin scripts/atomic_bundle.py '["/usr/bin/codesign", "--verify", "--deep", "--strict", "--verbose", path]'
for pair in 'src/app_bundle.rs codesign_failure' 'src/bin/cys.rs diag_app_seal'; do
  set -- $pair
  if sed -n "/^fn $2(/,/^}/p" "$1" | grep -Fq '.args(["--verify", "--deep", "--strict", "--verbose"])'; then
    echo "PASS $2"
  else echo "MISSING $2"; bad=1; fi
done
exit "$bad"

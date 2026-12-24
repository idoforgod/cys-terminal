# Embedded in the macOS updater. All three paths are siblings on one volume.
# Refuse a collision even on platforms where mv -n returns success on a skip.
move_once() {
    [ ! -e "$2" ] && [ ! -L "$2" ] && /bin/mv -n "$1" "$2" && [ ! -e "$1" ]
}
move_once "$dest" "$parked" || exit 71
if ! seat "$next" "$dest"; then
    move_once "$parked" "$dest" || exit 73
    exit 72
fi
if ! check "$dest"; then
    move_once "$dest" "$next" && move_once "$parked" "$dest" || exit 73
    exit 74
fi

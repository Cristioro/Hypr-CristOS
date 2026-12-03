#!/bin/bash
if command -v emerge >/dev/null 2>&1; then
    updates=$("$HOME/.config/hypr/scripts/system-update.sh" count) || exit 0
    [ "$updates" -eq 0 ] || printf ' (%s)\n' "$updates"
    exit 0
fi

format() {
    if [ "$1" -eq 0 ]; then
        echo '-'
    else
        echo "$1"
    fi
}

if ! updates_arch="$(checkupdates | wc -l)"; then
    updates_arch=0
fi

if ! updates_aur="$(yay -Qum 2>/dev/null | wc -l)"; then
    updates_aur=0
fi

updates="$((updates_arch + updates_aur))"

if [ "$updates" -gt 0 ]; then
    echo " ($(format $updates_arch)/$(format $updates_aur))"
else
    echo
fi

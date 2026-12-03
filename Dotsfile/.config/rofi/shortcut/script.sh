#!/usr/bin/env bash
# La lista usa la misma guía que el centro de control.
config="$HOME/.config"
awk -F '|' '
    /^## / { section = substr($0, 4); next }
    /^\| `/ {
        shortcut = $2
        description = $3
        gsub(/`/, "", shortcut)
        sub(/^ +/, "", shortcut)
        sub(/ +$/, "", shortcut)
        sub(/^ +/, "", description)
        sub(/ +$/, "", description)
        printf "%s  ·  %s  ·  %s\n", section, shortcut, description
    }
' "$config/hypr/KEYBINDINGS-CristOS.md" |
    rofi -dmenu -i -p "Atajos" -theme "$config/rofi/shortcut/style.rasi" >/dev/null

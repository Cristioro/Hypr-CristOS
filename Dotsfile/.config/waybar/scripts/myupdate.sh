#!/bin/bash

if command -v emerge >/dev/null 2>&1; then
    count=$("$HOME/.config/hypr/scripts/system-update.sh" count) || count=0
    icon=""
    [ "$count" -eq 0 ] || icon="📦"
    jq -cn --arg icon "$icon" --arg n "$count" '{text:$icon,tooltip:("Actualizaciones: "+$n)}'
    exit
fi

pkgmgr="pacman"
hash paru 2>/dev/null && pkgmgr="paru"
hash yay 2>/dev/null && pkgmgr="yay"

IFS=$'\n'$'\r'

updatesli=($($pkgmgr -Qu))
text=${#updatesli[@]}
icon=""
[ $text -eq 0 ] && icon="" || icon="📦"

for i in "${updatesli[@]}"
do
  tooltip+="$i\n"
done

cat << EOF
{ "text":"$icon", "tooltip":"UPDATES:  $text"}  
EOF

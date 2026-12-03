#!/usr/bin/env bash
set -eu

runtime="${XDG_RUNTIME_DIR:?}/cristos-game-mode.${HYPRLAND_INSTANCE_SIGNATURE:?}"
exec 9>"$runtime.lock"
flock -n 9 || exit 0

if [ -f "$runtime" ]; then
    reply=$(hyprctl reload config-only)
    [ "$reply" = ok ] || exit 1
    rm -- "$runtime"
else
    reply=$(hyprctl repl 'hl.config({ animations = { enabled = false }, decoration = { blur = { enabled = false } } })')
    [ "$reply" = ok ] || exit 1
    : >"$runtime"
fi

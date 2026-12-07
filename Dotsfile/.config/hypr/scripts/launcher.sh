#!/usr/bin/env bash
# Alterna el lanzador de CristOS desde Hyprland y Waybar.
set -u

launcher=${CRISTOS_LAUNCHER_BIN:-$HOME/.local/bin/cristos-launcher-rust}
if [ -x "$launcher" ]; then
    exec "$launcher"
elif command -v rofi >/dev/null 2>&1; then
    exec rofi -show drun
fi
exec fuzzel

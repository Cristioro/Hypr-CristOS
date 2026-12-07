#!/usr/bin/env bash
set -u

picker=${CRISTOS_WALLPAPER_BIN:-$HOME/.local/bin/cristos-wallpaper-rust}
if [[ -x $picker ]]; then
    exec "$picker"
fi
notify-send -a "Fondos de pantalla" -u critical "No se pudo abrir el selector" \
    "El selector de CristOS no está instalado." 2>/dev/null || true
exit 1

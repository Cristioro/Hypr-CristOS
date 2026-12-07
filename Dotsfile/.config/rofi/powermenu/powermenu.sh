#!/usr/bin/env bash
# Entrada compartida por Super+Esc, Super+M y la barra.
set -u

power_menu=${CRISTOS_POWER_BIN:-$HOME/.local/bin/cristos-power-rust}
if [ -x "$power_menu" ]; then
    exec "$power_menu"
fi

notify-send -a "Energía" -u critical "No se pudo abrir el menú" \
    "El menú de energía de CristOS no está instalado." 2>/dev/null || true
exit 1

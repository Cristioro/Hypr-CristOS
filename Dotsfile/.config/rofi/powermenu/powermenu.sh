#!/usr/bin/env bash
# Entrada compartida por Super+Esc, Super+M y la barra.
set -u

if command -v quickshell >/dev/null 2>&1; then
    if quickshell ipc -c cristos-power call power close >/dev/null 2>&1; then
        exit 0
    fi
    exec quickshell -n -c cristos-power
fi

# El menú antiguo no confirma las acciones críticas; no ejecutarlo a ciegas.
notify-send -a "Energía" -u critical "No se pudo abrir el menú" "Quickshell no está disponible." 2>/dev/null || true
exit 1

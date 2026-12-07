#!/usr/bin/env bash
# Acciones del menú; recibe únicamente identificadores internos conocidos.
set -u

notify_failure() {
    notify-send -a "Energía" -u critical "No se pudo completar la acción" "$1" 2>/dev/null || true
}

case "${1:-}" in
    lock)
        if ! pgrep -x hyprlock >/dev/null; then
            hyprlock || notify_failure "No se pudo bloquear la pantalla."
        fi
        ;;
    suspend)
        # Conserva el comportamiento anterior del menú.
        mpc -q pause 2>/dev/null || true
        amixer set Master mute >/dev/null 2>&1 || true
        systemctl suspend || notify_failure "No se pudo suspender el equipo."
        ;;
    hibernate)
        systemctl hibernate || notify_failure "No se pudo hibernar el equipo."
        ;;
    logout)
        hyprshutdown -t 'Cerrando sesión...' --post-cmd "hyprctl dispatch 'hl.dsp.exit()'" \
            || notify_failure "No se pudo cerrar la sesión."
        ;;
    reboot)
        hyprshutdown -t 'Reiniciando...' --post-cmd 'reboot' \
            || notify_failure "No se pudo reiniciar el equipo."
        ;;
    shutdown)
        hyprshutdown -t 'Apagando...' --post-cmd 'shutdown -P 0' \
            || notify_failure "No se pudo apagar el equipo."
        ;;
    *)
        exit 2
        ;;
esac

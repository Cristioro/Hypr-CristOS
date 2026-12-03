#!/usr/bin/env bash
# Control único de la luz nocturna para los dos paneles de CristOS.
set -u

state() {
    local identity
    identity="$(hyprctl hyprsunset identity get 2>/dev/null)" || return 1
    case "$identity" in
        true) printf 'off\n' ;;
        false) printf 'on\n' ;;
        *) return 1 ;;
    esac
}

fail() {
    notify-send -a "Luz nocturna" -u critical "No se pudo cambiar la luz nocturna" "$1" 2>/dev/null || true
    printf '%s\n' "$1" >&2
    exit 1
}

case "${1:-status}" in
    status)
        # Si no hay instancia en esta sesión, no hay filtro gestionado por ella.
        state || printf 'off\n'
        ;;
    toggle)
        runtime="${XDG_RUNTIME_DIR:-/tmp}"
        signature="${HYPRLAND_INSTANCE_SIGNATURE:-default}"
        exec 9>"$runtime/cristos-nightlight-$signature.lock"
        flock -n 9 || exit 0

        current="$(state)" || current=""
        if [ -z "$current" ]; then
            command -v hyprsunset >/dev/null 2>&1 || fail "hyprsunset no está instalado."
            # Se inicia neutro para no cambiar la pantalla antes de la acción.
            setsid -f hyprsunset --identity >/dev/null 2>&1 9>&- \
                || fail "No se pudo iniciar hyprsunset."
            for _ in {1..30}; do
                current="$(state)" && break
                sleep 0.1
            done
            [ -n "$current" ] || fail "hyprsunset no respondió en esta sesión."
        fi

        if [ "$current" = "on" ]; then
            reply="$(hyprctl hyprsunset identity 2>/dev/null)" || fail "No se pudo desactivar el filtro."
            expected=off
            message="Desactivada"
        else
            reply="$(hyprctl hyprsunset temperature 4000 2>/dev/null)" || fail "No se pudo activar el filtro."
            expected=on
            message="Activada (4000 K)"
        fi
        [ "$reply" = "ok" ] && [ "$(state)" = "$expected" ] \
            || fail "El filtro no confirmó el cambio."
        notify-send -a "Luz nocturna" "$message" 2>/dev/null || true
        ;;
    *)
        printf 'uso: %s [status|toggle]\n' "$0" >&2
        exit 2
        ;;
esac

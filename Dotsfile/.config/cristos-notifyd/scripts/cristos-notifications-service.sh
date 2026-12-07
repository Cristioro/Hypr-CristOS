#!/usr/bin/env bash
# El servidor es residente. Si no logra arrancar, Mako queda de respaldo.
set -u

binary=${CRISTOS_NOTIFYD_BIN:-$HOME/.local/bin/cristos-notifyd}
standard=org.freedesktop.Notifications
private=org.cristos.Notifications

owner_pid() {
    gdbus call --session --dest org.freedesktop.DBus \
        --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.GetConnectionUnixProcessID \
        "$1" 2>/dev/null |
        sed -n 's/.*uint32 \([0-9]\+\).*/\1/p'
}

start_fallback() {
    if [ -z "$(owner_pid "$standard")" ] && command -v mako >/dev/null 2>&1; then
        # Fuera del cgroup del servicio averiado; systemd no debe matarlo
        # cuando marque cristos-notifications.service como fallido.
        systemd-run --user --collect --unit="cristos-mako-fallback-$$" \
            --setenv="DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-unix:path=${XDG_RUNTIME_DIR:-/run/user/$UID}/bus}" \
            -- "$(command -v mako)" >/dev/null 2>&1 || return 1
    fi
}

owner=$(owner_pid "$standard")
if [ -n "$owner" ]; then
    comm=$(ps -p "$owner" -o comm= 2>/dev/null | tr -d ' ')
    printf 'El servidor de notificaciones ya pertenece a %s (PID %s); no se modifica.\n' "$comm" "$owner" >&2
    exit 1
fi

"$binary" &
child=$!
trap 'kill "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; exit 0' TERM INT

ready=0
for _ in {1..50}; do
    if [ "$(owner_pid "$standard")" = "$child" ] &&
       [ "$(owner_pid "$private")" = "$child" ]; then
        ready=1
        break
    fi
    kill -0 "$child" 2>/dev/null || break
    sleep 0.1
done
if [ "$ready" -ne 1 ]; then
    printf 'CristOS no pudo registrar el servidor de notificaciones; restaurando Mako.\n' >&2
    kill "$child" 2>/dev/null || true
    wait "$child" 2>/dev/null || true
    start_fallback
    exit 1
fi

wait "$child"
rc=$?
printf 'El servidor CristOS terminó (código %s); restaurando Mako.\n' "$rc" >&2
start_fallback
exit 1

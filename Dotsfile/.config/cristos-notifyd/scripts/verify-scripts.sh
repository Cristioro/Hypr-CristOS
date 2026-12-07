#!/usr/bin/env bash
# Verifica el puente de Waybar/ajustes contra un estado temporal y un servicio
# headless en un bus privado. No toca el servidor real.
set -euo pipefail

work=$(cd "$(dirname "$0")/.." && pwd -P)
notifications=$work/scripts/notifications.sh
wrapper=$work/scripts/cristos-notifications-service.sh
binary=${CRISTOS_NOTIFYD_BIN:-$work/target/release/cristos-notifyd}
service=org.freedesktop.Notifications
object=/org/freedesktop/Notifications

if [[ "${1:-}" == --inside ]]; then
    root=$2
    export CRISTOS_STATE_DIR=$root/state
    export XDG_STATE_HOME=$root/xdg
    mkdir -p "$CRISTOS_STATE_DIR" "$XDG_STATE_HOME"
    status_file=$CRISTOS_STATE_DIR/status.json

    fail() {
        printf '%s\n' "$1" >&2
        exit 1
    }

    owner_pid() {
        gdbus call --session --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus \
            --method org.freedesktop.DBus.GetConnectionUnixProcessID \
            "$service" 2>/dev/null |
            sed -n 's/.*uint32 \([0-9]\+\).*/\1/p'
    }

    wait_count() {
        for _ in {1..50}; do
            if [[ $("$notifications" json | jq -r '.count') == "$1" ]]; then return 0; fi
            sleep 0.1
        done
        return 1
    }

    wait_dnd() {
        for _ in {1..50}; do
            if [[ $("$notifications" json | jq -r '.dnd') == "$1" ]]; then return 0; fi
            sleep 0.1
        done
        return 1
    }

    rm -f "$status_file"
    [[ $("$notifications" status) == off ]] || fail "status sin archivo no es off."
    [[ $("$notifications" json) == '{"dnd":false,"count":0,"unread":0}' ]] ||
        fail "json sin archivo no es el inactivo."
    idle=$("$notifications" waybar)
    [[ $(jq -r '.text' <<<"$idle") == "󰂚" ]] || fail "waybar sin archivo no usa el icono inactivo."
    [[ $(jq -r '.class' <<<"$idle") == idle ]] || fail "waybar sin archivo no usa la clase idle."
    [[ $(jq -r '.tooltip' <<<"$idle") == "0 notificaciones · clic para ver" ]] ||
        fail "waybar sin archivo no muestra el tooltip inactivo."

    printf '{"dnd":true,"count":3,"unread":2}\n' >"$status_file"
    [[ $("$notifications" status) == on ]] || fail "status no lee dnd=true."
    dnd=$("$notifications" waybar)
    [[ $(jq -r '.text' <<<"$dnd") == "󰂛" ]] || fail "waybar no usa el icono de DND."
    [[ $(jq -r '.class' <<<"$dnd") == dnd ]] || fail "waybar no usa la clase dnd."
    jq -e '.tooltip | contains("No molestar activado") and contains("3 notificaciones")' \
        <<<"$dnd" >/dev/null || fail "waybar no describe el DND y el contador."

    [[ $(CRISTOS_NOTIFICATIONS_DRY_RUN=1 "$notifications" controls) == controls ]] ||
        fail "controls en seco no imprime controls."
    [[ $(CRISTOS_NOTIFICATIONS_DRY_RUN=1 "$notifications" notifications) == notifications ]] ||
        fail "notifications en seco no imprime notifications."

    rm -f "$status_file"
    CRISTOS_HEADLESS=1 "$binary" >"$root/service.log" 2>&1 &
    daemon=$!
    trap 'kill "$daemon" 2>/dev/null || true' EXIT
    for _ in {1..50}; do
        if [[ -n $(owner_pid) ]]; then break; fi
        sleep 0.1
    done
    [[ -n $(owner_pid) ]] || fail "El servicio headless no arrancó."

    timeout 5 notify-send --app-name='CristOS prueba' 'Uno' 'Cuerpo' ||
        fail "notify-send no pudo entregar el aviso."
    wait_count 1 || fail "El aviso no llegó a status.json."

    "$notifications" toggle >/dev/null || fail "toggle no invocó al servicio."
    wait_dnd true || fail "toggle no persistió dnd=true."

    "$notifications" clear >/dev/null || fail "clear no invocó al servicio."
    wait_count 0 || fail "clear no vació el historial."
    [[ $("$notifications" json | jq -r '.dnd') == true ]] ||
        fail "clear perdió el estado de DND."

    printf 'Guiones: estado inactivo, Waybar, DND, limpieza y modo seco.\n'
    exit 0
fi

[[ -x $notifications ]] || { printf 'Falta %s\n' "$notifications" >&2; exit 1; }
[[ -x $wrapper ]] || { printf 'Falta %s\n' "$wrapper" >&2; exit 1; }
[[ -x $binary ]] || { printf 'Falta %s\n' "$binary" >&2; exit 1; }
command -v jq >/dev/null || { printf 'Falta jq\n' >&2; exit 1; }
command -v shellcheck >/dev/null || { printf 'Falta shellcheck\n' >&2; exit 1; }
shellcheck -x "$notifications" "$wrapper"

root=$(mktemp -d /tmp/opencode/cristos-notifyd.scripts.XXXXXX)
cat > "$root/bus.conf" <<EOF
<busconfig>
  <type>session</type>
  <listen>unix:path=$root/bus</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF

CRISTOS_NOTIFYD_BIN="$binary" dbus-run-session --config-file="$root/bus.conf" \
    -- bash "$0" --inside "$root"
printf 'OK: guiones\n'

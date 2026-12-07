#!/usr/bin/env bash
# Integración D-Bus en un bus privado: no toca la sesión real.
set -euo pipefail

work=$(cd "$(dirname "$0")/.." && pwd -P)
binary=${1:-$work/target/release/cristos-notifyd}
service=org.freedesktop.Notifications
object=/org/freedesktop/Notifications
private=org.cristos.Notifications
private_path=/org/cristos/Notifications

live_owner() {
    busctl --user status "$service" 2>/dev/null | sed -n 's/^PID=//p'
}

if [[ "${1:-}" != --inside ]]; then
    test -x "$binary"
    real_owner=$(live_owner)
    test -n "$real_owner"
    root=$(mktemp -d /tmp/opencode/cristos-notifyd.dbus.XXXXXX)
    mkdir -p "$root/state"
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
    CRISTOS_STATE_DIR="$root/state" dbus-run-session --config-file="$root/bus.conf" \
        -- bash "$0" --inside "$binary" "$root"
    test "$real_owner" = "$(live_owner)"
    printf 'Servidor real sin cambios (PID %s). Registro: %s\n' "$real_owner" "$root"
    exit 0
fi

binary=$2
root=$3
state=$root/state
log=$root/service.log
monitor=$root/monitor.log
snapshot_file=$root/snapshot.json

snapshot() {
    gdbus call --session --dest "$private" --object-path "$private_path" \
        --method "$private.Snapshot" "${1:-0}" |
        python3 -c 'import ast, sys; print(ast.literal_eval(sys.stdin.read().strip())[0])'
}

status_json() {
    cat "$state/status.json"
}

start_service() {
    CRISTOS_HEADLESS=1 "$binary" > "$log" 2>&1 &
    pilot=$!
    for _ in {1..50}; do
        if gdbus call --session --dest "$service" --object-path "$object" \
            --method "$service.GetServerInformation" >/dev/null 2>&1; then
            return
        fi
        if ! kill -0 "$pilot" 2>/dev/null; then
            cat "$log"
            exit 1
        fi
        sleep 0.1
    done
    cat "$log"
    printf 'El servicio no respondió en 5 s.\n' >&2
    exit 1
}

stop_service() {
    kill "$pilot" 2>/dev/null || true
    wait "$pilot" 2>/dev/null || true
}

pilot=
monitor_pid=
cleanup() {
    [[ -n "$monitor_pid" ]] && kill "$monitor_pid" 2>/dev/null || true
    [[ -n "$pilot" ]] && stop_service
}
trap cleanup EXIT

start_service
owner=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.GetConnectionUnixProcessID "$service" |
    python3 -c 'import re, sys; print(int(re.search(r"uint32\s+(\d+)", sys.stdin.read()).group(1)))')
test "$owner" = "$pilot"
info=$(gdbus call --session --dest "$service" --object-path "$object" \
    --method "$service.GetServerInformation")
[[ "$info" == *CristOS* ]]
caps=$(gdbus call --session --dest "$service" --object-path "$object" \
    --method "$service.GetCapabilities")
[[ "$caps" == *body* && "$caps" == *actions* ]]
printf 'Servidor aislado propio: %s\n' "$info"

gdbus monitor --session --dest "$service" --object-path "$object" > "$monitor" 2>&1 &
monitor_pid=$!

id=$(notify-send --print-id --expire-time=60000 --app-name='CristOS prueba' \
    "Título de prueba" "Cuerpo con acentos: ñandú")
[[ "$id" =~ ^[1-9][0-9]*$ ]]
snapshot 5000 > "$snapshot_file"
jq -e --argjson id "$id" '.dnd == false and any(.entries[]; .id == $id and .title == "Título de prueba" and .body == "Cuerpo con acentos: ñandú" and .live == true)' "$snapshot_file" >/dev/null
test -s "$state/state.json"
jq -e '.entries | length >= 1' "$state/state.json" >/dev/null
printf 'Aviso #%s recibido e incluido en Snapshot y state.json.\n' "$id"

action_id=$(notify-send --print-id --expire-time=60000 -A 'next=Siguiente' \
    --app-name='CristOS prueba' "Con acción" "Pulsa siguiente")
[[ "$action_id" =~ ^[1-9][0-9]*$ ]]
invoked=$(gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.Action" "$action_id" next)
[[ "$invoked" == "(true,)" ]]
sleep 0.2
grep -q 'ActionInvoked' "$monitor"
snapshot 5000 > "$snapshot_file"
jq -e --argjson id "$action_id" 'any(.entries[]; .id == $id and .live == false)' "$snapshot_file" >/dev/null
printf 'Acción invocada, señal ActionInvoked emitida y aviso cerrado.\n'

close_id=$(notify-send --print-id --expire-time=60000 --app-name='CristOS prueba' \
    "Para cerrar" "Se cierra por D-Bus")
gdbus call --session --dest "$service" --object-path "$object" \
    --method "$service.CloseNotification" "$close_id" >/dev/null
sleep 0.2
grep -q "NotificationClosed" "$monitor"
snapshot 5000 > "$snapshot_file"
jq -e --argjson id "$close_id" 'any(.entries[]; .id == $id and .live == false)' "$snapshot_file" >/dev/null
printf 'CloseNotification emitió el cierre y conservó la entrada.\n'

before_count=$(jq '.entries | length' "$snapshot_file")
stop_service
start_service
snapshot 5000 > "$snapshot_file"
after_count=$(jq '.entries | length' "$snapshot_file")
test "$after_count" -ge "$before_count"
jq -e 'all(.entries[]; .live == false)' "$snapshot_file" >/dev/null
printf 'Reinicio conservó %s entradas, todas sin acciones vivas.\n' "$after_count"

dismiss_id=$(notify-send --print-id --expire-time=60000 --app-name='CristOS prueba' \
    "Para descartar" "Se descarta desde el panel")
gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.Dismiss" "$dismiss_id" >/dev/null
snapshot 5000 > "$snapshot_file"
jq -e --argjson id "$dismiss_id" 'all(.entries[]; .id != $id)' "$snapshot_file" >/dev/null

gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.Clear" >/dev/null
snapshot 5000 > "$snapshot_file"
jq -e '.entries == []' "$snapshot_file" >/dev/null
jq -e '.count == 0' "$state/status.json" >/dev/null

gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.ToggleDnd" >/dev/null
jq -e '.dnd == true' "$state/status.json" >/dev/null
printf 'Dismiss, Clear y ToggleDnd actualizaron estado y status.json.\n'

if [[ -s "$log" ]]; then cat "$log"; fi
printf 'OK: D-Bus aislado\n'

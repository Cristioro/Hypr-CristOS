#!/usr/bin/env bash
# Verifica el relevo del nombre y la negativa a robar un dueño existente.
set -euo pipefail

work=$(cd "$(dirname "$0")/.." && pwd -P)
wrapper=$work/scripts/cristos-notifications-service.sh
binary=${CRISTOS_NOTIFYD_BIN:-$work/target/release/cristos-notifyd}
service=org.freedesktop.Notifications
object=/org/freedesktop/Notifications

if [[ "${1:-}" == --inside ]]; then
    root=$2
    export CRISTOS_NOTIFYD_BIN=$binary
    export CRISTOS_STATE_DIR=$root/state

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

    python3 - <<'PY' >"$root/holder.log" 2>&1 &
import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

connection = Gio.bus_get_sync(Gio.BusType.SESSION, None)
connection.call_sync(
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
    "RequestName",
    GLib.Variant("(su)", ("org.freedesktop.Notifications", 4)),
    None,
    Gio.DBusCallFlags.NONE,
    -1,
    None,
)
print("ready", flush=True)
GLib.MainLoop().run()
PY
    holder=$!
    trap 'kill "$holder" 2>/dev/null || true' EXIT
    for _ in {1..50}; do
        if [[ -n $(owner_pid) ]]; then break; fi
        sleep 0.1
    done
    [[ -n $(owner_pid) ]] || fail "El dueño de prueba no ocupó el nombre."
    holder_pid=$(owner_pid)

    if "$wrapper" >"$root/refuse.log" 2>&1; then
        fail "El envoltorio no se negó a robar el nombre ocupado."
    fi
    [[ $(owner_pid) == "$holder_pid" ]] || fail "El envoltorio cambió el dueño ocupado."
    kill "$holder" 2>/dev/null || true
    wait "$holder" 2>/dev/null || true
    holder=

    for _ in {1..50}; do
        if [[ -z $(owner_pid) ]]; then break; fi
        sleep 0.1
    done
    [[ -z $(owner_pid) ]] || fail "El nombre no quedó libre tras el dueño de prueba."

    CRISTOS_HEADLESS=1 "$wrapper" >"$root/wrapper.log" 2>&1 &
    wrapper_pid=$!
    trap 'kill "$wrapper_pid" 2>/dev/null || true; kill "$holder" 2>/dev/null || true' EXIT
    for _ in {1..50}; do
        if [[ -n $(owner_pid) ]]; then break; fi
        sleep 0.1
    done
    [[ -n $(owner_pid) ]] || fail "El envoltorio no arrancó el servicio."
    owner=$(owner_pid)
    comm=$(ps -p "$owner" -o comm= 2>/dev/null | tr -d ' ')
    [[ $comm == cristos-notifyd ]] || fail "El dueño no es cristos-notifyd (es $comm)."

    kill -TERM "$wrapper_pid"
    wait "$wrapper_pid" 2>/dev/null || true
    for _ in {1..50}; do
        if [[ -z $(owner_pid) ]]; then break; fi
        sleep 0.1
    done
    [[ -z $(owner_pid) ]] || fail "El nombre siguió ocupado tras TERM."

    printf 'Envoltorio: rechazo de un dueño ocupado y relevo limpio con TERM.\n'
    exit 0
fi

[[ -x $wrapper ]] || { printf 'Falta %s\n' "$wrapper" >&2; exit 1; }
[[ -x $binary ]] || { printf 'Falta %s\n' "$binary" >&2; exit 1; }

root=$(mktemp -d /tmp/opencode/cristos-notifyd.wrapper.XXXXXX)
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
printf 'OK: envoltorio\n'

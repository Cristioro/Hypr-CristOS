#!/usr/bin/env bash
# Verificación visual en un bus privado. La burbuja sí se dibuja en la sesión,
# pero el servidor de notificaciones real no se toca.
set -euo pipefail

work=$(cd "$(dirname "$0")/.." && pwd -P)
binary=${1:-$work/target/release/cristos-notifyd}
service=org.freedesktop.Notifications
object=/org/freedesktop/Notifications
private=org.cristos.Notifications
private_path=/org/cristos/Notifications
namespace=cristos-toasts

layer() {
    hyprctl layers -j | jq -ec \
        "[.[] | .levels | .[][] | select(.namespace == \"$namespace\")] | select(length == 1) | .[0]"
}

live_owner() {
    busctl --user status "$service" 2>/dev/null | sed -n 's/^PID=//p'
}

if [[ "${1:-}" != --inside ]]; then
    test -x "$binary"
    if layer >/dev/null; then
        printf 'Ya hay una burbuja de este servicio en pantalla.\n' >&2
        exit 1
    fi
    real_owner=$(live_owner)
    test -n "$real_owner"
    root=$(mktemp -d /tmp/opencode/cristos-notifyd.toast.XXXXXX)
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
    if layer >/dev/null; then
        printf 'La burbuja de prueba quedó abierta.\n' >&2
        exit 1
    fi
    printf 'Servidor real sin cambios (PID %s). Captura: %s\n' "$real_owner" "$root"
    exit 0
fi

binary=$2
root=$3
state=$root/state
log=$root/service.log

snapshot() {
    gdbus call --session --dest "$private" --object-path "$private_path" \
        --method "$private.Snapshot" "${1:-0}" |
        python3 -c 'import ast, sys; print(ast.literal_eval(sys.stdin.read().strip())[0])'
}

notify_custom() { # title body timeout-ms [actions]
    gdbus call --session --dest "$service" --object-path "$object" \
        --method "$service.Notify" "CristOS prueba" 0 "" "$1" "$2" "${4:-[]}" "{}" "$3" |
        python3 -c 'import re, sys; print(int(re.search(r"uint32\s+(\d+)", sys.stdin.read()).group(1)))'
}

wait_layer() {
    for _ in {1..50}; do
        if layer >/dev/null 2>&1; then return 0; fi
        sleep 0.1
    done
    return 1
}

wait_gone() {
    for _ in {1..50}; do
        if ! layer >/dev/null 2>&1; then return 0; fi
        sleep 0.1
    done
    return 1
}

move_cursor() {
    hyprctl eval "hl.dispatch(hl.dsp.cursor.move({ x = $1, y = $2 }))" >/dev/null
}

GTK_A11Y=none "$binary" > "$log" 2>&1 &
pilot=$!
cleanup() {
    kill "$pilot" 2>/dev/null || true
    wait "$pilot" 2>/dev/null || true
}
trap cleanup EXIT

for _ in {1..50}; do
    if gdbus call --session --dest "$service" --object-path "$object" \
        --method "$service.GetServerInformation" >/dev/null 2>&1; then
        break
    fi
    if ! kill -0 "$pilot" 2>/dev/null; then cat "$log"; exit 1; fi
    sleep 0.1
done

brightness() {
    python3 - "$1" <<'PY'
import sys
from PIL import Image

image = Image.open(sys.argv[1]).convert("RGB")
width, height = image.size
samples = []
for x in range(width // 8, width * 7 // 8, max(1, width // 24)):
    for y in range(height // 5, height * 4 // 5, max(1, height // 12)):
        samples.append(image.getpixel((x, y)))
mean = sum(sum(pixel) for pixel in samples) / len(samples) / 3
peak = max(max(pixel) for pixel in samples)
assert mean < 120, f"fondo demasiado claro: {mean:.1f}"
assert peak > 140, f"sin texto visible: {peak}"
print(f"media={mean:.1f} max={peak}")
PY
}

# 1. Aviso normal: capa de 390 px, fondo oscuro y texto claro.
id=$(notify-send --print-id --expire-time=60000 --app-name='CristOS prueba' \
    "Título de prueba" "Cuerpo con acentos: ñandú")
wait_layer
placement=$(layer)
geometry=$(jq -r '"\(.x),\(.y) \(.w)x\(.h)"' <<< "$placement")
width=$(jq -r '.w' <<< "$placement")
test "$width" = 390
sleep 0.5
grim -g "$geometry" "$root/aviso.png"
printf 'Aviso #%s en capa %s; %s\n' "$id" "$geometry" "$(brightness "$root/aviso.png")"
plain_height=$(jq -r '.h' <<< "$placement")

gdbus call --session --dest "$service" --object-path "$object" \
    --method "$service.CloseNotification" "$id" >/dev/null
wait_gone
snapshot 0 | jq -e --argjson id "$id" \
    'any(.entries[]; .id == $id and .live == false)' >/dev/null
printf 'CloseNotification retiró la burbuja y conservó la entrada.\n'

# 2. Caducidad corta.
id=$(notify_custom "Caduca" "Debe irse solo" 800)
wait_layer
wait_gone
snapshot 0 | jq -e --argjson id "$id" \
    'any(.entries[]; .id == $id and .live == false)' >/dev/null
printf 'Caducidad de 800 ms retiró la burbuja y cerró el aviso.\n'

# 3. Persistente: no caduca solo.
id=$(notify_custom "Persistente" "No debe irse solo" 0)
wait_layer
sleep 1.5
layer >/dev/null
snapshot 0 | jq -e --argjson id "$id" \
    'any(.entries[]; .id == $id and .live == true)' >/dev/null
printf 'expire_timeout=0 sigue visible tras 1,5 s.\n'
gdbus call --session --dest "$service" --object-path "$object" \
    --method "$service.CloseNotification" "$id" >/dev/null
wait_gone

# 4. Pausa al pasar el ratón.
cursor=$(hyprctl cursorpos | tr -d ' ')
id=$(notify_custom "Con ratón encima" "La pausa debe mantenerlo" 1200)
wait_layer
placement=$(layer)
x=$(jq -r '.x' <<< "$placement")
y=$(jq -r '.y' <<< "$placement")
w=$(jq -r '.w' <<< "$placement")
h=$(jq -r '.h' <<< "$placement")
move_cursor "$((x + w / 2))" "$((y + h / 2))"
sleep 2.2
if ! layer >/dev/null; then
    printf 'La burbuja caducó con el ratón encima.\n' >&2
    exit 1
fi
move_cursor "${cursor%,*}" "${cursor#*,}"
wait_gone
printf 'El ratón encima pausó la caducidad y al salir se cerró.\n'

# 5. DND: no dibuja, pero guarda el aviso.
notify_custom "Antes de silenciar" "La burbuja se debe retirar" 0 >/dev/null
wait_layer
gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.ToggleDnd" >/dev/null
wait_gone || { printf 'DND dejó visible la burbuja anterior.\n' >&2; exit 1; }
id=$(notify_custom "Silenciado" "DND activo" 60000)
sleep 0.6
if layer >/dev/null; then
    printf 'DND mostró una burbuja.\n' >&2
    exit 1
fi
snapshot 0 | jq -e --argjson id "$id" \
    'any(.entries[]; .id == $id and .title == "Silenciado")' >/dev/null
jq -e '.dnd == true' "$state/status.json" >/dev/null
gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.ToggleDnd" >/dev/null
printf 'DND silenció la burbuja y mantuvo el aviso en el historial.\n'

# 6. Al abrir el historial se retira la burbuja existente.
notify_custom "Antes del historial" "La burbuja se debe retirar" 0 >/dev/null
wait_layer
snapshot 3000 >/dev/null
wait_gone || { printf 'La lectura dejó visible la burbuja anterior.\n' >&2; exit 1; }
snapshot 0 >/dev/null
printf 'Abrir el historial retiró la burbuja existente.\n'

# 7. Acciones: la fila ocupa altura y la acción se invoca.
id=$(notify_custom "Con acción" "Pulsa siguiente" 60000 "['next', 'Siguiente']")
wait_layer
placement=$(layer)
with_actions_height=$(jq -r '.h' <<< "$placement")
geometry=$(jq -r '"\(.x),\(.y) \(.w)x\(.h)"' <<< "$placement")
grim -g "$geometry" "$root/accion.png"
if (( with_actions_height <= plain_height + 10 )); then
    printf 'La fila de acciones no se dibujó (%s vs %s).\n' \
        "$with_actions_height" "$plain_height" >&2
    exit 1
fi
invoked=$(gdbus call --session --dest "$private" --object-path "$private_path" \
    --method "$private.Action" "$id" next)
[[ "$invoked" == "(true,)" ]]
wait_gone
snapshot 0 | jq -e --argjson id "$id" \
    'any(.entries[]; .id == $id and .live == false)' >/dev/null
printf 'Acción visible (%s px) e invocada desde el servicio.\n' "$with_actions_height"

if [[ -s "$log" ]]; then cat "$log"; fi
printf 'OK: burbuja aislada\n'

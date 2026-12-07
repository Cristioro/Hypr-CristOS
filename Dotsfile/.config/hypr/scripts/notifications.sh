#!/usr/bin/env bash
# Puente común para la barra, los ajustes y el centro de control.
set -u

state_home=${XDG_STATE_HOME:-$HOME/.local/state}
[[ $state_home = /* ]] || state_home=$HOME/.local/state
state_dir=${CRISTOS_STATE_DIR:-$state_home/cristos-notifications}
status_file=$state_dir/status.json
private=org.cristos.Notifications
private_path=/org/cristos/Notifications
panel_bin=${CRISTOS_CC_BIN:-$HOME/.local/bin/cristos-cc-rust}

open_panel() {
    local tab=$1
    if [ "${CRISTOS_NOTIFICATIONS_DRY_RUN:-0}" = 1 ]; then
        printf '%s\n' "$tab"
        return 0
    fi
    if [ ! -x "$panel_bin" ]; then
        printf 'No se encontró el centro de control en %s.\n' "$panel_bin" >&2
        return 1
    fi
    setsid --fork "$panel_bin" --tab "$tab" >/dev/null 2>&1
}

status_json() {
    local status
    status=$(jq -ce '
        select((.dnd | type) == "boolean" and
               (.count | type) == "number" and (.unread | type) == "number")
        | {dnd, count, unread}
    ' "$status_file" 2>/dev/null) || status='{"dnd":false,"count":0,"unread":0}'
    printf '%s\n' "$status"
}

call_private() {
    gdbus call --session --dest "$private" --object-path "$private_path" \
        --method "$private.$1" "${@:2}" >/dev/null
}

case "${1:-status}" in
    status)
        if [ "$(status_json | jq -r '.dnd')" = true ]; then
            printf 'on\n'
        else
            printf 'off\n'
        fi
        ;;
    toggle)
        call_private ToggleDnd || exit 1
        if [ "$(status_json | jq -r '.dnd')" = true ]; then
            printf 'on\n'
        else
            printf 'off\n'
        fi
        ;;
    clear)
        call_private Clear || exit 1
        ;;
    controls)
        open_panel controls
        ;;
    notifications|show)
        open_panel notifications
        ;;
    json)
        status_json
        ;;
    waybar)
        state=$(status_json)
        jq -cn --argjson s "$state" '
            {text: (if $s.dnd then "󰂛" elif $s.unread > 0 then "󰂚 " + ($s.unread|tostring) else "󰂚" end),
             tooltip: (if $s.dnd then "No molestar activado\n" else "" end)
                    + (($s.count|tostring) + " notificaciones · clic para ver"),
             class: (if $s.dnd then "dnd" elif $s.unread > 0 then "unread" else "idle" end)}'
        ;;
    *)
        printf 'Uso: %s {status|toggle|clear|controls|notifications|show|json|waybar}\n' "${0##*/}" >&2
        exit 2
        ;;
esac

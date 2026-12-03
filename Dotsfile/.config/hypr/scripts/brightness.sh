#!/usr/bin/env bash
set -u

case "${1:-}" in
    raise) step=+ ;;
    lower) step=- ;;
    *) printf 'Uso: %s raise|lower\n' "${0##*/}" >&2; exit 2 ;;
esac

# En portátiles conserva el control y OSD de la retroiluminación interna.
if compgen -G '/sys/class/backlight/*' >/dev/null; then
    exec swayosd-client --brightness "$1"
fi

# El monitor externo se controla por DDC/CI, no por /sys/class/backlight.
exec 9>"${XDG_RUNTIME_DIR:?}/cristos-brightness.lock"
flock -n 9 || exit 0
timeout 5 ddcutil setvcp 10 "$step" 5 --noverify --sleep-multiplier 0.1 || exit 1

level=$(timeout 3 ddcutil getvcp 10 --brief --sleep-multiplier 0.1) || exit 1
read -r _ _ _ current maximum _ <<<"$level"
if [[ "$current" =~ ^[0-9]+$ && "$maximum" =~ ^[0-9]+$ ]] && (( 10#$maximum > 0 )); then
    percent=$((10#$current * 100 / 10#$maximum))
    swayosd-client --custom-icon display-brightness-symbolic --custom-message "Brillo: $percent%"
fi

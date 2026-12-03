#!/usr/bin/env bash
# Acciones e indicadores independientes de Omarchy para el tema glassy.
set -u

case "${1:-}" in
  btop)
    address=$(hyprctl clients -j 2>/dev/null |
      jq -r '[.[] | select((.class // "" | ascii_downcase) == "btop") | .address][0] // empty')
    if [[ "$address" =~ ^0x[[:xdigit:]]+$ ]]; then
      result=$(hyprctl dispatch "hl.dsp.focus({ window = \"address:$address\" })" 2>/dev/null || true)
      [ "$result" = "ok" ] && exit 0
    fi
    if command -v foot >/dev/null 2>&1 && command -v btop >/dev/null 2>&1; then
      setsid -f foot -a btop -e btop
    else
      notify-send -a "Barra" "No se pudo abrir btop" "Instala foot y btop."
    fi
    ;;
  updates)
    count=$("$HOME/.config/hypr/scripts/system-update.sh" count) || exit 0
    [ "$count" -gt 0 ] || exit 0
    printf '%s actualizaciones de repositorio disponibles\n' "$count"
    ;;
  update-open)
    setsid -f "$HOME/.config/hypr/scripts/system-update.sh" open
    ;;
  idle-status)
    if "$HOME/.config/hypr/scripts/caffeine.sh" status 2>/dev/null | grep -qi '^Activada'; then
      printf '%s\n' '{"text":"󰅶","tooltip":"Cafeína activada · clic para desactivar","class":"active"}'
    else
      printf '%s\n' '{"text":"󰅶","tooltip":"Cafeína desactivada · clic para activar","class":"inactive"}'
    fi
    ;;
  dnd-status)
    if [ "$("$HOME/.config/hypr/scripts/notifications.sh" status)" = on ]; then
      printf '%s\n' '{"text":"󰂛","tooltip":"Notificaciones silenciadas","class":"active"}'
    else
      printf '%s\n' '{"text":""}'
    fi
    ;;
  recording-status)
    if pgrep -x wf-recorder >/dev/null; then
      printf '%s\n' '{"text":"󰻂","tooltip":"Detener grabación","class":"active"}'
    else
      printf '%s\n' '{"text":""}'
    fi
    ;;
  *)
    printf 'Uso: %s {btop|updates|update-open|idle-status|dnd-status|recording-status}\n' "${0##*/}" >&2
    exit 2
    ;;
esac

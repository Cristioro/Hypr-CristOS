#!/bin/bash
# Ejecutado por hyprquickpaper con la ruta del wallpaper seleccionado ($1)

wall="${1:-}"
wall="${wall/#\~/$HOME}"
[ -f "$wall" ] || exit 1

# Cambia el fondo y retira el respaldo de esta instancia al quedar listo awww.
if command -v awww >/dev/null 2>&1 && awww query >/dev/null 2>&1; then
    awww img "$wall" -t grow --transition-duration 1 || exit 1
    if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then
        for pid in $(pgrep -u "$(id -u)" -x hyprpaper); do
            if grep -zxqF "HYPRLAND_INSTANCE_SIGNATURE=$HYPRLAND_INSTANCE_SIGNATURE" "/proc/$pid/environ"; then
                kill "$pid"
            fi
        done
    fi
else
    reply="$(hyprctl hyprpaper wallpaper ",$wall,cover")" || exit 1
    [ "$reply" = ok ] || exit 1
fi

# Mantiene el selector y el arranque sincronizados, incluso con el fondo inicial.
cache_dir="$HOME/.cache/quickshell/hyprquickpaper"
mkdir -p "$cache_dir"
printf '%s\n' "$wall" > "$cache_dir/.current"

# Cache para hyprlock (fondo de la pantalla de bloqueo)
mkdir -p "$HOME/.cache/rofi"
magick "${wall}[0]" "$HOME/.cache/rofi/current_wallpaper.png" 2>/dev/null \
    || convert "${wall}[0]" "$HOME/.cache/rofi/current_wallpaper.png" 2>/dev/null

# Regenerar tema global (hyprland, waybar, kitty, rofi, btop, cava...)
MODE="dark"
SCHEME="scheme-tonal-spot"
[ -f "$HOME/.config/matugen/settings.conf" ] && source "$HOME/.config/matugen/settings.conf"
if matugen image "$wall" -m "$MODE" -t "$SCHEME" --prefer saturation >>"$HOME/.cache/matugen.log" 2>&1; then
    if [ "${2:-}" != --quiet ]; then
        color=$(grep -m1 '^    primary:' "$HOME/.config/rofi/colors.rasi" | awk '{print $2}')
        notify-send -a "Matugen" "Tema actualizado" "Color primario: ${color:-ok}"
    fi
else
    notify-send -a "Matugen" -u critical "Matugen falló" "Revisa ~/.cache/matugen.log"
fi

exit 0

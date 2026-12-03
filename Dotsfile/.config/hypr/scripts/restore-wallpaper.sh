#!/bin/bash
# Restaura el último wallpaper elegido con hyprquickpaper y regenera el tema.
# Si no hay ninguno guardado, usa el wallpaper por defecto.

default="$HOME/Pictures/Wallpapers/astralgrave_purple.png"
saved="$(cat "$HOME/.cache/quickshell/hyprquickpaper/.current" 2>/dev/null)"

wall="$saved"
[ -f "$wall" ] || wall="$default"

# Espera a que el daemon de wallpapers esté listo.
for _ in $(seq 1 20); do
    if awww query >/dev/null 2>&1; then
        exec "$HOME/.config/quickshell/hyprquickpaper/commands.sh" "$wall" --quiet
    fi
    sleep 0.25
done

exit 1

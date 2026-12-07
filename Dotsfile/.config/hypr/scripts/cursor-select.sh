#!/usr/bin/env bash
# cursor-select.sh — lista, aplica y elige temas de puntero para Hyprland.
#
# Uso:
#   cursor-select.sh pick                 menú rofi para elegir tema/tamaño
#   cursor-select.sh list                 lista los temas instalados
#   cursor-select.sh current              imprime el tema actual
#   cursor-select.sh size                 imprime el tamaño actual
#   cursor-select.sh set <tema> [tamaño]  aplica un tema (y tamaño opcional)
#   cursor-select.sh json                 estado en JSON
#
# Los temas se buscan en ~/.local/share/icons, ~/.icons y /usr/share/icons.
# Acepta temas Xcursor (carpeta cursors/) y hyprcursor (manifest.hl). Si un
# tema tiene una variante "<tema>-hyprcursor", Hyprland usa esa automáticamente.
set -u

HYPR_DIR="$HOME/.config/hypr"
ENV_LUA="$HYPR_DIR/config/env.lua"
ROFI_THEME="$HOME/.config/rofi/settings/style.rasi"
ICON_DIRS=("$HOME/.local/share/icons" "$HOME/.icons" "/usr/share/icons")
DEFAULT_THEME="BreezeX-Black"
DEFAULT_SIZE=24

notify() { notify-send -a "Cursor" "$1" "${2:-}" 2>/dev/null || true; }

theme_dir() {
    local name="$1" dir
    for dir in "${ICON_DIRS[@]}"; do
        if [ -d "$dir/$name" ]; then
            printf '%s\n' "$dir/$name"
            return 0
        fi
    done
    return 1
}

is_theme() {
    local dir
    dir="$(theme_dir "$1")" || return 1
    [ -d "$dir/cursors" ] || [ -f "$dir/manifest.hl" ]
}

list_themes() {
    local dir theme name base
    local -a names=()
    for dir in "${ICON_DIRS[@]}"; do
        [ -d "$dir" ] || continue
        for theme in "$dir"/*; do
            [ -d "$theme" ] || continue
            name="$(basename "$theme")"
            if [ -d "$theme/cursors" ] || [ -f "$theme/manifest.hl" ]; then
                names+=("$name")
            fi
        done
    done
    printf '%s\n' "${names[@]}" | sort -u | while IFS= read -r name; do
        # Oculta variantes "-hyprcursor" si el tema base ya se puede elegir.
        case "$name" in
            *-hyprcursor)
                base="${name%-hyprcursor}"
                if is_theme "$base"; then
                    continue
                fi
                ;;
        esac
        printf '%s\n' "$name"
    done
}

# Nombre que entiende Hyprland: el propio tema si trae hyprcursor, o su
# variante "-hyprcursor"; si no, el mismo nombre (fallback a Xcursor).
hypr_theme_for() {
    local name="$1" dir
    dir="$(theme_dir "$name")" || { printf '%s\n' "$name"; return 0; }
    if [ -f "$dir/manifest.hl" ]; then
        printf '%s\n' "$name"
    elif is_theme "$name-hyprcursor"; then
        printf '%s\n' "$name-hyprcursor"
    else
        printf '%s\n' "$name"
    fi
}

# Nombre para XCURSOR_THEME (clientes X11/GTK/Qt). Si el elegido es solo
# hyprcursor, usa el tema base sin el sufijo.
xcursor_theme_for() {
    local name="$1" dir base
    dir="$(theme_dir "$name")" || { printf '%s\n' "$name"; return 0; }
    if [ -d "$dir/cursors" ]; then
        printf '%s\n' "$name"
        return 0
    fi
    base="${name%-hyprcursor}"
    if [ "$base" != "$name" ] && is_theme "$base"; then
        printf '%s\n' "$base"
    else
        printf '%s\n' "$name"
    fi
}

current_theme() {
    local theme=""
    if [ -f "$ENV_LUA" ]; then
        theme="$(sed -n 's/^hl\.env("XCURSOR_THEME", "\(.*\)")$/\1/p' "$ENV_LUA" | head -1)"
    fi
    [ -n "$theme" ] || theme="$(gsettings get org.gnome.desktop.interface cursor-theme 2>/dev/null | tr -d "'")"
    [ -n "$theme" ] || theme="$DEFAULT_THEME"
    printf '%s\n' "$theme"
}

current_size() {
    local size=""
    if [ -f "$ENV_LUA" ]; then
        size="$(sed -n 's/^hl\.env("XCURSOR_SIZE", "\([0-9]*\)")$/\1/p' "$ENV_LUA" | head -1)"
    fi
    [ -n "$size" ] || size="$(gsettings get org.gnome.desktop.interface cursor-size 2>/dev/null)"
    case "$size" in ''|*[!0-9]*) size="$DEFAULT_SIZE" ;; esac
    printf '%s\n' "$size"
}

set_env_lua() {
    local xcursor="$1" hypr="$2" size="$3"
    [ -f "$ENV_LUA" ] || return 0
    sed -i -E \
        -e "s|^(hl\.env\(\"XCURSOR_THEME\", )\"[^\"]*\"\)|\1\"$xcursor\")|" \
        -e "s|^(hl\.env\(\"XCURSOR_SIZE\", )\"[^\"]*\"\)|\1\"$size\")|" \
        -e "s|^(hl\.env\(\"HYPRCURSOR_THEME\", )\"[^\"]*\"\)|\1\"$hypr\")|" \
        -e "s|^(hl\.env\(\"HYPRCURSOR_SIZE\", )\"[^\"]*\"\)|\1\"$size\")|" \
        "$ENV_LUA"
}

set_gtk_ini() {
    local xcursor="$1" size="$2" f
    for f in "$HOME/.config/gtk-3.0/settings.ini" "$HOME/.config/gtk-4.0/settings.ini"; do
        [ -f "$f" ] || continue
        if grep -q '^gtk-cursor-theme-name=' "$f"; then
            sed -i -E "s|^gtk-cursor-theme-name=.*|gtk-cursor-theme-name=$xcursor|" "$f"
        else
            printf 'gtk-cursor-theme-name=%s\n' "$xcursor" >> "$f"
        fi
        if grep -q '^gtk-cursor-theme-size=' "$f"; then
            sed -i -E "s|^gtk-cursor-theme-size=.*|gtk-cursor-theme-size=$size|" "$f"
        else
            printf 'gtk-cursor-theme-size=%s\n' "$size" >> "$f"
        fi
    done
}

apply_theme() {
    local name="$1" size="${2:-}" xcursor hypr
    if ! is_theme "$name"; then
        echo "cursor-select: tema no instalado: $name" >&2
        return 1
    fi
    case "$size" in ''|*[!0-9]*) size="$(current_size)" ;; esac
    xcursor="$(xcursor_theme_for "$name")"
    hypr="$(hypr_theme_for "$name")"

    set_env_lua "$xcursor" "$hypr" "$size"
    set_gtk_ini "$xcursor" "$size"

    gsettings set org.gnome.desktop.interface cursor-theme "$xcursor" 2>/dev/null || true
    gsettings set org.gnome.desktop.interface cursor-size "$size" 2>/dev/null || true

    systemctl --user set-environment XCURSOR_THEME="$xcursor" XCURSOR_SIZE="$size" \
        HYPRCURSOR_THEME="$hypr" HYPRCURSOR_SIZE="$size" 2>/dev/null || true
    dbus-update-activation-environment --systemd XCURSOR_THEME XCURSOR_SIZE \
        HYPRCURSOR_THEME HYPRCURSOR_SIZE 2>/dev/null || true

    if command -v hyprctl >/dev/null 2>&1; then
        hyprctl reload >/dev/null 2>&1 || true
        hyprctl setcursor "$hypr" "$size" >/dev/null 2>&1 || true
    fi

    notify "Puntero actualizado" "$name · ${size}px"
    printf '%s\n' "$name"
}

pick_size() {
    local current size choice
    current="$(current_theme)"
    size="$(current_size)"
    local -a items=()
    local n
    for n in 16 20 24 28 32 36 40 48; do
        if [ "$n" = "$size" ]; then items+=("● ${n} px"); else items+=("  ${n} px"); fi
    done
    local -a args=(-dmenu -i -p "Tamaño" -mesg "Tema: $current")
    [ -f "$ROFI_THEME" ] && args+=(-theme "$ROFI_THEME")
    choice="$(printf '%s\n' "${items[@]}" | rofi "${args[@]}")" || exit 0
    choice="${choice#● }"; choice="${choice#  }"; choice="${choice% px}"
    case "$choice" in ''|*[!0-9]*) exit 0 ;; esac
    apply_theme "$current" "$choice" >/dev/null
}

pick() {
    local current size choice
    current="$(current_theme)"
    size="$(current_size)"
    local -a themes=() items=() args=()
    mapfile -t themes < <(list_themes)
    [ "${#themes[@]}" -gt 0 ] || { notify "Puntero" "No hay temas instalados"; exit 1; }
    local t
    for t in "${themes[@]}"; do
        if [ "$t" = "$current" ]; then items+=("● $t"); else items+=("  $t"); fi
    done
    items+=("──── Tamaño del puntero ────")
    items+=("  Cambiar tamaño (${size} px)")
    args=(-dmenu -i -p "Puntero" -mesg "Tema actual: $current · ${size}px")
    [ -f "$ROFI_THEME" ] && args+=(-theme "$ROFI_THEME")
    choice="$(printf '%s\n' "${items[@]}" | rofi "${args[@]}")" || exit 0
    case "$choice" in
        *"Cambiar tamaño"*) pick_size; exit 0 ;;
        ───*) exit 0 ;;
    esac
    choice="${choice#● }"; choice="${choice#  }"
    [ -n "$choice" ] || exit 0
    apply_theme "$choice" "$size" >/dev/null
}

print_json() {
    local theme size themes
    theme="$(current_theme)"
    size="$(current_size)"
    themes="$(list_themes | jq -R -s 'split("\n") | map(select(length > 0))')"
    jq -n --arg theme "$theme" --argjson size "$size" --argjson themes "$themes" \
        '{theme: $theme, size: $size, themes: $themes}'
}

case "${1:-pick}" in
    pick)    pick ;;
    list)    list_themes ;;
    current) current_theme ;;
    size)    current_size ;;
    json)    print_json ;;
    set)     apply_theme "${2:-}" "${3:-}" ;;
    *)       echo "uso: cursor-select.sh <pick|list|current|size|json|set <tema> [tamaño]>" >&2; exit 1 ;;
esac

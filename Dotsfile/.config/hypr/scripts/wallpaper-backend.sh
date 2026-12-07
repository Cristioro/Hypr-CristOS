#!/usr/bin/env bash
# Configuración, miniaturas y aplicación de fondos para CristOS.
set -euo pipefail

config=${CRISTOS_WALLPAPER_CONFIG:-$HOME/.config/cristos-wallpaper-rust/config.json}
default_wall="$HOME/Pictures/Wallpapers/astralgrave_purple.png"

resolve_path() {
    local path
    path=$(envsubst <<< "$1")
    path="${path/#\~\//$HOME/}"
    if [[ -n $path && $path != /* ]]; then path=$PWD/$path; fi
    printf '%s' "$path"
}

wall_dir=$(resolve_path "$(jq -er '.wallpaper_path | strings' "$config")")
cache=$(resolve_path "$(jq -er '.cache_path | strings' "$config")")
legacy=$(resolve_path "$(jq -r '.legacy_cache_path // ""' "$config")")
if [[ -z $wall_dir || -z $cache ]]; then
    printf 'Faltan wallpaper_path o cache_path en %s.\n' "$config" >&2
    exit 2
fi

current() {
    local dir saved
    for dir in "$cache" "$legacy"; do
        [[ -n $dir && -f $dir/.current ]] || continue
        saved=$(cat -- "$dir/.current")
        [[ -n $saved ]] || continue
        if [[ $saved != /* ]]; then saved=$wall_dir/$saved; fi
        if [[ -f $saved ]]; then printf '%s\n' "$saved"; return; fi
    done
    printf '%s\n' "$default_wall"
}

notify_error() {
    if [[ $quiet != --quiet ]]; then
        notify-send -a "Fondos de pantalla" -u critical "$1" "$2" 2>/dev/null || true
    fi
}

apply() (
    local wall="${1:-}" quiet="${2:-}" reply pid pending lock_image mode scheme
    wall="${wall/#\~\//$HOME/}"
    if [[ -n $wall && $wall != /* ]]; then wall=$PWD/$wall; fi
    if [[ ! -f $wall ]]; then
        notify_error "No se pudo cambiar el fondo" "No se encontró la imagen seleccionada."
        exit 1
    fi

    mkdir -p -- "$cache"
    exec 9>"$cache/.apply.lock"
    flock 9
    pending=$(mktemp "$cache/.current.XXXXXX")
    lock_image=
    trap 'rm -f -- "$pending"; if [[ -n $lock_image ]]; then rm -f -- "$lock_image"; fi' EXIT
    printf '%s\n' "$wall" > "$pending"

    if command -v awww >/dev/null && awww query >/dev/null 2>&1; then
        if ! awww img "$wall" -t grow --transition-duration 1 9>&-; then
            notify_error "No se pudo cambiar el fondo" "awww no aceptó la imagen."
            exit 1
        fi
        if [[ -n ${HYPRLAND_INSTANCE_SIGNATURE:-} ]]; then
            while IFS= read -r pid; do
                if grep -zxqF "HYPRLAND_INSTANCE_SIGNATURE=$HYPRLAND_INSTANCE_SIGNATURE" "/proc/$pid/environ" 2>/dev/null; then
                    kill "$pid" 2>/dev/null || true
                fi
            done < <(pgrep -u "$(id -u)" -x hyprpaper)
        fi
    elif ! reply=$(hyprctl hyprpaper wallpaper ",$wall,cover") || [[ $reply != ok ]]; then
        notify_error "No se pudo cambiar el fondo" "Hyprpaper no aceptó la imagen."
        exit 1
    fi
    mv -fT -- "$pending" "$cache/.current"

    mkdir -p -- "$HOME/.cache/rofi"
    lock_image=$(mktemp --suffix=.png "$HOME/.cache/rofi/.wallpaper.XXXXXX")
    if magick "${wall}[0]" "$lock_image" 2>/dev/null ||
        convert "${wall}[0]" "$lock_image" 2>/dev/null; then
        mv -fT -- "$lock_image" "$HOME/.cache/rofi/current_wallpaper.png"
    fi

    MODE=dark
    SCHEME="scheme-tonal-spot"
    # shellcheck disable=SC1091
    if [[ -f $HOME/.config/matugen/settings.conf ]]; then source "$HOME/.config/matugen/settings.conf"; fi
    mode=$MODE scheme=$SCHEME
    if matugen image "$wall" -m "$mode" -t "$scheme" --prefer saturation >> "$HOME/.cache/matugen.log" 2>&1 9>&-; then
        if [[ $quiet != --quiet ]]; then
            notify-send -a "Matugen" "Tema actualizado" 2>/dev/null || true
        fi
    else
        notify-send -a "Matugen" -u critical "Matugen falló" "Revisa ~/.cache/matugen.log" 2>/dev/null || true
    fi
)

thumbnail() (
    local relative=$1 source=$wall_dir/$1 target=$cache/$1 temporary
    if [[ -f $target || ( -n $legacy && -f $legacy/$relative ) ]]; then exit 0; fi
    mkdir -p -- "$(dirname -- "$target")"
    temporary=$(mktemp --suffix=".${relative##*.}" "${target}.XXXXXX")
    trap 'rm -f -- "$temporary"' EXIT
    if magick "${source}[0]" -thumbnail x1000 -fuzz 10% -trim +repage -strip "$temporary" 8>&-; then
        mv -fT -- "$temporary" "$target"
    fi
)

thumbnails() {
    local batch relative child
    local -a queue=()
    batch=$(jq -r '(.cache_batch_size // 20 | tonumber | floor) | if . < 1 then 1 elif . > 64 then 64 else . end' "$config")
    mkdir -p -- "$cache"
    exec 8>"$cache/.thumbnail.lock"
    flock 8
    while IFS= read -r -d '' relative; do
        thumbnail "$relative" &
        queue+=("$!")
        if (( ${#queue[@]} >= batch )); then
            for child in "${queue[@]}"; do wait "$child" || true; done
            queue=()
        fi
    done < <(find -L "$wall_dir" -type f \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' -o -iname '*.gif' \) -printf '%P\0')
    for child in "${queue[@]}"; do wait "$child" || true; done
}

case "${1:-}" in
    config)
        jq -c --arg wall "$wall_dir" --arg cache "$cache" --arg legacy "$legacy" \
            '.wallpaper_path = $wall | .cache_path = $cache | .legacy_cache_path = (if $legacy == "" then null else $legacy end)' "$config"
        ;;
    current) current ;;
    apply) shift; apply "$@" ;;
    restore)
        for _ in {1..20}; do
            if awww query >/dev/null 2>&1; then
                apply "$(current)" --quiet
                exit
            fi
            sleep 0.25
        done
        exit 1
        ;;
    thumbnails) thumbnails ;;
    *) printf 'Uso: %s {config|current|apply RUTA [--quiet]|restore|thumbnails}\n' "$0" >&2; exit 2 ;;
esac

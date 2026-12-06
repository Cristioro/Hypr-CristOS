#!/usr/bin/env bash
# session-start.sh — arranque idempotente de la sesión Hyprland.
#
# Se invoca desde autostart.lua y desde la unidad de systemd
# hypr-session.service. Lanzar dos veces no duplica procesos: cada daemon se
# comprueba con pgrep y la restauración del wallpaper solo ocurre una vez por
# instancia de Hyprland.
set -u

RUNTIME="${XDG_RUNTIME_DIR:-/tmp}"
HOME_DIR="${HOME:?}"

# systemd arranca con un PATH mínimo; añade lo instalado por el usuario.
export PATH="$HOME_DIR/bin:$HOME_DIR/.local/bin:$HOME_DIR/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"

# Scripts indicadores de Omarchy portados para los temas de Waybar.
export OMARCHY_PATH="$HOME_DIR/.config/waybar/omarchy"

# Sin entorno de la sesión (systemd, o el evento Lua disparado demasiado
# pronto), deducirlo del socket de Hyprland/Wayland.
detect_env() {
  # La sesión anterior deja HYPRLAND_INSTANCE_SIGNATURE/WAYLAND_DISPLAY en el
  # entorno de systemd. Si apuntan a sockets muertos, los clientes (waybar,
  # mako...) arrancan contra un display inexistente y mueren en silencio.
  # Por eso validamos que sigan existiendo antes de fiarnos de ellos.
  if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] \
     && [ ! -d "$RUNTIME/hypr/$HYPRLAND_INSTANCE_SIGNATURE" ]; then
    unset HYPRLAND_INSTANCE_SIGNATURE
  fi
  if [ -z "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && [ -d "$RUNTIME/hypr" ]; then
    sig="$(find "$RUNTIME/hypr" -maxdepth 2 -name .socket.sock -printf '%T@ %h\n' 2>/dev/null \
      | sort -nr | head -1 | awk '{print $2}' | xargs -r basename)"
    [ -n "$sig" ] && export HYPRLAND_INSTANCE_SIGNATURE="$sig"
  fi

  if [ -n "${WAYLAND_DISPLAY:-}" ] && [ ! -S "$RUNTIME/$WAYLAND_DISPLAY" ]; then
    unset WAYLAND_DISPLAY
  fi
  if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    for w in "$RUNTIME"/wayland-[0-9]*; do
      [ -S "$w" ] && export WAYLAND_DISPLAY="${w##*/}" && break
    done
  fi
}

# Espera a que Hyprland esté realmente listo (máx. ~15 s). Esto es lo que
# hacía fallar el arranque: el evento hyprland.start podía llegar antes de que
# existiera el socket, y la detección se rendía.
detect_env
for _ in $(seq 1 50); do
  [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && [ -n "${WAYLAND_DISPLAY:-}" ] && break
  sleep 0.3
  detect_env
done

# Aislamiento entre escritorios: esta sesión solo debe arrancar bajo Hyprland.
# Si systemd activa la unidad en otra sesión gráfica (Plasma, GNOME...) no
# tocamos nada, para no meter waybar/mako/hypridle en el otro escritorio.
case "${XDG_CURRENT_DESKTOP:-}" in
  *[Hh]yprland*) ;;
  # un hardcodeo ahi leve... OBVIO NO ES LEVE, QUITEN ESO POR FAVOR
  # LLAMEN A LA POLICIA, ME ESTAN MAATANDOOOOOOO
  *[Nn]iri*) ;;
  *) [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] || exit 0 ;;
esac

# Lock: evita ejecuciones simultáneas.
exec 9>"$RUNTIME/hypr-session-start.lock"
flock -n 9 || exit 0

have() { command -v "$1" >/dev/null 2>&1; }

# Espera a que el IPC de Hyprland responda de verdad (no solo a que exista el
# socket): es la diferencia entre arrancar waybar y que muera al instante.
if have hyprctl; then
  for _ in $(seq 1 40); do
    hyprctl version >/dev/null 2>&1 && break
    sleep 0.3
  done
fi

# La sesión que systemd tiene cacheada puede ser obsoleta (p. ej. otra
# sesión anterior). Polkit compara la sesión del agente con la del llamante y
# rechaza el registro si no coinciden. Sincronizamos con la sesión de display
# activa de logind.
if have loginctl; then
  real_session="$(loginctl show-user "$(id -un)" -p Display --value 2>/dev/null || true)"
  [ -n "$real_session" ] && export XDG_SESSION_ID="$real_session"
fi
export XDG_SESSION_TYPE="${XDG_SESSION_TYPE:-wayland}"
export XDG_SESSION_DESKTOP="Hyprland"
export XDG_CURRENT_DESKTOP="Hyprland"
export XDG_DESKTOP_PORTAL_DIR="$HOME_DIR/.local/share/xdg-desktop-portal/portals"

# start_once NOMBRE COMANDO... — no relanza si el proceso ya existe.
start_once() {
  local name="$1"; shift
  have "$1" || return 0
  pgrep -x "$name" >/dev/null 2>&1 && return 0
  if have setsid; then
    setsid -f "$@" >/dev/null 2>&1 9>&-
  else
    "$@" >/dev/null 2>&1 9>&- &
  fi
  return 0
}

# start_cmd PATRÓN COMANDO... — para procesos cuyo argv no coincide con -x.
start_cmd() {
  local pattern="$1"; shift
  have "$1" || return 0
  pgrep -f "$pattern" >/dev/null 2>&1 && return 0
  if have setsid; then
    setsid -f "$@" >/dev/null 2>&1 9>&-
  else
    "$@" >/dev/null 2>&1 9>&- &
  fi
  return 0
}

# Marcador por instancia (el wallpaper se restaura una vez por sesión). Si no
# hay firma no creamos uno "unknown" que bloquee el siguiente intento.
if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then
  marker="$RUNTIME/hypr-session-started.$HYPRLAND_INSTANCE_SIGNATURE"
else
  marker=""
fi
first_run=1
if [ -n "$marker" ] && [ -f "$marker" ]; then
  first_run=0
elif [ -n "$marker" ]; then
  : >"$marker"
fi

# Portapapeles
if have cliphist; then
  start_cmd 'wl-paste --type text'  wl-paste --type text  --watch cliphist store
  start_cmd 'wl-paste --type image' wl-paste --type image --watch cliphist store
fi

# Shell
# Waybar: log a archivo (bar-switch.sh usa el mismo) y reintento si muere en
# el primer instante del login (display aún asentándose).
start_waybar() {
  local attempt i
  pgrep -x waybar >/dev/null 2>&1 && return 0
  waybar --version >>"$HOME_DIR/.config/waybar/.waybar.log" 2>&1 || return 1
  for attempt in 1 2 3; do
    pgrep -x waybar >/dev/null 2>&1 && return 0
    if have setsid; then
      setsid -f waybar >>"$HOME_DIR/.config/waybar/.waybar.log" 2>&1 9>&-
    else
      waybar >>"$HOME_DIR/.config/waybar/.waybar.log" 2>&1 9>&- &
    fi
    for i in $(seq 1 12); do
      sleep 0.25
      pgrep -x waybar >/dev/null 2>&1 && return 0
    done
  done
  return 1
}
start_waybar
start_once hypridle        hypridle
start_once swayosd-server  swayosd-server --style "$HOME_DIR/.config/swayosd/style.css" --top-margin 0.85
start_once nm-applet       nm-applet --indicator
# El daemon del scroll sobrevive al cierre de sesión (no es cliente Wayland).
# Si es de una sesión anterior, su HYPRLAND_INSTANCE_SIGNATURE ya no existe y
# hyprctl falla: lo matamos para que arranque uno nuevo con la firma actual.
kill_stale_scroll_daemon() {
  local pid sig
  for pid in $(pgrep -f '[/]ws-scroll-daemon\.py([[:space:]]|$)' 2>/dev/null); do
    sig="$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null \
      | sed -n 's/^HYPRLAND_INSTANCE_SIGNATURE=//p' | head -1)"
    if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && [ "$sig" != "$HYPRLAND_INSTANCE_SIGNATURE" ] &&
       kill "$pid" 2>/dev/null; then
      # start_cmd no arranca otro proceso mientras el anterior siga vivo.
      timeout 5s pidwait --pid "$pid" >/dev/null 2>&1 || true
    fi
  done
}
kill_stale_scroll_daemon
start_cmd '[/]ws-scroll-daemon\.py([[:space:]]|$)' ws-scroll-daemon

# Entorno DBus/systemd (incluye la sesión real para que polkit no rechace
# al agente de autenticación por desajuste de sesiones).
if have dbus-update-activation-environment; then
  dbus-update-activation-environment \
    PATH HYPRLAND_INSTANCE_SIGNATURE WAYLAND_DISPLAY XDG_DESKTOP_PORTAL_DIR \
    XDG_CURRENT_DESKTOP XDG_SESSION_ID XDG_SESSION_TYPE XDG_SESSION_DESKTOP \
    XDG_DATA_DIRS APPIMAGE_EXTRACT_AND_RUN \
    >/dev/null 2>&1 || true
fi
systemctl --user import-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE \
  XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_SESSION_DESKTOP \
  XDG_DESKTOP_PORTAL_DIR XDG_DATA_DIRS APPIMAGE_EXTRACT_AND_RUN >/dev/null 2>&1 || true

# También permite iniciar el panel en una sesión que usó dbus-run-session.
if [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
  (
    umask 077
    printf 'DBUS_SESSION_BUS_ADDRESS=%s\n' "$DBUS_SESSION_BUS_ADDRESS" \
      >"$RUNTIME/hypr-cristos-notifications.env"
  )
fi

# El servicio sustituye Mako solo si es su propietario y lo recupera si falla.
if ! have quickshell || ! systemctl --user start cristos-notifications.service >/dev/null 2>&1; then
  start_once mako mako
fi

# Polkit (después de sincronizar el entorno).
systemctl --user start hyprpolkitagent >/dev/null 2>&1 || true

# Tema oscuro GTK
if have gsettings; then
  gsettings set org.gnome.desktop.interface color-scheme "prefer-dark" >/dev/null 2>&1 || true
fi

# Wallpaper
if ! have awww || ! have awww-daemon; then
  start_once hyprpaper hyprpaper
elif [ "$first_run" = "1" ] || ! awww query >/dev/null 2>&1; then
  start_once awww-daemon awww-daemon
  if [ -x "$HOME_DIR/.config/hypr/scripts/restore-wallpaper.sh" ]; then
    if ! "$HOME_DIR/.config/hypr/scripts/restore-wallpaper.sh"; then
      start_once hyprpaper hyprpaper
    fi
  fi
fi

# Redundancia: algunas actualizaciones ejecutan `systemctl preset`, que puede
# deshabilitar la unidad. La dejamos habilitada para el próximo login.
systemctl --user enable hypr-session.service >/dev/null 2>&1 || true

exit 0

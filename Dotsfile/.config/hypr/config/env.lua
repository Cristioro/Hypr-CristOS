-- /home/kaiserpc/.config/hypr/config/env.lua

hl.env("XDG_CURRENT_DESKTOP", "Hyprland")
hl.env("XDG_SESSION_TYPE", "wayland")
hl.env("XDG_SESSION_DESKTOP", "Hyprland")

-- Hace visibles las aplicaciones Flatpak instaladas solo para el usuario.
local dataHome = os.getenv("XDG_DATA_HOME") or (os.getenv("HOME") .. "/.local/share")
local flatpakExports = dataHome .. "/flatpak/exports/share"
local dataDirs = os.getenv("XDG_DATA_DIRS") or "/usr/local/share:/usr/share"
if not (":" .. dataDirs .. ":"):find(":" .. flatpakExports .. ":", 1, true) then
  hl.env("XDG_DATA_DIRS", flatpakExports .. ":" .. dataDirs)
end

-- Si el kernel no ofrece FUSE, los AppImage compatibles se extraen al arrancar.
if not os.execute("test -c /dev/fuse") then
  hl.env("APPIMAGE_EXTRACT_AND_RUN", "1")
end

-- Compatibilidad con temas de Waybar basados en Omarchy.
hl.env("OMARCHY_PATH", "/home/kaiserpc/.config/waybar/omarchy")

-- Qt toma el tema de qt6ct; GTK conserva el de gsettings y Matugen.
hl.env("QT_QPA_PLATFORMTHEME", "qt6ct")

-- X11 (XWayland) para Steam y demas juegos/apps de Windows.
-- El servidor X lo arranca la unidad de usuario cristos-xwayland.service
-- (xwayland-satellite :12) y crea su propio Xauthority en RuntimeDirectory.
-- Antes no habia DISPLAY en la sesion: el hyprland.conf antiguo usaba
-- "env = DISPLAY,:1", sintaxis que Hyprland 0.57 ya no carga (solo lee
-- hyprland.lua), asi que las apps X11 noconi display ninguno.
local runtimeDir = os.getenv("XDG_RUNTIME_DIR") or "/run/user/1000"
hl.env("DISPLAY", ":12")
hl.env("XAUTHORITY", runtimeDir .. "/cristos-xwayland/Xauthority")

-- Cursores BreezeX (Hypr-CristOS)
hl.env("XCURSOR_THEME", "BreezeX-Black")
hl.env("XCURSOR_SIZE", "24")
hl.env("HYPRCURSOR_THEME", "BreezeX-Black-hyprcursor")
hl.env("HYPRCURSOR_SIZE", "24")

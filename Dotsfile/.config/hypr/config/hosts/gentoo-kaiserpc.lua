-- /home/kaiserpc/.config/hypr/config/hosts/gentoo-kaiserpc.lua
-- Overrides específicos de este equipo.

-- The Sims 3 (Heroic/Wine): el fullscreen exclusivo de D3D9 no funciona con
-- el driver Wayland de Wine (pantalla negra). El juego queda configurado en
-- modo ventana en Options.ini y Hyprland lo pone a pantalla completa al abrir.
hl.window_rule({
  name = "sims3-fullscreen",
  match = { class = "^(ts3w)\\.exe$" },
  fullscreen = true,
})
